//! Build-time notice assembly and publication gate over the actual relinked tree.
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_slice, json, to_value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

mod audit;
mod sources;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inputs {
    schema: u32,
    source_release: sources::Release,
    accepted: BTreeSet<String>,
    required_components: BTreeSet<String>,
    omitted_grammars: BTreeSet<String>,
    #[serde(default)]
    binary_inputs: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    native_exclusions: BTreeMap<String, NativeExclusion>,
    entries: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    version: String,
    source: String,
    licenses: Vec<String>,
    #[serde(default)]
    components: BTreeSet<String>,
    #[serde(default)]
    outputs: Vec<String>,
    #[serde(default)]
    notice_files: Vec<PathBuf>,
    #[serde(default)]
    source_roots: Vec<PathBuf>,
    #[serde(default)]
    source_material: Option<sources::Producer>,
    #[serde(default)]
    notice_hashes: BTreeMap<PathBuf, String>,
    #[serde(default)]
    checks: Vec<PathBuf>,
    #[serde(default)]
    unresolved: Vec<String>,
    #[serde(default)]
    output_name: Option<String>,
    #[serde(default)]
    cargo_reports: Vec<PathBuf>,
    #[serde(default)]
    cargo_source_licenses: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    native_bindings: Vec<NativeBinding>,
    #[serde(default)]
    upstream_distribution: Option<String>,
    #[serde(default)]
    embedded: Vec<String>,
    #[serde(default)]
    grammar: Option<String>,
    #[serde(default)]
    grant: Option<Grant>,
}

/// The license record for third-party artwork, bound to the exact bytes it covers.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    license: String,
    record: PathBuf,
    assets: BTreeMap<PathBuf, String>,
}

/// Entries that ship only under a grant record.
const GRANTED_ENTRIES: &[&str] = &["accelerando-artwork"];

#[derive(Deserialize, Serialize)]
struct File {
    owner: String,
    source: String,
    path: String,
    sha256: String,
}

#[derive(Deserialize, Serialize)]
struct Binary {
    owner: String,
    sha256: String,
    embedded: Vec<String>,
    native_dependencies: Vec<String>,
}

#[derive(Deserialize)]
struct NativeExclusion {
    versions: BTreeSet<String>,
    reason: String,
    #[serde(default)]
    forbidden_features: BTreeSet<String>,
}

#[derive(Deserialize, Serialize)]
struct NativeBinding {
    name: String,
    version: String,
    notice: String,
    #[serde(default)]
    features: BTreeSet<String>,
    #[serde(default)]
    forbidden_features: BTreeSet<String>,
    #[serde(default)]
    build_package: Option<(String, String)>,
}

#[derive(Deserialize, Serialize)]
struct NativePackage {
    name: String,
    version: String,
    features: BTreeSet<String>,
    origin: String,
}

#[derive(Debug, Deserialize, Serialize)]
struct NativeBinary {
    root: (String, String),
    packages: BTreeSet<(String, String)>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AuditException {
    root: String,
    package: (String, String),
    graph_sha256: String,
    reason: String,
    evidence: String,
}

#[derive(Deserialize, Serialize)]
struct Report {
    schema: u32,
    source_release: sources::Release,
    entries: Vec<Entry>,
    files: Vec<File>,
    binaries: BTreeMap<String, Binary>,
    notice_obligations: BTreeMap<String, String>,
    source_obligations: BTreeMap<String, BTreeMap<String, String>>,
    notice_gaps: Vec<String>,
    findings: Vec<String>,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("archive-notices: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, input, tree, output] if command == "generate" => {
            generate(Path::new(input), Path::new(tree), Path::new(output))?;
        }
        [command, output] if command == "check" => check(Path::new(output))?,
        [command, dir] if command == "check-urls" => check_urls(Path::new(dir))?,
        [command, notices, output] if command == "sources" => {
            sources::generate(Path::new(notices), Path::new(output))?;
        }
        [command, notices, output] if command == "check-sources" => {
            sources::check(Path::new(notices), Path::new(output))?;
        }
        [command, build, modules, licenses, go_version] if command == "check-go" => check_go(
            &fs::read(Path::new(build))?,
            &fs::read_to_string(Path::new(modules))?,
            &fs::read_to_string(Path::new(licenses))?,
            go_version.to_str().ok_or("invalid Go version")?,
        )?,
        [
            command,
            report,
            output,
            binaries,
            tree,
            supplements,
            native_tree,
            context,
        ] if command == "cargo-texts" => {
            cargo_texts(
                Path::new(report),
                Path::new(output),
                Path::new(binaries),
                Path::new(tree),
                Path::new(supplements),
                Path::new(native_tree),
                Path::new(context),
            )?;
        }
        [command, context, lock, binaries, tree, native_tree, output]
            if command == "inspect-audit" =>
        {
            audit::inspect(
                Path::new(context),
                Path::new(lock),
                Path::new(binaries),
                Path::new(tree),
                Path::new(native_tree),
                Path::new(output),
            )?;
        }
        [command, exceptions, input, output] if command == "propose-audit-renewal" => {
            audit::propose(Path::new(exceptions), Path::new(input), Path::new(output))?;
        }
        [command, file, blob] if command == "require-embedded" => {
            let (file, blob) = (Path::new(file), Path::new(blob));
            if !embeds(&fs::read(file)?, &fs::read(blob)?) {
                return Err(
                    format!("{} lacks the bytes of {}", file.display(), blob.display()).into(),
                );
            }
        }
        [command, observation, exceptions, name, version] if command == "prove-audit-omission" => {
            audit::prove_omission(
                Path::new(observation),
                Path::new(exceptions),
                name.to_str().ok_or("invalid crate name")?,
                version.to_str().ok_or("invalid crate version")?,
            )?;
        }
        _ => {
            return Err(
                "usage: archive-notices generate INPUT.json RELINKED-TREE OUTPUT | check OUTPUT | sources NOTICES OUTPUT | check-sources NOTICES OUTPUT"
                    .into(),
            );
        }
    }
    Ok(())
}

fn check_go(build: &[u8], modules: &str, licenses: &str, go_version: &str) -> Result<()> {
    let info: serde_json::Value = serde_json::from_slice(build)?;
    if info["GoVersion"].as_str() != Some(format!("go{go_version}").as_str()) {
        return Err("Go toolchain does not match binary".into());
    }
    let covered: BTreeSet<_> = licenses
        .lines()
        .filter_map(|row| row.split_once(',').map(|(name, _)| name))
        .collect();
    for dependency in info["Deps"]
        .as_array()
        .ok_or("Go build information has no dependencies")?
    {
        let path = dependency["Path"].as_str().ok_or("Go module has no path")?;
        let version = dependency["Version"]
            .as_str()
            .ok_or("Go module has no version")?;
        let mut header = format!("# {path} {version}");
        if let Some(replacement) = dependency["Replace"].as_object() {
            let replacement_path = replacement["Path"]
                .as_str()
                .ok_or("Go replacement has no path")?;
            header.push_str(&format!(" => {replacement_path}"));
            if let Some(version) = replacement["Version"]
                .as_str()
                .filter(|version| !version.is_empty())
            {
                header.push(' ');
                header.push_str(version);
            }
        }
        if !modules.lines().any(|line| line == header) {
            return Err(format!(
                "Go binary dependency is absent from pinned vendor modules: {header}"
            )
            .into());
        }
        let replacement_path = dependency["Replace"]["Path"].as_str();
        if !covered.iter().any(|name| {
            std::iter::once(path).chain(replacement_path).any(|path| {
                *name == path
                    || name
                        .strip_prefix(path)
                        .is_some_and(|suffix| suffix.starts_with('/'))
            })
        }) {
            return Err(format!("Go module lacks a license report entry: {path}@{version}").into());
        }
    }
    Ok(())
}

fn cargo_identity(package: &serde_json::Value) -> Result<(String, String)> {
    Ok((
        package["name"]
            .as_str()
            .ok_or("missing Cargo name")?
            .to_owned(),
        package["version"]
            .as_str()
            .ok_or("missing Cargo version")?
            .to_owned(),
    ))
}

fn audit_packages(binary: &Path) -> Result<Vec<serde_json::Value>> {
    let audit = Command::new("rust-audit-info").arg(binary).output()?;
    if !audit.status.success() {
        return Err(format!("missing Rust dependency evidence: {}", binary.display()).into());
    }
    let report: serde_json::Value = serde_json::from_slice(&audit.stdout)?;
    Ok(report["packages"]
        .as_array()
        .ok_or("empty binary Cargo evidence")?
        .clone())
}

fn check_binary_crates(
    binary: &Path,
    packages: &[serde_json::Value],
    shipped: &BTreeSet<(String, String)>,
    exceptions: &[AuditException],
    used: &mut BTreeSet<usize>,
    graph_sha256: &str,
) -> Result<NativeBinary> {
    let roots = packages
        .iter()
        .filter(|package| package["root"].as_bool() == Some(true))
        .collect::<Vec<_>>();
    let [root] = roots.as_slice() else {
        return Err(format!("{}: expected exactly one Rust audit root", binary.display()).into());
    };
    let root = cargo_identity(root)?;
    let mut runtime = BTreeSet::new();
    for package in packages {
        match package.get("kind") {
            None => {}
            Some(kind) if kind == "runtime" => {}
            Some(kind) if kind == "build" => continue,
            Some(kind) => {
                return Err(format!("{}: unknown Rust audit kind {kind}", binary.display()).into());
            }
        }
        runtime.insert(cargo_identity(package)?);
    }
    if !runtime.contains(&root) || !shipped.contains(&root) {
        return Err(format!(
            "{}: Rust audit root {root:?} absent from runtime Cargo tree",
            binary.display()
        )
        .into());
    }
    let mut missing = Vec::new();
    for package in runtime.difference(shipped) {
        if let Some(index) = exceptions
            .iter()
            .position(|exception| exception.root == root.0 && &exception.package == package)
        {
            if exceptions[index].graph_sha256 != graph_sha256 {
                return Err(format!(
                    "{}: Rust audit exception does not match dependency context {graph_sha256}: {:?}",
                    binary.display(),
                    exceptions[index].package
                )
                .into());
            }
            used.insert(index);
        } else {
            missing.push(package);
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "{}: audited Rust dependencies absent from Cargo tree for {root:?}: {missing:?}",
            binary.display()
        )
        .into());
    }
    Ok(NativeBinary {
        root,
        // Native bindings still consume the complete audit graph, including build packages.
        packages: packages.iter().map(cargo_identity).collect::<Result<_>>()?,
    })
}

fn check_audit_exceptions(
    exceptions: &[AuditException],
    used: &BTreeSet<usize>,
    documents: &BTreeMap<String, PathBuf>,
) -> Result<()> {
    for (index, exception) in exceptions.iter().enumerate() {
        if exception.reason.trim().is_empty() || exception.evidence.trim().is_empty() {
            return Err(
                format!("Rust audit exception lacks reason or evidence: {exception:?}").into(),
            );
        }
        if !used.contains(&index) {
            return Err(format!("unused Rust audit exception: {exception:?}").into());
        }
        audit::check_evidence(&exception.evidence, documents)?;
    }
    Ok(())
}

fn binary_crates(
    snapshot: &audit::Snapshot,
    exceptions: &[AuditException],
) -> Result<Vec<NativeBinary>> {
    let mut crates = Vec::new();
    let mut used = BTreeSet::new();
    for binary in &snapshot.binaries {
        crates.push(check_binary_crates(
            &binary.path,
            &binary.packages,
            &snapshot.shipped,
            exceptions,
            &mut used,
            &snapshot.graph_sha256,
        )?);
    }
    if crates.is_empty() {
        return Err("no Rust package evidence in shipped binaries".into());
    }
    check_audit_exceptions(exceptions, &used, &snapshot.context.evidence_documents)?;
    Ok(crates)
}

fn native_packages(tree: &str) -> Result<Vec<NativePackage>> {
    let mut packages: BTreeMap<(String, String), (BTreeSet<String>, String)> = BTreeMap::new();
    for line in tree.lines().filter(|line| !line.trim().is_empty()) {
        let (identity, features) = line
            .strip_suffix(" (*)")
            .unwrap_or(line)
            .split_once(" features=")
            .ok_or("native Cargo tree lacks feature evidence")?;
        let mut fields = identity.split_whitespace();
        let name = fields
            .next()
            .ok_or("native Cargo tree lacks package name")?;
        let version = fields
            .next()
            .and_then(|v| v.strip_prefix('v'))
            .ok_or("native Cargo tree lacks version")?;
        let entry = packages
            .entry((name.into(), version.into()))
            .or_insert_with(|| (BTreeSet::new(), identity.into()));
        entry.0.extend(
            features
                .split(',')
                .filter(|f| !f.is_empty())
                .map(str::to_owned),
        );
    }
    Ok(packages
        .into_iter()
        .map(|((name, version), (features, origin))| NativePackage {
            name,
            version,
            features,
            origin,
        })
        .collect())
}

#[derive(Deserialize)]
struct CargoNotice {
    version: String,
    revision: String,
    files: Vec<PathBuf>,
}

fn supplement_cargo_notice(
    package: &serde_json::Value,
    root: &Path,
    output: &Path,
    notice: &CargoNotice,
) -> Result<()> {
    let vcs: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join(".cargo_vcs_info.json"))?)?;
    if package["version"] != notice.version || vcs["git"]["sha1"] != notice.revision {
        return Err("supplementary Cargo notice does not match the pinned crate".into());
    }
    fs::create_dir_all(output)?;
    for (index, file) in notice.files.iter().enumerate() {
        fs::copy(file, output.join(format!("LICENSE-upstream-{index}")))?;
    }
    fs::write(
        output.join("NOTICE-provenance.json"),
        serde_json::to_vec_pretty(
            &serde_json::json!({"crate": package, "revision": notice.revision, "files": notice.files}),
        )?,
    )?;
    Ok(())
}

// A supplement fills a crate that ships no notice; a notice-less crate whose version or
// revision moves still fails the pin check.
fn supplement_noticeless_crate(
    package: &serde_json::Value,
    root: &Path,
    own_notices: &[PathBuf],
    output: &Path,
    supplements: &BTreeMap<String, CargoNotice>,
) -> Result<()> {
    match package["name"]
        .as_str()
        .and_then(|name| supplements.get(name))
    {
        Some(notice) if own_notices.is_empty() => {
            supplement_cargo_notice(package, root, output, notice)
        }
        _ => Ok(()),
    }
}

fn runtime_crates(tree: &str) -> Result<BTreeSet<(String, String)>> {
    tree.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next().ok_or("Cargo tree has an empty line")?;
            let version = fields
                .next()
                .and_then(|field| field.strip_prefix('v'))
                .ok_or("Cargo tree has no version")?;
            Ok((name.to_owned(), version.to_owned()))
        })
        .collect()
}

fn ckey(p: &Value) -> [Option<&str>; 3] {
    [p["name"].as_str(), p["version"].as_str(), p["id"].as_str()]
}
fn lkey(l: &Value) -> ([Option<&str>; 2], [Option<&str>; 3], Option<&str>) {
    let p = [l["id"].as_str(), l["text"].as_str()];
    (
        p,
        ckey(&l["used_by"][0]["crate"]),
        l["source_path"].as_str(),
    )
}
fn used_crates<'a>(ls: impl Iterator<Item = &'a Value>) -> Result<BTreeSet<(String, String)>> {
    let u = |l: &'a Value| l["used_by"].as_array().into_iter().flatten();
    ls.flat_map(u)
        .map(|u| cargo_identity(&u["crate"]))
        .collect()
}
fn resolve_source_path(license: &mut Value) -> Result<()> {
    if license["source_path"].is_null() {
        return Ok(());
    }
    let normalize = |s: &str| s.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let text = normalize(
        license["text"]
            .as_str()
            .ok_or("Cargo license has no text")?,
    );
    let mut dirs = BTreeSet::new();
    for usage in license["used_by"]
        .as_array()
        .ok_or("Cargo license has no crate coverage")?
    {
        let manifest = usage["crate"]["manifest_path"]
            .as_str()
            .ok_or("Cargo crate has no manifest")?;
        let dir = Path::new(manifest)
            .parent()
            .ok_or("Cargo manifest has no parent")?;
        dirs.insert(fs::canonicalize(dir)?);
    }
    let mut candidates = Vec::new();
    let mut ancestors = BTreeSet::new();
    for dir in &dirs {
        tree_files(dir, &mut candidates)?;
        ancestors.extend(dir.ancestors().skip(1).take_while(|p| p.parent().is_some()));
    }
    for dir in ancestors {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                candidates.push(entry.path());
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    let best = candidates
        .into_iter()
        .find(|path| {
            fs::metadata(path)
                .is_ok_and(|m| m.len() >= text.trim().len() as u64 && m.len() <= 1 << 20)
                && fs::read_to_string(path).is_ok_and(|s| normalize(&s).trim() == text.trim())
        })
        .ok_or_else(|| {
            format!(
                "Cargo license {} has no matching source file for {dirs:?}",
                license["id"]
            )
        })?;
    license["source_path"] = best.to_str().ok_or("Non-UTF-8 Cargo license path")?.into();
    Ok(())
}
fn canonicalize_cargo_report(report: &mut Value) {
    let mut by_id: BTreeMap<String, (usize, Vec<usize>)> = BTreeMap::new();
    if let Some(ls) = report["licenses"].as_array_mut() {
        for l in ls.iter_mut() {
            if let Some(u) = l["used_by"].as_array_mut() {
                u.sort_by(|a, b| {
                    (ckey(&a["crate"]), a["path"].as_str())
                        .cmp(&(ckey(&b["crate"]), b["path"].as_str()))
                });
            }
        }
        ls.sort_by(|a, b| lkey(a).cmp(&lkey(b)));
        for (i, l) in ls.iter_mut().enumerate() {
            if let Some(id) = l["id"].as_str() {
                let e = by_id.entry(id.into()).or_default();
                if let Some(f) = l.get_mut("first_of_kind") {
                    *f = e.1.is_empty().into();
                }
                e.0 += l["used_by"].as_array().map_or(0, Vec::len);
                e.1.push(i);
            }
        }
    }
    if report["licenses"].is_array() && report.get("overview").is_some() {
        let mut rows: Vec<_> = by_id.into_iter().collect();
        rows.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
        report["overview"] = rows
            .into_iter()
            .map(|(id, (c, idx))| json!({"id":id,"name":report["licenses"][idx[0]]["name"],"text":report["licenses"][idx[0]]["text"],"count":c,"indices":idx}))
            .collect();
    }
}

fn cargo_texts(
    report_path: &Path,
    output: &Path,
    binaries: &Path,
    tree: &Path,
    supplements: &Path,
    native_tree: &Path,
    context_path: &Path,
) -> Result<()> {
    let sup: BTreeMap<String, CargoNotice> = from_slice(&fs::read(supplements)?)?;
    let context: audit::Context = from_slice(&fs::read(context_path)?)?;
    let exceptions: Vec<AuditException> = from_slice(&fs::read(&context.exceptions)?)?;
    let parent = output.parent().ok_or("Cargo texts lack parent")?;
    let snapshot = audit::inspect(
        context_path,
        &context.lock_file,
        binaries,
        tree,
        native_tree,
        &parent.join("audit"),
    )?;
    let mut report: Value = from_slice(&fs::read(report_path)?)?;
    report["audit_exceptions"] = to_value(&exceptions)?;
    report["audit_graph_sha256"] = to_value(&snapshot.graph_sha256)?;
    report["audit_context"] = to_value(&snapshot.context)?;
    report["native_packages"] = to_value(native_packages(&fs::read_to_string(native_tree)?)?)?;
    report["native_binaries"] = to_value(binary_crates(&snapshot, &exceptions)?)?;
    write_cargo_texts(report_path, output, &mut report, &snapshot.shipped, &sup)
}

fn write_cargo_texts(
    report_path: &Path,
    output: &Path,
    report: &mut Value,
    shipped: &BTreeSet<(String, String)>,
    supplements: &BTreeMap<String, CargoNotice>,
) -> Result<()> {
    let no_lic = "Cargo report has no licenses";
    let ls = report["licenses"].as_array().ok_or(no_lic)?;
    let f = |l: &&Value| l["id"].as_str().and_then(source_obligation).is_some();
    let source_crates = used_crates(ls.iter().filter(f))?;
    let mut missing = shipped.clone();
    let crates = report["crates"]
        .as_array_mut()
        .ok_or("Cargo report has no crates")?;
    crates.retain(|e| {
        cargo_identity(&e["package"]).is_ok_and(|id| {
            missing.remove(&id);
            shipped.contains(&id)
        })
    });
    if !missing.is_empty() {
        return Err(format!("binary crates lack Cargo license metadata: {missing:?}").into());
    }
    crates.sort_by(|a, b| ckey(&a["package"]).cmp(&ckey(&b["package"])));
    let out_parent = output.parent().ok_or("Cargo output has no parent")?;
    for (index, entry) in crates.iter_mut().enumerate() {
        let pkg = &entry["package"];
        let m = pkg["manifest_path"].as_str();
        let p = Path::new(m.ok_or("Cargo crate has no manifest")?).parent();
        let root = fs::canonicalize(p.ok_or("Cargo manifest has no parent")?)?;
        if source_crates.contains(&cargo_identity(pkg)?) && !pkg["source"].is_null() {
            sources::retain_crate(entry, &root, out_parent)?;
        }
        if entry["package"]["license"].as_str() == Some("CC-PDDC") {
            let vcs: Value = from_slice(&fs::read(root.join(".cargo_vcs_info.json"))?)?;
            entry["source_revision"] = vcs["git"]["sha1"].clone();
        }
        let notices = notice_files(&root)?;
        let dir = output.join(index.to_string());
        for file in &notices {
            let target = dir.join(file.strip_prefix(&root)?);
            fs::create_dir_all(target.parent().ok_or("notice has no parent")?)?;
            fs::copy(file, target)?;
        }
        supplement_noticeless_crate(&entry["package"], &root, &notices, &dir, supplements)?;
    }
    let licenses = report["licenses"].as_array_mut().ok_or(no_lic)?;
    for license in licenses.iter_mut() {
        resolve_source_path(license)?;
        let used = license["used_by"]
            .as_array_mut()
            .ok_or("Cargo license has no crate coverage")?;
        used.retain(|u| cargo_identity(&u["crate"]).is_ok_and(|id| shipped.contains(&id)));
    }
    licenses.retain(|l| l["used_by"].as_array().is_some_and(|u| !u.is_empty()));
    let covered = used_crates(licenses.iter())?;
    if &covered != shipped {
        let diff: Vec<_> = shipped.difference(&covered).collect();
        return Err(format!("binary crates lack selected license terms: {diff:?}").into());
    }
    canonicalize_cargo_report(report);
    fs::write(report_path, serde_json::to_vec(report)?)?;
    Ok(())
}

fn digest(path: &Path) -> Result<String> {
    let output = Command::new("sha256sum").arg("--").arg(path).output()?;
    let text = std::str::from_utf8(&output.stdout)?;
    let hash = text.get(..64).unwrap_or("");
    if !output.status.success() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!("cannot hash {}", path.display()).into());
    }
    Ok(hash.to_owned())
}

/// Whether `bytes` contains `blob` verbatim; an empty blob proves nothing.
fn embeds(bytes: &[u8], blob: &[u8]) -> bool {
    !blob.is_empty() && bytes.windows(blob.len()).any(|part| part == blob)
}

fn output_name(path: &str) -> Result<&str> {
    let name = path
        .strip_prefix("/nix/store/")
        .ok_or("output is not a store path")?;
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return Err(format!("invalid output path: {path}").into());
    }
    Ok(name)
}

fn tree_files(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Ok(());
    }
    if metadata.is_dir() {
        let mut entries = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            tree_files(&entry.path(), files)?;
        }
    } else if metadata.is_file() {
        files.push(path.to_owned());
    } else {
        return Err(format!("unsupported file: {}", path.display()).into());
    }
    Ok(())
}

fn is_elf(path: &Path) -> Result<bool> {
    let mut header = [0; 4];
    Ok(fs::File::open(path)?.read(&mut header)? == 4 && &header == b"\x7fELF")
}

fn is_notice_file(file: &Path) -> bool {
    let name = file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    [
        "license",
        "licence",
        "unlicense",
        "copying",
        "copyright",
        "notice",
        "authors",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
        || name.ends_with(".license")
}

fn notice_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    tree_files(root, &mut files)?;
    files.retain(|file| is_notice_file(file));
    Ok(files)
}

fn source_obligation(license: &str) -> Option<&'static str> {
    if license == "GPL-2.0-only WITH GCC-exception-2.0" {
        Some(
            "The linking exception permits distributing compiled combinations under other terms. Preserve COPYING and the exception. GPLv2 still applies to modifications and distribution outside the exception; retain the exact library source and patches for eon-igae.15.7.",
        )
    } else if license == "GPL-3.0-or-later WITH GCC-exception-3.1" {
        Some(
            "Provide corresponding source for the distributed GCC runtime itself. Preserve the exception; confirm its eligible compilation conditions for the binaries using it.",
        )
    } else if license.starts_with("GPL-") || license.starts_with("AGPL-") {
        Some(
            "Provide complete corresponding source, including modifications and scripts that control compilation and installation, by a method the license permits.",
        )
    } else if license.starts_with("LGPL-") {
        Some(
            "Provide the exact covered library source and modifications. Verify that users can use a modified library through suitable shared linking or provide the materials and instructions needed to relink.",
        )
    } else if license == "MPL-2.0" {
        Some(
            "Tell recipients where to obtain the exact MPL-covered source and modifications, under the MPL.",
        )
    } else {
        None
    }
}

fn validate_native(
    report: &serde_json::Value,
    entry: &Entry,
    exclusions: &BTreeMap<String, NativeExclusion>,
) -> Result<BTreeMap<(String, String), BTreeSet<String>>> {
    let packages: Vec<NativePackage> = serde_json::from_value(
        report
            .get("native_packages")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
    )?;
    for record in report["crates"].as_array().ok_or("missing Cargo crates")? {
        let package = &record["package"];
        let (name, version) = cargo_identity(package)?;
        let c_builder = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|dependency| {
                dependency["kind"] == "build"
                    && matches!(
                        dependency["name"].as_str(),
                        Some("cc" | "cmake" | "autotools" | "cxx-build")
                    )
            });
        if (name.ends_with("-sys")
            || name.ends_with("_sys")
            || package["links"].as_str().is_some()
            || c_builder)
            && !entry
                .native_bindings
                .iter()
                .any(|b| b.name == name && b.version == version)
            && !exclusions.get(&name).is_some_and(|e| {
                e.versions.contains(&version)
                    && !e.reason.trim().is_empty()
                    && package["source"] == "registry+https://github.com/rust-lang/crates.io-index"
                    && packages.iter().any(|p| {
                        p.name == name
                            && p.version == version
                            && e.forbidden_features.is_disjoint(&p.features)
                    })
            })
        {
            return Err(format!("unclassified native dependency {name} {version}").into());
        }
    }
    for binding in &entry.native_bindings {
        let original = report["crates"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| {
                r["package"]["name"] == binding.name && r["package"]["version"] == binding.version
            })
            .ok_or_else(|| {
                format!(
                    "native notice {} lacks its runtime Rust binding",
                    binding.notice
                )
            })?;
        let source = original["package"]["source"]
            .as_str()
            .ok_or("native Rust binding has no source")?;
        if source != "registry+https://github.com/rust-lang/crates.io-index"
            && !entry.cargo_source_licenses.contains_key(source)
        {
            return Err(format!(
                "native notice {} has an unreviewed binding source",
                binding.notice
            )
            .into());
        }
        let package = packages
            .iter()
            .find(|p| p.name == binding.name && p.version == binding.version)
            .ok_or_else(|| {
                format!(
                    "native notice {} lacks {} {} in the Cargo graph",
                    binding.notice, binding.name, binding.version
                )
            })?;
        if !binding.features.is_subset(&package.features)
            || !binding.forbidden_features.is_disjoint(&package.features)
            || binding
                .build_package
                .as_ref()
                .is_some_and(|(name, version)| {
                    !packages.iter().any(|p| {
                        &p.name == name
                            && &p.version == version
                            && p.origin == format!("{name} v{version}")
                    })
                })
        {
            return Err(format!(
                "native notice {} does not match the selected build/features",
                binding.notice
            )
            .into());
        }
    }
    let binaries: Vec<NativeBinary> = serde_json::from_value(
        report
            .get("native_binaries")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
    )?;
    let mut notices: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for binary in binaries {
        let native = notices.entry(binary.root).or_default();
        for binding in &entry.native_bindings {
            if binary
                .packages
                .contains(&(binding.name.clone(), binding.version.clone()))
            {
                native.insert(binding.notice.clone());
            }
        }
    }
    Ok(notices)
}

fn notice_obligation(license: &str) -> &'static str {
    match license {
        "0BSD" | "CC0-1.0" | "Unlicense" | "blessing" | "MIT-0" | "LicenseRef-TZ-Public-Domain" => {
            "No mandatory binary attribution; retain the original terms here for provenance."
        }
        "Apache-2.0" | "Apache-2.0 WITH LLVM-exception" | "Apache-2.0 WITH Swift-exception" => {
            "Include the license and upstream NOTICE attribution; mark modified files as applicable. Check the stated exception for embedded portions."
        }
        "OFL-1.1" => {
            "Include font copyright and OFL terms. Preserve OFL for the font, honor reserved font names on modification, and do not sell the font by itself."
        }
        "Bitstream-Vera" | "Arev" | "AMS" => {
            "Preserve original font notices and restrictions on renaming, standalone sale or endorsement where specified."
        }
        "OpenSSL" => {
            "Keep both original OpenSSL and SSLeay terms and acknowledgements, including applicable acknowledgements in advertising."
        }
        "CDLA-Permissive-2.0" => "Provide the agreement text with the redistributed data.",
        "CC-PDDC" => {
            "Retain the original public domain notice and source identity for the approved pwd release."
        }
        "CC-BY-4.0" => {
            "Credit the original authors, identify the source and license, and indicate adaptations such as remapping glyphs. Preserve the recipients' rights under the license."
        }
        license if source_obligation(license).is_some() => {
            "Retain the applicable copyright, license and warranty notices; mark changes as required. See source obligations for this component."
        }
        _ => {
            "Keep the original copyright, terms and disclaimers; honor any restrictions on use of names or endorsement."
        }
    }
}

fn record_source(
    obligations: &mut BTreeMap<String, BTreeMap<String, String>>,
    component: String,
    license: &str,
) {
    if let Some(obligation) = source_obligation(license) {
        obligations
            .entry(component)
            .or_default()
            .insert(license.to_owned(), obligation.to_owned());
    }
}

fn cargo_original_terms(report: &Path, crate_index: usize) -> Result<bool> {
    let directory = report
        .parent()
        .ok_or("Cargo report has no parent")?
        .join("texts")
        .join(crate_index.to_string());
    if !directory.is_dir() {
        return Ok(false);
    }
    for file in notice_files(&directory)? {
        let relative = file.strip_prefix(&directory)?;
        let first = relative.components().next().ok_or("empty notice path")?;
        let name = first.as_os_str().to_string_lossy().to_ascii_lowercase();
        if ["license", "licence", "unlicense", "copying", "copyright"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
            && fs::metadata(file)?.len() > 0
        {
            return Ok(true);
        }
    }
    Ok(false)
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "eon-notice-sources-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn source(&self, index: usize, path: &Path) -> Result<PathBuf> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir()
            || !(name.contains(".tar.") || name.ends_with(".tar") || name.ends_with(".tgz"))
        {
            return Ok(path.to_owned());
        }
        let target = self.0.join(index.to_string());
        fs::create_dir(&target)?;
        let listing = Command::new("tar")
            .args(["--quoting-style=literal", "-tf"])
            .arg(path)
            .output()?;
        if !listing.status.success() {
            return Err(format!("cannot list notice source {}", path.display()).into());
        }
        let mut notices = Vec::new();
        for member in std::str::from_utf8(&listing.stdout)?.lines() {
            if !member.ends_with('/') && is_notice_file(Path::new(member)) {
                notices.extend_from_slice(member.as_bytes());
                notices.push(0);
            }
        }
        if notices.is_empty() {
            return Ok(target);
        }
        let members = self.0.join(format!("{index}.members"));
        fs::write(&members, notices)?;
        let result = Command::new("tar")
            .args([
                "--no-same-owner",
                "--no-same-permissions",
                "--no-recursion",
                "-xf",
            ])
            .arg(path)
            .arg("-C")
            .arg(&target)
            .args(["--null", "-T"])
            .arg(&members)
            .status()?;
        if !result.success() {
            return Err(format!("cannot unpack notice source {}", path.display()).into());
        }
        Ok(target)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn generate(input: &Path, tree: &Path, output: &Path) -> Result<()> {
    let mut inputs: Inputs = serde_json::from_slice(&fs::read(input)?)?;
    if inputs.schema != 1 {
        return Err("unsupported input schema".into());
    }
    // Never overwrite an earlier report or a user-owned directory.
    fs::create_dir(output)?;
    fs::create_dir(output.join("texts"))?;
    let mut findings = Vec::new();
    let mut notice_gaps = Vec::new();
    let mut owners = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut covered = BTreeSet::new();
    let mut files = Vec::new();
    let mut binaries = BTreeMap::new();
    let mut notice_obligations = BTreeMap::new();
    let mut source_obligations = BTreeMap::new();
    let store = tree.join("nix/store");
    let actual = fs::read_dir(&store)?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_| std::io::Error::other("non-UTF-8 store name"))
        })
        .collect::<std::io::Result<BTreeSet<_>>>()?;
    for entry in &mut inputs.entries {
        if let Some(name) = &entry.output_name {
            entry.outputs = actual
                .iter()
                .filter(|path| path.get(33..) == Some(name.as_str()))
                .map(|path| format!("/nix/store/{path}"))
                .collect();
        }
        entry.outputs.retain(|path| {
            output_name(path).is_ok_and(|name| actual.iter().any(|output| output == name))
        });
    }
    let mut needed: BTreeSet<_> = inputs
        .entries
        .iter()
        .filter(|entry| {
            entry
                .outputs
                .iter()
                .any(|path| output_name(path).is_ok_and(|name| actual.iter().any(|p| p == name)))
        })
        .map(|entry| entry.id.clone())
        .collect();
    needed.extend(inputs.binary_inputs.values().flatten().cloned());
    loop {
        let before = needed.len();
        for entry in &inputs.entries {
            if needed.contains(&entry.id) {
                needed.extend(entry.embedded.iter().cloned());
                needed.extend(entry.native_bindings.iter().map(|b| b.notice.clone()));
            }
        }
        if before == needed.len() {
            break;
        }
    }
    inputs.entries.retain(|entry| needed.contains(&entry.id));
    let scratch = Scratch::new()?;
    let mut source_notices = BTreeMap::new();
    let mut all_notices = Vec::new();
    for entry in &inputs.entries {
        let mut notices = entry.notice_files.clone();
        for root in &entry.source_roots {
            if !source_notices.contains_key(root) {
                let directory = scratch.source(source_notices.len(), root)?;
                source_notices.insert(root.clone(), (notice_files(&directory)?, directory));
            }
            notices.extend(source_notices[root].0.iter().cloned());
        }
        notices.sort();
        notices.dedup();
        all_notices.push(notices);
    }
    for (index, entry) in inputs.entries.iter().enumerate() {
        let mut native_by_root: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        for problem in &entry.unresolved {
            findings.push(format!("{}: {problem}", entry.id));
        }
        for (file, expected) in &entry.notice_hashes {
            if digest(file)? != *expected {
                findings.push(format!(
                    "{}: changed license evidence {}",
                    entry.id,
                    file.display()
                ));
            }
        }
        for file in &entry.checks {
            if fs::read_to_string(file)?.trim() != "passed" {
                findings.push(format!(
                    "{}: dependency notice check failed {}",
                    entry.id,
                    file.display()
                ));
            }
        }
        if entry.id.trim().is_empty() || !ids.insert(entry.id.clone()) {
            findings.push(format!("empty or duplicate entry: {}", entry.id));
        }
        if entry.source.trim().is_empty() || entry.version.trim().is_empty() {
            findings.push(format!("{}: missing source/version", entry.id));
        }
        covered.extend(entry.components.iter().cloned());
        if entry.licenses.is_empty() {
            findings.push(format!("{}: missing license", entry.id));
        }
        for license in &entry.licenses {
            notice_obligations.insert(license.clone(), notice_obligation(license).to_owned());
            record_source(&mut source_obligations, entry.id.clone(), license);
            if !inputs.accepted.contains(license) {
                findings.push(format!("{}: unaccepted license {license}", entry.id));
            }
            if entry.grammar.is_some()
                && (license.starts_with("GPL-") || license.starts_with("AGPL-"))
            {
                findings.push(format!(
                    "{}: strong-copyleft grammar must be omitted",
                    entry.id
                ));
            }
        }
        if let Some(grammar) = &entry.grammar
            && inputs.omitted_grammars.contains(grammar)
        {
            findings.push(format!(
                "{}: omitted grammar has a shipped notice entry",
                entry.id
            ));
        }
        match &entry.grant {
            None if GRANTED_ENTRIES.contains(&entry.id.as_str()) => {
                findings.push(format!("{}: missing grant", entry.id));
            }
            None => {}
            Some(grant) => {
                if !entry.licenses.contains(&grant.license) {
                    findings.push(format!(
                        "{}: grant license {} is not among its licenses",
                        entry.id, grant.license
                    ));
                }
                if !entry.notice_files.contains(&grant.record) {
                    findings.push(format!(
                        "{}: grant record is not among its notices",
                        entry.id
                    ));
                }
                if grant.assets.is_empty() {
                    findings.push(format!("{}: grant covers no assets", entry.id));
                }
                for (asset, expected) in &grant.assets {
                    if digest(asset)? != *expected {
                        findings.push(format!(
                            "{}: grant does not cover asset {}",
                            entry.id,
                            asset.display()
                        ));
                    }
                }
            }
        }
        if all_notices[index].is_empty() && entry.cargo_reports.is_empty() {
            findings.push(format!("{}: missing notice material", entry.id));
        }
        for (number, notice) in all_notices[index].iter().enumerate() {
            let bytes = fs::read(notice)?;
            let source = source_notices
                .iter()
                .find_map(|(root, (_, directory))| {
                    if root == directory {
                        return None;
                    }
                    let relative = notice.strip_prefix(directory).ok()?;
                    Some(format!("{}:{}", root.display(), relative.display()))
                })
                .unwrap_or_else(|| notice.display().to_string());
            if bytes.iter().all(u8::is_ascii_whitespace) {
                findings.push(format!("{}: empty notice {source}", entry.id));
            }
            let name = format!("texts/{index}-{number}.txt");
            fs::write(output.join(&name), bytes)?;
            files.push(File {
                owner: entry.id.clone(),
                source,
                sha256: digest(&output.join(&name))?,
                path: name,
            });
        }
        for (number, source) in entry.cargo_reports.iter().enumerate() {
            let mut report: serde_json::Value = serde_json::from_slice(&fs::read(source)?)?;
            if report["failed"].as_bool() == Some(true) {
                let path = source.with_file_name("error.txt");
                let error = fs::read_to_string(&path).map_err(|error| {
                    format!(
                        "{}: cannot read Cargo diagnostics {}: {error}",
                        entry.id,
                        path.display()
                    )
                })?;
                report["error"] = error.trim().to_owned().into();
            }
            let empty = Vec::new();
            let licenses = report["licenses"].as_array().unwrap_or(&empty);
            let crates = report["crates"].as_array().unwrap_or(&empty);
            if licenses.is_empty() || crates.is_empty() {
                let error = report["error"]
                    .as_str()
                    .filter(|error| !error.is_empty())
                    .unwrap_or("empty Cargo report");
                findings.push(format!("{}: {error}", entry.id));
            } else {
                match validate_native(&report, entry, &inputs.native_exclusions) {
                    Ok(native) => {
                        for (root, dependencies) in native {
                            native_by_root.entry(root).or_default().extend(dependencies);
                        }
                    }
                    Err(error) => findings.push(format!("{}: {error}", entry.id)),
                }
            }
            covered.extend(
                crates
                    .iter()
                    .filter_map(|info| info["package"]["name"].as_str())
                    .map(str::to_owned),
            );
            for license in licenses {
                let id = license["id"]
                    .as_str()
                    .ok_or("Cargo license has no SPDX id")?;
                notice_obligations.insert(id.to_owned(), notice_obligation(id).to_owned());
                if !inputs.accepted.contains(id) && id != "CC-PDDC" {
                    findings.push(format!("{}: unaccepted Cargo license {id}", entry.id));
                }
                for usage in license["used_by"].as_array().into_iter().flatten() {
                    let package = &usage["crate"];
                    let name = package["name"]
                        .as_str()
                        .ok_or("missing Cargo package name")?;
                    let version = package["version"]
                        .as_str()
                        .ok_or("missing Cargo package version")?;
                    let component = format!("{} / {name} {version}", entry.id);
                    record_source(&mut source_obligations, component.clone(), id);
                    let crate_index = crates
                        .iter()
                        .position(|record| record["package"]["id"] == package["id"]);
                    if id == "CC-PDDC" {
                        let approved = if let Some(index) = crate_index {
                            name == "pwd"
                                && version == "1.4.0"
                                && entry.components.contains("nushell")
                                && package["repository"] == "https://gitlab.com/pwoolcoc/pwd.git"
                                && crates[index]["source_revision"]
                                    == "2ce52c5c855f9d116a4a746aaa39030a50bcd046"
                                && digest(&source.with_file_name(format!("texts/{index}/LICENSE")))?
                                    == "88a49ec7b8c2a0ab11d597889a39e2bb631eee8c3b184d1d0dbd2ea15388bb9b"
                        } else {
                            false
                        };
                        if !approved {
                            findings.push(format!("{component}: unaccepted CC-PDDC license"));
                        }
                    }
                    let uses_package_terms = package["source"].is_null()
                        && entry.licenses.iter().any(|license| license == id)
                        && !all_notices[index].is_empty();
                    let uses_pinned_source_terms = package["source"]
                        .as_str()
                        .and_then(|source| entry.cargo_source_licenses.get(source))
                        .is_some_and(|licenses| licenses.iter().any(|license| license == id));
                    if license["source_path"].is_null()
                        && !uses_package_terms
                        && !uses_pinned_source_terms
                    {
                        let has_terms = match crate_index {
                            Some(index) => cargo_original_terms(source, index)?,
                            None => false,
                        };
                        if !has_terms {
                            match &entry.upstream_distribution {
                                Some(distributor) if source_obligation(id).is_none() => {
                                    notice_gaps.push(format!("{component}: Cargo metadata declares {id}; the vendored source lacks the original notice. This crate is distributed as part of {distributor}."));
                                }
                                _ => findings
                                    .push(format!("{component}: missing original {id} notice")),
                            }
                        }
                    }
                }
            }
            let name = format!("texts/{index}-cargo-{number}.json");
            fs::write(output.join(&name), serde_json::to_vec_pretty(&report)?)?;
            files.push(File {
                owner: entry.id.clone(),
                source: source.display().to_string(),
                sha256: digest(&output.join(&name))?,
                path: name,
            });
        }
        for path in &entry.outputs {
            let name = output_name(path)?;
            if owners.insert(name.to_owned(), &entry.id).is_some() {
                findings.push(format!("duplicate output owner: {path}"));
            }
            if !store.join(name).exists() {
                continue;
            }
            let mut contained = Vec::new();
            tree_files(&store.join(name), &mut contained)?;
            for file in contained {
                if !is_elf(&file)? {
                    continue;
                }
                let relative = file
                    .strip_prefix(tree)?
                    .to_str()
                    .ok_or("non-UTF-8 binary path")?
                    .to_owned();
                let embedded = inputs
                    .binary_inputs
                    .get(&relative)
                    .unwrap_or(&entry.embedded);
                let mut native_dependencies = BTreeSet::new();
                if !entry.native_bindings.is_empty()
                    && !inputs.binary_inputs.contains_key(&relative)
                {
                    let packages = audit_packages(&file)?;
                    for root in packages
                        .iter()
                        .filter(|p| p["root"].as_bool() == Some(true))
                    {
                        match native_by_root.get(&cargo_identity(root)?) {
                            Some(dependencies) => {
                                native_dependencies.extend(dependencies.iter().cloned())
                            }
                            None => findings.push(format!(
                                "{}: {relative} has no native Cargo-root binding",
                                entry.id
                            )),
                        }
                    }
                }
                if embedded.is_empty() {
                    findings.push(format!(
                        "{}: unaccounted static content in {}",
                        entry.id,
                        file.display()
                    ));
                }
                let dependencies = embedded.iter().filter_map(|id| {
                    inputs
                        .entries
                        .iter()
                        .find(|dependency| &dependency.id == id)
                });
                let rust = dependencies.filter(|dependency| {
                    dependency.id.starts_with("rust-")
                        && dependency.id.ends_with("standard-library")
                });
                for stdlib in rust {
                    let comments = Command::new("readelf")
                        .args(["-p", ".comment"])
                        .arg(&file)
                        .output()?;
                    if !String::from_utf8_lossy(&comments.stdout)
                        .contains(&format!("rustc version {} (", stdlib.version))
                    {
                        findings.push(format!(
                            "{}: {relative} lacks evidence of Rust {}",
                            entry.id, stdlib.version
                        ));
                    }
                }
                binaries.insert(
                    relative.clone(),
                    Binary {
                        owner: entry.id.clone(),
                        sha256: digest(&file)?,
                        embedded: embedded.clone(),
                        native_dependencies: native_dependencies.into_iter().collect(),
                    },
                );
            }
        }
    }
    for entry in &inputs.entries {
        for id in &entry.embedded {
            if !ids.contains(id) {
                findings.push(format!("{}: missing embedded dependency {id}", entry.id));
            }
        }
        for binding in &entry.native_bindings {
            if !ids.contains(&binding.notice) {
                findings.push(format!(
                    "{}: missing native notice {}",
                    entry.id, binding.notice
                ));
            }
        }
    }
    for missing in inputs.required_components.difference(&covered) {
        findings.push(format!("component lacks notice ownership: {missing}"));
    }
    for (path, deps) in &inputs.binary_inputs {
        if !binaries.contains_key(path) || deps.iter().any(|id| !ids.contains(id)) {
            findings.push(format!("unmatched binary or static inputs: {path}"));
        }
    }
    for path in fs::read_dir(&store)? {
        let path = path?;
        let name = path
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF-8 store name")?;
        if !owners.contains_key(&name) {
            findings.push(format!("unknown shipped output: {name}"));
        }
        for grammar in &inputs.omitted_grammars {
            if name.contains(&format!("-helix-tree-sitter-{grammar}-")) {
                findings.push(format!("omitted grammar is present: {grammar}"));
            }
        }
    }
    findings.sort();
    findings.dedup();
    notice_gaps.sort();
    notice_gaps.dedup();
    let report = Report {
        schema: 1,
        source_release: inputs.source_release,
        entries: inputs.entries,
        files,
        binaries,
        notice_obligations,
        source_obligations,
        notice_gaps,
        findings,
    };
    fs::write(
        output.join("inventory.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    fs::write(
        output.join("README.txt"),
        format!(
            "Eon archive third-party notices\n\nSee inventory.json for component/source identities, per-binary static inputs, original texts, notice gaps and summaries of source obligations.\nThis report is generated from the archive producers and the actual relinked tree.\nA nonempty findings list blocks publication. Required source material is checked separately.\nSource companion: {}\nIt is attached to the same GitHub release as this binary archive. Find that release and its source companion at {}\nExtract the companion and read source-index.json and BUILD-AND-RELINK.md.\nEon modifications (2026-11-11): ELF interpreters and library search paths are relinked and absolute symlinks made relative; upstream patches are identified in the source index.\n",
            report.source_release.filename, report.source_release.releases_page
        ),
    )?;
    Ok(())
}

fn check(output: &Path) -> Result<()> {
    let report: Report = serde_json::from_slice(&fs::read(output.join("inventory.json"))?)?;
    if report.schema != 1 {
        return Err("unsupported report schema".into());
    }
    for file in &report.files {
        if !Path::new(&file.path).is_relative()
            || Path::new(&file.path)
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err("notice path escapes report".into());
        }
        if digest(&output.join(&file.path))? != file.sha256 {
            return Err(format!("notice is missing or changed: {}", file.path).into());
        }
    }
    if !report.findings.is_empty() {
        return Err(report.findings.join("\n").into());
    }
    if report.entries.is_empty() || report.files.is_empty() {
        return Err("empty notice report".into());
    }
    Ok(())
}

fn is_mutable_url(url: &str) -> bool {
    let mut prev = "";
    url.split_once("://")
        .filter(|(s, _)| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"))
        .and_then(|(_, r)| r.split(['?', '#']).next()?.split_once('/'))
        .into_iter()
        .flat_map(|(_, path)| path.split('/'))
        .take_while(|s| !(s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())))
        .any(|s| {
            let p = std::mem::replace(&mut prev, s);
            matches!(s, "main" | "master" | "HEAD") || (p == "refs" && s == "heads")
        })
}

fn check_urls(dir: &Path) -> Result<()> {
    let mut files = Vec::new();
    tree_files(dir, &mut files)?;
    files.retain(|p| matches!(p.extension().and_then(|e| e.to_str()), Some("json" | "nix")));
    if files.is_empty() {
        return Err(format!("{}: no notice source files scanned", dir.display()).into());
    }
    for path in files {
        let text = fs::read_to_string(&path)?;
        for url in text.split(|c: char| c.is_whitespace() || "\"'<>()".contains(c)) {
            if is_mutable_url(url) {
                return Err(format!("{}: mutable branch URL: {url}", path.display()).into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    pub(super) struct Fixture(pub(super) PathBuf);
    impl Fixture {
        pub(super) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "eon-notices-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            fs::create_dir_all(path.join("tree/nix/store/hash-tool-1")).unwrap();
            fs::write(
                path.join("LICENSE"),
                "Copyright Example\nPermission to redistribute.\n",
            )
            .unwrap();
            Self(path)
        }
        pub(super) fn input(&self) -> serde_json::Value {
            json!({"schema":1,"source_release":{"filename":"eon-1-x86_64-linux-sources.tar.zst",
                "releases_page":"https://github.com/Yazelix/eon/releases",
                "support":{},"instructions":self.0.join("BUILD.md"),"runtime_exception_basis":"fixture"},
                "accepted":["MIT"],"required_components":["tool"],"omitted_grammars":["drools"],
                "entries":[{"id":"tool","version":"1","source":"pinned source","licenses":["MIT"],"components":["tool"],
                    "outputs":["/nix/store/hash-tool-1"],"notice_files":[self.0.join("LICENSE")]}]})
        }
        pub(super) fn generate(&self, input: serde_json::Value) -> Report {
            fs::write(
                self.0.join("input.json"),
                serde_json::to_vec(&input).unwrap(),
            )
            .unwrap();
            generate(
                &self.0.join("input.json"),
                &self.0.join("tree"),
                &self.0.join("notices"),
            )
            .unwrap();
            serde_json::from_slice(&fs::read(self.0.join("notices/inventory.json")).unwrap())
                .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn source_archive_extracts_only_notice_files() {
        let fixture = Fixture::new();
        fs::write(fixture.0.join("source.rs"), "fn main() {}").unwrap();
        fs::write(fixture.0.join("UNLICENSE"), "public-domain dedication").unwrap();
        fs::write(fixture.0.join("AUTHORS.txt"), "original authors").unwrap();
        let archive = fixture.0.join("source.tar");
        assert!(
            Command::new("tar")
                .args(["-cf"])
                .arg(&archive)
                .arg("-C")
                .arg(&fixture.0)
                .args(["LICENSE", "UNLICENSE", "AUTHORS.txt", "source.rs"])
                .status()
                .unwrap()
                .success()
        );
        let scratch = Scratch::new().unwrap();
        let root = scratch.source(0, &archive).unwrap();
        for file in ["LICENSE", "UNLICENSE", "AUTHORS.txt"] {
            assert_eq!(
                fs::read(root.join(file)).unwrap(),
                fs::read(fixture.0.join(file)).unwrap()
            );
        }
        assert!(!root.join("source.rs").exists());
    }

    #[test]
    fn unlicense_is_original_terms_and_authors_is_only_attribution() {
        let fixture = Fixture::new();
        let directory = fixture.0.join("texts/0");
        fs::create_dir_all(&directory).unwrap();
        let report = fixture.0.join("report.json");
        fs::write(directory.join("AUTHORS"), "original authors").unwrap();
        assert!(!cargo_original_terms(&report, 0).unwrap());
        fs::write(directory.join("UNLICENSE"), "public-domain dedication").unwrap();
        assert!(cargo_original_terms(&report, 0).unwrap());
    }

    #[test]
    fn original_notice_gap_for_stock_crate_does_not_waive_copyleft() {
        for (license, dist, expect_gap) in [
            ("MIT", Some("the pinned distributor build"), true),
            ("MIT", None, false),
            ("MPL-2.0", Some("the pinned distributor build"), false),
        ] {
            let fixture = Fixture::new();
            let mut input = fixture.input();
            let source = fixture.0.join("cargo.json");
            let package = json!({"name":"dependency","version":"1.0.0","id":"locked",
                "source":"registry+https://github.com/rust-lang/crates.io-index"});
            let cargo = json!({"crates":[{"package":package}],"licenses":[
                {"id":license,"source_path":null,"used_by":[{"crate":package}]}
            ]});
            fs::write(&source, serde_json::to_vec(&cargo).unwrap()).unwrap();
            input["accepted"] = json!(["MIT", "MPL-2.0"]);
            input["entries"][0]["cargo_reports"] = json!([source]);
            if let Some(d) = dist {
                input["entries"][0]["upstream_distribution"] = json!(d);
            }
            let report = fixture.generate(input);
            let w: Value = serde_json::from_slice(
                &fs::read(fixture.0.join("notices/texts/0-cargo-0.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(w["licenses"][0].get("source_path"), Some(&Value::Null));
            if expect_gap {
                assert_eq!(report.notice_gaps.len(), 1);
                assert!(report.findings.is_empty());
                check(&fixture.0.join("notices")).unwrap();
            } else {
                assert!(report.notice_gaps.is_empty());
                assert_eq!(report.findings.len(), 1);
                assert!(check(&fixture.0.join("notices")).is_err());
            }
        }
    }

    #[test]
    fn notice_removal_unknown_output_and_missing_component_block_publication() {
        let fixture = Fixture::new();
        let mut input = fixture.input();
        input["entries"][0]["outputs"] = json!([
            "/nix/store/hash-tool-1",
            "/nix/store/hash-unshipped-development-output"
        ]);
        let report = fixture.generate(input);
        assert_eq!(report.entries[0].outputs, ["/nix/store/hash-tool-1"]);
        assert!(report.findings.is_empty());
        check(&fixture.0.join("notices")).unwrap();
        fs::remove_file(fixture.0.join("notices").join(&report.files[0].path)).unwrap();
        assert!(check(&fixture.0.join("notices")).is_err());

        let fixture = Fixture::new();
        fs::create_dir(fixture.0.join("tree/nix/store/hash-surprise-1")).unwrap();
        let mut input = fixture.input();
        input["required_components"] = json!(["tool", "missing-tool"]);
        let report = fixture.generate(input);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.contains("unknown shipped output"))
        );
        assert!(report.findings.iter().any(|f| f.contains("missing-tool")));
        assert!(check(&fixture.0.join("notices")).is_err());
    }

    #[test]
    fn omitted_grammar_and_unlisted_strong_copyleft_fail_closed() {
        let fixture = Fixture::new();
        fs::create_dir(
            fixture
                .0
                .join("tree/nix/store/hash-helix-tree-sitter-drools-revision"),
        )
        .unwrap();
        let mut input = fixture.input();
        input["entries"][0]["grammar"] = json!("another-grammar");
        input["entries"][0]["licenses"] = json!(["AGPL-3.0-only"]);
        let report = fixture.generate(input);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.contains("omitted grammar is present"))
        );
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.contains("strong-copyleft grammar"))
        );
        assert!(check(&fixture.0.join("notices")).is_err());

        let fixture = Fixture::new();
        let mut input = fixture.input();
        input["accepted"] = json!(["LicenseRef-TZ-Public-Domain"]);
        input["entries"][0]["licenses"] = json!(["LicenseRef-TZ-Public-Domain"]);
        assert!(fixture.generate(input).findings.is_empty());
        check(&fixture.0.join("notices")).unwrap();
    }

    #[test]
    fn grants_bind_their_license_record_and_asset_bytes() {
        let fixture = Fixture::new();
        let asset = fixture.0.join("artwork.ttf");
        fs::write(&asset, "pinned artwork").unwrap();
        let record = fixture.0.join("LICENSE");
        let grant = json!({"license": "MIT", "record": record,
            "assets": {asset.to_str().unwrap(): digest(&asset).unwrap()}});
        let findings = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut input = fixture.input();
            input["entries"][0]["id"] = json!("accelerando-artwork");
            input["entries"][0]["grant"] = grant.clone();
            change(&mut input["entries"][0]);
            // Generation refuses an existing output directory.
            let _ = fs::remove_dir_all(fixture.0.join("notices"));
            fixture.generate(input).findings
        };
        assert_eq!(findings(&|_| {}), Vec::<String>::new());
        check(&fixture.0.join("notices")).unwrap();

        for (change, expected) in [
            (
                &(|entry: &mut serde_json::Value| entry["grant"] = json!(null))
                    as &dyn Fn(&mut serde_json::Value),
                "accelerando-artwork: missing grant",
            ),
            (
                &|entry| entry["grant"]["license"] = json!("Apache-2.0"),
                "grant license Apache-2.0 is not among its licenses",
            ),
            (
                &|entry| entry["grant"]["record"] = json!("/elsewhere/record.json"),
                "grant record is not among its notices",
            ),
            (
                &|entry| entry["grant"]["assets"] = json!({}),
                "grant covers no assets",
            ),
            (
                &|entry| entry["grant"]["assets"][asset.to_str().unwrap()] = json!("0".repeat(64)),
                "grant does not cover asset",
            ),
        ] {
            let found = findings(change);
            assert!(
                found.len() == 1 && found[0].contains(expected),
                "{expected}: {found:?}"
            );
            assert!(check(&fixture.0.join("notices")).is_err());
        }
    }

    #[test]
    fn require_embedded_needs_the_exact_nonempty_bytes() {
        assert!(embeds(b"head\0glyphs\x01tail", b"glyphs\x01"));
        assert!(!embeds(b"head\0glyphs\x02tail", b"glyphs\x01"));
        assert!(!embeds(b"short", b"longer than it"));
        assert!(!embeds(b"anything", b""));
    }

    #[test]
    fn every_elf_needs_static_inputs_bound_to_real_dependency_entries() {
        let fixture = Fixture::new();
        fs::write(
            fixture.0.join("tree/nix/store/hash-tool-1/program"),
            b"\x7fELFtest",
        )
        .unwrap();
        let mut input = fixture.input();
        input["entries"][0]["embedded"] = json!(["missing-runtime"]);
        let report = fixture.generate(input);
        assert_eq!(report.binaries.len(), 1);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.contains("missing embedded dependency"))
        );
        assert!(check(&fixture.0.join("notices")).is_err());
    }

    #[test]
    fn go_dependencies_need_the_exact_vendor_version_and_a_license_entry() {
        let build =
            br#"{"GoVersion":"go1.26.3","Deps":[{"Path":"example.org/lib","Version":"v1.2.3"}]}"#;
        let modules = "# example.org/lib v1.2.3\n## explicit\nexample.org/lib/p";
        let licenses = "example.org/lib/p,https://example.org/LICENSE,MIT\n";
        check_go(build, modules, licenses, "1.26.3").unwrap();
        assert!(check_go(build, "# example.org/lib v1.2.30", licenses, "1.26.3").is_err());
        assert!(check_go(build, modules, "example.org/library,u,MIT", "1.26.3").is_err());
        let replaced = br#"{"GoVersion":"go1.26.3","Deps":[{"Path":"example.org/lib","Version":"v1.2.3","Replace":{"Path":"example.net/lib","Version":"v1.2.4"}}]}"#;
        check_go(
            replaced,
            "# example.org/lib v1.2.3 => example.net/lib v1.2.4",
            "example.net/lib/p,u,MIT",
            "1.26.3",
        )
        .unwrap();
        assert!(check_go(replaced, modules, licenses, "1.26.3").is_err());
    }

    #[test]
    fn audited_runtime_dependencies_need_coverage_and_each_binary_needs_one_root() {
        let packages = vec![
            json!({"name":"application","version":"1","root":true}),
            json!({"name":"dependency","version":"2","kind":"runtime"}),
            json!({"name":"compiler","version":"3","kind":"build"}),
        ];
        let shipped = BTreeSet::from([
            ("application".into(), "1".into()),
            ("dependency".into(), "2".into()),
        ]);
        let path = Path::new("bin/application");
        let mut used = BTreeSet::new();
        let binary =
            check_binary_crates(path, &packages, &shipped, &[], &mut used, "graph").unwrap();
        assert!(binary.packages.contains(&("compiler".into(), "3".into())));
        let missing = BTreeSet::from([("application".into(), "1".into())]);
        let error =
            check_binary_crates(path, &packages, &missing, &[], &mut used, "graph").unwrap_err();
        assert!(error.to_string().contains("bin/application"));
        assert!(error.to_string().contains("dependency"));
        for malformed in [
            vec![],
            packages[1..].to_vec(),
            vec![packages[0].clone(), packages[0].clone()],
            vec![json!({"name":"application","version":"1","root":true,"kind":"build"})],
            vec![
                packages[0].clone(),
                json!({"name":"new","version":"1","kind":"unknown"}),
            ],
            vec![
                packages[0].clone(),
                json!({"name":"new","version":"1","kind":null}),
            ],
        ] {
            assert!(
                check_binary_crates(path, &malformed, &shipped, &[], &mut used, "graph").is_err()
            );
        }
        let other = vec![json!({"name":"auxiliary","version":"1","root":true})];
        assert!(
            check_binary_crates(
                Path::new("bin/auxiliary"),
                &other,
                &shipped,
                &[],
                &mut used,
                "graph"
            )
            .is_err()
        );
    }

    #[test]
    fn audit_exceptions_are_exact_evidenced_and_consumed() {
        let fixture = Fixture::new();
        let path = fixture.0.join("application");
        fs::write(&path, "exact binary fixture").unwrap();
        let packages = vec![
            json!({"name":"application","version":"1","root":true}),
            json!({"name":"dependency","version":"2"}),
        ];
        let shipped = BTreeSet::from([("application".into(), "1".into())]);
        fs::write(
            fixture.0.join("evidence.md"),
            "## application\nBuild flags and dependency paths.\n",
        )
        .unwrap();
        let documents = BTreeMap::from([("evidence.md".into(), fixture.0.join("evidence.md"))]);
        let mut exceptions: Vec<AuditException> = serde_json::from_value(json!([{
            "root":"application", "package":["dependency","2"], "graph_sha256":"graph",
            "reason":"audit includes a disabled dependency", "evidence":"evidence.md#application"
        }]))
        .unwrap();
        let path = path.as_path();
        let mut used = BTreeSet::new();
        check_binary_crates(path, &packages, &shipped, &exceptions, &mut used, "graph").unwrap();
        check_audit_exceptions(&exceptions, &used, &documents).unwrap();
        assert!(
            check_binary_crates(path, &packages, &shipped, &exceptions, &mut used, "changed")
                .unwrap_err()
                .to_string()
                .contains("does not match dependency context")
        );
        assert!(check_audit_exceptions(&exceptions, &BTreeSet::new(), &documents).is_err());
        exceptions[0].reason = " ".into();
        assert!(check_audit_exceptions(&exceptions, &used, &documents).is_err());
        exceptions[0].reason = "reason".into();
        for evidence in ["", "evidence.md#absent", "absent.md#application"] {
            exceptions[0].evidence = evidence.into();
            assert!(check_audit_exceptions(&exceptions, &used, &documents).is_err());
        }
        exceptions[0].evidence = "evidence.md#application".into();
        exceptions[0].package.1 = "3".into();
        assert!(
            check_binary_crates(path, &packages, &shipped, &exceptions, &mut used, "graph")
                .is_err()
        );
        exceptions[0].package.1 = "2".into();
        exceptions[0].root = "another-producer".into();
        assert!(
            check_binary_crates(path, &packages, &shipped, &exceptions, &mut used, "graph")
                .is_err()
        );
        exceptions[0].root = "application".into();
        exceptions[0].package = ("application".into(), "1".into());
        assert!(
            check_binary_crates(
                path,
                &packages,
                &BTreeSet::new(),
                &exceptions,
                &mut used,
                "graph"
            )
            .is_err()
        );
    }

    #[test]
    fn supplementary_original_notices_require_the_exact_crate_revision() {
        let fixture = Fixture::new();
        fs::write(
            fixture.0.join(".cargo_vcs_info.json"),
            br#"{"git":{"sha1":"revision"}}"#,
        )
        .unwrap();
        let file = fixture.0.join("LICENSE");
        fs::write(&file, "original copyright and terms").unwrap();
        let mut notice = CargoNotice {
            version: "1.0.0".into(),
            revision: "revision".into(),
            files: vec![file],
        };
        let package = json!({"name":"crate", "version":"1.0.0"});
        let output = fixture.0.join("supplement");
        supplement_cargo_notice(&package, &fixture.0, &output, &notice).unwrap();
        assert_eq!(
            fs::read_to_string(output.join("LICENSE-upstream-0")).unwrap(),
            "original copyright and terms"
        );
        notice.revision = "different".into();
        assert!(supplement_cargo_notice(&package, &fixture.0, &output, &notice).is_err());
    }

    #[test]
    fn supplements_fill_only_crates_without_their_own_notice() {
        let fixture = Fixture::new();
        fs::write(
            fixture.0.join(".cargo_vcs_info.json"),
            br#"{"git":{"sha1":"revision"}}"#,
        )
        .unwrap();
        let supplements = BTreeMap::from([(
            "crate".to_owned(),
            CargoNotice {
                version: "0.5.2".into(),
                revision: "revision".into(),
                files: vec![fixture.0.join("LICENSE")],
            },
        )]);
        let package = json!({"name":"crate", "version":"0.12.0"});
        let output = fixture.0.join("supplement");
        let own = notice_files(&fixture.0).unwrap();
        assert!(!own.is_empty());
        supplement_noticeless_crate(&package, &fixture.0, &own, &output, &supplements).unwrap();
        assert!(!output.exists());
        assert!(
            supplement_noticeless_crate(&package, &fixture.0, &[], &output, &supplements).is_err()
        );
    }

    #[test]
    fn c_build_dependencies_require_native_classification_without_sys_names_or_links() {
        let fixture = Fixture::new();
        let entry: Entry = serde_json::from_value(fixture.input()["entries"][0].clone()).unwrap();
        for builder in ["cc", "cmake", "autotools", "cxx-build"] {
            let report = json!({"crates":[{"package":{
                "name":"tree-house-bindings", "version":"0.3.2", "links":null,
                "dependencies":[{"name":builder,"rename":"native_compiler","kind":"build"}]
            }}]});
            assert!(
                validate_native(&report, &entry, &BTreeMap::new())
                    .unwrap_err()
                    .to_string()
                    .contains("unclassified native dependency tree-house-bindings 0.3.2")
            );
        }
        let mut report = json!({
            "crates":[{"package":{
                "name":"av-scenechange", "version":"0.14.1",
                "source":"registry+https://github.com/rust-lang/crates.io-index",
                "dependencies":[{"name":"cc","kind":"build"}]
            }}],
            "native_packages":[{"name":"av-scenechange","version":"0.14.1",
                "origin":"av-scenechange v0.14.1","features":[]}]
        });
        let exclusions = serde_json::from_value(json!({"av-scenechange":{
            "versions":["0.14.1"], "reason":"assembly is disabled",
            "forbidden_features":["asm"]
        }}))
        .unwrap();
        validate_native(&report, &entry, &exclusions).unwrap();
        report["native_packages"][0]["features"] = json!(["asm"]);
        assert!(validate_native(&report, &entry, &exclusions).is_err());
    }

    #[test]
    fn native_graphs_merge_features_and_native_notices_follow_actual_binary_roots() {
        let packages = native_packages("mlua-sys v0.10.0 features=lua55\nmlua-sys v0.10.0 features=vendored (*)\nlua-src v550.0.0 features=\n").unwrap();
        assert!(native_packages("mlua-sys v0.10.0").is_err());
        let fixture = Fixture::new();
        let mut entry: Entry =
            serde_json::from_value(fixture.input()["entries"][0].clone()).unwrap();
        entry.native_bindings = vec![
            serde_json::from_value(json!({
                "name":"mlua-sys","version":"0.10.0","notice":"lua",
                "features":["lua55","vendored"],"build_package":["lua-src","550.0.0"]
            }))
            .unwrap(),
        ];
        let mut report = json!({"native_packages":packages,"crates":[{"package":{
            "name":"mlua-sys","version":"0.10.0","source":"registry+https://github.com/rust-lang/crates.io-index"
        }}],"native_binaries":[
            {"root":["application","1"],"packages":[["mlua-sys","0.10.0"]]},
            {"root":["auxiliary","1"],"packages":[["auxiliary","1"]]}
        ]});
        let native = validate_native(&report, &entry, &BTreeMap::new()).unwrap();
        assert_eq!(
            native[&("application".into(), "1".into())],
            BTreeSet::from(["lua".into()])
        );
        assert!(native[&("auxiliary".into(), "1".into())].is_empty());
        report["native_packages"][1]["features"] = json!(["lua54", "vendored"]);
        assert!(validate_native(&report, &entry, &BTreeMap::new()).is_err());
        entry.native_bindings.clear();
        assert!(validate_native(&report, &entry, &BTreeMap::new()).is_err());
    }

    #[test]
    fn notice_sources_reject_mutable_branch_urls() {
        let fixture = Fixture::new();
        let dir = fixture.0.join("notices-src");
        fs::create_dir(&dir).unwrap();
        assert!(
            check_urls(&dir)
                .unwrap_err()
                .to_string()
                .contains("no notice source files")
        );
        fs::write(
            dir.join("pinned.json"),
            r#"[{"url":"https://raw.githubusercontent.com/org/repo/a15f505387b3d32469c4330f9de392b5ee9298ab/README.md"},{"url":"https://raw.githubusercontent.com/org/repo/a15f505387b3d32469c4330f9de392b5ee9298ab/src/main/LICENSE"},{"url":"https://main.example/o/r/v1/LICENSE?b=main#master"}]"#,
        )
        .unwrap();
        check_urls(&dir).unwrap();
        for (name, bad) in [
            ("bad.nix", "https://git.example/o/r/main/README.md"),
            ("bad.json", "https://git.example/o/r/master/LICENSE.md"),
            ("bad.nix", "https://git.example/o/r/HEAD/LICENSE"),
            (
                "bad.json",
                "https://git.example/o/r/refs/heads/develop/LICENSE",
            ),
            ("bad.nix", "https://git.example/o/r/main"),
            ("bad.json", "https://git.example/o/r/main?raw=1"),
            ("bad.nix", "https://git.example/o/r/main#frag"),
            ("bad.json", "HTTPS://git.example/o/r/main/README.md"),
        ] {
            let file = dir.join(name);
            let body = if name.ends_with(".json") {
                format!(r#"{{"url":"{bad}"}}"#)
            } else {
                format!("url = \"{bad}\";\n")
            };
            fs::write(&file, body).unwrap();
            let err = check_urls(&dir).unwrap_err().to_string();
            assert!(
                err.contains("mutable branch URL") && err.contains(bad),
                "{err}"
            );
            fs::remove_file(&file).unwrap();
        }
        check_urls(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../nix/notices")).unwrap();
    }

    #[test]
    fn cargo_report_canonicalization_is_deterministic_with_shared_spdx() {
        let n = json!({"name":"atuin-nucleo","version":"0.6.0","id":"n","source":null});
        let m = json!({"name":"atuin-nucleo-matcher","version":"0.3.1","id":"m","source":null});
        let run = |used: Value, rev: bool| {
            let mut ls = vec![
                json!({"id":"MPL-2.0","name":"MPL","text":"MPL","source_path":"/build/source/crates/atuin-nucleo/LICENSE","first_of_kind":false,"used_by":[{"crate":n,"path":null}]}),
                json!({"id":"MIT","name":"MIT","text":"MIT-B","source_path":"/build/b/LICENSE","first_of_kind":true,"used_by":[{"crate":m,"path":null}]}),
                json!({"id":"MIT","name":"MIT","text":"MIT-A","source_path":"/build/a/LICENSE","first_of_kind":false,"used_by":used}),
            ];
            if rev {
                ls.reverse();
            }
            let mut r = json!({"crates":[{"package":n},{"package":m}],"licenses":ls,"overview":[{"id":"MPL-2.0","name":"MPL","text":"stale","count":9,"indices":[99]}]});
            canonicalize_cargo_report(&mut r);
            r
        };
        let local = run(
            json!([{"crate":m,"path":null},{"crate":n,"path":null}]),
            false,
        );
        let ci = run(
            json!([{"crate":n,"path":null},{"crate":m,"path":null}]),
            true,
        );
        assert_eq!(local, ci);
        let ls = &local["licenses"];
        assert_eq!(ls[0]["first_of_kind"], true);
        assert_eq!(ls[1]["first_of_kind"], false);
        assert_eq!(ls[2]["first_of_kind"], true);
        assert_eq!(ls[0]["source_path"], "/build/a/LICENSE");
        assert_eq!(ls[0]["used_by"][0]["crate"]["name"], "atuin-nucleo");
        assert_eq!(
            ls[2]["source_path"],
            "/build/source/crates/atuin-nucleo/LICENSE"
        );
        assert_eq!(local["overview"][0]["id"], "MIT");
        assert_eq!(local["overview"][0]["count"], 3);
        assert_eq!(local["overview"][0]["indices"], json!([0, 1]));
        assert_eq!(local["overview"][1]["indices"], json!([2]));
    }

    #[test]
    fn cargo_texts_normalizes_crate_order_notices_and_report() {
        let fixture = Fixture::new();
        let root = fs::canonicalize(&fixture.0).unwrap();
        fs::write(root.join("LICENSE"), "ROOT-APACHE\n").unwrap();
        let (a_dir, b_dir) = (root.join("a/sub/x"), root.join("b/sub"));
        for (dir, text) in [(&a_dir, "SHARED-MPL\n"), (&b_dir, "SHARED-MPL\r\n")] {
            fs::create_dir_all(dir.join("legal")).unwrap();
            fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
            fs::write(dir.join("AAA.license"), "OTHER-TERMS\n").unwrap();
            fs::write(dir.join("LICENSE"), text).unwrap();
            fs::write(dir.join("legal/LICENSE"), "SUBDIR-ISC\n").unwrap();
        }
        fs::write(root.join("a/LICENSE"), "WRONG-A\n").unwrap();
        fs::write(a_dir.join("LICENSE-MIT"), "MIT\n").unwrap();
        let pkg = |n: &str, v: &str, id: &str, d: &Path| json!({"name":n,"version":v,"id":id,"source":null,"manifest_path":d.join("Cargo.toml")});
        let (n, m) = ("atuin-nucleo", "atuin-nucleo-matcher");
        let (a, b) = (pkg(n, "0.6.0", "a", &a_dir), pkg(m, "0.3.1", "b", &b_dir));
        let shipped = BTreeSet::from([(n.into(), "0.6.0".into()), (m.into(), "0.3.1".into())]);
        let empty = BTreeMap::new();
        let u = |c: &Value| json!({"crate":c,"path":null});
        let run = |tag: &str, rev: bool| {
            let texts = root.join(tag).join("texts");
            fs::create_dir_all(&texts).unwrap();
            let rp = root.join(tag).join("report.json");
            let mut cs = vec![json!({"package":a}), json!({"package":b})];
            let mut ub = vec![u(&a), u(&b)];
            let sp = [&a_dir, &b_dir][usize::from(rev)].join("LICENSE");
            let sub = [&a_dir, &b_dir][usize::from(rev)].join("legal/LICENSE");
            let rel = ["../../../LICENSE", "../../LICENSE"][usize::from(rev)];
            if rev {
                cs.reverse();
                ub.reverse();
            }
            let mut r = json!({"crates":cs,"licenses":[
                {"id":"MPL-2.0","name":"MPL","text":"SHARED-MPL\n","source_path":sp,"first_of_kind":false,"used_by":ub},
                {"id":"ISC","name":"ISC","text":"SUBDIR-ISC\n","source_path":sub,"first_of_kind":false,"used_by":ub},
                {"id":"Apache-2.0","name":"Apache","text":"ROOT-APACHE\n","source_path":rel,"first_of_kind":false,"used_by":ub},
                {"id":"MIT","name":"MIT","text":"MIT","source_path":null,"first_of_kind":false,"used_by":[u(&a)]}
            ]});
            write_cargo_texts(&rp, &texts, &mut r, &shipped, &empty).unwrap();
            let f = |p| fs::read(texts.join(p)).unwrap();
            [fs::read(&rp).unwrap(), f("0/LICENSE"), f("1/LICENSE")]
        };
        let s = |p: PathBuf| p.display().to_string();
        let (fwd, rev) = (run("fwd", false), run("rev", true));
        assert_eq!(fwd, rev);
        assert_eq!(fwd[1], b"SHARED-MPL\n");
        assert_eq!(fwd[2], b"SHARED-MPL\r\n");
        let parsed: Value = from_slice(&fwd[0]).unwrap();
        let ls = &parsed["licenses"];
        assert_eq!(parsed["crates"][0]["package"]["name"], n);
        assert_eq!(parsed["crates"][1]["package"]["name"], m);
        assert_eq!(ls[0]["source_path"], s(root.join("LICENSE")));
        assert_eq!(ls[1]["source_path"], s(a_dir.join("legal/LICENSE")));
        assert_eq!(ls[2].get("source_path"), Some(&Value::Null));
        assert_eq!(ls[3]["source_path"], s(a_dir.join("LICENSE")));
        assert_eq!(ls[3]["used_by"][0]["crate"]["name"], n);
        let only_a = BTreeSet::from([(n.into(), "0.6.0".into())]);
        let b_notice = b_dir.join("LICENSE-APACHE");
        fs::write(&b_notice, "ROOT-APACHE\n").unwrap();
        for (tag, winner) in [("root", json!("../../LICENSE")), ("crate", json!(b_notice))] {
            let ft = root.join(tag).join("texts");
            let frp = root.join(tag).join("report.json");
            fs::create_dir_all(&ft).unwrap();
            let mut fr = json!({"crates":[{"package":a},{"package":b}],"licenses":[
                {"id":"Apache-2.0","name":"Apache","text":"ROOT-APACHE\n","source_path":winner,"first_of_kind":false,"used_by":[u(&b),u(&a)]}
            ]});
            write_cargo_texts(&frp, &ft, &mut fr, &only_a, &empty).unwrap();
            let fp: Value = from_slice(&fs::read(&frp).unwrap()).unwrap();
            assert_eq!(
                fp["licenses"][0]["source_path"],
                s(root.join("LICENSE")),
                "{tag}"
            );
        }
        assert_eq!(
            fs::read(root.join("root/report.json")).unwrap(),
            fs::read(root.join("crate/report.json")).unwrap()
        );
    }
}
