# `eon-igae.7.5.4` — Semantic Input, Dead Keys, Native Paste & OSC 52

- **Contracts:** `VEN-C2`, `VEN-C10`+`ORB-C8` (return-to-live after semantic paste from scrollback), `VEN-C13`+`ORB-C11`.
- **Artifact & root:** `$CANDIDATE/bin/eon` via `eon-bench installed` (primary window `t2`, secondary root `s1` via `secondary-root-helper` for detached OSC 52). See [README.md](README.md) and [VISUAL-SITTING.md](VISUAL-SITTING.md).
- **Check statuses:** `7.5.4-A` `needs-new-capability` (`seat-and-clipboard`, `quota-and-fault-fixtures`); `7.5.4-B` `needs-new-capability` (`seat-and-clipboard`) + `human` (`12 min`, 3 PNGs); `7.5.4-C` `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`, `quota-and-fault-fixtures`).

## Checks

### `7.5.4-A` — `VEN-C2` remapped named keys & `us(intl)` dead keys
- **Status:** `needs-new-capability` (`seat-and-clipboard`, `quota-and-fault-fixtures`).
- **Setup:** Primary window (`t2`) running raw byte logger (`stty raw -echo; printf '\033[>1u'`) writing hex to `/tmp/p/keys.hex`.
- **Commands:** Virtual keyboard with `caps-swapescape` taps `CAPS` -> ESC; virtual keyboard with `us-intl` sends `Shift+dead_quote` + `Shift+Space` (`"` with Shift consumed) vs plain `Shift+Space` (`\x1b[32;2u`), and `dead_acute` + `e` (`é`, `c3 a9`).
- **Readiness & pass:** Poll `/tmp/p/keys.hex` (`<= 5 s`). Exact bytes: `1b`/`\x1b[27u`, `22` (not CSI-u), `\x1b[32;2u`, `c3 a9`.
- **Cleanup:** Reset `\x1b[<u`, close `t2`.

### `7.5.4-B` — `VEN-C10`+`ORB-C8` bracketed paste, rendered return-to-live & refusals
- **Status:** `needs-new-capability` (`seat-and-clipboard`) + `human` (`12 min`, 3 PNGs).
- **Setup:** Primary window (`t2`): print 200 lines (`TOP_STRIPE` line 1 magenta, `BOTTOM_STRIPE` line 200 cyan), then start bracketed-paste logger (`\x1b[?2004h`) writing raw stdin to `/tmp/p/paste.bin`.
- **Commands:**
  1. Scroll up 15 steps via virtual pointer; capture rendered baseline `7.5.4-scrolled.png` (confirming `↓ N rows` pill & scrolled viewport — not `pane read`).
  2. Run `eon pane send <t2-p1> --json -- 'LEASE_STAY'`: wait until `/tmp/p/paste.bin` receives `LEASE_STAY`, then verify rendered viewport remains scrolled (scrollback pill unchanged, proving lease input does not return to live).
  3. Serve `"PASTE_OK_123"` via virtual clipboard, press `Ctrl+Shift+V` (and separately `XF86Paste`): verify `/tmp/p/paste.bin` receives `\x1b[200~PASTE_OK_123\x1b[201~` once (`sends == 1`) AND rendered viewport returns to live (`7.5.4-paste-rtl.png`, pill gone, cyan `BOTTOM_STRIPE` restored).
- **Failure fixtures:** Serve `image/png`, invalid UTF-8 `[0xff, 0xfe]`, `1048577` B (`>1 MiB`), and empty clipboard; press `Ctrl+Shift+V` each time -> assert zero bytes added to `/tmp/p/paste.bin`, bounded refusal notice appears (`7.5.4-paste-refusal.png`), and subsequent valid `"PASTE_AFTER_REFUSAL"` succeeds on the same live attachment.
- **Pass & cleanup:** **Human:** scrolled pill, return-to-live bottom stripe, refusal notice. Disable `\x1b[?2004l`, close `t2`.

### `7.5.4-C` — `VEN-C13`+`ORB-C11` OSC 52 regular & primary delivery
- **Status:** `needs-new-capability` (`secondary-root-helper`, `seat-and-clipboard`, `quota-and-fault-fixtures`).
- **Setup & commands:** Primary window (`t2`) + `zwlr_data_control_v1` reader with deadline. Emit `\x1b]52;c;T1NDNTJfUkVH\x07`, `\x1b]52;p;T1NDNTJfUFJJ\x07`, `\x1b]52;s;T1NDNTJfU0VM\x07`.
- **Pass & failure:** Regular == `"OSC52_REG"`; primary == `"OSC52_PRI"` then `"OSC52_SEL"`. Failure: clear `\x1b]52;c;\x07`, invalid UTF-8 `//4=`, NUL `QQBA`, `>1 MiB`, and detached emit (in `s1`) preserve prior `"OSC52_REG"` without retention.
- **Cleanup:** Close `t2`; stop secondary root `s1` cleanly.
