//! The disk image a person actually downloads.
//!
//! **Why this exists rather than `rune-cli bundle --format dmg`.** Rune's
//! bundler is what builds, signs, notarizes and staples the `.app`, and this
//! does none of that. What it does is the one thing Rune's DMG step does not:
//! its image is `hdiutil create -srcfolder <app>`, a bare volume containing the
//! application and nothing else — **no `/Applications` symlink**.
//!
//! That omission is not cosmetic. A quarantined app launched from a mounted
//! disk image runs under **Gatekeeper path randomization**, from a read-only
//! `/private/var/folders/…/AppTranslocation/<uuid>/d/` path. The user who
//! double-clicks Fresh inside the image instead of dragging it out gets an app
//! that cannot update itself — `rune-update` replaces the bundle in place, and
//! a translocated bundle is on a read-only mount — and that disappears when
//! they eject. Moving it in Finder is what clears translocation, so the alias
//! is the mechanism, and the window layout is what makes the alias obvious.
//!
//! This is app-side work, not a Rune fork (D-007): the seam we need is a folder
//! with a symlink in it, which no framework has to know about.
//!
//! # Why the layout is scripted through Finder
//!
//! A DMG's window geometry, icon positions and background live in the volume's
//! `.DS_Store`, which has no public writer. Every tool that styles a disk image
//! — `create-dmg` included — drives Finder with AppleScript and lets Finder
//! write the file. The alternative is to commit a `.DS_Store` built once by
//! hand; [`Plan::ds_store`] supports that for runners where Finder scripting is
//! unavailable, and the workflow says which it used.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where Finder puts things in the window, in points.
///
/// **These are load-bearing.** The background art is drawn around them: the
/// labels Finder renders under each icon land inside the measured region of
/// `assets/Installer/dmg-background.png`, and moving an icon moves its label
/// out of it. `docs/specs/0013-design-conventions.md` records the frame.
pub(crate) const WINDOW: (u32, u32) = (640, 400);
pub(crate) const ICON_SIZE: u32 = 128;
pub(crate) const APP_AT: (i32, i32) = (168, 130);
pub(crate) const APPLICATIONS_AT: (i32, i32) = (472, 130);

/// Finder's title bar, which `bounds` includes and the content area does not.
///
/// Without it the window is 28 points shorter than the artwork and the bottom
/// of the background is cropped — which looks like a design mistake and is a
/// unit mistake.
const TITLE_BAR: u32 = 28;

/// Everything the assembler needs, resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The signed, notarized, stapled `.app`.
    pub(crate) app: PathBuf,
    /// Volume name, which is also what Finder shows in the title bar.
    pub(crate) volume: String,
    /// The 1x background. Its `@2x` twin is found beside it.
    pub(crate) background: PathBuf,
    /// Where the finished image goes.
    pub(crate) out: PathBuf,
    /// A `.DS_Store` to copy in instead of scripting Finder.
    pub(crate) ds_store: Option<PathBuf>,
    /// Copy the laid-out volume's `.DS_Store` back out to here.
    ///
    /// How the committed layout is produced: run once on a Mac with a Finder
    /// session, keep the file, and every headless run after that copies it in.
    pub(crate) emit_ds_store: Option<PathBuf>,
}

impl Plan {
    /// The app's basename as Finder will show it, e.g. `Fresh.app`.
    fn app_name(&self) -> String {
        self.app
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Fresh.app".to_owned())
    }

    /// The AppleScript that lays the window out.
    ///
    /// Pure, so the geometry can be asserted without a Mac, a mounted volume or
    /// a window server — which is the only way this is testable at all.
    pub(crate) fn applescript(&self, volume: &str) -> String {
        let (w, h) = WINDOW;
        let (ax, ay) = APP_AT;
        let (dx, dy) = APPLICATIONS_AT;
        let app = self.app_name();
        format!(
            r#"tell application "Finder"
  tell disk "{volume}"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set statusbar visible of container window to false
    set the bounds of container window to {{200, 140, {right}, {bottom}}}
    set opts to the icon view options of container window
    set arrangement of opts to not arranged
    set icon size of opts to {ICON_SIZE}
    set text size of opts to 13
    set background picture of opts to file ".background:background.tiff"
    set position of item "{app}" of container window to {{{ax}, {ay}}}
    set position of item "Applications" of container window to {{{dx}, {dy}}}
    close
    open
    update without registering applications
    delay 2
  end tell
end tell
"#,
            right = 200 + w,
            bottom = 140 + h + TITLE_BAR,
        )
    }

    /// `hdiutil create` for the read-write staging image.
    pub(crate) fn create_args(&self, staging: &Path, rw: &Path) -> Vec<String> {
        vec![
            "create".into(),
            "-srcfolder".into(),
            staging.display().to_string(),
            "-volname".into(),
            self.volume.clone(),
            // HFS+, because Finder's icon-view attributes are stored in a
            // `.DS_Store` the volume must be able to carry and APFS images are
            // read-only until converted.
            "-fs".into(),
            "HFS+".into(),
            "-format".into(),
            "UDRW".into(),
            "-ov".into(),
            rw.display().to_string(),
        ]
    }

    /// `hdiutil convert` for the compressed image we ship.
    pub(crate) fn convert_args(&self, rw: &Path) -> Vec<String> {
        vec![
            "convert".into(),
            rw.display().to_string(),
            "-format".into(),
            "UDZO".into(),
            "-imagekey".into(),
            "zlib-level=9".into(),
            "-o".into(),
            self.out.display().to_string(),
        ]
    }

    /// The `@2x` twin of the background, by Apple's naming convention.
    pub(crate) fn background_2x(&self) -> PathBuf {
        let stem = self.background.file_stem().unwrap_or_default();
        let ext = self.background.extension().unwrap_or_default();
        self.background.with_file_name(format!(
            "{}@2x.{}",
            stem.to_string_lossy(),
            ext.to_string_lossy()
        ))
    }
}

/// Run `program` with `args`, failing with its stderr.
fn sh(program: &str, args: &[String]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{program} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Build the multi-resolution background.
///
/// **A 1x-only background is soft on every Mac sold in a decade.** `tiffutil
/// -cathidpicheck` is the supported way to pack a 1x and a 2x image into the
/// one file Finder will read, and it verifies the pair really is 1:2 rather
/// than trusting the filename.
fn background_tiff(plan: &Plan, into: &Path) -> Result<(), String> {
    let two_x = plan.background_2x();
    if !two_x.is_file() {
        return Err(format!(
            "no @2x background beside {}: expected {}",
            plan.background.display(),
            two_x.display()
        ));
    }
    sh(
        "tiffutil",
        &[
            "-cathidpicheck".into(),
            plan.background.display().to_string(),
            two_x.display().to_string(),
            "-out".into(),
            into.display().to_string(),
        ],
    )
    .map(|_| ())
}

/// Assemble the disk image.
pub(crate) fn build(plan: &Plan) -> Result<PathBuf, String> {
    if !plan.app.is_dir() {
        return Err(format!("no app bundle at {}", plan.app.display()));
    }
    let work = plan
        .out
        .parent()
        .ok_or("the output path has no directory")?
        .join("dmg-staging");
    let _ = std::fs::remove_dir_all(&work);
    let staging = work.join("volume");
    std::fs::create_dir_all(staging.join(".background"))
        .map_err(|e| format!("could not make the staging tree: {e}"))?;

    // The app, copied rather than moved: a failed run must not consume the
    // bundle the caller spent four minutes signing and notarizing.
    sh(
        "cp",
        &[
            "-R".into(),
            plan.app.display().to_string(),
            staging.join(plan.app_name()).display().to_string(),
        ],
    )?;

    // **The reason this file exists.** See the module header.
    std::os::unix::fs::symlink("/Applications", staging.join("Applications"))
        .map_err(|e| format!("could not place the Applications alias: {e}"))?;

    background_tiff(plan, &staging.join(".background").join("background.tiff"))?;

    let rw = work.join("rw.dmg");
    sh("hdiutil", &plan.create_args(&staging, &rw))?;

    // **Mounted where Finder can see it, and browsable.**
    //
    // The first version passed `-nobrowse` and a `-mountpoint` under the build
    // directory. `-nobrowse` is precisely the flag that hides a volume from
    // Finder, and a volume outside `/Volumes` is not one of Finder's `disk`
    // objects either — so `tell disk "Fresh"` failed with `-1728`, "can't get
    // object". That error reads as "this machine has no Finder", and it was
    // reported as such; it was the mount flags all along.
    //
    // The mount point is read back from `hdiutil` rather than assumed to be
    // `/Volumes/Fresh`: a stale volume of the same name makes macOS mount this
    // one as `Fresh 1`, and styling the wrong volume would silently produce an
    // unstyled image.
    // A volume of this name left over from an interrupted run would make macOS
    // mount this one as `Fresh 1`, and the committed layout's background alias
    // resolves by volume name — so the image would build, ship, and open with
    // a plain white window.
    let _ = sh(
        "hdiutil",
        &[
            "detach".into(),
            format!("/Volumes/{}", plan.volume),
            "-force".into(),
        ],
    );

    let attached = sh(
        "hdiutil",
        &[
            "attach".into(),
            rw.display().to_string(),
            "-readwrite".into(),
            "-noverify".into(),
            "-noautoopen".into(),
        ],
    )?;
    let mount = PathBuf::from(
        attached
            .lines()
            .filter_map(|l| l.split('\t').next_back())
            .map(str::trim)
            .find(|m| m.starts_with("/Volumes/"))
            .ok_or_else(|| format!("hdiutil attached nothing under /Volumes:\n{attached}"))?,
    );
    let volume = mount
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| plan.volume.clone());
    if volume != plan.volume {
        let _ = sh("hdiutil", &["detach".into(), mount.display().to_string()]);
        return Err(format!(
            "mounted as {volume:?}, not {:?} — another volume of that name is \
             still attached. The background alias resolves by volume name, so \
             the image would open with a plain white window.",
            plan.volume
        ));
    }

    let laid_out = match &plan.ds_store {
        // A `.DS_Store` built once by hand, for a runner with no Finder.
        Some(src) => std::fs::copy(src, mount.join(".DS_Store"))
            .map(|_| "committed .DS_Store")
            .map_err(|e| format!("could not copy {}: {e}", src.display())),
        None => sh("osascript", &["-e".into(), plan.applescript(&volume)])
            .map(|_| "Finder")
            .map_err(|e| {
                format!(
                    "{e}\n\nFinder could not lay the volume out. A headless runner has no \
                     Finder session at all, which is why the committed layout exists: \
                     regenerate it on a Mac with\n\
                     \x20 cargo xtask dmg --app <app> --relayout --emit-ds-store \
                     assets/Installer/dmg.DS_Store"
                )
            }),
    };
    // Keep the layout Finder just wrote, before the volume goes away. This is
    // the whole regeneration story: a runner with no Finder cannot produce one,
    // so somebody with a Mac produces it once and commits it.
    let emitted = plan.emit_ds_store.as_ref().map(|dst| {
        dst.parent()
            .map(|d| std::fs::create_dir_all(d).map_err(|e| e.to_string()))
            .transpose()
            .and_then(|_| {
                std::fs::copy(mount.join(".DS_Store"), dst)
                    .map(|_| ())
                    .map_err(|e| format!("could not keep the layout: {e}"))
            })
    });

    // Detach either way: a mounted volume left behind fails the next run with a
    // message about the *image*, which sends you looking in the wrong place.
    let detached = sh("hdiutil", &["detach".into(), mount.display().to_string()]);
    let laid_out = laid_out?;
    detached?;
    emitted.transpose()?;

    sh("hdiutil", &plan.convert_args(&rw))?;
    let _ = std::fs::remove_dir_all(&work);
    println!("  laid out by {laid_out}");
    Ok(plan.out.clone())
}

/// Sign the finished image, so Gatekeeper validates the container too.
pub(crate) fn sign(dmg: &Path, identity: &str) -> Result<(), String> {
    sh(
        "codesign",
        &[
            "--force".into(),
            "--sign".into(),
            identity.into(),
            "--timestamp".into(),
            dmg.display().to_string(),
        ],
    )
    .map(|_| ())
}

#[cfg(test)]
#[path = "dmg_tests.rs"]
mod tests;

// ---------------------------------------------------------------------------
// The command.
// ---------------------------------------------------------------------------

/// `cargo xtask dmg --app <path> [--out <path>] [--sign <identity>] [--ds-store <file>]`.
pub(crate) fn run(args: &[String]) -> std::process::ExitCode {
    use std::process::ExitCode;

    let has = |f: &str| args.iter().any(|a| a == f);
    let flag = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    let Some(app) = flag("--app") else {
        eprintln!(
            "cargo xtask dmg --app <Fresh.app> [--out <Fresh.dmg>] [--sign <identity>]\n\
             \n\
             Layout:\n\
             \x20 (default)              use assets/Installer/dmg.DS_Store when it exists\n\
             \x20 --relayout            drive Finder instead, ignoring the committed layout\n\
             \x20 --ds-store <file>     use a specific layout file\n\
             \x20 --emit-ds-store <f>   keep the laid-out volume's .DS_Store (needs Finder)"
        );
        return ExitCode::FAILURE;
    };
    let app = PathBuf::from(app);
    let root = crate::repo_root();
    let out = flag("--out").map_or_else(
        || app.parent().unwrap_or(Path::new(".")).join("Fresh.dmg"),
        PathBuf::from,
    );

    let plan = Plan {
        app,
        volume: "Fresh".to_owned(),
        background: root.join("assets/Installer/dmg-background.png"),
        out,
        ds_store: flag("--ds-store").map(PathBuf::from).or_else(|| {
            // The committed layout is the default when it exists, because the
            // machine that *can* script Finder is the exception. A runner has
            // no Finder session at all: `tell application "Finder"` fails with
            // -1728, "can't get object", which reads as a missing disk.
            let committed = root.join("assets/Installer/dmg.DS_Store");
            (!has("--relayout") && committed.is_file()).then_some(committed)
        }),
        emit_ds_store: flag("--emit-ds-store").map(PathBuf::from),
    };

    match build(&plan) {
        Ok(path) => {
            if let Some(identity) = flag("--sign")
                && let Err(e) = sign(&path, &identity)
            {
                eprintln!("{e}");
                return ExitCode::FAILURE;
            }
            println!("  {}", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
