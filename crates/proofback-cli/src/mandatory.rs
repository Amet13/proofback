//! Mandatory points: required changes listed by a meta-review or decision.
//!
//! The round-file schema is frozen, so the IDs live beside it in
//! `.proofback/mandatory.json`, written when reviews are imported.

use std::collections::BTreeSet;

use proofback_model::Item;
use proofback_store::{Error, Project, Result, write_atomic};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
struct Marks {
    #[serde(default)]
    ids: BTreeSet<String>,
}

fn path(p: &Project) -> std::path::PathBuf {
    p.state_dir().join("mandatory.json")
}

/// The IDs of all mandatory points (empty when no meta-review was imported).
pub fn load(p: &Project) -> Result<BTreeSet<String>> {
    let path = path(p);
    match std::fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str::<Marks>(&s)
            .map(|m| m.ids)
            .map_err(|e| Error::Input(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(e) => Err(Error::Input(format!("{}: {e}", path.display()))),
    }
}

/// Remember `items` that the parsed notes flagged as mandatory (same order as the notes).
pub fn record(p: &Project, flags: &[bool], items: &[Item]) -> Result<()> {
    let new: Vec<String> = items
        .iter()
        .zip(flags)
        .filter(|(_, m)| **m)
        .map(|(i, _)| i.id.to_string())
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    let mut ids = load(p)?;
    ids.extend(new);
    let mut s = serde_json::to_string_pretty(&Marks { ids }).expect("json");
    s.push('\n');
    write_atomic(&path(p), s.as_bytes())
}
