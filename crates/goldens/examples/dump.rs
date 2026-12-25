//! Write every golden case's two renders and their diff, for a PR or a review.
//!
//! The test writes these only on failure, which is right for a gate and wrong
//! for showing somebody what the gate is looking at. `cargo run -p goldens
//! --example dump`.
use goldens::image::compare;
use goldens::{chrome, offscreen, scene};

fn main() {
    let binary = chrome::find().expect("chrome");
    let gpu = offscreen::gpu().expect("a GPU");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("root")
        .join("target/goldens");

    for case in scene::cases() {
        let dir = root.join(case.name);
        std::fs::create_dir_all(&dir).expect("dir");
        let ours = offscreen::render(
            &gpu,
            &case.scene(),
            case.width,
            case.height,
            scene::srgb_to_rgba(case.background),
        )
        .expect("render");
        let theirs =
            chrome::render(&binary, &case.html(), case.width, case.height, &dir).expect("chrome");
        let difference = compare(&ours, &theirs, 9);
        ours.write_png(&dir.join("canvas.png")).expect("write ours");
        theirs
            .write_png(&dir.join("chrome.png"))
            .expect("write theirs");
        difference
            .map
            .write_png(&dir.join("diff.png"))
            .expect("write diff");
        println!(
            "{}: {} of {} pixels differ, worst channel {}",
            case.name,
            difference.differing,
            case.width * case.height,
            difference.worst_channel
        );
    }
    println!("written to {}", root.display());
}
