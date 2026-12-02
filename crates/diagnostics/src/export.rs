//! Rig Report / support-bundle export scrubbing. Exports carry no personal
//! data (D1.6, F2.8): user names, machine names, user-profile paths, e-mail
//! addresses, IP and MAC addresses and serial-like identifiers are removed
//! or generalized. `check_clean` re-scans the output; an export that still
//! matches any pattern is refused rather than shipped.

use serde_json::Value;

/// Keys whose values are always dropped.
const DROP_KEYS: &[&str] = &[
    "user",
    "username",
    "user_name",
    "machine",
    "machine_name",
    "computer_name",
    "hostname",
    "email",
    "serial",
    "serial_number",
    "device_id",
    "mac",
    "ip",
    "sid",
    "license_key",
];

fn scrub_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let lower = s.to_ascii_lowercase();
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < s.len() {
        // C:\Users\<name>\ or /home/<name>/ -> generalized
        let rest = &lower[i..];
        let prefix = ["\\users\\", "/users/", "/home/"]
            .iter()
            .find(|p| rest.starts_with(**p));
        if let Some(p) = prefix {
            out.push_str(&s[i..i + p.len()]);
            let start = i + p.len();
            let end = s[start..].find(['\\', '/']).map_or(s.len(), |e| start + e);
            out.push_str("<user>");
            i = end;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out.split_whitespace()
        .map(|w| if looks_personal(w) { "<redacted>" } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

fn looks_personal(w: &str) -> bool {
    let w =
        w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '@' && c != '.' && c != ':');
    let email = w.contains('@') && w.split('@').nth(1).is_some_and(|d| d.contains('.'));
    let ipv4 = w.split('.').count() == 4
        && w.split('.')
            .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()));
    let mac = w.split([':', '-']).count() == 6
        && w.split([':', '-'])
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()));
    email || ipv4 || mac
}

pub fn scrub(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !DROP_KEYS.contains(&k.to_ascii_lowercase().as_str()))
                .map(|(k, v)| (k.clone(), scrub(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(scrub).collect()),
        Value::String(s) => Value::String(scrub_str(s)),
        other => other.clone(),
    }
}

/// Returns the offending fragments, if any remain.
pub fn check_clean(v: &Value) -> Vec<String> {
    let text = v.to_string();
    let mut bad = Vec::new();
    for w in text.split(|c: char| c.is_whitespace() || c == '"' || c == ',') {
        if looks_personal(w) {
            bad.push(w.to_owned());
        }
    }
    let lower = text.to_ascii_lowercase();
    for p in ["\\\\users\\\\", "/users/", "/home/"] {
        let mut from = 0;
        while let Some(i) = lower[from..].find(p) {
            let start = from + i + p.len();
            if !lower[start..].starts_with("<user>") {
                bad.push(text[from + i..(start + 8).min(text.len())].to_owned());
            }
            from = start;
        }
    }
    if let Value::Object(m) = v {
        for k in m.keys() {
            if DROP_KEYS.contains(&k.to_ascii_lowercase().as_str()) {
                bad.push(k.clone());
            }
        }
    }
    bad
}

/// Scrub then verify; refuses if anything personal survives.
pub fn export(v: &Value) -> Result<String, Vec<String>> {
    let s = scrub(v);
    let bad = check_clean(&s);
    if bad.is_empty() {
        serde_json::to_string_pretty(&s).map_err(|e| vec![e.to_string()])
    } else {
        Err(bad)
    }
}
