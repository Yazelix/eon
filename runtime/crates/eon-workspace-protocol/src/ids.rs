//! Canonical EONW identity grammar, shared with CLI selection.

pub fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn independent_window(id: &str) -> Option<&str> {
    id.strip_prefix("w-").filter(|body| hex(body, 8))
}

pub fn persistent_session(id: &str) -> Option<&str> {
    id.strip_prefix("ps-").filter(|body| hex(body, 48))
}

pub fn valid_generation(id: &str) -> bool {
    id.strip_prefix("g1-").is_some_and(|body| hex(body, 32))
}

pub fn ordinal(id: &str, kind: char) -> Option<u64> {
    let body = id.strip_prefix(kind)?;
    if body.len() > 20 || body.starts_with('0') || !body.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    body.parse().ok()
}

pub fn local_id(id: &str, kinds: &str) -> bool {
    kinds.chars().any(|kind| ordinal(id, kind).is_some())
}
