# Venus contract index

This is the canonical current state of Venus behavior, ownership, proof, and
remaining limitations. Beads and Git retain execution history; `CHANGELOG.md`
retains accepted user-visible chronology.

`VEN-C16` owns platform scope. Venus consumes ORBF v3 / ORBS v16 through the
in-tree `eon-orbit-protocol` crate and canonical EONW v52 through the in-tree
`eon-workspace-protocol` crate. A protocol version named in a contract below
records when that behavior entered the wire; the current consumer is the
in-tree version. VEN-C31 entered with ORBF v3 in ORBS v14.

## Status

- **Planned:** accepted contract with no sufficient implementation evidence
- **Candidate:** implemented and verified without an accepted proof-bearing
  revision
- **Partially proved:** a useful exact slice is proved but required evidence is
  still open
- **Proved:** the listed immutable revision and evidence cover the contract
- **Retired:** explicitly replaced, removed, or demoted to a feature; its ID is
  never reused

Proofs cite revisions of this repository. "Pending re-proof in this repository"
marks an earlier proof that was not repeated after consolidation; it is
re-proved when that platform or feature is next touched.

## Proof environments

- **Automated:** x86_64 Linux; sandboxed `cargo test --locked --offline
  --workspace` with the packaged Venus fonts.conf. Native tests marked ignored
  do not run in this route.
- **Installed:** installed Eon
  `/nix/store/gg71kiz3k854f4xihasr1pwligypznl3-eon-0.1.0` and EonTerm
  `/nix/store/hk9v6q6c42x4sagpzrk20q32znw9sal1-eonterm-0.1.0`, driven
  headlessly by a Kinestra recipe on a private headless Sway (wlroots, pixman)
  on x86_64 Linux, through the `eon-monorepo-2oko.6` dogfood checklist and its
  recorded results.

The `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` tiers predate the Bend Orbit
import at `6818aee17b131b4156515c0cf3f0067020558b0f`. They are historical
candidate evidence for the current product, not a current installed or
automated proof. Later proof records retain their own exact scope.

## VEN-C19 — Startup typography and terminal geometry

- **Status:** Candidate; the pre-Bend baseline is candidate evidence, and
  installed configured typography and geometry remain pending.
  Amended on 2026-11-06 (approved by eon-overseer, MINOR D2 on `eon-2kvr`) by `eon-2kvr`: the
  admission mode is `stdin-ready-focus-v2`.
  Amended on 2026-12-09 (approved by Lucca via desk) by `eon-yp6vg.85`:
  the seat hot-unplug text-input boundary is withdrawn.
  Amended on 2026-12-11 (EON-C19 and VEN-C19 interface-font amendments approved under the owner's delegation, 2026-12-11, including the 2026-12-11 desk call on interface-font failure and equal-name default selection) by `eon-l41xa`:
  independent interface-font startup resolution with packaged-provenance default
  and diagnostic fallback.
- **Consumer:** One direct or caller-launched Venus surface.
- **Trigger:** Optional terminal typography and geometry startup options
  (`--font-family`, repeatable `--font-fallback`, `--font-size`,
  `--line-height`, `--columns`, `--rows`) and optional interface-font startup
  inputs documented in [`LAUNCH.md`](LAUNCH.md#typography-and-initial-size).
- **Result:** Installed primary monospace and ordered fallback families feed
  the retained terminal shaper. One `CellMetrics` grid owns terminal drawing,
  resize, pointer and selection geometry, scrolling, cursor and IME. Terminal
  accessibility follows VEN-C1. Family names
  are nonempty trimmed UTF-8 without controls, at most 128 bytes; at most eight
  fallbacks are accepted. Nominal font size is 6–96 logical px (default 16);
  line height is 1–3 times that size (default 1.125). Named overrides precede
  specialty/platform fallback, except for colour emoji below. No terminal font
  override preserves existing terminal font choice and specialty handling; no
  terminal typography or geometry overrides preserve 10 by 18 logical cells and
  the 960 by 600 logical initial window. Interface-font startup inputs resolve
  interface text (chrome, headings and dialogs) independently of terminal fonts
  and without changing terminal font selection or cell metrics: an omitted
  override selects the caller-named default from packaged font directories by
  source provenance (never letting host fonts win by accident); an explicit
  installed family is honoured when both Venus and Rune admit it; and an
  unavailable or rejected explicit family falls back to the packaged default
  with a stderr diagnostic. Interface-font inputs take effect at startup only
  (no live reload).
  Rune-rendered chrome uses Venus-resolved UI faces and metrics through Rune's
  shaper. Venus-painted chrome retains Venus's shaping path.
- **Accelerando specialty font:** U+100000–U+101FFF route through the existing
  specialty path only when no font override is supplied.
- **Colour emoji:** A two-cell cluster with emoji presentation (U+FE0F, a
  regional-indicator flag, an emoji modifier, a ZWJ, keycap or tag sequence, or a
  two-cell pictograph) and no U+FE0E shapes first from the platform colour emoji
  family, Noto Color Emoji on Linux and Apple Color Emoji on macOS, at regular
  upright style, ahead of the primary and named fallbacks. Code points that
  family lacks, and every cluster when it is not installed, follow the ordinary
  order.
- **Initial geometry:** Optional positive `u16` columns/rows request terminal
  dimensions, with workspace headers, stack bottom margin and popup margins
  supplied by the existing Scene owner. Omitted dimensions retain the existing
  initial window dimension.
  Requests must fit Orbit's 100,000-cell limit and native pixel/GPU bounds.
  Compositor sizing policy may override the request; actual resize remains
  authoritative. Later user resizing is not constrained to the initial grid.
- **Important failures:** Invalid values, duplicate singleton options, absent
  named terminal families, no usable interface face (the override is absent or
  unusable and the packaged default is missing or unloadable), a non-monospace
  primary, or impossible initial dimensions fail with bounded diagnostics before
  terminal presentation/attachment. Native output admission can require an
  initial window buffer to learn scale. Missing named terminal fonts are not
  silently substituted; an unavailable or rejected interface family falls back
  to the packaged default with a stderr diagnostic. Availability does not
  promise every Unicode glyph or style variant. No live reload is provided.
- **Owner:** Venus launch, font fitter, `CellMetrics`, and workspace Scene;
  Orbit retains terminal authority and Eon retains product configuration.
- **Consumes:** Canonical ORBF/ORBS and EONW through the in-tree protocol
  crates. Venus uses the retained glyphon 0.12.0 / cosmic-text 0.19.0 terminal
  APIs with exact unicode-script 0.5.8 and the accepted exact-pinned Rune
  shaper for Rune-rendered chrome. CRATES.md records the exact accepted fork
  revision and locked chrome shaping dependencies. This does not replace the
  terminal shaper or alter font admission and fallback.
- **Supervised startup admission:**
  `EON_VENUS_PRESENTATION_CONTROL=stdin-ready-focus-v2` uses private stdin/stdout.
  Workspace mode first reads one bounded canonical EONW Snapshot from stdin;
  standalone mode has no snapshot prefix. After font/renderer initialization
  and real-window initial native-scale admission, Venus writes exactly
  `ready-v1` (eight bytes) and starts attachment. The caller may then start
  Orbit and the user command. Invalid fonts, geometry or snapshot produce no
  readiness; the caller bounds startup and closes a failed attempt. Existing
  `present\n` and EOF control retain their meanings. Later user/compositor
  resizing is outside this initial admission. An empty popup-only tab admits
  usable body space without requiring or inventing an attachment.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `typography_options_are_bounded_and_composable`,
    `startup_admission_keeps_presentation_control_enabled`,
    `configured_fonts_resolve_fallbacks_and_scale_one_grid`,
    `accelerando_specialty_routing_preserves_explicit_fonts_and_styles`,
    `ordered_terminal_fallbacks_preserve_readable_generic_ui_text`,
    `initial_grid_includes_workspace_chrome_at_each_scale`, and
    `startup_snapshot_leaves_following_presentation_control_unread` in the
    workspace suite; dogfood checklist items 1 and 7 (default terminal text,
    box drawing, Braille and CJK).
- **Open proof:** Pending re-proof in this repository: native startup admission
  and real PTY grids at fractional scales, configured typography and
  missing-font rejection in installed products, native IME and AT-SPI geometry,
  and installed Accelerando playback and its performance.
  Re-proof of VEN-C19 on the beta candidate is pending under eon-igae.7.1.

## VEN-C5 — Native hyperlinks

- **Status:** Partially proved; the pre-Bend Linux baseline is candidate
  evidence, and the remaining native Linux hyperlink observations are
  pending. Apple Silicon hover, Command+C, and Command+click are observed
  natively under `VEN-C16`.
  Amended on 2026-11-09 (approved by eon-overseer under Lucca's standing delegation) by `eon-onvk0`: plain-text loopback hosts with a port
  (`localhost`, `127.0.0.1`, `[::1]`) are detected and targeted as `http://`,
  controlled by `[terminal] detect_local_hosts`.
  Amended on 2026-12-01 (approved by eon-desk, item 3) by `eon-grp8v`: Open modifier on Linux and macOS.
- **Consumer/trigger:** A Venus user hovers an Orbit-authored OSC 8 link or a
  plain-text HTTP/HTTPS URL or loopback host and port in visible terminal text,
  or explicitly activates one.
- **Result:** Scene detects plain-text targets in each frame's visible rows: an
  `http://` or `https://` start, in any case, at a line start or after a byte
  that is not an ASCII letter or digit, extended over the opener's URI bytes and
  joined across soft-wrapped rows. A trailing `.`, `,`, `:`, `;`, `!`, `?` or
  `'` is trimmed, as is a closing `)` or `]` the target does not open. Unless
  `[terminal] detect_local_hosts` is false, Scene also detects a loopback host
  and port: `localhost` (any case), `127.0.0.1` or `[::1]`, then `:` and a port
  from 1 to 65535 without a leading zero, optionally followed by a path that
  starts with `/`, at a line start or after a byte that is not an ASCII letter
  or digit, `.`, `-`, `_`, `@`, `:` or `/`, and not followed after the port by an
  ASCII letter or digit, or by `.` and an ASCII letter or digit. Its target is `http://`
  followed by the matched text, after the same trimming; Open, Copy and
  AccessKit use that target. Only
  targets the opener accepts are detected, and a target touching any OSC 8 cell
  is not, so the explicit link wins. Each row segment of a wrapped target is one
  target with the full URI. The hovered link is highlighted and its escaped
  target is shown with Open and Copy actions. The highlight and hint are derived
  from the frame being presented, so a target that stays under a still pointer
  stays highlighted while output arrives. Linux uses `Ctrl+click` and
  `Ctrl+Shift+C`; macOS uses `Command+click` and `Command+C`. VEN-C8 governs
  keyboard Copy under input lock. When a current Eon popup takes the Copy
  key under VEN-C20, the hint omits Copy and that key invokes the popup when
  unlocked. While locked, the hover hint keeps pointer Open and omits the
  keyboard Copy hint. The AccessKit Copy button remains. Opening requires a
  press and release on the same target: the same URI over the same cells, presented
  at both; output revisions between them keep the press, and every other change
  in Failures retires it. Copy uses the current hovered target unless terminal
  selection retains precedence. AccessKit exposes each current visible target as
  an Open link followed by a Copy button, both using the native Click action.
  Ordinary terminal clicks, input and selection retain their owners.
- **Failures:** Attachment, geometry, presentation, focus, occlusion, or scroll
  changes retire link actions. An output revision keeps a target that stays
  over the same cells with the same URI and retires any other; the hovered
  target is re-derived in the new frame. A captured release without the Open
  modifier (Ctrl on Linux, Command on macOS) is consumed without activation.
  Opening accepts at most 4096 bytes of ASCII HTTP/HTTPS URI syntax with a
  host and without credentials. Copy accepts bounded
  target text without control characters. Unsupported or malformed targets,
  missing native handlers, and launch failures/timeouts have bounded visual and
  accessible notices. No URI is opened on hover or keyboard focus. A success
  notice ('Link handed to the desktop handler.' and 'Link copied.') clears about
  2 seconds after it appears, through one scheduled redraw and no repeating
  ticks, or sooner on the input that clears it today. Failure and timeout
  notices keep that input-bound lifetime. The 2-second value is fixed: a UX
  timing with no accessibility or tool-convention reason for users to differ
  (Configurability).
- **Owners:** Orbit owns URI attributes; Scene derives explicit spans and
  detects plain-text targets from the projected visible cell text; Venus
  presentation identity gates actions; the existing renderer, input, AccessKit
  status and native clipboard owners project them. Linux `gio open` on the host
  PATH dispatches the exact URI as one argument to the desktop's registered
  handler. One launch runs at a time with a ten-second dispatcher deadline.
- **Consumes:** Orbit `ORB-C6` through canonical ORBF/ORBS.
- **Boundary:** No detection of other schemes, other bare hosts, file paths, or
  a URL whose start is above the visible rows; no file/custom-scheme opening,
  URI rewrite beyond the `http://` prefix of a loopback target, browser
  embedding, new link-policy dependency beyond the accepted Rune host, or
  protocol change. Host GIO and a
  registered handler are required for Linux opening; copy remains available
  without them. macOS uses fixed `/usr/bin/open -u` and the general pasteboard.
  Product-path accessibility activation remains unaccepted on macOS.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated.
  - **Evidence:** `hyperlink_actions_require_current_presentation_and_safe_exact_uri`,
    `stalled_link_dispatcher_is_bounded_and_reaped`,
    `hyperlinks_follow_visible_heads_and_wide_cells`,
    `visible_links_offer_only_open_and_copy_and_retire_with_the_scene`,
    `clipboard_failure_outranks_stale_link_notice`, and
    `macos_uses_command_for_standard_host_actions_only` in the workspace suite.
  - **Plain-text detection evidence (`eon-nlcy`):**
    `plain_text_links_trim_punctuation_and_unopened_brackets`,
    `plain_text_links_join_soft_wrapped_rows_only`, and
    `explicit_links_and_non_uri_cells_bound_plain_text_links` in the Venus
    suite; one isolated installed hover and Ctrl+click observation of
    `/nix/store/kj4lkcww8vdxrfbzyqg1zxnqmcwkvngz-eon-0.1.1` on headless Sway,
    x86_64 Linux, recorded in `eon-nlcy`.
  - **Steady-under-output evidence (`eon-1u9e`):** the link steps of the
    ignored `live_output_keeps_application_input_admitted_before_repaint` on a
    private headless Sway; one isolated installed observation of
    `/nix/store/0irplm13r9km7bm30fc0kx8spayd2fd8-eon-0.1.1` on headless Sway,
    x86_64 Linux, recorded in `eon-1u9e`: hover and hint stay steady while a
    pane redraws
    every 50 ms, and a Ctrl+click held across that output dispatches the URI.
  - **Override evidence (`eon-igae.10`):**
    `configured_popups_take_fixed_bindings_except_reserved_keys`; the installed
    observation is pending.
- **Open proof:** Pending re-proof in this repository: installed hyperlink open
  and copy (dogfood item 9 was not exercised), AT-SPI Open/Copy
  activation, and native missing-handler failure. Fractional scale and other
  compositors remain unproved.
  Re-proof of VEN-C5's installed Linux hyperlink slice on the beta candidate
  is pending under eon-igae.7.5; the eon-ctrl-click-links-n8uar regression
  proof retains its recorded scope.

## VEN-C1 — Authoritative native presentation

- **Status:** Partially proved; the pre-Bend Linux baseline is candidate
  evidence, and broader native quality remains unproved.
  Amended on 2026-12-06 (pre-v0.2.0 cleanup approved by Lucca under `eon-57jc3`) by `eon-57jc3.2`: retired `--cursor-effect-v1` (with its
  uncolored `none` static fallback) and the `--cursor-trail-color-v1` `tail`
  profile; `--cursor-trail-duration-v1 0` is the static cursor.
- **Consumer:** One Venus native surface consuming canonical Orbit frames and an
  optional cursor-tail color choice.
- **Trigger:** Venus accepts an initial frame, an ordered later revision, or a
  cursor-tail startup value.
- **Result:**
  - Venus validates and materializes one coherent Orbit-authored structured
    frame into native draw inputs without terminal authority.
  - An omitted or `random` color choice selects one of eight Venus presets once
    per live endpoint: the device, inode and change time of the workspace or
    Orbit socket Venus attaches to pick it, so every launch against that live
    socket shows the same preset and a recreated socket picks afresh. A socket
    absent at launch falls back to one choice for that process. The internal
    fallback duration is `1.0`. Eon owns
    product defaults and user configuration. One selector accepts
    `random`, `preset:<name>`, or `custom:#RRGGBB`; `--cursor-trail-duration-v1`
    can override the default duration for any color choice. Zero disables
    motion and its animation scheduling while retaining the cursor's color and
    edge; otherwise durations must be finite multipliers from `0.25` through
    `4.0`.
  - A bounded four-corner trail approaches Orbit's exact cursor destination.
    Healthy pane/tab switches and workspace layout changes retain window-local
    cosmetic motion toward the newly selected pane's fresh cursor. Attachment
    gaps publish no old terminal content or trail and schedule no animation;
    only the bounded cosmetic position survives. First presentation, hidden
    cursors, invalid geometry, transport failure, focus loss/occlusion, native
    resize/scale changes, and GPU recovery retain safe reset behavior.
    Its solid fill receives a one-logical-pixel tint or shade with at least 3:1
    fill-to-outline contrast while preserving authoritative cursor shape,
    visibility, blink, and wide-cell geometry. The cursor body matches that
    selected color and receives the same shape-aware contrasting edge when
    Orbit supplies no cursor color; an explicit Orbit cursor color takes
    precedence without that edge.
  - The immutable Scene alone owns accessible text and selection data. Each
    visible, nonblank canonical head cell remains one selectable UTF-8 unit.
    Text above the AccessKit 255-byte unit limit remains one U+FFFD
    accessibility unit without changing visual or protocol text. Without
    selected cells, the authoritative viewport cursor supplies a collapsed
    caret in those same atomic units. Trimmed padding stops before the row
    newline. An absent viewport cursor supplies no caret. In the Rune-hosted
    client, this canonical data remains available to Venus, but terminal text,
    caret and selection are not exposed to native assistive clients until
    terminal accessibility is implemented in the accepted Rune host and its
    Eon integration is proved. eon-m0vq6 owns restoration in Yazelix/eon-rune.
    Its implementation is offered upstream to Rune issue #542, without waiting
    for upstream acceptance. Chrome names/actions, each current visible link's
    named Open and Copy actions under VEN-C5, and bounded failure notices
    remain accessible through one Rune AccessKit host/tree. The gap changes
    neither Orbit text nor terminal input or selection. It authorizes no
    additional accessibility loss.
- **Important failures:** Invalid frames, topology, cursor profiles, renderer
  admission, focus, occlusion, or presentation failure cannot publish stale draw
  or accessibility state.
- **Owner:** Venus Scene, renderer, and cursor-animation state; Orbit retains
  terminal and cursor authority.
- **Consumes:** Orbit `ORB-C4` and `ORB-C6` through canonical ORBF/ORBS
  and the in-tree `eon-orbit-protocol` 0.2.0.
- **Boundary:** Fractional/HiDPI native quality remains outside the proof.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `canonical_orbit_frame_becomes_one_deterministic_scene`,
    `ordered_frames_reject_stale_revisions_without_replacing_state`,
    `invalid_session_and_frame_bytes_never_reach_draw_state`,
    `concealed_cells_stay_out_of_drawing_and_accessibility`,
    `block_cells_use_exact_cell_rectangles`,
    `half_blocks_preserve_clipped_preview_styles`,
    `cursor_spring_snaps_then_distinguishes_short_long_and_scaled_motion`,
    `cursor_outline_is_contrasting_and_one_logical_pixel`,
    `tail_cursor_outlines_one_color_and_resets_when_hidden_or_blinking_off`,
    `wide_cell_cursors_cover_the_complete_glyph`,
    `authoritative_selection_uses_accesskit_text_positions`,
    `text_geometry_preserves_atomic_cell_spans`, and
    `accessibility_projection_keeps_cells_atomic_and_marks_oversized_text` in
    the workspace suite; dogfood checklist items 3 and 7.
- **Open proof:** Pending re-proof in this repository: installed pointer
  selection and scrollback presentation (dogfood item 9), native cursor-tail
  continuity captures, Orca caret and line review (Orca releases before the
  [#757](https://gitlab.gnome.org/GNOME/orca/-/work_items/757) correction limit
  Say All),
  and half-block and cell-buffer performance measurements. Fractional scale and
  broader Linux compositor coverage remain outside the proof. The per-endpoint
  preset (`eon-cursor-color-after-attach-lbbo`) is covered by
  `random_cursor_preset_is_stable_per_live_endpoint` and that bead's installed
  full-Eon reattach dogfood; eonbase reopens are not dogfooded.
  Re-proof of VEN-C1's installed Linux presentation slice on the beta
  candidate is pending under eon-igae.7.5; broader quality and reader gaps
  remain open.

## VEN-C2 — Native semantic interaction

- **Status:** Partially proved. The x86_64 Linux pre-Bend baseline is
  candidate evidence; Apple Silicon ordinary typing and selection are
  observed natively under `VEN-C16`, and the rest of its macOS proof is
  pending re-proof in this repository.
  Amended on 2026-12-22 (approved by eon-desk) by `eon-u86b7`:
  input-method text refused after a change of terminal.
- **Consumer:** One focused Venus terminal surface.
- **Trigger:** Native key, mouse, focus, paste, input-method, or resize activity.
- **Result:** Venus maps native activity to canonical Orbit semantic input and
  resize messages using one shared scaled geometry owner. Compatible output
  advances render content without withdrawing the last presented input geometry.
  Venus resolves each native key event to one key. When the active keymap
  produces a named key (such as Escape, Return, Tab, an arrow, a function or
  modifier key) outside the numpad and Orbit has a key for it, Venus uses that
  key; otherwise it uses the physical key, so letter, digit, punctuation and
  numpad keys stay physical. Venus's terminal input and its own named-key
  actions (focus return, chrome traversal, the shortcut viewer, header
  activation) use the resolved key. When Shift is the only held modifier and
  a key's text differs from its unshifted text, Venus reports Shift as
  consumed by that text. Space's unshifted text is a space, so Space finishing
  a dead key with Shift held, such as `"` under `us+intl`, reports its text
  with Shift consumed; a program using the kitty keyboard protocol without
  report-all receives the text, not Shift+Space.
  Venus sends the native settings it owns on its window (the title, the
  pointer icon, and input-method permission and caret area, with no caret
  area while input-method input is not allowed) through one boundary per
  window, which passes a value to the native host only when it differs from
  the last value sent to that window. Repeated identical requests reach no
  native host. Three cases send again without a changed value: a new window
  starts with nothing sent, an applied size or scale change resends the
  input-method settings once, and a Wayland input-method enable resends the
  caret area once after the next successful present. After any change of
  terminal, Venus turns the native text input off and refuses input-method text
  until `Ime::Enabled` arrives with the new terminal drawn and its caret in the
  view. Otherwise an event a native call causes, such as an input-method
  acknowledgement, a configure or a pointer enter, sends that call again only
  by changing the value Venus would send. `INTERACTION.md` lists each native
  call, the events it can cause on Wayland and AppKit, and what ends each loop.
- **Important failures:** Invalid, stale, unsettled, or non-presented geometry
  cannot reach Orbit; capture and focus transitions withdraw obsolete input.
  On the Rune host, pointer and viewport input reach Orbit only once a frame
  is drawn at the applied window geometry whose Orbit grid matches the grid
  requested for that geometry.
- **Owner:** Venus native input and geometry owners, and its native-effects
  boundary; Orbit encodes terminal behavior.
- **Consumes:** Orbit `ORB-C5` through canonical ORBS.
- **Boundary:** Letter, digit and punctuation keys stay physical, so letter
  shortcuts stay layout-independent, and keymaps that place letters on
  unrelated keycodes (some virtual keyboards) remain unsupported for chords.
  Physical mixed-monitor hardware and broader Linux Wayland compositor
  behavior remain manual quality surfaces. On Linux, dead keys and compose
  sequences from the locale's compose table are accepted. On macOS, only
  VEN-C16's Kotoeri Roman-to-kanji IME path is accepted; held-key repeat, dead
  keys, and other IMEs remain unaccepted. Physical trackpad gesture quality
  remains with VEN-C7.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, with the
  `eon-venus-keysym-named-keys-chnh` commit for named-key resolution and the
  `eon-e2vl` commit for Linux dead keys and the Shift-consumed rule
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `maps_layout_independent_physical_keys`,
    `ime_distinguishes_committed_rejected_and_state_only_text`,
    `focus_loss_clears_transient_native_input_state`,
    `button_pairing_survives_presentation_and_queue_gates`,
    `pointer_coordinates_stay_inside_orbit_domain`,
    `output_keeps_presented_geometry_until_a_structural_transition`,
    `surface_measurements_match_orbit_invariants`,
    `no_stale_input_method_text_follows_a_change_of_terminal_and_input_always_returns`,
    `ime_requires_current_attached_terminal_but_always_cleans_up`, and
    `orbit_focus_requires_window_and_terminal_focus` in the workspace suite;
    dogfood checklist items 1, 3 and 4 (Enter, Esc and Tab reached the picker);
    for named-key resolution,
    `named_keys_follow_the_keymap_and_writing_keys_stay_physical` and
    `a_press_pins_its_resolution_until_release` in the Venus suite, and an
    installed observation of tree `acb2a2f2cc859b642f864da8cb25bfa102c8798a`
    (`/nix/store/gaf0asn9dmpwl9h2jgslafpwd13avkp8-eon-0.1.1`) on x86_64 Linux,
    private headless Sway 1.12 with wdotool 0.5.3 and wtype 0.4 virtual
    keyboards: under the US layout, `caps:swapescape` (Escape from the CapsLock
    key) and wtype's own keymap, a raw-mode pane received Escape, Return, Tab,
    BackSpace and Up as `033`, `\r`, `\t`, `177` and `ESC [ A`, that Escape
    closed the shortcut viewer, and Alt+Shift+T opened a tab under the US
    layout and `caps:swapescape`; for dead keys and the Shift-consumed rule,
    `derives_layout_metadata_without_a_keyboard_map` in the Venus suite, and
    an installed observation of tree `85e094d0e9f0aa1cc120d36579b7387ee7f63613`
    (`/nix/store/qp01mka6i8xicnc6wfxczyb2qcygvlsp-eon-0.1.1`) on x86_64
    Linux, private headless Sway 1.12 with a wdotool 0.5.3 `us+intl` keymap:
    after `CSI >1u`, the pane echoed `"`, `'`, `~`, `` ` ``, `é`, `ã` and
    `ä` for Shift+dead key then Shift+Space, dead key then Space, and dead key
    then a letter, plain Shift+Space still sent `ESC[32;2u`, nushell's legacy
    prompt received the same characters, Alt+Shift+T opened a tab and Ctrl+C
    cleared the prompt. Multi_key (Compose-key) sequences were not exercised.
- **Open proof:** Pending re-proof in this repository: installed pointer
  input, selection and paste (dogfood item 9), the ignored native
  input-between-frames regression, native IME preedit/commit, Orca reader focus
  after return to live, and the Apple Silicon Option/Control modifier mapping,
  focus, and Kotoeri observations (ordinary typing and selection are observed
  under `VEN-C16`). Possible on a Mac, not tested or seen there (`eon-u86b7`):
  keys and input-method text lost around the off-and-on recovery described in
  `INTERACTION.md`, and old input-method text accepted by the selected terminal
  while the window is stalled after a change of terminal.
  Re-proof of VEN-C2's Linux semantic-input slice on the beta candidate is
  pending under eon-igae.7.5; the separately listed Mac and input-method
  gaps remain open. Native request counts for the native-effects rule on
  Wayland and AppKit are pending under eon-33cww.4.
  Rune is the native host. Its final native setters remain subject to the
  native-effects equality rule for title, pointer icon and input-method
  settings after conversion.

## VEN-C3 — Transient client recovery

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
- **Consumer:** Standalone or Eon-supervised Venus attached to one selected live
  Orbit endpoint.
- **Trigger:** Client close or crash, retryable connection loss, control-stream
  loss, or replacement attachment.
- **Result:**
  - Client loss never owns or terminates the Orbit Session.
  - Reopening materializes the coherent current state.
  - An open client retries the same live endpoint with bounded backoff while
    retaining the last coherent scene.
  - In supervised mode, control loss exits Venus and a replacement may retry
    transient Busy while the departing attachment releases.
  - Endpoint replacement, non-live workspace state, successful attachment, or
    exit cancels obsolete retry state.
  - A burst of Orbit output never costs the attachment. When Venus's bounded
    event queue is full, Venus stops reading from Orbit until its event loop
    drains the queue. Orbit's bounded slow-reader handling (`ORB-C7`) then
    delivers the newest frame, so the pane resumes at the current terminal
    state.
- **Important failures:** Standalone Busy and incompatible, exited, malformed,
  or replaced endpoints remain terminal rather than creating duplicate clients.
- **Owner:** Venus connection/retry and native event-loop lifecycle; Orbit owns
  Session survival.
- **Consumes:** Orbit `ORB-C1`, `ORB-C3`, `ORB-C4`, and `ORB-C7` through canonical
  ORBS.
- **Boundary:** Broader Linux compositor coverage remains unproved.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, with the `eon-10qt`
  commit for output-burst backpressure
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `orbit_retry_schedule_is_bounded_and_resettable`,
    `workspace_recovery_requires_the_same_selected_live_endpoint`,
    `only_supervised_orbit_busy_is_retryable`,
    `protocol_and_terminal_failures_do_not_become_socket_retries`,
    `retryable_loss_records_state_independently_of_retry_policy`,
    `reconnect_preserves_the_last_scene_and_accepts_a_fresh_revision`,
    `missing_and_dropped_sockets_can_attach_on_later_attempts`,
    `typed_attachment_is_duplex_and_client_drop_leaves_server_listener`, and
    `full_event_queue_holds_the_reader_until_drained_or_dropped` in the
    workspace suite; dogfood checklist items 2 and 11; the `eon-10qt`
    installed burst-while-scrolling observation.
- **Open proof:** Re-proof of VEN-C3 on the beta candidate is pending under
  eon-igae.7.5, after the remote transport and disconnected-state changes.

## VEN-C4 — Bounded explicit failure UX

- **Status:** Candidate; the pre-Bend baseline is candidate evidence, and
  native failure observations remain pending.
  Amended on 2026-12-01 (approved by eon-desk, item 9) by `eon-28737`: recoverable input encoding errors.
- **Consumer:** A Venus user observing connection, protocol, model, renderer, or
  Orbit failure.
- **Trigger:** Attachment rejection, incompatibility, invalid frame, Orbit loss,
  renderer failure, or retry transition.
- **Result:** Venus exposes bounded truthful failure notices without inventing
  state. Retryable loss remains visible during backoff. Routine connection and
  first-frame progress is quiet inside an accepted workspace; standalone
  attachment retains progress messages. Actual attachment and rendering failures
  remain visible in both modes.
  In the Rune-hosted client, Venus withdraws terminal input when Rune reports
  loss of the active GPU device. If Rune supplies a replacement, Venus rebuilds
  its renderer in the existing window and re-admits terminal input after a
  current presentation with the selected attachment. If Rune gives up or Venus
  cannot rebuild on a live replacement, Venus reports a fatal renderer failure
  and ends only the client. GPU recovery never stops Orbit terminals.
- **Important failures:** Standalone Busy is terminal. Only supervised
  replacement retries it. Incompatible, Exited, model, terminal transport,
  worker-start, and persistent-renderer failures remain terminal and withdraw
  presented input. If Venus cannot encode ordinary input, it shows a bounded
  notice and leaves the current attachment usable.
- **Owner:** Venus connection state, notice projection, and renderer lifecycle.
- **Consumes:** Orbit `ORB-C3`, `ORB-C4`, and `ORB-C7` through canonical ORBS.
- **Boundary:** Compositor title-bar visibility and broader Linux compositor
  proof remain outside the accepted slice.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated.
  - **Evidence:** `renderer_failure_uses_non_gpu_diagnostics_until_success`,
    `uncaptured_errors_remain_fatal_until_device_loss`,
    `device_loss_blocks_surface_recovery_but_destroy_does_not`,
    `attachment_and_server_failures_are_explicit_and_bounded`,
    `notices_recover_independently_by_source`,
    `local_failures_name_their_owner`,
    `scene_notice_preserves_terminal_content_and_adds_an_alert`, and
    `quota_refresh_and_workspace_failures_preserve_structure` in the workspace
    suite.
- **Open proof:** Pending re-proof in this repository: native quiet-workspace
  and offline-failure observation, native title, and reader announcement of
  workspace action failures.
  Re-proof of VEN-C4's installed Linux failure-reporting slice on the beta
  candidate is pending under eon-igae.7.5; renderer-recreation and
  remote-state amendments retain their own approval and proof.
  Amended on 2026-11-29 (approved by the Desk) by `eon-yp6vg.74`: the Rune recovery wording.
  `rune_recovery_native` covers standalone quiet loss on x86_64 Linux,
  Sway 1.12 and lavapipe (exact candidate tree in the eon-yp6vg.74 proof record).
  Rune `3bff6449` (tree `47582a50`) recovered from Wayland loss during
  presentation in the unarmed and armed `unit_native_tests` legs on
  x86_64-linux, Sway 1.12 and lavapipe Mesa 26.1.2 (eon-yp6vg.83).
  A composed Venus run with loss during presentation, native Metal recovery,
  and native popup header and close consent across loss remain open proof.

## VEN-C6 — Structured accessibility

- **Status:** Retired 2026-10-30 by Lucca: a dropped plan. VEN-C6 named a
  planned structured accessibility contract that was never approved: `eon-68v`
  deferred it, and `ven-audit-venus-accessibility-p2h` and `ven-q3w` removed the
  plan.
- **Reason:** The index never recorded the ID; it is retired so that it is never
  reused.

## VEN-C7 — Authoritative history and selection interaction

- **Status:** Partially proved; the pre-Bend Linux baseline is candidate
  evidence, and the remaining native Linux pointer observations are pending.
  Apple Silicon drag selection, Command+C copy, and wheel history are
  observed natively under `VEN-C16`.
- **Consumer:** One presented Venus terminal surface.
- **Trigger:** Native wheel or touchpad movement, one left-pointer sequence
  including a held drag in or above the top visible row or in or below the
  bottom visible row, explicit copy, or activation of the visible scrollback
  pill.
- **Result:**
  - While away from live output, Venus displays `↓ N rows` (`↓ 1 row` for one)
    from the accepted frame's authoritative wrapped display-row distance. Live
    bottom, alternate screen, recovery and known terminal-owned routing hide it.
    Activating the whole visible pill requests one semantic return to live;
    Orbit alone moves the viewport and publishes its new position. An
    unpresented, hidden, or occluded pill is inert.
    Idle preview cleanup and rejected input preserve routing evidence until a
    fresh frame or preview replaces it.
    Preview movement never changes the count; accessibility exposes committed
    position as a description and the visible return action as a button, not an
    alert. The selected pane header
    reserves space for the count and fits its pane label into the remaining
    width using the existing cluster-safe header fitter. Standalone and picker
    terminals use a small top-right overlay that preserves grid dimensions and yields to selection,
    links, notices, picker tab previews and an overlapping terminal cursor.
    Pending reflow hides the old count;
    labels that cannot fit in full remain accessible without clipped digits.
  - Precision movement translates and clips an accepted complete Orbit frame
    plus its bounded revision-bound row window at two presented pixels per
    native input pixel.
  - Venus retains a sub-row remainder, commits crossed rows through at most one
    coalesced signed Orbit batch, and installs only its atomic authoritative
    frame and next preview.
  - Lagging relative preview and commit revisions remain admissible while PTY
    output advances; after history entry, later output leaves the authoritative
    viewport pinned and further relative movement remains available.
  - When a later output frame preserves screen, geometry, default cell colors,
    and palette while fractional movement remains, Venus keeps only that
    bounded revision-bound preview until Orbit supplies its replacement instead
    of presenting the remainder as zero or freezing finger movement. Every
    plain frame retires transient terminal-routing evidence.
  - A phase-complete precision gesture may continue with bounded elapsed-time
    exponential decay; discrete wheel input moves three rows per logical step
    without synthetic momentum.
  - A transient presentation timeout preserves gesture estimation, kinetic
    velocity, and distance; an occluded surface still cancels them.
  - Ordinary output preserving terminal dimensions and active screen keeps
    wheel start/movement/end and pointer phases admissible between repaints.
    Input carries an actually presented revision; render caching still advances
    on each accepted frame. Orbit keeps parsing and owns anchored history.
  - Redraw follows native compositor callbacks.
  - Venus sends every left-pointer phase to Orbit. Orbit routes uncaptured
    input to cell selection, words at two clicks, space/tab-delimited spans at
    three clicks, and logical lines at four or later clicks. Orbit preserves
    native repeat timing, distance and drag behavior, terminal mouse capture,
    and Shift as a host-selection override.
  - While a held host selection's pointer is in or above the top visible row,
    Venus sends one upward selection tick at a time, with the pointer's column
    clamped to the pane and its row clamped to the top row. Orbit moves at
    most one history row per tick and extends the same gesture; Venus waits
    for the accepted frame to be presented before the next tick and stops
    at the oldest edge or on release.
  - While a held host selection's pointer is in or below the bottom visible
    row and the presented viewport is above live output, Venus sends one
    downward selection tick at a time. Venus clamps the pointer's column to
    the pane and its row to the bottom row. Orbit moves at most one row
    toward live output and extends the same gesture. Venus waits for the
    accepted frame to be presented before the next tick. Downward ticks stop
    at the live edge or on release. A viewport at the live bottom does not
    start downward ticks. When the viewport has one row, that row retains
    its upward behavior and downward ticks start below it.
  - Pointer phases and explicit copy that arrive before Orbit completes the
    preceding sequence retain their order. Venus resumes them only after
    presenting the authoritative completion revision reported by Orbit.
  - A successful selection release writes Orbit's frozen text to both the
    ordinary Wayland clipboard and primary selection. `Ctrl+Shift+C` remains an
    explicit ordinary-clipboard copy when admitted by VEN-C8. On macOS,
    every destination maps to the general pasteboard.
- **Important failures:** Future authority, stale coordinate- or phase-bound
  input, failed gesture admission, resize, capture loss, lifecycle change,
  terminal-owned routing, history edge, or Orbit rejection cancels synthetic
  motion and cannot fabricate cells, selection, copied text, or viewport state.
  Pointer/focus loss, stale presentation, attachment change, and reflow stop
  selection ticks; invalid synthetic ticks keep the native release without a
  routine error notice. Terminal and protocol failures remain visible.
  A change to screen, geometry, default cell colors, or palette retires the
  bounded preview before presentation. An unsolicited or mismatched scroll
  outcome is a protocol-order failure.
- **Owner:** Venus owns native fractional presentation, bounded kinetic state,
  gesture cancellation, and clipboard effects; Orbit alone owns history,
  viewport movement, routing, cells, revisions, selection, and copied text.
- **Consumes:** Orbit `ORB-C4`, `ORB-C5`, `ORB-C6`, `ORB-C8`, and `ORB-C9`
  through canonical ORBF v3 / ORBS v16, with selection ticks in both
  directions introduced in ORBS v15. Venus consumes the accepted Rune native
  host over the workspace's patched winit, wgpu 30.0.1 and the retained
  glyphon 0.12.0 / cosmic-text 0.19.0 grid. CRATES.md records the exact
  accepted fork and locked native dependency versions. Clipboard effects use
  Orbit's frozen selection and this contract's destinations.
- **Boundary:** Client-owned history caches, bounce, device/source heuristics,
  public physics tuning, presentation feedback, unreleased winit, GPU-layer
  translation, and additional platform support are outside this contract.
  Apple Silicon physical trackpad gesture quality remains unaccepted.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`, with the `eon-5uw0`
  commit for held drags in or above the top visible row
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `terminal_scroll_keeps_fractional_input_and_elapsed_time_physics`,
    `terminal_scroll_coalesces_one_signed_batch_without_losing_distance`,
    `scrollback_pill_activates_only_a_complete_left_click`,
    `held_top_edge_waits_for_each_authoritative_frame_and_stops`,
    `rejected_selection_tick_preserves_wheel_input_after_release`,
    `deferred_selection_preserves_order_bounds_and_cancel_ownership`,
    `selection_gate_waits_for_finish_and_its_authoritative_presentation`,
    `copy_is_revision_free_but_waits_for_selection_finish`,
    `clipboard_effects_preserve_native_targets`,
    `wheel_accumulates_fractional_deltas_caps_bursts_and_resets`,
    `left_drag_and_copy_are_explicit_revision_bound_actions`,
    `bounded_preview_rows_cover_multi_row_fractional_offsets`,
    `revision_bound_scroll_previews_follow_atomic_frames`,
    `continuous_frames_keep_only_compatible_scroll_previews`,
    `canonical_scroll_outcomes_reuse_the_existing_result_and_frame_owners`,
    `scrollback_label_follows_only_current_authoritative_frames`, and
    `scrollback_is_a_terminal_description_without_live_alerts` in the
    workspace suite; for held drags in or above the top visible row,
    `selection_above_the_top_row_clamps_to_the_top_row` and
    `scrollback_pill_leaves_a_held_selection_its_pointer` in the Venus suite,
    and an installed observation of tree
    `6060880f25d91d837c56f2ffe9b8238d098052c2`
    (`/nix/store/jvi7q34m2mzv8v3v0qk3kk1l5qf8ds10-eon-0.1.12`) on x86_64
    Linux, private headless Sway 1.12 with wdotool 0.5.3: a drag held over the
    Eon Bar, outside the window, over the selected pane's scrollback pill
    (still and moving by one pixel), and in the lower pane of a split over the
    upper pane's header extended the selection to the start of history, and
    the pill still returned to live output on a click without a selection.
- **Open proof:** Pending re-proof in this repository: installed scrollback,
  ReturnToLive, click-selection ladder and copy (dogfood item 9),
  primary-selection delivery, kinetic flings under continuous output. A held
  drag outside the window remains unproved on macOS. Screen-reader acceptance
  remains separate. Apple Silicon trackpad gesture quality stays open.
  Re-proof of VEN-C7's installed Linux history and selection slice on the
  beta candidate is pending under eon-igae.7.5, after
  eon-remote-workspaces-52i4.9; reader and physical-trackpad acceptance
  remain separate.

## VEN-C8 — Eon workspace presentation

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-04 (under Lucca's standing approval rule, relayed by eon-overseer) by `eon-8wh7h`: the slow notice and product text for unavailable notices.
  Amended on 2026-11-04 (under Lucca's standing approval rule, relayed by eon-overseer) by `eon-hbpkq`: Alt+Shift+1..9 and Alt+Shift+0 show workspace positions.
  Amended on 2026-11-05 (approved by Lucca, relayed by eon-overseer) by `eon-agent-parity-a9g0.3`: Enter on the
  final-close prompt sends the held close directly by its named target without
  first focusing its tab.
  Amended on 2026-11-06 (under Lucca's standing approval rule, relayed by eon-overseer) by `eon-7cf0y.15`: Command+Q on
  macOS acts as a close request.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): `[session] number_keys`, session IDs `sN`; the final
  close says it closes the session.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session for the product concept.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-7cf0y.17`: Quit sends EON-C11's Reserved Stop.
  Amended on 2026-11-09 (approved by Lucca (delegated: 'auto-decide')) by `eon-whjhd`: a Stack tab above each column and plain titles on every
  pane.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing approval) by `eon-ipc6f`: right pane action notches, selected-pane button
  traversal and AccessKit actions, reusing existing zoom and final-close behavior.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-2ibdd`: one continuous pane header band, with title-span edge focus
  and rounded title hover; geometry, actions and other heading tabs retained.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule (Lucca: "D plus the gap fix")) by `eon-u5uv2`: the band only on the expanded,
  lone or zoomed pane, collapsed titles as compact gaps in their row's line,
  and one tab rise of space between a collapsed title and the band below it.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-vzf2k`: pane buttons draw and accept pointer actions only on the
  selected pane or a one-pane Stack; reserved geometry and semantic actions
  stay unchanged.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-xaq6c`. The expanded pane's band follows the collapsed row pitch.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's standing rule) by `eon-yjrru`. The first expanded band follows the same pitch below the
  Stack line.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's standing rule (plan v5, overseer decisions of 2026-11-10)) by `eon-t5boa`: each Stack tab
  carries a Close button that always asks first, in a prompt worded from
  Runtime's answer, with a fixed confirmation delay before Enter counts.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's standing rule (Lucca's “auto-decide”, relayed 2026-11-11)) by `eon-jg86j`: pane header bands
  keep the shared column fill; terminal padding never reaches header chrome.
  Amended on 2026-11-11 (approved by Lucca on 2026-11-10 (selection, accents and labels), with zoom and contrast decisions relayed by eon-overseer under Lucca's auto-decide mandate on 2026-11-11) by `eon-wuau8.3`: Presentation.
  Amended on 2026-11-23 (approved by Lucca, relayed by eon-lead) by `eon-ici95.1`: EONW v48 and terminal routing for released shortcuts.
  Amended on 2026-11-28 (approved by delegated Eon Desk) by `eon-mpnuk`: clarified prompt confirmation.
  Amended on 2026-11-28 (approved by delegated Eon Desk, Option A) by `eon-yp6vg.15`: extended the first-present Enter rule to peer-window Quit and
  retired the Rune deferral.
  Amended on 2026-12-05 (in text Lucca approved on 2026-11-07 ("i agree")) by `eon-mac-launch-kz4p.59`: macOS native application Quit requests follow the
  window close request; Linux is unchanged.
  Amended on 2026-12-09 (approved by Lucca on 2026-12-09, last sentence corrected with his approval on 2026-12-10) by `eon-ih692`: the slow notice stays
  until Venus applies a completed-exchange snapshot five seconds or more after
  the first completed-exchange snapshot applied after the last slow report, or
  until a newer workspace notice replaces it. Synthetic popup-hide snapshots
  neither start nor end the hold. A slow report during an active hold restarts
  the hold with no new announcement. Once the slow notice has cleared or been
  replaced by a newer notice, a later slow report shows it again and announces
  it once. While the workspace is unavailable (for example after a timeout, a
  lost connection, queue overflow or a failed Stop), a later slow report
  changes nothing.
- **Consumer:** One Venus surface controlled by an Eon workspace.
- **Trigger:** Outside visible `VEN-C18` popup presentation, Eon supplies
  durable topology, a workspace action changes tab, pane, focus, order,
  lifetime, liveness, endpoint, or metadata, or the user toggles zoom.
- **Result:**
  - **Input lock.** Venus follows the bit and toggle chord from the accepted
    EON-C10 snapshot. A new press of the configured toggle requests one
    atomic toggle in Runtime, including when chrome or a dialog has keyboard
    focus. Venus consumes that press and its repeats and matching release.
    While locked, the toggle is the only Eon shortcut intercepted with
    terminal keyboard focus. All other host-delivered keys use VEN-C2's
    ordinary input path to the focused pane or popup terminal, including
    configured and fixed workspace shortcuts, Alt+Slash, detach and quit
    chords, and keyboard copy, paste and link chords. Repeats and releases
    keep their press's owner across mode changes, subject to ordinary
    focus and attachment retirement. The pending-Stop Enter guard applies
    in both modes. Loss of the snapshot or attachment cannot route input to a
    stale terminal or make the window act unlocked.
    Applying the bit preserves the active tab, pane, shown popup and
    keyboard focus. Local keyboard navigation, activation and dismissal in
    a focused dialog or chrome remain available. Window-wide accelerators
    remain suppressed there while locked, including F6 even from chrome.
    Escape can still return chrome focus to the terminal. With no focused
    terminal, the pass-through path sends no input. Pointer, accessibility and platform
    window commands retain their usual behavior.
  - Venus materializes ordered horizontal tabs and lays the active tab's one to
    four columns side by side at equal widths, the last taking the remainder.
    Each column shows every fitting header around its one expanded pane. Each
    tab shows its current one-based position plus the directory leaf or `/`
    derived from Eon's authoritative launch directory; positions update when
    Eon reorders tabs.
  - Tabs have pill-shaped corners and separated hit targets. Width follows shaped
    label text plus padding, capped near 280 logical pixels at default
    typography. Long labels use a cluster-safe middle ellipsis; when even that
    cannot fit, preserve the positional number whenever it fits. Overflow stays
    horizontally scrollable across the whole strip, including its gaps, and
    selection reveals the active tab. Hover shows
    its control-sanitized launch path within available window space; the
    accessible name retains that path. Selection and keyboard focus remain
    distinct: selected fill and brighter text identify the active tab without
    an underline; keyboard focus adds a rounded outline. Pane shell navigation
    does not rename or resize tabs.
  - Runtime supplies labels for every pane of every session, including collapsed panes and panes in
    background tabs. Venus consumes those labels without reconstructing their naming policy.
  - While no popup covers the tab, and except as zoom below hides columns,
    each column's live expanded pane is an Orbit attachment resized to its
    own column. Keyboard input, IME, the cursor trail, selection, links, the
    scrollback pill and status notices belong to the selected column; other
    columns draw a static cursor over their own terminal background. A left press on another column's terminal sends
    `FocusId` for its expanded pane and focuses the terminal without
    forwarding the click; the wheel over another column does nothing.
    Accessibility lists each column's pane and column chrome left to right.
    Native terminal text is exposed only for the selected column, subject to
    VEN-C1's Rune-hosted terminal text/caret/selection accessibility gap. The
    selected-column limit remains when terminal accessibility is restored. All
    other chrome and link accessibility remains required.
  - Ctrl+Alt+M sends one non-repeating `CreateColumn`. In a tab with one to
    three columns, Venus refuses it locally with a rejected-action notice when
    one more column, at the current window width, would leave a column fewer
    than 40 terminal columns wide; with four, Eon's capacity refusal applies.
    Shrinking the window later narrows existing columns without removing
    them.
  - Alt+Shift+Z toggles window-local zoom of the active tab's selected pane once
    per press and sends no workspace action. A pane's Zoom button, released over
    it, toggles the same zoom for that pane; for an unselected pane Venus first
    sends `FocusId` and zooms only once an accepted snapshot selects it,
    dropping the zoom if the request fails or another action, tab or popup
    change comes first. In a one-pane tab the button is disabled. While zoomed,
    Scene lays out only that pane, as one rounded card under its column's Stack
    tab with its label in its top edge, spanning the area all of the tab's
    columns cover; the other panes' attachments stay open at their last size and
    are not resized, drawn, hit-tested or listed to accessibility. An accepted
    snapshot that changes the active tab, its panes or columns, or its selected
    pane ends the zoom, and unzooming sizes every column for the current window
    again, resizing only where that size changed. The active tab's label gains a
    Restore mark `▣`, shared with the pane header button, after its name and its accessible
    name `, zoomed`; the pane panel is named `Zoomed pane <label>` and lists
    only that pane. In a tab with one pane the key is consumed with a rejected-
    action notice. While a popup covers the tab it is consumed without effect;
    the popup hides the zoomed layout and its marker, and both return when the
    popup hides. A current Eon popup on the key takes it (VEN-C20).
  - Pane frames draw each pane as its own rounded card at the border width,
    stacked without gaps in its column's allocated card area. A collapsed pane
    is one title row showing a rounded edge with its label in it; its corners turn
    toward the column's expanded pane and its sides continue to the next card in
    that direction; when the column's last pane is collapsed, its
    label sits in the column's bottom edge instead, so the stack closes with one line;
    at the unscrolled bottom that line shares one snapped line with the agent sidebar card's bottom;
    the expanded pane is a full rounded frame with its label in the top edge.
    Pane titles use the same shared
    chrome title metric as the agent sidebar title (VEN-C30). Scene owns one card gap (8
    logical pixels at default typography), which is also the corner radius:
    allocated column card areas keep it from the window's sides, from each other,
    and below them the footer's band is the margin, or one gap when hints are hidden. In both modes the tab pills
    keep the gap from the window's left edge, so the first pill lines up with
    the first card, unless the VEN-C21 session label leads them; then the
    label takes that position and the first pill follows it. Pill height follows VEN-C21; the gap between pills and
    header button width stay as before; on a short window the extra inset
    yields before the pills do. On a window too small for the gaps they
    yield before a terminal cell does. The expanded pane's framed header, a lone and a zoomed
    pane's included, is one continuous raised band. The edge runs straight
    between its rounded outside corners over the title, empty middle and right action group, without inward returns
    or a lower middle rule. Title and scrollback fitting, header rows and
    button targets keep their existing geometry. A collapsed pane has no band:
    its title and any visible buttons are compact gaps in its row's line, and the final
    collapsed title stays a compact gap in the column's bottom edge. When room
    permits, the expanded band's top starts one collapsed title row's height
    below the preceding collapsed title's line, or below the Stack's top line
    when the first pane is expanded, including a lone or zoomed pane. A
    multi-pane column reserves the same total space whichever pane is expanded;
    for the first pane the part needed for that top clearance precedes its
    header and the remainder follows its terminal. A lone or zoomed pane
    reserves only the top clearance. Each column's terminal height remains
    independent of which of its panes is expanded. On a short window the space
    yields before the last padded terminal row. Insufficient text/stroke
    clearance also leaves the expanded title in a compact gap. Each pane
    header reserves room
    for Zoom (Restore while zoomed) and Close at the right; the title and
    scrollback pill fit to their left even while the buttons are hidden. The
    buttons are drawn and accept pointer actions only on the active tab's
    selected pane, except that a Stack containing one pane retains that pane's
    buttons, subject to the same fit requirement. This selection is retained
    while keyboard focus is in the Agents sidebar. Where both buttons cannot
    fit at full size the header shows neither. Stack, Agents, popup and dialog
    headings carry no pane actions, nor does a header a popup covers.
    Pane-header keyboard actions and AccessKit actions retain their existing
    availability for every laid-out pane header. Decorative pixels outside a header row add no hit or
    accessibility area, and header decoration consumes no terminal rows; the
    space reserved for the expanded pane's band can cost a column one
    terminal row. Each column card's top line
    carries VEN-C18's shared framed-title tab, labelled
    `Stack` when the tab has one column and `Stack 1`, `Stack 2`, ... from left
    to right when it has several (the panes' one-based `column` in `eon session
    --json`); without pane frames the label shows plain. Each Stack tab also
    carries one Close button, with the label to its left. In the notch position,
    the button sits in VEN-C18's right action notch.
    A Stack shows no button while a pane is zoomed, and none
    where the button cannot fit at full size. The Stack band remains
    one chrome title row plus the tab's rise, a third of the title padding
    (24 logical pixels at default typography). A first collapsed pane's title
    row starts that far below the band's top (14 logical pixels below the
    Stack line at default typography); a first expanded band's cap uses the
    clearance above. The column's sides run from the Stack line down to where
    the first pane's rounded top corners turn into them, as stacked cards
    meet; that segment and its tab keep the neutral border colour and width.
    Headers scroll
    below the stack band. At the unscrolled top, each column's top line, the
    popup card and the agent sidebar card share one snapped top line, subject to
    VEN-C18's tiny-window popup exception. Each column's fill starts at its
    Stack tab's contour and follows it down to the column's rounded bottom;
    inside it, title rows and the space between stacked pane cards share the
    expanded terminal's background color/opacity under the surface-wide blur
    request, so the stack has one background. Pane header bands, including
    expanded, lone and zoomed panes, keep the shared column background and
    opacity. Terminal padding (around the grid, popup margins and frameless
    gutters) follows `padding_color`; it never reaches above the terminal's top
    edge into header chrome. Title text, cutouts and outlines retain their
    existing treatment. Popups and frameless headers retain their existing
    backgrounds. The Stack tab and the stack band keep the uniform
    column background and opacity. Outside the shared title contour and those
    outer corners, everything below the tab bar that the column fills do not
    cover, including the gaps and footer band, takes the header's opaque color,
    so header, gaps and footer form one frame. The selected pane in the selected
    column has a brighter label and, with pane frames enabled, its whole frame
    in the focus color at the focus border width. Eon supplies both widths in
    logical pixels. Hover fills the hovered title or button pill; keyboard title
    focus colours the title's span of the expanded header's band edge, and button focus
    draws the accent pill outline around the focused button. Compact and
    frameless titles retain their hover pill and keyboard-focus accent pill outline. Header edges stay straight
    during scrolling; overflowing headers scroll within fixed allocated column
    card areas. `--pane-frames true|false` defaults to `true`; `false` removes
    card borders and title rules, leaving plain pane headers with inline actions
    and the selection, hover and keyboard-focus feedback described above. Both
    modes preserve the same terminal grid, header hit targets and AccessKit
    bounds. In the Panes region Tab and Shift+Tab move among the selected pane's
    title, Zoom and Close, then the selected column's Stack Close while it
    shows; Enter or Space activates the focused button; Up/Down return focus to
    the title. A pane Close or confirmed Stack Close returns focus to the terminal
    (VEN-C18). Escape from a close prompt restores its prior focus while that
    target remains.
    AccessKit lists each visible header's buttons as `Zoom pane <label>`
    (`Restore columns` while zoomed) and `Close pane <label>`, and each visible
    Stack's button as `Close Stack` or `Close Stack N`. Its Focus action rests
    on any visible Stack's button without changing the selected pane, and from
    an unselected Stack's button Tab and Shift+Tab step into the selected
    pane's stops.
    Initial requested grids include the card gaps in their window overhead;
    the gaps accept no pane or terminal input. Column width and the 40-column
    admission check both come from the allocated column card areas.
    Changed pane lists resize the terminal even when the endpoint stays selected.
    The option has no visual effect in standalone presentation. A popup
    draws its outlined card in both modes; only its surroundings differ, the
    opaque frame with `true` and terminal background with `false`.
    Missing, duplicate or invalid values fail before window creation. Eon owns
    persistent configuration and composed-launch policy.
  - While the agent sidebar is visible (VEN-C30), the cards share the content
    area to its right: the side gaps and the 40-column CreateColumn check are
    measured from that area, and the first tab pill, or the VEN-C21 session
    label leading it, keeps its window-edge position, so its alignment with
    the first card is suspended.
  - Headers show Runtime's bounded pane label. Fitting retains the literal pane identity whenever it
    fits and middle-elides the remaining text at shaping-cluster boundaries; AccessKit and final-close
    pane listings retain the full bounded label. The ID may be dimmer than the name, with 4.5:1 contrast
    as the target against the resolved fill at the configured opacity; when dimming compromises
    readability, it uses the name's colour. Terminal title remains available for selected-window
    compositor semantics. Labels never expose mapped Session identity.
  - Venus opens no separate workspace-label metadata observers. Removed panes retire their label
    projections, and a 250 ms reinspection exposes accepted external workspace changes without native
    input.
  - Pointer input, Alt+H/L column and tab traversal, Alt+K/J pane traversal,
    Alt+M pane creation when bound (VEN-C20), Alt+Shift+T tab requests,
    focused arrow traversal, and selected-terminal attachment retain their
    existing owners. Alt+H/L remains
    admitted while a popup is visible; inactive popup selections do not replace
    the active tab's projection. Popup-only tabs present their shown
    popup in place of a pane (VEN-C18). Dismissing it follows Runtime's
    popup-hide rule (EON-C10).
  - Physical Alt+1 through Alt+9 focus the corresponding current tab position;
    Alt+0 focuses position 10. Venus resolves the position from the accepted
    snapshot and sends the existing stable `tN` through `FocusId`. A missing
    position is consumed without an action or terminal input. Alt+H/L remains
    the traversal path for tabs after position 10.
  - Physical Alt+Shift+1 through Alt+Shift+9 show the corresponding session
    position in the accepted snapshot's session order; Alt+Shift+0 shows
    position 10. Venus sends that session's stable ID through
    `SwitchWorkspace`. A missing position, or the shown session's own, is
    consumed without an action or terminal input. With
    `[session] number_keys = false`, passed at launch, the keys reach the
    terminal. A configured popup on one of them takes it (VEN-C20).
  - Physical Ctrl+Tab and Ctrl+Shift+Tab, with terminal or chrome focus, focus
    the tab after or before the active one in the accepted snapshot's order,
    wrapping from the last tab to the first and from the first to the last.
    Venus sends that tab's stable `tN` through `FocusId`, as Alt+1 through
    Alt+0 do, so pane, popup and focus behavior is the same. With one tab the
    key is consumed without an action or terminal input. A configured popup on
    either key takes it (VEN-C20).
  - Ctrl+Alt+Shift+H/L sends one non-repeating semantic move for the active
    tab; Ctrl+Alt+K/J does the same for its selected pane within its column, and
    Ctrl+Alt+H/L sends one EONW v12 sideways move of that pane into the
    neighbouring column. When that move would open a column at the tab's edge,
    Venus applies Ctrl+Alt+M's 40-terminal-column refusal. Alt+Shift+W sends one
    non-repeating close naming the snapshot's active stable `tN`; when bound
    (VEN-C20), Alt+W sends one EONW v11 close naming the active tab's selected `pN` and is consumed
    without an action when the tab has none. A pane's Close button sends the
    same close naming its `pN`, with the same final-close prompt. Both may
    target the final tab and
    its last pane. Such a final close, whatever the session count, when the
    `--warning-close-last-tab` launch argument is true (its default), first
    shows the EON-C8 prompt, which Venus owns: Enter sends the held close
    directly by its named target, without first focusing its tab. If another
    tab became active, that tab stays active. Escape dismisses the prompt,
    the admitted Alt+Shift+D shortcut detaches, and the wheel and the
    viewer's navigation keys scroll a long list. The input-lock toggle follows
    VEN-C8's input-lock rule. Other keys and pointer input reach nothing
    while the prompt is open.
    The prompt closes itself when its named tab or pane leaves the snapshot or
    the workspace becomes unavailable; it is an AccessKit alert dialog. Venus
    words it from the current snapshot whenever it draws it, so an open prompt
    re-words when the session count or the target's popups change. A
    last-pane close with popups uses EON-C8's conditional wording. For a
    final close with a certain outcome while other sessions remain
    (EON-C33), the subtitle reads "This closes session NAME and stops N
    terminals.", with its name or `sN`. When closing a session or a named
    pane the footer reads "Enter Close · Esc Cancel" and the AccessKit
    description reads "Press Enter to close it"; for a definite window close
    they use Quit wording. Runtime decides the outcome. When the argument
    is false, the close is sent at once.
    A Stack's Close button always asks first, whatever the Stack runs, however
    many panes it holds and whatever the `--warning-close-last-tab` launch
    argument is. It sends one EONW column close (EON-C8) naming that
    column's expanded `pN` with no consent, which stops nothing, and when
    Runtime answers `Confirm` Venus shows the close prompt worded from that
    answer alone. For the end `column`: "Close Stack N?" ("Close Stack?" with
    one column), "This stops N terminals; M still running." and "Enter Close ·
    Esc Cancel". For the end `session` or `window`: the final-close prompt's
    title, consequence, footer and hint line, with "; M still running" added.
    For every end, "; M still running" is omitted only when M is zero, counting
    untracked runs as running. The prompt lists every terminal the close stops,
    one row each, by the answer's names: a row marked busy ends " · running",
    and a run no tab tracks shows as its terminal ID with " · in no tab". It
    shares the final-close prompt's owner, scrolling, admitted Alt+Shift+D
    shortcut and AccessKit alert dialog, and closes itself when the answer's pane leaves the
    snapshot. Enter is ignored until 400 ms after a frame showing that answer's
    list was first presented, and until one full turn of Venus's event loop
    that began after that presentation has finished. An Enter that arrives
    earlier is discarded: it does nothing then or later and leaves the prompt
    open, so a key pressed before a list was shown, and delivered as the list
    appears, never approves it. The delay is fixed. An accepted Enter sends the
    column close again with a consent that repeats exactly the answer's
    generation, the run IDs of its terminals and untracked runs, and its end;
    Escape sends nothing. Venus sends a consent only on that Enter. If Runtime
    answers `Confirm` again, because the Stack's runs or the close's end
    changed since the answer shown, nothing was stopped and Venus shows the
    prompt again from the new answer, its consequence starting "This Stack
    changed.", under the same Enter rule. A `Confirm` that arrives after local
    input since its request (a key, a pointer press, a wheel step, a chrome
    focus change, or the window gaining or losing focus), or while another
    dialog is open, opens nothing.
    While unlocked, Alt+Shift+D is a non-repeating key that detaches
    (VEN-C14), and Alt+Shift+Q is a non-repeating key that quits the window under
    EON-C8 while the snapshot carries a running-windows summary. A compositor
    close request retains the same quit behavior in either mode. It detaches
    without a running-windows summary, while the workspace is unavailable,
    and while it refuses refreshes after a failed Stop. On macOS, Command+Q in an unlocked Eon window acts as
    a close request, so it quits as Option+Shift+Q does, prompt included, and
    detaches where a close request detaches, and the viewer lists it beside
    Option+Shift+Q; a popup on one of the two keys takes only that key, and
    the row reads "Quit: close the window, stop its terminals (<key>
    overridden by <popup label>)". Venus takes the key off winit's default app
    menu, whose Quit item stays. On macOS, native application Quit requests,
    including the Dock and application menu, follow the same Eon window close
    request as Command+Q. They do not bypass busy-terminal confirmation or
    failed-Stop handling. A standalone Orbit
    session keeps AppKit's quit, which exits Venus and leaves Orbit live.
    While the snapshot's `busy` lists a terminal, or is absent, Venus first
    shows the EON-C8 quit prompt, which shares the final-close prompt's owner,
    key answers, scrolling, admitted Alt+Shift+D shortcut, self-closing on
    workspace loss and AccessKit alert dialog, and is worded from the current snapshot,
    again whenever only `busy` or `running.this` changes. While `busy` is empty,
    Venus decides on the next workspace response, then asks or sends Stop as
    that response's snapshot says; a `stop-incomplete` failure leaves the
    retained snapshot to decide, because the supervisor refuses refreshes
    after a failed Stop, and any other failure leaves the decision to the
    next snapshot. Enter sends EON-C11's Reserved Stop for
    `running.this.generation`; Venus reads its reply: `Stopped` exits as
    `Ended` does (VEN-C14), and
    `Failure` shows as a refused action's notice. Until the Stop is answered,
    Alt+Shift+Q does nothing, and Venus consumes each unmodified Enter press
    and its matching release without forwarding either to the selected
    terminal. When admitted, Alt+Shift+D still detaches. Venus consumes
    each intercepted shortcut press and matching release. With no Eon binding
    on them, Ctrl+T, Ctrl+Shift+W, and lowercase Ctrl+W remain terminal input.
    Final-close (Alt+W, Alt+Shift+W), current-window Quit (Alt+Shift+Q) and
    peer-window Quit prompts consume early Enter and require a fresh Enter
    after the first successful present.
    Escape, detach and the CLI remain available.
  - Compatible terminal output does not withdraw tab/pane focus actions or
    presented header hit targets while a repaint is pending.
  - Hit testing, AccessKit node identity, and actions retain the exact `tN`.
    AccessKit names pair the current position with a bounded full launch path,
    so duplicate leaves remain distinguishable without storing another tab
    name.
- **Important failures:** Workspace loss, Orbit exit, endpoint replacement,
  liveness change, rejected close or movement, or incompatible metadata retires
  stale observations and never grants Venus topology or Session-lifecycle
  ownership. Repeats create no second structural action. Rejected-action notices
  remain available through unchanged, quota-only, and EON-C31 attention- or
  sidebar-only refreshes until workspace structure changes, except the EON-C31
  empty-queue notice, whose lifetime VEN-C30 sets.
  When Eon has not answered a workspace request within two seconds, Venus
  shows "Eon is slow to answer." and changes nothing else. A request that
  fails or reaches its timeout makes the workspace unavailable, with "Cannot
  reach Eon." when Venus cannot connect and "Eon is not answering."
  otherwise; these notices never show operating-system error text, which
  Venus writes to its diagnostics. Connection-unavailable notices clear on a
  successful snapshot. The slow notice stays until Venus applies a
  completed-exchange snapshot five seconds or more after the first
  completed-exchange snapshot applied after the last slow report, or until a
  newer workspace notice replaces it. Synthetic popup-hide snapshots neither
  start nor end the hold. A slow report during an active hold restarts the
  hold with no new announcement. Once the slow notice has cleared or been
  replaced by a newer notice, a later slow report shows it again and announces
  it once. While the workspace is unavailable (for example after a timeout, a
  lost connection, queue overflow or a failed Stop), a later slow report
  changes nothing.
  No notice disables link hover, highlight, open or copy: VEN-C5 links work
  while any workspace or link notice shows. The status line shows the newer of
  a workspace notice and a VEN-C5 link result. With no pending result, a
  hovered link's hint outranks the workspace notice, which returns when the
  pointer leaves the link. A render failure notice still outranks both, and a
  terminal notice still outranks a link result or hint.
  Terminal-status alerts announce their actual error without moving focus;
  routine polling does not repeat the announcement.
- **Owner:** Venus owns workspace materialization, label fitting, rendering and accessibility; Runtime owns
  semantic pane labels and pins; Orbit owns terminal metadata and Session lifetime.
- **Consumes:** Eon `EON-C10`, `EON-C17`, `EON-C18`, canonical EONW through the
  in-tree `eon-workspace-protocol` 0.1.0, and Orbit terminal presentation in
  canonical ORBS through the in-tree `eon-orbit-protocol` 0.2.0.
- **Boundary:** Other Linux Wayland compositors remain outside the current
  proof.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `eon_workspace_becomes_one_bounded_native_accordion`,
    `tab_directory_labels_use_current_position_and_bounded_path_context`,
    `pane_metadata_label_is_bounded_safe_and_has_honest_fallbacks`,
    `tab_text_fits_shaped_width_without_splitting_combining_clusters`,
    `rounded_outline_keeps_corners_and_interior_clear_when_clipped`,
    `metadata_endpoints_are_only_live_panes_in_the_active_tab`,
    `metadata_observer_is_read_only_latest_only_and_releases_on_drop`,
    `direct_workspace_shortcuts_use_stable_eon_actions`,
    `alt_digits_resolve_current_tab_positions_without_leaking_missing_targets`,
    `structural_shortcuts_do_not_repeat_and_popup_focus_is_explicit`,
    `workspace_chrome_preserves_terminal_release_pairing`,
    `workspace_accessibility_uses_visible_intersections`,
    `workspace_accessibility_order_matches_tabs_then_one_expanded_pane`,
    `workspace_nodes_keep_identity_and_retire_removed_actions`,
    `pane_frame_option_is_a_strict_single_boolean`,
    `workspace_worker_refreshes_without_a_queued_action`,
    `incompatible_workspace_response_is_rejected_before_model_state`, and
    `quota_refresh_and_workspace_failures_preserve_structure` in the workspace
    suite; dogfood checklist items 3, 4 and 10.
  - **Final close (`eon-final-close-prompt-and-detach-key-m798`):** the
    prompt's trigger, key answers and Alt+Shift+D mapping by
    `close_prompt_asks_only_for_a_window_ending_close` (renamed
    `close_prompt_asks_for_a_final_close` by
    `eon-workspace-switching-shn4.7`), its scene and
    AccessKit projection by
    `shortcut_viewer_clamps_scroll_and_keeps_fixed_dismissal_space` and
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog`, and the
    launch argument by `pane_frame_option_is_a_strict_single_boolean`.
    Installed proof (`eon-prove-close-and-detach-batch-bf8t`): edge
    `22915af5dca41f87e706ad548c0506f79c17648f`, installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`, x86_64 Linux,
    private headless Sway at 1280x720. With the warning on, Alt+Shift+W, the
    bar's `×` and Alt+W on the last pane each showed the prompt listing `p1`;
    Escape kept the window, Enter ended it, and Alt+Shift+D from the prompt
    detached it. With `warning_close_last_tab = false`, Alt+Shift+W ended the
    window at once.
  - **Workspace-worded prompt (`eon-workspace-switching-shn4.7`):** added
    checks `close_prompt_asks_for_a_final_close`,
    `shortcut_viewer_clamps_scroll_and_keeps_fixed_dismissal_space`,
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog` and
    `quota_refresh_and_workspace_failures_preserve_structure`. Installed
    (`eon-workspace-switching-shn4.9`; edge
    `57718aee6278aeb700256d891a7c5fb752cc1bea`, installed `eon` profile
    `/nix/store/d52p46myxlci6r61k60waw39xcvlpz0h-eon-0.1.5`, x86_64 Linux,
    private headless Sway at 1600x900): with three workspaces, Alt+Shift+W
    on the middle one's last tab read "Close the last tab? This closes
    workspace notes and stops 1 terminal.", listed `p2` and offered "Enter
    Close · Esc Cancel". Enter closed only that workspace. With two
    workspaces Escape kept it, and with one left the prompt read "This quits
    the window and stops 1 terminal." and offered "Enter Quit".
  - **Agent sidebar layout (`eon-agent-sidebar-yx8.13`):**
    `agent_sidebar_pushes_columns_hides_for_width_and_shows_its_empty_state`
    and the installed dogfood recorded under VEN-C30: the sidebar pushed the
    columns, Alt+Shift+H gave its width back, and at 1000x720 it hid for
    width.
  - **Quit prompt (`eon-7cf0y.3`):** the key and its popup override by
    `quit_key_lists_hints_and_yields_to_a_popup`; the ask, next-response and
    `stop-incomplete` rules and the Enter hold by `quit_asks_only_while_busy`,
    `quit_progress_follows_workspace_events` and
    `a_second_enter_reaches_nothing_while_a_stop_is_in_flight`; the scene and
    AccessKit alert by `quit_prompt_words_counts_and_lists_busy_terminals` and
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog`; the
    lifecycle reply by `workspace_worker_reads_stop_as_a_lifecycle_reply`.
    The ignored native regression
    `quit_prompt_refreshes_and_a_stop_in_flight_holds_enter`, run as
    `docs/DEVELOPMENT.md` says on a private headless Sway, drove the shortcut
    chain and workspace handling: a busy-only snapshot redrew the prompt and
    changed its AccessKit dialog, Enter queued one Stop for the generation,
    and a second Enter reached no terminal and queued nothing. On code tree
    `bceda181484faa57079edec69284981de748d7e0` (edge `6908903`),
    `eon-test -p yazelix-venus` passed 170 + 75 + 21, and clippy and the
    Darwin clippy were clean. Installed proof as recorded under EON-C8
    (`/nix/store/n907id3sg8sramk8sd2bb1qgaqqsvi44-eon-0.1.13`).
  - **Slow and unavailable notices (`eon-8wh7h`):** the slow report before a
    late answer, to refreshes and actions alike, by
    `a_late_answer_reports_slow_before_it_arrives`; the kept popup snapshot by
    `a_slow_answer_keeps_the_snapshot_a_hide_patches`; "Eon is not
    answering." on a timeout or an early end, with the operating-system text
    only in the diagnostic detail, by
    `a_request_past_its_timeout_reports_that_eon_is_not_answering`, and on
    an invalid answer by `an_invalid_answer_reports_that_eon_is_not_answering`;
    "Cannot reach Eon." for a missing or refused socket by
    `a_missing_or_refused_socket_reports_that_venus_cannot_reach_eon`. The
    model's notice, which keeps the snapshot, its quotas and availability,
    holds through the first completed-exchange snapshot applied via
    `apply_at` and clears once one is applied five seconds or more later, by
    `a_slow_answer_shows_its_notice_and_changes_nothing_else`. `Application`
    wiring `WorkspaceEvent::Slow` through `WorkspaceModel::mark_slow`,
    completed-exchange snapshots through `WorkspaceModel::apply_at`, and
    synthetic `WorkspaceEvent::PopupHidden` snapshots through untimed
    `WorkspaceModel::apply`, sustained slowness with an isolated fast reply
    keeping the model notice on `SLOW_NOTICE` and one assertive AccessKit
    alert through the published Rune tree across structural invalidation and
    repaint, a repeat slow report restarting the hold without renewing the
    notice, recovery clearing at 5,000 ms (not 4,999 ms), and a later slow
    report after clearance renewing and announcing once again are proved by
    `slow_notice_wiring_holds_through_answer_and_clears_after_hold`.
    `Presented::hide`, event-queue coalescing keeping popup-hide snapshots from
    arming or clearing the hold, and overdue exchanges finishing before the
    watch thread wakes still reporting slow are proved by
    `slow_hold_ignores_popup_hide_and_keeps_missed_watch_deadlines`. A
    covered refused-action, empty-queue, or unchanged registration notice
    returning with its own serial when the slow notice clears, unless its own
    lifetime ended, is proved by `the_slow_notice_keeps_the_notice_it_covers`.
    VEN-C5 link-result precedence across recovery and structural snapshots
    outside and inside slow holds is proved by
    `a_link_result_stays_newer_than_a_notice_shown_again_after_the_slow_notice`,
    and bounded queued slow reports by
    `slow_reports_keep_waiting_snapshots_coalesced`. Venus shows no slow notice
    before the first snapshot, when no window exists yet, or while the
    workspace is already unavailable, whose notice then shows. The window
    applies a slow report to the model alone and returns before its quit,
    prompt and attention-jump handling.
    `slow_notice_wiring_holds_through_answer_and_clears_after_hold` drives
    `handle_workspace_at(WorkspaceEvent::Slow, ..)` without a display, though
    it does not assert an active quit, prompt, or attention-jump stays
    undisturbed.
  - **Current source checks:** `workspace_worker_sends_the_reserved_stop`,
    `columns_sit_side_by_side_and_zoom_only_the_selected_pane`,
    `zoom_names_the_tab_panes_columns_and_selected_pane`, and
    `zoomed_tab_names_the_zoom_and_lists_only_its_pane`. EON-C8 lists the
    Runtime pending-pair, pane-close, and metadata checks. The corner-opacity
    gap is under Open proof.
- **Open proof:** Columns (`eon-splits-opwv`): layout, column attachments and
  the 40-column threshold are covered by
  `columns_sit_side_by_side_and_zoom_only_the_selected_pane` (renamed from
  `columns_sit_side_by_side_and_keep_the_selected_column_primary`),
  `other_columns_attach_their_expanded_panes_until_a_popup_covers_the_tab`,
  `direct_workspace_shortcuts_use_stable_eon_actions`,
  `structural_shortcuts_do_not_repeat_and_popup_focus_is_explicit` and
  `each_column_keeps_forty_terminal_columns`. Isolated installed dogfood of
  `/nix/store/86755wd8yc9b63j6lwvic6grpslyg6kk-eon-0.1.1` on x86_64 Linux, on a
  private headless Sway (`eon-splits-opwv` slice 4) observed live columns,
  attachment swap and reconcile, per-column resize and both refusal notices.
  Pane close (`eon-close-pane-onwi`): the Alt+W mapping and its non-repeat by
  `direct_workspace_shortcuts_use_stable_eon_actions` and
  `structural_shortcuts_do_not_repeat_and_popup_focus_is_explicit`; isolated
  dogfood of `/nix/store/vqqswva66bd4cs67f42w366gjn1cr7jy-eon-0.1.1` on x86_64
  Linux, on a private headless Sway
  (`eon-close-pane-onwi` slice B, 1280x720) showed the `close pane` hint and
  the refusal notice.
  Sideways pane moves (`eon-sideways-pane-moves-k9ca`): the Ctrl+Alt+H/L and
  Ctrl+Alt+Shift+H/L mappings and the edge-column predicate by
  `direct_workspace_shortcuts_use_stable_eon_actions` and
  `sideways_moves_open_a_column_only_for_a_stacked_outer_pane`; isolated dogfood
  of `/nix/store/8qrdk3fj6y9jr2lrlgz09q0dnz8lvxd5-eon-0.1.1` on x86_64 Linux, on
  a private headless Sway (slice B, 1280x720)
  delivered both chords with exact modifiers and showed the 40-column notice
  for a move that would open a third column.
  Fractional native scale remains to be dogfooded. Cards
  (`eon-gapped-rounded-cards-txco`, whose commit is the revision) are covered by
  `column_backgrounds_cover_the_gaps_between_cards` and the card geometry in
  the scene tests above, and by isolated captures of
  `/nix/store/ynwck9giph648rs66phkwqdigs8jarmj-eon-0.1.1`, built before the
  rebase that landed, on x86_64 Linux, on a
  private headless Sway at scale 1 in both frame modes. The header-colored
  frame remains covered by `frame_fills_everything_outside_the_cards`. At
  `eon-tubj`, `framed_card_corners_stay_opaque` and isolated captures of its own
  build also covered it. Current direct corner-opacity coverage remains open. The tab inset
  (`eon-gv1r`, whose commit is the revision) is covered by
  `popup_outer_chrome_reuses_the_pane_stack_rectangle` at default and small
  typography, the original tiny-window cases in the scene tests above, and
  isolated captures. For `eon-tubj` and the inset, their beads give only
  shortened store paths (`x6g2bbh6` and `a4ixmmzg`), so the installed appearance
  is unproved. Zoom (`eon-zoom-selected-pane-e2pv`, whose commit is the
  revision) is covered by `zoom_names_the_tab_column_count_and_selected_column`,
  the zoomed scene in `columns_sit_side_by_side_and_keep_the_selected_column_primary`
  and `zoomed_tab_names_the_zoom_and_lists_only_its_column`; isolated dogfood of
  `/nix/store/0xfszyi3wv2pkq3h01zrah9jxjdrb5z6-eon-0.1.1` on x86_64 Linux, on a private
  headless Sway
  (1280x720) zoomed the second of two columns, showed the `· zoom` pill, sent
  typed input to the zoomed terminal, kept a counter in the hidden column
  printing (8 before, 24 after), restored both columns on Alt+Shift+Z, and
  ended the zoom on Alt+H. Tab cycling (`eon-ctrl-tab-next-tab-q6vj`, whose
  commit is the revision) is covered by
  `ctrl_tab_selects_adjacent_tabs_in_order_and_wraps` and
  `configured_popups_take_fixed_bindings_except_reserved_keys`; isolated
  dogfood of the built package (edge `62c8cb5`, code tree `1c304b4`, whose
  `nix build` gave `/nix/store/wgrz0ladwg0r4c3addmjiqkijwah8900-eon-0.1.8`,
  x86_64 Linux, private headless Sway, 1280x720), with tabs t1, t2 and t3 and
  t3 active, read the active tab from `eon workspace --json` as t1, t2, t1, t3
  and t1 after Ctrl+Tab, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+Shift+Tab and
  Ctrl+Tab, and t1's shell line still read `ech` after the two presses made
  from t1. The amendment by `eon-agent-parity-a9g0.3` was observed in an
  isolated install of the built package (code tree `6a89e36`, whose
  `nix build` gave `/nix/store/pgm8dy6678g9kf4swpxpciwxd0hasspj-eon-0.1.18`,
  x86_64 Linux, private headless Sway). With t1's final-close prompt held
  while the CLI added t2 and then t3, leaving t3 active, Enter closed only
  t1, and t3 stayed active, where selecting t1 first would have shown t2.
  `close_prompt_asks_for_a_final_close` checks only that a prompt held while
  t2 became active still names t1 and p1; no automated test drives
  `send_close`. Command+Q on macOS (`eon-7cf0y.15`): the key predicate and
  the viewer row by `quit_key_lists_hints_and_yields_to_a_popup`; the native
  key path by the mac-proof `quit` step in run 42333827154 (code tree
  `da49b40`, aarch64 macOS GitHub runner): with a command running, Command+Q
  asks and Escape keeps Venus, the supervisor and every terminal; Command+Q
  then Return quits; with an idle shell, Command+Q quits without asking. Pending
  re-proof in this repository: the ignored native long-label header regression and reader
  announcement of a workspace failure notice.
  Re-proof of VEN-C8 on the beta candidate is pending under eon-igae.7.5;
  its separately recorded Mac and reader gaps remain open.
  The Rune host's unit tests cover busy, repeated, cancelled, idle-pending,
  in-flight-Stop, failed-Stop, standalone and pre-window Quit requests, and
  reopen and lane focus. The historical mac-proof `rune-preview` step provides
  no accepted native Quit or reopen proof. On
  `2e6a9345d2ee71259c94ca0d7273e5b5692f9e54`, hosted [mac-proof run
  47803831619](https://github.com/Yazelix/eon/actions/runs/47803831619)
  records passing `app-lifecycle` and `window-lifecycle` stages. Its hosted
  `app-lifecycle` observations cover no-argument LaunchServices cold launch,
  running reopen, Venus-loss relaunch, busy-Quit focus deferral, CLI Stop and
  idle native Quit. Physical Dock and Finder actions, locked Command+Q,
  minimized reopen, other Accessibility-gated key checks, the Automation-gated
  `window-lifecycle` resize, tracking-menu Quit and logout remain open under
  `eon-mac-launch-kz4p.67`.
  Slow-notice hysteresis (`eon-ih692`): the `accesskit_consumer::Tree` check
  stands in for a screen reader. Real Orca (Linux AT-SPI) and VoiceOver (macOS
  NSAccessibility) confirmation that repeated slow answers are announced once
  and a later slow report after recovery announces again stays open.

## VEN-C9 — Optional native decorations

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Window background and
  decorations](PRESENTATION.md#window-background-and-decorations); proof in
  `eon-monorepo-2oko.6`, `eon-vn0nk`.
- **Reason:** Window decorations are presentation. The `--no-decorations` launch
  argument is an internal interface documented in [Window identity and
  decoration](LAUNCH.md#window-identity-and-decoration).

## VEN-C10 — Native paste

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence,
  and the separately recorded Apple Silicon paste observation retains its
  scope.
- **Consumer:** One attached focused Venus terminal surface.
- **Trigger:** Native Paste or the platform paste shortcut (Linux
  Ctrl+Shift+V, macOS Command+V), subject to VEN-C8 in an Eon window.
- **Result:** Venus reads ordinary native clipboard text once, admits at most
  1 MiB, and submits exactly one canonical semantic paste to Orbit; Orbit alone
  owns normal and bracketed terminal encoding.
- **Important failures:** Oversized, invalid, unavailable, unfocused, detached,
  or overlapping shortcut input fails visibly without duplicate submission.
- **Owner:** Venus shortcut precedence, native clipboard read, admission bound,
  and visible failure.
- **Consumes:** Orbit `ORB-C5` and canonical semantic paste, the accepted Rune
  native input host over the workspace's patched winit, and the Venus-owned
  native clipboard worker. CRATES.md records the exact accepted fork revision
  and target clipboard backend.
- **Boundary:** A hardware Paste key and native Wayland without data-control
  remain unproved. A macOS host-access failure notice and overlap behavior
  remain unaccepted.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated.
  - **Evidence:** `native_clipboard_text_becomes_one_bounded_semantic_paste`,
    `key_release_does_not_dismiss_clipboard_result`,
    `clipboard_results_are_attributed_without_copying_terminal_cells`,
    `recognized_shortcuts_are_one_shot`, and
    `macos_uses_command_for_standard_host_actions_only` in the workspace suite.
- **Open proof:** Manual Zellij, Helix, and Yazi acceptance remains assigned to
  the user. Pending re-proof in this repository: installed paste (dogfood item
  9), native bracketed-mode and overlapping-shortcut observation, and the
  Apple Silicon PNG-only and oversize-pasteboard notices (Command+V and the
  empty or non-text pasteboard notice are observed under `VEN-C16`).
  Re-proof of VEN-C10's installed Linux paste slice on the beta candidate is
  pending under eon-igae.7.5; user-assigned application acceptance and Mac
  notice gaps remain separate.

## VEN-C11 — Terminal-background opacity

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Window background and
  decorations](PRESENTATION.md#window-background-and-decorations); proof in
  `eon-monorepo-2oko.6`, `eon-agent-sidebar-yx8.13`, `eon-vn0nk`.
- **Reason:** Background opacity is presentation. The `--background-opacity`
  launch argument is an internal interface documented in [Background and
  cursor](LAUNCH.md#background-and-cursor).

## VEN-C12 — Unrecorded identifier

- **Status:** Retired 2026-10-30 by Lucca: lost in consolidation.
  `ven-caller-application-identity-dcb` planned VEN-C12 for caller-owned
  application identity, found the ID already assigned, and was delivered as
  VEN-C17 (`eon-eonterm-application-identity-xwi`). No VEN-C12 entry reached
  this repository, and bead history does not say what held it.
- **Reason:** The index never recorded the ID; it is retired so that it is never
  reused.

## VEN-C13 — Terminal-authored clipboard delivery

- **Status:** Candidate; the pre-Bend baseline is candidate evidence, and
  native clipboard delivery remains pending.
- **Consumer:** One attached Venus client and its native clipboard owner.
- **Trigger:** Orbit emits one canonical terminal clipboard-write effect.
- **Result:** Venus delivers it once without storing, replaying, parsing, or
  reconstructing terminal text; Linux standard maps to ordinary clipboard and
  selection or primary maps to primary selection. macOS maps every destination
  to the general pasteboard.
- **Important failures:** Pre-attachment effect, native failure, invalid
  destination, or Orbit rejection remains bounded and visible without changing
  Scene state or selection-copy behavior.
- **Owner:** Venus native clipboard effect delivery; Orbit owns terminal
  interpretation and text.
- **Consumes:** Orbit `ORB-C11` through canonical ORBS and the Venus-owned
  native clipboard worker inside the Rune-hosted client. Linux standard maps
  to the ordinary clipboard and selection/primary to primary selection. macOS
  maps every destination to the general pasteboard. CRATES.md records the
  exact accepted fork revision and target clipboard backend.
- **Boundary:** Ordinary clipboard delivery, Wayland without data-control, and
  broader Linux compositor coverage remain unproved. macOS primary-selection
  emulation stays outside scope, and native write-failure UX remains unaccepted.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated.
  - **Evidence:** `clipboard_text_is_an_attached_one_shot_effect_not_presentation_state`
    and `clipboard_effects_preserve_native_targets` in the workspace suite.
- **Open proof:** Pending re-proof in this repository: native primary-selection
  delivery through installed Eon and the Apple Silicon OSC 52 pasteboard write.
  Re-proof of VEN-C13's installed Linux clipboard-delivery slice on the beta
  candidate is pending under eon-igae.7.5; Apple Silicon OSC 52 remains
  separate.

## VEN-C14 — Supervised native presentation lifecycle

- Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation (INBOX 08:26:11Z)) by `eon-81emk`:

  In supervised workspace mode, Venus reports native window focus together
  with its locally keyboard-focused terminal, or no terminal while
  chrome/dialogs hold focus or its active attachment is unavailable. Reports
  use the canonical bounded EONW focus value on the existing private return
  stream after readiness. The latest-only worker never waits for the
  supervisor on the native event loop. Reporting failure makes focus unknown
  at Runtime and does not activate a window, send terminal input or stop
  Orbit. A replacement Venus inherits no focus report. Standalone Venus and
  eonbase send none.

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-06 (approved by eon-overseer, MINOR D2 under Lucca's 2026-11-06 decisions on `eon-2kvr`) by `eon-2kvr`: native
  window focus reports.
  Amended on 2026-12-01 (approved by eon-desk, item 10) by `eon-28737`: Present for an already focused window.
- **Consumer:** One Eon-supervised Venus process.
- **Trigger:** A complete private Present command, control EOF, terminal read
  failure, Alt+Shift+D when admitted (VEN-C8), a compositor close request,
  an EONW `Ended` reply, or
  the `Stopped` reply to its own Quit (VEN-C8).
- **Result:** Present preserves the process and terminal attachment. It
  requests native presentation of an existing unfocused window. If that
  window already has focus, Present has no effect. Control loss exits
  through the native event loop, releases attachments, and leaves Orbit live.
  Replacement may retry transient Busy while the old client releases. The admitted
  Alt+Shift+D shortcut detaches. A compositor close request quits under
  VEN-C8, including one
  a desktop sends to each window at logout; an EONW `Ended` reply, which
  answers a
  close that stopped the window's last terminal, and the `Stopped` reply to
  its Quit each exit like control loss,
  leaving no Orbit terminal of that generation.

  In supervised workspace mode Venus also reports its native window focus to its own
  supervisor, separately from terminal focus sent to Orbit. Reports begin
  after startup readiness when admission is requested. Reporting never waits
  for the supervisor on the native event loop. A failed report channel cannot
  activate a window, send terminal input, or stop Orbit; the supervisor treats
  the focus as unknown. Standalone Venus and eonbase send no focus report.
- **Important failures:** Malformed or partial commands do not present; standalone
  Busy remains terminal; Present followed by EOF preserves exact Present-then-
  Exit ordering. On Wayland, before that exit Venus waits until the compositor
  has processed the Present's attention request (activation token, activate,
  then a later display sync). Each attention wait ends within
  `SESSION_CLEANUP_TIMEOUT` of the Present that requested it, and every Present
  is requested before EOF, so control EOF still exits within that bound, the
  way today's fast exit does. A window's first Present after it is shown also
  makes one registry roundtrip, inside the same bound, to find
  `xdg_activation_v1`; without it nothing waits. After a wait times out, later
  Presents in that window do not wait until the compositor answers again or the
  window is shown again. Processing does not guarantee focus or urgency, which
  remain compositor policy, and the wait never stops Orbit.
- **Owner:** Venus supervised control stream and native event-loop lifecycle.
- **Consumes:** Eon `EON-C11`, one bounded private byte stream, Unix EOF, and
  the accepted Rune native host over the workspace's patched winit. CRATES.md
  records its exact accepted fork revision and native lifecycle mechanisms.
- **Boundary:** On Wayland, direct focus and unminimize are unavailable and
  xdg activation remains compositor-controlled.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `presentation_control_emits_complete_commands_then_exit`,
    `startup_admission_keeps_presentation_control_enabled`,
    `startup_snapshot_leaves_following_presentation_control_unread`, and
    `only_supervised_orbit_busy_is_retryable` in the workspace suite; dogfood
    checklist items 1 and 2.
  - **Final close and detach (`eon-prove-close-and-detach-batch-bf8t`):**
    isolated installed dogfood (edge
    `22915af5dca41f87e706ad548c0506f79c17648f`, installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`, private headless
    Sway, 1280x720): Venus exited after Enter in the final-close prompt, and
    no Orbit terminal of the generation remained; Alt+Shift+D closed the
    window with its terminal still live.
  - **Focus reports (`eon-2kvr`):** the commit that carries this record is its
    revision. In `venus/src/application/tests/native.rs`,
    `focus_writer_keeps_latest_without_blocking_native_reporting`,
    `interrupted_and_short_focus_writes_still_send_complete_frames`,
    `a_failed_focus_report_closes_only_its_direction` and
    `focus_reporting_follows_admission`, and in `venus/src/launch.rs`
    `focus_reporting_modes_are_supervised`, within `nix develop -c eon-test -p
    yazelix-venus` on x86_64 Linux. Installed: private headless Sway 1.12
    (pixman, 1280x720, `no_focus [all]`) on x86_64 Linux with its own HOME,
    runtime directories and session bus, the candidate
    `/nix/store/lxdflqv9p2p96m9h4cas1sd7l28mih57-eon-0.1.18` and
    `/nix/store/fp9rk0lg3vk2hc77mh8h8mlbgfv24yzf-eonbase-0.1.18`, built from
    this commit's tree before this record was added. A FIFO-driven OSC 7501
    fixture ran in the probe window's p1; a second window from `eon window
    new` took focus by `swaymsg`, each move checked in the Sway tree. 24 of 24
    checks passed (`eon-2kvr` proof record 02). Native focus moved Seen in the
    supervisor (EON-C31); the reattached window took no focus by itself;
    eonbase started and exited with its command.
- **Open proof:** Pending re-proof in this repository: native Present of an
  existing window that preserves its process and terminal attachment. Focus
  reports are not proved on Darwin.
  The Rune-hosted client implements the bounded Wayland attention wait under
  Important failures (`eon-yp6vg.7.9`, `eon-yp6vg.54`).
  Re-proof of VEN-C14 on the beta candidate is pending under eon-igae.7.5,
  after the remote lifecycle amendments in eon-remote-workspaces-52i4.2 and
  eon-remote-workspaces-52i4.3.

## VEN-C15 — Compositor-owned background blur

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Window background and
  decorations](PRESENTATION.md#window-background-and-decorations); proof in
  `eon-monorepo-2oko.6`, `eon-vn0nk`.
- **Reason:** Background blur is presentation. The `--background-blur` launch
  argument is documented in [Background and
  cursor](LAUNCH.md#background-and-cursor), and the patched winit it needs in
  [Native background blur decision](CRATES.md#native-background-blur-decision).

## VEN-C16 — Native Linux Wayland and Apple Silicon macOS platforms

- **Status:** Partially proved. The x86_64 Linux pre-Bend baseline is
  candidate evidence. The Apple Silicon foundation and interaction proofs
  apply to their recorded revisions and surfaces. EON-C7 owns the Nix-only
  Apple Silicon preview tier.
- **Consumer:** Every packaged Venus application launch.
- **Trigger:** Build or launch the native application on an approved target.
- **Result:** Venus uses native Wayland with Vulkan on Linux and the native
  AppKit window lifecycle with wgpu Metal on `aarch64-darwin`. Both targets
  share protocol validation, model, terminal Scene, grid draw inputs and
  renderer, semantic actions, workspace policy, and the Rune
  chrome/accessibility path. Only native host mechanics vary. VEN-C1 records
  the temporary terminal text/caret/selection accessibility gap.
- **Important failures:** An unavailable native host or graphics backend,
  invalid platform mapping, or unsupported target fails before presentation
  attachment with a bounded explicit error. Evaluation or compilation alone is
  not native runtime proof.
- **Owner:** Venus native host and dependency feature selection.
- **Consumes:** User-approved `EON-C7` and the accepted, exact-pinned
  Yazelix/eon-rune native host over the workspace's patched winit, wgpu 30.0.1
  and the retained glyphon grid, through the in-tree eon-orbit-protocol and
  eon-workspace-protocol crates. CRATES.md records the exact accepted fork
  revision, locked versions/features, and native clipboard mechanisms for each
  target. The macOS path consumes Orbit's `ORB-C14` platform seam. It uses
  AppKit/AccessKit and wgpu Metal, with all clipboard destinations mapped to
  the general pasteboard. This host change grants no additional platform,
  distribution or proof tier.
- **Boundary:** X11, Xwayland, Intel macOS, signing, notarization, packaging,
  distribution, and other native platforms remain unsupported. Apple Silicon
  IME behavior beyond the Kotoeri Roman-to-kanji path, held-key repeat,
  physical trackpad gesture quality, a host-access failure notice,
  accessibility, lifecycle identity, effects, and Eon composition remain
  unaccepted.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` (x86_64 Linux)
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** The workspace suite with exact dependency features from the
    locked graph; dogfood checklist items 1 and 11 launch the native Wayland
    and Vulkan event loop through installed Eon and eonbase.
- **Proof:** `e0aa47e7186dc3e2a88f826d3ed0feb171a1b0cb` (Apple Silicon, partial)
  - **Qualification:** This 2026-10-18 Apple Silicon slice also predates
    the Bend Orbit import and is candidate evidence for the current
    component set. The separate `0e47d26df690c7ff4b2f1a000e174b307a17e656`
    proof is post-Bend and retains its recorded partial scope.
  - **Environment:** Apple M2, macOS 26.7.1 (25G241), one 1920x1080 scale-1
    display, `aarch64-apple-darwin`; native
    `cargo build --locked -p yazelix-venus -p yazelix-orbit --all-targets` and
    `cargo test --locked -p yazelix-venus --no-fail-fast` with Rust 1.96.0,
    Zig 0.15.2 against the macOS 15.4 Command Line Tools SDK, Ghostty
    `a887df42c56f6de86c0fe6da9c4eeca37931e083`, and
    `LIBGHOSTTY_VT_SYS_CPU=baseline`. The debug `yazelix-orbit serve` and
    `yazelix-venus` binaries from that build ran in a logged-in session over
    VNC. Every observation is recorded in `eon-z4n6`.
  - **Evidence:**
    - The binary and `tests/canonical_scene.rs` tests pass, and the library
      tests pass once the Nix-pinned DejaVu, Symbols Nerd Font, and Accelerando
      fixture fonts are installed for the user; stock macOS lacks them and
      fails only the six library tests that need them.
    - Clippy with `-D warnings` reports one macOS-only lint: an unused
      `TouchPhase` import in the binary's tests.
    - An AppKit window with opaque Metal presentation shows the bounded Orbit
      connection notice, then attaches when Orbit appears.
    - Window zoom resizes the Orbit PTY. Latin accents, kana, Hangul, colour
      emoji, box drawing, braille, and combining accents render.
    - Typing, drag selection, Command copy and paste, the empty or non-text
      pasteboard notice, OSC 8 hover, Command+C on a hovered link, and
      Command+click, which opened Safari with the desktop-handler notice,
      work.
    - Wheel scrolling through history works.
    - Command+Q exits Venus while Orbit and its shell survive, and a relaunched
      Venus reattaches.
- **Proof:** `0e47d26df690c7ff4b2f1a000e174b307a17e656` (Apple Silicon,
  partial, installed through Eon)
  - **Environment:** Apple M2 Mac mini (Mac14,3, 16 GiB) rented from
    Scaleway, macOS 27.2 (26B123), `aarch64-apple-darwin`, one 1920x1080
    scale-1 display offering HiDPI modes, stock macOS fonts. Nix 2.35.4; the
    dev shell's Rust 1.95.0. `mac-proof final` ran from
    `github:Yazelix/eon/0e47d26df690c7ff4b2f1a000e174b307a17e656` in a
    logged-in GUI session, driven over SSH, with Screen Recording and
    Accessibility granted. Venus ran as packaged by this revision's flake and
    launched by `eon run`. Keys were posted by a CGEvent helper; no physical
    keyboard or pointer was used. Archive
    `eon-mac-final-0e47d26df690-2026-10-29.tar.gz`, sha256
    `1b9512a7e1330868dc94748cd3248626f01345e690cdc3032c0af703bdb3c652`;
    recorded in `eon-mac-launch-kz4p.12`.
  - **Evidence:**
    - `cargo test` passed natively for `yazelix-venus`: 247 tests, including
      `wide_emoji_clusters_use_the_platform_colour_face`, none failed.
    - The packaged Venus window shows in a capture.
    - With the main display switched to its HiDPI mode (960x540 points at
      1920x1080 pixels), Venus logs a window scale factor of 2 and the window
      shows in a capture.
    - With `background_opacity` 0.8, Venus's most common colour over light
      and dark backdrops matches, within tolerance, 0.8 of Orbit's black
      background, as a black backdrop captured before launch shows it, plus
      0.2 of the backdrop.
    - A Kitty graphics image shows in the window, and in the manual item
      Yazi's image preview shows a PNG.
    - Posted Option chords reach Eon: Option+Shift+Y shows and hides Yazi,
      Option+Shift+Z and Option+/ change the window and a second press
      restores it, and Option+Shift+D detaches. In the manual item,
      Option+Shift+T, Option+M, Option+K/J and Option+Z open a tab, open a
      pane, move the selection and open Project.
    - Command+V pastes `pbcopy` text into a pane.
    - In the manual fonts item, Han ideographs, kana and accented letters
      render, and 👍🏽 and 🇯🇵 each show as one colour glyph. At `e0aa47e`, on
      macOS 26.7.1, Han ideographs rendered blank and these sequences did not
      compose. Since then `eon-cts4` turned on Orbit's grapheme clustering
      (mode 2027) and `eon-wy1r` routed two-cell emoji to the platform colour
      emoji font; why Han now renders is not diagnosed.
    - Killing Venus leaves the terminals live, and `eon attach` shows them
      again.
    - Outside the harness, an AXUIElement dump of an isolated `eon run` of
      this revision's package reads Venus's AccessKit tree: the window; the
      workspace tab group with its tab; the New tab, Keyboard shortcuts and
      Close tab buttons; the CPU, RAM, clock and version chips; the pane's
      text area in its tab panel; and the hints line. A second dump, taken
      during the final's manual items with a live shell pane, shows the window
      and tab titles and the tab panel following the workspace.
- **Open proof:** Pending re-proof in this repository: the no-Wayland failure
  observation. Not observed natively at either Apple Silicon revision above:
  Kotoeri composition, redraw on a physical Retina panel (the `0e47d26`
  scale-2 window ran in a HiDPI mode of the rental's display), renderer
  recovery, the PNG-only and oversize-pasteboard notices, Option and Control
  modifier mapping to terminal input (Option chords reach Eon's shortcuts),
  held-key repeat, physical trackpad gestures, focus loss, and
  AccessKit beyond a tree read (VoiceOver use, actions and focus events).
  With stock macOS fonts at `e0aa47e`, stacked combining marks are dropped
  and a long notice truncates at the window edge; the `0e47d26` run exercised
  neither, and their causes are not diagnosed.
  `ven-prove-venus-apple-silicon-macos-nm7` owns these and the
  rest of the macOS proof: accessibility acceptance, lifecycle identity,
  transparency/blur, exact Orbit dogfood, and the support claim.
  Re-proof of VEN-C16's Linux half on the beta candidate is pending under
  eon-igae.7.5; ven-prove-venus-apple-silicon-macos-nm7 retains the
  remaining Apple Silicon proof.

## VEN-C17 — Caller-owned native application identity

- **Status:** Candidate; the pre-Bend baseline is candidate evidence.
- **Consumer:** Eon, eonbase, or one approved eonbase composition.
- **Trigger:** The caller supplies one optional validated application ID before
  Venus creates its window.
- **Result:** The accepted value becomes the native Wayland general name and
  xdg-toplevel app ID through the accepted Rune host. Omission remains `eon`.
  Orbit-authored titles remain independent presentation state.
- **Important failures:** Empty, non-UTF-8, oversized, or non-token values fail
  before window creation; Venus never infers identity from child argv,
  environment, titles, executable names, runtime paths, or desktop files.
- **Owner:** The caller owns identity choice and desktop metadata; Venus owns
  direct CLI validation and native Wayland materialization.
- **Consumes:** The accepted Rune native host over the workspace's patched
  winit. Eon owns the selected value. CRATES.md records exact accepted
  dependency identities.
- **Boundary:** Native mapping only; no branding framework or mutable identity.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `arguments_are_complete_bounded_and_defaulted` and
    `launch_values_project_to_native_window_attributes` in the workspace suite;
    dogfood checklist item 1, whose launch waited for the Sway tree to show the
    native app ID `eon` that Eon supplies through `--application-id`.
- **Open proof:** Pending re-proof in this repository: native xdg-toplevel
  grouping for a caller-supplied application ID.
  Re-proof of VEN-C17 on the beta candidate is pending under eon-igae.7.5.

## VEN-C18 — Shared popup and picker-first presentation

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-09 (approved by Lucca (delegated: 'auto-decide')) by `eon-whjhd`: Stack tabs share the framed-title treatment and the tabs'
  gap below the bar.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-2ibdd`: distinguish VEN-C8's continuous pane
  bands from the unchanged Stack, popup, Agents and dialog title tabs.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-5g0e5`: popup and Agents headings carry a right action notch holding
  a Hide button.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-u5uv2`: the references to VEN-C8's pane band follow its
  expanded-pane scope.
  Amended on 2026-11-11 (approved by eon-overseer under Lucca's standing rule (plan v5, overseer decisions of 2026-11-10)) by `eon-t5boa`: Stack headings
  carry the right action notch too, holding VEN-C8's Close button.
  Amended on 2026-11-26 (approved by eon-desk) by `eon-u788h`:
  activating the shown tab returns to its panes. It landed in
  `9368a6d3`. `eon-u788h` reports an isolated installed x86_64 Linux run of
  tree `18f83d57539a1d7bf7070e1d9cb353f425d38e06` that covered pointer
  activation. It records no package, so installed behavior is unproved. Venus
  tests cover AccessKit Click and Focus routing. Native assistive-technology
  activation remains Candidate.
  Amended on 2026-12-01 (approved by eon-desk, item 11) by `eon-28737`: single-terminal presentation for a shown popup.
- **Consumer:** One person using a Venus workspace supplied through EONW v5.
- **Trigger:** The active tab selects a popup, its selection changes, or the
  person invokes an Eon-supplied catalog shortcut.
  The person also clicks or accessibly activates the shown tab to return
  to its panes.
- **Result:** Workspace-only startup waits for a canonical snapshot before
  attaching terminals. A shown popup replaces the pane stack and is the only
  presented terminal. Tabs remain visible and actionable. When Venus shows
  panes, VEN-C8 governs attachment of expanded columns. Each inactive tab's
  selection and hidden popup instances remain Eon-owned. Clicking or
  accessibly activating the shown tab while a popup covers its panes reveals
  the tab's selected pane. A transient popup stops. A keep-alive popup is
  hidden and keeps running. A keep-alive popup previously covered by a
  transient also stays alive and hidden. On a tab without panes, including a
  pending tab's Project chooser (EON-C18), activation leaves the popup in
  place. Selecting a different tab shows the pane or popup that tab last
  selected. Each tab keeps its popup selection across switches.
  A tab without panes presents the popup selected by Runtime (EON-C8).
  A snapshot or local hide update that would leave a tab with neither a
  pane nor a selected popup is not presented. Venus keeps its last accepted
  view until the next valid snapshot arrives. If the startup snapshot fails
  this rule, workspace startup admission fails.
  While a terminal attaches, focus may rest on the selected tab. A terminal
  attaching in that tab returns keyboard focus to the terminal.
  A catalog shortcut names the exact tab, entry and current instance, with
  Toggle intent from terminal focus and Focus intent from workspace chrome.
  Structural repeats remain consumed without sending duplicate actions.
  Tab traversal and structural actions use the existing semantic workspace
  path; Eon decides their admission. A pointer press on a tab, pane header,
  header control or heading action leaves keyboard focus on the terminal.
  The control still performs its action on its usual press or release.
  Workspace interface focus begins with F6 while unlocked (VEN-C30), or with
  an assistive-technology focus request. Escape and the disappearance of
  the focused interface item return focus to the terminal. Dialogs capture
  input while open. Escape from a close prompt restores the prior focus if
  its target remains. With terminal focus, Escape, Ctrl+C, Tab and Enter
  reach Orbit as ordinary input. Popup
  entry labels also name the accessible tab panel.
- **v7 expansion:** Venus accepts multiple pending tabs and their independent
  Project popup endpoints from one canonical snapshot. It attaches only the
  active tab's selected picker and preserves the others across tab switches.
  New tab and Alt+Shift+W retain the existing semantic CreateTab and
  exact-active-tab CloseTab actions. No local cancellation state or native
  picker is added.
- **Geometry:** A selected popup draws as one rounded card over the area
  allocated to the columns, so toggling preserves the outer side and bottom
  bounds and the shared top line at any column count. On a window too short to
  fit one padded terminal cell below that line, the popup's top edge rises just
  enough to keep that cell. Shared Eon-supplied logical
  margins inset the popup terminal content within that stable shell. The popup
  uses the border width and carries its catalog label, such as "Files",
  using the shared chrome title metric. Popup labels use Venus's shared
  framed-title treatment: the same rounded tab, shaping, fitting, padding and
  outline policy as each column's Stack tab, the Agents sidebar and native titled
  dialogs. Eon's `[panels] heading` selects `connected` (default) or
  `notch`, resolved by Runtime and supplied as `--panel-heading` on workspace
  open/reopen/reload; Venus retains its launch value. Connected replaces the
  notches with a straight top edge at their height and the usual card radius,
  with no heading fill or separator. Title/action positions, targets and terminal
  allocation stay fixed, as does the compact fallback where the tab cannot fit.
  The raised outline stays neutral through the existing card-corner switch point;
  focus colour and width below that point are unchanged. With frames off, Stack
  and Agents remain plain; popups and dialogs retain their frame policy.
  The following notches describe the notch position. The expanded pane's header
  uses VEN-C8's continuous band, collapsed pane titles use its compact gaps,
  and both retain the same chrome title metric. The outline rises seamlessly
  from the left border over the label and returns tangentially into the top
  edge with an S curve spanning 1.5 times its rise, starting beside the fitted
  visible text. The tab uses its surface's background and opacity. Popup,
  Agents and Stack tab tops sit one card gap below the Eon Bar's pills
  (VEN-C21). Popup, Agents and dialog tabs add no height or terminal rows inside
  their cards; pane headers retain VEN-C8's allocation and input bounds. A Stack
  tab has its own stack band (VEN-C8). Where its
  stroke cannot clear the label or neighbouring chrome, retain the compact
  border-gap title; omit a label only when it cannot fit. Popup, Agents and
  Stack headings also carry a right action notch mirroring the title notch;
  the label fits to its left. A popup's and the Agents heading's notch holds
  one Hide button, and a Stack's holds one Close button (VEN-C8). With pane
  frames off the popup keeps its outline and both notches, and the Agents and
  Stack buttons show without a notch or outline. With frames on, where the notch cannot form the button
  sits in a gap in the top edge half a padding wider than it on each side.
  Where the button cannot fit at full size the heading shows none. The
  popup's Hide sends `DismissPopup` naming the shown instance, as
  `eon popup hide` does. Hover fills the button's pill, a held press turns it
  accent, and release over the button activates it only while the heading
  still sends what it sent when pressed: a popup shown in place of the
  pressed one is never dismissed by that release.
  AccessKit lists `Hide popup <label>` and `Hide agent sidebar` as buttons.
  Pane headers keep VEN-C8's
  collapsed-title and clearance compact gaps. Title hover/click targets and
  accessibility names stay unchanged, and the Hide and Stack Close buttons
  are these headings' only input targets; decorative pane cap pixels outside a
  header row add no hit or accessibility area. Native dialog title ink stays
  inside existing dismissal bounds. Exposed popup margins share the terminal
  default background and opacity, with the existing best-effort surface-wide
  compositor blur request. It keeps a
  small top gutter before terminal padding. Scene owns both rectangles: chrome
  drives the outline, while terminal drives resize, clipping, pointer input, IME
  and accessibility. Margins and the title gutter shrink to preserve a usable
  cell grid. Pane-frame configuration has no effect on the popup outline. While the agent sidebar is visible, the
  card area is the content area to its right (VEN-C30), so popups never cover
  the sidebar.
- **Important failures:** Hidden or replaced endpoints retain no active
  presentation or input. Stale popup actions carry exact instance guards;
  canonical EONW validation and failure responses preserve the last coherent
  snapshot. Invalid frames, aliased endpoints, missing selections and malformed
  catalog values fail in the owner codec. Unavailable attachments retain the
  existing bounded recovery/failure path. Standalone Venus preserves raw
  workspace and catalog keys. Invalid or mixed launch forms fail before a
  window or transport starts.
- **Owner:** Venus owns native projection, shortcut dispatch and focus. Eon owns
  catalog, geometry settings, commands, cwd, popup/tab lifecycle, selection,
  action admission and cleanup. Orbit owns terminal Sessions and PTYs.
- **Consumes:** Canonical EONW through the in-tree `eon-workspace-protocol`
  0.1.0; canonical ORBF/ORBS through the in-tree `eon-orbit-protocol`.
- **Boundary:** No local command launch, chooser-mode recognition, cwd or
  dismissal policy, second schema, compatibility negotiation, Eon runtime
  activation, or additional platform.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `shared_popup_projection_keeps_hidden_work_and_one_input_surface`,
    `popup_outer_chrome_reuses_the_pane_stack_rectangle`,
    `popup_and_empty_body_expose_only_visible_accessibility_targets`,
    `independent_pending_picker_tabs_attach_only_the_active_endpoint`,
    `workspace_worker_carries_actions_and_popup_transition`, and
    `structural_shortcuts_do_not_repeat_and_popup_focus_is_explicit` in the
    workspace suite; dogfood checklist items 1, 3 and 4.
  - **Beside the agent sidebar (`eon-agent-sidebar-yx8.13`):**
    `agent_sidebar_pushes_columns_hides_for_width_and_shows_its_empty_state`
    and the installed dogfood recorded under VEN-C30, where the Git popup's
    card sat beside the visible sidebar.
  - **Current source checks:**
    `popup_and_pending_attachment_expose_only_visible_accessibility_targets`
    and `independent_pending_pair_tabs_attach_only_the_active_endpoint`.
- **Open proof:** Pending re-proof in this repository: installed v7
  multi-pending tabs, narrow and tiny popup geometry, and supervised empty-body
  startup and reopen. Native fractional
  scale, other compositors and screen-reader interaction remain unproved.
  Re-proof of VEN-C18 on the beta candidate is pending under eon-igae.7.5;
  eon-27deg owns the shared-title amendment and its focused proof;
  eon-whjhd owns the Stack-tab amendment and its focused proof.

## VEN-C20 — Native shortcut viewer

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing rule) by `eon-hbpkq`: a popup on one workspace position key takes only that
  key.
  Amended on 2026-11-04 (approved by eon-overseer under Lucca's standing rule) by `eon-gl1xo`: a pointer press outside the dialog closes it.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): the Shortcuts row says session.
  Amended on 2026-11-23 (approved by Lucca, relayed by eon-lead) by `eon-ici95.1`: the live release set in the Shortcuts viewer and footer.
  Amended on 2026-12-01 (approved by eon-desk, items 7 and 8) by `eon-28737`: focus reports and four Shortcuts bypasses.
- **Consumer:** One person using a Venus surface attached to an Eon workspace.
- **Trigger:** Physical Alt+Slash toggles the viewer while unlocked (VEN-C8).
  The Shortcuts control can open it in either mode. Escape or a pointer press
  outside closes it, and that press reaches no other target.
- **Result:** Venus presents one ephemeral, read-only native dialog containing
  grouped native workspace, host, and current Eon popup shortcuts. Fixed
  bindings share their descriptor owner with dispatch. The input-lock row
  shows the accepted toggle chord in native modifier names. While locked,
  the viewer identifies the mode and shows the other configured rows as the
  bindings restored on unlock. Popup rows use the exact
  enabled label and normalized physical shortcut from the current Eon
  snapshot; an entry the snapshot marks overridden is listed with its default
  shortcut as "<label> (overridden by <popup label>)", and an entry without a
  shortcut otherwise has no row. A popup on the key of a fixed binding other than Alt+Slash,
  Alt+0 through Alt+9, and Alt+H, Alt+J, Alt+K and Alt+L takes that key: dispatch invokes the
  popup, the footer omits the fixed hint, and the viewer row reads "<action>
  (overridden by <popup label>)". The accepted EONW release set (EON-C20)
  removes the configured fixed chords from Eon dispatch and the footer
  hints. With terminal focus, Venus sends a released chord through its
  ordinary terminal input and key pairing path (VEN-C2). A released
  chord's viewer row reads "<action> (released to terminal)" and shows the
  chord with native modifier names. A popup on one of Alt+Shift+0 through
  Alt+Shift+9 takes only that key; the other positions stay bound, and the row
  reads "Show session by position (<key> overridden by <popup label>)".
  Wheel and navigation keys scroll bounded content. Ordinary interaction
  sends no workspace action or terminal input. Opening or dismissing
  Shortcuts may report a focus transition if the program enabled focus
  reporting. Venus captures matching releases and restores prior terminal
  or chrome focus on dismissal. The title, subtitle, and first group heading occupy
  separate readable vertical space. The fixed bindings include Alt+Shift+D,
  listed as "Detach: hide the window, keep terminals running", and
  Alt+Shift+Q, listed as "Quit: close the window, stop its terminals" and
  omitted without a running-windows summary, and
  Alt+Shift+H, listed as "Show or hide the agent sidebar" (VEN-C30) and
  omitted while the EONW snapshot's `sidebar` is `Off`, and Alt+G and
  Alt+Shift+G, listed as "Jump to the next agent needing attention" and "Jump
  to the previous agent needing attention" (VEN-C30) under every `sidebar`.
  The fixed bindings also include Alt+Q, listed as "Show the attention inbox" (VEN-C32) under
  every `sidebar`, and Ctrl+Tab and Ctrl+Shift+Tab, listed as "Focus next tab" and "Focus
  previous tab" (VEN-C8).
- **Important failures:** Repeated toggle events do not oscillate the viewer.
  Workspace loss, empty or maximum-size catalogs, long labels, resize, scale,
  focus loss, and tiny surfaces retain local dismissal and clipped, scrollable
  presentation. While open, Shortcuts captures ordinary keyboard, pointer,
  IME, clipboard, link, and workspace actions. Four shortcuts bypass it.
  The configured InputLock toggle works in either lock state. Alt+Shift+D
  (Detach), Command+Q on macOS, and Alt+Shift+N (New Window)
  remain available in an unlocked window when their bindings are admitted.
  Popup overrides still apply when Venus resolves those bindings.
- **Owner:** Venus owns viewer state, fixed native binding descriptors, scene,
  rendering, input precedence, and AccessKit projection. Eon owns the
  accepted input-lock toggle, fixed-key release set, and enabled popup
  catalog and its key resolution.
  It must reserve Alt+Slash, Alt+0 through Alt+9, and Alt+H, Alt+J, Alt+K and
  Alt+L before full-product delivery.
- **Consumes:** Canonical EONW through the in-tree `eon-workspace-protocol`
  0.1.0.
- **Boundary:** No Orbit Session, Eon configuration parsing, child-application
  shortcuts, action execution from rows, search, filtering, rebinding,
  tutorial, telemetry, persistence, momentary timer, second renderer,
  dependency or framework beyond the accepted Rune host, or platform-support
  expansion.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `shortcut_viewer_uses_live_rows_and_captures_its_local_sequence`,
    `shortcut_viewer_clamps_scroll_and_keeps_fixed_dismissal_space`, and
    `shortcut_viewer_replaces_terminal_tree_with_a_focused_dialog` in the
    workspace suite; dogfood checklist item 5.
  - **Override evidence (`eon-igae.10`):**
    `configured_popups_take_fixed_bindings_except_reserved_keys`; isolated
    dogfood of `/nix/store/pjkdvlw5f4mlbrvrfz313515cg86j2c7-eon-0.1.1` on x86_64
    Linux, on a private headless Sway (1280x720), with a
    Files popup configured on Alt+Shift+N: the key opened and hid the popup
    without a second window, and Alt+/ listed `Open new Eon window (overridden
    by Files)`.
  - **Focus keys (`eon-0gllz`):**
    `configured_popups_take_fixed_bindings_except_reserved_keys` keeps Alt+K
    on focus under a popup entry bound to it; proof record in the bead.
  - **Detach row (`eon-prove-close-and-detach-batch-bf8t`):** isolated
    installed dogfood (edge `22915af5dca41f87e706ad548c0506f79c17648f`,
    installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`, private headless
    Sway, 1280x720): the viewer listed `Alt+Shift+D` `Detach: close the
    window, keep terminals running` under Host.
  - **Sidebar rows (`eon-agent-sidebar-yx8.13`):** the installed dogfood
    recorded under VEN-C30: the viewer listed `Alt+Shift+H` `Show or hide the
    agent sidebar` under Host. F6 read `Cycle terminal, agent sidebar, tabs,
    and panes`, and Up and Down read `Previous pane or agent row while panes
    or the sidebar are focused` and `Next pane or agent row while panes or
    the sidebar are focused`.
  - **Attention-key rows (`eon-agent-sidebar-yx8.8`):** the installed dogfood
    recorded under VEN-C30: the viewer listed `Alt+G` `Jump to the next agent
    needing attention` and `Alt+Shift+G` `Jump to the previous agent needing
    attention` under Navigate, also with `sidebar` `Off`.
  - **Tab-cycling rows (`eon-ctrl-tab-next-tab-q6vj`):** the installed
    dogfood recorded under VEN-C8: the viewer listed `Ctrl+Tab` `Focus next
    tab` and `Ctrl+Shift+Tab` `Focus previous tab` under Navigate.
  - **Quit row (`eon-7cf0y.3`):** `quit_key_lists_hints_and_yields_to_a_popup`
    (the row, the hint tier, the popup override and no row without a
    running-windows summary) and the installed check recorded under EON-C8:
    the viewer listed `Alt+Shift+Q` `Quit: close the window, stop its
    terminals` under Host, and "(overridden by Monitor)" while a popup took
    the key.
  - **Outside-press dismissal (`eon-gl1xo`):**
    `shortcut_viewer_closes_on_a_press_outside_and_captures_its_release` in the
    workspace suite (release capture, which no terminal output can show, since
    Venus drops a release whose press it never recorded), and
    `a_press_outside_the_shortcut_viewer_closes_it_and_reaches_nothing`, run on
    a private headless Sway (left, middle and right presses inside keep the
    viewer, outside close it with only the terminal's focus-in sent and no
    workspace action, and the same clicks with the viewer closed do reach the
    terminal). Isolated dogfood of
    `/nix/store/qvhwx6r7nk6h6rq17493585pk3gpw46v-eon-0.1.15` on x86_64 Linux,
    built from tree `87cec8df67eba8726a582c492cff8200b80dc0ee` before the rebase
    that landed, on a private headless Sway (1600x900), with p1 running a probe
    that turns on SGR mouse reporting and
    echoes its input: each outside left, middle and right click closed the
    viewer and `eon pane read p1` was unchanged; with p1 focused, a key after
    an outside click reached p1; a click with the viewer closed echoed
    `^[[<0;120;21M^[[<0;120;21m`.
- **Open proof:** Pending re-proof in this repository: AT-SPI dialog traversal
  and tiny-surface clipping.
  Re-proof of VEN-C20 on the beta candidate is pending under eon-igae.7.5;
  later keymap amendments retain their own approval and proof.

## VEN-C21 — Native Eon Bar session header

- **Status:** Partially proved; the pre-Bend baseline is candidate evidence.
  Amended on 2026-11-06 (approved by Lucca, "B", relayed by eon-overseer) by `eon-e3a1z.1`: the version label moves to the bottom hints bar's right
  end.
  Amended on 2026-11-06 (approved by Lucca, "lets do it", relayed by eon-overseer) by `eon-e3a1z.2`: the clock moves to the bottom hints bar's left end.
  Amended on 2026-11-06 (approved by Lucca, "no outline for the clock", relayed by eon-overseer) by `eon-e3a1z.3`: the clock is plain text in the version label's colour.
  Amended on 2026-11-06 (eon-overseer's decision, under Lucca's "your decision") by `eon-e3a1z.3`:
  the clock's inset mirrors the version's.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S1): session IDs `sN` and the `sessions` popup entry.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): the heading and label say session, and the label's
  accessible name, needs-input suffix and tooltip quote the session strings.
  Amended on 2026-11-09 (approved by Lucca (delegated: 'auto-decide')) by `eon-whjhd`: title tabs sit one card gap below the pills.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-7cf0y.6`: the icon opens the Window menu; proved with an isolated
  installed x86_64 Linux Wayland candidate on 2026-11-07.
  Amended on 2026-11-11 (Lucca approved interface-font readings and quiet filled capsules ("ok"), and plain `?` ("ok, but im not so sure") on 2026-11-10) by `eon-wuau8.2`. The shared critical/pace red is slightly brighter to
  preserve 4.5:1 contrast on the capsule fill, approved by eon-overseer under
  Lucca's standing delegation on 2026-11-11.
  Amended on 2026-11-11 (approved by Lucca on 2026-11-10 (selection, accents and labels), with zoom and contrast decisions relayed by eon-overseer under Lucca's auto-decide mandate on 2026-11-11) by `eon-wuau8.3`: Presentation.
  Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation on 2026-11-14) by `eon-sidebar-app-icons-y99b7.10`: Background's round-dot pulse shares the
  attention-motion guard and update budget; colour adaptation precedes pulse
  opacity and stale dimming.
  Amended on 2026-11-14 (both sentence replacements approved by eon-overseer under Lucca's standing delegation (2026-11-13: "auto-decide. i only decide major stuff"), following Lucca's option C choice relayed by eon-desk on 2026-11-14) by `eon-wuau8.9`: neutral outlines and right-aligned level dots, with a red outline only at Critical; icons stay left-aligned and values align before the reserved dot space. It landed in `701af557`. Its installed
  appearance is unproved: `eon-wuau8.9` reports 1x and 2x captures but records
  no package for render source `a967a13555383e110b3a1fc7c78ae3a6065d63b1`.
  Amended on 2026-11-26 (approved by eon-desk) by `eon-u788h`:
  the session label is read-only with passive hover. It landed in `9368a6d3`.
  `eon-u788h` reports a 1280×800 installed x86_64 Linux capture and pointer
  observation of tree `18f83d57539a1d7bf7070e1d9cb353f425d38e06`. It records no
  package, so installed behavior is unproved. The Venus tests cover its static
  AccessKit node and keyboard traversal.
  Amended on 2026-12-01 (approved by eon-desk, item 13) by `eon-28737`: quota and system reading ownership.
  Amended on 2026-12-01 (approved by eon-desk, item 4) by `eon-grp8v`: beta re-proof bead and host-label condition.
  Amended on 2026-12-09 (approved by Lucca) by `eon-t9ka2`: one shared icon box and gap for every bar chip (replacing the `eon-wuau8.9` value alignment).
  Amended on 2026-12-18 (approved by eon-desk) by `eon-h8i4k`: green quota pace dot when on pace to last until reset.
  Amended on 2026-12-18 (approved by eon-desk) by `eon-mp94i`: one continuous green-to-red quota pace scale replacing the green and gray split.
  Amended on 2026-12-22 (approved by eon-desk) by `eon-727sl`: blue dot for a day-long or longer
  quota window that will leave 25% or more unused, and a hollow ring while it is too early to judge.
- **Consumer:** One person using a Venus surface controlled by a full Eon
  workspace.
- **Trigger:** The person points at, focuses, or activates the session header;
  hovers the session label or uses the Eon icon, New tab, Keyboard shortcuts,
  or active-tab Close;
  scrolls the tab region; or left-presses its empty drag region.
- **Result:** The existing session tab strip remains one row at its existing
  height. Tabs keep their filled pills. Tab pills and the quota, CPU, RAM and disk widgets share
  one height and centre line, starting half the card title height below the window's top edge; the
  allocated card areas start below them so that the tops of the card title tabs (VEN-C18) sit one
  card gap (VEN-C8) below the pills. The widgets draw filled capsules in the
  unselected-tab fill, with a neutral outline and a right-aligned level dot
  for judged readings. Only Critical turns the outline red. Quota that is too early
  to judge has a neutral hollow ring in the dot's place. Other unjudged quota has
  no dot but keeps its reserved space. A judged quota dot is blue when a window of
  a day or longer would leave 25% or more unused at reset. Otherwise it follows one continuous
  scale: deep green when the quota would last until reset with at least 10% of
  the window to spare, lighter green when it is exactly on pace, yellow when it
  would run out 5% of the window early, then orange and red as the shortfall
  grows. An exhausted quota keeps at least the yellow dot.
  CPU, RAM and disk percentages
  use the interface font in fixed slots sized for the widest percentage. Every
  chip's icon sits in one shared icon box, and its value starts one icon gap
  after that box, so the icon-to-value gap is the same on every chip. The slots
  keep their width as the readings change. The clock and the
  version label remain plain text in one colour. Keyboard shortcuts is a bare
  `?`, with the same hover and pressed treatment as New tab and Close.
  New tab, Keyboard shortcuts and Close centre on the same line. The Eon icon, when Eon supplies one,
  leads the bar before the session label and tabs, two logical pixels shorter than the tab pills
  and centred on them. With a running-windows summary it opens the Window menu
  (eon-7cf0y.6; PRESENTATION.md), through pointer, keyboard or accessible
  activation, with the header controls' hover, pressed and focus feedback. It keeps its slot while tabs overflow and scroll beside it.
  Quota chips and the session label yield before the icon. It hides only at
  the existing tiny-width minimum where the icon, one tab's minimum and
  trailing controls cannot fit. Tab scroll, quota and reading values, and
  the windows reported by a quota read do not hide it. Its centre lies as far from
  the window's left edge as the bar's centre line lies below the window's top, and what follows
  the icon starts as far after it as it lies from the window's left edge. Close's glyph ink lies
  as far from the window's right edge as from its top while that keeps every ink pixel inside
  Close's rectangle; otherwise its ink is centred on Close's glyph position, moved only as far as
  keeps it inside the rectangle. Hover and accessibility rectangles follow the drawn order: the
  icon has a Window menu target while actionable, Shortcuts' rectangle may
  reach back over the blank gap after the final status item, and Close's
  reaches the window's right edge. Width fitting keeps its order after the icon, and the blank
  drag region keeps its minimum. Scrollable tabs keep the leading space and retain their labels,
  overflow, reveal, selection, hover path, stable identity, and accessibility.
  New tab follows the rightmost tab when tabs fit and stays at the tab-region
  edge during overflow. Keyboard shortcuts, which always show,
  and active-tab Close remain trailing controls. The version label sits at the right
  end of the bottom shortcut hints and the clock at their left end, not in the header
  (EON-C32).
  Close tab is available on the final tab and goes through the same
  VEN-C8 final-close prompt as Alt+Shift+W. The buttons use the existing CreateTab and exact-active-tab CloseTab
  EONW actions and the existing local VEN-C20 viewer. Their tooltips and
  accessible names are
  `New tab — Alt+Shift+T`, `Keyboard shortcuts — Alt+/`, and
  `Close tab — Alt+Shift+W`. A button whose key a current Eon popup takes
  under VEN-C20 drops the chord from its tooltip and accessible name
  (`New tab`, `Close tab`). While locked (VEN-C8), each of these three
  controls uses only its action name, including `Keyboard shortcuts`.
  A bounded empty region between New tab and the
  trailing controls starts compositor-owned window movement only from its
  immediate left press.
  The accessibility tree orders the Window menu while it shows, the
  session label while it shows, tabs, New tab, optional quota, input-lock
  status while it shows, Shortcuts, then Close tab.
  It yields before tabs or controls when width contracts. Tab and Shift+Tab
  traverse focused header controls; Enter and Space activate them. Hover,
  pressed, and focus states remain distinct, and focus includes an outline.
- **Session label (EON-C33):** While the snapshot lists two or more
  sessions, or its one session has a name, a label sits at the bar's left
  inset on the tabs' centre line, and the tab region starts one tab gap after
  it. It reads the shown session's name, or its `sN` when unnamed, then
  ` N/M` when M ≥ 2, where N is its 1-based position in window order and M
  the count. The name is fitted to a tab's widest text, and ` N/M` stays
  whole. It draws as a read-only filled capsule with primary text and no button
  outline. Hover shows the configured `sessions` entry's label and available
  shortcut, for example `Sessions — Alt+Shift+S`. With the shortcut unbound or
  input locked, hover shows the entry's label alone. With the entry disabled,
  there is no tooltip. The AccessKit node is static text with the scene's
  rectangle and the existing accessible name, such as `Session NAME, N of M`.
  The label has no Click or Focus actions and is skipped by Tab and Shift+Tab.
  While another session's `attention` is needs input, the needs-input badge (◆)
  sits at the label's corner as on a tab, also while the agent sidebar is
  visible, without moving the label or the tabs, and the accessible name ends
  with `, another session needs input`; a change only to another
  session's attention repaints the bar and disturbs nothing else. Quota
  chips yield before it, and it is dropped rather than shrink the tabs below
  their one-pill minimum. With one unnamed session the bar is unchanged.
- **Attention badges (EON-C31):** These rules apply while the agent sidebar is
  not visible (`Closed`, `Off`, or hidden for width):
  - every tab whose rollup is needs input, error, finished, working or
    background shows a corner badge (◆, ✕, ✓, braille dots, or three round
    dots), the active tab included. A stale tab's badge is dimmed;
  - the working badge's dots step through ⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏, repainting at no more
    than 10 Hz under AP-PERF-001, and only the badge. On a software (CPU)
    graphics adapter, or when Eon passes `--animate-working-badge false`, it
    is the still frame ⠋ and never repaints to animate;
  - the Background badge uses three round dots with the staggered pulse described
    in [Agents sidebar](PRESENTATION.md#agents-sidebar). It shares Working's
    at-most-10Hz badge-only update budget and stays static on a CPU adapter or
    when `--animate-working-badge false` is passed. Its accessible state remains
    `waiting on background work`.
  - the badge changes neither the tab's width nor its label text;
  - with tab overflow, the scroll edge shows the most urgent hidden badge;
  - a tab's accessible name appends its state, for example
    `Tab 3 of 5  /home/me/site, needs input`;
  - clicking a badged tab behaves like any tab click.
- **Quota placement:** The optional quota chip sits toward Shortcuts in the
  slot New tab vacates so the blank drag region stays continuous.
- **Input-lock status:** While the EON-C10 snapshot reports input lock,
  the bar presents a noninteractive status immediately to the left of
  Shortcuts where both can fit. The status is named in the accessibility
  tree. Its rectangle neither becomes a drag target nor covers a control.
- **Important failures:** Buttons, tab gaps, pane chrome, terminal content,
  popup content, tooltips, and the shortcut viewer never become drag targets.
  Narrow surfaces preserve an active-tab region and all visible controls without
  overlap. A failed native drag is consumed without workspace action, terminal
  input, crash, or state mutation. Existing stale-presentation and stable-target
  gates continue to reject obsolete actions.
- **Owner:** Venus Scene owns Eon Bar geometry and hit identity. Venus paints
  the bar in the Rune-hosted frame and owns input policy, local viewer state
  and semantic action routing. Rune projects the presented bar controls into
  the native AccessKit tree using their Venus-owned geometry and identities.
  Eon owns session topology and action policy. The Rune host and compositor
  carry out native window movement.
- **Consumes:** VEN-C8, VEN-C20, canonical EONW and Orbit presentation through
  the in-tree protocol crates, and the accepted exact-pinned Rune host over
  the workspace's patched winit. CRATES.md records exact accepted dependency
  identities.
- **Boundary:** The bar reads EON-C27 quota facts and failure state from
  Runtime snapshots and uses Runtime's resolved EON-C32 widget settings.
  Runtime owns configuration and quota polling. Venus samples the native
  system readings EON-C32 defines, including GPU readings, and presents them
  with those settings.
  No second row, Nova compatibility, inactive-tab close, protocol change,
  dependency or framework beyond the accepted Rune host, native-decoration
  policy, platform-support expansion, or other status data.
  The bar also uses the EON-C31 tab attention marker and the EON-C33 session
  label and its badge from the snapshot Venus already polls, the
  `--animate-working-badge` launch argument, and the EON-C10 input-lock state
  and toggle chord for the status and shortcut labels.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Window menu (`eon-7cf0y.6`):**
    `eon_icon_opens_window_controls_without_hints_or_sidebar`,
    `window_menu_projects_summary_and_clips_actions_to_its_scroll_area`,
    `window_menu_navigation_keeps_peer_identity_and_rejects_ended_targets`,
    `peer_quit_keeps_id_and_count_apart_from_a_long_name`,
    `window_menu_pointer_waits_for_matching_release_and_hover_never_scrolls`,
    `window_menu_application_routes_input_and_lifecycle`, and the isolated
    installed pointer, keyboard, AT-SPI, Quit and Detach observation of
    `/nix/store/ip5jlsns19k3awxkwdbbkbyb58ks31mr-eon-0.1.21`, built from tree
    `b187f2273f0801bc212c8a5a02716488c6eebf3c` before the last review fixes,
    recorded on the bead, x86_64 Linux Wayland, 2026-11-07.
  - **Environment:** Automated and installed.
  - **Evidence:** `eon_bar_controls_reuse_existing_actions_and_local_viewer`,
    `eon_bar_keeps_tabs_controls_and_drag_hits_disjoint_under_pressure`,
    `eon_bar_buttons_share_scene_bounds_and_separate_focus_from_activation`,
    and `workspace_accessibility_order_matches_tabs_then_one_expanded_pane` in
    the workspace suite; dogfood checklist items 3 and 6.
  - **Override evidence (`eon-igae.10`):**
    `eon_bar_buttons_share_scene_bounds_and_separate_focus_from_activation`; the
    installed observation is pending.
  - **Filled widgets and interface readings (`eon-wuau8.2`):** headless checks
    `eon_bar_widgets_fill_the_same_capsule_as_idle_tabs`,
    `bar_surfaces_keep_distinct_session_hover_press_and_mint_focus`,
    `reading_slots_keep_the_widest_interface_value_without_moving_neighbours`,
    `readings_reserve_interface_percentage_widths` (renamed from
    `readings_keep_bundled_symbol_attrs_and_interface_percentage_widths`) and
    `quota_pace_gradient_is_ordered_readable_and_colors_only_judged_windows`.
    `shortcuts_glyph_centres_its_ink_in_the_slot` retains the ink-centering
    check formerly named `round_shortcuts_glyph_centres_its_ink_on_the_circle`.
    Commands, environment and staged revision are in the bead's proof record;
    installed visual acceptance awaits Lucca's live look after landing.
  - **Equal chip icon-to-text gap (`eon-t9ka2`):** headless check
    `bar_chips_keep_equal_icon_to_text_gap_across_kinds_and_sizes` (shared icon
    box, exact pen-start gap, clipped visible ink, zero icon clipping, and
    bundled symbol face).
  - **Eon icon, round Keyboard shortcuts and trailing order (`eon-369s`):**
    added checks `eon_icon_loads_only_bounded_square_rgba_images`,
    `eon_icon_rasterizes_in_its_own_colours_at_the_requested_pixels`,
    `eon_icon_leads_the_bar_and_survives_tab_overflow`,
    `shortcuts_version_and_close_end_the_bar_one_edge_from_the_corner` and
    `round_shortcuts_glyph_centres_its_ink_on_the_circle`;
    `version_label_uses_only_spare_space_and_has_no_actions`,
    `local_clock_yields_first_and_has_no_actions`,
    `readings_yield_after_the_clock_and_have_no_actions` and
    `eon_orders_and_omits_bar_items` updated to the new order; the isolated
    installed x86_64 Linux observation of
    `/nix/store/md46ngv8x41a05i964brb2mkdmj5v4mg-eon-0.1.14`, built from tree
    `370b0f65e982183098d5a1ff933763b294f87764`, recorded in `eon-369s`.
  - **Logo room per reported window (`eon-nfrbn`):** added checks
    `a_full_bar_with_room_shows_the_icon` and
    `quota_windows_keep_their_room_until_the_next_read` (renamed from
    `scoped_windows_keep_their_room_until_the_next_read`);
    `live_items_never_show_or_hide_the_icon_or_move_the_tabs` and
    `quota_facts_and_windows_appearing_may_hide_the_icon_once` updated; the
    isolated installed x86_64 Linux observation of
    `/nix/store/5hqa3v4wj0hdl8pg44n90fbw3ahih4v2-eon-0.1.15`, built from tree
    `81863abf9841499aaae6f898af9a7c9f14a8d43a` before the rebase that landed,
    recorded in `eon-nfrbn`. The approved
    Window menu amendment retires this reserved-window hiding rule, its
    reservation-only memory and its dedicated test; menu-priority proof is above.
  - **Version in the hints bar (`eon-e3a1z.1`):** added checks
    `footer_centres_full_name_keycaps_and_keeps_the_version_clear`,
    `hint_keycap_hover_hits_its_group` and
    `hint_popup_sits_above_its_keycap_inside_the_window`;
    `shortcuts_and_close_end_the_bar_one_edge_from_the_corner` (renamed from
    `shortcuts_version_and_close_end_the_bar_one_edge_from_the_corner`) and
    `version_label_sits_after_the_hints_and_has_no_actions` (renamed from
    `version_label_uses_only_spare_space_and_has_no_actions`) updated, with
    `eon_icon_leads_the_bar_and_survives_tab_overflow`,
    `local_clock_yields_first_and_has_no_actions`,
    `readings_yield_after_the_clock_and_have_no_actions` and
    `eon_orders_and_omits_bar_items`; the isolated installed x86_64 Linux
    observation of `/nix/store/il5kajf68lamb4cd6d6ydw7c38z8qwh0-eon-0.1.18`,
    built from tree `5cfd8deffbae329f0af4324dc3629a4e01cfb800` before a
    test-only fix, recorded in `eon-e3a1z.1`.
  - **Clock in the hints bar (`eon-e3a1z.2`):**
    `footer_centres_full_name_keycaps_and_keeps_the_version_clear` extended to
    the clock and the four widths; `local_clock_leads_the_bottom_bar_and_has_no_actions`
    (renamed from `local_clock_yields_first_and_has_no_actions`) and
    `readings_yield_disk_first_and_have_no_actions` (renamed from
    `readings_yield_after_the_clock_and_have_no_actions`) updated, with
    `local_clock_names_minute_date_and_offset` and
    `eon_orders_and_omits_bar_items`; the isolated installed x86_64 Linux
    observation of `/nix/store/fj5xwc6pvxibhm2zx6v8jrniqyy9a432-eon-0.1.18`,
    built from tree `0187a74ab07adc6431f105efff7f8dc0542c0501` before the review
    fixes, recorded in `eon-e3a1z.2`.
  - **Plain clock and title-less popup (`eon-e3a1z.3`):**
    `hint_popup_sits_above_its_keycap_inside_the_window` updated to the
    title-less popup at 1280, 800, 400 and 330 pixels;
    `footer_centres_full_name_keycaps_and_keeps_the_version_clear` checks the
    clock's mirrored inset and row, and
    `local_clock_leads_the_bottom_bar_and_has_no_actions` its text-wide rect;
    the clock and version share one draw call; the isolated
    installed x86_64 Linux observation of
    `/nix/store/x677z0m4mpz31mg6ii8g6m7f36jda389-eon-0.1.18`, recorded in
    `eon-e3a1z.3`.
  - **Keys popup in sections (`eon-e3a1z.4`):**
    `hint_popup_sits_above_its_keycap_inside_the_window` rewritten for the
    Actions and Popups columns: eight lines at 1280, 800, 400 and 330 pixels
    wide, and wrapped columns ending in `Alt+/ lists all` at 330x200; added
    checks `hint_popup_sections_wrap_into_columns`,
    `hint_popup_keeps_the_pointer_and_shows_a_row_in_full_above` and
    `hint_popup_full_text_counts_every_wrapped_line`; `eon-e3a1z.4`
    reports isolated installed captures but records no package, so the
    installed appearance is unproved.
  - **Workspace label (`eon-workspace-switching-shn4.7`):** added checks
    `workspace_label_leads_the_tabs_and_opens_the_picker`,
    `eon_bar_controls_reuse_existing_actions_and_local_viewer` and
    `quota_refresh_and_workspace_failures_preserve_structure`. Installed
    (`eon-workspace-switching-shn4.9`, with the build and environment recorded
    under VEN-C8):
    - One unnamed workspace showed no label.
    - The label read `notes 2/2`, `build 3/3`, `main 1/4`, `w2 2/2` for an
      unnamed workspace, and plain `main` for one named workspace.
    - Hovering it showed `Workspaces — Alt+Shift+S`, and a click opened the
      picker.
    - While a hidden workspace needed input, a ◆ badge sat on the label's
      corner with the sidebar open, and the label and tabs kept their places.
      It cleared once Alt+G showed that workspace.
    - The accessible name was not read.
  - **Final-tab close (`eon-prove-close-and-detach-batch-bf8t`):** isolated
    installed dogfood (edge `22915af5dca41f87e706ad548c0506f79c17648f`,
    installed `eon` profile
    `/nix/store/gfg385rm8mvdv6cfxqxnmc0bn033w7hv-eon-0.1.1`, private headless
    Sway, 1280x720): Close tab (`×`, tooltip `Close tab — Alt+Shift+W`) on
    the only tab showed the final-close prompt; Escape kept the tab and Enter
    ended the window.
  - **Attention badges (`eon-agent-sidebar-yx8.2`):** automated proof in
    `attention_badges_mark_tab_corners_without_moving_tabs`,
    `only_badges_wholly_inside_the_tab_viewport_are_drawn`,
    `spinner_phases_rewrite_only_alpha_in_place`,
    `spinner_turns_at_most_five_times_a_second_and_only_while_shown`, and the
    AccessKit label in
    `workspace_accessibility_order_matches_tabs_then_one_expanded_pane`;
    isolated installed dogfood (edge `08e52ca`, the candidate's `nix build`
    of `/nix/store/i0j3p4bds3na8hha9j2f5f1gc828ga2v-eon-0.1.1`, private
    headless Sway at 1280x720 and 320x480):
    - with the sidebar closed, the four badge states showed. A real Codex
      0.163 turn in a background tab badged it working, then finished.
    - at 320x480, each scroll edge showed the most urgent badge hidden past it.
    - two captures 300 ms apart differed only in the 10x10 spinner box.
    - with the sidebar open the badges were hidden, and they returned when it
      hid for width.
    - Venus CPU over 20 s with and without a spinner: 14 and 6 ticks of
      10 ms with Sway rendering on the Intel GPU; 738 and 51 with Sway
      compositing in software (pixman).
  - **Still badge on software adapters (`eon-agent-sidebar-yx8.15`):**
    automated proof in
    `software_adapters_draw_working_badges_still_and_never_tick`; isolated
    installed observation (tree `bf7c28b` on edge `2112ff3`, the candidate's
    `nix build` of `/nix/store/mf0ypf0qpdbm8bjdb9rx3p6i0s6xm17a-eon-0.1.1`,
    private headless Sway with the pixman renderer at 1280x720, sidebar
    closed, one tab reporting working). Venus ran on lavapipe (16 llvmpipe
    threads, no render-engine time on its render node). The tab showed the
    still ring, and ten captures 100 ms apart were identical. Venus CPU over
    20 s: 62 ticks of 10 ms with the working badge and 65 without, against
    545 and 605 with the spinner and 62 and 47 without on the pre-change
    installed build.
  - **Both adapters on the installed product (`eon-agent-sidebar-yx8.9`):**
    isolated installed observation (edge
    `c8c62cb63938b145b13cfa4fe161ea5689807652`, installed `eon` profile
    `/nix/store/m5mzxy8cikz3f6y7k0ldgf7qxmc64bji-eon-0.1.1`, private headless
    Sway 1.12 at 1280x720, sidebar closed, one tab reporting working). In
    both runs, ten captures were taken 100 ms apart.
    - Under the pixman renderer, Venus ran on lavapipe (16 llvmpipe threads,
      no render-engine time). The tab showed the still ring, and the captures
      were identical.
    - Under Sway's Vulkan renderer on the Intel GPU, Venus had no llvmpipe
      threads and render-engine time on `renderD129`. The spinner turned,
      giving 7 distinct frames, and Venus used 11 ticks of 10 ms over 20 s.
  - **Braille dots (`eon-spinner-braille-dots-hmg0`):** automated proof in
    `braille_phases_rewrite_only_alpha_in_place_and_light_their_dots`,
    `working_badges_draw_braille_dots_on_whole_pixels`,
    `working_badges_turn_only_on_hardware_adapters_with_animation_on`,
    `software_adapters_draw_working_badges_still_and_never_tick`,
    `spinner_turns_at_most_ten_times_a_second_and_only_while_shown` and
    `pane_frame_option_is_a_strict_single_boolean`. Isolated installed
    observation of this commit's tree on edge `5a86244`, the candidate's
    `nix build` of `/nix/store/csfx2il7xaf96dw03iyzbbryzsxx7rk1-eon-0.1.5`,
    private headless Sway 1.12 with its Vulkan renderer on the Intel GPU at
    1600x900, one pane reporting working over OSC 7501. Venus had no llvmpipe
    threads and render-engine time on `renderD129`. Ten captures were taken
    about 140 ms apart.
    - With the default setting and the sidebar closed, the tab corner showed
      ⠋, then ⠹, as 2 px dots with 1 px gaps. The captures gave 7 distinct
      frames, and every difference lay within the badge's 5x8 dot grid. The
      sidebar's working row stepped likewise within its own 5x8 box. Venus
      CPU over 20 s: 32 ticks of 10 ms with the tab badge, 31 with the sidebar
      row, and 7 with no working terminal, at load average 1.9 to 2.5.
    - With `[workspace] animate_working_badge = false`, the badge stayed ⠋:
      the badge areas were identical in all captures, in the tabs and in the
      sidebar. Venus CPU over 20 s: 6 ticks with the tab badge, 7 with the
      sidebar row, and 6 with no working terminal, at load average 1.5 to
      1.7.
  - **Background badge (`eon-agent-background-work-yte0.3`):** automated
    proof in `background_badges_draw_three_still_dots_that_never_tick`,
    `working_badges_draw_braille_dots_on_whole_pixels` (the shared dot grid),
    `attention_badges_mark_tab_corners_without_moving_tabs` (the tab badge and
    its accessible name) and
    `agent_sidebar_rows_show_attention_in_tab_order_and_reveal_the_focused_row`
    (the row glyph and its accessible name). Isolated installed observation
    of this commit's tree on edge `8c42c73`, the candidate's `nix build` of
    `/nix/store/4pw8bqg1vrdafkr2mpa90mssmcdaqk9b-eon-0.1.6`, private headless
    Sway 1.12 with the pixman renderer at 1600x900 and
    `[workspace] animate_working_badge = false`. Tab 1 ran Claude Code
    2.1.303, which started a background `sleep 25` and ended its turn; tab 2
    held focus and a working Codex record. Captures every 2.3 s, each with the
    sidebar open and then closed:
    - while the sleep ran, tab 1's corner badge and its sidebar row showed
      three dots in a row in the working blue, beside tab 2's still ⠋. The
      row of three read apart from the ⠋ cluster at 1x and 2x;
    - when the sleep ended, tab 1 showed the still ⠋ while Claude Code
      reported the task, then ✓ in the tab badge and the row.
    The accessible names were not read.
  - **Current source checks:** Tests cover control hover, press, focus, read-only readings
    and session label, badge pulse geometry, and the software-adapter motion guard.
- **Open proof:** Pending re-proof in this repository: compositor window drag
  from the empty header region, narrow-width captures, and AT-SPI header order.
  Re-proof of VEN-C21 on the beta candidate is pending under `eon-igae.7.4.1`.
  It includes the host label only if `eon-remote-workspaces-52i4.3` lands first.

## VEN-C22 — Codex quota fact chip

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar](PRESENTATION.md#eon-bar); proof in `eon-monorepo-2oko.6`,
  `eon-7iml`, `eon-l8lt`, `eon-vn0nk`.
- **Reason:** The Codex chip is presentation over quota facts that EON-C27
  collects and canonical EONW carries.

## VEN-C23 — New Eon window shortcut

- **Status:** Partially proved; the pre-Bend Linux baseline is candidate
  evidence.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): it names
  Orbit's terminals and the new Eon window instead of Sessions and a workspace.
- **Consumer:** A Venus window supervised by full Eon on x86_64 Linux Wayland.
- **Trigger:** Physical Alt+Shift+N while unlocked (VEN-C8), including while
  Shortcuts is open, unless a current Eon popup takes that key under VEN-C20.
- **Result:** Venus runs the exact Eon executable supplied by its supervisor
  with `window new` on a worker thread. The action appears in native Shortcuts;
  the current terminal does not receive the key. Eon owns the new window,
  process, runtime identity, and terminals.
- **Important failures:** A missing executable, process launch failure, or
  nonzero command status produces a bounded local notice and leaves the current
  Venus window usable. The command receives fixed arguments without a shell or
  PATH lookup.
- **Owner:** Venus owns native key capture, help, command invocation, and local
  failure notice. Eon owns `EON_NEW_WINDOW_EXECUTABLE` and all window policy.
- **Consumes:** EON-C23 and canonical EONW; Orbit through canonical ORBF/ORBS
  remains the unchanged terminal owner.
- **Boundary:** This creates another Venus process and Eon window, not a
  second view of an Orbit terminal or a multi-window Venus event loop. The
  composed macOS product remains unproved.
- **Proof:** `795d735a8f61ef439c56d68e1cc4d3929af0dfcf`
  - **Qualification:** The evidence at
    `795d735a8f61ef439c56d68e1cc4d3929af0dfcf` predates the Bend Orbit import
    (`6818aee17b131b4156515c0cf3f0067020558b0f`). It is pre-Bend candidate
    evidence, not proof of the current component set. Later evidence below
    applies only to its named revision, platform, artifact and surface.
  - **Environment:** Automated and installed.
  - **Evidence:** `new_window_shortcut_invokes_the_supplied_eon_command`
    checks the binding and launch helper. Dispatch with Shortcuts open
    remains open automated proof. Installed evidence is in checklist item 10.
  - **Override evidence (`eon-igae.10`):**
    `configured_popups_take_fixed_bindings_except_reserved_keys`; isolated
    dogfood of `/nix/store/pjkdvlw5f4mlbrvrfz313515cg86j2c7-eon-0.1.1` on x86_64
    Linux, on a private headless Sway (1280x720), with a
    Files popup configured on Alt+Shift+N: the key opened and hid the popup
    without a second window, and Alt+/ listed `Open new Eon window (overridden
    by Files)`.
- **Open proof:** Re-proof of VEN-C23 on the beta candidate is pending under
  eon-igae.7.5 alongside EON-C23.

## VEN-C24 — Contextual bottom shortcut hints

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar and tabs](../../docs/USAGE.md#eon-bar-and-tabs); proof in
  `eon-monorepo-2oko.6`, `eon-igae.10`, `eon-agent-sidebar-yx8.13`,
  `eon-agent-sidebar-yx8.8`, `eon-ctrl-tab-next-tab-q6vj`, `eon-vn0nk`.
- **Reason:** The footer hints are presentation. Their bindings and popup
  precedence stay with the VEN-C20 viewer and dispatch.

## Rules

- Each contract uses one `## VEN-CN — Name` heading and the required fields
  `Status`, `Consumer`, `Trigger`, `Result`, `Important failures`, `Owner`,
  `Boundary`, and `Proof`.
- Add optional `Consumes` and `Open proof` fields when applicable; nest
  `Environment` and `Evidence` under `Proof`, and use nested bullets instead of
  prose table cells.
- Contract IDs are stable and repository-qualified. Never renumber or reuse an
  ID; mark an explicitly removed contract retired.
- Only behavior that meets the
  [contract criterion](../../docs/AGENT-RULES.md#contract-driven-method)
  belongs here: a wire or format, lifecycle, trust rule, ownership invariant,
  script or agent surface, or platform scope. Presentation is a feature, kept
  in its bead and the user documentation.
- Every implementation Bead names contracts it changes, proves, consumes,
  hardens, or preserves.
- Historical execution evidence belongs in Beads and Git, not this current-state
  index. User-visible chronology belongs in `CHANGELOG.md`.
- Later work touching a proved owner reruns its indexed checks and advances the
  proof revision or records the remaining gap.

## VEN-C25 — Native Eon version label

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar](PRESENTATION.md#eon-bar); proof in `eon-monorepo-2oko.6`,
  `eon-igae.3`, `eon-vn0nk`.
- **Reason:** The version label is presentation. The `--eon-version` launch
  argument is an internal interface documented in [Workspace
  mode](LAUNCH.md#workspace-mode).

## VEN-C26 — Claude quota beside Codex

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar](PRESENTATION.md#eon-bar); proof in `eon-monorepo-2oko.6`,
  `eon-claude-chip-split-u3ik`, `eon-claude-chip-position-iubd`, `eon-l8lt`,
  `eon-vn0nk`.
- **Reason:** The Claude chip, its splat, and the optional-reset and pace colour
  refinements it shared with the Codex chip are presentation over quota facts
  that EON-C27 collects.

## VEN-C27 — Local clock in the Eon Bar

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar](PRESENTATION.md#eon-bar); proof in `eon-igae.4`, `eon-igae.3`,
  `eon-vn0nk`.
- **Reason:** The clock is presentation. Its jiff dependency stays recorded in
  [Local time zone](CRATES.md#local-time-zone).

## VEN-C28 — CPU and memory use in the Eon Bar

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar](PRESENTATION.md#eon-bar); proof in `eon-cpu-widget-eon-bar-acxs`,
  `eon-igae.3`, `eon-igae.14.4`, `eon-icoh`, `eon-vn0nk`.
- **Reason:** The CPU and RAM labels are presentation. Their macOS libc
  dependency stays recorded in [macOS CPU and memory
  readings](CRATES.md#macos-cpu-and-memory-readings); the proof record keeps the
  2026-10-27 macOS amendment and its open proof.

## VEN-C29 — Eon Bar item order

- **Status:** Retired 2026-10-30 by Lucca: demoted to a feature; behavior in
  [Eon Bar](PRESENTATION.md#eon-bar); proof in `eon-igae.14.1`, `eon-vn0nk`.
- **Reason:** Item order is presentation. EON-C32 owns the setting, and the
  `--bar-item` / `--bar-empty` launch inputs are an internal interface documented in
  [Workspace mode](LAUNCH.md#workspace-mode).

## VEN-C30 — Agent sidebar

- **Status:** Partially proved: on x86_64 Linux Wayland every clause is proved
  except compositor blur through the card, which waits on the native backdrop
  re-proof of background blur ([Window background and
  decorations](PRESENTATION.md#window-background-and-decorations)), and the
  current row's focus-colour outline and inset keyboard-focus treatment
  (`eon-wuau8.4`), and pointer scrolling/overflow indication (`eon-r1scq`),
  and the Antigravity program mark (`eon-sidebar-app-icons-y99b7.13`), and the
  reserved icon slot, unknown-app monogram and generic agent glyph
  (`eon-sidebar-app-icons-y99b7.2`).
  Amended on 2026-11-11 (approved by Lucca, "ahhh i like it") by `eon-wuau8.4`: the current-row outline presentation. Its live
  acceptance follows landing.
  The bare translucent-row
  badges, contour fallback and font-sized row badges (`eon-0ntg1`) have
  scale-1 installed proof on x86_64 Linux Wayland; Lucca's live look is pending.
  Amended on 2026-11-23 (approved by Lucca, relayed by eon-lead) by `eon-ici95.1`: release of the next-attention shortcut.
  Lucca approved the sidebar contract on 2026-10-21 (draft 15 on
  `eon-agent-sidebar-yx8.1`, there under an earlier draft ID). `eon-agent-sidebar-yx8.3`
  implements visibility, layout and hiding for width, Alt+Shift+H, the
  sidebar's AccessKit region and the empty state;
  `eon-agent-sidebar-yx8.13` implements contents, row navigation, F6 and row
  accessibility; `eon-agent-sidebar-yx8.8` implements Alt+G and
  Alt+Shift+G; `eon-agent-sidebar-yx8.11` adds the name;
  `eon-agent-sidebar-yx8.9` proves the epic on the installed product.
  Amended on 2026-10-23 (approved by Lucca) by `eon-agent-sidebar-yx8.16`: adds the shown-popup marker.
  Amended on 2026-10-23 (approved by Lucca through eon-overseer) by `eon-popup-marker-always-52rk`: keeps the marker on every
  popup's row and lists popup rows first.
  Amended on 2026-10-23 (approved by Lucca through eon-overseer) by `eon-sidebar-you-are-here-3743`: replaces the header marker with
  the current row. After installed dogfood the same day, Lucca replaced its first tint with an outline.
  Amended on 2026-11-09 (approved by Lucca (delegated: 'auto-decide')) by `eon-whjhd`: Agents shares its tab clearance with the
  Stack tabs.
  Amended on 2026-11-10 (approved by Lucca (option 2, relayed through eon-overseer)) by `eon-x8d5x`: popup rows share pane-row fills
  and carry a larger popup marker at the right edge.
  Amended on 2026-11-10 (approved by eon-overseer under Lucca's standing rule) by `eon-5g0e5`: the
  Agents heading's Hide button and its keyboard stop.
  Amended on 2026-11-10 (approved plan v5, relayed by eon-overseer) by `eon-cq38r`: EONW v39; Hide sets the sidebar closed through `SetSidebar`.
  Amended on 2026-11-11 (approved by Lucca through eon-overseer) by `eon-wpbjz`: the popup marker became a thin rounded-square outline.
  Amended on 2026-11-11 (approved by Lucca on 2026-11-11 ("1 ok, do it")) by `eon-5bft1`:
  two overlapping rounded-square outlines. On 2026-11-12 eon-overseer
  approved reducing the marker stroke only when it would fill the squares.
  Amended on 2026-11-11 (approved by Lucca on 2026-11-10 (selection, accents and labels), with zoom and contrast decisions relayed by eon-overseer under Lucca's auto-decide mandate on 2026-11-11) by `eon-wuau8.3`: Presentation.
  Amended on 2026-11-12 (approved by eon-overseer under Lucca's standing delegation on 2026-11-12) by `eon-r1scq`: Pointer scrolling and its overflow thumb. Proof pending.
  Amended on 2026-11-12 (approved by eon-overseer under Lucca's standing delegation on 2026-11-12) by `eon-wuau8.7`: Attention badge backing presentation. Installed acceptance pending.
  Amended on 2026-11-12 (approved by Lucca through eon-overseer on 2026-11-12) by `eon-0ntg1`: no backing at any opacity, conditional glyph contour, and
  font-sized sidebar/inbox badges; tab/bar sizes and the popup marker stay
  unchanged. Scale-1 installed proof on x86_64 Linux ran
  `/nix/store/zd3v4bjj7wj64ji76s3kxjg75838f0pr-eon-0.1.24`, built from tree
  `e6d3c776938ab245bf1602d936fd61d552c6d9a6` before a review fix to the row dot
  size (`eon-0ntg1`);
  Lucca's live look remains pending.
  Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation on 2026-11-14) by `eon-sidebar-app-icons-y99b7.9`: sidebar/inbox badge and app-mark sizing and
  whole-row centring follow their shared presentation owner.
  Amended on 2026-11-14 (approved by eon-overseer under Lucca's delegation on 2026-11-14) by `eon-sidebar-app-icons-y99b7.10`: Background's round-dot pulse shares the
  attention-motion guard and update budget; colour adaptation precedes pulse
  opacity and stale dimming.
  Amended on 2026-11-21 (approved by the lead on 2026-11-21) by `eon-sidebar-app-icons-y99b7.12`: exact `app=antigravity` maps to Antigravity's one-colour icon
  tinted `#FFFFFF`/`#202124` for row-background contrast and the `Antigravity`
  fallback label (with already-landed `app=opencode` → `OpenCode` aligned in
  the contract text); installed proof pending.
  Amended on 2026-11-21 (approved by the lead on 2026-11-21 (Lucca: "why is the icon all white? boring", then "yeah" to the full-colour proposal)) by `eon-sidebar-app-icons-y99b7.13`: exact `app=antigravity` draws Google Antigravity's
  official full-colour icon, unaltered and untinted, in place of the one-colour
  mask; the label and the other programs' marks are unchanged; installed proof
  pending.
  Amended on 2026-11-23 (approved 2026-11-23 by eon-desk under Lucca's delegation) by `eon-sidebar-app-icons-y99b7.2`: every
  row reserves the shared square icon slot so row text lines up (popup rows
  keep both the left slot and right-edge popup marker without overlap); built-in
  marks stay exact and case-sensitive; any other `app` shows an uppercased
  first ASCII letter/digit monogram on a neutral rounded tile; a
  punctuation-only `app` or a record without `app` shows the generic agent
  glyph (Lucide `bot` mask); a terminal without records leaves the slot empty;
  monogram tile, letter and generic glyph follow the row's contrast-adapted
  and stale palette; installed proof pending.
  Amended on 2026-11-25 (approved 2026-11-25 by eon-desk under Lucca's delegation) by `eon-wih11`: a sidebar pane row's second line ends with the pane's tag, which
  alone shortens when the line does not fit, and its accessible name adds the
  whole tag; installed proof pending.
  Amended on 2026-12-17 (approved `eon-desk 2026-12-17 [contract-desk]` following Lucca's `"b"` pick of 2026-12-17, `EON-D3`) by `eon-0acni`: exact `app=codex`
  draws OpenAI's unaltered official full-colour Codex app icon
  (`codex-app-ga-logo.dfddfb85d7.png`), untinted and not dimmed when stale,
  keeping OpenAI Blossom on the Eon Bar quota chip only. Installed proof
  pending.
  Amended on 2026-12-25 (approved by eon-desk) by `eon-ejb2e`: a row activation closes a
  transient popup that covers the target, so none still covers it on success.
- **Consumer:** One person using a Venus window attached to a full Eon
  workspace. The sidebar itself needs `sidebar` other than `Off`. When
  admitted under VEN-C8 and VEN-C20, Alt+G and Alt+Shift+G work under `Off` too.
- **Trigger:**
  - Alt+Shift+H when admitted (VEN-C8, VEN-C20);
  - a new EONW snapshot;
  - the pointer, keyboard or AccessKit acts on the sidebar;
  - the window is resized.
- **Result:**
  - **Visibility.** The sidebar shows while the snapshot's `sidebar` is
    `Open`, on every tab of the window. When admitted, Alt+Shift+H sends
    `ToggleSidebar`, so
    one press always flips the choice between open and closed. That shows on
    screen unless the window is too narrow (see Layout). The Agents heading's
    Hide button (VEN-C18) sends `SetSidebar { open: false }`, and only while the
    snapshot's `sidebar` is `Open`; it shows only while the sidebar does. With
    keyboard focus in the sidebar, Tab and Shift+Tab move between its rows and
    Hide, Enter or Space activates Hide, and Up or Down returns to the rows.
    F6 skips a sidebar with no rows, so Hide has no keyboard stop there.
  - **Layout.**
    - A left sidebar 28 cells wide sits below the Eon Bar. The bar keeps its
      full width, its controls and its drag region.
    - Its card uses the border width and the pane cards' corner radius, with
      "Agents" in VEN-C18's shared framed-title tab, using the same component,
      chrome title metric and clearance as the Stack and popup tabs,
      without changing sidebar or list bounds. Behind rows, its fill, from its
      shared title contour down, takes the background of the terminal in the
      leftmost visible column at the terminal-background opacity ([Window
      background and
      decorations](PRESENTATION.md#window-background-and-decorations)), so it
      reads like the panes and compositor blur shows through it as through them.
      Keyboard-focused and hovered rows take an opaque highlight, equally for
      popup and pane rows. Without pane frames,
      where pane cards have no outline either, that column's background reaches
      across the sidebar's area.
    - It pushes the tab columns, so opening or closing it resizes the visible
      terminals once.
    - Venus hides it when the total remaining column area would drop below 80
      cells. This leaves `sidebar` unchanged, and VEN-C21's markers then show.
    - Above that threshold, individual columns may still drop below 40 cells,
      as VEN-C8 already allows when the window shrinks.
    - While the sidebar is hidden for width, the admitted Alt+Shift+H still toggles
      `sidebar`. The new value applies once the window is wide enough.
    - **VEN-C8 and VEN-C18 amendment.** While the sidebar is visible:
      - the side gaps and the 40-column CreateColumn check are measured from
        the content area to its right;
      - the first tab pill keeps its window-edge position, and its alignment
        with the first card is suspended;
      - VEN-C18's popup card area is that content area, so popups never cover
        the sidebar.
  - **Contents.**
    - It lists, in tab order, only tabs that have attention or an Agent popup.
    - Each such tab gets a header (`3  site`), followed by one row per
      terminal with attention.
    - A row shows:
      - the state glyph;
      - the app icon, in the shared square icon slot
        ([Agents sidebar](PRESENTATION.md#agents-sidebar)) that every row
        reserves so row text lines up (popup rows retain both this left slot
        and the right-edge popup marker without text overlap):
        - built-in marks (exact, case-sensitive `app` matching, with no aliases
          or process-name guessing): Venus maps `app=claude-code` to Claude
          Code's official standalone Clawd symbol, `app=codex` to OpenAI's
          unaltered official full-colour Codex app icon
          (`codex-app-ga-logo.dfddfb85d7.png`), `app=opencode` to OpenCode's
          official transparent mark (selecting the vendor's dark or light
          variant whose outer stroke contrasts more with the row's resolved
          background, including hover and keyboard-focus fills), and
          `app=antigravity` to Google Antigravity's official full-colour icon
          (`Icon`), unaltered. Claude Code, Codex, and Antigravity keep their
          supplied colours and transparency and are never tinted, while OpenCode
          alone selects its vendor dark or light variant by contrast. OpenAI
          Blossom stays on the Eon Bar quota chip only (`EON-D3`). Built-in
          marks are not dimmed when stale and scale proportionally inside the
          icon slot;
        - unknown apps and missing `app`: any other nonempty `app` shows a
          monogram—its first ASCII letter or digit, uppercased, drawn in the UI
          font centred on a neutral rounded tile filling the icon slot. An `app`
          with no ASCII letter or digit, or a record without `app`, shows the
          generic agent glyph (Lucide `bot` mask) in the icon slot. Tile,
          letter, and generic glyph follow the row's contrast-adapted and stale
          palette (fixed neutral tones, not hashed colours);
        - no record: a terminal without records (`status unavailable`) leaves
          the icon slot empty while keeping its horizontal reserve;
        - Eon Bar quota chips keep their account/provider marks
          ([Eon Bar](PRESENTATION.md#eon-bar)), including the Google quota chip;
      - one label: a pane's nonempty `pinned_name` takes precedence, including over
        an agent-reported name. This also applies to an attention inbox row whose
        pane belongs to the shown session. Without a pane pin, use the first
        nonempty of: the attention `name`, for `app=claude-code` only, which Claude
        Code sets to its session name or title; the record title; and the app's name
        (`Claude`, `Codex`, `OpenCode`, `Antigravity`, or any other `app`
        verbatim), else `agent`.
        Popup agents have no pane pin. An inbox row of another session retains the
        reported-name/title/app fallback because the queue carries no pane pin.
        Venus maps `app` to an icon and to whether its
        terminal title names the session; other programs' terminal titles,
        such as Codex's spinner title or a shell's command line, never lead a
        row. It never falls back to the tab's directory leaf, which the tab's
        header shows. A terminal without records and without a pin shows
        "status unavailable";
      - the age;
      - the source terminal, by the pane's `pN` identity as in pane headers
        and AccessKit (VEN-C8), or, for a popup, its catalog label such as
        "Agent popup", because the spec says shown status should name its
        source terminal;
      - a pane's `tag` (EONW admits only nonempty, trimmed plain text), as
        plain text, last on the line after the age, source terminal, "+N"
        and "status stale". When the line does not fit, only the tag shortens
        with "…"; the items before it stay whole, and a tag with no room for
        "…" is left out. Popup rows and attention inbox rows show no tag.
    - A stale record is dimmed and labelled "status stale".
    - A needs-input row adds one plain-text, truncated `msg` line.
    - Other records of a terminal fold into "+N".
    - Rows never reorder by priority.
    - Within a tab, a row whose source terminal is a popup comes first; pane
      rows follow in pane order.
    - **Popup marker.** In the shown session, a row whose source terminal is a
      popup always shows two thin overlapping rounded-square outlines at the row's right edge,
      inside its padding and vertically centered across the row, larger than
      the label text. In both the sidebar and attention inbox, every text line stops
      before the marker, and the accessible label adds "popup". The marker
      uses the popup cards' neutral stroke width (`border_width`), reduced
      only when it would fill the smaller squares. Corners are proportional
      to each square's size; interiors stay hollow, and the front square
      hides the rear square's overlapping stroke. It
      takes the title color, dimmed with a stale record; resting row text and
      marks adapt for contrast against the terminal background. Popup and pane rows
      use the same surfaces in resting, hover, current and keyboard-focus states;
      keyboard focus outlines the row (`eon-wuau8.4`). Tab headers
      carry no marker.
    - **Current row.** The row whose source terminal is the active tab's
      focused terminal (its shown popup, else its selected pane) takes a
      one-physical-pixel outline in the configured focus colour, adapted only
      as needed for 3:1 against the sidebar background. Current selection adds
      no fill. Hover or keyboard focus fills any row with the dark highlight
      role, adapted only as needed for 1.5:1 against the background. The current
      outline keeps its colour over that fill. Keyboard focus adds a mint
      one-physical-pixel outline, inset one pixel on a current row so both
      remain visible, adjusted only as needed for 3:1 against the row fill.
      Current text starts in the primary role and retains 4.5:1, including
      stale text. Attention badges draw directly on their surface, with no
      backing shape at any
      opacity. Each glyph colour, before pulse opacity and stale dimming, adapts
      only as needed
      for 3:1 against its opaque surface. On a translucent row, it adapts
      against both the card colour composited at the configured background
      opacity over black and the same card colour composited over white. Only
      when no single glyph colour can reach 3:1 against both surfaces does
      the glyph retain its source state or configured focus colour and
      receive a thin outline following its own shape. The outline is black or
      white, whichever contrasts more with the glyph, reaching at least 3:1
      against the glyph before pulse opacity and stale dimming. It is about one
      physical pixel
      wide, reduced only as needed to fit small glyphs without closing their
      gaps; no filled backing is drawn. Stale glyphs and their outlines
      apply the intentional 0.45 dimming multiplier after pulse opacity and may
      read below 3:1. Pulse opacity may also lower instantaneous contrast.
      Sidebar and
      inbox row badge and app-mark boxes use the shared sizing and whole-row
      centring in [Agents sidebar](PRESENTATION.md#agents-sidebar). Rows
      have no mint pressed flash. Rows in other tabs never take the current
      outline. Its accessible label adds "current" (`eon-wuau8.4`, approved by
      Lucca on 2026-11-11: "ahhh i like it").
  - **Navigation.**
    - **Pointer scrolling.** Vertical mouse-wheel and touchpad input over the
      visible Agents sidebar card scrolls its rows using the attention inbox's
      delta policy: three cell heights per logical wheel step and direct
      fractional pixel movement, without synthetic momentum. Input over the card
      is consumed even at either end. The offset is clamped to the content and
      viewport and survives redraws and attention refreshes. When rows are added
      or removed, a viewport at the start stays at the start; otherwise a
      surviving visible row retains its position where clamping permits.
      Pointer scrolling changes neither keyboard focus nor the active
      terminal. Keyboard navigation continues to reveal its focused row; ordinary
      redraws do not undo a pointer scroll. Row activation uses the presented,
      scrolled and clipped row geometry. A scroll thumb shows only while rows
      overflow; its size and position reflect the viewport and offset, and it
      disappears when all rows fit.
    - Activating a row sends `FocusAttention`. A pointer activation leaves
      keyboard focus on the terminal. A focused row activated by keyboard
      keeps focus while the jump is pending and on rejection while the row
      remains. On success, keyboard focus moves to the target terminal.
      VEN-C18 governs the fallback when no terminal attaches.
      A row activation closes a transient popup that covers the target, which
      stops that popup's terminal (EON-C31). It stops no other terminal.
    - While unlocked (VEN-C8), F6 cycles Terminal → Sidebar → Tabs → Panes,
      and skips Sidebar while it
      is not visible or has no rows, since the empty state holds no focus
      target. This amends the F6 order in VEN-C18 and
      `venus/docs/INTERACTION.md`, and the F6 label in
      `venus/src/application/shortcuts.rs`.
    - Arrows traverse rows, Enter activates and Esc returns focus to the
      terminal.
    - **Focus rule.** Alt+Shift+H never takes focus into the sidebar. If
      the focused row is removed, or the sidebar closes or hides for width
      while it holds focus, focus returns to the terminal (VEN-C18).
    - When admitted (VEN-C8, VEN-C20), Alt+G and Alt+Shift+G send
      `NextAttention` and
      `PreviousAttention`, whether the sidebar is visible or not.
    - Venus shows the `no-attention` rejection as the VEN-C8 notice `No agent needs
      attention`, without taking focus. Unlike other rejected-action notices, it also clears
      when a terminal's attention state changes and on the next input Venus sends to the
      terminal, as the clipboard notice does.
  - **Accessibility.** The sidebar is one named AccessKit region after the
    header and before the panes. Each row's accessible name gives the state
    word, app, Claude Code's session name, tab, source terminal, the pane's
    whole tag when set (`tag eon-igae.25`) and message.
- **Important failures:**
  - With no attention, the sidebar shows an explanatory empty state.
  - The sidebar never takes desktop focus. It changes Orbit state only by the
    popup stop that a row activation causes (EON-C31).
  - Record text renders only as plain text, never as markup or links.
- **Owner:**
  - **Venus** owns layout, hiding for width, rendering, input and
    accessibility.
  - **Eon** owns state, visibility and actions (EON-C31).
- **Attention-only refreshes.** A snapshot that differs only in attention or
  `sidebar` keeps rejected-action notices (VEN-C8) and disturbs no navigation,
  scroll, attachment or resize, as quota-only refreshes already do
  (`quota_refresh_and_workspace_failures_preserve_structure`); a change in the
  sidebar's visibility resizes the columns as Layout says. VEN-C8 and EON-C8
  carry this clause.
- **Consumes:** Canonical EONW attention records. The app-to-artwork mapping is
  Venus-owned presentation, shared by sidebar and attention inbox rows;
  it does not reuse quota-provider identity.
- **Boundary:**
  - no interpretation of provider events, terminal output or process data,
    except mapping the reported `app` identifier to an icon and to whether
    its terminal title names the session;
  - no drag resizing, compact rail or vertical tabs;
  - no previews, no priority reordering and no notifications.
- **Proof:** The checks and observations below; Open proof lists what they
  leave out.
  - **Environment:** Automated: x86_64 Linux, the checks and owning proof beads
    listed below. Installed: x86_64 Linux Wayland. Each entry below names its
    package and display.
  - **Evidence:** The automated and installed entries below.
  - **Automated:** `eon-agent-sidebar-yx8.3` adds
    `agent_sidebar_pushes_columns_hides_for_width_and_shows_its_empty_state`,
    `agent_sidebar_region_follows_the_header_and_names_its_empty_state`,
    `direct_workspace_shortcuts_use_stable_eon_actions` and
    `shortcut_hints_follow_bindings_catalog_and_native_focus`;
    `eon-agent-sidebar-yx8.13` adds
    `agent_sidebar_rows_show_attention_in_tab_order_and_reveal_the_focused_row`,
    `agent_sidebar_ages_count_whole_minutes_hours_and_days`,
    `card_backdrop_keeps_cards_like_the_agent_sidebar_at_terminal_opacity`,
    `sidebar_rows_take_f6_focus_step_by_arrow_and_follow_their_jump`, and the
    row names in
    `agent_sidebar_region_follows_the_header_and_names_its_empty_state`;
    `quota_refresh_and_workspace_failures_preserve_structure` covers
    attention-only refreshes. These automated checks alone prove AccessKit
    names, "status stale" included; their pure helpers alone prove Up between
    rows and
    focus ending on the tab strip after a covered-target jump.
    `eon-agent-sidebar-yx8.8` extends
    `direct_workspace_shortcuts_use_stable_eon_actions`,
    `shortcut_hints_follow_bindings_catalog_and_native_focus` and
    `configured_popups_take_fixed_bindings_except_reserved_keys` to Alt+G and
    Alt+Shift+G. `eon-agent-sidebar-yx8.16` extends
    `agent_sidebar_rows_show_attention_in_tab_order_and_reveal_the_focused_row`
    to the shown-popup marker and its accessible names. `eon-x8d5x`
    replaces inline placement with a larger right-edge marker:
    `popup_marker_reserves_the_right_edge_and_tracks_row_height_and_scroll`
    covers its geometry, text reservation, stale/RTL detail and scrolling;
    `popup_detail_keeps_metadata_ltr_after_an_rtl_catalog_label` covers the
    shaped label and metadata ordering.
    `popup_and_pane_rows_share_surfaces_in_every_state` covers shared row
    fills, bare badge surfaces and text colors. `eon-0ntg1` adds
    `attention_badges_use_bare_surfaces_and_only_outline_impossible_pairs`,
    `translucent_badge_outline_threshold_depends_on_the_card`,
    `glyph_contours_preserve_gaps_alpha_clipping_and_spinner_rewrites` and
    `two_surface_contrast_finds_middle_tones_and_only_rejects_impossible_pairs`;
    `card_surfaces_match_native_srgb_premultiplication` pins the observed
    sRGB attachment blend, and
    `row_spinner_dots_grow_while_bar_dots_keep_their_size` covers actual dot
    growth without changing bar pixels, including every tick's geometry;
    it extends the marker geometry check with font-sized row badges and
    unchanged row heights, and the tab badge check with unchanged bar sizing.
    The isolated native
    `long_workspace_labels_stay_on_the_visible_line` also checks popup text
    clipping in both text directions and at minimum text widths.
    `eon-popup-marker-always-52rk`
    changes the first test so a popup's row comes before its tab's pane rows,
    a hidden popup's row keeps the marker, and every popup row's name adds
    "popup". `eon-sidebar-you-are-here-3743` changes it so no heading carries
    the marker, and extends it to the current row: none while the active tab
    focuses a terminal without attention, the focused pane's row while the
    sidebar's own focus is on another row, the shown popup's row, never a row
    in another tab, and the "current" names; it extends
    `agent_sidebar_region_follows_the_header_and_names_its_empty_state` to
    the "current" name in the AccessKit tree.
  - **Installed (`eon-agent-sidebar-yx8.13`, on the sidebar batch's final
    revision):** isolated installed dogfood (edge `d6ce117`, code tree
    `a0d664d`, whose `nix build` gave
    `/nix/store/p6mzlpdlk24k6v12plxcc99hyq9m1ghi-eon-0.1.1`, x86_64 Linux,
    private headless Sway at 1280x720, Eon's default `background_opacity`
    0.80; three runs: the main run, one with `pane_frames = false`, and one
    for the focus returns). Three tabs ran a
    Claude Code fixture that needs input with a title, a `msg` and a second
    record, a real Codex 0.163 turn, and an idle `app=aider` fixture.
    - Rows showed the splat, the Codex mark, `aider · w`, the `msg` line,
      `+1`, and the needs-input, working, finished and idle glyphs.
    - The card's outline matched the pane card's. Its background measured
      (4,5,7) over Sway's #141821, the same as the pane's, while the frame
      stayed (10,13,20). Without pane frames, the first column's background
      ran across the sidebar's area. The g in "Agents" was whole. A hovered
      or focused row read (28,43,58), its highlight color unblended, and
      went back to the card's (4,5,7) when the pointer or focus left.
    - A click on a tab-1 row from tab 3 activated tab 1, and a typed character
      echoed in its terminal.
    - F6 focused the first row, Down the next, and Enter jumped to its tab,
      where typing echoed. F6 then returned to that row and next to the tabs,
      and Escape returned to the terminal. The footer showed `H sidebar` in
      its Alt+Shift group, and `Escape terminal` and `Up/Down agents` while
      a row had focus.
    - Alt+Shift+H hid and showed the sidebar without moving terminal focus,
      and from a focused row it returned focus to the terminal.
    - At 1000x720 the sidebar hid for width, the tab badge returned and F6
      skipped it; at 1280x720 it came back.
    - With a row focused, hiding for width and `eon tab close` of the row's
      target tab each returned focus to the terminal, where typing echoed.
    - In an idle window, a `now` row read `1m` a minute later.
    - The Git popup's card sat beside the sidebar.
    - With no attention left, the empty state showed and F6 skipped the
      sidebar.
  - **Installed (`eon-agent-sidebar-yx8.8`):** isolated installed dogfood
    (edge `0e3912b`, code tree `bce96f9`, whose `nix build` gave
    `/nix/store/r18mya95p393gbd2jsmhmjw785cazk4g-eon-0.1.1`, x86_64 Linux,
    private headless Sway, 1280x720; two runs, the second
    with `[sidebar] enabled = false`). Tabs 1 and 2 each ran a Claude Code
    fixture that needs input, and tab 3, the active one, an idle `app=aider`
    fixture.
    - From tab 3, Alt+G selected tab 1, then tab 2, then tab 1 again;
      Alt+Shift+G then selected tab 2 and tab 1. `eon workspace` read the
      active tab after each press.
    - After Alt+G reached tab 1, a typed `x` echoed in its terminal, where
      no `g` appeared.
    - With the cursor on tab 1, Alt+3 selected tab 3, and the next Alt+G
      started again at tab 1 rather than going on to tab 2.
    - The footer showed `G next agent` in its Alt group and `G previous
      agent` in its Alt+Shift group. Alt+/ listed `Alt+G` `Jump to the next
      agent needing attention` and `Alt+Shift+G` `Jump to the previous agent
      needing attention` under Navigate.
    - With `sidebar` `Off`, no sidebar showed and the tab badges did; Alt+G
      selected tab 1 and then tab 2, and Alt+Shift+G selected tab 1. The
      footer and viewer listed both keys, and the footer omitted `H sidebar`.
  - **Installed (`eon-agent-sidebar-yx8.9`):** isolated installed dogfood
    (edge `c8c62cb63938b145b13cfa4fe161ea5689807652`, installed `eon` profile
    `/nix/store/m5mzxy8cikz3f6y7k0ldgf7qxmc64bji-eon-0.1.1`, x86_64 Linux,
    private headless Sway 1.12 at 1280x720, the pixman renderer, where Venus
    used lavapipe; two further runs: one with no attention and one with a
    Markdown fixture).

    The main run had six tabs:
    1. a real Claude Code 2.1.303 (`--name proof-claude`);
    2. a real Codex 0.164.0;
    3. a burst fixture, and a fixture that needs input whose title holds HTML
       and a Markdown link and whose `msg` holds a URL, HTML and Markdown;
    4. a quiet pane;
    5. a working fixture;
    6. a fixture that needs input, raised after a delay.

    Tabs 3 and 4 each showed a keep-alive Agent popup running Claude Code
    2.1.293.

    Observations:
    - Rows showed `proof-claude` and `Codex` needing input and, after
      approval, Codex finished. `eon workspace` read the working and finished
      states that came between captures. The Agent popup row read
      `status unavailable`.
    - The fixture's `msg` printed `Open https://example.com/<i` as plain text,
      cut at the row width, with no link styling. In the Markdown run, a
      Codex-app fixture's title `# H **t**` led its row and its `msg`
      ``**b** _i_ `c` [l](u)`` filled the message line, both as literal
      characters in the row's plain font, with no heading, emphasis, code or
      link rendering.
    - A stopped Orbit host's row dimmed with `status stale` and recovered.
    - F6 focused a row, Down moved to the Codex row, and Space jumped to its
      tab, where the footer returned to terminal hints.
    - Alt+Shift+H, and hiding at 1000x720, each left typing echoing in the
      active terminal. With the sidebar closed, tab 3 showed its ◆ badge.
    - A keep-alive popup covering the target was hidden by Alt+G and kept
      running.
    - On an empty queue, the empty state showed and Alt+G changed nothing.
    - Desktop focus and Orbit state:
      - A foot window held desktop focus on another Sway workspace while
        attention changed. Every Sway sample kept focus on foot and showed
        no urgent window.
      - With the sidebar closed, tab 6's needs input neither opened the
        sidebar nor changed the active tab.
      - At the last process check every terminal, agent and popup was still
        running.
    - Tab 5's working row was the still ring shared with VEN-C21's badge. One
      set of 10 captures with the sidebar open, taken 100 ms apart, gave 1
      distinct frame. An earlier set, taken right after the tab opened,
      spanned 10.6 s instead of 1 s and gave 2; its cause was not determined.
  - **Installed (`eon-agent-sidebar-yx8.16`):** isolated installed dogfood
    (edge `c94787b` with code tree `9cd204a`, whose `nix build` gave
    `/nix/store/5cb6sdx4irfd8kd87nrldmz9ry94bi0v-eon-0.1.1`, x86_64 Linux,
    private headless Sway 1.12 at 1280x720, the pixman renderer). The
    commit's rebase onto edge `899818f` brought in only Runtime CLI, Nix,
    Orbit and docs changes, none in Venus. Tab 2's Agent popup ran a fixture reporting
    `app=claude-code` working.
    - With the popup shown in tab 2, its heading read `2  w` and then the
      window marker, and its row read `Claude` over `now · Agent` and then
      the marker.
    - After Alt+1, `eon workspace` read tab 1 active and tab 2 `popup=u3`,
      and tab 2's heading and row still showed the marker.
    - After the popup was hidden in tab 2 and Alt+1 pressed again, `eon
      workspace` read tab 2 `popup=none`, still listing popup `u3` with its
      working attention. Its row was still listed, and neither the heading nor the row showed a marker.
  - **Installed (`eon-popup-marker-always-52rk`):** isolated installed
    dogfood (edge `6ec880b` with code tree `cc5bded`, whose `nix build` gave
    `/nix/store/gw7yy7vznacjk1nm5537jhr2zzpbg53f-eon-0.1.1`, x86_64 Linux,
    private headless Sway 1.12 at 1280x720, the pixman renderer). Tab 2's
    Agent popup ran a fixture reporting `app=claude-code` working, and its
    pane `p2` ran one reporting `app=codex` working. The
    `eon-agent-sidebar-yx8.16` record's unmarked hidden-popup row no longer
    holds.
    - With the popup shown in tab 2 (`eon workspace`: `popup=u3`), its
      heading read `2  w` and then the marker; the first row read `Claude`
      over `now · Agent` and then the marker, and the second row read
      `Codex` over `now · p2`, with no marker.
    - After the popup was hidden (`popup=none`, still listing `u3` with its
      working attention), the heading read `2  w` with no marker, and the
      Agent row stayed first and kept its marker, above the `p2` row. After
      Alt+1, with tab 1 active, the sidebar showed the same.
  - **Installed (`eon-sidebar-you-are-here-3743`):** isolated installed
    dogfood (edge `f6ff36e`, the `eon` profile at
    `/nix/store/9lpcb6pxy4z4hq046b0j5cbxfgxa7xb9-eon-0.1.1`, x86_64 Linux,
    private headless Sway 1.12 at 1280x720, the pixman renderer, the pointer
    moved off the sidebar), with the same fixtures in tab 2's Agent popup and
    pane `p2`.
    - With the popup shown (`eon workspace`: `selected=p2 popup=u3`), the
      Agent row's edge sampled (58,75,91), the pane cards' outline color,
      and the `p2` row's edges the card's (4,5,7).
    - After the popup was hidden (`popup=none`), the `p2` row's edge sampled
      (58,75,91) and the Agent row's the card's (4,5,7), and the heading read
      `2  w` with no marker.
- **Open proof:**
  - Compositor blur through the card: headless Sway has no blur, so only its
    translucency was measured. It waits on the native backdrop re-proof of
    background blur, whose open proof `eon-vn0nk` records.
  - The current-row outline and inset focus treatment (`eon-wuau8.4`) await Lucca's
    live acceptance after landing. The earlier current-row outline
    observation gap (`eon-sidebar-you-are-here-3743`) is superseded by this
    presentation change; its historical observations above remain unchanged.
  - Pointer scrolling and the overflow thumb (`eon-r1scq`) await isolated
    installed dogfood. Application/Scene regressions cover card routing,
    clamping, anchoring and focus/pointer interplay; geometry checks cover
    gutter clearance at scales 1, 1.125 and 2 with supported border widths.

## VEN-C31 — Static terminal images

- **Status:** Partially proved on x86_64 Linux. A budget refusal and its resync have
  not been observed in a running Eon. Device-loss recovery evidence is scoped
  to the renderer host and platform named in Proof.
- **Consumer:** A person viewing an Orbit terminal in an Eon window, in a pane
  or a popup, whose program shows static images (ORB-C16), such as Yazi's
  image previews.
- **Trigger:**
  - Orbit sends a resource announcement, chunk or retirement, or a frame whose
    placement entries change;
  - the terminal resizes, scrolls, detaches, reattaches or exits, or Venus's
    cell geometry changes;
  - the window's image budget is reached, or the renderer recovers from GPU
    device loss.
- **Result:**
  - **Validation before allocation.** Venus checks each announcement and
    reserves nothing until it passes:
    - the identity is greater than every identity announced before in this
      attachment;
    - no other resource of this terminal is still incomplete;
    - the format is RGB or RGBA;
    - each side is 1 to 4,096 pixels;
    - the byte length equals width times height times bytes per pixel and is
      at most 10,000,000;
    - the chunk count is the byte length divided by 262,144, rounded up;
    - fewer than 1,024 resources of this terminal are announced and not
      retired, counting resources Venus freed.

    Chunks must arrive in order for the one incomplete resource: every chunk
    but the last carries exactly 262,144 bytes, and the last fills it exactly.
    A retirement must name a completely received resource that is not yet
    retired, and no resource message may precede the attachment's first frame.
    Anything else is a malformed ORBS value and fails the attachment as any
    other does (VEN-C1, VEN-C3). Venus assembles and uploads one resource per
    terminal at a time: a completed resource is uploaded, meaning the GPU has
    finished the copy and released its staging, or refused, before the next
    announcement is accepted. It therefore holds at most one resource per
    terminal outside textures: 10,000,000 bytes of assembly plus that
    resource's staging, at most 13,333,334 bytes when RGB is expanded to RGBA,
    plus the GPU's row alignment.
  - **Drawing.** Venus draws every entry whose resource it holds complete and
    uploaded, whatever state the entry carries, clipping the entry's source
    rectangle to the resource's bounds; the destination shrinks in the same
    proportion, so the visible part keeps its scale and place. It draws the
    source rectangle, scaled with linear filtering to the entry's pixel size,
    at the entry's cell plus pixel offset. When the
    frame's stated cell size differs from Venus's current cell size, as during
    a font or scale change, Venus scales the entry's position and size by the
    ratio of the two, so entries stay on their cells until a frame in the new
    geometry arrives. All entries draw in one band, above every cell background
    and below text, text decorations and the cursor, in the frame's order.
    Images move with their rows under VEN-C7's precision translation. The
    terminal background opacity ([Window background and
    decorations](PRESENTATION.md#window-background-and-decorations)) does not
    apply to them; their own alpha blends over what lies beneath, including a
    selection highlight, which an image can therefore
    cover. Images are clipped to the terminal's grid area and drawn under
    anything Venus stacks above that terminal: overlays, notices, hints and
    popup cards.
  - **Missing-image marker.** For an entry whose resource Venus does not hold,
    including an identity it never received, Venus draws a marker over the
    entry's rectangle, in the image band, and never leaves the area silently
    blank for long. The marker is an outline of the terminal's foreground
    colour at half opacity over a faint fill of it. This covers unavailable,
    refused and freed resources at once, and a pending entry that has stayed
    pending for 250 ms, so a resource that promptly follows its frame never
    flashes the marker. After Venus reattaches a terminal to recover its
    images, the new attachment's pending entries show the marker at once
    until its frame has none pending, so markers do not blink off during the
    resync. A frame that states omitted placements raises a bounded notice
    for that terminal, which a frame without omissions clears.
  - **Retention.** Resources and their identities belong to one terminal's
    attachment. Venus never frees a resource that terminal's current frame
    references while the attachment lasts. It frees a resource:
    - once Orbit has retired it and the current frame does not reference it;
    - when the current frame does not reference it and the budget needs room;
    - on detach or `Exited`, which discard all of that terminal's resources and
      its incomplete assembly. A scene that Venus keeps showing after detach,
      as VEN-C3 does during a reconnect, draws the marker over every image
      until the next attachment's frames and resources arrive.
  - **Budget.** Image textures across the whole window are limited to 256 MiB,
    counted at 4 bytes per pixel. Venus checks the budget before allocating. A
    resource that would exceed it, after freeing unreferenced ones, is not
    uploaded, and its entries show the marker. A texture allocation that fails
    within the budget is treated the same way: Venus captures the error instead
    of failing the renderer, and the entries show the marker.
  - **Resync.** Venus reattaches the terminal to recover:
    - After GPU device loss, once a replacement renderer draws, Venus
      reattaches each attached terminal holding images once for that recovery.
      The former device's textures and attachment resource identities cannot
      be reused. A selected attachment that reattaches must supply a current
      frame before its new presentation can admit terminal input.
    - when a frame references a resource Venus freed, or one it refused for
      budget once the budget has room again.

    Busy keeps VEN-C3's rule: under Eon supervision the reattach retries it,
    and in standalone mode Busy stays terminal. A standalone resync can
    therefore lose the race in which Orbit has not yet released the attachment
    Venus just left, and end that terminal. This is a recorded gap; Eon windows
    are supervised. Until the new attachment's first frame, the terminal shows
    what VEN-C3 shows during a transient reconnect, with markers over its
    images. Venus reattaches at most once for each such event. A refusal, for
    budget or because a texture allocation failed, allows one resync in total,
    across attachments: if the resync is refused again, the marker stays
    without further reattaching until the number or sizes of the terminal's
    placements change (scrolling, which only moves them, does not count), the
    window's resident image bytes fall below what they were when Venus first
    drew that refusal's marker, or the renderer recovers. While the renderer
    cannot draw, VEN-C4's failure handling applies unchanged.
  - Venus never parses Kitty graphics commands, reads placeholder cells or
    reconstructs image state. Orbit's frames and resources are its only image
    input.
- **Important failures:**
  - Malformed metadata, oversized dimensions or length, a second incomplete
    resource, a resource message before the first frame, a bad retirement,
    and out-of-order, wrong-size, duplicate, unannounced or excess chunks
    fail the attachment. A failed announcement reserves nothing, a failed
    chunk frees its assembly, and no partial image is ever drawn.
  - A budget refusal shows markers, never a stale or half-uploaded image, and
    resyncs as above.
  - An image cannot draw outside its terminal's grid area or over the window
    chrome or another terminal.
- **Owner:** Venus: protocol validation, the resource store, GPU textures, the
  budget and drawing. Orbit (ORB-C16) owns which images exist and where they
  are.
- **Consumes:** ORB-C16 through ORBF v3 in ORBS v14 from the in-tree
  `eon-orbit-protocol` crate.
- **Boundary:**
  - One drawing band. Kitty's above-text and below-background layers are
    drawn in it (ORB-C16's recorded gap).
  - Besides textures, Venus holds at most one resource's assembly and upload
    staging per attached terminal, outside the GPU budget.
  - Venus keeps no CPU copy of an uploaded image, so device-loss recovery
    reattaches instead of re-uploading.
  - No image request message, animation, scrollback-preview images, image
    selection or copy, accessibility description of images, or persistence.
    The marker takes the terminal's own foreground colour, so the terminal's
    colours govern it; the 250 ms delay, the notice text and the budget are
    fixed (`orb-j2i.11` records why).
- **Proof:** Adopted on 2026-10-27 under Lucca's standing approval of
  2026-10-26, relayed by eon-overseer (`orb-j2i.2`), and refined in
  `orb-j2i.11` under the same approval.
  `orb-j2i.9` adds the drawing band; `orb-j2i.10` validates and assembles
  resources; `orb-j2i.11` uploads and draws them. At `7dc3509`, the commit
  that records `orb-j2i.11`'s proof, its CPU tests of the budget plan, the
  draw and marker list and the resync allowance passed in the sandboxed `nix
  develop -c eon-test` on x86_64 Linux. Venus's ignored live image regression,
  which covers the image band in a pane and a popup, a refused image's marker
  and the renderer staying up after refusals, passed on an isolated Sway
  display on lavapipe. `orb-j2i.12` proved Yazi previews on the installed Eon
  `/nix/store/77w9f35fj1p8a9hz89j5wdcbii2b8bhc-eon-0.1.5`, built from
  `7dc3509` with Venus
  `/nix/store/7mc55nr62m96dca6jkxlqs3xq9riibln-yazelix-venus-0.1.0` and Yazi
  26.5.6 (`aa526434f00bb44e2e902d9a4ac5f810da1018b9`), on x86_64 Linux in an
  isolated headless Sway 1.12 on its Vulkan renderer. Venus ran on the Intel
  UHD Graphics GPU (i915, Mesa 26.1.2), not on lavapipe. In a pane and in the
  Files popup, RGB and RGBA previews drew at the entries' pixel size (320 by
  200 for a 320 by 200 file) and place, with alpha blended over the terminal
  background. Images moved with their rows, were clipped at the grid's top
  edge when history scrolled them partly out, and redrew after a second column
  narrowed the pane and after the output shrank. They went away on a text
  file, and in the pane when Yazi quit. Tab switch, popup hide and window
  detach reattached the terminal, and its images drew again, after window
  detach at a larger configured font size. No capture showed a marker.
  - **Environment:** x86_64 Linux. Automated: sandboxed `nix develop -c
    eon-test`, and the live image regression on isolated Sway with lavapipe,
    both on code tree `dd18b8729dbd2b98c10a9eacd0f48f494c72ddc3`, landed in
    `7dc3509`. Installed: the package, headless Sway 1.12 and Intel GPU named
    above.
  - **Evidence:** The CPU tests, live regression and installed observation
    described above.
- **Open proof:** Amended on 2026-11-29 (approved by the Desk) by `eon-yp6vg.74`: Rune recovery.
  `rune_recovery_native` and `every_short_recovery_order_preserves_input_admission`
  cover the selected terminal. Rune `3bff6449` (tree `47582a50`) recovered from
  Wayland loss during presentation in the unarmed and armed
  `unit_native_tests` legs on x86_64-linux, Sway 1.12 and lavapipe Mesa 26.1.2
  (eon-yp6vg.83). A composed Venus run with loss during presentation, native
  multi-column resync, and native Metal recovery remain open proof.

## VEN-C32 — Attention inbox

- **Status:** Partially proved: on x86_64 Linux Wayland every clause is proved
  except those listed under Open proof. Approved by Lucca on 2026-10-29
  (relayed by eon-overseer) on `eon-ngwf.2`, which implements it.
  Amended on 2026-11-07 (approved by eon-overseer under Lucca's standing rule) by `eon-30skm` (S3): its prose says session, and a row of another session
  adds `, in session NAME` to its accessible name.
  Amended on 2026-11-23 (approved by Lucca, relayed by eon-lead) by `eon-ici95.1`: release of the attention inbox shortcut.
  Amended on 2026-12-01 (approved by eon-desk, item 7) by `eon-28737`: Inbox terminal focus reports.
  Amended on 2026-12-25 (approved by eon-desk) by `eon-ejb2e`: a row activation
  closes a transient popup that covers its target.
- **Consumer:** One person using a Venus window attached to a full Eon workspace, under every
  `sidebar` value.
- **Trigger:**
  - Alt+Q when bound (VEN-C20) and unlocked (VEN-C8);
  - a new EONW snapshot while the inbox is open;
  - the pointer, keyboard or AccessKit acts on the inbox;
  - the window is resized.
- **Result:**
  - **Opening.** When admitted, Alt+Q opens the inbox as one ephemeral native
    dialog with keyboard focus inside it, as with the shortcut viewer (VEN-C20).
    The admitted Alt+Q or Escape closes it and returns keyboard focus where it
    was. Opening, filtering, moving the highlight and closing send no
    workspace action or terminal input. Opening or closing may report a
    terminal focus transition if the program enabled focus reporting
    (VEN-C20). Row activation sends the jump described below.
  - **Contents.**
    - It lists the snapshot's `attention_queue` (EON-C31) in the order received, across every
      session of the window. Venus never sorts or reclassifies it.
    - A row shows the state glyph, the app icon and label as agent sidebar rows choose them
      (VEN-C30), and the age. A needs-input row adds one plain-text, truncated `msg` line. A
      stale record is dimmed and labelled "status stale".
    - A row of the shown session names its tab as sidebar tab headers do (`3  site`) and its
      source terminal as sidebar rows do. A row of another session names that session, by
      its name, else its ID, instead.
  - **Filter.** Above the rows sit four filters, All, Needs input, Error and Finished, each with
    its count of entries. All is selected whenever the inbox opens. Left and Right step through
    them, and a click selects one. A filter keeps queue order. With no row to list, the inbox
    says "No agent needs attention", or under a state filter "No agent in <state>".
  - **Rows.** The first row is highlighted when the inbox opens or the filter changes. Up and
    Down move the highlight, and the wheel and paging keys scroll. The highlight follows its
    entry across snapshots; when that entry leaves, it moves to the row now at its place, else
    the last row.
  - **Jump.** Enter, Space or a click on a row sends `FocusAttention` with that entry's tab and
    target and closes the inbox. Keyboard focus then follows the jump as it does for a sidebar
    row (VEN-C30). A rejection shows its VEN-C8 notice.
  - **Updates.** A snapshot while the inbox is open updates its rows and counts in place and
    keeps the filter. An attention-only refresh disturbs nothing else (VEN-C30).
  - **Input while open.** Keyboard, pointer, IME, clipboard, link and other shortcut input does
    not reach its normal target, as for the shortcut viewer.
  - **Shortcuts.** Alt+/ lists Alt+Q (VEN-C20). The footer ([Eon Bar and
    tabs](../../docs/USAGE.md#eon-bar-and-tabs)) has no inbox hint; while the inbox is open, it
    shows the inbox's own keys. A popup configured on Alt+Q takes the key, as with other fixed
    bindings. The viewer marks Alt+Q as released when configured through EON-C20.
  - **Accessibility.** The inbox is one named AccessKit dialog, "Attention inbox". It holds the
    four filters, each named with its count and marked when selected, and the rows, each named
    as its sidebar row would be, plus `, in session NAME` for a row of another session. Accessibility
    focus follows the highlight.
- **Important failures:**
  - The inbox leaves desktop focus alone. Opening it marks no raise as seen.
    Ordinary inbox interaction leaves Orbit state alone apart from the
    terminal focus reporting described above and the transient popup that a
    row activation closes (EON-C31).
  - Record text renders only as plain text, never as markup or links.
  - eonbase has no Eon workspace, so the inbox does not open there.
  - Workspace loss, an empty or full (256-entry) queue, long labels, resize, scale and tiny
    surfaces keep local dismissal and a clipped, scrollable dialog, as VEN-C20 does.
- **Owner:**
  - **Venus** owns the inbox's open state, filter, highlight, scene, rendering, input and
    accessibility.
  - **Eon** owns the queue, its order and classes, and the jump (EON-C31).
- **Consumes:** Canonical EONW (`attention_queue`, `workspaces`) and the agent sidebar's row
  presentation (VEN-C30).
- **Boundary:** no sorting, text search, multi-select, previews, notifications, kept filter, or
  Runtime state for opening. EON-C20 allows release of Alt+Q. Remapping it remains
  scoped to `eon-configurability-qkq8.12`.
- **Proof:** The checks and observations below; Open proof lists what they
  leave out.
  - **Environment:** x86_64 Linux Wayland. Automated: the Eon Runtime and Venus
    `eon-test` suites on candidate tree
    `8cb5fa9128b3862087def670efdab639d159fd91`, landed in `1dabfde`. Installed:
    the entry below names its package and display.
  - **Evidence:** The automated and installed entries below.
  - **Automated (`eon-ngwf.2`, commit `1dabfde`):**
    `attention_inbox_binding_opens_under_every_sidebar`,
    `attention_inbox_keeps_the_queue_filter_and_entry_across_refreshes` and
    `attention_inbox_names_filters_rows_and_highlight` (red without the inbox), the Runtime's
    `attention_focus_crosses_workspaces_atomically_and_keeps_local_callers_local` and
    `cross_workspace_focus_sees_the_finish_and_resets_the_queue_cursor` (red: `stale-target`), and
    `direct_workspace_shortcuts_use_stable_eon_actions`,
    `shortcut_hints_follow_bindings_catalog_and_native_focus` and
    `configured_popups_take_fixed_bindings_except_reserved_keys` extended to Alt+Q. These alone prove the
    AccessKit dialog, its filter and row names, its Click actions and its
    accessibility focus on the highlight; dimmed stale rows and a row of
    another workspace named by its name; the attention-only refresh, which
    keeps the filter and keeps the highlight on an entry that stays in place,
    else moves it to the row at its place, else the last row; the empty-queue
    text; a popup configured on Alt+Q taking the key; and a clipped, scrollable
    dialog for a 256-entry queue at scales 1, 1.3 and 2 on surfaces
    down to 1x1.
  - **Installed (`eon-ngwf.2`):** isolated installed dogfood on 2026-10-29 (edge `c300fdb`, tree
    `4fc4eeff1745b502f37326f8fc5eb6277cdbb4a1`, the active profile
    `/nix/store/b610ncr3w3vx81hvgrrjpxsl5f88fss6-eon-0.1.8` with Venus
    `/nix/store/bmzqc99bs1l4sr727sakrxin2j2yawv0-yazelix-venus-0.1.0`; x86_64 Linux, private headless Sway 1.12 at
    1600x900, keys through wdotool). Workspace w1 held a finished and an error fixture in two tabs, w2 a needs-input
    fixture with a `msg` and a later finished fixture in one tab; w1's first tab was shown.
    - The footer showed `Q inbox`. Alt+Q opened "Attention inbox" listing needs input (w2), error, finished (w1),
      finished (w2), the order of `eon workspace --json`'s `attention_queue`; w1 rows named tab and pane
      (`3 t · p3`), w2 rows the workspace, and the needs-input row its `msg` line.
    - The filters read All 4, Needs input 1, Error 1 and Finished 2. Right and Left stepped them, each listing
      only its state in queue order with the first row highlighted, and Right wrapped to All. With no error left,
      Error 0 read "No agent in error".
    - Opening, filtering and closing left the shown workspace, active tab, selected pane and queue unchanged.
      Escape and Alt+Q each closed the inbox, and a typed command then ran in the original terminal. Reopening
      after closing on Finished selected All.
    - Enter on the w2 row from w1 showed w2 with its tab and pane focused; Down and Enter on the error row from w2
      showed w1 with the error's tab and pane; Space on a w1 finished row selected its tab and pane; Enter on the
      w2 finished row from w1 showed w2 with that pane focused. The inbox closed on each jump, and each error or
      finish left the queue once its terminal was focused.
    - The private seat kept one toplevel, Venus, focused throughout.
    - The observation and its captures are recorded on `eon-ngwf.2`.
- **Open proof:**
  - Row contents: the state glyph and app icon; the "status stale" label;
    truncation of a long `msg` line; and record text staying plain (inferred
    only: inbox rows use the sidebar's `push_attention_row`, which VEN-C30
    proved plain, but no inbox check used markup).
  - Keyboard: Up moving the highlight; moving the highlight sending no
    workspace action; the inbox capturing keyboard and other shortcut input
    while open; and opening, filtering, moving the highlight and closing
    sending no terminal bytes (a test covers only the generic capture
    mechanism).
  - Pointer and scrolling: clicks on filters and rows; wheel and paging-key
    scroll on the installed product
    (`attention_inbox_names_filters_rows_and_highlight` covers the scroll
    offset); pointer, IME, clipboard and link input while the inbox is open.
  - Updates and jumps: rows and counts updating in place while the inbox is
    open; the highlight following its entry when that entry changes position;
    installed typing after a jump; an installed rejected jump's VEN-C8 notice
    (unit tests and mock-runtime captures in `eon-gymjh` do not close either
    installed observation).
  - Shortcuts and state: the footer showing the inbox's own keys while it is
    open; Orbit state staying unchanged; the inbox opening under every
    `sidebar` value (only the binding catalog is tested); the inbox not
    opening in eonbase.
  - Failures: local dismissal under workspace loss, an empty or full queue,
    long labels, resize, scale and tiny surfaces; a clipped, scrollable dialog
    under workspace loss, an empty queue, long labels and resize.
