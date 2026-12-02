//! The published schemas are frozen from 1.0 (docs/stability.md). The generated
//! schema must equal the committed file (also checked by `cargo xtask schema --check`),
//! and the committed file must not change without a review against docs/stability.md:
//! a change here is either additive and approved there, or needs a new major version.

use sha2::{Digest, Sha256};

fn sha256(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn generated(v: &serde_json::Value) -> String {
    let mut s = serde_json::to_string_pretty(v).expect("schema serialises");
    s.push('\n');
    s
}

#[test]
fn round_file_schema_v1_is_frozen() {
    assert_eq!(
        sha256(&generated(&proofback_model::round_file_schema())),
        "73ee1c5ded74eb03be828362ba93df23a5220000c08fd0583637da4d61d2a64f",
        "site/schema/v1.json changed: see docs/stability.md"
    );
}

#[test]
fn locate_schema_v1_is_frozen() {
    assert_eq!(
        sha256(&generated(&proofback_model::locate::locate_schema())),
        "cef6552cf7e56143461627fa522a326b788131eed4bee37fd62c4cc300a8ae7a",
        "site/schema/locate-v1.json changed: see docs/stability.md"
    );
}
