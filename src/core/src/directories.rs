use crate::hosts;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_DIRECTORIES: usize = 512;
const MAX_PATH_BYTES: usize = 4096;
const MAX_TITLE_CHARS: usize = 512;

fn trimmed_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/"
    } else {
        trimmed
    }
}

fn is_windows_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/'
}

/// Splits an optional `host:` prefix when followed by `~` or `/` (excluding Windows `C:/`).
pub fn split_scope(key: &str) -> (Option<&str>, &str) {
    if key.starts_with('/') || key.starts_with('~') {
        return (None, key);
    }
    if let Some((host, path)) = key.split_once(':')
        && !host.is_empty()
        && (path.starts_with('~')
            || (path.starts_with('/')
                && !(host.len() == 1 && host.as_bytes()[0].is_ascii_alphabetic())))
    {
        return (Some(host), path);
    }
    (None, key)
}

/// Normalizes trailing slashes (`~/hello/` -> `~/hello`, `~/` -> `~`, `/` stays `/`).
pub fn normalize_path(path: &str) -> String {
    let path = path.trim();
    if path == "~" || path == "~/" {
        return "~".into();
    }
    if is_windows_drive(path) {
        let trimmed = path.trim_end_matches('/');
        if trimmed.len() == 2 {
            return format!("{trimmed}/");
        }
        return trimmed.to_owned();
    }
    trimmed_path(path).to_owned()
}

/// Normalizes a `path` or `host:path` key for canonical comparison and storage.
pub fn normalize_key(key: &str) -> String {
    let key = key.trim();
    match split_scope(key) {
        (Some(host), path) => format!("{}:{}", host.trim(), normalize_path(path)),
        (None, path) => normalize_path(path),
    }
}

/// Lowercased host + normalized path for duplicate/ownership comparison.
pub fn canonical_compare_key(key: &str) -> String {
    let normalized = normalize_key(key);
    match split_scope(&normalized) {
        (Some(host), path) => format!("{}:{path}", host.to_ascii_lowercase()),
        (None, path) => path.to_owned(),
    }
}

/// Formats a pane/tab `cwd` as a portable `~/...` key when under `home`, else its absolute path.
pub fn canonical_key(cwd: &str, home: Option<&str>) -> Option<String> {
    if cwd.is_empty() {
        return None;
    }
    let abs = normalize_path(cwd);
    if let Some(home) = home.map(normalize_path).filter(|h| !h.is_empty()) {
        if abs == home {
            return Some("~".into());
        }
        if let Some(rest) = abs.strip_prefix(&home)
            && rest.starts_with('/')
        {
            return Some(format!("~{rest}"));
        }
    }
    Some(abs)
}

pub fn scoped_key(host: &str, path: &str) -> String {
    format!("{}:{}", host.trim(), normalize_path(path))
}

pub fn valid_key(key: &str) -> Result<String, String> {
    let normalized = normalize_key(key);
    if normalized.is_empty()
        || normalized.len() > MAX_PATH_BYTES
        || normalized.chars().any(char::is_control)
    {
        return Err("Directory path must be a printable path".into());
    }
    let (host, path) = split_scope(&normalized);
    if let Some(host) = host
        && !hosts::valid_host(host)
    {
        return Err(format!("Invalid host in directory path: {host}"));
    }
    let valid_path =
        path == "~" || path.starts_with("~/") || path.starts_with('/') || is_windows_drive(path);
    if !valid_path {
        return Err(format!(
            "Directory path must start with ~/ or / (or host:~/...): {key}"
        ));
    }
    Ok(normalized)
}

pub fn valid_title(title: &str) -> Result<String, String> {
    let trimmed = title.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_TITLE_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!(
            "Directory title must contain 1-{MAX_TITLE_CHARS} printable characters"
        ));
    }
    Ok(trimmed.to_owned())
}

fn component_depth(path: &str) -> usize {
    if path == "/" || path.is_empty() {
        return 0;
    }
    path.trim_start_matches('/')
        .split('/')
        .filter(|segment| !segment.is_empty())
        .count()
}

fn path_matches(candidate: &str, pattern: &str) -> bool {
    if candidate == pattern {
        return true;
    }
    if pattern == "/" {
        return candidate.starts_with('/');
    }
    if pattern == "~" {
        return candidate.starts_with("~/");
    }
    if is_windows_drive(pattern) && pattern.ends_with('/') {
        return candidate.starts_with(pattern);
    }
    candidate
        .strip_prefix(pattern)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Finds the most specific persisted directory title matching `cwd` (including ancestor directories).
/// Specificity prefers deeper paths first, then host-scoped entries over shared entries.
pub fn lookup<'a>(
    titles: &'a BTreeMap<String, String>,
    cwd: &str,
    home: Option<&str>,
    host: &str,
    domain: &str,
) -> Option<&'a str> {
    if cwd.is_empty() || titles.is_empty() {
        return None;
    }
    let abs_cwd = normalize_path(cwd);
    let abs_home = home.map(normalize_path).filter(|h| !h.is_empty());
    let tilde_cwd = abs_home.as_deref().and_then(|h| {
        if abs_cwd == h {
            Some("~".to_owned())
        } else {
            abs_cwd
                .strip_prefix(h)
                .filter(|rest| rest.starts_with('/'))
                .map(|rest| format!("~{rest}"))
        }
    });

    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    struct Rank {
        depth: usize,
        len: usize,
        host: u8,
        absolute: bool,
    }

    let mut best: Option<(Rank, &'a str)> = None;
    for (raw_key, title) in titles {
        let (scope_host, raw_path) = split_scope(raw_key.trim());
        let host_rank = match scope_host {
            Some(rule_host) => match hosts::match_rank(rule_host, host, domain) {
                Some(rank) => rank,
                None => continue,
            },
            None => 0,
        };
        let pattern = normalize_path(raw_path);
        let (depth, len, absolute) = if let Some(rest) = pattern.strip_prefix('~') {
            let Some(tc) = tilde_cwd.as_deref() else {
                continue;
            };
            if !path_matches(tc, &pattern) {
                continue;
            }
            let home_str = abs_home.as_deref().unwrap_or("");
            let expanded = format!("{home_str}{rest}");
            (component_depth(&expanded), expanded.len(), false)
        } else {
            if !path_matches(&abs_cwd, &pattern) {
                continue;
            }
            (component_depth(&pattern), pattern.len(), true)
        };
        let rank = Rank {
            depth,
            len,
            host: host_rank,
            absolute,
        };
        if best.is_none_or(|(best_rank, _)| rank > best_rank) {
            best = Some((rank, title.as_str()));
        }
    }
    best.map(|(_, title)| title)
}

/// Finds an exact key entry (modulo path/host normalization) in `titles`.
pub fn find_exact<'a>(
    titles: &'a BTreeMap<String, String>,
    key: &str,
) -> Option<(&'a str, &'a str)> {
    let target = canonical_compare_key(key);
    titles
        .iter()
        .find(|(existing, _)| canonical_compare_key(existing) == target)
        .map(|(k, v)| (k.as_str(), v.as_str()))
}

pub fn find_key_canonical<'a>(
    entries: &'a serde_json::Map<String, Value>,
    key: &str,
) -> Option<&'a str> {
    let target = canonical_compare_key(key);
    entries
        .keys()
        .find(|existing| canonical_compare_key(existing) == target)
        .map(String::as_str)
}

pub fn validate(value: &Value) -> Result<(), String> {
    let entries: BTreeMap<String, String> =
        serde_json::from_value(value.clone()).map_err(|_| "Invalid value for directory_titles")?;
    validate_map(&entries)
}

fn validate_map(entries: &BTreeMap<String, String>) -> Result<(), String> {
    if entries.len() > MAX_DIRECTORIES {
        return Err(format!(
            "At most {MAX_DIRECTORIES} directory titles are supported"
        ));
    }
    let mut seen = BTreeSet::new();
    for (path, title) in entries {
        valid_key(path)?;
        valid_title(title)?;
        if !seen.insert(canonical_compare_key(path)) {
            return Err(format!("Duplicate directory path: {path}"));
        }
    }
    Ok(())
}

pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<BTreeMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    let entries = BTreeMap::<String, String>::deserialize(deserializer)?;
    validate_map(&entries).map_err(serde::de::Error::custom)?;
    Ok(entries)
}
