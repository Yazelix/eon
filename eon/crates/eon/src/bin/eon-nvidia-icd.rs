//! Nix-only NVIDIA driver staging. The bundle drops this helper and its closure.
#[cfg(target_os = "linux")]
mod linux {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{
        collections::{BTreeMap, BTreeSet},
        env, fs, io,
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, symlink},
        },
        path::{Path, PathBuf},
        process::Command,
    };

    type Failure = &'static str;
    type Result<T> = std::result::Result<T, Failure>;

    const GRAPHICS: &[&str] = &[
        "libGLX_nvidia",
        "libEGL_nvidia",
        "libnvidia-glsi",
        "libnvidia-tls",
        "libnvidia-glcore",
        "libnvidia-gpucomp",
        "libnvidia-glvkspirv",
        "libnvidia-rtcore",
        "libnvidia-allocator",
        "libnvidia-eglcore",
        "libnvidia-egl-wayland",
        "libnvidia-egl-wayland2",
        "libnvidia-egl-gbm",
        "libnvidia-egl-xcb",
        "libnvidia-egl-xlib",
        "libnvidia-tileiras",
        "libnvidia-ptxjitcompiler",
    ];
    struct Stager {
        host: PathBuf,
        runpath: String,
        floor: (u32, u32, u32),
        patchelf: PathBuf,
        readelf: PathBuf,
    }

    struct Sources {
        manifest: Value,
        files: BTreeMap<String, PathBuf>,
    }

    fn version(text: &str) -> Option<(u32, u32, u32)> {
        let mut numbers = text.split('.');
        let major = numbers.next()?.parse().ok()?;
        let minor = numbers.next()?.parse().ok()?;
        let patch = numbers.next().unwrap_or("0").parse().ok()?;
        numbers.next().is_none().then_some((major, minor, patch))
    }

    fn library_name(name: &str, prefix: &str) -> bool {
        name.strip_prefix(prefix)
            .is_some_and(|suffix| suffix == ".so" || suffix.starts_with(".so."))
    }

    fn safe_dir(path: &Path) -> Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(metadata)
                if metadata.is_dir()
                    && metadata.uid() == rustix::process::getuid().as_raw()
                    && metadata.mode() & 0o7777 == 0o700 =>
            {
                Ok(true)
            }
            Ok(_) => Err("unsafe_cache_dir"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err("unsafe_cache_dir"),
        }
    }

    fn private_dir(path: &Path) -> Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(_) => return Err("cache_create_failed"),
        }
        if safe_dir(path)? {
            Ok(())
        } else {
            Err("unsafe_cache_dir")
        }
    }

    fn cache_root() -> Result<PathBuf> {
        let base = env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|v| PathBuf::from(v).join(".cache")))
            .ok_or("missing_cache_home")?;
        let text = base.to_str().ok_or("unsafe_cache_dir")?;
        if !base.is_absolute() || text.contains([':', '\n', '\r', '$']) {
            return Err("unsafe_cache_dir");
        }
        let base = text.trim_end_matches('/');
        let base = PathBuf::from(if base.is_empty() { "/" } else { base });
        // XDG cache homes may be symlinks or writable by the user-private group.
        let base = match fs::metadata(&base) {
            Ok(m)
                if m.is_dir()
                    && m.uid() == rustix::process::getuid().as_raw()
                    && m.mode() & 0o002 == 0 =>
            {
                base.canonicalize().map_err(|_| "unsafe_cache_dir")?
            }
            Ok(_) => return Err("unsafe_cache_dir"),
            Err(e) if e.kind() == io::ErrorKind::NotFound && !base.is_symlink() => base,
            Err(_) => return Err("unsafe_cache_dir"),
        };
        if base
            .to_str()
            .is_none_or(|s| s.contains([':', '\n', '\r', '$']))
        {
            return Err("unsafe_cache_dir");
        }
        let eon = base.join("eon");
        safe_dir(&eon)?;
        let root = eon.join("nvidia-icd");
        safe_dir(&root)?;
        Ok(root)
    }

    fn recorded_failure(root: &Path, key: &str) -> Option<Failure> {
        let reason = fs::read_to_string(root.join(format!("failure-{key}"))).ok()?;
        [
            "cache_create_failed",
            "cache_copy_failed",
            "patchelf_failed",
            "cache_commit_failed",
            "driver_changed",
        ]
        .into_iter()
        .find(|v| *v == reason)
    }

    fn live(pid: u32, start: Option<u64>) -> bool {
        match eon_process::process_info(pid) {
            Ok(Some(info)) => !info.ended && start.is_none_or(|s| s == info.start),
            Ok(None) => false,
            Err(_) => true,
        }
    }

    fn lease(root: &Path, key: &str, caller: Option<u32>) -> Result<()> {
        let Some(pid) = caller else { return Ok(()) };
        let info = eon_process::process_info(pid)
            .map_err(|_| "cache_lease_failed")?
            .filter(|p| !p.ended)
            .ok_or("cache_lease_failed")?;
        fs::write(root.join(format!("lease-{key}-{pid}-{}", info.start)), "")
            .map_err(|_| "cache_lease_failed")
    }

    fn sweep_leases(root: &Path) -> io::Result<BTreeSet<String>> {
        let mut leased = BTreeSet::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(rest) = name.strip_prefix("lease-") {
                let mut fields = rest.split('-');
                if let (Some(key), Some(pid), Some(start), None) = (
                    fields.next(),
                    fields.next().and_then(|v| v.parse().ok()),
                    fields.next().and_then(|v| v.parse().ok()),
                    fields.next(),
                ) {
                    if live(pid, Some(start)) {
                        leased.insert(key.to_owned());
                    } else {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
        Ok(leased)
    }

    // A launcher leases its generation until exec and process exit, including
    // the interval before the driver appears in its mappings.
    fn prune(root: &Path, current: &str) {
        let Ok(leased) = sweep_leases(root) else {
            return;
        };
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        let mut generations = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(rest) = name.strip_prefix(".stage-") {
                if let Some(pid) = rest.split('-').next().and_then(|v| v.parse().ok())
                    && !live(pid, None)
                    && entry.file_type().is_ok_and(|t| t.is_dir())
                {
                    let _ = fs::remove_dir_all(entry.path());
                }
            } else if name.starts_with("failure-") {
                let _ = fs::remove_file(entry.path());
            } else if name != current
                && (name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
                    || name.starts_with(".damaged-"))
                && entry.file_type().is_ok_and(|t| t.is_dir())
            {
                generations.push(entry.path());
            }
        }
        generations.retain(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let key = name
                .strip_prefix(".damaged-")
                .and_then(|rest| rest.split('-').next())
                .unwrap_or(name);
            !leased.contains(key)
        });
        if generations.is_empty() {
            return;
        }
        let Ok(processes) = fs::read_dir("/proc") else {
            return;
        };
        let uid = rustix::process::getuid().as_raw();
        let mut needles: Vec<_> = generations
            .iter()
            .filter_map(|p| {
                let physical = p.canonicalize().ok()?;
                let mut bytes = physical.as_os_str().as_bytes().to_vec();
                bytes.push(b'/');
                Some((p, bytes))
            })
            .collect();
        for process in processes.flatten() {
            let Some(pid) = process.file_name().to_str().and_then(|v| v.parse().ok()) else {
                continue;
            };
            let path = process.path();
            // Non-dumpable processes have root-owned proc directories even for this uid.
            let process_uid = fs::read_to_string(path.join("status"))
                .ok()
                .and_then(|status| {
                    status
                        .lines()
                        .find_map(|line| line.strip_prefix("Uid:"))
                        .and_then(|uids| uids.split_whitespace().nth(1))
                        .and_then(|uid| uid.parse::<u32>().ok())
                })
                .or_else(|| fs::metadata(&path).ok().map(|m| m.uid()));
            if process_uid != Some(uid) {
                continue;
            }
            match fs::read(path.join("maps")) {
                Ok(maps) => {
                    needles.retain(|(_, needle)| !maps.windows(needle.len()).any(|w| w == needle))
                }
                // Leases cover wrapped Venus, while non-dumpable desktop daemons
                // cannot be allowed to block cleanup of every unused generation.
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    if live(pid, None)
                        && fs::read_to_string(path.join("comm")).is_ok_and(|name| {
                            name.starts_with("eon-venus") || name.starts_with(".eon-venus")
                        })
                    {
                        return;
                    }
                }
                Err(_) if live(pid, None) => return,
                Err(_) => (),
            }
            if needles.is_empty() {
                return;
            }
        }
        for (path, _) in needles {
            let _ = fs::remove_dir_all(path);
        }
    }

    impl Stager {
        fn path(&self, path: &str) -> PathBuf {
            self.host.join(path.trim_start_matches('/'))
        }

        fn driver(&self) -> Option<String> {
            fs::read_to_string(self.path("/sys/module/nvidia/version"))
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        }

        fn manifests(&self) -> Vec<PathBuf> {
            let mut dirs = vec![
                self.path("/etc/vulkan/icd.d"),
                self.path("/usr/share/vulkan/icd.d"),
                self.path("/usr/local/share/vulkan/icd.d"),
            ];
            if let Some(value) = env::var_os("XDG_DATA_DIRS") {
                dirs.extend(
                    env::split_paths(&value)
                        .filter(|p| p.is_absolute() && !p.starts_with("/nix/store"))
                        .map(|p| p.join("vulkan/icd.d")),
                );
            }
            let mut manifests = Vec::new();
            for dir in dirs {
                let Ok(entries) = fs::read_dir(dir) else {
                    continue;
                };
                let mut names: Vec<_> = entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|p| {
                        p.file_name()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.starts_with("nvidia_icd") && s.ends_with(".json"))
                            && p.is_file()
                    })
                    .collect();
                names.sort();
                manifests.extend(names);
            }
            manifests.sort_by_key(
                |path| match path.file_name().and_then(|name| name.to_str()) {
                    Some("nvidia_icd.x86_64.json") => 0,
                    Some("nvidia_icd.json") => 1,
                    _ => 2,
                },
            );
            manifests
        }

        fn select_sources(
            &self,
            manifests: &[PathBuf],
            driver: &str,
        ) -> Result<(PathBuf, Sources)> {
            let mut failure = None;
            for manifest in manifests {
                match self.sources(manifest, driver) {
                    Ok(sources) => return Ok((manifest.clone(), sources)),
                    Err(reason) => {
                        failure.get_or_insert(reason);
                    }
                }
            }
            Err(failure.unwrap_or("missing_host_icd"))
        }

        fn x86_64_elf(path: &Path) -> bool {
            use std::io::Read;
            let mut header = [0; 20];
            fs::File::open(path)
                .and_then(|mut file| file.read_exact(&mut header))
                .is_ok()
                && header[..6] == *b"\x7fELF\x02\x01"
                && header[18..20] == [62, 0]
        }

        fn sources(&self, manifest: &Path, driver: &str) -> Result<Sources> {
            let manifest: Value =
                serde_json::from_slice(&fs::read(manifest).map_err(|_| "invalid_host_icd")?)
                    .map_err(|_| "invalid_host_icd")?;
            if manifest["file_format_version"]
                .as_str()
                .and_then(version)
                .is_none()
                || manifest["ICD"]["api_version"]
                    .as_str()
                    .and_then(version)
                    .is_none()
            {
                return Err("invalid_host_icd");
            }
            let library = manifest["ICD"]["library_path"]
                .as_str()
                .ok_or("invalid_host_icd")?;
            let name = Path::new(library)
                .file_name()
                .and_then(|v| v.to_str())
                .ok_or("invalid_host_icd")?;
            if !library_name(name, "libGLX_nvidia") {
                return Err("invalid_host_icd");
            }
            let glx = if Path::new(library).is_absolute() {
                Some(self.path(library))
            } else if library == name {
                [
                    "/usr/lib/x86_64-linux-gnu",
                    "/usr/lib64",
                    "/usr/lib",
                    "/lib/x86_64-linux-gnu",
                    "/lib64",
                    "/lib",
                ]
                .into_iter()
                .map(|dir| self.path(dir).join(library))
                .find(|p| p.is_file())
            } else {
                None
            }
            .ok_or("missing_host_dso")?;
            let real_glx = glx.canonicalize().map_err(|_| "missing_host_dso")?;
            if !Self::x86_64_elf(&real_glx) {
                return Err("invalid_host_dso");
            }
            if real_glx.file_name().and_then(|v| v.to_str())
                != Some(&format!("libGLX_nvidia.so.{driver}"))
            {
                return Err("driver_version_mismatch");
            }
            let mut files = BTreeMap::new();
            // Follow the physical directory as well as the SONAME directory
            // used by distributions that keep the driver in a versioned tree.
            let directories: std::collections::BTreeSet<_> = [glx.parent(), real_glx.parent()]
                .into_iter()
                .flatten()
                .collect();
            for dir in directories {
                for entry in fs::read_dir(dir).map_err(|_| "missing_host_dso")? {
                    let entry = entry.map_err(|_| "missing_host_dso")?;
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    let Some(prefix) = GRAPHICS.iter().find(|p| library_name(name, p)) else {
                        continue;
                    };
                    let real = entry
                        .path()
                        .canonicalize()
                        .map_err(|_| "missing_host_dso")?;
                    if !real.is_file() || real.starts_with("/nix/store") {
                        return Err("missing_host_dso");
                    }
                    if !Self::x86_64_elf(&real) {
                        return Err("invalid_host_dso");
                    }
                    let real_name = real
                        .file_name()
                        .and_then(|v| v.to_str())
                        .ok_or("missing_host_dso")?;
                    if !library_name(real_name, prefix) {
                        return Err("missing_host_dso");
                    }
                    // External EGL platform plug-ins have independent versions.
                    if !prefix.starts_with("libnvidia-egl-")
                        && real_name != format!("{prefix}.so.{driver}")
                    {
                        // An unreferenced old version may coexist with the active one.
                        if name == real_name {
                            continue;
                        }
                        return Err("driver_version_mismatch");
                    }
                    files.insert(name.to_owned(), real.clone());
                    files.insert(real_name.to_owned(), real);
                }
            }
            files.insert("libGLX_nvidia.so.0".into(), real_glx.clone());
            files.insert(format!("libGLX_nvidia.so.{driver}"), real_glx);
            Ok(Sources { manifest, files })
        }

        fn key(&self, sources: &Sources, driver: &str) -> Result<String> {
            // Bump v1 when the staged layout or patching format changes.
            let mut hash = Sha256::new();
            hash.update(format!(
                "v1\n{driver}\n{}\n{}",
                self.runpath, sources.manifest
            ));
            for (name, file) in &sources.files {
                let m = fs::metadata(file).map_err(|_| "missing_host_dso")?;
                hash.update(format!(
                    "\n{name}\t{file:?}\t{}\t{}\t{}\t{}\t{}",
                    m.dev(),
                    m.ino(),
                    m.size(),
                    m.mtime(),
                    m.mtime_nsec()
                ));
            }
            Ok(format!("{:x}", hash.finalize()))
        }

        fn check_elf(&self, path: &Path, files: &BTreeMap<String, PathBuf>) -> Result<()> {
            let output = Command::new(&self.readelf)
                .env("LC_ALL", "C")
                .args(["-h", "-d", "-V", "--wide"])
                .arg(path)
                .output()
                .map_err(|_| "invalid_host_dso")?;
            if !output.status.success() || !output.stderr.is_empty() {
                return Err("invalid_host_dso");
            }
            let text = std::str::from_utf8(&output.stdout).map_err(|_| "invalid_host_dso")?;
            if !text.contains("ELF64")
                || !text.contains("DYN (Shared object file)")
                || !text.contains("Advanced Micro Devices X86-64")
            {
                return Err("invalid_host_dso");
            }
            let (mut needs, mut declared_needs, mut listed_needs) = (false, false, false);
            for line in text.lines() {
                declared_needs |= line.contains("(VERNEEDNUM)");
                if line.starts_with("Version needs section") {
                    needs = true;
                    listed_needs = true;
                }
                if line.starts_with("Version ") && !line.starts_with("Version needs section") {
                    needs = false;
                }
                if needs
                    && let Some((_, tail)) = line.split_once("Name: ")
                    && let Some(name) = tail.split_whitespace().next()
                {
                    if name == "GLIBC_PRIVATE" {
                        return Err("glibc_private_needed");
                    }
                    if let Some(required) = name.strip_prefix("GLIBC_")
                        && match required {
                            "ABI_DT_RELR" => self.floor < (2, 36, 0),
                            "ABI_GNU2_TLS" => self.floor < (2, 41, 0),
                            _ => version(required).is_none_or(|v| v > self.floor),
                        }
                    {
                        return Err("glibc_version_above_nix");
                    }
                }
                if line.contains("(NEEDED)") {
                    let needed = line
                        .split_once('[')
                        .and_then(|(_, tail)| tail.split_once(']'))
                        .map(|(name, _)| name)
                        .ok_or("invalid_host_dso")?;
                    if needed.contains('/')
                        || !(files.contains_key(needed)
                            || self
                                .runpath
                                .split(':')
                                .any(|dir| Path::new(dir).join(needed).is_file()))
                    {
                        return Err("missing_host_dso");
                    }
                }
            }
            if declared_needs && !listed_needs {
                return Err("invalid_host_dso");
            }
            Ok(())
        }

        fn validate(&self, sources: &Sources) -> Result<()> {
            let mut checked = std::collections::BTreeSet::new();
            for path in sources.files.values() {
                if checked.insert(path) {
                    self.check_elf(path, &sources.files)?;
                }
            }
            Ok(())
        }

        fn committed(&self, target: &Path, sources: &Sources) -> Result<bool> {
            if !safe_dir(target)? {
                return Ok(false);
            }
            let physical = target.canonicalize().map_err(|_| "invalid_cache")?;
            let json_path = target.join("share/vulkan/icd.d/nvidia_icd.json");
            let document: Value =
                serde_json::from_slice(&fs::read(json_path).map_err(|_| "invalid_cache")?)
                    .map_err(|_| "invalid_cache")?;
            if document["ICD"]["library_path"].as_str()
                != target.join("libGLX_nvidia.so.0").to_str()
                || sources.files.iter().any(|(name, source)| {
                    let real =
                        physical.join(source.file_name().expect("resolved source has filename"));
                    !fs::symlink_metadata(&real).is_ok_and(|m| m.is_file())
                        || target.join(name).canonicalize().ok().as_ref() != Some(&real)
                })
            {
                return Err("invalid_cache");
            }
            Ok(true)
        }

        fn build(
            &self,
            root: &Path,
            sources: &Sources,
            driver: &str,
            key: &str,
            manifest_path: &Path,
        ) -> Result<()> {
            let target = &root.join(key);
            let temp = Temp::new(root)?;
            let runpath = format!("{}:{}", target.display(), self.runpath);
            for (name, source) in &sources.files {
                let real_name = source.file_name().ok_or("missing_host_dso")?;
                let destination = temp.0.join(real_name);
                if !destination.exists() {
                    fs::copy(source, &destination).map_err(|_| "cache_copy_failed")?;
                    self.check_elf(&destination, &sources.files)?;
                    // A copied distro library may be read-only.
                    fs::set_permissions(
                        &destination,
                        std::os::unix::fs::PermissionsExt::from_mode(0o600),
                    )
                    .map_err(|_| "cache_copy_failed")?;
                    let patch = Command::new(&self.patchelf)
                        .env("LC_ALL", "C")
                        .args(["--set-rpath", &runpath])
                        .arg(&destination)
                        .output()
                        .map_err(|_| "patchelf_retry")?;
                    if !patch.status.success() {
                        let stderr = String::from_utf8_lossy(&patch.stderr);
                        eprint!("{stderr}");
                        // A resource or I/O failure can be repaired without changing the key.
                        let retry = patch.status.code().is_none()
                            || [
                                "No space left on device",
                                "Disk quota exceeded",
                                "Input/output error",
                                "Cannot allocate memory",
                            ]
                            .iter()
                            .any(|message| stderr.contains(message));
                        return Err(if retry {
                            "patchelf_retry"
                        } else {
                            "patchelf_failed"
                        });
                    }
                }
                if name.as_str() != real_name {
                    symlink(real_name, temp.0.join(name)).map_err(|_| "cache_copy_failed")?;
                }
            }
            let mut manifest = sources.manifest.clone();
            manifest["ICD"]["library_path"] = json!(target.join("libGLX_nvidia.so.0"));
            let directory = temp.0.join("share/vulkan/icd.d");
            fs::create_dir_all(&directory).map_err(|_| "cache_create_failed")?;
            fs::write(directory.join("nvidia_icd.json"), manifest.to_string())
                .map_err(|_| "cache_copy_failed")?;
            if self.key(&self.sources(manifest_path, driver)?, driver)? != key
                || self.driver().as_deref() != Some(driver)
            {
                return Err("driver_changed");
            }
            match fs::rename(&temp.0, target) {
                Ok(()) => Ok(()),
                Err(error)
                    if matches!(error.raw_os_error(), Some(libc::EEXIST | libc::ENOTEMPTY))
                        && self.committed(target, sources)? =>
                {
                    Ok(())
                }
                Err(_) => Err("cache_commit_failed"),
            }
        }

        fn stage(
            &self,
            manifest: &Path,
            sources: &Sources,
            driver: &str,
            prepare: bool,
            caller: Option<u32>,
        ) -> Result<PathBuf> {
            let root = cache_root()?;
            let key = self.key(sources, driver)?;
            let target = root.join(&key);
            if !prepare {
                if self.committed(&target, sources)? {
                    if self.driver().as_deref() != Some(driver) {
                        return Err("driver_changed");
                    }
                    return Ok(target);
                }
                let parent = root
                    .ancestors()
                    .find(|path| path.exists())
                    .ok_or("unsafe_cache_dir")?;
                rustix::fs::access(parent, rustix::fs::Access::WRITE_OK)
                    .map_err(|_| "cache_create_failed")?;
                self.validate(sources)?;
                return Err(recorded_failure(&root, &key).unwrap_or("cache_not_staged"));
            }
            if !matches!(self.committed(&target, sources), Ok(true)) {
                if recorded_failure(&root, &key) == Some("patchelf_failed") {
                    return Err("patchelf_failed");
                }
                self.validate(sources)?;
            }
            let base = root
                .parent()
                .and_then(Path::parent)
                .ok_or("unsafe_cache_dir")?;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(base)
                .map_err(|_| "cache_create_failed")?;
            // A cache base created through a symlinked ancestor now has a canonical path.
            let root = cache_root()?;
            let target = root.join(&key);
            private_dir(root.parent().ok_or("unsafe_cache_dir")?)?;
            private_dir(&root)?;
            // Protect leases and the generation publication/pruning boundary from other launches.
            let lock = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .open(root.join("lock"))
                .map_err(|_| "cache_create_failed")?;
            rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)
                .map_err(|_| "cache_create_failed")?;
            match self.committed(&target, sources) {
                Ok(true) => {
                    if self.driver().as_deref() != Some(driver) {
                        return Err("driver_changed");
                    }
                    let _ = sweep_leases(&root);
                    lease(&root, &key, caller)?;
                    return Ok(target);
                }
                Ok(false) => (),
                Err("invalid_cache") => {
                    let nonce = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_err(|_| "cache_commit_failed")?
                        .as_nanos();
                    fs::rename(
                        &target,
                        root.join(format!(".damaged-{key}-{}-{nonce}", std::process::id())),
                    )
                    .map_err(|_| "cache_commit_failed")?;
                }
                Err(reason) => return Err(reason),
            }
            if recorded_failure(&root, &key) == Some("patchelf_failed") {
                return Err("patchelf_failed");
            }
            self.validate(sources)?;
            if let Err(reason) = self.build(&root, sources, driver, &key, manifest) {
                if reason != "patchelf_retry"
                    && let Ok(temp) = Temp::new(&root)
                {
                    let file = temp.0.join("failure");
                    let _ = fs::write(&file, reason)
                        .and_then(|()| fs::rename(&file, root.join(format!("failure-{key}"))));
                }
                return Err(reason);
            }
            lease(&root, &key, caller)?;
            prune(&root, &key);
            Ok(target)
        }

        fn run(&self, prepare: bool, caller: Option<u32>) -> (Value, Option<PathBuf>, bool) {
            let driver = self.driver();
            let manifests = self.manifests();
            let device = self.path("/dev/nvidiactl").exists();
            let verdict = |state: &str, reason: Option<&str>| {
                json!({
                    "state": state, "driver_version": driver, "fallback_reason": reason
                })
            };
            if self.path("/run/opengl-driver").exists() || self.path("/etc/NIXOS").exists() {
                return (verdict("not-applicable", Some("nixos")), None, false);
            }
            if ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"]
                .iter()
                .any(|name| {
                    env::var_os(name).is_some_and(|v| v.to_string_lossy().contains("/nix/store/"))
                })
            {
                return (
                    verdict("not-applicable", Some("nix_vulkan_override")),
                    None,
                    false,
                );
            }
            if manifests.is_empty() {
                return (
                    verdict("not-applicable", Some("missing_host_icd")),
                    None,
                    device,
                );
            }
            if !device {
                return (
                    verdict("not-applicable", Some("missing_nvidia_device")),
                    None,
                    true,
                );
            }
            let Some(driver) = driver.as_deref() else {
                return (
                    verdict("fallback", Some("missing_driver_version")),
                    None,
                    true,
                );
            };
            match self
                .select_sources(&manifests, driver)
                .and_then(|(manifest, sources)| {
                    self.stage(&manifest, &sources, driver, prepare, caller)
                }) {
                Ok(path) => (verdict("staged", None), Some(path), true),
                Err(reason) => (verdict("fallback", Some(reason)), None, true),
            }
        }
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(root: &Path) -> Result<Self> {
            (0..100)
                .find_map(|n| {
                    let path = root.join(format!(".stage-{}-{n}", std::process::id()));
                    fs::DirBuilder::new()
                        .mode(0o700)
                        .create(&path)
                        .ok()
                        .map(|_| Self(path))
                })
                .ok_or("cache_create_failed")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn main() {
        let args: Vec<_> = env::args().skip(1).collect();
        let (mode, host, caller, runpath, floor, patchelf, readelf) = match args.as_slice() {
            [mode, host, runpath, floor, patchelf, readelf] => {
                (mode, host, None, runpath, floor, patchelf, readelf)
            }
            [mode, host, caller, runpath, floor, patchelf, readelf] => (
                mode,
                host,
                Some(caller.parse::<u32>().expect("launcher PID")),
                runpath,
                floor,
                patchelf,
                readelf,
            ),
            _ => std::process::exit(2),
        };
        let stager = Stager {
            host: host.into(),
            runpath: runpath.clone(),
            floor: version(floor.split('-').next().unwrap_or(floor)).expect("Nix glibc version"),
            patchelf: patchelf.into(),
            readelf: readelf.into(),
        };
        let prepare = match mode.as_str() {
            "prepare" => true,
            "diagnose" => false,
            _ => std::process::exit(2),
        };
        let (report, cache, pinned) = stager.run(prepare, caller);
        if prepare {
            eprintln!("venus: nvidia icd {report}");
            if let Some(cache) = cache {
                println!("{}", cache.display());
            } else if pinned {
                println!("-");
            }
        } else {
            println!("{report}");
        }
    }
}

#[cfg(target_os = "linux")]
fn main() {
    linux::main();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
