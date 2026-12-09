//! What the record tool reads from git and from the tracker's JSONL export.
use super::model::{RULES_FILES, Record, SOURCE_PREFIX, sha256_hex};
use crate::Result;
use crate::classify::{self, Change};
use crate::git::{self, Git};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const TRACKER: &str = ".beads/issues.jsonl";

/// One issue as `.beads/issues.jsonl` holds it; other fields are ignored.
#[derive(Debug, Deserialize)]
pub struct Issue {
    pub id: String,
    pub status: String,
    #[serde(default)]
    pub close_reason: Option<String>,
    #[serde(default)]
    pub closed_at: Option<String>,
    #[serde(default)]
    pub comments: Vec<Comment>,
}

#[derive(Debug, Deserialize)]
pub struct Comment {
    pub text: String,
}

impl Issue {
    pub fn is_open(&self) -> bool {
        !matches!(self.status.as_str(), "closed" | "tombstone")
    }

    pub fn has_record(&self, text: &str) -> bool {
        self.comments.iter().any(|comment| comment.text == text)
    }
}

/// The issues with the given IDs, from a JSONL export.
pub fn issues(jsonl: &str, ids: &BTreeSet<String>) -> Result<BTreeMap<String, Issue>> {
    let needles: Vec<_> = ids.iter().map(|id| format!("\"id\":\"{id}\"")).collect();
    let mut found = BTreeMap::new();
    for line in jsonl.lines() {
        if !needles.iter().any(|needle| line.contains(needle.as_str())) {
            continue;
        }
        let issue: Issue = serde_json::from_str(line)
            .map_err(|error| format!("{TRACKER}: cannot parse an issue: {error}"))?;
        if ids.contains(&issue.id) {
            found.insert(issue.id.clone(), issue);
        }
    }
    Ok(found)
}

/// One issue's whole JSONL row; `None` when the export has no such ID.
pub fn issue_row(jsonl: &str, id: &str) -> Result<Option<serde_json::Value>> {
    let needle = format!("\"id\":\"{id}\"");
    for line in jsonl.lines().filter(|line| line.contains(&needle)) {
        let row: serde_json::Value = serde_json::from_str(line)?;
        if row["id"] == id {
            return Ok(Some(row));
        }
    }
    Ok(None)
}

/// The tracker export committed at `revision`; empty when it has none.
pub fn tracker_at(git: &Git, revision: &str) -> Result<String> {
    let path = format!("{revision}:{TRACKER}");
    if git.rev_parse(&path).is_err() {
        return Ok(String::new());
    }
    git::text(git.run(&["cat-file", "blob", &path])?)
}

pub fn blob_text(git: &Git, revision: &str, path: &str) -> Result<String> {
    git::text(git.run(&["cat-file", "blob", &format!("{revision}:{path}")])?)
}

/// `commit`, `tree`, `blob` or an error when git does not have the object.
pub fn object_type(git: &Git, id: &str) -> Result<String> {
    let kind = git::text(git.run(&["cat-file", "-t", id])?)?;
    Ok(kind.trim_end().to_string())
}

/// `src-1:` + SHA-256 of `git ls-tree -r -z --full-tree <tree>` without the
/// tracker export's entry, so a landing commit, whose tracker differs from
/// the proof tree's, has the same digest when its source is the same.
pub fn source_digest(git: &Git, tree: &str) -> Result<String> {
    let listing = git.run(&["ls-tree", "-r", "-z", "--full-tree", tree])?;
    let mut kept = Vec::with_capacity(listing.len());
    for entry in listing
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let path = entry
            .splitn(2, |byte| *byte == b'\t')
            .nth(1)
            .unwrap_or_default();
        if path != TRACKER.as_bytes() {
            kept.extend_from_slice(entry);
            kept.push(0);
        }
    }
    Ok(format!("{SOURCE_PREFIX}{}", sha256_hex(&kept)))
}

/// The rules files' blob IDs at `commit`.
pub fn rules_blobs(git: &Git, commit: &str) -> Result<[String; 4]> {
    let mut blobs: [String; 4] = Default::default();
    for (blob, path) in blobs.iter_mut().zip(RULES_FILES) {
        *blob = git
            .rev_parse(&format!("{commit}:{path}"))
            .map_err(|_| format!("{path} is missing at {commit}"))?;
    }
    Ok(blobs)
}

/// Package names of the workspace members at `commit`: the root workspace's
/// and, when the tree has `lab/Cargo.toml`, `lab` and the lab workspace's.
pub fn workspace_packages(git: &Git, commit: &str) -> Result<BTreeSet<String>> {
    let read = |path: String| -> Result<toml::Table> {
        Ok(toml::from_str(&blob_text(git, commit, &path)?)?)
    };
    let lab = git.rev_parse(&format!("{commit}:lab/Cargo.toml")).is_ok();
    let mut names = BTreeSet::from_iter(lab.then(|| "lab".to_string()));
    let dirs: &[&str] = if lab { &["", "lab/"] } else { &[""] };
    for dir in dirs {
        let root = read(format!("{dir}Cargo.toml"))?;
        let members = root
            .get("workspace")
            .and_then(|workspace| workspace.get("members"))
            .and_then(|members| members.as_array())
            .ok_or_else(|| format!("{dir}Cargo.toml has no workspace members"))?;
        for member in members {
            let member = member
                .as_str()
                .ok_or("a workspace member is not a string")?;
            let manifest = read(format!("{dir}{member}/Cargo.toml"))?;
            let name = manifest
                .get("package")
                .and_then(|package| package.get("name"))
                .and_then(|name| name.as_str())
                .ok_or_else(|| format!("{dir}{member}/Cargo.toml has no package name"))?;
            names.insert(name.to_string());
        }
    }
    Ok(names)
}

/// Why the proof tree is not the reviewed change applied onto
/// `landing.base`; empty when it is. Each path the reviewed change touches
/// must change the same way from `landing.base` to the proof tree: the same
/// status and the same mode change (none, or to the same mode). A file
/// whose text edge did not change must land with the reviewed text. A file
/// whose text edge changed must land with the same `-U0` hunks in the same
/// order, byte for byte. Line numbers are ignored there, so edge's
/// edits elsewhere in the file pass, while any change to the candidate's
/// own lines, their whitespace or their hunks' order is refused. A type
/// change onto a file edge changed is refused. The landing may change no
/// other path outside `.beads/`.
///
/// In a file edge changed, positions are not compared: a hunk moved
/// elsewhere in it with the same lines passes. Every other disagreement
/// refuses, and the lead then has the builder rebase.
pub fn identity_problems(git: &Git, record: &Record) -> Result<Vec<String>> {
    let (landing, candidate) = (&record.landing, &record.candidate);
    let reviewed = changes(git, &candidate.base, &candidate.tree)?;
    let landed = changes(git, &landing.base, &landing.proof_tree)?;
    let differs =
        |path: &str| format!("the landed change to {path} differs from the reviewed change");
    let mut problems = Vec::new();
    let mut moved = Vec::new();
    for (path, change) in &reviewed {
        match landed.get(path) {
            None => problems.push(format!(
                "the landing does not change {path}, which the reviewed change does"
            )),
            Some(other) if other == change => {}
            Some(other)
                if other.status != change.status || mode_change(other) != mode_change(change) =>
            {
                problems.push(differs(path));
            }
            // Edge left the text alone (it may have changed the mode): the
            // text must land exactly as reviewed.
            Some(other) if other.old_object == change.old_object => {
                if other.new_object != change.new_object {
                    problems.push(differs(path));
                }
            }
            // A type change has no hunks of its own to compare.
            Some(_) if change.status == 'T' => problems.push(differs(path)),
            Some(_) => moved.push(path.as_str()),
        }
    }
    if !moved.is_empty() {
        let hunks =
            |from: &str, to: &str| classify::parse_hunks(&git.line_diff(from, to, &moved)?, &moved);
        let reviewed_hunks = hunks(&candidate.base, &candidate.tree)?;
        let landed_hunks = hunks(&landing.base, &landing.proof_tree)?;
        for path in &moved {
            if reviewed_hunks.get(*path) != landed_hunks.get(*path) {
                problems.push(differs(path));
            }
        }
    }
    for path in landed.keys().filter(|path| !reviewed.contains_key(*path)) {
        problems.push(format!(
            "the landing changes {path}, which the reviewed change does not"
        ));
    }
    Ok(problems)
}

/// The mode a change sets, or `None` when it keeps the mode it found, so a
/// landing keeps a mode edge changed and cannot drop or add one.
fn mode_change(change: &Change) -> Option<&str> {
    (change.old_mode != change.new_mode).then_some(change.new_mode.as_str())
}

/// The raw diff entries between two tree-ish objects by path, outside
/// `.beads/`.
fn changes(git: &Git, from: &str, to: &str) -> Result<BTreeMap<String, Change>> {
    Ok(classify::parse_raw(&git.raw_diff(from, to)?)?
        .into_iter()
        .filter(|change| !change.path.starts_with(".beads/"))
        .map(|change| (change.path.clone(), change))
        .collect())
}

pub fn is_ancestor(git: &Git, ancestor: &str, commit: &str) -> Result<bool> {
    Ok(git.merge_base(ancestor, commit).ok().as_deref() == Some(ancestor))
}

pub fn subject_names_bead(git: &Git, commit: &str, bead: &str) -> Result<bool> {
    let subject = git::text(git.run(&["show", "-s", "--format=%s", commit])?)?;
    let mut starts = Vec::new();
    for (index, marker) in subject.match_indices(['(', ')']) {
        if marker == "(" {
            starts.push(index + 1);
        } else if let Some(start) = starts.pop()
            && subject[start..index]
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-')
                .any(|id| id == bead)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn tracker_history(git: &Git, landed: &str, tip: &str) -> Result<String> {
    let range = format!("{landed}..{tip}");
    git::text(git.run(&[
        "rev-list",
        "--first-parent",
        "--reverse",
        "--full-history",
        &range,
        "--",
        TRACKER,
    ])?)
}

/// The commit on `tip`'s first-parent line whose parent is `base`, or why
/// there is none.
pub fn landing_commit(
    git: &Git,
    base: &str,
    tip: &str,
) -> Result<std::result::Result<String, String>> {
    let listing = git::text(git.run(&[
        "rev-list",
        "--first-parent",
        "--reverse",
        "--parents",
        &format!("{base}..{tip}"),
    ])?)?;
    let Some(first) = listing.lines().next() else {
        return Ok(Err(format!("{tip} has no commit after {base}")));
    };
    let mut ids = first.split(' ');
    let commit = ids.next().unwrap_or_default().to_string();
    if ids.next() != Some(base) {
        return Ok(Err(format!(
            "{base} is not on {tip}'s first-parent line: the first commit after it, {commit}, has another parent"
        )));
    }
    Ok(Ok(commit))
}
