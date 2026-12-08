# Venus crate decisions

Orbit, Venus, Eon and Eon Runtime commit hashes from before 2026-10-14 in this
file identify revisions outside this repository: history, not proof.
Upstream project revisions keep their usual meaning.

`ven-upt.1` records the user-selected thin winit, wgpu, glyphon, and AccessKit
shape. `ven-upt.2` implements it with exact direct versions and features in
`Cargo.toml`. `ven-4sn` adds the minimum native text-clipboard owner.
`ven-consume-terminal-clipboard-writes-zgh` advances the canonical session
consumer to ORBS v3. `ven-native-clipboard-paste-uas` reuses that clipboard
owner for explicit reads. `ven-c87` adds the exact Eon-owned EONW consumer
without a local protocol mirror. `ven-adopt-orbs-v4-without-interaction-expansion-zdc`
advances the same canonical session consumer to ORBS v4.
`ven-render-live-pane-title-cwd-8c7` advances it to ORBS v5 for read-only pane
metadata without another schema or runtime dependency.
`ven-present-tab-directory-picker-a6v` advances the exact Eon consumer to EONW
v3 for one semantic picker action and one authoritative modal endpoint.
`ven-consume-picker-first-eonw-v4-zd1` advances it to EONW v4 so an active
picker-bound tab may have no panes or selected pane.
`ven-shared-popup-surface-ehk` consumes EONW v5's shared popup projection and
exact targeted actions through the same package and single attachment owner.
`ven-venus-kinetic-touchpad-scroll-5sl` advances it to ORBS v7 for bounded
multi-row preview windows and compositor-paced fractional scrolling.
`ven-venus-native-selection-gestures-d3x` advances it to ORBS v10 for
Orbit-routed native left-pointer selection, authoritative completion revisions,
and destination-tagged copy results.
`ven-accept-continuous-output-scrollback-a1s` advances the exact Orbit source
under unchanged ORBS v10 so relative scrolling remains usable during output.
`ven-select-during-live-output-752` advances it again so Orbit-owned selection
remains usable during compatible output and Begin accepts a nonfuture presented
revision, without changing the protocol package or adding a dependency.
`ven-venus-linux-wayland-only-ndj` selects native Linux Wayland and Vulkan as
the sole host and replaces the clipboard adapter's X11 fallback with its
already-locked Wayland data-control owner.

`ven-scrollback-position-ddo` consumes authoritative display-row distance through
ORBF v2 / ORBS v11 using the same dependency-free canonical package.
`ven-scrollback-return-to-live-j8u` advances the same exact package to ORBS v12
for one zero-payload semantic action without a new dependency or adapter.

## Current decisions

### Native hyperlink dispatch

- **Selected shape:** Existing Linux host `gio open -- URI`, invoked with Rust
  `Command`; no new direct crate or Nix package.
- **Owner consequence:** GIO owns desktop handler selection and launch. Venus
  owns its HTTP/HTTPS admission policy and one dispatcher with a ten-second
  deadline. Missing GIO or a handler produces a visible, accessible failure.
  The existing Wayland clipboard owner copies link targets independently.
- **Rejected:** A browser/opener crate, direct portal dependency, custom D-Bus
  plumbing, a URL-discovery crate (Scene's own scanner detects plain-text
  targets under `eon-nlcy`), and `xdg-open` paths that wait for browser
  lifetime.
  Revisit only if a supported Linux desktop cannot dispatch through host GIO.

### Peer-window Quit admission

- **Selected shape:** serde_json 1.0.151, the exact version already pinned by
  Eon and Runtime, parses a fresh `eon window ls --json` response immediately
  before peer Stop (`eon-7cf0y.6`). No new lockfile package or native dependency.
- **Owner consequence:** Runtime owns the inventory and Stop. Venus checks the
  returned ID/generation pairs only for destructive-action admission; EONW
  remains the sole workspace topology and menu-data owner. This approved
  one-shot check does not replace the workspace protocol with CLI polling.
- **Rejected:** Handwritten JSON parsing, another parser, a shell parsing tool,
  and linking Runtime into Venus. Remove this direct dependency when an accepted
  atomic generation-bound CLI Stop replaces the read/Stop check, if no other
  consumer needs it. The separate read and Stop retain a scheduling race.

### Eon workspace protocol consumer

- **Selected shape:** The in-tree path dependency on the dependency-free,
  publish-false, Apache-2.0 `eon-workspace-protocol` 0.1.0 package (EONW v53);
  before consolidation Venus pinned Eon Runtime revision
  `d0a184bb4d45d3e50787f7c17606df652727fb9a`.
- **Status:** Active for internal development
- **Owner consequence:** Eon Runtime owns canonical EONW values and validation.
  The runtime owns session topology, pending tabs, tab launch directories,
  popup lifecycle, selection, targeted actions and endpoint mappings; Eon
  supplies product policy and composition. Venus owns the request worker and
  native projection.
- **Package identity:** The initial transferred codec tree
  `8409c419a3496d6f01eeef65295f5d95b943313e` equals the former Eon source
  `f41a41c9aecc4c436edfa2f394b832aa6d8711ad`, including its manifest and
  v2–v7 exports. No dependency, feature, build script or workspace inheritance
  is added. Later runtime-only changes may retain this exact codec pin when
  complete package/build inputs remain unchanged; version labels alone do not
  prove equality. `eon-runtime-venus-rebind-tbmn` records source acceptance.
  EONW v9 at the selected revision permits absent provider resets in fresh
  and stale quota windows while preserving historical validators and bytes.
  The dependency/build shape stays unchanged; `eon-codexbar-quota-backend-ioqy`
  records its installed native producer and consumer proof.

### Eon process consumer

- **Selected shape:** The in-tree path dependency on the publish-false,
  Apache-2.0 `eon-process` 0.1.0 leaf package (`rustix` and `libc` only; no
  dependencies on other Eon crates), enabled on both Linux and macOS.
- **Status:** Active
- **Owner consequence:** `eon-process` owns bounded child output (Linux
  `nvidia-smi` bar reading), Unix peer-process identity (`peer_pid` and
  `process_info` for VEN-C3 retry pinning in `src/transport.rs`), and shared
  local Unix-socket helpers (`connect_unix_stream` and `bound_io`), keeping
  Venus's transport safe and platform-neutral without pulling `socket2`.
- **Darwin consequence:** Links `eon-process` (already in `venusPackage.src`)
  for `LOCAL_PEERPID`, `proc_pidinfo(PROC_PIDTBSDINFO)`, `SO_NOSIGPIPE`
  nonblocking Unix connect, and post-close `EINVAL` + `POLLHUP` timeout handling.

### Orbit protocol consumer

- **Selected shape:** The in-tree path dependency on the dependency-free,
  publishable but not yet published `eon-orbit-protocol` 0.2.0 package (Rust name
  `orbit_protocol`). It was the publish-false `orbit-protocol` 0.1.0 until
  `eon-9ef7p.4`; before consolidation Venus pinned
  Orbit revision `6bc269c40b18f08b95778939518f77556ba91c67`
- **Status:** Active
- **Owner consequence:** Orbit alone owns ORBS v16, ORBF v3, semantic values, history, its display-row position and absolute return-to-live,
  terminal-versus-host left-pointer routing, selection and completion revisions, typed wheel
  outcomes, signed scroll batches, bounded row-window previews, destination-tagged copied
  text, compatible-live-output gesture preservation, terminal clipboard effects, read-only
  pane metadata, bounds, revision reduction, and the accepted lifecycle contracts. Venus
  keeps no mirror terminal schema or viewport authority; its native host supplies events and
  applies clipboard effects.
  The four-click ladder remains Orbit-owned; this exact refresh preserves
  package tree `d1151ce365f371cd06498c8d65fbcf6831ee0afe`, wire versions,
  package version and dependency capability.

### Native host

- **Selected shape:** Rune ([Rune dependency](#rune-dependency)) on winit
  0.30.13 with Wayland, dynamic Wayland loading, and raw-window-handle 0.6
  only, patched to exact `Yazelix/winit-0.30` commit
  `21ff1ca4d98d36bfa5284c6b612bc69a346bba47` (branch `eon-rune-winit-a047e571-ime`)
- **Status:** Active on native Linux Wayland
- **Owner consequence:** The Rune host owns window and event-loop lifecycle, native input and IME
  collection, compositor blur protocol selection, resize, surface recovery, socket
  scheduling, and bounded client failure UX. X11 and Xwayland compatibility are unsupported.
  The Wayland backend keeps each precision scroll axis active until it stops
  and clears both on pointer focus departure. Venus owns scroll momentum.
  Replace the patch with the first accepted stable winit containing the
  background-effect backport, marked-text source-transition correction,
  the Wayland precision scroll fix, and the Rune APIs below (macOS IME,
  Wayland wake and frame, macOS launch, `wayland_wm_state` and
  `reap_closed_wayland_windows`, and the xkb lock, AltGraph, Hyper and
  Meta modifiers). A winit without them breaks Venus's Rune build. It must
  also keep the Wayland seat text input across capability changes (Rune
  `de1da2cfc`, upstream `f0a83481c`, which v0.30.x lacks); a winit without
  it builds but loses IME after the last pointer or touch device is removed.
- **Rune APIs:** `c7b36f8a` (eon-yp6vg.47, pinned by eon-yp6vg.57)
  descends from the Wayland precision scroll commit `c1dacc9d` and adds only
  opt-in APIs that Rune calls: macOS IME clauses and reconversion, Wayland
  wake on display reads and client-side frame queries, and macOS launch
  hooks. Venus code calls none of them and reaches them only through Rune.
  For the earlier winit host, which called none of them, two things differ
  on the macOS default path from `c1dacc9d`: `validAttributesForMarkedText`
  advertises `NSUnderline` and `NSMarkedClauseSegment`, and `setMarkedText:`
  reads the marked text's clauses (`marked_clauses`) into the `CLAUSES`
  thread-local, which that host never read. By the source, its
  `Ime::Preedit` and `Ime::Commit` payloads stay unchanged. The hosted Rune
  harness (`eon-yp6vg.58`) and lifecycle (`eon-mac-launch-kz4p.66`) receipts
  cover their recorded native checks. Physical input and IME proof remain
  under `eon-mac-launch-kz4p.67`. A later pin keeps
  `c7b36f8a` in its ancestry (`git merge-base --is-ancestor`) and repeats the split-axis
  and compact-frame scroll regressions.
- **Wayland backports for Rune `59471bc8e`:** `f49b5985` (eon-yp6vg.73) is
  `c7b36f8a` plus four Wayland-only commits from Rune's vendored winit, each
  naming its Rune source: the WM state from the latest configure
  (`WindowExtWayland::wayland_wm_state`, #2283), `current_monitor` skipping
  outputs the compositor removed and waking on output changes (#2409), one
  monitor entry per output (#2634), and
  `ActiveEventLoopExtWayland::reap_closed_wayland_windows` (#2739). The
  earlier winit host called none of the new APIs but ran six changed paths:
  1. A configure that changes only the decoration mode or the WM
     capabilities counts as a resize. Venus drops the same-size `Resized`
     once initial scale admission is done and the renderer metrics still
     match.
  2. A window on an output the compositor removed without
     `wl_surface.leave` no longer reports it as its monitor, which Venus
     reads for startup scale admission.
  3. Entering or leaving an output wakes the loop (`AboutToWait`) even
     without a resize.
  4. `run_on_demand` (behind `run_app`) reaps windows the application
     dropped before its final roundtrip. Venus keeps its window until
     `run_app` returns, so there is nothing to reap.
  5. Wayland `WindowId`s come from a per-loop counter instead of the
     `wl_surface` proxy address. All 15 former address sites (keyboard,
     pointer, touch, text input, state, window) look the surface up and
     skip one with no live window.
  6. A text-input `done` takes its pending commit and preedit before the
     window lookup, so a batch for a reaped window is dropped instead of
     reaching the next one. Event order for a live window is unchanged.

  Evidence for `f49b5985` is in the eon-yp6vg.73 proof record: winit's
  26 Wayland tests, including the split-axis and compact-frame scroll
  regressions; `git merge-base --is-ancestor c7b36f8a f49b5985`; and, on
  the Eon candidate tree, the native Sway tests, Tier 1 and
  `rune_recovery_native`.
- **Backports for Rune `a047e5711b0e`:** `11ebb0da` (eon-yp6vg.94) is
  `f49b5985` plus four commits from Rune's vendored winit, each naming its
  Rune source. Rune reads every new API unconditionally, so a winit without
  them does not compile it:
  1. xkb reports Caps Lock, Num Lock, Scroll Lock and AltGraph in
     `ModifiersState` (#3177).
  2. xkb reports Hyper and XKB Meta apart from Super and Alt (#2852,
     #3196).
  3. xkb probes virtual modifiers forward for libxkbcommon older than 1.8
     (#3414, #3435).
  4. macOS reports whether the current event is an accepted first mouse
     (`current_event_is_first_mouse`, #3543, #3602). `acceptsFirstMouse:`
     is unchanged.

  Venus on Wayland sees one change, from commit 2: `Meta_L` and
  `Meta_R` report `NamedKey::Meta`, and Alt and Super come from disjoint
  resolved masks, so Hyper or Meta on Mod3, or on Mod4 where that bit has no
  Super mapping, no longer sets Super. Layouts that share Mod1 and Mod4 the
  usual way keep their old modifiers.
  Rune's other vendored-winit changes are not backported: Windows and X11
  fixes, macOS IME and inactive-launch work, Wayland pointer warp and pinch,
  and Wayland key repeat scoped to live focused windows. Venus calls none of
  their APIs.
- **Wayland text input across seat changes:** `21ff1ca4` (eon-yp6vg.85) is
  `11ebb0da` plus one Wayland-only commit from Rune's vendored winit
  (`de1da2cfc`, anomalyco/rune#2746); upstream winit has the same fix on
  master only (`f0a83481c`, #4747). Removing the last pointer or touch
  device no longer destroys the seat's `zwp_text_input_v3`, so IME preedit
  and commit keep reaching the focused window; the text input is detached
  from every window and destroyed only with its seat. The eon-bench `events`
  fixture `seat-capability` checks it on headless Sway; a later pin reruns
  `eon-bench events --only seat-capability`, which must pass. Its red
  baseline is `11ebb0da` (edge `85eb88ef`).

### GPU and text

- **Selected shape:** wgpu 30.0.1 with WGSL shaders and only the Vulkan backend
  (Metal on macOS) for rendering; glyphon 0.12.0 with its cosmic-text 0.19.0
  re-export; pollster 1.0.1 for bounded initialization. Venus names wgpu only as
  `rune::wgpu`, so Rune's dependency selects its version and backends. wgpu's
  `noop` backend is compiled only into test builds, through Rune's
  `test-gpu-noop` feature on the dev-dependency, for the headless tests.
- **Status:** Active on Linux/Vulkan
- **Owner consequence:** Venus owns a small rectangle/decorations pipeline and a
  textured-quad pipeline for terminal images (VEN-C31), which draws each terminal's images
  between its cell backgrounds and its foreground and creates image textures inside wgpu
  error scopes. Glyphon owns shaping, fallback, clipping, raster cache, atlas, and text
  preparation. None sees transport or terminal state. Venus can prepare and
  draw on a host's device/queue without owning its presentation or device-loss
  callbacks; standalone rendering uses the same path.
- **Version policy:** Rune requires wgpu `~30.0.1`, and the lock holds wgpu,
  wgpu-core and wgpu-hal 30.0.1 on both native targets (eon-yp6vg.7.12;
  wgpu-hal is Rune's vendored copy through the root patch below), alongside
  wgpu-types, wgpu-naga-bridge, naga and naga-types 30.0.0. Keep those versions
  until a reviewed GPU update repeats the affected native proof. Upstream's
  30.0.1 patch release changes wgpu-core's package metadata, and its wgpu-hal
  removes the Vulkan image acquire fence on non-Windows targets and resolves
  Metal color-space symbols at runtime through the already locked libloading
  0.8.9. That edge enters the Apple Silicon Venus graph. That release leaves
  the noop backend and device-loss code unchanged; Rune's root patch below
  adds the Vulkan and Metal device-loss changes. The lock keeps wasm-only js-sys/web-sys at 0.3.105, wasm-bindgen and
  its macro, macro-support and shared crates at 0.2.128, and
  wasm-bindgen-futures at 0.4.78. Neither native target builds those seven
  crates. The selected native backends and the cfg_aliases 0.2.2 build
  dependency stay unchanged.
  [wgpu 30.0.1 release notes](https://github.com/gfx-rs/wgpu/releases/tag/v30.0.1)
- **Shared storage:** HarfRust, wgpu and the Linux Wayland stack reach
  smallvec 1.16.2 through the workspace lock (eon-yp6vg.7.13). This is
  the selected minimum for Rune's Parley and Fontique 0.12.0.
  Smallvec owns inline storage and heap spill under MIT OR Apache-2.0.
  Advance it through a reviewed lock update and repeat the affected
  rendering proof. Cargo drops the entry when its last consumer goes.

### Ordered startup font fallback

- **Selected:** direct `unicode-script = "=0.5.8"`, already present through
  cosmic-text 0.19.0; approved for `VEN-C19`.
- **Capability:** name `Script` in cosmic-text's public `Fallback` trait. The
  selected shaper keeps family matching, cluster shaping and platform fallback.
  Neither glyphon nor cosmic-text re-exports this required type.
- **Cost:** one dependency edge; no new package, version, feature, native/build
  dependency or Nix input. MIT OR Apache-2.0. About 40 lines of provider glue
  prepend the bounded startup list; no separate font resolver is introduced.
- **Rejected:** stdlib/fontdb alone cannot own cluster-aware fallback;
  fontconfig does not control cosmic-text's subsequent iterator; a local
  per-character resolver duplicates shaping policy. No additional text stack.
- **Lifetime:** the API requires static family names. At most nine startup
  names remain allocated for the process; live reload is outside this contract.
- **Maintenance:** align the exact type version with cosmic-text. Remove this
  edge/provider when upstream re-exports `Script` or offers ordered runtime
  lists. No new Wayland, IME, accessibility or browser owner is introduced.
- **Check:** a controlled font database reverses the actual selected glyph
  font ID with fallback order, including regular-only symbols under bold text.

### Accessibility

- **Selected shape:** AccessKit 0.25.2 through Rune's `accessibility` feature
  with the Unix async-io adapter. The earlier direct Winit host through
  `v0.1.29` uses `accesskit_winit` 0.34.2.
- **Status:** Active
- **Owner consequence:** Venus derives names, chrome actions, links and status
  notices from its presented state and Rune projects them through one native
  tree. The Scene retains terminal text, caret and selection data. VEN-C1
  records the native terminal reading gap. The Linux adapter exposes standard
  Click actions, so Open and Copy use distinct nodes.

The Linux cache-signal correction ships in accesskit_unix 0.24.1 (upstream
`bffadac`, AccessKit PR #819). Its signal helper wraps each cache structure as
one D-Bus argument, preserving the libatspi cache contract. All AccessKit
packages come from crates.io at exact versions; the Git source and its Nix
fixed-output hash are gone. `ven-resolve-reader-focus-after-return-to-live-lmt`
owns the Orca return-to-live proof.
Venus's tests use the pinned `accesskit_consumer` as
a dev-dependency, so they feed tree updates through the same validation the
adapters apply.

### Native text clipboard

- **Selected shape:** Venus's clipboard worker (`venus/src/application/clipboard.rs`)
  uses wl-clipboard-rs 0.9.3 on Linux and target-only arboard 3.6.1 on macOS
  with default features disabled. Both packages already exist in the lock.
  Venus owns native clipboard I/O (`eon-yk31b.4.1`).
- **Status:** Active on native Linux Wayland and in the Apple Silicon macOS
  preview. VEN-C16 records partial native proof for the earlier host.
- **Owner consequence:** Venus reads ordinary clipboard text once after an
  explicit paste shortcut and writes bounded canonical `CopiedText` and
  `ClipboardWrite` effects. Linux uses Wayland data-control. macOS maps every
  destination to the general pasteboard. Orbit owns paste encoding and terminal
  text. Native unavailability is a bounded visible failure.
  One lazily started worker handles requests in order without blocking the UI.
  A Wayland read admits only plain text, reads at most the limit plus one byte,
  and gives a stalled transfer up to 5 s. Venus uses no window data-device
  fallback.

The ORBF v2 / ORBS v11 advance keeps one direct package with no transitive, native, build,
feature, or Nix change. Orbit's canonical codec owns bounded metadata values,
read-only observation, scroll preview windows, and routed left-pointer values;
Venus consumes them without a backport, dual decoder, or adapter. Replacement
remains one exact pin plus exhaustive consumer matches.
Orbit's project-owned source is Apache-2.0 under its root license. This
dependency decision does not establish public-distribution proof.

### Local time zone

- **Selected shape:** jiff 0.2.38 with default features disabled and `std`,
  `tz-system` and `tzdb-zoneinfo` enabled (`eon-igae.4`, the Eon Bar clock in
  [PRESENTATION.md](PRESENTATION.md#eon-bar)). Linux and
  macOS compile only jiff and jiff-core. The lockfile also lists jiff-static,
  behind a `cfg(any())` gate that never builds, and defmt, an optional
  dependency left disabled. Unlicense or MIT.
- **Owner consequence:** jiff resolves the system zone from `TZ`, then
  `/etc/localtime` (by symlink name through the zoneinfo database, else its
  TZif bytes), and rechecks it after five minutes. Venus asks for the zone
  without a fallback, so an unknown zone shows no clock rather than UTC.
- **Rejected:** libc `localtime_r`, because Venus keeps unsafe code to its
  macOS CPU and memory readings; chrono's `Local`, which adds iana-time-zone
  and its own parser for the same job; and the time crate, which refuses local
  offsets in multithreaded Unix processes. Remove jiff if Venus drops the
  clock or the native host gains a safe local time source.

### macOS CPU and memory readings

- **Selected shape:** target-only libc 0.2.189 on macOS, the workspace's exact
  pin, already in Venus's macOS build through core-foundation, so the lock
  gains one edge and no package (`eon-mac-launch-kz4p.3`, the Eon Bar CPU and
  RAM labels in [PRESENTATION.md](PRESENTATION.md#eon-bar)).
- **Owner consequence:** Venus's manifest denies unsafe code for every target
  instead of forbidding it. Six functions of the macOS-only `host` module in
  `src/system.rs` allow it, each with its own attribute (`port`, `cpu_load`,
  `cpu_name`, `load_average`, `per_cpu_load`, `memory`), so a new function there
  does not inherit the allowance. Their eight unsafe blocks cover the host port
  taken once per process, `host_statistics`, `sysctlbyname` for the CPU name,
  `getloadavg`, `host_processor_info` with its borrowed slice and release, and
  `host_statistics64` into an explicitly initialized `vm_statistics64`, each
  with a safety note. The page size comes from rustix's safe `page_size` and the
  physical memory from `NSProcessInfo`, with no unsafe code. Venus tests hold no
  unsafe code. [docs/UNSAFE.md](../../docs/UNSAFE.md) registers the file and
  its allowances. Their results feed the same pure, Linux-tested arithmetic.
  The binary and integration-test roots forbid unsafe code. libc marks its
  Mach calls deprecated in favour of mach2; `port` and `per_cpu_load` allow
  that warning.
- **Rejected:** mach2, a new package whose calls are just as unsafe;
  spawning `vm_stat`, `sysctl` or `top` every 2 seconds, since macOS has no
  cheap command for cumulative CPU ticks; and sysinfo, a second owner for
  readings Venus already parses.
- **Exit:** `eon-b4vh` tracks removing the unsafe code. Remove it when a safe
  standard-library or existing-dependency API covers these readings; if libc
  drops `mach_host_self`, move to mach2 through the dependency gate.

### Disk use reading

- **Selected shape:** direct `rustix = "=1.1.4"` with default features
  disabled and `fs` and `std` enabled (and `event`, below), the exact version
  already in the lock,
  declared for Linux and macOS only (`eon-d7itl`, the Eon Bar disk chip in
  [PRESENTATION.md](PRESENTATION.md#eon-bar)). Approved by Lucca 2026-10-31
  (relayed by eon-overseer). The lock gains one edge and no package or version.
  On Linux rustix 1.1.4 is already in Venus's build through async-io,
  async-process, async-signal, polling (which calloop reaches it through),
  wayland-backend, wayland-client, wayland-cursor, wl-clipboard-rs and zbus, so
  nothing more compiles; on macOS it and errno, both already locked, enter
  Venus's build. `std` lets `statvfs` take a `&Path`.
  MIT OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception.
- **Capability:** a safe `statvfs` for the disk chip on Linux and macOS: the
  filesystem's fragment size and its total, free and unprivileged-available
  block counts. Venus relies only on rustix's documented `fs::statvfs`
  returning its own `StatVfs` with `u64` counts on both backends. Its result
  feeds pure, tested arithmetic (`DiskUse::of`) that computes use as GNU df
  does, used over used plus available, rounded up, and rejects empty or
  overflowing readings; std's `MetadataExt::dev` finds the mount point. Venus
  adds no unsafe code. Other platforms have no reading.
- **Rejected:** the standard library, which has no `statvfs`; libc's unsafe
  `statvfs`, since Venus is removing its unsafe code under `eon-b4vh`; the nix
  crate, a new package for the same call; spawning `df` or `stat -f` every
  reading, a process per reading with a fragile output format; and sysinfo, a
  second owner for readings Venus already takes.
- **Exit:** replacing it costs one call site in `src/system.rs`. Remove the
  edge if Venus drops the disk chip or the standard library gains `statvfs`;
  follow the version the rest of the lock resolves, through the dependency
  gate.

### macOS application menu

- **Selected shape:** target-only macOS `objc2 = "0.6.4"`, `objc2-app-kit =
  "=0.3.2"` (default features disabled; `std`, `NSApplication`, `NSMenu`,
  `NSMenuItem`, `NSResponder`) and `objc2-foundation = "=0.3.2"` (default
  features disabled; `std`, `NSArray`, `NSEnumerator`, `NSString`)
  (`eon-7cf0y.15`, Command+Q under VEN-C8). Approved 2026-11-06 under Lucca's
  standing approval rule, relayed by eon-overseer. Venus also reaches these
  crates through arboard on macOS. objc2 and objc2-app-kit are MIT, and
  objc2-foundation is Zlib OR Apache-2.0 OR MIT.
- **Capability:** the earlier direct Winit host clears the `terminate:` item's
  key equivalent after Winit builds its default menu. The current Rune host
  keeps the AppKit menu and clears the key again after Rune's menus settle, as
  described under [Rune dependency](#rune-dependency).
- **Rejected for the earlier host:** winit's own objc2-app-kit 0.2.2 with
  unsafe menu calls, `with_default_menu(false)` which drops the whole app
  menu (About, Services, Hide, Show All), `applicationShouldTerminate:`
  interception which also catches Dock Quit and logout and needs runtime
  class changes, and raw libobjc calls
  through libc.
- **Version policy:** the workspace lock selects objc2 0.6.5 for Venus
  and mac-proof (eon-yp6vg.7.13), meeting Rune's Fontique 0.12.0
  minimum. Objc2 0.6.5 corrects retention of autoreleased Objective-C
  results. mac-proof pins it exactly. Venus's compatible range is an
  approved exception to the exact manifest pin in
  [Verification](../../docs/AGENT-RULES.md#verification), as approved by Lucca
  for `eon-1cyzr` on 2026-11-11 (relayed through eon-desk: "i agree").
  Advance the locked release through a reviewed update with native proof.
- **Exit:** reassess the AppKit bindings when Rune can reserve Command+Q while
  keeping its standard Quit item, or when arboard moves to another generation
  of the bindings.

### Subscription readiness

- **Selected shape:** the `event` feature of the rustix edge above
  (`eon-61efs.1`); no package, version or lock change. On Linux the crates
  listed above already build rustix with it.
- **Capability:** `event::poll` waits until Venus's EON-C39 subscription is
  readable without holding the lock under which Venus reads it, so the window
  can read the same socket before it applies an Orbit frame. Venus adds no
  unsafe code.
- **Rejected:** a blocking read outside the lock, which can hold bytes the
  window cannot see; a short read timeout under the lock, which stalls the
  window; libc's unsafe `poll`; and polling the socket on a timer.
- **Exit:** one call site in `src/transport.rs`. Drop the feature if the
  standard library gains a readiness wait or peek on `UnixStream`.

### Rune dependency

- **Selected shape:** a required `rune` Git dependency (`eon-yp6vg.7.6`), with
  `default-features = false` and `features = ["accessibility"]`. Rune is
  Venus's only native host (eon-yp6vg.54): the `eon-venus` package and its
  tests build it on Linux and Apple Silicon macOS.
  Hosted [mac-proof run 47803831619](https://github.com/Yazelix/eon/actions/runs/47803831619)
  on `2e6a9345` records the `window-lifecycle` stage at its observed scope.
  Releases through `v0.1.29` use the earlier direct Winit host. That tag also
  carries Rune at `c22cc2d4` behind the non-default `candidate-rune` feature.
  Releases through `v0.1.28` have no Rune feature.
  `gpu-recovery-proof` enables the isolated native fault-injection harness.
- **Source:** `https://github.com/Yazelix/eon-rune` at
  `156ec07c4945fe575635c0c9fe0e28a6e0dd722c` (tree
  `9db3abccc9ab062d9703abf27983180dc8dc535a`, protected branch
  `eon-pin-yk31b-4-2`): built from the 12-commit rebase onto upstream
  `anomalyco/rune` `d7e116763c93` (`032183c3`, `eon-yk31b.4.3`) by dropping
  three fork-only test harnesses (`#3` Wayland close witness, `#6` `rune-ref`
  qualification, `#17` `fork-sync/`), keeping `#1` (`test-shards`, because
  unsharded `rune --lib` tests exceed the 8 GiB local cap) and `#18` (18-line
  Wayland test-exit teardown), and adding a fourth test-only commit
  (`156ec07c4`) that restores Wayland first-show assertions in
  `overlay_gpu_lifecycle.rs` (`eon-yk31b.4.2`; 7 kept functional patches plus
  `#1`, `#18`, and `156ec07c4`, net `-17,955` lines with zero production diff).
  Each fork patch was re-applied, reduced or dropped where an
  upstream change covers it. Upstream supplies the macOS Quit request and
  reply mechanism (`on_quit_request` and `QuitResponse` from #2310,
  `QuitReason` from #2926). Venus keeps the VEN-C8 policy: it decides when to
  prompt, detach or quit. Venus answers `on_quit_request` with VEN-C8's close
  request, deferring unless it is already exiting, and handles `on_reopen` by
  focusing a shown window through `WindowHandle::focus` and leaving a hidden
  or minimized one to Rune's default (eon-mac-launch-kz4p.59). It takes
  Command+Q off AppKit's Quit item once AppKit runs and again after a
  post-running `UserEvent` → `RedrawRequested` → `UserEvent` turn handoff
  across `AboutToWait`, after Rune's standard menus settle from a Launch
  Services launch. `mac-proof`'s `window-lifecycle` step drives Venus-level
  macOS Quit. Upstream also owns window geometry reports (#2170), skips
  present on a lost device (#2401), and orders the macOS launch without
  pre-AppKit threads (#3098, #3052), which replaces the fork's three eon-octk1
  and eon-9ekh7 launch patches. Upstream's atlas uploads keep explicit dirty
  rows (#4083), and a Wayland window recovers from GPU loss during present
  (#4084), which replaces eon-yp6vg.83's patch. Upstream #2188 keeps X11
  optional. In Rune's own clipboard implementation, #3219 bounds the Wayland
  data-control pipe with a 2 s deadline and its window data-device fallback
  with a 1.5 s deadline. Venus uses its [own clipboard worker](#native-text-clipboard)
  with a 5 s Wayland read deadline and no window fallback.
  Upstream #4144 puts Adwaita
  client-side frames behind the default `wayland-csd-frame` feature, which
  Venus leaves off, replacing the fork's no-Adwaita patch.
  `rune-text` keeps the eon-91hs6 fast paths: panic-safe zero-alloc `lend` /
  `with_text` / `new_local`, font-table-proven printable-ASCII
  `AsciiLine::max_width`, the cold-glyph path and invalidated fallback
  coverage caching, re-ported onto upstream's skrifa text stack, plus
  `rune::Runtime` lending `rt.text` across user, transaction and focus
  callbacks. Measuring them against upstream's own text work (#4070) is
  owed. The fork no longer carries Linux Vulkan allocation hints: Venus sets
  `GpuMemoryPolicy::Manual` with 16..64 MiB blocks on Linux through
  upstream's `App::gpu_memory_policy` (#4071), the value the fork used, and
  macOS keeps Rune's default. Layer targets follow upstream's bucket reuse
  (#3072). Venus's tests enable Rune's `text-compare` feature for
  `text::pixel_compare` and `test-gpu-noop` for wgpu's `noop` device.
  The AccessKit projection supports opt-in clip viewports, read-only scroll
  metadata, and explicit selection and expansion state (eon-yp6vg.79).
  Venus reads GPU loss from upstream's `Frame::gpu_handle()`
  (`GpuHandle::is_lost`, true once the device is lost or released), and
  upstream #4135 wakes an idle `GpuLossPolicy::Recover` window when its
  device is lost; together they replace the fork's `Frame::device_loss()`
  patch (eon-yp6vg.74).
  Views can mount native accessibility proxies while an assistive client is
  active and delegate Click and Focus through Rune (eon-yp6vg.81).
  Darwin's native Metal recovery proof uses the post-landing `mac-proof`
  `appkit-events-recovery:rune` scenario.
  `WindowHandle::request_attention` (eon-yp6vg.78) is the attention-only
  request Venus sends for Present (VEN-C14). Rune makes no focus, raise or
  restore call for it, and on Wayland the compositor decides its effect.
  Upstream `d7e116763c93` has no attention-only request. Upstream #4154's
  later `WindowHandle::flash` is the candidate replacement at the next
  rebase, after VEN-C14 native proof.
  Venus uses the `rune` facade for the compositor, input and window lifecycle.
  It pulls 12 split or vendored Rune crates (`rune-core`, `rune-edit`,
  `rune-gpu`, `rune-image`, `rune-justify`, `rune-media`, `rune-motion`,
  `rune-spell`, `rune-staging`, `rune-taffy`, `rune-text`, and
  `rune-tiny-skia-path`) plus root-patched `parley_engine` and `wgpu-hal`
  from that same source. The rebase retains the typed `FrameEncoded::skipped()`
  reasons (`Covered`, `Timeout`, and `Surface`) that Venus handles in
  eon-yp6vg.7.10. Upstream #4147 later adds the same reasons with a
  different mapping for CPU frames and pacing, so the next rebase checks it
  against Venus before dropping the patch. Rune's
  `rune-tiny-skia-path` has a distinct Cargo name at this pin, so the old
  vendoring collision with the registry's `tiny-skia-path` no longer applies.
- **Features:** `accessibility` is on, because the chrome needs it.
  Off:
  - `embedded-fonts`: Venus registers its own packaged fonts.
  - `dbus`, `hunspell` and `svg`: no Venus surface uses them.
  - `x11`: Eon uses native Wayland on Linux. Rune keeps X11 in its own defaults.
  - `metal-backend` and `ogg-audio`: refused.
  - `tooling`: debug builds keep upstream's tooling paths.
  - `frame-profile`: frame proofs opt in (eon-yp6vg.7.8).
  - `wayland-csd-frame`: upstream's Adwaita client-side frames (#4144); Eon
    draws its own window chrome.
- **Root patch:** `parley_engine` and `wgpu-hal` from the same rev in the root
  `[patch.crates-io]`. Venus reaches both through Rune, and Cargo ignores a
  dependency's own `[patch]`. Registry `parley_engine 0.12.0` lacks
  `rune-text`'s `line-dictionaries`. Rune's `wgpu-hal` is the published 30.0.1
  with an unchanged manifest and `vendor/wgpu-hal.patch`; Rune calls its
  added APIs where present and falls back on registry wgpu-hal
  (eon-yp6vg.95). Both patches move with the pin. The fork's workspace
  patches have these dispositions:

  | Rune patch | Changes | Disposition here |
  | --- | --- | --- |
  | `parley_engine` | UAX #9 L1, shaping reuse; needed to resolve | root patch, same Git rev |
  | `wgpu-hal` | Vulkan: swapchain semaphores no longer panic when a texture is still acquired after submit-time device loss; Linux direct loading of the compositor's ICD only (`VK_LUNARG_direct_driver_loading`) when Rune identifies that driver and accepts the direct-driver instance, so a hybrid laptop need not load every driver (otherwise Rune falls back to unrestricted Vulkan discovery); command-pool trim that returns NVIDIA's peak host memory (gfx-rs/wgpu#10880); `VK_KHR_incremental_present` partial presents; optional `VK_EXT_queue_family_foreign`. Metal: any failed command buffer of a fence-tracked submission loses the device (gfx-rs/wgpu#10875), and that failed work never reads as finished; the separate present command buffer commits without that handler. Also DXGI/DX12 and GLES changes | root patch, same Git rev (eon-yp6vg.95). Linux selects `vulkan`, Darwin `metal`; the DX12 and GLES changes compile on neither. Native NVIDIA and Metal recovery proof is the post-landing `mac-proof` and NVIDIA soak |
  | `naga` | pipeline-constant scope fix | not applied: keep the registry release |
  | `sctk-adwaita` | frame corners and early settings read | not selected in the CSD-free graph |
  | `accesskit_atspi_common` | AT-SPI item roles | not applied: keep the registry release |
  | `accesskit_windows` | Windows only | not applied |
  | `winit` | Windows taskbar and placement; macOS IME APIs (`set_ime_text`, `take_ime_clauses`, `take_ime_replacement`); Wayland finger and continuous scroll gain ×12; Wayland WM state, output filtering, monitor dedupe and closed-window reaping; xkb lock, AltGraph, Hyper and Meta modifiers; macOS first-mouse query; Wayland key repeat for live focused windows; macOS keys after an IME commit (#2763); Wayland text input across seat changes (#2746); macOS swipe buttons | IME APIs, the four Wayland backports, the xkb modifiers, the first-mouse query and #2746 applied: root winit `21ff1ca4` (eon-yp6vg.47/.57/.73/.94/.85) has them; #2746's proof is eon-yp6vg.85's close record. Key repeat not applied yet: it changes Venus input. #2763 not applied: it changes Venus input and needs its own IME proof (eon-yp6vg.84). Swipe buttons not applied (a product decision). Taskbar and placement not applied (Windows only). Scroll gain not applied: root winit `21ff1ca4` lacks it. The root winit decision is eon-yp6vg.7.2's |
  | `accesskit_macos` | `AXHeading`, a main-thread borrow panic guard, text runs past 64 KiB | Registry `accesskit_macos 0.27.2` remains selected. The hosted probe (`eon-yp6vg.58`) and registry adapter do not establish `AXHeading` roles or text runs past 64 KiB. Those checks and physical VoiceOver acceptance remain open under `eon-mac-launch-kz4p.67`. |

  `rune-tiny-skia-path` is vendored from the same rev and carries its own
  BSD-3-Clause license.
- **Lock:** Rune's source packages add the `stacker`/`psm`
  chain, with `ar_archive_writer`/`object` as host build dependencies. Existing shared
  package versions and checksums are preserved. The lock retains unselected
  X11 packages through target-specific dependencies, and since the eon-yp6vg.73 rebase
  Rune's Android, Windows and Emscripten ones (`accesskit_android`, wgpu's
  GLES backend with `glow` and `khronos-egl`, `windows-registry`,
  `wgpu-core-deps-emscripten`), which no Eon target selects.
- **Versions:** in the original 7.6 pin, each added crates.io package
  was set to the version in Rune's own lock, the versions eon-yp6vg.46
  qualified. The minimal resolution chose `image 0.25.9` for the workspace's
  lowest declared Rust (1.85), and it lacks the `LoopCount` API that Rune
  calls. In that initial 7.6 pin, the resolver kept 15 crates newer than
  Rune's lock at semver-compatible versions (by `156ec07c`, Rune's lock
  already matches `icu_locale_core`, `icu_provider`, `tinystr`, `yoke`,
  `zerovec`, and `zerovec-derive`):
  - `icu_collections`, `icu_locale_core`, `icu_locale_fallback`,
    `icu_locale_fallback_data`, `icu_normalizer`, `icu_normalizer_data`,
    `icu_properties`, `icu_properties_data`, `icu_segmenter` and
    `icu_segmenter_data`: 2.4.0, where Rune had 2.3.0;
  - `icu_provider`: 2.4.0, where Rune had 2.3.1;
  - `tinystr` 0.8.5, `yoke` 0.8.4, `zerovec` 0.11.9 and `zerovec-derive`
    0.11.7.
- **Nix:** `workspaceCargoLock.outputHashes` pins the Rune Git source once
  for all crates from that revision, including the patched `parley_engine` and
  `wgpu-hal`. The entry follows the resolved `rune`
  version reported by `importCargoLock`.
- **Licenses:** Rune uses MIT. The cutover adds `stacker 0.1.25` and
  `psm 0.1.31` (MIT OR Apache-2.0), `object 0.37.3` (Apache-2.0 OR MIT)
  and `ar_archive_writer 0.5.1` (Apache-2.0 WITH LLVM-exception). The last
  two are host build dependencies. `rune-tiny-skia-path` and Rune's 11
  embedded Chromium Linux pan cursor PNGs use BSD-3-Clause (attributed in
  `venus/THIRD_PARTY_NOTICES.md` and `nix/notices/inputs.nix`).
  The original 83 packages added in 7.6 had these licenses:

  | Licenses | Count |
  | --- | ---: |
  | Unicode-3.0 (ICU4X) | 22 |
  | MIT | 16 |
  | MIT and Apache-2.0 combinations | 24 |
  | Zlib, MIT and Apache-2.0 combinations | 10 |
  | BSD-3-Clause or BSD-2-Clause, alone or combined | 4 |
  | Unlicense OR MIT | 2 |
  | CC0-1.0 combinations | 2 |
  | 0BSD combination | 1 |
  | Zlib | 1 |
  | MPL-2.0 | 1 |

  The one MPL-2.0 package in that 7.6 set, `spellbook 0.4.2`, was a
  wasm32-only Rune dependency and was dropped from `Cargo.lock` in
  `eon-yp6vg.73` (zero MPL-2.0 crates remain locked for Rune).
- **Rust version:** the highest declared `rust-version` among the added
  packages is 1.88 (the parley family and `image 0.25.10`). Rune declares
  none. The workspace builds Venus with Rust 1.100.0, including its clippy
  and tests. The fork's own locked builds and
  overlay tests use its pinned Rust 1.99.1. The fork's native Apple Silicon
  qualification used the same toolchain with defaults off and accessibility
  on. It exercised all three hidden acquisition arms with injected misses and
  observed a subsequent hidden draw for each.
  [Native Rune qualification](https://github.com/Yazelix/eon/actions/runs/45128427810).
- **Graph** (unique packages, normal/build edges, measured when Rune was
  still optional): 217 without Rune and 295 with it on Linux, 133 and 219 on
  Apple Silicon. Linux uses Wayland/Vulkan. Apple Silicon uses AppKit with
  wgpu Metal and the published AccessKit dependency.
- **Graph guard:** `venus-rune-graph` checks Venus's locked vendor graph per
  platform. It rejects X11 packages and features, `accesskit_winit`, Linux
  arboard, the Rune defaults that enable unused subsystems, and Adwaita CSD.
  It requires one identity each for Rune, winit and dpi, with winit and dpi
  from Eon's root winit pin. On Linux `eon-venus` requires `WAYLAND_DISPLAY`
  or `WAYLAND_SOCKET`.
  Related work:
  - `eon-yp6vg.58` records automated Apple Silicon qualification. Physical
    VoiceOver observations stay under `eon-mac-launch-kz4p.67`.
  - Native input goes through Rune's raw winit event hook into Venus's input
    policy. Venus keeps root winit's unscaled Wayland finger and continuous
    axis deltas, as the earlier winit host did. Rune's vendored winit
    applies a 12× gain to those sources.
  - Venus's Rune host binds native events and caret directly. It caps queued
    effects on Venus's [clipboard worker](#native-text-clipboard) so an
    outstanding native paste cannot grow the worker queue indefinitely.
- **Version policy:** the pin moves only by a reviewed fork commit on a
  protected branch. Each move updates the `rev` in both manifests and the
  Nix hash, and repeats the lock alignment and the checks above. Every Rune
  pin bump also proves the native window hook's key dispatch on Linux x86_64
  (private headless Sway with lavapipe from `.#bench`) from a clean candidate
  checkout:

  ```sh
  set -euo pipefail
  test -z "$(git status --porcelain)"
  EON="$(nix build --no-link --print-out-paths .#default)/bin/eon"
  BENCH="$(nix build --no-link --print-out-paths .#bench)/bin/eon-bench"
  REV="$(git rev-parse HEAD)"
  TREE="$(git rev-parse 'HEAD^{tree}')"
  OUT_DIR="$(mktemp -d)/events"
  timeout 240s "$BENCH" events --only key-dispatch \
    --eon "edge=$EON" --revision "edge=$REV" --candidate-tree "edge=$TREE" \
    --source-tree "$TREE" --renderer lavapipe --out "$OUT_DIR"
  ```

  Pass means exit `0`, `$OUT_DIR/result.json` has `"result": "pass"`, and
  `$OUT_DIR/key-dispatch-edge/receipt.json` has `"result": "pass"` and
  `"failures": []`. This replaces the retired `native_window_hook_dispatch`
  witness in `Yazelix/eon-rune` (`eon-f95zo`), which can be deleted at the
  next Rune rebase.
- **Rejected:**
  - Switching the workspace to `fetchCargoVendor`: it changes every Rust
    vendor and the notice tooling's paths.
  - Copying Rune's other patches to the root: they change shipped
    identities.
- **Exit:** Rune is Venus's only native host, so removing it means replacing
  that host. The `parley_engine` and `wgpu-hal` root patches go with it.

## Measured comparison

Minimal Rust 2024 scratch binaries were resolved and checked on Rust 1.96.0.
Counts include the scratch root; lock counts include cross-target entries, while
tree counts are unique Linux normal/build output lines. In that initial
implementation, the lock held 336 packages including Venus,
`eon-workspace-protocol`, and `orbit-protocol`, with 272 unique Linux
normal/build lines (historical baseline before the Rune cutover).

| Complete shape | Exact releases | Lock packages | Linux tree | Disposition |
|---|---|---:|---:|---|
| winit + wgpu + glyphon + AccessKit | 0.30.13, 30.0.0, 0.12.0, 0.24.1/0.33.2 | 324 | 267 | Selected: four packages over the owned-atlas shape remove its highest-risk custom subsystem. |
| winit + wgpu + cosmic-text + owned atlas | 0.30.13, 30.0.0, 0.19.0 | 320 | 262 | Text fallback only; it adds an estimated 700–1,200 specialized atlas, shader, upload, and cache LOC. |
| winit + softbuffer + cosmic-text + tiny-skia + AccessKit | 0.30.13, 0.4.8, 0.19.0, 0.12.0 | 297 | 232 | Rejected as the primary renderer because it makes HiDPI composition and full-frame upload CPU work and weakens the intended GPU path. |
| winit + Vello + Parley + AccessKit | 0.30.13, 0.9.0, 0.11.0 | 336 | 301 | Rejected because it imports general vector/rich-layout policy, ICU and native fontconfig, and uses wgpu 29 rather than 30. |

## Ranked tradeoffs

1. **winit + wgpu + glyphon + AccessKit** best fits the first Venus slice.
   Glyphon removes the risky custom atlas while preserving a narrow scene and
   renderer seam. The costs are a 324-package lock, wgpu device and surface
   recovery, and a required native proof for glyph fidelity and redraw latency.
2. **winit + wgpu + cosmic-text + an owned atlas** gives Venus control over
   cell placement, cache policy, uploads, and batching. It saves four lock
   packages but adds an estimated 700–1,200 specialized GPU and cache LOC. Use
   it only after a focused glyphon failure.
3. **winit + softbuffer + cosmic-text + tiny-skia + AccessKit** removes the GPU
   requirement and exposes a direct CPU framebuffer with damage support. CPU
   rasterization, HiDPI bandwidth, platform-dependent presentation copies, and
   a later renderer replacement make it weaker as the product architecture.
4. **winit + Vello + Parley + AccessKit** offers a rich vector scene and text
   layout foundation. Its alpha renderer, compute requirement, wgpu version
   skew, and general UI policy exceed the accepted one-window surface.

All four shapes passed `cargo check --locked`. Shared features enable only raw
window handles, wgpu's standard library, and WGSL. Linux adds Wayland with
dynamic loading, Vulkan, AccessKit Unix, and wl-clipboard-rs. Apple Silicon
macOS adds Metal and arboard while AccessKit selects its AppKit adapter automatically.
Wayland, xkbcommon, the Vulkan loader/driver, font discovery, and AT-SPI/D-Bus
remain Linux runtime/Nix surfaces. AppKit, Metal, and the system accessibility
API are native macOS surfaces; the stack adds no C++, Zig, or vendored engine.

Full UI frameworks Iced 0.14.0 and Slint 1.17.1 own unnecessary widget,
layout, runtime, and renderer policy for one custom surface. Skia-safe 0.99.0
adds a large C++ binary/build surface; femtovg 0.26.0 makes OpenGL and another
text stack architectural. Sugarloaf at Rio 0.4.5 remains conditional on a
proved glyphon failure. Ghostling and libghostty-derived shapes import terminal
authority or demo-grade game rendering. A completely owned stack would
duplicate windowing, GPU, shaping, font fallback, and accessibility.

## Native background blur decision

Stable winit 0.30.13 exposes blur but binds only KDE's Wayland protocol. The
selected exact fork retains `fb45fbf901fbe70cc9a877b5d651d0b60c206b08`,
which backports the merged upstream `ext-background-effect-v1` implementation:
200 additions and 30 deletions across eight winit files. The fork also carries
the AppKit IME guard and the Wayland precision scroll fixes. No new Venus
dependency, native library, build tool, service, unsafe code, or event-loop
owner is added. Venus resolves one winit identity.

The Git workspace resolves `dpi` 0.1.1 instead of registry 0.1.2. The older
source lacks only the later no-std and inset additions, which neither winit
0.30.13, AccessKit, nor Venus consumes. The locked package and Linux tree counts
remain unchanged. Direct Wayland protocol ownership, upstream master, and a
winit replacement were rejected because each adds substantially more lifecycle
and portability cost for the same request. Exact Venus proof
`7fc7e4ba97aaf48b586002934a580ef2d1c31694` resolves one shared winit, passes
the complete locked suite, and visibly applies blur on COSMIC Wayland 1.0.0 at
`091583ac84abac02967ae358cf9570ddfef63b31`. Other compositors remain best
effort because the public API exposes neither capability nor acceptance.

## Native AppKit IME decision

The selected fork adds one condition to winit's existing input-source
transition: while AppKit reports marked text, keep the current IME state until
`interpretKeyEvents` can commit or update that composition. Source changes with
no marked text retain the existing `Ime::Disabled` event. Physical Kotoeri
proof converted `にほん` and committed selected `日本` exactly once to Orbit.
Upstream PR 4087 remains rejected because its broader rewrite routes ordinary
input through IME commit; corrected two-Enter A/B showed PR 4650 unnecessary.
The IME-qualified commit `7c209ec5bebbd2963f75a39f79b320af6b03f72c` has the
same tree as guard-only commit `92722876415d5f2e3e97b2897b84c9a768c79b82`.
The current winit pin adds the Wayland precision scroll fixes and Rune's opt-in
APIs on top of that tree. The package graph and input owners stay the same;
the public API only gains those APIs, and the Kotoeri commit methods
(`insertText:`, `unmarkText`, `doCommandBySelector:`) are unchanged.

## Native clipboard decision

This decision selected the earlier winit host's clipboard. Venus's Rune host
uses the same two packages through Venus's own clipboard worker
([Native text clipboard](#native-text-clipboard)).

wl-clipboard-rs 0.9.3 owns the operation the Rust standard library does not
provide: read and host native plain-text clipboard values through Wayland
data-control. The package was already locked behind arboard, so selecting it
directly adds no resolved package and removes arboard's unconditional X11
implementation and fallback. Venus maps Orbit's standard destination to the
regular clipboard and selection or primary to the primary clipboard.
Ctrl+Shift+V or the native Paste key reads at most the canonical 1 MiB limit
plus one byte, validates UTF-8, and sends one bounded paste to Orbit. Missing
data-control remains a visible bounded failure.

External `wl-copy`, `xclip`, and `xsel` commands were rejected as undeclared
Linux runtime dependencies. A cross-platform arboard edge was rejected because
its Linux backend can carry and fall back to X11; the selected edge exists only
on macOS. There, arboard requests and writes only the general pasteboard string
type. It adds two active Apple-target packages, though six other platform
packages enter the shared lock. Reads materialize the complete native string
before Venus enforces Orbit's 1 MiB delivery limit; the user accepted that
allocation ceiling for this proof, and no partial value reaches Orbit.
`pbcopy`/`pbpaste` were rejected after a real M1 probe showed rich-format
fallback and classification that violate exact plain-text transfer. Direct
AppKit would add local unsafe code. smithay-clipboard would add another package
and raw-display lifecycle for no current Linux contract gap. Handwritten
Wayland ownership was rejected as unsafe protocol code for one bounded effect.
A future browser client replaces this isolated effect with the browser
clipboard API rather than carrying a native backend across the boundary.

M1 run 34832511106 at Venus source
`0f0a9ab945f4fbc492b79468a6b4d877a19c90ee` proved one Unicode terminal
clipboard write through arboard and one Unicode Command+V paste into exact
Orbit input. M1 run 34831678536 displayed distinct failure notices for PNG-only
and oversized values without sending PTY bytes. Deterministic checks cover
empty, non-text, oversized, and invalid UTF-8 admission. Native Command+V and
the empty or non-text notice are re-proved in this repository (`VEN-C16`); the
host-access failure notice remains open.

## Eon workspace protocol decision

The canonical Eon Runtime package adds one direct lock entry and no transitive, native,
or build dependency. Copying it would duplicate every EONW tag, bound, identity rule, and snapshot
invariant. Parsing Eon CLI output for topology, shelling out for topology, and
consuming the older private control format remain rejected. The peer-window
Quit admission check above is a separate, approved destructive-action guard.
Provider relocation keeps the complete package
unchanged and adds no dependency cost; an adapter or local mirror is not a
replacement path.

## Selected owner seam

One Venus Scene reducer maps canonical complete Orbit frames to immutable,
revision-tagged quads, exact grapheme runs, cursor data, and accessibility
inputs. Venus owns transport outside the renderer, translates native input
into Orbit and EONW actions, and sends typed wakeups via Rune's `AppHandle`.
The Venus clipboard worker reads after an explicit shortcut and delivers the
exact `CopiedText` or `ClipboardWrite` effect from Orbit.

Presented geometry admits pointer and accessible actions. Resize or surface
recovery can invalidate that presentation. Venus supplies chrome and links
from the admitted state and Rune publishes the tree. Bounded status notices
use a separate alert even when the selected attachment lacks a Scene. VEN-C1
records which terminal data stays in the Scene.

The renderer caches shaped cell layers for equal rows at the same terminal and
row slot. Fractional scrolling rebuilds placement and clipping from those layers;
changed rows share immutable shapes for matching single-column printable ASCII
cells across rebuilds until cell metrics or font selection change, with regular
and bold printable ASCII pre-warmed into the shape table and glyph atlas on
renderer startup and metric changes. Each cell keeps its own placement, clip,
and color.
Cache entries retain only visible rows and partial clip edges, plus the rows of
attached terminals hidden by a zoom within a fixed bound
([`DEVELOPMENT.md`](DEVELOPMENT.md#hidden-terminal-row-retention)), with no
terminal history. Each changed frame still prepares
the complete text-area stream and rectangle scene. Damage is derived locally
after measurement and never becomes wire state. The implementation is smaller
than the gate estimate; the README scorecard records the exact owned size.

Cursor bodies and the selected cursor's trail use the existing dynamic rectangle
batch, with each terminal's clips. Cursor-only blink phases reuse cached grid
rectangles and text preparation; SGR-blinking foregrounds retain the phase in
the grid key. Native and hosted presentation share this preparation path.

If corpus and native checks show that glyphon cannot preserve exact graphemes,
cell alignment, clipping, color glyphs, or acceptable sustained redraw latency,
retain the protocol, Scene, Rune native host, Winit, wgpu, and AccessKit
owners. Reopen only the text-renderer gate against an owned cosmic-text atlas
and current Sugarloaf. Do not replace the application architecture.
