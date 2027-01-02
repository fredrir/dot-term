//! MacOS code signing with a rebuild-stable identity when a Developer ID is in the keychain,
//! and notarization.

use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};

use crate::process::CommandSpec;
use crate::state::Context;

pub const ENTITLEMENTS: &str = "ci/macos-entitlement.plist";
const DEVELOPER_ID: &str = "Developer ID Application: ";
const BUNDLE_IDENTIFIER: &str = "com.github.wez.wezterm";
const MAIN_EXECUTABLE: &str = "dot-term-gui";
const AD_HOC: &str = "-";

#[derive(Clone, Copy)]
pub struct Notary<'a> {
    pub profile: &'a str,
    pub keychain: Option<&'a Path>,
}

struct Identity {
    hash: String,
    name: String,
}

pub fn sign_app(ctx: &Context, app: &Path, entitlements: &Path, timestamp: bool) -> Result<()> {
    let listing = ctx.runner.capture(
        CommandSpec::new("security")
            .args(["find-identity", "-v", "-p", "codesigning"])
            .cwd(&ctx.root),
    )?;
    let identity = developer_id(&listing)?;
    ensure!(
        identity.is_some() || !timestamp,
        "no Developer ID identity in the keychain"
    );
    let mut codesign = CommandSpec::new("codesign")
        .args(["--force", "--sign"])
        .cwd(&ctx.root);
    codesign = match &identity {
        Some(identity) => codesign
            .arg(&identity.hash)
            .args(["--options", "runtime", "--entitlements"])
            .arg(entitlements),
        None => {
            eprintln!("sign: no Developer ID identity in the keychain; signing ad-hoc");
            codesign.arg(AD_HOC)
        }
    };
    codesign = codesign.arg(if timestamp {
        "--timestamp"
    } else {
        "--timestamp=none"
    });
    ctx.runner.metadata(
        "signing_identity",
        &json!(
            identity
                .as_ref()
                .map_or("ad-hoc", |identity| identity.name.as_str())
        ),
    )?;

    let mut helpers = fs::read_dir(app.join("Contents/MacOS"))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    helpers.sort();
    for helper in helpers
        .iter()
        .filter(|path| path.file_name() != Some(MAIN_EXECUTABLE.as_ref()))
    {
        let name = helper.file_name().unwrap_or_default().to_string_lossy();
        ctx.runner.run(
            codesign
                .clone()
                .arg("--identifier")
                .arg(format!("{BUNDLE_IDENTIFIER}.{name}"))
                .arg(helper),
        )?;
    }
    ctx.runner.run(codesign.arg(app))?;
    ctx.runner.run(
        CommandSpec::new("codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app)
            .cwd(&ctx.root),
    )
}

pub fn notarize(ctx: &Context, app: &Path, notary: Notary) -> Result<()> {
    let staging = tempfile::tempdir()?;
    let archive = staging.path().join("DotTerm.zip");
    ctx.runner.run(
        CommandSpec::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(&archive)
            .cwd(&ctx.root),
    )?;
    let submission: Value = serde_json::from_str(&ctx.runner.capture(
        notarytool(ctx, "submit", notary).arg(&archive).args([
            "--wait",
            "--timeout",
            "1h",
            "--output-format",
            "json",
        ]),
    )?)?;
    ctx.runner.metadata("notarization", &submission)?;
    if submission["status"] != "Accepted" {
        let id = submission["id"].as_str().context("submission ID missing")?;
        let log = ctx.runner.capture(notarytool(ctx, "log", notary).arg(id))?;
        bail!("notarization {}: {log}", submission["status"]);
    }
    ctx.runner.run(stapler(ctx, "staple", app))?;
    verify_ticket(ctx, app)
}

pub fn verify_ticket(ctx: &Context, app: &Path) -> Result<()> {
    ctx.runner.run(stapler(ctx, "validate", app))
}

fn notarytool(ctx: &Context, operation: &str, notary: Notary) -> CommandSpec {
    let command = CommandSpec::new("xcrun")
        .args(["notarytool", operation, "--keychain-profile"])
        .arg(notary.profile)
        .cwd(&ctx.root);
    match notary.keychain {
        Some(keychain) => command.arg("--keychain").arg(keychain),
        None => command,
    }
}

fn stapler(ctx: &Context, operation: &str, app: &Path) -> CommandSpec {
    CommandSpec::new("xcrun")
        .args(["stapler", operation])
        .arg(app)
        .cwd(&ctx.root)
}

fn developer_id(listing: &str) -> Result<Option<Identity>> {
    let identities: Vec<Identity> = listing
        .lines()
        .filter_map(parse_identity)
        .filter(|identity| identity.name.starts_with(DEVELOPER_ID))
        .collect();
    let mut names: Vec<&str> = identities
        .iter()
        .map(|identity| identity.name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    if names.len() > 1 {
        bail!(
            "multiple Developer ID identities in the keychain: {}; keep only one",
            names.join(", ")
        );
    }
    Ok(identities.into_iter().next())
}

fn parse_identity(line: &str) -> Option<Identity> {
    let (_, rest) = line.trim().split_once(") ")?;
    let (hash, quoted) = rest.split_once(' ')?;
    let name = quoted.strip_prefix('"')?.strip_suffix('"')?;
    Some(Identity {
        hash: hash.into(),
        name: name.into(),
    })
}
