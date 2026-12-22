# Rust audit over-report evidence

These exact exceptions belong to the existing archive notice inventory.
The initial records were checked against the candidate produced from tree
`9dbb50a4171e760efd954c0175c0894b2ffcee98` (Linux x86_64, Eon 0.1.24).
`audit-exceptions.json` names each producer, root name and exact package version.
The checker binds these records to the normalized Cargo.lock, resolved runtime
and native package/feature sets, audited package sets, build flags, target and
pinned toolchain. Local package versions and binary bytes are excluded: ordinary
code and release-version changes preserve the dependency evidence. Dependency,
feature or build-context changes require explicit inspection and reviewed renewal;
unused exceptions and missing evidence anchors fail. The full native-binding
graph remains intact. See the checked-in [inspection and renewal recipe](../../eon/tools/archive-notices/README.md).
The binary SHA-256 values below identify observations, not acceptance keys.
Records before `eon-igae.15.6.1` (2026-11-19) cover two archive variants: the
full archive and a fallback without Accelerando, which that bead retired. The
archive now has one variant, so later renewals record one observation per
producer.
The historical `eon-c828u.13` observations below record the combined
renewal over reserved edge `8a19251d`, including the accepted `eon-tulof.4`
Venus features. Observations use source tree
`05ed9701cebcb6fc01b53683b094131cefaa4d4f`, including the directory-EOF review
fix. Earlier accepted observations remain labelled historical. The owning bead
records the final staged-tree gates and artifact identities after this update.

Each producer section gives the exact binary, source, vendor and actual build
flags from `nix log <producer-output>`. Its runtime graph uses
`cargo tree --locked --offline --target TARGET --manifest-path MANIFEST FLAGS
--package ROOT --edges normal,no-proc-macro --prefix none --format "{p}"`.
The normal/build graph uses the same command with `--edges normal,build`.
For multiple roots, repeat `--package ROOT` in the same command, preserving
feature unification. These reproduce the original notice producer commands.

To use the exact vendor outside the Nix sandbox, copy its `.cargo/config.toml`
to scratch, replace `@vendor@` and the quoted relative `cargo-vendor-dir` with
its absolute vendor path below, then pass `cargo --config SCRATCH/vendor.toml`.
No source, lockfile or features are changed.

For the **host** exceptions, the identities appear in the normal/build graph
but not the runtime graph: every selected path crosses a proc-macro or build
dependency boundary. `cargo tree` with the same arguments and
`--edges normal,build --invert NAME@VERSION` displays those paths. For the
**unselected** exceptions, the identities appear in neither graph and the
exact producer build log has no `Compiling NAME vVERSION` in its build phase.
The audit records conservatively retain disabled or unrelated dependencies.
No missing target runtime dependency is waived.

The independent observation is the real producer command and compilation log,
corroborated by the exact feature-selected dependency paths. Symbol namespaces
alone cannot distinguish package versions or standard-library code. As an
additional Helix check, `nm -C BIN` has no `steel_` namespace; Steel packages
are also absent from the actual compile log and selected graphs.

Full proof records, including the baseline-accepts/fixed-rejects dependency
omission, are owned by eon-igae.15.8. This records no new license decision.

### Embedder crates: `eon-orbit-protocol` and `eon-orbit-client` (eon-9ef7p.4)

Over `34a35cf8`, `orbit-protocol` 0.1.0 becomes `eon-orbit-protocol` 0.2.0, and
`Cargo.lock` gains one local package, `eon-orbit-client`, that only
`eon-orbit`'s dev-dependency reaches. No external package, version, checksum or
feature changes. The Ratatui example has its own lock outside these inputs, and
`Cargo.lock` has no `ratatui` or `crossterm` entry.

The realized graphs show only that. In each of the three, renaming the package
back and dropping the client's stanza and dev-dependency line, with the renamed
entries sorted again, reproduces the previously accepted graph byte for byte,
with its SHA-256. `eon-orbit-client` is in no runtime, native or audited set.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/03zz1y4bivi1fzj3c6m6c1y2zwspiqrk-eon-archive-notice-input.json`
exited 0 with identical exception identities. It renews only the three workspace
`graph_sha256` context digests: `a3399bee` → `9a2e697b` for Eon, `c4c141cc` →
`83ba3d3b` for Orbit, and `25bc0b88` → `004767a8` for Venus.

The protocol crate now packages its own `LICENSE`, a copy of `orbit/LICENSE`
with the same checksum, so `about.toml` reads it there and Venus's producer no
longer adds `orbit/LICENSE` to its source. This records no new license decision.

The digests above are from the reviewed branch, whose base had no `errno` edge.
At landing over `118b9716`, which has it (`eon-30imz`), the renewed digests are
`17b7f8c3` → `4cbdc4c6` for Eon, `7dbf1045` → `95606c96` for Orbit, and
`a6bcb61d` → `1ac13d1e` for Venus. They were derived without a build: edge's
three realized `graph.json` files with the landed `Cargo.lock` and the renamed
package, hashed again. The same derivation reproduces the three accepted, the
three branch and the three edge digests named here.

### Orbit selects `errno` (`eon-30imz`)

For `eon-30imz` over `d91d09fa`, `orbit/Cargo.toml` adds the already locked
`errno = "=0.3.14"` as a direct dependency on every platform. `Cargo.lock` adds
one edge from `eon-orbit` to `errno` and changes no package identity, version or
checksum.

Orbit's runtime tree grows from 9 to 10 identities and its normal/build tree
from 17 to 18. The only addition in both is `errno 0.3.14` (features `default`,
`std`). In the exact producer source and vendor,
`cargo tree --edges normal,no-proc-macro --invert errno@0.3.14` prints one path:
`eon-orbit` itself. The shared `eon-workspace-deps-0` build that the producer
links from compiles `errno v0.3.14`. The audit record for `errno` is therefore
covered by the runtime tree, and Orbit's unselected exception for it is removed.
`propose-audit-renewal` refuses the old file with
`orbit: changed exception identities need fresh evidence`.

The six host-only identities (`int-enum`, `proc-macro2`,
`proc-macro2-diagnostics`, `quote`, `syn`, `unicode-ident`) stay absent from the
runtime tree. Every inverted normal/build path of theirs crosses the proc-macro
`int-enum 1.2.0`, a dependency of `libghostty-vt`. Orbit has 6 host-only and 0
unselected exceptions.

Eon's and Venus's canonical graphs change only in the shared lock's new edge.
Their runtime, native feature and audited package sets are identical to the
preceding accepted ones. Each host-only identity is absent from the runtime tree
and present in the normal/build tree. Each unselected identity is absent from
both trees and from the producer's build log. The counts stay 12 host / 3
unselected for Eon and 20 / 10 for Venus. The other producers' graphs are
unchanged. That includes the installer's `064b1b27`, where `errno` is still in
neither tree, so its unselected exception stays.

- Producer source: `/nix/store/v8lj4rkn7b44c6ka5r6rdagkw8r9kdj5-source` (before this renewal's own edits).
- Vendor: `/nix/store/jky2bicwjpx58w72w9kkxq07ypmlc9gs-cargo-vendor-dir`.
- Orbit observation: `/nix/store/1j9lfr1rapdk01lsxsdbbmhxaddwnnxw-orbit-cargo-notices-0.1.0/audit`.
  Binary: `/nix/store/k6hh21q2bdvnj2ym8mzlm95xbml8jnh1-eon-orbit-0.1.0/bin/eon-orbit`
  with SHA-256 `ea9a8b99d3a095c3e33089e9f574177679641e579f7ae1a9fdd3a8fc16bc7de0`.
- Eon observation: `/nix/store/kz41xg7c2df8hrba0vd9430gkh5v9731-eon-cargo-notices-0.2.0/audit`.
- Venus observation: `/nix/store/ih1wgpih11vryaayb6iyg40198qbnaz9-venus-cargo-notices-0.1.0/audit`.
- Target: `x86_64-unknown-linux-gnu`, default features, no added root features.
- Actual producer flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package` for the respective root.

With Orbit's `errno` entry removed, `archive-notices propose-audit-renewal`
against realized notice input
`/nix/store/3iv5dx8b03sid6cr4asgw0ny4j8jrcxw-eon-archive-notice-input.json`
exited 0 and produced a proposal JSON-equal to the renewed exceptions. Only the
three workspace graph hashes change: Eon `a3399bee` to `17b7f8c3`, Orbit
`c4c141cc` to `7dbf1045`, and Venus `25bc0b88` to `a6bcb61d`. `errno` is
licensed MIT OR Apache-2.0, which the inventory already accepts, so there is no
new license decision.

### NVIDIA ICD cache hashing (`eon-yp6vg.97`)

The Linux stager hashes its cache key with the already locked `sha2 0.10.9`.
`Cargo.lock` adds one edge from Eon to `sha2` and changes no package identity,
version or checksum. Compared with the preceding accepted audit contexts,
only the canonical lock data differs for Eon, Orbit and Venus. The runtime,
native feature and audited package sets are unchanged. Each selected
host-only identity remains absent from the runtime tree, and each unselected
identity remains absent from both normal/build trees and the actual producer
compilation logs. The exception counts remain 12 host / 3 unselected for Eon,
6 / 1 for Orbit, and 20 / 10 for Venus.

- Eon observation: `/nix/store/n46hpw4hpiwzvjsfphi3mmp3b0hkp27v-eon-cargo-notices-0.1.29/audit`.
- Orbit observation: `/nix/store/0n8v16kkzgww63s66mvlycbkprj87rrz-orbit-cargo-notices-0.1.0/audit`.
- Venus observation: `/nix/store/60gvvj1f02rzd1fps2qb4h278hr42j2f-venus-cargo-notices-0.1.0/audit`.
- Target: `x86_64-unknown-linux-gnu`, default features, no added root features.
- Actual producer flags: `--target x86_64-unknown-linux-gnu --offline --profile release --package` for the respective root.

`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/08kqk6bg612zqs0lbk515g635xaq1a7s-eon-archive-notice-input.json`
produced a proposal JSON-equal to the renewed exceptions. Only the three
workspace graph hashes change: Eon `4e51a46a` to `a3399bee`, Orbit `2bb9b5e7`
to `c4c141cc`, and Venus `17a13711` to `25bc0b88`. All exception identities,
reasons and evidence anchors remain identical. There is no new license decision.

### Rune fork-only harness drop pin bump `156ec07c` (eon-yk31b.4.2)

For `eon-yk31b.4.2` over `78848e31`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock`, `flake.nix`, and `nix/notices/inputs.nix` move the pinned
`Yazelix/eon-rune` revision from `032183c3` to `156ec07c` (protected branch
`eon-pin-yk31b-4-2`, tree `9db3abcc`,
`outputHashes."rune-0.0.1" = sha256-Mb7aqbnfdNDXxpR7NiGxlE/dnS5vvFLIv+ywM0qjCtY=`).
The fork branch drops three fork-only test harnesses (`#3` Wayland close
witness, `#6` `rune-ref` qualification, `#17` `fork-sync/`), keeps `#1`
(`test-shards`, retained by the owner's ruling because unsharded `rune --lib`
tests exceed the 8 GiB local cap) and `#18` (Wayland test-exit teardown), and adds a
fourth test-only commit (`156ec07c4`) restoring Wayland first-show assertions
in `crates/rune/tests/gui_harness/overlay_gpu_lifecycle.rs` (`-17,955` net fork
lines, zero production diff). `Cargo.lock` changes only the 15 `eon-rune`
`source =` lines (498 packages, unchanged): no package is added or removed, and
no version, checksum, edge, or feature changes. The root `LICENSE` is
unchanged: `git diff --quiet 032183c3 156ec07c -- LICENSE` exits 0, so the
`inputs.nix` hash `sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=` still
names the new pin's file. `archive-notices propose-audit-renewal` against
realized notice input
`/nix/store/z5rfhnn5yi6ygi26rcp69csjh29pnc11-eon-archive-notice-input.json`
exited 0. Its proposal parses JSON-equal to the updated
`audit-exceptions.json`, with identical exception identities (Eon 12 host / 3
unselected, Orbit 6 / 1, Venus 20 / 10). It renews only the three workspace
`graph_sha256` context digests: `27104e51` → `4e51a46a` for Eon, `412b96d9` →
`2bb9b5e7` for Orbit, and `9dd73fd6` → `17a13711` for Venus. This records no
new license decision.

### `proptest` dev-dependency for wire codec laws (eon-s6deb)

For `eon-s6deb` over `644593c8`, `orbit/Cargo.toml`,
`orbit/crates/protocol/Cargo.toml`, and
`runtime/crates/eon-workspace-protocol/Cargo.toml` add `proptest =1.12.0`
(`default-features = false`) under `[dev-dependencies]` for wire codec law
tests. The workspace `Cargo.lock` adds eight dev-only packages (`chacha20
0.10.2`, `core_detect 1.0.0`, `proptest 1.12.0`, `rand 0.10.5`, `rand_core
0.10.1`, `rand_xorshift 0.5.0`, `regex-syntax 0.8.12`, and `unarray 0.1.4`),
dev-dependency edges from `eon-orbit`, `orbit-protocol`, and
`eon-workspace-protocol` to `proptest`, and via `proptest 1.12.0` → `rand
0.10.5` → `getrandom 0.4.3` → `rand_core 0.10.1` a `"rand_core"` dependency
edge under the already-locked `getrandom 0.4.3`; `lab/Cargo.lock` is unchanged.
In Eon's exact `x86_64-unknown-linux-gnu` vendor/feature-selected Cargo trees
(`/nix/store/w9rylr10xfzql7nxd5gcrqgw712aknsg-eon-cargo-notices-0.1.29/audit/{runtime-crates.txt,native-packages.txt}`:
189 runtime / 267 native entries, unchanged), `getrandom 0.4.3` (reached via
`tempfile 3.27.0`) has empty features (`features=`), and `rand_core 0.10.1` is
absent from both `runtime-crates.txt` and `native-packages.txt`. The
`eon-rust-0.1.29` build log (`cargoBuildHook flags: -j 8 --target
x86_64-unknown-linux-gnu --offline --profile release --package eon`) does not
compile `rand_core 0.10.1` (only the shared `eon-workspace-deps-0` build
compiles it for dev-dependencies), while `cargo-auditable` conservatively
retains `rand_core 0.10.1` in `eon`'s ELF audit data from the lockfile edge,
growing Eon's unselected exceptions from 2 to 3. With `["rand_core", "0.10.1"]`
added to Eon's unselected identities, `archive-notices propose-audit-renewal`
against realized notice input
`/nix/store/flpya3fq0alz0kzq4kcz4074bhmjz0vq-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` (Eon 12
host / 3 unselected, Orbit 6 / 1, and Venus 20 / 10; Orbit's and Venus's
runtime, native, and audited sets are unchanged), renewing only the three
workspace `graph_sha256` context digests: `596bddf4` → `27104e51` for Eon,
`fce295cb` → `412b96d9` for Orbit, and `25709358` → `9dd73fd6` for Venus. The
other producers' graphs are unchanged. This records no new license decision.

### serde_json float_roundtrip feature (eon-6anao)

For `eon-6anao` over `4c257722`, `runtime/crates/eon-runtime/Cargo.toml`
enables serde_json 1.0.151's `float_roundtrip` feature, which adds no crate or
dependency edge. `Cargo.lock` and `lab/Cargo.lock` are unchanged, and `eon`'s
shipped graphs keep the same packages
(`/nix/store/4gdskj3aqqgddm57hscfh1xswdfs14s5-eon-cargo-notices-0.1.29/audit/{runtime-crates.txt,native-packages.txt}`:
189 runtime / 267 native entries, no excepted identity among the runtime
crates). Only the resolved feature set in `graph.json` gains
`float_roundtrip`. `archive-notices propose-audit-renewal` against realized
notice input
`/nix/store/5k7di6rb99ncqfnphsv2dranwnkg9yy8-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json`, with
identical exception identities (Eon 12 host / 2 unselected), renewing only
Eon's `graph_sha256` context digest (`1e0efe2c` → `596bddf4`). Orbit's,
Venus's, and all other producers' graphs are unchanged. This records no new
license decision.

### Shared Unix-socket helpers in `eon-process` (`eon-57t2p.8`)

For `eon-57t2p.8` over `7a18ddfd`, `eon/crates/eon-process/Cargo.toml` enables
`rustix/net` (and dev-only `test-support` + `rustix/fs`), and
`runtime/crates/eon-runtime/Cargo.toml` moves `socket2 = "=0.6.5"` from
`[dependencies]` to `[dev-dependencies]`. `Cargo.lock` and `lab/Cargo.lock`
are unchanged; `socket2 0.6.5` drops out of `eon`'s shipped runtime and native
graphs (`/nix/store/p27c6gl2lss12yix9y15qrw3xmpznrd6-eon-cargo-notices-0.1.29/audit/{runtime-crates.txt,native-packages.txt}`:
189 runtime / 267 native entries, `socket2` absent). `archive-notices
propose-audit-renewal` against realized notice input
`/nix/store/xlx4s15na0h6j9jskb0jd4qc0xc6k8wz-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json`, with
identical exception identities (Eon 12 host / 2 unselected), renewing only
Eon's `graph_sha256` context digest (`bab307fa` → `1e0efe2c`). Orbit's,
Venus's, and all other producers' graphs are unchanged. This records no new
license decision.

### Winit seat text-input backport `21ff1ca4` pin bump (eon-yp6vg.85)

For `eon-yp6vg.85` over `85eb88ef`, `Cargo.toml`, `Cargo.lock` and
`flake.nix` move the root winit patch from `11ebb0da` to `21ff1ca4`
(`Yazelix/winit-0.30` branch `eon-rune-winit-a047e571-ime`,
`outputHashes."dpi-0.1.1" = sha256-7+82tPfavc0perCS5w5R2Q/iKNEeG8n0Y50MCpHVDko=`).
The fork commit changes only `src/platform_impl/linux/wayland/seat/mod.rs`
and `src/changelog/unreleased.md`, so its license files are unchanged.
`Cargo.lock` changes only the `winit` and `dpi` source lines: no package is
added or removed, and no version, checksum or dependency edge changes.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/c6pymxz61d4n8qi7wf39ky957lm2ra18-eon-archive-notice-input.json`
exited 0. Its proposal parses JSON-equal to the updated
`audit-exceptions.json`, with identical exception identities (Eon 12 host /
2 unselected, Orbit 6 / 1, Venus 20 / 10). It renews only the three workspace
`graph_sha256` context digests: `af408e96` → `bab307fa` for Eon, `230d6f51`
→ `fce295cb` for Orbit, and `76c2db7a` → `25709358` for Venus. The other
producers' graphs are unchanged. This records no new license decision.

### `eon-orbit` `eon-test-support` workspace dev-dep edge (eon-j6hyr)

For `eon-j6hyr` over `13c2e069`, `orbit/Cargo.toml` adds workspace-internal
`eon-test-support = { path = "../eon/crates/eon-test-support" }` under
`[dev-dependencies]` so `orbit/tests/lifecycle.rs` calls
`eon_test_support::require_test_sandbox()` before spawning Orbit servers. The
workspace `Cargo.lock` gains only one line (`"eon-test-support",` in
`eon-orbit`'s dependency list) and zero new packages, versions, checksums,
sources, or target runtime/native selections. `archive-notices
propose-audit-renewal` against realized notice input
`/nix/store/6abwir434ncl2p6gy69d8x83a5knpz67-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 12 host / 2 unselected, Orbit 6 / 1, and
Venus 20 / 10), renewing only the three workspace `graph_sha256` context
digests: `0971b737` → `af408e96` for Eon, `26d4ba15` → `230d6f51` for Orbit,
and `8004b5db` → `76c2db7a` for Venus. The other producers' graphs are
unchanged. This records no new license decision.

### Notification session-bus descriptor receive (eon-2abtu)

For `eon-2abtu` over `1aed72e8`, the Linux Runtime declares its existing
`async-io 2.6.0` and `async-trait 0.1.91` transitive dependencies directly.
The lockfile adds their two edges under `eon-runtime` with the same package
versions, sources and checksums.

Inspected the realized input
`/nix/store/hn5w096ps2d40k6np3874r1rgs16rd1r-eon-archive-notice-input.json`
from `96147986` (tree `e3150f97c470d5a971b7fa073fd14204851a707b`).
For Eon, Orbit, and Venus, `inspect-audit` used each report's context, lock,
runtime and native inventories and the producer's real binary directory.
`cmp` reproduced every candidate `graph.json` byte for byte. Repeating
inspection with `git show 1aed72e8:Cargo.lock` restored each previously
accepted SHA-256 exactly.

| Producer | Previous context SHA-256 | Candidate context SHA-256 |
| --- | --- | --- |
| Eon | `7b55ba4fa085546f68ef505757fd6810b33de3d2c10db131bc1e3ae666d10440` | `0971b7379159eaf10977841193cd0d6ba1429988f9a215c3ccab206cd4a74a55` |
| Orbit | `d5906415d6bfa34b64f65ef450ae968bdbaa0db3164e9d4e3125c3873bec3391` | `26d4ba155a7b4c78ffd7b3da8bc0460020e4b7e8c69fd6f41990857d61aa3744` |
| Venus | `7354a6a913c5f9aaaad7a1589331b643b783efc08122198a8615b92de38dfb12` | `8004b5db09e39c658cc9fe33db0ef8de3549001e11a346abd8b63c62e4268836` |

For all three graphs, `schema` and `context` are identical, including the
target, build flags and toolchain. `lock` gains the two dependency names.
`runtime`, `native` (including selected features) and `audits` are identical.
The `shipped` and `missing` observation sets also match. The exact
`x86_64-unknown-linux-gnu` inventories retain 84 runtime / 100 normal-build
entries for Eon, 9 / 17 for Orbit and 257 / 296 for Venus. Every host exception
remains in the normal/build inventory only, and both inventories exclude
every unselected exception. The individual producer build logs show no
compilation of an unselected identity. The shared workspace dependency build
covers multiple roots and cannot attribute compiled crates to one producer.

- Eon observation
  `/nix/store/b2xhlalcjhnacc1n7zdl80kxr2d770f0-eon-cargo-notices-0.1.29/audit/observation.json`.
- Orbit observation
  `/nix/store/1zqn95b1gd7ilndpm1hwm6kqar1wc16i-orbit-cargo-notices-0.1.0/audit/observation.json`.
- Venus observation
  `/nix/store/mxj2l3shk3zvgvn2amn3vwnqf1zydx9l-venus-cargo-notices-0.1.0/audit/observation.json`.

`archive-notices propose-audit-renewal` exited 0 against the realized
input. The proposal parses JSON-equal to `audit-exceptions.json`. It renews
only the digests above and retains Eon's 12 host / 2 unselected, Orbit's
6 / 1, and Venus's 20 / 10 exact exception identities. Existing license
decisions apply.

### Root-patched Rune `wgpu-hal` (eon-yp6vg.95)

For `eon-yp6vg.95` over `af6257e0`, the root `[patch.crates-io]` takes
`wgpu-hal` from Rune's pin `032183c3`, the rev that already supplies
`parley_engine`. `Cargo.lock` changes only that entry's source, from crates.io
(checksum `b6b7fb58…`) to the Rune Git rev (490 packages, unchanged). No
version, dependency edge or other checksum changes. Rune's
`vendor/wgpu-hal/Cargo.toml` is byte-identical to the registry 30.0.1 manifest,
so its dependencies and features are unchanged. Its license files
(`LICENSE.APACHE`, `LICENSE.MIT`) match the registry crate's, and
`cargo_source_licenses` already reviews the Rune source.

Canonical graphs, base input
`/nix/store/160bpd4h1dk8x31s8hal4z7davixv4xq-eon-archive-notice-input.json`
(`af6257e0`) against candidate input
`/nix/store/0w0flxhw63qi10vj8810irm5ir7w0g0p-eon-archive-notice-input.json`
(the working tree before this renewal's own edits), field by field in each
`audit/graph.json`:

- Eon (`--package eon`) and Orbit (`--package eon-orbit`): `context`,
  `runtime`, `native` and `audits` are identical. `lock` differs only by the
  `wgpu-hal` entry's source and checksum lines.
- Venus (`--package eon-venus`): `context` and `runtime` (257) are identical,
  and `lock` differs by the same lines. In `native` (296), only `wgpu-hal
  30.0.1` (`portable-atomic,renderdoc,vulkan`, features unchanged) moves from
  source `registry` to the Rune Git rev. In `audits` (307 entries), only the
  runtime `wgpu-hal 30.0.1` moves from source `crates.io` to `git`. The
  shipped binary links the patched crate.
- Each observation's `missing` and `shipped` sets equal the base ones:
  Eon 14, Orbit 7 and Venus 30 missing, exactly the excepted identities.

Classes, from the recipe's `cargo tree --locked --offline --target
x86_64-unknown-linux-gnu --package ROOT --prefix none --format "{p}"` at both
`af6257e0` and the candidate: every host identity is in the `--edges
normal,build` graph and absent from the `--edges normal,no-proc-macro`
runtime graph, and every unselected identity is in neither (Eon 84 runtime /
100 normal/build, Orbit 9 / 17, Venus 257 / 296, equal at base and
candidate).

Build logs (`nix log`, ANSI stripped): each producer's own build runs
`cargoBuildHook flags: -j 8 --target x86_64-unknown-linux-gnu --offline
--profile release --package ROOT` and compiles only workspace crates (plus
`libghostty-vt` and `libghostty-vt-sys` for Orbit), none of them excepted.
Dependencies compile in the shared `eon-workspace-deps-0` (`wys0hmr2…`),
built for `eon-orbit`, `eon-venus`, `eon` and `eon-bench`, so its log cannot
attribute a crate to one producer. It compiles `wgpu-hal v30.0.1
(https://github.com/Yazelix/eon-rune?rev=032183c3…)`, Eon's unselected
`foldhash 0.2.0` and `libm 0.2.16` and Orbit's `errno 0.3.14`, and none of
Venus's 10.

- Eon: observation
  `/nix/store/gqrxx2fj07j2v3qr5lqj5hdb5vx8snz8-eon-cargo-notices-0.1.29/audit/observation.json`,
  binary `/nix/store/vx7i7vhvhsfjg9y9xwc0v4yprj6ncc50-eon-rust-0.1.29/bin/eon`
  with SHA-256 `9760790c05a3020ee10bba19badb8debc855f30d43c8a4b86a09186292c58ca1`.
- Orbit: observation
  `/nix/store/pnx02ahv7i7qr9w7dd4f6j84pgkpvcpc-orbit-cargo-notices-0.1.0/audit/observation.json`,
  binary `/nix/store/lrk34b8giwaf9xjaphy6g1ng4ilyarwn-eon-orbit-0.1.0/bin/eon-orbit`
  with SHA-256 `aae91ea3588761476f7275b37ee76cac005fb24a7862bf8a76569e1c0e6bd62b`.
- Venus: observation
  `/nix/store/izn1rfg4db4ph6c7jx6a6dhkx9wdwfca-venus-cargo-notices-0.1.0/audit/observation.json`,
  binary `/nix/store/qlgbzgmwlyk2fr87j38ppivh4lpia22a-eon-venus-0.1.0/bin/.eon-venus-wrapped`
  with SHA-256 `7f6a3491b5dba8d31e583f5e2183af37d7e984a0c5c7a699e28e2e84b11c01bf`.

`archive-notices propose-audit-renewal` against the candidate input exited 0.
Its proposal parses JSON-equal to the updated `audit-exceptions.json`, with
identical exception identities (Eon 12 host / 2 unselected, Orbit 6 / 1,
Venus 20 / 10). It renews only the three workspace `graph_sha256` context
digests: `0180d7fb` → `7b55ba4f` for Eon, `04d74d61` → `d5906415` for Orbit,
and `89074486` → `7354a6a9` for Venus. This records no new license decision.

### Venus imports wgpu through `rune::wgpu` (eon-qft5c)

For `eon-qft5c` over `9180f136`, `venus/Cargo.toml` drops its three
`wgpu =30.0.1` declarations and adds Rune's `test-gpu-noop` feature to the
`rune` dev-dependency. `Cargo.lock` removes only the `eon-venus` -> `wgpu`
edge (490 packages, unchanged): no package is added or removed, and no
version or checksum changes. Rune still selects `std`, `wgsl`, `vulkan` on
Linux and `metal` on Apple, so the normal graph of `wgpu` and `wgpu-core`
loses only `noop`, and `wgpu-hal` is unchanged.

Canonical graphs, base input
`/nix/store/cad0nkbh54n70ggcz4hp9g6iwyji7i0n-eon-archive-notice-input.json`
(`9180f136`) against candidate input
`/nix/store/49p9994y3izlg67vw6a53jl61mxx0cpn-eon-archive-notice-input.json`
(tree `255c74e8`, before this renewal's own edits), field by field in each
`audit/graph.json`:

- Eon (`--package eon`) and Orbit (`--package eon-orbit`): `context`,
  `runtime`, `native` and `audits` are identical; `lock` differs only by the
  removed `"wgpu",` line under `eon-venus`.
- Venus (`--package eon-venus`): `context`, `runtime` (257) and `audits` are
  identical; `lock` differs by the same line; `native` (296) differs only in
  `wgpu 30.0.1` (`noop,parking_lot,std,vulkan,wgpu-core,wgsl` →
  `parking_lot,std,vulkan,wgsl`) and `wgpu-core 30.0.1` (loses `noop`).
- Each observation's `missing` and `shipped` sets equal the base ones:
  Eon 14, Orbit 7, Venus 30 missing, exactly the excepted identities.

Classes, from the recipe's `cargo tree --locked --offline --target
x86_64-unknown-linux-gnu --package ROOT --prefix none --format "{p}"` at both
`9180f136` and the candidate: every host identity is in the `--edges
normal,build` graph and absent from the `--edges normal,no-proc-macro`
runtime graph, and every unselected identity is in neither (Eon 84 runtime /
100 normal/build, Orbit 9 / 17, Venus 257 / 296, equal at base and
candidate).

Build logs (`nix log`, ANSI stripped): each producer's own build runs
`cargoBuildHook flags: -j 8 --target x86_64-unknown-linux-gnu --offline
--profile release --package ROOT` and compiles only workspace crates (plus
`libghostty-vt` and `libghostty-vt-sys` for Orbit), none of them excepted.
Dependencies compile in the shared `eon-workspace-deps-0`
(`gx153vkl…`; base `v78qlsim…`), built for `eon-orbit`, `eon-venus`, `eon`
and `eon-bench`, so its log cannot attribute a crate to one producer. It
compiles Eon's unselected `foldhash 0.2.0` and `libm 0.2.16` and Orbit's
`errno 0.3.14` at base and candidate alike, and none of Venus's 10.

- Eon: observation
  `/nix/store/h4w1sj3h6rzdizhjr4rmgxfxyi0rdfin-eon-cargo-notices-0.1.29/audit/observation.json`,
  binary `/nix/store/yimyh0j78vqzpmd5vigdw1svhk5rr8in-eon-rust-0.1.29/bin/eon`
  with SHA-256 `612e16effc042414f13e38c5a23df4aae0f652b50ebcd725c96706e8591bb4b3`.
- Orbit: observation
  `/nix/store/wnz716cnfblrzd1sgab28wspm4s89zv0-orbit-cargo-notices-0.1.0/audit/observation.json`,
  binary `/nix/store/zi559bc40m1mxc601lhlgmi7plgnhpwm-eon-orbit-0.1.0/bin/eon-orbit`
  with SHA-256 `aae91ea3588761476f7275b37ee76cac005fb24a7862bf8a76569e1c0e6bd62b`.
- Venus: observation
  `/nix/store/z1rhmalvjnydiyxxj7pq2jb4qidhqrz6-venus-cargo-notices-0.1.0/audit/observation.json`,
  binary `/nix/store/620bp3crsbb4vcblwjw0va106aj6a57s-eon-venus-0.1.0/bin/.eon-venus-wrapped`
  with SHA-256 `a640d692ff9c1486671569853fd7ab9df72483ea27de775d5dafa8619b971d73`.

`archive-notices propose-audit-renewal` against the candidate input exited 0.
Its proposal parses JSON-equal to the updated `audit-exceptions.json`, with
identical exception identities (Eon 12 host / 2 unselected, Orbit 6 / 1,
Venus 20 / 10). It renews only the three workspace `graph_sha256` context
digests: `39253b5f` → `0180d7fb` for Eon, `170ee40a` → `04d74d61` for Orbit,
and `94c2394b` → `89074486` for Venus. This records no new license decision.

### Rune rebase onto upstream `d7e116763c93` (eon-yk31b.4.3)

For `eon-yk31b.4.3` over `edd77ce3`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock`, `flake.nix`, and `nix/notices/inputs.nix` move the pinned
`Yazelix/eon-rune` revision from `870c042c` to `032183c3`
(`eon-pin-yk31b-4-3`, tree `e4c76354`, 12 fork patches rebased onto upstream
`d7e116763c93`,
`outputHashes."rune-0.0.1" = sha256-Ow9aeCxVUufAvU7d7xxeSVnkUgb5cCKT1Bmuk+6eySQ=`).
The root winit patch stays at `11ebb0da`. `Cargo.lock` changes only the 14
`eon-rune` source revisions (490 packages, unchanged): no package is added
or removed, and no version, checksum, edge or feature changes. The root
`LICENSE` is unchanged: `git diff --quiet 870c042c 032183c3 -- LICENSE`
exits 0, so the `inputs.nix` hash
`sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=` still names the new
pin's file.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/h9b01i46z44m68vabq4k4lcn4m5hp8rb-eon-archive-notice-input.json`
exited 0. Its proposal parses JSON-equal to the updated
`audit-exceptions.json`, with identical exception identities (Eon 12 host /
2 unselected, Orbit 6 / 1, Venus 20 / 10). It renews only the three workspace
`graph_sha256` context digests: `4a605480` → `39253b5f` for Eon, `7d6f5ba6`
→ `170ee40a` for Orbit, and `8d22b5e0` → `94c2394b` for Venus. This records
no new license decision.

### `rota-cli` and `eon-boat` move to `toml 1.1.4` (eon-m9s59.2)

For `eon-m9s59.2` over `5ee892ed`, `rota-cli` and `eon-boat` replace
`toml = "=0.8.23"` with the already-locked `toml 1.1.4+spec-1.1.0`
(`parse`, `serde`, `std`), and `eon-boat` drops its direct `libc` edge.
`Cargo.lock` loses exactly six packages, `toml 0.8.23`, `toml_datetime 0.6.11`,
`toml_edit 0.22.27`, `toml_write 0.1.2`, `serde_spanned 0.6.9` and
`winnow 0.7.15`, and adds none. Eon's runtime graph loses `indexmap 2.14.0`
and its `equivalent 1.0.2` and `hashbrown 0.17.1`, which `toml_edit 0.22.27`
reached. They stay in the normal/build graph only through the host path that
already covers `toml_edit 0.25.13+spec-1.1.0`: `cargo tree --edges
normal,build --invert` shows `toml_edit 0.25.13` → `proc-macro-crate 3.5.0`
→ `zbus_macros 5.19.0` and `zvariant_derive 5.15.1` (proc-macros), and the
runtime graph (`--edges normal,no-proc-macro`) has none of the three. The
audited binary still lists them, so Eon's host identities grow from 9 to 12
(2 unselected unchanged). With that identity edit,
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/l81lxhsngyq6bq31vd21cmz4986f3xxh-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json`, with
Orbit 6 / 1 and Venus 20 / 10 unchanged, renewing three `graph_sha256` context
digests: `8c40589b` → `4a605480` for Eon, `422c3065` → `7d6f5ba6` for Orbit
and `303ffbf3` → `8d22b5e0` for Venus. This records no new license decision.

### Venus-owned plain-text clipboard (`eon-yk31b.4.1`)

For `eon-yk31b.4.1` over `022cc14b`, `venus/Cargo.toml` adds direct platform
dependencies on the already-locked clipboard crates `wl-clipboard-rs =0.9.3`
(`cfg(target_os = "linux")`, `default-features = false`) and `arboard =3.6.1`
(`cfg(target_os = "macos")`, `default-features = false`) so Venus owns its
native plain-text clipboard worker directly instead of calling Rune's fork
patch `#4`. `Cargo.lock` adds only those two direct edges under `eon-venus`;
no crate version, revision, checksum, feature set, or license changes.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/czhl96y33cp1dibidnvhixjd1gcp2qbf-eon-archive-notice-input.json`
exited 0. Its proposal parses JSON-equal to the updated
`audit-exceptions.json`, with identical exception identities across every
producer (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus 20 / 10). It renews
only the three workspace `graph_sha256` context digests: `d859b8a3` →
`8c40589b` for Eon, `b14380d6` → `422c3065` for Orbit, and `2071cf01` →
`303ffbf3` for Venus. This records no new license decision.

### Rune rebase onto upstream `a047e5711b0e` and winit `11ebb0da` pin bump (eon-yp6vg.94)

For `eon-yp6vg.94` Step 2 over `9dc0afd4`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock`, `flake.nix`, and `nix/notices/inputs.nix` move the pinned
`Yazelix/eon-rune` revision from `eb9801aa` to `870c042c`
(`eon-pin-yp6vg-94`, tree `0ab7d28b`, the fork stack rebased onto upstream
`a047e5711b0e`,
`outputHashes."rune-0.0.1" = sha256-+boDmotIeZT8t51tRXnyoW7iBXDcwQqjXG+cCVyjocw=`)
and the root winit patch from `f49b5985` to `11ebb0da`
(`eon-rune-winit-a047e571`, four backports,
`outputHashes."dpi-0.1.1" = sha256-tnOTBQZ4XTh//heuNx/Mq0urSuyErwHXghg491M53xc=`).
The lock gains `jpeg-decoder 0.3.2` (from `rune-image`) and the Rune
workspace's `rune-justify` (from `rune-text`), and drops `xkbcommon 0.9.0`
(`rune` now uses the already-locked `xkbcommon-dl`). Existing packages gain
these edges: `rune-image` to `png`, `rune-text` to `zeno` and
`objc2-core-graphics` (it leaves `swash`), `rune-media` to `windows-core`,
and `objc2-app-kit` and `objc2-foundation` to `block2 0.6.2`. No existing
package changes version or checksum. Neither new package appears in the
realized notice inventory. The root `LICENSE` is unchanged:
`git diff --quiet eb9801aa 870c042c -- LICENSE` exits 0, so the `inputs.nix`
hash `sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=` still names the
new pin's file.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/bc5rip47s9yqq0cn2x1nzr856l673bjg-eon-archive-notice-input.json`
exited 0. Its proposal parses JSON-equal to the updated
`audit-exceptions.json`, with identical exception identities (Eon 9 host /
2 unselected, Orbit 6 / 1, Venus 20 / 10). It renews only the three workspace
`graph_sha256` context digests: `2df335e1` → `d859b8a3` for Eon, `9276047a`
→ `b14380d6` for Orbit, and `37255a6a` → `2071cf01` for Venus. The other
producers' graphs are unchanged, and `archive-notice-check` builds
(`/nix/store/gcizpv3rvjr2dnxnrlvlhi1d7iqw4qa1-eon-archive-notices-check`).
This records no new license decision.

### Prebuilt Nix `libghostty-vt` via `pkg-config` (eon-yyu1a)

For `eon-yyu1a` over `de38ec6a`, `orbit/Cargo.toml` enables the upstream
`pkg-config` feature on the unchanged pinned `libghostty-vt` git dependency
(`4466c0f45f51f964f86d1974a50502dbec7cb0de`), linking the prebuilt static
`libghostty-vt` Nix derivation built from the unchanged Ghostty pin
(`573c4a21e02311ae87844af26b6a7a179f82858e`) and `ghosttyDeps`. `Cargo.lock`
adds only one host build-dependency edge (`libghostty-vt-sys 0.2.1` ->
already-locked `pkg-config 0.3.33`); no crate version, revision, checksum, or
target runtime dependency changes. `archive-notices propose-audit-renewal`
against realized notice input
`/nix/store/bxzjpqqbk3lnzibpihdns3kdv74b9gy9-eon-archive-notice-input.json`
exited 0 with identical exception identities across every producer (Eon 9 host /
2 unselected, Orbit 6 / 1, Venus 15 / 4, `venus-rune-preview` 20 / 10), renewing
the four workspace `graph_sha256` context digests: `44b55f64` -> `ef9b83aa` for
Eon, `f43b9f4d` -> `3f3bb103` for Orbit, `ae7742b1` -> `fcb74c55` for Venus, and
`edf3e655` -> `01741f2b` for `venus-rune-preview`. The other producers' graphs
are unchanged. This records no new license decision.

### `eon-orbit -> eon-process` and `eon-process -> libc` edges (eon-8k2gm)

For `eon-8k2gm` over `b732d670`, `orbit/Cargo.toml` adds workspace-internal leaf
dependency `eon-process = { path = "../eon/crates/eon-process" }` and
`eon/crates/eon-process/Cargo.toml` adds already-locked `libc = "=0.2.189"`
(`venus/Cargo.toml` also moves `eon-process` from Linux-only to
`[dependencies]`) so Orbit, Runtime, and Venus share one peer-credential and
process-identity implementation. The workspace `Cargo.lock` gains only those two
dependency edges (`eon-orbit -> eon-process` and `eon-process -> libc`), and
`lab/Cargo.lock` gains only `eon-process -> libc`; zero new packages, versions,
checksums, sources, or target runtime/native selections enter the graph.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/2x64566wx6ga6njvz69jcladxfpwl63g-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 10), renewing only the four workspace
`graph_sha256` context digests: `c71947a9` → `44b55f64` for Eon, `0d62e6b7` →
`f43b9f4d` for Orbit, `0c40e10b` → `ae7742b1` for Venus, and `5eee7fa1` →
`edf3e655` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### Rune rebase onto upstream `59471bc8e` and winit `f49b5985` pin bump (eon-yp6vg.73)

For `eon-yp6vg.73` Step 2 over `2602942a`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock`, `flake.nix`, and `nix/notices/inputs.nix` move the pinned
`Yazelix/eon-rune` revision from `887d7322` (`eon-pin-octk1-f2`) to
`8d3eac9a` (`eon-pin-yp6vg-73`, tree `0540ae02`, the fork stack rebased onto
upstream `59471bc8e`, `outputHashes."rune-0.0.1" = sha256-7U234gYAehQ3etXNM7Nieq/3zPbKySD0y/Y1EyVvMeo=`)
and the root winit patch from `c7b36f8a` to `f49b5985`
(`eon-rune-winit-59471bc8`, four Wayland backports,
`outputHashes."dpi-0.1.1" = sha256-0HpWGoMnBxIqYXfeMF3QT+d1W0Tc9mxBIfm39t5vp6I=`).
The lock gains new package identities that only other targets select:
Android (`accesskit_android`, `cesu8`, `glow`, `khronos-egl`, `jni 0.21.1`),
Windows (`gl_generator`, `glutin_wgl_sys`, `khronos_api`, `xml-rs`,
`windows-registry`, and the `windows-sys 0.45.0` and `windows-targets 0.42.2`
chains), and Emscripten (`wgpu-core-deps-emscripten`). Among existing
packages it adds one Linux edge, from `rune` to the already-locked
`wayland-protocols-plasma`. No existing package changes version or checksum.
It drops `spellbook`: `887d7322`'s `rune` forced `rune-spell/hunspell` for
`wasm32`, and at `8d3eac9a` `spellbook` is reached only through Rune's
`hunspell` feature, which Venus leaves off. The root `LICENSE` is unchanged:
`git diff --quiet 887d7322 8d3eac9a -- LICENSE` exits 0, and the SHA-256 of
`8d3eac9a:LICENSE` is the `inputs.nix` hash
`sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=`, so the reused store
path is the new pin's file.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/ipj3kb2xb9haz04xmj0187p4jwjz3lpw-eon-archive-notice-input.json`
exited 0 with the `venus-rune-preview` identity edit already in place (see
that section; before that edit the renewal refused that producer, because its
unselected identities changed). Its proposal parses JSON-equal to the updated
`audit-exceptions.json`, with
identical exception identities elsewhere (Eon 9 host / 2 unselected, Orbit 6 / 1,
Venus 15 / 4) and `venus-rune-preview` 20 host / 10 unselected. It renews the
four workspace `graph_sha256` context digests: `13a466a3` → `c71947a9` for
Eon, `fe937fa4` → `0d62e6b7` for Orbit, `180d3c22` → `0c40e10b` for Venus, and
`225e1ffa` → `5eee7fa1` for `venus-rune-preview`. The other producers' graphs
are unchanged. This records no new license decision.

### Rune exec'd-launch window order and launch connection pin bump (eon-octk1)

For `eon-octk1` over `545e6689`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock` (13 `Yazelix/eon-rune` `source =` lines only), `flake.nix`, and
`nix/notices/inputs.nix` advance the pinned `Yazelix/eon-rune` revision linearly
from `a865358c` (`eon-pin-yp6vg-68-v2`) through `3f795ac2` to `887d7322`
(`eon-pin-octk1-f2`, tree `2572f2bf`,
`outputHashes."rune-0.0.1" = sha256-4+KcYQ4dodaXqaJqiNzt4r/yawWGiaiP+Mpo5sJlJ8U=`).
Zero external packages, versions, checksums, dependency lists, features, or
target runtime/native selections change; neither Rune commit touches
`LICENSE`, so the root `LICENSE` hash is unchanged
(`sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=`).
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/9z4pgqml12knv6l8q5im4k5dkfhcx40f-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities, renewing only the four workspace
`graph_sha256` context digests: `72fc9989` → `62639ccc` for Eon, `acb6c8da` →
`67d17ace` for Orbit, `7ab64b55` → `548c5300` for Venus, and `56632092` →
`2aaa6655` for `venus-rune-preview`. The other producers' graphs in
`audit-exceptions.json` are unchanged. This records no new license decision.

### Orbit and Venus package names (eon-e3zjn)

Against `595c4eaf`, the rename changes the two local lock stanzas and their
order, and the renamed roots, package selectors, and names in the selected and
audited sets. Applying that rename and sorting the sets reproduces the four
observed graphs byte for byte. The other producer graphs match byte for byte.
The replay matches `595c4eaf` on external dependency and feature selections,
the toolchain, and exception membership and classes.
Eon retains 9 host and 2 unselected exceptions, Orbit 6 and 1, Venus 15 and 4,
and the Rune preview 20 and 9.

Four `inspect-audit` replays reproduce the graphs and observations from the
actual binaries. `propose-audit-renewal` with the renamed root identities
matches the committed exception data, renewing eight fingerprint fields. The
realized input `/nix/store/l5pi6argxnbqzywlkllv9qlb47c6c80y-eon-archive-notice-input.json`
comes from `b6eb8e2a` (tree `757b68b662bcde390f62700c4ed21e4c3a8e78a0`)
before renewal. All four use the `x86_64-unknown-linux-gnu` release target,
vendor directory `/nix/store/8x7ag1jv9i8g0ps1mx7hh3znmd9ky327-cargo-vendor-dir`,
and the flags in the producer sections.

### `fs2` replaced by std file locks (eon-57t2p.11)

For `eon-57t2p.11` over `788a4421`, `eon-agent` (`rota-cli`) and `eon-boat` drop
their `fs2 = "=0.4.3"` dependency for the standard library's `File::lock`,
`try_lock`, `try_lock_shared` and `unlock`, which take the same `flock` locks
on Linux and Darwin. `Cargo.lock` loses exactly four packages: `fs2 0.4.3` and
its Windows-only `winapi 0.3.9`, `winapi-i686-pc-windows-gnu 0.4.0` and
`winapi-x86_64-pc-windows-gnu 0.4.0`. No package is added and no other
version, checksum, dependency list or feature changes.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/s2b6z7l5gng79yi5bkkiyd6jw3is1z4r-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `3701b310` → `72fc9989` for Eon, `03ed1b0f` →
`acb6c8da` for Orbit, `39777783` → `7ab64b55` for Venus, and `6512b42d` →
`56632092` for `venus-rune-preview`. The other producers' graphs are
unchanged. Earlier omission falsifiers below used Eon's runtime `fs2 0.4.3`;
a later one on Eon needs another audited runtime package. This records no new
license decision.

### Rune bounded clipboard read deadline pin bump (eon-yp6vg.68)

For `eon-yp6vg.68` Step 2 over `38bd0515`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock` (13 `Yazelix/eon-rune` `source =` lines only), `flake.nix`, and
`nix/notices/inputs.nix` advance the pinned `Yazelix/eon-rune` revision linearly
from `ffe13280` (`eon-pin-yp6vg-78-v2`) to `a865358c` (`eon-pin-yp6vg-68-v2`,
tree `9f2a0ab2`, `outputHashes."rune-0.0.1" = sha256-6Vx7hGY/3MpGj8U4JGXVw1jOKhM6dMqSyni+Gq3Dlpc=`).
Zero external packages, versions, checksums, dependency lists, features, or
target runtime/native selections change; the root `LICENSE` hash matches
`ffe13280` byte for byte (`sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=`).
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/xgqp8f5hf79y5bll2jhnhmsna131pzwb-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `77886461` → `3701b310` for Eon, `8367446c` →
`03ed1b0f` for Orbit, `dfed5a55` → `39777783` for Venus, and `4d78c990` →
`6512b42d` for `venus-rune-preview`. The other producers' graphs in
`audit-exceptions.json` are unchanged. This records no new license decision.

### Shared `eon-process` workspace leaf crate (eon-57t2p.4)

For `eon-57t2p.4` over `779047b0`, workspace-internal leaf crate
`eon/crates/eon-process` (`Apache-2.0`, depending only on existing
`rustix 1.1.4` and dev-dep `eon-test-support`) joins the root workspace;
`Cargo.lock` gains only the local `eon-process 0.1.0` stanza and local
dependency edges from `eon`, `eon-bench`, `eon-boat`, `eon-runtime`, and
`yazelix-venus` (zero external packages, versions, checksums, or features
change). `nix/notices/about.toml` adds `[eon-process.clarify]` pointing at
`../../../LICENSE` (`Apache-2.0`, SHA-256 `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`),
matching `[eon-boat.clarify]` and `[eon-manifest.clarify]`.
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/sma4v87l58hrarc9dm3zh7is499r5q2j-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `d1d2a630` → `77886461` for Eon, `d62e42de` →
`8367446c` for Orbit, `f6d1ad54` → `dfed5a55` for Venus, and `82d98483` →
`4d78c990` for `venus-rune-preview`. The other producers' graphs in
`audit-exceptions.json` are unchanged. This records no new license decision.

### Rune attention-only `request_attention` pin bump (eon-yp6vg.78)

For `eon-yp6vg.78` Step 2 R2 over `b258fce6`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock` (13 `Yazelix/eon-rune` `source =` lines only), `flake.nix`, and
`nix/notices/inputs.nix` advance the pinned `Yazelix/eon-rune` revision linearly
from `3bff6449` (`eon-pin-yp6vg-83`) to `ffe13280` (`eon-pin-yp6vg-78-v2`, tree
`e4c74681`, `narHash = sha256-zuQ90tCZUr25xl2yuQaHYz9XbwYPxX0H0YaoBhJpeoo=`).
Zero external packages, versions, checksums, dependency lists, features, or
target runtime/native selections change; the root `LICENSE` hash matches
`3bff6449` byte for byte (`sha256-sf5pr+L2/giE78iTbatpu986MZs4KKll7hME+9amACE=`).
`archive-notices propose-audit-renewal` against realized notice input
`/nix/store/qgb81d7z5gsap8j0fsz6ffw2qvdcqnrz-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `eada24eb` → `d1d2a630` for Eon, `cba3ef6f` →
`d62e42de` for Orbit, `05218c7c` → `f6d1ad54` for Venus, and `a2a6f28d` →
`82d98483` for `venus-rune-preview`. The other producers' graphs in
`audit-exceptions.json` are unchanged. This records no new license decision.

### Fleet tooling leaves the root workspace for `lab/` (eon-t5jhe)

For `eon-t5jhe` over `eef5c244`, the local tools `agent-bench`, `agent-jail`,
`mac-proof` and `review-tier` move from the root workspace to the separate
`lab/` workspace with its own `lab/Cargo.lock`. The workspace `Cargo.lock`
loses exactly those four local stanzas and `libc` from the dependency list of
`objc2-core-graphics 0.3.2`, whose `libc` feature only `mac-proof` enabled; no
registry package, version, checksum or source changes, and that macOS-only
crate selects nothing in these Linux contexts. A TOML comparison of the two
locks finds no other difference. `archive-notices propose-audit-renewal`
against realized notice input
`/nix/store/xwgh8gn6vz04wmfd7hm1ksdxw8n6s93n-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `b61c5a2f` → `eada24eb` for Eon, `11626180` →
`cba3ef6f` for Orbit, `bd8e0860` → `05218c7c` for Venus, and `0824b9e0` →
`a2a6f28d` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### Rune during-present Wayland GPU recovery pin bump (eon-yp6vg.83)

For `eon-yp6vg.83` Step 2 R2 over `93c136bb`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock` (13 `Yazelix/eon-rune` `source =` lines only), `flake.nix`, and
`nix/notices/inputs.nix` advance the pinned `Yazelix/eon-rune` revision linearly
from `0ec56152` (`eon-pin-yp6vg-81`) to `3bff6449` (`eon-pin-yp6vg-83`, tree
`47582a50`, `narHash = sha256-1M9frMbeowfyVedlU6Tz7ZLIEWgxK+iNEvjthDTGonE=`).
Zero external packages, versions, checksums, dependency lists, features, or
target runtime/native selections change; the root `LICENSE` hash matches
`0ec56152` byte for byte. `archive-notices propose-audit-renewal` against
realized notice input
`/nix/store/fi1ygh1j1klj7rdd4pcr24xmpymb0a04-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `cdd775e7` → `b61c5a2f` for Eon, `1f62be7b` →
`11626180` for Orbit, `042ec4e6` → `bd8e0860` for Venus, and `8c5f23d5` →
`0824b9e0` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### `eon-boat` `eon-test-support` workspace dev-dep edge (eon-7zy2m)

For `eon-7zy2m` R5 over `583a6a99`, `eon/crates/eon-boat/Cargo.toml` adds
workspace-internal `eon-test-support = { path = "../eon-test-support" }` under
`[dev-dependencies]` so `eon-boat`'s timeout tests use the shared `FakeClock`
helper. The workspace `Cargo.lock` gains only one line (`"eon-test-support",` in
`eon-boat`'s dependency list) and zero new packages, versions, checksums,
sources, or target runtime/native selections. `archive-notices
propose-audit-renewal` against realized notice input
`/nix/store/gwf3f1q3xxk198dr5g0bwdcnc8fv1ky6-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `5efa7a62` → `cdd775e7` for Eon, `d0a93457` →
`1f62be7b` for Orbit, `7fd8690c` → `042ec4e6` for Venus, and `f2021fb6` →
`8c5f23d5` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### Rune native accessibility proxy hooks pin bump (eon-yp6vg.81)

For `eon-yp6vg.81` over `e95ce9b6`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock` (13 `Yazelix/eon-rune` `source =` lines only), `flake.nix`, and
`nix/notices/inputs.nix` advance the pinned `Yazelix/eon-rune` revision along
the verified linear ancestry chain `a5530777` (`eon-pin-yp6vg-79`) →
`a521039c` (`eon-pin-yp6vg-74`, per-device GPU loss-signal hook) → `0ec56152`
(`eon-pin-yp6vg-81`, tree `c3805504`, `narHash =
sha256-xrZav/bucfhn4OuZoWnVCypPTHy5+xas/mt9ashO/jA=`), confirmed with
`git merge-base --is-ancestor` returning 0 for both edges. Zero external
packages, versions, checksums, dependency lists, features, or target
runtime/native selections change; the root `LICENSE` hash matches `a5530777`
byte for byte. `archive-notices propose-audit-renewal` against realized notice
input `/nix/store/zxs71hgpjh1120dkgh5flhj6rkhma0iv-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `c158523e` → `5efa7a62` for Eon, `53337a3d` →
`d0a93457` for Orbit, `53746208` → `7fd8690c` for Venus, and `8d0e074f` →
`f2021fb6` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### AppKit event-path driver macOS `objc2-core-graphics` dev-dep edge (eon-33cww.4.2)

For `eon-33cww.4.2` R6 over `84432772`, `venus/Cargo.toml` adds
`objc2-core-graphics = "=0.3.2"` (with `CGEvent` and `CGEventTypes`) and
`objc2-app-kit`'s `"objc2-core-graphics"` feature strictly under
`[target.'cfg(target_os = "macos")'.dev-dependencies]` so the macOS AppKit
event-path test driver constructs right-mouse `NSEvent`s via
`NSEvent::mouseEventWithType` -> `.CGEvent()` -> `NSEvent::eventWithCGEvent`.
The workspace `Cargo.lock` gains only one line (`"objc2-core-graphics",` in
`yazelix-venus`'s dependency list) and zero new packages, versions, checksums,
sources, or target runtime/native selections on Linux. `archive-notices
propose-audit-renewal` against realized notice input
`/nix/store/pazdhqwviqyrfbhcahyfd5nzs84zdnhd-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `ee53a0d3` → `c158523e` for Eon, `c7f4daaf` →
`53337a3d` for Orbit, `308b2bee` → `53746208` for Venus, and `32e43804` →
`8d0e074f` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### Rune AccessKit viewport and state pin bump (eon-yp6vg.79)

For `eon-yp6vg.79` over `e3ff86a4`, `Cargo.toml`, `venus/Cargo.toml`,
`Cargo.lock` (13 `Yazelix/eon-rune` `source =` lines only), `flake.nix`, and
`nix/notices/inputs.nix` move the pinned `Yazelix/eon-rune` revision from
`7d7bd5e4` (`eon-pin-yp6vg-67`) to direct child `a5530777` (`eon-pin-yp6vg-79`,
tree `ede79e1c`, `narHash = sha256-4i3QtcPXN6Gnp0J+mKfIsXwkkoJbrz0NCRssjzFnX5Y=`).
Zero external packages, versions, checksums, dependency lists, features, or
`LICENSE` bytes change. `archive-notices propose-audit-renewal` against
realized notice input
`/nix/store/2lkdr78bna5xks164n4d5i0nx53rvifp-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `6ca8a906` → `ee53a0d3` for Eon, `720c38b9` →
`c7f4daaf` for Orbit, `6b215181` → `308b2bee` for Venus, and `388aab89` →
`32e43804` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### Runtime PTY test-support dev-dep edge (eon-fwmt2)

For `eon-fwmt2` over `ab2cbb48`, `runtime/crates/eon-runtime/Cargo.toml` adds a
single `[dev-dependencies]` edge to the existing workspace-local,
zero-dependency `eon-test-support` crate (`eon-o0a5j`). The workspace
`Cargo.lock` gains only one line (`"eon-test-support"`) under `eon-runtime`'s
dependency list and zero external packages, versions, checksums, sources, or
target runtime/native selections. `archive-notices propose-audit-renewal`
against realized notice input
`/nix/store/s208zygmspm2bzyj2i2jrg43w93jbrac-eon-archive-notice-input.json`
exited 0 and parses JSON-equal to the updated `audit-exceptions.json` with
identical exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9), renewing only the four workspace
`graph_sha256` context digests: `fc7f61b1` → `6ca8a906` for Eon, `e5ee11d4` →
`720c38b9` for Orbit, `8aec42a0` → `6b215181` for Venus, and `5a91a5d9` →
`388aab89` for `venus-rune-preview`. The other nine producers' graphs are
unchanged. This records no new license decision.

### Workspace-control test-support dev-dep edge (eon-j47ar)

For `eon-j47ar` over `a69f6434`, `eon/crates/eon/Cargo.toml` adds a single
`[dev-dependencies]` edge to the existing workspace-local, zero-dependency
`eon-test-support` crate (`eon-o0a5j`). The workspace `Cargo.lock` gains only
one line (`"eon-test-support"`) under `eon`'s dependency list and zero external
packages, versions, checksums, sources, or target runtime/native selections.
The four workspace producers sharing `Cargo.lock` renew their `graph_sha256`
context digests with identical runtime/native feature selections, ELF audit
sets, and exception identities (Eon 9 host / 2 unselected, Orbit 6 / 1, Venus
15 / 4, and `venus-rune-preview` 20 / 9): `be810d22` → `fc7f61b1` for Eon,
`f81749ba` → `e5ee11d4` for Orbit, `5bc3a21c` → `8aec42a0` for Venus, and
`19197720` → `5a91a5d9` for `venus-rune-preview`. The other nine producers'
graphs are unchanged.

### Shared fake-clock and readiness test helper member (eon-o0a5j)

For `eon-o0a5j` over `018c3e0d`, root `Cargo.toml` adds a `dev-dependency`-only
workspace member `eon-test-support` (`eon/crates/eon-test-support`, pure Rust
`std`, zero third-party dependencies, zero normal or build edges from any
shipped binary). The workspace `Cargo.lock` gains only one local 3-line
`[[package]]` stanza (`name = "eon-test-support"`, `version = "0.1.0"`) and
zero external packages, versions, checksums, sources, or target runtime/native
selections. The four workspace producers that share `Cargo.lock` change
context: `eon`, `orbit`, `venus`, and `venus-rune-preview`. Deleting only those
three normalized lines (`[[package]]`, `name = "eon-test-support"`,
`version = "<local>"`) from each candidate canonical `graph.json` lock
reproduces the accepted base graphs byte for byte: `be810d22` → `3bb67edb` for
Eon, `f81749ba` → `e3718a2d` for Orbit, `5bc3a21c` → `b6b92d4e` for Venus, and
`19197720` → `27786595` for `venus-rune-preview`. The other nine producers'
graphs are unchanged. Each graph differs from its base solely in that local
member stanza, so all producer runtime/native feature selections, ELF audit
sets, exception identities, and host/unselected classes carry over unchanged:
Eon 9 host / 2 unselected, Orbit 6 / 1, Venus 15 / 4, and `venus-rune-preview`
20 / 9. All four `inspect-audit` replays against the actual binaries reproduce
their saved `graph.json` and `observation.json` byte for byte. The strict
`propose-audit-renewal` proposal changes only these eight `graph_sha256`
fields, and parsed, equals the checked-in `nix/notices/audit-exceptions.json`.
Zoxide's `prove-audit-omission` accepts the retained root under the root-only
baseline and rejects omitted `anyhow 1.0.98` with both the base and renewed
exception data.

- Vendor at `/nix/store/nz1g7z84bjp4jq0kjc6dl5ln12iw9ina-cargo-vendor-dir`.
- Proposal input at `/nix/store/ksq4lx8c1ylw4nacyrpgq4x83i1y2njb-eon-archive-notice-input.json` (candidate over `018c3e0d`, before this renewal).

### AppKit event-path driver dev-dep edge (eon-33cww.4.2)

For `eon-33cww.4.2` over `a4b87f81`, `venus/Cargo.toml` adds a `harness = false`
test target (`appkit_event_driver`) with macOS-only dev-dependencies (`dispatch2`,
`objc2-app-kit`, `objc2-foundation`) and Unix dev-dependency features on `rustix`.
The workspace `Cargo.lock` gains only one edge (`"dispatch2",` in `yazelix-venus`'s
dependency list) and zero new packages, versions, checksums, sources, or target
runtime/native selections on Linux (`dispatch2`, `objc2-app-kit`, and
`objc2-foundation` are `cfg(target_os = "macos")` dev-dependencies only). The
four workspace producers that share `Cargo.lock` change context: `eon`, `orbit`,
`venus`, and `venus-rune-preview`. Deleting only that one ` "dispatch2",` line
from `yazelix-venus`'s stanza in each candidate canonical `graph.json` lock
reproduces the accepted base graphs byte for byte: `3bb67edb` → `562fcad4` for
Eon, `e3718a2d` → `ce72bd78` for Orbit, `b6b92d4e` → `7f495d9f` for Venus, and
`27786595` → `69114db0` for `venus-rune-preview`. The other nine producers'
graphs are unchanged. Each graph differs from its base solely in that lock line,
so all producer runtime/native feature selections, ELF audit sets, exception
identities, and host/unselected classes carry over unchanged: Eon 9 host / 2
unselected, Orbit 6 / 1, Venus 15 / 4, and `venus-rune-preview` 20 / 9. All four
`inspect-audit` replays against the actual binaries reproduce their saved
`graph.json` and `observation.json` byte for byte. The strict
`propose-audit-renewal` proposal changes only these eight `graph_sha256` fields,
and parsed, equals the checked-in `nix/notices/audit-exceptions.json`. Zoxide's
`prove-audit-omission` accepts the retained root under the root-only baseline
and rejects omitted `anyhow 1.0.98` with both the base and renewed exception data.

- Vendor at `/nix/store/59hg4x8rpgmv7jkirh7hz3bi76rckg7x-cargo-vendor-dir`.
- Proposal input at `/nix/store/bskj3mxr7xjr19zagzpsm2rjr4f4b2rp-eon-archive-notice-input.json` (candidate `00726b3f` over `a4b87f81`, before this renewal).

### Rune crate split cutover (eon-yp6vg.67)

The cutover over `ffaad90d` moves the optional preview to `7d7bd5e4`.
Eon, Orbit and shipping Venus change only through the normalized workspace
lock. Restoring the `lock` field from the landed `17ad5297` audit input
reproduces all three accepted shipping graphs byte for byte. That input
records the same base digests as `ffaad90d`. The preview also changes its
selected runtime and native graphs and binary audit records. The other
producer digests with exceptions hold.

| Producer | Previous digest prefix | Renewed digest prefix | Host / unselected |
| --- | --- | --- | --- |
| eon | `065c7b2c` | `562fcad4` | 9 / 2 |
| orbit | `8d9eb57d` | `ce72bd78` | 6 / 1 |
| venus | `669fbd77` | `7f495d9f` | 15 / 4 |
| venus-rune-preview | `34e1087b` | `69114db0` | 20 / 9 |

The one new preview exception is `spellbook 0.4.2`. Rune disables
`rune-spell` defaults. The locked Rust graph enables Hunspell only for
Rune's wasm32 target. The x86_64 Linux preview's offline runtime and
normal/build trees exclude `spellbook`, and its producer build phase
contains no `spellbook` compilation. The ELF audit over-reports that
identity. The exact exception covers only the preview's observed graph.

The replayed `inspect-audit` outputs match the realized graphs and
observations for all four binaries. Every host exception is absent from the
runtime tree. Every unselected identity is also absent from the normal/build
tree and build-phase compile lines. The strict renewal first refused the
changed exception set. After checking `spellbook`, its proposal changed
eight hashes and matched the checked-in exception data. The Zoxide
omission witness still rejects removal of `anyhow 1.0.98`.

`taffy 0.15.0` and `blake3 1.8.7` retain their locked versions and
checksums in the preview graph. Their original license supplement and
native CC0 notice entry apply to the same source identities.
`psm 0.1.31` compiles `src/arch/x86_64.s` into the preview through `stacker`.
The native catalogue binds the exact locked crate to its original MIT notice.
`stacker 0.1.25` declares `cc` for its Windows-only C shim. The Linux archive
keeps its Rust crate notice and excludes the unbuilt shim from native notices.

- Vendor at `/nix/store/9mpkchb2cvjkcaw6b76wvm9r7lb2amp7-cargo-vendor-dir`.
- Base input at `/nix/store/r56law9kzk8djzdljy9ibi0n16z1yjx6-eon-archive-notice-input.json` (recorded for `17ad5297`, with the digests accepted at `ffaad90d`).
- Proposal input at `/nix/store/i3zfcirgy1s1g7a7rvpa8x1ps022ai1m-eon-archive-notice-input.json` (before renewal).

### Eon toml edge (eon-rxdur)

For `eon-rxdur` over `04553be2`, the `eon` crate gains a direct dependency on
`toml 1.1.4+spec-1.1.0`, with the same pin and features `eon-runtime` already
uses. The workspace `Cargo.lock` gains that one edge in `eon`'s dependency
list and no package, version, checksum, source or feature selection. The four
producers that share the lock change context: `eon`, `orbit`, `venus` and
`venus-rune-preview`. Deleting the one ` "toml 1.1.4+spec-1.1.0",` line from
`eon`'s entry in each candidate canonical `graph.json` lock reproduces the
accepted base graphs byte for byte: `065c7b2c` → `2de28260` for Eon,
`8d9eb57d` → `1bfadfd3` for Orbit, `669fbd77` → `e9e02cae` for Venus and
`34e1087b` → `656cec82` for `venus-rune-preview`. The other nine producers'
graphs are unchanged. Each graph differs from its base only in that lock
line, so the producer feature selections, audit exception identities and
their classes are the base's: Eon 9 host-only and 2 unselected, Orbit 6 and 1,
Venus 15 and 4, and `venus-rune-preview` 20 and 8. The `inspect-audit` replay
against the actual Eon binary reproduces its saved `graph.json` and
`observation.json`. The strict `propose-audit-renewal` proposal changes these
eight `graph_sha256` fields, and parsed, it equals the checked-in file.

- Vendor at `/nix/store/nhfdp69qi6njhmpf2sflnaz57qdkv307-cargo-vendor-dir`.
- Proposal input at `/nix/store/r56law9kzk8djzdljy9ibi0n16z1yjx6-eon-archive-notice-input.json` (candidate over `04553be2`, before this renewal).

### Rune winit APIs pin (eon-yp6vg.57)

For `eon-yp6vg.57` over `a03d7f88`, the `dpi` and `winit` source records move
from `c1dacc9d` to `c7b36f8a`, which descends from it. The four workspace
producers that share the lock change context: `eon`, `orbit`, `venus` and
`venus-rune-preview`. Reversing the winit revision in their canonical graphs,
both the full revision and the 8-character form in Venus's native
linked-dependency records, reproduces the accepted base graphs byte for byte:
`2de28260` → `58b9cfc7` for Eon, `1bfadfd3` → `f905a6a6` for Orbit,
`e9e02cae` → `a9e46774` for Venus and `656cec82` → `a1b8522a` for
`venus-rune-preview`. The other nine producers' graphs are unchanged. Because
each graph differs from its base only in that revision, the producer feature
selections, audit exception identities and their classes are the base's: Eon
9 host-only and 2 unselected, Orbit 6 and 1, Venus 15 and 4, and
`venus-rune-preview` 20 and 8, as `eon-33cww.4.1` confirmed from the exact
trees and build logs. The `inspect-audit` replays against the actual binaries
reproduce each saved `graph.json` and `observation.json`. The strict
`propose-audit-renewal` proposal changes these eight `graph_sha256` fields, and
parsed, it equals the checked-in file. Zoxide's `prove-audit-omission` accepts
the retained root under the root-only baseline and rejects omitted
`anyhow 1.0.98` with the renewed data.

- Vendor at `/nix/store/gg7g6lssgvf05ni5y97x04cxpy1sxdri-cargo-vendor-dir`.
- Base input at `/nix/store/67wqwg2ff14ql01vcnmabrx0kb39lfdb-eon-archive-notice-input.json` (edge `a03d7f88`).
- Proposal input at `/nix/store/pffj2gpmwnd23kljjgwk8i499z16hmn9-eon-archive-notice-input.json` (candidate over `a03d7f88`, before this renewal).

### Benchmark input-method fixtures (eon-33cww.4.1)

For `eon-33cww.4.1` over `70561545`, the Eon, Orbit, Venus and
`venus-rune-preview` contexts change only through the normalized lock. It gains
the registry crate `wayland-protocols-misc 0.3.12` and its edge from the
benchmark-only `eon-bench` stanza, which no shipped producer selects. Each
producer's context, runtime crates, native packages and binary audit sets are
byte-identical to the base, and the other nine producers' graphs are unchanged.
Putting the base lock back into each candidate `graph.json` reproduces the
accepted `graph_sha256` byte for byte: `58b9cfc7` → `408ad9b3` for Eon,
`f905a6a6` → `20812e3b` for Orbit, `a9e46774` → `1825ea83` for Venus and
`a1b8522a` → `1f43ef16` for `venus-rune-preview`.

Each changed producer section records the exact vendor's runtime and
normal/build Cargo trees and its build log. Every host identity is in the
normal/build tree only, and every unselected identity is in neither tree and is
not compiled in the producer's own build phase (Eon 9/2, Orbit 6/1, Venus 15/4,
`venus-rune-preview` 20/8). Build logs are read with ANSI colour codes removed:
cargo colours its `Compiling` lines, and a plain-text search finds none. The
`inspect-audit` replays against the actual binaries reproduce each saved
`graph.json` and `observation.json`. The strict `propose-audit-renewal`
proposal changes these eight `graph_sha256` fields, and parsed, it equals the
checked-in file. Zoxide's `prove-audit-omission` accepts the retained root
under the root-only baseline and rejects omitted `anyhow 1.0.98` with the
renewed data.

- Vendor at `/nix/store/6fax4hwf5r2hyg10119zirylzxcpb5hh-cargo-vendor-dir`.
- Base input at `/nix/store/knxh7iiaj8xk584ikblns1vayv6div1s-eon-archive-notice-input.json` (edge `70561545`).
- Proposal input at `/nix/store/9rb740r88q26r5s0hh8haw059h6qcl8s-eon-archive-notice-input.json` (candidate tree `1e621696`, before this renewal).

### libghostty-rs vt-1.0.2 pin (eon-zw2qz)

For `eon-zw2qz` over `2acd356a`, the Eon, Orbit and Venus contexts change
through the `libghostty-vt` and `libghostty-vt-sys` git source records, which
move from `9b598d65` to `4466c0f4`; Orbit also carries them in its native
package records and binary audit. No registry crate, version, checksum,
dependency list or feature selection changes, and the other eight producers'
graphs are unchanged. Replacing the new revision with the old one, in both
its full and its short `#` form, in each candidate canonical `graph.json`
reproduces the accepted `graph_sha256` byte for byte: `408ad9b3` →
`3fbd74f7` for Eon, `20812e3b` → `3865499b` for Orbit and `1825ea83` →
`d2b3ae73` for Venus. Every host-only and unselected classification therefore
carries over unchanged (Eon 9/2, Orbit 6/1, Venus 15/4).

Independent `inspect-audit` replays against the actual Eon, Orbit and Venus
binaries reproduce their saved `graph.json` and `observation.json` byte for
byte. Zoxide's `prove-audit-omission` accepts the retained root under the
root-only baseline and rejects omitted `anyhow 1.0.98` with the renewed
exception data. The strict `propose-audit-renewal` proposal changes only these
six `graph_sha256` fields, and parsed, it equals the checked-in file.

- Eon: `408ad9b3ee0ae820177c757f96efd2980863c3acbe071c95537173db6cb8eb3b`.
- Orbit: `20812e3b23a089b08bc13daa4b22095520c0fbd749ddbfe35be92cd0c87fce90`.
- Venus: `1825ea83e4542c471e211d9d7d503165d5dc5421a8d61e5f27c8210ca4fcf59e`.
- Proposal input at `/nix/store/8milc0j12y5amnncb8zdgm58id0dgf83-eon-archive-notice-input.json` (candidate `c869e43c`, before this renewal).

### Rust 1.100.0 upgrade (eon-tfrjz)

For `eon-tfrjz` over `3028262e` (Rust `1.96.1` → `1.100.0`), all eleven
exception producers (`eon`, `orbit`, `venus`, `installer`, `anima`, `nushell`,
`starship`, `zoxide`, `atuin`, `helix`, and `yazi`) change only through
`context.toolchain.rust` in `nix/notices/inputs.nix`, which moved from
`/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` to
`/nix/store/10l4vk1qkvhqzp6xwh6gjbh1b1320w7n-rust-default-1.100.0`. No
`Cargo.lock` stanza, registry/git package, version, checksum, runtime package,
native package/feature, or `cargo-auditable` dependency set changes. `eon`,
`orbit`, and `venus` were rebuilt with Rust 1.100.0 (with `candidate-rune`
disabled and zero unselected exception compile lines in their build logs); the
eight non-workspace producers keep byte-identical binaries. Replacing
`context.toolchain.rust` in each producer's canonical `graph.json` with the
1.96.1 toolchain store path reproduces every accepted `3028262e` `graph_sha256`
byte for byte: `3fbd74f7` → `719abf85` for Eon, `3865499b` → `5d34d02c` for
Orbit, `d2b3ae73` → `aea9642c` for Venus, `064b1b27` → `361bb0c5` for
Installer, `e4d8399c` → `9981c2ea` for Anima, `ec9549bf` → `8133b268` for
Nushell, `de4e1b4f` → `51b7eca0` for Starship, `6bd0bb81` → `6759fae7` for
Zoxide, `9e08c1fc` → `0a9bbc55` for Atuin, `6d9874a0` → `2232f301` for Helix,
and `eda2a809` → `cb7a1427` for Yazi. For all twelve Cargo reports (including
`launcher`), `runtime-crates.txt`, `native-packages.txt`, `Cargo.lock`, and the
1.96.1-restored `graph.json` match the `3028262e` base (`eon-yp6vg.65`)
observations byte for byte. Every host-only and unselected classification
therefore carries over unchanged (Eon 9/2, Orbit 6/1, Venus 15/4).

Independent `inspect-audit` replays against the actual binaries reproduce every
saved `graph.json` byte for byte (all twelve Cargo reports, including
`launcher`). `prove-audit-omission` on Zoxide's observation accepts the
retained root under the root-only baseline and rejects omitted `anyhow 1.0.98`
with both the landed `3028262e` and renewed exception data. The strict
`propose-audit-renewal` proposal changes only the twenty-four `graph_sha256`
fingerprints across the eleven producers, and parsed, it equals the checked-in
file. The new contexts:

- Eon: `3fbd74f79d03931a7624eb62383b3a2ac7ecc206d29adf4e5bfba9a4056f7dc9`.
- Orbit: `3865499b6087726fd01c4c1d4d397ec85ae751d03a1428d34786eb388fd8884b`.
- Venus: `d2b3ae735959fe5f29c94b9a8d5712cdf1b83d6b1c29589686d4672bb349c3d1`.
- Installer: `064b1b27e0f2fde37411911c6c63d940f77b2a21d145a99fb13601aa8de29c95`.
- Anima: `e4d8399c97de0767c6a479479e1511f5bc4fc0568312f166c588bb830ce36387`.
- Nushell: `ec9549bf5630de2d91f591752fe60d96b8c90cd09dc25d6d6fda6c0f4e489ff3`.
- Starship: `de4e1b4fd3b4ae7c57208138f769bc1a553f8df1f96ec0fd689b2d713506de93`.
- Zoxide: `6bd0bb81256705d6fcbee6af33d7daea9edf44de625c9aae3b94820ebb856ce3`.
- Atuin: `9e08c1fc8120a85b37396429ff3122b36177d52af9bfe3c8c090c3c04027406d`.
- Helix: `6d9874a0e927acd202e5a7aade68d70b5cd952f7ad4e3b94683782b275f3c474`.
- Yazi: `eda2a8090d45061da82295aacd41b0a72b344f70bf42bb19bb38de92c05ae4b4`.
- Vendor at `/nix/store/dm83ykc5wadridaajbfq5nfkqx6ak914-cargo-vendor-dir`.
- Base input (`eon-yp6vg.65`) at `/nix/store/bh87dwl4zkm34kkrnfbj56j5xr0cvgxl-eon-archive-notice-input.json`.
- Proposal input at `/nix/store/nh4mxdga98ja0b2bxfkldyj21pbkwiri-eon-archive-notice-input.json` (before renewal).

### Wayland precision scroll pin (eon-yp6vg.65)

From Eon `03e7f81a`, the `dpi` and `winit` source records move
from `7c209ec5` to `c1dacc9d`. Reversing the winit revision in the
canonical graphs reproduces the landed Eon, Orbit, and Venus graphs
byte for byte. This includes the normalized lock and the winit
source identities in Venus's linked dependency and binary audit.
The producer feature selections and audit exception identities match
the landed base.

The exact Cargo trees and producer logs confirm the same classifications.
Eon has 9 host-only and 2 unselected exceptions, Orbit has 6 and 1,
and Venus has 15 and 4. The `inspect-audit` replays reproduce the
graphs and binary observations on both sides. The strict
`propose-audit-renewal` output changes six fingerprints. Zoxide's
dependency-omission probe still rejects removal of `anyhow 1.0.98`.

- Vendor at `/nix/store/ckj07fdk9h5s2wc2sm1d34n7np4rgl7l-cargo-vendor-dir`.
- Landed input at `/nix/store/4kwkgmnic25iqv0kj544jj952i4adxs9-eon-archive-notice-input.json`.
- Proposal input at `/nix/store/bh87dwl4zkm34kkrnfbj56j5xr0cvgxl-eon-archive-notice-input.json` (before renewal).

### Rune typed skip pin (eon-yp6vg.64)

Compared with Eon `5269709b`, the Eon, Orbit and Venus contexts change
through the normalized lock. The six package source records for Rune move
from `77cc200d` to `c22cc2d`. Reversing that replacement reproduces the
three preceding canonical graphs byte for byte.

The exact vendor trees and producer logs confirm the same exception
classifications: Eon 9 host and 2 unselected, Orbit 6 and 1, and Venus
15 and 4. Those producers build with `candidate-rune` disabled. The
`inspect-audit` replays reproduce the graphs and binary observations.
The strict `propose-audit-renewal` result changes six fingerprints.
Zoxide's dependency-omission probe rejects removal of `anyhow 1.0.98`
with the preceding and the renewed exception data.

- Vendor at `/nix/store/qar39p9zbzipvqzg7y0g9ccw7y1jl7a9-cargo-vendor-dir`.
- Proposal input at `/nix/store/yfz4d9nyjdma6jdb2ap5lgvyi5cp81bz-eon-archive-notice-input.json` (before renewal).

### Rune X11 gate (eon-5a9kx)

Compared with `bdcc26d6`, the Eon, Orbit and Venus audit contexts change
through the normalized workspace lock. Six Rune Git package stanzas move
from `52f6f6c9` to `77cc200d`. The lock drops `as-raw-xcb-connection 1.0.1`
and `x11-dl 2.21.0`, and removes dependency edges from `arboard`, `rune`,
`winit` and `x11rb`. Every existing registry version and checksum carried
forward matches the base.

The three `inspect-audit` replays reproduced the canonical graphs and actual
binary observations. Restoring the base normalized lock in each candidate
graph reproduces the base bytes. All producers keep the same runtime and
native Cargo trees and audit exception sets. The exact vendors and build
logs confirm the same host and unselected classifications on both sides
(Eon 9/2, Orbit 6/1, Venus 15/4). The archive producers then left
`candidate-rune` disabled.

The strict `propose-audit-renewal` output changes six graph fingerprints.
Every exception identity, reason and evidence anchor matches the base.
Zoxide's `prove-audit-omission` accepts the retained root with the root-only
baseline and rejects omission of the actual audited runtime dependency
`anyhow 1.0.98`.

- Eon: `cc33db7bce3523dac61613a891715935b958e6869f6f76452d7415fb1566a525`.
- Orbit: `2052ecbfedc0033a0d8442b8334fde5de29bd1bfbb20a7b67757322b6ae217ad`.
- Venus: `59d6fb26d4ede50795fd68c6757170fe457be4f1daa1cfe118338a16b9c87023`.
- Vendor at `/nix/store/cmwhc8m51rvfdnnlrpqkz5n5z35lnzbz-cargo-vendor-dir`.
- Proposal input at `/nix/store/2yxznhjnfwjcr25xag909msy9p21y7an-eon-archive-notice-input.json` (before renewal).

### Attention-wait pin (eon-yp6vg.7.9)

Historical (`eon-yp6vg.7.9`):

For eon-yp6vg.7.9 over `ffc97873`, the Eon, Orbit and Venus contexts change
through the normalized workspace lock. The `eon-rune` revision moves from
`caeb0472` to `52f6f6c9` in the source fields for `parley_engine`, `rune`,
`rune-motion`, `rune-staging`, `rune-taffy` and `tiny-skia-path`. Reversing
that substitution in each candidate graph reproduces the accepted graph
byte for byte. The archive producers then used default features and left
`candidate-rune` disabled.

Three `inspect-audit` replays against the actual binaries reproduce the saved
graphs and observations. The candidate and base runtime and native feature
trees match byte for byte, and their audited package records and missing sets
match. The exact-vendor Cargo tree replays confirm that the host exceptions
appear only in the normal/build tree. The unselected exceptions are absent
from both trees and from the base and candidate producer build-phase compile
lines. The counts remain Eon 9 host / 2 unselected, Orbit 6 / 1 and Venus 15 / 4.

The strict `propose-audit-renewal` result changes six `graph_sha256` fields and
preserves every exception identity, reason and evidence anchor. Zoxide's
`prove-audit-omission` accepts the retained root in the root-only baseline and
rejects the omission of audited runtime dependency `anyhow 1.0.98` with both
the preceding and renewed exception data.

- Vendor at `/nix/store/jha1vj3q936amz2xz7svdhbm3grplg9h-cargo-vendor-dir`.
- Proposal input at `/nix/store/0n6nqy1j5j9qla957bznpak4v553gv1x-eon-archive-notice-input.json` (candidate tree `472b7388`, before this renewal).

Historical (`eon-eon-agent-lr8sx.40.5`):

For eon-eon-agent-lr8sx.40.5 over `027f86d8`, the Eon, Orbit and Venus
contexts change through one local package. The bead moves Boat out of
`rota-cli` into the new unpublished local crate `eon-boat`, whose lock stanza
lists dependencies that were already pinned: `fs2`, `libc`, `rota-cli`,
`rustix 1.1.4`, `serde`, `serde_json`, `sha2`, `tempfile` and
`toml 0.8.23`. `eon` depends on it on Linux, so in the Eon context
`eon-boat` also joins the runtime set, the native package list and the
producer's audit records as one local package. Orbit and Venus gain only the
lock stanza; their binaries are byte for byte the accepted ones. No registry
crate, version, checksum or feature changes. Removing `eon-boat` from each new
graph (its lock stanza and `eon`'s dependency line, and in Eon its runtime,
native and audit entries) and re-serializing reproduces the accepted hash byte
for byte: `91ec5905` → `4c690223` for Eon, `368da961` → `613ab539` for Orbit,
and `1e960751` → `2c6597da` for Venus. Registry identities, native features,
host-only audited packages and build contexts are therefore identical to the
accepted graphs, and the host-only and unselected classifications carry over.

Three `inspect-audit` replays against the actual binaries reproduce the saved
graphs. The strict proposal changes only the six fingerprints, and parsed, it
equals the checked-in file. The new contexts:

- Eon: `91ec5905fa2ac006539872d8a56afa5e2c6935d2665389b64cae3166197876e7`.
- Orbit: `368da961dae3792455876c44df2000c58baffb6f51d5b6babb8d674085a2ffe6`.
- Venus: `1e96075187bb8d307bae06d72614839399272f31a471c480f6514412a26bc249`.
- Vendor: `/nix/store/75aa166h0c5wsnxs0ivkdkpzrpk724ar-cargo-vendor-dir`.
- Proposal input: `/nix/store/9w0mk4rm254xb002p0baxnm33rc9kxgp-eon-archive-notice-input.json`.

Historical (`eon-yp6vg.7.6`):

For eon-yp6vg.7.6 over `f592d1ba`, the Eon, Orbit and Venus contexts change
through the lock alone. The bead adds Venus's optional `rune` dependency
behind the non-default `candidate-rune` feature, which no producer then enabled.
The normalized lock gains 83 stanzas (390 → 473). 14 existing stanzas gain
dependency-list entries and change nothing else: arboard, codespan-reporting,
cosmic-text, fontconfig-parser, gpu-allocator, objc2-core-foundation,
objc2-io-surface, objc2-metal, sha2, wgpu, wgpu-hal, winit, x11rb and
yazelix-venus. Every added entry names a locked package. No stanza is removed,
and no version or checksum changes.

Each producer's canonical `graph.json` differs from the accepted one only in
`lock`. Putting the parent's normalized lock back into the candidate graph and
re-serializing it reproduces the accepted hash byte for byte: `4c690223` →
`423b5016` for Eon, `613ab539` → `212a651f` for Orbit, and `2c6597da` →
`3f5a96c0` for Venus. Runtime identities, native features, audited packages
and build contexts are therefore identical to the accepted graphs, and the
host-only and unselected classifications carry over (Eon 9/2, Orbit 6/1,
Venus 15/4). The Orbit and Venus binaries are byte-identical to the parent's.

Three `inspect-audit` replays against the actual binaries reproduce the saved
graphs. The strict proposal changes only the six fingerprints, and parsed, it
equals the checked-in file. The new contexts:

- Eon: `4c6902230e5d19585cd20dd31d70d9c10e600fbb86d04dab358257a8da8608c2`.
- Orbit: `613ab53969dbd29e983713f8db80a4825bbbe2e5c98cafafa4e9ae7fec8a0e5a`.
- Venus: `2c6597da6a1f6a6efb0a5e3df75ea7d0a40b7d4d9d730e4d8e36d346fee1cea7`.
- Vendor: `/nix/store/5yq1h5qm76ya33z4b077l5vbgil2c96s-cargo-vendor-dir`.
- Proposal input: `/nix/store/gby2jn9qamfpq3f917qpy0z6zs2lwk9z-eon-archive-notice-input.json`.

Historical (`eon-2r02l.2`):

For eon-2r02l.2 over `2f6857b2`, the Eon, Orbit and Venus contexts change
through the lock alone. The bead adds the local repository tool `agent-jail`,
whose lock stanza lists five dependencies that were already pinned: `rustix 1.1.4`,
`serde`, `serde_json`, `sha2` and `toml 1.1.4+spec-1.1.0`. No producer uses
`agent-jail`, and no registry crate, version, checksum or feature changes; the
installer and launcher producers have their own locks and keep their graphs, as
do the other Rust producers. Removing that one stanza from each new graph's
`lock` and re-serializing reproduces the accepted hash byte for byte:
`423b5016` → `c8d2d618` for Eon, `212a651f` → `3241bb55` for Orbit, and
`3f5a96c0` → `fe464495` for Venus. Runtime identities, native features,
audited packages and build contexts are therefore identical to the accepted
graphs, and the host-only and unselected classifications carry over (Eon 9/2,
Orbit 6/1, Venus 15/4).

Three `inspect-audit` replays against the actual binaries reproduce the saved
graphs. The strict proposal changes only the six fingerprints, and parsed, it
equals the checked-in file. The new contexts:

- Eon: `423b5016bbcb628ec72491c3481d3e04d8eb293ad205eb0371edd72981221bd8`.
- Orbit: `212a651f920d55b4176c199f9dcf4c134d08a7b32b349d070bc92298d08c9884`.
- Venus: `3f5a96c03d5800a4cde1af9e40fe26ecbd3914ef9ec1e5f069041ee1d9c43b0a`.
- Vendor: `/nix/store/wkh4giji17bk477ia51axj9w0p395gg5-cargo-vendor-dir`.
- Proposal input: `/nix/store/2sapppwd801ij95n0qwybry3qdl0l0xa-eon-archive-notice-input.json`.

Historical (`eon-2r02l.1`):

For eon-2r02l.1 over `d8386d4f`, the Eon, Orbit and Venus contexts change
through the lock alone. The bead adds the local repository tool `agent-bench`,
whose lock stanza lists five dependencies that were already pinned: `rustix 1.1.4`,
`serde`, `serde_json`, `sha2` and `tempfile`. No producer uses `agent-bench`, and
no registry crate, version, checksum or feature changes; the installer and
launcher producers have their own locks and keep their graphs, as do the
other Rust producers. Removing that one stanza from each new graph's `lock`
and re-serializing reproduces the accepted hash byte for byte:
`c8d2d618` → `8edb0d3b` for Eon, `3241bb55` → `dd3ec666` for Orbit, and
`fe464495` → `9ae02fe9` for Venus. Runtime identities, native features,
audited packages and build contexts are therefore identical to the accepted
graphs, and the host-only and unselected classifications carry over (Eon 9/2,
Orbit 6/1, Venus 15/4).

Three `inspect-audit` replays against the actual binaries reproduce the saved
graphs. The strict proposal changes only the six fingerprints, and parsed, it
equals the checked-in file. The new contexts:

- Eon: `c8d2d61894eeab90ed50b748eb194ec89b8742665557580fb5002f9485a5be7a`.
- Orbit: `3241bb55785821a278d320643d9b6b00e0484d1e7378c635d8c75d7fe8d26def`.
- Venus: `fe464495133ef4c7bf903417c4efd8a5d0e30f8a32a8829811e59ec21ee1107e`.
- Vendor: `/nix/store/xm177f9k6wx7w14cvk3vp853z99pam8d-cargo-vendor-dir`.
- Proposal input: `/nix/store/78izn7vglpz5ydh72pcyjdb9nxgijz2l-eon-archive-notice-input.json`.

Historical (`eon-yp6vg.7.13`):

For eon-yp6vg.7.13 over `72982b81`, the shared workspace lock selects
smallvec 1.16.2 and objc2 0.6.5. In both Linux variants, Eon and Orbit differ
only in the normalized lock. Venus also selects the new smallvec version in
the runtime, native and audited graphs. All other Rust producer graphs
match the parent. The parent includes the eon-kx9uh renewal for the
earlier review-tier lock edit.

The six exact-vendor tree and actual-ELF replays match the saved producer
observations. The pinned build logs and the selected trees preserve every
existing exception's classification (Eon 9 host / 2 unselected, Orbit 6 / 1,
Venus 15 / 4). The strict proposal renews six fingerprints and preserves
every exception identity, reason and evidence anchor.

These pre-renewal observations use vendor `/nix/store/ny3wxal34pixr94p3y2bmk5iwy72rbyb-cargo-vendor-dir` and the following
notice inputs. The bead records the final package and archive gates.

- Full: `/nix/store/ppfl0c6wqls4faji73si42ch143mqhbd-eon-archive-notice-input.json`.
- Without Accelerando: `/nix/store/ny53i9nlhkz8s02q2yhjrq2vyxjqp61j-eon-archive-notice-input.json`.

Historical (`eon-kx9uh`):

For eon-kx9uh, the Eon, Orbit and Venus contexts changed through the lock
alone. eon-3n73k.1 (`89dc5264`) gave the local `review-tier` package two
dependencies that were already pinned, `serde_json` and `sha2`. The
canonical graph embeds the whole normalized workspace lock. So that edit
changes the context of every producer built from the workspace lock (Eon,
Orbit and Venus), even though none of them uses `review-tier`. The installer
and launcher producers have their own locks and are unchanged. Reports from
`4ee5ce34` match the accepted Orbit and Venus contexts, and reports from
`89dc5264` do not. Their parsed graphs differ only in `lock`. Eon was not
built at either revision; the reconstruction below alone covers it. Removing just those two dependency lines from each new graph
reproduces the accepted hash byte for byte:
`843c43c7` → `deffe99d` for Eon, `8af38403` → `f31033ee` for Orbit, and
`21358fd8` → `e80f9935` for Venus. Runtime identities, native features,
audited packages and build contexts are therefore identical to the accepted
graphs. Selection is unchanged, so the host-only and unselected
classifications carry over (Eon 9/2, Orbit 6/1, Venus 15/4).

Both variants resolve to equal contexts per producer. Six `inspect-audit`
replays reproduce the saved graphs. The strict proposal changes only the six
fingerprints, and parsed, it equals the checked-in file. The new contexts:

- Eon: `843c43c7a3b7e8a9923ec880b341586b00d15b8dcfc609d60fe3757183e088af`.
- Orbit: `8af38403080d1b929c3f8ce6f53b8ff1036935011ee13317e56ff992c3a5c443`.
- Venus: `21358fd89d42ea77db8fc7629f268adb47f2bdea330f17f24b0704cf0f6f07f1`.
- Vendor: `/nix/store/bp6nxdfdcsbdi696v9fcw3md20h8afq7-cargo-vendor-dir`.
- Proposal inputs, from edge `22967582` before this renewal:
  full `/nix/store/zh857967bg51w2r7082fkk08gjf75xsy-eon-archive-notice-input.json`,
  without Accelerando `/nix/store/f3lkhvs2agiss991ddbsn571cxf3wkjg-eon-archive-notice-input.json`.

Historical (`eon-yp6vg.7.12`):

For eon-yp6vg.7.12, both release variants carry forward rota-cli's
`time` edge and update wgpu-core and wgpu-hal from 30.0.0 to 30.0.1.
Compared with edge `ca0f5780`, the Eon and Orbit contexts change only
in the shared lock. The Linux Venus runtime, native feature and audited
normal/build graphs differ only by those version substitutions. No
exception names either changed crate. Selection is unchanged for every
exception, so the host-only and unselected classifications carry over
(Eon 9/2, Orbit 6/1 and Venus 15/4). Six `inspect-audit` replays reproduced
the saved graphs. The strict proposal changes six fingerprints and
preserves every exception identity, reason and anchor.

The three renewals below share the vendor directory
`/nix/store/m1dbijzwgxcgl927npimixbcfra0wzgk-cargo-vendor-dir`.
They use these notice inputs.

- Full: `/nix/store/awrqbx2q7a0qhbh7dizqgbkw1vih111k-eon-archive-notice-input.json`.
- Without Accelerando: `/nix/store/9xj2wyh1gk098j66fyfnaz0ryv1xvlfk-eon-archive-notice-input.json`.

The lead records the final notice and source checks in the bead at landing.

Historical (`eon-eon-agent-lr8sx.40.3`):

For `eon-eon-agent-lr8sx.40.3`, the normalized workspace lock adds the
existing `time` package to `rota-cli`. Before and after that change, the
locked x86_64-linux Cargo trees for Eon, Orbit and Venus select the same
runtime and normal/build package and feature sets. The candidate fingerprints
substitute that one lock edge into the accepted canonical graphs under
`eon`, `orbit` and `venus` below. Every exception identity, reason and anchor
is retained. The owning bead records the projection and the lead's
independent inspection of both release candidates at landing.

Historical (`eon-c828u.7`):

For `eon-c828u.7` dependency prep, observed on staged tree
`ed395078dd7e2cd8bee29aa91a5e0e276380fff0` over `636d8ea8`, the only
Cargo.lock changes add already pinned rustix 1.1.4 to Eon and eon-bench.
Eon production selects event/fs/process/std/termios, development adds net/pty;
eon-bench selects event/fs/net/param/process/pty/std/system/termios/thread/time.
No registry/git package, version or checksum changes. All six local-producer
canonical graphs differ from the preceding accepted observations only in
`lock`: runtime identities, selected native features, audited packages and
build contexts remain identical. The graph includes the workspace lock even
when the changed package is not part of that producer.

Both realized full and fallback notice inputs were inspected
independently. Six `inspect-audit` runs reproduce the saved canonical graphs
byte for byte. Each exact-vendor offline runtime and normal/build feature tree
matches the saved tree after translating only its source prefix to
`/build/source`. Every host-only exception remains selected in normal/build
and absent from runtime; every unselected exception is absent from both trees
and has no compile line in the actual producer build log. The same Eon 9/2,
Orbit 6/1 and Venus 15/4 host/unselected identities remain. Log absence alone
is insufficient when dependencies are cached; selected-tree membership also
confirms the classifications.

All 12 Rust producers have equal full/fallback context hashes and
missing sets. The strict `propose-audit-renewal` command changes only six
Eon/Orbit/Venus fingerprints; every exception identity, reason and evidence
anchor is unchanged. The parsed checked-in JSON equals that proposal. No
target-runtime omission or new license decision is waived. Final gates on
the committed candidate are recorded in the owning bead; the observations
below bind dependency evidence, not acceptance of a report's own verdict.

Historical (`eon-c828u.13`):

For `eon-c828u.13`, compared with accepted edge `8a19251d`, the only lock
change is rota-cli's dependency on the already pinned rustix 1.1.4. Eon's
canonical graph changes only in `lock` and `native`: rustix gains `param`,
`rand` and `use-libc-auxv`. Orbit and Venus change only in `lock`; Venus keeps
the accepted `eon-tulof.4` native `param` feature. Runtime identities, audited
package sets and build contexts are unchanged for all three. No registry/git
package or version changes, license decision or target-runtime waiver occurs.

Both realized notice inputs were inspected independently. `inspect-audit` on
all six local-producer observations reproduces each saved graph byte for byte.
Their exact-vendor offline runtime and normal/build feature trees match the
saved trees after translating only the source prefix to `/build/source`.
Every host exception remains selected in normal/build and absent from runtime.
Every unselected exception remains absent from both trees and has no compile
line in the actual producer log. Cached Cargo artifacts make log absence alone
insufficient; the exact selected trees establish non-selection.

All 12 Rust producers have equal full/fallback context hashes and
missing sets. The strict Rust `propose-audit-renewal` command accepts both
inputs and changes only the six Eon/Orbit/Venus fingerprint fields. Every
exception identity, reason and evidence anchor stays unchanged. The parsed
checked-in JSON exactly equals that proposal. The owning proof records the
final `archive-source-check` and fallback release results and final
graphs. No release signing or full-route Accelerando grant decision occurs.

Historical (2026-11-17, `eon-eon-agent-lr8sx.40.1`):

The three `eon-eon-agent-lr8sx.40.1` contexts differ from the accepted
2026-11-16 contexts only
by two local-package changes in normalized Cargo.lock, compared field by field
with the accepted observations named below. Commit
`c3d73feea3d0efa9d39a570756e2322d1541361f` adds the local `review-tier`
stanza; `review-tier` is repository tooling in no producer's runtime, native
or audited set. `eon-eon-agent-lr8sx.40.1` renames the local package
`eon-agent` to `rota-cli` with the same directory, version, licence
(MIT OR Apache-2.0, unchanged LICENSE-MIT and LICENSE-APACHE) and dependency
list. Orbit and Venus differ only in that lock text. Eon's runtime, native and
audited sets differ only by that package name: the same local crate appears as
`rota-cli` where it appeared as `eon-agent`. Context fields (target, roots,
features, flags, toolchain) are unchanged. No registry/git crate is added,
removed or version-changed, and no feature changes.

Both variants were built from that tree. All 12 Rust producers have equal
full/fallback contexts; only Eon, Orbit and Venus rejected their old keys.
`inspect-audit` on each actual binary reproduces every saved graph. The strict
proposal changes only the six fingerprint fields and exactly equals the edited
JSON after canonical comparison; no exception identity changes. Because the
native normal/build feature data is identical apart from the name, each host
and unselected classification carries over unchanged. The omission falsifier
on Eon's `fs2 0.4.3` and Venus's `libc 0.2.189`, independently in both
variants, retains each root and rejects the missing audited runtime dependency
under the renewed keys.

Historical (2026-11-16):

The current three contexts differ from the accepted 2026-11-13 contexts only
in normalized Cargo.lock. Commit `4200c940c29fade5d2be955b285045c1022006f5`
adds `wayland-client` and `wayland-protocols-wlr` edges to benchmark-only
`eon-bench`; it changes no shipped runtime/native package, feature or audit
identity. The compiler and nixpkgs identities are unchanged. The raw runtime
trees also show local Eon 0.1.25 -> 0.1.27; both manifests declare Apache-2.0
and their LICENSE bytes match, so copyleft/source obligations are unchanged.
No registry/git runtime crate is added, removed or version-changed.
All eight local runtime crates also retain their declared licence/licence-file
fields and existing Cargo-about clarifications between accepted landing
`2a63b11c` and base `661fe604`; all six LICENSE files are byte-identical.
`eon-agent` remains MIT OR Apache-2.0; the other local runtime crates retain
Apache-2.0 through their declarations or existing clarifications.

Independent inspection of both variants reproduces every saved actual-binary
graph. Exact-vendor offline runtime and normal/build feature trees reproduce
the producer trees after translating only the local `/build/source` prefix.
All 12 Rust producers have equal full/fallback contexts and missing sets;
the three renewed hashes are recorded in their sections below. The existing
strict proposal changes only these six fingerprint fields and exactly equals
the edited JSON after canonical comparison; no exception identity changes.

The producer logs retain the exact flags below and no unselected exception's
compile line. These builds reuse `/nix/store/7hfm2gci8h6nik3l9jd3y6xn65h36qyg-eon-workspace-deps-0`;
log absence alone cannot prove non-selection of cached code. The exact
normal/build feature trees establish that those packages are unselected.
The existing omission falsifier on Eon's `fs2 0.4.3` and Venus's
`libc 0.2.189`, independently in both variants, retains each root and rejects
the missing audited runtime dependency under the renewed context.

The report paths below identify the observations used to justify renewal;
their `report.json` may still record the preceding stale-key rejection.
Their audit graphs and actual binaries were inspected directly. The owning
bead records passing reports generated with the accepted keys on the final
tree; evidence does not depend on a report file claiming its own acceptance.

## eon

Host identities `equivalent 1.0.2`, `hashbrown 0.17.1` and `indexmap 2.14.0`
joined for `eon-m9s59.2`; see that section for their only path, through
`proc-macro-crate 3.5.0`.

Renewed for `eon-e3zjn` to context
`13a466a38425ce1eef569dfa1e3382f1fe9bc4ec1cc2520eda6085cc45ace63f`
from `62639ccc…`.

- Source at `/nix/store/jlnkdz2rr9fw4ydfffq2mfkxl3y9j0ch-source`.
- Observation at `/nix/store/xpsm0v3m63nfpsvs1m5dbkq57gh5z09n-eon-cargo-notices-0.1.29/audit/observation.json`.
- Binary at `/nix/store/f5lkqvz5ylpf1h54fdqiw74k01h0b1cf-eon-rust-0.1.29/bin/eon`
  with SHA-256 `006e42db47785f9b39a1507e4c50b226e88276f5ed97a25fc0a9e086ddf53f07`.
- Package selection `--package eon`.

Historical (`eon-33cww.4.2`):

Renewed on 2026-11-27 for `eon-33cww.4.2` to context
`3bb67edb2bb2c2f43b6fce2bb96648baca93bface82d7ea94fe4a4b036c1c00b`.
Deleting `yazelix-venus`'s macOS dev-dep `dispatch2` lock edge reproduces
`562fcad4…` byte for byte. The 9 host and 2 unselected identities keep their
classes.

- Source at `/nix/store/8l49c5khgymx2v0mcfvsf0xzjfqrgam2-source` (candidate `00726b3f` over `a4b87f81`, before this renewal's own edits).
- Vendor at `/nix/store/59hg4x8rpgmv7jkirh7hz3bi76rckg7x-cargo-vendor-dir`.
- Observation at `/nix/store/sm95lls1bsi5b9z0xm5idq5k98a6ddwd-eon-cargo-notices-0.1.29/audit/observation.json`.
- Binary at `/nix/store/4qgci75g5zng1rlzr7c3ndgzlxz1yk36-eon-rust-0.1.29/bin/eon`
  with SHA-256 `f8b1fcc8c40eefaaa382ac880896e58da889e43187c21aa247ec57125f01ac78`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-yp6vg.67`, `9dfb254d`):

Renewed on 2026-11-26 for `eon-yp6vg.67` to context
`562fcad4a51e35ed069fd6b9549144cfab7a4b3cbb37833e2b4df12130c661f1`.
Restoring the base `lock` field reproduces `065c7b2c…`. The 9 host and
2 unselected identities keep their classes.

- Source at `/nix/store/7n2ng3b37z8zrmqqaf58nidymirvxba3-source`.
- Vendor at `/nix/store/9mpkchb2cvjkcaw6b76wvm9r7lb2amp7-cargo-vendor-dir`.
- Base input at `/nix/store/r56law9kzk8djzdljy9ibi0n16z1yjx6-eon-archive-notice-input.json`.
- Observation at `/nix/store/zmip613qznfi6w9g7l181li32rkapi35-eon-cargo-notices-0.1.29/audit/observation.json`.
- Binary at `/nix/store/j4qs0q7z1pri6ks5nx63px08ywny49xp-eon-rust-0.1.29/bin/eon`
  with SHA-256 `b2ba7050b57d2f27c732b3f2c6f5b8eba71bc52c9ef00dba22c2266abbef334b`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-rxdur`, `17ad5297`):

Renewed on 2026-11-26 for `eon-rxdur` to context
`065c7b2cfab5b925d96e3a42e21c905484c8bf85420d26dc7976d37b933fec0d`.
Deleting the `eon` lock entry's `toml` edge reproduces `2de28260…`.

- Source at `/nix/store/x7jfff03341dlj3sggaiw4b3bh5xcbrh-source` (candidate over edge `04553be2`, before this renewal's own edits).
- Vendor at `/nix/store/nhfdp69qi6njhmpf2sflnaz57qdkv307-cargo-vendor-dir`.
- Observation at `/nix/store/8lmzvb7wz3n3r5dk4idahcj5vhdbwsfz-eon-cargo-notices-0.1.29`.
- Binary at `/nix/store/wif3bzciah9p4mikrcri0px9k6i6m3b6-eon-rust-0.1.29/bin/eon`
  with SHA-256 `4c49e82a6941f05ec8c5095c6fcadab07d359ff2be210c6253fa06f9679ab0d7`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-yp6vg.57`):

Renewed on 2026-11-26 for `eon-yp6vg.57` to context
`2de282601af32298979ad5f99258f0449dee47bad73b9aaaeacd9563c2a8a87d`.
Reversing the winit revision reproduces `58b9cfc7…`.

- Source at `/nix/store/2nxgz7lk0zqdil29v3rbfcgrw5v11pnh-source` (candidate over edge `a03d7f88`, before this renewal's own edits).
- Vendor at `/nix/store/gg7g6lssgvf05ni5y97x04cxpy1sxdri-cargo-vendor-dir`.
- Observation at `/nix/store/8xs1866nks35780jknfi4w1hjnbz9mh7-eon-cargo-notices-0.1.29`.
- Binary at `/nix/store/bh5dd5nn467hsjg16ka2shxdzyyyxyk3-eon-rust-0.1.29/bin/eon`
  with SHA-256 `5709feafec5a775ebd89d3ea5fd552ab71d2261ae03339b0f90db7256701bd50`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-33cww.4.1`):

Renewed on 2026-11-25 for `eon-33cww.4.1` to context
`58b9cfc776d2a2d6e582c3c5d9a7e1d5ebda18426eae33c3d93ee2ac9249c170`.
Only `lock` changes. It gains the bench-only `wayland-protocols-misc 0.3.12`
and its `eon-bench` edge, and restoring the base normalized lock reproduces
`408ad9b3…` byte for byte. The exact vendor's runtime and normal/build trees
have 93 and 106 identities. The 9 host identities are in the normal/build tree
only. The 2 unselected identities are in neither tree, and the
producer's build log does not compile them.

- Source at `/nix/store/rrvf8x2fzpxj82rhnkazvw5cqmvfi3v6-source` (candidate tree `1e621696` over edge `70561545`, before this renewal's own edits).
- Vendor at `/nix/store/6fax4hwf5r2hyg10119zirylzxcpb5hh-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `eon/crates/eon/Cargo.toml`;
  root: `eon`; default features, no added features.
- Observation at `/nix/store/5avjz0xfkcnnsspvwm6aqpqm5r6qig53-eon-cargo-notices-0.1.29`.
- Binary at `/nix/store/nnmi9d09xi5p425bafycq6jlh0rm7j1k-eon-rust-0.1.29/bin/eon`
  with SHA-256 `fd52648c7cd6ccce7707f7ce1d2182bcd6ce40039c124cb8e0934bcc629dcea1`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-tfrjz`):

Renewed on 2026-11-23 for `eon-tfrjz` to context
`3fbd74f79d03931a7624eb62383b3a2ac7ecc206d29adf4e5bfba9a4056f7dc9`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`719abf85…` byte for byte.

- Source at `/nix/store/qw9wq0f9f4ilkfjfsp4xcvv144d61f9p-source` (candidate tree over edge `3028262e`, before this renewal's own edits).
- Observation at `/nix/store/qzb6md064kq4pyji5ddxppadvnmp04ww-eon-cargo-notices-0.1.28`.
- Binary at `/nix/store/ky11qw9313shcw6y6q3v0gd7w16rb04f-eon-rust-0.1.28/bin/eon`
  with SHA-256 `3f3ef683b853ea6b327d00df10872347073b355dcc9654b5a468c3c15f52667f`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-yp6vg.65`):

Renewed for `eon-yp6vg.65` to context
`719abf85530c7a58b71ffe3bc31e4e2ff9e38a672781d14f59925a1cbf9edc3f`.
Reversing the winit revision reproduces `fcc65995…`.

- Source at `/nix/store/rjgyhv701j20byai1yhq5040sj1vwm3p-source`.
- Observation at `/nix/store/y580vy3fjm015dkmiylmh8kgk15i21n7-eon-cargo-notices-0.1.28`.
- Binary at `/nix/store/71n7737p6dz4r638jqqa06n0dlnqi9jv-eon-rust-0.1.28/bin/eon`
  with SHA-256 `ccd6dbdbe99b21f0004c58cd8a87c6abb5668ae944a3c6c8cbf3a5970675626c`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-yp6vg.64`):

Renewed for `eon-yp6vg.64` to context
`fcc659959879bac1ea6617cd3b3e373882908d9219cf8609ce07611af1b65a08`.
Restoring the base normalized lock reproduces `cc33db7b…`.

- Source at `/nix/store/izivbjrb7da5mgywcrnjsmhnhvqsm55k-source`.
- Observation at `/nix/store/3gnai0kkyf8ff0ki289qmpbnndvh1c18-eon-cargo-notices-0.1.28`.
- Binary at `/nix/store/6m9g0lkvbf6zdpm61222vn7avf6p2s0p-eon-rust-0.1.28/bin/eon`
  with SHA-256 `46dd7c25bf5e53cc367d924548e6dbb8d2653bb4fdf4ebde6706d49bb9b1906d`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-5a9kx`):

Renewed for `eon-5a9kx` to context
`cc33db7bce3523dac61613a891715935b958e6869f6f76452d7415fb1566a525`.
Restoring the base normalized lock reproduces `e5bb007e…`.

- Source at `/nix/store/qxypiava4cfsyxanccys18ncy3vd76ww-source`.
- Observation at `/nix/store/52jigm5k44dyrmvq7zcsdjjw8q8zs2nv-eon-cargo-notices-0.1.28`.
- Binary at `/nix/store/rrjzp58hkchv9mlyvz2g6crrqpgfrly0-eon-rust-0.1.28/bin/eon`
  with SHA-256 `6f20bd9fbd4221d9518028092a475de798a7183cb6d4e1ee02508ea4d690e776`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-yp6vg.7.9`):

Renewed on 2026-11-22 for `eon-yp6vg.7.9` to context
`e5bb007e31c6737e0c60bd13b6273ed8bd053815091be70065dcd4f6413a8549`
in the single archive variant. Restoring the parent Rune revision in the
normalized lock reproduces `91ec5905…`.

- Source at `/nix/store/l33z3rvd7dcvif2qc99axlxajnzvjiw9-source`.
- Observation at `/nix/store/a8lm3c59bvzd1dyg7abwjaaisrvx1n10-eon-cargo-notices-0.1.28`.
- Binary at `/nix/store/7bvjg8nrgnzln835iaayg5zj5wfazh79-eon-rust-0.1.28/bin/eon`
  with SHA-256 `a35a25abe1681ecc38aa003fa4d13f5b86eb6822cfda62f99f37bace9898d317`.
- Observed build flags `-j 6 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-eon-agent-lr8sx.40.5`):

Renewed on 2026-11-20 for `eon-eon-agent-lr8sx.40.5` to context
`91ec5905fa2ac006539872d8a56afa5e2c6935d2665389b64cae3166197876e7`
in the single archive variant. The local crate `eon-boat` joins this context: its lock stanza, `eon`'s
dependency on it, and one local runtime, native and audit entry. Removing it reproduces
`4c690223…`.

- Source: `/nix/store/2h4hna9y3b5v6na3i6dw5qpdlnnm1jb2-source` (candidate tree over edge `027f86d8`, before this renewal's own edits).
- Observation: `/nix/store/kla6bcp40y7s5736air0hmr8p6pljgzi-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/82jawl6q96mrjcwgf7vwq46l2472navm-eon-rust-0.1.28/bin/eon`.
  SHA-256: `84e0a540f62e044d58075cbec2088b2a6722a7cd24383b3bfa5c10a582410b1e`.

Historical (`eon-yp6vg.7.6`):

Renewed on 2026-11-20 for `eon-yp6vg.7.6` to context
`4c6902230e5d19585cd20dd31d70d9c10e600fbb86d04dab358257a8da8608c2`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains Venus's optional `rune` graph (83 stanzas plus
dependency-list entries in 14). Restoring the parent lock reproduces
`423b5016…`.

- Source: `/nix/store/sf769wlshz54i0l6qmifxflplxyig2dy-source` (candidate tree over edge `f592d1ba`, before this renewal's own edits).
- Observation: `/nix/store/p2jr7wdpp1gcjwrlnf9d16fn4a5zilx4-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/qalff9h2wys2cxk195m8874i2n29g9ld-eon-rust-0.1.28/bin/eon`.
  SHA-256: `1b264cb891f9e8c61cf423b88fa35951f953efeb1b9b279dc5813dd5ead7cc25`.

Historical (`eon-2r02l.2`):

Renewed on 2026-11-20 for `eon-2r02l.2` to context
`423b5016bbcb628ec72491c3481d3e04d8eb293ad205eb0371edd72981221bd8`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `agent-jail` stanza. Removing it reproduces
`c8d2d618…`.

- Source: `/nix/store/c31ymp7kwxqsh1qx030dx4jr4yr1nszv-source` (staged tree over edge `2f6857b2`).
- Observation: `/nix/store/r2al77lcwb031zgwhkqs9ch1vn3kqlfa-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/d78h0dnlcam4j1z7jvvbas42xkrmlnxg-eon-rust-0.1.28/bin/eon`.
  SHA-256: `1275f242278b11e573c218a5f249cf370601481851c99c09b32c543a66e66d11`.

Historical (`eon-2r02l.1`):

Renewed on 2026-11-19 for `eon-2r02l.1` to context
`c8d2d61894eeab90ed50b748eb194ec89b8742665557580fb5002f9485a5be7a`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `agent-bench` stanza. Removing it reproduces
`8edb0d3b…`.

- Source: `/nix/store/i14lciqrdy4hll7r4fp7gsx20z1q19kv-source` (staged tree over edge `d8386d4f`).
- Observation: `/nix/store/l0ir2nzmbz0inhk5w4wxc48wnmy78m95-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/xdp6lz4q2nqjbnmkajh00fqba331c1il-eon-rust-0.1.28/bin/eon`.
  SHA-256: `f665507aa08f5ec9561f6cecb5a49ba4b85ce18f05d019b3f865cbaa333cb6ae`.

Historical (`eon-yp6vg.7.13`):

Renewed on 2026-11-19 for `eon-yp6vg.7.13` to context
`8edb0d3baf8191752824bd3ca58a29250017d18c8b94a146e0a6774f33c5f177`
in both variants. Only the normalized workspace lock changes in this context.

- Source: `/nix/store/7ij10akj8igf3738yj0hn0x3iyk40z0g-source`.
- Full observation: `/nix/store/b7as1kbf3n8x3qmk1d4l43v6prq1jlbg-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/gbdmpqcmsxhzz1ikw54q5r7qzddqfk2l-eon-rust-0.1.28/bin/eon`.
  SHA-256: `4972b5307f2a60a59a6f1537ae4e5f228cd17b1e2633051f364f0561e085f3f7`.
- Without Accelerando observation: `/nix/store/n7az9ygqyp6ldsap4lyj26jvcvns5g9h-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/bnvqnahz2bxqadj7l93yslqch2vx0pn7-eon-rust-0.1.28/bin/eon`.
  SHA-256: `f7dbbc424244bf007a514b207e3d18d6c56e5f0c1795c6f43d6189179a7cc699`.

Historical (`eon-kx9uh`):

Renewed on 2026-11-19 for `eon-kx9uh` to context
`843c43c7a3b7e8a9923ec880b341586b00d15b8dcfc609d60fe3757183e088af`
in both variants. Only the shared lock changes in this context: it gains
`review-tier`'s `serde_json` and `sha2` edges. Removing those two lines from
either observation's graph reproduces `deffe99d…`. Eon was not built at
`4ee5ce34` or `89dc5264`; that reconstruction alone covers it.

- Source: `/nix/store/zfz1zysaz9r1rz01awnkiasqhmnvi0yd-source` (edge `22967582`).
- Full observation: `/nix/store/q1xil6468cwaqqpvlzzyjk69hdhvpj96-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/35z1s0s6bl9mwb3dagmgc740ad2jflsz-eon-rust-0.1.28/bin/eon`.
  SHA-256: `c4941bb738de469caea8831aa04b2574f4b60a4b462587f25db3c88aef9206d4`.
- Fallback observation: `/nix/store/h2125vk48lmj99w45nqxa19szp5fssld-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/nbhmi57nf81x44wqc8sml8xd2sdn144g-eon-rust-0.1.28/bin/eon`.
  SHA-256: `6dd8b6ad6e7daf060cb1892ed7ca2b2fd881f91a5b5cedd07e2e46345dcb7bf2`.

Historical (`eon-yp6vg.7.12`):

Renewed on 2026-11-19 for `eon-yp6vg.7.12` to context
`deffe99de7f841cddb7b77a27d93a1265f09d005bfed5e3c56e07d136ffc8e8b`
in both variants. Only the shared lock changes in this context.

- Source: `/nix/store/9piq02nmsb8zv46z2g10v2ywx5qw9122-source`.
- Full observation: `/nix/store/bb0lxr7fi8qikm3ssn09hf7qr3lmzqkw-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/lki7n5917gwy60vxvnq3p8acjkx556fl-eon-rust-0.1.28/bin/eon`.
  SHA-256: `b27f3bb2b630ad867748f65dd5bf1b997ca243be3b11bcdab7180ba2f56938aa`.
- Fallback observation: `/nix/store/s9gcnixarvcxfzq3in4cikngip26ci9v-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/z3gzsxmqll5js55gc02rnifa813izjgs-eon-rust-0.1.28/bin/eon`.
  SHA-256: `464ee6fd35545647c40c9cb1bb0c4d25ee8f43bb257786846ef818e8e9481a9c`.

Historical (`eon-eon-agent-lr8sx.40.3`):

For `eon-eon-agent-lr8sx.40.3`, the projected context changes from
`dceca7e518774ddfcd72ebebc66f097e051ae7592277eb133623c2499971f1e0` to
`d7b0fde812702cc3b3acd7770a7c7af10266e18258e956e2c2088085d5407e62`.
The normalized lock adds rota-cli's `time` edge. Full and fallback
release artifact observations are due at landing.

Historical (`eon-c828u.7`):

Renewed on 2026-11-17 for `eon-c828u.7` dependency prep to context
`dceca7e518774ddfcd72ebebc66f097e051ae7592277eb133623c2499971f1e0`.
Full and fallback contexts are identical. Compared with the
preceding accepted context
`97795ee94ac8866b88673065a797788eecadeff175ff655fe922085712d227d2`,
only `lock` changes; the same 9 host-only and 2 unselected exceptions remain.

- Source: `/nix/store/8zg7fabiqq48pr6sryxixm7a6ylnj33n-source`.
- Vendor: `/nix/store/0p2h1fsr16lz6k70ha1q1c9grrman53d-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `eon/crates/eon/Cargo.toml`;
  root: `eon`; default features, no added root features.
- Full observation: `/nix/store/m1cvh8ciwl60vxgf0xwg6xg1adxchv9l-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/phfznwgh53iwiyp3m3f30xvvvf2hfkhp-eon-rust-0.1.28/bin/eon`.
  SHA-256: `49a1e482cd116e9b54bcd632d4ff2fabd42dc5fdc00cbc7c54b146b302683313`.
  Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.
- Fallback observation: `/nix/store/zb28sn3wribpsvav4sakl46sxrkmvvsb-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/fqdlw17psys9g7kr7yxz9x9dvi380z2j-eon-rust-0.1.28/bin/eon`.
  SHA-256: `08d23ff77cd408c818c4fb32dffd579dd1a28003425c7e492f0e4cde9154d122`.
  Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (`eon-c828u.13`):

Renewed on 2026-11-17 for `eon-c828u.13` over `8a19251d` to context
`97795ee94ac8866b88673065a797788eecadeff175ff655fe922085712d227d2`.
Full and fallback contexts are identical. Compared with accepted
context `3c8036faf5a889ebb14b58572717640ad2d4ac35bcd47f1794290917ba93d36a`, only `lock` and `native` change.
The same 9 host-only and 2 unselected exceptions remain.

- Source: `/nix/store/a07vbl3xg464p71a5y55yw5cnm9lnhgh-source`.
- Vendor: `/nix/store/8xhpmv7shr362b3k6h23z7vds17x8fld-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `eon/crates/eon/Cargo.toml`;
  root: `eon`; default features, no added root features.
- Full observation: `/nix/store/vgjdhphwqsz6xp19dp06f5bc1aafm30g-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/i77081b2ihyli3xw5fa9fpmfrr00laj8-eon-rust-0.1.28/bin/eon`.
  SHA-256: `31c5bfc51a2591be67c6565eca0a18b1c3836eff25fdb17ac27034e6cbc4eb52`.
  Actual flags: `-j 1 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.
- Fallback observation: `/nix/store/y80629wnm2s02zds6kga1kh83wkjsd34-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/xaqadrqz841vw11qdigdkiac3ckf7xjj-eon-rust-0.1.28/bin/eon`.
  SHA-256: `5c73ff79a755b7816533c6c6299ab02edebd6e513bc3944f76cd5549652b4716`.
  Actual flags: `-j 1 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (2026-11-17, `eon-eon-agent-lr8sx.40.1`):

Renewed on 2026-11-17 for `eon-eon-agent-lr8sx.40.1` to context
`3c8036faf5a889ebb14b58572717640ad2d4ac35bcd47f1794290917ba93d36a`.
The full and fallback values are identical. Compared with accepted
context `73ec261a2f561ac31bf0847bc31a743a1c88b4c725449eca555bbded7a86b454`,
only the `review-tier` lock stanza and the `eon-agent` -> `rota-cli` package
name differ. The same 9 host-only and 2 unselected exceptions remain; no
target-runtime dependency is waived.

- Source: `/nix/store/q7xf8r1ag5w8m4539w7jbsx3bp9m4r3b-source`.
- Vendor: `/nix/store/d5bys2iry7p84jnbaj30yhcl3xsj78y3-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `eon/crates/eon/Cargo.toml`;
  root: `eon`; default features, no added features.
- Full observation: `/nix/store/jlv208cw9v89wpwnxxwzyzxj6m2mp4mg-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/vmlrwbj18vbfzyxqmrk6yh8ihxqy2lss-eon-rust-0.1.28/bin/eon`.
  SHA-256: `1a3aa70d5fb0b42556fd317a19207051a6d804f604fc0774fe0eb20515cc869d`.
- Fallback observation: `/nix/store/djvw8z795za2bmrqf0jz770zlsf8pj99-eon-cargo-notices-0.1.28`.
  Binary: `/nix/store/p7ykvhjr06l4wpndnnahv0x6r0d124hp-eon-rust-0.1.28/bin/eon`.
  SHA-256: `724e7a4ee3d1689ef1ef64e26fc851f4525be477463590ad1de97d0f33ae8e21`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (2026-11-16):

Renewed on 2026-11-16 for `eon-igae.19` to context
`73ec261a2f561ac31bf0847bc31a743a1c88b4c725449eca555bbded7a86b454`.
The full and fallback values are identical. Compared with accepted
context `c70fb5048770f0f09e8ff5ed556388ba036120a596d2630ecc8614d2012726de`,
only the benchmark lock edges described above differ. The same 9 host-only
and 2 unselected exceptions remain; no target-runtime dependency is waived.

- Source: `/nix/store/f80fwj5b2ys0fpi2arsyxq9nx3m23z3c-source`.
- Vendor: `/nix/store/2315zg2zx3f5jd9n9886wa7pjp7fr3ir-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `eon/crates/eon/Cargo.toml`;
  root: `eon`; default features, no added features.
- Full observation: `/nix/store/hml9kk3mifhi71dnyrz20wm1dfxjjdnk-eon-cargo-notices-0.1.27`.
  Binary: `/nix/store/8miw0xrh7i78k1zihf93s6q7ds9gfg70-eon-rust-0.1.27/bin/eon`.
  SHA-256: `f3fec424938d96464fa233f1c1b1c5a2b2589d4bbcf4d91adf6918e6a18e264e`.
- Fallback observation: `/nix/store/nbybygfmcpw0a2m4gq5km08h1s0lgayz-eon-cargo-notices-0.1.27`.
  Binary: `/nix/store/7bqkl8q51ni21j915vryq8syxpdb4nlx-eon-rust-0.1.27/bin/eon`.
  SHA-256: `fa66151387d9938fabe8eb1b65b26f75d7ca217459f8ddc5c0aa28a418c782e0`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.

Historical (2026-11-13):

Renewed on 2026-11-13 from staged tree
`85aa2da7f6c11a847fa6eb186d797c6a2c727088` (`eon-eon-agent-lr8sx.27`).
Full and fallback observations independently reproduce dependency
context `c70fb5048770f0f09e8ff5ed556388ba036120a596d2630ecc8614d2012726de`.
Each has 9 exact host exceptions and 2 exact unselected exceptions.
`equivalent 1.0.2`, `hashbrown 0.17.1` and `indexmap 2.14.0` are runtime-covered
through the moved agent crate, so their exceptions are removed. `libm 0.2.16`
is an unselected audit over-report: the audit records an edge from
`num-traits 0.2.19`, but the selected feature is `std`, not `libm`.
Neither `libm` nor the retained `foldhash 0.2.0` appears in either selected
graph or the actual producer compilation log. No target runtime dependency is
waived. The existing omission proof rejects removal of runtime `fs2 0.4.3`
while the root-only baseline accepts the retained root, in both variants.

- Source: `/nix/store/daqksjml0bxslvdzwk6d1am8lpiy57v8-source`.
- Vendor: `/nix/store/gm878n1hhyy3xzjjzijarrz1rah4sdcw-cargo-vendor-dir`.
- Manifest: `eon/crates/eon/Cargo.toml`; target `x86_64-unknown-linux-gnu`;
  root `eon`; actual flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.
- Full report: `/nix/store/sixkp1x91qblz85cj03dj6wwdr3r3jgq-eon-cargo-notices-0.1.25`.
  Binary `/nix/store/gxgynrmkbhvrh6mdhz6phl67d1zy05rs-eon-rust-0.1.25/bin/eon`,
  SHA-256 `61e951ae006091f1fc4054e855006777a7408836166b41367519a23be1a0e0da`.
- Fallback report: `/nix/store/w0429hsbxkppys66vz0zkwfnsy57lxfm-eon-cargo-notices-0.1.25`.
  Binary `/nix/store/99prj4pd9gvlc5lf5k95yr2sgi3v4g2s-eon-rust-0.1.25/bin/eon`,
  SHA-256 `b34721930a531982ed44b3ec8b89bccae7db789dbb54a62f2f4592381b49058c`.

Actual ELF reinspection reproduces each saved canonical graph. Vendor-selected
runtime and normal/build feature trees reproduce each report after only local
source-path normalization. The Rust renewal proposal matches all 12 producer
sets, contexts and missing-identity sets across both variants. Full investigation
and red/green records are owned by `eon-eon-agent-lr8sx.27`.

Historical observations: both exact supported variants were checked from source tree
`279f0494fe622b1b0c82fa51baf6501840da5813`. Their complete audit records and
runtime/build identity sets matched the initial candidate. Each had 12 exact
host exceptions and one exact unselected exception, with no unselected
identity compiled during its build. Both variants shared dependency evidence and
therefore the same acceptance key. Each release route still checks its own actual
binaries, inventory and independent artwork obligations.

### full

- Source: `/nix/store/ms5cx9w32fav2swkgd0365a3nqa01mwc-source`.
- Vendor: `/nix/store/yr6yn574307ph9hzp3saylp50gx7j10b-cargo-vendor-dir`.
- Manifest: `/nix/store/ms5cx9w32fav2swkgd0365a3nqa01mwc-source/eon/crates/eon/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; root: `eon`.
- Observed build flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.
- Binary: `/nix/store/23qvl1lxlhvsgfa4hyjb4xdh6ga8h3mz-eon-rust-0.1.24/bin/eon`.
- SHA-256: `f722aab1b5d14958a6d86e346176ac38f90250b92afeed87f70fcd5c6d5a3c6f`.

### fallback (retired)

- Source: `/nix/store/ms5cx9w32fav2swkgd0365a3nqa01mwc-source`.
- Vendor: `/nix/store/yr6yn574307ph9hzp3saylp50gx7j10b-cargo-vendor-dir`.
- Manifest: `/nix/store/ms5cx9w32fav2swkgd0365a3nqa01mwc-source/eon/crates/eon/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; root: `eon`.
- Observed build flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package eon`.
- Binary: `/nix/store/zimld5w76sl24n1xvjkcslssq14hz41j-eon-rust-0.1.24/bin/eon`.
- SHA-256: `96ad86f70b561c7216da0bacefc0891e812b4c6103ec52a85f49f13a2726b990`.

## orbit

Renewed for `eon-e3zjn` to context
`fe937fa4638e444d4f46dc9e5de84fa424e619c8e933c34d5a820ae454098fdf`
from `67d17ace…`.

- Source at `/nix/store/2lf4h79713z72ls8rhzvbzr9xw985krz-source`.
- Observation at `/nix/store/8d323q6gbh6mdy6x1nahg0qhd6jgbz2d-orbit-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/f3xfibsgd4ldkrgbh095mnf5ilzld2fr-eon-orbit-0.1.0/bin/eon-orbit`
  with SHA-256 `90643060fe2b854f01f7d1d906a82306903d94db341260dfba445f1c8cedfa3c`.
- Package selection `--package eon-orbit`.

Historical (`eon-33cww.4.2`):

Renewed on 2026-11-27 for `eon-33cww.4.2` to context
`e3718a2d73d6641037056c3fb74b38f06d08a3290f80acd04c1b9975234c9c76`.
Deleting `yazelix-venus`'s macOS dev-dep `dispatch2` lock edge reproduces
`ce72bd78…` byte for byte. The 6 host and 1 unselected identities keep their
classes.

- Source at `/nix/store/qrhz1pxcban2yda6cd9y28kmrc25pbnd-source` (candidate `00726b3f` over `a4b87f81`, before this renewal's own edits).
- Vendor at `/nix/store/59hg4x8rpgmv7jkirh7hz3bi76rckg7x-cargo-vendor-dir`.
- Observation at `/nix/store/jpapvi06pyl7n6s64b3zc8r172x040pj-orbit-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/y1pm3hhsbi793s00fy91i8ljzxzb4ql5-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `b2293388d7e4b74da7da08b7ef457b60b4bdb65acc10c6831d79f88ea3b2fc3f`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-yp6vg.67`, `9dfb254d`):

Renewed on 2026-11-26 for `eon-yp6vg.67` to context
`ce72bd78ba6c324b0c384fd023e998f8b9de2f9616b48ca63749decca9174c41`.
Restoring the base `lock` field reproduces `8d9eb57d…`. The 6 host and
1 unselected identities keep their classes.

- Source at `/nix/store/zapd3psvx18cn0jjf3p2q8hrjbc3mq5n-source`.
- Vendor at `/nix/store/9mpkchb2cvjkcaw6b76wvm9r7lb2amp7-cargo-vendor-dir`.
- Base input at `/nix/store/r56law9kzk8djzdljy9ibi0n16z1yjx6-eon-archive-notice-input.json`.
- Observation at `/nix/store/mv6vsfdyz8wdp5r3gkcwf8sh9j0l387h-orbit-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/nllvfan32cdkv1826ym09yyvg1c2fwyd-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `b2293388d7e4b74da7da08b7ef457b60b4bdb65acc10c6831d79f88ea3b2fc3f`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-rxdur`, `17ad5297`):

Renewed on 2026-11-26 for `eon-rxdur` to context
`8d9eb57d7976f4efad8418ae9cae59bf056c41b12ca5ef87a7b0af08e952f26e`.
Deleting the `eon` lock entry's `toml` edge reproduces `1bfadfd3…`.

- Source at `/nix/store/qd9l24bkqzxk0g2lss5acpjrfzxc9kh3-source` (candidate over edge `04553be2`, before this renewal's own edits).
- Vendor at `/nix/store/nhfdp69qi6njhmpf2sflnaz57qdkv307-cargo-vendor-dir`.
- Observation at `/nix/store/38srwfgvjcdmf0hxzh0i86xlrh3alhnx-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/d76cg119nf1rmfpskq9zpr4yx4xwl6m5-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `b2293388d7e4b74da7da08b7ef457b60b4bdb65acc10c6831d79f88ea3b2fc3f`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-yp6vg.57`):

Renewed on 2026-11-26 for `eon-yp6vg.57` to context
`1bfadfd3fb58dfcd62f843adf6ff79d458566afae233461b92396fe2aae1af00`.
Reversing the winit revision reproduces `f905a6a6…`.

- Source at `/nix/store/kb6ypy3sgjb907b033r9s7sjyb4a781i-source` (candidate over edge `a03d7f88`, before this renewal's own edits).
- Vendor at `/nix/store/gg7g6lssgvf05ni5y97x04cxpy1sxdri-cargo-vendor-dir`.
- Observation at `/nix/store/akbfnvpdqcw5wzs2ylq6jhjiw3dbayzb-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/jdly16ibps1sdfyzpwyd2jq18fxah7z8-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `6862153d1dc50dc997eba9dcdfef6826663a397d88ce5bc34b9dfc1e0dda2688`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-33cww.4.1`):

Renewed on 2026-11-25 for `eon-33cww.4.1` to context
`f905a6a6c166b6df39e0558324eb472c2990b6d008d75495ad3ab9db0b66efe7`.
Only `lock` changes. It gains the bench-only `wayland-protocols-misc 0.3.12`
and its `eon-bench` edge, and restoring the base normalized lock reproduces
`20812e3b…` byte for byte. The exact vendor's runtime and normal/build trees
have 8 and 15 identities. The 6 host identities are in the normal/build tree
only. The 1 unselected identity is in neither tree, and the
producer's build log does not compile it.

- Source at `/nix/store/l2dmr9ny3j6k604k5hfnzn8ynb29wh9m-source` (candidate tree `1e621696` over edge `70561545`, before this renewal's own edits).
- Vendor at `/nix/store/6fax4hwf5r2hyg10119zirylzxcpb5hh-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `orbit/Cargo.toml`;
  root: `yazelix-orbit`; default features, no added features.
- Observation at `/nix/store/3lfsww39d2rm4vmy2914dap16jjjqjfx-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/210ah2gnys5m4mr4xp5253qiwf5dvdb6-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `ecdb10c1dbf30efa63b191be338f9663c0dc12cbfcab832b110926e685788a3c`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-tfrjz`):

Renewed on 2026-11-23 for `eon-tfrjz` to context
`3865499b6087726fd01c4c1d4d397ec85ae751d03a1428d34786eb388fd8884b`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`5d34d02c…` byte for byte.

- Source at `/nix/store/mbmp96xvfh9m6g3zmd4g7zwv4nbxck83-source` (candidate tree over edge `3028262e`, before this renewal's own edits).
- Observation at `/nix/store/d6f8ik9i01hqghy35g726izyb0idjk0h-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/xxbbl50xay8cknrqs31cn51m8x6xxm9x-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `8f4872369f14873999719a76f77bc1653be2b44b3b195c0056a8014bc76ea05a`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-yp6vg.65`):

Renewed for `eon-yp6vg.65` to context
`5d34d02cd6996269ae52cffb3cf052f4beea24ea038a028b171c08bb6cdef2aa`.
Reversing the winit revision reproduces `85cfb652…`.

- Source at `/nix/store/lq4dhksi8rs6rmrw5wr3js4kb23k2fqs-source`.
- Observation at `/nix/store/s8mm0q7gz8skzra6hmjlrwf1z44ikhx2-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/8si875gvh6hh2ad6m99y4i57100smmi6-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-yp6vg.64`):

Renewed for `eon-yp6vg.64` to context
`85cfb652e1bdb17c8866849e0ea994f8f1582750422f5b20a9fb78943c7fe5c0`.
Restoring the base normalized lock reproduces `2052ecbf…`.

- Source at `/nix/store/8ai2rh1ysr15c4i92zsbnxlxiyh7z5kx-source`.
- Observation at `/nix/store/5ialgakris5wgdg5qjn3zpn61yzvrz5j-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/g55gd6siss84nvir1zx3bwhdfj87bhvn-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-5a9kx`):

Renewed for `eon-5a9kx` to context
`2052ecbfedc0033a0d8442b8334fde5de29bd1bfbb20a7b67757322b6ae217ad`.
Restoring the base normalized lock reproduces `c06ba4ab…`.

- Source at `/nix/store/bgcn84l6693glmvdap8iv5b7c3zmqis5-source`.
- Observation at `/nix/store/i5am9jkwdazjl9wznfazsviw5p7cjhav-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/mz1j4bq931yz2xnhwc8jrk705g83h4kr-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-yp6vg.7.9`):

Renewed on 2026-11-22 for `eon-yp6vg.7.9` to context
`c06ba4abdcb8266bd7877235e7b3323f100b0ec3f6df153dc324ad9f1d95880c`
in the single archive variant. Restoring the parent Rune revision in the
normalized lock reproduces `368da961…`.

- Source at `/nix/store/ijybhmvgpjjspxzxmlj1ynw65khmnypr-source`.
- Observation at `/nix/store/dfd3xka4vw08i640a234138awlia9lqm-orbit-cargo-notices-0.1.0`.
- Binary at `/nix/store/ag5xxhj2sh9avrdnq2mww6fjfqr1crfk-yazelix-orbit-0.1.0/bin/yazelix-orbit`
  with SHA-256 `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.
- Observed build flags `-j 6 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-eon-agent-lr8sx.40.5`):

Renewed on 2026-11-20 for `eon-eon-agent-lr8sx.40.5` to context
`368da961dae3792455876c44df2000c58baffb6f51d5b6babb8d674085a2ffe6`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `eon-boat` stanza; the binary is unchanged. Removing it reproduces
`613ab539…`.

- Source: `/nix/store/8670fyzkabhjs2c8m8inwi36m72kjr2m-source` (candidate tree over edge `027f86d8`, before this renewal's own edits).
- Observation: `/nix/store/3s89c3g0vy4ckxffblclyb304lxw6dxx-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/05ci5qv88gwj0mcrsfidkxxkfiamvd29-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.

Historical (`eon-yp6vg.7.6`):

Renewed on 2026-11-20 for `eon-yp6vg.7.6` to context
`613ab53969dbd29e983713f8db80a4825bbbe2e5c98cafafa4e9ae7fec8a0e5a`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains Venus's optional `rune` graph (83 stanzas plus
dependency-list entries in 14). Restoring the parent lock reproduces
`212a651f…`.

- Source: `/nix/store/sf769wlshz54i0l6qmifxflplxyig2dy-source` (candidate tree over edge `f592d1ba`, before this renewal's own edits).
- Observation: `/nix/store/0mhn8jmy6r9vhdh5apmqi1sqyp9z34ip-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/iyn09gcm1mpqhxydmpdg7zgx0ay0z5ba-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.

Historical (`eon-2r02l.2`):

Renewed on 2026-11-20 for `eon-2r02l.2` to context
`212a651f920d55b4176c199f9dcf4c134d08a7b32b349d070bc92298d08c9884`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `agent-jail` stanza. Removing it reproduces
`3241bb55…`.

- Source: `/nix/store/hyq746d49yv1m9clcndmia9z31s10da5-source` (staged tree over edge `2f6857b2`).
- Observation: `/nix/store/6g4qz907fdzrvzfkpcmkmi839mwvv7g7-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/cm7zv85h5x0nd983pv00af17g8kqf8h6-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.

Historical (`eon-2r02l.1`):

Renewed on 2026-11-19 for `eon-2r02l.1` to context
`3241bb55785821a278d320643d9b6b00e0484d1e7378c635d8c75d7fe8d26def`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `agent-bench` stanza. Removing it reproduces
`dd3ec666…`.

- Source: `/nix/store/a7j35j4f1pm405gyjl4nl7w803y2r2cx-source` (staged tree over edge `d8386d4f`).
- Observation: `/nix/store/gwf6w8kgj33zd0zg0c2g2lagyh5z9k9s-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/v5yqxpsgq6rpyfyl5jzv5rx259jhsiym-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.

Historical (`eon-yp6vg.7.13`):

Renewed on 2026-11-19 for `eon-yp6vg.7.13` to context
`dd3ec6664114f69250ad22d85b3459a2093a786efa762328705928a5d2af757b`
in both variants. Only the normalized workspace lock changes in this context.

- Source: `/nix/store/5731kkk7786cybwwx1118df6x6k3jw17-source`.
- Both observations: `/nix/store/lxs2r9q8abnw2sw7mb8xq4qnlaah4bnl-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/fllk3igz8md5p8kcibipbr1m7zv6nq3w-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.

Historical (`eon-kx9uh`):

Renewed on 2026-11-19 for `eon-kx9uh` to context
`8af38403080d1b929c3f8ce6f53b8ff1036935011ee13317e56ff992c3a5c443`
in both variants. Only the shared lock changes in this context: it gains
`review-tier`'s `serde_json` and `sha2` edges. Removing those two lines
reproduces `f31033ee…`. The `4ee5ce34` report
`/nix/store/81n6f6xv21nfr3684xprc013i2qk7kr4-orbit-cargo-notices-0.1.0`
holds the accepted context. The `89dc5264` report
`/nix/store/4fr65rnd2m9bb0c18dr2l3mjpjir7hi3-orbit-cargo-notices-0.1.0`
holds this one. Their parsed graphs differ only in `lock`.

- Source: `/nix/store/sgqqw1hnrhr4f0gada6xhd0sb8i9v7m5-source` (edge `22967582`).
- Both observations: `/nix/store/n70skjk229r00bnx2g5cfi77dj2gw690-orbit-cargo-notices-0.1.0`.
- Binary: `/nix/store/ryf7vakjfmjyym2xmn87ffh18nbk26jc-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
- SHA-256: `49c5e6b7f9bbde1dff5d3d566e108b1a6cc8e52067da10a80fd34dbd88d47e05`.

Historical (`eon-yp6vg.7.12`):

Renewed on 2026-11-19 for `eon-yp6vg.7.12` to context
`f31033eeca20227b7c820d08e80dfabc00eb18ba7433409e792ff9f6d5847c71`
in both variants. Only the shared lock changes in this context.

- Source: `/nix/store/7s46p30d2n8hlwkk8wf1nqn61mcj4wqi-source`.
- Both observations: `/nix/store/nsgp795d45c7cgqkllja8k3df5sjff0d-orbit-cargo-notices-0.1.0`.
- Binary: `/nix/store/adhrw32j6sb6h32pz6nyknzhy7cbv3kr-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
- SHA-256: `ab8db071d0749510f27bff3475d852e08a71a298394dda4dc9d6b3de84905acb`.

Historical (`eon-eon-agent-lr8sx.40.3`):

For `eon-eon-agent-lr8sx.40.3`, the projected context changes from
`0cc52b66ea290e19fc237d74b4f83bbc26fa8b7669c4db2769ecdf15a75b8ba1` to
`08b1b002544da6eb222850e2c24b5d1aee51650c53383629dfdb9a8e2271cac7`.
The normalized lock adds rota-cli's `time` edge. Full and fallback
release artifact observations are due at landing.

Historical (`eon-c828u.10`):

Renewed on 2026-11-18 for `eon-c828u.10` to context
`0cc52b66ea290e19fc237d74b4f83bbc26fa8b7669c4db2769ecdf15a75b8ba1`.
The full and fallback inputs independently resolve to the same
Orbit observation and binary. Both `inspect-audit` runs reproduce its canonical
graph byte for byte. Compared with accepted context
`a5d21c843de07f8c04aeda59db92486270fdcef7af8ad1fdd56f1fba63b27ab3`,
the only difference is rustix 1.1.4's selected native `pty` feature: removing
that one feature from the new canonical graph reproduces the accepted hash.
The historical graph is reconstructed for this comparison, rather than read
from an unavailable historical store output. Lock text, runtime identities,
all other native features, audited identities and build context are unchanged.

The exact-vendor offline runtime and normal/build feature trees match the
saved observation after translating only the source prefix to `/build/source`.
The same six host-only identities remain absent from runtime; their inverted
normal/build paths cross proc-macro boundaries. The sole unselected identity,
`errno 0.3.14`, is absent from both selected trees and has no compile line in
the actual Orbit producer log. Cached dependencies make log absence alone
insufficient; the selected trees corroborate it. The strict renewal proposal
changes only Orbit's two fingerprints, preserving every exception identity,
reason and evidence anchor across all producers. No runtime omission is waived.

- Source: `/nix/store/b459vd1wfpcisgmh0rqzgn5ddh8zsv1s-source`.
- Vendor: `/nix/store/0p2h1fsr16lz6k70ha1q1c9grrman53d-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `orbit/Cargo.toml`;
  root: `yazelix-orbit`; default features, no added root features.
- Full input: `/nix/store/85q71cd8q1jdaxi6nhr6r6mcyglwzg77-eon-archive-notice-input.json`.
- Fallback input: `/nix/store/44m789r4if1mpm2c7v29yvrkkdw134pa-eon-archive-notice-input.json`.
- Both observations: `/nix/store/sdgf8fdv46yb683mf8m594rrfry29kfl-orbit-cargo-notices-0.1.0`.
- Binary: `/nix/store/03sp0n2gv522i743k34snxphrdpccqbz-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
- SHA-256: `ab8db071d0749510f27bff3475d852e08a71a298394dda4dc9d6b3de84905acb`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-c828u.7`):

Renewed on 2026-11-17 for `eon-c828u.7` dependency prep to context
`a5d21c843de07f8c04aeda59db92486270fdcef7af8ad1fdd56f1fba63b27ab3`.
Full and fallback contexts are identical. Compared with the
preceding accepted context
`eef5792335ae9efa2b09be7acf49529b7ede0497d44a445393c158d2bf21b644`,
only `lock` changes; the same 6 host-only and 1 unselected exceptions remain.

- Source: `/nix/store/03y8jb2d9hnzvn114ydlfrj4wzs01zxs-source`.
- Vendor: `/nix/store/0p2h1fsr16lz6k70ha1q1c9grrman53d-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `orbit/Cargo.toml`;
  root: `yazelix-orbit`; default features, no added root features.
- Full observation: `/nix/store/ph8bs6s23vrygag5pndjzq0qip7pcy2l-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/0acls5qawf1i7z03kk01z5dcmp8lrlvf-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `480288c838389eec01d01330141399b06269211c49f65d0030e1ea849bcaafd7`.
  Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.
- Fallback observation: `/nix/store/ph8bs6s23vrygag5pndjzq0qip7pcy2l-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/0acls5qawf1i7z03kk01z5dcmp8lrlvf-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `480288c838389eec01d01330141399b06269211c49f65d0030e1ea849bcaafd7`.
  Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (`eon-c828u.13`):

Renewed on 2026-11-17 for `eon-c828u.13` over `8a19251d` to context
`eef5792335ae9efa2b09be7acf49529b7ede0497d44a445393c158d2bf21b644`.
Full and fallback contexts are identical. Compared with accepted
context `e33f056c79434e86397a56cc4e9af89dfa18ee131b9caad6d28acc854c8bce04`, only `lock` changes.
The same 6 host-only and 1 unselected exceptions remain.

- Source: `/nix/store/6wqfap5qaa8v26crl8iwcxwjz98ni3a3-source`.
- Vendor: `/nix/store/8xhpmv7shr362b3k6h23z7vds17x8fld-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `orbit/Cargo.toml`;
  root: `yazelix-orbit`; default features, no added root features.
- Full observation: `/nix/store/9ygifgz3fz4r8y0wwb7hikj8c57rfgk0-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/qbp9k7xnfiyiz2hpznrlgdxvsmrpb2lc-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `480288c838389eec01d01330141399b06269211c49f65d0030e1ea849bcaafd7`.
  Actual flags: `-j 1 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.
- Fallback observation: `/nix/store/9ygifgz3fz4r8y0wwb7hikj8c57rfgk0-orbit-cargo-notices-0.1.0`.
  Binary: `/nix/store/qbp9k7xnfiyiz2hpznrlgdxvsmrpb2lc-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
  SHA-256: `480288c838389eec01d01330141399b06269211c49f65d0030e1ea849bcaafd7`.
  Actual flags: `-j 1 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (2026-11-17, `eon-eon-agent-lr8sx.40.1`):

Renewed on 2026-11-17 for `eon-eon-agent-lr8sx.40.1` to context
`e33f056c79434e86397a56cc4e9af89dfa18ee131b9caad6d28acc854c8bce04`.
The full and fallback values are identical, sharing the exact
report and binary. Compared with accepted context
`097e2347ea1e59e721f3de3c7b22d180cafa7e556f2e059b6618536cd3055e68`,
only the lock text differs (the `review-tier` stanza and the `rota-cli`
rename); the binary's SHA-256 is unchanged. The same 6 host-only and 1
unselected exceptions remain; no target-runtime dependency is waived.

- Source: `/nix/store/yfi665mzm3r68hbbz3bz28cn0h0xv2np-source`.
- Vendor: `/nix/store/d5bys2iry7p84jnbaj30yhcl3xsj78y3-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `orbit/Cargo.toml`;
  root: `yazelix-orbit`; default features, no added features.
- Both observations: `/nix/store/v0ywfnwm6vzhhkysdy76hx4j1as8rvzn-orbit-cargo-notices-0.1.0`.
- Binary: `/nix/store/n654vqgil1ify4z3zry70kgibicba66f-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
- SHA-256: `10b9d6f80e796529ef5b583b5e8f839a4687467bb99a713723944981760406ea`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (2026-11-16):

Renewed on 2026-11-16 for `eon-igae.19` to context
`097e2347ea1e59e721f3de3c7b22d180cafa7e556f2e059b6618536cd3055e68`.
The full and fallback values are identical, sharing the exact
report and binary. Compared with accepted context
`db98f03d0c971c16d1dfac652ec82a7c25d8803af58563d45cf4ec6502626f07`,
only the benchmark lock edges differ. The same 6 host-only and 1 unselected
exceptions remain; no target-runtime dependency is waived.

- Source: `/nix/store/ibhp5z8c43hm12kppwda6p1g5lj0jxgh-source`.
- Vendor: `/nix/store/2315zg2zx3f5jd9n9886wa7pjp7fr3ir-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `orbit/Cargo.toml`;
  root: `yazelix-orbit`; default features, no added features.
- Both observations: `/nix/store/30ch3vipjk29lmn4c21a7kdlfsai8c2i-orbit-cargo-notices-0.1.0`.
- Binary: `/nix/store/p8zgxwis9n36fds7vxb6vz9spyl6567g-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
- SHA-256: `10b9d6f80e796529ef5b583b5e8f839a4687467bb99a713723944981760406ea`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical (2026-11-13):

Renewed on 2026-11-13 for `eon-eon-agent-lr8sx.27` to dependency context
`db98f03d0c971c16d1dfac652ec82a7c25d8803af58563d45cf4ec6502626f07`.
Only normalized lock data differs from the accepted prior context; runtime,
native features, audited identities and the 6 host / 1 unselected exceptions
are unchanged. Both variants use the same report and binary. Reinspection,
exact vendor-selected trees and the actual producer log confirm the renewal.

- Source: `/nix/store/1hcf0vzc01bmr3x7wzj5y5nx2nr7bj45-source`.
- Vendor: `/nix/store/gm878n1hhyy3xzjjzijarrz1rah4sdcw-cargo-vendor-dir`.
- Report: `/nix/store/gsjlwcp4y5qfb92dhsgh1rxp37basq61-orbit-cargo-notices-0.1.0`.
- Binary: `/nix/store/b7pxv7j1crcxaf5rn9w1qjjix3pqv5ai-yazelix-orbit-0.1.0/bin/yazelix-orbit`.
- SHA-256: `f54d312253f9082fb364d2d5922f7388f41dab8590a9595f295133254022da70`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Historical observation:

- Source: `/nix/store/qvjrmxlca9drmhfjlr33zgf2iw5fab47-source`.
- Vendor: `/nix/store/yr6yn574307ph9hzp3saylp50gx7j10b-cargo-vendor-dir`.
- Manifest: `/nix/store/qvjrmxlca9drmhfjlr33zgf2iw5fab47-source/orbit/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `yazelix-orbit`.
- Observed build flags: `-j 6 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-orbit`.

Binary `/nix/store/pl9b7z1vyzcvb7yfydii994m9fh10ikj-yazelix-orbit-0.1.0/bin/yazelix-orbit`:

- SHA-256: `f54d312253f9082fb364d2d5922f7388f41dab8590a9595f295133254022da70`.
- Result: 6 exact host exceptions; 1 exact unselected exceptions; zero unselected identities compiled in the build phase.

## venus

Renewed for `eon-e3zjn` to context
`180d3c229ae322ff5a2e1a456ff93deb341b70df92f21cd2c6fe0b346c5a371f`
from `548c5300…`.

- Source at `/nix/store/bqyfarn1xv37f43bq8k026abkc3ppzi5-source`.
- Observation at `/nix/store/zqrdwyqm2cnjnymi5dbxi19l3lkwrdc1-venus-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/66b53wcs1njhsxy6rs7cik29avsbp5xz-eon-venus-0.1.0/bin/.eon-venus-wrapped`
  with SHA-256 `5430a479f0c3ad16166d804d7057b0666f9346b85b54f6e728f6eca73dad4e74`.
- Package selection `--package eon-venus`.

Historical (`eon-33cww.4.2`):

Renewed on 2026-11-27 for `eon-33cww.4.2` to context
`b6b92d4efb95d3e86a99ae4b71f7cdf19076dc874b5655a13dfa05ad4129901f`.
Deleting `yazelix-venus`'s macOS dev-dep `dispatch2` lock edge reproduces
`7f495d9f…` byte for byte. The 15 host and 4 unselected identities keep their
classes.

- Source at `/nix/store/j13bhwmzafj9k8fs1624bmdwpsw0b680-source` (candidate `00726b3f` over `a4b87f81`, before this renewal's own edits).
- Vendor at `/nix/store/59hg4x8rpgmv7jkirh7hz3bi76rckg7x-cargo-vendor-dir`.
- Observation at `/nix/store/9s57njmicl33k9dxrxric79hibcpbpqv-venus-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/g2pxis7k1zab2dk53zj9slw0q6rf8g1v-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `f91813df46bf4f72fb9bf7dfa4702406872a1a2c763560a847cf469d91b51366`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-yp6vg.67`, `9dfb254d`):

Renewed on 2026-11-26 for `eon-yp6vg.67` to context
`7f495d9fb2e1fc859c6f65d524214e7bf7b65755a1065e3cb77030b183596aa4`.
Restoring the base `lock` field reproduces `669fbd77…`. The 15 host and
4 unselected identities keep their classes.

- Source at `/nix/store/q5sndg939535z8ayb54693c30bvraaxh-source`.
- Vendor at `/nix/store/9mpkchb2cvjkcaw6b76wvm9r7lb2amp7-cargo-vendor-dir`.
- Base input at `/nix/store/r56law9kzk8djzdljy9ibi0n16z1yjx6-eon-archive-notice-input.json`.
- Observation at `/nix/store/zs3lq812pswga89d84ikh7q883cyih2k-venus-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/hdn074a5nzgm2h77qwby1vjnvg5ryz1v-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `d6d2ed404119cb5d29796e9364111f71641ccdc8764f311ce5a3193a23a99a09`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-rxdur`, `17ad5297`):

Renewed on 2026-11-26 for `eon-rxdur` to context
`669fbd779a65f77ec503152a56657880740adcb4c83f1dbecc4900c33a3658d6`.
Deleting the `eon` lock entry's `toml` edge reproduces `e9e02cae…`.

- Source at `/nix/store/44x81cf23hahv5yn3glvvfqwpz8lpwhy-source` (candidate over edge `04553be2`, before this renewal's own edits).
- Vendor at `/nix/store/nhfdp69qi6njhmpf2sflnaz57qdkv307-cargo-vendor-dir`.
- Observation at `/nix/store/h46r559w5q5sqyckgm8pvzj3zjw1y7g2-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/xi20m64daph9s1fds89rzpv4xgpl44n8-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `01a75cda6d890ca4ba3f2934b245528e842b85214a28199eb4470640381b101d`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-yp6vg.57`):

Renewed on 2026-11-26 for `eon-yp6vg.57` to context
`e9e02caeda1e303ffbc2c91e3454af99b35da437b8ab9aa87b5634c741f753f6`.
Reversing the winit revision reproduces `a9e46774…`.

- Source at `/nix/store/zik9dyrm1sv8z2qh6cqwm8447ac802p4-source` (candidate over edge `a03d7f88`, before this renewal's own edits).
- Vendor at `/nix/store/gg7g6lssgvf05ni5y97x04cxpy1sxdri-cargo-vendor-dir`.
- Observation at `/nix/store/81w0w6grc4x543xi058i3g0dsriia86j-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/5psbww3f54wvphf5j8faszvp9772p205-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `01a75cda6d890ca4ba3f2934b245528e842b85214a28199eb4470640381b101d`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-33cww.4.1`):

Renewed on 2026-11-25 for `eon-33cww.4.1` to context
`a9e4677440f96de7bee418196aaa32877196137ca391a36097dff3395daeccdf`.
Only `lock` changes. It gains the bench-only `wayland-protocols-misc 0.3.12`
and its `eon-bench` edge, and restoring the base normalized lock reproduces
`1825ea83…` byte for byte. The exact vendor's runtime and normal/build trees
have 185 and 217 identities. The 15 host identities are in the normal/build tree
only. The 4 unselected identities are in neither tree, and the
producer's build log does not compile them.

- Source at `/nix/store/8a6si34lczp6asmkysh309v3dwq0hkb6-source` (candidate tree `1e621696` over edge `70561545`, before this renewal's own edits).
- Vendor at `/nix/store/6fax4hwf5r2hyg10119zirylzxcpb5hh-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features, no added features.
- Observation at `/nix/store/1jq31c33an6d38a85xkagrh06604dj0r-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/v726gyj7895hzgmgl1xqhfxz20gvf1gn-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `8f4b569c66352a75dce7da918904a2bfe581fd54337904ffe40b7a3e73893f84`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-tfrjz`):

Renewed on 2026-11-23 for `eon-tfrjz` to context
`d2b3ae735959fe5f29c94b9a8d5712cdf1b83d6b1c29589686d4672bb349c3d1`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`aea9642c…` byte for byte.

- Source at `/nix/store/syff6bhl7hvq1f1g5lg4gcy2vaf7gccg-source` (candidate tree over edge `3028262e`, before this renewal's own edits).
- Observation at `/nix/store/d3g2imqfdr3mh14fl49gr5v0vx7s1nym-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/cf7l30rc3awn88p2bznqw79ff8dnca8r-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `dbc42fd216f72eec61389f9e62ab493fbd61b6986cce3fee26922f36fe855535`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-yp6vg.65`):

Renewed for `eon-yp6vg.65` to context
`aea9642c863c30538d7d94edc5e3d789f176d31fdc6fa8e6f696a66fc596a04d`.
Reversing the winit revision reproduces `9a0a1140…`.

- Source at `/nix/store/fq7a4nkiph7mwm9zz7vs9pd8ir28i4dy-source`.
- Observation at `/nix/store/9ig4z2pcq9bidkvdynfyscjr7lfarcdx-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/lv6h2j48bws63ckyk6a196wyfqy2x4qm-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `19ab1bd1e45e3570d5b006ce46f01579369ab3c38c37341ead972ec900eae0b0`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-yp6vg.64`):

Renewed for `eon-yp6vg.64` to context
`9a0a1140afdadf90f5f0245f0ade55355716ed3d22f57bd74bcc6471f933b024`.
Restoring the base normalized lock reproduces `59d6fb26…`.

- Source at `/nix/store/vfd3bsjm86axvd7g6znlrj6x3r1c9fp7-source`.
- Observation at `/nix/store/zi1hcwfqn2x9hdmxgv3vivr5hwmcgygz-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/a0yk1im0xxh0vpar6w79zjqb0ra5r41y-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `83369a2ca3301fad164afad8027b146cff97894ff147f4aaaad2682b10aa22f0`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-5a9kx`):

Renewed for `eon-5a9kx` to context
`59d6fb26d4ede50795fd68c6757170fe457be4f1daa1cfe118338a16b9c87023`.
Restoring the base normalized lock reproduces `bfa4519b…`.

- Source at `/nix/store/pa1n580and17i6ylp15xqf6z83wk05hf-source`.
- Observation at `/nix/store/hk4y8igbcfqlk1nlbcsf7xwxfkgqax4n-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/m0spn6p8sknxcr8811xrxgcwqw4nq31s-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `7dc214b4c304e3e3397c02f2535c03a8a6571f756db39b04e350c7fa446ff547`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-yp6vg.7.9`):

Renewed on 2026-11-22 for `eon-yp6vg.7.9` to context
`bfa4519b8698ca3dbd7cce90191ea0b93a3236dfa3d7031ced53a2eeb8778a80`
in the single archive variant. Restoring the parent Rune revision in the
normalized lock reproduces `1e960751…`.

- Source at `/nix/store/ghx2qicfk6bq7amnkqv4xv0mc5cb3mqy-source`.
- Observation at `/nix/store/43zs456258s2jzj7nmblva2w5jcvvkys-venus-cargo-notices-0.1.0`.
- Binary at `/nix/store/3whqfr9i2i6mwglnbmqmd6kf02wj4zgn-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`
  with SHA-256 `7dc214b4c304e3e3397c02f2535c03a8a6571f756db39b04e350c7fa446ff547`.
- Observed build flags `-j 6 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-eon-agent-lr8sx.40.5`):

Renewed on 2026-11-20 for `eon-eon-agent-lr8sx.40.5` to context
`1e96075187bb8d307bae06d72614839399272f31a471c480f6514412a26bc249`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `eon-boat` stanza; the binary is unchanged. Removing it reproduces
`2c6597da…`.

- Source: `/nix/store/y9n30z6ma9pm4gj1r49708cfpjwbv7gd-source` (candidate tree over edge `027f86d8`, before this renewal's own edits).
- Observation: `/nix/store/mz5jma46rqp47g3b65wc9xyffy9qa434-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/098ndbqcw53jfvbm217dgm0nkh7vp74b-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `3e128751102bbc6d2b18055cd5a66433df61358686d7fcc18829fbadb0f3b67a`.

Historical (`eon-yp6vg.7.6`):

Renewed on 2026-11-20 for `eon-yp6vg.7.6` to context
`2c6597da6a1f6a6efb0a5e3df75ea7d0a40b7d4d9d730e4d8e36d346fee1cea7`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains Venus's optional `rune` graph (83 stanzas plus
dependency-list entries in 14). Restoring the parent lock reproduces
`3f5a96c0…`.

- Source: `/nix/store/sf769wlshz54i0l6qmifxflplxyig2dy-source` (candidate tree over edge `f592d1ba`, before this renewal's own edits).
- Observation: `/nix/store/0p5pbijcyaw5im56cp3lbq071zx3vc0w-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/xav2dvp2hvx691ry61qcdg7w0l4v5pqy-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `3e128751102bbc6d2b18055cd5a66433df61358686d7fcc18829fbadb0f3b67a`.

Historical (`eon-2r02l.2`):

Renewed on 2026-11-20 for `eon-2r02l.2` to context
`3f5a96c03d5800a4cde1af9e40fe26ecbd3914ef9ec1e5f069041ee1d9c43b0a`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `agent-jail` stanza. Removing it reproduces
`fe464495…`.

- Source: `/nix/store/i5gd0bg7nz8jq6ndzc921lirv6skpj25-source` (staged tree over edge `2f6857b2`).
- Observation: `/nix/store/526aywdbzkr3gszvdd1i3h4lwhpnzdaj-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/qnlryzlgqxqfals6d69zlp4j5hyhqdh7-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `3e128751102bbc6d2b18055cd5a66433df61358686d7fcc18829fbadb0f3b67a`.

Historical (`eon-2r02l.1`):

Renewed on 2026-11-19 for `eon-2r02l.1` to context
`fe464495133ef4c7bf903417c4efd8a5d0e30f8a32a8829811e59ec21ee1107e`
in the single archive variant. Only the normalized workspace lock changes in
this context: it gains the local `agent-bench` stanza. Removing it reproduces
`9ae02fe9…`.

- Source: `/nix/store/0nzm6kxn6478pdqg00g7ybb5pzim5s16-source` (staged tree over edge `d8386d4f`).
- Observation: `/nix/store/lzi23ralqzv2dw86myy4mnj16cdc1dsg-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/nad6906lxhr3009qswimylv5qx5g3hjm-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `3e128751102bbc6d2b18055cd5a66433df61358686d7fcc18829fbadb0f3b67a`.

Historical (`eon-yp6vg.7.13`):

Renewed on 2026-11-19 for `eon-yp6vg.7.13` to context
`9ae02fe985342587291f656aaef9b14e2a76b0969d6117db1da24fd698b5c753`
in both variants. The lock and the selected smallvec version change in the runtime,
native and audited graphs.

- Source: `/nix/store/ha0w93jabhgn5c9vdpdzq2whdyazg6in-source`.
- Full observation: `/nix/store/x0q0w1q8w5yp3wqck0ivf14r8w4s9zrd-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/1jvg3q87s9ag6v3212k3h837k4hmv9m8-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Without Accelerando observation: `/nix/store/lh80kjxiwl97w07jzh2n92b3jv964ymz-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/72s5hgyvjp078gl4s3y0hjf587hfb1wx-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- SHA-256 for both binaries: `3e128751102bbc6d2b18055cd5a66433df61358686d7fcc18829fbadb0f3b67a`.

Historical (`eon-kx9uh`):

Renewed on 2026-11-19 for `eon-kx9uh` to context
`21358fd89d42ea77db8fc7629f268adb47f2bdea330f17f24b0704cf0f6f07f1`
in both variants. Only the shared lock changes in this context: it gains
`review-tier`'s `serde_json` and `sha2` edges. Removing those two lines from
either observation's graph reproduces `e80f9935…`. The `4ee5ce34` report
`/nix/store/38x39hdbqksyflv9sihhn55bwb2qnc61-venus-cargo-notices-0.1.0`
holds the accepted context. The `89dc5264` report
`/nix/store/c9jvlspzgf6c2hgv337bh2z2rdqpkq2i-venus-cargo-notices-0.1.0`
holds this one.

- Source: `/nix/store/qm63sxyss33ma6d1v2nxw5vbsfl8jcwd-source` (edge `22967582`).
- Full observation: `/nix/store/i2zrdzbjki0bmfvncli58wcbhw4s22b2-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/vpy1kcg70fcbpyfc43l043v0y60w0xrc-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Fallback observation: `/nix/store/akqqcqwlpb1iigv2z50mkqahx970i93p-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/35qa09xlj48dgqjq9gf4gvsl0d0ajwdj-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- SHA-256 for both binaries: `0b322c36e269136c9383c980ba0aa863b9802cab1a2e0c63537844f597a54f04`.

Historical (`eon-yp6vg.7.12`):

Renewed on 2026-11-19 for `eon-yp6vg.7.12` to context
`e80f9935370e3e52cc1120d03584e0440c3a452ba13239d27fcd0a5db1539e34`
in both variants. The two wgpu version changes affect the shared lock,
runtime graph, native feature graph and audited normal/build graph.

- Source: `/nix/store/gw8daf7xp83qivpx2ra5jwj4jdfxzck9-source`.
- Full observation: `/nix/store/c1ackl4a8rca86f2hnzfjmcb6p078gz2-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/1kkkb3l7952bv4s9ymqydrzxsxfrasb8-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Fallback observation: `/nix/store/wp6q8z3gv008ijs65n39m62m5wcx1mxj-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/py2kxdps6bp1224d49gm1c3dny02j2y9-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- SHA-256 for both binaries: `b1c2a14b9399b0fece31376f2b55773940aca2051b63be111769a61919e066f5`.

Historical (`eon-eon-agent-lr8sx.40.3`):

For `eon-eon-agent-lr8sx.40.3`, the projected context changes from
`9a2afd2f38afe0655273d5c7c94984aa0534690fd8c339c9af4225417649c151` to
`79a485081ca3d288ba3b89eab0793151d240d6431bdf0413b04bb13f879e698e`.
The normalized lock adds rota-cli's `time` edge. Full and fallback
release artifact observations are due at landing.

Historical (`eon-c828u.7`):

Renewed on 2026-11-17 for `eon-c828u.7` dependency prep to context
`9a2afd2f38afe0655273d5c7c94984aa0534690fd8c339c9af4225417649c151`.
Full and fallback contexts are identical. Compared with the
preceding accepted context
`00e8194e48dd891f6845f9934f3525603de09f2a518e1729e1e4c0153443f91f`,
only `lock` changes; the same 15 host-only and 4 unselected exceptions remain.

- Source: `/nix/store/pfzfn1ihxk5xzr9anlz4m8dd9yj9fq6q-source`.
- Vendor: `/nix/store/0p2h1fsr16lz6k70ha1q1c9grrman53d-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features, no added root features.
- Full observation: `/nix/store/lw1m59z9hdi10z67az46pcklijzfllkg-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/plb55b5m77v7h8iyqchw56rznlzp0mbl-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `c519ac8268d5837b3deee41aa7d8aab9c6448bcf90e4b0513b850dcdfc16f74f`.
  Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.
- Fallback observation: `/nix/store/pr7qyxaasn89w66jkgfc3xbm1njid3wj-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/yynq0i8r8a7si0q2wjxbbf9b2wjif5rs-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `c519ac8268d5837b3deee41aa7d8aab9c6448bcf90e4b0513b850dcdfc16f74f`.
  Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (`eon-c828u.13`):

Renewed on 2026-11-17 for `eon-c828u.13` over `8a19251d` to context
`00e8194e48dd891f6845f9934f3525603de09f2a518e1729e1e4c0153443f91f`.
Full and fallback contexts are identical. Compared with accepted
context `f03069b4636ff3169fb1f2e9257a80eff45da65adf635eec5ba94ab3796a83b3`, only `lock` changes.
The same 15 host-only and 4 unselected exceptions remain.

- Source: `/nix/store/bd1xbggpbrmjxm3gvqmprrm21m8yznkm-source`.
- Vendor: `/nix/store/8xhpmv7shr362b3k6h23z7vds17x8fld-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features, no added root features.
- Full observation: `/nix/store/07b1wmblz2c18kjlm96xrkd403594bpb-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/wxwgb48cv8z8k0g9svz6lnnndz5ybccp-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `c519ac8268d5837b3deee41aa7d8aab9c6448bcf90e4b0513b850dcdfc16f74f`.
  Actual flags: `-j 1 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.
- Fallback observation: `/nix/store/xwm3nksl6i3fm75d0dsi4ck52r93lm3b-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/lww4ychr666dllif2pn9680brfc4mzjv-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
  SHA-256: `c519ac8268d5837b3deee41aa7d8aab9c6448bcf90e4b0513b850dcdfc16f74f`.
  Actual flags: `-j 1 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (2026-11-17, `eon-tulof.4`):

Renewed on 2026-11-17 for `eon-tulof.4` to context
`f03069b4636ff3169fb1f2e9257a80eff45da65adf635eec5ba94ab3796a83b3`.
Full and fallback observations independently have this same context.
Compared with accepted context
`79f8d05538d07a968347a93ce2f0ca35ebe149b6f36abc223db694cf3ea9335b`,
the canonical graphs differ only by `param` in rustix 1.1.4's selected native
features. Context fields, normalized Cargo.lock, runtime identities and audited
package sets are unchanged. The added `NSProcessInfo` feature is macOS-only
and is not selected in these Linux graphs. No registry/git package or version
changes, license decision or target-runtime dependency waiver is introduced.

Independent `inspect-audit` runs on each actual binary reproduce the saved
canonical graph byte-for-byte. Offline trees from the exact vendor/source and
pinned Rust 1.96.1 toolchain reproduce each candidate's runtime and normal/build
feature trees after translating only `/build/source`. All 15 host-only and 4
unselected exception identities retain their classifications. In particular,
`async-recursion 1.1.1` occurs in the normal/build graph and not the runtime
graph. The four unselected identities (`bitflags 1.3.2`, `defmt 1.2.0`,
`defmt-macros 1.2.0`, `defmt-parser 1.1.0`) are absent from both selected trees
and have no compile line in either actual producer log. These builds reuse
Cargo artifacts; tree membership, rather than log absence alone, establishes
non-selection. The strict renewal proposal across both variants changes only
the two Venus fingerprint fields, preserving every producer, exception identity,
reason and evidence anchor. The owning bead records the runtime-dependency
omission falsifier and final full/fallback build results.

- Source: `/nix/store/jrpra68sxw44yp17p75ggr5piagsinyc-source`.
- Vendor: `/nix/store/d5bys2iry7p84jnbaj30yhcl3xsj78y3-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features, no added root features.
- Full observation: `/nix/store/h2xyb708lm56x7sapsirisrj2xfxcg9a-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/wdih4ixzz5nlzhnbg497pr34k513r38h-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Fallback observation: `/nix/store/c2y91h95x4kl7kjiazac5qj4j4a4l1pm-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/rbl1ydpsxm44732rkc34n5ff3sycikd9-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Both binaries' SHA-256: `c519ac8268d5837b3deee41aa7d8aab9c6448bcf90e4b0513b850dcdfc16f74f`.
- Actual flags in both producer logs: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (2026-11-17, `eon-eon-agent-lr8sx.40.1`):

Renewed on 2026-11-17 for `eon-eon-agent-lr8sx.40.1` to context
`79f8d05538d07a968347a93ce2f0ca35ebe149b6f36abc223db694cf3ea9335b`.
The full and fallback values are identical. Compared with accepted
context `f5bd33e8e6af2cc1b3b604bc31789009ca4169bdf3ecd6f10ee7d7e8c53f4ffb`,
only the lock text differs (the `review-tier` stanza and the `rota-cli`
rename). The same 15 host-only and 4 unselected exceptions remain; no
target-runtime dependency is waived.

- Source: `/nix/store/224bywpl5sl3151ss0p9j6ing5mfg57r-source`.
- Vendor: `/nix/store/d5bys2iry7p84jnbaj30yhcl3xsj78y3-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features, no added features.
- Full observation: `/nix/store/whw7wqvlpcpf8v0xs772lg5pprh04bb7-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/5ya0blq4fh7ji31vlhqnk5wqx0b0hgar-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Fallback observation: `/nix/store/8qga6pwb7ihmcp2gpsvf8vci9zy4iyil-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/d5njc9f489dkrip8a1ag6mh2xyg2574j-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Both binaries' SHA-256: `7ce1195634bae437c5578578628a85366df44c9ee3cc669ed97bcdf5811012db`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (2026-11-16):

Renewed on 2026-11-16 for `eon-igae.19` to context
`f5bd33e8e6af2cc1b3b604bc31789009ca4169bdf3ecd6f10ee7d7e8c53f4ffb`.
The full and fallback values are identical. Compared with accepted
context `1acb176eec03eca4ae079793fed52246022c1c9b4b05146b422f8bc227944173`,
only the benchmark lock edges differ. The same 15 host-only and 4 unselected
exceptions remain; no target-runtime dependency is waived.

- Source: `/nix/store/awqn2h223kwqh5v05q14k8hvbp1kj3jw-source`.
- Vendor: `/nix/store/2315zg2zx3f5jd9n9886wa7pjp7fr3ir-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features, no added features.
- Full observation: `/nix/store/bmkbbhdadfq9wm6sf2445hss1925c87x-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/6mjv8xhq357ggyvmlb8nhhqyw4acvfkd-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Fallback observation: `/nix/store/wp1xp1p1r6kpwzzgaq4rhyrm4cffpbh6-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/ka25kx1rrznxq1wmw17v1b67fx7m9b92-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Both binaries' SHA-256: `bd3ba284b8d3da20da4f95eac6cc83d62470d5b5f6e94974a9901707efbd7f6c`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical (2026-11-13):

Renewed on 2026-11-13 for `eon-eon-agent-lr8sx.27` to dependency context
`1acb176eec03eca4ae079793fed52246022c1c9b4b05146b422f8bc227944173`.
Only normalized lock data differs from the accepted prior context; runtime,
native features, audited identities and the 15 host / 4 unselected exceptions
are unchanged. Both variants were reinspected independently; their binaries
have identical SHA-256 values. Exact vendor-selected trees and each producer
log confirm that no unselected exception was compiled.

- Source: `/nix/store/ikln6ry3dn0hy1yc40wgdf8m4c3gzba7-source`.
- Vendor: `/nix/store/gm878n1hhyy3xzjjzijarrz1rah4sdcw-cargo-vendor-dir`.
- Full report: `/nix/store/risxjdf350hc7r7faq3khmp62nqlbx0g-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/hg799gllcixgakvwi3saq6s9bypw96y2-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Fallback report: `/nix/store/cksirsz8bhqdhh4pcbrc7iqv59njfkip-venus-cargo-notices-0.1.0`.
  Binary: `/nix/store/y46fx9mz6clamx9lac32krmrawx0rpvj-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`.
- Both binaries' SHA-256: `2c7b8f352c9d2973642faee2b93e2935eb28978c26fd673ba3ad045c475d2237`.
- Actual flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Historical observation:

- Source: `/nix/store/bqif93jfykfcja6kvpdhjl2lhb246ik5-source`.
- Vendor: `/nix/store/yr6yn574307ph9hzp3saylp50gx7j10b-cargo-vendor-dir`.
- Manifest: `/nix/store/bqif93jfykfcja6kvpdhjl2lhb246ik5-source/venus/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `yazelix-venus`.
- Observed build flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --package yazelix-venus`.

Binary `/nix/store/7sz2z1rbi2sgyk5w21bq8v7difbgnwnk-yazelix-venus-0.1.0/bin/.yazelix-venus-wrapped`:

- SHA-256: `b5d848ceefe988b7282614c8a71732277e184dfa9d3fc8cf6c2334b90220fb8a`.
- Result: 15 exact host exceptions; 4 exact unselected exceptions; zero unselected identities compiled in the build phase.

## venus-rune-preview

Renewed on 2026-12-03 for `eon-yp6vg.73` to context
`5eee7fa139c5bfb8781786dcd1e1d009dd891b322279988a0bc9675ed784d66c`
from `225e1ffa…`.
The split is 20 host and 10 unselected identities. `spellbook 0.4.2` leaves
the unselected set because it is gone from the audit's lock: Rune `8d3eac9a`
reaches it only through its `hunspell` feature, which Venus leaves off. Two
identities join it, `glow 0.17.0` and `khronos-egl 6.0.0`
(`MIT OR Apache-2.0 OR Zlib` and `MIT/Apache-2.0`). They are wgpu-hal's GLES
backend, which Rune `8d3eac9a` enables only for `target_os = "android"`.
Neither is in the producer's selected graph or runtime crates. Neither is in
either selected `x86_64-unknown-linux-gnu` Cargo tree (`-e normal`, 825
lines, and `-e normal,build`, 851 lines), where `wgpu-hal v30.0.1` has only
its `default`, `gpu-allocator`, `portable-atomic`, `renderdoc` and `vulkan`
features. Neither is built: the inherited cache
`/nix/store/xbxbvmvm2li436d4rlwhdfy8ygd6kwb8-eon-workspace-deps-0` has no
unit for either among its 207 target crates, and the producer's own build
phase compiles neither. The ELF audit reports them, so the exception names
those exact versions.

- Source at `/nix/store/nfa7vdgh910hfgik13j8fird9c0k5ycd-source` (candidate `01295406` over `2602942a`, before this renewal's own edits).
- Vendor at `/nix/store/w89c6hvss8jc3m53x4757cpmvsxv8y3s-cargo-vendor-dir`.
- Observation at `/nix/store/p288hcx1wlbfy701lw7magvxscfwyfar-venus-rune-preview-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/pybx7hgn7s63ks5a2xc45zvlp15zigih-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `b014a2e45cda999decd052ee6789a6e08f1b2e37ff1a0686d38e36b87fca0c1e`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package eon-venus --bin venus-rune-candidate`.
- Proposal input at `/nix/store/ipj3kb2xb9haz04xmj0187p4jwjz3lpw-eon-archive-notice-input.json` (before this record's own edits).

Historical (`eon-e3zjn`):

Renewed for `eon-e3zjn` to context
`225e1ffa479438e26cb4b28c78be9f95570676e85508a35cb399e67fde44530a`
from `2aaa6655…`.

- Source at `/nix/store/bqyfarn1xv37f43bq8k026abkc3ppzi5-source`.
- Observation at `/nix/store/f4my7rw9d59ri83zza3k2vkmlfw7fg9r-venus-rune-preview-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/aadb5d0c34pn3crm8ml5pvwlyw4avhvg-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `e03d9f0e731446a0851b916ef4d5d4f96f4a50b83fc9bfab07aff9de63e70c2c`.
- Package selection `--package eon-venus --bin venus-rune-candidate --features candidate-rune`.

Historical (`eon-33cww.4.2`):

Renewed on 2026-11-27 for `eon-33cww.4.2` to context
`277865958ad25eeac6b83d6df50b306b18c52ede98d11a641a2c9d232f7ee712`.
Deleting `yazelix-venus`'s macOS dev-dep `dispatch2` lock edge reproduces
`69114db0…` byte for byte. The 20 host and 9 unselected identities keep their
classes.

- Source at `/nix/store/j13bhwmzafj9k8fs1624bmdwpsw0b680-source` (candidate `00726b3f` over `a4b87f81`, before this renewal's own edits).
- Vendor at `/nix/store/59hg4x8rpgmv7jkirh7hz3bi76rckg7x-cargo-vendor-dir`.
- Observation at `/nix/store/bzbcqshk1059v1g70rkrh81raakam5v9-venus-rune-preview-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/2pm3sx3fz7wj0wfs7dx2gnb2nds4q0ck-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `a89954fe9c48002af258b3c189d2e0455c4c5f20a4d7afdd46105283dd8c091e`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package yazelix-venus --bin venus-rune-candidate`.

Historical (`eon-yp6vg.67`, `9dfb254d`):

Renewed on 2026-11-26 for `eon-yp6vg.67` from `34e1087b…` to context
`69114db012ebd2ee59ca61040222f156c85ea4bd89a6b30064782356351894cc`.
The split is 20 host and 9 unselected identities. The new unselected
identity is `spellbook 0.4.2` (MPL-2.0), which Rune selects only for wasm32
Hunspell. It is absent from both selected Linux Cargo trees and the producer
build log. The ELF audit reports it, so the exception names that exact version.

- Source at `/nix/store/q5sndg939535z8ayb54693c30bvraaxh-source`.
- Vendor at `/nix/store/9mpkchb2cvjkcaw6b76wvm9r7lb2amp7-cargo-vendor-dir`.
- Base input at `/nix/store/r56law9kzk8djzdljy9ibi0n16z1yjx6-eon-archive-notice-input.json`.
- Observation at `/nix/store/jb8gahd15sf4xhv11y9ah9ra8m1mb4yr-venus-rune-preview-cargo-notices-0.1.0/audit/observation.json`.
- Binary at `/nix/store/6x99n4x8qa1zi6rp51xx7q3s3wy1z31g-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `cf5520c38d8cbc1f393a014ba7b9efa806e8abfc29f214c49ad7166c433012d3`.
- Observed build flags `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package yazelix-venus --bin venus-rune-candidate`.

Historical (`eon-rxdur`, `17ad5297`):

Renewed on 2026-11-26 for `eon-rxdur` to context
`34e1087b12214050153bb117dc1fa65e22b9f97658ee587d93645e823a728401`.
Deleting the `eon` lock entry's `toml` edge reproduces `656cec82…`.

- Source at `/nix/store/44x81cf23hahv5yn3glvvfqwpz8lpwhy-source` (candidate over edge `04553be2`, before this renewal's own edits).
- Vendor at `/nix/store/nhfdp69qi6njhmpf2sflnaz57qdkv307-cargo-vendor-dir`.
- Observation at `/nix/store/5a4dkhbz9qmk7xclyjcwc05f3l79p08d-venus-rune-preview-cargo-notices-0.1.0`.
- Binary at `/nix/store/hnkwr7pz69i30ryrxn1x20hlwbp62jj9-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `a1c87b29b45029a399d48d89c646cd5fbf86dd627d58c1bafa517678f1d043e2`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package yazelix-venus --bin venus-rune-candidate`.

Historical (`eon-yp6vg.57`):

Renewed on 2026-11-26 for `eon-yp6vg.57` to context
`656cec82e17bf33d98adcad692457d2f59cffac7e6c02ed7982e3919df1b66bd`.
Reversing the winit revision reproduces `a1b8522a…`. The 20 host and 8
unselected identities below keep their class in the `--features candidate-rune`
trees.

- Source at `/nix/store/zik9dyrm1sv8z2qh6cqwm8447ac802p4-source` (candidate over edge `a03d7f88`, before this renewal's own edits).
- Vendor at `/nix/store/gg7g6lssgvf05ni5y97x04cxpy1sxdri-cargo-vendor-dir`.
- Observation at `/nix/store/7h40jsj6pg79x60a521n0alx547m5dhz-venus-rune-preview-cargo-notices-0.1.0`.
- Binary at `/nix/store/3rkk141r9vm5wryd5a3da788fn40wiya-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `a1c87b29b45029a399d48d89c646cd5fbf86dd627d58c1bafa517678f1d043e2`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package yazelix-venus --bin venus-rune-candidate`.

Historical (`eon-33cww.4.1`):

Renewed on 2026-11-25 for `eon-33cww.4.1` to context
`a1b8522abfddbefb6138b63e9fc27288787c42adb70a0674c7e1c9efa3a1a170`.
Only `lock` changes. It gains the bench-only `wayland-protocols-misc 0.3.12`
and its `eon-bench` edge, and restoring the base normalized lock reproduces
`1f43ef16…` byte for byte. The exact vendor's runtime and normal/build trees
have 247 and 284 identities. The 20 host identities are in the normal/build tree
only. The 8 unselected identities are in neither tree, and the
producer's build log does not compile them.
With ANSI colour codes removed, its build log does have `Compiling` lines (123),
and none of them is an unselected identity.

- Source at `/nix/store/8a6si34lczp6asmkysh309v3dwq0hkb6-source` (candidate tree `1e621696` over edge `70561545`, before this renewal's own edits).
- Vendor at `/nix/store/6fax4hwf5r2hyg10119zirylzxcpb5hh-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features plus `candidate-rune`.
- Observation at `/nix/store/wwhagakpv72p7j56b0mwz2n7pc2ir9x6-venus-rune-preview-cargo-notices-0.1.0`.
- Binary at `/nix/store/vi23n1qyzazai13znfixp66mr3pp069v-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `4abf5d54b67c58c524b0e40aa5e7275dfb529d51f525524c7c5d77241ff446c2`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package yazelix-venus --bin venus-rune-candidate`.

Historical (`eon-yp6vg.7.4`):

First recorded on 2026-11-25 for `eon-yp6vg.7.4`, which ships the Rune
candidate entry as the Linux-only `venus-rune-preview` package. The producer
builds `yazelix-venus` with `--features candidate-rune --bin
venus-rune-candidate` from the same source and vendor as `venus`, at context
`1f43ef16c583011373842575c20a228034de296865bdd981b39c110e341d1c33`. Shipping
`venus` keeps its feature-off graph and exceptions.

The 28 missing identities split into 20 host and 8 unselected. The host set is
Venus's 15 plus five proc-macro paths that only the Rune graph selects:
`displaydoc 0.2.7`, `synstructure 0.14.0` (a proc-macro helper library),
`yoke-derive 0.8.4`, `zerofrom-derive 0.1.8` and `zerovec-derive 0.11.7`.
Each appears in the producer's normal/build tree and not in its runtime tree.
The unselected set is Venus's four plus `fax 0.2.7`, `termcolor 1.4.1`,
`tiff 0.11.3` and `zlib-rs 0.6.8`. These appear in neither tree. The
producer's build log prints no `Compiling` lines at all, so it adds no
evidence either way. No missing target
runtime dependency is waived. The strict `propose-audit-renewal` proposal
over the candidate input, parsed, equals the checked-in file.

- Source at `/nix/store/076w2mb5c1z3pxjlb7gaqi957v8mk29g-source`.
- Vendor at `/nix/store/i7xa3wga3rky9rznwmkdz67lkq0wcsaa-cargo-vendor-dir`.
- Target: `x86_64-unknown-linux-gnu`; manifest: `venus/Cargo.toml`;
  root: `yazelix-venus`; default features plus `candidate-rune`.
- Observation at `/nix/store/p010ny1h6975835c23rlv0p0q6snm4cm-venus-rune-preview-cargo-notices-0.1.0`.
- Binary at `/nix/store/60fw2vkbiqz5m4a1gzhnsnjksbhsi34y-venus-rune-preview-0.1.0/bin/.venus-rune-candidate-wrapped`
  with SHA-256 `4abf5d54b67c58c524b0e40aa5e7275dfb529d51f525524c7c5d77241ff446c2`.
- Observed build flags `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --features=candidate-rune --package yazelix-venus --bin venus-rune-candidate`.
- Proposal input at `/nix/store/6402d28hs9la2jkj25m8ad6swnm6mmll-eon-archive-notice-input.json` (before this record's own edits).

## installer

Renewed on 2026-11-23 for `eon-tfrjz` to context
`064b1b27e0f2fde37411911c6c63d940f77b2a21d145a99fb13601aa8de29c95`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`361bb0c5…` byte for byte. The binary SHA-256 is unchanged.

- Observation at `/nix/store/cq328i2dyd9cmhc4z5diipjlq9wryz02-installer-cargo-notices-0.1.0`.
- Binary at `/nix/store/fhdd1m2fs6jr31819dy2vz4hyjwhcy9a-eon-install-static-x86_64-unknown-linux-musl-0.1.0/bin/eon-install`
  with SHA-256 `83011d6eb4700295f0836aa9537995167eb2f79630886298a5d7ba2b0de151d1`.

Historical observation:

- Source: `/nix/store/jhbpz34d05k1irhqwr49vdbym93azamd-source`.
- Vendor: `/nix/store/65w6nyhlqmrcha74zn24pnpkf86cib6i-cargo-vendor-dir`.
- Manifest: `/nix/store/jhbpz34d05k1irhqwr49vdbym93azamd-source/Cargo.toml`.
- Target: `x86_64-unknown-linux-musl`; roots: `eon-install`.
- Observed build flags: `-j 6 --target x86_64-unknown-linux-musl --offline --profile release`.

Binary `/nix/store/ynf2l9b17pk3m3hnf4nk0ygvw57n6nni-eon-install-static-x86_64-unknown-linux-musl-0.1.0/bin/eon-install`:

- SHA-256: `83011d6eb4700295f0836aa9537995167eb2f79630886298a5d7ba2b0de151d1`.
- Result: 0 exact host exceptions; 1 exact unselected exceptions; zero unselected identities compiled in the build phase.

## anima

Renewed on 2026-11-23 for `eon-tfrjz` to context
`e4d8399c97de0767c6a479479e1511f5bc4fc0568312f166c588bb830ce36387`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`9981c2ea…` byte for byte. The binary is unchanged.

- Observation at `/nix/store/804pm8r0s356ycmx8dv9dsflrzsfcrns-anima-cargo-notices-0.2.0`.
- Binary at `/nix/store/8zg64frgyrf01yc6basg06wx6fsx6nv2-anima-0.2.0/bin/anima`
  with SHA-256 `125b9a2c1554f35464ba194bb01e738c482b1568853185d34aac7cb9451b0a68`.

Historical observation:

- Source: `/nix/store/8d7c3wmsdsa7zq2y07iv42ig9lzmvbz5-source`.
- Vendor: `/nix/store/2dbpj9yzyn8678m8g6y56k5rq5i9cqsp-cargo-vendor-dir`.
- Manifest: `/nix/store/8d7c3wmsdsa7zq2y07iv42ig9lzmvbz5-source/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `yazelix_screen`.
- Observed build flags: `-j 4 --target x86_64-unknown-linux-gnu --offline --profile release --bin anima`.

Binary `/nix/store/8zg64frgyrf01yc6basg06wx6fsx6nv2-anima-0.2.0/bin/anima`:

- SHA-256: `125b9a2c1554f35464ba194bb01e738c482b1568853185d34aac7cb9451b0a68`.
- Result: 2 exact host exceptions; 0 exact unselected exceptions; zero unselected identities compiled in the build phase.

Fallback binary `/nix/store/0pskrfzyj08z2ki854q2cxh7pd2nr9xs-anima-0.2.0/bin/anima`:

- SHA-256: `6b4e5869f52aa0165c2e294a1c7997956d022582b7b0ac1a30af25c9dd6a524b`.
- Result: its entire rust-audit-info package record equals the full variant; the fallback changes artwork, not Cargo dependencies. Both variants share the same dependency context and two exact host exceptions.

## nushell

Renewed on 2026-11-23 for `eon-tfrjz` to context
`ec9549bf5630de2d91f591752fe60d96b8c90cd09dc25d6d6fda6c0f4e489ff3`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`8133b268…` byte for byte. The binary is unchanged.

- Observation at `/nix/store/f47aqi1xacnzigrpdv10zy3rab63dxgn-nushell-cargo-notices-0.113.1`.
- Binary at `/nix/store/6rf5daj415jnir6218pjk6b78phhx6pf-nushell-0.113.1/bin/nu`
  with SHA-256 `83b03ee3de996d7b85d44beb87fd2e6759781aa72dec64ced5b7e50aa7d4578f`.

Historical observation:

- Source: `/nix/store/3k3wi82n4jcwidzzywgfrvzqsxxaq6r7-source`.
- Vendor: `/nix/store/cnk4dp68vb4qwyhhh1lxby9mqxmzg303-nushell-0.113.1-vendor`.
- Manifest: `/nix/store/3k3wi82n4jcwidzzywgfrvzqsxxaq6r7-source/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `nu`.
- Observed build flags: `-j 2 --target x86_64-unknown-linux-gnu --offline --profile release`.

Binary `/nix/store/6rf5daj415jnir6218pjk6b78phhx6pf-nushell-0.113.1/bin/nu`:

- SHA-256: `83b03ee3de996d7b85d44beb87fd2e6759781aa72dec64ced5b7e50aa7d4578f`.
- Result: 25 exact host exceptions; 39 exact unselected exceptions; zero unselected identities compiled in the build phase.

## starship

Renewed on 2026-11-23 for `eon-tfrjz` to context
`de4e1b4fd3b4ae7c57208138f769bc1a553f8df1f96ec0fd689b2d713506de93`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`51b7eca0…` byte for byte. The binary is unchanged.

- Observation at `/nix/store/wjxd9apnw6a8xjps72z850sa4pxqsfw7-starship-cargo-notices-1.25.1`.
- Binary at `/nix/store/2iyzhxjwbpir2n2xaqgq14v8455kbrri-starship-1.25.1/bin/starship`
  with SHA-256 `e187b6a7784b3520cbc97c8e836036217b25ef9ddc267545aee0837993aac9a6`.

Historical observation:

- Source: `/nix/store/d2aw7ksgaqr03j52jrr4jxan3kxj4fdh-source`.
- Vendor: `/nix/store/v4d5famarmylaaspras7rv5z1a3fkcg0-starship-1.25.1-vendor`.
- Manifest: `/nix/store/d2aw7ksgaqr03j52jrr4jxan3kxj4fdh-source/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `starship`.
- Observed build flags: `-j 2 --target x86_64-unknown-linux-gnu --offline --profile release`.

Binary `/nix/store/2iyzhxjwbpir2n2xaqgq14v8455kbrri-starship-1.25.1/bin/starship`:

- SHA-256: `e187b6a7784b3520cbc97c8e836036217b25ef9ddc267545aee0837993aac9a6`.
- Result: 12 exact host exceptions; 8 exact unselected exceptions; zero unselected identities compiled in the build phase.

## zoxide

Renewed on 2026-11-23 for `eon-tfrjz` to context
`6bd0bb81256705d6fcbee6af33d7daea9edf44de625c9aae3b94820ebb856ce3`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`6759fae7…` byte for byte. The binary is unchanged.

- Observation at `/nix/store/sbsyg7v33ha1w9skjyzn96xnh1kqw61n-zoxide-cargo-notices-0.9.9`.
- Binary at `/nix/store/5jl0jd7ma5mjl4y2480428jfamy44j9q-zoxide-0.9.9/bin/zoxide`
  with SHA-256 `004288fb757dc8d54af2f8bf2ec05180ecd823e4ddd2dfbbf3c85cb680dea91b`.

Historical observation:

- Source: `/nix/store/6rv8qxfavygcmx5s9zfd36xvqc4dxs3i-source`.
- Vendor: `/nix/store/vp6vd00il0kdlv7n610r51zlsnl6mwgp-zoxide-0.9.9-vendor`.
- Manifest: `/nix/store/6rv8qxfavygcmx5s9zfd36xvqc4dxs3i-source/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `zoxide`.
- Observed build flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release`.

Binary `/nix/store/5jl0jd7ma5mjl4y2480428jfamy44j9q-zoxide-0.9.9/bin/zoxide`:

- SHA-256: `004288fb757dc8d54af2f8bf2ec05180ecd823e4ddd2dfbbf3c85cb680dea91b`.
- Result: 1 exact host exceptions; 3 exact unselected exceptions; zero unselected identities compiled in the build phase.

## atuin

Renewed on 2026-11-23 for `eon-tfrjz` to context
`9e08c1fc8120a85b37396429ff3122b36177d52af9bfe3c8c090c3c04027406d`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`0a9bbc55…` byte for byte. All three binaries are unchanged.

- Observation at `/nix/store/mvbdh0n3055q3nily0p1f3fsgg1yni8a-atuin-cargo-notices-18.16.1`.
- Binaries at `/nix/store/sz7rawzyjpixy5yqgad9rlij3gp48bp3-atuin-18.16.1/bin/{atuin,atuin-nucleo-bench,atuin-server}`.

Historical observation:

- Source: `/nix/store/900asnj6vmgw61k3ih3qn0jpm7g30bfd-source`.
- Vendor: `/nix/store/pwzf101j3yfk8csi3lgn5zx21zxyinn1-atuin-18.16.1-vendor`.
- Manifest: `/nix/store/900asnj6vmgw61k3ih3qn0jpm7g30bfd-source/crates/atuin/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `atuin`, `atuin-server`, `atuin-nucleo-bench`.
- Observed build flags: `-j 2 --target x86_64-unknown-linux-gnu --offline --profile release --no-default-features --features=ai\,client\,clipboard\,daemon\,hex\,sync`.

Binary `/nix/store/sz7rawzyjpixy5yqgad9rlij3gp48bp3-atuin-18.16.1/bin/atuin`:

- SHA-256: `3a401d2a209c8dd1068231d753d6738c8d19920534a1b28d1209a59af2e031b3`.
- Result: 21 exact host exceptions; 52 exact unselected exceptions; zero unselected identities compiled in the build phase.

Binary `/nix/store/sz7rawzyjpixy5yqgad9rlij3gp48bp3-atuin-18.16.1/bin/atuin-nucleo-bench`:

- SHA-256: `365eca105d6872ea3f2e26b66fc341b4a63effb7405a85723fee8d83e278d50f`.
- Result: 0 exact host exceptions; 0 exact unselected exceptions; zero unselected identities compiled in the build phase.

Binary `/nix/store/sz7rawzyjpixy5yqgad9rlij3gp48bp3-atuin-18.16.1/bin/atuin-server`:

- SHA-256: `ad15671064b47e822650edcd0a5b9b330a2aafb20bdb226cab425dd824c355e8`.
- Result: 11 exact host exceptions; 16 exact unselected exceptions; zero unselected identities compiled in the build phase.

## helix

Renewed on 2026-11-23 for `eon-tfrjz` to context
`6d9874a0e927acd202e5a7aade68d70b5cd952f7ad4e3b94683782b275f3c474`
in the single archive variant. Only `context.toolchain.rust` changes (`1.96.1` → `1.100.0`);
restoring `/nix/store/n6l7lf1j0p7wxr3jxdp1lhag5jnv1i5n-rust-default-1.96.1` reproduces
`2232f301…` byte for byte. The binary is unchanged.

- Observation at `/nix/store/8lf2rm764g8lg6iljn6xsjlcmdn8df33-helix-cargo-notices-0`.
- Binary at `/nix/store/z1ly1fb45yn3mgq6yihkl2ax3520mh3v-helix-term/bin/hx`
  with SHA-256 `509554c6bf13fac32e01a1d4143c1ff66b34a142bfea09a0392df9ca7e7aa0f9`.

Historical observation:

- Source: `/nix/store/chwv3cyaalw9d6md279pfqbqayylz2kn-source`.
- Vendor: `/nix/store/q3mbqyl3wxpf5ycaia135sv8gkz37yqa-cargo-vendor-dir`.
- Manifest: `/nix/store/chwv3cyaalw9d6md279pfqbqayylz2kn-source/helix-term/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `helix-term`.
- Observed build flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release --no-default-features --features=git`.

Binary `/nix/store/z1ly1fb45yn3mgq6yihkl2ax3520mh3v-helix-term/bin/hx`:

- SHA-256: `509554c6bf13fac32e01a1d4143c1ff66b34a142bfea09a0392df9ca7e7aa0f9`.
- Result: 6 exact host exceptions; 117 exact unselected exceptions; zero unselected identities compiled in the build phase.

## yazi

Updated on 2026-12-02 for `eon-wprfa` (pin move to Yazi `26.9.1` at
`80a63dd5dda6cf69170129dc92aff8f5b2b6401a`, Rust `1.100.0`) to context
`1f046883de8c56bec77438e03045d0bdbb6bb45314297b18606cb7a0476f9d7f`. Every
excepted identity was verified against `runtime-crates.txt`,
`native-packages.txt`, and the `yazi-26.9.1` Nix build log.

- Observation at `/nix/store/5hfyv3vir34ixj2vmywh1bn2vp3v8vfm-yazi-cargo-notices-26.9.1`.
- Source: `/nix/store/bfwa24wzp5hs18j5d9681lb3rahd0nr6-source`.
- Vendor: `/nix/store/ln0yycyx5jg1l8yirz0r52g542767agm-cargo-vendor-dir`.
- Manifest: `/nix/store/bfwa24wzp5hs18j5d9681lb3rahd0nr6-source/Cargo.toml`.
- Target: `x86_64-unknown-linux-gnu`; roots: `yazi-fm`, `yazi-cli`.
- Observed build flags: `-j 8 --target x86_64-unknown-linux-gnu --offline --profile release -p yazi-fm -p yazi-cli`.
- `yazi-prebuilt 0.1.0` (`2d52c0b8b399aa476bfeff36a6256cffe76eb2a5`): repo ships
  no `LICENSE`; `Cargo.toml` declares `license = "MIT"` (no `authors` field),
  `homepage = "https://github.com/sxyazi/yazi"`, and all 8 commits and crates.io
  publish are by `sxyazi`, matching `${yazi}/LICENSE` (`yazi-syntaxes.nix` covers `built/`).

Binary `/nix/store/v27slslxa6nj0ncz96h7inv4nqhmcz43-yazi-26.9.1/bin/ya`:

- SHA-256: `a803e154eca43231b79cb495a9aff6ef5800219426cf270cbd8e14b581172703`.
- Result: 23 exact host exceptions; 16 exact unselected exceptions; zero unselected identities compiled in the build phase.

Binary `/nix/store/v27slslxa6nj0ncz96h7inv4nqhmcz43-yazi-26.9.1/bin/yazi`:

- SHA-256: `ceeba954ca6e9f160f72efff72c54621f89e79070662c001959b431b2572b2a9`.
- Result: 23 exact host exceptions; 16 exact unselected exceptions; zero unselected identities compiled in the build phase.

## venus-rune-default

For eon-yp6vg.54 over `fa8a84d8`, the archive has one Venus producer whose
`eon-venus` executable uses Rune. The lockfile loses the direct Venus
`accesskit_winit`, `arboard` and `wl-clipboard-rs` edges. Rune retains its
platform clipboard dependencies and its existing fork revision. The Venus
producer carries the Rune root license, the Taffy supplement and the
Blake3 and psm native notices.

The realized Eon, Orbit and Venus Cargo notice reports each supplied the
exact compiled binary, build context, lockfile and Linux normal and
normal/build graphs. An independent `inspect-audit` replay on each binary
reproduced both the graph and observation byte for byte. The existing
exception identities and classifications match the observations. Eon has
9 host-only and 2 unselected packages. Orbit has 6 host-only and 1 unselected
package. Venus has 20 host-only and 10 unselected packages, carried over from
the Rune producer.

| Producer | Realized binary | Graph SHA-256 |
| --- | --- | --- |
| Eon | `/nix/store/7xbbbafdy3xmgmf5ydj2961d2vb72i59-eon-rust-0.1.29/bin/eon` | `2df335e103502b305499e83ef59534a1cda07768378e429f5cef8bd2e05b4d5a` |
| Orbit | `/nix/store/d71yyc1cyjjl8znz28yhj6vdvyp0iih8-eon-orbit-0.1.0/bin/eon-orbit` | `9276047acef0c84301639921acc6a371d62af3444f01acd9d39918f89ebbdc5f` |
| Venus | `/nix/store/m0ip2jnca1b25l4ha7vy9696mgxacy5s-eon-venus-0.1.0/bin/.eon-venus-wrapped` | `37255a6a43733b26de51c209a19740b6ed93172f90e139e788a37fc80df31707` |
