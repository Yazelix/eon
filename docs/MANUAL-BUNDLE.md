# Manual Linux bundle

Orbit, Venus, Eon and Eon Runtime commit hashes from before 2026-10-14 in this
file identify revisions outside this repository: history, not proof.
Upstream project revisions keep their usual meaning.

`eon-VERSION-x86_64-linux.tar.zst` is Eon's Nix-free Linux archive, where
VERSION is the Eon package version. From v0.2.0 each
[GitHub release](https://github.com/Yazelix/eon/releases) publishes it with
the installer, `SHA256SUMS` and its signature
([release assets](INSTALLER.md#release-assets)). `nix build .#manual-bundle`
produces the archive from source. `.#release`
([release assets](INSTALLER.md#release-assets)) adds the source
companion, installer and `SHA256SUMS`. Nix builds the artifact; the extracted
entrypoint requires no installed Nix, store, daemon or evaluator. The archive targets
x86_64 Linux native Wayland. The [installer](INSTALLER.md#install-a-release)
is the usual way to install it and lists the
[limits](INSTALLER.md#limits-of-the-published-install) of the published
install; this page describes the archive itself and manual extraction.

## Execution and host boundary

Extract into a directory owned by your user, then invoke its `eon` executable
from any working directory. An external symlink to it also works. Move the
bundle while stopped; keep the selected payload while terminals use it.
Configuration, state and sockets follow the existing [rules](CONFIGURATION.md)
outside the payload.

The [installer](INSTALLER.md) additionally needs host `curl` with HTTPS,
OpenSSH 8.9 or newer `ssh-keygen` for signer-file preflight and signature
verification, and GNU coreutils `timeout` for the packaged check.

The payload is Eon's Nix closure relinked at build time to run on the host's
glibc. Every dynamically linked program's interpreter is the x86-64 psABI
loader `/lib64/ld-linux-x86-64.so.2`, library search paths are relative to each
file, and store symlinks are relative. The archive's `eon` links to a static
launcher inside the payload. Copies of that launcher replace the Nix wrapper
scripts and set their environment relative to wherever the payload sits, minus
entries in the excluded store paths and plus data roots only the payload needs.
Programs that need data from a compiled-in store path get it from that
environment or from a link the payload adds where they look next. Eon, Orbit,
Venus and managed tools run from their payload paths and need no host `/nix`.
Some still probe their compiled-in store paths first, so on a host whose `/nix`
holds those exact paths, Helix, for example, reads its runtime from there. PID
identities, networking, arguments and working directory retain their existing
meaning. No second component graph is maintained.

The host supplies glibc 2.39 or newer, with its loader at the psABI path, its
NSS modules and locales; `libgcc_s`; `libwayland-client` for Venus; and a
Vulkan driver, which Venus loads through its bundled Vulkan loader. It must also
provide `/proc`, `/dev`, Unix sockets, writable user storage and native Wayland.
The build fails if a shipped program needs a newer glibc symbol version or a
library found neither in the payload nor among these host libraries. Nothing
checks the floor at install or launch: on an older glibc, `eon versions` and the
installer's check can pass while a program that needs a newer symbol fails when
it starts. The bundle needs no root, user namespace or security-policy change,
and changes no host policy. Orbit terminals are ordinary host processes,
without a namespace or the no-new-privileges flag. Other external tools, the
resolver, users, timezone, certificate store and desktop services remain host
inputs. CodexBar's `SSL_CERT_FILE` and `CURL_CA_BUNDLE` each default to the
bundled CA certificates, as in the Nix channel.
Orbit's existing CLI requires UTF-8 child arguments in both delivery modes.

The payload carries every other library its components link, plus their fonts,
terminfo and data. It leaves out glibc, Mesa and Wayland's libraries, and what
only they reach, such as LLVM. Hardware GPU compatibility, a minimum kernel,
X11/Xwayland and non-systemd qualification are not established; the installer
guide names the [distributions checked](INSTALLER.md#limits-of-the-published-install).

## Verification before extraction

Each release directory,
`https://github.com/Yazelix/eon/releases/download/vVERSION/`, holds the
immutable archive, `SHA256SUMS` and its signature `SHA256SUMS.sig`; the source
receipt is inside the archive. Write the signer record `allowed_signers` from
the Eon release public key as the
[installer guide](INSTALLER.md#install-a-release) shows; a key downloaded
beside the archive is not a trust anchor. In a POSIX shell, download the three
files, then verify the signature and the archive before extraction or
execution:

```sh
ssh-keygen -Y verify -f allowed_signers -I eon-release -n eon-bundle -s SHA256SUMS.sig < SHA256SUMS
sha256sum -c --ignore-missing SHA256SUMS
tar --zstd -xf eon-VERSION-x86_64-linux.tar.zst
./eon-VERSION-x86_64-linux/eon versions
./eon-VERSION-x86_64-linux/eon
```

The signature check shows that the release key signed the checksums, and
`sha256sum -c` shows that the archive matches them. With the GitHub CLI,
`gh attestation verify eon-VERSION-x86_64-linux.tar.zst -R Yazelix/eon`
additionally shows that this repository's release workflow built the archive.
Published releases are signed with the release key Lucca holds. The retained
development candidate used a disposable proof key whose private part was
removed; it carries no release authority.

Inside the archive, `component-manifest.json` and `flake.lock` are exact
producer inputs. `provenance.json` schema 3 binds their SHA-256 values, the
composed package and the target. Its `relink` entry records the glibc floor,
the excluded glibc, Mesa and Wayland store paths, and each substituted path with
the rebuild whose files ship under its name. ncurses is the one substitute: the
same source rebuilt with a header that replaces glibc 2.42's `cfgetospeed`, so
it runs on older glibc. The composed package path binds the in-tree Orbit,
Venus, runtime and Eon sources. `closure-paths.txt` lists the store paths the
payload ships; the rest of the package's closure is what the exclusions
removed. Relinking patches the shipped files, so these paths name each file's
origin, not its bytes. Archive assembly additionally writes the composition's
`share/eon-source-receipt.json` beside the packaged Eon's `bin`; that receipt is
not a file from the relinked package origin. The payload holds no absolute
symlink. These receipts consume the canonical graph rather than selecting
components independently.

The payload includes the static `eon-install` from the same source revision;
`provenance.json` names its producer output and `closure-paths.txt` includes it.
Its bytes match the separate release bootstrap. The existing bundle launcher
supplies Eon's product helper with its exact relocated `EON_INSTALLER` path,
replacing inherited values without a PATH lookup. The packaged Eon's `share`
directory carries the schema-1 `eon-source-receipt.json` (EON-C41), with the
producer's repository/revision/build/platform and a null direct-channel
`attribute`. The [installer guide](INSTALLER.md#installer-inside-a-payload)
describes independent signer setup, managed-prefix update checks and explicit
installation through that same trusted helper.

## Retained development proof

This proof covers the earlier Bubblewrap mechanism, which ran the unrelinked
closure at a private `/nix` inside a user namespace. `eon-zti4` replaced it:
stock Ubuntu 26.04 forbids that namespace, and inside it no terminal could use
`sudo`. The proof predates the single repository and awaits re-proof of the
relinked payload. The 2026-10-10 candidate archive has SHA-256
`ad351bb2c914f7319ba0bd1006a8ab77041a05375687a6aac350cd7a6294f971`.
Its Eon artifact is `/nix/store/ayb2ilp1rq7c95q4r1b3qn8qzdx5pw02-eon-0.1.0`,
with Orbit `6bc269c40b18f08b95778939518f77556ba91c67` and Venus
`58f2eaa8057627bdbf73262fdb10a1dc8b681ffc` from the unchanged manifest/lock.
The archive measures 406,102,478 bytes; its 409-path closure measures
1,830,687,400 NAR bytes. Extraction allocated 1,877,639,168 bytes on the proof
filesystem and took 14.88 seconds. These are observations, not bounds; build
caches and extra live generations are excluded.

A fresh isolated user environment on Pop!_OS 24.04/Linux 7.1.5 hides host `/nix`,
the checkout and the user's home. Private Sway 1.12 and packaged Mesa 26.1.2
lavapipe exercise a moved read-only root with spaces/apostrophes and an external
entrypoint symlink. Exact Nix/direct diagnostics, twelve managed tools, Unicode
arguments/cwd, native Nushell input, same-process detach/reopen and scoped Stop
pass. A missing private closure fails despite a matching host store package.
Altered signed inputs and incorrect archive digests fail verification.

The owning bead retains exact source hashes, commands, receipts and the
assert-based native probe under
`~/.local/state/eon/proofs/eon-manual-bundle-2026-10-10-m7mqh_vg/`.
This scripted native interaction shares the host kernel; it is not independent
machine, hardware-GPU or human screen-reader acceptance. VEN-C1 records the
narrow Orca limitation.

## Installer and publication handoff

The [static installer](INSTALLER.md) consumes this verified artifact, preserves
its layout and selects its root entrypoint. Its accepted development proof
under `eon-prove-thin-linux-bundle-installer-8r7n` covers placement,
upgrade, rollback and owned removal while retaining every version at its
original path. That bead records its exact second archive and unchanged
component graph. Its archives used the earlier Bubblewrap mechanism, which the
installer no longer accepts.

The archive root contains `THIRD-PARTY-NOTICES/` with the generated inventory,
license texts and attribution. It identifies the actual relinked store outputs
and the code embedded in their binaries, including the static launcher and
installer. Relinking changes interpreters and library search paths. The release
build refuses a payload with unresolved license or notice findings.
Each Rust binary's runtime audit dependencies must be covered by its producer's
crate inventory. Audit over-reporting requires exact package/version exceptions
bound to the producer, normalized lockfile, resolved dependency/feature graph, build
flags and target, with checked evidence anchors. Local version and binary-byte changes
preserve matching evidence; dependency changes and unused exceptions fail the check.
See the [inspection and renewal recipe](../eon/tools/archive-notices/README.md).
`eon-VERSION-x86_64-linux-sources.tar.zst` accompanies the binary on the same
release and is listed in its signed `SHA256SUMS`. The notices give its exact
filename, identify it as an attachment to the same release as the binary archive,
and point to [the releases page](https://github.com/Yazelix/eon/releases). These
directions also cover prerelease tags. The companion's `source-index.json` maps every inventoried copyleft
obligation to exact source, patches and build recipes, with hashes and instructions
in `BUILD-AND-RELINK.md`. It includes MPL-covered source as well as GPL/LGPL source.
The release build rejects missing source material or a source index whose inventory
hash differs from the notices actually in the binary archive. Keep the companion
published and accessible for as long as the binary is available.

The source companion includes the scripts used to build and relink the components
and instructions for replacing interface-compatible LGPL shared libraries in a
separate extracted copy. Its index records the glibc startup and GCC runtime
exceptions; the host supplies dynamic glibc, while startup objects may still be
embedded. Source and exception texts are included. Source inspection and extraction
need no Nix; rebuilding through the supplied recipes can use Nix and fetch normal
build tools. This does not claim that a draft release has been exercised or that
other redistribution and beta qualification gates are complete.

The archive and the default Nix package ship the same
[50 Helix grammars](../nix/helix-default-grammars.json). The standalone
[`helix-full-grammars`](CONFIGURATION.md#syntax-highlighting) package requires
Nix. If you have compatible parser files from the same Helix pin, add them
individually under `$(eon config dir)/helix/runtime/grammars`.

The archive includes Anima's Accelerando program and the Accelerando Terminal
fonts, adapted from gillverd's
[Accelerando-8192](https://github.com/gillverd/accelerando-8192) artwork. Eon
ships that artwork under MIT, chosen by Eon's maintainer
([record](../nix/notices/accelerando-grant.json),
[license](../licenses/accelerando-MIT)). The record pins the exact font and
glyph bytes it covers, and the notice check fails when the pinned Anima files
differ. `.#archive-accelerando-check` fails, and with it `.#manual-bundle` and
`.#release`, unless the archive's own fonts.conf finds both Accelerando faces,
byte for byte as recorded, and its Anima executable embeds the Accelerando
glyphs. `.#default` and `.#no-helix` carry the same check for the Nix package
and, on macOS, its Eon.app.

Manual-download copy: Download the immutable Linux archive, `SHA256SUMS` and
`SHA256SUMS.sig` from the release. Verify them with the Eon release public key
before extracting. Run the extracted `eon` on native Wayland with glibc 2.39
or newer and a Vulkan driver; Nix, root and user namespaces are unnecessary.
Keep the selected payload while its terminals are running.
