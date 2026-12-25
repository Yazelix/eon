# Eon contract index

This is the canonical current state of Eon product behavior, ownership, proof,
and remaining limitations. Owning Beads and Git retain execution history;
`CHANGELOG.md` retains accepted user-visible chronology.

## Status

- **Planned:** accepted intent without implementation evidence
- **Candidate:** implemented and mechanically verified without an accepted final
  proof revision
- **Partially proved:** one exact useful slice is proved with a required gap
- **Proved:** an exact check, component set, platform and artifact cover the
  contract
- **Retired:** explicitly replaced, removed, or demoted to a feature; its ID is
  never reused

Proofs cite revisions of this repository. "Pending re-proof in this repository"
marks an earlier proof that was not repeated after consolidation; it is
re-proved when that platform or feature is next touched.

The [component manifest](../components/eon-v5.json) owns selected source
and compatibility identities. Every proof below applies only to its named
revision, artifact, environment and surface; it does not promote a later pin or
another platform. Profile refresh preserves live supervisors and terminals;
existing work retains its exact runtime until an explicit restart.

The consolidation re-proof at `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, owned
by `eon-monorepo-2oko.6`, has two tiers. The automated tier is sandboxed
`cargo test --locked --offline --workspace` and `nix flake check` (checks
`default`, `eonterm-closure`, `helix-grammars`, `managed-command-path` and
`shell-environment`) on x86_64 Linux. The installed tier is one dogfood session
of the installed Nix profile `/nix/store/gg71kiz3k854f4xihasr1pwligypznl3-eon-0.1.0`
and `/nix/store/hk9v6q6c42x4sagpzrk20q32znw9sal1-eonterm-0.1.0`, driven
headlessly by a Kinestra recipe on a private headless Sway (wlroots, pixman) on
x86_64 Linux, following that bead's numbered checklist and recorded results.

The `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` tiers predate the Bend Orbit
import at `6818aee17b131b4156515c0cf3f0067020558b0f`. They are historical
candidate evidence for the current product, not a current installed or
automated proof. Later proof records retain their own exact scope.

`eon-rename-eonterm-eonbase-jpbm` renamed EonTerm to eonbase, with its command,
package, closure check and tests; contracts below use the new names. Records of
earlier revisions keep the artifacts and check names they ran.

## Rules

Product vocabulary follows the [naming boundary](ARCHITECTURE.md#naming-boundary):
session, tab, pane and terminal. Human help, output and diagnostics use
terminal for each persistent Orbit-backed instance, whose `terminal-N` ID also
names its socket. CLI JSON names a session `session` and a terminal
`terminal`; protocol identifiers retain their spellings.

- Each contract uses one `## EON-CN — Name` heading and the required fields
  `Status`, `Consumer`, `Trigger`, `Result`, `Important failures`, `Owner`,
  `Boundary`, and `Proof`.
- A retired contract keeps only its heading, a `Status` naming the date,
  approver and replacement, and a `Reason`.
- Add optional `Consumes` and `Open proof` fields when applicable; nest
  `Environment` and `Evidence` under `Proof`, and use nested bullets instead of
  prose table cells.
- Contract IDs are stable and repository-qualified. Never renumber or reuse an
  ID; mark an explicitly removed contract retired.
- Only behavior that meets the
  [contract criterion](AGENT-RULES.md#contract-driven-method) belongs here: a
  wire or format, lifecycle, trust rule, ownership invariant, script or agent
  surface, or platform scope. Presentation is a feature, kept in its bead and
  the user documentation.
- Every implementation Bead names the contracts it changes, proves, consumes,
  hardens, or preserves and records exact child revisions.
- Historical execution evidence belongs in Beads and Git, not this current-state
  index. User-visible chronology belongs in `CHANGELOG.md`.
- Later work touching a proved owner reruns its indexed checks. Its owning Bead
  records the result in the commit that carries the change. Edit this index only
  when a contract, its checks, status, or gap changes; existing proof records
  stay valid as written.

## EON-C1 — Exact compatible component launch

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-369s`: Nix derives the Eon Bar's icon image.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3): `eon window attach` reopens a window.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S4): `eon -V` and
  `eon --version`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-09 (approved by eon-overseer under Lucca's delegation) by `eon-8uxif`: `eon report`.
  Amended on 2026-11-19 (approved by the lead under Lucca's standing delegation) by `eon-6zoxr`: local Doctor and report.
  Amended on 2026-11-19 (approved by eon-lead under Lucca's 2026-11-19 rule) by `eon-9iriq`: Doctor's `quota` check of agy's version.
  Amended on 2026-11-25 (approved by eon-desk under Lucca's standing 2026-11-13 delegation) by `eon-n588l`: Doctor's `quota` check names the agy
  version it finds instead of judging its eligibility.
  Amended on 2026-12-01 (approved by eon-desk, item 4) by `eon-28737`: EON-C3's Anima playback fallback.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: report redaction for XDG base directories.
  Amended on 2026-12-01 (approved by eon-desk under Lucca's delegation, relayed by eon-lead) by `eon-11iaw`: compact, full and command help.
- **Consumer:** A user launching Eon or eonbase from one accepted product
  generation.
- **Trigger:** Eon starts a new composed runtime or adopts an exact live run.
- **Result:**
  - Eon validates one compatible component set, launches only that set, crosses
    each required Ready boundary before publication, and reports every exact
    external component revision and the generation of its in-tree build.
    EON-C11 Reload may replace only Venus with the requesting build's immutable
    store artifact at exactly equal EONW/ORBS/ORBF versions; the other
    components and their owner retain their existing identities.
  - For planned in-place Update (EON-C11), the same Orbit hosts retain their
    original binaries, PTYs and terminal state under the same Runtime
    supervisor PID. The target Runtime checks the retained hosts' exact
    management, record, ORBS and ORBF versions before taking ownership of
    their existing management leases.
  - `assets/eon.png` is the transparent canonical application icon; Nix derives
    exact hicolor sizes and the Eon Bar's icon image from it, and installed
    desktop metadata names `eon`.
  - The installed launcher action is named `Open Eon` and invokes the exact
    packaged executable. It may start or present the exact current generation,
    so it promises neither a new window nor a new terminal; live surfaces retain
    terminal-authored titles.
  - Compatible terminal output leaves scrolling, selection, and full-Eon tab
    and pane focus usable between repaints. Orbit continues parsing output and
    answering terminal queries while the user reads retained history; history
    bounds, geometry validation, and synchronized presentation remain intact.
    Venus shows a bounded scrollback-position indicator; activating its visible
    ReturnToLive control returns to live rows without Eon owning viewport state.
    Orbit owns words at two clicks, space/tab-delimited punctuation spans at
    three and logical lines at four or later, with native drag and frozen copy.
  - Full Eon can invoke the manifest-pinned Anima executable for the optional
    fresh-window welcome step and `eon anima [style] [child options]`.
    The direct command uses the caller's terminal and returns the child's
    exit result without starting or attaching a session.
  - Optional `[terminal] cursor_trail_color` is forwarded unchanged on new or
    reopened surfaces. Omission emits no override; Venus keeps one random
    preset per live supervisor endpoint, so a full-Eon window reopened by
    `eon` or `eon window attach` keeps its cursor color. eonbase's first
    window opens before its terminal endpoint exists, so it may differ from
    later reopens, which share one preset. Venus owns `random`,
    `preset:<name>` and `custom:#RRGGBB` parsing, colors and rendering; Orbit
    cursor authority remains.
    Native admission rejects an invalid choice before a new terminal starts;
    rejected reopen preserves the existing terminal and command.
  - Standalone `eon -h` and `eon --help` print a grouped list of common
    commands with pointers to the full command index, command help, and the
    agent skill. `eon -h all` and `eon --help all` print the grouped command
    index. `eon -h all` and `eon --help all` also print the shared targeting
    and exit-status/JSON guidance. Appending `-h` or `--help` to a recognized
    command or family prints its usage and applicable options and notes.
    These Eon-owned help forms print to stdout and exit successfully without
    starting children or preparing configuration or runtime state. Invalid
    syntax remains a concise stderr failure pointing to `eon --help`.
    Literal operands and child arguments, including Anima help, retain their
    existing forwarding. Terminal output uses color unless `NO_COLOR` is
    nonempty or `TERM=dumb`; redirected output has no ANSI escapes.
  - Standalone `eon --skill` prints the agent skill this build ships
    (Eon's `eon/skills/eon/SKILL.md`, embedded at build time) to stdout
    unchanged and exits successfully without starting children or preparing
    configuration/runtime state; extra arguments are invalid syntax.
    `eon --help` lists it and ends with a line pointing agents to it.
  - Standalone `eon -V` and `eon --version` print `eon VERSION`, this build's
    Eon version, as one line on stdout and exit successfully without starting
    children or preparing configuration or runtime state. Extra arguments are
    invalid syntax.
  - Standalone `eon doctor [--json]` checks the invoking Eon installation, the
    calling terminal's live window build when it can be established, Eon
    configuration, terminal identity, display environment, GPU adapter, editor,
    local update route and, when `[bar] widgets` selects Google quota, whether
    `agy --version` succeeds, naming the version when it reports a plain
    `MAJOR.MINOR.PATCH`; any version passes (EON-C27). A check that cannot establish an observation
    required for `PASS` reports `WARN` and names that observation. A failure
    established from other observations still reports `FAIL`.
    The command writes one result per check to stdout, with status `PASS`,
    `WARN` or `FAIL` and one fix line for each `WARN` or `FAIL`.
    `--json` writes one EON-C10 versioned object (`schema_version: 1`) with a
    `checks` array. Each check has an `id`
    string, a `status` string with the same tokens as the human output, a
    `message` string and a `fix` string or null. `fix` is null on `PASS`.
    Each ID appears at most once and keeps its meaning. IDs are
    `install`, `config`, `terminal`, `display`, `gpu`, `editor`, `update` and
    `quota`.
    Consumers use IDs and allow additional fields, checks and status values.
    Human wording and the order of rows and `checks` entries may change.
    Results omit file paths, subprocess output, configuration source and
    environment values; `quota` may name agy's version, as three numbers parsed
    from its version report. The display result may include a single-line
    compositor name from `XDG_CURRENT_DESKTOP`. The gpu result may name, as
    single-line text, the adapter, device type, backend and driver that Venus
    last recorded in the window's supervisor log.

    Both modes exit 0 if there are no failed checks, 1 if a check fails or
    stdout cannot be written, and 2 for invalid syntax. A closed stdout pipe
    retains the checks' exit status. Invalid syntax gives a concise stderr
    failure pointing to `eon --help` (or EON-C10's JSON error on stdout once
    `--json` is recognized under EON-C10) and runs no checks. Doctor itself makes no
    network requests, starts or attaches no Eon window, supervisor, Orbit
    host or Venus, reads no terminal content, and creates, changes or removes
    no configuration, installation or runtime state. In an Eon terminal it
    may list running windows as `eon window ls` does, without passing a caller
    identity or cleaning up dead generations. Outside Eon it contacts no
    supervisor. Doctor runs only `infocmp`, the packaged Helix version
    command and, when `[bar] widgets` selects Google quota, the user's
    `agy --version`, each under a time limit. It resolves and runs agy as the
    EON-C27 Google collector does: absolute caller PATH entries only, a
    sanitized environment, null stdin, and an empty private directory that it
    removes afterwards, within the collector's 64 KiB output cap. agy is the
    user's own program, the one the window's collector already runs; Eon does
    not vouch for what its `--version` does.
  - Standalone `eon report` prints a Markdown bug report for the window it runs
    in, or the `default` window outside Eon, to stdout. It exits 0, or 1 on
    stdout write failure other than a closed pipe. It includes the Doctor
    results from the same observations under the report's redaction. The
    results do not affect the report's exit status. The report observes
    Doctor's network, process and state restrictions, with two additions.
    It may use the same read-only window listing to inspect `default` when
    invoked outside Eon, and on macOS it may also run `sw_vers` under a time
    limit. A section it cannot determine reads `unknown` and the report
    still prints. Extra arguments are invalid syntax.
    Its output shows paths under `$HOME` as `~` and replaces the user name with
    `[user]`. It replaces environment values of 8 bytes or more with `[redacted]`,
    except `XDG_CURRENT_DESKTOP`, `XDG_SESSION_TYPE` and Eon's own `EON_*` values.
    It shows the XDG base directories `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
    `XDG_CACHE_HOME` and `XDG_STATE_HOME` as `~` paths when they are under
    `$HOME`. Otherwise it redacts them like other values of 8 bytes or more.
    It never includes terminal content. Its layout is not a stable interface.
  - Eon owns the cursor-tail duration default `1.5` and the optional
    `[terminal] cursor_trail_duration` multiplier in the same config file.
    Zero disables the trail while retaining the cursor color and contrasting
    edge; finite values from `0.25` through `4.0` enable it. These values apply
    on new/reopened Eon and eonbase surfaces. Invalid duration fails before
    children; live surfaces retain their startup snapshot. Venus consumes the
    launch value and owns bounded motion,
    including healthy pane/tab/layout continuity. No separate child configuration.
- **Important failures:** Missing, malformed, incompatible, replaced, or
  non-ready components fail before publishing a usable session or terminal.
  EON-C3 defines the fallback for optional Anima playback.
- **Owner:** Eon graph validation, icon selection and desktop metadata; Eon
  Runtime implements launch orchestration. Nix derives/installs artifacts;
  child components own their internal readiness and state.
- **Consumes:** The versioned Eon component manifest, Orbit management/ORBS, and
  Venus native launch contracts.
- **Boundary:** Eon does not infer compatibility from executables, store paths,
  process names, or moving branches.
- **Assembly boundary:** `product.rs` supplies fallible validated component
  facts to the current runtime; graph failures precede runtime ownership effects,
  including `window new` parent-directory creation. Eon Runtime in `runtime/`
  owns the consumed runtime. See the
  [runtime input contract](ARCHITECTURE.md#ownership-and-invocation).
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`;
  `eon --skill`: `eon-ivge0`, whose commit is its revision;
  `eon report`: `eon-8uxif`, whose commit is its revision.
  The gpu result: `eon-1irbw`, whose commit is its revision.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** Graph validation and version report
    (`canonical_manifest_is_valid`, `invalid_graphs_are_rejected`,
    `version_report_contains_identity_without_resolved_paths`); help
    (`help_is_readable_and_does_not_start_or_prepare_a_workspace`); Anima
    forwarding (`anima_command_preserves_child_arguments_status_and_avoids_workspace`);
    cursor-tail launch values (`configured_cursor_tail_reaches_both_product_launches`);
    failed native admission (`rejected_native_startup_creates_no_session_in_either_product`);
    the `default` and `eonbase-closure` Nix checks. Installed checklist items
    1 (Anima welcome, picker, first terminal) and 7 (terminal text including
    box drawing, Braille and CJK); Lucca opened the installed build from the
    `Open Eon` desktop entry on COSMIC (recorded in `eon-monorepo-2oko.6`).
  - **`eon --skill` (`eon-ivge0`):** automated tier on x86_64 Linux: sandboxed
    `nix develop -c eon-test -p eon-runtime -p eon`, including
    `skill_prints_the_shipped_skill_and_help_points_agents_to_it`, and the
    `default` package build, whose `bin/eon --skill` matched
    `eon/skills/eon/SKILL.md` byte for byte.
- **Open proof:** Pending re-proof in this repository: installed
  `eon anima accelerando` playback, installed scrollback,
  ReturnToLive, click-selection ladder and copy/paste, installed help color
  gates (`NO_COLOR`, `TERM=dumb`, 80-column PTY), explicit cursor-trail colors
  and durations on new and reopened surfaces, hicolor icon sizes, retained
  history and terminal-query replies during synchronized-output bursts,
  installed `eon --skill` and `eon --help` from a refreshed `eon` profile
  (`eon-ivge0`), and COSMIC sessions. Fractional scale, broader compositors
  and screen-reader use remain unproved.
  Re-proof of EON-C1 on the beta candidate is pending under eon-igae.7.5.

## EON-C2 — One component compatibility graph

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
  Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-0w5w1`: local Nix compositions with another Atuin.
- **Consumer:** Every Eon distribution and runtime launch path.
- **Trigger:** A product generation resolves or validates its component set.
- **Result:** One versioned manifest defines component identity, compatibility,
  and abstract artifacts for every channel without encoding launch policy.
  Orbit, Venus, Eon Runtime and EONW are in-tree components: each names its
  workspace path, and the repository revision identifies it. External
  components keep an exact Git revision; Anima is a pinned tool with one
  executable artifact. `eon versions` reports `workspace` as the revision of an
  in-tree component.
  The published outputs use the exact manifest graph. An explicit local
  Nix `atuinPackage` override may replace only the bundled Atuin artifact.
  This local composition reports its selected Atuin version and local
  artifact fingerprint in place of the pinned Atuin revision. Its build
  identity distinguishes that artifact from the published composition.
  Atuin's host-selected integration remains external to the graph.
- **Important failures:** Unknown components, duplicate identities, incompatible
  protocol versions, malformed or missing external revisions, a revision on an
  in-tree component or on any requirement, invalid workspace paths, or
  channel-specific graph drift fail validation.
- **Owner:** Eon's component manifest and validator.
- **Boundary:** The manifest does not own process lifecycle, platform launch
  mechanics, package-manager policy, or child state. In-tree contract and
  interface proofs remain on their components.
- **Proof:** Candidate; mechanically verified at
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier on x86_64 Linux.
  - **Evidence:** `canonical_manifest_is_valid`,
    `removed_graph_fields_are_rejected`, `invalid_graphs_are_rejected` and
    `version_report_contains_identity_without_resolved_paths`; both Nix
    products build from the one graph.
  - **Local Atuin (`eon-0w5w1`):** `a_local_composition_reports_its_own_atuin`
    covers the reported version and fingerprint. The bead records both products
    built with another Atuin on x86_64 Linux, each with its own build identity.
- **Open proof:** Re-proof of EON-C2 on the beta candidate is pending under
  eon-igae.7.5. A local Atuin composition on native macOS (`eon-0w5w1`).

## EON-C3 — Distribution-neutral runtime inputs

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-369s`: the Eon icon's image is an opaque input.
  Amended on 2026-12-01 (approved by eon-desk, item 4) by `eon-28737`: optional Anima playback fallback.
  Amended on 2026-12-01 (approved by eon-desk, item 2) by `eon-grp8v`: Reload's Nix store check.
  Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-0w5w1`: the Atuin fallback input and a local Atuin's fingerprint.
- **Consumer:** Eon launch and every distribution channel.
- **Trigger:** A channel supplies exact component artifacts to Eon.
- **Result:** Eon receives explicit component paths, treats Nix store paths as
  opaque inputs, and invokes no Nix evaluator during normal runtime. The Nix
  full-Eon launcher supplies the pinned Anima executable and the Eon icon's
  colour image as opaque inputs.
  Nix builds Orbit, Venus, Eon and eonbase from the in-tree crates. Generation
  identity covers every regular file in the Eon build's source tree outside dot
  entries and `target` directories; in Nix, that is the in-tree workspace
  source set.
  The workspace source digest remains a digest of workspace files. A local
  Atuin composition additionally contributes its immutable artifact-selection
  fingerprint to the supplied assembly identity. The published composition
  uses the source digest alone. Product assembly derives `atuin-fallback`
  as the sibling of the directory supplied by `EON_SESSION_BIN` and passes
  it to Runtime as an opaque launch input. When `EON_SESSION_BIN` is absent,
  empty, or has no nonempty parent, the fallback input is absent.
- **Important failures:** Missing, non-executable, incompatible, or substituted
  required artifacts fail before accepted launch. If the pinned Anima cannot
  start or complete playback within its bound, Eon reports the failure and
  continues to Quick search. Eon still validates Anima settings before launch.
- **Owner:** Eon supplies validated component facts and its source digest; the
  distribution supplies artifacts; Eon Runtime validates and consumes opaque
  launch inputs.
- **Consumes:** EON-C2's component graph.
- **Boundary:** Runtime code does not construct, persist, inspect, or derive
  identity from Nix store paths. As an exception, EON-C11 Reload checks that the requested Venus is a canonical, non-writable executable in `/nix/store`.
  The source digest reads workspace files, never store or profile paths.
  The local artifact fingerprint is computed by Nix at composition time
  and supplied as opaque metadata. Runtime and the source digest do not
  inspect a derivation path to derive that fingerprint.
- **Proof:** Candidate; mechanically verified at
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier on x86_64 Linux.
  - **Evidence:** `generation_identity_is_stable_bounded_and_namespaced` and
    `current_generation_consumes_supplied_assembly`; the `default` and
    `eonbase-closure` Nix checks build Orbit, Venus, Eon and eonbase from the
    in-tree crates. For the icon image (`eon-369s`), the `default` check's
    image size assertion and the extended
    `version_badge_uses_supervising_product_and_visibility_at_each_launch`.
  - **Atuin (`eon-0w5w1`):** `the_atuin_fallback_needs_a_session_bin_with_a_parent`
    and `session_path_contains_one_managed_prefix` cover the fallback input.
    `bundle-launch` starts both managed shells with it in relocated trees. The
    bead records equal source digests and different build identities for the
    published product and a local Atuin composition on x86_64 Linux.
- **Open proof:** Re-proof of EON-C3 on the beta candidate is pending under
  eon-igae.7.5. A local Atuin composition on native macOS (`eon-0w5w1`).

## EON-C4 — Thin orchestrator ownership

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
- **Consumer:** Eon, Orbit, Venus, Helix, Yazi, and Ratconfig integrations.
- **Trigger:** Eon composes or controls a product surface.
- **Result:** Eon owns product launch/topology policy, component selection,
  defaults, configuration policy, updates and distribution without duplicating
  terminal, rendering, editor, file-manager, or configuration state.
  Native desktop launches preserve host XDG preferences and use
  `EON_CONFIG_HOME` for the product configuration root.
  Eon selects Anima startup eligibility and forwards CLI arguments; Anima owns
  its styles, random choice, browsing, rendering, and terminal-mode cleanup.
- **Important failures:** A missing child contract returns to that child instead
  of being reconstructed in Eon.
- **Owner:** Eon assembly and product policy; Eon Runtime owns runtime
  mechanisms and state. Orbit, Venus and tools retain their subsystem authority.
- **Consumes:** Accepted child contracts through EON-C2's exact graph.
- **Boundary:** No copied child schema, hidden fork, compatibility adapter, or
  second terminal/rendering owner.
- **Assembly boundary:** `eon/crates/eon/src/product.rs` owns concrete product
  inputs; Eon invokes the in-tree runtime and codec crates. Eon Runtime in
  `runtime/` owns the ten runtime mechanisms, parsing, validation, mutable
  state and canonical EONW. Eon retains assembly, defaults,
  graph, distribution and process exit handling. The
  [runtime boundary](ARCHITECTURE.md#runtime-library-boundary) records the
  runtime seam and in-tree package selection.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** The workspace suites run with in-tree Orbit, Venus, Eon
    Runtime and EONW; `orbit-governance`'s
    `workspace_crates_keep_their_dependency_direction` enforces the crate
    ownership edges; the `eonbase-closure` check keeps Eon-only tools out of
    eonbase. Installed checklist items 1, 4 and 11 exercise Eon policy over
    child-owned terminals, popups and tools.
- **Open proof:** Pending re-proof in this repository: portable-CPU Orbit under
  QEMU `qemu64`, Cachix publication and signed substitution from an empty
  store, host XDG handler preservation for desktop launches, memory
  measurements. Physical Ryzen, native macOS and performance remain
  unqualified.
  Re-proof of EON-C4 on the beta candidate is pending under eon-igae.7.5.

## EON-C5 — Direct bundle lifecycle

- **Status:** Candidate, pending re-proof in this repository (proved before
  consolidation for the unpublished Linux slice).
  Amended on 2026-11-11 (landing approved by Lucca on 2026-11-12, per the bead) by `eon-igae.15.7`.
  Amended on 2026-12-01 (approved by eon-desk, comment 10757) by `eon-update-button-f10d1.8`: preflight.
- **Consumer:** A user installing Eon without adopting an unrelated toolchain.
- **Trigger:** Install, upgrade, inspect, roll back or remove a direct Eon bundle.
- **Result:** The operation affects only the selected Eon bundle and its owned
  integration points.
- **Important failures:** Partial installation, incompatible upgrade, or removal
  must not replace or damage unrelated tools or user configuration.
- **Owner:** Eon direct distribution.
- **Installer:** The static Rust `eon-install` consumes an exact HTTPS archive,
  verifies signed checksums against an independently trusted signer, and
  extracts into a private versioned user prefix. One atomic `current` selector
  chooses the default. Before install or rollback selects a payload, the
  installer requires `eon versions` to exit successfully and emit a
  newline-terminated first stdout line. An incomplete line fails preflight
  and leaves `current` unchanged. Rollback selects an installed digest.
  Removal deletes owned selectors. All payloads remain at their original
  paths to preserve live work. This introduces no automatic pruning or
  runtime-liveness owner.
- **Boundary:** `eon-p93` approves one Linux bundle and installer development
  sequence. Lucca approved publishing it on 2026-11-06 (`eon-igae.15`): from
  v0.2.0 each release carries the archive, the installer, `SHA256SUMS`, its
  OpenSSH signature and GitHub build attestations as GitHub release assets.
  Nix remains a supported channel. Other platforms, architectures and package
  formats keep separate gates and explicit approval.
  Each Nix-free Linux release also carries `eon-VERSION-x86_64-linux-sources.tar.zst`, listed in `SHA256SUMS`. It holds the source, modifications and build and relink instructions that the licenses of the archive's inventoried copyleft components require, and the archive's notices name it and the release it is attached to. Release assembly fails when an inventoried copyleft obligation lacks its source material.
- **Proof:** Pending re-proof in this repository.
  - **Environment:** Not repeated after consolidation.
  - **Evidence:** Before consolidation, `eon-prove-manual-nix-free-linux-bundle-216b`
    and `eon-prove-thin-linux-bundle-installer-8r7n` proved relocated
    extraction, signature and checksum rejection, interrupted extraction,
    upgrade, rollback and removal with live work preserved. See
    [manual bundle](MANUAL-BUNDLE.md) and [installer recovery](INSTALLER.md).
    At `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, sandboxed
    `cargo test --locked --offline --manifest-path installer/Cargo.toml`
    passes the installer's extraction, checksum, selection, removal and locking
    tests; bundle delivery is not repeated.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
- **Open gates:** The published payload's exact redistribution obligations
  remain a separate gate.
- **Open proof:** The pre-Bend bundle evidence remains candidate evidence;
  eon-igae.15.3 owns its re-proof on v0.2.0.

## EON-C6 — Shared graph across distribution channels

- **Status:** Candidate, pending re-proof in this repository (proved before
  consolidation for the manual and installed Linux slices).
  Confirmed on 2026-12-21 by eon-desk for `eon-0w5w1`, with no change to this
  text: a person's local `atuinPackage` composition is not a published channel.
- **Consumer:** The Nix channel and any later approved distribution channel.
- **Trigger:** A channel composes an Eon product artifact.
- **Result:** Every channel consumes the same accepted EON-C2 component graph
  without changing runtime semantics. A product variant composes the same
  graph with a named tool left out. It substitutes nothing, changes no other
  identity, and names the omission in its package attribute or archive name;
  `eon versions` lists the composed components without the omitted tool. The
  only variant is `no-helix`, which leaves out Helix.
- **Important failures:** A channel-specific compatibility graph or hidden
  component substitution is rejected.
  A staged NVIDIA ICD that does not match the running host driver, or a
  fallback to the pinned Mesa slice that `eon doctor` does not report, is
  rejected.
- **Owner:** Eon distribution composition consuming EON-C2.
- **Boundary:** From v0.2.0 the Nix-free Linux archive and installer are
  published as GitHub release assets beside the Nix channel. Nix-free delivery
  retains its own proof.
- **Host inputs:** The direct Linux bundle takes glibc (its loader, libraries,
  NSS modules and locales), `libgcc_s`, Venus's `libwayland-client` and the
  Vulkan driver from the host as declared inputs. The Nix channel pins all of
  those, with one narrow hardware-matching input. On a non-NixOS Linux host
  with the proprietary NVIDIA driver, and with no explicit Nix Vulkan
  override, the Nix channel stages private per-user copies of the host's
  NVIDIA Vulkan ICD shared libraries, rewrites their RUNPATH to Eon's pinned
  Nix runtime, and exposes that staged ICD beside Eon's pinned Nix Mesa slice,
  so the host NVIDIA userspace matches the host kernel module. glibc and its
  loader, `libgcc_s`, `libwayland-client`, `libxkbcommon`, `libfontconfig`,
  the Vulkan loader, Mesa and fonts all stay Nix-pinned. Staging is refused
  when a copied library needs `GLIBC_PRIVATE` or a glibc version newer than
  the pinned one, and the cache is restaged when the host driver version
  changes. If staging is refused or fails, or no host NVIDIA driver is
  present, Venus runs the pinned Nix Mesa slice unchanged. `eon doctor`
  reports the NVIDIA ICD staging state, the driver version and any fallback
  reason. Component identities and the graph are unchanged. The direct bundle
  ships the same store paths, relinked for the host glibc, with the canonical
  manifest and lock bytes. The
  [manual bundle](MANUAL-BUNDLE.md#execution-and-host-boundary) declares its
  glibc floor.
- **Proof:** Pending re-proof in this repository.
  - **Environment:** Not repeated after consolidation.
  - **Evidence:** Before consolidation, both EON-C5 archives carried the
    canonical manifest and lock bytes unchanged and reported the same exact
    diagnostics as the Nix product; see
    [manual proof limits](MANUAL-BUNDLE.md#retained-development-proof). The
    Nix channel's use of the one graph is EON-C2's automated evidence.
- **Open proof:** The pre-consolidation channel-parity evidence remains
  candidate evidence; eon-igae.15.3 owns its re-proof on v0.2.0.

## EON-C7 — Native Linux Wayland and Apple Silicon macOS

- **Status:** Partially proved. The Linux pre-Bend baseline is candidate
  evidence; the Apple Silicon proof remains limited to its recorded slice.
  Amended on 2026-11-06 (tier approved by Lucca 2026-10-27, relayed by eon-overseer; `EON-C37` scope answered by Lucca 2026-11-06; exact text approved by eon-overseer under Lucca's 2026-11-04 auto-approve rule) by `eon-igae.5`: the Apple Silicon macOS preview tier.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing minor-contract rule) by `eon-mac-launch-kz4p.54`: Nix app-bundle launch.
- **Consumer:** A user launching a supported Eon distribution on an approved
  native platform.
- **Trigger:** Build, install, or launch an approved Eon channel.
- **Result:** Eon uses native Wayland on x86_64 Linux and the native macOS host
  on `aarch64-darwin`, without requiring a particular init or service manager.
  Both consume the same component graph, orchestration path, session
  contracts, and Nix channel while platform mechanics remain with
  their existing owners. x86_64 Linux also has the Nix-free release channel
  of EON-C5. Each channel names its proved architectures and launch
  environments.
  On Apple Silicon macOS, the Nix Eon package includes Eon.app. Opening that
  bundle from Finder or the Dock starts the same selected Eon composition as
  the eon CLI, without requiring a launching terminal. Its terminals resolve
  eon and hx to that build's packaged commands without relying on a launching
  terminal's PATH or shell-startup markers. The package exposes the bundle
  under Applications in its Nix output; making it discoverable through the
  user's Applications directory is installation integration, documented for
  plain Nix profiles, Home Manager and nix-darwin.
- **Important failures:** Systemd-only lifecycle assumptions, X11 fallback, a
  second component graph, hidden child substitution, or an unproved
  architecture or compile-only runtime claim is rejected.
- **Owner:** Eon platform and distribution policy; child-owned kernel
  capabilities remain explicit child contracts.
- **Boundary:** Supported: x86_64 Linux on native Wayland. Apple Silicon
  macOS (`aarch64-darwin`) is a labelled preview from v0.2.0, for people who
  want Eon on an Apple Silicon Mac and will report what breaks. It installs
  only through the same Nix channel.
  The earlier native scale-2 observations apply to their recorded pre-cutover
  artifact. The Rune-hosted preview is qualified by the native receipts
  recorded below. Full macOS support remains open. The preview's known gaps
  are this contract's Apple Silicon open proof, `VEN-C16`'s open items and the
  macOS gaps that [README](../README.md#status-and-limits) lists.
  The preview sits outside Eon's promises: `EON-C37` (upgrades within 0.x)
  and `EON-C28` (1.x stability) cover only x86_64 Linux on native Wayland.
  Orbit `ORB-C14` is proved natively on Apple Silicon at
  `0e47d26df690c7ff4b2f1a000e174b307a17e656`; Venus `VEN-C16` and full Eon
  have partial native proofs in this repository. X11, Xwayland, Intel macOS,
  signing, notarization, direct bundles, and macOS distribution outside Nix
  remain outside this contract.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`;
  Apple Silicon, partial, full Eon:
  `0e47d26df690c7ff4b2f1a000e174b307a17e656`, `eon-mac-launch-kz4p.12`; the
  combined Linux/macOS contract is not proved.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier. Apple Silicon: Apple M2
    Mac mini (Mac14,3, 16 GiB) rented from Scaleway, macOS 27.2 (26B123),
    `aarch64-apple-darwin`, one 1920x1080 scale-1 display offering HiDPI
    modes. Nix 2.35.4; the dev shell's Rust 1.95.0. `mac-proof final` ran from
    `github:Yazelix/eon/0e47d26df690c7ff4b2f1a000e174b307a17e656` in a
    logged-in GUI session, driven over SSH, with Screen Recording and
    Accessibility granted. Keys were posted by a CGEvent helper; no physical
    keyboard or pointer was used. Archive
    `eon-mac-final-0e47d26df690-2026-10-29.tar.gz`, sha256
    `1b9512a7e1330868dc94748cd3248626f01345e690cdc3032c0af703bdb3c652`.
  - **Evidence:**
    - x86_64 Linux: installed checklist items 1 through 5 and 10 through 12
      cover native launch, picker, tabs and panes, popups, shortcuts and
      hints, detach and attach, generations, independent windows, eonbase and
      exact-generation Stop on headless Sway; items 6 through 8 pass for the
      Eon Bar and version label, terminal text and opacity. Lucca opened the
      build from the desktop entry on COSMIC and reported a general visual
      pass.
    - Apple Silicon at `0e47d26`:
      - The automatic part ran 90 steps with none failed or skipped, and
        `eon versions` names `aarch64-darwin` for Eon 0.1.8 and every
        component.
      - With the main display switched to its HiDPI mode (960x540 points at
        1920x1080 pixels), Venus logged a window scale factor of 2.
      - The package and every `checks.aarch64-darwin` output at this revision
        built natively. `cargo test` passed for `eon` (50), `eon-runtime`
        (140, 1 ignored), `eon-workspace-protocol` (14) and `eon-manifest`
        (4).
      - In the GUI scenario, `eon run` started with a private HOME,
        configuration and runtime root, though codexbar still wrote its files
        into the real HOME (`eon-mac-launch-kz4p.45`); after Escape at the
        directory picker, its command ran as the only pane, in the launch
        directory.
      - A pane sees `TERM=eon`, which macOS's `/usr/bin/tput` resolves.
      - `eon pane create` worked from outside and inside Eon, `eon tab
        create` from outside, and `eon focus` moved the selection.
      - `eon edit` opened a pane running Helix that stayed live.
      - Option+Shift+Y showed and hid Yazi, and Option+Shift+Z and Option+/
        changed the window and a second press restored it.
      - Option+Shift+D detached and `eon attach` reattached. After Venus was
        killed, `eon attach` showed the same terminals again. After the
        supervisor was killed, the Orbit hosts outlived it and a new `eon`
        adopted every terminal (`EON-C15`).
      - `eon stop all` left no process behind.
      - Manual items, judged from captures, passed for fonts (Han, kana and
        accents render, and 👍🏽 and 🇯🇵 each show as one glyph), the keys the
        Shortcuts viewer lists (a tab, a pane, moving between panes and the
        Project popup, each also checked in `eon workspace --json`), and
        Yazi's image preview.
- **Open proof:** Pending re-proof in this repository: installed quota chip
  detail, Accelerando playback, blur, pointer interaction (item 9), a full
  COSMIC checklist, install from this repository's first tag, clean-account public-source qualification,
  and supervisor-loss adoption.
  EON-C8 records reader qualification as pending. Wider compositors,
  fractional/HiDPI coverage, proprietary NVIDIA and installed non-systemd
  behavior remain unproved. Machine-restart recovery is not supported.
  On Apple Silicon, the earlier receipts do not observe a physical Retina
  panel, a second display, input methods, the agent sidebar with Claude Code
  or Command+C to another app. VEN-C16 records the remaining Venus items.
  `eon-prove-full-eon-apple-silicon-macos-t8o` owns full-Eon proof and full
  macOS support. Evaluation and compilation alone are insufficient. The native
  Rune preview harness receipt is [mac-proof run
  47266853627](https://github.com/Yazelix/eon/actions/runs/47266853627) on
  `a0fcb53a0f3a97f0f48d63cdc0d5d75a4197b044` (`eon-yp6vg.58`). The isolated
  app-copy lifecycle receipt is [mac-proof run
  47803831619](https://github.com/Yazelix/eon/actions/runs/47803831619) on
  `2e6a9345d2ee71259c94ca0d7273e5b5692f9e54` (`eon-mac-launch-kz4p.66`). Its
  passing hosted lifecycle stages apply to their observed surfaces.
  Managed-shell resolution of packaged `eon` and `hx` remains open for the
  candidate and needs an exact-artifact pass of the keyboard-gated mac-proof
  `app-bundle` stage. Physical Finder and Dock actions and the remaining
  hands-on observations stay under `eon-mac-launch-kz4p.67`. `eon-vkxta` owns
  the subsequent README and EON-C7 re-check. Earlier receipts apply only to
  their named revision, artifact and surfaces. The labelled Nix-only preview
  tier is unchanged.
  Re-proof of EON-C7's Linux half on the beta candidate is pending under
  eon-igae.7.5; eon-prove-full-eon-apple-silicon-macos-t8o retains the
  full-Eon Apple Silicon proof.

## EON-C8 — Durable tab and pane workspace

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation) by `eon-pj2ed`: the durable notice keeps its exact generation-hex target
  when the preferred `default` generation changes (EON-C23).

- Amended on 2026-11-12 (approved by eon-overseer under Lucca's standing rule) by `eon-agent-parity-a9g0.1.4`: tab and pane identities cannot
  retarget after supervisor recovery; EON-C15 owns their allocation ranges.

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-05 (approved by Lucca, relayed by eon-overseer) by `eon-agent-parity-a9g0.3`: tabs and panes in any
  tab of the addressed workspace close by ID without moving focus, CLI closes
  use target-scoped busy confirmation, and a native confirmed close sends its
  named action directly without focusing its tab first.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S2): the
  notice names `eon window stop ID`, a default-namespace window by its
  generation's first 8 hex digits.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): `[session] warning_close_last_tab`; the final close says
  it closes the session; EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-10 (approved plan v5, relayed by eon-overseer) by `eon-cq38r`: consent-bound column close over exact generation and run IDs on EONW v39.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's standing rule (plan v5, overseer decisions of 2026-11-10)) by `eon-t5boa`: Venus's Stack
  Close button always asks under the column-close rule.
  Amended on 2026-12-01 (approved by eon-desk, item 14) by `eon-28737`: continuous Stack fill.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: current EONW for pickers, sideways pane moves and column close.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: Stop hints name a full typed window.
  Amended on 2026-12-23 (approved by eon-desk) by `eon-7cf0y.20`: detaching does not promise that terminals outlive a logout.
  Estimated shared Rust LOC: Child B, +362 production / +288 test.
  Typed hint proof remains open.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: after same-boot recovery a tab may hold stopped slots or be inert, until it is changed or the window's last live terminal ends.
- **Consumer:** One local Eon session user.
- **Trigger:** Launch, create or close a tab, create, close or rename a pane, create a column, traverse focus,
  reorder the active tab or selected pane, move the selected pane into a neighbouring column, zoom the
  selected pane, receive terminal exit, quit the window, or recover accepted same-boot runs.
- **Result:**
  - A session contains horizontal tabs. Each established tab with panes
    holds an ordered row of one to four columns (pending and popup-only tabs
    hold none); each column is a vertical accordion of panes with exactly
    one expanded pane. Each pane views an independent persistent terminal.
    Unless the tab is zoomed, every column's expanded pane is visible at once;
    exactly one of them is the tab's selected pane and receives keyboard
    input. A one-column tab behaves as a single accordion.
  - Tabs use stable `tN` identities. Each tab header shows its number plus the
    directory leaf or `/` derived from Eon's authoritative launch directory;
    actions retain `tN`, and accessibility includes full launch-path context. Venus
    renders pill-shaped, separated tabs sized to shaped labels, capped near 280
    logical pixels at default typography. Long names use middle ellipsis;
    narrow tabs retain their number whenever it fits. Hover previews the launch
    path, and wheel scrolling works across the whole strip, including gaps.
    Selected fill and brighter text identify the active tab without an underline;
    keyboard focus adds a separate rounded outline.
  - Each pane retains its stable `pN` identity. Runtime supplies its label: the identity, two ASCII
    spaces, then the pinned name, otherwise the sanitized terminal title, otherwise the compact working
    directory, otherwise no name. The default style appends ` · DIRECTORY` when the terminal directory
    differs lexically from the tab's launch directory, without repeating a directory already used as the
    name. Context uses a relative path, or the compact path when shorter; compact paths use `~` for home
    and `~/` for its descendants. Labels preserve explicit offline, connecting and unavailable states.
    Program metadata is untrusted display text, never identity or command input.
  - Within one window and generation on the same boot, a tab or pane identity
    never names a different object, including after supervisor recovery. Flat
    recovery creates new synthetic tab and pane objects with IDs from the
    replacement supervisor's range (EON-C15). A saved ID absent from the current
    snapshot fails as a missing or stale target and changes nothing. Fresh
    windows start their tab and pane identity counters at 1 under EON-C15's
    lifecycle-lock creation rule. Displayed identity numbers can be long and
    need not be contiguous after supervisor replacement.
  - `eon pane rename PANE NAME [--json]` pins a name; `eon pane rename PANE --clear [--json]` restores automatic naming. `--` permits an option-looking NAME. Names are trimmed; an empty result clears the pin. Invalid names fail without mutation. Rename addresses an explicit pane anywhere in the addressed session and changes no session, tab, pane or popup selection or desktop focus. Window rename and clear actions use the same mutation. Pins follow the pane across moves, presentation detach/reattach and exact same-boot checkpoint recovery. Session inspection and action replies expose each pane's `label` and nullable `pinned_name`, independently of attention records. Each pane also has EON-C10's optional tag, with its rename, validation, lifecycle and JSON rules.
  - On each new or reopened full-Eon surface, `[terminal] pane_frames` in
    `config.toml` defaults to `true` and draws each pane as its own card,
    stacked without gaps in its column's allocated card area: a rounded border
    `[terminal] border_width` logical pixels
    wide (1 to 3, default 1) with pane-title rules as VEN-C8 describes, using
    its shared chrome title metric. Pane-card titles and the shared top line
    follow VEN-C8, including VEN-C18's tiny-window popup exception.
    Allocated column card areas keep one even gap (8 logical pixels at default
    typography, also their corner radius) from the window's sides and from
    each other; below them the footer's band
    is the margin, or one gap when hints are hidden. The tab pills keep the
    same gap from the window's left edge, in both modes, and are centred
    with the Eon Bar widgets as VEN-C21 describes. With pane frames on,
    each column has one continuous fill from the Stack tab contour to its
    rounded bottom. The expanded terminal's background color and opacity
    extend across the title rows and spaces between cards. The existing
    blur request and opaque gaps between columns remain. See VEN-C18 and
    VEN-C30 for popup and sidebar fills.
    Everything below the tab bar outside those fills, the gaps and footer band
    included, is the top bar's opaque color, so the bar, gaps and hints read as one
    frame. On a window too small for them the gaps
    yield before a terminal cell does. The selected pane's outline is
    `[terminal] focus_border_width` logical pixels wide (1 to 3, default 1).
    The selected pane's outline uses `[terminal] focus_color`, `preset:<name>` or `custom:#RRGGBB`, default
    `custom:#b207fb`. Pane hover and keyboard focus use VEN-C8's pill
    feedback. A selected popup or
    picker draws as one card over the same allocated area. `false` removes
    the card borders, title rules and frame (a popup keeps its outline over
    terminal background) while retaining label-only headers and their
    selection, hover and keyboard-focus feedback. Both modes
    preserve terminal-grid and picker geometry. eonbase receives no
    workspace-frame override. Requested initial grids account for
    the card gaps. Live surfaces retain their settings;
    malformed or duplicate values reject a new launch or replacement without
    stopping existing terminals. Eon supplies the default; Eon Runtime owns the
    strict boolean and launch projection; Venus owns geometry, rendering,
    input and accessibility.
  - Left/right traversal treats the visible columns of all tabs as one ordered
    strip: it moves between the active tab's columns, continues from the first
    or last column to the previous or next tab, and enters that tab at its
    nearest edge column (rightmost when moving left, leftmost when moving
    right), wrapping at the strip's ends; with one tab it wraps between that
    tab's columns. While a popup or picker covers a tab, traversal moves
    between tabs directly. Tab focus by position or identity keeps the tab's
    last selected column. Up/down
    traversal moves within the selected column and wraps when it has at least
    two panes. Singleton traversal and selecting
    the already-selected live identity succeed with an unchanged snapshot.
    Left/right remains available while a directory picker is open: the picker
    stays bound to its original live tab while another active tab presents its
    selected pane. Tab navigation by identity also remains available. Users can
    create panes in another tab and create additional pending tabs, each with
    its own picker under the current EONW protocol (EON-C10).
  - Popup focus by `uN` selects its owning tab and that existing popup in
    the addressed session, preserving pane and column selection and the
    popup's terminal, launch directory and current screen. It changes no
    shown session or desktop focus and starts, stops and sends nothing.
    A different transient popup covering the target tab refuses the action
    before any selection change. EON-C10 owns its CLI, target and Scrollback
    access rules.
  - Creating a column adds a column immediately right of the selected column,
    holding one new pane in the tab's launch directory, and selects it; in a
    tab without columns it acts exactly as creating a pane. Venus maps
    Ctrl+Alt+M to it and, in a tab with one to three columns, refuses it with
    a notice when a column would get fewer than 40 terminal columns. When
    bound (EON-C20), Alt+M adds a pane to the selected column.
  - Zooming shows the selected pane alone across the area all of the tab's cards
    cover, as one card with its label in the top edge; the tab's other panes keep
    running, hidden. Venus maps Alt+Shift+Z to it as transient
    window state that no session action, EONW field or attachment carries.
    Zoom ends with any change of the active tab, its panes or columns, or its
    selected pane, so Alt+H/J/K/L unzooms and then moves, and adding, closing or
    moving a pane ends it. Toggling again restores
    the same columns, widths and selection at the current window size. A tab
    with one pane refuses it with a notice; while a popup or picker covers the tab it does nothing,
    and a popup over a zoomed tab keeps its usual geometry. The active tab's
    pill and accessible name mark the zoom while it shows, not while a popup
    covers it. Like other fixed bindings, a popup configured on the key takes
    it. Venus owns zoom state, geometry, rendering, input and accessibility.
  - Moving the tab left/right swaps the active tab with exactly one adjacent
    tab; moving up/down swaps the selected pane with exactly one adjacent pane
    in the selected column. Moving the selected pane sideways places it in the
    neighbouring column's stack directly below that column's expanded pane,
    expanded; the source column expands its following pane, otherwise its
    preceding one, and disappears when emptied. Past the tab's outer column a
    pane from a stack opens a new column at that edge while the tab has fewer
    than four columns; a pane alone there, or a fifth column, stops quietly.
    Moving a pane sideways, up or down is unavailable while a popup or picker
    covers the tab.
    The moved stable identity remains selected and keeps its terminal. Movement
    stops quietly at ordered edges and remains unavailable in the picker-bound
    active tab. Venus maps Ctrl+Alt+Shift+H/L, Ctrl+Alt+K/J and Ctrl+Alt+H/L
    directly to these actions without a mode; `eon pane move left|right` sends
    the same sideways move through the current EONW protocol (EON-C10).
    Run from an Eon terminal, `eon tab move`, `eon pane move` and
    `eon pane create` act on the calling terminal's tab
    and pane instead of the active tab and its selected pane (EON-C10).
    Explicit close targets follow the close rules below.
  - Closing names an exact live `tN` in the addressed session (EON-C10),
    whether or not that tab is active. A close of a background tab preserves
    the active tab's identity, selected column and pane, shown and selected
    popup, and desktop focus. It does not show a hidden session. A
    non-final pending tab first stops its exact picker, then disappears;
    remaining selection follows the ended-terminal rules below. Eon
    stops the tab's pane and popup terminals together, under one shared
    five-second bound, and prunes each confirmed end, in tab order, through
    the normal terminal-exit owner. Complete success removes the tab with the
    same deterministic focus rule as natural exit. If any stop fails, the
    action reports failure, and every terminal whose end was not confirmed
    stays represented in the partially pruned tab. A terminal that ended
    naturally during the request is reconciled and pruned as an exit rather
    than reported as a successful Stop.
    Closing the final tab of the window's last session (EON-C33) ends the
    window. Eon stops its pane and popup
    terminals as above, then, as Stop does, any run of the generation that no
    tab tracks; once every stop is confirmed it ends the generation, as when
    the last terminal exits. The reply is EONW `Ended`, and Venus then exits.
    While other sessions remain, closing a session's final tab stops that
    tab's pane and popup terminals and removes the session; if it was shown, the
    most recently shown remaining session is shown. The reply is that
    snapshot, and the window stays.
    A failed tab stop keeps the window
    and its remaining terminals, as a partial close does; a failed stop of an
    untracked run fails as Stop does. `[session] warning_close_last_tab`,
    true by default, makes the CLI ask first (EON-C10) and makes a final close
    from Alt+Shift+W, the bar's Close tab button or Alt+W first show a Venus
    prompt: "Close the last tab? This quits the window and stops N
    terminals." It lists the tab's panes and popups by title from the current
    snapshot, then "Enter Quit · Esc Cancel", then the hint line "Alt+Shift+D
    keeps it running instead" when that shortcut is available (EON-C20,
    VEN-C8). The admitted detach shortcut works while the prompt is open. While
    other sessions remain, the prompt shows too, with EON-C33's wording:
    "This closes session NAME and stops N terminals." and "Enter Close ·
    Esc Cancel". For the last pane with remaining popups, the prompt
    instead reads "Close the last pane?" and says that closing it may quit
    the window or close the named session if no popup stays open, with
    "Enter Close · Esc Cancel". The prompt follows the current snapshot, so
    an open prompt re-words when the session count or the target's popups
    change. If the snapshot gains a tab
    while the prompt is open, Enter closes only the named tab and the window
    stays. When the setting is false, a final close happens at once.
    Venus receives the setting as a launch argument (VEN-C8).
    Venus maps Alt+Shift+W directly to this stable-target action; lowercase
    Ctrl+W remains terminal input. When dispatched under VEN-C8,
    Alt+Shift+D detaches every session together without asking; attach
    then shows the last shown session
    (EON-C11). Closing the window itself quits it as Alt+Shift+Q does, prompt
    included, and a close request while the quit prompt is open leaves it
    open; where there is no Quit key (eonbase), while the session is
    unavailable, or while it refuses refreshes after a failed Stop, closing the
    window detaches as Alt+Shift+D does. A close request carries no reason, so
    a desktop that closes each window at logout, such as KDE Plasma 6, quits an
    idle window and shows the prompt on a busy one. A desktop that ends the
    session without closing windows first detaches the window as control loss
    does (VEN-C14). Detaching keeps Eon from stopping the terminals. Whether
    they outlive a logout depends on the system, and Eon does not promise it
    (EON-C15).
    Each time a full-Eon window detaches this way, its supervisor sends one
    non-activating desktop notification titled "Eon window NAME is still
    running", NAME being the window's EON-C23 name. Its body says how many
    live terminals keep running, counted as EON-C23's `this` terminals, and
    how to return: "Open Eon to return." in the default namespace, or "Run
    `eon window attach ID` to return." in an independent window. When the
    notification service advertises the `actions` capability, the
    notification offers Quit; otherwise its body ends "Run `eon window stop ID`
    to stop it.", with the full typed EON-C23 ID of the independent window or
    exact default-namespace lifetime. A failed Stop's notification names the
    same command. A pre-v52 window can still emit its original bare-hex hint.
    A v52 or later CLI rejects that bare operand (exit 2). Use the hint with
    the emitting build, or obtain the typed ID from `eon window ls --json`
    and use it with `eon window stop`.
    A notification that offers actions carries the `resident` hint.
    Quit shows a confirmation titled "Quit NAME?" that says how many
    terminals stop and offers Quit and Keep running. The confirmation
    replaces the notification in place, or arrives as a new notification
    when the service removed the notification on the action. Quit stops the
    window with the Stop that `eon quit` uses (EON-C11); a failed Stop says
    so in a notification, and the window stays for a retried Stop (EON-C11).
    Keep running closes the notification and stops nothing. Eon acts only on
    actions sent by the bus connection that issued the notification, for
    the notifications this supervisor sent; it replaces and closes a
    notification only there, and forgets it when that connection gives up
    the service's bus name. A later detach of the same window replaces its
    notification, and attaching the window closes it; a close the service
    fails is retried at the next attach or end, and a detach before then
    replaces the notification. Ending the window closes it as a best effort,
    waiting at most 500 ms. A missing or failing notification service sends
    nothing and does not delay the detach, and a later detach tries again. A
    Venus crash sends none, nor does a detach while the supervisor is
    stopping. Linux only; on macOS a detach sends no notification.
    When dispatched under VEN-C8, Alt+Shift+Q quits the window. Venus
    sends the Stop that `eon quit` uses
    (EON-C11) for the window's generation, which ends every session, and
    exits once it is confirmed. While the snapshot lists a busy terminal
    (EON-C11), Venus first shows a prompt in the final-close prompt's style:
    "Quit this window?", "This stops N terminals; M still running." (the
    second part is left out while nothing is busy), the busy terminals by name
    from the current snapshot and how many more are busy, then "Enter Quit ·
    Esc Cancel" and, when the shortcut is available (EON-C20, VEN-C8),
    "Alt+Shift+D keeps it running instead". The admitted detach shortcut
    works while the prompt is open. N counts the window's live terminals
    (EON-C23); without that count the subtitle reads "This stops every
    terminal of this window.". While no terminal is busy it quits without
    asking, as `eon quit` does, deciding on the next snapshot so that a
    command started since the last one still asks;
    `[session] warning_close_last_tab` does not apply. While a Stop is in
    flight, Alt+Shift+Q and Enter do nothing. A failed Stop keeps the window
    and shows the failure, and Alt+Shift+Q then tries again.
    eonbase has no Quit key.

    Tab and pane CLI closes also use EON-C10's target-scoped busy confirmation,
    independently of `warning_close_last_tab`; a column close always needs
    consent, under the rule below, whatever that setting is. Venus's Stack
    Close button always asks under that rule (VEN-C8); its native pane and tab
    close actions ask only before a final close. A native confirmed close sends its named
    close action without first selecting the named tab. If that tab became
    background while the prompt was open, the current active tab stays active.
  - Closing a pane names an exact live `pN` in any tab of the addressed
    session (EON-C10), independently of the caller's tab and the active tab.
    Eon stops that pane's terminal and prunes its confirmed end through the
    normal terminal-exit owner, so its column, its tab and focus follow the
    ended-terminal rules below. While a popup or picker covers the target
    tab, a close without a calling terminal is unavailable. A validated
    calling terminal of the addressed session may close an exact pane
    beneath a popup, leaving it shown while panes remain. The last pane
    can be closed beneath a keep-alive popup and follows the ended-terminal
    rule below. A transient popup covering the last pane still makes its
    explicit close unavailable. A close in a background tab
    preserves the active tab's selection and popup and never shows another
    session or moves desktop focus. A close in the active tab keeps every
    surviving selected identity when possible and otherwise follows the
    ended-terminal rules. If the pane's stop is unconfirmed, the close
    reports failure and keeps the pane. If popup cleanup fails after the
    pane's end is confirmed, the close reports failure with the pane
    removed and unconfirmed popups tracked under the ended-terminal rules.
    A terminal that ended naturally during the request is reconciled as an
    exit. When bound (EON-C20), Venus maps Alt+W directly to the
    selected pane without a mode;
    `eon pane close PANE` sends the same target-bearing EONW action.
  - Closing a column sends `CloseColumn { pane, consent }` through the current
    EONW protocol (EON-C10). One request closes every pane of the column that
    holds the named live pane. What it would stop is its scope: that column's
    panes' terminals, with the end `column`; or, when the column is its tab's
    only column and that tab is its session's only tab, every terminal of the tab, popups
    included, with the end `session` while other sessions remain (EON-C33)
    and `window` otherwise. With the end `window` the scope also lists every
    live run of the generation that no tab tracks, such as a terminal that
    became ready after its start timed out. While a popup or picker covers
    the tab, a close without a calling terminal is `unavailable`, and a
    validated calling terminal may close any column except the tab's only
    one. An
    unknown pane fails `unknown-pane`; a scope whose untracked runs cannot be
    listed fails `column-close-failed`. Both stop nothing.

    A column close always needs consent, whatever its terminals run and
    however many they are, because it stops several terminals at once. A
    request without a consent stops nothing and answers `Confirm` with the
    scope: the generation, the pane, the end, the session's name, each pane
    and popup terminal with its run ID, its name and whether EON-C11 classes
    it busy when the answer is built, and each untracked run with its
    terminal ID and run ID. A run ID names one start of a terminal and is
    never reused, where a terminal ID can be after a failed start. The busy
    marks inform the person and never decide whether a close runs. A consent
    names a generation, run IDs and an end. Runtime stops terminals only
    when, as the close runs, the consent's generation is the window's, its
    run IDs are exactly those of the scope's terminals and untracked runs,
    and its end is the scope's end; otherwise it stops nothing and answers
    `Confirm` with the current scope. So a consent never covers a pane that
    joined the column, a column the pane moved to, a column a pane has left,
    a terminal started under a listed terminal's ID, a close that became or
    stopped being a final close, or a run it did not name: each answers
    `Confirm` again. Work that starts in a listed run after the answer is
    inside the consent.

    A client sends a consent only on Enter in Venus's prompt, once that
    prompt's list has been presented for its confirmation delay (VEN-C8), or
    on the CLI's `--yes` (EON-C10).
    A matching close stops exactly the consented runs, together, under one
    shared five-second bound, and prunes each confirmed end as a pane exit,
    so the column leaves its tab and selection moves as when a column's last
    pane exits; with the end `session` it removes the session as final-tab
    close does. It leases the listed untracked runs before it stops
    anything, and a lease that fails stops nothing. Unlike tab and pane
    closes, a column close never stops a run the consent did not name: once
    the stops are confirmed and no terminal of the window remains, it ends
    the generation only if no other run of the generation is live. A run
    that appeared in between is left running; the close then fails
    `column-close-failed` naming it, and the window stays for a Stop, as an
    incomplete Stop does (EON-C11). A terminal that does not end fails
    `column-close-failed` and stays in its tab.
  - When an established tab's last pane ends, on its own or by a pane
    close, Runtime applies EON-C11's busy-close test to every remaining
    popup terminal. If any are busy, it keeps the tab and shows its most
    recently shown busy popup. Keep-alive popups stay running. If that
    selection displaces a shown idle transient, Runtime first confirms
    that transient's stop. If the stop fails, it keeps the transient shown,
    preserves the busy popup, and reports the failure. A never-shown
    popup follows those already shown, in the tab's existing popup order.
    After in-place supervisor replacement, the restored shown popup starts
    the new show order and remaining popups fall back to inventory order.
    If all are idle, it stops the remaining popup runs together and closes
    the tab after their ends are confirmed. Automatic popup stops share a
    five-second bound. A failed stop keeps the unconfirmed runs tracked and
    shows a surviving popup. A requested close returns the failure. On a
    natural exit, Runtime records the failure in its window diagnostic log.
    The same rule applies when a pane-less tab's shown popup ends on its
    own. An explicit close of a tab, column or session or dismissal of a
    transient popup stops only its own scope. When its confirmed ends
    leave a tab with only surviving popups, Runtime shows a
    survivor, preferring the most recently shown busy one if available.
    The transition changes no other tab's popup, shown session or desktop
    focus, except for the focus rules on removal below.
  - Outside EON-C15 recovery, every published tab has a pane or a selected
    live popup belonging to that tab. Recovery can retain stopped slots and
    an inert tab until explicitly changed or the window's final live run ends.
    A pending tab shows the Project chooser under EON-C18. On a normal
    terminal exit, the ended pane and any empty tab are removed. Focus moves
    deterministically to the same identity when possible, otherwise the
    following sibling at the removed index, otherwise the preceding
    sibling. A session left empty
    while other sessions remain is removed, and if it was shown, the most
    recently shown remaining session is shown (EON-C33); the last session
    left empty closes Venus and the supervisor. A column whose last pane ends disappears; if it
    held the selection, selection moves to the following column, otherwise the
    preceding one.
  - In flat recovery, runs sorted by their positive canonical terminal
    numbers, project into one column of a new synthetic tab, with a new pane
    object for each run and the first pane selected. Their IDs come from the
    replacement supervisor's range under EON-C15. This does not restore prior
    topology or launch-directory policy. A pane's identity number need not equal
    its terminal's number.
  - New current-generation full Eon surfaces omit the redundant native title
    bar while retaining the selected terminal title for compositor semantics.
- **Important failures:** Unknown or stale identity, a close target outside
  the addressed session, pane close under a popup or picker without a
  calling terminal or under a transient popup when naming the tab's last pane,
  creating a fifth column,
  durable close in the picker-bound tab, invalid transition, unavailable
  endpoint, duplicate identity, or partial
  recovery leaves accepted topology unchanged. A request ID repeated within
  the last 256 accepted mutations never repeats a stop, and a replay naming a removed tab cannot close its successor.
  A final close never ends the generation until every terminal stop is
  confirmed, and a repeated request ID never ends it twice.
  Picker-stop failure changes no topology; durable partial-stop behavior is the
  explicit result above. Exhausted pane numbers fail before terminal start;
  unknown or repeated terminal-exit notices remove nothing; losing a view never
  silently stops or substitutes a terminal. Rejected session actions retain
  their explanation across unchanged polls and announce it without moving
  terminal focus; a changed session retires the notice, but a snapshot that
  differs only in EON-C31 attention or `sidebar` keeps it and disturbs no
  navigation, scroll or attachment.
- **Owner:** Eon Runtime session topology, identity, focus, pruning and action
  enforcement; Eon supplies product defaults/policy. Orbit owns terminals and
  Venus owns native materialization.
- **Consumes:** the EONW session/popup values in EON-C10, Orbit terminal
  identities/endpoints and Venus `VEN-C8`.
- **Boundary:** No arbitrary split tree, vertical splits, column resizing,
  arbitrary reorder target, cross-tab pane movement, picker relocation, layout
  restoration beyond EON-C15's same-boot checkpoint, a per-pane terminal restart action, closing tabs or panes
  outside the addressed session, terminal content/history, provider state
  (except EON-C31's attention values), plugin surface, remote access,
  reconstructed terminal state, or notifications other than the
  detach notice and EON-C31's attention notices.
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** Topology and pruning
    (`delayed_second_cli_receives_committed_workspace_and_controls_three_sessions`,
    `session_exit_prunes_the_workspace_and_the_last_exit_closes_eon`,
    `replacement_eon_adopts_exact_runs_and_projects_numeric_workspace`,
    `pending_tabs_keep_independent_pickers_and_close_only_the_selected_tab`);
    movement and close (`round_trips_v4_movement_without_widening_v3`,
    `round_trips_v4_tab_close_without_widening_v3`,
    `reorder_parser_accepts_only_each_workspace_axis`,
    `close_parsers_require_one_stable_identity`); pane frames
    (`configured_pane_frames_reach_only_workspace_launches`,
    `pane_frame_option_is_a_strict_single_boolean`); Venus labels and
    accessibility order (`tab_directory_labels_use_current_position_and_bounded_path_context`,
    `pane_metadata_label_is_bounded_safe_and_has_honest_fallbacks`,
    `workspace_accessibility_order_matches_tabs_then_one_expanded_pane`).
    Installed checklist items 3 and 4.
  - **Final close and detach (`eon-pg67`):** Final tab and final pane close,
    ending the window, are covered by
    `closing_the_final_tab_ends_the_window_and_its_terminals`,
    `delayed_second_cli_receives_committed_workspace_and_controls_three_sessions`
    and `pane_close_targets_the_active_tab_and_prunes_like_an_exit`; the Venus
    prompt and its launch argument by
    `close_prompt_asks_only_for_a_window_ending_close` (renamed
    `close_prompt_asks_for_a_final_close` by
    `eon-workspace-switching-shn4.7`),
    `shortcut_viewer_clamps_scroll_and_keeps_fixed_dismissal_space`,
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog`,
    `pane_frame_option_is_a_strict_single_boolean` and
    `venus_receives_workspace_endpoint_only_in_workspace_mode`. The
    first-detach notice (`eon-first-detach-notification-a0p3`) has no
    automated test, since the test sandbox has no D-Bus. Installed proof
    (`eon-prove-close-and-detach-batch-bf8t`): edge
    `22915af5dca41f87e706ad548c0506f79c17648f`, whose build is the installed
    `eon` profile `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`
    (EONW 18), on x86_64 Linux in a private headless Sway (1280x720) with a
    private D-Bus. With the warning on,
    Alt+Shift+W, the bar's `×` and Alt+W on the final tab's last pane each
    showed the prompt listing `p1`; Escape kept the window and its terminal,
    and Enter ended the window with no Orbit terminal of that generation
    left. With `warning_close_last_tab = false`, Alt+Shift+W ended the window
    at once. Alt+Shift+D from the prompt and from the workspace detached the
    window with its terminal live, and `eon attach` returned to the same
    `session-1` each time. On a fresh state directory, with a stub
    notification server recording each request, the first detach sent one
    notification with no actions, and the second sent none. In a second fresh
    run with the mako 1.11.0 notification daemon, detaching an independent
    window displayed the notice while keyboard focus stayed on the remaining
    window, whose terminal took the next typed command; a second detach added
    no notification. In an
    independent window, Commands > Quit this window asked to stop that
    window's terminals and, confirmed, ended only that window; the default
    window kept its terminal and its Orbit process.
  - **Stops together (`eon-8wh7h`):** the stop step every close shares
    stops its terminals together: seven that each take Orbit's 500 ms grace
    stop in under 2.5 s, the confirmed ends come back in close order, and
    only an unreconcilable terminal stays tracked, in its place
    (`a_close_stops_its_terminals_together_and_keeps_only_the_unended`).
    Two runs whose cleanup never completes hold it for one shared
    five-second bound, not one each
    (`a_close_waits_for_unreconciled_ends_within_one_shared_bound`).
  - **Quit key (`eon-7cf0y.3`):** the busy rule, the Stop, its retry after
    `stop-incomplete` and the Enter hold by `quit_asks_only_while_busy`,
    `quit_progress_follows_workspace_events` and
    `a_second_enter_reaches_nothing_while_a_stop_is_in_flight`; the prompt's
    wording and rows by `quit_prompt_words_counts_and_lists_busy_terminals`
    and its AccessKit alert by
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog`; Stop's
    lifecycle reply by `workspace_worker_reads_stop_as_a_lifecycle_reply`;
    the ignored native regression
    `quit_prompt_refreshes_and_a_stop_in_flight_holds_enter` on a private
    headless Sway. On code tree
    `bceda181484faa57079edec69284981de748d7e0` (edge `6908903`),
    `eon-test -p yazelix-venus` passed 170 + 75 + 21. Full `eon-test` passed
    every target across two runs at load 25 to 31: two timing-bound tests
    outside this change, `bound_io_accepts_einval_only_after_peer_hangup` and
    `concurrent_launches_converge_and_generation_stop_is_owner_routed`, each
    failed in one run and passed in the other and alone. Clippy and the
    Darwin clippy of `yazelix-venus` were clean. Installed proof: that tree's
    `nix build` gave
    `/nix/store/n907id3sg8sramk8sd2bb1qgaqqsvi44-eon-0.1.13`, x86_64 Linux,
    private headless Sway at 1280x720. On an idle window Alt+Shift+Q ended
    the window with no prompt. With p1 running `sleep 600` it showed "Quit
    this window?", "This stops 1 terminal; 1 still running." and
    `Pane  p1  ~/w> ^sleep`, and Escape kept the window. With the Agent
    popup busy too the prompt read "This stops 2 terminals; 2 still
    running.", re-worded to "1 still running" when p1's command ended, and
    Alt+Shift+D detached with the terminals live. After `eon attach`,
    Alt+Shift+Q and Enter ended the window. The session had no notification
    daemon, so whether quitting sends a desktop notification was not
    observed.
  - **Current source checks:** Runtime covers independent pending Files pairs,
    exact pane close, label precedence, and observer release. VEN-C8 lists
    the Reserved Stop, column and zoom checks and the corner-opacity gap.
- **Open proof:** Columns (`eon-splits-opwv`): runtime topology and the
  create-column request and snapshots (introduced in EONW v10) are covered by
  `columns_hold_accordions_traverse_into_tabs_and_collapse_on_exit`,
  `create_column_in_a_popup_only_tab_never_overfills_a_neighbor`,
  `column_moves_stay_in_their_column_popups_skip_columns_and_the_cli_reports_positions`
  and `messages_keep_their_wire_bytes`; Venus layout, the create-column mapping and the 40-column
  threshold by `columns_sit_side_by_side_and_zoom_only_the_selected_pane`
  (renamed from
  `columns_sit_side_by_side_and_keep_the_selected_column_primary`),
  `direct_workspace_shortcuts_use_stable_eon_actions` and
  `each_column_keeps_forty_terminal_columns`; isolated installed dogfood of
  `/nix/store/86755wd8yc9b63j6lwvic6grpslyg6kk-eon-0.1.1` on x86_64 Linux, on a
  private headless Sway (`eon-splits-opwv` slice 4) observed live columns,
  traversal into tabs, click selection, per-column resize, column removal,
  detach and reattach, popups over columns, and both refusal notices.
  Bounded Linux reader qualification remains pending. The Rune-hosted Venus
  client leaves terminal text, caret and selection unavailable to native
  assistive clients pending eon-m0vq6's Yazelix/eon-rune implementation and
  accepted Eon integration proof under VEN-C1. This work does not wait on
  upstream. Earlier Orca observations, including those with unmodified
  upstream Orca `d13f83dcf230fe1e66f1ed6dbfbf057840f55a6a` and [the #757
  correction](https://gitlab.gnome.org/GNOME/orca/-/commit/f0189cbf9e97208b7aceada7602bf00d2172aad3),
  apply only to their recorded pre-cutover client. Chrome accessibility, named
  Open/Copy link actions, and all workspace, CLI and consent guarantees remain
  required. Native selected-Orbit crash continuation and the rejected-action
  notice retain their separately scoped proof requirements.
  Cards (`eon-gapped-rounded-cards-txco`, whose commit is the revision): Venus
  `column_backgrounds_cover_the_gaps_between_cards` and the card geometry in
  `columns_sit_side_by_side_and_keep_the_selected_column_primary`,
  `eon_workspace_becomes_one_bounded_native_accordion`,
  `shared_popup_projection_keeps_hidden_work_and_one_input_surface` and
  `each_column_keeps_forty_terminal_columns`; isolated captures of
  `/nix/store/ynwck9giph648rs66phkwqdigs8jarmj-eon-0.1.1`, built before the
  rebase that landed, on x86_64 Linux, on a private headless Sway (1920x1080,
  scale 1) observed one, two,
  stacked and four columns, hidden hints, a popup and `false`, with painted
  gaps and no corner meeting a window edge, tab pill, label or the footer.
  The bar-colored frame (`eon-tubj`, whose commit is the revision): Venus
  `frame_fills_everything_outside_the_cards` and
  `framed_card_corners_stay_opaque`; isolated captures of its own build
  (`x6g2bbh6`, a shortened store path) sampled the top bar, gaps, outside the
  corner curves and the footer band at
  `#0a0d14`, the cards darker, and `false` unchanged. The tab inset
  (`eon-gv1r`, whose commit is the revision): Venus
  `popup_outer_chrome_reuses_the_pane_stack_rectangle` at default and small
  typography plus the original tiny-window cases; captures put the first pill
  and first card both 8 pixels from the left edge, the pill 8 from the top and
  8 above the cards. For the frame and the inset, their
  beads give only shortened store paths (`x6g2bbh6` and `a4ixmmzg`), so the
  installed appearance is unproved.
  Pane close (`eon-close-pane-onwi`): runtime
  `pane_close_targets_exact_ids_and_prunes_like_an_exit` (renamed from
  `pane_close_targets_the_active_tab_and_prunes_like_an_exit`), the real-binary
  Stop, deduplication and final-pane close (a refusal at `cfeb8b8b`) in
  `delayed_second_cli_receives_committed_workspace_and_controls_three_sessions`,
  `messages_keep_their_wire_bytes`,
  `requests_keep_their_tags_and_reject_malformed_actions`,
  `close_parsers_require_one_stable_identity` and Venus
  `direct_workspace_shortcuts_use_stable_eon_actions`; isolated dogfood of
  `/nix/store/vqqswva66bd4cs67f42w366gjn1cr7jy-eon-0.1.1` on x86_64 Linux, on a
  private headless Sway (1280x720) closed a column's only
  pane, a stacked pane and a non-final tab's only pane with Alt+W, each pruned
  as a natural exit, and refused the final pane with the rejected-action
  notice.
  Sideways pane moves (`eon-sideways-pane-moves-k9ca`): runtime
  `sideways_pane_moves_join_neighbor_stacks_split_at_edges_and_drop_emptied_columns`,
  `pane_moves_refuse_covering_popups_without_changing_tabs` (up/down too since
  `eon-popup-covered-pane-reorder-iw2k`),
  the real-binary `eon pane move right` in
  `delayed_second_cli_receives_committed_workspace_and_controls_three_sessions`,
  `sideways_pane_moves_reject_malformed_requests`,
  `messages_keep_their_wire_bytes`,
  `reorder_parser_accepts_only_each_workspace_axis` and Venus
  `direct_workspace_shortcuts_use_stable_eon_actions` and
  `sideways_moves_open_a_column_only_for_a_stacked_outer_pane`; isolated dogfood
  of `/nix/store/8qrdk3fj6y9jr2lrlgz09q0dnz8lvxd5-eon-0.1.1` on x86_64 Linux, on
  a private headless Sway (1280x720) split
  stacked panes into new right and left columns, left a lone edge pane in
  place, joined a lone pane below the neighbour's expanded pane, showed
  the 40-column notice for a third column, refused a move under the Git popup
  with the rejected-action notice, and moved a tab left and back with
  Ctrl+Alt+Shift+H/L.
  Zoom (`eon-zoom-selected-pane-e2pv`, whose commit is the revision): Venus
  `zoom_names_the_tab_column_count_and_selected_column`, the zoomed scene in
  `columns_sit_side_by_side_and_keep_the_selected_column_primary` and
  `zoomed_tab_names_the_zoom_and_lists_only_its_column`; isolated dogfood of
  `/nix/store/0xfszyi3wv2pkq3h01zrah9jxjdrb5z6-eon-0.1.1` on x86_64 Linux, on a private
  headless Sway
  (1280x720) zoomed the second of two columns, showed the `· zoom` pill, sent
  typed input to the zoomed terminal, kept a counter in the hidden column
  printing (8 before, 24 after), restored both columns on Alt+Shift+Z, and
  ended the zoom on Alt+H.
  Installed AT-SPI labels and broader reader use remain open. These checks do not establish uninterrupted picker rendering,
  fractional-scale, wider compositor or non-systemd coverage.
  Close by ID without moving focus (`eon-agent-parity-a9g0.3`, whose commit is
  the revision): runtime `background_tab_close_preserves_foreground_state`,
  `pane_close_resolves_any_tab_without_selecting_it`,
  `pane_close_targets_exact_ids_and_prunes_like_an_exit`,
  `background_close_retains_popup_and_last_pane_guards`,
  `workspace_set_refuses_foreign_targets` and
  `hidden_callers_close_only_their_workspace_without_showing_it`; CLI
  `close_parsers_require_one_stable_identity`,
  `close_question_is_target_scoped_and_conservative` and
  `close_question_combines_busy_and_final_warnings_once`; real-binary
  `cli_closes_background_ids_and_preserves_the_presented_workspace`,
  `cli_busy_background_close_confirms_refuses_and_cancels_without_focus`,
  `cli_idle_background_close_ignores_other_busy_tabs` and
  `cli_close_preserves_workspace_scope_and_final_close_results`. Isolated
  installed observation of the built package (code tree `6a89e36`, whose
  `nix build` gave `/nix/store/pgm8dy6678g9kf4swpxpciwxd0hasspj-eon-0.1.18`,
  x86_64 Linux, private headless Sway, D-Bus session, home and runtime
  directory): with the native final-close prompt for t1 held open,
  `eon tab create` added t2 and then t3, leaving t3 active. Enter closed only
  t1 and ended only its terminals, and t3 stayed active, where selecting t1
  first would have left t2 active. Escape on the prompt kept the tab, and
  Enter on the last tab ended only the private window. No automated test
  drives Venus's `send_close`.
  Re-proof of EON-C8 on the Rune-hosted beta candidate remains under
  eon-igae.7.5. eon-igae.7.1 retains crash-continuation and rejected-action
  observations. eon-igae.8 and eon-igae.8.2 retain beta reader qualification
  for chrome names/actions, named Open/Copy link actions and bounded failure
  notices, including the Orbit-loss alert when the selected attachment has no
  current Scene. The alert and left-to-right heading order have landed
  implementation coverage. Native reader observation on the exact beta
  candidate remains pending. Terminal text, caret and selection are the
  explicit VEN-C1 gap. eon-m0vq6 owns restoration. No earlier reader receipt
  proves the Rune client.
  Typed IDs (`eon-tlam2`): extend
  `notice_names_the_window_counts_terminals_and_falls_back_to_targeted_stop`
  and `failed_stop_names_the_exact_window_to_retry`. The v52 parser must
  refuse an old bare hint and accept a full typed hint.

## EON-C9 — Managed shell environment

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S4): `eon config path` and `eon config dir`
  replace `config-path` and `config-dir`.
  Amended on 2026-11-10 (approved by Lucca, relayed by eon-overseer) by `eon-xodrj.3`: Eon's packaged Helix is
  built without Steel, and a configuration root whose path is not valid UTF-8
  no longer fails Helix launch.
  Amended on 2026-11-10 (approved by Lucca, relayed by eon-overseer) by `eon-igae.17.1`: the `no-helix` product package
  selects no Helix.
  Amended on 2026-11-11 (approved under Lucca's “auto-decide”, relayed by eon-overseer) by `eon-ckaya`: managed Starship
  prompt calls use a packaged default without a leading blank line when
  neither an explicit config path nor the person's home config exists.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's standing delegation) by `eon-configurability-qkq8.13`: offline configuration checking
  with structured JSON diagnostics.
  Amended on 2026-11-19 (approved by eon-lead under Lucca's 2026-11-19 rule) by `eon-9iriq`: the Google quota reader drops Codex's `C.UTF-8` locale
  names without asking the desktop session.
  Amended on 2026-11-21 (approved by eon-lead under Lucca's delegation) by `eon-260mh.2.3`: children the supervisor starts no longer inherit a
  Neovim server's `NVIM` or `NVIM_LISTEN_ADDRESS`.
  Amended on 2026-11-26 (approved by eon-desk under Lucca's standing 2026-11-13 delegation) by `eon-rxdur`: `eon import nova` creates an absent
  Eon `config.toml` from Nova's configuration and otherwise changes no file.
  Amended on 2026-12-01 (approved by eon-desk under Lucca's delegation, relayed by eon-lead) by `eon-11iaw`: `config.toml` discovery in config help.
  Amended on 2026-12-11 (approved under the owner's delegation) by `eon-w958v`:
  `eon config check [--json]` reports all four configuration warning codes,
  and unknown `keys.release` entries and `agents.terminal_access` strings
  follow EON-C28 instead of failing configuration load.
  Amended on 2026-12-12 (approved under the owner's delegation, 2026-12-12) by `eon-zbsip`: string settings consumed by launch arguments, paths, or update
  targets reject decoded NUL bytes with the setting key and escaped value.
  Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-0w5w1`: the Atuin on the person's PATH comes before the bundled one.
  On 2026-12-22 eon-desk also approved the exception for Atuin's PTY proxy.
  Amended on 2026-12-22 (approved by eon-desk) by `eon-r0ydh`: configuration checks report a deprecated key that is set, with the code `deprecated-key`.
- **Consumer:** People and agents inspecting Eon configuration defaults and
  paths, checking configuration or importing Nova configuration, Eon terminals
  launched under Nushell or Bash,
  and every terminal, popup, Venus and quota reader the supervisor starts.
- **Trigger:** Eon prints configuration defaults or paths, checks or imports
  configuration, or constructs a child launch environment.
- **Result:**
  - `eon config defaults` prints a TOML configuration representing this build's
    defaults, with comments explaining defaults that require omission or remain
    Eon-owned. `--json` prints the same configurable values as a nested JSON
    object using the configuration's table and key names. Optional fields whose
    default is omission remain omitted in both formats. Loading the printed
    TOML produces the same configuration policy as an empty configuration. The
    command does not read the user's configuration, prepare directories, contact
    a supervisor or start children. Successful output exits 0 with no stderr
    output; invalid syntax exits 2 and output failure exits 1.
  - `eon config check [--json]` reads `config.toml` in the configuration root and
    validates it with Eon Runtime's configuration parser and fallible configuration
    resolvers, using this build's defaults. It does not create directories, write
    configuration, contact a supervisor or start children. A missing file uses the
    defaults. Configuration that validates exits 0; root-discovery, file-read and
    configuration-validation failures exit 1. Human success names the file on stdout;
    failure names the file when its path is available and gives the original error
    on stderr, including the key or source location when available. With `--json`,
    success and these failures print one EON-C10 versioned object (`schema_version: 1`)
    on stdout with `path` (the absolute file path, null only if root discovery failed),
    `valid` (boolean), and `error` (null on success, an object with `code` and `detail`
    on failure), and no stderr.
    `invalid-configuration` identifies parser/resolver failures;
    `unreadable-configuration` identifies root-discovery/read failures. `detail`
    contains the diagnostic described above. Consumers allow additional fields.
    Invalid arguments exit 2 using usage stderr, or EON-C10's JSON error on stdout once `--json` is recognized under EON-C10. Other stdout write failures exit 1
    with a diagnostic on stderr; a closed pipe retains the validation exit status
    without a diagnostic. Checking configuration does not establish availability
    of external programs, files or services used at runtime. It checks settings
    Eon would reject at startup or during later use. Decoded U+0000 (NUL) bytes
    are rejected by the consuming resolvers for `terminal.focus_color`,
    `terminal.cursor_trail_color`, `bar.disk_path`, `updates.nix_profile`,
    `updates.nix_entry`, `updates.bundle_prefix`, `updates.allowed_signers`,
    `shell.command`, `editor.command`, and enabled `popups.<id>.command`,
    reporting the dotted setting key and escaped value (other consumed string
    settings continue to reject NUL through their existing enum, shortcut, or
    control-character checks). Unknown keys, EON-C28 warn-and-skip list and
    trust values (`bar.widgets`, `keys.release`, `agents.terminal_access`), and
    disabled popup settings keep their existing behavior. After a successful typed
    parse, it reports each configuration warning (unknown setting keys,
    skipped unknown list values, unknown trust values resolved closed, popup
    bindings on reserved focus keys, and deprecated keys that are set), even if
    a resolver rejects a known value. Root-discovery, read and typed-parse
    failures yield no warnings.
    Warnings leave the exit status unchanged.
    Human mode writes each warning to stderr before any validation error.
    Each JSON validation report (`path`, `valid`, `error`) includes `warnings`,
    an array of objects with `code` (`unknown-key`, `unknown-list-value`,
    `unknown-trust-value`, `reserved-focus-key`, or `deprecated-key`), `key`
    (the dotted setting name) and `detail` (the human warning, including the
    file). Consumers allow new warning codes; invalid arguments use EON-C10's
    error-only envelope.
  - `eon config path` creates the configuration root if it is missing and
    prints the absolute path of the settings file `config.toml` inside it,
    without creating or reading that file. `eon config dir` creates the root
    the same way and prints its absolute path. On success both exit 0 with one
    line on stdout and no stderr output; other arguments exit 2. A root that
    cannot be resolved or created, or a stdout write that fails for any reason
    but a closed pipe, exits 1 with the reason on stderr; a closed stdout pipe
    still exits 0 with no stderr output. `eon config --help` names `config.toml`
    beside `config path` and `config defaults`.
  - `eon import nova [--from PATH] [--dry-run] [--json]` reads Nova's root
    `config.toml`: `PATH`, else the first of `$YAZELIX_CONFIG_HOME/config.toml`,
    `yazelix/config.toml` under an absolute `$XDG_CONFIG_HOME`, or
    `.config/yazelix/config.toml` under `$HOME`. It maps the Nova settings that
    have an Eon counterpart into Eon configuration and lists every other Nova
    setting with a reason. Every entry it emits has passed Eon Runtime's
    configuration parser and resolvers with no warning, so the emitted TOML
    loads cleanly. It only reads Nova's files and reports native files found
    beside Nova's `config.toml` without opening them. When Nova's configuration
    root exists but holds no `config.toml`, Nova runs on its defaults: the
    command maps nothing, reports the native files it finds there, changes
    nothing on disk and exits 0 with `mode` `nova-defaults` and an empty
    `toml`; `source_path` names the absent file. With `--dry-run`, or when
    Eon's `config.toml` path already exists in any form, it changes nothing on
    disk and prints the TOML to paste. Otherwise it creates the configuration
    root like `eon config path` and publishes `config.toml` atomically,
    never replacing a file that appears meanwhile (it then prints instead).
    Success exits 0 even when settings are left out. With `--json` it prints
    one EON-C10 versioned object (`schema_version: 1`) on stdout and nothing on stderr: `source_path` and
    `destination_path` (absolute paths, null only when not yet resolved),
    `mode` (`written`, `print-only-exists`, `dry-run` or `nova-defaults`),
    `mapped` (objects with `nova`, `eon`, `value` and nullable `note`),
    `unmapped` (objects with `nova` and `reason`), `sidecars` (objects with
    `path` and `notice`), `toml`, `warnings` (strings, such as a temporary file
    left after publishing) and `error`. `error` is null on success; on failure
    it is `{code, detail}`, `mode` and `toml` are null, `mapped`, `unmapped`,
    `sidecars` and `warnings` are empty, and the command exits 1. The codes
    are `missing-nova-configuration` (`--from PATH` does not exist, or no Nova
    configuration root exists), `unreadable-nova-configuration`,
    `invalid-nova-configuration`, `unreadable-configuration` (Eon root
    discovery or destination inspection) and `unwritable-configuration`
    (nothing was published). Human failures exit 1 with the detail on stderr.
    Invalid arguments exit 2 with usage on stderr, or EON-C10's JSON error on stdout once `--json` is recognized under EON-C10. Other stdout write failures
    exit 1 with a diagnostic on stderr; a closed pipe keeps the exit status and
    prints no diagnostic. Consumers allow additional fields.
  - Eon selects exact Nushell, Bash, Starship, Zoxide, fzf, bundled Atuin,
    Carapace, Helix, Yazi, and LazyGit artifacts for the published product.
    The `no-helix` product package selects the same artifacts without Helix.
    It provides no `hx` or `eon-hx`, and `hx` in its terminals is whatever
    the person's PATH holds. A local Nix composition can replace the
    bundled Atuin and its matching integration through `atuinPackage`.
  - When Eon activates Atuin in managed Bash or Nushell, it selects the
    first executable `atuin` in a nonempty PATH entry after native shell
    configuration, excluding Eon's own session bin and fallback directory
    (including directory aliases). If none is present it uses
    the composition's bundled Atuin. Eon's history and search hooks use
    the selected executable and compatible init script for that shell.
    Host init failure or timeout warns and leaves Eon's Atuin integration
    unavailable in that shell without trying the bundled client against
    the same history database. Eon's activation disables up-arrow and AI
    bindings, honors `ATUIN_NOBIND` and preserves existing user integration.
    `shell.atuin = false` suppresses Eon's activation.
  - The private terminal PATH places the bundled Atuin in a fallback-only
    directory after the inherited PATH, including for arbitrary terminal
    argv and plain `atuin` commands. Other managed commands retain their
    existing prefix. Managed Bash after native `~/.bashrc` and Nushell
    after native env/config and before user autoload relocate any existing
    fallback entries to one tail entry, preserving their removal if native
    configuration removed them. Native shell configuration can change
    child PATH. The fallback PATH behavior is independent of Eon's Atuin
    integration toggle.
  - Eon's packaged Helix is built without Steel, so no Steel file runs in it,
    whether from Eon's Helix config directory or from a repository's `.helix`
    directory.
  - Stable `eon-*` commands expose managed shells and tools outside Eon. One
    child-private PATH exposes accepted unprefixed names inside terminals, with
    the Atuin fallback at its tail as specified above.
  - Configuration accepts one direct argv command and independent Starship,
    Zoxide, Atuin, Carapace, and mise booleans. Defaults are
    `command = ["eon-nu"]` and `true`; each new terminal rereads them without
    rewriting running shells.
  - An Eon build ignores a configuration key it does not know, with one warning
    naming the key and file, so a newer setting never breaks an older running
    window. A known key with a wrong type or value still fails (except the
    EON-C28 list and trust rules below), and so does a `[popups.<id>]` table
    that names no built-in and lacks `user-` (EON-C37).
  - An unknown or malformed name in `[bar] widgets` is ignored with a warning
    naming the value and file; known repeated names and wrong types still fail.
    Recognized names include EON-C32's exact Google scope/window selectors,
    without a bare `google_quota` alias. Likewise, any non-duplicate
    `[keys] release` string that is not one of the four offered chords
    (EON-C20) is skipped with a warning naming the value and file, and an
    unknown `[agents] terminal_access` string warns and resolves to `"none"` at
    supervisor start (EON-C28); non-string values still fail.
  - When mise is enabled and the inherited PATH has a `mise` executable, an
    interactive managed shell evaluates that host mise's own `mise activate`
    output after Eon's other integrations, so mise-managed tools and
    environment resolve per directory from the first prompt. Nushell runs
    `--execute` startup commands before that prompt. A shell whose own
    configuration activates mise is left alone.
  - Managed shells load native user configuration before bounded Eon activation.
    Disabled integrations suppress only Eon's hook; existing prompts,
    completers, same-tool hooks, normal Starship discovery, and Atuin policy
    remain child-owned. One exception: where Eon activates the selected Atuin in
    a managed shell, it keeps that Atuin from starting its PTY proxy, because the
    proxy would replace the managed shell. Eon does not change the configuration
    of Atuin itself.
  - Nushell native user autoload runs after Eon's vendor autoload and its stock
    startup banner is suppressed. A selected host Atuin may finish activation
    at the first interactive prompt, preserving an Atuin integration already
    installed by native user autoload.
    When Eon activates Starship in `eon-nu` or `eon-bash`, each
    prompt call uses a packaged config containing only `add_newline = false`
    if `STARSHIP_CONFIG` is unset and `$HOME/.config/starship.toml` is missing.
    This is rechecked each call; the fallback is never exported to the shell
    or its other children, so native Starship commands retain their config
    discovery and editing behavior. Explicit `STARSHIP_CONFIG` values,
    including empty or missing-file paths, remain untouched. Atuin continues
    to honor `ATUIN_NOBIND`.
  - Interactive managed shells report command boundaries with OSC 133: `C`
    before a submitted command and `D;<status>` when the shell regains control.
    A stopped Bash job can therefore report `D;148` without having exited.
    A pipeline is one submission with the shell's native final status. Bash supplies
    missing marks without replacing prompt text or existing tool hooks, and
    defers when prompt variables or their directly named hooks already contain
    C or D reporting. It emits no completion before a command has started.
    If a user rc replaces only the completion hook, Bash restores it at the
    next command start and reports the pending status before the new `C`.
    A syntax error rejected by Bash's outer parser emits neither mark;
    ble.sh's forced evaluation of invalid input is a submission and reports
    `C` followed by `D;2`.
    Bash writes marks to its prompt descriptor (stderr) when it is a terminal,
    otherwise to `/dev/tty` when available, and emits nothing when neither is
    available. Marks never enter redirected stdout or stderr.
    Bash deliberately supplies no `A` prompt mark: adding one would change
    ORB-C15's foreground-return lifetime rule. Nushell supplies its own marks;
    managed init selects native OSC 133 instead of OSC 633 regardless of
    `TERM_PROGRAM`, without changing that environment variable. Native user
    autoload remains last. Because Nushell sends native marks through stdout,
    managed init disables OSC 133 when stdout is not a terminal before every
    prompt, including the first, and preserves a native `config.nu` opt-out.
    It supplies no separate emitter or `/dev/tty` fallback for Nushell.
    Nested interactive shells share the terminal stream,
    so their C/D pairs may nest inside the outer command's pair. Native Nu
    also emits `C` for an empty submission, then a prompt without `D`, and
    emits `D` with its previous status for Ctrl+C at an idle prompt. These
    marks do not establish a foreground job: an unmatched `C` ends at the
    next prompt, and a `D` without an open `C` is not a command completion.
    Status remains signed and shell-native (for an interrupted external
    command, Bash reports 130 and Nushell reports -2). Except for completion-hook
    recovery, Bash completion is reported on return to a prompt; shell exit or
    exec without another prompt remains terminal-lifetime data owned by Orbit.
  - Managed Nushell enables native `clip copy` and `clip paste`. Its interactive
    startup supplies `clc` and `clp` aliases for those commands; native user
    autoload may override the aliases afterward.
  - So that an agent whose shell started Eon does not pass its session on,
    Eon removes exactly these names from the environment of every terminal,
    popup, Venus and quota reader the supervisor starts: `CLAUDECODE`,
    `CLAUDE_PID`, `CLAUDE_EFFORT`, `CLAUDE_CODE_CHILD_SESSION`,
    `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_SESSION_ATTENDED`,
    `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CODE_EXECPATH`,
    `CLAUDE_CODE_MESSAGING_SOCKET`, `CLAUDE_CODE_MESSAGING_TOKEN`,
    `CLAUDE_CODE_SESSION_ACCESS_TOKEN`, `CLAUDE_SESSION_INGRESS_TOKEN_FILE`,
    `CLAUDE_CODE_REMOTE_SESSION_ID`, `CLAUDE_CODE_REMOTE_SESSION_UUID`,
    `CLAUDE_CODE_CLOUD_SESSION_ID`, `CLAUDE_CODE_BRIDGE_SESSION_ID`,
    `CLAUDE_CODE_HOST_SESSION_ID`, `CLAUDE_CODE_HOST_WORKTREE`,
    `CLAUDE_CODE_HOST_WORKTREE_FENCE`, `AI_AGENT`, `CODEX_SESSION_ID`,
    `CODEX_THREAD_ID`, `CODEX_TOOL_CALL_ID`, `CODEX_VERSION`,
    `CODEX_PERMISSION_PROFILE`, `CODEX_CI`, `OPENCODE`, `OPENCODE_SESSION_ID`,
    `OPENCODE_TERMINAL`, `PI_CODING_AGENT`, `PI_SESSION_ID`, `PI_SESSION_FILE`,
    `PI_REASONING_LEVEL` and `GROK_SESSION_ID`. The list was checked against
    Claude Code 2.1.303, Codex 0.166.0, OpenCode 2.0.32, Pi coding-agent 1.4.0
    and Grok 1.0.62. The same children also lose the generic settings an
    agent's tool runner gives every command it runs, but only a name that
    arrived with exactly the runner's value while that runner's marker also
    arrived as `1`: under `CLAUDECODE`, `GIT_EDITOR=true` and
    `COREPACK_ENABLE_AUTO_PIN=0` (Claude Code 2.1.303); under `CODEX_CI`,
    `NO_COLOR=1`, `PAGER=cat`, `GIT_PAGER=cat` and `GH_PAGER=cat` (Codex
    0.166.0). Under `CODEX_CI`, each of `LANG`, `LC_CTYPE` and `LC_ALL` that
    arrived as `C.UTF-8` takes the desktop session's value instead, read
    once per supervisor through `systemctl --user show-environment`, whose
    output Eon drains up to 4 MiB and whose process group it kills and reaps
    after one second at most; without one, `LC_CTYPE` and `LC_ALL` are
    removed and `LANG` stays `C.UTF-8` so the locale remains UTF-8. The
    Google quota reader (EON-C27) never asks the desktop session and always
    gets that without-a-value result: agy's version and usage reports do not
    depend on the locale, and `eon doctor` runs the same command (EON-C1),
    which must start nothing but agy. Any other
    value, or the same value without the marker, passes through. Eon cannot
    tell a person's own identical value from the runner's: a person who sets
    one of these on purpose, such as `PAGER=cat`, and starts Eon from such an
    agent shell loses it in command panes, popups and the Editor unless their
    shell configuration or the command itself sets it. The Neovim and
    Wayland launch inputs follow the rules below. Other inherited names,
    including `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_FORCE_SESSION_PERSISTENCE`
    and API keys, keep the treatment described above.
  - So that no terminal names a Neovim server it was not started from,
    Eon also removes `NVIM` and `NVIM_LISTEN_ADDRESS` from the environment
    of every terminal, popup, Venus and quota reader the supervisor
    starts. A Neovim that Eon starts, such as the Editor popup's, still
    sets `NVIM` for the processes it starts (EON-C10).
  - On Linux, only the initial Venus child receives the fresh supervisor's
    valid `WAYLAND_SOCKET` launch input. Runtime omits this variable from
    its other child environments (EON-C11).
- **Important failures:** Invalid or unreadable configuration, empty command,
  missing artifact, manifest mismatch, or shell launch fails explicitly without
  a replacement terminal. Optional integration failure warns without preventing
  shell launch. A missing or failing host mise is skipped silently; mise reports
  its own per-project errors, such as an untrusted configuration. Unavailable
  native clipboard access reports Nushell's own error.
  Eon never mutates global configuration, startup files, aliases, or PATH.
- **Owner:** Eon supplies defaults, component selection and Nix shell adapters;
  Eon Runtime owns strict configuration and private launch-environment
  enforcement. Shells/tools retain native configuration and behavior.
  Eon supplies product defaults; Runtime prints them through the configuration
  model used by its resolver. Documentation examples are generated from, or
  checked against, that output.
- **Boundary:** No global aliases, user-file mutation (except `eon import nova`
  creating an absent Eon `config.toml`; it never changes an existing Eon file or
  any Nova file), prompt/completion schema,
  shell framework, automatic Direnv, mise installation or trust management,
  history/sync policy, plugin surface,
  editor replacement, or remote/headless clipboard bridge. The environment
  rules above, including Linux `WAYLAND_SOCKET` removal, also apply to
  commands given as arbitrary argv. Eon passes the arguments through and
  `eon run -- COMMAND...` remains the explicit escape hatch.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier on x86_64 Linux.
  - **Evidence:** The `shell-environment` and `managed-command-path` Nix checks
    (version output from all four managed shells, Zsh and Fish Carapace
    completion, `eon-*` commands, native `clip copy`/`clip paste` and the
    `clc`/`clp` aliases);
    `managed_commands_use_exact_programs_and_private_configuration`,
    `session_path_contains_one_managed_prefix`,
    `shell_configuration_is_strict_and_defaults_without_a_file` and
    `managed_invocation_names_are_bounded`.
  - **Command marks:** Amended on 2026-11-11 (approved by the overseer under Lucca's auto-decide mandate, including the native-Nushell suppression policy approved at 16:55 UTC) by `eon-xjzr4.2`. The Linux
    `managed-command-path` check exercises real managed-shell prompts,
    failures, interruption, pipelines, user hooks and nested shells;
    exact candidate proof is recorded in that bead.
  - **Mise:** `eon-nf7g` adds to `managed-command-path` a fake host mise that
    both shells activate, and that each skips when it is missing, fails, or
    `mise = false`; Nushell's pre_prompt hook and its condition are evaluated
    outside a REPL. The bead records an installed observation of a real mise
    in an isolated Eon terminal, on x86_64 Linux with
    `/nix/store/qj5qz9z5jkjbsqsvvnq63cxnzpdbw7a2-eon-0.1.1`.
  - **Atuin:** `eon-0w5w1` adds to `managed-command-path` a fake host Atuin
    behind Eon's own directories, which owns the hooks and the plain command
    in both shells, and which a disabled, existing or failed integration
    leaves alone. Its Linux prompt scenarios record history and search calls
    and one parse error for an init that Nushell rejects. Its `bash-proxy` and
    `nu-proxy` scenarios run a real Atuin 18.24.8 with `pty_proxy.enabled` on:
    the managed shell stays, history is recorded, and a child process gets no
    `ATUIN_PTY_PROXY_FAILED`. `bundle-launch` runs the chosen Atuin's history
    hook in relocated trees. The `atuin` unit tests cover the PATH scan and the
    init rewrite. The bead records real Atuin 18.10.0, 18.23.0 and 18.24.8 as
    host clients and the first-prompt latency on x86_64 Linux.
  - **Agent session:** `eon-geigu` adds
    `children_drop_the_launching_agent_session_and_keep_agent_settings`
    (every removed name, and kept settings and markers),
    `orbit_uses_configured_argv_only_for_default_sessions` (default shells and
    explicit commands), `venus_receives_workspace_endpoint_only_in_workspace_mode`
    (both Venus modes) and `quota_reads_carry_no_terminal_or_agent_session`.
    Installed observation of
    `/nix/store/fajlrid6aj33rx3l928gwqh2c5cp4shr-eon-0.1.11`, x86_64 Linux,
    private headless Sway in an isolated root, twice: a supervisor started with
    ten removed names and three agent
    settings in its environment; Venus, the default Nushell terminal, a CLI
    pane, the Files and Commands popups and both quota readers carry none of
    the removed names and all three settings with their values.
  - **Tool runner:** `eon-yxo2y` adds
    `children_drop_an_agents_tool_settings_only_under_its_marker` (each
    runner's settings under its own marker alone and under both; a desktop
    `LANG=pt_BR.UTF-8` replacing Codex's; `LANG` kept UTF-8 without a desktop
    session; nothing changed without the marker or with a person's other
    value; `EDITOR` and `LC_TIME` kept),
    `terminals_drop_the_launching_agents_tool_settings` (a real supervisor
    started with both markers and their values, beside a stand-in
    `systemctl` whose desktop session has `LANG=pt_BR.UTF-8`, gives its first
    terminal none of them, that `LANG` and the person's `EDITOR`),
    `the_user_manager_read_drains_its_output_and_leaves_nothing_by_its_deadline`
    (a `systemctl` that never answers is reaped and a helper it started is
    gone by the deadline; over 1 MiB of output still yields its `LANG`;
    output past 4 MiB, endless, failing and missing ones give no locale), and
    the `CLAUDE_CODE_HOST_WORKTREE` pair to
    `children_drop_the_launching_agent_session_and_keep_agent_settings`.
  - **Neovim server:** `eon-260mh.2.3` adds
    `children_never_inherit_a_launching_neovim_server` (both names removed;
    `NVIM_APPNAME` and `VIMRUNTIME` kept) and
    `terminals_do_not_inherit_a_launching_neovim_server` (a supervisor started
    with both names, in the default namespace and as an independent window,
    gives none of its panes or their terminal hosts either name; red before
    the removal).
  - **Config path:** `eon-wt5v8` and `eon-hb4zp` add
    `config_path_prints_the_settings_file_and_config_dir_the_root`
    (`config-path` and `config-dir` output, root created, file not created,
    `--file` and other arguments exit 2), run both commands in
    `closed_stdout_pipe_is_not_a_panic` (exit 0, no stderr) and have
    `help_is_readable_and_does_not_start_or_prepare_a_workspace` check that
    the `config-path` and `config defaults` help entries name `config.toml`;
    `relative_configuration_root_is_resolved_once` covers absolute output for
    both commands.
  - **No Steel:** `eon-xodrj.3` replaces the `eon-2yj90` Steel trust check.
    `managed-command-path` runs, on Linux, the real `hx` on Eon's managed
    PATH, under a pseudo-terminal in a repository that holds
    `.helix/helix.scm` and `.helix/init.scm`, with `helix.scm` and `init.scm`
    also in the configuration root's `helix` directory: Helix draws the file
    and neither `init.scm` runs. The `HELIX_STEEL_CONFIG` assertion in
    `managed_commands_use_exact_programs_and_private_configuration` and
    `helix_does_not_start_under_a_configuration_root_that_is_not_utf8` went
    with the behavior they checked.
  - **No Helix:** `eon-igae.17.1`, automated tier on x86_64 Linux:
    an `eon` whose composition
    supplies no Helix. `a_build_without_helix_refuses_its_names` and
    `a_build_without_helix_omits_it_from_versions_and_defaults_and_refuses_its_names`
    cover `hx` and `eon-hx` refusing with one line and exit 1 before anything
    is prepared, `eon versions` without exactly the Helix line, and
    `eon config defaults` printing `[editor] command` as unset;
    `config_defaults_roundtrip_through_the_resolver_and_json` covers those
    printed defaults loading as an empty configuration does.
  - **Note:** `eon-8olu` removed the managed Zsh and Fish shells. The
    `shell-environment` check went with them; its Zsh and Fish evidence above
    no longer applies. The remaining checks cover Nushell and Bash launch
    and versions.
  - **Config warnings and EON-C28 exceptions (`eon-w958v`):** Runtime
    `agent_settings_take_window_or_none_and_a_bounded_enter_delay`,
    `input_lock_resolves_modified_chords_and_refuses_effective_collisions`,
    `rereads_through_one_log_warn_once_per_unknown_key`,
    `configuration_corpus_loads_from_the_migration_floor` (`v0.2.0-warnings`),
    and CLI `config_check_validates_offline_without_changing_state`,
    `config_check_reports_validation_and_read_failures_as_data`, and
    `terminal_access_none_refuses_every_read_and_send`.
- **Open proof:** Pending re-proof in this repository: interactive managed
  startup of each shell, and a native Wayland clipboard round trip through
  `clip copy`, the aliases and `wl-paste`. Agent session (`eon-geigu`): a
  Claude Code started in such a terminal shows no transcript-saving warning.
  No Steel (`eon-xodrj.3`): no real Helix run on macOS.
  Atuin (`eon-0w5w1`): a host Atuin at a real macOS prompt, and an installed
  Eon terminal on either platform.
  Re-proof of EON-C9 on the beta candidate is pending under eon-igae.7.5;
  retired shell evidence does not cover the current managed shells.

## EON-C10 — Typed workspace control

- Amended on 2026-12-11 (approved by eon-desk (recorded on the bead)) by `eon-laoe4`: an `eon edit` request never reloads a buffer itself, and the
  editor's own focus reload may refresh an unmodified buffer whose file changed
  on disk. Unsaved buffers are never touched.

- Amended on 2026-12-07 (owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p` MUST #3; approved by Lucca on 2026-12-07) by `eon-bilf4`. User value: gives scripts and coding agents consistent,
  versioned top-level JSON objects across stable CLI commands and guarantees
  structured failures when the command recognizes `--json`. LOC cost: Rust
  +252 prod / +257 test, Doc +100 (measured).
  Every stable Eon-owned single-object CLI `--json` reply emitted by this build
  carries integer `"schema_version": 1` at the top level. Excluded from this
  versioned-root rule: native config-tree export (`eon config defaults --json`,
  EON-C9), NDJSON stream frames (`eon events --json`, EON-C39, whose typed
  `schema_version: 1` frames including pre-snapshot `type: "refusal"` are
  tracked under `eon-z0w0p`), and EON-C11 Routing pass-through of an older live
  generation's recorded `eon` launcher. `eon session registry --json` wraps its
  ID-sorted list as `{"schema_version":1,"registrations":[...]}` and `eon
  session registry ID --json` emits `{"schema_version":1,"persistent_id":...,"name":...}`.
  The selected command's grammar determines which tokens are options, values
  and separators. `--json` in an option slot enables JSON up to the first
  unconsumed `--`. Parser errors and command refusals use the same rule.
  Forwarded child commands and EON-C11 Routing to older launchers keep their output.
  With `--json` recognized, commands emit a versioned JSON object on stdout
  for parser, usage, target, refusal and pre-frame transport failures, subject
  to EON-C39 for `events`. Exit statuses keep their family-specific meanings
  (`invalid-arguments` 2, `unknown-target` 3, `supervisor-unavailable` 4,
  `command-failed` 1, `person-typing` 5):
  - Eon Runtime commands, `eon doctor`, and `eon import nova` emit
    `{"schema_version":1,"error":{"code":...,"detail":...}}` with no stderr,
    or their documented richer versioned root carrying `error: {code, detail}`
    (`column close`, `config check`, `import nova`);
  - `eon pane send` emits
    `{"schema_version":1,"delivery_uncertain":BOOL,"error":{"code":...,"detail":...}}`
    for send-specific failures with zero acknowledgments. On partial failure
    the versioned progress root carries both `delivery_uncertain` and
    `error` alongside the target and progress fields (EON-C36). Parser,
    selector and stdin I/O failures use the generic EON-C10 error object.
    Each of these complete JSON errors leaves stderr empty;
  - Bulk Stop (`eon window stop ID|w-default|previous|all --json` and
    `eon quit --all --json`) uses the top-level error for syntax, unresolved
    targets and caller failures. Window and generation failures use
    `{"schema_version":1,"windows":[{"window":ID,"results":[...]}]}` with
    unversioned `{"error":{"code":...,"detail":...}}` entries in
    `windows[].results[]`. An unsafe default namespace emits `stop-failed`
    in that window's results even when discovered during target selection.
    The exit status is the highest among the reported results.
  - `eon update --check|--install` retains EON-C41's `schema_version: 1` report
    with `error: {code, stage, message, next_step}` (including caught `SIGINT`
    `interrupted`, exit 130) and stderr diagnostics;
  - `eon tutor` retains `{"schema_version":1,"error":{"code":...,"message":...}}`
    with no stderr.
  Stream, interrupt and stdout failure boundaries:
  - Direct signal interrupts (`SIGINT` / exit 130, including `eon events`'s
    immediate `_exit(130)` signal handler) emit no stdout error object;
  - EON-C39 governs `eon events --json` framing, including typed refusals.
    Pre-frame syntax and transport failures use the EON-C10 error object.
    A complete typed `end` during initial tab assembly can be the first and
    only stdout line, with no preceding snapshot (`too-slow` or `updating`
    exits 1). After a `snapshot`, connection loss without a complete `end`
    ends the typed stdout prefix with exit 4 and a stderr diagnostic.
  - Stdout write failures report on stderr and exit 1 without a second
    stdout write. A closed pipe keeps the command's documented treatment.
    Under EON-C9, `config defaults` treats it as an output failure and
    exits 1 with a stderr diagnostic.

- Amended on 2026-11-28 (approved by Lucca, relayed by eon-lead) by `eon-bq146`: `eon session registry set-aside [--json]` runs without a
  window, caller or supervisor and applies EON-C38 Set-aside. It exits 0
  when it moves the registry and when the registry is valid or absent,
  including a missing state directory.
  JSON is `{status, registry, set_aside, validation_error}`: `status` is
  `set-aside`, `valid` or `absent`; `registry` and `set_aside` are
  absolute paths encoded as other CLI JSON paths are; `set_aside` and
  `validation_error` (the bounded `{code, detail}` that made the registry
  invalid) are null unless it moved. `registry-busy` exits 1 and moves
  nothing; a refusal or failed move exits 1 with `session-registry`; any
  failure after the move (its inspection or its durability) exits 1 with
  `registry-uncertain`, names the moved path, and must not be retried
  blindly. Syntax exits 2;
  window and generation selectors are invalid here. A registry failure
  that set-aside can resolve names the failing path and the command; its
  code stays `session-registry`.

- Amended on 2026-11-25 (approved by eon-desk under Lucca's 2026-11-13 delegation for contract text) by `eon-dm8m6`: a Files invocation that
  shows a hidden Files moves it to the tab's current directory in place.

- Amended on 2026-11-21 (approved by eon-lead under Lucca's delegation (`eon-260mh.2.1`)) by `eon-260mh.2.3`: owner-authority sockets (workspace,
  Orbit, Editor listeners) stay under the window's runtime root, and Eon
  makes no isolation promise between unrestricted same-user processes.

- Amended on 2026-11-17 (approved by eon-lead under Lucca's delegation) by `eon-260mh.2.1`: control authority. The supervisor admits every EONW
  request by principal and by the effects it may have, before any effect.
  The workspace socket is the owner endpoint: its clients, with or without
  a calling terminal, hold the person's authority. The supervised
  presentation process is the native principal. `EON_TERMINAL` remains
  routing and never changes authority.

- Amended on 2026-11-17 (approved by eon-lead under Lucca's delegation (`eon-260mh.2.1`)) by `eon-260mh.2.4`: Quick search runs no listener; Runtime
  leaves it through terminal input.

- Amended on 2026-11-16 (approved by eon-lead under Lucca's delegation (bead decision D1, 2026-11-12)) by `eon-89ho`: `eon pane create --tab TAB`
  adds the pane to an explicit tab of the addressed session without
  changing the shown session, active tab or desktop focus. EONW v47
  carries the optional tab on the one pane-creation request.

- Amended on 2026-11-16 (approved by eon-lead under the maintainer's accepted agent-authority scope) by `eon-260mh.6` / `eon-260mh.7`:
  Scrollback's native key exemption requires authenticated presentation
  origin; direct requests from other processes receive the same
  terminal-access denial with or without a caller. ReloadPresentation and
  Orbit attachment remain the named exception tracked by `eon-260mh.2.5`.

- Amended on 2026-11-15 (approved by eon-overseer under Lucca's delegation) by `eon-t3fyd.3`: lifetime/build separation, active-build selection and
  controlling-build Routing under EON-C11/C23. Update execution remains planned.

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation (INBOX 08:26:11Z)) by `eon-81emk`:

  Session inspection JSON adds `focus`, describing keyboard focus in the
  selected Eon window independently of the session being inspected. It is
  null when no window is associated, otherwise `{window_focused, target}`.
  `window_focused` is true or false for reported native focus, or null when
  unknown. `target` is null or an EON-C35 terminal target (`session`, `tab`,
  `pane`, `popup`, `terminal`), with exactly one of `pane` or `popup`
  non-null. A terminal is reported only when Venus reports terminal keyboard
  focus and that exact live terminal matches Runtime's shown session, active
  tab and shown popup or selected pane. Unknown or unfocused native focus,
  chrome/dialog input ownership, unavailable attachment or stale selection
  produce a null target. These are reported focus facts, not a synchronous
  compositor query.

  Each tab's existing `selected_popup` is its shown popup, null when hidden;
  for an inactive tab it is the retained display selection. Active/selected
  fields and popup `chosen` keep their meaning and do not independently
  establish keyboard focus.

  EONW v45 carries ordinary Snapshot focus, bounded native focus-report
  frames and a focused target on EON-C36's existing send action. Canonical
  Runtime/Venus consumers switch together. Older version bytes are rejected
  rather than reinterpreted, without stopping older live windows. Reserved
  Stop and the six-byte EONW prefix are unchanged. Inspection gains no
  terminal contents or additional input authority.

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation) by `eon-pj2ed`: caller-free default-namespace control and explicit
  default-window selection (`w-default` from EONW v52) use EON-C23's
  current-or-sole-running selection. Proof pending in
  `eon-pj2ed`; existing evidence below retains its original scope.

- Amended on 2026-11-12 (approved by eon-overseer under Lucca's delegation, recorded on eon-xodrj.6.1) by `eon-xodrj.6.2`: Neovim, EON-C10 amendments A-C. S1 owns listener launch/metadata; S2 owns file routing,
  positions and acknowledged reuse. Existing Helix proof covers Helix only;
  Neovim proof is recorded separately in eon-xodrj.6.2.2.

- Amended on 2026-11-11 (approved by Lucca, relayed by eon-overseer) by `eon-g3vdz` / `eon-l4e7s`: startup failures report stage observations,
  cleanup confirmation and command replay uncertainty. Proof is scoped to
  the automated x86_64 Linux checks of tree
  `6b982caf4baa4006a64007b8a9fae6c4052955b8`, landed in `283bf76a`, and to
  isolated observations of
  `/nix/store/g275nr936szmx8fwwr4v4q9xxxscf6v0-eon-0.1.22`, built from tree
  `171452008c1ca9ba7ed0b0c3200c5643e4d30f33` before the review fixes. This does
  not upgrade the contract's overall proof status.

- Amended on 2026-11-12 (approved by Lucca under his "auto-decide" delegation, relayed by eon-overseer) by `eon-jbr1w`: complete window-build
  routing, retain caller validation and explain how to clear a foreign caller.
  Proof is pending this bead's exact-tree checks and isolated observation.

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation in the parent's 2026-11-06 Decisions comment (P1–P5, D6–D7)) by `eon-agent-parity-a9g0.1.1` plus `.1.3`. Runtime popup creation and
  exact popup-ID focus are implemented with automated candidate proof;
  CLI creation and popup-ID focus are implemented by
  `eon-agent-parity-a9g0.1.2`, with automated candidate proof in
  `popup_show_cli_creates_in_background_and_focuses_the_exact_instance`,
  `popup_show_cli_scrollback_access_off_and_focus_refuse_with_or_without_caller`,
  the popup-show parser and exhaustive CLI parity tests on x86_64 Linux.
  Installed delivery of this popup amendment was observed on 2026-11-14
  by `.1.2`, also carrying `.1.1`/`.1.3`'s batched Runtime observation:
  candidate `64f5021c`, code tree
  `1e041a19b4eb2413d4bb6cfd5d1d2306eb705021`, artifact
  `/nix/store/6plh09fr2migzsi45yljhih2piymkksq-eon-0.1.27`, on
  x86_64 Linux with isolated headless native Wayland. From a real t1
  terminal, Files and configured Agent entries were created in hidden
  tabs without switching t1; session inspection listed them. Exact focus
  retained Files' instance and Git's process, terminal and original
  directory after its tab changed directory. Covering transient refusals,
  restoration, hidden-session targeting and unchanged private compositor
  focus passed. Agent used a harmless configured command, not a provider
  admission test. `.1.2` records commands, component revisions, snapshots,
  captures and exact process identities; this does not prove all of C10.
  Amended on 2026-11-23 (approved by Lucca, relayed by eon-lead) by `eon-ici95.1`: EONW v48 and live CLI projection of released shortcuts.

  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.1`: EON-C39's event subscription is the
  one connection that carries more than one response.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-quick-search-parity-23y9.3`: the Files quick-search keys, and
  `eon popup hide`.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-quick-search-parity-23y9.2`: Project and Files show
  the tab's pair (EON-C18), and `eon tab directory` on a pending tab is a
  pick.
  Amended on 2026-11-04 (approved by Lucca, relayed by eon-overseer) by `eon-knowp`: a stopped transient popup's tab shows again the popup it
  covered.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing rule) by `eon-vhhon`: a Toggle of the selected `eon-workspaces`
  popup presses Enter in it.
  Amended on 2026-11-05 (approved by Lucca, relayed by eon-overseer, `eon-u5bvd.1` record 03) by `eon-u5bvd.3`: EONW
  carries EON-C35's read of retained history.
  Amended on 2026-11-05 (approved by Lucca, relayed by eon-overseer, `eon-u5bvd.1` record 03) by `eon-u5bvd.4`: the Scrollback popup and its private snapshot.
  Amended on 2026-11-05 (approved by Lucca, relayed by eon-overseer, `eon-u5bvd.1` record 03) by `eon-u5bvd.5`: Scrollback's CLI path, `eon pane history
  --edit`.
  Amended on 2026-11-05 (approved by Lucca, relayed by eon-overseer) by `eon-agent-parity-a9g0.3`: `eon tab close TAB [--yes] [--json]` and
  `eon pane close PANE [--yes] [--json]` resolve in any tab of the addressed
  workspace without moving focus and use target-scoped busy confirmation.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S1): window IDs, prefixes and `eon window ls`.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S2): Commands runs `eon window stop previous`.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3):
  `--window` takes window IDs and prefixes and `--generation` is removed.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S4): Commands runs `eon config path`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): session IDs `sN`, terminal IDs `terminal-N`,
  `ambiguous-session` and `session-limit`, the picker runs `eon-sessions`; EONW
  v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): `eon session`, `eon session ls` and `eon session
  new|switch|rename|close` replace the workspace commands, which fail naming
  their replacement; SESSION names the operand, the Commands entries say
  session, JSON names a target's session `session`, and each pane and popup
  names its terminal `terminal` instead of `session`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-rcxu5`: a stale caller's `unknown-caller` names its terminal and
  window, and a selected supervisor of another EONW runs its recorded build
  (EON-C11, Routing).
  Amended on 2026-11-08 (quoted direction approved by Lucca, "2 we fix and push", relayed by eon-overseer) by `eon-remote-workspaces-52i4.5`:
  EONW v40 carries each session's persistent ID beside its window-local
  `sN`. Ordinary inspection and `session ls` include `persistent_id` and
  `registration_error`. `persistent_id` is null only for an existing recovered
  member whose registration is pending or failed; `registration_error` is null
  or a bounded `{code, detail}` diagnostic. Local-handle inspection and terminal
  operations remain available for that member. A persistent ID target never
  matches a missing persistent ID. Successful new-session creation retains
  `created: sN` and returns non-null `created_persistent_id` after
  registration commits.
  Compact lists and pickers continue to show names and local handles.
  `eon session registry [ID] [--json]` reads registrations independently of
  callers and windows, without connecting to or starting a supervisor or
  creating state. In JSON it returns `{"schema_version":1,"registrations":[...]}`
  sorted by ID for a list, or `{"schema_version":1,"persistent_id":...,"name":...}`
  for a lookup; an absent registry lists empty. Window and removed generation
  selectors are invalid here. `eon session [ID] [--json]` accepts a full
  typed persistent ID for explicit inspection. Without ID it inspects the
  caller's or shown session under EON-C33. `session switch/rename/close`
  accept the EON-C33 positional target forms. Resolution stays within the
  selected window; a registered ID outside it is missing, never attached or
  recovered. Existing window/caller validation and close confirmation remain.
  Syntax exits 2; ambiguity, corrupt registry or persistence failure exits 1;
  missing ID/member exits 3; unreachable supervisor or lost reply exits 4,
  consistently in text and JSON. Creation validates name, capacity, directory
  and configuration before durable registration, then starts terminals.
  Startup failure reports and retains the committed ID without adding a
  false member. `registry-busy` exits 1 and means that no identity was allocated
  and no record was published for that request. An accepted registry mutation
  is protected against replay while in flight. Memory, events and success
  follow confirmed persistence. A lost connection or uncertain publication is
  not a definitive creation failure and must not be blindly retried. Committed
  or uncertain creation attempts enter the existing 256-mutation replay window,
  bounded by retention and the supervisor lifetime. A late completion after
  Stop or target removal may retain metadata but never starts a terminal or
  binds another member to that result. Rename/clear persists before memory,
  events and success; a post-publication sync failure reports uncertainty and
  retains the last confirmed in-memory name. The next change rereads disk under
  the lock; no rollback is claimed.
  Amended on 2026-11-08 (approved by Lucca, "ok", relayed by eon-overseer) by `eon-remote-workspaces-52i4.5`: a confirmed
  close sends the exact persistent target when present, otherwise the recovered
  member's local handle after verifying that the supervisor endpoint and local
  member are unchanged. Confirmation accepts a null-to-confirmed ID transition
  on that same member and uses its confirmed ID when available.
  Amended on 2026-11-09 (approved by Lucca on 2026-11-09, relayed by eon-overseer) by `eon-fv1j0`: `tab create --directory DIRECTORY` becomes
  `tab create --dir DIR`, with no alias.
  Amended on 2026-11-09 (approved by Lucca, relayed by eon-overseer) by `eon-cglv2.1`: `eon tab switch TAB [--json]` selects a tab as a click does,
  and `eon focus` takes a pane, not a tab.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-el45.1`: `tab create --worktree` and the `eon worktree`
  commands are EON-C42's.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-5g0e5`: `eon sidebar show|hide|toggle`, best effort under a
  concurrent visibility change.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-xodrj.4` for the built-in Editor popup.
  Amended on 2026-11-12 (under Lucca's approved S4 design, with the timeout and routing corrections approved by eon-overseer under Lucca's standing rule) by `eon-xodrj.5`: Editor file routing and EONW v41 edit-result semantics.
  Amended on 2026-11-10 (approved by Lucca, relayed by eon-overseer) by `eon-igae.17.1`: `[editor] command` has no default in the `no-helix`
  package, where an unset command resolves from `$VISUAL`, then `$EDITOR`.
  Amended on 2026-11-10 (approved plan v5, relayed by eon-overseer) by `eon-cq38r`: `eon column close` and Runtime-owned sidebar show/hide on EONW v39.
  The `eon keys [--json]` keymap inspection clause is Candidate (`eon-configurability-qkq8.4`).
  Amended on 2026-11-26 (approved by eon-desk) by `eon-u788h`:
  tab activation to reveal panes follows VEN-C18. It landed in
  `9368a6d3`. `eon-u788h` reports an isolated installed x86_64 Linux run of
  tree `18f83d57539a1d7bf7070e1d9cb353f425d38e06` that checked tab switching
  and popup dismissal through the CLI. It records no package, so installed
  behavior is unproved.
  Amended on 2026-12-01 (approved by eon-desk, item 2) by `eon-grp8v`: Editor-popup replies, confirmed session close and History framing.
  Amended on 2026-12-06 (pre-v0.2.0 cleanup approved by Lucca under `eon-57jc3`) by `eon-57jc3.2`: `eon workspace` and `eon workspaces` are
  ordinary invalid commands (exit 2) and no longer name their `eon session`
  replacement.
  Amended on 2026-12-06 (approved by Lucca under `eon-57jc3`) by `eon-57jc3.1`:
  `[popups.files]` and `[popups.editor]` reject their Eon-owned settings
  instead of ignoring them with a warning.
  Amended on 2026-12-07 (owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p` MUST #2) by `eon-yuyo5`: external session, pane, popup, and
  event CLI projections (JSON and human output) omit raw Orbit `endpoint`
  socket paths while EONW retains them internally for Venus; raw wire frames,
  component argv, `EON_WINDOW_RUNTIME_DIR`, and runtime/state storage paths
  are marked **INTERNAL** and external callers use `--window ID`. User value:
  stops agents and scripts from binding to raw Orbit socket paths and internal
  runtime layout that remote workspaces (`EON-C34`) or host changes need to
  move freely. LOC cost: Rust -6 shipped prod / +8 tooling (`mac-proof`) /
  +20–30 test lines; Doc ~+45 lines.
  Amended on 2026-12-07 (approved by Lucca via eon-desk 12:59 BRT; owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p` MUST #5) by `eon-zj0fh`: custom popup IDs take the reserved `user-` prefix and 16 of the
  32 entries. User value: a new built-in never takes a custom popup's ID or
  pushes a valid configuration past 32 entries. LOC cost: Rust +40 prod / +72
  test lines; Doc +35 lines.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: Typed targets refuse stale or wrong-kind IDs.
  Estimated shared Rust LOC: Child B, +362 production / +288 test.
  Typed target proof remains open.
  Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-9ef7p.2`: the INTERNAL list excepts ORB-C19's standalone Orbit
  interfaces.
  Amended on 2026-12-22 (Claude default approved by Lucca 2026-12-22, other words approved by eon-desk 2026-12-22) by `eon-agent-popup-resume-p681`: the
  built-in Agent command for Claude is `claude`, in place of `claude --resume`,
  and the rules for a directory with no earlier session and for a command that
  ends.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: EONW v53, and pins and tags survive same-boot checkpoint recovery.
- **Consumer:** One local CLI or approved composition controlling a live Eon
  supervisor.
- **Trigger:** The client submits one versioned session or supervisor-lifecycle
  action.
- **Result:**
  - Eon returns one complete typed result from the sole live session owner;
    human-readable CLI output and deterministic structured output project the
    same result.
  - `eon pane rename PANE NAME [--tag TAG] [--json]` pins a name and optionally
    sets a separate per-pane tag. `eon pane rename PANE --clear [--json]`
    restores automatic naming. `--` permits an option-looking NAME. Names and
    tags are trimmed; an empty result clears that field, so `--tag ''` clears
    the tag. Tags use the pin's plain-text bounds: at most 80 Unicode characters
    and 320 UTF-8 bytes; controls and invisible format characters are refused.
    Runtime validates the whole mutation before changing either field;
    invalid input or an unknown pane changes neither. Rename addresses an
    explicit pane anywhere in the addressed session and changes no session,
    tab, pane or popup selection or desktop focus. Window rename and clear
    actions use the same mutation. Omitting `--tag`, including ordinary rename
    and clear-name actions, preserves the tag. Runtime owns the tag separately
    from the pin and automatic label; Eon treats it as plain text.
    Pins and tags follow the pane through moves, presentation reattachment and
    exact same-boot checkpoint recovery. Removing the pane removes its metadata.
    Each canonical EONW pane record carries the optional tag. `eon session
    --json`, action replies, subscription snapshots/gaps and pane events expose
    `tag` beside `pinned_name`, as a string or null wherever the pin travels,
    independently of attention records; `label` remains available.
  - Session results carry ordered tab, pane, and terminal identities, active
    and selected identities, liveness, exact raw tab launch-directory bytes,
    and (internally on EONW for Venus and Runtime) exact opaque Orbit endpoint
    bytes; external CLI human and JSON projections omit raw Orbit endpoint
    paths. Lifecycle results carry generation,
    component/protocol identity, live terminals, busy terminals (EON-C11), the
    window's name and supervisor start time (EON-C23), and owner-authored
    attach/stop availability.
  - EONW v44 exposes `generation`, `created_build` and `active_build` in Runtime
    lifecycle inspection, session/window snapshots, initial/gap event snapshots
    and their CLI projections. Each retained terminal inventory entry exposes
    its terminal/run identity, `origin_build` (null only when unknown), management
    version, record generation, ORBS and ORBF. Origin is captured at launch,
    carried across Update and not guessed after recovery. The component report
    describes target assembly/launch policy; live-host inventory separately
    describes retained processes and is not a second compatibility graph. Build
    identity/local lifetime/session persistent ID are distinct fields and cannot
    substitute for one another.

    Full-Eon lifetime allocation is independent of build identity. Creation and
    active build initially equal the build digest; EON-C11 owns allocation,
    retained identity and active-build selection. eonbase stays build-derived.
    This baseline does not implement Update.

    `terminal_inventory` accompanies lifecycle inspection's existing terminal-ID
    list in the same order. Each entry has `terminal`, `run`, `origin_build`,
    `management_version`, `record_generation`, `orbs` and `orbf`. ORBS and ORBF
    are captured from validated launch facts; either is null when it cannot be
    established for a recovered host. An absent origin remains null even when
    creation and active build are known. Inventory is descriptive and grants no
    management authority. Session and event snapshots carry the lifetime/build
    fields; full host inventory is obtained from lifecycle inspection.
    Exact layouts and bounds: `eon-t3fyd.2`, approved 2026-11-13 by eon-desk
    under Lucca's delegation, after Opus 0406/0416 review. EON-C11 owns private
    record publication and retention (`eon-t3fyd.14`).
  - CLI JSON emits each directory as a JSON string when its bytes are valid
    UTF-8, and otherwise as an ordered byte array, without changing EONW.
    External session, pane, popup, and event CLI projections omit raw Orbit
    `endpoint` socket paths; internal EONW snapshots retain them for Venus.
    Each connection carries one length-delimited request
    and response, except an EON-C39 subscription, which carries one request
    and then a sequence of length-delimited messages; no connection uses
    EOF as framing.
  - The shared 2 MiB frame ceiling admits every snapshot valid at EONW's field
    and session-count bounds.
  - Harmless navigation no-ops return the unchanged Snapshot as success
    (EON-C31's empty attention queue is a rejection instead);
    request deduplication and picker/lifecycle restrictions still apply.
  - Install-update modes have EON-C41's separate results. Otherwise `eon`
    and `eonbase` exit 0 on success, 1 when a command is refused or
    fails, 2 for invalid command lines and argument syntax (including
    `invalid-tab` and `malformed-action`), 3 when a named tab, pane, terminal,
    popup, generation, window or worktree is missing or stale or a window ID
    prefix matches several windows (EON-C23), 4 when the supervisor is
    missing or unreachable, 5 when `eon pane send` is refused because a person
    is typing, with nothing sent (EON-C36), and 130 on interrupt, identically
    with and without `--json`. The CLI projection derives the status from the
    failure code.
    Multi-target Stop exits with its largest status; commands that run another
    program pass on its status.
  - A CLI confirmation proceeds only on a yes answer (`y`, `Y`, `yes` or
    `YES`). Any other answer changes nothing. At a terminal it prints the
    cancel note and exits 0. When stdin is not a terminal, it exits 1 with
    `not-confirmed`, end of input included, and a piped yes still confirms.
    `--json` never asks or reads a confirmation from stdin. Stop, Quit,
    window-stop and session-close retain their existing JSON behavior.
    Tab and pane close use the separate busy and final-close rules below;
    `--json` alone never confirms a busy close.
  - Every Eon terminal's environment carries `EON_TERMINAL`, an opaque value
    naming that terminal's exact Orbit run; the supervisor's other children
    never inherit one. For session control, `EON_TERMINAL` selects the live supervisor and session that own that
    exact terminal, independently of the invoked CLI build's current generation. Within that session,
    `pane create`, `edit`, `pane move` and `tab move` retain their calling-tab,
    column and pane rules: creation uses the caller's column, or the column
    the `pane create --tab` clause below names, and moves act on its pane or
    tab. A popup terminal acts
    for its tab and that tab's selected column and pane. Within that tab each
    action behaves as it does for the active tab, so `pane create` selects
    the new pane and dismisses the tab's popup; the active tab and desktop
    focus never change. Explicit `tab close TAB` and `pane close PANE`
    resolve in any tab of that session by the close rules below. Other
    session-scoped commands use the caller's session and retain their
    existing per-tab rules. Without a calling terminal or explicit target,
    session control uses the inherited namespace's sole live lifetime whose
    active build equals the invoked build, otherwise its sole live lifetime,
    and refuses an ambiguous
    selection. For the default namespace this is EON-C23's preferred window
    selection (`w-default` from EONW v52);
    the **INTERNAL** `EON_WINDOW_RUNTIME_DIR` variable continues to select an
    independent window's namespace for Eon's own processes, while external
    callers address windows with `--window ID`. Raw wire frames (`EONW`,
    `ORBS`, `ORBF`, `ORBM`), component launch argv, `EON_WINDOW_RUNTIME_DIR`,
    raw Orbit endpoint socket paths, and on-disk runtime/state storage paths
    are **INTERNAL** interfaces with no external compatibility guarantee.
    [ORB-C19](../orbit/docs/CONTRACTS.md#orb-c19--standalone-embedder-distribution)
    names the Experimental exceptions for apps that embed Orbit outside Eon.
    Session control uses the selected window's shown session. An EONW mismatch
    follows EON-C11's Routing without changing caller
    validation or the command's target and authorization rules. Launch,
    lifecycle and local information commands retain their existing targeting.
    Every popup terminal's environment
    also carries `EON_TAB`, the `tN` identity of the tab that owned it when it
    started.
  - Session commands accept `--window ID` before any `--` operand separator,
    ID being an EON-C23 typed window selector. `--window w-default` selects the
    default namespace's generation under EON-C23. A default-namespace
    lifetime's typed ID or unique typed prefix selects that exact generation. An
    independent window's ID selects its runtime namespace, where selection
    follows `window attach`'s current-or-sole-live-generation rule. After
    selection the command acts on that exact generation and never substitutes
    another after failure. Without `--window`, the existing
    runtime namespace applies. If `EON_TERMINAL` is set, the selected supervisor
    must validate that caller; explicit targeting does not waive caller
    validation. Session CLI results name the described `generation` and
    `window`, and identify the projected session through shn4.3's workspace
    discriminator. In JSON produced by this build, including final-close
    replies, `window` is the non-null EON-C23 window ID for that generation.
    EON-C11 Routing passes through the selected launcher's reply.
  - `eon session` run from an Eon terminal also names that calling terminal. In JSON, `caller`
    holds its `terminal` (`terminal-N`), its `tab`, and its `pane`, or its `popup` with `pane` null.
    The human output prints a matching `caller` line. Without `EON_TERMINAL`, JSON `caller` is null
    and the line is absent. `EON_TERMINAL` stays opaque; `caller` is the supported way to find the
    calling pane.
  - **Window input lock (Candidate):** `eon lock [--json]` and `eon unlock [--json]`
    set input lock on the addressed full-Eon window, including when its
    presentation is detached or unfocused. They use session window targeting,
    caller validation, controlling-build routing and workspace action replies.
    They require neither a configuration read nor confirmation. Setting the
    current value succeeds. The action leaves the shown session, active tab,
    selected pane, shown popup, keyboard focus and desktop focus unchanged.
    A successful reply and `eon session --json` report the top-level boolean
    `input_locked`, including for a caller in a hidden session. The native
    toggle changes the same bit atomically in Runtime and shares the existing
    duplicate-request protection. The bit starts false, applies across all
    sessions in that window, and survives presentation reload, detach,
    reconnect, reattach and native focus changes. A newly constructed Runtime,
    including a successful build Update, starts unlocked. These commands use
    the existing usage, routing and unavailable-workspace failures.
  - **Keymap inspection (Candidate):** `eon keys [--json]` projects the
    keyboard and link bindings of the addressed Eon session window,
    derived from `eon-workspace-protocol`'s shared shortcut table (EON-C20),
    that window's live EONW snapshot (`entries`, `sidebar`, `running` presence,
    accepted key settings and input-lock state), and `[session] number_keys`.
    It resolves the calling terminal
    (`EON_TERMINAL`), `--window ID`, runtime namespace, and `EON-C11` routing as
    `eon session` does; absence of a compatible session window fails explicitly
    (`missing-supervisor` or `supervisor-unavailable` exit 4, `unknown-window`,
    `ambiguous-window-id`, or `unknown-caller` exit 3, `session-unavailable`
    exit 1 on eonbase), invalid arguments exit 2, and unreadable or invalid
    configuration anywhere in `config.toml` (validated when reading
    `[session] number_keys`) fails with exit 1 (`unreadable-configuration` or
    `invalid-configuration`, JSON when `--json` is passed) before writing output.
    When the on-disk setting changes to another valid configuration, the CLI
    still projects the release set and toggle chord accepted by the window.
    Since the snapshot does not carry `[session] number_keys`, the CLI reads
    `[session] number_keys` from `config.toml` on disk (matching
    `warning_close_last_tab`), which can differ from an already-running
    window's launch/reload setting if `config.toml` changed without reloading or
    reattaching that window (until `eon-configurability-qkq8.3` carries resolved
    bindings over EONW). It projects no other key configuration from disk,
    mutates no session or configuration state, and takes no desktop focus.

    Stable fixed action IDs follow lowercase ASCII `snake_case` derived from
    each `eon-workspace-protocol::shortcuts::Action` variant and subject
    (`Move(Left|Right)` maps to tab moves; `Move(Up|Down)` and
    `MovePaneSideways(Left|Right)` map to pane moves). The full set of 39
    stable IDs emitted here—stable names that `[keys]` configuration (`eon-configurability-qkq8.12`)
    and scripts use; renaming or removing one is a contract change—is: `next_tab`,
    `previous_tab`, `focus_left`, `focus_right`, `focus_up`, `focus_down`,
    `focus_tab_position`, `show_workspace_position`, `next_attention`,
    `previous_attention`, `toggle_inbox`, `cycle_focus`, `return_to_terminal`,
    `traverse_chrome_left`, `traverse_chrome_right`, `traverse_chrome_up`,
    `traverse_chrome_down`, `create_pane`, `create_column`, `create_tab`,
    `close_tab`, `close_pane`, `toggle_zoom`, `move_tab_left`, `move_tab_right`,
    `move_pane_left`, `move_pane_right`, `move_pane_up`, `move_pane_down`,
    `new_window`, `detach`, `quit`, `toggle_viewer`, `toggle_hints`,
    `toggle_sidebar`, `toggle_input_lock`, `copy`, `paste`, and `open_link`.

    With `--json`, stdout is one JSON object containing: `generation` (string),
    `window` (this build's non-null EON-C23 window ID), `platform`
    (`"linux"` or `"macos"`), `sidebar` (`"open"`, `"closed"`, or `"off"`),
    `number_keys` (boolean), `number_keys_source` (`"config"`, stating
    `[session] number_keys` came from `config.toml` on disk), `running`
    (boolean), `groups` (ordered array of `{ "title": string, "rows": [{ "shortcut": string, "label": string }] }`
    matching `Alt+/`'s visible groups and rows field-for-field, including
    paired chrome rows, popup overrides, terminal releases (EON-C20),
    omitted `ToggleSidebar` when `sidebar` is `"off"`, omitted
    `ShowWorkspacePosition` when `number_keys`
    is false, omitted `Quit` when `running` is false, and omission of an empty
    popup group), `bindings` (ordered array of applicable fixed actions, each
    `{ "action": string, "group": string, "label": string, "display": string | null, "chords": [{ "config": string | null, "display": string }], "source": "default" | "overridden" | "released" | "configured", "overridden_by": [{ "config": string | null, "display": string, "kind": "popup", "id": string, "label": string }] }`,
    retaining non-overridden chords while `"source"` is `"default"` and
    setting `"source"` to `"overridden"` and `"display"` to null when every
    chord is overridden. For an action whose fixed chord is released,
    `"source"` is `"released"`, `"display"` is null, and `"chords"`
    and `"overridden_by"` are empty), `popups` (enabled popup entries in snapshot order,
    each `{ "id": string, "label": string, "keybinding": string | null, "display": string | null, "default_keybinding": string | null, "default_display": string | null, "overridden_by": string | null, "overridden_by_label": string | null, "source": "bound" | "unbound" | "overridden" }`),
    `reserved` (`{ "strict": [...], "focus": [...] }` from the shared
    table's popup policies, each `{ "action": string, "config": string, "display": string }`),
    and `input_locked` (boolean). The `toggle_input_lock` binding has one
    chord with the accepted config spelling and native display name. Its
    source is `"default"` when the chord equals the default and
    `"configured"` otherwise. This binding leaves the `reserved` sets unchanged. While `input_locked` is true, the other rows
    describe the configured bindings that resume after unlock. VEN-C8 owns
    which keys reach the focused terminal.
    Human output prints the window header including input-lock state, each
    viewer group and row, any unbound enabled popups, and the reserved sets. Closed standard output
    exits 0 without stderr; write failures exit 1. Consumers ignore additional
    object fields.
  - A terminal's supplied PATH initially names its creation build's managed
    command directory. Planned Update does not change a running program's
    environment, executable or parser/help capabilities. Ordinary commands
    retain C11 Routing to the active controlling build; unknown or malformed
    callers gain no fallback authorization. An executable invoked by path,
    or put first by a shell or script, retains that build's parser. Caller-free
    default and independent-window control use the current-or-sole-live rule
    above, with current measured by active build. Planned window Update uses
    the invoked executable as target through its own boundary and stale-origin
    guard, rather than Routing.
  - `eon edit [--json] -- FILE` opens FILE in the configured editor. A relative
    FILE resolves against the caller's working directory. With `[editor] open_in =
    "popup"` (the default) and an enabled Editor popup, the recognized packaged
    Helix or a selected Neovim command uses the target tab's Editor popup when
    there is no live instance or its live instance has Eon's owned listener
    marker. Neovim is selected by `kind = "neovim"`, or under `kind = "auto"`
    when argv[0]'s basename is exactly `nvim` and its flags permit owned-listener
    routing. This applies with or without packaged Helix. A live instance uses
    the listener kind recorded at its start, regardless of later command or kind
    changes. A live Editor without an owned marker uses the ordinary pane route;
    an invalid marker fails with editor-unavailable rather than permitting fallback.

    On the popup route, Editor shows: when its editor is live, FILE opens there
    through its private socket, preserving unsaved buffers, and the request never
    reloads an already-loaded target buffer itself; otherwise a fresh Editor
    popup starts with FILE. The editor's own focus reload may refresh an
    unmodified buffer whose file changed on disk; it never touches unsaved
    buffers. Reopening the same file selects its existing buffer. Different files
    open as separate buffers. Unmodified buffers follow the editor's native
    lifecycle, including scratch/dashboard buffers with bufhidden=wipe. Neovim
    refuses a switch only when the current buffer is modified and the switch
    would unload, delete or wipe it; Eon never force-reloads or discards unsaved work.

    Helix receives FILE unchanged, including its native FILE:LINE[:COL] handling
    when no file has that literal name. A fresh Helix start retains raw Unix path
    bytes; its native-listener reuse requires UTF-8. Neovim popup paths require
    UTF-8 before either initial launch or a remote request. For Neovim, an existing
    literal name takes precedence over a final numeric :LINE[:COL] suffix.
    Positions are one-based with native Neovim byte columns, zero clamps to one,
    and positions beyond the buffer clamp to its bounds. Invalid or overflowing
    suffixes remain literal names. Initial launch and reuse have the same meaning.
    An exact directory uses the pane route; a Neovim popup candidate whose
    interpreted path is a directory also uses it. Helix parsing remains unchanged.

    An editor that does not answer within 1 second fails with editor-unresponsive,
    one that is live but not listening fails with editor-unavailable, and one that
    refuses FILE fails with editor-rejected. Each exits 1 and leaves Eon's topology
    and selection unchanged. A client timeout or lost or invalid reply does not
    prove that FILE was not opened: it may have opened already or open later.
    For a sent Helix request, only its explicit native-listener timeout reply
    guarantees the queued open was abandoned before execution and cannot run later.
    Neovim has no cancellation acknowledgement in this exchange; its client
    timeout leaves the outcome unknown. Eon never retries an uncertain request
    or starts a second editor for it. A Neovim answer-timeout diagnostic says
    Editor may be waiting for input and names its effective configured shortcut;
    when unbound, it says no shortcut is active and names `[popups.editor] keybinding`.
    Eon does not select or focus Editor to show that possible prompt. A valid RPC
    refusal is editor-rejected; failures do not promise rollback of editor
    autocommands or partial editor effects.

    With open_in = "pane", a disabled Editor, a command not selected for owned-
    listener routing, or a directory, FILE opens in a new pane as pane create
    would for the same caller, with the tab directory as its working directory.
    The pane runs the configured editor argv with FILE's absolute path appended
    as its last argument, preserving raw Unix bytes. The result names the popup
    or pane that shows FILE. Editor argv and sockets are runtime policy and do
    not cross EONW. The current EONW protocol distinguishes this edit result
    from earlier builds that assume pane creation.
  - `eon pane create [--json] -- COMMAND [ARGS...]`, run from an Eon terminal,
    opens a new pane exactly where `pane create` would for that caller, with
    the tab directory as its working directory, running COMMAND and its
    arguments as an exact argv with no shell: at most 256 arguments of up to
    32 KiB each, within the shared frame ceiling. A bare COMMAND resolves
    through the terminal PATH and a relative one against the tab directory, as
    popup executables do. When COMMAND exits, the pane ends like any ended
    terminal. This and `tab create --dir DIR -- COMMAND` are the
    only requests that carry a command over EONW, and the runtime accepts them
    only from a caller naming a live terminal of the addressed supervisor.
    That check states intent, not security: the socket is private to the user,
    whose processes can already run any command and read terminal identities.
  - `eon pane create --no-focus [--json]`, with or without `-- COMMAND`, adds
    the same pane in the same place but takes no focus: the tab's selected
    column and pane stay as they were, a shown popup stays shown, and the new
    pane joins the end of its column collapsed. In a tab without panes it
    becomes the tab's only, selected pane, and a shown popup still stays shown.
    Without `--no-focus`, `pane create` selects the new pane and dismisses the
    tab's popup, as above.
  - `eon pane create --tab TAB`, with or without `--no-focus` and
    `-- COMMAND`, adds the pane to live tab TAB of the addressed session
    instead of the caller's tab or the active tab: the validated caller's
    session inside Eon, which may be hidden, otherwise the shown session
    of the selected supervisor. The pane joins the caller's column when
    the caller is a pane of TAB, otherwise TAB's selected column, and
    starts at TAB's directory. Within TAB every rule above applies as it
    does to a calling terminal's tab: without `--no-focus` the new pane
    becomes TAB's selected pane and TAB's popup is dismissed; with it,
    TAB's selected pane and shown popup stay, except that a TAB without
    panes gains the new pane as its only, selected pane. Either way the
    shown session, the active tab, every other tab and desktop focus stay
    as they are. `eon focus pN` later selects the pane and its tab in the
    addressed session; a hidden session stays hidden until
    `eon session switch` shows it. The pane never lands in another tab:
    when dismissing TAB's popup would close TAB, the command refuses with
    `unavailable` (exit 1). A command pane still requires a calling
    terminal. A TAB that is not a `tN` identity, or a repeated `--tab`, is
    a usage error (exit 2); a `tN` that is not a live tab of the addressed
    session fails as `unknown-tab` (exit 3), and a pending TAB as
    `choose-directory-first` (exit 1). Each refusal changes nothing.
    `created` names TAB and the new pane.
  - A failed terminal start publishes no pane or `created` result. Its error
    reports no observed stages before spawn and states that this request did
    not start the command. After spawn it reports observed startup stages and
    whether rollback was confirmed. The command may already have run even
    when rollback succeeds; replay is safe only when repeating the command
    is safe. Unconfirmed
    cleanup retains the run for canonical Stop/recovery and forbids claiming
    a safe retry. Eon never automatically retries the command.
  - `eon tab create [--json] [--no-focus] --dir DIR [-- COMMAND [ARGS...]]`
    adds a new tab to the addressed session with DIR as its directory
    and no picker, and starts its one pane there. That pane is the default pane
    a picker's accepted choice would start or, with `-- COMMAND`, COMMAND run as
    `pane create -- COMMAND` runs it: exact argv, no shell, the same bounds, a
    relative COMMAND resolved against DIR, and accepted only from a
    calling terminal. A relative DIR resolves against the caller's working
    directory. Without `--no-focus` the new tab becomes the active tab, as a
    bare `tab create` does. With `--no-focus`, the active tab, every tab's
    selected pane, any shown popup and desktop focus stay as they are. The
    reply's tab list ends with the new tab. An unavailable DIR, the tab
    limit, or a command that cannot start refuses the command with exit 1 and
    changes nothing. `--no-focus` and `-- COMMAND` require `--dir` or
    `--worktree`.
  - `eon tab create --worktree NAME`, `eon worktree ls` and `eon worktree remove`
    are EON-C42's. `tab create --worktree` sends the same request as
    `tab create --dir` with the new worktree as DIR; the worktree commands send
    no mutation. `--worktree` excludes `--dir`.
  - The JSON reply of `pane create` and `tab create`, in every form above, and
    of a pane-opening `edit` names what it started in `created`:
    `{"tab": "tN", "pane": "pN"}`, the new pane and its tab, or the new tab
    and its one pane, with `pane` null for a bare `tab create`, whose pending
    tab has no pane until its pick. An `edit` that opens or reuses the Editor
    popup starts no pane and omits `created`.
    In the workspace snapshot, the target tab's `selected_popup`
    names the Editor popup. A pick (`tab directory` on a pending tab) and
    `popup hide` of a pending tab's pair start that tab's first pane without
    reporting it in `created`. No other session reply carries `created` except
    `session new`, whose `created` is its `sN`, and the human output is
    unchanged.
  - `eon tab directory TAB [--json] -- DIRECTORY` on a pending tab is a pick:
    it commits exactly as a pair pick does (EON-C18).
  - `eon tab switch TAB [--json]` makes live tab TAB the active tab of the
    addressed session. It sends the EONW `FocusId` action for TAB, so TAB shows
    the pane and popup it last selected and every other tab keeps its selection.
    This is the selection performed when a person clicks a different tab.
    Activating the already-shown tab to reveal its panes follows VEN-C18.
    Run from an Eon terminal it addresses the caller's session, whichever tab
    the caller is in; when that session is
    hidden its active tab changes and it stays hidden. It never moves desktop
    focus or shows another session. Switching to the active tab returns the
    unchanged snapshot. A TAB that is not a `tN` identity is a usage error
    (exit 2), and a `tN` that is not a live tab of the addressed session fails
    as `unknown-tab` (exit 3); both change nothing. `eon focus ID`
    takes a pane or popup ID; a tab ID there
    is a usage error (exit 2) that names `eon tab switch`.
  - `eon popup show ENTRY [--tab TAB] [--json]` starts an enabled catalog
    entry in the addressed session. ENTRY is its catalog ID, not its
    label or a popup ID. Without `--tab`, TAB is that session's active
    tab. With `--tab`, TAB may be any tab of that session, including a
    hidden tab. A calling terminal may address its own hidden session;
    the command never changes the window's shown session or the
    session's active tab. It selects the new popup in TAB and preserves
    that tab's selected pane and column. A keep-alive popup it covers keeps
    running. A pending tab accepts only Project or Files (EON-C18).
    Project names the tab's Files pair, not a separate instance.
  - Creation is available only while TAB has no instance for ENTRY. The CLI
    inspects the session first; if an instance exists, it refuses with
    `unavailable`, exit 1, naming its `uN` and `eon focus uN`. This includes
    Project when the Files pair exists. The request asserts absence using
    `InvokePopup` with `Show` intent and no expected instance. If an
    instance appears before Runtime applies it, `stale-popup`, exit 3,
    changes nothing. An unknown or disabled ENTRY fails with `unknown-popup`,
    exit 3; a TAB outside the addressed session fails with `unknown-tab`,
    exit 3. The CLI never retries a refused creation as a focus or toggle.
  - `eon focus POPUP [--json]` accepts a live popup `uN` in any tab of the
    addressed session. It selects that tab and that exact existing popup,
    preserving the tab's selected pane and column. It changes no shown
    session or desktop focus. Focusing the already-selected popup is a
    successful no-op. It starts and stops nothing, preserves the popup's
    terminal, launch directory and current screen, and sends no input; it
    neither retargets a tool nor confirms a Sessions picker. A popup outside
    the addressed session, or one that has ended, fails with `unknown-id`,
    exit 3. Popup identities are never substituted by entry.
  - Creation and popup-ID focus refuse with `unavailable`, exit 1, before
    reading history, writing a snapshot, switching a pair's screen, starting
    or stopping a terminal, or changing selection, if the target tab shows
    a different transient popup. They never implicitly stop that popup.
    `eon popup hide POPUP` retains its explicit dismissal and stop semantics.
    Successful creation, hide and focus return the complete post-action
    session Snapshot; `--json` uses the existing session JSON shape and
    failures use the existing `error` object and exit-status mapping.
  - `eon popup hide POPUP [--json]` hides popup `uN` of the addressed
    session, as its owning window's dismissal would:

    - a keep-alive popup keeps running and is hidden if the tab has a pane;
      in an established tab without panes, the shown keep-alive popup stays
      shown and dismissal succeeds;
    - a transient popup stops; a tab without panes shows a survivor or
      closes when empty under EON-C8's ended-terminal rule;
    - dismissing a pending tab's pair starts its first pane (EON-C18).

    The CLI reads the owning tab from session inspection, then sends EONW
    `DismissPopup`. It changes no other tab, pane, popup or desktop focus,
    except that a stopped transient popup restores the popup it covered
    when panes remain (EON-C33), or follows EON-C8's removal and selection
    rules when only popups remain. A POPUP that the
    addressed session does not list fails with
    `unknown-popup`; one that leaves between the read and the dismissal fails
    with `stale-popup`. Both exit 3 and change nothing. When this dismissal
    ends the window, success returns `Ended` in place of a Snapshot.
  - `eon files reveal PATH [--tab TAB] [--json]` selects Files in the
    target tab of the addressed session. An explicit TAB may be inactive.
    With no TAB, the validated caller's tab is used, or the addressed
    session's active tab when there is no caller. The shown session,
    active tab, selected pane and column, and desktop focus stay as they
    were. A different transient popup covering the target tab refuses
    the request with `unavailable` (exit 1) before any effect.
  - PATH is one UTF-8 filesystem argument. Relative paths resolve against
    the CLI working directory and `--` permits an option-looking path.
    Invalid arguments, including a non-`tN` or repeated `--tab` and an
    empty, non-UTF-8, NUL-containing or over-limit path, exit 2. A valid
    TAB outside the addressed session or no longer live fails with
    `unknown-tab` (exit 3). These failures change nothing.
  - Runtime validates that PATH names an existing regular file or
    directory before changing the pair or its tab. If this validation
    fails, including for a missing path, `invalid-path` (exit 1) leaves
    tab and popup topology, selection, and the pair's screen and
    location as they were. Files enters a directory or opens the parent
    of a file and hovers it, subject to Yazi's active file filter.
    Revealing a dotfile may enable hidden entries in the active Yazi tab.
  - Reveal navigates the existing keep-alive Files pair in place, leaving
    Project when it is on quick search. It starts a Files pair when
    absent. Reveal does not commit a pending tab, change its tab
    directory, record a Zoxide visit, or stop a pre-existing popup.
    Success returns the ordinary post-action session Snapshot. With
    `--json` the same session JSON and error envelope apply. A failed
    start, navigation or Project exit is a command failure. If a new
    pair started and navigation failed, that pair stays live and hidden.
  - `eon sidebar show|hide|toggle [--json]` acts on the agent sidebar of the
    window showing the resolved session (EON-C31), as Alt+Shift+H and the
    sidebar's Hide button do. `toggle` sends one `ToggleSidebar`. `show` and
    `hide` send `SetSidebar`, which sets the value in the Runtime,
    so repeating either changes nothing and no concurrent command or keypress
    reverses the one that ran last. `hide` succeeds while `sidebar` is `off`;
    `show` and `toggle` then
    fail `unavailable` (exit 1). Each prints the resulting session, whose
    `sidebar` reads `open`, `closed` or `off`. They change no tab, selection,
    popup or desktop focus.
  - `eon tab close TAB [--yes] [--json]` and
    `eon pane close PANE [--yes] [--json]` resolve their explicit live IDs
    in any tab of the addressed session: the validated caller's session
    inside Eon, otherwise the shown session of the selected supervisor.
    The caller's session may be hidden; an ID in another session is
    `unknown-tab` or `unknown-pane` (exit 3), with no fallback or session
    switch. Caller validation and EON-C8's popup and final-pane rules still
    apply. Closing a background target leaves the shown session, active
    tab, surviving selected identities, shown popup and desktop focus alone.
    Selection removed by an active-target close follows EON-C8's exit rules.
  - Before every tab or pane close, including with `--json` or `--yes`, the
    CLI successfully inspects the addressed session and validates the
    named target. It uses EON-C11's busy classification for the runs the
    request directly targets, including the caller when it is a target.
    An unavailable busy list or a nonzero omitted count is unknown and
    requires confirmation. A busy or unknown close in human mode lists its
    affected terminals and asks for confirmation; cancellation stops
    nothing. In JSON mode without `--yes` it stops nothing and returns
    `not-confirmed` (exit 1), with detail `close of tab TAB requires
    confirmation; rerun with --yes` or `close of pane PANE requires
    confirmation; rerun with --yes`. `--yes` explicitly confirms this one
    named close and never bypasses target, caller, popup or Stop validation.
    Busy confirmation is independent of `warning_close_last_tab`. It uses
    the latest successful inspection, not an atomic inspect-and-close
    transaction; Runtime revalidates the exact live target before stopping.
    The CLI checks callerless covered-pane refusal from the snapshot.
    For an authenticated caller naming a covered last pane, popup lifetime
    comes from Runtime's launch catalog. The CLI may ask, or in JSON mode
    return `not-confirmed`, before Runtime can refuse a transient cover
    as `unavailable`. A refusal stops nothing.
  - Closing a session's final tab ends the window when it is the last
    session (EON-C8), or removes that session while others remain
    (EON-C33). Closing that tab's last pane does the same when no popup
    survives EON-C8's ended-terminal rule. A final-pane close with popups
    warns of the possible final-close consequence under the same setting
    and names the exact pane it closes. Busy confirmation uses the named
    pane as its scope. The disposition of the remaining popups uses the
    shared busy test when Runtime reconciles the pane's end.
    With `warning_close_last_tab = true`, its
    default, a human-mode CLI at a terminal asks first even when the target
    is idle, unless `--yes` was given. An idle final close in JSON mode or
    without a terminal retains its existing no-prompt behavior. A busy
    final close requires the busy confirmation above, even in those modes
    or with the warning setting false. When both warnings apply, ask once
    with the final-close consequence and busy terminal list. For a
    last-pane close with popups the consequence is conditional. Other idle
    final-close questions and cancel notes retain their existing wording,
    naming the session while other sessions remain. A close that
    cannot inspect first fails without closing. Successful JSON and human
    result shapes and exit statuses remain unchanged, including `Ended`
    when the window ends. The caller's own terminal may end with it, as
    with Stop. Eon rejects a non-boolean `warning_close_last_tab` with the
    rest of `config.toml`.
  - `eon column close PANE --yes [--json]` closes the column, shown as a
    Stack, that holds live pane `PANE`, resolved as `eon pane close` resolves
    its pane, through EON-C8's column close. It does not inspect the session
    first: it sends the close without a consent and works from Runtime's
    `Confirm` answer alone. It closes only with `--yes`, whatever the column
    runs, however many panes it holds and whatever `warning_close_last_tab`
    is. It asks no question and reads no answer from standard input, at a
    terminal or not.

    Without `--yes` it stops nothing and fails `not-confirmed` (exit 1) with
    detail `close of the column of pane PANE requires confirmation; rerun
    with --yes`. Human mode first prints, on standard error, what the close
    would stop: its consequence (the column, or for a final close that it
    closes session NAME or quits the window), then one line per terminal
    with its pane or popup ID and name, `running` on the ones marked busy,
    and each untracked run by terminal ID as `in no tab` and `running`.

    With `--yes` it sends the close again with a consent that repeats that
    answer's generation, the run IDs of its terminals and untracked runs,
    and its end. `--yes` consents to that one answer without showing it
    first, and never bypasses target, caller, popup or Stop validation. If
    Runtime answers `Confirm` again, what the close stops changed in between
    and nothing was stopped: the command fails `close-changed` (exit 1) and
    human mode prints the new answer as above. With `--json`, `not-confirmed`
    and `close-changed` add a `close` member beside `error`, with
    `generation`, `pane`, `end` (`column`, `session` or `window`), `session`,
    `terminals`, each with `session`, `tab`, `pane`, `popup`, `terminal`,
    `run`, `name` and `busy`, and `untracked`, each with `terminal` and
    `run`. Success prints what `eon pane close` prints, `Ended` included. The
    caller's own terminal is listed like any other when it is in the column.
    A background column's close leaves the shown session, active tab,
    selection, shown popup and desktop focus alone.
  - CLI JSON carries each pane's and popup's full EON-C31 attention record, the window's
    EON-C31 attention queue in order, and the window's Codex, Claude and Google quota readings
    (EON-C27), as EON-C31's CLI JSON rule lists them. It also carries the window's
    running-windows summary (EON-C23) as `running`, with `this`, `others` and
    `omitted`; each window holds `window`, `generation`, `name`, `started_at` and
    `live_terminals`, and each of `others` also `state` (`live`, `incompatible` or
    `unreachable`). The human projection prints one `running` line per window.
    It also carries the window's busy terminals (EON-C11) as `busy`, with
    `terminals` and `omitted`; each terminal holds `session`, `tab`, `pane`
    or `popup` (the other null), `terminal` and `name`. The human projection
    prints one `busy` line per terminal.
    The human projection carries each terminal's attention state, `app` and
    `name` only, and no queue or quotas.
  - **Several sessions in one window** (EON-C33):
    - **Status:** The session requests below were introduced in EONW v20. They
      and their targeting are implemented on the current protocol, with their CLI front end
      (`eon-workspace-switching-shn4.5`), the Sessions picker and the
      Commands entries (`eon-workspace-switching-shn4.6`).
    - **Listing.** `eon session ls [--json]` lists this window's sessions in
      order, each with `id`, `name` (null when unnamed), `shown`, `tabs`
      (the tab count), `attention` (EON-C33's rollup, spelled as
      `attention_rollup` is, null when none; the text form shows
      `attention=none`) and `recency` (EON-C33's rank, 0 for the shown
      session, which orders the picker), after the `generation`, `window` and caller's
      `session` that every result names. This window means the caller's
      window inside Eon, and otherwise the window `eon session` targets
      (`attention` and `recency` since `eon-workspace-switching-shn4.8`, on
      EONW v22).
    - **New.** `eon session new [--name NAME] [--no-focus]` and Commands >
      New session add a session after the shown one. It opens with one
      pending tab and a fresh directory picker, as a new window does (EON-C23),
      and becomes the shown session unless `--no-focus` is given, as for
      `pane create`. The reply names the new `sN` in `created`, whether or
      not it is shown, alongside the caller's projected `session`.
    - **Switch.** `eon session switch SESSION` shows SESSION. Switching to the shown
      session returns the unchanged snapshot (EON-C10). Each session keeps
      its active tab, selected pane and popups across switches; zoom ends, as on
      any tab change (EON-C8).
    - **Rename.** `eon session rename [SESSION] NAME` and Commands > Rename
      session set the name; an empty NAME clears it. Without SESSION it renames the
      caller's session. The CLI trims surrounding whitespace from NAME and
      from `--name`, as for pane names, so a blank NAME clears the name and a
      blank `--name` is malformed (exit 2).
    - **Close.** `eon session close SESSION` first asks for confirmation, as `eon
      window stop` does. The prompt names the `sN` and name that SESSION resolves to,
      says that closing stops every terminal in it, and that it quits the window
      when it is the last session. A SESSION that resolves to no session or
      several fails before asking, with the failures below. Any answer but yes
      changes nothing. After a yes, the CLI revalidates the endpoint and member
      and sends the member's persistent ID when available. If the member vanishes
      or the endpoint changes, the CLI changes nothing and exits 3. An
      unregistered member uses the revalidated local `sN`. If another client
      closes it between the check and the close, the typed ID fails as stale
      (exit 3) and never resolves to a display name. `--json` asks
      nothing. Closing then stops every terminal of that session, as closing
      each of its tabs does (EON-C8), and removes it.
      Closing the last session is the window's final close (EON-C8). After a
      successful close removes the caller's session, the reply describes the
      shown remaining session; closing the last session returns Ended.
    - **Targeting.** Run from an Eon terminal, every session-scoped command
      without an explicit session target acts in that terminal's session,
      found through `EON_TERMINAL`, and EON-C10's per-tab rules apply inside it.
      Run outside Eon, such commands act on the shown session. SESSION uses
      EON-C33's exact `sN`, `ps-` ID or `name:NAME` grammar. An ID never
      resolves by name.
    - **Important failures:** These leave every session unchanged and return
      EON-C10's typed failure: an unknown or stale local or persistent ID or a
      name that matches nothing (exit 3); a name that matches more than one
      session (`ambiguous-session`, exit 1, naming the matching IDs); a 33rd
      session (`session-limit`, exit 1); a malformed name or malformed or
      wrong-kind target (`invalid-arguments`, exit 2); and a tab, pane or
      popup identity from another session (exit 3), except a `FocusAttention`
      target (EON-C31). A request ID repeated
      within the last 256 accepted mutations never repeats a switch, creation
      or close. A failed stop while closing a
      session keeps the session and its remaining terminals, as a partial tab
      close does (EON-C8). Switching never moves desktop focus.

- **Important failures:** A caller that the addressed supervisor rejects as
  naming no live terminal (ended, closed, from another generation or window,
  empty, or malformed) changes nothing and exits 3 (`unknown-caller`), with no
  fallback to the active tab. Absence of this CLI build's supervisor does not
  prevent control of the caller's compatible supervisor. Caller resolution uses
  the complete opaque terminal identity and never falls back to another
  session. A malformed caller exits 3; a stale caller exits 3 when discovery
  completes without validating it. Its `unknown-caller` detail names the
  terminal, and, while that terminal's Orbit log remains, the window it ran in
  and whether that window has ended or no longer runs it, and says to run
  `eon` from a live Eon terminal's own shell, since a shell outside Eon carries
  neither `EON_TERMINAL` nor `EON_TAB`; a log that places the terminal in one
  window takes precedence over another window's failure. When no owner can be found
  because discovery cannot inspect a supervisor, it exits 4
  (`supervisor-unavailable`). Failed or ambiguous resolution changes nothing.
  A selected supervisor of another EONW version runs the command as its active
  controlling build when EON-C11 Routing admits it. Otherwise an
  unavailable or incompatible
  selected supervisor fails explicitly without starting, presenting or
  restarting it. In
  a tab without panes, a popup caller's `pane move` refuses. A focused
  `pane create` with a named or caller-relative target also refuses when
  dismissing a transient would stop its target's last terminal, including
  in the session's only tab. These refusals change nothing and exit 1. While a transient
  popup covers a tab, a `pane close` naming its last pane changes nothing
  and exits 1. Without a calling terminal, pane close under any popup
  changes nothing and exits 1, including Alt+W. An
  unavailable editor changes nothing and exits 1. An empty COMMAND is
  a usage error (exit 2); a command pane requested without a calling terminal,
  or whose program is missing or not executable, changes nothing and exits 1.
  Malformed, oversized, incompatible, unavailable, rejected, timed-out,
  partially read, or response-lost operations fail within the shared bound
  without reconstructing hidden state or reviving completed Stop. Accepted Stop
  names affected live terminals, sends canonical Stop through every validated
  management lease before waiting, and returns only after every exact terminal
  record is complete.
- **Owner:** Eon Runtime supervisor session/action state and CLI projection;
  its canonical EONW package owns types, codec and result ordering. Eon supplies
  validated component facts and product defaults.
- **Consumes:** Current EONW v53 and accepted Orbit management operations.
- **Boundary:** Additive lifecycle tags do not widen the pinned Venus workspace
  consumer. There is no event stream or subscription policy other than
  EON-C39's event subscription, and no remote transport,
  plugin/MCP API, authorization framework, restoration beyond EON-C15, terminal
  content (except a program's own EON-C31 status report text and terminal
  title, EON-C35's read of visible text, retained history, title and working
  directory, the Scrollback popup's private snapshot, and EON-C36's input), or
  direct
  child-protocol escape hatch.
- **Package owner:** The canonical EONW crate lives in
  `runtime/crates/eon-workspace-protocol` and owns EONW v53. Venus, Eon Runtime
  and Eon consume it by path.
  See [package selection](ARCHITECTURE.md#in-tree-package-selection).
  An EONW v52 session target carries one discriminator byte and a bounded
  string: 0 for literal name, 1 for a full persistent ID (EON-C38), 2 for a
  local session ID (EON-C33). Subscription session filters carry the same
  target representation. A literal-name field carries NAME without the CLI's
  `name:` prefix. Tab, pane and popup request fields require the matching
  `tN`, `pN` and `uN` forms with canonical positive u64 decimal N. A field
  accepting several kinds accepts only its documented kinds. Close consent names a
  canonical `g1-` generation. Encoding and decoding reject malformed,
  untyped or wrong-kind Eon-owned targets before dispatch. EONW carries
  Orbit terminal guards and run IDs as bounded opaque strings. Runtime
  validates them against ORB-C13 before dispatch or matching consent.
  The six-byte EONW prefix and Reserved Stop retain EON-C11's framing.
  EONW v48 appends one byte to the v47 Snapshot payload. Bits 0, 1, 2, and 3
  mean that the window has released physical Alt+M, Alt+W, Alt+Q, and Alt+G,
  respectively. Zero means no fixed chord is released. Bits 4 through 7 must
  be zero. The byte applies to the whole window, including projections of
  hidden sessions. Snapshot encode and decode reject undefined release bits
  and any bound popup whose shortcut matches a released chord.
  EONW v49 appends `input_locked` (one byte, 0 or 1) and the accepted input-lock
  toggle chord (one modifier byte and the bounded physical-key string, using
  the existing Shortcut encoding) to the v48 Snapshot payload. Snapshot
  encode and decode reject invalid values, a toggle chord disallowed by
  EON-C20 or a bound popup with the same chord. Request discriminator 47
  carries one operation byte (0 unlock, 1 lock, 2 toggle). Other values are
  invalid. An accepted request returns the ordinary Snapshot result with
  the resulting bit. The six-byte prefix and Reserved Stop are unchanged
  (EON-C11). Workspace requests and snapshots keep exact-version admission.
  EONW v50 adds request discriminator 48, `RevealFiles`. It carries an
  optional tab ID in the existing optional-ID encoding, followed by an
  absolute UTF-8 path in the length-prefixed string encoding, with no
  NUL and with the existing 4096-byte path limit. Runtime requires a
  canonical `tN` when a tab ID is present. An accepted request returns
  the ordinary Snapshot. Other payload layouts, the six-byte prefix and
  Reserved Stop remain unchanged. Workspace requests and snapshots keep
  exact-version admission.
  EONW v51 extends request discriminator 39 (`SendTerminal`) with
  `TerminalInput::Key` (input tag 2), carrying one modifier byte
  (`SHIFT | CTRL | ALT | SUPER`, reserved bits zero) followed by a
  length-prefixed canonical physical-key name of at most 16 UTF-8 bytes
  from the 74-key EON-C36 set (`KeyA`–`KeyZ`, `Digit0`–`Digit9`,
  `F1`–`F12`, the 15 named control/editing/navigation keys and the 11
  ASCII punctuation keys). Other payload layouts, the six-byte prefix and
  Reserved Stop remain unchanged. Workspace requests and snapshots keep
  exact-version admission.
  EONW v53 carries recovery state and checkpoint failures. An optional value is
  one presence byte, 0 or 1, followed by the value when it is 1.
  A Failure appends an optional checkpoint effect after its code and detail:
  one durability byte (0 failed, 1 uncertain), then three counted ID lists in
  the order started terminals, stopped terminals, registrations. The terminal
  lists hold at most 256 canonical `terminal-N` IDs each, the last list at most
  32 full persistent IDs. A session's registration error keeps the v52 form,
  code and detail only.
  A Tab gains an inert byte (0 or 1) directly after its pending byte. An inert
  tab is not pending, has no pane and has no live popup.
  A Pane appends an optional stopped reason (0 ended, 1 start unconfirmed).
  A Popup appends, in this order, the same optional stopped reason, a
  catalog-missing byte (0 or 1), an optional saved label and an optional
  absolute launch directory. A popup with a missing catalog entry carries both.
  A stopped pane or popup has an empty endpoint and no attention value, and a
  stopped pane is not live.
  The Snapshot payload ends with an optional recovery record and then an
  optional Failure, the last checkpoint failure. A recovery record is one state
  byte (0 restored, 1 degraded), a code of at most 128 bytes, a detail of at most
  1024 bytes and an optional absolute preserved path. A subscription's window
  snapshot ends with the same two values.
  Event kind 7 is recovery and carries a degraded recovery record without its
  state byte. Event kind 8 is checkpoint and carries a Failure.
  A snapshot with a recovery record or a checkpoint failure admits only
  canonical `terminal-N` IDs of at most 29 bytes. The endpoint of a popup that
  carries a launch directory has at most 108 bytes. With these two limits every
  legal Snapshot fits one frame of 2 MiB.
  Decoding refuses other values. A close scope may name no terminal, for a
  scope that holds only stopped slots. The six-byte prefix and Reserved Stop's
  request and reply are unchanged (EON-C11). Workspace requests and snapshots
  keep exact-version admission.
  The Google wire amendment (`eon-o9f3h.1`) adds optional Google quota and
  failure records to Snapshot: fresh/stale state, observation and windows,
  with at most six scoped windows, only 300/10080-minute periods and unique
  scope/duration pairs. Canonical scope/value/reset validation applies;
  Codex and Claude's provider-specific bounds stay unchanged. EONW times
  remain Unix seconds. Encoder, decoder, empty snapshots and frame bounds
  include the new slots. The previous version is rejected, never reinterpreted,
  and adopting the new wire does not stop older live generations.

- **Runtime policy:** Project is required and defaults to Alt+Z; it has no
  command of its own and shows the tab's pair (EON-C18) on quick search. Git
  defaults to `eon-lazygit` on Alt+Shift+J;
  Agent defaults to `auto` on Alt+Shift+L. On Linux, when an Eon agent
  configuration source exists, a new Agent popup invokes that supervisor
  build's `eon agent launch --popup`, under EON-C40, in the popup's launch
  directory and exact terminal context. On Linux without a configuration
  source and on macOS, a new Agent `auto` popup runs the first command with
  an executable on the terminal PATH in the order `claude`,
  `codex resume --no-daemon`, `agy --continue`, `opencode --continue`, `grok`,
  `pi`. In a directory with no earlier session, once the agent is signed in
  and the directory is trusted, a built-in command opens a new session, or a
  picker whose Esc opens one. One popup start runs one built-in command: when
  it ends, whatever its status, Eon starts no other command in its place. A
  managed refusal or invalid or unreadable configuration never retries
  through this built-in path.
  Venus never chooses a backend.
  EON-C40's optional `popup_backend` setting pins managed Agent popup
  starts to the configured backend that owns the person's resume store.
  That backend still passes managed admission; a refused pin starts no
  other backend. Native provider session discovery stays with the provider.
  Git and Agent remain live when hidden. Reopening at the same tab
  directory preserves identity. When a tab's directory changes explicitly
  (a pair pick or `SetTabDirectory`), a live Agent terminal
  launched at another directory is parked in the same step: it leaves the popup
  and becomes an ordinary pane at the end of the tab's selected column, or the
  first column of a tab without panes, keeping its Orbit terminal, process and
  directory. A tab without panes is a valid target for parking. A tab with
  neither panes nor a shown popup can occur only during a Runtime
  transition before the resulting layout is published (EON-C8). The parked Agent is the selected,
  expanded pane when its popup was shown or the tab had no panes. In other
  cases the tab keeps its selection. Parking starts
  and stops nothing and cannot fail on terminal or column capacity. The next
  Agent invocation starts a fresh agent at the new directory. Files defaults to
  Alt+Shift+Y and runs the pinned Yazi at the tab directory with Eon's packaged
  popup configuration. Files is the tab's pair (EON-C18), whose key table,
  footers and Zoxide rules apply. `[popups.files]` accepts `keybinding` and
  `label`, and rejects `command`, `enabled = false` and `keep_alive = false`.

  Files remains live when hidden and keeps its process. Each Alt+Shift+Y
  (EONW `InvokePopup` of `files`) that shows a hidden Files of an
  established tab first moves its Yazi to the tab's current directory in
  place, as `eon files reveal` navigates, so Yazi keeps its tabs and
  history; its CLI path is `eon files reveal` with that directory. Project
  (Alt+Z), `eon focus uN`, a screen switch of a shown pair, and a pending
  tab's pair do not move it. A move that fails or does not finish within a
  short internal bound leaves Yazi where it is, still shows Files, and is
  recorded in the diagnostic log. Only after its process exits does the
  next invocation start a fresh instance at the tab directory.
  In Files, Yazi's edit opener runs `eon edit`, so Enter on a text file opens it
  as `eon edit` does, by default in the tab's Editor popup, which then shows in
  place of Files. Enter
  on a folder enters it, and other file types keep Yazi's default openers. For
  Git and other keep-alive popups except Files and Editor, retargeting changes
  no process until the next invocation, which stops the exact old terminal before starting
  a fresh one at the new directory. A stop failure preserves the old instance;
  a start failure records no replacement.
  Editor defaults to Alt+Shift+O. It runs the configured editor in the tab's
  directory when it starts, using the same resolution as `eon edit` and
  reading the setting on each fresh start. `[popups.editor]` accepts
  `keybinding`, `label` and `enabled`, and rejects `command` and
  `keep_alive = false`. Hiding Editor or
  changing the tab directory preserves the process and its buffers. After the
  terminal ends, the next invocation starts at the tab's current directory.
  An unresolved editor or unavailable executable fails with `popup-command`
  and starts no terminal. If no editor is resolved, the resolver's message
  names `[editor] command`.
  For the recognized packaged Helix or a selected Neovim command, Eon supplies
  --listen with an instance-specific Unix socket under an owner-only mode-0700
  directory in the window's private runtime directory. The mode-0600 marker
  records a version and listener kind for that terminal, including across
  supervisor recovery. Unknown or invalid marker formats refuse routing.
  For an owned empty or unsupported marker the error tells the user to save
  their work and restart the Editor popup; Eon never restarts it automatically.
  Eon requires its packaged Helix to bind its socket as mode 0600.
  Neovim's socket uses its inherited umask, with access restricted by the
  private parent directory. Eon never changes
  its supervisor's umask for this launch.

  A packaged-Helix --listen option refuses its popup with popup-command.
  For Neovim, --listen, --server, --remote*, standalone --, --embed, --headless,
  -l and -e/-E/-es/-Es conflict with owned-listener popup routing. Under auto
  such a command uses the ordinary pane route for edits and a key-only popup
  launches without Eon's listener. With explicit kind = "neovim", popup command
  preparation fails before another popup is displaced: popup-command for a
  popup invocation or edit-command for an edit. A generated initial cursor
  position uses at most one +call cursor(L,C), containing only numbers, within
  Neovim's ten + or -c command limit. An incompatible command prefix is handled
  like conflicting flags. The pane route retains its configured argv.

  Before a new launch, Eon removes an owned non-listening socket left at the
  instance's path. A live or non-owned leftover fails the popup start. Eon
  removes leftover sockets when their terminals end and sweeps stale sockets
  on supervisor start, keeping sockets of terminals it adopts until they end.
  The listener is an owner-authority socket under the window's runtime root
  (Control authority): the Unix permissions admit any same-user process,
  including agents with agents.terminal_access = "none", and only a
  sandbox keeps a process from it. Eon exports the path to no unrelated
  terminal; Neovim may expose its own server identity to processes it
  starts. The argv and socket path are runtime policy. Quick search runs no
  listener.
  Anima defaults to Alt+Shift+A and launches the pinned random native animation
  as a transient popup. A dismissal, replacement, or tab close stops its Orbit
  terminal and leaves no hidden animation running. Tab focus follows EON-C8.
  Scrollback defaults to Alt+Shift+E. Pressed in the active tab, the
  supervisor exports the terminal the tab shows (its shown popup, else its
  selected pane) through ORB-C17's `ReadHistory`, writes that text to a new
  private file, and then opens a transient popup over it whose command,
  built for that press, is `[editor] command` with the file's path
  appended, as `eon edit` builds it. The file is mode 0600 in a fresh
  mode-0700 directory under the window's private runtime directory. Its first
  line is a notice when the text was truncated (how many earlier lines were
  left out, and any cut of the newest line), or when the terminal was on the
  alternate screen ("This pane is in a full-screen app; Eon shows only its
  screen. Quit the app to see the history."). It is a snapshot: edits change
  no terminal, and the file is not kept. When the popup's terminal ends
  (the editor exits, or the popup is dismissed, replaced, hidden, or its tab
  or window closes), the supervisor removes that directory without following
  links. With panes remaining, its covered popup or pane shows again. A tab
  without panes follows EON-C8. Dismissing or replacing the popup stops the
  editor, discarding unsaved edits; to keep
  them, save under another name first. A supervisor removes, when it starts,
  every snapshot directory whose supervisor is no longer running, except one
  that belongs to a popup it adopts in recovery, which it removes when that
  popup ends. A tab showing no terminal changes nothing. If the export fails
  or times out, or the editor is missing, no popup starts, the window shows
  the existing popup start-failure notice, and no snapshot is left. The
  window key is the person's own action, and `[agents] terminal_access` does
  not govern its Toggle or Focus invocation. The supervisor authenticates
  this origin by matching the control connection's operating-system peer
  identity to its current live supervised presentation process, including
  its process start identity. A missing caller does not establish native
  origin. Its CLI path, `eon pane history --edit`, is governed (EON-C35).
  Every Scrollback invocation from another process, with or without a
  calling terminal and for any invocation intent, is an agent read, which
  `terminal_access = "none"` refuses with `terminal-access-off`. A
  caller-bearing invocation remains governed even when sent by Venus. The
  peer check identifies the supervised presentation process, not human
  intent or the provenance of its executable. `terminal_access = "none"`
  limits direct content commands for well-behaved agents; it is not
  isolation from a client that can reach the workspace socket. EON-C11's
  `ReloadPresentation` admission is separate: a callerless client can
  request replacement with a canonical immutable executable in the Nix
  store, subject to the existing protocol-match and focus requirements,
  without establishing that it is approved Venus. The replacement receives
  this exemption and Orbit attachment authority. Constraining that authority
  route is tracked in `eon-260mh.2.5` and is an explicit exception to this
  amendment's direct-command guarantee. Injected keystrokes that reach Venus
  are treated as native input too; the peer check does not distinguish them
  from a person's key presses. The person's own CLI content commands from a
  shell pane are refused under `none` like an agent's; the native Scrollback
  key remains their route. Sandboxed agents must not reach Eon's workspace
  or auxiliary host sockets.
  A `Show` invocation of Scrollback is an agent read even without a calling
  terminal. It snapshots the terminal its target tab shows: the selected
  popup, otherwise the selected pane, in that tab's session. The private
  file, editor command, notices and cleanup follow the window's Scrollback
  path. A tab showing no terminal changes nothing. With `[agents] terminal_access = "none"`, the supervisor refuses each
  Scrollback invocation other than an authenticated callerless native Toggle
  or Focus, including every `Show`, and each popup-ID focus of an existing
  Scrollback with
  `terminal-access-off`, exit 1, before any terminal-content read, snapshot
  creation, editor start or selection change. This applies with or without
  `EON_TERMINAL`. Explicit hide remains available. The
  person's window key remains unaffected, and EON-C35's `history --edit`
  keeps its own target restriction and failures. An export failure uses
  `popup-start`; a missing editor uses `popup-command`. Failed starts retain
  the existing Scrollback rule: remove the private snapshot when rollback
  is confirmed, or keep it while an editor may still run and remove it
  through the existing terminal-end, stop or recovery path.
  Commands defaults to Alt+Shift+M and runs a transient fzf list of existing
  `eon` commands: tab, pane and window creation, closing or moving the popup's
  own tab, quitting this window, switching, creating, renaming or closing a
  session (EON-C33), the session and window
  listings, `window stop previous`, `versions`, `config path`, `--help`, and
  EON-C41's `update --check` and `update --install`. Each
  line names the command it runs. Enter runs it in the popup's terminal, with
  that terminal's `EON_TERMINAL` and `EON_TAB`: pane creation and tab moves act
  for the popup's tab under the caller rules above, closing names `EON_TAB`, and
  every command keeps the CLI's own validation, targets and Stop and
  final-close confirmations; it adds no EONW action. Update modes run
  the product CLI with the popup's terminal inherited, keeping EON-C41's target
  and consent flow. A successful action
  ends the popup, except a close from the session list, which shows the
  list again; a listing, `window stop previous`, either update mode, or a
  failure reported while the
  popup is still open, waits for Enter. "Quit this window" runs `eon quit`
  (EON-C11) as the popup's terminal, so it stops only the popup's own window,
  in an independent window too (EON-C23), with `eon quit`'s confirmation; it
  adds no EONW action. New pane dismisses the popup before it
  starts the pane, as Alt+M does, so a failure after that dismissal is not
  shown. Esc, Ctrl+C or no match runs nothing. The Commands popup follows the
  popup catalog's key precedence below.
  Sessions defaults to Alt+Shift+S and runs `eon-sessions`, a transient
  fzf list of the popup's window's sessions (EON-C33's picker); Commands >
  Switch session runs the same list in the Commands popup. Each row shows
  the session's name, or its `sN` when unnamed, its tab count, and
  ` · needs input` when its EONW `attention` is needs input. Rows run by
  EONW `recency`, most recently shown first, with the shown session last
  and marked ` · shown`, and the query matches only that name or `sN`. Enter on the highlighted row,
  including on an empty query, runs `eon session switch sN` once the CLI
  has checked again that the `sN` is live; otherwise it changes nothing and
  exits 3, and the check and the switch are not atomic. Enter on a non-blank
  query that matches no row runs `eon session new --name QUERY`. Both run in
  the popup's terminal as for Commands, so the CLI keeps its validation,
  targets and failures; a failure waits for Enter. Ctrl+X on the highlighted
  row runs `eon session close sN` in the popup's terminal once the CLI has
  checked again that the `sN` is live (otherwise it changes nothing and exits
  3), with its confirmation, and then shows the list again unless that close
  stopped the popup. Esc or Ctrl+C runs nothing.
  While a popup whose command is `["eon-sessions"]` is its tab's selected
  popup and was launched in its tab's current directory, a Toggle invocation
  of its entry dispatches as Focus, and once accepted the supervisor sends
  Enter to that popup's terminal as one key press over its lease, whatever it
  shows (at a close confirmation with nothing typed Enter answers no; a typed
  answer is submitted). This is the person's key, not EON-C36 input, so
  `[agents] terminal_access` does not apply. A failed send is logged and the
  popup stays shown; input whose send timed out may still arrive. A Focus
  invocation, an entry with another command, a picker that the invocation
  relaunches in its tab's new directory, and `eon popup hide` keep their
  meaning.
  Commands > New session runs `eon session new`, Rename session reads a
  name and runs `eon session rename` for the popup's session (an empty
  name clears it), and Close this session runs `eon session close` for the
  popup's own `sN`, keeping its confirmation. None adds an EONW action.
- **Control authority:** The supervisor admits each request, including
  subscriptions, the Reserved Stop and requests it defers to the session
  registry, by its principal before any terminal read, process start or
  stop, selection change or registry change. A refused request changes
  nothing. Admission considers every effect a request may have in the
  current state: reading or sending terminal content, starting a process
  (including a pending tab's first pane), stopping a terminal (including a
  popup dismissed or displaced as a side effect), changing selection or
  layout, and presentation or window lifecycle.
  - The **owner endpoint** is the window's workspace socket. Any client of
    it holds the person's authority, with or without `EON_TERMINAL`.
    `[agents] terminal_access` limits its content commands as a
    preference that binds well-behaved clients; it binds no client that
    uses its other owner authority to work around it. A missing caller
    routes to the shown session and active tab and does not reduce
    authority. A present caller routes and is validated as above; it never
    grants authority.
  - The **native principal** is an owner-endpoint client whose
    operating-system peer identity, including its process start identity,
    is the current supervised presentation process. An absent or
    unreadable peer identity, or a reused process ID with a different
    start identity, is not native. It holds owner authority and the
    native-key exemptions named in this contract. Any owner client may
    present or reload a compatible Venus (EON-C11), so those exemptions
    never exceed owner authority. Any process that can inject input into
    the presentation, or control it, holds the same authority.
  - Every socket that carries owner authority (the workspace socket,
    Orbit terminal sockets and Editor listeners) is under the window's
    runtime root.
  - Eon cannot detect or enforce a sandbox and makes no isolation promise
    between unrestricted processes of the same user. A sandboxed process
    is kept from owner authority only by a sandbox that denies it the
    runtime root, every Wayland display socket of the session, and
    services that start processes outside the sandbox.
- **Configuration:** Eon fixes popup margins at 8 side and 4 vertical logical
  pixels; a `[popup]` table is an unknown key and warns as described in EON-C9.
  `[popups.<id>]` owns direct argv, physical shortcut,
  label, enabled state and keep-alive lifetime. Eon defines at most 16
  built-in popups, none with an ID starting `user-`. A custom popup's ID is
  `user-` and 1 to 59 ASCII letters, digits, `_` or `-`; any other table that
  names no built-in fails, enabled or not. At most 16 custom popups are
  enabled; disabled ones take no slot. A configured `keybinding`,
  every custom popup's and a built-in's that the user set, takes its key
  first. A built-in popup's default key applies only while no configured popup
  holds it; otherwise the built-in stays in the catalog without a key,
  overridden by that popup. `keybinding = ""` leaves any popup, Project
  included, in the catalog without a key. Only Agent accepts `"auto"`.
  Eon ignores unknown fields with the warning described in EON-C9. It rejects
  malformed shortcuts, reserved shortcuts, two configured popups on one
  shortcut, unbounded values and unavailable executables before mutating
  session state; a configured popup on Alt+H, Alt+J, Alt+K or Alt+L instead
  loads without a key (EON-C20). Runtime rejects any enabled popup whose
  effective shortcut is in `[keys] release` (EON-C20). Scrollback accepts
  `keybinding`, `label`
  and `enabled`, and rejects `command` and `keep_alive = true`, as Anima
  does. Its command is not part of the popup catalog. It does
  not install providers, cache selection, interpret shell strings, or expose
  commands over EONW beyond a calling terminal's `pane create -- COMMAND` and
  `tab create --dir DIR -- COMMAND`. Bare executables resolve
  through the terminal PATH; relative executable paths resolve against the
  owning tab's launch directory.
  `[editor] command` is a direct argv with the bounds of a popup command; each
  `eon edit` rereads it. Its default is `["hx"]`, the packaged Helix. In the
  `no-helix` package it has no default: an unset command resolves at each
  edit to `$VISUAL`, then `$EDITOR`, from the supervisor's environment, split
  on ASCII whitespace. With no editor configured or resolved, or an editor
  executable that is unavailable on the terminal PATH, the edit refuses with
  `edit-command` and opens no pane; Eon never falls back to Helix.
  [editor] kind accepts "auto" (default) or "neovim". Auto retains exact
  packaged-Helix recognition and also recognizes an effective command argv[0]
  whose basename is exactly nvim before PATH or symlink resolution. Conflicting
  flags disqualify that command from owned-listener routing. Auto does not
  inspect scripts or a wrapper's inner argv; other wrapper names opt in with
  kind = "neovim". A wrapper must remain in the foreground and forward Eon's
  appended Neovim arguments unchanged. Each edit rereads kind and open_in;
  command and kind govern fresh Editor starts, while an existing owned listener
  retains its recorded kind. open_in = "pane" always selects the pane route.
- **Target safety:** Invocation names the tab, entry and expected instance
  (absence means no instance exists). Focus-only and toggle intents are
  distinct. `Show` is creation-only: its expected instance must be absent,
  and it never toggles, retargets or confirms a live popup. Dismissal
  requires the exact live instance; a replaced instance cannot inherit an
  old request. Popup-ID focus selects only the exact live instance and
  performs no lifecycle operation. Instance identities must not be reused
  after supervisor recovery. The runtime owner validates targets against
  its current Snapshot before applying lifecycle policy. For `Show`, it
  also validates before preparing a Scrollback snapshot; decoding checks
  syntax, not staleness.
  `SetTabDirectory` is a pick on a pending tab and explicit retargeting on
  an established one.
- **Bounds/failures:** The envelope limit is 2 MiB except for EON-C35's `History`
  response, which carries up to 8 MiB of text plus framing. Preserve 64 tabs,
  raw Unix directory and endpoint bytes. At most 32 enabled entries (up to 16
  built-in and 16 custom `user-` entries from `config.toml`) and 256 combined
  pane/popup terminals are represented. Reject malformed framing,
  invalid or aliased identities/endpoints, broken selections, duplicate
  entry/chord assignments, invalid geometry and stale popup targets. Both the
  Snapshot encoder and decoder enforce the release and input-lock values
  defined under Package owner, including the bounds on the toggle and its
  conflicts.
  No terminal contents cross EONW,
  except a program's own status report text (`app`, `title`, `msg`) and its
  terminal title (`name`), which are not screen content: Orbit has validated,
  sanitized and bounded them under ORB-C15; and EON-C35's read of visible
  text, title, working directory and retained history, and EON-C36's input,
  which cross only in the replies and requests those contracts define.
- **Popup snapshot:** The catalog carries enabled entries, each with its
  normalized physical shortcut or, without one, whether the configuration
  unbound it or another entry holds its default shortcut, and logical-pixel
  margins; per-tab popup terminals/selection and
  pending-tab state are explicit. Popup-only tabs are valid. Popup commands,
  provider selection, cwd and lifetime remain runtime policy and never cross EONW;
  the EON-C31 `app` that crosses is the program's own report, not Eon's
  provider selection. The
  retired v4 picker opcode and v30's `CommitDirectory` are unavailable;
  Project invokes the tab's pair.
  There is no negotiation or adapter.
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`;
  exit statuses `eon-8mnr.1` and `eon-8mnr.3` (automated tier); calling-terminal
  targets `eon-8mnr.2` (automated and installed tiers); Agent parking on
  retarget `eon-tbn1` (automated and installed tiers); the Editor popup and
  private listener lifecycle `eon-xodrj.4` (automated tier); the Files popup
  `eon-ecne.1` (automated and installed tiers); `EON_TAB` and Files Alt+Enter
  `eon-ecne.4` (automated and installed tiers); `eon edit` and Files Enter
  `eon-ecne.2` (automated and installed tiers); the configured editor
  (`[editor] command`) for `eon edit` and Files Enter `eon-ecupy` (automated
  and installed tiers); `pane create -- COMMAND`
  `eon-n6ga` (automated and installed tiers); `pane create --no-focus`
  `eon-zhjj` (automated and installed tiers); `pane create --tab`
  `eon-89ho` (automated tier; installed tier when its isolated observation
  is recorded); UTF-8 paths as JSON strings
  `eon-readable-windows-and-child-notices-jf6f` (automated and installed
  tiers); final-tab `tab close` and `pane close`
  `eon-prove-close-and-detach-batch-bf8t` (installed tier); EONW v19 attention
  fields `eon-agent-sidebar-yx8.9` (installed tier); `eon workspace` `caller`
  `eon-ed9d.1` (automated and installed tiers); `eon keys [--json]`
  `eon-configurability-qkq8.4` (automated and installed tiers).
  Scrollback survival and re-adoption after a failed Venus spawn: `eon-15jvy`
  (automated tier, x86_64 Linux).
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** EONW codecs (`request_actions_have_stable_v2_wire_bytes`,
    `round_trips_v2_bounds_and_rejects_invalid_inputs`,
    `common_actions_stay_exact_and_new_requests_are_bounded`,
    `popup_targets_round_trip_and_do_not_follow_replacements`,
    `snapshots_preserve_hidden_and_inactive_work_and_reject_broken_ownership`,
    `every_legal_snapshot_fits_the_frame_budget`); popup policy
    (`popup_configuration_owns_defaults_overrides_and_collisions`,
    `popup_executable_preflight_uses_the_session_context`,
    `retarget_parks_the_agent_and_restarts_git_only_on_its_next_invocation`,
    `chooser_retarget_parks_a_hidden_agent_as_the_first_pane_of_a_paneless_tab`,
    `files_keeps_its_terminal_across_retargets`,
    `files_edits_a_file_in_a_new_helix_pane_of_its_tab`,
    `a_command_pane_runs_its_exact_argv_only_for_a_calling_terminal`,
    `orbit_uses_configured_argv_only_for_default_sessions`,
    `chooser_result_requires_its_exact_live_invocation`); deadlines and
    failures (historical `unix_connection_attempt_obeys_timeout`; current shared
    socket check `eon_process::socket::tests::socket_path_limit_connect_and_bound_io`,
    `management_response_obeys_one_deadline_across_partial_reads`,
    `lost_stop_response_still_finishes_the_supervisor`,
    `failure_kinds_exit_with_distinct_statuses_with_and_without_json`,
    `invalid_focus_is_rejected_before_supervisor_connection`,
    `closed_stdout_pipe_is_not_a_panic`); calling terminals
    (`messages_keep_their_wire_bytes`,
    `callers_act_in_their_own_tab_without_changing_the_active_tab`,
    `a_transient_popup_caller_never_removes_its_paneless_tab`,
    `commands_from_a_terminal_target_its_column_and_stale_callers_change_nothing`,
    `edit_from_files_runs_the_configured_editor_in_its_tab_and_hides_files`,
    `edit_parser_sends_one_absolute_opaque_file`,
    `command_pane_parser_passes_the_argv_through`,
    `command_panes_bound_their_argv`,
    `unfocused_panes_keep_the_selection_and_the_shown_popup`,
    `terminal_session_inverts_the_terminal_identity`,
    `caller_output_finds_a_popup_and_omits_an_absent_terminal`); CLI JSON paths
    (`json_paths_are_strings_unless_their_bytes_are_not_utf8`,
    `launch_directory_can_disappear_after_the_initial_session_starts`).
    Current source checks cover Files pick and commit, placement of a hidden
    terminal after a pick, `command_requests_bound_their_argv`, and
    `cli_json_pins_session_list_failure_and_busy_bytes` for raw tab
    directories, omitted pane `endpoint` fields, and null or populated
    `busy`, and
    `cli_json_carries_the_full_attention_record_and_quotas_but_human_output_does_not`
    for omitted pane and popup endpoints in JSON and human output.
    Installed checklist items 3 and 4 (`eon workspace` against the window;
    Project, Git, Agent and Anima popups). Installed `eon-8mnr.2` observation on
    isolated headless Sway: from a terminal in an inactive tab, `eon pane create`
    adds its pane there while the new tab stays active, and a stale
    `EON_TERMINAL` exits 3 with the workspace unchanged. Installed `eon-tbn1`
    observation on isolated headless Sway with a stub Agent provider: a shown
    Agent retargeted by `eon tab directory` became the selected, expanded pane
    with the same process, transcript and input; the next Alt+Shift+L started a
    fresh agent at the new directory; hidden and retargeted through Alt+Z, that
    agent parked collapsed at the column's end with the selection unchanged,
    and both agents stayed live. Installed `eon-ecne.1` observation on isolated
    headless Sway: Alt+Shift+Y opened Files at the tab directory with the
    search and Spot footer, its Yazi reading only the packaged configuration;
    Tab and Shift+Z searches moved Yazi; after `eon tab directory` the same
    Yazi process kept its location; `d` trashed a file; and after `q` the next
    Alt+Shift+Y opened a fresh Yazi at the new directory. Installed `eon-ecne.4`
    observation on isolated headless Sway: Alt+Enter on a hovered folder and on
    a search result set tab t1's directory without moving Yazi; Alt+Enter on a
    search with no match changed nothing quietly; after a supervisor kill and
    recovery, Alt+Enter in the recovered Files Yazi refused and changed
    nothing. Installed `eon-ecne.2` observation on isolated headless Sway:
    in Files, Enter on a folder entered it; Enter on a text file opened a new
    selected pane running the packaged Helix on that file at the tab
    directory and hid Files, which reopened at the same place. Installed
    `eon-ecupy` observation on isolated headless Sway, with `[editor] command
    = ["<root>/my-editor", "--wait"]` naming a recording stand-in editor: in
    Files, Enter on a text file opened a new selected pane p2 running
    `my-editor --wait <absolute path>` at the tab directory and hid Files,
    which stayed in the tab. Installed
    `eon-n6ga` observation on isolated headless Sway: `eon pane create --json
    -- sh -c ...` without a calling terminal exited 1 with `caller-required`;
    as the first pane's `EON_TERMINAL` it added selected pane p2 in that
    column, whose Orbit child ran exactly `sh -c <script>` at the tab
    directory and showed the script's output. Installed `eon-zhjj`
    observation on isolated headless Sway with a stub Agent provider: as the
    shown Agent popup's `EON_TERMINAL`, `eon pane create --no-focus --json --
    sh -c ...` exited 0 and added p2 collapsed at the end of p1's column, with
    p1 still selected and the Agent popup still shown; its Orbit child ran
    exactly `sh -c <script>` at the tab directory. The same caller's default
    `eon pane create --json` then selected the new p3 and dismissed the
    popup. Installed `eon-readable-windows-and-child-notices-jf6f`
    observation on isolated headless Sway: `eon workspace --json` printed the
    tab directory and each pane endpoint as JSON strings; human `eon windows`
    printed the independent window's generation as `eon generations` does,
    with `--json` unchanged. Installed
    `eon-prove-close-and-detach-batch-bf8t` observation (edge
    `22915af5dca41f87e706ad548c0506f79c17648f`, installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`) on isolated
    headless Sway, from a pseudo-terminal: `eon tab close t1` on the final
    tab asked `Close the last tab? This quits the window and stops 1
    terminal [p1]. [y/N]`, and `n` left the window open; `eon pane close p1`
    on the final tab's last pane asked the same, and `y` ended the window;
    `eon tab close t1 --json` asked nothing, printed
    `{"ended":{"generation":...}}` and ended the window.
    Installed `eon-agent-sidebar-yx8.9` observation (edge
    `c8c62cb63938b145b13cfa4fe161ea5689807652`, installed `eon` profile
    `/nix/store/m5mzxy8cikz3f6y7k0ldgf7qxmc64bji-eon-0.1.1`, EONW 19) on
    isolated headless Sway:
    - `eon workspace --json` gave each pane and popup an `attention` of
      exactly `state`, `app` and `name`, or null. Examples are
      `{"state":"idle","app":"codex","name":"Create proof file | w"}` and
      `{"state":"unavailable","app":null,"name":null}`.
    - It gave each tab an `attention_rollup` and the snapshot `sidebar`.
    - Human `eon workspace` printed `attention=`, `app=` and `name=` per
      terminal, `attention=` per tab and a `sidebar` line.
    Installed `eon-ed9d.1` observation (this change on edge
    `f02f2214c8b8c543f00c65102781d99d9adf1e92`, tested tree
    `0f9daedcf28c67edbff54106922f3f5c4700535b`, package
    `/nix/store/cbm43x2541v809cgibah2qqapi3vbs11-eon-0.1.7`, EONW 24) on
    x86_64 Linux native Wayland, isolated headless Sway:
    - From pane p1, `eon workspace --json` gave
      `"caller":{"terminal":"session-1","tab":"t1","pane":"p1","popup":null}`.
    - A fresh `claude -p` (Claude Code 2.1.303) and a fresh `codex exec` (Codex
      0.165), each with only the packaged skill installed project-locally,
      were asked to start `top` beside them without disturbing the person. Each
      ran `eon pane create --no-focus --json`.
    - p2 and p3 joined column 1, and the active tab t1 and the selected pane p1
      stayed.
  - **Covered popup (`eon-knowp`):** an ended transient popup shows again the
    popup it covered, after a workspace switch and in place, keeps it when a
    pane action's stop of the transient fails, shows it after `eon popup hide`
    of the transient, and returns to the pane when it covered none or a pane
    action dismissed the transient
    (`an_ended_transient_popup_shows_the_popup_it_covered_again`).
  - **Scrollback (`eon-u5bvd.4`, automated tier):** the source is the active
    tab's shown popup, else its selected pane; a live Scrollback, a hidden or
    pending tab name none, and its key again hides it
    (`scrollback_snapshots_the_shown_terminal_and_covers_it_as_a_transient`).
    The snapshot is a 0600 file in a fresh 0700 directory of a 0700 store,
    and a link planted at the store or the next directory refuses the write
    (`snapshots_are_private_and_a_planted_link_refuses`); the notice line
    names the bound's cut and the alternate screen
    (`a_notice_line_names_the_bound_cut_and_the_alternate_screen`). The start
    sweep removes dead supervisors' snapshots, keeps a running one's and an
    adopted terminal's, and an owned snapshot goes when its terminal ends
    (`the_start_sweep_keeps_adopted_and_running_snapshots_and_ends_remove_them`).
    `adoption_keeps_adopted_and_running_snapshots_and_ends_remove_them` checks the current sweep.
    The catalog rejects `command` and `keep_alive = true` and yields
    Alt+Shift+E to a configured popup
    (`scrollback_owns_its_command_and_yields_its_default_key`). Through a
    real supervisor and fake Orbit, the editor opens the snapshot of the
    shown pane, which is gone after the editor's exit, a dismissal and its
    tab's close; a failed or timed-out export and a
    missing editor fail with `popup-start` or `popup-command`, change nothing
    and leave no snapshot
    (`scrollback_opens_a_private_snapshot_and_removes_it_when_its_popup_ends`);
    the editor's Orbit finds its snapshot already naming its terminal when
    it launches (every Scrollback process test). A recovering supervisor
    sweeps a dead supervisor's snapshot and adopts its recovered Scrollback
    terminal's, removing it when the editor exits
    (`recovery_adopts_a_live_scrollback_snapshot_and_sweeps_stale_ones`).
    After a failed Venus spawn, the recovered Scrollback terminal and its
    snapshot survive. A subsequent supervisor adopts the same run and snapshot,
    and explicit Stop removes the snapshot
    (`recovery_preserves_live_runs_when_venus_cannot_spawn`, `eon-15jvy`).
    A start that fails without confirming its rollback keeps its recorded
    snapshot while the editor may run: a stop that ends the editor removes
    it and the store
    (`a_scrollback_start_whose_rollback_is_unconfirmed_keeps_its_snapshot`),
    and the recovery adopting that editor removes it when it ends
    (`a_recovery_adopts_the_snapshot_of_an_unconfirmed_scrollback_start`).
    With `terminal_access = "none"`, an ordinary EONW request for a new or
    shown Scrollback, with or without a caller and for any invocation intent,
    fails with `terminal-access-off` before a history read, snapshot creation
    or editor start. A callerless Toggle or Focus from the supervised
    presentation remains available, while Show and popup-ID focus refuse for
    every origin. Stopping the window removes its live snapshot and the store
    (`scrollback_authorizes_native_origin_and_denies_eonw_without_terminal_access`).
    The record precedes the editor's start, a record that cannot be written
    starts nothing and leaves no snapshot, and only a failed start whose
    rollback confirmed cleanup discards its snapshot
    (`a_scrollback_record_precedes_its_editor_and_only_a_confirmed_failure_discards`);
    a failed removal is retried on later turns
    (`a_failed_removal_is_retried_on_later_turns`).
  - **Scrollback (`eon-u5bvd.5`, installed tier):** in a private headless
    Sway 1.12 with its own HOME and runtime directory,
    `/nix/store/nzzakslm85qhwgzamyg9506r111jswrv-eon-0.1.18`, from that
    commit's reviewed candidate, whose runtime behaved the same but for
    `--edit`'s transient-popup refusal. After p1 printed 300 numbered lines, Alt+Shift+E opened
    the packaged hx in a Scrollback popup over p1 at line 1, the earliest
    retained line (the command line), through the prompt, 302 lines; the
    snapshot was a 0600 file in a fresh 0700 directory of a 0700 store,
    beside its `.terminal` record, and its text equalled `eon pane history
    p1` byte for byte. `:q` ended the popup, p1 showed again, and the
    snapshot and the store were gone. `eon pane history --edit` is EON-C35's
    proof.
  - **Close by ID without moving focus (`eon-agent-parity-a9g0.3`, whose commit
    is the revision):** runtime
    `background_tab_close_preserves_foreground_state`,
    `pane_close_resolves_any_tab_without_selecting_it`,
    `pane_close_targets_exact_ids_and_prunes_like_an_exit`,
    `background_close_retains_popup_and_last_pane_guards`,
    `workspace_set_refuses_foreign_targets` and
    `hidden_callers_close_only_their_workspace_without_showing_it`; CLI
    `close_parsers_require_one_stable_identity`,
    `close_question_is_target_scoped_and_conservative` and
    `close_question_combines_busy_and_final_warnings_once`; real-binary
    `cli_closes_background_ids_and_preserves_the_presented_workspace`,
    `cli_busy_background_close_confirms_refuses_and_cancels_without_focus`,
    `cli_idle_background_close_ignores_other_busy_tabs`,
    `cli_close_preserves_workspace_scope_and_final_close_results` and
    `a_confirmed_close_inspects_first_and_a_failed_inspection_closes_nothing`.
    The isolated installed observation recorded under EON-C8 (code tree
    `6a89e36`, `/nix/store/pgm8dy6678g9kf4swpxpciwxd0hasspj-eon-0.1.18`) also
    ran these closes with t2 active and its Files popup shown:
    - Background t3 and t1's pane p2 closed by ID.
    - For the busy t1, `n` at a terminal cancelled, and `--json` refused with
      `not-confirmed` (exit 1). `--yes --json` closed only t1 and ended its
      `sleep 300`.
    - A hidden w1's caller closed w1's tab t4, then its last tab, which
      removed w1. The shown w2 did not change, and w1's IDs exited 3 from
      w2's caller and from no caller.

    In the first two, t2, its popup and the compositor focus stayed. Each
    close ended exactly its target's processes.
  - **Editor without Helix (`eon-igae.17.1`, automated tier on x86_64 Linux):**
    with a real supervisor whose
    composition supplies no Helix, a fake Orbit and an unset
    `[editor] command`:
    `without_helix_an_unset_editor_is_visual_and_a_configured_one_overrides_it`
    (an unavailable `$VISUAL` refuses with `edit-command` although `$EDITOR`
    is valid; `$VISUAL` runs first with its arguments; a configured command
    wins over both),
    `without_helix_an_unset_editor_falls_to_editor_with_its_arguments`, and
    `without_helix_and_without_an_editor_the_edit_names_the_setting` (the
    refusal changes nothing and the named setting applies to the next edit).
    `an_unset_editor_comes_from_visual_then_editor_split_on_ascii_whitespace`
    covers the split. The first test, and
    `commands_from_a_terminal_target_its_column_and_stale_callers_change_nothing`
    in the other direction, also show that an `eon` with Helix and one
    without, of one build, report the same build and component graph and
    present each other's window.
  - **Effective keymap inspection (`eon-configurability-qkq8.4`, automated
    tier on x86_64 Linux and installed tier under isolated headless Sway):**
    `action_ids_are_unique_snake_case_and_cover_fixed_shortcuts`,
    `effective_keymap_and_viewer_groups_project_overrides_and_flags`,
    `viewer_groups_and_effective_bindings_agree_on_every_override`,
    `policy_and_native_alternatives_preserve_their_distinct_boundaries`,
    `config_and_display_keep_their_audiences`,
    `keys_json_and_human_project_effective_keymap`,
    `read_number_keys_validates_semantic_configuration_errors`,
    `keys_parser_and_help_cover_json_target_and_usage_errors`,
    `keys_cli_errors_and_live_projection`,
    `help_skill_and_usage_name_sessions_and_old_commands_are_invalid`, and
    `literal_shortcut_defaults_preserve_both_platforms` (with `yazelix-venus`
    delegating `Alt+/` rendering to `viewer_groups` and pinning byte-identical
    Linux and macOS fixtures). Installed observations of
    `/nix/store/6naj21qwkd1bvgpkwcb18g4wqk6xykib-eon-0.1.24`, built from tree
    `bcd32104614cb5fe7ce137b5475a60aa9345d087` before the rebase that landed,
    checked live `Alt+/`
    against `eon keys` and `eon keys --json` inside the session across all 45
    rows (including `Alt+M` overriding `Create pane` and unbound `Editor`
    omitted from `Alt+/`) plus semantic configuration validation
    (`[terminal] font_size = 0` exiting 1 with `invalid-configuration`) and
    on-disk `[session] number_keys = false` projection (`number_keys_source`
    equal to `"config"`).
- **Open proof:** Re-proof of EON-C10 on the beta candidate is pending under
  eon-igae.7.5, after the remote-chain amendments. Installed Scrollback
  re-adoption after a failed Venus spawn remains open.
  Typed IDs (`eon-tlam2`): run `session_operands_round_trip_by_kind`,
  `typed_request_targets_reject_wrong_kinds_on_both_sides`, and Runtime's
  `orbit_owned_request_guards_refuse_before_dispatch`.
  Check the beta compatibility corpus on the same tree.


- Amended on 2026-11-15 (exact text approved by eon-overseer under Lucca's delegation, 23:50Z comment) by `eon-orp67`: Tutor. Core CLI and progress
  proof belongs to `eon-orp67.1`. Startup hint proof belongs to `eon-orp67.4`.
  Optional checking (`eon-orp67.3`) remains Planned.

### Tutor CLI and progress

Full Eon's product CLI provides eon tutor, eon tutor list, eon tutor N, eon tutor next
and eon tutor --reset. N is a decimal lesson number in the catalog's 1-based range. Each
accepts a single --json before or after its operation. Conflicting operations, repeated
flags, extra operands and invalid lesson numbers fail with usage status 2 before
mutation.

eon tutor prints a welcome and the current lesson in the invoking terminal and exits;
missing progress selects lesson 1. eon tutor N selects and presents N without marking
intervening lessons. eon tutor next always advances by one regardless of verification,
unmet goals, missing tools or unavailable Eon state. At the final lesson it retains that
lesson and reports the end; it never wraps. list reports current selection and every
lesson's read/verified state without mutation or creation of missing state.

Presenting a lesson marks it read, meaning delivered to the invoking person or program,
not comprehension. next also marks the lesson being left read. --reset resets current
selection and verification/read history to the initial state and then presents lesson 1,
leaving only its read mark. It changes only tutor progress and never closes, attaches,
creates or selects a window/tab/pane, executes a lesson step, deletes practice files,
edits configuration or resets another application.

Progress is per Eon user state root, shared across invocations/windows, with a format
version and stable lesson IDs. The v1 file is eon/tutor-v1.json under an absolute
XDG_STATE_HOME, otherwise .local/state/eon/tutor-v1.json under an absolute HOME.
Mutations are serialized and atomically published; malformed/unsafe/unsupported state
reports an error without overwriting it. Format migration retains the old versioned
file. No terminal input/content, project paths or provider credentials are persisted.

--json changes presentation only, retaining each operation's effects. A successful response is one JSON object with schema_version:1, catalog_version, current_lesson, check_available, lessons and check_result. Each lesson has id, number, title, text (rendered instruction lines), read, verified, checkable and blocked_reason (null or a concise diagnostic). check_result is null outside check; within it status is passed, unmet, blocked, unavailable or ungraded, with a concise reason. Human output shows verified separately from read/unverified and labels ungraded lessons. JSON never includes terminal contents, keystrokes or provider messages.

Optional capability: a build implementing the bounded checker additionally provides eon
tutor check [--json]. It inspects a fresh public Eon session snapshot without workspace
mutations and evaluates only the current lesson's declared current-state predicate.
Caller.tab is the target when present; otherwise the resolved session's active_tab. A
passing check marks that lesson verified; failed checks preserve prior progress and
historical verification. Existing state may satisfy the predicate; check does not attest
that a lesson action occurred or a particular input was used. The detach/return guide is
ungraded and cannot be marked verified. check is never a prerequisite for next.

The checking capability is optional in the beta: check_available is false and check is
absent from help/recognized operations until that slice ships; checkable still describes
catalog goals. A build without it treats check as an unsupported operation (status 2),
never a successful no-op. A build with it returns 0 on passed or explicitly ungraded, 1
on unmet/blocked, 3 on a stale/unknown target, 4 on unavailable/incompatible/ambiguous
session inspection. Other tutor success is 0, storage/operation failures 1 and invalid
arguments 2. JSON failures have schema_version:1 and an error object with code and
message, with no partial mutation.

Missing tools, including a missing real configured editor, remain unverified with an
explicit reason and never cause fake tool success or block navigation. Lessons/keys use
the existing resolved Shortcuts owner; unavailable bindings are labelled and CLI
alternatives are shown, never presented as active defaults.
Printing/list/navigation/reset work without a graphical session, including over SSH. No
observer, key recording, terminal-content grading or new protocol is introduced.

The existing first normal startup directory-picker notice may present the Eon-supplied
tutor pointer once after successful initial picker startup. Its bounded versioned
discovery marker is distinct from lesson progress: tutor commands do not consume it, and
--reset does not reset it. A failed initial startup does not consume it. This adds no
popup or automatic tutorial launch.

## EON-C11 — Runtime generations and presentation

- Amended on 2026-12-22 (approved by eon-desk under the contract-text decision right) by `eon-yody0`: A lifetime directory also holds `dds.sock`, its
  Files Yazis' shared socket. Cleanup removes it by exact name and only once
  dead. A live or unsafe one retains the metadata and the directory.

- Amended on 2026-12-01 (approved by eon-desk under the contract-text decision right) by `eon-1yjwc`: Implicit Quit checks product ownership and
  a named Stop can still reach an unclassified peer.

- Amended on 2026-11-15 (approved by eon-overseer under Lucca's delegation (15:54 and 16:27)) by `eon-t3fyd.3`: independent full-Eon lifetimes,
  active-build launch/selection, retained exact attach, namespace arbitration,
  bounded overflow cleanup and active-launcher Routing/Delegation. Preparatory
  publication checks do not implement public Update. Proof belongs to this bead;
  the contract's overall support/proof status is unchanged.

- Amended on 2026-11-14 (approved 2026-11-13 under Lucca's delegation) by `eon-t3fyd.14`: implementing the private identity/active-launch format
  (layout SHA-256 `e6fa46de1b6a072216271c19387247e9ffb067783105642cb9048e1cb20f3612`).
  Automated proof belongs to this bead; installed proof remains scoped to the
  overseer's accepted artifact and observation.

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation) by `eon-pj2ed`: default namespace selection follows EON-C23; bare launch
  retains exact-current behavior. Proof pending in `eon-pj2ed`.

- Amended on 2026-11-11 (approved by Lucca, relayed by eon-overseer) by `eon-g3vdz` / `eon-l4e7s`: separate terminal start and cleanup budgets,
  retain failed-start cleanup owners, and extend client waits through initial
  Files fallback; Reserved Stop bytes stay unchanged. Proof is scoped to the
  automated x86_64 Linux checks of tree
  `6b982caf4baa4006a64007b8a9fae6c4052955b8`, landed in `283bf76a`, and to
  isolated observations of
  `/nix/store/g275nr936szmx8fwwr4v4q9xxxscf6v0-eon-0.1.22`, built from tree
  `171452008c1ca9ba7ed0b0c3200c5643e4d30f33` before the review fixes. This does
  not upgrade the contract's overall proof status.

- Amended on 2026-11-12 (approved by Lucca under his "auto-decide" delegation, relayed by eon-overseer) by `eon-jbr1w`: complete window-build
  routing, retain caller validation and explain how to clear a foreign caller.
  Proof is pending this bead's exact-tree checks and isolated observation.

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-12 (approved by eon-overseer under Lucca's standing mandate) by `eon-u199d.3`: same-build reload rereads configuration and
  rollback restores accepted Venus launch arguments. Installed proof is
  pending the overseer's isolated post-refresh observation.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's auto-decide mandate) by `eon-u199d.1`: explicit Venus-only Reload. Its isolated
  installed proof and user documentation remain pending in `eon-u199d.2`.
  Amended on 2026-10-30 (approved by Lucca, relayed by eon-overseer) by `eon-agent-parity-a9g0.15`: only the Venus a supervisor starts attaches to
  its window's terminals, proved by its amendment proof below.
  Amended on 2026-11-03 (approved under eon-7cf0y's approval mode, relayed by eon-overseer) by `eon-7cf0y.12`: `eon quit` asks only while a terminal is
  busy, and runtime results and workspace snapshots carry the busy terminals,
  proved by its amendment proof below.
  Amended on 2026-11-03 (approved under eon-7cf0y's approval mode, relayed by eon-overseer) by `eon-7cf0y.9`: a
  generation from another EONW version is stopped through the `eon` it
  recorded, proved by its amendment proof below.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S1): window
  IDs, prefixes and `eon window ls`.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S2): `eon window stop
  previous|all` and `eon quit --all` cover every window, and Stop and Quit name
  windows by ID.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3): `eon attach` and `eon stop` are
  removed and another build is run by Delegation, in the form its EONW takes.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): a Stop result and `eonbase generations --json` list
  `terminals` instead of `sessions` (a delegated Stop still reads `sessions`
  from builds before v0.1.20), and `eon quit`'s question names terminals by
  their terminal IDs.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's 2026-11-06 rule) by `eon-7cf0y.17`: every Stop is the Reserved Stop, whose bytes no
  EONW revision changes, so a window of another EONW version is stopped
  without its build; Delegation serves attach only, proved by its amendment
  proof below.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-rcxu5`: a session command or `eon quit` whose window speaks another
  EONW runs as that window's recorded build (Routing).
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: the `eon window attach [ID]` command name.
  Amended on 2026-12-04 (approved by eon-chief) by `eon-pl20e`: per-client and global pending reply caps and slow-reader reply timeout.
  Amended on 2026-12-05 (approved by eon-chief under LOCAL) by `eon-wfh4z`: unknown terminal data (`terminals=?`, `-`, JSON `null`) and Stop confirmation for non-live generations.
  Amended on 2026-12-06 (approved by Lucca under eon-57jc3; Chief ruling 2026-12-06 18:19 BRT) by `eon-57jc3.3`: the pre-EONW-37 Stop fallback and the recordless full-Eon lifetime fallback are removed.
  Amended on 2026-12-06 (approved by Lucca under eon-57jc3; Chief ruling 2026-12-06 19:24 BRT) by `eon-57jc3.3`: only a committed record establishes the product of a peer of another EONW, so a recordless one is `stop-unavailable` to every Stop that does not name its ID, and a missing record refuses recovery before any surviving host is stopped.
  Amended on 2026-12-07 (owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p` MUST #3; approved by Lucca on 2026-12-07; user value: versioned lifecycle JSON roots and structured `--json` errors; LOC cost: shared with `eon-bilf4`, Rust +252 prod / +257 test, Doc +100) by `eon-bilf4`: top-level `--json` replies for `eon quit`, `eon quit --all`, `eon window reload`, `eonbase generations`, and `eonbase stop` carry EON-C10's `"schema_version": 1`; per-generation items inside `window stop` / `quit --all` `results` stay unversioned (`{"stopped":{...}}` or `{"error":{"code":...,"detail":...}}`).
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: Routing refuses incompatible live owners safely.
  Estimated shared Rust LOC: Children A and B, +467 production / +420 test.
  Cutover proof remains open.
  Amended on 2026-12-13 (approved by eon-desk under the owner's delegation) by `eon-zb8qe`:
  in `eon quit`'s outside-Eon multiple-window listing, each stoppable
  independent-window row prints `eon window stop ID --generation GEN` with the
  full typed ID (default rows, the unclassified-peer refusal, and unavailable
  rows keep their existing text).
- **Consumer:** Eon and eonbase users launching or targeting a product generation.
- **Trigger:** Launch current generation, inspect an older live generation,
  present a compatible existing surface, stop one window, stop a selected set of
  windows, or quit one window or every window.
- **Result:**
  - Eon and eonbase use separate runtime namespaces. Bare full-Eon launch
    selects by the invoked active build as below; eonbase lifecycle defaults
    use their exact build-derived generation. Full-Eon window
    commands selecting the preferred default window (`w-default` from
    EONW v52), including `eon window attach` without an ID,
    use EON-C23's namespace selection. Eon session control follows EON-C10's
    caller and explicit-target rules.
  - A full-Eon generation identifies one runtime lifetime in its private
    namespace, including EON-C15 recovery. Its directory and Orbit component
    generation identify that lifetime. IDs retain `g1-` plus 32 lowercase hex
    digits, allocated independently of the build and collision-checked in the
    namespace. Validation accepts both equal and distinct lifetime/build values.
    Build identity remains Runtime's digest of Eon's immutable source/assembly
    inputs, including runtime/EONW source, defaults, graph, Cargo and generated
    composition inputs. Mutable configuration, store/profile paths, PIDs and
    live state define neither build identity nor a replacement lifetime.
    eonbase retains build-derived generation identity.
  - Lifecycle inspection separately reports creation and active build under
    EON-C10's identity/inventory clause. Creation build is fixed; active build
    identifies the controlling Runtime. Planned Update preserves the lifetime,
    local session IDs and membership; it introduces no cross-window sessions.
  - Planned Update (`eon-t3fyd`) carries a running window's state across the
    replacement as one checkpoint of validated logical state, taken only when
    no work is in flight: an accepted request, a terminal start, a registry
    change, a pending management reply or helper sample, or a Stop. Otherwise
    the checkpoint is refused and the current Runtime keeps its work. Planned
    Update Commit serializes workspace mutation before capture. Its 1,500 ms
    quiesce budget includes concurrent limits of 1,250 ms to settle helper work
    and reap children and 1,000 ms to drain management exchanges. Commit
    refuses before exec when work remains unsettled, including a deferred
    registry operation, held ordinary exchange, startup, Stop or failed-start
    cleanup. A live detach notice or an accepted action from it also refuses
    Commit. A detached Linux window with a resident notice can be updated after
    the notice is dismissed or otherwise settled and its actions are handled.
    Commit also refuses while the window's initial pane runs past `terminal-1`
    because the checkpoint does not carry its terminal ID; the refusal explains
    why and tells the user to close that pane or retry after it exits
    (carrying it in the checkpoint is tracked under `eon-w189p`).
    The current Runtime retains outstanding work on refusal. Connections still
    in the listener's backlog stay queued for its owner, which checks their
    EONW before dispatch. Existing Orbit hosts and their programs continue
    running. The checkpoint is not an EONW snapshot
    and holds no in-memory layout, process handle, descriptor or terminal
    contents. Changes to its schema version it; EONW-only changes do not. It is
    transient, read once by the replacing Runtime, and adds no durable recovery
    database or retained old-schema reader.
  - Ordinary accepted `eon.sock` exchanges, including while a terminal starts,
    have a 250 ms whole-request read budget and a 2,000 ms whole-reply write
    budget. Action execution keeps its own limits. These exchanges use their
    own I/O budgets before the Update Commit quiesce clock starts. While a
    client (a calling terminal, or a callerless peer process) has 16 unsent
    replies or 16 MiB of replies queued, or the supervisor holds 64 unsent
    replies or 64 MiB across all clients, the supervisor refuses that client's
    new request before dispatch with supervisor-unavailable (exit 4), and the
    refused request has no effect. The Reserved Stop is always served under
    overload, and a request is never refused after a mutating action is
    applied. A client that reads its reply too slowly past the reply deadline
    gets supervisor-unavailable (exit 4) with the detail 'reply timed out'.
  - On fresh supervisor startup, Runtime preserves standard input, output
    and error and marks other inherited descriptors close-on-exec before
    starting workers or children. If isolation fails, startup fails before
    the window is admitted. On Linux a caller may supply `WAYLAND_SOCKET`
    with an inherited, connected Unix stream above standard error. Runtime
    passes that connection only to the initial Venus child and releases its
    own copy after spawn. An absent or invalid input uses ordinary Wayland
    display lookup. Later presentations open a connection through that
    lookup. A launch or recovery command may forward the caller's input to
    the fresh supervisor that will consume it. Darwin uses its native host.
  - Planned Update keeps the same supervisor PID, window lifetime, directory,
    listeners, locks, Orbit host, run, process, start, endpoint and record
    identities, management leases, PTYs, running programs and Orbit terminal
    state. It restores the window's workspace from the checkpoint under the
    same lifetime. Natural terminal exits are reconciled once and not revived.
    Future launches use the target build. The old Venus control connection and
    diagnostic pipe stay open through re-exec. The target verifies the exact
    Venus child and its process start before taking ownership of its handles.
  - Planned Update control is independent of EONW. Runtime's canonical
    `eon-workspace-protocol` crate owns one Update-only format, EONU, which is
    versioned apart from EONW; EONW-only changes never change it. Its 6-byte
    prefix (`EONU` and the little-endian version) is fixed, as EONW's is, and
    a reader decides on the version from that prefix alone.

    A full-Eon window's supervisor serves EONU on `update.sock`, a mode-0600
    socket beside `eon.sock` in the private lifetime directory, whenever it
    can bind it. It removes the socket no later than `eon.sock`, and it answers
    only peers of its own user. A failure to bind or serve `update.sock` never
    fails the window's start or ends its supervisor; the window then cannot be
    updated in place. One connection carries one request and one reply.

    Messages on `update.sock` carry bounded lifecycle data only: identities,
    builds, version numbers, paths, the retained terminals' Orbit versions,
    and results. They carry no workspace action, layout or terminal contents.
    The window's exchange with a target's validation child runs over that
    child's private pipes, never over `update.sock`. It carries the window's
    checkpoint described above.

    No EONW is decoded in either exchange. Every frame is length-bounded and
    exactly version-checked, with one current decoder. Unsupported, truncated,
    oversized or malformed input, or input in another EONU version, is
    refused and never authorizes exec, signal or mutation.

    Planned Update carries the initiating connection, request identity,
    validated caller and origin, selected target and reply progress through
    re-exec for one bounded final outcome. Inspection reports the lifetime,
    creation and active builds, active executable, and actual presentation
    status. It reports the last admitted Preflight or Commit outcome by
    request ID, including the target EONW on successful Preflight, so a lost
    reply can be disambiguated without a workspace decoder.
  - Update discovery reads a selected lifetime directory without decoding its
    EONW. It verifies the directory's privacy, the socket object and the
    peer's user. It also verifies that the answering supervisor reports that
    same lifetime and namespace, comparing the namespace by file identity, not
    by spelling. EONW Routing is not a prerequisite. A window without
    `update.sock`, or one that speaks another EONU version, refuses with
    update-refused and the one manual move, never a fallback to an older
    format.
  - Bare full-Eon launch selects the sole live lifetime recorded for the invoked
    active build. With none live it considers recoverable records for that build
    and applies EON-C15 to the sole validated candidate before allocating a
    fresh lifetime. Multiple candidates, contradictions or uninspectable
    possibly-live residue for that build refuse. A valid record for another
    active build does not block launch solely because its EONW is incompatible.
    A lifetime without a committed record names no active build for
    exclusion/preference. This classification is not execution authority. A
    present unreadable, unsafe or malformed record refuses classification and
    never falls through to a launcher link. Namespace-root trust checks still
    apply.

    A namespace launch lock serializes selection, creation/publication and the
    private active-build publication boundary. New locks are acquired namespace
    launch then lifecycle; launch releases namespace arbitration after listener
    publication and never waits on a lifecycle while holding it. Competing
    launches converge. Publishing a target build already owned by another
    lifetime in that namespace refuses; independent namespaces may use it.
    The lifecycle lock retains listener/teardown ownership. For planned
    Update, the live supervisor already holding the lifecycle lock tries the
    namespace launch lock without waiting and refuses if it cannot acquire it.
    It holds both through active-build publication and then releases the
    namespace launch lock. Public Update adoption remains planned.

    At the existing generation-entry bound, launch and cleanup-enabled discovery
    first attempt a bounded dead-record sweep under namespace arbitration,
    trying lifecycle locks without waiting and skipping held locks. Existing
    private-directory, dead-endpoint and host-free cleanup checks apply; hosts,
    unknown residue, unsafe objects and errors are retained. No management
    action or signal is sent. Re-list and refuse automatic selection if residue
    still exceeds the bound. Deadline-limited inspection can refuse rather than
    wait for cleanup. Read-only report/background discovery never sweeps. A
    refusal names the observed count, directory and bound, with the exact
    `eon window stop <full-id>` and subsequent `eon window ls` steps; C23's
    complete-lifetime-ID fallback keeps exact Stop available.
  - Older live generations that speak the current EONW remain discoverable,
    presentable when compatible, and stoppable through their own supervisor;
    presentation still requires the exact current EONW and component graph. A
    generation from a build with another EONW version is listed as
    incompatible, with the EONW version its replies carry, and this `eon` does
    not inspect it. `eon window ls` reports its `stop` as available.

    Only its committed record can establish its product. For one whose
    product cannot be established, such as one without a record, `eon window
    stop` with the preferred default window selector (`w-default` from EONW
    v52), `previous` or `all`, as well as `eon quit` and `eon quit --all`, send
    no Stop and report it `stop-unavailable` with the `eon window stop ID`
    command, which names its ID and sends the Reserved Stop. Every other Stop
    of it, through `eon window stop`, `eon quit` or `eon quit --all`, sends
    the Reserved Stop (below) after this `eon` asks any question the command
    asks. Its live and busy terminals are unknown here, so human-mode `eon
    window stop`, `eon quit` and `eon quit --all` always ask.
    They name the window by its ID as `eon window ls` shows it: `Quit window
    ID? It runs another Eon build, so its terminals are unknown. [y/N]`, or
    `Stop window ID? …` for `eon window stop`. Any other stoppable generation
    whose terminal data is unknown (such as a `corrupt` generation with Reserved
    Stop available) likewise always asks in human mode (`Stop <subject>? Its
    terminals are unknown. [y/N]` or `Quit <subject>? Its terminals are unknown.
    [y/N]`) and never claims `0 live terminals`.

    A supervisor that answers the Reserved Stop in its versioned framing is
    `stop-failed`.
  - A generation records its active controlling `eon` executable as an opaque
    launch input. `eon window attach` uses
    this record as Delegation describes; commands use the same record and build
    lookup as Routing describes. Reading or using the record does not require
    an EONW change, a package-manager query or a second component graph.
    Full-Eon's full and no-Helix installed Nix wrappers preserve reconstructible
    launch arguments and the environment as the wrapper received it, except
    variables its interpreter sets, before applying composition-owned values.
    Interpreter-owned `_`, `PWD` and `SHLVL` are recreated for each target rather
    than carried as user inputs. Exported Bash functions retain their behavior;
    their interpreter serialization is not a byte-preservation guarantee.
    On Linux the saved launch inputs omit `WAYLAND_SOCKET`. Native child
    launch environments and Update replay use that saved baseline.
    Preparing a later build for the same lifetime replays that lifetime's saved
    launch inputs with the target's validated wrapper facts; it never substitutes
    the active wrapper's expanded environment for that saved baseline. A fresh
    lifetime explicitly launched from a terminal uses that terminal's actual
    current environment, including inherited values and user edits. It does not
    infer an ancestor's pre-wrapper inputs or strip inherited paths. Ancestor
    provenance for such fresh launches is a separate planning boundary.
    A wrapper adds its known prefix only when absent; an existing matching entry
    leaves the user's value intact. Presence-empty and absence remain distinct.
    Saved original inputs retain their exact entries and duplicates.
    User-owned entries are retained, including
    entries equal to a wrapper prefix. Removed wrapper-only values do not
    survive preparation. Route, attach-delegation and caller markers do not
    authorize a new supervisor or propagate to its children. Each terminal still
    receives its own caller identity through the existing launch owner.
    Existing programs' environments remain unchanged. Capture entries never
    reach terminal programs. Missing, malformed or contradictory launch facts
    make a target ineligible and refuse target preparation before runtime
    mutation. Runtime consumes opaque validated launch paths and never queries
    a package manager for these inputs. This is preparatory infrastructure;
    actual Update execution and relocated-bundle target qualification remain
    planned in their owning slices. Launch-capture ineligibility does not fail
    an ordinary Eon command or launch.

    Full Eon stores `generation`, `created_build`, `active_build` and optional
    `active_launcher` together in an owned mode-0600 regular `identity` file
    in its owned mode-0700 generation directory. Format 1 is `EONI`, u16
    little-endian 1, three raw 35-byte canonical identities in that order,
    then presence 0 or 1. None ends at byte 112. Some adds a u16 little-endian
    length N in 1..4096 and N raw Unix path bytes: absolute, no NUL, preserving
    non-UTF-8. Total size is 114+N, at most 4210 bytes. Reads use
    NOFOLLOW/NONBLOCK/CLOEXEC, take at most 4211 bytes, and reject overflow,
    wrong magic/version/length/identity/presence/path, trailing bytes,
    directory-generation mismatch and unsafe type/owner/mode. No environment,
    host map or component graph is stored; the launcher is not a build digest.

    Under the lifecycle lock, fresh publication creates a private new temp,
    writes the complete record, syncs the file, renames it and syncs its
    directory before starting hosts. It precedes control-listener binding and
    session registration. The `eon` symlink is a projection of the committed
    record. Projection failure does not undo that record; missing/stale links
    can be repaired from it only under the lifecycle lock. Reads use its
    stored path even without the link; an absent or corrupt record, or
    launcher None, never falls through to the link. Build and path are never
    combined from different sources.

    Compatible live G/creation/active identities must agree with the committed
    record; contradictions refuse automatic selection or execution, never mix
    sources. Recovery retains creation and active-launch facts and requires
    active build to equal the executing build. Exact-window attach can select
    that retained lifetime without a live supervisor, delegating to its active
    launcher when needed and applying EON-C15's exact host validation under
    lifecycle ownership. The record is selection metadata, never host-management
    or signaling authority. Unknown/conflicting publication refuses recovery.
    Missing record with surviving hosts, pending pairs included, refuses
    recovery before stopping any of them, and neither backfills identity nor
    guesses host launch facts.
    Missing record with no surviving hosts may publish before fresh startup.
    eonbase writes no identity. In-place Update remains planned.

    All four dead-discovery/teardown sites share one lifecycle-locked metadata
    cleanup rule. Keep exact dead-socket cleanup for `eon.sock`, `update.sock`
    and `dds.sock`, which the window's Files Yazis share. Before removing
    identity or launcher, enumerate only until the first name other than `eon`,
    `identity`, `eon.sock`, `update.sock` or `dds.sock`. A live or unsafe
    `dds.sock` is left in place and retains both metadata objects, so the
    lifetime directory stays until a later cleanup finds that socket dead or
    gone.
    Any residue or enumeration/validation error retains both metadata objects
    with a diagnostic. This includes terminal/management
    sockets and records, pending markers, unsettled temps and even an empty
    Scrollback `snapshots/` directory. An absent supervisor socket does not
    establish host absence. Validate owned metadata types, revalidate exact
    objects before unlinking, then remove hostless metadata and the directory
    without recursion. Identity without a link is valid residue and follows
    the same retention/removal rule. Session cleanup and failed-start owners
    settle hosts and children; metadata cleanup sends no management action or
    signal. Read-only discovery cleans and repairs nothing. Reserved Stop
    remains independent of missing or corrupt private metadata.
  - **Routing.** When a session command (EON-C10), `eon events` (EON-C39),
    `eon quit`, or `eon window reload ID [--json]` selects a live generation
    whose supervisor speaks another EONW version, `eon` executes that
    generation's recorded `eon` in its own place. The original arguments,
    working directory, environment, standard input, standard output and standard
    error pass through, except that `EON_ROUTED` is set to the selected
    generation. That build's output, including JSON, and exit status are the
    command's. The JSON contracts for this build's workspace, events and reload
    output apply only when this build produces the reply or stream.
    Routing occurs before consuming command input or sending a
    mutation; it does not replay a command after an uncertain reply. No Eon
    build interprets another EONW version's workspace payloads.

    Selection follows EON-C10 and EON-C23.
    A calling terminal with no validating supervisor selects only the live
    generations of its namespace that this `eon` cannot inspect, narrowed to
    the generation the terminal's Orbit log names while that log remains, when
    exactly one remains. Ambiguity, an unknown caller, unsafe state, a dead
    endpoint, timeout or corruption does not authorize routing or substitution
    of a different window.

    One command makes at most one routing hop: an `eon` run with `EON_ROUTED`
    set, to any value, never routes again. Eon removes the variable from the
    environment of every supervisor, terminal and Venus it starts. Without a
    valid recorded `eon`, when that executable is gone or cannot be executed,
    or when a further routing hop would be required, the command fails with
    `supervisor-unavailable` (exit 4). The detail names the selected window and
    generation and the missing record, executable path or routing marker as
    applicable. An unavailable build's diagnostic suggests opening a new Eon
    window with the installed build. Failure never starts or stops a supervisor
    or chooses another generation.

    `window attach` retains Delegation's own targeting and marker. Stop and
    bulk lifecycle operations retain Reserved Stop. Window creation and listing,
    launch, registry-only and local information commands are not routed.
    The Update baseline is the first build carrying S2a's identity EONW revision.
    A v52 or later CLI routes a supported command only to a verified live owner
    reporting EONW v52 or later. A selected live pre-v52 owner is refused with
    `supervisor-unavailable` (exit 4), even without an explicit target. The
    detail is "Eon window ID (generation G): controlling build B at PATH uses
    EONW N; restart that window with the installed build to use typed IDs",
    using the selected window, generation, recorded build, launcher path and
    observed version. Without a recorded launcher path, it says "launcher not
    recorded" in place of "at PATH". The CLI executes no launcher, consumes
    no command input, sends no action and selects no other generation on
    refusal. A v52 or later CLI reached by an older build uses its own grammar
    even with a routing or delegation marker. Bare window ID operands, bare
    session name targets and the old `--id` option fail with invalid arguments
    (exit 2). Commands valid in both grammars retain the identity, caller and
    single-hop checks. Equal-EONW direct control retains its behavior.
    This adds no commands to an old parser or forward guarantee for
    pre-baseline CLIs, and makes no owner Update-capable.
    No build decodes another EONW's workspace payloads.
  - **Reserved Stop.** Every Stop, of any window and from any build
    (`eon`, `eonbase` and Venus's Quit), is one request whose bytes no EONW
    revision changes. Every supervisor answers it before it checks the EONW
    version. Integers are little-endian; a string is a `u16` byte length and
    its bytes. The request is `EONW`, version `0` (which no EONW revision
    uses), kind `1`, flags `0`, payload length `37`, then the generation as a
    string: 49 bytes. A reply is `EONW`, version `0`, its kind, flags `0` and
    its payload length, then the payload of that kind: kind `132`, Stopped
    (the generation, then a `u16` count of at most 256 stopped terminal IDs,
    each 1 to 128 bytes of ASCII letters, digits, `-`, `_` and `.`), or kind
    `130`, Failure (a code of 1 to 128 such bytes, then a detail of 1 to 1024
    bytes of UTF-8). The
    supervisor answers a request for another generation with
    `generation-mismatch` and a malformed one with `malformed-action`, both
    Failure replies, and stops nothing. The first 6 bytes of every EONW
    message, `EONW` and the `u16` version, keep this layout in every
    revision, so a reply in another framing names that supervisor's version.
  - **Delegation.** To present a lifetime through its active controlling build,
    `eon` runs that build's recorded `eon` as `window attach ID` in the
    generation's namespace (`EON_WINDOW_RUNTIME_DIR` set to an independent
    window's root, else unset), with `EON_ATTACH_DELEGATED` set to the
    generation. ID is the full typed lifetime ID or independent window ID
    (EON-C23). A known live pre-v52 owner is refused under the same rule as
    Routing. For a dead lifetime whose committed active build differs from
    the invoking build, the CLI sends the same full typed selector and marker
    to the recorded launcher and passes through that launcher's output and exit
    status. A launcher that rejects this selector exits 2 before attaching or
    recovering anything. A v52 or later launcher can recover that exact
    lifetime when EON-C15's checks pass. A failed exec names the recorded
    launcher path. The marker must name a lifetime whose recorded active
    build equals the executing build, and the named window must hold that
    lifetime. Then `eon window attach ID` presents only that generation.
    Any other value, or a window that does not run it,
    is invalid (exit 2) and sends nothing: the marker narrows the named
    window and never selects another, so a delegated attach reaches only its
    generation and never delegates it again. Eon removes the variable from
    the environment of every supervisor, terminal and Venus it starts. `eon
    stop` and `eon attach` are invalid commands (exit 2).
  - `eon window stop previous` and `eon window stop all` (EON-C23) attempt each
    selected window with the existing validated Stop of each of its generations.
    Human mode confirms each window, while `--json` returns `{"schema_version":1,"windows":[...]}` (EON-C23)
    without confirmation. Declining one window reports that no Stop was sent for
    it. Without a terminal, that window is `not-confirmed` (exit 1), and the
    command exits with the largest status. Earlier outcomes remain and later
    windows continue. Failed or unavailable windows do not suppress later ones
    while the CLI remains running. A Stop of the caller's own terminal can end
    the CLI before it receives that result or attempts later windows, so run
    from outside the selected windows when a complete result is required. When
    the CLI completes, it exits nonzero if any Stop attempt fails. Neither
    command forcibly kills a process.
  - `eon quit [--json]` stops one window with the existing validated Stop of
    one generation and Stop's JSON result. In human mode it asks first only
    while a terminal of that window other than the calling terminal is busy
    (below). The question is `Quit this window? It stops N terminals; M still
    running: NAME, NAME and K more. [y/N]`, where N counts the live terminals
    Stop ends and each NAME is a busy terminal's name; outside Eon it says `Quit
    window WINDOW?` with the window's name (EON-C23), else its ID. A decline
    prints `cancelled; this window keeps running` (or `window WINDOW`) and
    stops nothing; EON-C10's confirmation rules apply.
    While no terminal is busy it stops without asking. When it cannot inspect
    the window's busy terminals, it asks and names every live terminal of the
    window by its terminal ID, the calling terminal included. Run from an Eon
    terminal, it stops the generation whose supervisor validates that
    terminal's `EON_TERMINAL` (EON-C10); when caller discovery completes and
    no supervisor validates the caller, it fails with `unknown-caller` and
    stops nothing; when no owner can be found because discovery cannot inspect
    a supervisor, EON-C10's `supervisor-unavailable` failure is preserved and
    nothing stops. Run without `EON_TERMINAL`, it considers full-Eon windows
    in the default namespace and every independent namespace (EON-C23).
    If a possibly live peer's product cannot be established, it fails with
    `stop-unavailable` and names the peer. It gives the `eon window stop ID`
    command that stops it or, when this `eon` cannot stop it, `cannot stop:
    REASON`. It sends no Stop.
    Otherwise it stops the only full-Eon window. With none it fails with
    `missing-supervisor`. With several it fails with `ambiguous-window`,
    stops nothing, and names each one's window ID as `eon window ls` shows it,
    its name, state, live terminal count when inspectable (otherwise unknown)
    and the command that stops it (`eon window stop ID --generation GEN` with
    the full typed ID for an independent window, or `eon window stop ID` for a
    default-namespace row), or, when this `eon` cannot stop it, `cannot stop:
    REASON`.
    `eon quit --all [--json]` attempts Stop of every identified full-Eon
    window, in `eon window stop all`'s order, the caller's own window last.
    For a peer whose product cannot be established it reports
    `stop-unavailable` with the same command or reason, sends it no Stop,
    and continues with the other windows. It asks for each eligible
    window as `eon quit` does, except that every question, the caller's own
    window's included, says `Quit window WINDOW?`; outside Eon, the preferred
    default window (`w-default` from EONW v52)
    counts as the caller's. With `--json` it prints `eon window stop all
    --json`'s `{"schema_version":1,"windows":[...]}` object (EON-C23) and exits with the largest status. Neither form
    forcibly kills a process, and quitting the caller's own window can end
    the CLI before it reports, as Stop can.
  - **Busy terminals.** A window's pane or popup terminal, directory pickers
    excepted, is idle only while all of these hold: Eon started it with the
    window's default shell (`[shell] command`), not an explicit command
    (`pane create -- COMMAND`, `tab create … -- COMMAND`,
    `eon run -- COMMAND`, or a popup); its last good Orbit `ProgramStatus`
    reply (ORB-C15) found the child's own group in the terminal's foreground;
    and that reply is less than 3 s old, EON-C31's stale bound. The Files and
    Git popups count as idle whatever they run, because their operations are
    short and rare and counting them would make every quit ask once Files was
    opened. An Agent popup, including one configured with an explicit
    command, counts as idle when a complete ProgramStatus reply younger
    than 3 s for its exact run reports idle EON-C31 attention. If that
    reply has no agent record (unavailable attention), the popup counts
    as idle only when the default-shell foreground test above also
    finds its shell at the prompt. A running Agent program without
    attention records counts as busy.
    An Agent popup with no good reply yet, a stale or incomplete reply,
    or working, background, needs-input, error or unseen-finish attention
    counts as busy. Every other live terminal is busy, including a terminal
    recovered under EON-C15, whose start Eon does not know, and one whose
    foreground Orbit could not read. EON-C8 uses this same classification
    over every remaining popup, before the public busy-list bound. Eon does not see a program that runs in
    the shell's own process group, such as a shell builtin or any command
    under a shell without job control, nor a background job of an idle shell.
    The supervisor derives the list from EON-C31's cached replies and never
    waits on a terminal for it. Each runtime result (a lifecycle inspection
    or Present) and each workspace snapshot of a full-Eon window carries its busy terminals in window order,
    at most 32, each with its session, tab, pane or popup, terminal and name
    (a pane's label, a popup's entry label), and how many more are busy; a
    lifecycle inspection whose request names a live terminal of the window
    leaves that terminal out. eonbase carries none.
  - Bare launch's implicit attach selects by active build under the namespace
    rule above, preserving work controlled by other builds. `eon window attach`
    resolves its namespace or ID under EON-C23, then
    presents only that selected generation; failure never substitutes another.
    Discovery distinguishes current, previous, dead, incompatible, unreachable,
    and corrupt candidates. A live full-Eon candidate also reports its window
    name and the Unix millisecond time its
    supervisor started (EON-C23); `eon window ls --json` prints them as `name`
    and `started_at`, and its busy terminals as `busy`, null for any other
    window. For any generation whose state is not `live` (`incompatible`,
    `unreachable`, `corrupt`, or `dead`), live terminal data is unknown:
    `eonbase generations` prints `terminals=?`, `eon window ls` prints `-`, and
    `eonbase generations --json` and `eon window ls --json` emit `null` for both
    `terminals` and `terminal_inventory`. Only a `live` generation with an
    inspected supervisor emits a JSON array (`[]` when empty) and a numeric
    count (`0` when empty).
  - One per-generation lifecycle lock covers listener and runtime teardown so a
    replacement cannot overlap cleanup; concurrent launch converges on one
    supervisor and terminal set.
  - Present requests native presentation without replacing the live Venus
    process, Orbit attachment, or terminal. A detach keeps every session of
    the window, and a Venus that Present starts shows the last shown session
    (EON-C33; its installed proof is `eon-workspace-switching-shn4.9`).
  - **Reload.** `eon window reload ID [--json]` asks one full-Eon window's
    supervisor to replace Venus with the requesting CLI's own Venus, with
    arguments from the current configuration, even at the same executable
    path. Invalid configuration refuses before retiring the old Venus. ID uses
    the window ID/prefix rules of `eon window ls`. When Routing admits the
    other EONW version, the command first runs with the window's recorded build,
    so Reload requests that build's Venus and retains that build's reload
    behavior and configuration support. With the same EONW version, Reload
    requests the invoking CLI's Venus as before. Routing does not update the
    supervisor, EONW or component set, and every existing reload admission,
    protocol-match and focus requirement still applies in the executing build.
    The target must be a canonical, non-writable
    executable file in `/nix/store`; relocated bundle paths refuse. The
    requesting Venus's EONW, ORBS and ORBF requirements must exactly match
    the running owner's. A mismatch names the need for a fresh window; every
    refusal leaves the old Venus untouched. Unknown or unfocused native
    keyboard focus refuses; the supervisor reads focus again immediately
    before retiring Venus and sends no activation request. Focus can still
    change after that check: the interval includes up to five seconds retiring
    the old process, two failed 30-second admissions and their teardown before
    the own-build fallback starts, whose admission has another 30-second
    allowance. The complete sequence has a CLI reply budget of 111 seconds,
    not a native mapping deadline. `eon-u199d.2` measures both the normal
    replacement gap and the rollback gap.

    Reload keeps the supervisor, lifetime, creation and active builds, active
    launcher and component
    set, Orbit hosts, PTYs, terminals, complete Runtime layout, selected
    session/tab/pane/popup, pending pickers and Agents state. The supervisor
    starts the replacement itself and names its PID and process start through
    AttachAllow. Retirement bypasses ordinary detach's picker dismissal and
    notice. Queued window actions and event publication wait through the
    transition, while Orbit hosts keep running. Dialogs, confirmations,
    zoom, inbox view, IME, terminal text selection and window position reset.
    Success means the existing `ready-v1` admission, not a fresh terminal
    frame; later attachment failures follow ordinary presentation recovery.

    Failed startup/admission restarts the last accepted Venus with its saved
    accepted launch arguments, falling back to the supervisor's own Venus
    with those arguments. Rollback never rebuilds arguments from the edited
    configuration. Failed rollback keeps Runtime and terminals
    alive for an attach retry. Present after clean detach uses the last accepted
    Venus in this supervisor. An unsuccessful exit or failed Present admission
    clears that override, so the next Present uses the supervisor's own Venus.
    Runtime inspection and `eon window ls --json` carry `venus`, its actual
    presenting executable path or null while detached. Reload success JSON
    produced by this build is
    `{"schema_version":1,"window":ID,"generation":GENERATION,"venus":PATH,"accepted":true,"replaced":null,"config_reloaded":null}`,
    where `window` is the non-null EON-C23 ID of the accepted generation.
    A routed reply follows the selected launcher's contract.
    `accepted:true` confirms that the supervisor accepted the request. On
    the current EONW protocol (EON-C10), `replaced:null` and
    `config_reloaded:null` mean this reply does not confirm Venus
    replacement or configuration rereading; neither null means false. A
    supervisor implementing `eon-u199d.3` replaces Venus with
    current configuration arguments on success. Earlier supervisors still
    accept without rereading configuration at the same executable path;
    those windows need one move to a fresh window for this fix. The CLI's text
    acknowledges the request, reports the presenting path and says neither
    effect is confirmed. Accepted replacement updates EON-C27 quota polling
    to the resolved bar widgets; refusal or rollback retains the previous
    polling selection. Failure uses
    the existing failure object: `reload-refused`, `reload-presentation-failed`
    when presentation was restored, or `reload-rollback-failed`, each exit 4.
    Invalid syntax exits 2; unknown/stale window IDs exit 3. eonbase refuses
    Reload. Only a supervisor that implements Reload can perform it; an older
    window first needs one manual move to that baseline.
  - Dead exact residue is removed only after the recorded process is absent or
    dead; a later launch may then create one fresh run.
  - A current launch overlapping clean exit of the final terminal waits for the
    retiring supervisor, then starts one fresh terminal instead of reporting
    presentation success against ended state.
  - Only the Venus process a supervisor starts to present its window may attach
    to that window's terminals as their interactive client. The supervisor
    names that process, by process ID and process start identity, to each live
    terminal's Orbit through ORB-C13 `AttachAllow`:
    - when it starts that Venus, at launch and at every later presentation
      (`eon window attach [ID]`, a window reattached after detach);
    - for each terminal it starts, or recovers under EON-C15, while that Venus
      runs.

    A terminal it cannot name stays unattached, and Venus reports it as it
    reports a refused attachment (`Busy`) and retries. No other process can
    attach to a terminal of a managed window, whether or not the window shows
    it.
- **Important failures:** Unknown EONW version, incompatible presentation,
  stale or mismatched process identity, lost control, partial Stop, or live
  foreign residue fails closed
  without PID/process-name fallback or duplicate Orbit launch. Orbit startup
  and Ready/lease negotiation share one fifteen-second deadline for a new
  terminal; recovery and cleanup retain their five-second bounds. A failed
  start receives a fresh five-second rollback deadline, independent of the
  spent start budget.
  Eon requires no cgroup membership or delegation; Orbit owns bounded PTY
  shutdown through its accepted ORB-C12/ORB-C13 management boundary.
  A Reserved Stop reply that is not one complete reply of the layout above is
  `stop-failed`.
- **Owner:** Eon Runtime generation identity/selection, namespaces, discovery,
  Present, explicit Stop and exact owned residue; Eon supplies immutable
  assembly/default/validator/graph/Cargo/Nix-generated inputs.
- **Consumes:** Orbit management v11 (`ORB-C15` foreground), `ORB-C3`
  admission, EON-C31 polling, and Venus `VEN-C14`.
- **Boundary:** No manager daemon, persisted topology, machine-restart recovery,
  PTY handoff, old-generation backport, updater, Nix evaluation, package-channel
  identity, presentation compatibility window, remote runtime, plugin API, service-manager
  requirement, or automatic eviction. Naming the presenting Venus keeps stray
  same-user processes from taking a terminal's interactive attachment. It is
  not a defence against same-user code that controls the supervisor or the
  named Venus.
- **Assembly boundary:** The `eon-runtime` generation owner hashes Eon's
  source-tree digest into build identity, including runtime/EONW source and
  generated-command inputs. Full-Eon lifetime IDs are independent. Exact
  presentation checks remain; retain the active executable to
  reattach incompatible old work. See
  [generation inputs](ARCHITECTURE.md#defaults-overrides-and-generation).
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `generation_identity_is_stable_bounded_and_namespaced`,
    `discovery_bounds_dead_cleanup_and_rejects_unsafe_metadata`,
    `concurrent_launches_converge_and_generation_stop_is_owner_routed`,
    `bare_eon_attaches_only_to_the_live_current_generation`,
    `launch_overlapping_last_session_exit_starts_a_fresh_session`,
    `previous_and_all_stop_older_generations_when_current_is_unstarted`,
    `batch_stop_preserves_current_until_all_and_reports_unavailable_generations`,
    and `stop_confirmation_refuses_a_replacement_supervisor`; from
    `eon-igae.12.4`,
    `generations_from_another_eonw_are_incompatible_and_not_stopped`.
    Installed checklist items 2 and 12: detach and attach of one live
    generation, and Stop of that one exact generation.
- **Launcher record proof:** `eon-reattach-after-upgrade-n5qv`; that bead's
  commit is its revision.
  - **Environment:** Automated tier; isolated installed tier (private headless
    Sway, x86_64 Linux), builds of candidate `bec810f` (tree `3553ded`,
    `/nix/store/29j46v161wv6hlg4893lhzci6l81m34h-eon-0.1.1`) and of `b1aa8ae`,
    which adds a comment-only change
    (`/nix/store/ihpfdj4lc3664ann3qdknpzrga81c868-eon-0.1.1`). The rebase that
    landed changed only documentation.
  - **Evidence:** `window_attach_runs_the_build_that_started_its_generation`.
    Installed: a detached window was presented again by a later build's
    `eon window attach ID` and by the `eon` its generation recorded; see
    EON-C23.
- **Amendment proof:** The `eon-agent-parity-a9g0.15` amendment is checked by
  `attach_allow_shares_the_request_slot_and_names_the_one_peer_orbit_admits` in
  `runtime/crates/eon-runtime/src/sessions.rs`, against a real Orbit, and by
  `a_workspace_final_close_shows_the_recent_one_and_attach_keeps_it` and
  `replacement_eon_adopts_exact_runs_and_projects_numeric_workspace` in
  `eon/crates/eon/tests/workspace_control.rs` (launch, a terminal created
  afterwards, `eon attach` after detach, and recovered terminals). It landed in
  `9c90032`. Installed observation: the `eon-agent-parity-a9g0.19` commit, in
  the isolated installed Eon recorded under
  [ORB-C3](../orbit/docs/CONTRACTS.md#orb-c3--bounded-interactive-and-metadata-attachment).
  Venus attached at launch, to a later tab, a hidden workspace's tab and a
  keep-alive popup when shown, and to each again after Alt+Shift+D detached the
  window and `eon attach` presented it; typing reached the later tab, the
  hidden workspace's tab and the popup, and the first tab's terminal echoed a
  key. `eon-ahzkt`'s ORBS probe got `Busy`, so its command was never sent, on a
  hidden tab's and a hidden popup's terminal, and on the shown tab's terminal
  while the window was detached.
- **Amendment proof (`eon-7cf0y.12`, busy terminals):** the `eon-7cf0y.12`
  commit.
  - **Environment:** x86_64 Linux; sandboxed `nix develop -c eon-test`; the
    installed package `/nix/store/rzx4c0kf162zv2k32rjh09iz7dpikf3d-eon-0.1.13`
    in an isolated private headless Sway.
  - **Evidence:**
    - Runtime: `busy_needs_the_default_shell_a_child_foreground_and_a_fresh_reply`,
      `quit_asks_only_while_busy_in_window_language` and
      `cli_json_carries_busy_terminals`. The current
      `cli_json_pins_session_list_failure_and_busy_bytes` covers raw
      endpoints and null or populated `busy`.
    - EONW v29: `busy_terminals_round_trip_and_reject_forged_bounds` and
      `busy_terminals_keep_their_wire_bytes`.
    - Integration in `eon/crates/eon/tests/workspace_control.rs`:
      `quit_without_a_busy_terminal_stops_without_asking`,
      `quit_asks_in_window_language_and_names_busy_terminals`,
      `quit_counts_a_silent_terminal_busy_after_3_s` (whose
      `eon stop GENERATION --json` on a busy window also covers the Stop path
      the close notice shares), `stop_keeps_its_always_ask_question` and
      `quit_all_asks_only_busy_windows`.
    - Installed observation: an idle default shell is not busy; a Nushell
      external command (`^sleep`) makes it busy within about 1 s, and a
      builtin (`sleep 8sec`) does not; an explicit-command pane and the Agent
      popup are busy, and the Files popup is not; a terminal whose Orbit was
      stopped turns busy once its last reply is 3 s old; `eon quit` from a
      terminal asks `Quit this window? It stops 3 terminals; 1 still running:
      p2. [y/N]`, naming neither itself nor Files, and quits without asking
      once nothing is busy, inside and outside Eon.
  - **Gap:** the close notice's Quit is covered by construction only
    (`eon-7cf0y.14`); macOS is unproved.
- **Older-EONW Stop proof:** `eon-7cf0y.9`; that bead's commit is its revision.
  - **Environment:** automated tier; isolated installed tier (private headless
    Sway, x86_64 Linux) with Eon 0.1.10 (EONW 27) and 0.1.12 (EONW 28) windows.
  - **Evidence:** `older_eonw_generations_stop_through_their_recorded_eon` and
    `quit_listing_names_only_working_stop_commands`; the installed steps are
    recorded on the bead.
  - Superseded by the Reserved Stop (`eon-7cf0y.17`); the delegated Stop it
    proved is gone.
- **Amendment proof (`eon-7cf0y.17`, Reserved Stop):** the `eon-7cf0y.17`
  commit.
  - **Environment:** sandboxed `nix develop -c eon-test`, x86_64 Linux;
    isolated installed observation of
    `/nix/store/ai0lir2k8i4fjq6n92zln4jzf6zd5zb5-eon-0.1.21`, recorded on the
    bead.
  - **Evidence:** `reserved_stop_keeps_its_bytes`,
    `reserved_stop_rejects_forged_bounds`,
    `handle_client_answers_the_reserved_stop_in_its_framing`,
    `other_eonw_windows_stop_with_the_reserved_stop`,
    `generations_that_predate_the_reserved_stop_say_how_to_quit_them`,
    `quit_listing_names_the_stop_of_every_window`, Venus's
    `workspace_worker_sends_the_reserved_stop`, and every supervisor Stop
    test, which now sends it.
- **Open proof:** Pending re-proof in this repository: native Present of a live
  surface and launch with `/sys/fs/cgroup` hidden.
  Re-proof of EON-C11 on the beta candidate is pending under eon-igae.7.5,
  after the remote launch/attach amendment in eon-remote-workspaces-52i4.2.
  Typed IDs (`eon-tlam2`):
  `typed_id_cutover_refuses_live_legacy_and_delegates_dead_attach` covers
  current and foreign dead lifetimes, both live version directions and
  cross-version Reserved Stop. `old_management_host_is_refused_before_handoff`
  is the v11 consumer check.

## EON-C12 — Standalone exact-command terminal

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): `session-unavailable`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
- **Consumer:** A local user or approved composition needing one native terminal
  surface without Eon session actions.
- **Trigger:** eonbase launches one exact command after `--`.
- **Result:**
  - `eonbase -- COMMAND...` launches one exact nonempty argv in one Orbit terminal
    and one Venus surface without session topology. Optional
    `--no-decorations` is fixed for the supervisor lifetime.
  - `eonbase generations`, `attach`, and `stop` expose EON-C11 within eonbase's
    separate namespace.
  - Repeated launch presents an attached surface; after detachment it opens one
    replacement against the same live terminal with the original decoration
    choice. Later invocations do not mutate that choice.
  - Session actions return `session-unavailable` and create no hidden
    topology.
- **Important failures:** Missing command, invalid identity, incompatible
  component, startup failure, supervisor loss, or explicit Stop follows the same
  bounded ownership and cleanup rules without creating session state.
- **Owner:** Eon defines and packages the standalone product; Eon Runtime
  implements exact-command launch/generation mechanisms. Orbit owns the terminal and
  Venus owns the surface.
- **Consumes:** EON-C1 through EON-C4, EON-C11, Orbit, and Venus.
- **Boundary:** eonbase consumes no EON-C9 managed environment and adds no tabs,
  panes, key remapping, preset, wrapper, persisted mode marker, session,
  managed-tool/default-shell command, remote access, focus guarantee, or Zellij
  policy. Bare `eon` and `eon run` retain session meanings.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `eonbase_reopens_without_workspace_or_a_second_session`,
    `eonbase_replaces_exact_residue_after_its_supervisor_and_session_die` and
    `rejected_native_startup_creates_no_session_in_either_product`; the
    `eonbase-closure` Nix check. Installed checklist item 11: launch, detach,
    `eonbase attach` and exact Stop; `--no-decorations` started.
- **Rename proof:** `eon-rename-eonterm-eonbase-jpbm`; that bead's commit is its
  revision.
  - **Environment:** Automated tier; isolated installed
    `/nix/store/s6bi189cknck9g8ccd5k6lmqwhk84pxl-eonbase-0.1.1` and
    `/nix/store/r0a4w97idjykcm3s1a77pi61m1cznph6-eon-0.1.1` on a private
    headless Sway 1.12 on x86_64 Linux.
  - **Evidence:** the renamed tests and `eonbase-closure` check;
    `eonbase_reopens_without_workspace_or_a_second_session` also rejects the
    retired `eonterm` name. Installed: launch, detach, `eonbase attach`, exact
    Stop, `--no-decorations` launch and Stop, and `eon window new` through the
    Nix wrapper.
- **Open proof:** Pending re-proof in this repository: native supervisor-loss
  recovery of the same eonbase terminal, and `--no-decorations` rendering
  under a decorating compositor.
  Re-proof of EON-C12 on the beta candidate is pending under eon-igae.7.5
  through the installed eonbase artifact.

## EON-C13 — Terminal-background opacity policy

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Configuration behavior](CONFIGURATION.md#configuration-behavior); proof in
  `eon-monorepo-2oko.6`, `eon-vn0nk`.
- **Reason:** Background opacity is presentation that only a person looking at
  the window relies on. Its `[terminal] background_opacity` key and default stay
  documented in Configuration, which EON-C28 covers.

## EON-C14 — Default compositor blur policy

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Configuration behavior](CONFIGURATION.md#configuration-behavior); proof in
  `eon-monorepo-2oko.6`, `eon-vn0nk`.
- **Reason:** Background blur is presentation that only a person looking at the
  window relies on. Its `[terminal] background_blur` key and default stay
  documented in Configuration, which EON-C28 covers.

## EON-C15 — Same-boot Orbit recovery

- **Full Eon checkpoint.** The [local session recovery contract](LOCAL-SESSION-RECOVERY.md)
  specifies EONR v1, Start intent and confirmation, reconciliation and Stop
  cleanup. The CLI reserves a generation reporting the known checkpoint-aware
  EONW version under a separate short-lived guard and releases the guard before
  sending one Reserved Stop. Older or unknown versions receive the same Stop
  without a reservation or a durable-clear claim. The reply bytes stay unchanged. Only a committed identity's active build establishes build
  occupancy. A reserved Stop retains that identity until the reservation
  is released. The CLI reports a durable clear in JSON only when it verifies
  completion using its own locked reservation before releasing metadata.
  An independent cleaner may reclaim an abandoned reservation after its
  owner exits.

- Amended on 2026-11-12 (approved by eon-overseer under Lucca's standing rule (01:10 and 01:15 UTC)) by `eon-agent-parity-a9g0.1.4`: disjoint
  supervisor ranges for session, tab, pane and popup identities, with range 0
  claimed by atomic creation of the existing lifecycle lock.

- Amended on 2026-11-11 (approved by Lucca, relayed by eon-overseer) by `eon-g3vdz` / `eon-l4e7s`: fresh failed-start rollback, retained Child
  ownership through bootstrap/empty topology/Stop, and fallback-aware client
  waits. Proof is scoped to the automated x86_64 Linux checks of tree
  `6b982caf4baa4006a64007b8a9fae6c4052955b8`, landed in `283bf76a`, and to
  isolated observations of
  `/nix/store/g275nr936szmx8fwwr4v4q9xxxscf6v0-eon-0.1.22`, built from tree
  `171452008c1ca9ba7ed0b0c3200c5643e4d30f33` before the review fixes. This does
  not upgrade the contract's overall proof status.

- **Status:** Partially proved; the pre-Bend Linux baseline is candidate
  evidence, and installed Linux supervisor-loss adoption remains pending.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): terminal IDs `terminal-N`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-12-09 (decided under Lucca's delegation) by `eon-7hvmq`:
  more than 256 valid live runs, not counting pending pairs, refuse recovery
  before any lease, as a partial-acquisition failure, publishing no session.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: Recovery checks typed terminal and run IDs.
  Estimated shared Rust LOC: Child A, +105 production / +132 test.
  V11 recovery proof remains open.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: same-boot recovery restores the window's checkpoint around the surviving terminals, and surviving pending Files runs now count toward the limit of 256 valid live runs.
- **Consumer:** One local Eon or eonbase user on the same boot and login.
- **Trigger:** An Eon-launched Orbit crosses Ready, its supervisor disappears,
  its acquired owner dies, a replacement targets the same exact generation,
  or the user requests Stop.
- **Result:**
  - Eon assigns canonical `terminal-N`, one fresh opaque `run-…` ID, and
    the runtime generation ID as component generation, then validates
    complete live identity
    and acquires the sole management lease within one shared fifteen-second
    new-terminal start operation. Recovery remains one shared five-second
    operation. These are fixed lifecycle budgets; clients consume their
    canonical ceilings rather than independently choosing startup allowances.
  - Replacement eonbase recovers exactly one live run. Full Eon acquires the
    complete set of at most 256 valid runs, including surviving pending Files
    runs, before restoring checkpoint slots
    that match both terminal and run identity. Additional runs share a new
    Recovered session. Surviving terminals, including pending pairs, require
    a committed lifetime identity before management acquisition, Stop, or
    identity publication. With a valid identity and a damaged or missing
    checkpoint, the synthetic tab displays acquired terminals in numeric
    order and uses the new launch directory.
  - New terminal creation continues above both the saved high-water mark and
    the largest acquired `terminal-N`, with checked arithmetic. Session, tab, pane and popup identities are allocated
    separately and never reassigned to different objects within the same window
    and generation on the same boot, including across supervisor replacement.
    Exact recovery restores saved grouping, launch directories and valid
    selection. It never replays commands, input or request history.
  - Each full-Eon supervisor obtains one range for each local identity prefix
    `s`, `t`, `p` and `u`. Range 0 belongs to the launch that creates the window
    generation's lifecycle lock; every other launch uses its boot-clock range.
    Range 0 contains IDs 1 through 1048576 for each prefix: `s1`, `t1`, `p1`
    and `u1` as today. This includes replacement when no live terminal survives;
    long IDs after a failed or contended first attempt are an accepted rare cost.
  - While holding the existing exclusive lifecycle lock for the same window
    and generation, a replacement reads the system-wide monotonic time since
    boot (`CLOCK_BOOTTIME` on Linux) and takes its whole-millisecond value `m`,
    which must be at least 1, as the range index. Before any workspace-ID
    publication, it waits at least one millisecond while retaining that lock
    and confirms that the clock's whole-millisecond value is greater than `m`.
    The lock remains held for the supervisor's lifetime. A crash before this
    barrier publishes no IDs.
  - Each prefix independently allocates N from `m*1048576+1` through
    `(m+1)*1048576`, inclusive, without reusing a number. Startup admission
    preview and the actual model use the same range. A replacement's range is
    disjoint from the first supervisor's range 0, including when no terminal
    survives. A later supervisor for the same window and generation samples a
    strictly later `m` and cannot allocate any ID from the earlier range.
    Numbers are canonical positive decimals. Normal fresh startup begins at
    `s1`/`t1`/`p1`/`u1`; existing-lock launches use boot-clock ranges whose IDs
    can be long and jump.
  - The fixed 1048576 IDs per prefix partition a 64-bit numeric space by
    supervisor startup and avoid durable allocation state or per-action I/O.
    `terminal-N` numbering and persistent session registrations are outside these
    ranges. Exhausting a prefix refuses creation with `capacity` before any
    process effect; it never borrows the next supervisor's range or wraps.
    Range construction uses checked arithmetic. A valid clock reading has
    nonnegative seconds and nanoseconds in 0..999999999, and both range endpoints
    must fit the supported 64-bit numeric identity representation. A replacement
    never uses range 0; if its clock range index would be 0, identity creation
    refuses as `capacity` instead.
  - This allocation mechanism creates, reads and repairs no allocation file,
    adds no allocation-file-related startup refusal, and does not change
    recovery acquisition or its existing refusal rules. No terminal is stopped,
    restarted or replaced merely to obtain an identity range. Reserved Stop is
    unchanged.
  - Planned Update (`eon-t3fyd`) keeps the same lifetime generation and the
    existing exact identity, UID, record and endpoint checks. It restores the
    window's existing identity range and counters and completed-request
    deduplication from its checkpoint, and allocates no replacement-supervisor
    range. After actual supervisor loss, restored slots retain their saved
    identities and newly allocated objects use the replacement range.
  - Before spawn, Eon creates and retains the exact empty owned mode-0600
    management record inode. Orbit locks it, marks publication and atomically
    replaces it with Ready. Local Child rollback requires winning the lock on
    that unchanged still-empty inode; marking revokes signal authority even
    before publication completes. After publication, cleanup is management-only.
  - A failed start gets a fresh five-second rollback operation. If management
    cleanup cannot be confirmed after marking, Eon retains the exact Child
    handle and claim outside workspace topology, sends no fallback signal,
    and reaps the child when it exits even if its record has disappeared.
    After the exact child is reaped, each supervisor turn retries removing
    that launch's own residue: its claim inode, or a record that still names
    that terminal, run, generation and endpoint and whose recorded process is
    absent, or ended with the recorded start time, together with that
    record's dead endpoints. A record naming anything else is never removed.
    While a terminal number's launch record, endpoint or management endpoint
    remains, new panes and popups take the next number without them; while
    any of terminal-1's remains, the first pane takes that next number too.
    Only unreaped retained children keep the supervisor alive and hold Stop;
    a reaped start whose cleanup has not succeeded does neither, and its
    residue follows the dead-residue rule below, except that an unreadable or
    still-locked launch claim left on disk still fails Stop's bounded
    generation discovery until it is unlocked or removed.
    Unreaped retained children keep their supervisor, control endpoint and
    lifecycle lock alive, including an initial startup failure and an empty
    tracked topology. After a bootstrap failure, the supervisor exits with its initial
    failure status once its children finish and retained children are reaped.
    A failed Stop still requires explicit retry. Stop cannot succeed while a
    retained child remains unreaped; a missing record never grants fallback
    signal authority.
  - Explicit generation Stop uses canonical management for every acquired run
    and discovers untracked runs through the same bounded generation record
    and lease validation used for recovery, including late-Ready pickers.
    It succeeds only after matching tombstones and cleanup.
    A run that ended on its own during the Stop is reconciled as an exit,
    omitted from Stopped's stopped terminal IDs, and does not fail the Stop.
  - Eon removes exact owned dead residue only after the recorded process is
    absent or dead.
  - When an acquired Orbit dies without publishing a
    tombstone, Runtime retires only its exact validated Live record and dead
    endpoints and reaps its ended child. Full Eon applies normal ended-pane
    pruning; healthy terminals and their native session remain usable.
    Owner loss is a local failure, not a canonical terminal outcome or
    successful Stop.
  - When an acquired Orbit stops on its own termination signal (`ORB-C12`),
    Runtime reconciles its stop tombstone as it does a natural exit. Full Eon
    logs the terminal's status and prunes the ended pane as usual. This is not
    a Stop that Eon requested.
- **Important failures:** Unsafe, missing, replaced, malformed, oversized,
  incompatible, duplicate, zero, noncanonical, overflowing, wrong-generation,
  wrong-UID, wrong-process, Busy, partial acquisition, unreconciled Orbit exit,
  deadline, or transport failures publish no partial session, launch no
  duplicate run, and authorize no PID, signal, pathname, process-name, group, cgroup, or pidfd
  fallback. A lost response after completed Stop cannot revive the supervisor.
  Unsolicited, undecodable or unexpected management bytes on one terminal's
  lease fail only that terminal's in-flight request. Runtime discards them,
  keeps the lease, and still reaps, polls and stops that terminal. They never
  fail the supervisor or affect other terminals.
  A marked Live record rejected after spawn is stopped through canonical
  management using its published identity and is never published as a terminal.
  Failed Stop retains its supervisor and unfinished leases for explicit retry;
  completed runs leave live inventory. Session mutations and presentation
  remain unavailable until cleanup succeeds. Failed natural-exit reconciliation
  still collects other results and restores retryable leases. Discovery reaps
  ended untracked direct children before retiring their canonical records.
  During failed cleanup, it still reaps an exited presentation child without
  changing the session or launching replacement terminals.
  Stop's result read timeout is eighty-one seconds: it allows one preceding
  thirty-second presentation admission, fifteen-second first terminal start
  and five-second startup rollback, a fifteen-second fallback pane start
  and its five-second rollback, five-second failed-presentation teardown,
  then five-second Stop cleanup and a one-second margin; excessive queues
  can still fail. Reserved Stop request and reply bytes are unchanged; this
  is a client read allowance only.
  Because Orbit management v11 also frames `ORBR` live records and tombstones
  with version 11 (even though `RECORD_GENERATION` stays 1), v11 recovery
  rejects `ORBR` records from another management version closed
  (`UnsupportedVersion`) without adopting or deleting their runs, and live
  update refuses hosts from another management version before handoff
  (`HostProtocol`, requiring manual move).
- **Owner:** Eon Runtime generation/recovery enforcement, bounded enumeration,
  projection, lease collection, deadline, EONW ordering, retained launch claim,
  and exact residue; Orbit `ORB-C13` owns live identity, Ready, lease, terminal state,
  `ORB-C12` cleanup, tombstone, and endpoint cleanup.
- **Consumes:** Orbit `ORB-C12`, `ORB-C13`, management v11, and Venus `VEN-C14`.
- **Boundary:** Same boot and login only; no Orbit or
  machine restart recovery, logout/reboot survival, remote authority, service
  manager, broker, or compatibility adapter. Tombstones grant no authority and
  must be reconciled before their session slot is reused.
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`;
  upgrade and rollback: installed builds
  `/nix/store/gg71kiz3k854f4xihasr1pwligypznl3-eon-0.1.0` of
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` and
  `/nix/store/vscla3lxvsn3mm5hv51lpcqjn1w97fvp-eon-0.1.0` of
  `a3cc5e0d687c73bb482dd6f7887a49c9c9c23c0a`, `eon-upgrade-continuity-kgba`.
  Same-run recovery after a failed Venus spawn: `eon-15jvy`
  (automated tier, x86_64 Linux).
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  The upgrade/rollback pair at 795d735a8f61ef439c56d68e1cc4d3929af0dfcf and
  a3cc5e0d687c73bb482dd6f7887a49c9c9c23c0a is also pre-Bend candidate
  evidence; it does not prove continuity across the Orbit replacement.
  - **Environment:** Automated tier; installed tier. Upgrade and rollback: a
    throwaway Nix profile on private headless Sway 1.12 (wlroots, pixman) in
    bubblewrap, x86_64 Linux.
  - **Evidence:** Identity and Ready
    (`session_identity_is_positive_canonical_decimal`,
    `marked_ready_claim_never_falls_back_to_child_stop`,
    `rejected_ready_identity_stops_the_spawned_session_through_management`);
    replacement and recovery
    (`replacement_eon_adopts_exact_runs_and_projects_numeric_workspace`,
    `replacement_reconciles_exact_tombstone_endpoints_without_deleting_replacements`,
    `replacement_with_only_a_stale_initial_picker_falls_back_without_reopening_it`,
    `eonbase_replaces_exact_residue_after_its_supervisor_and_session_die`,
    `recovery_refuses_more_than_256_live_runs_before_leasing`,
    `recovery_preserves_live_runs_when_venus_cannot_spawn` from `eon-15jvy`);
    Stop and cleanup
    (`stop_accounts_for_late_ready_picker_and_retains_partial_cleanup_owner`,
    `stop_result_covers_queued_operation_and_managed_cleanup`,
    `lost_stop_response_still_finishes_the_supervisor`,
    `failed_directory_picker_stop_is_retried_during_supervisor_cleanup`,
    `failed_natural_cleanup_still_finalizes_other_runs_and_restores_leases`);
    owner loss (`lost_owner_cleanup_requires_death_and_original_owned_objects`,
    `discovery_reaps_untracked_ended_children_before_removing_records`);
    self-stop and lease anomalies, `eon-wt6l`
    (`an_orbit_stopped_by_a_signal_ends_only_its_terminal`,
    `an_undecodable_or_unsolicited_result_ends_only_its_request`); retained
    failed starts, `eon-4bban`
    (`a_terminal_number_its_launch_holds_is_skipped`,
    `a_reaped_retained_start_retires_only_its_own_residue`,
    `a_failed_retained_cleanup_is_retried_without_waiting_again`,
    `retained_starts_keep_an_empty_owner_alive_and_make_stop_retryable`,
    `the_initial_command_follows_the_first_pane_past_a_held_terminal_1`,
    `closing_the_initial_pane_ends_it_without_a_status`,
    `a_pending_first_pane_past_a_held_terminal_1_owns_the_exit_status`,
    `an_imported_picker_window_keeps_its_first_pane_pending`,
    `a_picker_completed_after_import_past_a_held_terminal_1_owns_the_exit_status`).
    Current Files-pair checks cover pending and committed recovery,
    recovery after failed rollback, and Stop for a late-ready pair.
    Installed checklist items 2 and 12. Installed upgrade between two
    generations sharing EONW v9 and identical Orbit and Venus builds, then
    rollback: the older generation's terminals kept running and stayed listed
    as previous; the newer generation launched alongside them; after rollback,
    bare `eon attach` presented the original terminals; `eon stop all` stopped
    both generations.
- **Open proof:** Pending re-proof in this repository: installed native
  selected-pane crash isolation with healthy peers, supervisor-loss adoption of
  several full-Eon terminals, and upgrade and rollback that change the Orbit or
  Venus build or the EONW version. No logout, Orbit-restart or machine-restart
  recovery is proved.
  Re-proof of EON-C15 on the beta candidate is pending under eon-igae.7.1,
  after eon-remote-workspaces-52i4.6 and eon-remote-ssh-x7dr.2; the Apple
  Silicon observation under EON-C7 retains only its recorded scope.
  Installed same-run recovery after a failed Venus spawn remains open.
  Typed IDs (`eon-tlam2`): management v11 recovery uses
  `sessions::tests::discovery_fails_closed_on_a_management_v10_record`,
  replacing the v9 case. Check no endpoint inspection, adoption or deletion.
  ORB-C13 links this proof. Live Update uses
  `old_management_host_is_refused_before_handoff` for v10 refusal.

## EON-C16 — Caller-owned application identity

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
- **Consumer:** Full Eon, standalone eonbase, or one approved eonbase composition.
- **Trigger:** The caller launches a new Venus surface with its selected validated
  desktop application ID.
- **Result:** Full Eon supplies `eon`, standalone eonbase supplies `eonbase`, and
  an approved composition passes its value unchanged to `VEN-C17` before window
  creation; identity never enters PTY argv/environment and remains independent
  from terminal-authored titles.
- **Important failures:** Empty, non-UTF-8, oversized, or non-token identities
  fail before Orbit or Venus starts; profile refresh does not mutate a live
  surface's selected identity.
- **Owner:** Eon supplies defaults; Eon Runtime validates and projects eonbase
  CLI input; the embedding composition owns its identifier/desktop metadata;
  Venus owns native mapping only.
- **Consumes:** Venus `VEN-C17`.
- **Boundary:** Immutable launch metadata only; no runtime protocol, branding
  provider, desktop discovery, child inspection, or wider platform promise.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `venus_receives_workspace_endpoint_only_in_workspace_mode`
    checks the projected `--application-id` for both products. Installed
    checklist items 1 and 11 launch Eon and eonbase; item 1's launch waited for
    the Sway tree to show the native app ID `eon`.
- **Open proof:** Pending re-proof in this repository: installed rejection of
  invalid eonbase identities, distinct launcher grouping, and an approved
  embedding's caller-owned identity.
  Re-proof of EON-C16 on the beta candidate is pending under eon-igae.7.5.

## EON-C17 — Tab launch directory

- Amended on 2026-11-12 (approved by eon-overseer) by `eon-agent-parity-a9g0.1.4`: clarification, the recovered synthetic tab uses EON-C15's identity range.

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-quick-search-parity-23y9.3`: the Zoxide
  visit of an accepted `SetTabDirectory`.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-quick-search-parity-23y9.2`:
  `SetTabDirectory` on a pending tab is a pick of EON-C18's pair.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-09 (approved by Lucca on 2026-11-09, relayed by eon-overseer) by `eon-fv1j0`: a launch's `--dir` is t1's launch directory.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-el45.1`: the worktree tab pointer (EON-C42).
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: current EONW for raw directory bytes.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: the launch directory persists as far as EON-C15's checkpoint does.
- **Consumer:** One local Eon session user creating tabs and panes.
- **Trigger:** Eon creates or recovers a session, creates a tab or pane, or an
  approved same-user client explicitly retargets one live tab.
- **Result:**
  - Every live tab has one stable `tN` identity and one authoritative absolute
    launch directory. Panes retain `pN` identities.
  - Fresh `t1` validates the supervisor's absolute launch directory (the
    caller's working directory, or the absolute form of a launch's `--dir`,
    EON-C18) before any terminal recovery or startup. Later new tabs start at the current user's
    home directory, resolved by the native home-directory API and validated before creating the tab. EON-C18's
    pending pair commits the selected first-pane directory or starts a pane
    at the tab's starting directory when dismissed.
  - `SetTabDirectory` changes exactly one addressed tab. On an established tab,
    later panes start with the accepted directory; existing terminals and
    terminal CWDs do not change. On a pending tab it is a pick (EON-C18): it
    commits the directory and starts exactly one first pane there. Each
    accepted `SetTabDirectory` then adds one Zoxide visit for the accepted
    directory through Eon's packaged Zoxide, unless `[shell] zoxide = false`.
    Zoxide's own exclusions apply: by default it records no visit for the home
    directory. The visit runs beside the supervisor; its failure is logged and
    changes nothing else. A refused `SetTabDirectory` adds no visit.
  - The current EONW protocol (EON-C10) returns the exact accepted raw path
    bytes. Venus derives a bounded `N  leaf` or `N  /` label while retaining
    `tN` for actions and exposing identity plus bounded path context to
    accessibility.
  - Same-boot recovery assigns the synthetic tab the replacement supervisor's
    launch directory as fresh policy and never infers prior policy from a pane.
  - A worktree tab (EON-C42) is a tab whose launch directory is the root of a Git
    worktree. Runtime stores nothing else about it; the Boundary's "persistence"
    is unchanged.
- **Important failures:** Empty, relative, NUL-containing, oversized, missing,
  non-directory, unknown-tab, or stale-tab updates change nothing. Once a path
  passes validation, later disappearance leaves its policy value stored; a
  later terminal startup fails without committing pane topology or leaving
  launch residue.
- **Owner:** Eon Runtime owns tab identity, launch-directory state, validation,
  mutation, new-tab home resolution and recovery fallback. Orbit owns each
  terminal's CWD; Venus owns native projection of the authoritative session state.
- **Consumes:** The current EONW protocol (EON-C10), Orbit terminal startup,
  and Venus `VEN-C8`.
- **Boundary:** No manual names, path canonicalization, retained directory
  handles, filesystem watching, shell-`cd` tracking, pane-CWD inference,
  retargeting of existing processes, persistence beyond EON-C15, picker UI, or compatibility
  service accepting EONW v1 and v2.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `launch_directory_can_disappear_after_the_initial_session_starts`,
    `tab_directory_retargets_future_sessions_without_crossing_tabs`,
    `new_tabs_start_at_home_and_reject_unavailable_home_without_mutation`,
    `tab_directory_parser_preserves_one_opaque_path_argument`,
    `replacement_eon_adopts_exact_runs_and_projects_numeric_workspace` and
    `round_trips_v2_bounds_and_rejects_invalid_inputs`; Venus
    `tab_directory_labels_use_current_position_and_bounded_path_context`.
    Installed checklist items 3 and 4.
  - **Current codec check:** `snapshots_reject_broken_ownership_on_both_sides`
    checks raw directory validity. Earlier results retain their revisions.
- **Open proof:** AT-SPI launch-path context on the current build remains
  unproved; prior focused path-context checks are not a screen-reader workflow.
  Re-proof of EON-C17 on the beta candidate is pending under eon-igae.7.1,
  including the amended directory-pair behavior.

## EON-C18 — Picker-first tab directories

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-quick-search-parity-23y9.2`: the Project chooser and
  Files become one directory pair. Re-proof is pending at v31 under this bead.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-09 (approved by Lucca on 2026-11-09, relayed by eon-overseer) by `eon-fv1j0`: launch flags `--dir` and `--no-anima`, and
  `tab create --dir` in place of `--directory`.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-el45.1`: `tab create --worktree` skips the pending
  pair (EON-C42).
  Amended on 2026-12-01 (approved by eon-desk, items 5 and 6) by `eon-28737`: first-tab fallback and pending-tab openers.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: current EONW for the Files popup and multiple pending tabs.
  Amended on 2026-12-02 (approved by eon-desk, ruling 7a) by `eon-wprfa`: Files Ctrl+S search-view exception.
  Amended on 2026-12-02 (approved by eon-desk, 02:49 BRT) by `eon-wprfa`: Files Alt+Enter refusal in virtual directories.
  Amended on 2026-12-09 (approved by Lucca on 2026-11-12, digest row D11) by `eon-a5am3`: launching with `--dir` while recovering live terminals opens a new tab at DIR.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: recovery keeps a recorded Files popup in its tab and shows the Files run of a pending pair as a pane of the Recovered session.
- **Consumer:** One person starting or using full Eon.
- **Trigger:** Eon needs the first pane for a new tab, or the person presses
  Alt+Z or Alt+Shift+Y.
- **Result:**
  - On a fresh full-Eon window, after Venus accepts the initial presentation,
    Eon may play one short Anima animation in the initial pair's terminal
    before its Files Yazi starts. The default is enabled,
    a random native style, and three seconds; `[anima].enabled = false` skips it.
    Any key other than Anima's style-browsing keys dismisses playback without
    becoming quick-search input. This step does not run for later tabs,
    attachment, reconnection, same-boot recovery, or eonbase. `--no-anima` on
    `eon`, `eon run` or `eon window new` skips this playback for the window
    that launch starts; `[anima]` is still validated.
  - A fresh session and each later new tab without an explicit directory
    (EON-C10's `tab create --dir`, or a launch's `--dir` below) start as an
    active pending tab with no durable pane. Eon starts the exact packaged Files
    Yazi in one Orbit popup terminal and shows Quick search first. Its
    starting directory is the launch directory for `t1` and the user's home
    for later tabs. If the initial `t1` Files pair cannot start, Eon starts
    its first pane at the launch directory and logs why. A pair that starts
    stays the tab's Files popup after the tab gets its first pane.
    Ambient fzf default options cannot alter its
    command, layout, or bindings. Other contracts call a pending tab's pair its
    directory picker.
  - The pair has two screens. Quick search ranks Zoxide history through fzf.
    - In quick search, Enter picks the highlighted folder. Tab moves Files to
      the highlighted result without picking; with empty history, Files stays
      where it is. Esc and Ctrl+C close the pair. Every quick-search exit stops
      and reaps a still-running history query.
    - In Files, Enter on a hovered folder enters it, and Enter on a file opens
      it. Alt+Enter picks the hovered folder, else Yazi's current folder. Tab
      returns to quick search without moving Files. Shift+Tab spots the hovered
      file. Esc and Ctrl+C first leave a visual mode, selection, filter, find
      or search, and otherwise close the pair. Z, q and Q do nothing. Ctrl+S
      leaves search view and keeps any selection or find; this exception lasts
      until Yazi's own preset binds Ctrl+S that way again. Every other key
      keeps Yazi's native behavior, including file operations.
    - Quick search and Files each show one persistent footer: "Enter Use · Tab
      Browse from here · Esc Close" and "Enter Open · Alt+Enter Use folder ·
      Tab Search · Esc Close".
  - Alt+Z shows the pair on quick search and Alt+Shift+Y shows it on Files.
    When its own screen is already shown, each dismisses the pair under
    EON-C10's popup-hide rule.
  - A pick sets the owning tab's directory, as `eon tab directory` with its
    `EON_TAB` would; Yazi does not move. It refuses when that tab no longer
    lists the pair, as after a supervisor recovery; in a virtual directory
    (such as Trash) or any non-disk URL, Alt+Enter notifies "Not a folder on
    disk" and changes nothing. A notification reports a refusal or failure, and
    a failure changes nothing.
  - Closing the pair runs `eon popup hide` with its popup ID. A pair Yazi that
    its tab no longer lists as a popup, as after a supervisor recovery, quits
    instead.
  - Opening, browsing, quick search, screen switches and closing add no Zoxide
    history. A pick adds one visit, as EON-C17 describes.
  - A pick on a pending tab atomically commits the tab directory, starts
    exactly one first `pN` terminal there, and hides the pair. A pick on an
    established tab changes its directory and leaves running panes alone.
    Closing the pair on a pending tab is dismissal: the tab keeps the pair as
    its Files popup and starts its first pane at the validated starting
    directory. On an established tab, closing keeps the pair running and
    follows EON-C10's popup-hide rule. Explicitly closing a pending tab
    stops its pair and removes that tab
    without starting a pane; when it is the final tab, the close acts as
    EON-C8's final-tab close.
  - `eon tab create --dir DIR` skips the pending pair: its tab is
    never pending and its first pane starts at DIR (EON-C10).
    `eon tab create --worktree NAME` (EON-C42) skips it the same way. A bare
    `eon tab create` and Venus's new-tab action keep the pending pair.
  - `--dir DIR` on `eon`, `eon run` or `eon window new` starts a fresh window
    whose t1 is never pending: there is no pair and so no startup Anima, and
    its first pane starts at DIR. A relative DIR is made absolute against the
    caller's working directory without canonicalization; an invalid one fails
    before any window starts. When bare `eon` would present an already running
    window instead, `--dir` exits 1, starts and presents nothing, and names
    `eon tab create --dir` and `eon window new --dir`; `--no-anima` alone
    presents the window as bare `eon` does. When a launch with --dir recovers
    live terminals, Eon keeps them unchanged and opens a new tab whose working
    directory is DIR in the recovered session; if that tab cannot be created,
    the recovered terminals stay alive and the launch reports the failure. Each
    flag appears at most once; `eon window attach` and eonbase take neither.
  - The current EONW protocol (EON-C10) exposes the pair as the tab's `files`
    popup endpoint, never as a normal `pN` pane; a pending tab holds exactly
    that one selected popup and no pane. The pair tab may remain live while
    another durable tab is active.
    A pair-owned pending tab remains pane-free, with an absent selected pane
    instead of a sentinel or placeholder process. Lifecycle inspection and Stop
    may report zero durable terminals during the initial pair; the pending pair
    is a popup and is not counted among them.
  - Venus can start a full-Eon presentation from the workspace endpoint alone
    while the initial tab is pending; the pair's endpoint in its first snapshot
    is the sole terminal attachment.
  - Venus keeps the tab bar visible and replaces the pane stack with the pair,
    using Eon's fixed popup margins. The
    previous terminal is not composited underneath. Attach and recovery never
    create an automatic pair. Checkpoint recovery keeps a verified surviving
    Files run. A Files popup that the checkpoint records in a tab returns as
    that tab's Files popup. The Files run of a pair whose tab was still pending
    becomes an ordinary pane of the Recovered session, and its pending chooser
    state is cleared. Recovery does not replay a pick or start a first pane.
    A stopped Files placeholder cannot receive Files commands.
  - Left/right focus actions continue to traverse and wrap live tabs
    while the pair stays bound to its original tab. Another active tab shows
    its selected pane; returning shows the same pair for normal acceptance or
    cancellation. Tab navigation by identity remains available. Other tabs
    allow pane creation, pane focus by direction or identity, pane/tab movement,
    explicit directory updates, and stable-target close. These actions preserve
    the pair's binding and terminal. Mutations of the pair-bound tab remain
    blocked except directory acceptance and closing its pending tab;
    that close stops the pair's terminal before removing the tab. Dismissing
    a background pending pair starts that tab's first pane while leaving
    the selected tab in focus. Explicit tab close selects the nearest
    surviving tab. A session with no running terminals ends.
    Pairs remain attached across tab switches; established tabs may open
    their own popup while another pair remains live elsewhere. The current
    EONW protocol (EON-C10) permits multiple pending tabs, each retaining its
    pair across switches;
    CreateTab always creates a distinct tab. Alt+Shift+W closes the selected
    pending tab and stops only its pair, ending the window when it is the
    final tab.
- **Important failures:** Unresolvable or invalid home, or a failed new-tab pair
  launch, creates no tab. Invalid selection never commits its path; duplicate or
  stale results cannot mutate another tab or its terminals. Dismissal, pair exit
  or presentation detachment dismisses the pending pair and attempts the first
  pane at the pending tab's starting directory. If that pane cannot start,
  report the error and remove only the unstartable tab; other tabs and terminals
  remain. Left/right with only one live tab succeeds unchanged. A duplicate
  close cannot stop the pair twice or remove another tab. Invalid Anima settings
  fail before a fresh window starts. Missing, failed, or timed-out playback
  reports a short diagnostic and continues to the pair.
- **Owner:** Eon supplies pair/default policy and packaged commands; Eon
  Runtime owns tab binding, command selection, lifecycle, validation, mutation
  and cleanup. Venus owns full-Eon shortcut precedence,
  modal geometry, focus, input, notices, rendering, and accessibility. Orbit
  owns the pair's PTY and child. Zoxide owns ranking, fzf owns quick selection,
  Yazi owns filesystem browsing, and Anima owns style selection, rendering,
  input dismissal, playback timing, and terminal restoration. Eon consumes one
  picked directory per pick without interpreting Yazi's navigation state.
- **Consumes:** EON-C17, EON-C10’s EONW popup/pending-tab values, Orbit's
  accepted terminal startup/attachment/exit/stop contracts and the selected exact
  Venus consumer.
- **Boundary:** A pending tab's Files pair can use Yazi's ordinary file
  openers. `eon edit` refuses until that tab has a pane. No custom
  filesystem walker, copied Nova plugin,
  normal-pane identity, client-supplied command, simultaneous terminal
  composition, native Venus picker, placeholder shell, pane replacement,
  current-process `cd`, persisted pending tab, eonbase action, or additional
  platform.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** Picker lifecycle
    (`directory_picker_browse_preserves_raw_directory_and_cancellation`,
    `directory_picker_retargets_cancels_and_stops_with_venus`,
    `failed_directory_picker_stop_is_retried_during_supervisor_cleanup`,
    `replacement_with_only_a_stale_initial_picker_falls_back_without_reopening_it`);
    home and pending tabs (`new_tabs_start_at_home_and_reject_unavailable_home_without_mutation`,
    `pending_tabs_keep_independent_pickers_and_close_only_the_selected_tab`,
    `background_pending_picker_exit_keeps_the_selected_tab`,
    `two_pending_tabs_roundtrip_without_relaxing_v6_or_identity_checks`);
    popups (`popup_switching_stops_transients_without_leaving_empty_tabs`,
    `chooser_result_requires_its_exact_live_invocation`); Anima
    (`anima_waits_for_native_readiness_then_hands_off_picker_and_popup_stops_on_dismissal`,
    `failed_or_stuck_startup_anima_reports_and_continues_to_picker`,
    `startup_animation_settings_are_validated_and_can_be_disabled`); launch
    `--dir` recovery
    (`recovery_with_dir_keeps_live_terminals_and_opens_a_new_tab`); Venus
    `independent_pending_picker_tabs_attach_only_the_active_endpoint` and
    `shared_popup_projection_keeps_hidden_work_and_one_input_surface`.
    Installed checklist items 1, 3 and 4.
  - **Current source checks:** Anima handoff, Quick search, pick and recovery
    (including `--dir` recovery) in Eon. Venus checks pending accessibility and active-endpoint selection.
    `snapshots_reject_broken_ownership_on_both_sides` covers pending Files
    pairs in the current EONW codec. Earlier results retain their revisions.
- **Open proof:** Pending re-proof in this repository: installed
  multi-pending tabs; Yazi's native find, sort, help and Esc handling; raw non-UTF-8 directory selection in the packaged
  picker; installed Accelerando playback. Fractional scale,
  broader compositors, actual blur, current AT-SPI/screen-reader use and broad
  user environments remain unqualified. No capture stability or latency bound
  is claimed.
  Re-proof of EON-C18 on the beta candidate is pending under eon-igae.7.5,
  including the amended directory-pair behavior.

## EON-C19 — Terminal typography and initial geometry configuration

- **Status:** Candidate; the pre-Bend baseline is candidate evidence, and
  installed configured typography and geometry remain pending.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-12-11 (EON-C19 and VEN-C19 interface-font amendments approved under the owner's delegation, 2026-12-11, including the 2026-12-11 desk call on interface-font failure and equal-name default selection) by `eon-l41xa`:
  configurable `[terminal] ui_font_family` with packaged Open Sans default.
- **Consumer:** Eon and eonbase users opening a native surface.
- **Trigger:** Create or reopen Venus using one `$EON_CONFIG_HOME/config.toml`
  snapshot.
- **Result:**
  - Optional `[terminal]` fields are `font_family`, ordered `font_fallbacks`
    (at most eight), `ui_font_family` (default `"Open Sans"`), `font_size`
    (finite 6–96 logical px), `line_height` (finite 1–3 multiplier) and integer
    `columns`/`rows` (1–65,535; a supplied pair at most 100,000 cells). Names
    are nonempty trimmed UTF-8, at most 128 bytes without controls. The primary
    terminal family must be installed and monospace; requested terminal fallback
    families must be installed. Omitting `ui_font_family` uses Eon's packaged
    default `"Open Sans"` (never an accidental host font); setting
    `ui_font_family` to an installed family uses that face for interface chrome,
    headings and dialogs, and setting it to an unavailable or rejected family
    falls back to Eon's packaged default with a diagnostic rather than failing
    startup. Setting `ui_font_family` to the default name `"Open Sans"` selects
    Eon's packaged copy, the same as omitting it.
  - Omitting terminal typography or geometry fields (`font_family`, `font_size`,
    `line_height`, `columns`, `rows`) emits no override, preserving Venus
    terminal font selection, nominal 16 px / 1.125 line height and 960×600
    logical window. Each omitted dimension retains its initial window dimension.
    Explicit grids include workspace chrome; later compositor/user resizing
    remains authoritative. `[terminal]` typography settings, including
    `ui_font_family`, apply when a window opens, reopens after detach, or
    accepts `eon window reload`; reopen reads current settings without replacing
    Orbit or its PTY, and live Venus keeps its startup snapshot.
  - `[terminal] padding_color` accepts `extend` (default), `extend-always`, or
    `background`; Eon Runtime resolves it and supplies Venus's `--padding-color`
    launch input for terminal padding as
    [Configuration behavior](CONFIGURATION.md#configuration-behavior)
    describes.
  - `[panels] heading` accepts `connected` (default) or `notch`. Runtime resolves
    it into Venus's workspace-only `--panel-heading` launch input. It applies
    when a window opens, reopens or reloads; Venus retains its launch value.
    VEN-C18 owns the shared panel drawing; terminal grid allocation is unchanged.
  - The authoritative startup workspace Snapshot transfer and native readiness
    share one absolute thirty-second deadline, including large snapshots, so a
    busy machine does not close a slow but healthy window. A missed deadline
    reports that Venus was not ready within it. Ordinary Present messages retain
    their 250 ms write timeout.
- **Important failures:** Eon Runtime rejects malformed configuration with field
  diagnostics before children. Venus admits fonts and actual initial native
  geometry before any new terminal or user command. Rejected, lost or timed-out
  admission closes only the attempted presentation and preserves durable terminals.
- **Owner:** Eon supplies terminal defaults; Eon Runtime owns strict parsing,
  argv projection and authoritative startup Snapshot transfer; Venus owns font
  resolution, native readiness and geometry.
- **Consumes:** Exact accepted Venus VEN-C19 startup admission.
- **Packaged fonts:** The Venus font configuration includes DejaVu, Open Sans,
  Symbols Nerd Font Mono, Anima's font-only Accelerando Terminal artifact and,
  on Linux, Noto Color Emoji. Eon and eonbase share that configuration on Linux
  and in the `aarch64-darwin` preview package (with Linux remaining the proved
  product surface under EON-C7); eonbase does not consume the Anima executable.
  The exact Anima component pin owns the font revision. Its U+100000–U+101FFF
  mapping preserves Venus's Nerd Font ranges and the primary text family.
- **Boundary:** Native Linux Wayland; no system-wide font installation, live
  reload, Eon renderer, second schema or primary-font default change.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  Recovery after a failed Venus spawn: `eon-15jvy` (automated tier,
  x86_64 Linux).
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `terminal_presentation_is_strict_and_bounded`,
    `configured_typography_reaches_both_product_launches`,
    `startup_snapshot_transfer_uses_the_admission_deadline`,
    `rejected_native_startup_creates_no_session_in_either_product` and
    `invalid_presentation_configuration_precedes_supervisor_generation_and_children`.
    A failed Venus spawn preserves the recovered runs. With a working test
    Venus, the next supervisor becomes ready with those same runs
    (`recovery_preserves_live_runs_when_venus_cannot_spawn`, `eon-15jvy`).
    Venus `configured_fonts_resolve_fallbacks_and_scale_one_grid`,
    `typography_options_are_bounded_and_composable`,
    `default_font_matches_nova_at_supported_scales`,
    `nerd_font_symbols_use_the_packaged_face_and_bounded_blank_space` and
    `accelerando_specialty_routing_preserves_explicit_fonts_and_styles`.
    Installed checklist item 7: default terminal text, box drawing, Braille and
    CJK.
- **Open proof:** Pending re-proof in this repository: configured fonts, grid
  and reopen on an installed surface; missing-font failure; initial scales
  1.25, 1.5 and 2; IME preedit and commit; AT-SPI text and bounds; generic UI
  font fallback with ambient fonts hidden. Screen-reader use on the current
  build, full fractional/HiDPI coverage, stable-seat IME, broader compositors
  and installed non-systemd support remain unproved.
  Re-proof of EON-C19 on the beta candidate is pending under eon-igae.7.1.
  Native installed proof of recovery after a failed Venus spawn remains open.

## EON-C20 — Discoverable native shortcuts

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing rule) by `eon-hbpkq`: a popup on one workspace position key takes only that
  key.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-23 (approved by Lucca, relayed by eon-lead) by `eon-ici95.1`: individual fixed-shortcut releases in `config.toml`.
  Amended on 2026-12-11 (approved under the owner's delegation, 2026-12-11) by `eon-w958v`: a `keys.release` string not offered for release is skipped with
  a warning (EON-C28).
- **Consumer:** One installed full-Eon user under EON-C7.
- **Trigger:** The Shortcuts control or the admitted Alt+Slash shortcut
  opens the viewer (VEN-C20). Runtime resolves the input-lock shortcut
  when it accepts the window's key configuration.
- **Result:** The exact accepted Venus client toggles one native, read-only
  shortcut viewer containing its fixed Eon-surface bindings and the current
  enabled popup catalog supplied through EONW. Opening, refreshing,
  scrolling, resizing, and closing the viewer change no session or Orbit
  terminal state. Title, subtitle and first group heading occupy separate
  readable vertical space at normal and compact window sizes. A configured
  popup shortcut on the key of any other fixed binding, except Alt+H, Alt+J,
  Alt+K and Alt+L, takes that key; the fixed binding is unbound while that
  configuration is active, and the viewer lists it as overridden by the popup.
  In `[keys]`, `release` is an array of strings choosing from the four offered
  physical chords `"Alt+M"`, `"Alt+W"`, `"Alt+Q"` and `"Alt+G"` (matched on the
  parsed chord, using `Alt` on both platforms). The written array may hold
  other strings, which are skipped with a warning (EON-C28), and only distinct
  offered chords are applied. The default is `[]`.
  Runtime resolves the setting with the popup catalog at supervisor start.
  Reopen and presentation reload keep that supervisor's accepted set.
  When a listed chord is pressed with terminal focus, Venus routes it as
  ordinary input to that terminal, including its matching release under
  the normal terminal input rules (VEN-C2). The viewer shows the same chord
  and marks its action "(released to terminal)". Fixed hints omit that
  action. `eon keys` projects the accepted set as specified in EON-C10.
  In `[keys]`, `input_lock` is one modified physical chord in the popup
  keybinding grammar. It defaults to `"Alt+Shift+I"` and uses `Alt` in
  configuration on both platforms. Runtime resolves it with the release set
  and popup catalog at supervisor start and retains the accepted chord across
  presentation reload and reopen. Shortcuts lists the toggle with the native
  modifier names, including Option on macOS. `eon keys` projects the accepted
  chord as specified in EON-C10.
  On Alt+Shift+0 through Alt+Shift+9 a popup takes only its own key: the other
  session position keys stay bound, and the viewer names the taken key as
  overridden by the popup.
  A built-in popup whose default key a configured popup holds is listed with
  that key as overridden by the configured popup; a popup configured without a
  key has no row. The fixed bindings include
  Alt+Shift+D, listed as "Detach: hide the window, keep terminals running",
  Alt+Shift+Q, listed as "Quit: close the window, stop its terminals" (EON-C8)
  and omitted in eonbase,
  Alt+Shift+H, listed as "Show or hide the agent sidebar" (EON-C31,
  VEN-C30) and omitted while `sidebar` is `Off`, and Alt+G and Alt+Shift+G,
  listed as "Jump to the next agent needing attention" and "Jump to the
  previous agent needing attention" (EON-C31, VEN-C30) under every `sidebar`,
  and Ctrl+Tab and Ctrl+Shift+Tab, listed as "Focus next tab" and "Focus
  previous tab" (VEN-C8).
- **Important failures:** Eon rejects an invalid `keys.release` value (such as
  a non-array, non-string entry, or duplicate entry) before session mutation.
  Duplicates are detected on the parsed chord when an entry parses, and by
  string otherwise; the diagnostic identifies the setting and repeated chord.
  Any non-duplicate string that is not one of the four offered chords
  (including one this build cannot parse) is skipped with a warning naming the
  setting, the value and the file (EON-C28). If an enabled popup's effective
  shortcut is also released by an applied chord, the diagnostic identifies that
  chord and popup.
  Eon rejects an invalid `keys.input_lock` value or a normalized toggle chord
  matching a fixed keyboard binding on either supported native
  host, the bundled AppKit Hide or Hide Others chord (Super+H or
  Alt+Super+H), or an enabled popup's effective shortcut. Fixed bindings
  still count when conditional, released or overridden. Validation precedes session
  mutation and identifies the setting and offending key or popup.
  Eon rejects configured popup shortcuts on Alt+Slash
  or positional Alt+0 through Alt+9, a reserved set no 1.x release enlarges,
  before session mutation. A configured popup shortcut on Alt+H, Alt+J,
  Alt+K or Alt+L instead loads without a key, with a logged configuration
  warning naming the popup and the key; no 1.x release enlarges this set
  either.
  Invalid or stale component identity fails before profile activation. Profile
  refresh preserves running supervisors and terminals; they retain their older
  client until a normal restart.
- **Owner:** Eon owns component/default selection, profile delivery and
  installed acceptance; Eon Runtime resolves popup keys and enforces
  configured popup collisions, fixed-key releases and input-lock toggle
  collisions.
  Venus owns viewer state, input, rendering, focus, accessibility, and a
  configured popup's precedence over its other fixed bindings.
- **Consumes:** Venus VEN-C20, VEN-C8 and VEN-C5, EON-C10 and Orbit terminals.
- **Boundary:** No Eon-rendered viewer, second shortcut catalog,
  Orbit update, child-application bindings, rebinding UI, command palette,
  tutorial, telemetry, momentary mode, dependency, or platform expansion.
  Venus derives overrides from the popup catalog it already receives over
  EONW. The same snapshot supplies `sidebar`, each popup entry's override,
  the accepted release set and input-lock toggle, and live input-lock state.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `popup_configuration_owns_defaults_overrides_and_collisions`;
    Venus `shortcut_viewer_clamps_scroll_and_keeps_fixed_dismissal_space`,
    `shortcut_viewer_uses_live_rows_and_captures_its_local_sequence`,
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog` and
    `recognized_shortcuts_are_one_shot`. Installed checklist item 5.
  - **Override evidence (`eon-igae.10`):** Runtime
    `popup_configuration_owns_defaults_overrides_and_collisions` and Venus
    `configured_popups_take_fixed_bindings_except_reserved_keys`; isolated
    dogfood of `/nix/store/pjkdvlw5f4mlbrvrfz313515cg86j2c7-eon-0.1.1` on x86_64
    Linux, on a private headless Sway (1280x720), with a
    Files popup configured on Alt+Shift+N: the key opened and hid the popup
    without a second window, and Alt+/ listed `Open new Eon window (overridden
    by Files)`.
  - **Focus keys (`eon-0gllz`):** Runtime
    `popup_configuration_owns_defaults_overrides_and_collisions` loads custom
    and built-in popups on Alt+H/J/K/L without a key, one warning each, and
    `configuration_corpus_loads_from_the_migration_floor` loads
    `v0.1.9-focus-key`; proof record in the bead.
  - **Detach row (`eon-prove-close-and-detach-batch-bf8t`):** isolated
    installed dogfood (edge `22915af5dca41f87e706ad548c0506f79c17648f`,
    installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`, private headless
    Sway, 1280x720): Alt+/ listed `Alt+Shift+D` `Detach: close the window,
    keep terminals running` under Host.
  - **Sidebar row (`eon-agent-sidebar-yx8.13`):** the installed dogfood
    recorded under Venus VEN-C30 (edge `d6ce117`, code tree `a0d664d`, whose
    `nix build` gave `/nix/store/p6mzlpdlk24k6v12plxcc99hyq9m1ghi-eon-0.1.1`,
    x86_64 Linux, private headless Sway, 1280x720): Alt+/ listed
    `Alt+Shift+H` `Show or hide the agent sidebar` under Host.
  - **Attention-key rows (`eon-agent-sidebar-yx8.8`):** the installed dogfood
    recorded under Venus VEN-C30 (edge `0e3912b`, code tree `bce96f9`, whose
    `nix build` gave `/nix/store/r18mya95p393gbd2jsmhmjw785cazk4g-eon-0.1.1`,
    x86_64 Linux, private headless Sway, 1280x720): Alt+/ listed `Alt+G`
    `Jump to the next agent needing attention` and `Alt+Shift+G` `Jump to the
    previous agent needing attention` under Navigate, also with
    `[sidebar] enabled = false`.
  - **Tab-cycling rows (`eon-ctrl-tab-next-tab-q6vj`):** the installed
    dogfood recorded under Venus VEN-C8 (edge `62c8cb5`, code tree `1c304b4`, whose `nix build` gave
    `/nix/store/wgrz0ladwg0r4c3addmjiqkijwah8900-eon-0.1.8`, x86_64 Linux,
    private headless Sway, 1280x720):
    Alt+/ listed `Ctrl+Tab` `Focus next tab` and `Ctrl+Shift+Tab` `Focus
    previous tab` under Navigate.
  - **Quit row (`eon-7cf0y.3`):** `quit_key_lists_hints_and_yields_to_a_popup`
    and the installed check recorded under EON-C8 (code tree
    `bceda181484faa57079edec69284981de748d7e0`, whose `nix build` gave
    `/nix/store/n907id3sg8sramk8sd2bb1qgaqqsvi44-eon-0.1.13`, x86_64 Linux,
    private headless Sway, 1280x720): Alt+/ listed
    `Alt+Shift+Q` `Quit: close the window, stop its terminals` under Host
    after Detach; the hints bar showed `Q quit` at 1280 px and dropped it at
    640 px; with `[popups.monitor] keybinding = "Alt+Shift+Q"` the key opened
    Monitor and the row read "(overridden by Monitor)".
  - **Unsupported release chords (`eon-w958v`):** Runtime
    `input_lock_resolves_modified_chords_and_refuses_effective_collisions`,
    `rereads_through_one_log_warn_once_per_unknown_key`,
    `configuration_corpus_loads_from_the_migration_floor` (`v0.2.0-warnings`),
    and CLI `config_check_validates_offline_without_changing_state` /
    `config_check_reports_validation_and_read_failures_as_data`.
- **Open proof:** Pending re-proof in this repository: header spacing at
  compact sizes, rebound and disabled popup rows, and AT-SPI projection on an
  installed surface. No eonbase, fractional-scale, screen-reader workflow,
  wider compositor, non-systemd, macOS or direct-distribution proof is added.
  Re-proof of EON-C20 on the beta candidate is pending under eon-igae.7.5;
  later keymap amendments retain their own approval and proof.

## EON-C21 — Native workspace header

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
- **Consumer:** One installed full-Eon user on native x86_64 Linux Wayland.
- **Trigger:** The user points at, focuses, scrolls, or activates the top
  session row, its tabs, New tab, Shortcuts, active-tab Close, or blank drag
  region.
- **Result:** Full Eon presents one native Eon Bar at the existing tab-strip
  height. Eon-authored tab identity and action policy feed Venus's tab-first
  responsive layout, New tab beside the rightmost tab or pinned at the
  tab-region edge during overflow, Shortcuts, which always shows,
  and active-tab Close, which is available on the final tab and goes through
  the final-close prompt (EON-C8),
  shortcut tooltips, visible keyboard focus, AccessKit buttons, and bounded
  compositor-owned window dragging. The existing CreateTab and exact active
  CloseTab actions and local VEN-C20 viewer remain their sole behavior owners.
  The accessibility tree places New tab before the optional quota chip.
  While the agent sidebar is not visible, Venus badges each tab's EON-C31
  attention rollup under VEN-C21.
- **Important failures:** Stale component identity fails before activation.
  Rejected Eon actions never mutate another tab. Narrow surfaces retain the
  active tab and required controls without overlap. A failed native drag causes
  no session action, terminal input, crash, or state mutation. Controls, tab
  gaps, pane chrome, terminal content, popups, tooltips, and the viewer never
  become drag targets or leak a terminal pointer sequence.
- **Owner:** Eon owns the exact graph, product policy, profile delivery and
  installed acceptance; Eon Runtime owns session identity/actions. Venus
  owns header geometry, rendering, input, native drag, tooltips, and accessibility.
- **Consumes:** Venus VEN-C21, the current EONW protocol (EON-C10), and
  Orbit terminals.
- **Boundary:** EON-C27 separately owns the optional quota projection. The core
  header adds no Eon-rendered chrome, second row, widget framework, agent status,
  polling, configuration, protocol change, inactive-tab close, native window
  controls, macOS claim or distribution expansion. The one exception is the
  EON-C31 tab attention marker. Venus reads it from the EONW snapshot,
  refreshing on subscription events and polling as a fallback (EON-C39).
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** Venus
    `eon_bar_keeps_tabs_controls_and_drag_hits_disjoint_under_pressure`,
    `eon_bar_controls_reuse_existing_actions_and_local_viewer`,
    `eon_bar_buttons_share_scene_bounds_and_separate_focus_from_activation`,
    `tab_text_fits_shaped_width_without_splitting_combining_clusters` and
    `workspace_accessibility_order_matches_tabs_then_one_expanded_pane`.
    Installed checklist items 3 and 6.
  - **Final-tab close (`eon-prove-close-and-detach-batch-bf8t`):** isolated
    installed dogfood (edge `22915af5dca41f87e706ad548c0506f79c17648f`,
    installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`, private headless
    Sway, 1280x720): the bar's `×` on the only tab showed the final-close
    prompt; Escape kept the tab and Enter ended the window.
  - **Tab attention marker (`eon-agent-sidebar-yx8.2`):** isolated installed
    dogfood (edge `08e52ca`, the candidate's `nix build` of
    `/nix/store/i0j3p4bds3na8hha9j2f5f1gc828ga2v-eon-0.1.1`, private headless
    Sway at 1280x720 and 320x480): with the sidebar closed by Alt+Shift+H,
    tabs showed ◆, ✕, ✓ and a spinner for needs input, error, finished and
    working, the active tab included. A real Codex 0.163 turn in a background
    tab showed the spinner and then ✓. With the sidebar open the badges were
    hidden, and they returned when it hid for width.
- **Open proof:** Pending re-proof in this repository: real compositor window
  dragging, eight-tab overflow, narrow widths and AT-SPI order on an installed
  surface. AT-SPI tree order is not a screen-reader workflow; macOS and wider
  platform coverage remain open.
  Re-proof of EON-C21 on the beta candidate is pending under eon-igae.7.4,
  after the host-label amendment in eon-remote-workspaces-52i4.3.

## EON-C22 — Trustworthy Codex quota in the Eon Bar

- **Status:** Retired 2026-10-14 by Lucca. EON-C27 owns Codex quota collection
  through CodexBar and the chip policy; Venus's Codex chip is described in
  [Eon Bar](../venus/docs/PRESENTATION.md#eon-bar).
- **Reason:** The direct `codex app-server` collector this contract described no
  longer exists, so it cannot be proved in this repository.

## EON-C23 — Independent Eon windows

- Amended on 2026-11-15 (approved by eon-overseer under Lucca's delegation (15:54, 16:27 and 17:57)) by `eon-t3fyd.3`: current/default preference measures
  active build, lifetime IDs survive build changes, retained exact attach and
  complete-ID selection remain available under C11's inventory bound. Public
  Update remains planned; no wire or identity-record format changes.

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation) by `eon-pj2ed`: `default` selects this build's running generation,
  otherwise the sole running generation in the default namespace; listing
  agrees and multiple older candidates refuse. `eon-pj2ed` #7623 records the
  two-build proof. Beta re-proof remains pending.

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S1): window IDs, prefixes and `eon window
  ls`.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S2): `eon window stop previous|all` over every window,
  window language, `default` answering to its generation's hex digits, and
  no exact ID winning over another window it begins.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3):
  `--window` takes window IDs.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S4): `eon window attach` with no
  build record names the window.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): terminal IDs `terminal-N`; EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-09 (approved by Lucca on 2026-11-09, relayed by eon-overseer) by `eon-fv1j0`: `window new` takes EON-C18's launch flags.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: current EONW for the running-window summary.
  Amended on 2026-12-05 (approved by eon-chief under LOCAL) by `eon-wfh4z`: non-live `eon window ls` rows print `-` for live terminals and emit `null` for `terminals` and `terminal_inventory`.
  Amended on 2026-12-06 (approved by Lucca under eon-57jc3; Chief ruling 2026-12-06 19:24 BRT) by `eon-57jc3.3`: `default`, `previous` and `all` send no Stop to a window whose product EON-C11 cannot establish.
  Amended on 2026-12-07 (approved by Lucca on 2026-12-07) by `eon-bilf4`: `eon window ls --json`, `eon window stop ... --json`, and `eon quit --all --json` emit EON-C10's versioned root `{"schema_version":1,"windows":[...]}`.
  Amended on 2026-12-07 (owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p` MUST #4; approved by Lucca on 2026-12-07) by `eon-z0w0p`, also covering EON-C10, EON-C11 and EON-C39. Users and
  agents can correlate window and generation across CLI replies and decode
  versioned event frames with separate entity IDs and objects. Shared net
  cost: +26 prod / +210 Rust test / +50 fixture / +85 doc lines.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: Typed IDs distinguish namespaces from lifetimes.
  Estimated shared Rust LOC: Child B, +362 production / +288 test.
  Typed window proof remains open.
  Amended on 2026-12-13 (approved by eon-desk under the owner's delegation) by `eon-zb8qe`:
  `eon window stop ID --generation GEN [--json]` stops only one confirmed
  lifetime, leaves newly started siblings running, and refuses without
  substituting another generation when that lifetime is not running.
- **Consumer:** A full-Eon user on native x86_64 Linux Wayland.
- **Trigger:** `eon window new [--dir DIR] [--no-anima]`, the desktop
  launcher's New Eon Window action, or Venus's Alt+Shift+N shortcut.
- **Result:** A fresh directory picker (or, with `--dir`, a first pane there,
  EON-C18) opens in a second native window with its own Eon supervisor, tabs,
  focus, and durable Orbit terminals. The original
  window and its terminals remain unchanged. `window new` reports a stable ID;
  `eon window ls` lists it. Stop acts only on the namespace or lifetime the
  selector resolves below. `eon window attach ID` presents the selected lifetime
  through its active controlling build. When this `eon` cannot present it (another
  EONW version or component graph), it applies EON-C11 Delegation, including that
  contract's refusal of live pre-v52 owners. A listed live pre-v52 owner has
  `attach.available: false` and the same restart reason. When no controlling
  build record exists, it exits 1 and names the window, the versions it reports,
  and that its active build can attach it. Any Eon build of EONW 37 or later can
  stop a window of EONW 37 or later using its own selector grammar and Reserved
  Stop.
  **Window IDs.** For valid generations, this build's CLI JSON identifies a
  default-namespace window by `w-g1-` followed by 32 lowercase lifetime hex
  digits and an independent window by `w-` followed by eight lowercase hex
  namespace digits. Compare
  `(id, generation)` in listings with `(window, generation)` in workspace
  replies, running summaries, reload replies and event snapshots. Independent
  rows can share an ID across generations. EON-C11 Routing passes older
  launchers' output through verbatim.

  `w-default` selects the sole running default-namespace lifetime whose active
  build equals this build, otherwise that namespace's only running lifetime.
  The selected row has `short_id: "w-default"` and `default: true`, even when
  another build controls it. Multiple active matches, or several lifetimes
  with no active match, make `w-default` fail with `ambiguous-window` (exit 1);
  it names the candidates and sends no action. Compatibility does not change
  the preference. EON-C11 admission, Routing and Delegation still apply.
  With no running generation in the default namespace, `w-default` selects its
  absent current generation: attaching it exits 4 and stopping it stops nothing.

  **Selectors.** Apart from `w-default` and the 32-digit direct path below,
  selection uses bounded inventory and prefix matching. An argument must be
  `w-` with 4 to 8 lowercase hex digits, `w-g1-` with 4 to 32 lowercase hex
  digits, or the exact keyword `w-default` (invalid syntax exits 2). The
  preferred window answers to both `w-default` and its typed lifetime ID.
  A prefix matching distinct IDs of the same kind fails with
  `ambiguous-window-id` (exit 3). A missing match fails with `unknown-window`
  (exit 3), except an existing independent namespace is selectable by its
  full ID with no matching running row. Independent selectors address the
  namespace: workspace control, attach and reload select a lifetime under
  their current-build, sole-lifetime and caller or routing rules, and can
  refuse ambiguity. Stop by independent ID covers the namespace's generations
  unless `--generation GEN` narrows it to one exact lifetime.
  A damaged row can carry a diagnostic raw name that fails selector syntax.
  A typed selector whose exact or only prefix match is a damaged default-
  namespace entry fails with `unknown-window` (exit 3). Damage can also make
  a prefix ambiguous or block inventory.
  A complete default-namespace lifetime ID can
  select a retained valid record for exact recovery under EON-C11/C15; no
  different lifetime substitutes for it. Dormant records are not running rows.
  A complete `w-g1-` lifetime ID selects its exact default-
  namespace generation by direct path validation before and without inventory.
  Validate the private namespace, generations parent and exact target, retaining
  malformed same-name protection. No shorter prefix, `w-default` or bulk selector
  gets this fallback. Every window-ID consumer can select the exact lifetime
  this way, including attach, reload and `--window` control, as well as Reserved
  Stop. Selection bypasses only namespace enumeration: C10 caller authorization
  and C11 identity, endpoint, Routing and Delegation checks still apply. A
  validated active launcher may execute under those normal one-hop rules;
  corrupt metadata never authorizes it. The fallback grants no direct Orbit
  management or signaling authority.
  Human questions and results name the selected window as `eon window ls` shows it,
  even when the whole ID was typed. For the complete typed lifetime form, displayed
  labels alone try normal bounded discovery: on success show the usual `w-default`
  or shortest-prefix label; on failure or overflow show the complete lifetime ID.
  Discovery never gates that exact-path selection.
  `eon window ls [--json]` lists every running window, a window with no live
  supervisor left out. It lists the default namespace first, active-build
  matches before the others, then independent windows by ID. Human output
  prints one row per window: its typed ID with the shortest hex prefix of at
  least four digits unique in its kind (`w-default` in full), its name, Eon
  version, local start time, live terminal count (or `-` when `state` is not
  `live`), and whether this `eon`
  presents and controls it directly (`yes`, or `no` with the reason). For
  each window this `eon` cannot stop, a line after the table says why.
  This build's `--json` prints `{"schema_version":1,"windows":[...]}`. Each row
  holds `id` (as above, or the raw diagnostic name for a damaged default-
  namespace entry), `short_id` (the human label), `default` (boolean, true
  only on the preferred valid default-namespace row), `name`,
  `current` (whether its active build equals this `eon`'s build),
  `generation`, `state` (`live`, `incompatible`, `unreachable` or `corrupt`),
  `compatible`, `eon_version`, `workspace_protocol`, `started_at`,
  `terminals` (their `terminal-N` IDs, `[]` when `live` and empty, or `null`
  when `state` is not `live`), `terminal_inventory` (the EON-C10 host inventory
  array when `live`, or `null` when `state` is not `live`), `busy`, `attach`
  and `stop` (each with
  `available` and `reason`), `executable` (the recorded `eon` it runs
  through, else null), `detail` and `component_report`. A value that is not
  known is null.
  Each full-Eon window keeps a running-windows summary. `this` names the
  window: its window ID, generation, name, the Unix millisecond start time
  and its live terminals. CLI JSON uses the full typed IDs in `this.window`
  and `others[].window`. EONW carries the full independent window ID or null
  for the default namespace. Live terminals are the terminals Stop would end.
  `others` lists every other live full-Eon
  supervisor of this user under the same runtime directory, in either
  namespace, with the same fields and a `state`. A window's name is its shown
  session's name, else the last component of that session's active tab
  directory (`~` for the home directory), at most 64 characters. Characters
  excluded from pane-label plain text are replaced with U+FFFD before applying
  the limit. A supervisor from another EONW version, or one that does not
  answer, is listed as `incompatible` or `unreachable` with null name, start
  time and live terminals; a generation with no live supervisor is left out.
  `others` lists at most 32 supervisors, ordered by window ID (default
  namespace first) then generation, and `omitted` counts the rest of the
  inspected portion. Discovery considers at most 256 entries under `w/` in
  addition to the default namespace, skips unsafe or over-limit namespaces,
  and diagnoses these limits once. Supervisors outside that inspected portion
  are not counted in `others` or `omitted`. `others` is null until the
  window's first inspection completes. Identified eonbase supervisors are
  excluded. The summary refreshes after another supervisor starts, ends or
  dies, or another window's terminals start or end or its name changes. The
  control loop checks for changes once a second and each peer inspection has a
  one-second deadline, so among responsive windows the summary is normally
  current within a few seconds; a busy control loop or a large or unresponsive
  inventory can delay completion. Snapshots and CLI reads use the latest
  completed inspection. Keeping it current wakes no idle process and sends
  nothing to another supervisor while nothing changes, and background
  inspection never removes another generation's files. Venus receives the
  summary in every snapshot under the current EONW protocol (EON-C10). The
  CLI prints it as `running`.

  New independent windows place lifetime directories under w/<8hex>/g/<generation> so terminal
  management sockets (terminal-9999.sock.management, i.e., terminal IDs of at most four digits passing
  eon window new's preflight) and canonical Editor listeners (ed/terminal-9999.sock) fit
  SOCKET_PATH_BYTES across the full u32 UID range under the measured default per-user runtime roots
  (/tmp/eon-<uid> on macOS, and /run/user/<uid>/eon or /tmp/eon-<uid> on Linux). Longer configured
  roots (EON_RUNTIME_DIR or non-standard XDG_RUNTIME_DIR) retain eon window new's preflight refusal
  before reserving w/<8hex> and the Editor's canonical-path refusal. Independent-window discovery,
  selection, Routing, Delegation, Reserved Stop, recovery, and Update fail closed per window (without
  hiding healthy windows or ending live supervisors) if a window contains both g and generations or an
  unsafe non-0700 directory, and never send Stop into an uninspectable namespace. Discovery,
  selection, Routing, Delegation, Reserved Stop, recovery, and Update also accept pre-existing
  w/<8hex>/generations/<generation> windows without hiding them; this compatibility path is removed
  only after EON-C37's migration floor passes this layout. Builds predating this layout do not
  discover new g windows. The default namespace retains generations/.

  `eon window stop ID [--generation GEN]` stops one window. Without
  `--generation`, an independent window stops every running generation of its
  namespace. With `--generation GEN` (exact `g1-` followed by 32 lowercase hex
  digits), Stop sends Reserved Stop only to that exact lifetime inside the
  selected window's namespace and never stops any other generation there:
  stopping exactly the confirmed lifetime while leaving any newly started
  sibling running requires no refusal or re-confirmation. Callers carrying
  consent from a prior listing (such as Venus's Window menu, stoppable
  independent rows in `eon quit`'s multiple-window listing, or scripts after
  `eon window ls --json`) pass the full typed window ID with `--generation GEN`
  because a short prefix resolves again when Stop runs. Syntax errors (invalid
  `ID`, invalid `GEN`, or `--generation` with `previous` or `all`) fail before
  selection with top-level `invalid-arguments` (exit 2). Target selection keeps
  its normal error precedence and EON-C10 envelopes (`unknown-window` and
  `ambiguous-window-id` top-level exit 3, `ambiguous-window` top-level exit 1,
  unsafe `w-default` `stop-failed` in `results[]` exit 1, and other
  `supervisor-unavailable` top-level exit 4). A missing selector therefore
  fails at selection with top-level `unknown-window` (exit 3). After selection,
  existing unsafe-directory, dual-layout, and bounded-inventory checks still
  apply (failing closed with `stop-failed` in `results[]`, exit 1, and sending
  no Stop). When the generation check finds that the selected window does not
  run `GEN` (a mismatched default lifetime, or an absent, ended/retained, or
  replaced independent lifetime), Stop refuses with `unknown-generation`
  (exit 3) in `results[]` (or stderr in human mode) with a clear message and
  sends no Stop. If `GEN` exits after that check (for example while a person
  answers the Stop prompt), Stop reports the existing EON-C11 stop-helper
  outcome (such as `unknown-generation` or `stop-failed` on endpoint or
  connection validation in `results[]`). In every case, nothing outside `GEN`
  is ever stopped or substituted. `eon window stop previous` stops
  every running window whose active build differs from this build, in every namespace. `eon
  window stop all` stops every running window. Both stop the caller's own window
  last: the window whose supervisor validates the calling terminal, whichever
  build started it. Outside Eon `w-default` counts as the caller's. Inside Eon,
  when no single supervisor validates the calling terminal, they refuse with
  `unknown-caller` (exit 3) and send no Stop. `w-default`, `previous` and `all`
  send no Stop to a window whose product EON-C11 cannot establish, such as
  one of another EONW without a committed record, and report it
  `stop-unavailable` with the `eon window stop ID` command that stops it.
  `eon quit --all` covers the same windows as `all` (EON-C11). Human mode asks before each
  window, under EON-C11's Stop rules. Piped confirmations remain available to
  later windows, one answer per prompt. With `--json`, `eon window stop` asks
  for no confirmation and prints `{"schema_version":1,"windows":[...]}` with
  one `{"window": ID, "results": [...]}` object per reported window, in stop
  order. Stop uses `window: "w-default"` for a target it treats as the
  preferred, absent or uninspectable default, the typed lifetime ID for
  other exact default-namespace targets, the typed namespace ID for independent
  windows, or a damaged row's diagnostic name in bulk results. A successful
  `results[].stopped.generation` identifies the stopped lifetime. `results`
  holds that window's EON-C11 Stop results or its namespace
  inspection failure under EON-C10. It exits with the highest reported status.
- **Important failures:** Identity collision, unsafe runtime path, failed
  startup, or stale target neither replaces an existing window nor stops or
  retargets its terminals. An uncertain startup retains its ID, process, and
  private log for inspection instead of killing possible live terminals. A
  window whose Stop yields no result array is reported with a `stop-failed`
  failure in its `results`; the remaining windows are still stopped.
  Failed default selection and workspace-endpoint diagnostics do not advise
  launching `eon` while a compatible window remains live. Ambiguous default
  selection names its candidates and how to target one explicitly. Failed
  discovery reports its limitation rather than claiming no windows run.
  Launch advice is retained when discovery finds no running windows. No
  selection failure starts a window or substitutes another after an operation
  fails.
- **Owner:** Eon Runtime owns window identity, namespace and launch/lifecycle
  enforcement; Eon supplies product composition. Venus invokes the exact Eon
  executable supplied by its supervisor and presents one window per process;
  Orbit owns each terminal and its single presentation attachment.
- **Consumes:** EON-C1, EON-C8, EON-C11, EON-C15, the current EONW protocol
  (EON-C10), and VEN-C23.
- **Boundary:** Bare `eon` retains its current presentation behavior. Windows
  have independent sessions; no terminal, tab, pane, or focus state is shared.
  The eight-hex-digit ID is unique by atomic directory reservation, not a
  secret. This does not establish macOS or another distribution channel.
  Scripts correlate with `id` and `generation` from `eon window ls --json`.
  Selector success still depends on the rules above.
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier; installed tier.
  - **Evidence:** `new_windows_keep_independent_supervisors_and_stop_by_window_id`
    and Venus `new_window_shortcut_invokes_the_supplied_eon_command`. Installed
    checklist item 10.
- **JSON batch Stop proof:** `eon-igae.13`; that bead's commit is its revision.
  - **Environment:** Automated tier; isolated installed tier (private headless
    Sway, x86_64 Linux) on
    `/nix/store/p0mq03d6p6r41w83qsjczjv7mw2avpps-eon-0.1.1`.
  - **Evidence:** The JSON batch in
    `new_windows_keep_independent_supervisors_and_stop_by_window_id`. Installed:
    `eon window stop all --json` stopped two windows with one result object
    each, then reported each stopped window with empty `results`; with no
    windows it printed `[]`. The current
    `bulk_stops_report_each_uninspectable_namespace_and_never_reach_it`
    checks per-window `stop-failed` and continued Stop.
- **Reattach across builds proof:** `eon-reattach-after-upgrade-n5qv`; that
  bead's commit is its revision.
  - **Environment:** Automated tier; isolated installed tier (private headless
    Sway, x86_64 Linux), with a build of candidate `bec810f` (tree `3553ded`,
    B1, `/nix/store/29j46v161wv6hlg4893lhzci6l81m34h-eon-0.1.1`), B1 plus a
    comment-only change for a new generation (B2, `b1aa8ae`,
    `/nix/store/ihpfdj4lc3664ann3qdknpzrga81c868-eon-0.1.1`), and a pre-change
    EONW 18 build `/nix/store/r18mya95p393gbd2jsmhmjw785cazk4g-eon-0.1.1`. The
    rebase that landed changed only documentation.
  - **Evidence:** `window_attach_runs_the_build_that_started_its_generation`
    and the record assertions in
    `new_windows_keep_independent_supervisors_and_stop_by_window_id`.
    Installed: B1's window recorded B1's session-bin `eon`. After detach, B2
    listed the window's B1 generation as live, and `eon window attach ID` from
    B2 presented it again, as did the recorded `eon` run as `attach
    GENERATION`. A window from the EONW 18 build made B2's attach exit 1 naming
    the recovery. A stopped window was listed as ended and its attach exited 4.
- **Open proof:** Pending re-proof in this repository: the launcher's New Eon
  Window action, and native `eon window stop all` with piped confirmations
  stopping the caller's window last.
  Re-proof of EON-C23 on the beta candidate is pending under eon-igae.7.5.
  Typed IDs (`eon-tlam2`): run
  `typed_window_selectors_disambiguate_namespace_and_lifetime` and
  `typed_window_ids_round_trip_and_stop_across_versions`
  for namespace/lifetime, damaged entries, IDs in output, and cross-version
  Stop.

## EON-C24 — Bottom shortcut hints

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar and tabs](USAGE.md#eon-bar-and-tabs); proof in `eon-monorepo-2oko.6`,
  `eon-igae.10`, `eon-prove-close-and-detach-batch-bf8t`,
  `eon-agent-sidebar-yx8.13`, `eon-agent-sidebar-yx8.8`,
  `eon-ctrl-tab-next-tab-q6vj`, `eon-vn0nk`.
- **Reason:** The footer hints are presentation. Their toggle and every other
  binding stay listed in the Alt+/ viewer under EON-C20, and popup precedence
  over the toggle key stays there too.

## EON-C25 — Running Eon version badge

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar and tabs](USAGE.md#eon-bar-and-tabs); proof in `eon-monorepo-2oko.6`,
  `eon-vn0nk`.
- **Reason:** The version label is presentation. EON-C32 owns whether it shows
  and its place in the bar.

## EON-C26 — Passive Claude quota in the Eon Bar

- **Status:** Retired 2026-10-14 by Lucca. EON-C27 owns Claude quota collection
  through CodexBar and the chip policy; Venus's Claude chip is described in
  [Eon Bar](../venus/docs/PRESENTATION.md#eon-bar).
- **Reason:** The status-line collector this contract described no longer
  exists, so it cannot be proved in this repository.

## EON-C27 — Agent subscription quota collection

- **Status:** Partially proved. The pre-Bend Codex/Claude baseline remains
  candidate evidence, with current-component installed re-proof pending under
  `eon-igae.7.1`. Google has the separate lower and installed evidence below;
  its account-class and plan-tier verification remains open.
  Amended on 2026-11-19 (approved by eon-lead under Lucca's 2026-11-19 rule) by `eon-ots4r`: the first `provider_error` since a successful Claude or
  Google read retries after five minutes plus up to one minute of jitter.
  Amended on 2026-11-19 (approved by eon-lead under Lucca's 2026-11-19 rule) by `eon-9iriq`: agy 1.5.6 is eligible, and `eon doctor` names an ineligible agy
  version.
  Amended on 2026-11-25 (approved by eon-desk under Lucca's standing 2026-11-13 delegation) by `eon-n588l`: every agy version is eligible; Runtime
  admits a Google read by its `/usage` report alone and runs no version
  preflight, and `eon doctor` names the version it finds.
  Amended on 2026-11-13 (under Lucca's approved eon-w31ps decision) by `eon-o9f3h.4`: Google collection, shared scheduling and last-good retention.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): EONW v36.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: current EONW for quota scope and provider failures.
  Amended on 2026-12-10 (decided under Lucca's delegation) by `eon-6anao`: the
  Google percent floors the shortest decimal that round-trips the parsed value,
  not the binary64 product.
- **Consumer, trigger and result:** Full Eon reads quota through independent,
  noninteractive CodexBar CLI calls for Codex (`--source cli`) and Claude
  (`--source oauth`) only while `[bar] widgets` (EON-C32) lists at least one of
  that provider's quota widgets. The list is checked whenever a window opens,
  reopens, or accepts an EON-C11 reload: a
  newly listed provider starts reading, and a newly unlisted one stops, ending
  any read in progress, and drops its last reading. Codex reads start at least
  one minute apart and Claude reads at least five minutes apart, including
  after a failed read and across a stop and restart; reads run off workspace
  I/O. Claude is read once for the user across all Eon supervisors and
  windows: they share Claude's read schedule beside the stored readings, under
  a file lock, and a supervisor whose turn has not come shows the stored
  reading and the shared last failure instead of reading. After a read that
  fails with `provider_error`, as a rate-limited read does, the next Claude
  read waits five minutes plus a random delay of up to one minute when it is
  the first such failure since the last successful read; each further such
  failure with no successful read between then waits 30 minutes, then one
  hour, then two hours; a successful read restores the five-minute spacing. A schedule that is unreadable, or set further ahead
  than two hours, is ignored, and a supervisor that cannot read, lock or write
  it keeps its own schedule. Codex reads stay per supervisor and never back
  off.
  After planned EON-C11 Update, Runtime uses any usable shared Claude or Google
  schedule. Where it uses only a local schedule, its first read can start no
  earlier than one ordinary collection interval after import: 60 seconds for
  Codex and 300 seconds for Claude or Google. The local delay never advances a
  shared schedule. Runtime can show an existing stored reading during that delay.
  The native chips show each selected supplied supported window and its remaining
  percentage, one chip per window, in `[bar] widgets` order
  ([Eon Bar](../venus/docs/PRESENTATION.md#eon-bar)), with provider periods,
  optional resets and observation time. Claude's model-scoped weekly windows,
  the CodexBar `extraRateWindows` entries whose `id` starts with
  `claude-weekly-scoped-` and whose usage is known, are windows too, after the
  unscoped ones, validated as the others are. Each carries its scope: the
  entry's `title` without CodexBar's trailing ` only` (`Fable` for `Fable
  only`), cut to at most 32 bytes at a character boundary. A scoped window
  whose scope is empty or holds control characters, and any past the fourth,
  is left out without failing the reading. A scope whose repeats differ is left
  out the same way. Identical repeats count once, and a scoped window with an
  invalid value or unsupported duration is left out without failing the
  reading. Other extra windows are not read.
  Claude needs no status-line setup. No reset is invented for an idle window.
- **Ownership:** Pinned CodexBar owns provider collection and credential access;
  Runtime owns bounded subprocesses, validation, freshness and the stored
  readings; canonical EONW permits absent resets; Venus consumes typed facts
  through its existing chip owners. Eon owns exact Nix composition. The current
  EONW protocol (EON-C10) carries each window's scope and each provider's last
  failure.
- **Failure policy:** Each read has a ten-second deadline and 64 KiB output cap.
  A failed read keeps retained data unchanged; age alone marks it old after one
  hour. Readings disappear after 24 hours and windows at their reset.
  Successful missing quota clears prior facts. Invalid, future, estimated or
  unsupported facts never become zero usage. Provider failures are independent.
  Retained data outlives the supervisor: each successful read replaces one
  stored reading per provider, shared by every Eon generation of the user, and
  a provider that starts reading shows that stored reading until its own read
  succeeds. A stored reading that is unreadable, malformed, dated in the future
  or in another format version is ignored, never shown as zero usage.
  While Runtime reads a provider, it keeps that provider's last failed read in
  memory: its wall-clock end and one reason, `start` (the collector could not
  be resolved, started or read), `deadline`, `output_limit`, `exit_status`, `malformed` (not the
  selected collector's expected JSON report shape), `provider_error` (another
  provider or source, or a reported error, also on a nonzero exit carrying the
  collector's valid error envelope), `estimated`, `observation_time`
  (missing, invalid, future or over an hour old) or `invalid_window` (a window
  value, duration, count or conflicting repeat). The next successful read,
  including one that finds no quota, clears it, as unlisting the provider does.
  It carries no collector output and never enters the stored readings;
  Claude's and Google's are shared with their respective read schedules.
- **Boundary:** One selected account per provider, Linux Wayland and Nix only.
  Explicit sources avoid browser fallback, interactive login and model turns.
  No credential, identity, raw output or billing data enters EONW, Eon logs or
  the stored readings.
  Sign-out is not detected: CodexBar reports it as a failed read, so the last
  reading ages like any other (Lucca, 2026-10-16). Blocked/unknown labels are
  not guaranteed.
  CodexBar owns its local authentication/cache mechanisms. Eon does not rewrite
  provider configuration. Eon generations older than this schedule keep
  reading Claude on their own.
- **Source choice:** CodexBar v0.74.1, source
  `7c08c0ae783b72040b728757eb85a6cfe4fc2443`, MIT; upstream musl x86_64 release
  and resources are hash-pinned. This accepts its Swift binary size to remove
  Eon-owned provider mechanisms. Go/Grok delivery and possible Muse remain
  outside this first migration slice.
- **Decision record:** `eon-codexbar-quota-backend-ioqy`; earlier evaluation
  `eon-evaluate-codexbar-quota-backend-r2ks` supplies source evidence, not installed
  acceptance. User approval supersedes that evaluation's retain-current decision.

- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, `eon-monorepo-2oko.6`.
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated tier.
  - **Evidence:** CodexBar-backed workers
    (`actual_periods_optional_resets_and_missing_quota_are_preserved`,
    `retained_observations_age_and_expire_without_invented_resets`,
    `invalid_source_values_and_timestamps_never_become_fresh_usage`,
    `workers_isolate_failure_and_bound_output_timeout_and_shutdown`); EONW
    `optional_resets_roundtrip_without_relaxing_historical_or_value_boundaries`;
    Venus `quota_without_reset_retains_percent_and_accessible_freshness` and
    `quota_icons_preserve_transparency_and_shape_across_scales`; the
    `eonbase-closure` check keeps CodexBar out of eonbase. The failure-policy
    change (`eon-quota-old-after-hour-knaq`) is proved by the updated
    `retained_observations_age_and_expire_without_invented_resets` and
    `workers_isolate_failure_and_bound_output_timeout_and_shutdown`; that
    bead's commit is its revision. The Claude cadence change (`eon-flf4`) is
    proved by `claude_waits_300_units_after_a_failed_read_while_codex_reads_every_60`;
    that bead's commit is its revision. Reading only the providers whose chips
    `[bar] widgets` lists (`eon-igae.14.3`) is proved by the same test, extended
    to hide and show chips (a chip shown again keeps its provider's spacing),
    and by one isolated installed x86_64 Linux observation of
    `/nix/store/m7wmbylv1hwk76glw0ghqj5rwn7jy0i7-eon-0.1.1`, recorded in that
    bead: a hidden
    provider is never called, a provider first shown on reopen reads at once,
    and hiding every chip stops every read; that bead's commit is its revision.
    Stored readings that outlive the supervisor
    (`eon-eon-quota-survives-restart-dfof`) are proved by
    `stored_readings_outlive_the_supervisor_and_bad_ones_are_ignored` and by
    one isolated installed x86_64 Linux observation of
    `/nix/store/20iapmrjxpp43y4yqz847jm6cvhdnhbm-eon-0.1.1`, recorded in that
    bead: a supervisor
    whose every read fails with Claude's rate-limit error shows the Codex and
    Claude readings an earlier supervisor stored; that bead's commit is its
    revision.
    Claude's scoped windows (`eon-wqkjc`) and the last failure
    (`eon-d0kyj`) are proved by the extended
    `actual_periods_optional_resets_and_missing_quota_are_preserved`,
    `invalid_source_values_and_timestamps_never_become_fresh_usage`,
    `workers_isolate_failure_and_bound_output_timeout_and_shutdown` and
    `stored_readings_outlive_the_supervisor_and_bad_ones_are_ignored`, the
    EONW v27 codec tests,
    `cli_json_carries_the_full_attention_record_and_quotas_but_human_output_does_not`
    and Venus's
    `two_provider_chips_share_layout_without_losing_identity_or_freshness`;
    those beads' commit is their revision. Reading Claude once per user with
    backoff (`eon-agsni`) is proved by
    `claude_is_read_once_across_supervisors_and_backs_off_after_provider_errors`,
    `claude_peers_adopt_newer_readings_and_clear_only_successful_missing_quota`,
    `invalid_claude_schedules_allow_an_immediate_read`,
    `claude_schedule_preserves_reasons_bounds_and_backoff`,
    `failed_schedule_rewrites_keep_the_in_memory_backoff`,
    `claude_provider_errors_back_off_without_a_usable_schedule` (since renamed
    `claude_retries_once_soon_then_backs_off_without_a_usable_schedule` by
    `eon-ots4r`) and the
    extended `workers_isolate_failure_and_bound_output_timeout_and_shutdown`;
    that bead's commit is its revision. The short first retry after a
    provider error (`eon-ots4r`) is proved by the updated
    `claude_schedule_preserves_reasons_bounds_and_backoff`,
    `claude_is_read_once_across_supervisors_and_backs_off_after_provider_errors`,
    `claude_retries_once_soon_then_backs_off_without_a_usable_schedule`,
    `google_supervisors_share_schedule_and_backoff` and
    `google_schedule_fallback_preserves_local_spacing`; that bead's commit is
    its revision.
  - **Current source checks:** `snapshots_reject_broken_ownership_on_both_sides`
    covers optional quota reset bounds. Claude cadence and failure checks are
    `claude_retries_once_soon_then_backs_off_without_a_usable_schedule` and
    `claude_failures_other_than_provider_errors_keep_the_300_unit_interval`.
- **Open proof:** Pending re-proof in this repository: real installed Codex and
  Claude windows with reset details on hover; on an installed surface, a
  controlled source failure leaving a recent reading unchanged and a retained
  reading turning `old` after one hour; installed Claude reads at least five
  minutes apart; and optional chips hiding at narrow widths. No hardware GPU,
  reader workflow or macOS proof is claimed.
  Re-proof of EON-C27 on the beta candidate is pending under eon-igae.7.1.
- **Claude icon:** Venus shows Anthropic's unaltered Claude Spark in Clay
  (#D97757) from the official press kit, within the existing quota chip bounds,
  and owns the immutable rasters. Quota facts, layout, hover, accessibility and
  provider mechanisms remain under their existing contracts.

- Amended on 2026-11-05 (approved by Lucca) by `eon-o9f3h`: Google.
  Slices 1–4 supply the canonical Google fact/failure slots, CLI JSON
  projection, structured parser, exact selectors, collection, shared scheduling
  and retention. Slice 5 supplies Google chip presentation; slice 6 records
  installed Google observations and their remaining gaps. Existing Codex/Claude proof does not prove Google
  behavior. The approved Google contract is:

Full Eon may read the selected Google account's Antigravity baseline subscription
quota through the noninteractive command `agy -p /usage --output-format json`.
Runtime reads `command.data` only from a successful `usage` command report with no
model turn. Every agy version is eligible: Runtime runs no version preflight and
admits a read only by its report, which must pass the validation below; a report
that fails it fails the read and the last good reading stays. Runtime resolves
agy for each read, searching only absolute PATH entries; empty and relative
entries are skipped, so a collector planted in the supervisor's starting
directory is never selected through them. `eon doctor` resolves agy the same way,
runs its `--version` and names the version found (EON-C1). The per-read
zero-turn and zero-token check rejects a report that carries a model turn, before
any other shape check, but cannot undo the turn: an agy build that ran `/usage`
as a prompt would spend one turn per read. A report carrying the turn fails as
`provider_error`, spaced by the provider-error backoff below; a prompt run that
passes the deadline or the output cap fails as `deadline` or `output_limit` and
repeats at the five-minute spacing. Unsupported sources never fall
back to an inference prompt. The provider is `google_quota`, not an agy-specific
allowance. One Google window is one active reported model-group bucket: `5h` is
300 minutes and `weekly` is 10080 minutes, and scope is the exact reported group
name. A Google `remaining_fraction` JSON number whose parsed binary64 value is
in [0, 1] converts to whole remaining percent as floor(100 * value) computed on
the shortest decimal that round-trips its parsed binary64 value, which is the
reported text for shortest-form encoders such as agy's (not floor(100.0 * f) in
binary64), so 0.29 -> 29, 0.57 -> 57, 1.0 -> 100, and 0.299 -> 29. A disabled
bucket supplies no numeric window. A weekly-only
group supplies no five-hour window. Independent groups and overage credits are
never combined into a percentage.

Google collection runs only while at least one recognized Google window selector
is listed in `[bar] widgets`, checked when a window opens, reopens, or accepts an
EON-C11 reload. A newly unlisted provider stops its worker and any read in progress and drops its in-
memory facts and failure; its retained disk reading is available if it is enabled
again. Google reads start at least five minutes apart, including failures and
stop/restart, off workspace I/O. Supervisors use one user-shared Google schedule
beside the stored readings under a short file lock; peers show retained facts and
the shared last failure while waiting. The first `provider_error` since the
last success waits five minutes plus a random delay of up to one minute;
further provider errors before a success then wait 30 minutes, then one hour,
then two hours; success restores five-minute spacing. An unusable shared schedule falls back to each supervisor's
own schedule, as for Claude.

agy owns Google credential selection, authentication, refresh and the backend
request. Eon neither reads credential files nor rewrites provider settings.
Runtime owns the bounded process, validation, observation time, normalized
retention and freshness; EONW owns the typed fact; Venus owns presentation. Google
observations use the successful command's wall-clock completion time, not an
invented provider timestamp. Consumer-OAuth account/source setup must be verified
for the supported subscription scope; a report without identity does not prove the
account or plan tier. API-key and enterprise allowances are not claimed as
personal-subscription quota.

Each Google read attempt runs one usage command with a ten-second deadline and a
64 KiB stdout cap, null stdin, suppressed raw stderr, process-group cleanup and
child-environment sanitization. The reader uses an empty private working directory
rather than the user's workspace. A successful normalized reading contains at most
six active windows, each scoped by a nonempty, control-free name of at most 32
UTF-8 bytes, with duration 300 or 10080 minutes and whole remaining percent from 0
through 100. Identical repeated scope/duration values count once; conflicting
repeats, excess windows, invalid fractions, incompatible shapes and unsupported
durations fail the read. A missing reset remains absent. A malformed reset
timestamp fails the read; a valid RFC 3339 reset at or before local successful-
read completion omits that expired window. Every admitted reset is therefore
strictly after `observed_at`. An empty valid report, including one with only
disabled or expired windows, clears previous facts; a failed read retains the last
good facts unchanged. Google facts become old after one hour, expire after 24
hours, and each supplied reset expires its own window. No percentage or reset is
invented for missing or disabled data.

Each successful Google report atomically replaces the versioned normalized last-
good reading at `$XDG_STATE_HOME/eon/quota/google.json`, shared across the user's
generations, or clears it when no active quota is supplied. Only observation time,
scope, duration, remaining percent and optional reset are stored; permissions and
validation follow the existing retained-reading policy. The last failure uses the
existing bounded `at`/`reason` record, without raw output. The next successful
read or disabling collection clears it; a shared schedule may retain that bounded
failure as Claude's does. No credential, identity, raw report, credit balance or
billing data enters EONW, logs or retained quota facts.

Google source identity and the fixed Google label identify the subscription owner.
The five-minute minimum, backoff, ten-second deadline, 64 KiB cap, six-
window/32-byte bounds and existing freshness/expiry limits stay fixed as request-
cost, safety and support bounds. Widget selection is configurable. This addition
claims only the verified account/source class on x86_64 Linux native Wayland with
Nix; it does not claim one quota across all Google products or add login, account
switching, billing, credits or inference actions.

Extend the meanings of existing `start`, `malformed`, `provider_error`,
`observation_time` and `invalid_window` descriptions to the selected collector,
rather than adding agy-only failure enums. A CLI `status=ERROR` is
`provider_error`; nonzero exit without that valid error envelope is `exit_status`.
A missing or nonexecutable agy is `start`; an invalid reset timestamp is
`invalid_window`. Google reader failures use these existing reasons.

- **Google installed evidence** (`eon-o9f3h.6`, x86_64 Linux native Wayland/Nix):
  candidate tree `f0b2a736c067dd5738da7942acdb19be0e28002c` at
  `cbd26cc9338a92f2104b719e611957a484c11921`, artifact
  `/nix/store/zz3hyqvl60qvyjq5j4i9ph5iwq06jgl2-eon-0.1.25`, with installed
  agy 1.4.1 and its existing sign-in. Ten reads through the candidate's own
  reader, spaced at least five minutes apart under normal machine load, all
  exited 0 with zero turns and tokens. Instrumented version-plus-usage p50
  was 3.929 s and nearest-rank p95 (the slowest read) 6.533 s; no sample met
  the >8.0 s deadline-amendment trigger. These ten samples are not a general
  latency guarantee. The bead retains phase timings, load, corrected competing
  heavy-slot metadata and the measurement boundary.
  Native output/input echo, selected real-source chips, hover/accessibility and
  same-session JSON retaining hidden groups were observed. Separately labelled
  fixture observations using retained real-source facts cover retained startup,
  failure retention, unlisting through `eon window reload default`, a narrow
  bar and successful empty-report clearing within the same surviving client.
  Workspace transport loss also cleared Google nodes from four to zero in the
  same surviving Venus process, with `Cannot reach Eon.` shown. The final
  installed recheck used tree `ad6f02d7b6799585793e53bd583ac17d32d367ae`,
  artifact `/nix/store/x271bhvz5s4j39jzh11za9c1f5z0b69c-eon-0.1.25`, and
  confirmed retained facts, selected/hidden windows, a narrow bar and both
  clearing paths. This evidence does not prove unrelated Codex/Claude or
  platform claims.
- **agy 1.5.6 eligibility** (`eon-9iriq`): a 1.5.6 `/usage --output-format json`
  report supplied on 2026-11-19 is a SUCCESS `usage` report with zero turns and
  tokens and 1.4.1's parsed shape. Its scrubbed form,
  `runtime/crates/eon-runtime/testdata/agy-usage-1.5.6.json`, is parsed by
  `supplied_report_preserves_groups_and_uses_read_completion` and collected by
  `agy_1_5_6_reports_reach_the_session`. This is evidence (b); no source review
  of 1.5.6's slash-command dispatch was done. What that leaves open: Runtime's
  per-read zero-turn and zero-token check rejects a report that carries a turn,
  but cannot undo a model turn agy already ran, so a 1.5.6 build that sent
  `/usage` as a prompt would spend that turn before the read failed. Installed
  1.5.6 prints exactly `1.5.6` and a newline for `--version` (recorded on
  2026-11-19). Doctor's preflight is proved by
  `doctor_preflight_reports_the_version_with_the_collector_bounds` and
  `doctor_names_an_unsupported_agy_version`. The fresh-window chip observation
  is recorded on `eon-9iriq` after landing.
- **Parse-based admission** (`eon-n588l`): no agy version list remains.
  `agy_reports_reach_the_session_whatever_the_version` collects the 1.4.1,
  1.5.6 and 1.5.17 fixtures, collects the 1.5.17 report from agy builds that
  report `2.0.0` and no plain version, and keeps the last good reading with
  reason `malformed` when a report lacks a required field. It replaces
  `agy_1_5_6_reports_reach_the_session`; `doctor_reports_the_agy_version_it_finds`
  replaces `doctor_names_an_unsupported_agy_version`.
  `runtime/crates/eon-runtime/testdata/agy-usage-1.5.17.json` is synthetic:
  1.5.6's fields plus `conversation_id`, `response`, `duration_seconds`,
  `description` on the data, groups and buckets, and `id` and `name` on
  buckets, the fields the lead's 2026-11-25 comparison of a real 1.5.17
  report found, with invented values. `invalid_reports_reject_the_whole_read_with_bounded_reasons`
  fails a turn-carrying report without `command` as `provider_error`.
  The 1.5.6 open risk above, a model turn spent before the read fails, now
  applies to every version.
- **Decimal percent** (`eon-6anao`): Runtime parses `remaining_fraction` with
  serde_json's correctly rounded `float_roundtrip` parse and floors 100 times
  the shortest round-trip decimal of that binary64 value.
  `windows_normalize_boundaries_without_inventing_values` writes raw report
  text: 0.29, 0.57, 0.299 and `29e-2` floor on their decimals, a value just
  under a whole percent stays below it, and `0.09999999999999999` stays 9,
  where binary64 `floor(100.0 * f)` or the default parse gives 10.
  `supplied_report_preserves_groups_and_uses_read_completion` reads the agy
  1.5.6 fixture's 0.29 window as 29. Limit: a longer-than-shortest text reads
  as its double's shortest decimal, so `0.28999999999999999` gives 29 and
  `0.99999999999999999` gives 100 (both rows pinned); agy's Go encoder writes
  only shortest forms. The [0, 1] range applies to the parsed value, so
  `1.00000000000000001`, which reads as the double 1.0, is admitted and gives
  100 (row pinned).
- **Google open proof:** Account class and plan tier were not verified by the
  checked agy report fields. An identity-free successful read and authorization
  to use a personal subscription do not establish either. Verify them through
  an agy-supported read-only status report that explicitly supplies both, after
  confirming that command's behavior, or an account owner's verification that
  records only class and tier. No credential/account-identifier inspection,
  reauthentication, desktop pooling, Gemini Apps/API or credit-balance proof
  is claimed.

## EON-C28 — 1.x stability

- **Status:** Planned (`eon-igae.1`, approved by Lucca 2026-10-20). It binds
  from v1.0.0; 0.x releases make no stability promise.
  Amended on 2026-10-31 (approved by Lucca, relayed by eon-overseer) by `eon-c8ytm`: delegated
  lifecycle for older generations, newer list and trust values, and no
  rewrite of `config.toml`.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3): `eon window attach ID` presents an
  older window.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S4): `eon config dir`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's 2026-11-06 rule) by `eon-7cf0y.17`: older 1.x generations are stopped with the Reserved
  Stop, whose bytes and the EONW prefix no 1.x release changes.
  Amended on 2026-11-10 (approved by Lucca, relayed by eon-overseer) by `eon-igae.17.1`: `eon-hx` exists only in packages that include Helix.
- **Consumer:** People, scripts and agents that use Eon 1.0 on x86_64 Linux on
  native Wayland and upgrade within 1.x.
- **Trigger:** Installing a later 1.x release over 1.0 or another 1.x release.
- **Result:**
  - **Commands:** every `eon` command and flag that `eon --help` or
    [Using Eon](USAGE.md) lists at 1.0 keeps its name, arguments and meaning.
    Every `eon-` managed command name that [Configuration](CONFIGURATION.md)
    documents, such as `eon-nu`, `eon-bash`, `eon-hx`, `eon-yazi` and
    `eon-lazygit`, keeps its name. `eon-hx` exists only in packages that
    include Helix. Later releases may add commands and flags.
  - **Exit statuses:** success stays 0, and each documented failure status
    (`eon-8mnr.1`) keeps its meaning, the same with and without `--json`.
  - **JSON output:** every field that a listed command's `--json` output
    prints at 1.0 keeps its name, type and meaning; the 1.0 JSON fixture
    (`eon-igae.11`) is the documented record of those fields. Later releases
    may add fields and values; consumers ignore what they don't know.
  - **Configuration:** a `config.toml` under `eon config dir` that loads in
    1.0 loads in every 1.x with the same meaning, and the documented
    `EON_CONFIG_HOME` and `EON_RUNTIME_DIR` variables keep theirs. A setting
    deprecated in 1.x still loads and warns (the first deprecation adds the
    warning); none is removed before 2.0. Eon never rewrites `config.toml` on
    its own; 2.0 ships `eon config migrate` for 1.x files. A built-in popup
    added in 1.x never changes the meaning of a configured `[popups.<id>]`
    with the same ID. Appearance means the `[bar]`, `[terminal]` and `[anima]`
    settings; they and their 1.0 values keep loading, though how they render
    may change. Every other default changes only with a changelog entry and a
    setting that restores the old value.
  - **Shortcuts:** every default shortcut the Alt+/ viewer lists at 1.0 keeps
    its action. A later default never makes a 1.0 configuration fail: a
    shortcut the user configured takes precedence over a default on the same
    key (`eon-igae.10` for fixed shortcuts and `eon-configurability-qkq8.1`
    for built-in popups, required before 1.0), except the reserved keys
    [EON-C20](#eon-c20--discoverable-native-shortcuts) names (Alt+Slash and
    Alt+0 through Alt+9, and Alt+H, Alt+J, Alt+K and Alt+L), which 1.x never
    enlarges.
  - **Upgrades:** installing a later 1.x never stops live terminals. The new
    `eon` lists every older 1.x generation through
    [EON-C11](#eon-c11--runtime-generations-and-presentation) with its own
    codec, and stops it with EON-C11's Reserved Stop, whether or not the
    older build is still installed.
    `eon window attach ID` presents one only when its presentation is
    compatible, directly or through its recorded `eon`, which 1.x does not
    guarantee.
- **Important failures:** A 1.x release that rejects a 1.0 configuration,
  renames or removes a listed command, managed command name, flag, JSON field
  or environment variable, changes a documented exit status or a default
  shortcut's action, drops a 1.x lifecycle codec, changes the Reserved Stop
  or the 6-byte EONW prefix (EON-C11), or stops live terminals on
  install breaks this contract; such a change waits for 2.0. Unknown
  configuration keys are ignored with a warning naming the key and file, so
  typos stay visible. In a configuration written for a newer 1.x, an older
  release skips list values it does not know, with a warning; a trust setting
  with an unknown value takes its most restrictive choice; any other unknown
  value of a known key may still fail.
- **Owner:** Eon owns the promise, the release review against it and the
  managed command names its Nix composition installs. Eon Runtime owns the
  commands, JSON, exit statuses, lifecycle codecs, the Reserved Stop and
  configuration parsing that carry it; Venus owns its fixed session bindings
  under EON-C20.
- **Boundary:** Not covered: how appearance and layout render; behavior that
  no document states; the ORBS and ORBF protocols, EONW beyond the lifecycle
  codecs, the Reserved Stop and the prefix kept above, and the component
  manifest format, which carry their own
  versions; internal helpers that no document lists; the unprefixed tool names
  inside terminals; Anima's styles and options; eonbase; the behavior of pinned
  tools such as Helix, Yazi and Nushell when their pins update; reattaching
  across presentation-incompatible releases, which needs the earlier release's
  executable (EON-C11); and every platform other than x86_64 Linux on native
  Wayland, including the macOS preview.
- **Proof:** None yet.
- **Open proof:** Before v1.0.0, `eon-igae.11` adds these fixtures to the
  workspace suite (`nix develop -c eon-test`), so every 1.x build runs them: a
  configuration setting every 1.0 key, loaded with the documented environment
  variables; a parse corpus of every listed 1.0 command and flag; the 1.0
  fields of each `--json` output; the documented exit status of each failure
  class; and the 1.0 default shortcut actions, with one configured override.
  It also extends the `managed-command-path` flake check to every documented
  `eon-` managed command name. Each later EONW revision adds its predecessor
  to the previous-generation test, which lists it through its codec and stops
  it with the Reserved Stop. The Reserved Stop's golden test pins its bytes,
  and a fixture supervisor of another EONW version answers it with no
  recorded `eon`; `eon-igae.11.3` adds the 1.0 build's bytes as a fixture
  that every 1.x supervisor must answer. Each 1.x release's proof adds a
  review of changed defaults against the changelog and one installed upgrade
  observation in which the previous release's live terminals keep running and
  the new release lists and stops them.

## EON-C29 — Local clock in the Eon Bar

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar and tabs](USAGE.md#eon-bar-and-tabs); proof in `eon-igae.4`,
  `eon-vn0nk`.
- **Reason:** The clock is presentation. EON-C32 owns whether it shows and its
  place in the bar.

## EON-C30 — CPU and memory use in the Eon Bar

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar and tabs](USAGE.md#eon-bar-and-tabs); proof in
  `eon-cpu-widget-eon-bar-acxs`, `eon-igae.3`, `eon-vn0nk`.
- **Reason:** The CPU and RAM labels are presentation. EON-C32 owns whether they
  show and their place in the bar; the proof record keeps the 2026-10-27 macOS
  amendment.

## EON-C31 — Agent attention

- **Status:** Candidate on x86_64 Linux Wayland: eon-v0gvq helper interpretation
  awaits installed proof. The prior contract was approved by Lucca on 2026-10-21
  (draft 15 on `eon-agent-sidebar-yx8.1`, which records decisions D1–D11 and
  Q1–Q8, every Q with its recommendation). `eon-agent-sidebar-yx8.6`
  implements the Runtime model; `eon-agent-sidebar-yx8.7` carries it over
  EONW; `eon-agent-sidebar-yx8.9` proves it on the installed product.
  Amended on 2026-10-27 (approved by Lucca, relayed by eon-overseer) by `eon-eon-attention-working-hides-finish-7df0`: newer work sees a finish.
  Amended on 2026-10-27 (approved by Lucca, relayed by eon-overseer) by `eon-agent-background-work-yte0`: waiting on background work.
  Amended on 2026-10-29 (approved by Lucca, relayed by eon-overseer) by `eon-agent-parity-a9g0.2`: the full record and quotas in CLI JSON.
  Amended on 2026-10-29 (approved by Lucca, relayed by eon-overseer) by `eon-ngwf.1`: the queue in order over EONW v25 and in CLI JSON.
  Amended on 2026-10-29 (approved by Lucca, relayed by eon-overseer) by `eon-ngwf.2`: `FocusAttention` across workspaces.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.1`: EON-C39 exposes a stream of its changes.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-2kvr`: Seen needs native window focus.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): the attention queue's entries name their `session`; `eon
  session --json`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-5g0e5`: `eon sidebar` and the sidebar's Hide button send
  `ToggleSidebar`.
  Amended on 2026-11-10 (approved plan v5, relayed by eon-overseer) by `eon-cq38r`: `SetSidebar` and disabled-sidebar action rules on EONW v39.
  Amended on 2026-11-19 (approved by eon-lead) by `eon-2kvr.2`:
  desktop notifications and sound hints for eligible attention episodes.
  Amended on 2026-12-07 (approved by Lucca via eon-desk 00:33 BRT, and by eon-desk under Lucca's delegation 10:51 BRT) by `eon-3872z`: startup
  folder-trust and `--add-dir` dialog classification while no OSC 7501 record
  exists, and the `ORB-C4` synchronized-output watchdog note for in-flight
  `ReadVisible` probes.
  Amended on 2026-12-24 (approved by eon-desk for Lucca) by `eon-bjl3a`: the `--add-dir`
  dialog's newer wording, and its `Adding: ` line in a pane too short to show
  the header.
- **Consumer:** One person supervising coding agents across the tabs and sessions (EON-C33)
  of one full-Eon window.
  eonbase has no poller and no sidebar; its `sidebar` is `Off`.
- **Trigger:**
  - the attention poller's timer fires;
  - focus moves to a pane or popup;
  - a Venus attaches;
  - a Venus reports that its native window gained or lost focus;
  - an attention action arrives: `FocusAttention`, `NextAttention`, `PreviousAttention` or
    `ToggleSidebar`.
- **Result:**
  - **Polling.** A Runtime attention poller runs off the request path, on its own timer, at no
    more than 2 Hz.
    - It polls only pane and popup terminals, of every session of the window,
      never a pending tab's pair.
    - It polls peers concurrently, each with a 250 ms deadline.
    - Each lease has exactly one reader and at most one request in flight. The EOF probe and
      Stop first drain or await an in-flight `ProgramStatus` or `ReadVisible` reply, so no reply
      is ever read as an unsolicited or stop result.
    - Replies are tagged by type, so a late reply can never be mistaken for a Stop result.
    - A slow poll never drops or replaces a lease.
    - A Stop or EOF probe that waits for an in-flight `ProgramStatus` reply is delayed by Orbit's
      answer time: normally well under 250 ms, and at most two worker exchanges plus host turn
      scheduling (`eon-agent-sidebar-yx8.10` asserts this under PTY load). An in-flight `ORB-C17`
      `ReadVisible` probe for the four approved startup trust dialogs obeys Orbit's `ORB-C4`
      synchronized-output watchdog (at most 1 s while DEC 2026 synchronized output is held open)
      and stays within Stop's deadline (`sessions::tests::stop_drains_attention_visible_probe_under_held_sync_output`).
      There is no new failure path.
    - A Busy refusal counts as a missed poll deadline.
    - A peer that misses the poll deadline only goes stale. Its lease stays as it is.
    - A lease with a Stop pending is not polled.
    - Inspect and actions read only the poller's latest cached result and never wait on a peer.
  - **Stale.** A missed deadline keeps the last good result, which avoids flicker.
    - Once a terminal's last good result is older than 3 s, its attention is marked stale. It is
      shown in its last state, dimmed, with "status stale" in its accessible name, and it stays
      in the Alt+G queue.
    - Stale clears on the next good reply.
    - When the run ends or the target is removed, the attention is removed.
  - **Identity and time.** State is keyed by the exact Orbit run ID plus record `id` and creation
    sequence (ORB-C15), so a record cleared and reported again is a new record and inherits no
    cached raise.
    - A new run starts empty.
    - A reply whose update sequence is lower than the cached one for the same run is discarded.
    - On first sight of a (run, `id`, change sequence), the Runtime fixes the change time on its
      own monotonic clock: receipt time minus the change age. Polls never move that time, so
      queue keys and row ages stay stable across polls, and ages from different terminals share
      one clock.
  - **Raise.** Attention meaning is derived here, not in Orbit. A record *raises* at its change
    sequence in these cases:
    - it changes into `done` or `error`, including being created in them;
    - it changes into `idle` from `working`, as D4 decided.

    An `idle` from `blocked` (for example, a declined permission prompt) does not raise **[Q6]**.
    - An `idle` from `done` keeps the cached raise of that `done`. If the Runtime never saw the
      `done`, the `idle` raises at its own change sequence.
    - An `idle` from `error` does not raise: the program has moved on.
    - Same-state re-reports never raise.
    - An `idle` raised from `working` covers Codex 0.163, which has no `done`. It also counts an
      interrupted turn as finished, which D4 accepted.
  - **Normalization.** Each record maps to one state, in this priority order:

    | State | Source |
    | --- | --- |
    | needs input | `blocked`, with its `kind`; or, while no OSC 7501 record exists, one of the four approved startup trust dialogs below (`kind = permission`) |
    | error | `error` whose raise is unseen |
    | finished | `done`, or a raised `idle`, whose raise is unseen |
    | working | `working`, with `progress` |
    | background | `done` or `idle` with counted background processes other than validated supported infrastructure (ORB-C15) |
    | idle | any other `idle`; or `done`/`error`/raised `idle` whose raise has been seen |
    | unavailable | an Agent popup with no records |

    While a terminal holds no OSC 7501 record (`count = 0`), is neither an idle
    default shell (`foreground = child`) nor an idle-only popup (`files`, `git`),
    Runtime probes `ORB-C17` visible text for exactly four startup folder-trust
    and add-directory dialogs and normalizes a match to `needs input` with
    `kind = permission`:

    1. Claude Code `--add-dir` (`Adding a new directory:`, choice `Yes, add it`
       with either `No, exit` and footer `Enter to confirm` … `Esc to cancel`,
       or `No, start without it` and footer `enter to confirm` … `esc to exit`,
       `app = "claude-code"`). In a pane too short for the dialog, Claude Code
       adds a line with `Adding: ` and the folder's absolute path under the
       footer, and that line stands in for the header;
    2. Claude Code folder-trust (`Quick safety check:`, choices
       `Yes, I trust this folder` and `No, exit`, footer `Enter to confirm` …
       `Esc to cancel`, `app = "claude-code"`);
    3. Codex folder-trust (`Trust this folder? Codex`, choices
       `Trust and continue` and `Back to Agent Command Center`, footer
       `enter continue` … `esc back`, `app = "codex"`); and
    4. Antigravity folder-trust (`Do you trust the contents of this project?`,
       choices `Yes, I trust this folder` and `No, exit`, footer
       `↑/↓ Navigate` … `enter Confirm`, `app = "antigravity"`).

    A dialog match requires the key-hint footer as the last non-empty,
    non-border line of the visible viewport, or directly above dialog 1's
    `Adding: ` line when that line is last, so editors and pagers (such as `hx`
    or `less`) showing the same text stay `attention = none`. Choices and footer
    alone never match. Nor does a pane so short that it shows only one choice,
    or a footer or an `Adding: ` line that wraps in a narrow pane. A match yields
    immediately without raising a `finished` when any OSC 7501 record arrives
    (`idle` included), when a later visible read no longer matches, or when a
    default shell regains foreground. Any later dialog kind requires its own
    contract approval.

    Background applies to a done or idle record when its terminal has counted
    background processes other than validated supported agent infrastructure.
    Runtime alone identifies infrastructure using the counted
    PID/start identities, the foreground identity and current executable,
    arguments and parent evidence. It excludes only the matching process itself.
    Any counted process without a validated infrastructure role, any incomplete
    observation, or a count at the saturation bound keeps background. Startup
    time and turn age do not identify infrastructure. When no such work remains,
    existing finish/idle, raise and seen rules apply unchanged.

    Supported infrastructure roles, observed on Linux with Codex 0.167.2 and
    ChatGPT's @oai/cua-repl 0.1.2, are:

    1. no-argument `bin/codex-code-mode-host` in the foreground Codex parent's
       standalone installation;
    2. the ChatGPT package's no-argument `resources/cua_node/bin/node_repl`
       directly parented by that Codex;
    3. that package's `resources/cua_node/bin/node` running exactly
       `resources/cua_node/lib/node_modules/@oai/cua-repl/bin/cua-repl.mjs`,
       directly parented by that Codex; and
    4. that wrapper's no-argument `node_repl` child from the same package and
       executable object as role 2.

    The provider parent need not lead the foreground group: Runtime validates
    its PID/start, full executable path
    `<prefix>/packages/standalone/releases/<release>-<target>/bin/codex`
    verified against that installation's on-disk `bin/codex`, its current
    executable object, and the supplied group leader identity. Its process group equals
    the supplied foreground leader PID. Matching only a name, basename or app
    field is insufficient. Each role also requires the
    executable/argument/package relationships and parent checks listed in
    items 1-4 above. No Claude Code
    process role is exempt.

  - **Seen.** Seen is keyed by (run, `id`, raise). A raise becomes seen when a
    Venus is attached, its native window is focused, and its exact terminal is
    the focused target (the selected pane of the shown session's active tab,
    or its shown popup) at one of these moments:
    - focus arrives on that terminal, including via `FocusAttention` to a
      terminal that already has focus, or when its session is shown with
      that terminal focused;
    - a new raise arrives while that terminal and its native window are focused;
    - a Venus attaches with that terminal focused and reports native window
      focus, or its native window gains focus with that terminal focused.

    Native window focus is the latest report from the current supervised
    Venus. Before its first report, after report-channel failure, or without
    an attached Venus, it is treated as unfocused. A replacement Venus starts
    with no focus report; it inherits no report from its predecessor.

    A focus action applies seen to the raise cached when the action was
    handled, and a poll in flight cannot undo it. Needs input is never cleared
    by viewing. A terminal in a hidden session is never the focused target,
    so focus never sees its raises until its session is shown and that exact
    terminal and its native window have focus.

    Newer work also sees a finish, with or without a Venus attached and in any session. When
    a `working` record in a terminal's reply changed later, by ORB-C15 change sequence, than
    the raise of a finished record of the same terminal, that raise is seen: it no longer
    shows, and it does not return when the work stops. An `idle` that keeps its `done`'s raise
    compares at that `done`. A finish raised after the work's last change still shows
    finished. An error and needs input are never seen this way.

    Background holds a raise: it neither sees nor clears it, and focus sees it as usual. When
    the count returns to 0, the record maps as before, so an unseen finish shows finished unless
    newer work saw it. Claude Code goes `working` when its background task ends, so its next
    `done` raises a fresh finish.
  - **Notification opportunities.** For each pane or popup, an error or
    finished raise produces exactly one opportunity when it first
    normalizes to error or finished after applying **Seen**. A
    background-held finish qualifies when the hold clears, if its raise
    is still unseen. Each entry of a record into `blocked`, keyed by run,
    `id` and change sequence, produces exactly one opportunity when Runtime
    first observes it, unless its terminal meets the native-focus
    conditions in **Seen**, in which case it is consumed quietly.
    Repeated reports, focus leaving and Venus reattaching do not replay
    an opportunity. Recovery takes the first good reply of an adopted
    Orbit run as a quiet baseline.
  - **Desktop notifications.** In full Eon on Linux, `[attention] notify = true`
    enables best-effort desktop delivery of these opportunities. With
    `[attention] notify_names = true`, Eon uses the session name, the tab's
    launch-directory name and the pane's pinned name or popup's configured
    label, with the corresponding ID wherever a name is unavailable. With
    `notify_names = false`, Eon uses location IDs. The notice carries
    only the attention state and these names or IDs. It carries no terminal
    content or terminal title, and none of the record's `app`, `name`,
    `title` or `msg`. Error and needs input carry the freedesktop hint
    `sound-name = "message-new-instant"`. Finished carries
    `suppress-sound = true`. The desktop controls actual playback. The
    notices take no focus and offer no actions. If the notice worker
    cannot start or is lost, the session bus connection fails, or D-Bus
    reports the notification service is absent, attention delivery pauses
    until the service name gains a new owner or a later detach notice succeeds.
    Failed or disabled delivery never delays terminals or replays an
    opportunity. Both settings default to true. Darwin and eonbase send
    no attention notices.
  - **Rollup.** A tab's rollup is the highest-priority state among its terminals, and a
    session's rollup the highest among all its terminals (EON-C33), which EONW v22 carries
    as `attention` on each `WorkspaceInfo`. A stale terminal counts with its last state, and
    its badge is dimmed.
  - **Sidebar visibility [Q3].** The Runtime keeps one value per window: `Open` (the default),
    `Closed`, or `Off` (when `[sidebar] enabled = false`).
    - The value lives in memory while the supervisor runs, so it survives detach and reattach.
      It resets to `Open` after a supervisor restart.
    - `ToggleSidebar` flips `Open` and `Closed`; the key toggles, so it cannot
      race a stale snapshot. `SetSidebar { open }` sets `Open` or `Closed`;
      commands that name a state set it. In `Off`, `SetSidebar { open: true }`
      and `ToggleSidebar` fail `unavailable`, and `SetSidebar { open: false }`
      changes nothing. These rules apply to workspace windows; eonbase keeps
      workspace actions `session-unavailable`, since it has no workspace snapshot.
  - **EONW v18 and v19** (amend EON-C10) add:
    - an optional `attention` on `Pane` and `Popup`, holding:
      - `state`: the *normalized* EON-C31 state of the terminal's most urgent record, one of
        needs input, error, finished, working, background, idle or unavailable. EONW v23
        adds background. Venus never normalizes, and seen is already folded into this state;
      - from that record: kind, progress, `app`, `title` and `msg`;
      - `name`, which EONW v19 adds: the terminal title from the same reply (ORB-C15), passed
        through unchanged, so rows can tell agents apart. Claude Code sets it to its session
        name (`--name` or `/rename`), else to its session title. It is empty when the terminal
        has none;
      - its `changed_at`, as wall-clock Unix milliseconds. The Runtime computes it once from its
        fixed change time, so the snapshot does not change as time passes, and Venus computes
        the age shown;
      - the stale flag;
      - the count of other records.

      For unavailable, only `state` is present.

      Its bounds are those of the ORB-C15 reply: `app` ≤ 32, `name` ≤ 64, `title` ≤ 96 and
      `msg` ≤ 256 bytes. A whole snapshot still fits the 2 MiB frame.
    - `attention_rollup` on `Tab`;
    - `sidebar` (`Open | Closed | Off`) on `Snapshot`;
    - `attention_queue` on `Snapshot`, which EONW v25 adds: the queue (see NextAttention and
      PreviousAttention) in its total order, across every session of the window, whichever
      session the snapshot projects. Each entry names the terminal's session ID, tab ID and
      target (the pane ID or popup instance that `FocusAttention` takes) and carries the
      terminal's attention as its pane or popup does, with state needs input, error or finished.
      The window's 256-terminal limit bounds it. Venus and the CLI never sort it. It is empty
      without a poller (eonbase);
    - the actions `ToggleSidebar`, `FocusAttention { tab, target }`, `NextAttention` and
      `PreviousAttention`;
    - **CLI JSON** (Q8, amended by `eon-agent-parity-a9g0.2`). It carries:
      - `attention` on panes and popups: `null` without attention, else an
        object with every key present: `state`; `app`, `name`, `title` and
        `message` (the record's `msg`), each null when empty; `kind`
        (`permission`, `question` or `auth`), null unless needs input;
        `progress` (0 to 100), null when unreported; `changed_at` in
        wall-clock Unix milliseconds; `stale`; and `others`, the count of
        other records. For unavailable, every key but `state` is null;
      - `attention_rollup` on tabs;
      - `sidebar`, `codex_quota` and `claude_quota` on the snapshot. A quota
        is null while Runtime holds no reading for it, else `state`
        (`fresh`, `stale`, `blocked` or `unknown`; Claude only `fresh` or
        `stale`), `observed_at` and `windows`, each window with
        `duration_minutes`, `remaining_percent`, `resets_at` (null when
        the provider gives none) and `scope` (null for an unscoped window,
        else its EON-C27 scope, such as `Fable`). Both times are wall-clock
        Unix milliseconds;
      - `codex_quota_failure` and `claude_quota_failure` on the snapshot (EONW
        v27): null unless the provider's last read failed (EON-C27), else
        `{"at", "reason"}`, with `at` in wall-clock Unix milliseconds and
        `reason` one of EON-C27's reasons;
      - The snapshot also carries `google_quota` and `google_quota_failure`.
        `google_quota` is null without retained active Google quota, else an object with
        `state` (`fresh` or `stale`), `observed_at` and `windows`. Every window carries
        `duration_minutes`, `remaining_percent`, `resets_at` (null when unavailable) and
        `scope` (the Google model group, always non-null). `google_quota_failure` is
        null without a last failed Google read, else `{"at", "reason"}` with EON-C27's
        failure meanings. Observation, reset and failure times in CLI JSON are wall-
        clock Unix milliseconds. Selection of chips never removes data from this
        projection. Human workspace output continues to omit quotas.
        Installed Google projection evidence is recorded under `eon-o9f3h.6`
        and EON-C27, including active unselected groups and bounded failure
        beside retained facts; unrelated attention proof gaps remain separate.
      - `attention_queue` on the snapshot: the same entries in the same order, each
        `{"session", "tab", "target", "attention"}`, with `attention` the object panes and
        popups carry;

      `title` and `message` are the reporting program's own text, within
      ORB-C15's bounds, passed through unchanged. Any program in an Eon
      terminal can read every terminal's `title` and `message` through
      `eon session --json`, as it already could over raw EONW; they are
      data, never instructions. This ends Q8's third deviation. The human
      projection carries `state`, `app` and `name` only. EON-C28 freezes
      these fields from 1.0.
  - **FocusAttention** is what sidebar rows send. It goes to the exact pane or popup under the
    covered-target rule. Rows do not use `FocusId`, because `FocusId` dismisses a shown popup.
    - Its target names the exact pane id, or the exact popup instance (the `expected_instance`
      used by `InvokePopup`).
    - A stale target is rejected as an EONW action rejection, with no fallback, as EON-C10
      target safety requires. Venus shows it as a VEN-C8 notice.
  - **NextAttention and PreviousAttention.**
    - **The queue** holds every terminal, of every session of the window, whose most urgent
      record is needs input, an unseen error, or finished. Its total order is:
      1. class: needs input, then error, then finished;
      2. the fixed change time, oldest first (for needs input, the time it entered `blocked`;
         otherwise the raise's time);
      3. session position in the window;
      4. tab position;
      5. terminal position.
    - **Across sessions.** A jump to a terminal in a hidden session shows that session
      (EON-C33), then focuses its target under the covered-target rule. `FocusAttention` names
      a tab of any session of the window. For a tab of the caller's session it acts as
      before. For a tab of another session it acts as a queue jump to that target: it shows
      that session, then focuses the target under the covered-target rule, and a stale
      target changes nothing. Unlike a queue jump, it resets the cursor, as other focus moves
      do.
    - **The cursor.** The Runtime keeps one cursor per window: the order key of the last jump
      target.
      - `NextAttention` goes to the first entry whose key is greater than the cursor, wrapping
        to the smallest key. `PreviousAttention` does the reverse.
      - The cursor advances even when the jump only selected a tab.
      - The cursor keeps working after its entry leaves the queue, so repeated presses walk
        every entry.
      - **Reset [Q7].** The cursor resets, so the next press starts at the front of the queue,
        in two cases:
        - focus moves by any other means;
        - an entry of a higher class than the cursor's appears, for example a needs input
          while the cursor sits on a finished entry.

        This keeps D9's rule that the most urgent work comes first.
    - Seen raises leave the queue.
    - On an empty queue, both actions are rejected with the EONW action failure `no-attention`,
      detail `No agent needs attention`. Focus, selection and the cursor are unchanged, and no
      Orbit state changes.
  - **Covered-target rule.** It applies to `FocusAttention` and both queue actions, for pane and
    popup targets alike. If the target's tab is showing a popup that is not the target:
    - a keep-alive popup is hidden (it survives), and then the target is focused or shown;
    - a transient popup (one whose dismissal stops its terminal, EON-C10), or a
      pending directory picker, is left alone. The action only selects the tab and never stops a
      terminal.
  - **Configuration.** `[sidebar] enabled = true` is the default. Setting it to `false` sets
    `sidebar` to `Off`:
    - Venus shows no sidebar;
    - Alt+Shift+H is unbound;
    - tab markers always show.
- **Important failures:**
  - **No attention.** Before its first good reply, a peer gives no attention. A terminal without
    records also gives none, except an Agent popup, which gives unavailable, including before its
    first good reply, and the four approved startup folder-trust and add-directory dialogs under
    Normalization, active only while no OSC 7501 record exists. After the first good reply,
    slowness only makes a peer stale; while a startup trust dialog is active, its staleness
    tracks the last successful `ReadVisible` reply independently of `ProgramStatus` replies.
    For every other state and condition, the poller never guesses a state: the four named
    startup trust dialogs while no OSC 7501 record exists are the sole exception.
  - **Failures stay contained.** A poll failure never blocks Inspect or actions. It delays Stop
    by at most Orbit's answer time for one in-flight request (see Polling).
  - **Removed targets.** A removed pane or popup's records disappear with it.
  - **Restarts.**
    - A supervisor restart or recovery loses the seen bits and visibility, so `done` and `error`
      records reappear unseen. This is accepted for 1.0.
    - A provider that restarts in the same pane replaces its records with new reports.
  - **Leftover idle records.** An agent killed by SIGKILL in a shell pane can leave an `idle`
    record, which shows as an idle row until the run ends or the record is replaced. The spec
    allows dropping `idle` on exit, but keeping it lets a finish raise. This is accepted for 1.0.
    If that shell then runs jobs of its own in the background, such as `sleep 100 &`, they count
    as background processes (ORB-C15), so the row shows background until they end.
  - **Finishes that vanish with their record.** An unseen finish disappears with its record in
    these cases:
    - Claude Code clears its records on exit, and Codex clears its record on exit, on suspend,
      and when it hands the terminal to another program such as an editor;
    - in the Agent popup the agent is the PTY child, so its exit ends the Orbit run, and its
      `done` and `error` records end with the run, even though the spec says they survive
      process exit;
    - the ProgramStatus reply holds 6 records at their bounds (with the process
      identities and foreground identity at their bounds), more when they or
      that metadata are shorter, and as few as 3 when a terminal holds many,
      so a terminal with as many `blocked`, `error` or `done` records as fit
      (Claude subagents, for example) can crowd out a raised `idle` from the
      reply. That finish never shows.

    All three are accepted for 1.0. In the first two the user is usually interacting with that
    terminal; the third needs an unusual number of records.
  - **A cycle between two polls.** A record that goes `working`, `done` and `idle` between two
    polls arrives as an `idle` from `done` and keeps the cached `done`'s raise. So the finish
    of that cycle does not show when the cached raise was already seen, or when a `working`
    record changed after the cached `done`. Polls at 2 Hz make this rare. This is accepted
    for 1.0.
  - **Background-work observation limits.** Work that leaves the process tree
    (a double fork, or Claude Code's Move to background and exit) or runs no
    process (ScheduleWakeup and cron waits) is not counted. Three supported
    REPL/CUA roles rely on the observed ChatGPT package layout; they do not
    establish helper recognition for arbitrary Codex installations. Unknown stdio
    MCP servers, other provider/helper package layouts and deleted or replaced
    executable objects remain background when counted. An in-place ChatGPT
    update can therefore restore the dots until the agent restarts.
    Work carried out inside an exempt process itself, such as a server listening
    inside `node_repl` without a separate child, does not keep background.
    Helper recognition is not implemented on Darwin: a positive raw count continues to mask
    done/idle there. Foreground working, blocked and error precedence remains
    unchanged. These helper-recognition limits await separate evidence and
    follow-up scope: `eon-0blzi` owns explicit agent-reported helper/work provenance;
    `eon-prlw4` owns Darwin helper recognition.
  - **Window focus.** Attachment alone does not make a raise seen. A selected
    terminal's raise stays unseen while its native window is unfocused or
    native focus is unknown. Focus reports are observations, not a request to
    activate the window; desktop focus and terminal input never change as a
    result of an attention update.
  - **Detached windows.** While no Venus is attached, only newer work makes a raise seen. The
    supervisor knows this because it holds the control stream (VEN-C14).
  - **Older generations.** The new `eon` treats a still-running EONW 17 generation as
    incompatible, exactly as it has since eon-igae.12.4. Nothing changes here.
    `eon-agent-sidebar-yx8.7`'s rollout follows igae.12.4's precedent.
  - **No side effects.** Status changes never change focus, open the sidebar, raise the window or
    send terminal input.
- **Owner:**
  - **Eon Runtime** owns the poller, raise, normalization, seen, rollup,
    the queue and cursor, sidebar visibility, notification opportunities
    and delivery policy, and `[sidebar]` and `[attention]` configuration.
  - **Orbit** owns the records, their neutral facts and the terminal title.
  - **Venus** owns presentation and hiding for width (VEN-C30).
- **Consumes:** ORB-C15, ORB-C17 (`ReadVisible`, solely for the four approved
  startup trust dialogs), ORB-C13 generation 8, EON-C8 topology and, on
  Linux, its notice worker and the freedesktop Notifications service.
  EON-C10 carries requests and responses over current EONW. EON-C39 exposes
  a stream of attention state changes.
- **Boundary:**
  - no hooks and no edits to agent configuration;
  - no transcript or provider-state parsing, and no screen parsing except the
    four approved startup folder-trust and add-directory dialogs under
    Normalization (any later dialog kind requires its own contract approval);
    Runtime recognizes only the process roles and four startup trust dialogs
    listed above and passes OSC 7501 `app` and `name` through unchanged,
    setting `app` (`claude-code`, `codex`, or `antigravity`) and fixed
    `title`/`msg` labels on synthetic records for those four dialogs; Venus
    maps `app` for display (VEN-C30);
  - desktop notifications and sound follow the policy above. It includes
    no per-state switches, notice actions, click-to-jump or sound picker;
  - no agent launching, orchestration or worktrees;
  - agents under tmux report nothing; this is documented.
- **Proof:** `eon-agent-sidebar-yx8.9`
  - **Environment:** Automated tier at the commits below; isolated installed
    dogfood on x86_64 Linux of edge `c8c62cb63938b145b13cfa4fe161ea5689807652`,
    installed `eon` profile
    `/nix/store/m5mzxy8cikz3f6y7k0ldgf7qxmc64bji-eon-0.1.1` (EONW 19),
    private headless Sway 1.12 at 1280x720, with Claude Code 2.1.303,
    Codex 0.164.0 and Claude Code 2.1.293.
  - **Evidence:**
    - **Automated:** the Runtime tests that `e87b9f8`
      (`eon-agent-sidebar-yx8.6`) added in
      `runtime/crates/eon-runtime/src/attention.rs`, whose bead records their
      `nix develop` run, among them
      `identity_fixes_change_times_and_discards_older_replies_until_a_new_run`,
      `stale_results_keep_their_state_and_only_agent_popups_start_unavailable`,
      `seen_needs_an_attached_venus_and_the_exact_focused_terminal` and
      `the_queue_walks_its_total_order_and_its_cursor_resets` and
      `raises_follow_the_changes_eon_c31_names`, which alone covers Q6 (an
      `idle` from `blocked` does not raise).
      `attention_focus_hides_keep_alive_popups_and_never_stops_a_transient_one`
      in `runtime/crates/eon-runtime/src/workspace.rs`, added by `4b150d5`
      (`eon-agent-sidebar-yx8.7`, whose `nix develop -c eon-test` run its bead
      records), covers a transient popup over the target, which the installed
      run did not use.
      `[sidebar] enabled = false` was observed installed under
      `eon-agent-sidebar-yx8.8` (VEN-C30).
    - **Installed:** states come from `eon workspace` dumps, the stale row from
      captures, focus from Sway tree samples and liveness from process lists.
      - A real Claude Code and a real Codex each went from working to needs
        input to finished. Both finishes stayed unseen until visited.
      - After its first finish, Claude's own dialog read needs input.
      - A pane whose program never reports had no attention (`null`).
      - A burst of working, blocked, working and done sent back to back
        showed only finished.
      - A record cleared and reported again after its finish was seen showed
        finished again.
      - An Agent popup running Claude Code 2.1.293 read unavailable.
      - Stale. 5 s after its Orbit host was stopped:
        - the terminal's row was dimmed with "status stale" and kept its last
          state, needs input;
        - Alt+G still jumped to it;
        - it recovered when the host resumed.

        The 3 s threshold itself is covered only by the automated tests.
      - Alt+G from a quiet tab:
        - It visited needs input, then the three finishes oldest first across
          three tabs, then wrapped.
        - Each visited finish became idle.
        - On an empty queue, Alt+G and Alt+Shift+G changed nothing.
        - With a keep-alive Agent popup covering the target, the popup was
          hidden and kept running, and the target pane stayed the tab's
          selected pane.
      - Alt+Shift+H toggled `Open` and `Closed`.
      - No side effects. While a foot window held desktop focus on another
        Sway workspace, Claude, Codex and the fixtures changed attention.
        Every focus sample stayed on foot, and none showed an urgent window.
        Later, with the sidebar closed, a new needs input left the sidebar
        closed, the active tab unchanged and desktop focus on Eon.
      - At the last process check every terminal, agent and popup was still
        running, and the later tab-6 pane read `live=true`.
      - `eon workspace --json` carried only `state`, `app` and `name`.
  - **Amendment** (`eon-eon-attention-working-hides-finish-7df0`, newer work sees a finish):
    the commit that carries this record is its revision.
    - **Automated:** `newer_work_sees_an_older_finish_but_never_an_error` in
      `runtime/crates/eon-runtime/src/attention.rs`, on the record shapes Claude Code 2.1.303
      was observed to report, within `nix develop -c eon-test -p eon-runtime` (126 passed,
      1 ignored). It fails when an `idle` that keeps its `done`'s raise compares at its own
      change.
    - **Installed:** private headless Sway 1.12 (pixman, 1600x900) on x86_64 Linux. The
      candidate `/nix/store/wvsqcg8q7z2w3kn5xr57wspyzslrrpz9-eon-0.1.5`, built from this
      commit's tree before this record was added, was run against the earlier profile build
      `/nix/store/77w9f35fj1p8a9hz89j5wdcbii2b8bhc-eon-0.1.5`. A tab-1 pane reported a
      session record `working`, then `done`, then a subagent record `working` under its own
      `id`, then that id's clear, while tab 2 held focus. `eon workspace --json` read
      `finished`, `working`, then `idle` on the candidate, and `finished` throughout on the
      earlier build. The candidate's capture showed the spinner row with `+1` without a
      click.
  - **Amendment** (`eon-agent-background-work-yte0`, waiting on background work): the Runtime
    tests that `eon-agent-background-work-yte0.2` recorded, and the installed observation of
    `eon-agent-background-work-yte0.3`, whose commit carries this record.
    - **Installed:** private headless Sway 1.12 (pixman, 1600x900) on x86_64 Linux, the
      candidate `/nix/store/4pw8bqg1vrdafkr2mpa90mssmcdaqk9b-eon-0.1.6`, built from this
      commit's tree on edge `8c42c73` before this record was added. In tab 1, Claude Code
      2.1.303 ran a background `sleep 25` and reported `done` while it ran; tab 2 held focus.
      `eon workspace --json` read `background` for tab 1's pane in every sample for 14 s,
      then `finished` once the sleep ended, without a visit. A capture between the two
      samples showed the working badge while Claude Code reported the ended task, and the
      finish raised after it stayed unseen.
  - **Amendment** (`eon-agent-parity-a9g0.2`, the full record and quotas in CLI JSON): the
    commit that carries this record is its revision.
    - **Automated:**
      `cli_json_carries_the_full_attention_record_and_quotas_but_human_output_does_not` in
      `runtime/crates/eon-runtime/src/workspace.rs`, within `nix develop -c eon-test -p
      eon-runtime` (136 passed, 1 ignored) on x86_64 Linux. It fails on the earlier
      three-field projection.
  - **Amendment** (`eon-ngwf.1`, the queue in order over EONW v25 and in CLI JSON): the
    commit that carries this record is its revision.
    - **Automated:** `the_snapshot_carries_the_queue_in_its_total_order_across_workspaces` in
      `runtime/crates/eon-runtime/src/attention.rs` (needs input, error and finished terminals
      across two workspaces, the same queue from either workspace's snapshot, and Alt+G
      walking it), the extended
      `cli_json_carries_the_full_attention_record_and_quotas_but_human_output_does_not` in
      `runtime/crates/eon-runtime/src/workspace.rs`, and
      `attention_queue_round_trips_and_rejects_invalid_entries_on_both_sides` and
      `attention_queue_keeps_its_wire_bytes` in
      `runtime/crates/eon-workspace-protocol/src/v25.rs`, within `nix develop -c eon-test`
      (590 passed, 57 ignored) on x86_64 Linux. The first three fail without the queue, and
      the golden fails when the entry field order changes.
  - **Amendment** (`eon-2kvr`, Seen needs native window focus): the commit that carries
    this record is its revision.
    - **Automated:** in `runtime/crates/eon-runtime/src/supervisor.rs`,
      `selected_raise_waits_for_native_window_focus` (a real Orbit agent's finish in the
      selected pane stays queued without a focus report, through Inspect, the EON-C39
      projection and `FocusAttention`, and is seen on a focus report) and
      `replacement_venus_does_not_inherit_focus`, both failing on the attachment-only
      gate, and `native_focus_frames_are_partial_bounded_and_fail_closed`; in
      `runtime/crates/eon-runtime/src/platform.rs`,
      `read_available_does_not_change_socket_mode`. They ran within `nix develop -c
      eon-test -p eon-runtime -p yazelix-venus -p eon -p eon-workspace-protocol`
      on x86_64 Linux; reverting any one Seen gate to attachment fails
      the first.
    - **Installed:** private headless Sway 1.12 (pixman, 1280x720, `no_focus [all]`) on
      x86_64 Linux with its own HOME, runtime directories and session bus, the
      candidate `/nix/store/lxdflqv9p2p96m9h4cas1sd7l28mih57-eon-0.1.18` and
      `/nix/store/fp9rk0lg3vk2hc77mh8h8mlbgfv24yzf-eonbase-0.1.18`, built from
      this commit's tree before this record was added. A FIFO-driven OSC 7501
      fixture ran in the probe window's p1; a second window from `eon window new`
      took focus by `swaymsg`, each move checked in the Sway tree. 24 of 24 checks
      passed (`eon-2kvr` proof record 02). With the sink focused, a finish and an
      error in p1 stayed queued, also after Inspect and `eon focus p1`, and Sway
      focus did not move; native focus on the probe window made each idle and
      emptied the queue. Needs input stayed queued in the focused window. A finish
      raised while the window was detached stayed queued after `eon attach` until
      the reattached window had focus.
- **Open proof:** A reply with a lower update sequence for the same run
  cannot be produced by an emitter, so only the automated test covers its
  discard. The `eon-agent-parity-a9g0.2` amendment awaits one installed
  `eon session --json` observation after landing. So does the `eon-ngwf.1`
  amendment, with agents needing attention in two workspaces. The `eon-2kvr`
  amendment is not proved on Darwin.

## EON-C32 — Eon Bar items and order

- **Status:** Partially proved on x86_64 Linux Wayland.
  Amended on 2026-10-31 (approved by Lucca, relayed by eon-overseer) by `eon-hjtns`: the CPU and RAM load
  levels.
  Amended on 2026-10-31 (approved by Lucca, relayed by eon-overseer) by `eon-d7itl`: the disk widget.
  Amended on 2026-10-31 (approved by Lucca, relayed by eon-overseer) by `eon-wc119`: a leftover `show_version` loads as
  an alias.
  Amended on 2026-10-31 (approved by Lucca, "ok" to options A and E, recorded on the bead) by `eon-0oh9v`: the CPU label colours by the use it
  shows, and its hover gives the average.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-369s`: the Eon icon leads the Eon Bar,
  and the version label sits between Shortcuts and Close.
  Amended on 2026-11-06 (approved by Lucca, "B", relayed by eon-overseer) by `eon-e3a1z.1`: the version
  label moves to the bottom hints bar's right end.
  Amended on 2026-11-06 (approved by Lucca, "lets do it", relayed by eon-overseer) by `eon-e3a1z.2`: the clock moves
  to the bottom hints bar's left end.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): `eon session --json`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-7cf0y.6`: the leading icon opens the Window menu; proved with an
  isolated installed x86_64 Linux Wayland candidate on 2026-11-07.
  Amended on 2026-11-07 (pre-approved by Lucca) by `eon-cpu-tooltip-detail-6mnd1`: the CPU temperature threshold keys. The
  default warning level was observed on x86_64 Linux with
  `/nix/store/15bzkmhq6c5d28p9waj79f76sxg6w0s2-eon-0.1.21` at `8754407`, when
  it still coloured the whole chip. Changed thresholds and the critical level
  remain unproved.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-chip-grade-60-21mnn`: common notice, warning and critical percentage
  levels for CPU, RAM and disk.
  Amended on 2026-11-13 (under Lucca's approved eon-w31ps decision) by `eon-o9f3h.3`: exact Google selectors and lossless launch arguments.
  Amended on 2026-11-13 (approved by eon-overseer under Lucca's standing rule) by `eon-wuau8.8`: the configured grades colour the capsule outline. It landed
  in `c1b89205`. Its installed appearance is unproved: no package is recorded
  for render source `f1e37f1a0107a1326e5fc68fe34f3b927371536b`.
  The same render source passed the two-run local Tier 2 render gate
  on 2026-11-14 (`eon-wuau8.8` proof).
  Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation, child bead comment at 04:24 UTC) by `eon-gpu-widget-eon-bar-ri16.1`: NVIDIA
  `gpu` and active-gated shared query cadence. The 09:28 UTC
  overseer decision makes GPU opt-in pending power proof (`eon-9wewk`). The 04:26 UTC
  INBOX relay adds `gpu_interval_seconds` for NVIDIA's driver-specific idle
  timer. **GPU amendment proof pending; existing proof does not cover it.**
  Amended on 2026-11-14 (Lucca via eon-desk: "A is too noisy", then "C" (2026-11-14); amendment text approved by eon-overseer under Lucca's standing delegation) by `eon-wuau8.9`. Grades colour a right-aligned dot; the neutral capsule
  outline turns red only at critical. It landed in `701af557`. Its installed
  appearance is unproved: `eon-wuau8.9` reports 1x and 2x captures on 2026-11-14
  but records no package for render source
  `a967a13555383e110b3a1fc7c78ae3a6065d63b1`.
  The same source completed four balanced parent/candidate render-completion
  pairs. Variable ordinary-time load limits timing conclusions; the historical
  r1 absolute gate was waived by eon-overseer (`eon-4porr`), not passed here.
  Amended on 2026-12-01 (approved by eon-desk, item 20) by `eon-28737`: NVIDIA cooldown scope.
  Amended on 2026-12-06 (approved by Lucca under `eon-57jc3`) by `eon-57jc3.1`: the leftover `show_version` alias is removed.
  Amended on 2026-12-11 (approved under the owner's delegation) by `eon-w958v`: a disk_path containing NUL fails at configuration load.
- **Consumer:** Full-Eon session users.
- **Trigger:** A full-Eon window opens, reopens, or accepts an EON-C11 reload.
- **Result:** `[bar] widgets` is an ordered list of unique names from
  `codex_quota_5h`, `codex_quota_7d`,
  `claude_quota_5h`, `claude_quota_7d`, `claude_quota_scoped`, `cpu`, `ram`,
  `disk`, `gpu`, `clock` and `version`. `_5h` and `_7d` select only unscoped five-hour and seven-day
  windows, and `claude_quota_scoped` selects every model-scoped Claude window.
  The list also accepts `google_quota:<scope>:5h` and
  `google_quota:<scope>:7d`. Prefix and final suffix are literal; scope is
  exact, nonempty, control-free and at most 32 UTF-8 bytes. Split at the
  final colon, preserving commas, colons, case and whitespace in scope.
  Each selector identifies only that scope/duration in its list position.
  A valid selector whose scope is not currently reported shows nothing and
  still enables Google collection.
  No Google selectors are defaulted; bare `google_quota` is not a widget.
  Unknown or malformed names warn and are ignored. Google collection follows
  EON-C27; chip presentation is documented in `venus/docs/PRESENTATION.md`.
  The Eon Bar shows the listed widgets left to right in that order, between the
  drag region and Shortcuts, except `clock` and `version`, which sit at the left
  and right ends of the bottom shortcut hints while they show, whatever their
  places in the list. The
  quota widgets select Codex and Claude windows (EON-C27), `cpu`
  and `ram` the whole-machine CPU and memory use labels, `disk` the used
  percentage of the filesystem holding the configured path, `gpu` GPU
  utilization sampled by Venus, `clock` the local
  24-hour clock, and `version` the read-only `EON` label of the supervisor
  serving the window, with an optional stage glyph before its version:
  `α` for alpha, `β` for beta, and no glyph for stable. The Eon icon at the bar's leading
  edge is not a widget: whatever the list, it shows when Eon has one and the
  bar has room for it (VEN-C21). A widget left out doesn't show, and
  `widgets = []` leaves only the icon, tabs and controls. Omitting the
  key shows the ten default widgets in the order documented in
  [Configuration](CONFIGURATION.md). A listed widget without data still shows
  nothing, as [Eon Bar](../venus/docs/PRESENTATION.md#eon-bar) describes for
  each widget. Narrow windows keep the fixed hiding priority it gives, whatever
  the order. For each of `cpu`, `ram` and `disk`, `<chip>_notice_percent`,
  `<chip>_warning_percent` and `<chip>_critical_percent` set the whole displayed
  use percentage from which its right-aligned level dot turns yellow, orange and red, respectively; the otherwise
  neutral capsule outline also turns red at the critical level
  (defaults 60, 75 and 90 for all three). Percentages are whole numbers from 1
  through 100, with notice not above warning and warning not above critical;
  equal levels skip the lower colour. Omitted levels start at their defaults
  and adjust only as needed around explicit levels: an omitted warning is
  raised to an explicit notice or lowered to an explicit critical when needed,
  an omitted notice is the lower of its default and the resolved warning, and
  an omitted critical is the higher of its default and the resolved warning.
  Explicitly inverted levels fail. CPU levels compare the use shown over the
  last 2 seconds. `cpu_average_seconds` sets the window of the average CPU use
  that hover and accessibility also give (default 30; 2 through 600 seconds).
  `cpu_temperature_warning_celsius` and `cpu_temperature_critical_celsius` set
  the CPU temperature from which the CPU chip's level dot turns orange and red,
  with a red capsule outline at critical (defaults 85 and 95 °C). Both are whole degrees Celsius from 30 through 120, and the
  critical level is not below the warning level. Temperature is available only
  on Linux with a supported CPU sensor; unavailable temperature does not
  contribute a grade. The stronger utilization or temperature colour wins. `disk_path`
  (default `~`) names the path whose filesystem `disk` measures: `~` or a path
  starting with `~/` under HOME, or an absolute path. These settings apply when
  a window opens or reopens, like the list.
  `[bar] gpu_interval_seconds` sets the minimum time between NVIDIA GPU
  queries across all NVIDIA devices and Eon windows that share an
  `XDG_RUNTIME_DIR` (5 through 3600 whole seconds). Each runtime directory
  rotates one device per interval. GPU stays opt-in and does not join
  the default list until power validation (`eon-9wewk`). The default is documented in
  [Configuration](CONFIGURATION.md). A larger readable kernel autosuspend
  delay extends this interval, with a one-second margin. These settings apply
  when a window opens, reopens or accepts a reload.
- **Important failures:** A repeated known name, a non-string entry, a
  value that is not a list, a GPU query interval that is not a whole number
  from 5 through 3600, a load level that is not a whole number in its
  range, explicitly inverted percentage levels, a critical temperature below
  its warning level, a `disk_path` containing NUL, or a `disk_path` other than
  `~`, a path starting with `~/` or an absolute path fails through the existing
  startup and replacement handling, preserving live terminals.
- **Owner:** Eon owns the settings, their names and defaults. Runtime parses
  and validates them and passes individual recognized names to Venus as
  separate launch arguments, preserving scope text and explicit empty lists
  ([internal inputs](../venus/docs/LAUNCH.md#workspace-mode)),
  with `--eon-release-stage` beside `--eon-version` only when `version` is
  listed, the Eon icon's path
  (`--eon-icon`) whenever Eon has one, the RAM levels only when
  `ram` is listed, the CPU levels only when `cpu` is listed, and the disk
  levels and resolved path only when `disk` is listed. Venus owns placement,
  fitting, colour, hover and accessibility.
  Venus owns GPU discovery, identity, sampling, validity, aggregation and
  shared query throttling. Runtime resolves and forwards the configured
  interval; it does not sample GPUs.
- **Boundary:** No configurable hiding priority, live reload, settings UI,
  EONW change or platform expansion. Runtime reads a provider while at least
  one of its quota widgets is listed (EON-C27). Selection affects only
  presentation and its logo-room reservation; `eon session --json` retains
  every reported window.
  Venus queries a GPU only when the kernel reports it runtime-active, and
  spaces queries beyond its idle-suspend delay so its own queries cannot keep
  it awake. A GPU that suspends between that check and the query may wake once
  for one idle delay. GPU reading CLI/JSON parity is tracked by
  `eon-agent-parity-a9g0.12`; this amendment adds no EONW change or CLI command.
- **Selector/transport evidence (`eon-o9f3h.3`):** Runtime
  `google_quota_selector_boundaries`,
  `configuration_corpus_loads_from_the_migration_floor`,
  `bar_launch_preserves_each_selector_and_explicit_empty`,
  `version_badge_uses_supervising_product_and_visibility_at_each_launch`,
  `google_only_widgets_start_no_existing_provider_workers`; Venus
  `google_quota_selector_boundaries`, `bar_items_are_an_ordered_workspace_choice`,
  `repeated_bar_items_and_explicit_empty_are_distinct_from_omission`,
  `quota_window_widgets_filter_order_and_reserve_only_selected_windows`;
  Eon `bare_eon_attaches_only_to_the_live_current_generation`.
  These checks cover configuration and argv, not Google collection or chips.
- **Google installed evidence:** `eon-o9f3h.6`, on the exact x86_64 Linux
  Wayland/Nix candidate named in EON-C27: selected real-source chips follow
  the configured order while unselected groups remain in `eon session --json`.
  Retained-source fixture observations cover whole-chip hiding in a narrow bar
  and removal of every selector through `eon window reload default`, stopping
  reads without erasing retained disk facts. This adds no default Google
  selector or proof for unrelated bar amendments.
- **Proof:** the slices below. Each names its landing commit, the package it was
  observed on, the tree of that package and the suites that ran.
  - **Environment:** x86_64 Linux. Automated: `eon-test` in the Nix development
    shell. Installed: isolated installed observations on a private headless Sway
    with the pixman renderer.
    - Order and refusals, `eon-igae.14.2` (`ddc6c446`):
      `/nix/store/g095qk196iilmbhk0wwcy3bp1pmhc50b-eon-0.1.1`, code tree
      `24790fbe`. Runtime and Eon suites on that tree.
    - CPU and RAM load levels, `eon-hjtns` (`cac461ca`):
      `/nix/store/ynshygzdvb558k40swmmjl48lxnj1hl2-eon-0.1.9`, tree
      `5805c35eef39fa5f2ea40db4ef1e539786478b0d`. Venus, Runtime and Eon suites
      on that tree.
    - CPU colour by the shown use, `eon-0oh9v` (`a75e6402`):
      `/nix/store/4jjjq4kii24hi9shswr3pjvbhyy0s1r1-eon-0.1.9`, tree
      `60f78cfc7a9fcf3afc3e2cfba7f8aca0941808ed`, before the rebase that landed.
      Whole workspace on that tree and on the rebased tree
      `aadaee977d5545a42e23a213b6cb9aa8a9437250`.
    - Disk, `eon-d7itl` (`7516e8e2`):
      `/nix/store/jid805m5say08hicm0k6b08vwndg6nsn-eon-0.1.9`, tree
      `2c0d29dc5338cb887f70a1a2d1a6e40f637ed74f`. Venus, Runtime and Eon suites
      on that tree.
    - Eon icon, `eon-369s` (`ea8b5580`):
      `/nix/store/md46ngv8x41a05i964brb2mkdmj5v4mg-eon-0.1.14`, tree
      `370b0f65e982183098d5a1ff933763b294f87764`. Runtime suite on that tree.
      Venus and Eon suites on the earlier tree
      `f8b2933a0ba89ddaf946c1a8032f8bcb985ea603`.
    - Version in the hints bar, `eon-e3a1z.1` (`787feb88`):
      `/nix/store/il5kajf68lamb4cd6d6ydw7c38z8qwh0-eon-0.1.18`, tree
      `5cfd8deffbae329f0af4324dc3629a4e01cfb800`. Venus and Eon suites on that
      tree. Venus suite again on `5f893f39e95c5014fa9bd100d7f32ee9de2e8568`
      after a test-only fix.
    - Clock in the hints bar, `eon-e3a1z.2` (`987a0f60`):
      `/nix/store/fj5xwc6pvxibhm2zx6v8jrniqyy9a432-eon-0.1.18`, tree
      `0187a74ab07adc6431f105efff7f8dc0542c0501`, before its review fixes.
      Venus, Runtime and Eon suites on the fixed tree
      `b60e95996147bad65f26aa43d2cb8b87c9c3c661`.
    - Window menu, `eon-7cf0y.6` (`d82e3b79`):
      `/nix/store/ip5jlsns19k3awxkwdbbkbyb58ks31mr-eon-0.1.21`, tree
      `b187f2273f0801bc212c8a5a02716488c6eebf3c`, before its last review fixes.
      Whole workspace on that tree. Venus suite on the fixed tree
      `8d0999015c0b2976165efa953fc090a44e0b6faa`.
  - **Evidence:** `version_badge_uses_supervising_product_and_visibility_at_each_launch`
    and `invalid_presentation_configuration_precedes_supervisor_generation_and_children`;
    the installed observation recorded in `eon-igae.14.2`: a reordered list
    without `cpu` on window open, a leftover `show_version` refused on reattach
    (before `eon-wc119`) with live terminals kept, and the corrected list on
    the next reattach. For the load levels, the same launch test extended to
    the levels and their failures, Venus's
    `load_levels_are_a_bounded_workspace_choice`, and the isolated installed
    observation recorded in `eon-hjtns`. For the disk widget,
    the same launch test extended to the disk levels, the disk path's expansion
    and its failures, `disk_path_expands_home_and_keeps_absolute_paths`, the
    default launch in `bare_eon_attaches_only_to_the_live_current_generation`,
    Venus's `load_levels_are_a_bounded_workspace_choice` and
    `bar_items_are_an_ordered_workspace_choice` extended to the disk inputs,
    `disk_chip_shows_filesystem_use_and_colours_only_when_filling_up`, the
    `disk_use_*` reading tests,
    `readings_yield_after_the_clock_and_have_no_actions` extended to the disk
    chip's hiding order and accessible node, and the isolated installed
    observation recorded in `eon-d7itl`. For the CPU
    colour by the shown use, `cpu_and_ram_chips_colour_under_load_and_say_so`,
    `a_failed_cpu_reading_restarts_the_average_window`, and the isolated
    installed observation recorded in `eon-0oh9v`. For the Eon icon, the
    extended `version_badge_uses_supervising_product_and_visibility_at_each_launch`
    and `bare_eon_attaches_only_to_the_live_current_generation`, Venus's
    `eon_icon_is_a_workspace_only_absolute_path`, and the isolated installed
    observation recorded in `eon-369s`. For the version in the hints bar,
    Venus's `shortcuts_and_close_end_the_bar_one_edge_from_the_corner`,
    `footer_centres_full_name_keycaps_and_keeps_the_version_clear`,
    `version_label_sits_after_the_hints_and_has_no_actions` and
    `eon_orders_and_omits_bar_items`, and the isolated installed observation
    recorded in `eon-e3a1z.1`. For the clock in the hints bar, Venus's
    `footer_centres_full_name_keycaps_and_keeps_the_version_clear`,
    `local_clock_leads_the_bottom_bar_and_has_no_actions`,
    `readings_yield_disk_first_and_have_no_actions` and
    `eon_orders_and_omits_bar_items`, and the isolated installed observation
    recorded in `eon-e3a1z.2`. For the Window menu, Venus's
    `eon_icon_opens_window_controls_without_hints_or_sidebar` and
    `window_menu_projects_summary_and_clips_actions_to_its_scroll_area`, and
    the isolated installed pointer, keyboard, AT-SPI, Quit and Detach
    observation recorded in `eon-7cf0y.6`.
  - **Current source checks:** `google_quota_selector_boundaries` exercises
    the shared selector bounds. `readings_yield_gpu_first_and_have_no_actions`
    covers GPU-first read-only readings.
  - **Common use grades (`eon-chip-grade-60-21mnn`):**
    `cpu_ram_and_disk_share_three_inclusive_use_levels` checks all three chips
    at 59/60/74/75/89/90; configuration and launch tests cover all tiers,
    ordering and equal levels, and `cpu_keeps_the_stronger_use_or_temperature_grade`
    checks thermal precedence. The whole workspace, changed-crate formatting
    and clippy passed. Eight isolated installed captures at 1280x720 showed
    neutral, yellow, orange and red on every chip over dark and light terminal
    backgrounds, using configured levels to select each grade. Installed
    defaults confirmed 60/75/90 and the unchanged 85/95 °C thermal levels.
    The captures ran `/nix/store/xy0j6nk17rcasvkn4dmfd0abdgrqx466-eon-0.1.21`,
    built from tree `e3acbf1141702f2ba53fa257cb5d80906751e3b6` before the review
    fixes. The whole workspace passed on that tree and on the fixed tree
    `867560bc44bc9f6fc1113cbf7aecba0f61079c3a`, landed in `ae378955`. The review
    and landing record is in
    the bead.
- **Open proof:** Installed proof of changed CPU temperature thresholds, of the
  critical temperature level and of the GPU amendment (`eon-bvcru`), and, on a
  recorded package, of the grade dot and critical-only red outline
  (`eon-igae.7.4.1`).

## EON-C33 — Several sessions in one window

- Amended on 2026-11-12 (approved by eon-overseer under Lucca's standing rule) by `eon-agent-parity-a9g0.1.4`: session IDs cannot retarget after
  supervisor recovery; EON-C15 owns the allocation ranges.

- **Status:** Partially proved on x86_64 Linux Wayland. Approved by Lucca on 2026-10-22
  (`eon-workspace-switching-shn4.1`, shape D of `eon-n77e`). The children of
  `eon-workspace-switching-shn4` implement it. Each child folds its part into
  the contract it amends: EON-C8 the final-close and emptying rules, EON-C10
  the workspace requests, targeting and exit statuses, EON-C11 attach, EON-C23
  the workspaces a window holds, EON-C28 the `eon workspaces --json` fields,
  EON-C31 focus, the queue and the rollup, VEN-C8 the shown workspace, and
  VEN-C21 the label. `eon-workspace-switching-shn4.7` implements the Eon Bar
  label and the workspace-worded final-close prompt in Venus and the CLI.
  `eon-workspace-switching-shn4.8` implements attention across workspaces,
  the picker's order and needs-input marker, and the label's badge on EONW
  v22.
  Amended on 2026-10-29 (approved by Lucca, relayed by eon-overseer) by `eon-ngwf.2`: `FocusAttention` across workspaces.
  Amended on 2026-11-04 (approved by Lucca) by `eon-p7omw`: Ctrl+X in the
  picker closes the highlighted workspace.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing rule) by `eon-vhhon`: the picker's own key confirms the highlighted row.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing rule) by `eon-hbpkq`: Alt+Shift+1..9 and Alt+Shift+0 show the workspace at
  list position N.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3): workspace and window close follow `eon
  window stop`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): session IDs `sN`, `[session] number_keys`,
  `[popups.sessions]`, `ambiguous-session` and `session-limit`; the final close
  says it closes the session.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): `eon session ls` and `eon session
  new|switch|rename|close`, SESSION, the Commands entries say session.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): the heading names sessions, and its prose says session
  for the product concept.
  Amended on 2026-11-08 (quoted direction approved by Lucca, "2 we fix and push", relayed by eon-overseer) by `eon-remote-workspaces-52i4.5`:
  Close, natural terminal exit and empty-session pruning remove only current
  window membership and retain registrations. Disconnect and reconnect to the
  same supervisor preserve the `sN`/persistent-ID mapping. After a supervisor
  restart, old registrations remain queryable. Exact checkpoint recovery
  restores recorded membership after validating each run. Additional live
  runs share a freshly registered Recovered member. Pending or failed lookup
  leaves the public persistent ID null and reports the registry diagnostic.
  Live terminals remain usable. A new Start requires confirmed registration
  for its target member. See [local session recovery](LOCAL-SESSION-RECOVERY.md).
  Amended on 2026-11-26 (approved by eon-desk) by `eon-u788h`:
  the session label is read-only and previews the picker shortcut. See
  VEN-C21 for the hover, click and capture evidence. The installed run of
  `eon-u788h` records no package, so the installed behavior of the label is
  unproved.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: A stale ID cannot resolve as a display name.
  Estimated shared Rust LOC: Child B, +362 production / +288 test.
  Typed targeting proof remains open.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: same-boot recovery restores recorded session membership and the last committed selection.
- **Consumer:** One full-Eon user, or an agent working for them, who keeps
  several separate sets of work in one Eon window.
- **Trigger:** Alt+Shift+S or Commands > Switch session; Alt+Shift+1
  through Alt+Shift+9 and Alt+Shift+0; Commands > New
  session, Rename session or Close this session; `eon session ls` or
  `eon session new|switch|rename|close`; the final close or last exit in one
  session; an attention jump to a terminal in a hidden session; detach,
  attach or recovery of the window.
- **Result:**
  - **Model.** A window holds an ordered list of 1 to 32 sessions and shows
    exactly one. Each session has its own tabs, panes, popups, focus and
    terminals, as EON-C8 describes. Each session has a stable `sN` identity,
    which never names a different session within the same window and generation
    on the same boot, including after supervisor replacement, and an optional
    name of 1 to 64 characters with no control
    characters. Names are display text, not identity, and need not be unique.
    Tab, pane and popup identities are unique across the window's sessions,
    so a tab or pane action never reaches another session; only the Alt+G
    jump below and `FocusAttention` (EON-C31) cross sessions. Where a name
    is shown, an unnamed session shows its `sN`.
  - **Showing.** Venus renders only the shown session's tabs and terminals.
    Terminals in hidden sessions keep running; only Venus's view of them is
    detached, as for a background tab. Switching never starts, stops or
    restarts a terminal. A snapshot change confined to hidden sessions, such
    as their terminals, attention or tab edits, keeps the shown session's
    rejected-action notice and disturbs none of its navigation, scroll or
    attachments. A new window holds one session, `s1`, and a window with one
    unnamed session looks and behaves as before, without a label.
  - **Listing.** `eon session ls [--json]` lists this window's sessions in
    order. Each entry gives `id`, `name` (null when unnamed), `shown`, `tabs`
    (the tab count), `attention` and `recency` (0 for the shown session,
    then 1, 2, ... from the most recently shown, the picker's order, so an
    agent reads what a person sees there). `attention` uses exactly the JSON spelling
    of EON-C31 states that `eon session --json` gains with
    `eon-agent-sidebar-yx8.7` (kebab-case values such as `needs-input`, null
    when no terminal reports one) and carries no title or message. This window
    means the caller's window
    inside Eon, and otherwise the window `eon session` targets.
    `eon session [--json]` keeps its meaning for the caller's session:
    inside an Eon terminal the terminal's session, outside Eon the shown
    one.
  - **New.** `eon session new [--name NAME] [--no-focus]` and Commands >
    New session add a session after the shown one. It opens with one
    pending tab and a fresh directory picker, as a new window does (EON-C23),
    and becomes the shown session unless `--no-focus` is given, as for
    `pane create`. The reply names the new `sN` in `created`, whether or not
    it is shown.
  - **Switch.** `eon session switch SESSION` shows SESSION. Switching to the shown
    session returns the unchanged snapshot (EON-C10). Each session keeps
    its active tab, selected pane and popups across switches; zoom ends, as on
    any tab change (EON-C8). Alt+Shift+1 through Alt+Shift+9 show the window's
    first through ninth session in `eon session ls` order, and Alt+Shift+0
    the tenth, as `eon session switch` with that session's ID does; a
    position with no session, or the shown session's own, changes nothing.
    `[session] number_keys = false` leaves those keys to the terminal, and a
    popup configured on one of them takes it.
  - **Rename.** `eon session rename [SESSION] NAME` and Commands > Rename
    session set the name; an empty NAME clears it. Without SESSION it renames the
    caller's session.
  - **Close.** `eon session close SESSION` and Commands > Close this session
    ask for confirmation, as `eon window stop` does, naming the session and
    saying that closing stops every terminal in it, and that it quits the window
    when it is the last one; `--json` asks nothing. Closing then stops every
    terminal of that session, as closing each of its tabs does (EON-C8),
    and removes it.
    Closing the last session is the window's final close (EON-C8).
  - **Emptying.** When a session's final tab closes or its last terminal ends
    while other sessions remain, it is removed. If it was shown, the most
    recently shown remaining session is shown; otherwise the shown session
    stays. Only the last session's final close or last
    exit ends the window. When the outcome is certain and other sessions
    remain, the final-close prompt reads "Close the last tab? This closes
    session NAME and stops N terminals."; with one session it keeps "This
    quits the window". The last-pane prompt with popups follows EON-C8.
  - **Targeting.** Run from an Eon terminal, a session-scoped command without
    an explicit session target acts in that terminal's session, found through
    `EON_TERMINAL`, and EON-C10's per-tab rules apply inside it. Run outside
    Eon, such a command acts on the shown session. SESSION in switch, rename
    and close is an exact window-local `sN`, a full EON-C38 `ps-` ID, or
    `name:NAME` with a nonempty exact display name. IDs match only their own
    kind and never fall through to a name. A name matches only display names,
    including names that look like IDs. Name assignment remains literal.
  - **Picker.** Alt+Shift+S and Commands > Switch session open an
    Eon-owned fzf popup over the shown tab (VEN-C18). Rows show the name, or
    `sN` when unnamed, the tab count, and a marker when the session needs
    input. Rows are ordered most recently shown first, with the shown
    session last and marked, so Alt+Shift+S then Enter returns to the
    previous session; the Alt+G jump, not the picker, leads to agents that
    need input. Enter shows the highlighted session, including on an empty
    query. Enter on a non-empty query that matches no row creates a session
    with that name and shows it. Esc or Ctrl+C runs nothing. While the picker
    is its tab's selected popup, its own popup key (`[popups.sessions]
    keybinding`, Alt+Shift+S by default) presses Enter in it instead of
    hiding it, so it confirms the highlighted row as Enter does. This
    confirmation sends Enter with no typing quiet interval, because it represents
    the person's own key. Alt+Shift+S
    twice returns to the previous session, and twice again comes back. With
    keyboard focus elsewhere in the window the key first focuses the picker,
    as for any popup, and a picker shown before its tab's directory changed
    restarts in the new directory (EON-C10). Esc, Ctrl+C and `eon popup hide`
    still hide it. Ctrl+X on the highlighted row closes that session as
    `eon session close` does, after
    the same confirmation in the popup; then the picker lists the remaining
    sessions again. Closing the picker's own session ends the picker with
    it, and closing the last session is the window's final close (EON-C8).
    The marker reads
    ` · needs input`. EONW v22 gives each session its `recency`: 0 for the
    shown one, then 1, 2, ... from the most recently shown, which orders the
    rows (`eon-workspace-switching-shn4.6` and
    `eon-workspace-switching-shn4.8`, as EON-C10 describes).
  - **Eon Bar.** While the window holds two or more sessions, or its one
    session has a name, the Eon Bar shows a leading read-only label before the
    tabs. It shows the session's name or `sN` and, with several sessions, its
    `N/M` position. Hover names the Sessions picker and its currently available
    shortcut, Alt+Shift+S by default. The picker is available through its
    configured shortcut and Commands > Switch session. The label has no button
    outline, activation or keyboard focus. Its accessible name reads
    “Session NAME, N of M”. The EON-C31 needs-input marker appears at the
    label's corner while a hidden session needs input, without moving the
    label or tabs. The accessible name then ends with “, another session needs
    input” (VEN-C21).
  - **Attention.** Each session carries the most urgent normalized EON-C31
    state of its terminals. The Alt+G queue (EON-C31) spans every session of
    the window, and a jump to a terminal in a hidden session shows that
    session first. Focus sees a raise only while its terminal's session
    is shown, under EON-C31's rules. The sidebar lists the shown session's
    terminals only. Implemented on EONW v22, whose `WorkspaceInfo` carries
    each session's rollup as `attention` (`eon-workspace-switching-shn4.8`).
  - **Detach, attach and recovery.** Alt+Shift+D detaches every session
    together, and attach shows the last shown session; closing the window
    follows EON-C8's close rule. `eon window stop`, `eon quit` and Commands >
    Quit this window stop every session of the window. Same-boot recovery
    restores recorded session membership, names from the registry and the
    last committed valid selection under EON-C15. Extras and flat recovery
    use a synthetic session in the replacement range.
- **Important failures:** These leave every session unchanged and return
  EON-C10's typed failure: an unknown or stale local or persistent ID, or a
  name with no match (exit 3); a name matching more than one session
  (`ambiguous-session`, exit 1, naming the matching IDs); a 33rd session
  (`session-limit`, exit 1); a malformed name, malformed target or wrong ID
  kind (`invalid-arguments`, exit 2, naming the expected form); and a tab,
  pane or popup identity from another session (exit 3), except a
  `FocusAttention` target (EON-C31). A request ID repeated
  within the last 256 accepted mutations never repeats a switch, creation
  or close. A failed stop while closing a
  session keeps the session and its remaining terminals, as a partial tab
  close does (EON-C8). Switching never moves desktop focus.
- **Owner:** Eon Runtime owns the session list, identities, the shown
  session, names, removal and the per-session attention rollup. Eon owns
  the picker, the Commands entries and the CLI projection. Venus renders the
  shown session and the bar label (VEN-C8, VEN-C21). Orbit owns every
  terminal.
- **Consumes:** EON-C8, EON-C10, EON-C11, EON-C15, EON-C23, EON-C31,
  EONW v53, VEN-C8, VEN-C18 and VEN-C21.
- **Boundary:** No showing another window's or generation's session in this
  window (Venus never changes supervisor), moving a session, tab or pane
  between sessions or windows, a window with zero sessions, names or
  membership kept past the supervisor's end or across a reboot
  (`eon-reboot-restore-im8y`), unique names or names as identity,
  next/previous/last-session shortcut beyond the picker's order,
  per-session detach or configuration, or a second session in eonbase,
  which keeps one session, no picker and no session commands.
- **Proof:** `eon-workspace-switching-shn4.9` covers the earlier selector
  semantics. Typed-ID re-proof is pending below.
  - **Environment:** Automated tier and isolated installed dogfood at edge
    `57718aee6278aeb700256d891a7c5fb752cc1bea`; the dogfood ran on x86_64 Linux
    with the installed `eon` profile
    `/nix/store/d52p46myxlci6r61k60waw39xcvlpz0h-eon-0.1.5` (EONW v22),
    private headless Sway 1.12 (pixman) at 1600x900, keys and pointer from
    wdotool. An OSC 7501 fixture stood in for an agent, and the host's foot
    1.16.2 was the second client.
  - **Evidence:**
    - **Automated:** the full `nix develop -c eon-test` run on that revision,
      recorded in `eon-workspace-switching-shn4.8`. In
      `runtime/crates/eon-runtime/src/workspace.rs`:
      - `workspace_requests_keep_order_projection_names_and_bounds` covers the
        duplicate, ambiguous, unknown, malformed and limit refusals;
      - `workspace_replay_windows_are_bounded_and_inspections_do_not_evict_mutations`
        covers the 256-mutation replay window;
      - `workspace_set_refuses_foreign_targets` covers identities from another
        workspace.

      `workspace_refusals_use_the_existing_exit_status_classes` in
      `runtime/crates/eon-runtime/src/control.rs` covers the exit classes.
      `hidden_raises_stay_unseen_and_the_queue_crosses_into_their_workspace`
      in `runtime/crates/eon-runtime/src/attention.rs` and
      `only_a_queue_jump_crosses_workspaces_and_it_shows_its_target` in
      `workspace.rs` cover attention across workspaces, and
      `workspace_label_leads_the_tabs_and_opens_the_picker` in
      `venus/src/accessibility.rs` covers the label's accessible name. In
      `eon/crates/eon/tests/workspace_control.rs`:
      - `workspace_requests_project_callers_and_close_only_the_target_workspace`
        covers a failed stop while closing and per-workspace state across
        switches;
      - `workspace_cli_lists_creates_switches_renames_and_closes` covers the CLI;
      - `a_workspace_final_close_shows_the_recent_one_and_attach_keeps_it` covers
        emptying;
      - `workspace_picker_switches_creates_and_cancels` covers the picker.

      `workspace_picker_lists_by_recency_with_the_shown_last_and_maps_its_result`
      in `runtime/crates/eon-runtime/src/cli.rs` covers the picker's order.
      Current checks cover atomic cross-session attention focus, a read-only
      session label, and switching, creating, closing and cancelling in
      the picker.
    - **Installed:** results come from captures, `eon workspaces --json`
      dumps, Sway trees and process lists, over four runs.
      - Three workspaces in one window. `eon workspace new --name notes`
        created and showed one; Alt+Shift+S with the unmatched query `build`
        created and showed another. The label read `build 3/3`.
      - The picker listed notes, w1, then `build · shown`, most recently
        shown first. Enter showed notes. `eon workspace switch w1` and
        `switch build` (by name) switched from outside Eon.
      - From a terminal in w1, with the picker closed, the agent path worked:
        - `eon workspace rename w1 main`;
        - `eon workspace new --no-focus --name tmp`, after which w1 stayed
          shown;
        - `eon workspace close w4 --json`;
        - `eon workspace switch w3`.

        In the fourth run, a reply saved from a terminal's
        `eon workspaces --json` listed the window's workspaces with
        `attention` and `recency`.
      - Commands > New, Rename, Switch and Close this workspace each worked.
        Close asked "Close workspace w2 (docs)? This stops every terminal in
        it. [y/N]"; n kept the workspace and y removed it. On a TTY,
        `eon workspace close scratch` answered with n printed "cancelled;
        workspace w3 stays open", and y removed it. A gone `w2` exited 3.
      - Attention. The fixture in hidden notes went to `needs-input` in
        `eon workspaces`. The label showed its ◆ badge, and the picker row
        read `notes 1 tab · needs input`. Alt+G showed notes with the
        fixture's pane selected, and the badge cleared.
      - Alt+Shift+W on notes, the middle of three, asked "Close the last tab?
        This closes workspace notes and stops 1 terminal." Enter removed only
        notes, stopped its terminal and showed build, the most recently
        shown survivor. With one workspace left, the prompt read "This quits
        the window".
      - Closing the window from the compositor (superseded by `eon-7cf0y.16`:
        a close now follows EON-C8's close rule), and later Alt+Shift+D, ended
        Venus and kept the Orbit hosts and every workspace. `eon attach`
        showed build, the last shown workspace, and main's scrollback was
        intact.
      - Recovery. SIGKILL to the exact supervisor PID ended Venus, and the
        three Orbit hosts kept running. A fresh `eon` recovered one unnamed
        workspace `w1` whose tab `t1` held all three terminals.
      - Commands > Quit this window runs `eon stop` for the generation. With
        two workspaces open, it listed all five live terminals. After y, no
        Eon, Venus or Orbit process of the run remained.
      - Desktop focus. Sway used `focus_on_window_activation smart`, and a
        foot window beside Eon held focus. It kept focus through
        `eon workspace switch`, `eon workspace new --name gamma`, which shows
        the new workspace, and a needs-input raise in a hidden workspace. No
        window turned urgent.
- **Open proof:** Use `typed_session_targets_never_fall_back_to_names` in
  place of `workspace_requests_resolve_id_shaped_names_after_live_ids`, extend
  `session_operands_round_trip_by_kind`, and confirm the installed CLI leaves
  selection unchanged on a stale typed ID next to a same-spelled name.

## EON-C35 — Reading a terminal from the CLI

- **Status:** Proved on x86_64 Linux Wayland. Approved by Lucca on 2026-10-30
  in the merged text of `eon-agent-parity-a9g0.14`.
  Amended on 2026-10-31 (approved by Lucca, "agreed", then "ok" for the narrowed exit 4, relayed by eon-overseer) by `eon-agent-parity-a9g0.19`: its `terminal-unavailable` and exit 4 failures.
  `eon-agent-parity-a9g0.16` implements the Runtime's EONW v26 read and the
  setting, `eon-agent-parity-a9g0.17` the command.
  Amended on 2026-11-05 (approved by Lucca, "yyes", relayed by eon-overseer, `eon-u5bvd.1` record 03) by `eon-u5bvd.3`: `eon pane history`. `eon-u5bvd.3` implements it on
  EONW v33, and `eon-u5bvd.5` its `--edit` on EONW v34.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3):
  `--generation` is removed.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): the target names its `session`; `eon session --json`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-12-01 (approved by eon-desk, item 19) by `eon-28737`: exit-4 supervisor error codes.
- **Consumer:** An agent or script running as the person's user, in an Eon
  terminal or outside one.
- **Trigger:**
  - `eon pane read TARGET [--json]`, with:
    - TARGET a pane or popup ID as `eon session --json` names them;
    - EON-C10's `--window` selection.
  - `eon pane history TARGET [--json] [--edit]`, with the same TARGET and
    selection.
- **Result:**
  - The supervisor that EON-C10 selects (validating `EON_TERMINAL` when set)
    resolves TARGET in any session of its window, shown or hidden, and reads
    the target's terminal through ORB-C17.
  - JSON carries:
    - the target: `session`, `tab`, `pane` or `popup`, and `terminal`;
    - `caller`, as `eon session` reports it (null outside Eon);
    - `generation` and `window`;
    - `revision`, `screen` (`primary` or `alternate`), `rows` and `columns`;
    - `title`;
    - `directory`: a string when valid UTF-8, else a byte array, as EON-C10;
    - `text`, `omitted_rows`, and `lossy: true`.
  - Human output prints the text alone.
  - `eon pane history` reads TARGET's retained history and live area through
    ORB-C17's `ReadHistory` and carries the same JSON fields as `eon pane
    read`, except that `omitted_lines` and `cut_bytes` replace `omitted_rows`.
    Human output prints the text alone on stdout; when either is nonzero it
    also writes one notice to stderr naming them and the 8 MiB bound, and
    exits 0.
  - `eon pane history TARGET --edit` opens that text in the configured editor
    as the window's Scrollback popup does (EON-C10), over TARGET's tab, and
    prints nothing (`--json` prints the target, `caller`, `generation`,
    `window`, and `scrollback`: the popup's `popup` ID and `terminal`).
    TARGET's tab must be its window's active tab in the shown session;
    otherwise it changes nothing and fails with `not-active`, exit 1. It
    changes no active tab, shown session or desktop focus.
  - Reading changes no session, tab, pane or popup selection, shown
    session or popup, or desktop focus, and never shows a hidden popup. It
    leaves no visible trace.
  - `[agents] terminal_access` ([Configuration](CONFIGURATION.md#configuration-behavior))
    governs it: `"window"` allows it; `"none"` refuses every read, `history`
    and `history --edit` included, with `terminal-access-off` and no terminal
    content.
- **Important failures:**
  - Exit 1:
    - `terminal-access-off`;
    - `terminal-ended`: the target's terminal has exited; its exit status
      belongs to eon-agent-parity-a9g0.4;
    - `terminal-unavailable`: Orbit refused, or timed out after 2 s.
    - for `--edit`: `not-active` (above); `unavailable` while TARGET's tab
      already shows a Scrollback popup, or shows a transient popup, which
      `--edit` never stops; `choose-directory-first` while that tab is
      pending. These refusals and the read failures above come before any
      snapshot: each leaves none and changes nothing.
    - for `--edit`, after the snapshot is written, EON-C10's Scrollback
      failures: `popup-command` for a missing or unexecutable editor, and
      `popup-start` when the snapshot or the editor cannot start. Each
      changes no tab and removes the snapshot, except a `popup-start` whose
      rollback Eon cannot confirm: the editor may then still run, so Eon
      keeps its snapshot until that terminal ends, and EON-C10's recovery,
      stop and next-start paths remove it.
  - Exit 3: a missing or stale target, generation or window; for `--edit`,
    `unknown-popup` when Scrollback is disabled.
  - Exit 4: `missing-supervisor` when a caller outside Eon addresses an
    absent supervisor. Other supervisor failures return
    `supervisor-unavailable`, including an unreachable or incompatible
    supervisor or an absent supervisor for a caller inside Eon.
  - Exit 2: invalid arguments.
  - No failure carries terminal content.
- **Owner:**
  - Eon Runtime: policy, target resolution, the EONW request (introduced in
    v26, in v33 for `history` and in v34 for `--edit`), the Scrollback popup
    (EON-C10) and the CLI projection;
  - Orbit: ORB-C17.
- **Boundary:** None of the following:
  - styles, streaming or waiting (eon-cli-action-discovery-ogzi), and
    history beyond ORB-C17's retained history;
  - `--edit` outside the shown session's active tab;
  - per-agent tokens, grants, expiry or audit log;
  - remote or MCP exposure (eon-ciwn.3);
  - redaction;
  - protection against code running as the same user.
- **Proof:** the `eon-agent-parity-a9g0.19` commit, for the code at edge
  `acc29d2` (`eon-agent-parity-a9g0.16` landed as `ef82672`,
  `eon-agent-parity-a9g0.17` as `a2cb0a9`).
  - **Environment:** Automated tier: sandboxed `nix develop -c eon-test` on
    each of those beads' trees. Isolated installed tier: x86_64 Linux,
    `/nix/store/n9qkzdwngqvcbxfpla66k57vjsqdwgga-eon-0.1.9` built from
    `acc29d2` (Orbit
    `/nix/store/c6xzav8mbqbwp4dm4niyqy4n4s5774pr-yazelix-orbit-0.1.0`), in a
    private headless Sway 1.12 with its own HOME and runtime directory.
  - **Evidence:**
    - From `eon-agent-parity-a9g0.17`, the CLI test
      `pane_read_prints_the_text_or_json_and_exits_by_failure` in
      [`workspace_control.rs`](../eon/crates/eon/tests/workspace_control.rs),
      which checks human and JSON output, `caller`, each failure exit
      (Orbit's `terminal-ended` and `terminal-unavailable` from a fake Orbit)
      and that a read changes no workspace state.
    - From `eon-agent-parity-a9g0.16`, the EONW v26 codec tests in
      `runtime/crates/eon-workspace-protocol/src/v26.rs`, the
      lease tests in
      [`sessions.rs`](../runtime/crates/eon-runtime/src/sessions.rs) (one
      against a real Orbit), and the supervisor tests
      `terminal_reads_and_sends_reach_a_hidden_workspace_and_change_nothing`
      and `terminal_access_none_refuses_every_read_and_send` in
      [`workspace_control.rs`](../eon/crates/eon/tests/workspace_control.rs).
    - Installed: an agent script running in a shown pane read a hidden tab's
      pane, a hidden workspace's pane, a hidden keep-alive popup, and Claude
      Code's and Codex's panes in hidden tabs; its JSON reads named its pane as
      `caller`. The shown workspace (the other stayed hidden), the active tab,
      the selected pane and shown popup (none, then Files) of each tab in the
      shown workspace, and the desktop focus, held by another window, were
      unchanged, and no hidden popup was shown. Reads kept working while the
      window was detached. Under a `yes` flood in a shown pane, 20 reads of it
      took 73 to 109 ms and 20 reads of a quiet pane 76 ms at the median, as
      when idle. A closed pane, an unknown pane and an unknown generation or
      window exited 3. A terminal whose Orbit was stopped answered
      `terminal-unavailable` after 2 s, and at once while that request stayed
      unanswered; a pane whose stop had failed and was still outstanding
      answered `terminal-ended` (a terminal that exited on its own was checked
      only through the fake Orbit in the CLI tests). A second window started
      with `terminal_access = "none"` refused reads with `terminal-access-off`,
      exit 1, and no terminal content, while the first window allowed them.
    - Older generation: against an isolated eon 0.1.8 generation (EONW v25)
      running alone, `eon pane read` and `eon pane send` with its
      `--generation` each exited 4 with `supervisor-unavailable`, naming the
      version mismatch and pointing at the terminal's own `eon`. No EONW v26
      supervisor holds a terminal on an older Orbit: it recovers or adopts a
      terminal only when the record names its own component and management
      generation
      ([`sessions.rs`](../runtime/crates/eon-runtime/src/sessions.rs)), and
      the generation identity covers Orbit's source.
- **Proof (`history`):** the `eon-u5bvd.3` commit
  - **Environment:** Automated tier: sandboxed `nix develop -c eon-test` and
    `nix build --keep-going` of every flake check on that commit's tree.
    Isolated installed tier: x86_64 Linux, in a private headless Sway 1.12
    with its own HOME and runtime directory, on two review candidates of
    that commit. The full read and the window stall ran on
    `/nix/store/z39fsqy85sa5fygzqjpsy8715agakn0c-eon-0.1.17`, which differed
    only in the reply deadline's check before each write and in tests. The
    hidden-tab, alternate-screen and failure observations ran on
    `/nix/store/n2ra62y8nn7fyk793z0nfm6hzpl19bjp-eon-0.1.17`, which also
    lacked the reply deadline, two tests and some wording.
  - **Evidence:**
    - The CLI test
      `pane_history_prints_the_text_or_json_and_names_what_the_bound_left_out`
      in [`workspace_control.rs`](../eon/crates/eon/tests/workspace_control.rs):
      human and JSON output, a pane's and a popup's history, a 3 MiB answer
      reaching the CLI whole, the
      stderr notice for omitted lines and for a cut newest line, an empty
      history, unknown and malformed targets, `terminal-ended` and
      `terminal-unavailable` without content, `terminal-access-off`, and no
      workspace change. The supervisor tests above read a hidden workspace's
      history and refuse it under `"none"`. The EONW v33 codec test
      `history_alone_exceeds_two_mib_and_only_where_asked`: the largest
      `History` is exactly its bound and only the CLI's reader admits it;
      every other message keeps 2 MiB. The control test
      `a_slow_reader_holds_the_supervisor_no_longer_than_the_reply_deadline`:
      a client draining an 8 MiB `History` reply 64 KiB every 100 ms holds
      the supervisor for no more than the 2 s reply deadline, and the next
      client gets its whole reply;
      `a_reply_past_its_deadline_stops_even_while_the_client_takes_bytes`:
      past the deadline nothing more is written, even to a socket with room.
    - Installed: a pane holding a full 16 MiB history of numbered lines of a
      four-byte character read as 7.32 MB in 140 to 157 ms, from the earliest
      retained line (the budget had dropped the first 15,005) through the
      screen; the human text equalled the JSON `text` and ended with what
      `eon pane read` showed; `omitted_lines` and `cut_bytes` were 0 and
      stderr was empty. Read in a hidden tab, it left the workspace reply and
      Sway's seats and tree unchanged. A pane on the alternate screen read as
      its screen alone with `screen: alternate`. An unknown and a closed pane
      exited 3.
    - Window stall: back-to-back full reads of that pane (medians 129 to
      205 ms, at most 239 ms, all exit 0, far inside the 2 s reply deadline)
      did not slow keys in another pane of the same window. Key to PTY:
      median 20.2 and 14.0 ms idle without and with reads, 26.9 and 27.8 ms
      beside 12 CPU burners (load 4.7 to 7.3), at most 45.9 ms.
      Drawn echo, measured by screen captures: at most 105 and 73 ms idle,
      100 and 122 ms beside the burners (load 8.5 to 9.3). The supervisor
      answers other requests after the read in progress, so a workspace
      inspection took at most 107 ms idle and 157 ms under load during
      reads, against 77 and 50 ms without.
- **Proof (`--edit`):** the `eon-u5bvd.5` commit
  - **Environment:** Automated tier: sandboxed `nix develop -c eon-test` and
    `nix build --keep-going` of every flake check on that commit's tree.
    Isolated installed tier: x86_64 Linux,
    `/nix/store/nzzakslm85qhwgzamyg9506r111jswrv-eon-0.1.18` in a private
    headless Sway 1.12 with its own HOME and runtime directory. That package
    is from the commit's reviewed candidate, whose runtime behaved the same
    but for the transient-popup refusal, which no observed step reaches.
  - **Evidence:**
    - The CLI test
      `pane_history_edit_opens_its_target_in_scrollback_in_the_active_tab_only`
      in [`workspace_control.rs`](../eon/crates/eon/tests/workspace_control.rs):
      `--edit` on a pane the tab does not show opens the editor on that
      pane's snapshot, whose text after its notice line is `eon pane
      history`'s, under a Scrollback popup whose record names its terminal,
      with the selected pane unchanged; a second `--edit` while it shows
      fails with `unavailable` and changes nothing; the editor's exit removes
      the snapshot; `--json` prints the exact object; in a hidden tab and in
      a hidden workspace it fails with `not-active`, exit 1, changes nothing
      and leaves no snapshot.
      `pane_history_edit_refusals_leave_no_snapshot_and_change_nothing`:
      `--edit` exits 1, leaves no snapshot and changes no tab with
      `unavailable` while the tab shows a transient popup (which stays
      shown), `terminal-unavailable` when Orbit refuses the export and when
      it misses the 2 s deadline, `choose-directory-first` in a pending tab,
      and `popup-command` with a missing editor.
      `pane_history_edit_with_scrollback_disabled_refuses_with_unknown_popup`:
      with Scrollback disabled it exits 3 with `unknown-popup` and changes
      nothing. `terminal_access_none_refuses_every_read_and_send`
      refuses `EditTerminalHistory`. The EONW v34 codec goldens cover the
      request and the `Editing` reply, which both sides refuse when its popup
      is a pane.
    - Installed, from outside Eon: with p1 selected, `eon pane history p2
      --edit --json` exited 0 and named p2 and Scrollback popup u3; hx showed
      p2's snapshot from its earliest retained line, the snapshot equalled
      `eon pane history p2` byte for byte, p1 stayed selected, the active tab
      stayed t1, and Sway's seats were unchanged. A second `--edit` while it
      showed exited 1 with `unavailable` and wrote no snapshot. `:q` showed
      p1 again and removed the snapshot and its store. With a new tab t2
      active, `--edit` of t1's p1 (human) and p2 (`--json`) exited 1 with
      `not-active`, leaving the workspace reply, Sway's seats and tree, and
      the snapshot store (none) unchanged.

## EON-C36 — Sending input to a terminal from the CLI

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation (INBOX 08:26:11Z)) by `eon-81emk`:

  TARGET additionally accepts the literal `focused`, an explicit opt-in to
  the person's keyboard-focused terminal in the selected Eon window. Runtime
  validates focus and resolves the target at dispatch. It refuses unusable
  focus, never falls back or redirects to a selected pane, caller or another
  window, and moves no focus or selection. Explicit pane/popup ID sends
  retain their behavior.

  With text and `focused --enter`, paste resolves once. After the existing
  delay, Enter is sent only when the window has reported native focus and
  the same exact terminal is verified as focused at Enter dispatch. Enter
  alone resolves at its own dispatch. An Enter refusal after paste preserves
  the text and uses the existing exit-1 partial-success reply with
  `enter:false`.

  Focus refusals send no input for that operation and exit 1:
  `window-unfocused` for unknown or unfocused native focus;
  `terminal-unfocused` for no verified terminal focus; `focus-changed` for a
  guarded follow-up whose verified focused terminal differs. Existing
  authorization and person-typing checks apply; `--force` bypasses only
  typing protection. Help and usage plainly state that `focused` targets the
  person's focused terminal.

- **Status:** Partially proved on x86_64 Linux Wayland (named keys under
  `eon-pane-send-key-vlgu0` and `eon-0um2b` are Planned until proved;
  paste, `--enter`, typing refusal and `focused` keep their proof below).
  Approved by Lucca on 2026-10-30
  in the merged text of `eon-agent-parity-a9g0.14`.
  Amended on 2026-10-31 (approved by Lucca, "agreed", then "ok" for the narrowed exit 4, relayed by eon-overseer) by `eon-agent-parity-a9g0.19`: its `terminal-unavailable` and exit 4 failures.
  `eon-agent-parity-a9g0.16` implements the Runtime's EONW v26 send and the
  settings, and carries the Enter delay in its reply;
  `eon-agent-parity-a9g0.18` the command, which waits that delay before it
  sends Enter.
  Amended on 2026-11-04 (approved as drafted by eon-overseer under Lucca's standing rule, carrying out his “approve” of EONW v32) by `eon-buys1.2`: Typing refusal and `--force`. The amendment's proof is recorded in that bead.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3): `--generation` is removed.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): the target names its `session`; `eon session --json`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-12-07 (approved by Lucca, relayed by eon-desk, per the bead) by `eon-jp8kd`. Owner Lucca scoped it on 2026-12-06
  in pre-beta breaking-change audit `eon-g2x6p` SHOULD #7. Agents can identify
  when a retry may duplicate input. Estimated net cost is 38 Rust production,
  91 Rust test, 8 fixture and 18 documentation lines.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: a live pre-v52 owner refuses pane send before any
  input is sent. Estimated shared Rust LOC: Child B, +362 production /
  +288 test. Typed send guard and mixed-version refusal proof remains open.
  Amended on 2026-12-24 (approved by eon-desk under Lucca's delegation) by `eon-t8uh9`: `--if-agent`.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: the request travels in EONW v53.
- **Consumer:** An agent or script running as the person's user, in an Eon
  terminal or outside one.
- **Trigger:**
  - Text/Enter form: `eon pane send TARGET [--enter] [--if-agent] [--force] [--stdin] [--json] [-- TEXT]`;
  - Named-key form: `eon pane send TARGET --key KEY [--key KEY ...] [--if-agent] [--force] [--json]`,
  where:
  - TARGET is a pane or popup ID as `eon session --json` names them, or the
    literal `focused` (above);
  - TEXT is exactly one operand, or standard input with `--stdin`. TEXT is
    required unless `--enter` or `--key` is given, and `--enter` alone sends
    only Enter; `--key` is repeatable (1 to 64 keys, submitted in order) and
    is mutually exclusive with TEXT, `--stdin` and `--enter`; `--key` and its
    operand stay paired across option parsing so a `--key` value (such as `-`
    or `--window`) is never stripped or parsed as another option;
  - each `KEY` uses Eon's fixed ASCII key grammar: optional `+`-separated
    case-insensitive modifiers (`shift`, `ctrl`/`control`, `alt`, `super`, no
    duplicates) plus one base key — a case-insensitive named key
    (`escape`/`esc`, `enter`, `tab`, `backspace`, `space`, `up`, `down`,
    `left`, `right`, `home`, `end`, `pageup`/`page_up`,
    `pagedown`/`page_down`, `insert`, `delete`/`del`, `f1`–`f12`) or a single
    printable non-space ASCII character (`0x21`–`0x7e`). Unmodified single
    uppercase letters (`A`–`Z`) and shifted ASCII punctuation
    (`!@#$%^&*()~_+{}|:"<>?`, including bare `+`) set `shift` on their base
    key (so bare `+` equals `shift+=`); when modifiers are present, letters
    are case-insensitive (modifiers come only from explicit prefixes, so
    `Ctrl+C` equals `ctrl+c`) and shifted punctuation (such as `ctrl++` or
    `ctrl+?`) is refused (use `shift+` with the unshifted key);
  - with neither `--stdin` nor TEXT, standard input that is a pipe, socket or
    file already holding data fails before anything is sent, naming `--stdin`
    and empty input as the remedies; a terminal, an empty or ended input, or a
    pipe or socket with no data within 100 ms is not read;
  - EON-C10's `--window` selection applies.
- **Result:**
  - The supervisor that EON-C10 selects (validating `EON_TERMINAL` when set)
    resolves TARGET in any session of its window, shown or hidden, and
    delivers TEXT or each `--key` in order into the target's terminal through
    ORB-C5's lease input (management v11). Orbit brackets pastes when the
    program enabled bracketed paste, and encodes each named key (press, plus
    release when reported) against authoritative terminal state (legacy,
    application cursor keys, modifyOtherKeys and Kitty keyboard protocol).
  - With `--enter`, Eon then sends one Enter key after
    `[agents] send_enter_delay_ms`
    ([Configuration](CONFIGURATION.md#configuration-behavior)). A line feed or
    carriage return in TEXT never submits. No delay is inserted between
    `--key` requests.
  - For `focused` with multiple `--key` flags, the first key resolves
    `focused` once and each subsequent key verifies native focus and the same
    exact terminal, preserving all three refusal codes (`window-unfocused`
    when native focus is absent or unknown, `terminal-unfocused` when no
    verified terminal has keyboard focus, and `focus-changed` specifically
    when a different verified terminal has keyboard focus) and stopping
    without submitting remaining keys.
  - Before any PTY write for each paste, Enter or key, Orbit refuses the
    input with `person-typing` if an attached client's typing is still queued
    or occurred within `[agents] send_typing_quiet_ms` (default 2000 ms, range
    0 through 60000). Zero disables this check. `--force` bypasses only this
    typing check, for paste, Enter and keys; all other validation, `focused`
    checks and authorization still apply. Lease input never extends the
    typing interval. ORB-C5 defines which attached-client input counts as
    typing.
  - A v52 or later CLI refuses pane send to a live pre-v52 owner under
    EON-C11 Routing, including a reachable v50 owner for a `--key` command.
    It exits 4 with `supervisor-unavailable` before executing the recorded
    launcher or sending data. When `--json` is recognized it returns the
    send-specific error with `delivery_uncertain: false` and empty stderr.
  - Sending changes no session, tab, pane or popup selection, shown
    session or popup, scroll position or desktop focus. A hidden popup
    receives the input and stays hidden. The send leaves no trace beyond what
    the program shows.
  - With `--if-agent` the CLI first reads the target's state from the EON-C39
    stream. It sends only if the target has an EON-C31 attention state that is
    neither unavailable nor stale, and a pane is also busy under EON-C11. If the
    CLI cannot read the state, it sends no further input and reports that error.
    It checks before the first input and again before the Enter that follows
    TEXT. The state can be older than the program, so an agent that ended within
    that time can be missed. A leftover idle, finished or error state also passes
    while its pane counts as busy for another reason, such as another program in
    that shell, a nested shell, SSH, or a shell started as an explicit command. A
    popup is judged by its state alone. An agent that reports no state is
    refused. `--force` does not bypass this check. `--if-agent` with `focused` is
    a usage error. A send to the caller's own terminal with `--if-agent` also
    fails with `no-agent`.
  - On success the command exits 0. This says that Orbit accepted the input, not
    that a program read it. JSON carries:
    - the target: `session`, `tab`, `pane` or `popup`, and `terminal`;
    - `caller`, `generation` and `window`, as EON-C35;
    - `bytes`: the acknowledged TEXT's length, or 0;
    - `bracketed`: a bool, null without acknowledged TEXT;
    - `enter`: true when `--enter` was acknowledged, false when `--enter`
      was not given or was not acknowledged (including a post-dispatch
      uncertain failure);
    - `keys`: count of acknowledged `--key` requests, 0 when no `--key` was
      given. An acknowledged key request means Orbit accepted it into its
      ordered PTY write path (its encoding may be empty in the active
      keyboard mode, and its bytes may still wait in Orbit's PTY write
      queue, which discards queued bytes if the PTY closes);
    - `delivery_uncertain: false` when every operation was acknowledged. On
      failure, false requires proof that the failed operation sent nothing.
      Any ambiguity yields true. EON-C11 Routing keeps the selected
      launcher's output. Without a complete reply, delivery may be unknown.
  - `[agents] terminal_access`
    ([Configuration](CONFIGURATION.md#configuration-behavior)) governs it:
    `"window"` allows it; `"none"` refuses every send (including `--key`)
    with `terminal-access-off` and sends nothing. With `--if-agent` another
    error, such as `no-agent`, can come first.
  - Documentation advises keeping a send short and pointing at a file for long
    material. Some agents treat long pastes as outside material: Claude Code
    marks pastes over 800 characters or 3 lines that way.
- **Important failures:**
  - Structured command failures before any request is acknowledged (exit 2
    codes `invalid-text`, `invalid-key`, `input-too-large`, `unread-stdin`
    and `malformed-action`, plus exit 1, 3, 4 and 5 failures) emit the
    send-specific EON-C10 JSON object on stdout with `--json`. It carries
    `schema_version: 1`, `delivery_uncertain` and `error: {code, detail}` only.
    This covers validation, target, refusal (including exit 5 `person-typing`)
    and transport failures. CLI parser and selector errors (`invalid-arguments`,
    exit 2) and failures reading `--stdin` (`command-failed`, exit 1) use
    the generic EON-C10 error object once `--json` is recognized. An EON-C11
    pre-v52 owner refusal is a send-specific exit 4 failure.
  - Exit 2, with nothing submitted:
    - `invalid-text`: TEXT is not UTF-8, or contains ESC, another C0 control
      except tab, line feed and carriage return, DEL, or a C1 control. Eon
      refuses rather than rewrites it;
    - `invalid-key`: any `--key` operand is non-UTF-8, empty, whitespace,
      non-ASCII, a control character, repeats or names an unknown modifier,
      uses shifted punctuation with modifiers (`ctrl++`, `ctrl+?`, etc.), or
      names an unknown key. All `--key` operands are validated before any key
      is submitted;
    - `input-too-large`: TEXT exceeds 64 KiB, or more than 64 `--key` flags
      are given;
    - `unread-stdin`: neither `--stdin` nor TEXT, and standard input holds
      data, as the Trigger says;
    - usage errors (`invalid-arguments` JSON when `--json` is recognized under
      EON-C10, else plain-text stderr): none of TEXT, `--enter` or `--key`,
      missing `--key` operand, combining `--key` with TEXT, `--stdin` or
      `--enter`, or other invalid arguments.
  - Exit 1 (first-operation structured failure, zero requests acknowledged):
    - `terminal-access-off`: refused before Orbit, writing nothing;
    - `no-agent`: `--if-agent` was given and Eon sees no agent in the target.
      Nothing was sent. If only the check before Enter fails, the reply carries
      `enter: false` and the text stays in the terminal;
    - `unbracketed-newline`: TEXT has a line feed or carriage return and the
      program has not enabled bracketed paste. Refused by Orbit before any
      PTY write (writes nothing);
    - `window-unfocused` or `terminal-unfocused` for `focused`: refused
      before Orbit, writing nothing;
    - `terminal-ended`: the terminal has exited, its PTY has closed (even
      while the child and Orbit management lease remain live), or its Orbit
      management lease closed. A confirmed pre-send refusal writes nothing.
      A stop tombstone in place of the reply or a legacy ended reply without
      pre-send evidence leaves delivery uncertain. An explicit closed-PTY
      refusal (`Refusal::Closed`) writes nothing and reports PTY closure without
      claiming child exit or lease closure. When the lease closes before the
      complete ORBM request frame is written (while draining a prior request
      or with drainer remaining bytes nonempty), nothing is queued or written
      and `detail` describes the lease closing without claiming child exit.
      When the lease closes after the complete request frame is written
      (whether the child exited or Orbit dropped an expired lease while the
      PTY remains live), `detail` describes the lease closing without claiming
      child exit and reports that delivery is uncertain;
    - `terminal-unavailable`: Orbit refused before any PTY write (`InputFull`,
      `Busy` or another refusal) or Runtime could not start or drain a prior
      request before sending (nothing written), timed out after 2 s while the
      request remained in flight (`detail` reports that the input may still
      arrive), returned an invalid or wrong reply after a complete request
      frame was sent (`detail` reports that delivery is uncertain), or
      Runtime's local lease drainer failed before returning a usable reply
      (`detail` reports uncertain delivery without attributing a lease closure
      to Orbit);
    - `unrepresentable-state`: the supervisor could not encode the result or
      returned an unexpected result type after the complete EONW request.
  - Exit 5: `person-typing`, refused by Orbit before any PTY write (writes
    nothing). This applies to a refused paste, to Enter alone, or to the
    first `--key` (zero acknowledgments, `delivery_uncertain: false` in JSON).
  - Exit 1 also when the paste succeeds and the Enter then fails, or when
    `k >= 1` `--key` requests have been acknowledged and key `k + 1` fails
    (including `person-typing`, `no-agent`, `window-unfocused`, `terminal-unfocused`,
    `focus-changed`, `terminal-ended`, `terminal-unavailable`,
    `supervisor-unavailable` or `unrepresentable-state`). The CLI stops
    immediately and never submits keys after key `k + 1`. The JSON reply
    carries `enter: false` (meaning Enter was not acknowledged, not a
    guarantee that Enter never arrived on a post-dispatch uncertain failure)
    or `keys: k` (count of acknowledged key requests, for `--key`) plus
    `error` and `delivery_uncertain`. A confirmed refusal or incomplete send
    on Enter or key `k + 1` (`no-agent` or a state that `--if-agent` cannot read
    before Enter, supervisor refusal before Orbit, pre-send
    `terminal-ended`, pre-connect or incomplete-write `supervisor-unavailable`,
    pre-send drainer-start or prior-request drain failure, incomplete ORBM
    write, or an explicit Orbit refusal before any PTY write such as `person-typing`,
    `InputFull`, `Busy` or closed-PTY refusal, which reports that the PTY is
    closed without claiming child exit or lease closure) confirms that
    operation wrote nothing (`delivery_uncertain: false`). Human stderr
    keeps `the text was pasted; Enter was not sent` for paste+Enter and says
    key `k + 1` was not sent for `--key`. A post-dispatch failure where an
    in-flight or complete request lacked a usable reply across either boundary
    — ORBM 2 s timeout,
    invalid/wrong reply or local lease-drainer failure (`terminal-unavailable`,
    without attributing a lease closure to Orbit on drainer failure), ORBM
    lease close after the complete request frame was written
    (`terminal-ended`, describing the lease closing without claiming child
    exit), an unpaired stop tombstone or legacy ended reply without pre-send
    evidence, a lost, corrupt, wrong-version or timed-out reply after a
    complete EONW send write, or an unrepresentable EONW result — leaves
    delivery uncertain (`enter: false` for paste+Enter, excluded from `keys`
    for `--key`). JSON carries `delivery_uncertain: true`. Human stderr also
    reports uncertain delivery. Keys after `k + 1` were never submitted. Earlier
    acknowledged input may already have reached the program (or wait in
    Orbit's PTY write queue, which discards queued bytes on close, or have
    had an empty key encoding); retrying the whole command may duplicate
    earlier input. Inspect the terminal before retrying uncertain input.
    `eon-36k23` owns any future replay-key guarantee.
  - Exit 3: a missing or stale target or window.
  - Exit 4: `missing-supervisor` or `supervisor-unavailable`. Discovery runs
    before the first send. A routing marker whose generation disappeared or
    an incompatible EONW version that EON-C11 Routing cannot resolve returns
    `supervisor-unavailable` with `delivery_uncertain: false`. A failed connect
    or incomplete send write also sends nothing. A lost, corrupt, wrong-version
    or timed-out reply after a complete EONW send write yields
    `supervisor-unavailable` with `delivery_uncertain: true`.
  - No failure changes focus or session state.
- **Owner:**
  - Eon Runtime: policy, TEXT and `--key` validation, target resolution, the
    Enter delay, the current EONW request (v53) and the CLI projection;
  - Orbit: ORB-C5 lease input (management v11), owning terminal-state-aware
    key encoding.
- **Boundary:** None of the following:
  - arbitrary raw byte injection, keys outside the 74-key set, lock or side
    modifier bits, mouse events, key hold/repeat timing, or recording and
    replaying input;
  - authorization to grant folder trust or bypass human approval (key
    transport is not trust authorization);
  - automatic interrupt-key selection (`eon pane interrupt` is deferred from
    `eon-0um2b`; callers send `--key escape` or `--key ctrl+c` explicitly)
    or `--if-idle` / `--if-blocked` status gating (`--if-agent` asks only
    whether an agent is there);
  - waiting for the program to consume or answer the input; reading back is
    EON-C35;
  - per-agent tokens, grants, expiry or audit log;
  - remote or MCP exposure (eon-ciwn.3);
  - protection against code running as the same user.
- **Proof:** The earlier behavior was proved by the `eon-agent-parity-a9g0.19`
  commit, for the code at edge `acc29d2` (`eon-agent-parity-a9g0.16` landed
  as `ef82672`, `eon-agent-parity-a9g0.18` as `acc29d2`). Typed-ID cutover
  proof remains open below.
  - **Environment:** as EON-C35, except that the automated tier ran on the
    `eon-agent-parity-a9g0.16` and `eon-agent-parity-a9g0.18` trees. In the
    installed tier, Claude Code 2.1.303 and Codex 0.166.0 (`codex
    --no-daemon -c model_reasoning_effort=low -c features.hooks=false`,
    since a paste cannot answer its hook-review menu) ran in Eon panes.
  - **Evidence:**
    - From `eon-agent-parity-a9g0.18`, the CLI test
      `pane_send_pastes_then_waits_for_enter_and_exits_by_failure` in
      [`workspace_control.rs`](../eon/crates/eon/tests/workspace_control.rs),
      which checks the JSON reply, the Enter delay, `--stdin`, each failure
      exit (Orbit's refusals from a fake Orbit), an Enter that fails after
      its paste, and that refusals send nothing and a send changes no
      workspace state.
    - From `eon-t8uh9`, `pane_send_if_agent_needs_a_state_and_a_busy_pane` in the same file.
    - From `eon-agent-parity-a9g0.16`, the EONW v26 codec tests, which
      refuse invalid and oversized text on both sides, the lease tests,
      which map every Orbit answer to its failure code and show lease input
      in a real Orbit's text, and the two supervisor tests named under
      EON-C35.
    - Installed: the agent script of EON-C35's proof sent a command with
      `--enter` to a hidden tab's pane, a hidden workspace's pane and a hidden
      keep-alive popup; each ran it (`bracketed: true`), and the person's view
      and desktop focus were unchanged, with the hidden popup still hidden.
      Sends worked while the window was detached. A prompt sent with `--enter`
      to Claude Code and to Codex in hidden tabs was submitted and answered. To
      `cat`, which has no bracketed paste, a one-line send arrived with
      `bracketed: false`; a line break was refused with `unbracketed-newline`
      (exit 1), ESC with `invalid-text` and 70,000 bytes with `input-too-large`
      (exit 2), and neither TEXT nor `--enter` was a usage error (exit 2); none
      of them wrote anything. Sends to a closed pane exited 3; to a stopped
      Orbit's terminal, `terminal-unavailable`; to a pane whose stop had failed
      and was still outstanding, `terminal-ended`. A terminal that exited on
      its own was checked only through the fake Orbit in the CLI tests. The
      `terminal_access = "none"` window refused a send with
      `terminal-access-off`, and its picker stayed pending.
    - Older generation: `eon pane send` exited 4 with
      `supervisor-unavailable`, as recorded under EON-C35.
- **Open proof:** Named keys (`eon-pane-send-key-vlgu0`, current EONW per
  EON-C10 / Orbit
  management v11): automated unit, codec, parity, Orbit real-PTY
  (`orbit-lease-input`), mixed-version `ORBR` recovery and live-update
  preflight refusal, and CLI integration tests covering legacy, DECCKM,
  modifyOtherKeys mode 2 and Kitty keyboard modes, pass-1/pass-2 `--key`
  pairing, structured JSON vs plain-text stderr usage errors (including
  missing `--key` operand and the EON-C11 pre-v52 owner refusal), 64 vs 65 keys,
  typing refusal, all three `focused` refusal codes, normal-admission
  `terminal_access = "none"` with `--force`, explicit closed-PTY refusal
  (`Refusal::Closed`, confirmed-no-write wording without claiming child exit
  or lease closure), incomplete-write vs post-write lease close
  (`terminal-ended` without claiming child exit), local lease-drainer failure
  (`terminal-unavailable`, uncertain delivery without attributing a lease
  closure to Orbit), incomplete vs complete EONW request write
  (`supervisor-unavailable`) and valid-but-unexpected EONW response
  (`unrepresentable-state`), paste acknowledged with Enter reply lost
  (`enter: false`, exit 1, uncertain JSON `detail` and stderr without
  `Enter was not sent`, alongside confirmed `typing-enter`/`busy-enter`
  keeping `Enter was not sent`), and key-2 post-dispatch uncertainty across
  both reply boundaries (ORBM 2 s timeout, local lease-drainer failure,
  post-write ORBM lease close, post-write EONW disconnect, and unexpected
  EONW response), plus an isolated installed observation opening a pending
  Codex question in a real pane with `eon pane send PANE --key shift+left`
  and delivering `--key escape`, `--key ctrl+c` and menu arrows (`--key down
  --key enter`) to real TUI prompts in both legacy and Kitty keyboard modes.
  Typed-ID cutover (`eon-tlam2`): the `eon` crate's
  `typed_id_cutover_refuses_live_legacy_and_delegates_dead_attach` must prove
  that a live v50 window admits no write or launcher execution and returns
  exit 4 with `delivery_uncertain: false` for `--key --json`. Runtime's
  `orbit_owned_request_guards_refuse_before_dispatch` must prove that a focused
  send with a malformed Orbit ID refuses with `malformed-action`.

## EON-C37 — Upgrades within 0.x

- **Status:** Planned (`eon-c8ytm`, approved by Lucca 2026-10-31, relayed by
  eon-overseer). It binds from the announcement: v0.2.0 (the beta
  announcement).
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's 2026-11-06 rule) by `eon-7cf0y.17`: older
  generations are stopped with the Reserved Stop.
  Amended on 2026-12-06 (approved by Lucca under `eon-57jc3`) by `eon-57jc3.1`: the migration floor resets to v0.2.0, the
  first beta; pre-beta aliases, renamed-table tombstones and their fixtures
  are removed.
  Amended on 2026-12-07 (approved by Lucca via eon-desk 12:59 BRT) by `eon-tmw1a` (owner: Lucca, 2026-12-06, pre-beta breaking-change audit
  `eon-g2x6p` MUST #1): stability tiers, the deprecation rule and the v0.2.0
  compatibility fixture. User value: from v0.2.0, people, scripts and agents
  can tell what they can build on, get a deprecation window before a stable
  interface goes, and an accidental break fails CI before it ships. Cost: 20
  production lines (6 Rust help-text lines, 14 Nix), 49 Rust test lines with
  a 104-line fixture, and 95 documentation lines.
  Amended on 2026-12-07 (approved by Lucca via eon-desk 12:59 BRT) by `eon-zj0fh` (owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p`
  MUST #5): built-in popups stay out of the `user-` namespace and within 16
  entries, and the fixture pins them. User value and cost: see EON-C10.
  Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-9ef7p.2`: ORB-C19's standalone Orbit interfaces are experimental. User
  value: outside apps can embed Orbit on a named tier. Cost of this amendment:
  documentation only.
  Confirmed on 2026-12-21 by eon-desk for `eon-0w5w1`, with no change to this
  text: running the person's own Atuin first fixes a bug and keeps the meaning
  of `shell.atuin`, and the `atuinPackage` argument is an addition.
- **Consumer:** People, scripts and agents that use Eon 0.x on x86_64 Linux on
  native Wayland and upgrade or roll back within 0.x.
- **Trigger:** Installing a later 0.x release over an earlier one at or above
  its declared migration floor, or rolling back to one.
- **Result:** A `config.toml` that loaded in the earlier release loads with
  the same meaning or, for a deprecated key, its documented replacement and a
  warning naming it. A removed key warns and never stops startup, unless
  ignoring it would widen access, run something the user did not configure,
  or lose data. A `[popups.<id>]` table for a built-in popup that a release
  lacks fails that release's startup instead of warning (EON-C9, EON-C10), so
  rolling back past the release that added a built-in means removing its
  table. A built-in popup added at or above v0.2.0 never uses the
  `user-` prefix and stays within EON-C10's 16 built-ins, so it never takes a
  custom `[popups.user-*]` ID or pushes a valid configuration past 32 entries.
  Eon never rewrites `config.toml` on its own. Durable state
  written at or above the floor is read or migrated, and the earlier file
  stays readable by the earlier release, so rollback within the floor loses
  no setting.
  Installing never stops live terminals, and the new `eon` lists older
  generations and stops them with EON-C11's Reserved Stop.
  - **Tiers.** Starting at v0.2.0 (the beta announcement), each documented
    interface has one tier, listed with its platforms in
    [Stability tiers](DISTRIBUTION.md#stability-tiers). Only stable
    interfaces carry this contract's promises, and only on x86_64 Linux on
    native Wayland. Reclassifying a stable interface to a lower tier keeps its
    existing guarantees and follows the deprecation rule below. Any release
    may change a preview interface, and `CHANGELOG.md` names each change. An
    experimental one may also go without a deprecation period. An internal one
    carries no promise: wire frames, component arguments, runtime and state
    paths, human-readable output, and anything no document lists.
    [ORB-C19](../orbit/docs/CONTRACTS.md#orb-c19--standalone-embedder-distribution)
    names the standalone Orbit interfaces that are experimental instead.
  - **Additive evolution.** A release extends a stable interface only with
    optional commands, flags, JSON fields and values, and settings whose
    defaults keep earlier behavior. JSON readers ignore fields and values
    they do not know; `config.toml` warns about a key it does not know,
    naming the key and file, and starts.
  - **Deprecation.** A stable command, flag, environment variable, JSON field
    or a JSON value the tier table lists as stable (such as an `error.code`
    value), exit status, configuration key or value, or Nix output is removed
    or changes meaning only after a published release deprecates it with a
    `Deprecated:` entry naming its replacement or migration.
    It keeps working for at least 60 days after that release,
    a key or value with a warning naming its replacement, and goes only in a
    later minor release whose `Action needed:` entry marks the break. Patch
    releases never break stable interfaces.
  - **Compatibility fixture.**
    `runtime/crates/eon-runtime/testdata/compat/v0.2.0.toml` records the
    stable v0.2.0 surface: each command path with its documented flags, the
    `error.code` values whose exit status is not 1 with their statuses, the
    configuration key paths, the built-in popup IDs and the custom popup
    prefix, and the Nix outputs `packages.default`, `packages.no-helix` and
    `apps.default` with their names and `eon` program. `eon-test` fails when
    a command or flag leaves the documented help, an exit-status mapping
    changes, a key or built-in popup leaves the schema or the prefix
    changes, and the flake checks fail when a Nix output changes; additions
    pass. The v0.2.0 CLI smoke tests below check pinned command lines at the
    Runtime parsers and the product update selector and parser, and exercise
    the remaining fixture rows with the built `eon`. The 1.0 parse corpus
    (`eon-igae.11`) still needs checks for the outer launch flag gate, the
    `events` dispatch, and whether a pinned flag is accepted but ignored.
    An entry leaves only in the release that removes it under the
    deprecation rule.
    Preview pins explicitly marked in the fixture (such as `config schema --json`'s
    `schema_version`) follow preview change rules rather than the 60-day deprecation rule.
- **Important failures:** A release that fails on, or silently changes the
  meaning of, a configuration that loaded at its floor; deletes migration code
  above its floor; rewrites user configuration without an explicit command;
  or removes or changes a stable interface or stable fixture entry in a patch
  release or without the deprecation above.
- **Owner:** Eon owns the promise, the release review against it, each
  release's declared migration floor and the compatibility fixture. Eon
  Runtime owns the configuration parsing, durable-state reading and lifecycle
  commands that carry it.
- **Boundary:** Not covered: how appearance and layout render; behavior that
  no document states; the ORBS and ORBF protocols, EONW beyond listing and
  stopping older generations above, and the component manifest format, which
  carry their own versions; internal helpers that no document lists; the
  unprefixed tool names inside terminals; Anima's styles and options; eonbase;
  the behavior of pinned tools such as Helix, Yazi and Nushell when their pins
  update; reattaching across presentation-incompatible releases, which needs the
  earlier release's executable (EON-C11); preview, experimental and internal
  interfaces; and every platform other than x86_64 Linux on native Wayland,
  including the macOS preview.
- **Proof:** `eon-embg6` #4974 records the seeded configuration corpus and
  its check; `eon-57jc3.1` reseeds it at the v0.2.0 floor. `eon-tmw1a` adds
  the compatibility fixture, its `eon-runtime` test and the `compat-v0-2-0`
  flake check. `eon-zj0fh` pins the built-in popup IDs and the `user-`
  prefix: the `eon-runtime` test loads prefixed and unprefixed custom popups,
  and `eon`'s schema test checks each built-in's `popups.<id>.*` rows.
  `eon-bilf4` adds its `[json]` reply keys, checked against their serializers.
  `eon-nnu42` pins the preview `config schema --json` version the same way.
  `eon-z0w0p` adds its `[events]` kinds and fields, checked the same way.
  `eon-9hp1w` adds the pinned-flag smoke tests `v0_2_0_pinned_runtime_cli_parses`,
  `v0_2_0_pinned_update_cli_parses`, and `v0_2_0_pinned_inline_cli_accepts`.
- **Open proof:** The durable-state migration corpus, one installed
  skip-version observation (floor release to new release), and one rollback
  observation per minor release.

## EON-C38 — Persistent workspace identity and host registry

- **Status:** Candidate (`eon-remote-workspaces-52i4.5`; text by Yu Sun in
  PR #3, approved by Lucca 2026-11-03 on `eon-remote-workspaces-52i4.4`).
  Slice 2a (`eon-remote-workspaces-52i4.5`, Yu Sun's PR #6) implemented it in
  Eon 0.1.22. The remote plan and acceptance matrix are in
  [`REMOTE-WORKSPACES.md`](REMOTE-WORKSPACES.md).
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): session IDs `sN`.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-08 (approved by Lucca, "2 we fix and push" and "ok", relayed by eon-overseer) by `eon-remote-workspaces-52i4.5`: recovery stays
  usable through a registry failure, registry work does not hold the
  supervisor's control loop, and startup and recovery registration retry a
  busy registry for up to two seconds.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-remote-workspaces-52i4.4`: restated as current behavior after
  slice 2a landed, naming the registry's format, the outcomes of a mutation
  and the limits that remain. No behavior changed.
  Amended on 2026-11-28 (approved by Lucca, relayed by eon-lead) by `eon-bq146`: an explicit command sets an invalid registry aside, and its
  failures name the failing path.
  Amended on 2026-12-07 (owner: Lucca, 2026-12-06, breaking-change audit `eon-g2x6p` MUST #3; approved by Lucca on 2026-12-07; user value: versioned object root for registry listing and lookup; LOC cost: shared with `eon-bilf4`, Rust +252 prod / +257 test, Doc +100) by `eon-bilf4`: CLI JSON
  for `eon session registry [ID]` and `set-aside` follows EON-C10's versioned
  roots (`{"schema_version":1,"registrations":[...]}` for list,
  `schema_version: 1` on single-ID and `set-aside` objects).
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: One typed ID addresses the same registration.
  Estimated shared Rust LOC: Child B, +362 production / +288 test.
  Typed projection proof remains open.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: a recovered session gets its saved persistent ID back after an exact Lookup.
- **Consumer:** Local Eon session clients and the host's ID-targeted session
  operations: the `eon session` commands and JSON (EON-C10), event
  subscribers (EON-C39) and Venus. Remote clients are planned under the
  reserved EON-C34.
- **Trigger:** Creating or renaming a session, including a new window's first
  session; listing or reading registrations; resolving a target by ID;
  detaching and reattaching; a supervisor restart that recovers live
  terminals.
- **Result:**
  - **Identity.** The host owns a durable, opaque session ID and a versioned
    registry, one for each user and state directory. An ID identifies the
    same registration across client and supervisor lifetimes. A registry
    never issues an ID twice, including after a failed or interrupted
    creation. In CLI and EONW an ID is `ps-` followed by 48 lowercase
    hexadecimal characters. A window's `sN` is a local handle, not durable
    identity; each window maps its handles to persistent IDs explicitly.
  - **Attributes.** Names and directories are attributes. Renaming keeps the
    ID; names need not be unique. Separate sessions may use the same
    directory, and one session may contain multiple directories. A stale or
    deleted ID is never rebound to a different session merely because its
    name or path matches.
  - **Registration first.** A new session, including a new window's first,
    obtains a confirmed durable registration before any of its terminals
    starts.
  - **Inspection.** Registry inspection can find registered identities
    independently of the current window's members. Registration is metadata,
    not proof that any terminal is running or that a recorded process may be
    signalled.
  - **Mutation.** Registry mutations are serialized across every supervisor
    and CLI process that uses the registry. A mutation succeeds only after
    its record is durably and atomically published; a reader sees the earlier
    record or the new one, never part of one. A mutation that does not
    succeed ends in exactly one of:
    - a definitive failure: no registration change was published; a durable
      allocator reservation may remain. A creation that fails after reserving
      its ID reports that ID, which is never issued again;
    - busy: the registry lock or this supervisor's registry worker is busy.
      No ID was allocated and no record was published for that request;
    - an uncertain result: a record was replaced, but its durability was not
      confirmed. Nothing is rolled back, retried or started on its strength.
  - **Durable format.** The registry is `$XDG_STATE_HOME/eon/sessions`, or
    `~/.local/state/eon/sessions` without it. Clients intended to share
    registrations must use the same state directory; another state directory
    is an independent registry. Format 1 is a directory of mode 0700 owned by
    the user that holds `registry.lock`, `allocator.json` and one `ID.json`
    per registration; `registry.lock`, `allocator.json` and registration
    files are regular files of mode 0600, and each JSON file is at most 8192
    bytes and carries its format number. Format 1 allocator fields are
    `format`, `namespace` and `sequence`; registration fields are `format`,
    `id` and optional `name`. The filename stem and `id` both use the 48 hex
    digits without the CLI/EONW prefix. Unknown fields are rejected. Supervisors and
    CLIs of different Eon builds use one registry at the same time, so a
    format changes only under a new format number. Version changes preserve
    the old durable file as the repository's durable format policy requires;
    no unknown version is silently overwritten.
  - **Recovery.** Recovery of already-live terminals under EON-C15 does not
    wait for registry availability. A recovered member without confirmed
    registration has no persistent ID; it remains usable by its window-local
    handle, and its registration error is visible to the person and the CLI.
    No transient value is presented as a persistent identity. Once the
    registry confirms a saved ID, the original member exposes that exact ID.
    Extras and degraded recovery use a fresh registration. Earlier registrations
    remain readable and a name is never used to guess membership.
    A saved ID is checked by exact Lookup. A recovered member without an ID
    uses Register. Synchronous worker submission failure clears that member's
    pending registration state. An explicit Start can retry that member.
    Starting another member leaves it idle. A registration already accepted
    with a reserved ID retains its one-shot confirmation Lookup.
  - **Availability.** Registry work does not hold the supervisor's control
    loop: unrelated inspection, attention processing and Stop remain
    serviceable while a registry operation is pending. Interactive create and
    rename return busy immediately. A new window's first registration and a
    recovered member's registration retry only definitive busy results on the
    registry worker for up to two seconds, with bounded backoff. Registry
    list and lookup use shared locks; mutations use exclusive locks. A
    registry that cannot be set up is a recovered member's visible
    registration error and blocks neither recovery nor control binding.
  - **Set-aside.** `eon session registry set-aside` acts only on a
    registry that exists and fails validation. It requires a state
    directory owned by the user that others cannot write, and that its
    group can write only when it is the user's own primary group. It locks
    the registry directory and, when present, its `registry.lock`, without
    waiting; checks after locking and again after validation, just before
    moving, that both are still the ones it locked; and renames the whole
    registry directory, unchanged, to a new sibling
    `sessions.set-aside-<unique>` in the same state directory with an
    atomic rename that never replaces anything; then it syncs the state
    directory and releases the locks. Nothing in the registry is created,
    rewritten, re-moded or deleted. A valid or absent registry, or a
    missing state directory (including one below an existing symbolic
    link to a directory), is left unchanged. It moves nothing when the
    state directory is owned by another user, cannot be opened, is reached
    through a dangling link or a link to a non-directory, or other users
    can write it; when the
    registry path is a symbolic link, not a directory, owned by another
    user or cannot be opened; when `registry.lock` is a link, not a
    regular file, owned by another user or cannot be opened; when the
    filesystem lacks atomic no-replace rename; or when the registry
    changes while it works; a held lock is busy. Any failure after the
    rename is an uncertain result that names the new path, and the move is
    never undone. First-time lock creation takes the registry directory
    lock before checking the directory's mode, validating and creating
    `registry.lock`, so no process of a build with set-aside can write to
    or create a lock in a registry that set-aside moves; when
    `registry.lock` exists, no process of any build can. Two narrow limits
    remain in the instant between the last check and the rename. Because
    no system call renames a directory by identity, a process the state
    directory trusts can replace the registry directory, and the
    replacement is what moves. And an already-running older build, which
    does not take the directory lock on first-time creation, paused after
    preparing an initially valid, empty, lockless registry when something
    else damaged it, can create and hold `registry.lock` before the
    rename. In both cases the post-rename inspection detects the mismatch
    or the unexpected lock, reports an uncertain result naming both paths,
    and deletes nothing; in the older-build case the paused process could
    still write by path into a newly initialized registry until it
    finishes. An older build whose `registry.lock` is removed while it
    holds it can likewise write by path into a newly initialized registry
    until it finishes. Detection is not complete for such an older build:
    if its lock creation is already in flight when the rename happens, it may
    add an empty `registry.lock` to the set-aside directory after a
    successful result; that process then fails its own lock check and
    writes nothing anywhere, and no original byte changes. These
    transitional windows end once running builds include set-aside. The
    next registration starts
    a fresh registry with a new namespace, so no ID of the set-aside
    registry is issued again, and nothing rebinds one. Supervisors are not
    contacted: live members keep their IDs as window-local targets;
    registry lookup, rename and in-place update of a member whose ID was
    set aside fail as for a missing registration; recovered members whose
    registration attempt has completed unsuccessfully stay unregistered
    until their supervisor next starts. Running terminals are unaffected.
- **Important failures:**
  - Unknown, stale or ambiguous targets, corrupt or unknown registry
    versions, unsafe ownership, modes or links, and persistence failures give
    explicit diagnostics rather than guessed targets or a replacement with
    the same name.
  - Every read validates the whole registry and names the failing path.
    Eon never repairs, rewrites or deletes what fails; malformed state
    stays in place for diagnosis until set-aside moves it out of use.
  - Registry failure authorizes no terminal stop, destructive cleanup,
    duplicate process launch or fallback local creation. An invalid
    non-temporary registry entry refuses registry operations: no new
    session or fresh launch without recoverable terminals succeeds until
    the registry is corrected or set aside. A failure that set-aside can
    resolve names it. Running terminals, their recovery and eonbase are
    unaffected.
- **Owner:** Eon Runtime owns persistent IDs, registry state and target
  resolution. Eon projects that authority through its existing command and
  picker boundaries. Orbit remains the authority for terminal and run state
  and lifecycle.
- **Boundary:** Identity and registry only.
  - The commands, JSON fields, failure codes and exit statuses are EON-C10's,
    the registration events EON-C39's, a window's members and `sN` handles
    EON-C33's, and recovery EON-C15's.
  - The registry holds no membership, layout, directory, process or liveness
    state. Restoring original membership and layout after a supervisor
    restart belongs to slice 2b (`eon-remote-workspaces-52i4.6`) and its
    amendments to EON-C15 and EON-C33.
  - Nothing deletes a registration or a reserved ID; set-aside moves them,
    with their whole registry, out of use. A temporary file left by an
    interrupted write is ignored, not cleaned. Forget is row I4 of the
    acceptance matrix.
  - No command repairs a registry, salvages records from one, or moves a
    set-aside registry back; set-aside is the only operation on an invalid
    registry.
  - No remote target, SSH transport, takeover or moving live work across
    hosts. A remote target will name its host and session ID, and one window
    uses one host (reserved EON-C34).
  - No terminal stop behavior and no process restoration after a reboot.
  - eonbase has no sessions and no registry.
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  Candidate evidence from `eon-remote-workspaces-52i4.5`, on
  x86_64 Linux, for the change landed as `a20504d` and `c5f40f0`:
  - Source checks on reviewed tree
    `e7a0f31932edde03091f7e68c1607f559648eeb1` (code tree
    `4eaa722ad0b5532e0fef5127417da688d2302fd4`): fmt and locked all-target
    clippy passed, and the whole-workspace `eon-test` passed 1075 tests with
    68 ignored. They include the registry's suite, and the supervisor,
    session-set, EONW codec and CLI integration tests named `c38_*`.
  - Installed observation of
    `/nix/store/b7hsww5x7bdslfzl2yb965h50ahaz8ih-eon-0.1.22` (EONW v38,
    built from that code tree) under a private headless Sway with an isolated
    Eon root: with a corrupt allocator, a mode-0755 registry, a held lock and
    an unresolved state directory in turn, a recovered terminal stayed alive
    and readable with a null `persistent_id` and a `registration_error`, a
    fresh creation exited 1, and a healthy restart registered a new ID.
  - The landed change built with `nix build .#default`, package suites
    included: `/nix/store/a9qf9fc46mc28fgjklk1b11sajjwlcyj-eon-0.1.22`.
  - **Environment:** x86_64 Linux. Automated: isolated `eon-test`. Installed:
    private headless Sway with an isolated Eon root.
  - **Evidence:** The source checks and installed observation above.
- **Open proof:** One installed observation of rows I1–I3 of the acceptance
  matrix in [`REMOTE-WORKSPACES.md`](REMOTE-WORKSPACES.md) on the beta
  candidate (`eon-igae.7`). Interrupted writes and lost replies stay proved
  by the fault-injecting tests, which an installed build cannot reproduce.
  Darwin is not claimed.
  Typed IDs (`eon-tlam2`): run
  `c38_registry_queries_are_read_only_and_independent_of_windows` and
  `c38_typed_ids_round_trip_through_workspace_and_events`.
  Confirm old format-1 bytes map to the same registration and the same live
  identity semantics through v52 projections.

## EON-C39 — Session events from the CLI

- **Status:** Candidate (`eon-ciwn.8`; contract approved in `eon-ciwn.1` by
  Lucca 2026-11-03, relayed by eon-overseer). `eon-ciwn.5` implemented the
  Runtime event projection, `eon-ciwn.6` the EONW v30 codec, `eon-ciwn.7`
  the supervisor subscriptions and `eon-ciwn.8` `eon events`.
  `eon-ciwn.9` implemented `eon pane wait`.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.6`: a snapshot's tabs cross as `TABS` messages, and tab and pane
  events carry the order of tabs and columns.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.5`: the
  workspace tab count is derived, the stream's busy list is uncapped and
  busy events carry `name`, and attention and busy events follow a terminal
  between popup and pane.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.5`: applying events rebuilds state only for
  streams without filters or filtered only by `--tab` or `--kind`, and the
  `queue` event is also sent when an entry's state changes.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.5`: a
  `--tab` stream does not rebuild workspace-wide values, and the text says
  which kinds a stream admits for rebuilding.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.7`: output has
  moved when the subscriber has read at least one write unit of up to 4 KiB
  since the last check.
  Amended on 2026-11-03 (approved by Lucca, relayed by eon-overseer) by `eon-ciwn.11`: the retained events are bounded by 8 MiB
  as well as by 1024 events.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing approval for this fix) by `eon-61efs.1`: Venus
  subscribes to learn of workspace changes promptly, and the events of a
  change caused by an EONW action are written before that action's reply.
  Amended on 2026-11-06 (approved by Lucca, relayed by eon-overseer) by `eon-7cf0y.22` (S3): `--generation` is removed.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): session IDs `sN` and `ambiguous-session`; EONW v36.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S2): `--session SESSION`, the `session` kind and its
  `session-created`, `session-renamed`, `session-closed` and `session-shown`
  events, and `sessions` and `session` in the stream's JSON.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): the heading names session events, and its prose says
  session for the product concept.
  Amended on 2026-11-08 (quoted direction approved by Lucca, "2 we fix and push", relayed by eon-overseer) by `eon-remote-workspaces-52i4.5`:
  EONW v40 initial and gap snapshots and session events carry the same
  local-handle/persistent-ID mapping and `registration_error` as ordinary
  inspection, including a null ID for an unregistered recovered member.
  Confirming registration for an already published recovered member emits
  `session-registered` with its local handle and confirmed ID. Registry presence
  alone never denotes live membership or recoverability.
  Amended on 2026-11-08 (approved by Lucca, "ok", relayed by eon-overseer) by `eon-remote-workspaces-52i4.5`: a failed registration
  emits `session-registration-failed` with its diagnostic so subscribers also
  see the failure state. A Registered event requires a confirmed ID, and a
  RegistrationFailed event requires a diagnostic.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: current EONW for subscriptions.
  Amended on 2026-12-07 (owner and approval recorded in EON-C23) by `eon-z0w0p`. User value and shared cost are recorded in EON-C23.
  Amended on 2026-12-07 (approved by Lucca via eon-desk) by `eon-ciwn.9`:
  `pane wait`'s `done` outcome is renamed `settled`.
  Amended on 2026-12-10 (approved under the owner's delegation) by `eon-ciwn.9`: EON-C39 `settled`. Under `--until settled`, the target's pane or popup closing while the
  window runs counts as settled.
  Amended on 2026-12-10 (approved under the owner's delegation) by `eon-ciwn.9`: EON-C39 `closed` field. The `attention`
  event a close sends carries `closed`.
  Amended on 2026-12-10 (approved by the owner) by `eon-ciwn.9`: EON-C39 `eon pane wait` experimental tier.
  Amended on 2026-12-11 (direction approved by Lucca on 2026-12-06, Rex API comparison, exact text approved under the owner's delegation on 2026-12-11) by `eon-tlam2`: Event filters reuse typed session targeting.
  Estimated shared Rust LOC: Child B, +362 production / +288 test.
  Typed filter proof remains open.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: `recovery-degraded` and `checkpoint-failed` events, and `tab-directory` reports a change of the content state.
- **Consumer:** An agent or script running as the person's user, in an Eon
  terminal or outside one, that must notice session and attention changes
  without polling: an overseer answering its tab's questions (`eon-ciwn.4`),
  `eon pane wait`, and a person's own notifier (`eon-sixj`). Venus also
  subscribes, once per window, so that it re-reads the session when it
  changes instead of at its next `Inspect` poll.
- **Trigger:**
  - `eon events [--json]`, with:
    - EON-C10's `--window` selection and `EON_TERMINAL`
      validation;
    - the filters `--session SESSION`, `--tab TAB`, `--target ID`,
      `--kind KIND` (`session`, `tab`, `pane`, `popup`, `attention`,
      `queue` or `busy`) and `--state STATE` (an EON-C31 state as the CLI
      spells it), each repeatable;
    - `--after STREAM:SEQ`;
  - `eon pane wait TARGET --until settled|needs-input|attention|ended
    [--timeout SECONDS] [--json]`.
- **Result:**
  - **One subscription.** The CLI sends one `Subscribe` request through the
    current EONW protocol (EON-C10).
    The supervisor either refuses it with an ordinary EONW `Failure` reply
    and closes the connection, or answers `SUBSCRIBED` and keeps the
    connection open for `TABS`, `EVENT`, `GAP` and `END` messages. A
    `SUBSCRIBED` or `GAP` message carries every field of its snapshot but
    `tabs`, and the number of `TABS` messages that follow it: one per
    session with admitted tabs, each holding that session's tabs. Every
    message thus fits EON-C10's 2 MiB frame ceiling, and the CLI joins a
    snapshot's messages into one snapshot line. Every message is one
    length-delimited EONW frame; EOF never frames a message.
  - **JSON stdout.** For `eon events` with recognized `--json` and output
    produced by this build, stdout consists of complete newline-delimited
    JSON objects, subject to the output failures below. Its complete output
    is one EON-C10 error (`{"schema_version":1,"error":{"code":...,"detail":...}}`)
    for argument or pre-frame transport failure, one `refusal`, one `end`
    during initial tab assembly, or one `snapshot` followed by zero or more
    `event` or `gap` frames and a final `end` on orderly termination.
    After a snapshot, connection loss ends the prefix with exit 4 and stderr. Interrupt or closed stdout
    may also end any prefix, including empty stdout. Output write failure
    can truncate the last line. EON-C11 Routing passes other launchers'
    stdout, stderr and status through verbatim.
  - **Snapshot, then events.** The five frame types carry integer
    `schema_version: 1` and a string `type`. A `snapshot` frame has
    `stream`, `seq`, `resumed`, `generation`, `window`, `caller`,
    `created_build`, `active_build`, `sessions`, `tabs`, `attention_queue`
    and `busy`. Its non-null `window` is the EON-C23 ID. The state covers
    every session the filters admit:
    - `sessions` holds each session as `eon session ls --json` lists it,
      plus its `active_tab`;
    - `tabs` holds each tab as `eon session --json` writes it, with its
      panes, popups and attention objects, plus its string `session_id`;
    - `attention_queue` holds the EON-C31 queue in order as
      `{session_id, tab_id, target, state}`, all strings;
    - `caller` is null or `{terminal, tab, pane, popup}`. The first two
      fields are strings and exactly one of `pane` and `popup` is a string;
      the other is null.
    - `busy` is null or `{terminals, omitted}`, with `omitted` equal to 0
      and no calling terminal or 32-terminal bound. Each item at
      `busy.terminals[]` or `snapshot.busy.terminals[]` holds string
      `session`, `tab`, `terminal` and `name`, and `pane` and `popup`
      with one string and one null as in `caller`.

    `tabs[].directory`, `snapshot.tabs[].directory` and tab events'
    `tab.directory` hold a UTF-8 string or, for a non-UTF-8 Unix path, its
    ordered array of byte integers (0–255), as in EON-C10. The shared pane
    and popup projections omit Orbit endpoints. Event entity objects and
    scalar identities use separate keys at the event root. Each `event`
    frame carries `seq`, `kind`, and the event name in `event`, along
    with its payload. `seq` is the supervisor's event counter and
    rises by one per event before filtering, so a filtered stream skips
    numbers without losing events.
  - **Applying events.** For a stream without filters, or filtered only by
    `--tab` or `--kind`, applying its events in order to its snapshot gives
    the Runtime's state, after the last event, for the kinds the stream
    admits; a stream without `pane`, for example, never sees `pane-closed`.
    A pane's or popup's `attention` field belongs to the `attention` kind,
    and the window order of the busy list and of the tab groups stays current
    only when `session`, `tab`, `pane` and `popup` are all admitted. Under
    `--tab` or `--target`, `session` and `queue` count as admitted only
    when `--kind` names them. In a `--tab` stream the named tabs and their
    panes and popups stay current, but session-wide values are not
    rebuilt: a session's `active_tab`, the order of other tabs, the queue unless `--kind` names `queue`,
    and the busy list's window order; a consumer reads `eon session --json`
    for them. Under `--session`, `--target` or `--state` the stream is a
    change feed for the objects it admits, and a consumer reads
    `eon session --json` for full state. The tab `attention_rollup` and the
    session `attention`, `recency` and `tabs` are derived values that no
    event names; a consumer recomputes them or reads `eon session ls`. A
    session's `active_tab` follows `tab-activated`. Changes within one
    supervisor loop turn coalesce, and EON-C31 already coalesces attention
    between polls.
  - **Events.**
    - `session`: `session-created`, `session-renamed`, `session-closed`,
      `session-shown`, `session-registered` and `session-registration-failed`,
      each with `session_id` and a `session` object as in the snapshot.
    - `tab`: `tab-created`, `tab-moved`, `tab-directory`, `tab-closed` and
      `tab-activated`, each with `session_id`, `tab_id` and a `tab` object.
      `tab-created`, `tab-moved` and `tab-closed` also carry `tab_ids`, the
      session's ordered array of string tab IDs.
      `tab-directory` reports a change to the directory or its content state,
      including an inert tab gaining its first pane.
    - `pane`: `pane-created`, `pane-moved`, `pane-renamed`, `pane-ended`,
      `pane-closed` and `pane-selected`, each with `session_id`, `tab_id`,
      `pane_id`, `terminal` and a `pane` object including EON-C10's
      nullable `tag`. A change to the pane's
      label, pin or tag emits `pane-renamed`, including a tag-only change.
      Each `pane` event, `pane-renamed` included, also carries `columns`, the
      tab's columns in order as `{panes, expanded}` with pane IDs.
    - `popup`: `popup-created`, `popup-shown`, `popup-hidden` and
      `popup-closed`, each with `session_id`, `tab_id`, `popup_id`,
      `terminal` and a `popup` object.
    - `recovery-degraded` and `checkpoint-failed` carry the bounded recovery
      diagnostic or the affected IDs and durability. Initial and gap snapshots
      expose the same fields under the [recovery contract](LOCAL-SESSION-RECOVERY.md).
    - `attention`: `session_id`, `tab_id`, `pane_id` and `popup_id`
      (one null), `terminal`, `previous` state (null when it had none) and
      its full EON-C31 `attention` object (null when it has none). It is
      sent at most once per terminal per supervisor loop turn, when any
      field of that object changes: a poll reply, a focus or attaching
      Venus that sees a raise, and the stale threshold passing each change
      it in their own loop turn. It is also sent, with `previous` equal to
      its state, when its terminal's pane or popup changes, as when an Agent
      popup is parked into a pane. When the terminal leaves with its pane or
      popup while it has attention, its null `attention` carries
      `"closed": true`; a terminal with none sends no event then. Every other
      `attention` event leaves `closed` out, and older readers can ignore it.
      `pane wait` keeps the last attention across a `closed` null, and a null
      without it is the last attention object.
    - `queue`: the whole queue, as the snapshot carries it, when any entry
      changes: its order, its membership or an entry's state.
    - `busy`: `session_id`, `tab_id`, `pane_id` and `popup_id` (one null),
      `terminal`, boolean `is_busy` and string `name` present only while busy.
      These IDs and the other event identity fields are strings when non-null. It
      is sent when the terminal becomes busy or idle, and while it stays busy
      when its `name`, pane or popup changes. The calling terminal is never
      reported, as EON-C11 excludes it.
  - **Latency.** An event is written within one supervisor loop turn of the
    Runtime state change it reports. The events of a change made by an EONW
    action are written before that action's reply to each subscriber with no
    earlier events still pending; a subscriber that is behind receives them
    after its pending output. An attention change reported by a program is a
    Runtime state change when the poller receives it (at most 2 Hz, EON-C31).
  - **Filters.** The Runtime applies them. Different flags combine with
    AND; repeats of one flag combine with OR. Without filters the stream
    covers the whole window.
    - `--session SESSION` resolves once, when subscribing, using EON-C33's
      local ID, persistent ID or explicit name grammar. IDs do not fall
      through to names. The stream uses the EON-C23 and EON-C38 forms for
      window and persistent IDs.
    - `--tab TAB` requires a canonical `tN` ID.
    - `--target ID` requires a canonical `pN` or `uN` ID and follows the terminal
      that ID names when subscribing,
      so an Agent popup parked into a pane (EON-C10) stays admitted as that
      pane. A followed target is gone when its terminal ends or its pane or
      popup closes, whichever comes first.
    - An `attention` event passes `--state` when its new or its previous
      state is listed.
    - `session` and `queue` events pass a `--tab` or `--target` filter
      only when `--kind` names them.
    - When every session, tab and target that the filters name is gone,
      the stream ends with `{"schema_version":1,"type":"end","reason":"targets-gone"}`.
  - **Gaps.** A subscriber may hold 1 MiB of pending event output; snapshot,
    `TABS` and gap frames do not count against it. When pending events pass
    that bound, the Runtime drops them. Once the subscriber reads again, the
    Runtime sends a gap the CLI prints as `{"schema_version":1,"type":"gap",
    "seq","reason":"overflow","snapshot":{...}}`. Its `seq` is the current
    event counter. Its `snapshot` holds the same `generation`, `window`,
    build IDs and state keys as a fresh snapshot. Live events follow.
    Events are never skipped silently.
  - **Resume.** `--after STREAM:SEQ` resumes when STREAM names this supervisor
    process, SEQ is not above its current event counter, and the events it
    retains still hold every event after SEQ. It retains its last 1024 events,
    or fewer while those take more than 8 MiB as EONW frames. The snapshot
    line carries `"resumed":true`, `seq` equal to SEQ, and null
    `created_build`, `active_build`, `sessions`, `tabs`, `attention_queue`
    and `busy`. The matching events after SEQ follow. Otherwise the snapshot
    carries `"resumed":false`. STREAM identifies one supervisor execution,
    not a PID or generation. A restarted or recovered supervisor under the same
    generation (EON-C15) begins a new STREAM. Planned Update also begins a new
    STREAM even with unchanged PID/generation.

    S2a supplies the `updating` codec value and current CLI/transport handling.
    The actual pre-exec ending, new-execution restoration, mutation-dedup
    preservation and native transition are planned under `eon-t3fyd.10/.11`.
    Those outcomes are not proved by S2a's codec tests. `pane wait` never
    resumes into a new STREAM: an `updating` end exits 1 and a lost
    connection exits 4, and a wait started again tests the new stream's
    snapshot.
  - **End.** An orderly close prints `{"schema_version":1,"type":"end","reason",...}`
    and EOF. If END arrives while collecting the initial or gap tab messages,
    the CLI prints the end without the incomplete snapshot or gap.
    Its reasons are:
    - `ended`, with `generation`: Stop, quit or the window's final close;
      the CLI exits 0;
    - `targets-gone`: under Filters; the CLI exits 0;
    - `too-slow`: under Important failures; the CLI exits 1.
    - `updating`: a planned ownership transition, not an ended lifetime; the CLI
      exits 1 and a waiter must not treat it as predicate success. S2a defines
      the value; emission during Update is planned under `eon-t3fyd.10`.
  - **Human output.** One line per message:
    - an event prints `seq`, the event name and its identities, and for
      `attention` its `state`, `app` and `name` only, as EON-C31's human
      projection;
    - a snapshot or gap line prints `seq`, the stream and its counts of
      sessions, tabs and terminals;
    - an end line prints its reason.
  - **`eon pane wait`.** It is experimental under EON-C37: any release may
    change or remove it without a deprecation period, and `CHANGELOG.md`
    names each change. It subscribes filtered to TARGET, a pane or popup
    ID that it follows as `--target` does, and tests its predicate on the
    snapshot, on each gap's snapshot and on each event:
    - `settled`: the target's attention state is needs input, error,
      finished or idle, or, while the window still runs, its terminal ended
      or its pane or popup closed (Eon removes a pane or popup whose
      terminal exits, so the stream reports both as a close); no attention,
      `working`, `background` and `unavailable` are not settled, so a wait
      started before the agent's first report does not return at once, and
      the window ending is never settled but `target-gone`;
    - `needs-input`: its attention state is needs input;
    - `attention`: its attention state is needs input, error or finished,
      the states the attention queue holds;
    - `ended`: its terminal ended, its pane or popup closed, or the window
      ended.

    It exits 0 with the target's last attention object (JSON) or state
    (human). Without `--timeout` it waits until the predicate holds or the
    target is gone.
  - **Side effects.** Subscribing and waiting change no session, tab, pane
    or popup selection, shown session or popup, or desktop focus, and
    never count as an attached Venus, so they never make a raise seen.
- **Important failures:**
  - Local caller or target resolution failures and EONW `Failure` replies
    during subscription setup produce one
    `{"schema_version":1,"type":"refusal","error":{"code":...,"detail":...}}`
    on stdout with empty stderr: exit 1 for `subscriber-limit`,
    `ambiguous-session` and `ambiguous-window`, exit 3 for EON-C10's
    missing/stale failures (including `unknown-caller` and
    `ambiguous-window-id`), exit 4 otherwise.
  - Exit 1 after subscribing:
    - `too-slow`: when a subscriber's pending output has not moved for
      30 s, the Runtime drops its unsent whole frames, writes what it can
      of any partly written frame and of an `end` with reason `too-slow`
      without waiting further, and closes the connection. Output has moved
      when the subscriber has read at least one write unit of up to 4 KiB
      since the last check. The CLI exits 1 with `too-slow` when that `end`
      arrives complete, and otherwise exits 4 as a lost connection;
    - `wait-timeout`.
  - Exit 3 `target-gone`: `eon pane wait`'s target
    closes, its terminal ends, or the window ends before the predicate
    holds. Under `--until ended` each of these succeeds instead, and under
    `--until settled` so does a close or terminal end while the window runs;
    the window ending is `target-gone` under `settled`. It is distinct
    from a target missing when subscribing, which is EON-C10's missing or
    stale failure.
  - Exit 2: invalid arguments, including a malformed `--after`. If JSON is
    recognized under EON-C10, stdout holds its `invalid-arguments` object.
  - Exit 4: unreachable or incompatible supervisor, or connection loss or
    invalid EONW before a complete `end`. Transport failures before any
    frame use EON-C10's `supervisor-unavailable` object. After a snapshot,
    they write the diagnostic to stderr and append no stdout frame.
  - Exit 130: interrupt. Closed stdout exits 0 quietly. Other stdout
    failures exit 1 with a stderr diagnostic and no additional stdout write.
  - A slow or stalled subscriber never delays a request, another
    subscriber, the attention poller or Stop.
- **Owner:** Eon Runtime: the event projection, sequence, retained events,
  filters, subscriber bounds and CLI projection. Its canonical EONW package
  owns the `Subscribe` action and the `SUBSCRIBED`, `TABS`, `EVENT`, `GAP`
  and `END` messages in the current EONW protocol (EON-C10).
- **Consumes:** EON-C10 (subscriptions introduced in EONW v30
  by `eon-ciwn.6`, targeting, exit codes),
  EON-C31 (attention records, the queue and its CLI visibility), EON-C11
  (busy terminals, generations), EON-C23 (window and supervisor start time)
  and EON-C33 (sessions).
- **Boundary:** None of the following:
  - terminal content beyond what `eon session --json` already carries
    (EON-C10's listed exceptions): no screen content (EON-C35 owns reads)
    and no input (EON-C36);
  - an agent's menu options: OSC 7501 (ORB-C15) does not carry them, and a
    consumer reads them with `eon pane read`;
  - quotas or sidebar visibility;
  - Venus presentation: Venus renders from `Inspect`, re-reading it when an
    event arrives and every 250 ms as a fallback, and uses an event itself
    only to stop presenting a popup that was hidden;
  - events across a supervisor restart (a new STREAM starts with a
    snapshot);
  - remote or MCP exposure (`eon-ciwn.3`);
  - per-subscriber authorization: the socket stays private to the user, and
    `[agents] terminal_access` does not apply because no screen content or
    input crosses;
  - action discovery (`eon-cli-action-discovery-ogzi`), whose later `wait`
    consumes this subscription.
- **Proof:** Historical evidence for the prior interfaces follows. Typed-ID
  proof is pending below.
  `eon-ciwn.8` source checks on tree
  `1f65e1be9459f147b60ec9fc45e165eae877b167`, x86_64 Linux: fmt and
  all-target clippy for Eon Runtime and Eon passed; isolated `eon-test` passed
  116 CLI integration tests and 297 Runtime tests (one pre-existing ignored).
  On 2026-11-07, built tree `014bbc6af53a525551fb9f4968d90d318bfb5af1`
  with `nix build .#default` into an out-link and ran from that store path:
  `/nix/store/ikaimansr6f9bbzh1zpcv05lc3a14i94-eon-0.1.21`, EONW v37,
  on x86_64 Linux under private headless Sway 1.12, a fresh HOME and an
  isolated Eon root. Real Claude Code 2.1.303 on Haiku asked a question in
  tab `t2`; `eon events --json --tab t2 --kind attention --state needs-input`
  emitted an `attention` event with `kind: question` in its attention object
  in 127 ms (line receipt minus `attention.changed_at`). The private terminal
  displayed the same question and choices. The embedded skill matched its
  source. Claude's exact PID and all isolated processes were stopped;
  the live profile and user's windows were untouched. This installed proof
  covers Linux; Darwin subscription/slow-reader behavior is not claimed here.
  - **Environment:** x86_64 Linux. Automated: isolated `eon-test`. Installed:
    private headless Sway 1.12 with a fresh HOME and an isolated Eon root.
  - **Evidence:** The source checks and installed observation above.
- **Open proof:** `eon-ciwn.9` implements and proves `eon pane wait` with a
  real agent pane. Installed Darwin subscription/slow-reader proof remains
  open; this contract is Candidate.
  Typed IDs (`eon-tlam2`): run
  `typed_request_targets_reject_wrong_kinds_on_both_sides` and
  `c38_typed_ids_round_trip_through_workspace_and_events`
  for tagged filters, stale versus named matches and typed subscription
  snapshots.

## EON-C40 — Managed agent admission and execution

- **Status:** Planned (`eon-eon-agent-lr8sx`; indexed by
  `eon-eon-agent-lr8sx.22`), approved on 2026-11-07 by Lucca ("i agree",
  recorded on the parent epic at 17:23Z), following the delegated review
  recorded in `eon-eon-agent-lr8sx.1`.
  Amended on 2026-11-12 (approved by Lucca's "you decide" over eon-desk's yes, relayed by eon-overseer) by `eon-eon-agent-lr8sx.22`, comment 7406.
  Lucca removed the v0.2.0-cut hold on 2026-11-12
  ("remove this rule / add eon agent to the queue", relayed by eon-desk).
  Slices retain their actual prerequisites and contract-approval gates;
  runtime proof is pending.

  Amended on 2026-11-13 (approved by eon-overseer under Lucca's delegation, per the bead) by `eon-eon-agent-lr8sx.27`: the first delivered form of `eon agent` is rota's code moved unchanged into the Eon workspace.
  Until the clean-port slices (`.2` to `.16`, deferred) land, `eon agent`
  keeps rota's commands, arguments, output, exit codes, decision records and
  admission rules exactly, rather than the Trigger and Result text below;
  its configuration is read from Eon's configuration home, falling back to
  rota's file while Eon's is absent, and output names the file read. The Agent popup uses it on Linux when an agent configuration source exists
  (`.28`), retaining the built-in popup path on macOS and without agent
  configuration. Slice `.28` extends the moved CLI with `launch --popup`
  and optional backend `popup_command` argv so managed popup starts retain
  resume behavior without a prompt argument. `launch` and `run` refuse a brief
  that is empty or only white space with exit 2, before they read a quota, and
  `launch` before it creates a pane. Other moved CLI behavior is
  unchanged. It reads quota from Eon's own facts in process (`.29`). The Trigger and Result below stay the
  later target; each deferred slice, when picked up, is rewritten as an
  improvement on the moved code. Proved clauses are only those the move's
  beads prove.

  Amended on 2026-11-19 (bounded stale fallback, approved by Lucca 2026-11-19 via eon-desk) by `eon-ots4r`: clause 3 below. It is proved by
  `readings` unit tests (`stale_needs_a_newer_claude_failure`,
  `freshness_admits_a_stale_reading_only_under_thirty_minutes`,
  `a_stale_reading_still_enforces_limits`,
  `past_the_bound_rereads_without_refreshing`,
  `a_stale_reading_admits_one_launch_per_observation`) and
  `native_quota_store_admits_one_launch_on_a_stale_claude_reading`; that
  bead's commit is its revision.

  Amended on 2026-11-20 (approved by eon-lead under Lucca's delegation) by `eon-eon-agent-lr8sx.39.3`: clause 6 below is replaced. It is proved by
  `tests/projects.rs` and the `projects::tests`, `command::tests` and
  `readings::guard_tests` unit tests in `eon/crates/eon-agent`; that bead's
  commit is its revision.

  Amended on 2026-11-20 (approved by eon-lead under Lucca's delegation) by `eon-eon-agent-lr8sx.39.4`: clause 7's waiting and exit codes and the popup
  exit text below take effect, proved by `tests/wait.rs` and the
  `wait::tests` unit tests in `eon/crates/eon-agent`; that bead's commit is
  its revision.

  Clause 7's `--json` hold and refusal reasons and clause 8's headless
  receipts take effect with `eon-eon-agent-lr8sx.39.5`. The
  `tests/wait.rs` and `tests/run.rs` suites in `eon/crates/eon-agent`
  and the bead's isolated Linux profile runs prove those surfaces. The
  bead's commit is its revision.

  Amended on 2026-11-17 (approved by eon-lead under Lucca's delegation; its policy clauses carry Lucca's 2026-11-16 rules) by `eon-eon-agent-lr8sx.39`. Each clause takes effect when the named child lands and is proved
  only by that child's proof; until then the moved behavior above stands.

  1. **Core and host** (`.39.1`). The managed-agent core is the `rota`
     library in `eon/crates/eon-agent`, whose only source is this repository.
     It depends on no Eon crate and also builds as a standalone `rota`
     binary; publishing it is gated by `eon-eon-agent-lr8sx.40`. `eon agent`
     is Eon's host over it: the host supplies the program name used in usage
     and every message line (`eon agent:`), Eon's `agent.toml`, Eon's quota
     facts in process, and which optional surfaces it offers. Every backend
     belongs to an account (`account`, by default its name); backends that
     draw on one subscription account declare the same one. Every quota
     reading reports its account and `observed_at`, when the provider data was
     fetched, as its reader reports it. Eon's quota facts come from the calling
     terminal's window. For a provider that window does not supply, because it
     cannot answer for any reason (it runs another EONW, cannot be reached, or
     there is none) or has no facts for that provider, they come from the quota
     store that window supervisors share, with the failure state kept beside
     it, read without calling a provider (`.39.12`). Like the quota chips
     (EON-C27), this assumes one account per provider for each Eon state
     directory. Each reading names its source, and a provider is unreadable
     only when no source has it.
  2. **Order** (`.39.2`). Admission picks the first eligible backend in
     configured order; nothing rotates. `--only` restricts candidates for an
     explicit single-backend run; fleet callers do not use it to choose
     between accounts. The implement fallback is unchanged. The person's
     Agent popup keeps its `popup_backend` pin, which takes precedence over
     configured order for popup launches only.
  3. **Fresh readings** (`.39.2`). The quota reader contract carries
     `observed_at`, the time the provider data was fetched. For a backend that
     sets limits, an admission consumes (account, observed_at). A later
     admission for that account needs a later `observed_at`: it reads again
     (running a configured refresh where one exists) and holds when it is
     unchanged. An unreadable reading holds, and a reading without
     `observed_at` counts as unreadable. When Eon's newest Claude read failed
     after the last good Claude reading, that reading still admits while it is
     under 30 minutes old when admission reads it (`eon-ots4r`): it is marked
     stale, with its age and the failure, in status and decision output; it never
     passes the configured limits; and it still admits only one launch. At 30
     minutes or older it holds, after one in-process re-read and without a
     refresh. A Claude failure older than the last good Claude reading does
     not hold; any other failed reading holds. `--dry-run` reads but consumes
     nothing. Backends without limits keep their existing
     `allow_unknown_quota` behavior.
  4. **Windows** (`.39.2`). A window that a role's limits name must be in the
     reading, or admission holds, unless the backend declares that window
     absent (`absent_windows`). A window used at or above its `max_used`
     holds. `allow_missing` is removed; `allow_unknown_quota` is invalid on a
     backend that sets limits; a backend that sets limits declares `account`.
  5. **Leads** (`.39.2`). Lead launches are exempt from the quota gate
     entirely: role `lead` reads no quota, consumes no observation and checks
     no limits; the backend's enabled state, guard, account check and caps
     still apply. It is admitted only by `launch`, in the calling terminal or
     in a pane that `launch --pane` starts, refused for `run`, and recorded in
     the decision log. It marks lead launches by convention, not as a security
     boundary.
  6. **Projects** (`.39.3`). `[projects.NAME]` extends the table `retire` uses.
     `launch` and `run` select it with `--project NAME`, or else by the working
     directory's repository: the main checkout of the git repository or linked
     worktree holding it, matched against the project's `repo`. An unknown
     `--project` is refused; a directory in no project's repository selects
     none and behaves as before. The person's Agent popup (`--popup`) never
     selects a project. A profile sets live-agent caps in total, per role and
     per backend. A live agent is one that `launch` or `run` admitted for the
     project and whose process, identified by its PID and start time at
     admission (the agent itself for `launch`; the supervising `run` or its
     run's leader for `run`), still runs as the same user; leads are neither
     counted nor capped, and a cap hold names the live PIDs. A reached total or
     role cap holds before any quota is read, and a backend at its project cap
     is skipped with that reason. A role's guard runs in the working directory
     before selection and holds with its reason when it fails: the first
     non-blank line of its error output, cut to 200 characters with control
     characters replaced, the one probe output copied to diagnostics. A role's
     command overlays are keyed by the command's executable name, so one overlay
     applies to every backend the role can pick that runs that executable and
     never pins an account; a role with overlays picks only backends whose
     executable it names. An overlay is inserted at the command's `{overlay}`
     argument. Launch and `run` commands both accept `{name}` (from `--name`)
     and `{add_dirs}` (from `--add-dir`); launch commands expand it through the
     backend's `add_dir` template, and `run` commands through `[backends.run]
     add_dir` as before.
  7. **Waiting and exits** (`.39.4`). `launch` and `run` accept
     `--wait DURATION`: admission retries with new readings and its
     configuration re-read until it admits or the deadline passes, and sleeps
     up to `wait_retry_seconds` between attempts, never past the deadline, with
     no ordering among waiters; without `--wait` it makes one attempt. A hold
     (quota, a consumed observation, cap, access checks (guard, account check,
     required files), project cap, a busy admission lock, or the wait deadline)
     exits 75; a refusal that waiting cannot change (no enabled backend serves
     the role, the options or the working directory; an unknown project or
     `--only` backend) exits 69; invalid input or configuration exits 2; I/O or
     launch failure exits 1. `--pane` keeps forwarding EON-C10's 3 and 4. Every
     hold and refusal names its reason on stderr and in `--json`.
  8. **Receipts** (`.39.5`). `run` prints a JSON started receipt and then a
     finished receipt on stdout, naming the run, its log path and its exit
     code; its own exit carries the provider's status, and 124 on timeout.
  9. **Panes** (`eon-4q2ww`, fleet/experimental, Eon host only, marked
     experimental in `eon agent --help`). `eon agent launch --pane --name NAME
     [--tab TAB] [--project NAME] (--brief FILE | <prompt-file>) [--bead ID]
     [--json]`, with `launch`'s other options
     (`--role builder|reviewer|lead|implement|review`, `--model ID --effort LEVEL`, `--level medium|high`, `--cwd DIR`,
     `--only BACKEND`, `--add-dir DIR`..., `--wait DURATION`), starts one
     agent in a new pane. It validates `--name` (`<= 24` chars) and `--bead`
     (when given, matching Eon's pane-tag rules), resolves the brief, `--cwd`
     (default current directory), and each `--add-dir` against the caller,
     canonicalizes the selected config file before reading it, and validates
     the anchored private state directory before touching admission state.
     Relative `state_file`, `log_file`, `trusted_settings`, `required_files` and
     `excluded_roots` paths resolve against the caller's directory in both
     processes. An empty path is left as it is. The brief and `--cwd` are
     canonicalized against the caller's directory before pane creation, a
     resolution failure precedes it, and `--pane` with `--dry-run` is invalid
     before creating anything. It then pre-checks admission before creating any
     tab or pane — including quota floors, configured refresh and stale
     `>= 30 min` re-reads, caps,
     and decision-log recording of early `69` refusals and `75` holds
     synchronized under the admission lock (without spending an observation,
     recording a pick, or applying `trusted_settings`/`prepare`); a hold exits
     75 and a refusal 69, and neither creates a pane. On pre-check admission it
     reads the session and places the pane. `--tab T`, given at most once, runs
     `eon pane create --tab T --json --no-focus -- <argv>`, and `--project` then
     only selects the profile. `--project` without `--tab` runs the same command
     for the first non-pending (`pending == false`) tab whose directory
     canonicalizes to `[projects.NAME].repo`, or, if none exists, `eon tab
     create --dir REPO --json --no-focus -- <argv>` (spawning no default shell
     pane). With neither it runs `eon pane create --json --no-focus -- <argv>`,
     which EON-C10 places in the caller's tab, and the profile follows the
     working directory's repository. Placement never changes `<argv>`. The
     active tab, selection, shown popup and desktop focus stay unchanged, with
     EON-C10's first-pane exception in an empty tab. `<argv>` is the configured
     `[pane].wrapper` (with `{name}`, `{bead}`, `{model}`, and `{effort}`
     filled, empty when omitted), if any, followed by `eon agent launch` with the canonical config, caller base,
     and resolved paths and without `--pane`, `--json`, `--bead`, or `--wait`;
     that inner launch admits (non-blocking lock) and execs as `launch` does.
     The create call uses a timeout covering Runtime's full create lifecycle. A
     create call that cannot start `eon`, exits 2 or 3, or fails with
     `caller-required` or `choose-directory-first` created nothing, and keeps
     its exit status, with `eon`'s own code when it gave one. After any other
     failure a pane may exist. Exit 4 keeps its code and status, and the rest
     exit 1 (`pane-create-indeterminate`). Both say that a pane may exist and
     that a retry can start a second agent. The command pins `--name` as the
     pane's name and `--bead` (when given) as its tag via `eon pane rename`,
     then polls `eon session --json` up to `[pane].check_seconds` (2 to 3600, default 90) for
     `attention.state == "working"`. Eon CLI failures exiting 3 or 4 are
     forwarded with its code and exit status, except `unknown-pane` from `pane
     rename` (which checks the inner outcome first and otherwise maps to exit 1
     `agent-not-working`) and any post-create failure where an inner outcome
     handback was already written. Every failure after the pane ID is known
     names the pane in its detail and, with `--json`, in `error.pane`. A pane
     that stays open in `needs-input`, `error`, or `finished`, or does not
     report `working` in time, stays open for inspection; a pane whose command exits is removed by Eon (EON-C10);
     both exit 1 naming the pane and state, with `--json` as
     `{"error": {"code": "agent-not-working", "detail", "pane"}}`. If the
     inner admission holds or refuses (reported through an owner-only,
     no-clobber handback file, re-checked before returning any post-create
     failure), the command closes that pane and confirms it is gone before
     exiting 75 or 69 with `reasons` on stderr and in `--json`, so a clean
     hold or refusal leaves no pane; if close fails and the pane cannot be
     confirmed gone, it exits 1 (`pane-close-failed`) naming the pane, close
     error, inner exit code, and `reasons`. Folder trust is applied only via
     `trusted_settings`; Eon never answers a prompt by sending keys. On
     success (`working`), when `--bead` was supplied it registers the launched
     pane (`pane == --name`) with the request inbox (`eon-if7rp.18`, warning
     only on registration failure), and prints the pane ID on stdout, or with
     `--json` `{"pane", "tab", "name", "bead"}` (`"bead": null` when omitted).

  Amended on 2026-12-06 (clauses 5 and 9 approved by chief of staff via eon-desk on 2026-12-04 with the inner-hold pane-close condition, and reconciled by chief of staff on 2026-12-06 with the private state-directory pre-validation, synchronized precheck refresh/logging, and indeterminate create-timeout guarantees) by `eon-4q2ww`: Phase A unit, mock, and binary
  checks in `pane::tests`, `launch::tests`, `cli::tests`, `config::tests`,
  `command::tests` (`eon/crates/eon-agent`) and `eon/crates/eon/tests/agent.rs`
  verify the in-repo implementation at this bead's commit; live installed
  acceptance against a running Eon supervisor remains pending Phase B
  post-landing cutover (not yet marked `Proved`).

  **Fleet profile** (Lucca, 2026-11-16 and 2026-11-17; configuration, not
  code). Claude accounts are tried in configured order, sclaude then uclaude,
  never pinned. Every Claude launch takes a fresh reading, and an unreadable
  window counts as over. sclaude is admitted only under 50% use of its
  five-hour window and under 40% use of its week, as ceilings: a role's
  configured limits may be stricter (the fleet runs sclaude implement at 30%
  of five hours). uclaude, tried second, has no five-hour window and is gated
  on its week alone: it launches while at least 3% of its week remains, a
  floor rather than a pacing target. Lead launches are exempt. The core keeps
  these limits configurable; changing this profile is Lucca's call.

  Amended on 2026-12-04 (approved by chief of staff via eon-desk on 2026-12-04 at 16:55 BRT, with option (a) ruling on 2026-12-04 at 21:50 BRT) by `eon-9kowd`: clause 10 below takes effect with `eon-9kowd`, proved by
  `command::tests`, `config::tests`, `launch::tests`, `tests/launch.rs` and
  `tests/run.rs` in `eon/crates/eon-agent`; that bead's commit is its
  revision.

  10. **Catalog models and role aliases** (`eon-9kowd`, fleet/experimental).
      Optional top-level `catalog` (default unset) names an absolute
      model-catalog TOML file (`[[model]]` with `id`, `cli` and
      `effort_levels`; other keys ignored). `launch --model ID --effort LEVEL`
      takes both or neither. When `--model` is supplied, a missing,
      non-absolute, unreadable or malformed `catalog` exits 2, and an unknown
      `id` or unsupported `effort` is a refusal (exit 69) decided before any
      reading; without `--model`, `catalog` is not read, `launch` behaves as
      before, and `run` behaves as before except that `run --effort` refuses
      commands lacking `{effort}`. When `--model` is supplied, only backends
      whose command executable matches `entry.cli` and whose command or
      overlay contains both `{model}` and `{effort}` are eligible (untemplated
      backends, including fallbacks, are never admitted). Without `--model`,
      commands naming `{model}` (and for `launch`, `{effort}`) are skipped,
      while headless `run` commands with `{effort}` keep using
      `--effort`/`default_effort` and `run --effort` refuses commands lacking
      `{effort}`. `launch` accepts `--brief FILE` (mutually exclusive with
      positional `<prompt-file>`) and `--cwd DIR`. These flags are
      fleet/experimental and hidden from user `--help`. `builder` and
      `reviewer` alias `implement` and `review` wherever a role is given
      (`launch --role`, `run --role` and configuration; duplicate canonical
      and alias keys in a role-keyed configuration table exit 2).

  Amended on 2026-11-17 (approved by eon-lead under Lucca's delegation; publishing rota is a v0.2.0 beta gate, Lucca 2026-11-17) by `eon-eon-agent-lr8sx.40`: **Standalone rota distribution**. Each clause takes
  effect when the named child lands and is proved only by that child's
  proof; the published crate is proved by the candidate proof on the beta
  cut commit (`.40.10`) and the post-publish check (`.40.11`). For the
  standalone crate, these clauses replace the Boundary's "Full Eon only" and
  "Platform support remains exactly EON-C7's status", which keep governing
  `eon agent` inside Eon; the Boundary's no-service-manager rule binds both.

  1. **Crate and binary** (`.40.1`). The core is published on crates.io as
     the crate `rota-cli`, which installs the binary `rota`
     (`cargo install --locked rota-cli`); its library keeps the name `rota`.
     crates.io is the artifact authority, and the crate's
     `.cargo_vcs_info.json` names the Eon commit it was packaged from. The
     first publish is 0.1.0, packaged from the beta cut commit.
  2. **A separate product** (this amendment). `rota-cli` is its own product,
     not a channel for Eon. It neither consumes nor forks Eon's component
     manifest; its version graph is the `Cargo.lock` packaged in the crate.
     Eon's two channels are unchanged, and rota has no prebuilt binary, Nix
     attribute or GitHub release.
  3. **Platform** (`.40.7`). x86_64 Linux is the proved platform; other Linux
     architectures compile but are unproved. On any other target the `rota`
     binary prints that rota supports Linux only and exits 2. The library
     stays Linux-only, so Eon's macOS build is unaffected.
  4. **`run` containment** (`.40.6`). `run` uses a systemd user scope when
     the probe for one passes. Otherwise it runs the command in its own
     process group, with the same receipts, timeout (124), signals and stop
     phases (TERM and CONT with a grace of up to 5 seconds, then KILL and a
     wait of up to 10 seconds). It confirms the group empty when
     `kill(-pgid, 0)` fails with ESRCH and exits 125 when processes survive.
     A descendant that leaves the process group (`setsid` or `setpgid`)
     escapes cleanup, the same limit Platform Discipline accepts for Orbit's
     PTY shutdown. The started receipt's `containment` field names the
     mechanism used: `"scope"` or `"process-group"`. The choice is automatic,
     with no configuration key, because the stronger mechanism always wins.
     `run` needs no service manager.
  5. **Semver promise** (`.40.7`). Within 0.N.x nothing in the public surface
     is removed or changes meaning; additions are allowed. The public
     surface is:
     - the commands and flags in `rota --help`;
     - the exit codes: 0 success, 1 I/O or launch failure, 2 invalid input or
       configuration (and a non-Linux target), 69 a refusal that waiting
       cannot change, 75 a hold, 124 run timeout, 125 abandoned run, 130
       rota's own interrupt exit (not a forwarded child status), and `run`
       forwarding the provider's exit status;
     - `--json` field names and types, and the `run` receipt fields;
     - the configuration keys and their meaning, and the `ROTA_CONFIG` and
       XDG lookup;
     - `--version`.

     The Rust library API, the state-directory layout, the decision-log
     records and `_slot-local-exec` are not public; the crate documentation
     and README say the library exists for Eon and carries no promise. A
     renamed or removed configuration key follows Configurability: a
     tombstone, a warning naming the replacement and a corpus fixture, with
     startup failing only when ignoring the key is unsafe. Standalone `rota`
     warns that `[slots.boat]` and `local_runner` need `eon agent` and keeps
     every command local (`.40.4`). A breaking change bumps to 0.(N+1).0 and
     is listed in the crate's `CHANGELOG.md`. Compatibility fixtures enforce
     the surface: a golden `--help`, one fixture per exit code, golden JSON
     field sets, a golden accepted-key list, and a 0.1.0 configuration corpus
     that every 0.1.x loads. 1.0 waits for outside users.
  6. **Same core** (`.40.1`, `.40.7`). `eon` depends on the core with an
     exact version requirement (`=X.Y.Z`), so a version mismatch fails the
     build, and `rota --version` and `eon agent --version` print the same
     core version.

  **Delivered popup mode (`eon-eon-agent-lr8sx.28`).** On Linux,
  `eon agent launch --popup [--only BACKEND] [--dry-run]` accepts no prompt
  file and admits implement/high using the moved launcher's configuration,
  admission lock, guards, account checks, quota, caps, selection, decision
  records, preparation, rotation and exec behavior. It runs in the calling
  terminal and current directory; it creates no pane. Ordinary launch
  retains its required prompt-file argument and behavior.

  Optional top-level `popup_backend` in agent.toml names the backend used
  by `launch --popup` when `--only` is absent. If omitted, popup mode keeps
  the existing implement/high backend selection. A pin must name a
  configured backend with the implement role or the explicitly configured
  fallback; other names are invalid configuration (exit 2). An explicit
  `--only` overrides the pin and retains its existing role restrictions.
  Ordinary launch and run selection are unchanged.

  A pin restricts eligible popup candidates before admission. The pinned
  backend retains its enabled state, guard, required files, excluded roots,
  account checks, quota limits, caps, preparation and environment. A pinned
  configured fallback uses the existing reported `FALLBACK` decision path.
  Failed admission exits 75 for a hold and 69 for a refusal waiting cannot
  change (an unavailable popup command is one) and never selects another
  backend or retries through unmanaged built-ins. An exec failure keeps
  exit 1. Existing diagnostic retention,
  decision records and lock behavior remain in force, and selection follows
  configured order (with `.39.2`). Dry-run
  applies the same pin without launching or mutating state.

  Popup resume uses the admitted backend's effective native configuration
  store, including its `env` and `unset_env`; Eon does not override the
  store after admission or combine one backend's checks with another
  backend's account. For Claude, `CLAUDE_CONFIG_DIR` selects that store;
  when absent, Claude uses `~/.claude` under its effective home. To resume
  sessions there independently of ordinary backend rotation, configure
  `popup_backend` to the corresponding configured backend. Eon neither
  searches nor merges histories across native stores. Showing an existing
  keep-alive Agent terminal does not select or admit again.

  Popup mode uses optional backend `popup_command` argv. Without that
  field, a configured high command whose executable basename is `codex` uses
  that executable with `resume --no-daemon`, and one whose basename is
  `agy`, `claude`, `grok`, `opencode` or `pi` uses it with no extra arguments.
  No empty prompt argument is passed. Other executables need explicit
  `popup_command` and are unavailable in popup mode without one; ordinary
  launch is unchanged. Explicit popup argv retains its declared environment
  and existing cwd substitution, with no prompt substitution. The default
  popup commands add no provider permission bypass. Explicit argv remains
  the user's choice. Dry-run uses the same popup decision and argv without
  launching or mutating state.

  A new Agent `auto` popup uses this mode only on Linux when a configuration
  source exists at the moved CLI's existing precedence: Eon's agent.toml,
  otherwise ROTA_CONFIG when set, otherwise its XDG/HOME rota location.
  Only absence permits fallback in lookup; present malformed or unreadable
  configuration is an error. The product resolves the supervisor's own
  executable, never another `eon` from PATH or a profile. Runtime supplies
  the tab launch directory and exact popup terminal/tab identity; Venus
  supplies no backend choice. After managed routing, a failure never retries
  through unmanaged built-ins. On Linux without a configuration source and
  on macOS, EON-C10 defines built-in selection and argv. Showing or hiding
  an existing keep-alive terminal does not re-admit or advance rotation.
  Explicit `[popups.agent]` argv remains a generic exact command outside
  managed selection.

  Popup mode uses clause 7's exit meanings: 2 invalid input/configuration,
  75 a hold (a busy admission lock included), 69 a refusal waiting cannot
  change, and 1 operational error; it accepts no `--wait`. Lock-busy
  admission refuses immediately; no admission queue or new wait state is
  introduced. A real `launch --popup` failure with terminal stdin and stderr retains
  its diagnostic in that same terminal until Enter or EOF, then returns
  the original failure status. It uses the existing `Press Enter to close`
  dismissal interaction; it starts no shell, backend retry or admission
  wait. Dry-run and nonterminal invocations return immediately. Ordinary
  launch is unchanged. Existing refusal presentation and terminal attention remain
  the popup presentation path. This conditional cutover and popup mode are
  exceptions to the unchanged-move wording above. Trigger, Result and
  planned amendments below remain the later clean-port target wherever
  they differ from this delivered behavior.
  Amended on 2026-12-01 (approved by eon-desk, item 4) by `eon-grp8v`: the gate for clause 7's pane forwarding and clause 9.

  Amended on 2026-12-04 (approved by chief of staff, option 2, 18:13 BRT; guarantee (a) clarified 20:14 BRT) by `eon-if7rp.18`: **Structured request
  inbox**.
  - **Boundary:** Fleet-only, Linux-only (inside Linux-only `rota-cli`; Eon's
    macOS build is unaffected), hidden from user `--help` (`rota --help` and
    `eon agent --help` stay unchanged; `inbox --help` marks it
    fleet/experimental), and excluded from clause 5's public semver surface:
    the JSONL and CLI format may change with a `schema` version bump.
  - **CLI paths:** `rota inbox` / `eon agent inbox` with subcommands `ask`
    (`--bead`, `--agent`, `--kind REQUEST|BLOCKED|HANDOFF|READY|PLAN_READY`,
    optional `--pane`, `--inbox`, `--rec`, `--created RFC3339`, `--json`,
    `-- TEXT`), `ls` (`[--all] [--alarm [DURATION]] [--json]`, JSON array with
    `age_seconds` and `overdue`), `answer` (`ID [--inbox FILE] [--pane NAME]
    [--json] -- ANSWER`), `watch` (`--bead`, `--agent`, `--pane`, `--inbox`,
    `[--cwd DIR]`, `--json`), and `watched` (`[--json]`, JSON array). Omitted
    `ask` `--pane`/`--inbox` auto-fill only from the `watched.jsonl` record
    matching `(bead, agent)`.
  - **JSONL records:** Stored under `<state_dir>/inbox/requests.jsonl` and
    `watched.jsonl` beside `state_file`. Every record carries format version
    field `schema` (currently `1`) and rejects unknown fields and malformed
    lines fail-closed (`<path>:<line>: malformed inbox record: ...`) without
    overwriting the file. `requests.jsonl` fields: `schema`, `id` (monotonic
    positive decimal string), trimmed single-line `bead`/`agent`, non-bare
    `pane` (rejecting `^p[0-9]+$` and leading/trailing whitespace), `kind`,
    `text`, nullable `recommendation`, UTC RFC3339 `created`, nullable UTC
    RFC3339 `answered` (`>= created`), nullable `answer` (`answered` without
    `answer` is invalid), and absolute UTF-8 `inbox`. `watched.jsonl` fields:
    `schema`, `bead`, `agent`, `pane`, `inbox`, absolute UTF-8 `cwd`, and UTC
    RFC3339 `launched`, upserted by `(bead, agent)`.
  - **Configuration:** Optional `[inbox]` table in `agent.toml` /
    `rota/config.toml` with `alarm_seconds` (positive integer, default `900`)
    and `nudge_command` (optional argv array, default `[]`, no NUL, program
    non-empty and free of placeholders, expanding `{pane}`, `{bead}`,
    `{agent}`, `{id}`, `{inbox}`; required by `inbox answer`).
  - **Exit codes:** `0` success (including `ls --alarm` clear); `1` I/O,
    lock-busy, nudge failure, or malformed JSONL record; `2` invalid CLI
    usage, input, config, missing targets or `nudge_command`, unknown or
    already-answered ask, or conflicting pending answer/targets; `3`
    `ls --alarm` when one or more open asks are overdue
    (`age_seconds >= threshold`).
  - **Guarantees:** (a) **Answer persisted before delivery:** `inbox answer`
    durably persists the pending `answer` and delivery targets (`pane`,
    `inbox`) in `requests.jsonl` under lock before appending `INBOX.md` or
    running `nudge_command`; competing answers are serialized, the `INBOX.md`
    append is at most once (deduplicated), while `nudge_command` runs at least
    once and may run again when a retry follows a failed commit; a retry with
    different text or targets is rejected (exit `2`), and a retry with the same
    text and targets resumes until delivery succeeds and `answered` is
    committed. (b) **Atomic
    appends:** `INBOX.md` appends open the target through a checked
    `O_NOFOLLOW | O_APPEND` descriptor (regular file owned by the current
    user) and write one buffered record with `sync_data`, retaining
    idempotent retry deduplication so concurrent writers never overwrite each
    other.

  Amended on 2026-12-07 (owner: Lucca, 2026-12-06, pre-beta breaking-change audit `eon-g2x6p` MUST #6; approved by Lucca on 2026-12-07, relayed by eon-desk, with eon-chief's wording fix) by `eon-nutr6`: **Stability
  tiers**. User value: from v0.2.0, people and scripts can tell which agent
  surfaces they can build on and which may change under them. Cost: 12
  production and 7 test Rust lines (one `--help`-only host line), one golden
  help fixture line and 45 net documentation lines.
  - **Preview (Linux):** `eon agent`, its commands, flags, exit codes, human
    and `--json` output, and Eon's `agent.toml` keys. Any release may change
    them, and `CHANGELOG.md` names each change. EON-C37 does not cover them,
    and macOS has no `eon agent` (EON-C7). `eon agent --help` ends with a
    line naming this tier and Boat's.
  - **Experimental (fleet):** `launch --pane` and `[pane]` (clause 9),
    `inbox` and `[inbox]`, the model catalog (`catalog` and `launch --model`,
    `--effort`, `--brief` and `--cwd`, clause 10), Boat slot routing
    (`[slots.boat]` and `slots.local_runner`), and quiet slots
    (`[slots.quiet]` and `slot quiet`). Any release may change or remove them
    without a deprecation period; `CHANGELOG.md` still names each change.
    They stay out of user `--help`, apart from `slot run`, which may route to
    Boat, and `launch --pane`, which `eon agent --help` lists as experimental
    without its `--bead`, `--brief`, `--cwd`, `--model` and `--effort` options.
  - **Strict keys, readers first:** under `eon agent`, every fixed-key table
    in `agent.toml` rejects a key the reading build does not know and fails
    the whole file with exit 2; keys a build removes get Configurability's
    tombstones instead. A file that several binaries read gains a key only
    after every reader is upgraded, including each running window
    supervisor's Agent popup launcher, and loses it before any reader rolls
    back.
  - **Standalone rota stays separate:** the Standalone rota distribution
    clauses, including clause 5's semver promise and its golden `rota --help`,
    govern the `rota-cli` crate alone. These tiers neither narrow nor widen
    them, and `rota --help` gains no status line.

  Amended on 2026-12-22 (approved by Lucca 2026-12-22) by `eon-agent-popup-resume-p681`: popup mode
  without `popup_command` starts Claude with no extra arguments, in place of
  `--resume`.

  Amended on 2026-12-23 (approved by eon-desk) by `eon-eon-agent-lr8sx.39.8`: clause 9 places the
  pane in any tab, resolves five relative path settings against the caller,
  says when a failed creation left nothing, and names the pane in every later
  failure. `eon agent --help` lists `launch --pane` as experimental. The checks are
  `pane::tests`, `launch::tests` and `config::tests` in `eon/crates/eon-agent`
  and, in an isolated window, `tests/workspace_control.rs` in `eon/crates/eon`;
  that bead's commit is their revision. A launch into another tab of an
  installed Eon is not observed yet.

  Amended on 2026-12-24 (approved by eon-desk) by `eon-eon-agent-lr8sx.32`: popup mode
  without `popup_command` starts `agy` with no extra arguments, in place of
  refusing it.

  Amended on 2026-12-24 (approved by eon-desk) by `eon-eon-agent-lr8sx.50`: `launch` refuses a
  brief that is empty or only white space, in place of starting an agent without
  a task. Popup mode takes no brief and stays as it is. The checks are
  `pane::tests` and `tests/gate.rs` in `eon/crates/eon-agent`, and that bead's
  commit is their revision.

  Amended on 2026-12-24 (approved by eon-desk) by `eon-eon-agent-lr8sx.51`: `run` refuses a
  brief that is empty or only white space too, in place of starting an agent
  without a task. The checks are `run::tests` and `tests/run.rs` in
  `eon/crates/eon-agent`, and that bead's commit is their revision.
- **Consumer:** A person or local agent choosing and starting a coding-agent
  CLI, inspecting availability or tracking an attempt, with workspace effects
  governed by C10.
- **Trigger:**
  - `eon agent launch [--brief FILE] [--name NAME] [--bead ID]
    [--role implement|review] [--level medium|high] [--only BACKEND]
    [--cwd DIR] [--pane] [--dry-run] [--json]`;
  - `eon agent run --brief FILE --name NAME --timeout DURATION
    [--bead ID] [--role implement|review] [--only BACKEND] [--cwd DIR]
    [--effort EFFORT] [--add-dir DIR]... [--json]`;
  - `eon agent ps [--all] [--json]` or
    `eon agent status [--cwd DIR] [--json]`;
  - the Agent popup's `auto` command needs a new terminal.
- **Result:**
  - **One admission owner.** Runtime resolves new keys in existing `[agents]`:
    backend array, declared account environments, role/mode commands, model/effort argv,
    read-only guard/account checks, quota limits, cap and explicit fallback.
    Eon supplies the product defaults. All managed entry points consume the
    same eligibility and selection rules; Venus never chooses a backend.
    A window's managed-agent admission policy is resolved by its Runtime
    when the window opens or reopens. EON-C11 presentation reload retains
    that policy and existing attempts; its presentation and quota-widget
    updates do not by themselves replace the picker policy. Changing the
    window's managed-agent policy takes a fresh window unless a separately
    approved reload extension supplies it. Standalone launch, run and status
    resolve current configuration. --pane creates a child through C10 and that
    child's standalone launch resolves its configuration; no second placement
    or picker owner is introduced.
  - **Choice.** Among enabled eligible entries, choose the first in configured
    order after the last admitted backend, wrapping once. Missing/removed
    cursor starts at the beginning. Order is round-robin, not quota scoring.
    `--only` restricts selection and never falls back. A configured fallback
    is considered only for interactive implement when no ordinary backend is
    available and no `--only` was given; it satisfies the same guard, account,
    quota and cap rules and is explicitly reported as fallback. Headless and
    review never fall back. A refusal explains each checked backend.
  - **Quota truth.** Native facts are exactly C27's validated not-old readings
    (age at most one hour, windows unexpired) plus available failure evidence.
    Claude's last failure is shared; Codex's failure and cadence remain local
    to its supervisor/collector. No new cross-process Codex guarantee is made.
    Real admission may request a bounded read without a visible chip/window,
    using C27's existing collection/scheduling rules, not a second schedule.
    Custom readers are bounded read-only commands. Eon does not authenticate,
    change credentials, or infer exhaustion from a failed read.
  - **Declared account boundary.** A native source forbids backend env and
    unset_env on CODEX_HOME and CLAUDE_CONFIG_DIR, even setting a default.
    Opaque account-selecting wrappers/commands need a custom reader. These
    checks cover declared selection inputs only; Eon does not verify account
    or credential equivalence, arbitrary wrapper behavior or account changes
    at the same credential path. C27's credential/cache owner is unchanged.
  - **Limits and unavailable facts.** A valid not-old reading enforces limits,
    including observed exhaustion, even if a later read failed; available
    failures, including Claude's shared last failure, are disclosed beside it.
    Old/missing/blocked/unknown/malformed/failed data is unavailable, never 0%
    usage or evidence of limitless capacity. Built-ins allow unavailable quota
    so Mac/API-key users and reader failures do not lose Agent auto. Custom
    entries default to refusing unavailable quota unless explicitly opted in.
    `min_remaining` is inclusive unless `strictly_above_min` is true;
    `max_used` is exclusive. Named rules select stable window keys; `*`
    checks every returned window. A named window missing from an otherwise
    valid nonempty reading holds admission unless the backend declares it
    absent (`absent_windows`). Every failing
    window and supplied reset is reported. `allow_unknown_quota` permits
    unavailable data but never bypasses a valid reading's limit failure. No missing
    fact becomes zero use; credits or paid overage are not inferred.
  - **Caps.** A configured cap counts the current user's matching processes
    across roles and windows, managed or unmanaged, using executable/script
    identity and configured account filters. Probe exclusions are explicit.
    A live matching process that cannot be inspected makes the count unknown
    and refuses admission. Runtime holds one cross-process lock from pick
    through spawn/exec and rechecks the scan before launching. There are no
    persisted reservations. Independently launched external CLIs can race a count;
    the cap controls Eon admissions, not every program on the host.
    Unsupported process observation refuses a capped backend, never treats
    its count as zero. Built-ins omit caps; configured caps remain enforced.
  - **Interactive execution.** Launch defaults to implement/high, canonical
    current cwd, and exec in the current terminal. A readable regular brief
    supplies UTF-8 text without NUL as one argument; no brief omits it. Before
    admission, validate brief and expanded argv against C10's 32 KiB argument,
    256-argument and frame bounds. Larger briefs use headless stdin, up to
    1 MiB. Runtime executes argv directly, without
    a shell or rescanning substitutions, with the backend account environment
    after inherited agent-session markers are removed. It changes provider
    trust only where the backend's configuration asks for it
    (`trusted_settings`), for the launch directory, and never approvals,
    sandbox settings or credentials. Explicit user
    argv remains the user's choice. With exec, provider stdin/output and exit
    status remain the provider's; structured output is permitted only for
    dry-run, before exec.
  - **Pane convenience.** Clause 9 defines `launch --pane`.
  - **Agent popup.** `auto` admits implement/high at the tab's launch
    directory, with no brief. If its keep-alive terminal exists, showing or
    hiding it reuses that terminal without a new pick. EON-C10 owns built-in
    selection and argv. A failed admission starts no replacement/fallback
    shell and surfaces the refusal. Explicit `[popups.agent] command = [...]`
    is an exact generic popup command outside managed selection; it is not a
    cap bypass hidden behind `auto`. No default backend command bypasses
    provider permissions.
    `eon popup show agent [--tab TAB]` creates the managed Agent popup;
    an existing instance uses `eon focus uN` (EON-C10). This path is supplied
    by `eon-agent-parity-a9g0.1.2`, with Runtime/protocol work in `.1.1` and
    `.1.3`; `agent launch --pane` creates a pane instead. EON-C10 records
    `.1.2`'s installed CLI observation with a harmless configured Agent
    command; that observation does not test managed provider admission.
  - **Headless execution.** `run` chooses only entries with the requested
    run command and supported effort/add-dir shape. It defaults to implement
    and current cwd; brief, name and timeout are required. It has no
    interactive level or fallback. Its stdin is the opened brief or null,
    never the caller's input, with a 1 MiB brief bound. It writes combined output
    to a private log and
    supplies a private report path; a successful process exit does not prove
    the report exists or that the work succeeded. It removes desktop/session
    controls and supplies a private Eon runtime root so accidental unqualified
    `eon` calls do not reach the person's live window. This hygiene is not an
    OS security sandbox.
  - **Bounded cleanup.** A run owns its direct child and process group, not
    an init manager or PTY. A positive timeout is integer seconds or a value
    with s/m/h suffix, at most 30 days; it starts at child launch. Normal exit,
    timeout and interruption all end the owned group with TERM/CONT, a grace
    of up to 5 seconds, then KILL and a wait of up to 10 seconds. Handle
    SIGINT, SIGTERM and SIGHUP. Signal the group only while the leader is
    unreaped or that same group is proven non-empty, never a potentially
    recycled group ID. Failure to confirm child/group completion is explicitly
    unknown and never success.
    Any descendant leaving the group may survive. If the runner crashes or
    receives SIGKILL, no cleanup occurs. `cleanup_scope` states `process-group`.
    No all-descendant containment,
    service-manager requirement or process resurrection is implied.
  - **Attempts.** Every managed entry registers a versioned private attempt,
    separate from a bead, Eon session, provider conversation and PID. Records
    hold identity, backend/fallback, source binding and known lifecycle outcome
    under the documented versioned CLI schema. --pane's child is an exec
    attempt; optional caller provenance does not assert verified topology or
    grant control of a terminal. `ps` lists unfinished attempts in start-time/ID
    order; `--all` adds finished attempts. It
    distinguishes starting, running, ended, unknown and finished; absence of
    authoritative exit evidence is not a fabricated exit code. Exact identity
    fences PID reuse. A corrupt/unreadable record is preserved and reported,
    while readable peers remain inspectable. It is never overwritten as an
    empty record. Persistent records carry a format version and use Eon-owned
    atomic writes, private directories (0700) and files (0600).
  - **Inspection.** `status` returns per-entry enabled state, known process
    count, quota source/windows/failure and availability by role and execution
    mode. It needs no supervisor. `ps` and `status` create no Eon files and
    run no refresh/login/model turn. Probe and output details live in the
    command/configuration documentation. A successful query can report no
    available backend. `ps` is not an attention waiter,
    log follower or completion report. EON-C31/C39 own terminal attention.
  - **Dry-run.** Returns the prospective choice, reason codes and advisory
    counts without starting an agent, taking an admission lock,
    consuming an observation, writing state/cache/log/registry, applying
    trust or preparation changes, or refreshing quota. Read-only custom probes
    may run. No brief content, arbitrary argv or environment values are printed.
  - **CLI/configuration projection.** Human and JSON output reflect the same
    typed result. Existing failures use `error.code`/`error.detail`. New
    successful JSON objects carry `schema: 1` except `--pane`'s result
    (clause 9). Attempt records expose nullable lifecycle identities
    and outcomes without account secrets, prompt contents or transcripts.
    Unix paths use EON-C10's string-or-byte-array rule; a provider argv
    placeholder requiring UTF-8 refuses an unrepresentable path. Times are
    Unix milliseconds. `run --json` emits started and finished JSONL messages;
    provider output is kept in the log. Resolved-config output redacts env
    values. The full field/default/probe/scrub specification lives in the
    command and configuration documentation. Loss of stdout never abandons a
    live run's cleanup and final recording.
- **Important failures:**
  - New commands use 75 for a hold that waiting can change, 69 for a refusal
    it cannot, 1 for operational failure, 2 invalid syntax/configuration or
    unsupported option combination, 130 interruption; --pane forwards C10
    target/supervisor statuses 3/4. Admission never uses 3 or 4 for its own
    refusals. EON-C36 owns typing status 5.
    Stable failure codes and exact JSON/attempt keys are specified in the
    accompanying CLI documentation. Missing target codes are retained.
  - After a headless start, recorded backend exit status or 128+signal passes
    through after confirmed owned-group cleanup and final recording. Eon
    timeout exits 124; unknown owned-group cleanup exits 125, overriding other
    outcomes; interruption exits 130 after confirmed cleanup. A failed final
    write exits 1 unless cleanup is unknown, which retains 125. The structured
    outcome distinguishes backend statuses from Eon's own failure.
  - Interactive admission uses an immediate try-lock; run waits at most
    agents.probe_timeout_seconds (default 20), then refuses agent-busy. There
    is no unbounded headless admission wait. This setting bounds headless
    admission-lock acquisition and the configured guard/account checks that
    use it; quota readers retain their own deadlines. It is not the run's
    execution timeout. After acquiring the lock, capacity is evaluated once;
    no qualifying backend means refusal. There is no capacity queue;
    `--wait DURATION` retries admission with new readings until its
    deadline, with no ordering among waiters. Probe output, account environment and raw provider error
    text are not copied to EONW, metadata logs or diagnostics.
  - Failed spawn/registration releases only resources proven to belong to
    that attempt; possible partial starts retain their identity/effects for
    reconciliation. No unrelated pane/process or user's work is removed.
  - Native on-demand reads retain C27's current bounds and Claude shared
    backoff. Codex remains per supervisor/collector: cross-invocation read
    spacing and failure persistence are not guaranteed by this contract.
- **Owner:** The `rota` core (`eon/crates/eon-agent`) owns configuration
  resolution, admission, quota adaptation, cap enforcement, execution and
  attempt records. The `eon` crate hosts it as `eon agent`, supplying the
  program name, configuration path and Eon Runtime's quota facts, and owns
  pane placement and the launch check. Eon owns product defaults and
  distribution. Orbit retains persistent terminal/PTY ownership;
  Venus presents typed state. User/provider tools own authentication and
  provider permission/trust policy.
- **Boundary:** Full Eon only; not eonbase. No new network/MCP API, provider
  harness, task graph, automatic bead claim/close, worktree creation/deletion,
  headless provider resume/failover, reliable agent messaging or worker retirement.
  Existing interactive popup resume commands are retained. Persistent rota
  decisions.jsonl history is not ported; admitted attempt metadata is retained
  and refusals are returned only. Existing history is not imported or deleted.
  Optional bead/cwd metadata does not authorize those operations. Existing
  read/send/events/wait paths retain their owners and approval rules.
  Machine-wide command slots (`eon-eon-agent-lr8sx.21`) are outside this
  contract, and a slot grant is not agent admission. C40 covers managed
  launch, headless run and admission/attempt inspection; it does not by
  itself replace rota.
  Process observation and cleanup require separate proof on each supported
  platform, with no service-manager dependency. Platform support remains
  exactly EON-C7's status; this planned entry proves no platform.
- **Consumes:** EON-C4, EON-C7, EON-C8, EON-C9, EON-C10, EON-C11, EON-C17,
  EON-C23, EON-C27, EON-C31, EON-C33, EON-C35, EON-C36, EON-C39 and Orbit's
  accepted terminal identity/lifecycle contracts. It does not mirror their
  owned guarantees.
- **Planned CLI/configuration specification:** The [accepted full
  text](AGENT-ADMISSION.md), approved on `eon-eon-agent-lr8sx.22` in comment
  7406, supplies the command, field, default, probe and scrub specification.
  These are planned interfaces until their owning implementation slices land.
- **Proof:** None. Original research: Eon
  `72449060632c7f5fedf7b774b9e2bb836473919a` and rota
  `8e103fc04509f85196ba815684bb910e0211e1b0`.
  Source-only re-check on 2026-11-12: Eon
  `1390bc25d35ca7c9d49371c3c0520ae2dba85c56` (EONW v42, Eon 0.1.24)
  and rota `22abc72834e309173eb17051ee6418d9bee61ffa`.
  No build, test or delivered-artifact observation supplies runtime proof.
- **Open proof:** Deterministic eligibility/limit/parser failures; concurrent
  capped admissions with executable/account identity; hidden-chip and no-window
  native stored/demand facts at C27's scope; Mac/API-key/unreadable-quota popup
  defaults and resume reuse; pane convenience equivalence; byte-safe CLI/JSON
  errors; exact-process liveness and corrupt
  state; headless stdin EOF, deadline/interruption/normal-exit cleanup and
  unknown cleanup; supported-platform process observation; full affected Rust,
  Nix and consuming Eon suites; one isolated installed accepted-batch
  observation through the exact delivered artifact. No test/build/dogfood was
  performed in this research bead.

The following amendments are Planned with EON-C40. They do not replace the
current implemented EON-C9, EON-C10 or EON-C27 clauses until their owning
implementation slices land.

### Planned EON-C9 amendment — add to Result

> New keys in existing `[agents]` configure managed agents, resolved by Runtime
> for EON-C40. Its backend array order is selection order: the first
> eligible backend is admitted; a supplied array
> replaces built-ins rather than merging them.
> EON-C10 owns the built-in popup selection order and argv.
> Built-in Codex launch and popup commands disable the shared daemon so
> commands from the agent retain the launching terminal's Eon context.
> They use normal provider permissions, no fallback, cap, headless command or
> mandatory external guard. Codex/Claude use native quota and require positive
> headroom where valid not-old readings exist; built-ins explicitly allow
> unavailable quota. Medium/high CLI commands use provider defaults as
> documented. The configuration documentation and `eon config defaults` expose
> every key/default, optional omission and replacement-array rule in TOML/JSON.
> Managed-agent settings participate in EON-C9's existing offline configuration
> validation. `eon config check` validates their types, references, limits, argv
> shapes and declared-environment rules without running checks, readers or
> agents, contacting a supervisor, inspecting runtime account availability or
> creating state. It retains EON-C9's exit statuses and unknown-key policy.
> Optional omissions and backend-array replacement have the same meaning in
> both defaults formats. Existing `[agents]` terminal-access/send settings keep
> their EON-C35/C36 meaning; none are renamed. Commands printing resolved
> configuration redact env values.

### Planned EON-C10 amendment — replace only the Agent selection clause

Replace the sentence beginning “On Linux, when an Eon agent configuration
source exists” in Runtime policy with:

> On Linux, when an Eon agent configuration source exists, a new Agent popup
> uses EON-C40's shared picker with its popup command and unavailable-quota
> policy in the popup's launch directory and exact terminal context.

Keep the next sentence, which defines built-in dispatch, order and argv on
Linux without a configuration source and on macOS.

No general placement amendment remains. All other C10 rules stay as written,
including its empty-tab first-pane exception. --pane is defined only by
reference to existing pane creation, not by the unapproved targeting beads.

### Planned EON-C27 amendment — activation only; scheduling unchanged

> Native quota's existing Runtime collection implementation also serves
> EON-C40. Listed widgets keep continuing collection active as before; a real
> admission may request a bounded observation even with all chips hidden or
> no window. Dry-run/status read retained facts without native refresh or
> writes. This changes activation only: C27's source, credential, validation,
> stored-reading, failure and scheduling rules stay unchanged. Claude retains
> its shared schedule/backoff/failure and existing unusable-schedule behavior;
> Codex remains per supervisor/collector with no cross-process schedule or
> persisted-last-failure promise. Display retention is unchanged. C40 decides
> eligibility from not-old supplied facts and declares unavailable facts
> explicitly; cached facts do not attest current account identity.

## EON-C41 — Installation update ownership and provenance

- **Status:** Planned (`eon-update-button-f10d1.1`), approved on 2026-11-07
  by eon-overseer under Lucca's "auto-decide stuff unless critical"
  direction. Check for Nix profile installs, discovery and the Nix
  package's source receipt are implemented (`eon-update-button-f10d1.2`);
  Nix-profile `--install` and `updates.nix_profile`/`updates.nix_entry` are
  implemented (`eon-update-button-f10d1.3`); managed-prefix `--check` and
  `--prefix` for Check are implemented (`eon-update-button-f10d1.6`);
  direct `--install`, `updates.bundle_prefix` and `updates.allowed_signers`
  are implemented (`eon-update-button-f10d1.7`).
  Amended on 2026-11-11 (approved by Lucca, relayed by eon-overseer) by `eon-igae.17.4`: Nix profile updates retain `default` or `no-helix`.
  Amended on 2026-11-13 (approved by eon-overseer under Lucca's delegation) by `eon-jbshk`: untargeted in-window package maintenance uses external
  PATH's `eon`, with a one-hop guard and independent build locators.
  Amended on 2026-11-19 (approved by the lead under Lucca's standing delegation) by `eon-6zoxr`: read-only local diagnostics.
  Amended on 2026-12-01 (approved by eon-desk, item 3) by `eon-28737`: direct-install prefix checks.
  Amended on 2026-12-12 (approved under the owner's delegation, 2026-12-12) by `eon-zbsip`: `updates.*` settings reject decoded NUL bytes with
  `invalid-configuration`.
  Amended on 2026-12-21 (approved by eon-desk under Lucca's delegation) by `eon-0w5w1`: the receipt of a local Atuin composition.
  Amended on 2026-12-21 (approved by eon-desk [eon-strict-identity]) by `eon-nxbqb`: the official repository is `eonterm/eon` only. Entries from
  before the transfer need one manual re-selection.
  Deprecated on 2026-12-22 (approved by eon-desk [updater-deprecate-first]) by `eon-r0ydh`: Check and Install on Nix profile entries, `--profile`, `--entry`,
  `updates.nix_profile` and `updates.nix_entry`. All keep working until
  `eon-t3fyd.21` removes them under EON-C37's deprecation rule.
- **Consumer:** A person or local agent acting as that person, using full
  Eon's product CLI or its future Commands/menu action to inspect or update
  one installation. eonbase is outside this scope.
- **Trigger:** Explicit product commands:
  - `eon update --check [--json] [--profile /ABS/PROFILE --entry ENTRY]`;
  - `eon update --check [--json] [--prefix /ABS/PREFIX]`;
  - `eon update --install [--yes] [--json]` with the same selectors.

  The modes are mutually exclusive. Profile and entry form one pair; prefix
  excludes that pair. Relative paths, an incomplete pair, mixed targets,
  `--yes` with Check, and window/session selectors are invalid arguments.
  Package-only selectors (`--profile`, `--entry`, `--prefix`) require
  `--check` or `--install`. Bare `eon update` and its options, including
  shared `--json`/`--yes` validity, belong to live adoption in `eon-t3fyd`
  and `eon-1bq8`; package modes neither fall back to it nor change its draft.
- **Result:**
  - **Product helper.** Eon product/distribution owns install discovery,
    source policy, capability and results. Only this explicitly invoked
    maintenance helper may query Nix profile metadata and ask Nix to evaluate
    and upgrade a package. Check reads manager metadata and official remote
    metadata without evaluating or realizing a prospective product. Normal
    launch, rendering, session actions and Runtime background work invoke no
    Nix evaluator or update check.
    Standalone `eon doctor` and `eon report` use the product helper's local
    ownership and provenance checks without package handoff. For a Nix
    profile they read the selected profile generation's `manifest.json`
    without invoking Nix. They make no network requests, evaluate no flake,
    select no package and authorize no installation. Doctor's `install`
    result describes the invoking installation. Its `update` result
    describes the configured target when present. A configured target does
    not supply the invoking installation's owner or build.
    Runtime resolves configuration; Venus
    presents results and sends intent, parsing neither configuration nor
    manager output. Orbit retains terminal authority.
  - **One target.** An explicit CLI selector replaces the configured target
    for that operation. With no CLI selector, use the complete configured
    target. With neither, package update modes invoked through the internal
    command directory identified by the build-supplied absolute
    `EON_SESSION_BIN`, including a symlink chain through that directory, run
    through the first external `eon` on inherited PATH. Consider only absolute
    PATH directories whose `eon` resolves to an executable regular file. Omit
    candidates whose directory or a symlink hop passes through a directory
    canonicalizing to a build's `libexec/eon/bin`; comparing resolved
    executable files alone does not distinguish an internal launcher from a
    profile selecting that build. Before handoff, inspect only CLI
    target-selector presence and configured target-key presence. A present
    target key keeps ordinary target validation; A missing configuration file
    sets no target; an unreadable file, malformed TOML or a non-table
    `updates` refuses `invalid-configuration`. The receiving CLI performs full
    argument and configuration validation. Set `EON_UPDATE_HANDOFF` on
    handoff; a process seeing that marker, at any value, refuses another
    handoff with `install-ambiguous`. Clear every `EON_*` variable the
    packaged Eon wrapper sets, including `EON_SESSION_BIN` and
    `EON_INSTALLER`, while preserving PATH, user configuration/trust settings
    and window/terminal context. The receiving package supplies its own
    locators; an unwrapped CLI cannot borrow the window build's helpers.
    Handoff preserves arguments, standard streams and exit status and does not
    address or replace a running window. A missing external launcher refuses
    `install-ambiguous` with guidance to configure or name a target or put its
    launcher directory on PATH; an exec failure is `selection-failed`, stage
    `resolve`. Never try a later launcher to bypass an ownership, source or
    installation refusal. Inside a window, package maintenance targets the
    installation selected by the person's external PATH, as in any terminal,
    even if that installation selects a newer build. It need not be the
    window's original launcher. A similar name, version or store output never
    establishes installation ownership. Dock/launchd PATH may contain no
    external launcher; this handoff does not promise discovery outside PATH or
    establish macOS installed proof. Otherwise, and after that handoff,
    discover only from the validated invoking installation's external
    launcher/selector chain and, for Nix, its selected/default user profile.
    Do not scan every profile or the store. Automatic discovery requires
    exactly one matching owner and entry with no conflicting declarative
    ownership evidence. Several owning candidates refuse `install-ambiguous`,
    naming their profiles and entries or managers in human output and
    JSON-mode diagnostics. Matching a store output, version or build alone
    never establishes that owner or a channel. Discovery proceeds only when
    the executable performing it resolves through the selected launcher or
    profile entry; otherwise refuse `install-ambiguous`. An explicit selector
    can address a different supported installation, but never overrides its
    ownership or source restrictions. For a managed direct install, Check may
    inspect a different supported prefix after validating ownership and
    source. Display the exact profile and entry, or prefix, before consent.
  - **Check.** Inspect without selecting a package, creating an installation,
    changing configuration or changing live work. Report the owner and source,
    invoked and installed builds, contextual running build when readable,
    availability, and Install capability or its refusal and manual next step.
    Unknown facts remain unknown. Offline, rate-limit and metadata errors
    never mean current. A changed branch revision at the same product version
    is different; call it newer only with source ordering evidence. A check
    proves neither prospective build success nor live-adoption compatibility.
  - **Imperative Nix main/edge.** For a validated writable user-profile entry
    from `github:eonterm/eon/main` or `github:eonterm/eon/edge`, whose attribute
    is the product package recorded in the receipt, Install asks Nix to
    upgrade that exact named entry on its original ref and attribute.
    The product packages are `default` and `no-helix`; an entry of one is
    never moved to the other.
    A renamed entry or custom profile uses its actual manager identity.
    Exact-name Install requires upstream or Determinate Nix 2.21 or later;
    unsupported implementations, including Lix, cannot authorize mutation.
    Integer and absolute-path entry names refuse `install-ambiguous` because
    Nix may interpret them as indices or store-path selectors.
    Never use an all-packages or pattern selector, remove/add the entry,
    change branch, or invoke a shell command string. Nix owns realization
    and profile selection. Report the actual resulting locked revision and
    build, even if the ref advanced after Check; Check does not pin Install
    to its preview. A failed realization must not be reported as installed.
    An eligible install already at its checked target is a successful no-op;
    this never converts a pin or ownership refusal into consent to change it.
    Other profile source refs, including forks, `git+https` and `path:`, or a
    non-product attribute refuse `source-unverified`.
  - **Pins and declarative managers.** A tag or commit remains pinned;
    Install refuses `pinned-install`. Check may show official release
    information, separately from eligibility to advance this pin. Home
    Manager, nix-darwin, NixOS and other system-owned installs refuse
    `externally-managed`, naming the known manager and manual input/activation
    steps. Never edit its lock/configuration, run a privileged rebuild or
    create a shadow profile install. Unknown ownership stays unknown; no
    claim that Eon can identify every declarative manager from its output.
  - **Unmanaged installs.** Local developer runs, direct store-path entries,
    temporary `nix run`/`nix shell`, manual bundle extractions and unknown
    installs have no automatic Install capability. Report `install-unmanaged`
    or `install-ambiguous` with a manual route; do not pull a checkout,
    overwrite an extraction or invent a persistent owner. Explicitly naming
    an existing valid managed target does not adopt an unmanaged directory.
  - **Installer-owned Linux.** Validate an existing prefix's ownership marker,
    private directories, owned `bin/eon`, `current` selector and selected
    `.eon-source` receipt as one chain. Missing/conflicting links or receipts
    confer no ownership. Discover only published, numbered official
    eonterm/eon releases with the matching x86_64 Linux asset, excluding
    drafts and prereleases. The same latest eligible release/archive is
    `unchanged` (exit 0); only a lower candidate is `no-newer-release`.
    An equal-version different artifact refuses `source-unverified`. Install
    requires the invoking executable to belong to the selected payload.
    Check reports Install as unavailable otherwise. Install resolves an exact
    `https://github.com/eonterm/eon/releases/download/vX.Y.Z/` archive URL,
    never a latest-download URL. It invokes `eon-install` only from the
    already installed, ownership-validated payload at its exact path, passing
    that URL and prefix by direct argv. It never runs an installer from the
    fetched archive. If the installed payload lacks that helper, remain manual;
    no PATH fallback or bootstrap download. After verification the candidate
    payload's version must match `X.Y.Z` in the URL's `vX.Y.Z` before selection.
    An independently provisioned allowed-signers file is required.
    Release metadata discovers an asset; EON-C5's signed
    checksums and archive hash authorize its bytes. Neither an asset-adjacent
    downloaded key nor an attestation replaces that trust anchor. Keep the
    existing installer's verification, preflight, locking, atomic selector
    and retention ownership; do not implement another installer.
  - **Apple Silicon macOS.** Apply the same Nix-profile or declarative rules
    within EON-C7's preview scope. Profile selection updates its CLI and
    Eon.app together. Report the validated profile launcher for fresh launches;
    do not rewrite a store bundle, Dock alias or copied app. There is no direct
    macOS, Intel, X11 or additional architecture claim here.
  - **Consent and lifetime.** Install requires explicit consent for its
    displayed target/source. Human mode at a terminal asks, accepting only
    EON-C10's yes spellings; a decline/EOF cancels with no mutation. Without
    a terminal, and in JSON mode, require `--yes` plus an explicit CLI or
    configured target, print that target on stderr before mutation, and refuse
    `install-ambiguous` for discovery alone. If both the CLI/configured target
    and `--yes` are absent, return `install-ambiguous` (exit 4) before checking
    confirmation for `not-confirmed` (exit 1). Never read noninteractive consent
    from stdin. Serialize Eon's operations per resolved target. Snapshot its
    identity, owner, entry/ref and selection before presenting or accepting
    consent; UI Install carries that displayed snapshot. Re-read immediately
    before mutation and refuse `target-changed` on any mismatch. Consent
    waives no refusal. The manager owns its transaction/lock; no atomic
    compare-and-swap against arbitrary external writers is promised.
    Terminate only helper-owned children on cancellation, within a bounded
    wait: the fixed default grace is five seconds before killing/reaping the
    helper-owned process group (`eon-update-button-f10d1.3`); `.7` consumes
    the same limit. This safety budget bounds shutdown while letting children
    release resources; it is not a build timeout. Never
    signal a shared Nix daemon, supervisor or Orbit host. After interruption
    or failure inspect and report the actual selector, or unknown
    if it cannot be read. Cancellation does not promise rollback. No automatic
    retry, garbage collection, payload pruning or shell-profile edits.
  - **Running work.** Check, refusal, failure and successful selection never
    stop/re-exec a supervisor, replace Venus, move terminals, adopt a build,
    change a session/tab/pane selection, show a popup or take desktop focus
    for an agent caller. Success means installed for fresh launches through
    the reported external launcher; it does not change the running badge or
    promise that an old terminal's bare `eon window new` uses that selection.
    Contextual running identity is optional read-only information, not a
    prerequisite to installation or a window target. Live adoption keeps its
    own exact Orbit/control/checkpoint gates, stale-origin guard and proof.
- **Provenance:** Composition supplies one read-only source receipt with the
  artifact to the product helper, with these JSON fields:
  `{"schema_version":1,"repository":"https://github.com/eonterm/eon",
  "revision":null,"build":"<exact build identity>","platform":"x86_64-linux",
  "attribute":"packages.x86_64-linux.default"}`.
  `revision` is the full source commit only when tied to the built source;
  local/dirty/unknown source uses null. `build` is the existing exact source
  build identity reported by `eon versions`, never a mutable lifetime ID;
  `platform` uses the canonical graph's platform spelling. The composition
  records the full Nix product-package output in `attribute` (null when
  inapplicable); it identifies the product, not another component graph.
  It supplies this receipt outside the hashed source inputs, avoiding a
  self-referential digest. Its physical delivery is proved by the consuming
  package/bundle slice; this text prescribes no Runtime file lookup.
  - Nix's current profile record supplies original/locked refs, attribute and
    entry, separately from the receipt. Only a matching locked revision and
    receipt tie this build to that source; absent/mismatched evidence cannot
    produce current/newer or an automatic Install capability.
  - The direct installer keeps its existing versioned `.eon-source` record
    (`eon-install-v1`, archive SHA-256 and exact URL); validate it against the
    selected payload and source receipt. It is descriptive installation data,
    not independent proof of signature verification or ownership.
  - Read current manager/selector state each time; no persisted ownership
    registry, baked-in channel or store-path source identity. Unknown receipt
    versions/malformed receipts refuse automatic installation without an
    old-version decoder or migration.
  An explicit noncanonical local Atuin composition records null revision
  and null attribute alongside its actual build identity. A managed update
  cannot establish automatic Install eligibility for that local composition
  from the published package's receipt or locked flake reference.
- **JSON and exits:** With `--json`, emit one final object to stdout;
  progress and manager diagnostics are text on stderr. Human output reports
  the same facts. The object has `schema_version: 1` and these fields:
  - `operation`: `check` or `install` (null for an invalid mode);
    `outcome`: `checked`, `installed`, `unchanged`, `cancelled`, `refused`
    or `failed`;
  - `install_kind`: `nix-profile`, `eon-install`, `externally-managed`,
    `unmanaged` or `unknown`;
    `target`: `{profile, entry}`, `{prefix}`, or null. Paths use EON-C10's
    UTF-8 string/otherwise byte-array representation;
    `launcher`: the validated external fresh-launch path, or null, using that
    same path representation;
  - `source`: null or the known source facts: `repository`, `policy`
    (`main`, `edge`, `tag`, `commit`, `release`, `local` or `unknown`),
    `original_ref`, `locked_ref`, `attribute`, `revision`, `archive_url`
    and `archive_sha256`; unknown/inapplicable values are null;
  - `invoked` and `installed`: build objects `{version, build, revision,
    platform}` or null, with unknown fields null. `installed` is the
    selection observed before this operation, independent of `invoked`;
    `running`: `{window, build}` for the contextual running owner, with build
    a build object, else null;
  - `checked_at`: UTC RFC3339 time of this attempt, or null before a check;
    `availability`: `{state, candidate, reason}`, where state is `current`,
    `available`, `different` or `unknown`, candidate is null or
    `{version, build, revision, archive_url}` with unknown fields null,
    and reason is a machine code or null. `current` requires source/build
    linkage, not equal version strings. `available` requires ordering
    evidence; a different branch revision without it is `different`;
  - `capability`: `{install, reason, next_step}`, with a boolean, refusal
    code or null, and human guidance or null. A candidate being discoverable
    never overrides a pin, manager, ownership or trust refusal;
  - `selection`: null for Check, otherwise `{state, selected, source}`, where state
    is `unchanged`, `changed` or `unknown` and selected is the actual
    post-operation build object or null. Source uses the source object above
    for that selection, including its actual locked ref or archive digest,
    or null when unreadable. Unknown cannot yield `installed`;
  - `error`: null or `{code, stage, message, next_step}`. Stage is
    `resolve`, `check`, `confirm`, `fetch-build`, `verify`, `select` or
    `inspect-result`; backend diagnostics remain available on stderr.

  The result/exit mapping is identical with and without JSON:
  - 0: `checked` after a completed Check, including pinned/externally-managed
    or honest unknown-source results; `installed` after successful selection;
    `unchanged` for an eligible install already at the checked target, including
    the same latest eligible direct release/archive; `cancelled` for a human
    decline/EOF before mutation. Successful/cancelled results have null error.
  - 1: `failed`, with `error.code` `remote-unavailable` for network/remote
    metadata failures, `verification-failed` for signature/hash or verified
    payload/URL-version mismatch, `preflight-failed` for payload preflight,
    or `selection-failed` for manager build/selection/read-back failures.
    A target identity or source change observed after Nix ran gives
    `source-changed`, stage `inspect-result`, exit 1 with the observed selection.
    A failed remote check has availability unknown, never current.
    `not-confirmed` also gives `failed`, stage `confirm`, exit 1 as in
    EON-C10, when required `--yes` is absent.
  - 2: `failed`, code `invalid-arguments`, stage `resolve`, no mutation.
  - 3: `failed`, code `unknown-target`, stage `resolve`, for a missing explicit
    installation/profile entry, no mutation.
  - 4: `refused` Install, with non-null `error` whose code equals
    `capability.reason`, using Important failures below. This is not EON-C10's
    supervisor-unavailable status 4; callers distinguish by `operation`.
  - 130: a handled interrupt is `failed`, code `interrupted`. Report final
    selection when possible; abrupt termination cannot guarantee a final object.

  Invalid configuration also gives exit 1 as specified below. No raw backend
  exit replaces this mapping.
- **Configuration:** Keys, all unset by default:
  `updates.nix_profile` and `updates.nix_entry` select one profile/entry
  pair; `updates.bundle_prefix` selects an existing managed prefix and
  excludes that pair; `updates.allowed_signers` names an absolute,
  independently trusted signer-file path. A half pair, conflicting targets,
  relative path, or decoded NUL byte in a validated `updates.*` value returns
  `outcome: failed`, a non-null error with code `invalid-configuration` naming
  the setting and escaped value on NUL, stage `resolve`, exit 1 and no
  mutation. Unset target
  means validated unambiguous discovery, never all profiles or a new prefix;
  unset signers refuses direct Install. CLI selectors replace the entire
  configured target, so a prefix CLI override does not retain a configured
  profile (it skips configured target validation while still validating
  `updates.allowed_signers`, including against NUL, and a CLI profile/entry
  pair skips configuration loading). Add keys only with their consuming implementation and document
  defaults in `docs/CONFIGURATION.md` and config-defaults output then.
  Manual-only checking is fixed initially for network consent/support cost;
  there is no single-value check setting. Periodic scheduling, its interval
  and notices remain later scope. No channel override, custom shell command,
  auto-install/restart, retention or confirmation-bypass configuration is
  added: those values remain fixed by ownership, trust and live-work safety.
- **Important failures:** Install refuses with a reason and manual next step:
  `install-unmanaged`, `install-ambiguous`, `externally-managed`,
  `pinned-install`, `source-unverified`, `provenance-invalid`,
  `unsupported-platform`, `release-unavailable`, `no-newer-release`,
  `installer-unavailable`, `trust-unconfigured`, `target-unwritable`,
  `target-changed` or `operation-busy`. `no-newer-release` applies only to a
  candidate lower than the installed release. Invalid or unverifiable
  signature/hash, malformed remote metadata, build/preflight and selector
  failures are failures, not permission to bypass verification. Preserve the
  previous selection on backend failure before selection, subject to the
  backend's proved transaction behavior; interrupted or externally changed
  selection is reported as observed, never guessed or silently undone.
- **Owner:** Eon product/distribution policy and helper. Nix owns profile
  selection; `eon-install` owns direct selection/verification/retention.
  Runtime and Venus consume resolved policy/results without taking either
  manager's ownership.
- **Consumes:** EON-C2/C6's one graph, C3's opaque distribution inputs,
  C5's installer lifecycle, C7's platform scope, C10's CLI parity and path
  representation, C11's live-work isolation and C37's release-policy limits.
- **Boundary:** Installation selection only, not live adoption, publication,
  channel promotion/switching, repinning, rollback UI, background service or
  compatibility policy. It adds no support promise beyond the named platform
  and distribution proofs.
- **Proof:** Check (`eon-update-button-f10d1.2`): the `eon` crate's
  `update` fixture tests cover argument rejections, discovery through the
  starting path's profile chain (one owning entry, declarative and Home
  Manager launches, no owner, the profile's own output started directly,
  conflicting owners, an Eon window's own build, no HOME), source policies,
  receipt linkage, remote ordering and failures, backend failures and
  timeouts, exits and JSON fields; the
  `update_check_reports_a_profile_entry_as_one_json_object_without_changing_it`
  test runs the binary, and a copy started through a fake default profile,
  against stub `nix` and a stub pinned curl. The package build
  writes and the candidate check reads the receipt. Install
  (`eon-update-button-f10d1.3`) extends the binary fixtures with consent,
  exact-name/version refusals, source/entry revalidation, manager failures,
  cancellation/child cleanup, configuration precedence and actual read-back.
  The 2026-11-08 isolated Linux observation uses a disposable native Nix
  profile with `eon+x` on its original edge ref and unrelated coreutils;
  the real upgrade retains coreutils, reports B's actual receipt, leaves
  A's two-pane window/build/layout intact and makes a fresh launcher use B.
  A real external removal after the final recheck upgrades no other entry
  and reports failed/unknown selection, proving the advisory-lock limit.
  This observation ran on x86_64 Linux with the helper
  `/nix/store/53xf26rj0hvaim5x2xrrl4r6la49xa5c-eon-0.1.21`, built from tree
  `24ffad347a1b4a331eefc1eeae5e6bbdab38e9fd` before the review fixes, and proves
  only that build. It passed again with
  `/nix/store/7jkfa36c7228b2jx3xbj9l0mgn404hb1-eon-0.1.21`, built from tree
  `aad672a22fdc84b5869590c0518c096f8e56f779` after the first review round. Later
  fixes had only focused checks. `eon-update-button-f10d1.3` summarises the
  results.
  Prefix and native macOS Install/HTTPS proof remain open.
  Local Atuin (`eon-0w5w1`): the no-Helix closure check requires null revision
  and attribute in such a composition's receipt, and the bead records both
  products' receipts and a refused managed update on x86_64 Linux.
- **Open proof:** Cheapest falsifiers for the clauses above:
  - Product helper/Trigger: argument fixtures reject mixed/implicit package
    modes; isolated normal launch invokes neither Nix nor update networking.
  - Target/Provenance: identical-output owners, a pinned old executable, wrong
    product attribute/ref, and invalid/unknown/dirty receipts cannot authorize
    discovery or mutation; verify one relocated artifact's receipt identity.
  - Check/JSON/exits: fixtures cover each outcome/code/status above, same-version
    changed revision, offline/rate limit and nullable launcher; stdout is one
    object and Check writes no selector.
  - Nix/managers/platform: a disposable custom profile updates only its one
    moving-ref entry; pin/declarative/unmanaged cases mutate nothing. A second
    writer changes the entry between consent presentation and mutation: get
    `target-changed` or the manager's refusal, with no CAS claim. Repeat the
    profile/app-selector check natively before claiming Apple Silicon behavior.
  - Installer: isolated signed A-to-B through A's exact installed helper selects
    B; a candidate archive's helper must never run. URL/version mismatch,
    missing helper/signer,
    foreign prefix, wrong/draft asset, lower release, bad signature/hash and
    interrupted staging never yield installed. Reuse unchanged C5 lower proof.
  - Consent/cancellation/live work: noninteractive discovery alone returns
    `install-ambiguous`, missing `--yes` returns `not-confirmed` (1), and a
    stale UI snapshot changes nothing. Cancel within .3's documented deadline
    and inspect selection; install B while isolated A's
    processes/layout/version/focus and retained payload remain, then launch B.
  - Configuration: parser/defaults fixtures cover unset/override/conflicting
    targets, relative paths and missing trust, with matching docs/defaults.

## EON-C42 — Worktree tabs

- **Status:** Planned (`eon-el45.1`), approved on 2026-11-10 by eon-overseer
  under Lucca's standing rule to decide unless critical. Nothing is
  implemented.
  Amended on 2026-12-24 (approved by eon-desk) by `eon-remote-workspaces-52i4.6`: a checkpoint restores a tab's directory bytes, and a synthetic recovery tab proves no earlier worktree use.
- **Consumer:** A person, or an agent or script running as that person, who starts a piece
  of work in its own Git worktree, lists the worktrees of a repository, and removes one.
- **Trigger:**
  - `eon tab create --worktree NAME [--base REF] [--no-focus] [--json] [-- COMMAND [ARGS...]]`;
  - `eon worktree ls [--json]`;
  - `eon worktree remove NAME|PATH [--ignored] [--yes] [--json]`.
- **Result:**
  - **Terms.**
    - *Repository*: the Git repository whose work tree contains the caller's working
      directory. Its *main worktree* is the first entry of Git's worktree list.
    - *Worktree*: a linked worktree of that repository. The main worktree is never one.
    - *Marker*: the file `eon-worktree` in a worktree's own Git directory (the path Git
      gives for it there). Eon writes it once, when it creates the worktree. It holds four
      lines: `version 1`, `branch <full ref name>`, `base <base>` and `created <Unix
      seconds>`. Git deletes it with the worktree, and a worktree made any other way has
      none.
    - *Managed worktree*: a worktree with a marker Eon can read. Being managed does not
      depend on what is checked out. Every other worktree is *unmanaged*: Eon lists it and
      never removes it or its branch. A marker of another version makes its worktree
      unmanaged and is never rewritten.
    - *Base*: the full name of a branch or remote-tracking ref, or a commit ID.
    - *Worktree tab*: a tab whose EON-C17 launch directory is the root of a worktree. The
      two paths are compared after resolving symbolic links and `..`. A launch directory
      is *in* a worktree when, resolved the same way, it is the root or lies under it. Eon stores nothing
      about the tie: `eon tab create --dir` and `eon tab directory` onto a worktree make a
      worktree tab as `--worktree` does.
  - **Create** (`eon-el45.2`). `eon tab create --worktree NAME` does, in order:
    1. It finds the repository and requires Git 2.38 or later and a main worktree that is
       not bare.
    2. It validates NAME: 1 to 64 bytes of `A-Z a-z 0-9 . _ -`, not starting with `.` or `-`,
       not ending with `.` or `.lock`, and without `..`.
    3. Before any Git change, it checks that the tab could be created: the supervisor
       answers, it accepts the caller, and a COMMAND comes from a calling terminal
       (EON-C10).
    4. It resolves the start commit: `--base REF` when given, otherwise the HEAD of the
       caller's working directory. Eon never fetches.
    5. It asks Git for a new worktree on a new branch at that commit. The branch is
       `[worktree] branch_prefix` followed by NAME. The directory is `[worktree] path` with
       `{name}` replaced by NAME and `{repo}` by the leaf of the main worktree's directory;
       a relative `path` resolves against the main worktree's directory, and `..` is
       resolved before use. Eon never creates a detached worktree and never checks out an
       existing branch.
    6. It writes the marker. The base is the full name of the branch or remote-tracking ref
       that `--base` named; without `--base`, the branch the caller's HEAD is on; in every
       other case (a tag, a commit ID, an expression, a detached HEAD) the start commit's ID.
    7. It creates the tab exactly as `eon tab create --dir <directory>` does (EON-C10), with
       the same `--no-focus`, `-- COMMAND` and caller rules, and no EONW change.

    `--worktree` excludes `--dir`; `--base` requires `--worktree`. The JSON reply is
    `tab create --dir`'s reply plus `worktree`: `{name, path, branch, base, head}`, and,
    from `eon-el45.6`, `stale_worktrees`: the number of stale managed worktrees of the
    repository, or null when it could not be counted. The human output adds one line
    naming the worktree and, when that number is above zero, one line that says so and
    names `eon worktree ls`.
  - **List** (`eon-el45.6`). `eon worktree ls` lists every worktree of the repository,
    managed first. It needs no supervisor and changes nothing. A value Eon cannot
    determine is null, never a guess. Each entry has:
    - `name` (the leaf of its directory), `path`, `branch` (null when detached), `managed`
      and `base` (null when unmanaged);
    - `uncommitted`: the number of staged, modified, deleted, conflicted and untracked
      files and changed submodules. Untracked files and submodule changes count whatever
      the user's Git configuration says. Null when the directory is missing;
    - `ignored`: the number of ignored entries Git reports there, a directory of ignored
      files counting once. Null when the directory is missing;
    - `unlanded`: 0 when its work is landed, otherwise the number of commits on its HEAD
      that the base does not reach. For an unmanaged worktree the base is the branch
      checked out in the main worktree. Null when there is no such base, the base does not
      resolve, or the directory is missing;
    - `created_at`: the marker's `created`; for an unmanaged worktree, the modification
      time of its `.git` file, or null when that file is missing;
    - `stale`: true when it is older than `[worktree] stale_after`; null when `created_at`
      is null;
    - `state`: what `eon worktree remove` would find now, by the Clean rule. It is one of
      `clean`; `not-clean` with `reasons`; `missing`, when its directory is gone; and
      `unmanaged`. It is a reading at that moment, not a promise that a removal succeeds;
    - `tabs`: the tabs of the addressed window whose launch directory is in that worktree,
      each as `{session, tab}`. An empty list means none; null means no window could be
      asked. Other windows are not asked.

    The human output prints one line per worktree with its name, branch, age, the counts
    and a stale mark. This is where a worktree's age and unlanded commits are always
    readable; the create reply is the moment Eon raises stale ones unasked.
  - **Landed.** A worktree's work is landed when a trial merge of its HEAD into the base
    produces exactly the base's tree. Nothing else decides it, and the same test applied
    to a branch's tip decides whether that branch is landed. What follows from the test:
    - it passes for work the base already contains, however it got there;
    - it passes whenever the base reaches HEAD, even if the base later reverted that work,
      because Git then has nothing to merge;
    - it passes for commits that change nothing in sum, such as an empty commit or a
      commit and its revert;
    - it fails when the merge would change the base's tree or would conflict, as when the
      base later rewrote the same lines.

    Eon reads the base as this repository has it and never fetches. Whether a branch was
    pushed is not part of this rule or of Clean.
  - **Clean.** A managed worktree is clean when every one of these holds; anything Eon
    cannot determine counts as not clean:
    1. its HEAD is on the marker's branch (`branch-changed` otherwise), and no merge,
       rebase, cherry-pick, revert or bisect is in progress (`operation-in-progress`);
    2. `uncommitted` is 0 (`uncommitted`);
    3. its work is landed (`unlanded`; `base-missing` when the base does not resolve);
    4. it is not locked (`locked`).
  - **Remove** (`eon-el45.4`). `eon worktree remove NAME|PATH` removes one managed worktree
    of the repository, found by the leaf of its directory or by its path. It is the only
    way Eon removes a worktree, and it always acts on a request that names it.
    - *Locked:* it changes nothing and fails with `locked` before anything is listed or
      asked, whatever the other reasons and whatever flags were given. The person unlocks
      the worktree with Git first.
    - *Clean, no ignored files:* Eon asks Git to remove the worktree without force.
    - *Clean, with ignored files:* it changes nothing and fails with `ignored-files`,
      giving the count and the first entries, unless `--ignored` was given. `--ignored`
      is the request to delete the ignored files with the worktree, and nothing else.
    - *Not clean, and not locked:* it lists the reasons, the uncommitted files, the unlanded commits and
      the ignored entries, and asks, as EON-C10's CLI confirmation does: a yes proceeds,
      any other answer at a terminal changes nothing and exits 0, input that is not a
      terminal fails with `not-confirmed` unless it is a yes, and `--json` never asks and
      fails with `not-confirmed` unless `--yes` was given. `--yes` is that yes in every
      mode: with it nothing is asked. Once confirmed, Eon asks Git to
      remove the worktree with force, which deletes everything the list named.
    - *Branch.* After the worktree is gone, Eon deletes the marker's branch only when the
      worktree's HEAD was on that branch, the branch's own tip is landed, and
      `[worktree] delete_landed_branch` is true. The deletion names the tested commit and
      fails, changing nothing, when the branch's tip is no longer that commit. In every
      other case, `branch-changed` included, the branch stays.
    - *What every removal discards.* The worktree's own HEAD reflog and private refs go
      with it, as with `git worktree remove` itself, so a commit that only they reach,
      such as one dropped by a reset, becomes unreachable. Stashes belong to the
      repository and are never touched.
    - *In use.* It refuses with `worktree-in-use`, naming the session and tab, when a tab
      of the addressed window has its launch directory in the worktree. With no window to
      ask, it proceeds, and the reply's `window_checked` is false. No window to ask means:
      no supervisor answers for the addressed window, it runs another EONW version, or
      it rejects the caller. A window of an older build therefore does not block a
      removal made from outside it. The check and the removal are not one atomic step, as EON-C10's
      inspect-then-close is not: a tab bound in between keeps a launch directory that no
      longer exists, and EON-C17's rule for a vanished directory applies.
    - *Outcome.* The reply reports what Eon found after acting, not what it intended:
      `{name, path, branch, outcome, reasons, detail, remaining, window_checked}`. `outcome` is `removed`,
      `kept` (nothing was attempted or Git refused before changing anything) or `partial`
      (Git or the branch deletion failed after something changed). `remaining` is
      `{directory, registered, branch}`, each true while that thing still exists, and
      `detail` carries Git's message. A removed worktree whose branch could not be deleted
      is `partial` with `remaining.branch` true.
  - **Never.** Eon never: removes a worktree without a `worktree remove` that names it,
    a failed create included;
    removes or modifies an unmanaged worktree or the main worktree; forces a removal
    without the confirmation above; overrides a Git lock; prunes worktree records,
    collects garbage, stashes, resets, cleans or runs a network command; deletes a branch
    whose tip is not landed or is no longer the tested commit; or edits a tracked file, `.gitignore`
    or `.git/info/exclude`.
  - **Configuration** (`docs/CONFIGURATION.md` and `eon config defaults`, `[worktree]`):
    - `path = "../{repo}.worktrees/{name}"` (`eon-el45.2`). It must end in the component
      `{name}`, so that a worktree tab's header leaf (EON-C8) is NAME; `~/` and absolute
      paths are accepted; any other placeholder is rejected with the rest of `config.toml`;
    - `branch_prefix = ""` (`eon-el45.2`);
    - `stale_after = "24h"` (`eon-el45.6`): a positive number of `m`, `h` or `d`;
    - `delete_landed_branch = true` (`eon-el45.4`): when false, Eon never deletes a
      branch.

    The CLI reads these at each command.
- **Important failures:**
  - Create, exit 2: `invalid-worktree-name`; `--worktree` with `--dir`; `--base` without
    `--worktree`.
  - Create, exit 1, before Git changed anything: `not-a-repository`, `bare-repository`,
    `git-unavailable` (no `git` on the caller's PATH), `git-too-old`, `worktree-exists`
    (the directory exists or Git has it registered), `branch-exists` and `unknown-base`.
    Step 3's failures keep EON-C10's codes and statuses.
  - Create, once Git was asked for the worktree: every failure reply carries `left`:
    `{path, branch}`, each null when that thing does not exist afterwards, read after the
    failure and not assumed. Git can fail after creating the branch, or after creating
    the worktree when a hook fails, so `git-failed` does not mean nothing was created.
    Eon removes nothing on any of these paths: a hook or another process may already
    have written into the new worktree. The person or agent removes what was left.
    - Git reports failure: `git-failed` with `left`.
    - The marker cannot be written: `marker-failed` with `left`. The worktree has no
      marker, so it is unmanaged and Eon will not remove it; the message names
      `git worktree remove` and the path.
    - The supervisor refuses the tab with a typed failure: the failure keeps its code and
      status and carries `left`. The worktree is managed, and the message names
      `eon worktree remove NAME`.
    - The reply is lost or the supervisor becomes unreachable (exit 4): the tab may
      exist, and `left` names the worktree.
  - Remove, with nothing attempted: an unknown NAME exits 3 (`unknown-worktree`); a NAME
    that matches two managed worktrees exits 1 (`ambiguous-worktree`, naming both paths; a
    PATH selects one); `worktree-in-use`, `unmanaged-worktree`, `locked` (checked before `ignored-files`
    and before any confirmation), `ignored-files` and `not-confirmed` exit 1.
  - Remove, once Git was asked: a refusal that changed nothing is `kept` with reason
    `git-refused` and Git's message, as for a clean worktree with initialised submodules;
    only the confirmed remove uses force. A failure after something changed is `partial`,
    exit 1, with `remaining`.
  - A worktree whose directory vanished is listed as `missing`; Eon does not prune it.
    When Git cannot resolve the links between the repository and a worktree, or the main
    worktree's directory is unavailable, the command fails with Git's message and can be
    retried after the person repairs them.
  - Two tabs created at once with one NAME: one fails with `worktree-exists` or
    `branch-exists` from Git's own check; Eon adds no lock.
  - Every Git message Eon passes on is bounded to 4 KiB.
- **Owner:** Git owns worktrees, branches, the index, the working files and their
  registry. Eon Runtime owns the three commands, the marker and the Clean and Landed
  rules, all in the CLI; the supervisor holds no worktree state and runs no Git. Eon
  supplies the `[worktree]` defaults.
- **Consumes:** EON-C10 (`tab create --dir`, session inspection, confirmation and exit
  statuses), EON-C17 (the launch directory), and the `git` on the caller's PATH, 2.38 or
  later. Eon does not package Git.
- **Boundary:**
  - No removal when a tab, session or window closes, by any route; no notice or event
    about worktrees. `eon-el45.7` spikes that and drafts it as a later amendment.
  - No Eon registry of worktrees, and no record of a tab's tie to one beyond the launch
    directory. An exact checkpoint restores those directory bytes. A synthetic
    recovery tab has fresh policy and cannot establish prior worktree use (EON-C15).
  - Eon sees a worktree's use only through the tab launch directories of the addressed
    window. It does not see another window's tabs, a pane that changed directory, a
    recovered synthetic tab, a process that outlived its terminal, or a program outside Eon. A
    removal can take the directory from under any of them, and Eon makes no promise about
    what such a process writes or loses.
  - No pane-level worktrees; no checkout of an existing branch; no detached worktree; no
    bare main repository; no submodule support beyond reporting Git's refusal.
  - No fetch, push, pull request, merge, rebase or landing by Eon; no diff review or
    restore (`eon-el45.5`).
  - No setup file and no copy or symlink of ignored files.
  - No count cap or age sweep; no security isolation (`eon-az9`, `eon-lhuqb`); no
    copy-on-write checkouts; no platform beyond EON-C7's.
  - Showing worktree state in the tab header or Eon Bar is a feature, not part of this
    contract; a JSON field it needs amends EON-C10.
- **Proof:** None; planned. Each child records its own.
- **Open proof:** Everything.

## EON-C43 — Per-user host-wide heavy-run admission

- **Status:** Planned. Approved by Lucca on 2026-11-12, relayed by
  eon-overseer in `eon-eon-agent-lr8sx.21.1` comment 7407
  (2026-11-12T19:18:06Z): “you decide” over eon-desk's yes, approving
  decisions 1–7 of plan SHA-256
  `e38eca87e900c1cea2c78547b3db8fd7fffa53261070529f95d1d4bb678b3677`.
  Implementation and runtime proof are pending. Delivery is phased: thin
  guarded run/list/reconcile precedes watch, priority and full quiet commands;
  unimplemented surfaces/defaults remain explicitly Planned, never advertised
  as available. Existing quiet protection is preserved at live cutover.
  Amended on 2026-11-14 (approved by eon-desk under Lucca's standing delegation, relayed by eon-overseer in INBOX 2026-11-14T17:37:51Z, recorded approval time approximately 17:45Z; “auto-decide. i only decide major stuff” (2026-11-13), for the bead Lucca approved with “4core is fine” and “go ahead” (2026-11-14)) by `eon-eon-agent-lr8sx.30`: opt-in Boat build execution is
  first delivered through the moved `eon agent slot run` and `eon agent slot ls`
  commands and their `agent.toml` slot configuration. This does not deliver the
  planned `eon slot` commands, canonical host-policy configuration, host guard,
  recovery or quiet-reservation interfaces described below. The remote clauses
  apply to that delivered route; its existing local admission and quiet policy
  remain in force. Each route's availability and proof are recorded in its own
  Proof/Open proof entries.
  Amended on 2026-11-16 (approved by eon-lead under Lucca's standing rule, INBOX20:36:52Z, exact bead/23 text after Opus approval) by `eon-eon-agent-lr8sx.30`: local delegation/source-match.

  Amended on 2026-11-20 (approved by eon-lead, INBOX 02:18:45Z, exact bead/contract-proposal.md text) by `eon-klt8h.1`: qualified bootstrap-image pin, cold-only starts, image-based machine selection.

  Amended on 2026-11-25 (approved by eon-desk under the contract-text delegation, comment 8860) by `eon-r8hjf`: defines the prepaid compute budget for the existing
  Boat route. Its bead records exact-tree proof.
- **Consumer:** A person or cooperating local agent running a heavy foreground
  command, in any project or terminal, under the same operating-system user.
- **Trigger:**
  - `eon slot run [--class heavy|nix|priority] [--project LABEL] [--owner LABEL]
    [--wait-timeout SECONDS] [--quiet ID] -- COMMAND [ARG...]`;
  - `eon slot list [--json]` or `eon slot watch [--json]`;
  - `eon slot reconcile ID [--stop-owned] [--json]`;
  - `eon slot quiet reserve --start RFC3339 --seconds N --owner LABEL [--json]`,
    `eon slot quiet list [--json]`, or `eon slot quiet finish ID [--json]`.
- **Result:**
  - **One host scope per user.** Every invocation of this command uses the
    same private queue and policy, independent of cwd, project, Eon window,
    provider account, HOME/XDG overrides and Eon configuration/runtime-root
    overrides. On Linux its canonical account home comes from the OS user
    database: configuration is `<account-home>/.config/eon/slots.toml` and
    state is `<account-home>/.local/state/eon/slots`. There is no production
    alternate-root selector. It requires no running Eon supervisor. It prints
    these paths in listing output so inconsistent participation is diagnosable.
  - **Admission and ordering.** Queue registration assigns a monotonically
    increasing sequence under one short cross-process admission lock. Each
    waiter retains its ticket while waiting. New grants respect configured
    global foreground capacity and class limits; holders may temporarily
    exceed a subsequently reduced limit without being preempted. FIFO holds
    within a class across projects. Only eligible class heads compete; the
    oldest ordinary head wins, with priority grants limited by the configured
    burst when ordinary work can run. Quiet reservations are an explicit
    separate exclusive admission mode. There is no general front-of-line
    override. Conditional progress assumes holders eventually finish, the
    host guard clears and quiet reservations leave ordinary admission time;
    no fixed maximum start delay or completion time is promised.
  - **Guard before grant.** Immediately before each grant, the admission owner
    reads host load, available memory and configured memory/I/O pressure
    limits. It admits only after all enabled conditions have remained clear
    for the configured interval. Missing, malformed or inaccessible required
    observations refuse new starts, never imply an idle machine. Load/quiet/
    capacity waits hold no heavy slot; no command runs and then waits for
    admission. Policy changes are reread while queued. Invalid policy holds
    new grants with a visible error. Reducing capacity never kills a holder.
    A quiet exemption or priority class never bypasses the host guard.
  - **Execution and lifetime.** Local run executes exact argv without shell parsing,
    with cwd and standard streams preserved, configured nice value and child
    environment limits. Caller argv remains the caller's responsibility;
    Eon does not rewrite arbitrary Cargo, Nix or test-runner syntax. One
    non-inherited flock-compatible lock per slot protects the holder. Normal
    exit or interruption reconciles the owned foreground process group before
    releasing its capacity. TERM/CONT then bounded KILL/reap is limited to
    proven owned identities; unrelated processes are never signalled. A
    wrapper crash releases its kernel lock, but a record of possibly surviving
    work remains unknown and prevents reusing that capacity until its end can
    be established. Kernel lock release alone is not proof that work ended.
    Deliberately detached children and external build daemons are outside
    process-group containment. Nested acquisition by an existing holder's
    command fails before queueing; an environment marker alone proves no
    ownership and cannot authorize bypass.
  - **Opt-in remote builds.** A configured list of supported command shapes may
    select Boat for builds and isolated tests; absent policy selects local
    execution. Remote execution preserves the permitted argv, the repository-relative
    working directory and live standard output and error, within a verified export
    of the captured Git tree, including tracked uncommitted changes and all tracked
    files such as issue data. Outside that repository tree, it never transfers
    the caller's Git history, credentials, arbitrary environment or absolute host
    paths. Desktop/GPU proofs,
    visual checks, timing/frame benchmarks, profile installs and Update stay local.
    Before each VM start, admission verifies Boat reachability, a
    builds-only environment with credential passing disabled, the compute
    budget and start allowances, the configured reserve and bounded run lifetime.
    On the verified standard paid plan, the compute budget combines plan-included
    time and verified prepaid pack time. Trials use plan-included time up to the
    trial cap and exclude pack credit. Admission requires Keep Going disabled
    and refuses starts beyond the start allowance and all pay-as-you-go or
    invoice overage. A remote
    run holds a separate remote lease, leaving local heavy capacity free.
    Policy refusal or pre-execution unavailability
    falls back through the local queue with a reason. A configured host-only
    local admission runner may own this local queue: the handoff preserves
    original queue age, releases native capacity before the delegate waits or
    runs, and retains its true status and private fallback output. When remote
    source identity was captured, local fallback requires matching repository,
    repository-relative working directory and tree before admission and again
    before execution; mismatch or unverifiable source exits 125. The local
    runner prefix, configuration and verification metadata never reach the VM.
    A remote command failure
    passes through; lost contact after execution may have begun never triggers
    an automatic duplicate local run. Every owned VM ID and command identity is
    recorded before execution, and deletion is confirmed after the run. Unknown
    remote cleanup remains visible and prevents another remote start until
    reconciled. Queue/grant/exit records and listing identify local or Boat
    execution and retain the proven tree, duration, usage cost and result or
    uncertainty. Complete output is retained in a separate private caller run log;
    public inspection/history do not include it.
    Remote heavy execution resolves memory policy and locality before queueing
    a remote ticket or claiming its lease. Built-in class defaults are default6G,
    nix8G, rune8G and bench4G; the shared heavy policy may change them and
    HEAVY_MEM overrides with whole-gigabyte values1–12G. Quiet-exempt timing jobs
    stay local. A cap selects the smallest machine type that has a qualified
    bootstrap image and whose ceiling covers it: default up to 6G, large up to
    its measured configured ceiling. Only large has a qualified image, so remote
    runs use large, with size-aware compute-budget guards. Remote runs share a
    Boat lease pool. `slots.boat.max_parallel_leases` accepts integers 1 through 3
    and defaults to 1. Each lease owns one VM and one journal. Eligible waiters
    retain the existing queue order and quiet policy. Lowering the limit lets
    current holders finish and blocks new grants until the occupied count falls
    below the configured limit. Unresolved cleanup continues to block new remote
    starts. Admission verifies the identity of active VMs and reserves compute
    for the candidate and live siblings. The configured reserve applies to the
    combined budget on the standard paid plan. In-flight checks account for
    concurrent consumption and teardown. Unverified or expired pack terms fail
    closed on the standard paid plan. `slot ls --json` retains the aggregate Boat
    fields and reports each occupied lease, including preflight occupancy.
    A cap that only an unqualified type covers uses local admission with
    an unpinned-image capacity reason before remote queueing.

    **Qualified bootstrap image.** Each remote run starts one fresh VM from the
    reviewed bootstrap-image pin built into Eon for its machine type. The large
    pin is Boat named snapshot `eon-builds-nix-2-34-7-large-klt8h-v1`, snapshot
    ID `9c882067-a76c-4580-9a53-c90ad574441e`, source VM `bx_vfxzz24a`,
    environment `eon-builds` version 2, recipe SHA-256
    `7a5da4f0f0a1bf9de41b47695ae48f94ed115b7145cba5b941bcee2019dd708f`. Before
    the start, the configured environment must be that environment at that
    version, and Boat's named-snapshot inventory must hold exactly one row with
    that name, carrying that ID and source, in state ready, and of type large
    when the row reports a type. The start names the pinned image with captures
    disabled. Before anything else runs on the VM, it must report an active
    state, no creator logins and the pinned type, environment and version; the
    inventory row must still match; and the VM must hold the recipe digest
    followed by a newline in `/opt/eon-boat/recipe.sha256`, a regular file that
    is not a symlink, owned by root:root with mode 0444. An absent, unready or
    unreadable row, an unreadable or inactive VM, and an absent or unreadable
    marker are unverified. A different ID, source, type, environment name or
    version, a duplicate row, and a marker with other content, ownership, mode
    or file type are mismatched. Either refuses before the workload, and nothing
    is copied from a refused VM. A refusal before the start uses local admission
    with a named reason; after the start it does so only once the VM's deletion
    is confirmed, and otherwise remains unknown cleanup that exits 125 and
    blocks the next remote start. Boat reports no origin snapshot for a clone,
    so the image identity rests on the named row before and after the start and
    the guest marker. Stopped VMs and warm snapshots are not reused; each VM is
    deleted after its run, and a leftover `slots.boat.snapshot` setting is
    ignored with a warning.

    Above the qualified ceiling, locality is decided at ticket creation with a
    capacity reason, without remote waiting.
    A determinately unavailable selected type uses local admission with a capacity
    reason before remote queueing/lease claim; invalid limits fail before queueing.
    The guest cap covers preparation and every workload descendant, disallows
    swap and applies Rune MemoryHigh one GiB below a cap of at least2G. Verify
    the exact cap, ancestors and controller headroom before preparation begins;
    inability to apply it chooses local before work, never an uncapped or reduced
    cap. The controller stays outside the workload scope. No build runs outside
    the job scope (no external build daemon). A verified job-limit OOM returns137 and
    reports OOM-KILLED with class/cap in output, receipt and exit event, including
    during preparation. A proven guest-wide OOM is explicitly Boat VM out of
    memory/uncertainty125. Mixed job-limit and VM-wide OOM is also VM-wide125,
    never OOM-KILLED; unavailable causal evidence is OOM-cause-unknown125.
    A kill counter or signal alone does not prove the job's limit caused OOM.
    Provider identity: no caller credentials reach the VM; Boat's own
    sandbox-scoped identity (ASCII_TOKEN, BOAT_ID), which acts only on that
    sandbox, is present on the VM and absent from the build. See
    [Boat access rules](https://docs.boat.dev/environments/access) and
    [reserved environment names](https://docs.boat.dev/environments/secrets).
    The raw VM may contain `/home/user/.config/ascii/boat/config.json` only as
    a regular JSON file whose object contains exactly the string fields
    `api_url` and `channel`. Its schema is checked before every source upload;
    unknown fields, malformed JSON or any other schema refuse remote execution.
    No file values are logged or returned. Caller credential files remain
    forbidden.
  - **Recovery by CLI.** `reconcile ID` takes the same admission lock and
    reports recorded identities, current lock/process observations and its
    result. It releases a stale capacity reservation only after proving the
    wrapper/owned work ended and the slot lock is free; boot changes and PID
    reuse are checked, not treated as a matching live process. Live, unreadable
    or ambiguous work remains held with an actionable reason. `--stop-owned`
    may terminate a surviving foreground group only when its ownership is
    proven and its wrapper has ended; it confirms completion before release.
    It refuses to stop a live wrapper or signal any recycled/unproven identity.
    There is no unconditional force-release or silent timeout that admits over
    possibly running work. Successful reconciliation writes an atomic outcome;
    `--json` returns schema 1, ID, released/held and evidence/reason codes.
    Inspection/reconciliation remains available when admission is held.
  - **Quiet reservations.** A valid non-overlapping reservation holds new
    ordinary grants during its recorded UTC interval without stopping running
    work. A run selecting its active reservation ID waits for all prior
    holders/unknown work to drain and takes exclusive capacity. Only one timed
    run may hold that reservation at once. Ordinary work and other priority
    runs cannot overlap it. A booking that has expired before a timed run
    starts refuses that start. A timed run may enqueue before its reservation
    and visibly wait until its start. If it overruns the interval after admission,
    ordinary admission stays held until its completion/reconciliation; a
    premature finish request is refused. A reservation ID selects a lease,
    not an authentication boundary between programs of the same user. No
    clean benchmark or timely start is promised against unqueued activity.
  - **Visible waiting.** On queueing, reason changes and each configured
    heartbeat, stderr reports ticket ID, class, project/owner labels, age,
    queue position and blocking reason; it reports the grant and exit too.
    At the alert threshold it emits one overdue-wait alert per ticket.
    Human and JSON listing/watch expose the same typed state: `schema: 1`,
    effective capacity/guard facts and thresholds, quiet reservations, holders,
    waiters, sequence/age and reason codes. Position is per class, not a
    promise of start time. Watch emits a snapshot then changes and overdue
    alerts; a newly attached watcher reports already overdue tickets once.
    These paths work without a supervisor and never focus a window. Listing
    does not create or repair state; absent state is an empty queue. Faulted
    records/observations are explicit unknown/error data, not omitted holders.
    Host load/pressure facts are shown even when no ticket or holder exists.
    Output states that attribution to managed versus unqueued work is unknown;
    when the host guard is active with no known/unknown managed work, it marks
    `host_busy_without_holders`. This is not a process/intruder diagnosis: load
    can remain elevated after earlier work exits. It never fabricates an
    unqueued load value by subtracting holder count from load average.
  - **Private state.** Persisted formats carry a version; state directories
    are private (0700), files private (0600), writes atomic and reads bounded.
    Owner/type/symlink checks protect lock/state paths. Exact boot/process
    identity and ticket locks fence dead tickets and PID reuse; unreadable or
    ambiguous live state is preserved and blocks unsafe grants. Incompatible
    live state refuses admission rather than creating a second queue. Do not
    replace a live lock inode or discard state because its version differs.
    Queue/grant/exit records retain IDs, attribution, timing and outcomes;
    public output/history omit arbitrary argv, environment values and command
    output. The executable basename may identify the command; labels are
    caller-supplied and must not contain secrets. Unix paths use C10's
    string-or-byte-array representation. JSON failures use error.code/detail.
- **Important failures:** Invalid syntax/configuration, unknown classes,
  invalid/overlapping reservations and invalid option combinations exit 2;
  operational/state/probe/spawn/nesting refusal exits 1. Optional admission
  timeout expires with 124, removes only that queued ticket and starts no
  command. A wait of zero means no admission deadline; waits remain visible
  and interruptible. SIGINT/SIGTERM/SIGHUP while queued cancels only this
  ticket and exits 128+signal. After a start, the foreground command's exit
  status or 128+signal passes through after confirmed cleanup; interrupted
  wrappers use 128+signal after cleanup. Unknown cleanup exits 125 and leaves
  capacity held logically for reconciliation. Pre-start state writes must
  succeed before the command can execute. Loss of diagnostic stdout/stderr
  never detaches or abandons owned work. No implicit unqueued fallback exists.
  Reconcile exits 0 only for verified release/already-released state; held or
  refused recovery exits 1 with its evidence/reason. Unknown cleanup during
  --stop-owned retains 125 and the logical reservation.
- **Owner:** Eon Runtime owns host admission, process/lock identity, queue and
  quiet state, configuration resolution and typed inspection. Eon owns product
  defaults and distribution. Starcompass/the user's coordinator selects which
  work is heavy, when to reserve quiet time and which work deserves priority;
  project tooling supplies command-specific parallelism limits.
  During the moved-command phase, eon-agent owns the Boat adapter and its
  configuration under the existing slot owner; it does not implement a second
  host admission policy. The coordinator owns deployment of any private heavy
  front end that delegates to that queue.
- **Boundary:** Full Eon CLI, initially implemented/proved on x86_64 Linux;
  unsupported platforms fail explicitly until their own proof. EON-C7's
  existing platform status is unchanged. The queue mechanism is independent
  of Nix and works through both approved full-Eon delivery tracks (Nix and the
  Linux Nix-free archive); generic command examples require neither Nix nor
  Cargo. No new architecture/distribution claim is made without its proof.
  Per-user, across projects on this
  machine, with the opt-in Boat build route above; no cross-user/global
  administrator service, remote agent sessions or remote Eon workspaces,
  service-manager requirement, preemption, automatic detection/adoption of
  arbitrary processes, thermal controller, hard CPU/RAM quota or all-descendant
  kill guarantee. Cooperation by every launcher is required. This is host
  command admission, separate from EON-C40's provider admission, quota and
  attempt lifecycle; it changes no C40 timer or scheduling promise. No task
  graph, automatic bead consumption or recurring-work scheduler is introduced.
- **Consumes:** EON-C4 and EON-C7; existing C10 error/path conventions only,
  without a supervisor or EONW request. EON-C9's override-selected window
  configuration does not select this host-wide queue's policy.
- **Proof:** Queue planning only at Eon `1390bc25d35ca7c9d49371c3c0520ae2dba85c56`.
  References are not runtime proof. For the Boat route, `eon-klt8h.1` #8404
  records three attended pinned cold starts from the qualified large image on the
  installed profile. `85932b35` pins the image.
- **Open proof:** Class FIFO/bounded priority and capacity; host guard failures
  and recovery without slot occupation; spawn/publication/crash/cancel races,
  PID reuse and nested refusal; group cleanup and CLI unknown reconciliation,
  including live-holder refusal and safe --stop-owned recovery;
  mixed-project, outside-Eon and isolated-env participation in one queue;
  corrupt/private/versioned state; byte-safe structured listing/watch; quiet
  drain, exclusion, expiration and overrun; full applicable Rust/Nix delivery
  surfaces and one isolated installed observation using an overseer-provided
  candidate. Model-language choice and model checking remain pending.
  Boat route: policy-negative/local fallback, exact dirty-tree transfer,
  credential absence, prepaid-budget and trial-cap refusal, full result/log
  return, remote listing, cancellation/contact-loss cleanup, and one real remote
  landing gate with laptop-load observations. Confirmed post-run deletion
  (asynchronous deletion completion is `eon-f676x`). Cold bootstrap within
  the configured lifetime and flake inputs fetchable without credentials.

## EON-C44 — Configuration schema and named-key editing

- **Status:** Planned (approved by eon-overseer under Lucca's delegation,
  2026-11-12T23:17:46Z; eon-s0oj.1). The schema clause is Candidate;
  get/set/unset remain Planned under `eon-s0oj.2`.
  Amended on 2026-11-13 (approved by eon-overseer under Lucca's auto-decide delegation) by `eon-o9f3h.3`: fixed choices plus machine-readable
  parameterized array elements; schema status remains Candidate.
  Amended on 2026-12-01 (approved by eon-desk, item 1) by `eon-grp8v`: eleven fixed Bar widget names.
  Amended on 2026-12-07 (approved by Lucca) by `eon-nnu42`. Owner: Lucca,
  2026-12-06, pre-beta breaking-change audit `eon-g2x6p` SHOULD #8.
  Editors and agents can identify the schema format and find ignored keys in
  offline checks (EON-C9). Net LOC (measured): 31 production Rust, 40 test
  Rust plus 1 fixture line, and 24 documentation lines.
  Amended on 2026-12-23 (approved by eon-desk) by `eon-r0ydh`: the schema lists a deprecated key until it is removed.
- **Consumer:** Agents and Eon's future Ratconfig host inspecting/editing
  configuration without duplicating Runtime's metadata or validation.
- **Trigger:** `eon config schema --json`; later explicit get/set/unset of a
  named key.
- **Result — schema (Candidate, preview metadata):** `eon config schema --json`
  prints one JSON object with integer `schema_version` equal to `1` and
  `keys`, an array of row objects for this build's active configuration keys
  only. A deprecated key stays until it is removed, and its description starts
  with "Deprecated.". Removed names are absent. Each built-in popup field has
  a concrete path; exactly five `popups.<id>.<field>` paths describe custom
  popups only. Every row has these fields:
  Each `path` appears in exactly one row; row order is unspecified.

  - `path` (string): dotted configuration key or custom-popup pattern.
  - `kind` (string): `boolean`, `integer`, `number`, `string`, `string-array`,
    or `command`. Command means direct argv or a named command where supported.
  - `default` (JSON boolean, number, string, string array, or null): this build's
    configuration default; null means omitted, including an Eon-owned command
    that has no configurable representation. It does not promise a resolved
    Venus override or an executable name for an internal command.
  - `bounds` (object): applicable optional numeric `minimum`/`maximum` fields
    constrain numeric values; integer `min_length`/`max_length` constrain a
    string's UTF-8 byte length; integer `min_items`/`max_items` constrain array
    length; integer `item_min_length`/`item_max_length` constrain string-array
    or argv element UTF-8 byte lengths. Limits are inclusive; absent bounds
    make no corresponding claim. Disjoint/contextual constraints use rules.
  - `choices` (array of JSON values): listed scalar enum values, or fixed
    allowed elements for a string-array. For a string-array with nonempty
    `choices` or `element_forms`, a recognized element is a fixed choice or
    matches one of the element forms. Empty `choices` (and, for string-arrays,
    empty `element_forms`) means no enumerated constraint. For command rows,
    `choices` constrains the named string alternative while argv remains
    governed by its rules. Existing ignore and duplicate policies still apply.
  - `element_forms` (array of objects): additional accepted parameterized
    elements for a string-array; empty for rows without such forms. Each
    object has literal string `prefix` and `suffix`, inclusive integer
    `min_length` and `max_length`, and boolean `control_free`. An element
    matches when it starts with the prefix and ends with the suffix without
    overlap, and the intervening string has a UTF-8 byte length within the
    limits. When `control_free` is true, that string contains no Unicode
    control characters (General Category Cc, Rust's `char::is_control`).
    All text is case-sensitive and exact, without trimming or normalization;
    metacharacters have no special meaning. `bar.widgets` has the eleven fixed
    recognized names in `choices` and exactly these two forms. Length limits
    constrain the scope, not the whole selector:

    ```json
    [
      {"prefix":"google_quota:","suffix":":5h","min_length":1,"max_length":32,"control_free":true},
      {"prefix":"google_quota:","suffix":":7d","min_length":1,"max_length":32,"control_free":true}
    ]
    ```

    Consumers may match elements against this union; complete configuration
    validation remains Runtime-owned.
  - `rules` (array of strings): human-readable constraints and ignored-value
    policies, with no machine meaning or wording guarantee. Consumers must
    validate through Runtime rather than interpret these strings.
  - `description` (string): the one-line defaults description, also used by
    `eon config defaults` where the setting appears there.
  - `takes_effect` (array of strings): applicable triggers, initially
    `next-window-presentation`, `next-supervisor-start`, `next-fresh-window`,
    `next-terminal`, `next-managed-shell`, `next-directory-visit`, `next-edit`,
    `next-editor-launch`, `next-update`. Window presentation means opening,
    reopening after detach, or accepted reload, not merely presenting an
    already-live Venus. Fresh window means eligible startup animation;
    editor launch includes Editor/Scrollback commands. Existing processes
    retain their settings; multiple triggers describe distinct consumers.
  - `eon_owned` (boolean): the field is controlled by Eon rather than editable.
  - `required` (boolean): the row belongs to a required built-in popup; false
    for ordinary/custom keys. Custom field-presence conditions are rules.

  Consumers ignore additional object fields and tolerate new kind, effect,
  choice and element-form values. They must not reject an array element solely
  because it is absent from `choices` when it matches an `element_forms` entry.
  Consumers must validate complete edits through Runtime rather than interpret
  human-readable rules. The command reads no user configuration, creates no
  directories,
  contacts no supervisor and starts no children; broken config still works.
  Success exits 0 with JSON stdout and no stderr. Invalid arguments exit 2 and
  serialization failures exit 1, following EON-C10's CLI error rules.
  Stdout write failures exit 1 with a diagnostic on stderr. For successful
  schema output, a closed pipe exits 0 with no stderr, through `write_stdout`
  (invalid arguments and serialization failures preserve exit 2 and exit 1).
- **Result — named-key editing (Planned):** get reads one named key. Set/unset are the
  only configuration-writing triggers in this contract: change only that key,
  preserve unrelated text/comments, validate the whole candidate through Runtime
  before writing, and replace atomically. Check is owned solely by EON-C9 and
  is referenced rather than redefined. EON-C28/C37's prohibition on autonomous
  config rewriting remains unchanged. Later beads specify get/set/unset syntax
  and JSON/error details before implementing them.
- **Important failures:** Missing metadata, wrong defaults/types/bounds/effect
  timing, editable presentation of an owned field, or modification of user
  configuration by schema; later invalid writes must leave the file intact.
- **Owner:** Runtime owns active keys, metadata, resolution and validation;
  Eon supplies product defaults. CLI and Ratconfig consume that owner.
- **Boundary:** This contract owns configuration metadata and explicit named-key
  editing. It does not own configuration watchers, reload lifecycle, popup
  presentation, Ratconfig integration or the validation policy of other
  contracts. Schema describes existing keys/defaults rather than changing them.
- **Element-form evidence (`eon-o9f3h.3`):**
  `configuration_schema_choices_cover_supported_values`,
  `configuration_schema_bounds_and_choices_match_validation` and
  `config_schema_is_complete_offline_and_uses_config_cli_conventions`
  check fixed choices, the two Google forms and agreement with validation.
  This does not prove named-key editing.
- **Proof:** Schema only (`eon-s0oj.1`); named-key editing remains unimplemented.
  - **Environment:** Automated tier, x86_64 Linux, isolated `eon-test` with
    this repository's pinned development environment and Cargo test binaries.
    The whole-workspace `eon-test` passed on tree
    `4844d8bc0ebba8f067325775b7a8912f18041155`, as recorded in `eon-s0oj.1`
    (landed in `adea2efb`).
  - **Evidence:** `configuration_schema_matches_derived_defaults_and_every_key_parses`
    ties keys/defaults to the exhaustive config structs and generates a document
    with every editable key. `configuration_schema_bounds_and_choices_match_validation`
    probes bounds/enums against Runtime's parser, resolvers and warning policy.
    `config_schema_is_complete_offline_and_uses_config_cli_conventions` exercises
    the real Eon binary with broken, unreadable and absent config, absent
    components/runtime, argument/help handling and stdout failures/closed pipes.
    Defaults/documentation equality and existing resolver/ownership tests remain
    green. No installed-runtime or Darwin proof is claimed.
