//! What the disk image has to keep being true.
//!
//! The assembler shells out to `hdiutil`, `tiffutil`, `osascript` and `cp`,
//! none of which exist on the Linux runner `ci.yml` uses — so what is tested
//! here is every part that is a *decision* rather than an invocation: the
//! geometry, the arguments, and the alias that is the whole reason the file
//! exists. Running it end to end needs a Mac, and the release workflow is where
//! that happens.

use super::{APP_AT, APPLICATIONS_AT, ICON_SIZE, Plan, WINDOW};
use std::path::{Path, PathBuf};

fn plan() -> Plan {
    Plan {
        app: PathBuf::from("/tmp/out/Fresh.app"),
        volume: "Fresh".into(),
        background: PathBuf::from("assets/Installer/dmg-background.png"),
        out: PathBuf::from("/tmp/out/Fresh.dmg"),
        ds_store: None,
        emit_ds_store: None,
    }
}

/// **The icon positions are the artwork's.**
///
/// `assets/Installer/dmg-background.png` is drawn around these coordinates:
/// the selection handles frame an icon at `APP_AT`, the redline measures the
/// gap to `APPLICATIONS_AT`, and the `176` on that badge is the distance
/// between the two bounding boxes. Move an icon and the background becomes a
/// picture of a layout that no longer exists.
#[test]
fn the_geometry_matches_the_artwork() {
    assert_eq!(WINDOW, (640, 400), "the artboard size");
    assert_eq!(ICON_SIZE, 128);
    assert_eq!(APP_AT, (168, 130));
    assert_eq!(APPLICATIONS_AT, (472, 130));

    // The redline badge reads 176, which is the gap between the two 128px
    // bounding boxes. If this ever fails, the artwork is lying.
    let gap = APPLICATIONS_AT.0 - APP_AT.0 - ICON_SIZE as i32;
    assert_eq!(gap, 176, "the number printed on the background");
}

/// The window is tall enough for the whole background.
///
/// Finder's `bounds` includes the title bar and the content area does not, so a
/// window asked for exactly 400 points shows 372 of a 400-point image and crops
/// the caption off the bottom. That is a unit mistake that looks like a design
/// mistake.
#[test]
fn the_window_allows_for_the_title_bar() {
    let script = plan().applescript("Fresh");
    let bounds = script
        .lines()
        .find(|l| l.contains("bounds of container window"))
        .expect("the script sets bounds");

    let (w, h) = WINDOW;
    assert!(
        bounds.contains(&format!("{}", 200 + w)),
        "right edge is left + width: {bounds}"
    );
    assert!(
        !bounds.contains(&format!("{}}}", 140 + h)),
        "the bottom must exceed top + height, or the background is cropped: {bounds}"
    );
}

/// The script names the real bundle, not a hardcoded one.
#[test]
fn the_script_positions_the_actual_app() {
    let mut p = plan();
    p.app = PathBuf::from("/build/Fresh Nightly.app");
    let script = p.applescript("Fresh");
    assert!(
        script.contains(r#"set position of item "Fresh Nightly.app""#),
        "{script}"
    );
    assert!(script.contains(r#"set position of item "Applications""#));
    assert!(script.contains(r#"tell disk "Fresh""#), "names the volume");
}

/// The background is referenced as a Finder path, not a POSIX one.
///
/// `set background picture ... to file "a/b"` fails silently — Finder wants
/// colon-separated HFS paths, and the failure mode is a plain white window
/// rather than an error.
#[test]
fn the_background_is_an_hfs_path() {
    let script = plan().applescript("Fresh");
    assert!(
        script.contains(r#"file ".background:background.tiff""#),
        "{script}"
    );
    assert!(!script.contains(".background/background"), "not POSIX");
}

/// The read-write image is HFS+, because the layout lives in a `.DS_Store`.
#[test]
fn the_staging_image_can_carry_a_layout() {
    let args = plan().create_args(Path::new("/tmp/stage"), Path::new("/tmp/rw.dmg"));
    assert!(args.contains(&"HFS+".to_owned()), "{args:?}");
    assert!(args.contains(&"UDRW".to_owned()), "writable: {args:?}");
    assert!(args.contains(&"Fresh".to_owned()), "volume name: {args:?}");
    assert!(args.contains(&"-ov".to_owned()), "overwrite a stale run");
}

/// The shipped image is compressed and read-only.
#[test]
fn the_shipped_image_is_compressed() {
    let args = plan().convert_args(Path::new("/tmp/rw.dmg"));
    assert!(args.contains(&"UDZO".to_owned()), "{args:?}");
    assert!(args.contains(&"zlib-level=9".to_owned()), "{args:?}");
    assert!(
        args.contains(&"/tmp/out/Fresh.dmg".to_owned()),
        "writes to the plan's output: {args:?}"
    );
}

/// The retina twin is found by Apple's naming convention, not by guessing.
#[test]
fn the_two_x_background_sits_beside_the_one_x() {
    let p = plan();
    assert_eq!(
        p.background_2x(),
        PathBuf::from("assets/Installer/dmg-background@2x.png")
    );
}

/// Both backgrounds are committed, at exactly 1:2.
///
/// `tiffutil -cathidpicheck` rejects a mismatched pair at build time, which is
/// the right moment — but only if both files are there to be checked. This
/// catches a missing or wrongly-scaled export before a release run does.
#[test]
fn the_committed_backgrounds_are_a_retina_pair() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits one level below the root");
    let one = root.join("assets/Installer/dmg-background.png");
    let two = root.join("assets/Installer/dmg-background@2x.png");
    assert!(one.is_file(), "missing {}", one.display());
    assert!(two.is_file(), "missing {}", two.display());

    let size = |p: &Path| -> (u32, u32) {
        let bytes = std::fs::read(p).expect("readable");
        // PNG: an 8-byte signature, then IHDR's length+type, then width/height.
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        (w, h)
    };
    assert_eq!(size(&one), WINDOW, "the 1x is the window size");
    assert_eq!(
        size(&two),
        (WINDOW.0 * 2, WINDOW.1 * 2),
        "the 2x is exactly twice it"
    );
}

/// Read every `Iloc` (icon location) record out of a `.DS_Store`.
///
/// A record is `len(u32) name(UTF-16BE) structId(4cc) dataType(4cc) value`, and
/// an `Iloc` value is a 16-byte blob whose first two big-endian words are x and
/// y. Scanning for the marker is enough: a full B-tree walk would test the
/// parser rather than the layout.
fn icon_positions(bytes: &[u8]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(at) = bytes[i..].windows(4).position(|w| w == b"Iloc") {
        let at = i + at;
        if bytes.get(at + 4..at + 8) == Some(b"blob")
            && let (Some(x), Some(y)) = (bytes.get(at + 12..at + 16), bytes.get(at + 16..at + 20))
        {
            out.push((
                u32::from_be_bytes(x.try_into().unwrap()),
                u32::from_be_bytes(y.try_into().unwrap()),
            ));
        }
        i = at + 4;
    }
    out.sort_unstable();
    out
}

/// **The committed layout still matches the constants and the artwork.**
///
/// A headless runner has no Finder session, so it cannot lay a volume out —
/// `assets/Installer/dmg.DS_Store` is the layout, produced once on a Mac and
/// copied in by every release. The risk that creates is a silent one: move an
/// icon in `dmg.rs`, and the background art and the shipped layout go on
/// agreeing with each other while both disagree with the code.
///
/// Regenerate with:
/// `cargo xtask dmg --app <app> --relayout --emit-ds-store assets/Installer/dmg.DS_Store`
#[test]
fn the_committed_layout_matches_the_geometry() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits one level below the root")
        .join("assets/Installer/dmg.DS_Store");
    assert!(
        path.is_file(),
        "missing {} — every headless release depends on it",
        path.display()
    );
    let bytes = std::fs::read(&path).expect("readable");
    assert_eq!(&bytes[4..8], b"Bud1", "not a .DS_Store");

    let mut want = [
        (APP_AT.0 as u32, APP_AT.1 as u32),
        (APPLICATIONS_AT.0 as u32, APPLICATIONS_AT.1 as u32),
    ];
    want.sort_unstable();
    assert_eq!(
        icon_positions(&bytes),
        want,
        "the committed layout disagrees with dmg.rs — regenerate it"
    );

    // The window settings and icon-view options, which carry the bounds, the
    // icon size and the background picture. Without `icvp` the volume opens
    // with a plain white background and the artwork never appears.
    for record in [b"bwsp", b"icvp"] {
        assert!(
            bytes.windows(4).any(|w| w == record),
            "{} has no {} record",
            path.display(),
            std::str::from_utf8(record).unwrap()
        );
    }

    // Both items are named in it, so neither was dropped by a partial run.
    for name in ["Fresh.app", "Applications"] {
        let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert!(
            bytes.windows(utf16.len()).any(|w| w == utf16),
            "{name} is not in the layout"
        );
    }
}
