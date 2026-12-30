use std::fs;
use std::path::PathBuf;

fn strip_comments(source: &str) -> Result<String, String> {
    let mut output = String::new();
    let mut rest = source;
    let mut in_comment = false;
    while let Some(index) = rest.find(if in_comment { "-#" } else { "#-" }) {
        if in_comment {
            rest = &rest[index + 2..];
            in_comment = false;
        } else {
            output.push_str(&rest[..index]);
            rest = &rest[index + 2..];
            in_comment = true;
        }
    }
    if in_comment {
        return Err("unterminated comment".into());
    }
    output.push_str(rest);
    Ok(output)
}

fn parse_version(source: &str) -> Result<String, String> {
    let source = strip_comments(source)?;
    let mut version = None;
    let mut inside = false;
    for line in source.lines() {
        let line = line.trim();
        if !inside {
            let Some(rest) = line.strip_prefix("version") else {
                continue;
            };
            let Some(rest) = rest.trim_start().strip_prefix('{') else {
                return Err("expected `version {`".into());
            };
            if version.is_some() {
                return Err("version defined more than once".into());
            }
            inside = true;
            let body = match rest.split_once('}') {
                Some((body, _)) => {
                    inside = false;
                    body
                }
                None => rest,
            };
            if !body.trim().is_empty() {
                version = Some(normalize(body)?);
            }
            continue;
        }
        let (body, closed) = match line.split_once('}') {
            Some((body, _)) => (body, true),
            None => (line, false),
        };
        if !body.trim().is_empty() {
            if version.is_some() {
                return Err("version has multiple values".into());
            }
            version = Some(normalize(body)?);
        }
        if closed {
            inside = false;
        }
    }
    if inside {
        return Err("unclosed `version` block".into());
    }
    version.ok_or_else(|| "missing version value".into())
}

fn normalize(raw: &str) -> Result<String, String> {
    let value = raw.trim();
    let value = if value.len() >= 2 {
        let bytes = value.as_bytes();
        match (bytes[0], bytes[bytes.len() - 1]) {
            (b'"', b'"') | (b'\'', b'\'') | (b'`', b'`') => &value[1..value.len() - 1],
            _ => value,
        }
    } else {
        value
    };
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return Err(format!("invalid version value: {raw:?}"));
    }
    Ok(value.to_owned())
}

fn main() {
    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set"));
    let path = manifest
        .parent()
        .expect("tools manifest has parent")
        .join("version.dotfile");
    println!("cargo:rerun-if-changed={}", path.display());
    let source = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let version =
        parse_version(&source).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    println!("cargo:rustc-env=DOT_TERM_VERSION={version}");
    println!(
        "cargo:rustc-env=DOT_TERM_TARGET={}",
        std::env::var("TARGET").unwrap()
    );
}
