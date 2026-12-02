//! Library Radar (read-only). Parses launcher manifests into a game list.
//! Protection classification is done afterwards with
//! `torque_system::classifier` (fail closed), not here.
//!
//! Field names used below (Steam `appid`/`name`/`installdir`; Epic
//! `DisplayName`/`InstallLocation`/`LaunchExecutable`/`AppName`) are from
//! memory and listed as U-P10-2; the parsers reject anything malformed and
//! never guess a field.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("unexpected end of input")]
    Eof,
    #[error("unexpected token at byte {0}")]
    Unexpected(usize),
    #[error("nesting deeper than {0}")]
    TooDeep(usize),
    #[error("input larger than {0} bytes")]
    TooLarge(usize),
    #[error("missing field {0}")]
    Missing(&'static str),
    #[error("invalid JSON: {0}")]
    Json(String),
}

/// A Valve KeyValues node: either a string or a nested object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kv {
    Str(String),
    Obj(Vec<(String, Kv)>),
}

impl Kv {
    pub fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Obj(v) => v
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Kv::Str(_) => None,
        }
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Kv::Str(s) => Some(s),
            Kv::Obj(_) => None,
        }
    }
}

const MAX_BYTES: usize = 4 << 20;
const MAX_DEPTH: usize = 32;

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn skip(&mut self) {
        loop {
            while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.b[self.i..].starts_with(b"//") {
                while self.i < self.b.len() && self.b[self.i] != b'\n' {
                    self.i += 1;
                }
            } else {
                return;
            }
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        self.skip();
        if self.b.get(self.i) != Some(&b'"') {
            return Err(if self.i >= self.b.len() {
                ParseError::Eof
            } else {
                ParseError::Unexpected(self.i)
            });
        }
        self.i += 1;
        let mut out = Vec::new();
        while let Some(&c) = self.b.get(self.i) {
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|_| ParseError::Unexpected(self.i)),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or(ParseError::Eof)?;
                    self.i += 1;
                    out.push(match e {
                        b'n' => b'\n',
                        b't' => b'\t',
                        other => other,
                    });
                }
                _ => out.push(c),
            }
        }
        Err(ParseError::Eof)
    }

    fn object(&mut self, depth: usize) -> Result<Vec<(String, Kv)>, ParseError> {
        if depth > MAX_DEPTH {
            return Err(ParseError::TooDeep(MAX_DEPTH));
        }
        let mut v = Vec::new();
        loop {
            self.skip();
            match self.b.get(self.i) {
                Some(b'}') => {
                    self.i += 1;
                    return Ok(v);
                }
                None => return Err(ParseError::Eof),
                _ => {
                    let k = self.string()?;
                    v.push((k, self.value(depth)?));
                }
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Kv, ParseError> {
        self.skip();
        match self.b.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                Ok(Kv::Obj(self.object(depth + 1)?))
            }
            Some(b'"') => Ok(Kv::Str(self.string()?)),
            None => Err(ParseError::Eof),
            _ => Err(ParseError::Unexpected(self.i)),
        }
    }
}

/// Parses a KeyValues document: `"Root" { ... }`.
pub fn parse_kv(text: &str) -> Result<(String, Kv), ParseError> {
    if text.len() > MAX_BYTES {
        return Err(ParseError::TooLarge(MAX_BYTES));
    }
    let mut p = P {
        b: text.as_bytes(),
        i: 0,
    };
    let k = p.string()?;
    let v = p.value(0)?;
    p.skip();
    if p.i != p.b.len() {
        return Err(ParseError::Unexpected(p.i));
    }
    Ok((k, v))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub launcher: String,
    pub id: String,
    pub name: String,
    pub install_dir: String,
    pub executable: Option<String>,
}

/// Steam `appmanifest_*.acf` (KeyValues root "AppState").
pub fn steam_app(text: &str, library_root: &str) -> Result<Game, ParseError> {
    let (root, kv) = parse_kv(text)?;
    if !root.eq_ignore_ascii_case("AppState") {
        return Err(ParseError::Missing("AppState"));
    }
    let f = |k: &'static str| {
        kv.get(k)
            .and_then(Kv::str)
            .map(str::to_owned)
            .ok_or(ParseError::Missing(k))
    };
    Ok(Game {
        launcher: "steam".into(),
        id: f("appid")?,
        name: f("name")?,
        install_dir: format!("{library_root}\\steamapps\\common\\{}", f("installdir")?),
        executable: None,
    })
}

/// Epic Games Launcher manifest (`*.item`, JSON).
pub fn epic_item(text: &str) -> Result<Game, ParseError> {
    if text.len() > MAX_BYTES {
        return Err(ParseError::TooLarge(MAX_BYTES));
    }
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::Json(e.to_string()))?;
    let f = |k: &'static str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(str::to_owned)
            .ok_or(ParseError::Missing(k))
    };
    Ok(Game {
        launcher: "epic".into(),
        id: f("AppName")?,
        name: f("DisplayName")?,
        install_dir: f("InstallLocation")?,
        executable: f("LaunchExecutable").ok(),
    })
}

/// Deduplicates by (launcher, id); sorted by name.
pub fn library(games: Vec<Game>) -> Vec<Game> {
    let mut m: BTreeMap<(String, String), Game> = BTreeMap::new();
    for g in games {
        m.entry((g.launcher.clone(), g.id.clone())).or_insert(g);
    }
    let mut v: Vec<Game> = m.into_values().collect();
    v.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    v
}
