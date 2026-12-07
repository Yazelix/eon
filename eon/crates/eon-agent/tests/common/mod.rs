//! Shared by tests/golden.rs and its `eon agent` twins in `eon/crates/eon/tests/agent.rs`.
use std::path::Path;

/// Replaces the scratch root with `<ROOT>` and every decision time with 0.
pub fn normalized(root: &Path, bytes: &[u8]) -> String {
    let text = String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace(root.to_str().unwrap(), "<ROOT>");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("\"time\":") {
        let (head, tail) = rest.split_at(at + "\"time\":".len());
        out += head;
        out += "0";
        rest = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out + rest
}
