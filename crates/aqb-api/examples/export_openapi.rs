use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("docs/openapi-next.json"));
    let document = aqb_api::openapi();
    let json = serde_json::to_string_pretty(&document)?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&output, format!("{json}\n"))?;
    println!("wrote {}", output.display());
    Ok(())
}
