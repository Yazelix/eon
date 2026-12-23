//! `review-tier proof-check <bead> <candidate> <proof.md> <classify-output>`
//! lints a proof record before review. `<candidate>` is a commit, or a
//! worktree with nothing outside its HEAD. The record's `- Commit:` and
//! `- Tree:` values and the classify output's `candidate:` line name the
//! candidate, and the classify output (from its `tier:` line on) is what
//! review-tier prints now against its edge: on `edge`, or a HEAD that is not
//! part of the candidate. The record, or else the bead, names a canonical
//! Portability disposition. Neither the record nor the bead's tracker row
//! holds a machine-local path or a word from the files `EON_PRIVATE_WORDS_FILE`
//! and `EON_FLEET_WORDS_FILE` name (one word or phrase per line, `#` comments).
use crate::Result;
use crate::git::Git;
use crate::record::repo;
use serde_json::Value;
use std::fs;
use std::path::Path;

const LOCAL_PATHS: [&str; 4] = ["/home/", "/Users/", "/mnt/build/", "~/.cache/"];
const PORTABILITY: [&str; 4] = ["neutral", "paired", "Linux-only", "platform blocker"];

type Words = [(&'static str, Vec<String>)];
type Outcome = std::result::Result<String, Vec<String>>;

pub fn check(git: &Git, bead: &str, candidate: &str, files: [&Path; 2]) -> Result<Outcome> {
    let read = |path: &Path| {
        fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
    };
    let (proof, printed) = (read(files[0])?, payload(&read(files[1])?));
    let edge = after(&printed, "classifier: edge ").ok_or("no classify output")?;
    let edge = git.commit(edge.split(' ').next().unwrap_or(edge))?;
    let commit = resolve(git, candidate)?;
    let tree = git.tree(&commit)?;
    let fresh = crate::classify(git, &edge, &commit)?;
    let tracker = read(&git.root().join(repo::TRACKER))?;
    let row = repo::issue_row(&tracker, bead)?.ok_or(format!("{bead} is not in the tracker"))?;
    let mut words = Vec::new();
    for var in ["EON_PRIVATE_WORDS_FILE", "EON_FLEET_WORDS_FILE"] {
        let path = std::env::var_os(var).ok_or(format!("{var} is not set"))?;
        let list = word_list(&read(Path::new(&path))?);
        if list.is_empty() {
            return Err(format!("{var} names an empty list").into());
        }
        words.push((var, list));
    }
    let mut found = findings((&commit, &tree), &proof, (&printed, &fresh), &row, &words);
    if !trusted(git, &edge, &commit)? {
        found.insert(0, format!("classify edge {edge} is not HEAD or on edge"));
    }
    let clean = format!("proof-check: {bead} candidate {commit} tree {tree}: clean");
    Ok(found.is_empty().then_some(clean).ok_or(found))
}

/// A classify capture from its `tier:` line on, without launcher noise.
fn payload(output: &str) -> String {
    let noise = |line: &&str| !line.starts_with("tier: ");
    output.split_inclusive('\n').skip_while(noise).collect()
}

fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.lines().find_map(|line| line.strip_prefix(prefix))
}

/// The candidate commit; a worktree must hold nothing outside its HEAD.
fn resolve(git: &Git, candidate: &str) -> Result<String> {
    if !Path::new(candidate).is_dir() {
        return git.commit(candidate);
    }
    let worktree = Git::at(Path::new(candidate));
    if !worktree.run(&["status", "--porcelain"])?.is_empty() {
        return Err(format!("{candidate} has changes its HEAD does not hold").into());
    }
    worktree.commit("HEAD")
}

/// The edge is on `edge`, or HEAD when HEAD is not part of the candidate.
fn trusted(git: &Git, edge: &str, commit: &str) -> Result<bool> {
    let head = edge == git.commit("HEAD")? && !repo::is_ancestor(git, edge, commit)?;
    Ok(head || repo::is_ancestor(git, edge, "edge")?)
}

/// Every finding for one record, in rule order; `classify` is the file's
/// output and review-tier's fresh one.
fn findings(
    (commit, tree): (&str, &str),
    proof: &str,
    (classify, fresh): (&str, &str),
    bead: &Value,
    words: &Words,
) -> Vec<String> {
    let mut found = Vec::new();
    if classify != fresh {
        found.push("the classify output is not what review-tier prints now".into());
    }
    for (label, want) in [("Commit", commit), ("Tree", tree)] {
        let got = identity(proof, label).unwrap_or("missing".into());
        if got != want {
            found.push(format!(
                "proof {label} is {got}, not the candidate's {want}"
            ));
        }
    }
    let (pair, named) = (
        format!("{commit} tree {tree}"),
        after(classify, "candidate: "),
    );
    if named != Some(pair.as_str()) {
        let named = named.unwrap_or("no candidate");
        found.push(format!("the classify output is for {named}, not {pair}"));
    }
    let comments = bead["comments"].as_array().into_iter().flatten();
    let mut noted = comments.filter_map(|comment| comment["text"].as_str().and_then(disposition));
    let (body, value) = (
        || bead["description"].as_str().and_then(disposition),
        disposition(proof),
    );
    match value
        .or_else(|| noted.next_back())
        .or_else(body)
        .or_else(|| bead["notes"].as_str().and_then(disposition))
    {
        None => found.push("no Portability disposition in the proof or the bead".into()),
        Some(value) if !PORTABILITY.iter().any(|name| canonical(&value, name)) => {
            let (word, names) = (
                value.split(' ').next().unwrap_or_default(),
                PORTABILITY.join(", "),
            );
            found.push(format!("Portability {word:?} is not one of {names}"));
        }
        Some(_) => {}
    }
    leaks(&Value::from(proof), "proof", words, &mut found);
    leaks(bead, "bead", words, &mut found);
    found
}

/// The first word after `<label>:` on the record's `- <label>:` list item.
fn identity(proof: &str, label: &str) -> Option<String> {
    proof.lines().find_map(|line| {
        let text = line.replace(['*', '`'], "");
        let rest = text.trim_start().strip_prefix("- ")?.strip_prefix(label)?;
        let value = rest.strip_prefix(':')?.split_whitespace().next();
        Some(value.unwrap_or_default().into())
    })
}

/// The value after the last `Portability disposition:` label that opens a
/// line, after an optional list marker, or follows a sentence's end;
/// emphasis and code marks are dropped.
fn disposition(text: &str) -> Option<String> {
    let lines = text.lines().map(|line| line.replace(['*', '`'], ""));
    let mut values = lines.filter_map(|line| {
        let item = line.trim_start();
        let item = item.strip_prefix("- ").unwrap_or(item).trim_start();
        let (before, value) = item.split_once("Portability disposition:")?;
        let before = before.trim_end();
        (before.is_empty() || before.ends_with('.')).then(|| value.trim().into())
    });
    values.next_back()
}

fn canonical(value: &str, name: &str) -> bool {
    let rest = value.strip_prefix(name);
    rest.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || "-_".contains(c)))
}

/// Adds a finding per line of each string in `value` that holds a
/// machine-local path, and per list with a word on that line, matched as
/// privacy-guard matches (any case, any whitespace, no letter or digit
/// either side). Findings never quote the match. br writes
/// `source_repo_path` itself, so it is skipped.
fn leaks(value: &Value, at: &str, words: &Words, found: &mut Vec<String>) {
    match value {
        Value::String(text) => {
            for (number, line) in text.lines().enumerate() {
                let at = format!("{at} line {}", number + 1);
                let named = |(i, _): (usize, &str), path: &str| {
                    line[i + path.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
                };
                let local = |path: &&str| line.match_indices(*path).any(|m| named(m, path));
                if LOCAL_PATHS.iter().any(local) {
                    found.push(format!("{at}: machine-local path"));
                }
                for (name, list) in words {
                    if list.iter().any(|word| has(line, word)) {
                        found.push(format!("{at}: word from {name}"));
                    }
                }
            }
            for (name, list) in words {
                let wrapped =
                    |word: &String| has(text, word) && !text.lines().any(|l| has(l, word));
                if list.iter().any(wrapped) {
                    found.push(format!("{at}: word from {name} across a line break"));
                }
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                leaks(item, &format!("{at}[{i}]"), words, found);
            }
        }
        Value::Object(fields) => {
            for (key, field) in fields.iter().filter(|(key, _)| *key != "source_repo_path") {
                leaks(field, &format!("{at}.{key}"), words, found);
            }
        }
        _ => {}
    }
}

fn has(text: &str, word: &str) -> bool {
    let normal = |s: &str| Vec::from_iter(s.split_whitespace()).join(" ");
    let (text, word) = (normal(&text.to_lowercase()), normal(&word.to_lowercase()));
    let clear = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(&word).any(|(i, _)| {
        clear(text[..i].chars().next_back()) && clear(text[i + word.len()..].chars().next())
    })
}

fn word_list(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim);
    let kept = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    kept.map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each case reads `<file>.proof.md`, `.classify.txt` and `.bead.json`,
    /// `<file>` being its name's first word, unless it gives `proof`,
    /// `classify` or `bead`; `fresh` stands for review-tier's own output.
    #[test]
    fn proof_cases() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("proof-cases");
        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
        let private = word_list("# fixture\nnight shift\n");
        let fleet = word_list(&read("words.txt"));
        let words = [("the private list", private), ("the fleet list", fleet)];
        let cases: toml::Table = toml::from_str(&read("cases.toml")).unwrap();
        for case in cases["case"].as_array().unwrap() {
            let get = |key: &str| case.get(key).and_then(toml::Value::as_str);
            let name = get("name").unwrap();
            let file = |ext| format!("{}.{ext}", name.split(' ').next().unwrap());
            let text = |key, ext| get(key).map_or_else(|| read(&file(ext)), String::from);
            let classify = payload(&text("classify", "classify.txt"));
            let fresh = get("fresh").map_or(classify.clone(), String::from);
            let pair = (get("commit").unwrap(), get("tree").unwrap());
            let bead: Value = text("bead", "bead.json").parse().unwrap();
            let proof = text("proof", "proof.md");
            let got = findings(pair, &proof, (&classify, &fresh), &bead, &words);
            let want: Vec<String> = case["expected"].clone().try_into().unwrap();
            assert_eq!(got, want, "{name}");
        }
    }

    /// Guards `resolve` (commit; worktree HEAD; untracked file), `trusted`
    /// (HEAD; on `edge`; neither), `issue_row`'s id match and `payload`.
    #[test]
    fn candidates_edges_rows_and_payload() {
        let repo = crate::record::tests::Repo::new("proof-check");
        let (git, dir) = (&repo.git, repo.dir.to_str().unwrap());
        let first = repo.commit("one");
        git.run(&["branch", "edge"]).unwrap();
        let (second, third) = (repo.commit("two"), repo.commit("three"));
        assert_eq!(resolve(git, &second).unwrap(), second);
        assert_eq!(resolve(git, dir).unwrap(), third);
        let trust = [&first, &second, &third].map(|edge| trusted(git, edge, &first).unwrap());
        assert_eq!(trust, [true, false, true]);
        assert!(!trusted(git, &third, &third).unwrap());
        repo.write("new.txt", "");
        assert!(resolve(git, dir).is_err());
        let rows = "{\"id\":\"eon-b\",\"deps\":[{\"id\":\"eon-a\"}]}\n{\"id\":\"eon-a\"}\n";
        let row = repo::issue_row(rows, "eon-a").unwrap().unwrap();
        assert_eq!(row["id"], "eon-a");
        let noisy = include_str!("../proof-cases/noisy-head.classify.txt");
        assert_eq!(payload(noisy), "tier: high\n");
    }
}
