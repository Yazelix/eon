//! A transient `.app` bundle for a test's macOS window process. Launch Services activates a
//! bundle (`/usr/bin/open -a`); a bare executable on macOS CI stays inactive (eon-quy4x).

use std::{fs, io, path::Path, path::PathBuf};

/// Copies `exe` into `dir/Worker.app` as `executable`, which keeps the name prefix mac-proof
/// finds surviving test processes by, and returns the bundled executable.
pub fn worker(dir: &Path, exe: &Path, executable: &str, id: &str) -> io::Result<PathBuf> {
    let contents = dir.join("Worker.app/Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    let worker = contents.join("MacOS").join(executable);
    fs::copy(exe, &worker)?;
    fs::write(
        contents.join("Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>{executable}</string>
<key>CFBundleIdentifier</key><string>org.yazelix.eon.test.{id}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>"#
        ),
    )?;
    Ok(worker)
}
