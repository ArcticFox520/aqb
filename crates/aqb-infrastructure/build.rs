use std::fs;

fn main() {
    // The `sqlx::migrate!` macro embeds migrations at compile time and does
    // not automatically register new or modified migration files as build
    // inputs. Watch the directory and every current file so development builds
    // pick up migration changes without a clean rebuild.
    println!("cargo:rerun-if-changed=../../migrations");
    if let Ok(entries) = fs::read_dir("../../migrations") {
        for entry in entries.flatten() {
            println!("cargo:rerun-if-changed={}", entry.path().display());
        }
    }
}
