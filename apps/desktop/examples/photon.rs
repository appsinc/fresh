//! `just bench-photon` — the presentation half of input-to-photon.
//!
//! Drives the real window through Rune's supported tooling CLI, then hands the
//! trace to `canvas::photon` to turn into percentiles.
//!
//! ```text
//! desktop --scene canvas-dark --window-script S.json --trace T.jsonl --native --frames N
//! ```
//!
//! **This needs a visible, frontmost window and cannot run headless.** Photon
//! latency is when light leaves the display; a drawable that never reaches a
//! screen has no such moment, and macOS reports `presentedTime == 0.0` for it.
//! The harness fails loudly in that case rather than reporting the submit half
//! under a photon label — see `canvas::photon::Missing`.
//!
//! Every tooling flag above is inert unless `rune` is built with its **`tooling`
//! feature**, which is not a default. The workspace manifest enables it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use canvas::photon::{self, Missing, Report};

/// One scripted interaction, and the budget it is measured against.
struct Interaction {
    name: &'static str,
    /// Script steps, as Rune's `--script` JSON.
    steps: &'static str,
}

/// The interactions the canvas actually implements today.
///
/// **Keys, not pointer gestures, and that is not a shortcut.** The canvas pans
/// with the arrows and zooms with `+`/`-`; it has no pointer handling and no
/// node selection yet. A scripted drag therefore lands on a view that ignores
/// it, no frame records an input, and the measurement is of nothing. Scripting
/// what the app does not implement would produce a confident number for an
/// interaction that does not exist.
///
/// `0005-canvas-renderer.md` also budgets **drag-to-move a selected node**.
/// That is absent here because selection is absent from the app — recorded as a
/// gap rather than quietly measured as something else.
const INTERACTIONS: &[Interaction] = &[
    Interaction {
        name: "pan",
        steps: r#"{ "type": "key", "name": "Right", "t": 0.6 },
  { "type": "key", "name": "Right", "t": 0.75 },
  { "type": "key", "name": "Down", "t": 0.9 },
  { "type": "key", "name": "Left", "t": 1.05 },
  { "type": "key", "name": "Up", "t": 1.2 }"#,
    },
    Interaction {
        name: "zoom",
        steps: r#"{ "type": "key", "name": "+", "t": 0.6 },
  { "type": "key", "name": "+", "t": 0.8 },
  { "type": "key", "name": "-", "t": 1.0 },
  { "type": "key", "name": "-", "t": 1.2 }"#,
    },
];

fn main() {
    let binary = binary_path();
    if !binary.exists() {
        eprintln!(
            "photon: {} does not exist.\n  Build it first: cargo build -p desktop --release",
            binary.display()
        );
        std::process::exit(2);
    }

    let dir = std::env::temp_dir().join(format!("photon-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("a working directory");

    println!("input-to-photon, measured through Rune's --trace on a real window");
    println!("budgets in docs/specs/0005-canvas-renderer.md are targets; these are measurements\n");

    let mut measured = 0usize;
    let mut refused: Option<Missing> = None;

    // Two scenes: the 19k-node demo grid the seam spike ships, and the
    // structured 10k file the scale proof measures everywhere else (0046),
    // so the photon number lands on the same fixture as the CPU and GPU
    // halves.
    for (label, scene) in [("demo grid", "canvas-dark"), ("10k file", "scale-dark")] {
        println!("-- {label} (--scene {scene})");
        for interaction in INTERACTIONS {
            let script = dir.join(format!("{scene}-{}.json", interaction.name));
            let trace = dir.join(format!("{scene}-{}.jsonl", interaction.name));
            fs::write(&script, format!("[\n  {}\n]\n", interaction.steps)).expect("the script");

            run(&binary, scene, &script, &trace);

            let Ok(text) = fs::read_to_string(&trace) else {
                eprintln!(
                    "{:<6} no trace written — is the `tooling` feature on?",
                    interaction.name
                );
                continue;
            };
            let frames = photon::parse_trace(&text);
            match Report::of(&frames) {
                Ok(report) => {
                    print!("{}", photon::render(interaction.name, &report));
                    measured += 1;
                }
                Err(why) => {
                    eprintln!("{:<6} not measured: {why}", interaction.name);
                    refused = Some(why);
                }
            }
        }
    }

    fs::remove_dir_all(&dir).ok();

    if measured == 0 {
        eprintln!(
            "\nNo interaction produced a photon measurement.\n\
             This is a real result, not a crash: the harness refuses to report the submit\n\
             half as though it were photon latency. `just bench` reports that half already."
        );
        if matches!(refused, Some(Missing::NoPresentTimes { .. })) {
            eprintln!(
                "Run this with the window visible and frontmost, on macOS, and do not\n\
                 minimise or cover it while it runs."
            );
        }
        std::process::exit(1);
    }
}

fn run(binary: &Path, scene: &str, script: &Path, trace: &Path) {
    let status = Command::new(binary)
        .args(["--scene", scene])
        .arg("--window-script")
        .arg(script)
        .arg("--trace")
        .arg(trace)
        .args(["--native", "--frames", "180"])
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("photon: the app exited with {status}"),
        Err(e) => eprintln!("photon: could not run the app: {e}"),
    }
}

/// The release binary beside this example's own target directory.
fn binary_path() -> PathBuf {
    let mut dir = std::env::current_exe().expect("an executable path");
    // .../target/<profile>/examples/photon -> .../target/<profile>/
    dir.pop();
    dir.pop();
    dir.join("desktop")
}
