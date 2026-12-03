//! Generate invented drawing fixtures; never copy a user's drawing.
#[path = "../tests/common/fixtures.rs"]
pub mod fixtures;

use serde_json::json;
use sha2::{Digest, Sha256};
use std::{error::Error, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let destination = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("provide a new output directory")?,
    );
    fs::create_dir(&destination)?;
    let document = fixtures::plan_document();
    let paths = [
        fixtures::write_dwg(&document, &destination, "review-plan.dwg"),
        fixtures::write_dxf(&document, &destination, "review-plan.dxf"),
    ];
    let mut files = Vec::new();
    for path in paths {
        let bytes = fs::read(&path)?;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let extension = path
            .extension()
            .ok_or("missing extension")?
            .to_string_lossy();
        let name = format!("review-plan-{}.{}", &digest[..12], extension);
        fs::rename(&path, destination.join(&name))?;
        files.push(json!({
            "file": name,
            "sha256": digest,
            "bytes": bytes.len(), "expected_label": fixtures::PLAN_WALL_LABELS[0],
            "expected_label_count": fixtures::PLAN_LABEL_COUNT
        }));
    }
    let provenance = json!({
        "schema_version": 1,
        "source": "https://github.com/aileron-tech/dwg-mcp/blob/7afa1df02b6bb547ea7bf04bec0b904d5b39a558/tests/common/fixtures.rs",
        "license": "MPL-2.0", "generator": "acadrust 0.4.0",
        "content": "Invented floor plan, labels and geometry; no user or third-party drawing.",
        "files": files
    });
    fs::write(
        destination.join("provenance.json"),
        serde_json::to_vec_pretty(&provenance)?,
    )?;
    println!("{}", serde_json::to_string(&provenance)?);
    Ok(())
}
