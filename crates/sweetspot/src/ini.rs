//! Lossless INI editing for engine settings files (UE `GameUserSettings.ini`
//! style: `[Section]` headers and `Key=Value` lines). Patching changes only
//! the value bytes of existing keys; BOM, line endings, comments, order and
//! unknown lines are preserved byte for byte. Keys are never added.

use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IniError {
    #[error("file is not valid UTF-8")]
    NotUtf8,
    #[error("key {key} not found in section {section}")]
    MissingKey { section: String, key: String },
    #[error("key {key} appears more than once in section {section}")]
    AmbiguousKey { section: String, key: String },
    #[error("value for {0} contains a line break")]
    BadValue(String),
    #[error("file exceeds {0} bytes")]
    TooLarge(usize),
}

pub const MAX_INI_BYTES: usize = 4 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    text: String,
    ending: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniDocument {
    bom: bool,
    lines: Vec<Line>,
}

fn split_lines(s: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(i) => {
                let (body, end) = if i > 0 && rest.as_bytes()[i - 1] == b'\r' {
                    (&rest[..i - 1], "\r\n")
                } else {
                    (&rest[..i], "\n")
                };
                out.push(Line {
                    text: body.to_owned(),
                    ending: end.to_owned(),
                });
                rest = &rest[i + 1..];
            }
            None => {
                out.push(Line {
                    text: rest.to_owned(),
                    ending: String::new(),
                });
                rest = "";
            }
        }
    }
    out
}

fn section_of(text: &str) -> Option<&str> {
    let t = text.trim();
    (t.starts_with('[') && t.ends_with(']') && t.len() >= 2).then(|| &t[1..t.len() - 1])
}

fn key_of(text: &str) -> Option<(&str, usize)> {
    let t = text.trim_start();
    if t.starts_with(';') || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let eq = text.find('=')?;
    let k = text[..eq].trim();
    (!k.is_empty()).then_some((k, eq))
}

impl IniDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self, IniError> {
        if bytes.len() > MAX_INI_BYTES {
            return Err(IniError::TooLarge(MAX_INI_BYTES));
        }
        let s = std::str::from_utf8(bytes).map_err(|_| IniError::NotUtf8)?;
        let (bom, body) = match s.strip_prefix('\u{feff}') {
            Some(b) => (true, b),
            None => (false, s),
        };
        Ok(Self {
            bom,
            lines: split_lines(body),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = String::new();
        if self.bom {
            s.push('\u{feff}');
        }
        for l in &self.lines {
            s.push_str(&l.text);
            s.push_str(&l.ending);
        }
        s.into_bytes()
    }

    /// All `(section, key) -> value` pairs; duplicates keep the first value.
    pub fn values(&self) -> BTreeMap<(String, String), String> {
        let mut out = BTreeMap::new();
        let mut section = String::new();
        for l in &self.lines {
            if let Some(s) = section_of(&l.text) {
                section = s.to_owned();
            } else if let Some((k, eq)) = key_of(&l.text) {
                out.entry((section.clone(), k.to_owned()))
                    .or_insert_with(|| l.text[eq + 1..].to_owned());
            }
        }
        out
    }

    pub fn set(&mut self, section: &str, key: &str, value: &str) -> Result<(), IniError> {
        if value.contains(['\r', '\n']) {
            return Err(IniError::BadValue(key.to_owned()));
        }
        let mut current = String::new();
        let mut hits = Vec::new();
        for (i, l) in self.lines.iter().enumerate() {
            if let Some(s) = section_of(&l.text) {
                current = s.to_owned();
            } else if let Some((k, eq)) = key_of(&l.text) {
                if current == section && k == key {
                    hits.push((i, eq));
                }
            }
        }
        match hits.as_slice() {
            [] => Err(IniError::MissingKey {
                section: section.into(),
                key: key.into(),
            }),
            [(i, eq)] => {
                let l = &mut self.lines[*i];
                l.text = format!("{}{value}", &l.text[..=*eq]);
                Ok(())
            }
            _ => Err(IniError::AmbiguousKey {
                section: section.into(),
                key: key.into(),
            }),
        }
    }
}
