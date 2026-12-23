//! The private task list (`eon-bench-registry/1`, `agent-bench registry check`): which tasks a
//! trial may use, and the bench versions that fix them by hash.
//!
//! A task's kind is data: the list carries each kind's [`Definition`], so a new kind needs no
//! code. The list and every file it names stay on the maintainer's machine, in one folder. An
//! error names the row and the part that is wrong, never an answer key's path, hash or content.

use crate::record::{self, Commit, Digest, PathDigest, TASK_SCHEMA, TaskRole, Text};
use crate::workspace::walk;
use crate::{Error, Result, fail, jcs, sha256_hex, tree};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const REGISTRY_SCHEMA: &str = "eon-bench-registry/1";

/// What a field of a task, a way to score or a result holds.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Text,
    /// At least one text.
    Texts,
    Flag,
    /// A whole number, 0 included.
    Count,
    /// A whole number, at least 1.
    Seconds,
    Commit,
    Digest,
    /// At least one digest.
    Digests,
    /// `{path, sha256}` of a file in the list's folder.
    File,
    /// The hash of the row's answer key.
    KeyDigest,
}

pub type Fields = BTreeMap<Text, Field>;

/// One kind of task.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub task: Shape,
    /// The ways to score and their fields; a task names exactly one. A record holds its own.
    #[serde(default)]
    pub scoring: BTreeMap<Text, Fields>,
    pub result: Fields,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Shape {
    Fields(Fields),
    /// A record this crate already parses; its answer key is a folder with its `key.files`.
    Record {
        schema: Text,
        role: TaskRole,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub id: Text,
    pub other_names: Vec<Text>,
    pub kind: Text,
    /// The task's JSON file; `sha256` is over its canonical JSON.
    pub file: Text,
    pub sha256: Digest,
    pub key: PathDigest,
    pub hold_out: bool,
    pub retired: bool,
    pub approved_by: Text,
}

/// What a bench version fixes for one task. The way to score is part of the task file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixed {
    pub task_sha256: Digest,
    pub key_sha256: Digest,
    pub kind_sha256: Digest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListFile {
    schema: Text,
    kinds: BTreeMap<Text, Value>,
    tasks: Vec<Value>,
    versions: BTreeMap<Text, Value>,
}

/// A checked list. Kinds and versions carry the hash of their canonical JSON.
#[derive(Debug)]
pub struct Registry {
    pub sha256: String,
    pub kinds: BTreeMap<Text, (Definition, String)>,
    pub tasks: Vec<Row>,
    pub versions: BTreeMap<Text, (BTreeMap<Text, Fixed>, String)>,
}

impl Registry {
    /// Reads the list at `path` and recomputes every hash in it.
    pub fn check(path: &Path) -> Result<Self> {
        let root = path.parent().unwrap_or(Path::new(""));
        if !fs::symlink_metadata(path)?.is_file() {
            fail!("not a regular file");
        }
        let (value, sha256) = parse(&fs::read(path)?)?;
        let list: ListFile = jcs::from_value_objects(value)?;
        if list.schema.as_str() != REGISTRY_SCHEMA {
            fail!("schema is not {REGISTRY_SCHEMA}");
        }
        if list.versions.is_empty() {
            fail!("the list names no bench version");
        }
        let mut registry = Self {
            sha256,
            kinds: BTreeMap::new(),
            tasks: Vec::new(),
            versions: BTreeMap::new(),
        };
        let mut names = HashMap::new();
        for (name, value) in list.kinds {
            let label = format!("kind {:?}", name.as_str());
            claim(&mut names, &name, &label)?;
            let sha256 = hash(&value)?;
            let kind = definition(value).map_err(within(&label))?;
            registry.kinds.insert(name, (kind, sha256));
        }
        names.clear();
        for (index, value) in list.tasks.into_iter().enumerate() {
            let label = format!("row {}", index + 1);
            // The parser's message would quote the key's path or hash.
            if jcs::from_value_objects::<PathDigest>(value["key"].clone()).is_err() {
                fail!("{label}: key: must hold a path and a sha256");
            }
            let row: Row = jcs::from_value_objects(value).map_err(within(&label))?;
            let label = format!("{label} (task {:?})", row.id.as_str());
            for name in std::iter::once(&row.id).chain(&row.other_names) {
                claim(&mut names, name, &label)?;
            }
            registry.check_row(root, &row).map_err(within(&label))?;
            registry.tasks.push(row);
        }
        names.clear();
        for (name, value) in list.versions {
            let label = format!("version {:?}", name.as_str());
            claim(&mut names, &name, &label)?;
            let sha256 = hash(&value)?;
            let Ok(tasks) = jcs::from_value_objects(value) else {
                fail!("{label}: each task needs a task_sha256, a key_sha256 and a kind_sha256");
            };
            registry.check_version(&tasks).map_err(within(&label))?;
            registry.versions.insert(name, (tasks, sha256));
        }
        Ok(registry)
    }

    fn check_row(&self, root: &Path, row: &Row) -> Result<()> {
        let Some((kind, _)) = self.kinds.get(&row.kind) else {
            fail!("kind {:?} has no definition", row.kind.as_str());
        };
        let bytes = read(root, &row.file).map_err(within("file"))?;
        let (value, sha256) = parse(&bytes).map_err(within("file"))?;
        if sha256 != row.sha256.as_str() {
            fail!("file: changed since it was listed, it now hashes to {sha256}");
        }
        let key = inside(root, &row.key.path).map_err(within("key"))?;
        let sha256 = match &kind.task {
            Shape::Fields(_) => read_file(&key).map(|bytes| sha256_hex(&bytes)),
            Shape::Record { .. } => folder_hash(&key),
        };
        if sha256.map_err(within("key"))? != row.key.sha256.as_str() {
            fail!("key: changed since it was listed");
        }
        match &kind.task {
            Shape::Fields(fields) => {
                let Value::Object(mut task) = value else {
                    fail!("file: not a JSON object");
                };
                let scoring = task.remove("scoring");
                check_fields(fields, task, root, &row.key.sha256)?;
                let way = scoring.as_ref().and_then(Value::as_object);
                let way = way.filter(|way| way.len() == 1).and_then(|way| {
                    let (name, value) = way.iter().next()?;
                    let known = kind
                        .scoring
                        .iter()
                        .find(|(known, _)| known.as_str() == name)?;
                    Some((known.1, value.as_object()?.clone()))
                });
                let Some((fields, value)) = way else {
                    let ways: Vec<_> = kind.scoring.keys().map(Text::as_str).collect();
                    fail!("scoring: must name exactly one of: {}", ways.join(", "));
                };
                check_fields(fields, value, root, &row.key.sha256).map_err(within("scoring"))
            }
            Shape::Record { schema, role } => {
                if value["schema"].as_str() != Some(schema.as_str()) {
                    fail!("file: schema is not {schema}");
                }
                // The parser's message may quote a hidden test name.
                let Ok(task) = record::task(&bytes) else {
                    fail!("file: not a valid {TASK_SCHEMA} record (`agent-bench record` says why)");
                };
                if task.role != *role {
                    fail!("file: the record's role is not the role of its kind");
                }
                for file in &task.key.files {
                    let bytes = read(&key, &file.path).map_err(within("key"))?;
                    if sha256_hex(&bytes) != file.sha256.as_str() {
                        fail!("key: a file does not match the hash in the record");
                    }
                }
                Ok(())
            }
        }
    }

    /// Compares a version with the rows, which [`Self::check_row`] compared with the files.
    fn check_version(&self, tasks: &BTreeMap<Text, Fixed>) -> Result<()> {
        if tasks.is_empty() {
            fail!("fixes no task");
        }
        for (id, fixed) in tasks {
            let Some(row) = self.tasks.iter().find(|row| row.id == *id) else {
                fail!("task {:?} is not on the task list", id.as_str());
            };
            let kind = &self.kinds[&row.kind].1;
            let changed = if fixed.task_sha256 != row.sha256 {
                "file"
            } else if fixed.key_sha256 != row.key.sha256 {
                "key"
            } else if fixed.kind_sha256.as_str() != kind {
                "kind definition"
            } else {
                continue;
            };
            fail!(
                "task {:?}: its {changed} changed after the version was fixed; a change needs a \
                 new task id or kind name, and a new version",
                id.as_str()
            );
        }
        Ok(())
    }
}

fn definition(value: Value) -> Result<Definition> {
    let kind: Definition = jcs::from_value_objects(value)?;
    match &kind.task {
        Shape::Record { schema, .. } if schema.as_str() != TASK_SCHEMA => {
            fail!("unknown record {:?}", schema.as_str())
        }
        Shape::Record { .. } if !kind.scoring.is_empty() => fail!("a record holds its own scoring"),
        Shape::Fields(_) if kind.scoring.is_empty() => fail!("defines no way to score"),
        _ if kind.result.is_empty() => fail!("defines no result"),
        _ => Ok(kind),
    }
}

/// Checks that `object` has exactly `fields`. An error names the field, never its value.
fn check_fields(
    fields: &Fields,
    mut object: Map<String, Value>,
    root: &Path,
    key: &Digest,
) -> Result<()> {
    for (name, field) in fields {
        let label = format!("field {:?}", name.as_str());
        let Some(value) = object.remove(name.as_str()) else {
            fail!("{label} is missing");
        };
        if !holds(*field, &value, root, key).map_err(within(&label))? {
            fail!("{label} is not a valid {}", serde_json::to_string(field)?);
        }
    }
    match object.keys().next() {
        Some(name) => fail!("field {name:?} is not in the kind's definition"),
        None => Ok(()),
    }
}

fn holds(field: Field, value: &Value, root: &Path, key: &Digest) -> Result<bool> {
    fn is<T: DeserializeOwned>(value: &Value) -> bool {
        T::deserialize(value).is_ok()
    }
    let filled = value.as_array().is_some_and(|items| !items.is_empty());
    Ok(match field {
        Field::Text => is::<Text>(value),
        Field::Texts => filled && is::<Vec<Text>>(value),
        Field::Flag => value.is_boolean(),
        Field::Count => value.is_u64(),
        Field::Seconds => value.as_u64().is_some_and(|seconds| seconds > 0),
        Field::Commit => is::<Commit>(value),
        Field::Digest => is::<Digest>(value),
        Field::Digests => filled && is::<Vec<Digest>>(value),
        Field::KeyDigest => value.as_str() == Some(key.as_str()),
        Field::File => match jcs::from_value_objects::<PathDigest>(value.clone()) {
            Ok(file) => sha256_hex(&read(root, &file.path)?) == file.sha256.as_str(),
            Err(_) => false,
        },
    })
}

/// Refuses a name that another owner has, ignoring case and spaces.
fn claim(names: &mut HashMap<String, String>, name: &Text, owner: &str) -> Result<()> {
    let folded: String = name.as_str().split_whitespace().collect();
    if let Some(first) = names.insert(folded.to_lowercase(), owner.to_owned()) {
        fail!(
            "{owner}: the name {:?} is already used by {first}",
            name.as_str()
        );
    }
    Ok(())
}

/// `path` under `root`: plain names only, and no symlink on the way.
fn inside(root: &Path, path: &Text) -> Result<PathBuf> {
    let mut full = root.to_path_buf();
    for part in Path::new(path.as_str()).components() {
        let Component::Normal(part) = part else {
            fail!("the path must stay inside the list's folder");
        };
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_symlink() => fail!("the path goes through a symlink"),
            Ok(_) => {}
            Err(error) => fail!("{}", error.kind()),
        }
    }
    Ok(full)
}

fn read(root: &Path, path: &Text) -> Result<Vec<u8>> {
    read_file(&inside(root, path)?)
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    if !path.is_file() {
        fail!("not a regular file");
    }
    fs::read(path).map_err(|error| Error(error.kind().to_string()))
}

/// The tree hash of a build key. It covers a symlink's target text only, so a symlink is refused.
fn folder_hash(dir: &Path) -> Result<String> {
    let mut linked = false;
    let walked = walk(dir, true, &mut |_, meta| {
        linked |= meta.is_symlink();
        Ok(())
    });
    match walked.and_then(|()| tree::hash(dir)) {
        _ if linked => fail!("the folder holds a symlink"),
        // The message would quote the key's path.
        Err(_) => fail!("not a readable folder"),
        hash => hash,
    }
}

/// Parses JSON and hashes its canonical form.
fn parse(bytes: &[u8]) -> Result<(Value, String)> {
    jcs::reject_duplicate_names(bytes)?;
    let value = serde_json::from_slice(bytes)?;
    let sha256 = hash(&value)?;
    Ok((value, sha256))
}

fn hash(value: &Value) -> Result<String> {
    Ok(sha256_hex(jcs::canonical(value)?.as_bytes()))
}

fn within(label: &str) -> impl Fn(Error) -> Error {
    move |error| Error(format!("{label}: {}", error.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::symlink;

    /// A private copy of the invented list in `fixtures/registry`.
    struct Bench {
        dir: tempfile::TempDir,
        list: Value,
    }

    impl Bench {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/registry");
            walk(&from, true, &mut |path, meta| {
                let to = dir.path().join(path.strip_prefix(&from).unwrap());
                if meta.is_file() {
                    fs::create_dir_all(to.parent().unwrap())?;
                    fs::write(to, fs::read(path)?)?;
                }
                Ok(())
            })
            .unwrap();
            let list = fs::read(dir.path().join("list.json")).unwrap();
            let list = serde_json::from_slice(&list).unwrap();
            Self { dir, list }
        }

        fn write(&self, path: &str, text: &str) {
            fs::write(self.dir.path().join(path), text).unwrap();
        }

        /// Edits the task file of a row and lists its new hash.
        fn edit(&mut self, row: usize, change: impl FnOnce(&mut Value)) {
            let row = &mut self.list["tasks"][row];
            let path = self.dir.path().join(row["file"].as_str().unwrap());
            let mut task = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            change(&mut task);
            row["sha256"] = json!(hash(&task).unwrap());
            fs::write(path, task.to_string()).unwrap();
        }

        /// Adds a row with the key of `row` and its own id, kind and task file.
        fn add(&mut self, row: usize, id: &str, kind: &str, task: &Value) {
            let mut new = self.list["tasks"][row].clone();
            new["id"] = json!(id);
            new["other_names"] = json!([]);
            new["kind"] = json!(kind);
            new["file"] = json!(format!("{id}.json"));
            new["sha256"] = json!(hash(task).unwrap());
            self.write(&format!("{id}.json"), &task.to_string());
            self.list["tasks"].as_array_mut().unwrap().push(new);
        }

        fn check(&self) -> Result<Registry> {
            self.write("list.json", &self.list.to_string());
            Registry::check(&self.dir.path().join("list.json"))
        }

        /// The refusal, which must hold every one of `parts`.
        #[track_caller]
        fn refused(&self, parts: &[&str]) -> String {
            let error = self.check().unwrap_err().0;
            for part in parts {
                assert!(error.contains(part), "{part:?} not in {error:?}");
            }
            error
        }
    }

    #[test]
    fn each_shipped_kind_passes_and_a_new_kind_is_only_data() {
        let mut bench = Bench::new();
        assert_eq!(bench.check().unwrap().tasks.len(), 4);
        bench.list["kinds"]["quiz"] = json!({
            "task": {"fields": {"question": "text"}},
            "scoring": {"exact": {"ignore_case": "flag"}},
            "result": {"points": "count"}
        });
        let quiz = json!({"question": "2 + 2?", "scoring": {"exact": {"ignore_case": true}}});
        bench.add(0, "quiz-1", "quiz", &quiz);
        bench.list["kinds"]["plan"] = json!({
            "task": {"record": {"schema": TASK_SCHEMA, "role": "planner"}},
            "result": {"completed": "flag"}
        });
        let mut plan: Value = serde_json::from_str(crate::record::tests::TASK).unwrap();
        plan["role"] = json!("planner");
        plan["key"]["files"] = json!([]);
        bench.add(3, "plan-1", "plan", &plan);
        assert_eq!(bench.check().unwrap().tasks.len(), 6);
        // The role comes from the definition, so a builder record does not fit the new kind.
        bench.edit(5, |task| task["role"] = json!("builder"));
        bench.refused(&["row 6 (task \"plan-1\")", "role"]);
    }

    #[test]
    fn a_repeated_name_is_refused_with_both_rows() {
        for (id, other_name) in [
            ("easy-1", "other"),
            ("Easy-1", "other"),
            ("new", "easy-1"),
            ("new", "Lighthouse  Question"),
        ] {
            let mut bench = Bench::new();
            bench.list["tasks"][1]["id"] = json!(id);
            bench.list["tasks"][1]["other_names"] = json!([other_name]);
            bench.refused(&["row 1 (task \"easy-1\")", &format!("row 2 (task {id:?})")]);
        }
    }

    #[test]
    fn a_changed_task_or_key_is_refused_without_showing_the_key() {
        let hidden = |error: String, bench: &Bench, row: usize| {
            let sha256 = &bench.list["tasks"][row]["key"]["sha256"];
            for secret in ["invented", "keys/", "bar", sha256.as_str().unwrap()] {
                assert!(!error.contains(secret), "{secret:?} in {error:?}");
            }
        };
        let bench = Bench::new();
        bench.write("easy-1.json", "{}");
        bench.refused(&["row 1 (task \"easy-1\")", "file: changed"]);
        for (row, id, key) in [
            (1, "easy-2", "keys/easy-2"),
            (3, "build-1", "keys/build-1/tests/bar.txt"),
        ] {
            let bench = Bench::new();
            bench.write(key, "invented change");
            hidden(bench.refused(&[id, "key: changed"]), &bench, row);
        }
        let mut bench = Bench::new();
        bench.list["tasks"][0]["key"]["sha256"] = json!("ABC");
        hidden(bench.refused(&["row 1: key: must"]), &bench, 0);
        // The folder matches its row, but not the record in the row's task file.
        let mut bench = Bench::new();
        bench.edit(3, |task| {
            task["key"]["files"][0]["sha256"] = json!("0".repeat(64))
        });
        hidden(bench.refused(&["build-1", "key: a file"]), &bench, 3);
        // The record's parser would quote this test name.
        bench.edit(3, |task| task["key"]["f2p"] = json!([" tests::bar"]));
        hidden(bench.refused(&["build-1", "agent-bench record"]), &bench, 3);
        let mut bench = Bench::new();
        bench.list["versions"]["1"]["easy-1"]["key_sha256"] = json!("keys/");
        hidden(bench.refused(&["version \"1\": each task"]), &bench, 0);
        let mut bench = Bench::new();
        bench.edit(2, |task| task["cases_sha256"] = json!("0".repeat(64)));
        hidden(bench.refused(&["review-1", "\"key_digest\""]), &bench, 2);
        let mut bench = Bench::new();
        symlink("bar.txt", bench.dir.path().join("keys/build-1/tests/link")).unwrap();
        hidden(bench.refused(&["build-1", "holds a symlink"]), &bench, 3);
        bench.list["tasks"][3]["key"]["path"] = json!("keys/easy-1");
        hidden(bench.refused(&["build-1", "a readable folder"]), &bench, 3);
    }

    #[test]
    fn a_kind_without_a_definition_is_refused() {
        let mut bench = Bench::new();
        bench.list["tasks"][0]["kind"] = json!("riddle");
        bench.refused(&["row 1 (task \"easy-1\")", "\"riddle\" has no definition"]);
    }

    #[test]
    fn an_easy_task_has_valid_fields_and_one_way_to_score() {
        let both = json!({"judge": {}, "program": {}});
        for (field, value, expected) in [
            ("scoring", json!({}), "exactly one of: judge, program"),
            ("scoring", both, "exactly one of"),
            ("scoring", json!({"guess": {}}), "exactly one of"),
            ("wall_cap_s", json!(0), "\"wall_cap_s\" is not"),
            ("hint", json!("none"), "\"hint\" is not in"),
        ] {
            let mut bench = Bench::new();
            bench.edit(0, |task| task[field] = value);
            bench.refused(&["row 1 (task \"easy-1\")", expected]);
        }
        let bench = Bench::new();
        bench.write("score", "exit 1");
        bench.refused(&["row 1 (task \"easy-1\")", "\"program\" is not"]);
    }

    /// Each row agrees with its files after the change; only the version still differs.
    #[test]
    fn a_fixed_version_never_changes() {
        let mut bench = Bench::new();
        bench.list["versions"] = json!({});
        bench.refused(&["names no bench version"]);
        let mut bench = Bench::new();
        bench.list["tasks"].as_array_mut().unwrap().remove(3);
        bench.refused(&["version \"1\": task \"build-1\" is not on the task list"]);
        let mut bench = Bench::new();
        bench.edit(2, |task| task["case"] = json!("X02"));
        bench.refused(&["version \"1\": task \"review-1\": its file changed"]);
        let mut bench = Bench::new();
        bench.write("keys/easy-1", "new");
        bench.list["tasks"][0]["key"]["sha256"] = json!(sha256_hex(b"new"));
        bench.refused(&["version \"1\": task \"easy-1\": its key changed"]);
        let mut bench = Bench::new();
        bench.list["kinds"]["easy"]["scoring"]["guess"] = json!({});
        bench.refused(&["version \"1\": task \"easy-1\": its kind definition changed"]);
    }

    #[test]
    fn files_stay_in_the_list_folder() {
        let outside = tempfile::tempdir().unwrap();
        let absolute = outside.path().join("key");
        fs::write(&absolute, "outside").unwrap();
        for (path, expected) in [
            ("keys/missing", "not found"),
            ("keys", "not a regular file"),
            ("../key", "inside the list's folder"),
            (absolute.to_str().unwrap(), "inside the list's folder"),
            ("link", "symlink"),
            ("folder/key", "symlink"),
        ] {
            let mut bench = Bench::new();
            symlink(&absolute, bench.dir.path().join("link")).unwrap();
            symlink(outside.path(), bench.dir.path().join("folder")).unwrap();
            bench.list["tasks"][0]["key"]["path"] = json!(path);
            bench.refused(&["row 1 (task \"easy-1\"): key: ", expected]);
        }
    }
}
