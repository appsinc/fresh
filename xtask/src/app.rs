//! The `.app` bundle — what macOS needs before Fresh is an application.
//!
//! **Why this exists.** `cargo build -p desktop` produces a bare Mach-O at
//! `target/debug/desktop`, and running it directly is why the Dock showed a
//! blank placeholder labelled *desktop* and why a Terminal window stayed open
//! underneath it. macOS takes an application's name, icon, identifier and
//! activation policy from `Contents/Info.plist`; a loose executable has none,
//! so it gets the file name and a generic icon, and it stays a child of the
//! shell that launched it.
//!
//! Wrapping the same binary in a bundle and `open`ing it fixes all three at
//! once: the Dock reads `Fresh` and the real icon, and `open` hands the process
//! to `launchd` instead of the terminal.
//!
//! **Why not `rune-cli bundle`.** Rune's bundler does this and much more, and
//! the release workflow could install it — but it is a large `cargo install
//! --git` on every cold runner, and what we need is a directory with a plist
//! and an icon in it. `xtask` has no dependencies on purpose; this keeps that
//! true and keeps the bundle layout somewhere we can read.
//!
//! The identifier is **`ai.freshdesign.fresh`**, which is not arbitrary: D-081
//! ties the Keychain item's ACL to the signed code identity, and `just sign`
//! already passes that same string to `codesign --identifier`. Three places
//! have to agree, so the constant lives here and the others reference it.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The bundle identifier, which is also the Keychain service name (D-081).
pub(crate) const BUNDLE_ID: &str = "ai.freshdesign.fresh";
/// What the Dock, the menu bar and Finder call it.
pub(crate) const DISPLAY_NAME: &str = "Fresh";
/// The oldest macOS we claim. Rune's Metal backend is the floor here.
const MIN_MACOS: &str = "13.0";

/// **Apple's macOS icon grid.** The icon body is 824 points in a 1024-point
/// canvas, centred — the rest is margin the system expects to be there.
///
/// Shipping art that fills the canvas is not "a bigger icon", it is an icon
/// that sits wrong: Finder and the Dock lay every tile out on this grid, so a
/// full-bleed squircle renders ~24% larger than its neighbours and touches the
/// edges of its slot while they have air around them. Measured against Apple's
/// own Notes icon, whose artwork occupies 85.9% of its canvas — the extra over
/// 80.5% is its baked drop shadow, which our art does not have.
///
/// Regenerate `assets/App/Fresh-App-Grid-1024.png` from the plated art, then
/// `iconutil -c icns` it into `assets/App/Fresh.icns`.
const ICON_BODY: u32 = 824;
const ICON_CANVAS: u32 = 1024;

/// `Info.plist` for a version of the app.
///
/// Pure, so the keys can be asserted without building anything — which matters
/// because every one of them is a thing macOS reads silently and never reports
/// as missing.
pub(crate) fn info_plist(version: &str, build: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>{DISPLAY_NAME}</string>
  <key>CFBundleDisplayName</key><string>{DISPLAY_NAME}</string>
  <key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>
  <key>CFBundleExecutable</key><string>{DISPLAY_NAME}</string>
  <key>CFBundleIconFile</key><string>{DISPLAY_NAME}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{build}</string>
  <key>LSMinimumSystemVersion</key><string>{MIN_MACOS}</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
  <!-- Without this the window is rendered at 1x and upscaled, which on a
       GPU-rendered design tool is the whole product looking broken. -->
  <key>NSHighResolutionCapable</key><true/>
  <!-- A regular app: Dock tile, menu bar, Cmd-Tab. The default for a loose
       binary is an accessory process, which is the other half of why running
       `target/debug/desktop` looked wrong. -->
  <key>LSUIElement</key><false/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key><string>© Apps Inc.</string>
</dict>
</plist>
"#
    )
}

/// Entitlements for the hardened runtime.
///
/// Notarization requires the hardened runtime, and the hardened runtime
/// requires saying what the app is allowed to do.
///
/// **`team` is not optional decoration.** The keychain access group is D-081's
/// endgame — it moves the token out of the legacy file keychain, where a
/// per-item ACL makes macOS ask whenever the code identity changes, into the
/// data protection keychain, where this entitlement governs it and nobody is
/// asked. But an access group must be a *real* group: `$(AppIdentifierPrefix)`
/// is an **Xcode** build-time placeholder, and `codesign` writes it through
/// verbatim. An app signed with the literal string is signed, verifies, and
/// satisfies its designated requirement — and then `launchd` refuses to spawn
/// it with `EBADEXEC`, which surfaces as "Launch failed, error 163" and names
/// nothing.
///
/// So the group is emitted only when the Team ID is known, with the prefix
/// expanded. An ad-hoc build has no team and gets no group, which is correct:
/// it has no stable identity to attach one to either.
pub(crate) fn entitlements(team: Option<&str>) -> String {
    let group = team.map_or_else(String::new, |t| {
        format!(
            "  <key>keychain-access-groups</key>\n  <array><string>{t}.{BUNDLE_ID}</string></array>\n"
        )
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
{group}  <!-- The loopback listener D-01's sign-in binds, and the HTTPS it then
       speaks to auth.freshdesign.ai. -->
  <key>com.apple.security.network.client</key><true/>
  <key>com.apple.security.network.server</key><true/>
</dict>
</plist>
"#
    )
}

/// The Team ID inside a signing identity, e.g. `Developer ID Application: Acme (A1B2C3D4E5)`.
///
/// `None` for ad-hoc (`-`) or anything without a trailing parenthesised team,
/// which is what keeps the access group off a build that cannot carry one.
pub(crate) fn team_of(identity: &str) -> Option<&str> {
    let team = identity.rsplit_once('(')?.1.strip_suffix(')')?;
    let ok = team.len() == 10 && team.chars().all(|c| c.is_ascii_alphanumeric());
    ok.then_some(team)
}

/// Where each piece of a bundle lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) root: PathBuf,
}

impl Layout {
    pub(crate) fn new(into: &Path) -> Self {
        Self {
            root: into.join(format!("{DISPLAY_NAME}.app")),
        }
    }
    pub(crate) fn contents(&self) -> PathBuf {
        self.root.join("Contents")
    }
    pub(crate) fn executable(&self) -> PathBuf {
        self.contents().join("MacOS").join(DISPLAY_NAME)
    }
    pub(crate) fn icon(&self) -> PathBuf {
        self.contents()
            .join("Resources")
            .join(format!("{DISPLAY_NAME}.icns"))
    }
    pub(crate) fn plist(&self) -> PathBuf {
        self.contents().join("Info.plist")
    }
}

/// Assemble `Fresh.app` around an already-built binary.
pub(crate) fn assemble(
    binary: &Path,
    icns: &Path,
    into: &Path,
    version: &str,
) -> Result<Layout, String> {
    if !binary.is_file() {
        return Err(format!("no binary at {}", binary.display()));
    }
    if !icns.is_file() {
        return Err(format!(
            "no icon at {} — the Dock placeholder is what a missing icns looks like",
            icns.display()
        ));
    }
    let layout = Layout::new(into);
    let _ = std::fs::remove_dir_all(&layout.root);
    for dir in [
        layout.contents().join("MacOS"),
        layout.contents().join("Resources"),
    ] {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    }

    std::fs::copy(binary, layout.executable())
        .map_err(|e| format!("could not copy the binary: {e}"))?;
    std::fs::copy(icns, layout.icon()).map_err(|e| format!("could not copy the icon: {e}"))?;
    std::fs::write(layout.plist(), info_plist(version, version))
        .map_err(|e| format!("could not write Info.plist: {e}"))?;
    Ok(layout)
}

/// Sign the bundle, with the hardened runtime when a real identity is given.
///
/// An **ad-hoc** signature (`-`) is what a developer without a Developer ID
/// gets. It is enough for the app to run locally and nothing else: it cannot be
/// notarized, and the Keychain will still ask on every relink, because an
/// ad-hoc identity is a cdhash that changes every build (D-081).
pub(crate) fn sign(layout: &Layout, identity: &str, entitlements_at: &Path) -> Result<(), String> {
    let hardened = identity != "-";
    let mut args: Vec<String> = vec![
        "--force".into(),
        "--sign".into(),
        identity.into(),
        "--identifier".into(),
        BUNDLE_ID.into(),
    ];
    if hardened {
        args.extend([
            "--options".into(),
            "runtime".into(),
            "--timestamp".into(),
            "--entitlements".into(),
            entitlements_at.display().to_string(),
        ]);
    }
    args.push(layout.root.display().to_string());

    let out = Command::new("codesign")
        .args(&args)
        .output()
        .map_err(|e| format!("could not run codesign: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "codesign failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;

// ---------------------------------------------------------------------------
// The command.
// ---------------------------------------------------------------------------

/// `cargo xtask app [--release] [--sign <identity>] [--open]`.
pub(crate) fn run(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;

    let has = |f: &str| args.iter().any(|a| a == f);
    let flag = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    let root = crate::repo_root();
    let profile = if has("--release") { "release" } else { "debug" };

    let mut build = Command::new("cargo");
    build.current_dir(&root).args(["build", "-p", "desktop"]);
    if profile == "release" {
        build.arg("--release");
    }
    match build.status() {
        Ok(s) if s.success() => {}
        Ok(s) => return exit_from(s.code()),
        Err(e) => {
            eprintln!("could not run cargo build: {e}");
            return ExitCode::FAILURE;
        }
    }

    let version = std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|t| {
            let (_, rest) = t.split_once("[workspace.package]")?;
            rest.lines()
                .find_map(|l| l.trim().strip_prefix("version = "))
                .map(|v| v.trim().trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| "0.0.0".to_owned());

    let out = root.join("target").join(profile);
    let layout = match assemble(
        &out.join("desktop"),
        &root.join("assets/App/Fresh.icns"),
        &out,
        &version,
    ) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    // Written beside the bundle rather than committed: it is generated from
    // the same constant the plist uses, so two files cannot drift.
    // `-` is ad-hoc: enough to run, not enough to notarize, and a new cdhash
    // every build so the Keychain keeps asking (D-081).
    let identity = flag("--sign").unwrap_or_else(|| "-".to_owned());

    // Written beside the bundle rather than committed: it is generated from
    // the same constant the plist uses, so two files cannot drift.
    let ents = out.join("entitlements.plist");
    if let Err(e) = std::fs::write(&ents, entitlements(team_of(&identity))) {
        eprintln!("could not write entitlements: {e}");
        return ExitCode::FAILURE;
    }

    if let Err(e) = sign(&layout, &identity, &ents) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    println!("{}", layout.root.display());

    if has("--open") {
        // `open`, never the executable directly. This is what hands the process
        // to launchd instead of leaving it a child of the shell — which is why
        // a Terminal window used to sit under the app until it quit.
        match Command::new("open").arg(&layout.root).status() {
            Ok(s) if s.success() => {}
            Ok(s) => return exit_from(s.code()),
            Err(e) => {
                eprintln!("could not run open: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn exit_from(code: Option<i32>) -> std::process::ExitCode {
    std::process::ExitCode::from(u8::try_from(code.unwrap_or(1)).unwrap_or(1))
}

/// **The icon source is the grid canvas — and only that.**
///
/// **What this does not check: the margin.** Reading the alpha channel needs a
/// zlib inflate, which would mean a PNG decoder in `xtask` for one assertion,
/// so full-bleed art at 1024x1024 passes this check. That was verified by
/// swapping it in, rather than assumed — a guardrail whose coverage nobody
/// probed is how the last two icon defects shipped.
///
/// The margin is held by `ICON_BODY` and by the committed source, and was
/// confirmed by measuring against Apple's own Notes icon. If this file gains a
/// decoder for another reason, assert the alpha bounding box here.
pub(crate) fn check_icon_grid(root: &Path) -> Result<(), Vec<String>> {
    let png = root.join("assets/App/Fresh-App-Grid-1024.png");
    let bytes = match std::fs::read(&png) {
        Ok(b) => b,
        Err(e) => {
            return Err(vec![format!(
                "assets/App/Fresh-App-Grid-1024.png: {e} — the icon's gridded source \
                 is what proves it is not full-bleed"
            )]);
        }
    };
    if bytes.len() < 24 || &bytes[1..4] != b"PNG" {
        return Err(vec![
            "assets/App/Fresh-App-Grid-1024.png is not a PNG".into(),
        ]);
    }
    // PNG: an 8-byte signature, then IHDR's length and type, then the size.
    let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if (w, h) != (ICON_CANVAS, ICON_CANVAS) {
        return Err(vec![format!(
            "the icon source is {w}x{h}, not {ICON_CANVAS}x{ICON_CANVAS} — the \
             {ICON_BODY}pt body would land at the wrong scale"
        )]);
    }

    let icns = root.join("assets/App/Fresh.icns");
    match std::fs::read(&icns) {
        Ok(b) if b.len() > 4 && &b[..4] == b"icns" => Ok(()),
        Ok(_) => Err(vec![
            "assets/App/Fresh.icns is not an icon family file".into(),
        ]),
        Err(e) => Err(vec![format!("assets/App/Fresh.icns: {e}")]),
    }
}
