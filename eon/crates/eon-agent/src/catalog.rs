//! Model catalog loader (EON-C40 clause 10; fleet/experimental).
//!
//! Reads `[[model]]` entries (`id`, `cli`, `effort_levels`; other keys ignored) from an absolute
//! TOML file. Invoked only when `--model` is supplied.

use crate::launch::Failure;
use crate::wait;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct File {
    model: Vec<Model>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub cli: String,
    pub effort_levels: Vec<String>,
}

/// Loads `path` and resolves `(id, effort)` from its `[[model]]` entries.
///
/// Missing, non-absolute, unreadable, or malformed catalogs exit 2; an unknown `id` or an
/// `effort` the entry does not offer exits 69 before any quota reading.
pub fn resolve(path: Option<&Path>, id: &str, effort: &str) -> Result<Model, Failure> {
    let Some(path) = path else {
        return Err((2, "--model requires top-level catalog in config".into()));
    };
    if !path.is_absolute() {
        return Err((
            2,
            format!("catalog path must be absolute: {}", path.display()),
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|e| (2, format!("cannot read catalog {}: {e}", path.display())))?;
    let catalog: File = toml::from_str(&text)
        .map_err(|e| (2, format!("invalid catalog {}: {e}", path.display())))?;
    let mut ids = BTreeSet::new();
    for entry in &catalog.model {
        if entry.id.is_empty()
            || entry.id.contains('\0')
            || entry.cli.is_empty()
            || entry.cli.contains(['/', '\0'])
            || !ids.insert(entry.id.as_str())
            || entry
                .effort_levels
                .iter()
                .any(|level| level.is_empty() || level.contains('\0'))
        {
            return Err((
                2,
                format!(
                    "invalid catalog {}: malformed [[model]] entry",
                    path.display()
                ),
            ));
        }
    }
    let Some(entry) = catalog.model.into_iter().find(|entry| entry.id == id) else {
        return Err((wait::REFUSED, format!("unknown catalog model {id:?}")));
    };
    if !entry.effort_levels.iter().any(|level| level == effort) {
        return Err((
            wait::REFUSED,
            format!(
                "model {id:?} does not offer effort {effort:?} (offers: {})",
                entry.effort_levels.join(", ")
            ),
        ));
    }
    Ok(entry)
}
