use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    env, fs,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::OwnedFd,
        unix::{
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, symlink},
            net::UnixStream,
        },
    },
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MARKER: &str = "eon-install-v1\n";
const SMOKE_LIMIT: Duration = Duration::from_secs(30);
const SIGNERS_REQUIRED: &str = "provide --signers /ABS/ALLOWED_SIGNERS from an independently trusted release key; a key downloaded with the archive does not establish trust";
const HELP: &str =
    "Usage: eon-install install HTTPS_ARCHIVE --signers ALLOWED_SIGNERS [--prefix DIR] [--dry-run]
       eon-install rollback SHA256 [--prefix DIR] [--dry-run]
       eon-install remove [--prefix DIR] [--dry-run]

Linux x86_64 only. Install/rollback require host GNU coreutils timeout.
Installation also requires curl and OpenSSH ssh-keygen.
The independently trusted signer authorizes eon-release in namespace eon-bundle.
Default prefix: $XDG_DATA_HOME/eon/install or $HOME/.local/share/eon/install.
Add PREFIX/bin to PATH yourself; no shell or desktop configuration is changed.
All version payloads remain in place, including after remove, to preserve live work.";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

#[derive(Debug)]
struct Failure {
    status: i32,
    error: io::Error,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}
impl std::error::Error for Failure {}

fn failure(status: i32, error: io::Error) -> io::Error {
    if error.get_ref().is_some_and(|error| error.is::<Failure>()) {
        error
    } else {
        io::Error::other(Failure { status, error })
    }
}

fn digest_valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn normal(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

fn extract(reader: impl Read, destination: &Path, root: &str) -> io::Result<()> {
    let mut archive = tar::Archive::new(reader);
    let mut paths = HashSet::new();
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let kind = entry.header().entry_type();
        if !normal(&path)
            || !path.starts_with(root)
            || (path == Path::new(root) && !kind.is_dir())
            || path == Path::new(root).join(".eon-source")
            || !paths.insert(path.clone())
            || !(kind.is_file() || kind.is_dir() || kind.is_symlink() || kind.is_hard_link())
        {
            return Err(invalid(format!("unsafe archive entry: {}", path.display())));
        }
        if (kind.is_symlink() || kind.is_hard_link())
            && let Some(link) = entry.link_name()?
        {
            if kind.is_hard_link() {
                if !normal(&link) || !link.starts_with(root) {
                    return Err(invalid("hard link escapes archive root"));
                }
            } else {
                let mut depth = path.components().count() - 2;
                for component in link.components() {
                    match component {
                        Component::Normal(_) => depth += 1,
                        Component::CurDir => (),
                        Component::ParentDir if depth > 0 => depth -= 1,
                        _ => return Err(invalid("symlink escapes archive root")),
                    }
                }
            }
        }
        if !entry.unpack_in(destination)? {
            return Err(invalid("archive entry was not extracted"));
        }
        if kind.is_dir() {
            fs::set_permissions(destination.join(path), fs::Permissions::from_mode(0o700))?;
        }
    }
    // Consume the decoder through EOF so a truncated/compressed trailer cannot be ignored.
    io::copy(&mut archive.into_inner(), &mut io::sink())?;
    Ok(())
}

fn private_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir()
        || metadata.uid() != fs::metadata("/proc/self")?.uid()
        || metadata.mode() & 0o077 != 0
    {
        return Err(invalid(format!(
            "expected user-owned private directory: {}",
            path.display()
        )));
    }
    Ok(())
}

fn prefix_lock(prefix: &Path, create: bool) -> io::Result<File> {
    let created = match fs::symlink_metadata(prefix) {
        Ok(_) => false,
        Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(prefix)?;
            true
        }
        Err(error) => return Err(error),
    };
    private_directory(prefix)?;
    let marker = prefix.join(".eon-install");
    if created {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&marker)?;
        file.write_all(MARKER.as_bytes())?;
    }
    let owned = match fs::symlink_metadata(&marker) {
        Ok(metadata) => metadata.is_file() && fs::read_to_string(&marker)? == MARKER,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if !owned {
        return Err(invalid("prefix is not owned by eon-install"));
    }
    let lock = OpenOptions::new().read(true).write(true).open(marker)?;
    lock.try_lock()
        .map_err(|error| failure(12, invalid(format!("prefix is busy: {error}"))))?;
    for name in ["versions", "bin"] {
        let path = prefix.join(name);
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
        private_directory(&path)?;
    }
    Ok(lock)
}

fn selected(prefix: &Path) -> io::Result<Option<String>> {
    match fs::read_link(prefix.join("current")) {
        Ok(target) => {
            let parts: Vec<_> = target.components().collect();
            if let [Component::Normal(first), Component::Normal(hash)] = parts.as_slice()
                && *first == "versions"
                && let Some(hash) = hash.to_str()
                && digest_valid(hash)
            {
                return Ok(Some(hash.to_owned()));
            }
            Err(invalid("current is not an installer-owned selector"))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn bin_owned(prefix: &Path) -> io::Result<bool> {
    match fs::read_link(prefix.join("bin/eon")) {
        Ok(target) if target == Path::new("../current/eon") => Ok(true),
        Ok(_) => Err(invalid("preserving unrelated bin/eon symlink")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(invalid("preserving unrelated bin/eon file")),
    }
}

/// The payload's eon links to the launcher in its relinked tree, which finds the tree from
/// its own path.
fn entrypoint(root: &Path) -> io::Result<()> {
    let path = root.join("eon");
    if !fs::symlink_metadata(&path)?.is_symlink()
        || !fs::metadata(&path)
            .is_ok_and(|target| target.is_file() && target.permissions().mode() & 0o111 != 0)
    {
        return Err(invalid(format!(
            "expected packaged entrypoint link: {}",
            path.display()
        )));
    }
    Ok(())
}

fn version(prefix: &Path, hash: &str) -> io::Result<PathBuf> {
    if !digest_valid(hash) {
        return Err(invalid("version must be a lowercase SHA-256 digest"));
    }
    let path = prefix.join("versions").join(hash);
    private_directory(&path)?;
    let receipt = path.join(".eon-source");
    if !fs::symlink_metadata(&receipt)?.is_file()
        || !fs::read_to_string(receipt)?.starts_with(&format!("{MARKER}{hash}\n"))
    {
        return Err(invalid("version lacks its installer receipt"));
    }
    entrypoint(&path)?;
    Ok(path)
}

fn smoke(root: &Path, expected: Option<&str>) -> io::Result<()> {
    // timeout owns a separate group so a hung wrapper cannot leave its child running.
    let mut command = Command::new("timeout");
    // The update helper owns cancellation of this entire group, including preflight.
    if env::var_os("EON_INSTALLER_FOREGROUND_CHECK").as_deref() == Some(std::ffi::OsStr::new("1")) {
        command.arg("--foreground");
    }
    let (mut output, writer) = UnixStream::pair().map_err(|error| failure(11, error))?;
    let deadline = Instant::now() + SMOKE_LIMIT;
    let mut child = command
        .arg("--signal=KILL")
        .arg(format!("{}s", SMOKE_LIMIT.as_secs()))
        .arg(root.join("eon"))
        .arg("versions")
        .stdin(Stdio::null())
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|error| failure(11, error))?;
    // Close the parent's copy of stdout so the reader can see EOF.
    drop(command);
    // A descendant may retain stdout after the checked process exits.
    let line = (|| -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        while line.len() < 1024 && !line.contains(&b'\n') {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .filter(|remaining| !remaining.is_zero())
                .ok_or_else(|| invalid("packaged eon versions output timed out"))?;
            output.set_read_timeout(Some(remaining))?;
            let mut buffer = [0; 128];
            let limit = buffer.len().min(1024 - line.len());
            let count = output.read(&mut buffer[..limit])?;
            if count == 0 {
                break;
            }
            line.extend_from_slice(&buffer[..count]);
        }
        Ok(line)
    })();
    let status = child.wait().map_err(|error| failure(11, error))?;
    if !status.success() {
        return Err(failure(
            11,
            invalid("packaged eon versions failed or timed out; current unchanged"),
        ));
    }
    let line = line.map_err(|error| failure(11, error))?;
    if !line.contains(&b'\n') {
        return Err(failure(
            11,
            invalid("missing newline in packaged eon versions output (current unchanged)"),
        ));
    }
    if let Some(expected) = expected {
        let text = String::from_utf8_lossy(&line);
        let mut words = text.lines().next().unwrap_or_default().split_whitespace();
        if words.next() != Some("eon") || words.next() != Some(expected) {
            return Err(failure(
                10,
                invalid("packaged eon version differs from the archive URL; current unchanged"),
            ));
        }
    }
    Ok(())
}

fn select(prefix: &Path, hash: &str, expected: Option<&str>, url: Option<&str>) -> io::Result<()> {
    selected(prefix)?;
    let has_bin = bin_owned(prefix)?;
    let target = version(prefix, hash)?;
    smoke(&target, expected)?;
    if let Some(url) = url {
        let mut receipt = tempfile::Builder::new()
            .prefix(".eon-source-")
            .tempfile_in(&target)?;
        writeln!(receipt, "{MARKER}{hash}\n{url}")?;
        receipt
            .persist(target.join(".eon-source"))
            .map_err(|e| e.error)?;
    }
    let temporary = tempfile::Builder::new()
        .prefix(".eon-select-")
        .tempdir_in(prefix)?;
    symlink(
        Path::new("versions").join(hash),
        temporary.path().join("current"),
    )?;
    if !has_bin {
        symlink("../current/eon", prefix.join("bin/eon"))?;
    }
    fs::rename(temporary.path().join("current"), prefix.join("current"))
}

fn remove(prefix: &Path) -> io::Result<()> {
    selected(prefix)?;
    match bin_owned(prefix) {
        Ok(true) => fs::remove_file(prefix.join("bin/eon"))?,
        Ok(false) => (),
        Err(error) => eprintln!("eon-install: {error}"),
    }
    if selected(prefix)?.is_some() {
        fs::remove_file(prefix.join("current"))?;
    }
    Ok(())
}

fn download_command(url: &str, destination: &Path) -> Command {
    // Shared curl HTTPS policy: docs/INSTALLER.md.
    let mut command = Command::new("curl");
    command
        .args([
            "--disable",
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--globoff",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--tlsv1.2",
            "--connect-timeout",
            "15",
            "--max-time",
            "900",
            "--max-redirs",
            "5",
        ])
        .arg("--output")
        .arg(destination)
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null());
    command
}

fn download(url: &str, destination: &Path) -> io::Result<()> {
    let status = download_command(url, destination).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(failure(13, invalid(format!("download failed: {url}"))))
    }
}

fn release(url: &str) -> io::Result<(&str, &str, &str)> {
    let (base, filename) = url
        .rsplit_once('/')
        .ok_or_else(|| invalid("expected exact HTTPS archive URL"))?;
    if !base.starts_with("https://")
        || base.len() <= 8
        || url.chars().any(|c| c.is_control() || c == '?' || c == '#')
        || !filename
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || !filename.starts_with("eon-")
        || !filename.ends_with("-x86_64-linux.tar.zst")
    {
        return Err(invalid(
            "expected pinned HTTPS eon-<version>-x86_64-linux.tar.zst URL",
        ));
    }
    Ok((base, filename, filename.strip_suffix(".tar.zst").unwrap()))
}

fn checksum(text: &str, filename: &str) -> io::Result<String> {
    let matches: Vec<_> = text
        .lines()
        .filter_map(|line| {
            let (hash, name) = line.split_once("  ")?;
            (name == filename).then_some(hash)
        })
        .collect();
    match matches.as_slice() {
        [hash] if digest_valid(hash) => Ok((*hash).to_owned()),
        _ => Err(invalid(
            "signed checksums must bind exactly one matching archive",
        )),
    }
}

fn install(prefix: &Path, url: &str, signers: &Path, dry_run: bool) -> io::Result<()> {
    let (base, filename, root) = release(url)?;
    let invalid_signers = || {
        failure(
            14,
            invalid(format!(
                "signer record is missing, unreadable or invalid for eon-release ({}); {SIGNERS_REQUIRED}",
                signers.display()
            )),
        )
    };
    if !fs::metadata(signers).is_ok_and(|metadata| metadata.is_file()) {
        return Err(invalid_signers());
    }
    let parsed = Command::new("ssh-keygen")
        .args(["-Y", "match-principals", "-I", "eon-release", "-f"])
        .arg(signers)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => invalid("ssh-keygen missing; install OpenSSH 8.9+"),
            _ => invalid(format!("cannot run ssh-keygen: {error}")),
        })?;
    if parsed.stderr.starts_with(b"Unsupported operation for -Y:") {
        return Err(invalid("this ssh-keygen is too old (needs OpenSSH 8.9+)"));
    }
    io::stderr().write_all(&parsed.stderr)?;
    if !parsed.status.success() {
        return Err(invalid_signers());
    }
    let downloads = tempfile::tempdir()?;
    for name in ["SHA256SUMS", "SHA256SUMS.sig"] {
        download(&format!("{base}/{name}"), &downloads.path().join(name))?;
    }
    let hash = (|| {
        let sums = downloads.path().join("SHA256SUMS");
        let status = Command::new("ssh-keygen")
            .args(["-Y", "verify", "-f"])
            .arg(signers)
            .args(["-I", "eon-release", "-n", "eon-bundle", "-s"])
            .arg(downloads.path().join("SHA256SUMS.sig"))
            .stdin(File::open(&sums)?)
            .status()?;
        if !status.success() {
            return Err(invalid("release signature verification failed"));
        }
        let hash = checksum(&fs::read_to_string(sums)?, filename)?;
        let archive = downloads.path().join(filename);
        download(url, &archive)?;
        let mut digest = Sha256::new();
        let mut input = File::open(&archive)?;
        let mut buffer = [0; 65536];
        loop {
            let count = input.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        if digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
            != hash
        {
            return Err(invalid("archive SHA-256 mismatch"));
        }
        Ok(hash)
    })()
    .map_err(|error| failure(10, error))?;
    if dry_run {
        println!(
            "Verified {hash}; would install and select under {}",
            prefix.display()
        );
        return Ok(());
    }
    let _lock = prefix_lock(prefix, true)?;
    selected(prefix)?;
    bin_owned(prefix)?;
    let target = prefix.join("versions").join(&hash);
    let present = match fs::symlink_metadata(&target) {
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    let expected = root
        .strip_prefix("eon-")
        .unwrap()
        .strip_suffix("-x86_64-linux")
        .unwrap();
    if !present {
        let staging = tempfile::Builder::new()
            .prefix(".eon-stage-")
            .tempdir_in(prefix)?;
        extract(
            zstd::stream::read::Decoder::new(File::open(downloads.path().join(filename))?)?,
            staging.path(),
            root,
        )
        .map_err(|error| failure(10, error))?;
        let payload = staging.path().join(root);
        entrypoint(&payload)?;
        smoke(&payload, Some(expected))?;
        let mut receipt = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(payload.join(".eon-source"))?;
        writeln!(receipt, "{MARKER}{hash}\n{url}")?;
        fs::rename(payload, &target)?;
    }
    select(prefix, &hash, Some(expected), present.then_some(url))?;
    println!(
        "Selected {hash}\nRun {}/bin/eon; previous payloads are retained.",
        prefix.display()
    );
    Ok(())
}

struct Options {
    command: String,
    value: Option<String>,
    prefix: PathBuf,
    signers: Option<PathBuf>,
    dry_run: bool,
}

fn options(args: impl IntoIterator<Item = std::ffi::OsString>) -> io::Result<Options> {
    let mut prefix = None;
    let mut signers = None;
    let mut dry_run = false;
    let mut positions = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--prefix") if prefix.is_none() => {
                prefix = Some(PathBuf::from(
                    args.next().ok_or_else(|| invalid("missing prefix"))?,
                ))
            }
            Some("--signers") if signers.is_none() => {
                signers = Some(PathBuf::from(
                    args.next().ok_or_else(|| invalid(SIGNERS_REQUIRED))?,
                ))
            }
            Some("--dry-run") if !dry_run => dry_run = true,
            Some(value) if !value.starts_with('-') => positions.push(value.to_owned()),
            _ => return Err(invalid("invalid argument; use --help")),
        }
    }
    if positions
        .first()
        .is_some_and(|command| command == "install")
        && signers.is_none()
    {
        return Err(invalid(SIGNERS_REQUIRED));
    }
    let valid = matches!(positions.as_slice(), [command, _] if command == "install" && signers.is_some())
        || matches!(positions.as_slice(), [command, _] if command == "rollback" && signers.is_none())
        || matches!(positions.as_slice(), [command] if command == "remove" && signers.is_none());
    if !valid {
        return Err(invalid("invalid command; use --help"));
    }
    if signers.as_ref().is_some_and(|path| !path.is_absolute()) {
        return Err(invalid(SIGNERS_REQUIRED));
    }
    if positions[0] == "install" {
        release(&positions[1])?;
    } else if positions[0] == "rollback" && !digest_valid(&positions[1]) {
        return Err(invalid("version must be a lowercase SHA-256 digest"));
    }
    let prefix = prefix
        .or_else(|| {
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|p| p.join("eon/install"))
        })
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".local/share/eon/install"))
        })
        .ok_or_else(|| invalid("provide --prefix or an absolute HOME/XDG_DATA_HOME"))?;
    if !prefix.is_absolute()
        || prefix
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(invalid("prefix must be absolute without parent traversal"));
    }
    Ok(Options {
        command: positions.remove(0),
        value: positions.pop(),
        prefix,
        signers,
        dry_run,
    })
}

fn run() -> io::Result<()> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if arguments.is_empty() || arguments == ["--help"] || arguments == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    if arguments == ["--version"] {
        println!("eon-install {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err(invalid("only x86_64 Linux is supported"));
    }
    let options = options(arguments)?;
    if options.command == "install" {
        return install(
            &options.prefix,
            options.value.as_deref().unwrap(),
            options.signers.as_deref().unwrap(),
            options.dry_run,
        );
    }
    if options.dry_run {
        println!(
            "Would {} under {}; all payloads retained",
            options.command,
            options.prefix.display()
        );
        return Ok(());
    }
    let _lock = prefix_lock(&options.prefix, false)?;
    if options.command == "rollback" {
        let hash = options.value.as_deref().unwrap();
        select(&options.prefix, hash, None, None)?;
        println!("Selected {hash}");
    } else {
        remove(&options.prefix)?;
        println!(
            "Removed owned entrypoints; payloads retained under {}",
            options.prefix.join("versions").display()
        );
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("eon-install: {error}");
        std::process::exit(
            error
                .get_ref()
                .and_then(|error| error.downcast_ref::<Failure>())
                .map_or(1, |failure| failure.status),
        );
    }
}

#[cfg(test)]
mod tests;
