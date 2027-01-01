//! `just bench` — the canvas's cost per interaction, measured.
//!
//! Prints a table and exits non-zero if anything is over budget, so a
//! regression is visible before it ships rather than after somebody notices
//! the editor feels worse.

fn main() {
    let iterations: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(20_000);
    let nodes: usize = std::env::args()
        .nth(2)
        .and_then(|a| a.parse().ok())
        .unwrap_or(10_000);

    let mut measurements = canvas::bench::all(iterations, nodes);
    print!("{}", canvas::bench::report(&measurements, nodes));

    // The structured file (0046's scale proof), beside the uniform grid.
    let file = canvas::bench::file_benches(iterations, nodes);
    print!("\n{}", canvas::bench::report(&file, nodes));
    measurements.extend(file);

    let over: Vec<_> = measurements.iter().filter(|m| !m.within_budget()).collect();
    if over.is_empty() {
        println!("\nall interactions inside budget");
        return;
    }
    for m in &over {
        eprintln!(
            "OVER BUDGET: {} p95 {:?} > {:?} (0005-canvas-renderer.md)",
            m.name, m.measured.p95, m.budget
        );
    }
    std::process::exit(1);
}
