//! What the bundle has to carry.
//!
//! Every key asserted here is one macOS reads **silently**: a missing or wrong
//! value is never an error, it is a blank icon, a window rendered at 1x, or a
//! Keychain prompt on every launch. There is nothing to catch at runtime, so it
//! is caught here.

use super::{BUNDLE_ID, DISPLAY_NAME, Layout, assemble, entitlements, info_plist, team_of};
use std::path::Path;

/// **The regression this file was written for.**
///
/// `just desktop` ran `target/debug/desktop` — a loose Mach-O. The Dock showed
/// a blank placeholder labelled *desktop* and the launching Terminal stayed
/// open beneath the window. Both come from the same absence: no `Info.plist`,
/// so no name, no icon and no activation policy.
#[test]
fn the_plist_is_what_names_the_app_and_gives_it_an_icon() {
    let plist = info_plist("0.1.0", "0.1.0");
    for (key, value) in [
        ("CFBundleName", DISPLAY_NAME),
        ("CFBundleDisplayName", DISPLAY_NAME),
        ("CFBundleExecutable", DISPLAY_NAME),
        // Without the extension — `Fresh`, not `Fresh.icns`. With it, macOS
        // looks for `Fresh.icns.icns` and silently shows the placeholder.
        ("CFBundleIconFile", DISPLAY_NAME),
        ("CFBundleIdentifier", BUNDLE_ID),
        ("CFBundlePackageType", "APPL"),
    ] {
        assert!(
            plist.contains(&format!("<key>{key}</key><string>{value}</string>")),
            "{key} must be {value}:\n{plist}"
        );
    }
    assert!(
        !plist.contains("Fresh.icns</string>"),
        "the icon key takes the stem, not the filename"
    );
}

/// A design tool rendered at 1x and upscaled is the product looking broken.
#[test]
fn the_bundle_asks_for_retina_and_a_dock_tile() {
    let plist = info_plist("0.1.0", "0.1.0");
    assert!(plist.contains("<key>NSHighResolutionCapable</key><true/>"));
    // An accessory process has no Dock tile and no Cmd-Tab entry, which is the
    // other half of what a loose binary gets.
    assert!(plist.contains("<key>LSUIElement</key><false/>"));
}

/// The version reaches both of the keys that show it.
///
/// Finder reads `CFBundleShortVersionString` and the updater compares
/// `CFBundleVersion`; shipping one and not the other means an app that says it
/// is up to date and is not.
#[test]
fn the_version_reaches_both_keys() {
    let plist = info_plist("0.4.0-pre.2", "0.4.0-pre.2");
    assert!(plist.contains("<key>CFBundleShortVersionString</key><string>0.4.0-pre.2</string>"));
    assert!(plist.contains("<key>CFBundleVersion</key><string>0.4.0-pre.2</string>"));
}

/// **The identifier is load-bearing, in three places at once.**
///
/// D-081: the Keychain item's ACL names the signed code identity, `just sign`
/// passes this exact string to `codesign --identifier`, and the entitlement
/// below scopes the access group to it. If the bundle disagrees with either of
/// the others, the Keychain starts asking for a password on every launch and
/// nothing says why.
#[test]
fn the_identifier_is_the_one_the_keychain_knows() {
    assert_eq!(BUNDLE_ID, "ai.freshdesign.fresh");
    assert!(info_plist("1.0.0", "1.0.0").contains(BUNDLE_ID));
    assert!(
        entitlements(Some("A1B2C3D4E5")).contains(&format!("A1B2C3D4E5.{BUNDLE_ID}")),
        "the access group is scoped to this app under the signing team"
    );
}

/// **Regression: `$(AppIdentifierPrefix)` is an Xcode placeholder.**
///
/// `codesign` writes it through verbatim, producing an access group that is a
/// literal dollar sign. The bundle still signs, still verifies and still
/// satisfies its designated requirement — and `launchd` then refuses to spawn
/// it with `EBADEXEC`, surfaced as "Launch failed … Code=163", which names
/// neither the entitlement nor the placeholder.
#[test]
fn the_access_group_is_never_an_unexpanded_placeholder() {
    for team in [None, Some("A1B2C3D4E5")] {
        let e = entitlements(team);
        assert!(
            !e.contains("AppIdentifierPrefix"),
            "an Xcode placeholder reached codesign: {e}"
        );
        assert!(!e.contains('$'), "no unexpanded variables: {e}");
    }
}

/// An ad-hoc build carries no access group, because it has no team to scope one to.
#[test]
fn an_adhoc_build_gets_no_keychain_group() {
    let e = entitlements(None);
    assert!(!e.contains("keychain-access-groups"), "{e}");
    // The network entitlements are still needed: sign-in binds a loopback
    // listener and then talks to auth.freshdesign.ai.
    assert!(e.contains("com.apple.security.network.client"));
}

/// The team is read out of the identity string, and only when it is really one.
#[test]
fn the_team_comes_from_the_signing_identity() {
    assert_eq!(
        team_of("Developer ID Application: Apps Inc (A1B2C3D4E5)"),
        Some("A1B2C3D4E5")
    );
    // Ad-hoc, and shapes that are not a team, must not produce one.
    for not in [
        "-",
        "Developer ID Application: Apps Inc",
        "Apps Inc (short)",
        "x ()",
    ] {
        assert_eq!(team_of(not), None, "{not:?}");
    }
}

/// Notarization requires the hardened runtime, which requires entitlements.
#[test]
fn the_entitlements_cover_what_sign_in_does() {
    let e = entitlements(Some("A1B2C3D4E5"));
    // D-01 binds an ephemeral loopback listener and then talks to
    // auth.freshdesign.ai; the hardened runtime blocks both without these.
    assert!(e.contains("com.apple.security.network.client"));
    assert!(e.contains("com.apple.security.network.server"));
    assert!(e.contains("keychain-access-groups"));
}

/// The layout is the one `open` and `codesign` expect.
#[test]
fn the_layout_is_a_real_bundle() {
    let l = Layout::new(Path::new("/tmp/out"));
    assert_eq!(l.root, Path::new("/tmp/out/Fresh.app"));
    assert_eq!(
        l.executable(),
        Path::new("/tmp/out/Fresh.app/Contents/MacOS/Fresh")
    );
    assert_eq!(
        l.plist(),
        Path::new("/tmp/out/Fresh.app/Contents/Info.plist")
    );
    assert_eq!(
        l.icon(),
        Path::new("/tmp/out/Fresh.app/Contents/Resources/Fresh.icns")
    );
}

/// A missing icon fails loudly rather than shipping the placeholder.
///
/// The blank Dock tile is exactly what a missing `.icns` looks like, and it
/// looks identical to "we forgot to design one".
#[test]
fn a_missing_icon_is_an_error_not_a_placeholder() {
    let tmp = std::env::temp_dir().join("fresh-xtask-app-test");
    let _ = std::fs::create_dir_all(&tmp);
    let bin = tmp.join("desktop");
    std::fs::write(&bin, b"#!/bin/sh\n").expect("writable");

    let err = assemble(&bin, &tmp.join("nope.icns"), &tmp, "0.1.0")
        .expect_err("a missing icon must fail");
    assert!(err.contains("no icon at"), "{err}");

    let err = assemble(&tmp.join("nope"), &tmp.join("nope.icns"), &tmp, "0.1.0")
        .expect_err("a missing binary must fail");
    assert!(err.contains("no binary at"), "{err}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The real icon is committed where the bundler looks for it.
#[test]
fn the_shipped_icon_exists() {
    let icns = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits one level below the root")
        .join("assets/App/Fresh.icns");
    assert!(icns.is_file(), "missing {}", icns.display());

    // An `.icns` begins with the magic `icns`. A PNG renamed to `.icns` is
    // accepted by the copy and shows as a placeholder.
    let head = std::fs::read(&icns).expect("readable");
    assert_eq!(&head[..4], b"icns", "not an icon family file");

    // **The plated art, not the transparent one.** `Fresh-Glow-macOS.icns` was
    // built from `assets/Transparent/`, so in the Dock it is a bare mark
    // floating where every neighbouring app is a squircle. The icon a Mac app
    // wears is the one on the brand's own plate.
    //
    // A 1024 member is what proves the full family is present: an icns built
    // from a small source still opens, and shows blurred at Dock size.
    assert!(
        head.len() > 200_000,
        "the icon family looks short at {} bytes — is every size in it?",
        head.len()
    );
}

/// **The icon sits on Apple's grid, with margin.**
///
/// The second defect in this file's subject: the first shipped `.icns` was
/// built from *transparent* art, so the Dock showed a bare mark among
/// squircles. The replacement was plated but **full-bleed** — 100% of its
/// canvas — so in Finder it rendered larger than every neighbour and touched
/// the edges of its 128pt slot while the Applications folder beside it had air
/// around it. Both looked fine in isolation and wrong in a row.
#[test]
fn the_icon_leaves_the_margin_the_grid_expects() {
    use super::{ICON_BODY, ICON_CANVAS};
    assert_eq!(ICON_CANVAS, 1024);
    assert_eq!(ICON_BODY, 824, "Apple's macOS icon body size");

    // Centred: the margin divides evenly, or the art is off by half a pixel at
    // every size the family is resampled to.
    assert_eq!(
        (ICON_CANVAS - ICON_BODY) % 2,
        0,
        "the margin must halve evenly"
    );

    let pct = 100.0 * f64::from(ICON_BODY) / f64::from(ICON_CANVAS);
    assert!(
        (80.0..=86.0).contains(&pct),
        "the body is {pct:.1}% of the canvas — full-bleed art reads as a \
         different size from every icon beside it"
    );
}

/// The gridded source is committed at the canvas size, beside the `.icns`.
///
/// The `.icns` is a container and says nothing about margin on its own, so the
/// source it was built from is what a reviewer can actually check.
#[test]
fn the_gridded_source_is_committed() {
    let png = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits one level below the root")
        .join("assets/App/Fresh-App-Grid-1024.png");
    assert!(png.is_file(), "missing {}", png.display());
    let bytes = std::fs::read(&png).expect("readable");
    assert_eq!(&bytes[1..4], b"PNG", "not a PNG");
    // PNG: 8-byte signature, then IHDR's length+type, then width/height.
    let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    assert_eq!((w, h), (super::ICON_CANVAS, super::ICON_CANVAS));
}
