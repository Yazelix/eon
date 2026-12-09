# Development checks

## Architecture and evidence

- [`docs/CONTRACTS.md`](CONTRACTS.md) indexes Venus subsystem behavior and proof.
- [`docs/REFERENCES.md`](REFERENCES.md) records the exact architectural
  evidence used by the implementation gate.
- [`docs/CRATES.md`](CRATES.md) records the measured dependency selection,
  owner seams, and rejected alternatives.
- The [memory comparison](benchmarks/venus-memory-2026-09-08.md) records
  the cell-buffer allocation savings and their environment limits.

```sh
cargo fmt --check
cargo check --locked
nix develop -c eon-test -p eon-venus
cargo clippy --locked --all-targets -- -D warnings
```

## Hidden-terminal row retention

The renderer's row text cache keeps the shaped rows of terminals that stay
attached but draw nothing, such as the other panes of a zoomed workspace, so
that unzooming reuses their shapes. A hidden row is a live-grid row (never a
scroll preview) of an attachment that the latest image sweep lists as live and
that drew no live-grid row in that frame. Hidden rows stay while all of them
together hold at most 256 rows and at most 8,600 cells, equality allowed and
blank and wide-spacer cells counted; past either bound every hidden row goes
at once. Each image sweep (`Renderer::sweep_images`) frees the rows of
attachments that are no longer live, even while redraws are withheld.

The bound stays fixed rather than configured because it is a performance and
memory budget: it covers the three 43x50 peers that return
when a four-column workspace unzooms (150 rows, 6,450 cells), with headroom,
while keeping hidden memory independent of session history.

## Pane outline reuse

The shared Venus renderer can replay a pane outline's vertex span when the
same paint key recurs. The uncached painter takes that key as its only input.
The renderer keeps up to 12 entries with at most 64 KiB of vertices per entry,
eight outline rows and title tabs, and 256 UTF-8 bytes per tab label. Larger
outlines paint directly. The limits bound retained rendering data across
layout changes and stay internal to the renderer.

## Frame timing diagnostic

Set `EON_VENUS_FRAME_TIMINGS=/absolute/path/frames.jsonl` in Venus's launch
environment to append a version 2 JSONL stream. It is off by
default, reads the environment once, and adds no product configuration or mode.
Use a separate regular file for each Venus process. No terminal text is recorded.
This is a development diagnostic, not a stable product file format.

A `kind: "start"` record precedes the first successful presentation and records
the process `pid` and the selected device's `adapter` identity (including
software status, backend, vendor, device and driver). After GPU recovery replaces
the device, another `start` record with the replacement's identity precedes its
first successful presentation. Each `kind: "frame"` record contains:

| Field | Meaning |
| --- | --- |
| `revision` | Latest frame applied to the selected terminal; null before a frame exists. Repeated revisions include cursor and chrome redraws. |
| `receive_ns` | Monotonic receive time captured before transport queue admission for that frame, including wheel/scroll viewport replies; null when unavailable. Coalesced frames retain their own receipt. |
| `present_ns` | Monotonic time after the native submit/present calls return. |
| `scene_ns` | Canonical scene construction across the window's current terminal models since the previous successful presentation, plus this presentation's workspace/dialog scene construction. Reused scenes and focus changes do not charge previously presented work again. |
| `render_ns` | Host elapsed time in the renderer before submission, excluding surface acquisition. |
| `rebuild_ns`, `prepare_ns` | Portions of `render_ns` spent rebuilding draw inputs and preparing dynamic cursor/text resources (including glyph-atlas retries). |
| `acquire_ns` | Surface texture acquisition, kept separate because it can wait. |
| `submit_ns` | Host elapsed time for command completion, queue submission and native presentation calls. |
| `full_rebuild` | Whether this presentation attempt rebuilt the cached window draw inputs. |
| `dropped` | Cumulative rows dropped because the bounded writer queue was full. |

Every record has `v: 2`. Clean shutdown appends `kind: "end"` with the producer's
total successful `presentations` and final cumulative `dropped` count, including
a dropped final frame. A measurement consumer must require one start (a second
one means the device changed mid-run), one footer, zero drops and exactly
`presentations` frame records. A missing footer invalidates the log.
There is no version 1 compatibility path.

All timestamps share `EON_BENCH_TRACE`'s rustix monotonic clock domain; durations
are nanoseconds. These are elapsed host intervals, not CPU accounting, GPU
completion, compositor display time or panel latency. Frame reduction, canonical
scene construction, rendering and presentation retain their normal behavior.
No row is emitted for a deferred, occluded, recovered or failed presentation.

A bounded queue sends rows to a buffered writer without waiting for disk on the
render thread. Adapter identity is captured once per device, only on the enabled
path.
Clean shutdown queues the footer, drains and flushes it; crashes can lose buffered
rows. Open/write errors report once on stderr and stop logging. Check for errors,
nonzero `dropped`, and missing start/footer/rows before using a log for measurements. The
diagnostic itself has overhead; compare enabled and disabled runs in a pre-release quiet window (or a pinned under-load run per `docs/DEVELOPMENT.md#when-a-run-needs-a-quiet-window`).
Relative paths resolve against Venus's working directory; an absolute path avoids
ambiguity. Draining the writer on clean exit can delay shutdown if its filesystem
stalls. Use local disposable storage for measurement.

## Native checks

The quit and image regressions are ordinary library tests that `eon-test`
runs. `quit_asks_only_while_busy` rewords an open quit prompt when only the
busy list changes. `quit_progress_follows_workspace_events` and
`a_second_enter_reaches_nothing_while_a_stop_is_in_flight` check that an idle
quit sends one Stop, and that while it is in flight Enter reaches no terminal
and sends no second Stop. `images_draw_in_panes_and_popups_and_refusals_keep_the_renderer`
refuses oversize image uploads on a no-op `wgpu` device without failing the
renderer.

The pixel checks of the Rune host are ignored by default because they need an
isolated Vulkan or Metal adapter. On Linux, set the
lavapipe ICD as for the [fixture probe](#fixture-probes), point `TMPDIR` at
disposable proof storage, then run:

```sh
timeout 300s cargo test --locked -p eon-venus \
  --lib partitioned_workspace_pixels_match_the_full_venus_painter -- --ignored
timeout 300s cargo test --locked -p eon-venus \
  --lib rune_headings_match_the_venus_painter_outside_their_glyphs -- --ignored
```

## Rune host

`eon-venus` runs Venus's own application with Rune as its only native host
(eon-yp6vg.54). It draws the canonical Venus grid with the hosted renderer
inside one Rune device and frame pass. Releases through `v0.1.29` ship the
earlier winit host.

Venus uses Rune's upstream `App::on_close_request` from anomalyco/rune#2024.
Venus defers native close requests to its workspace lifecycle policy. The
separate AppKit `App::on_quit_request` hook still routes application Quit to
that policy. Programmatic close and control EOF use the teardown path.
If AppKit delivers `Destroyed` without a close request, Venus retires the
Rune window lane and exits through `AppHandle::quit`.

On Linux `eon-venus` requires `WAYLAND_DISPLAY` or `WAYLAND_SOCKET` before
creating the event loop. Rune uses winit's Wayland backend with X11 disabled. On macOS
Rune uses the native AppKit event loop. The lavapipe check is Linux-only.
Run `nix develop -c eon-darwin-clippy` from the repository root to lint all
Venus targets for `aarch64-apple-darwin`. On Linux the command uses the dev shell's
pinned Zig for `cc` build scripts such as `blake3` and `psm` (which assembles
`src/arch/aarch_aapcs64.s` with `-xassembler-with-cpp`). A non-empty
`CC_aarch64_apple_darwin` or `AR_aarch64_apple_darwin` overrides that tool's
default. On Apple Silicon the command uses the native C tools. `mac-proof`'s
`window-lifecycle` step checks the Darwin package's `eon-venus` lifecycle and
capture (native run pending post-landing `mac-proof`).

### Resolved workspace geometry

The supervised host mounts the actual workspace as an instant-changing
Rune tree. Each visible expanded pane, or the covering popup, gets a keyed
terminal effect. The shared Venus scene supplies snapped physical edges for
each slot. The applied native size and scale determine its full viewport
before an Orbit resize, including during native occlusion. The compositor
verifies the exact viewport, clip, origin, scale, and attachment against the
effect drawn by Rune at pin `7d7bd5e4555a5a7aee4cadbd9f94b9de2bda21e2`.
Pointer and caret geometry become eligible after the matching frame.
Zoom-hidden columns keep their attachments and last sizes. A covering popup
releases the covered Venus views.

One renderer prepares held chrome, terminal, and overlay ranges using its
shared atlas and image store. Rune draws the Shortcuts viewer, the Window
menu and the close and Quit prompts in its shared dialog shell. The Attention
inbox uses Venus's existing painter and waits for the workspace overlay to
draw before admitting pointer input. Final-close and Quit require a fresh
Enter after their first draw.

Rune draws the heading controls: pane titles with their Zoom and Close, the
scrollback pill, popup and Agents Hide, Stack labels and Stack Close. The
hosted build captures each one where the earlier winit host painted it, with
its snapped rect, fitted text and the colours of each visual state, and the host binds
that capture apart from the slot layout. A frame attests the controls when
every one drew at its rect, clipped as its kind expects and outside any
layer, and only an attested capture takes pointer, keyboard or accessibility
input. A capture that only drops controls or input, as when a tooltip takes
the pill, keeps the attestation and redraws on the next frame; a control that
takes input again is a new capture. Hover, press and the keyboard ring come
from Venus's interaction. A title's hover and a button's press redraw without
a Venus rebuild; a button's hover (whose tooltip Venus paints) and a ring change still
rebuild Venus. Rune draws them
only on an sRGB surface; any other returns a startup error.
Venus keeps the outlines, their gaps and the tooltips. A translucent window
requests a premultiplied surface and uses a transparent clear. A surface that
cannot provide premultiplied transparency also returns a startup error.

The live host uses the applied physical target for the standalone root as
well. The full-window `GRID_MARK` route serves fixture probes. Keep the
standalone backdrop while its callers use it.

The optional frame-timing stream uses Venus's v2 format. Rune reports update
and encode-through-submit intervals with a separate Venus preparation
interval. The stock hook includes submit in encode and supplies no
independent acquisition interval. For Decision 41, retain all slow frames
and compare them with the earlier winit host's phase split (releases through
`v0.1.29`) on the same window, grid and refresh rate.

### Fixture probes

The fixture steps in `src/rune_candidate/fixtures.rs` serve tests only.

The Rune host passes the configured cursor tail to Venus's existing painter
in `src/render/cursor_trail.rs`. The locked Rune revision
`eb9801aa4ffd961b9068736f1772934255c05655` supplies `Frame::dt` and
`Compositor::animating` in `crates/rune/src/compose.rs`. The latter keeps
frames coming while the tail moves. Blink still uses the application's `Tx::wake_after` deadline
in `crates/rune/src/el/tx.rs`.

The fixture check needs a real adapter and the packaged fonts. On lavapipe
it draws every fixture step through the test-only `GridCompositor` into an
offscreen Rune target and compares it with Venus's hosted renderer drawing
the same step offscreen, at scales 1 and 2. The shipping window draws through
`HostCompositor` instead, which this check does not cover. It also checks an inset slot cut by a clipping ancestor,
painter order, and a refused frame on a second device. Set `EON_RUNE_PROOF_DIR` to keep every image pair:

```sh
VK_ICD_FILENAMES=<mesa>/share/vulkan/icd.d/lvp_icd.x86_64.json \
  timeout 600s cargo test --locked -p eon-venus \
  --lib rune_hosted_grid_matches_the_venus_parent -- --ignored
```

### Generated active-terminal parity

The `eon-test` suite runs `rune_differential_noop` to check deterministic
traces, prepared state and replay. The GPU tests compare the selected
terminal's prepared state and exact RGBA bytes at every step. Traces
cover cell styles and widths, cursor blink, image placement and removal,
scale changes, pane selection, popup visibility, and zoom.

Run in the dev shell with packaged fonts and a headless adapter. On Linux,
set the Vulkan loader library path and lavapipe ICD as for the fixture probe.
On Apple Silicon use a native dev shell with Metal. The forced clip test
requires a real one-pixel difference and decodes both reported PNGs.

```sh
cargo test --locked -p eon-venus \
  --lib rune_differential -- --ignored --nocapture --test-threads=1
```

The default campaign runs 8 seeds × 16 steps. Seed 0 guarantees transition
coverage and the other seeds choose every operation from the generator. Set
`EON_VENUS_TEST_RUNE_DIFF_SOAK=smoke` for 2 × 64, or
`EON_VENUS_TEST_RUNE_DIFF_SOAK=1` for 256 × 64. Use the
`rune_differential_default_or_soak` filter to run only the campaign and a
20-minute watchdog for the full soak. Set `EON_VENUS_TEST_RUNE_DIFF_DIR` to
an existing scratch directory for the reduced failure's PNGs. An unset or
empty value uses the system temporary directory.

## AppKit event-path driver

`venus/tests/appkit_event_driver.rs` (`harness = false`, paired with Linux `eon-bench events` under `eon-33cww.4.2`) runs 2-process isolated AppKit event-path proofs (`static-echo`, `moving-caret-30`, `moving-caret-60`, `held-repeat`, `configure-storm`, `modifier-storm`) against `run_venus()` using `NSTextInputClient`, `dispatch2` main-queue dispatch, `mac-proof`'s `CGEvent` helpers, and Venus's `EON_BENCH_TRACE` stream (`present_revision`, `rebuild_begin`, `rebuild_end`, `resized`, `input`, `input_end`, `input_rejected`, `key_released`). Shared verdicts live in `venus/tests/appkit_event_driver/judge.rs` and run everywhere via `venus/tests/appkit_event_judge.rs`. On Apple Silicon macOS, `mac-proof run` invokes it automatically via `nix develop --command cargo test --locked -p eon-venus --test appkit_event_driver -- --orbit <eon-orbit> --mac-proof <mac-proof> --only <fixtures> --deadline 180` with `EON_APPKIT_PROOF_OUT=<dir>` and `EON_APPKIT_RUN_ROOT=/tmp/ev-<pid>-<step>`.
