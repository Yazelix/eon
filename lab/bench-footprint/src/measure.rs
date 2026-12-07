//! Package footprints: closure sizes, shipped and stripped binaries, and the
//! manual bundle's download, checksum verification and extract steps.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::nix;
use crate::sys::{Result, Scratch, find_program, run, sync};

#[derive(Clone, Debug, Serialize)]
pub struct Package {
    pub version: String,
    pub store_path: String,
    pub closure_paths: usize,
    pub closure_bytes: u64,
    pub nar_bytes: u64,
    pub binaries: Vec<Binary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Binary {
    pub name: String,
    pub path: String,
    pub shipped_bytes: u64,
    pub stripped_bytes: Option<u64>,
    /// Whether stripping removed nothing, as for a binary its package
    /// already strips.
    pub pre_stripped: Option<bool>,
    pub note: Option<&'static str>,
}

/// One binary of a package: its report name, the paths (relative to the
/// package) that may hold it, first match wins, and what a reader must know
/// to compare it honestly.
pub struct BinSpec {
    pub name: &'static str,
    pub candidates: &'static [&'static str],
    pub note: Option<&'static str>,
}

const fn bin(name: &'static str, candidates: &'static [&'static str]) -> BinSpec {
    BinSpec {
        name,
        candidates,
        note: None,
    }
}

/// The kitty launcher's note, naming where kitty's GUI payload lives on
/// macOS (`kitty.app`) or Linux (`lib/kitty/`).
pub const fn kitty_launcher_note(macos: bool) -> &'static str {
    if macos {
        "thin C launcher; kitty's GUI is the Python + C payload in `kitty.app/Contents/Resources/kitty/` (see `fast_data_types.so` and Top NAR)"
    } else {
        "thin C launcher; kitty's GUI is the Python + C payload in `lib/kitty/` (see `fast_data_types.so` and Top NAR)"
    }
}

pub const KITTY_LAUNCHER: &str = kitty_launcher_note(cfg!(target_os = "macos"));

static PEER_BINS: [(&str, &[BinSpec]); 6] = [
    (
        "ghostty",
        // Linux `ghostty` wraps its binary; macOS `ghostty-bin`'s
        // `bin/ghostty` is a wrapper script around the app's binary.
        &[bin(
            "ghostty",
            &[
                "bin/.ghostty-wrapped",
                "Applications/Ghostty.app/Contents/MacOS/ghostty",
                "bin/ghostty",
            ],
        )],
    ),
    (
        "wezterm",
        &[
            bin("wezterm-gui", &["bin/wezterm-gui"]),
            bin("wezterm", &["bin/wezterm"]),
            bin("wezterm-mux-server", &["bin/wezterm-mux-server"]),
        ],
    ),
    (
        "kitty",
        // On macOS, nixpkgs links `bin/kitty` into `kitty.app`, whose
        // `Contents/MacOS/kitty` `wrapProgram` turns into a script around
        // `.kitty-wrapped`; the Python payload is in `Contents/Resources`.
        &[
            BinSpec {
                name: "kitty",
                candidates: &[
                    "bin/.kitty-wrapped",
                    "Applications/kitty.app/Contents/MacOS/.kitty-wrapped",
                    "bin/kitty",
                ],
                note: Some(KITTY_LAUNCHER),
            },
            BinSpec {
                name: "fast_data_types.so",
                candidates: &[
                    "lib/kitty/kitty/fast_data_types.so",
                    "Applications/kitty.app/Contents/Resources/kitty/kitty/fast_data_types.so",
                ],
                note: Some("kitty's GUI core, a Python C extension the launcher loads"),
            },
            bin("kitten", &["bin/kitten"]),
        ],
    ),
    ("alacritty", &[bin("alacritty", &["bin/alacritty"])]),
    (
        "zellij",
        &[bin("zellij", &["bin/.zellij-wrapped", "bin/zellij"])],
    ),
    ("tmux", &[bin("tmux", &["bin/tmux"])]),
];

/// The binaries reported for `peer`.
pub fn peer_bins(peer: &str) -> &'static [BinSpec] {
    PEER_BINS
        .iter()
        .find(|(name, _)| *name == peer)
        .map_or(&[], |(_, bins)| bins)
}

static EON: BinSpec = BinSpec {
    name: "eon",
    candidates: &["bin/.eon-wrapped", "bin/.eonbase-wrapped", "bin/eon"],
    note: Some("`eon-runtime` linked in"),
};
static VENUS: BinSpec = bin("eon-venus", &["bin/.eon-venus-wrapped", "bin/eon-venus"]);
static ORBIT: BinSpec = bin("eon-orbit", &["bin/eon-orbit"]);
static WORKER: BinSpec = bin("eon-orbit-worker", &["libexec/eon-orbit/eon-orbit-worker"]);

/// Eon's binaries: the launcher in the package, Venus and Orbit in its
/// closure.
fn eon_bins(store_path: &Path, closure: &[String]) -> Vec<(&'static BinSpec, PathBuf)> {
    let mut out = vec![(&EON, store_path.to_owned())];
    for path in closure {
        let name = path.rsplit('/').next().unwrap_or_default();
        if name.contains("-eon-venus-") {
            out.push((&VENUS, path.into()));
        } else if name.contains("-eon-orbit-") {
            out.extend([(&ORBIT, path.into()), (&WORKER, path.into())]);
        }
    }
    out
}

/// Closure, NAR and binary sizes of a package the host store holds; `peer`
/// selects that peer's binaries, `None` Eon's.
pub fn package(
    version: &str,
    store_path: &str,
    peer: Option<&str>,
    work: &Path,
) -> Result<Package> {
    let (closure_bytes, nar_bytes, closure) = nix::closure(store_path)?;
    let root = Path::new(store_path);
    let specs = match peer {
        Some(peer) => peer_bins(peer)
            .iter()
            .map(|spec| (spec, root.to_owned()))
            .collect(),
        None => eon_bins(root, &closure),
    };
    let mut binaries = Vec::new();
    for (spec, base) in specs {
        if let Some(path) = locate(spec, &base) {
            binaries.push(binary(spec, &path, work)?);
        }
    }
    Ok(Package {
        version: version.to_owned(),
        store_path: store_path.to_owned(),
        closure_paths: closure.len(),
        closure_bytes,
        nar_bytes,
        binaries,
    })
}

/// The first of `spec`'s candidates under `base` that is a file, following
/// symlinks.
fn locate(spec: &BinSpec, base: &Path) -> Option<PathBuf> {
    spec.candidates
        .iter()
        .map(|c| base.join(c))
        .find(|p| p.is_file())
}

/// Shipped size, and the size after `strip --strip-all` (Linux) or `strip -x`
/// (macOS) of a scratch copy; `None` without a `strip`.
fn binary(spec: &BinSpec, path: &Path, work: &Path) -> Result<Binary> {
    let real = fs::canonicalize(path)?;
    let shipped = fs::metadata(&real)?.len();
    let mut stripped = None;
    if let Some(strip) = find_program("strip", &["/usr/bin/strip"]) {
        let scratch = Scratch::new(work, "bench-footprint-strip")?;
        let copy = scratch.path().join("binary");
        fs::copy(&real, &copy)?;
        fs::set_permissions(&copy, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        let flag = if cfg!(target_os = "macos") {
            "-x"
        } else {
            "--strip-all"
        };
        if run(Command::new(strip).arg(flag).arg(&copy)).is_ok() {
            stripped = Some(fs::metadata(&copy)?.len());
        }
        scratch.remove()?;
    }
    Ok(Binary {
        name: spec.name.to_owned(),
        path: real.display().to_string(),
        shipped_bytes: shipped,
        stripped_bytes: stripped,
        pre_stripped: stripped.map(|stripped| pre_stripped(shipped, stripped)),
        note: spec.note,
    })
}

/// Whether stripping saved nothing. `strip -x` can grow an ad-hoc signed
/// Mach-O slightly (`__LINKEDIT` padding), which saves nothing either.
pub fn pre_stripped(shipped: u64, stripped: u64) -> bool {
    stripped >= shipped
}

/// The `.tar.zst` in the `manual-bundle` output.
pub fn bundle_archive(dir: &Path) -> Result<PathBuf> {
    let mut archives: Vec<_> = fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<_>>()?;
    archives.retain(|path| path.to_string_lossy().ends_with(".tar.zst"));
    archives.sort();
    archives
        .into_iter()
        .next()
        .ok_or_else(|| format!("no .tar.zst archive in {}", dir.display()).into())
}

/// The host's bundle among a release's file names:
/// `eon-<version>-<system>.tar.zst`, never its `-sources` companion.
pub fn host_archive<'a>(names: impl IntoIterator<Item = &'a str>, system: &str) -> Option<&'a str> {
    let suffix = format!("-{system}.tar.zst");
    names
        .into_iter()
        .find(|name| name.starts_with("eon-") && name.ends_with(&suffix))
}

/// Where a Metric #10 bundle trial gets its archive.
pub enum Archive {
    /// Downloaded with `curl` into the trial's scratch directory, timed.
    Url(String),
    /// Read in place: the trial has no download leg.
    Local(PathBuf),
}

/// What one bundle trial measured.
pub struct BundleTrial {
    pub download_s: Option<f64>,
    pub verify_s: f64,
    pub extract_s: f64,
    pub sha256: String,
    pub archive_bytes: u64,
}

/// `curl` limited to HTTPS (redirects included) and `file://`, failing on an
/// HTTP error status.
fn curl() -> Command {
    let mut cmd = Command::new("curl");
    cmd.args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https,file", "--proto-redir", "=https"]);
    cmd
}

/// The text at `url`, such as a release's `SHA256SUMS`.
pub fn fetch_text(url: &str) -> Result<String> {
    run(curl().arg(url))
}

/// One timed download of `url` to `dest`.
fn download(url: &str, dest: &Path) -> Result<f64> {
    let start = Instant::now();
    run(curl().arg("--output").arg(dest).arg(url))?;
    Ok(start.elapsed().as_secs_f64())
}

/// The SHA-256 a `sha256sum` manifest records for `name`, in lowercase hex;
/// text and binary mode (`*name`) entries both count.
pub fn expected_sha256(manifest: &str, name: &str) -> Result<String> {
    manifest
        .lines()
        .find_map(|line| {
            let (digest, file) = line.split_once([' ', '\t'])?;
            let file = file.trim_start_matches([' ', '\t']);
            let file = file.strip_prefix('*').unwrap_or(file);
            let hex = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            (hex && file == name).then(|| digest.to_ascii_lowercase())
        })
        .ok_or_else(|| format!("the checksum manifest has no SHA-256 for {name}").into())
}

/// SHA-256 of a file's bytes, in lowercase hex.
fn sha256_file(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Hashes `file` and checks it against `manifest`'s entry for `name`, as
/// `sha256sum -c` does; a missing entry or a mismatch is an error.
pub fn verify_checksum(file: &Path, manifest: &str, name: &str) -> Result<String> {
    let expected = expected_sha256(manifest, name)?;
    let actual = sha256_file(file)?;
    if actual != expected {
        return Err(format!(
            "{name}: SHA-256 {actual} does not match the checksum manifest's {expected}"
        )
        .into());
    }
    Ok(actual)
}

/// One bundle trial: a timed download when `archive` is a URL, a timed
/// checksum verification against `manifest`, and a timed extract into a
/// scratch directory, with `sync` before each timed step.
pub fn bundle_trial(
    archive: &Archive,
    name: &str,
    manifest: &str,
    work: &Path,
) -> Result<BundleTrial> {
    let scratch = Scratch::new(work, "bench-footprint-bundle")?;
    let (file, download_s) = match archive {
        Archive::Url(url) => {
            let dest = scratch.path().join(name);
            sync()?;
            let secs = download(url, &dest)?;
            (dest, Some(secs))
        }
        Archive::Local(path) => (path.clone(), None),
    };
    sync()?;
    let start = Instant::now();
    let sha256 = verify_checksum(&file, manifest, name)?;
    let verify_s = start.elapsed().as_secs_f64();
    let archive_bytes = fs::metadata(&file)?.len();
    sync()?;
    let start = Instant::now();
    extract(&file, &scratch.path().join("tree"))?;
    let extract_s = start.elapsed().as_secs_f64();
    scratch.remove()?;
    Ok(BundleTrial {
        download_s,
        verify_s,
        extract_s,
        sha256,
        archive_bytes,
    })
}

fn extract(archive: &Path, into: &Path) -> Result<()> {
    fs::create_dir(into)?;
    run(Command::new("tar")
        .arg("--zstd")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into))
    .map(drop)
}

/// The archive's extracted bytes and regular-file count, from one untimed
/// extract into a scratch directory.
pub fn extracted_totals(archive: &Path, work: &Path) -> Result<(u64, u64)> {
    let scratch = Scratch::new(work, "bench-footprint-bundle-size")?;
    let tree = scratch.path().join("tree");
    extract(archive, &tree)?;
    let totals = file_totals(&tree)?;
    scratch.remove()?;
    Ok(totals)
}

/// Regular files under `dir` (symlinks not followed): total bytes and count.
fn file_totals(dir: &Path) -> io::Result<(u64, u64)> {
    let (mut bytes, mut files) = (0, 0);
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let (b, f) = file_totals(&entry.path())?;
            (bytes, files) = (bytes + b, files + f);
        } else if kind.is_file() {
            (bytes, files) = (bytes + entry.metadata()?.len(), files + 1);
        }
    }
    Ok((bytes, files))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pinned nixpkgs (`567a49d1`) kitty layouts: Linux's
    /// `linux-package`, and macOS's `kitty.app`, where `bin/kitty` links to
    /// the app's `wrapProgram` script around `.kitty-wrapped` and
    /// `fast_data_types.so` sits in `Contents/Resources/kitty/kitty/`.
    #[test]
    fn kitty_binaries_resolve_in_both_pinned_layouts() {
        let tmp = Scratch::new(&std::env::temp_dir(), "bench-footprint-test-kitty").unwrap();
        let file = |root: &Path, rel: &str| {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, rel).unwrap();
        };
        let darwin = tmp.path().join("darwin");
        let app = "Applications/kitty.app/Contents";
        for rel in [
            "MacOS/kitty",
            "MacOS/.kitty-wrapped",
            "MacOS/kitten",
            "Resources/kitty/kitty/fast_data_types.so",
        ] {
            file(&darwin, &format!("{app}/{rel}"));
        }
        fs::create_dir(darwin.join("bin")).unwrap();
        for exe in ["kitty", "kitten"] {
            let target = format!("../{app}/MacOS/{exe}");
            std::os::unix::fs::symlink(target, darwin.join("bin").join(exe)).unwrap();
        }
        let linux = tmp.path().join("linux");
        for rel in [
            "bin/kitty",
            "bin/.kitty-wrapped",
            "bin/kitten",
            "lib/kitty/kitty/fast_data_types.so",
        ] {
            file(&linux, rel);
        }
        let found = |root: &Path| -> Vec<(&str, String)> {
            let root = fs::canonicalize(root).unwrap();
            peer_bins("kitty")
                .iter()
                .filter_map(|spec| {
                    let path = fs::canonicalize(locate(spec, &root)?).unwrap();
                    let rel = path.strip_prefix(&root).unwrap().display().to_string();
                    Some((spec.name, rel))
                })
                .collect()
        };
        assert_eq!(
            found(&darwin),
            [
                ("kitty", format!("{app}/MacOS/.kitty-wrapped")),
                (
                    "fast_data_types.so",
                    format!("{app}/Resources/kitty/kitty/fast_data_types.so")
                ),
                ("kitten", format!("{app}/MacOS/kitten")),
            ]
        );
        assert_eq!(
            found(&linux),
            [
                ("kitty", "bin/.kitty-wrapped".to_owned()),
                (
                    "fast_data_types.so",
                    "lib/kitty/kitty/fast_data_types.so".to_owned()
                ),
                ("kitten", "bin/kitten".to_owned()),
            ]
        );
        assert!(kitty_launcher_note(true).contains("`kitty.app/Contents/Resources/kitty/`"));
        assert!(kitty_launcher_note(false).contains("`lib/kitty/`"));
        tmp.remove().unwrap();
    }

    /// Verification accepts an archive that matches its manifest entry, in
    /// text or binary mode, and rejects a corrupted archive or a manifest
    /// without an entry for it.
    #[test]
    fn checksum_verification_rejects_a_corrupted_bundle() {
        let tmp = Scratch::new(&std::env::temp_dir(), "bench-footprint-test-sums").unwrap();
        let name = "eon-0.1.29-x86_64-linux.tar.zst";
        let archive = tmp.path().join(name);
        fs::write(&archive, b"bundle bytes").unwrap();
        let digest = sha256_file(&archive).unwrap();
        let manifest = format!(
            "{}  eon-0.1.29-x86_64-linux-sources.tar.zst\n{digest}  {name}\n",
            "0".repeat(64)
        );
        assert_eq!(verify_checksum(&archive, &manifest, name).unwrap(), digest);
        let binary_mode = format!("{} *{name}\n", digest.to_ascii_uppercase());
        assert_eq!(
            verify_checksum(&archive, &binary_mode, name).unwrap(),
            digest
        );

        fs::write(&archive, b"bundle bytez").unwrap();
        let err = verify_checksum(&archive, &manifest, name).unwrap_err();
        assert!(err.to_string().contains("does not match"), "{err}");
        fs::write(&archive, b"bundle bytes").unwrap();
        let other = format!("{digest}  eon-0.1.28-x86_64-linux.tar.zst\n");
        let err = verify_checksum(&archive, &other, name).unwrap_err();
        assert!(err.to_string().contains("no SHA-256"), "{err}");
        tmp.remove().unwrap();
    }

    #[test]
    fn bundle_trial_downloads_verifies_and_extracts_file_url() {
        let tmp = Scratch::new(&std::env::temp_dir(), "bench-footprint-test-download").unwrap();
        let name = "eon-test.tar.zst";
        let archive = tmp.path().join(name);
        fs::write(tmp.path().join("payload"), b"bundle payload").unwrap();
        run(Command::new("tar")
            .current_dir(tmp.path())
            .args(["--zstd", "-cf", name, "payload"]))
        .unwrap();

        let manifest_path = tmp.path().join("SHA256SUMS");
        let digest = sha256_file(&archive).unwrap();
        let manifest_url = format!("file://{}", manifest_path.display());
        fs::write(&manifest_path, format!("{digest}  {name}\n")).unwrap();
        let manifest = fetch_text(&manifest_url).unwrap();
        let source = Archive::Url(format!("file://{}", archive.display()));
        let trial = bundle_trial(&source, name, &manifest, tmp.path()).unwrap();
        assert!(trial.download_s.is_some());
        assert_eq!(trial.archive_bytes, archive.metadata().unwrap().len());
        assert_eq!(trial.sha256, digest);

        fs::write(&archive, b"invalid tar data").unwrap();
        let Err(err) = bundle_trial(&source, name, &manifest, tmp.path()) else {
            panic!("downloaded bytes must match SHA256SUMS");
        };
        assert!(err.to_string().contains("does not match"), "{err}");

        let digest = sha256_file(&archive).unwrap();
        fs::write(&manifest_path, format!("{digest}  {name}\n")).unwrap();
        let manifest = fetch_text(&manifest_url).unwrap();
        let Err(err) = bundle_trial(&source, name, &manifest, tmp.path()) else {
            panic!("a matching checksum must still require a valid archive");
        };
        assert!(err.to_string().starts_with("tar "), "{err}");
        tmp.remove().unwrap();
    }

    #[test]
    fn host_archive_skips_the_source_companion() {
        let names = [
            "SHA256SUMS",
            "eon-0.2.0-x86_64-linux-sources.tar.zst",
            "eon-install-x86_64-linux",
            "eon-0.2.0-x86_64-linux.tar.zst",
        ];
        assert_eq!(
            host_archive(names, "x86_64-linux"),
            Some("eon-0.2.0-x86_64-linux.tar.zst")
        );
        assert_eq!(host_archive(names, "aarch64-darwin"), None);
    }
}
