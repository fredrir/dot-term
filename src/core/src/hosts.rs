use crate::settings::valid_color;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_HOSTS: usize = 256;
const MAX_HOST_BYTES: usize = 255;
const MAX_ICON_CHARS: usize = 16;

/// Custom glyph and/or color for a specific host, overriding the OS default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HostGlyph {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl HostGlyph {
    pub fn is_empty(&self) -> bool {
        self.icon.is_none() && self.color.is_none()
    }
}

pub fn valid_host(host: &str) -> bool {
    let trimmed = host.trim();
    !trimmed.is_empty()
        && trimmed == host
        && host.len() <= MAX_HOST_BYTES
        && !host.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub fn valid_icon(icon: &str) -> bool {
    !icon.trim().is_empty()
        && icon.chars().count() <= MAX_ICON_CHARS
        && !icon.chars().any(char::is_control)
}

/// Strips a single trailing `:port` (ignoring bracketed/IPv6 literals).
fn strip_port(host: &str) -> &str {
    if host.starts_with('[') {
        return host;
    }
    match host.rsplit_once(':') {
        Some((name, port))
            if !name.contains(':')
                && !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            name
        }
        _ => host,
    }
}

/// Short hostname label before the first dot, with any trailing `:port` removed.
pub fn short_name(host: &str) -> &str {
    let host = strip_port(host.trim());
    host.split('.')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(host)
}

/// Strips common WezTerm SSH domain prefixes when falling back to domain names.
fn strip_domain_prefix(domain: &str) -> &str {
    domain
        .strip_prefix("SSHMUX:")
        .or_else(|| domain.strip_prefix("SSH:"))
        .unwrap_or(domain)
}

/// Match quality for `rule_host` against a tab/pane's `host` (falling back to `domain` only when `host` is empty).
/// Returns `Some(2)` for exact host match, `Some(1)` for short-name or domain fallback match, or `None`.
pub fn match_rank(rule_host: &str, host: &str, domain: &str) -> Option<u8> {
    let rule = rule_host.trim();
    if rule.is_empty() {
        return None;
    }
    let host = strip_port(host.trim());
    if !host.is_empty() {
        if rule.eq_ignore_ascii_case(host) {
            return Some(2);
        }
        let short = short_name(host);
        if rule.eq_ignore_ascii_case(short) {
            return Some(1);
        }
        return None;
    }
    let domain = domain.trim();
    if domain.is_empty() {
        return None;
    }
    if rule.eq_ignore_ascii_case(domain) {
        return Some(1);
    }
    let stripped = strip_domain_prefix(domain);
    if stripped != domain && rule.eq_ignore_ascii_case(stripped) {
        return Some(1);
    }
    None
}

/// Finds the best matching entry in a hostname-keyed map (exact match beats short-name match).
pub fn lookup_entry<'a, V>(
    entries: &'a BTreeMap<String, V>,
    host: &str,
    domain: &str,
) -> Option<(&'a str, &'a V)> {
    entries
        .iter()
        .filter_map(|(key, value)| Some((match_rank(key, host, domain)?, key.as_str(), value)))
        .max_by_key(|(rank, _, _)| *rank)
        .map(|(_, key, value)| (key, value))
}

pub fn lookup<'a, V>(entries: &'a BTreeMap<String, V>, host: &str, domain: &str) -> Option<&'a V> {
    lookup_entry(entries, host, domain).map(|(_, value)| value)
}

/// Canonical host label for a tab/pane when creating a new override from the UI.
pub fn target_host(host: &str, domain: &str) -> Option<String> {
    let host = host.trim();
    if !host.is_empty() {
        let short = short_name(host);
        if valid_host(short) {
            return Some(short.to_owned());
        }
        if valid_host(host) {
            return Some(host.to_owned());
        }
    }
    let domain = strip_domain_prefix(domain.trim());
    (!domain.is_empty() && domain != "local" && valid_host(domain)).then(|| domain.to_owned())
}

pub fn validate_entry(host: &str, glyph: &HostGlyph) -> Result<(), String> {
    if !valid_host(host) {
        return Err(format!("Invalid host name: {host}"));
    }
    if let Some(icon) = &glyph.icon
        && !valid_icon(icon)
    {
        return Err(format!("Invalid icon for {host}"));
    }
    if let Some(color) = &glyph.color
        && !valid_color(color)
    {
        return Err(format!("Invalid color for {host}"));
    }
    Ok(())
}

pub fn validate(value: &Value) -> Result<(), String> {
    let entries: BTreeMap<String, HostGlyph> =
        serde_json::from_value(value.clone()).map_err(|_| "Invalid value for host_glyphs")?;
    validate_map(&entries)
}

fn validate_map(entries: &BTreeMap<String, HostGlyph>) -> Result<(), String> {
    if entries.len() > MAX_HOSTS {
        return Err(format!("At most {MAX_HOSTS} host glyphs are supported"));
    }
    let mut seen = BTreeSet::new();
    for (host, glyph) in entries {
        validate_entry(host, glyph)?;
        if !seen.insert(host.to_ascii_lowercase()) {
            return Err(format!("Duplicate host: {host}"));
        }
    }
    Ok(())
}

pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<BTreeMap<String, HostGlyph>, D::Error>
where
    D: Deserializer<'de>,
{
    let entries = BTreeMap::<String, HostGlyph>::deserialize(deserializer)?;
    validate_map(&entries).map_err(serde::de::Error::custom)?;
    Ok(entries)
}

/// Returns the key inside a settings JSON object matching `host` ASCII-case-insensitively.
pub fn find_key_ci<'a>(entries: &'a serde_json::Map<String, Value>, host: &str) -> Option<&'a str> {
    entries
        .keys()
        .find(|key| key.eq_ignore_ascii_case(host))
        .map(String::as_str)
}
