# Presentation and ownership

## Native window and workspace

Venus presents one native Wayland window on Linux. It can show one local Orbit
terminal or an Eon window. In workspace mode Eon supplies the tabs, pane
order, selection, and popups; Venus draws the visible scene.

### One look, one meaning

Visual styling across Venus chrome (tabs, Eon Bar widgets and hints, chips,
Agents sidebar, inbox, dialogs, pickers, and status badges) follows two halves
of one rule:

- **Different meanings look different; one style never carries two meanings.**
  Navigation, content items, cross-surface links, interactive actions,
  read-only status readings, live vs stale state, focused vs unfocused state,
  and attention markers must be visually distinct so a person never has to
  guess what an element is or does.
- **Same meaning, same look.** Elements that play the same semantic role across
  surfaces share one structure and visual treatment rather than inventing
  per-surface styles.

Reviewers check Venus and UI diffs against both halves of this rule.

### Chrome palette

Venus generates its built-in dark and light chrome palettes from calibrated OKLCH
stops. The dark palette preserves the previous RGB values except for the minimum
neutral-outline correction needed for 3:1 contrast on bar-widget fills. Shared neutral hue and
chroma, the mint accent, and semantic color families supply both appearances;
light uses its own lightness placements along those families. Colors are gamut
mapped into sRGB before contrast is resolved on the actual RGB8 values.

The generator enforces the pair table in `src/render/palette.rs`: text is at least
4.5:1, non-text marks and outlines at least 3:1. Quota/load colors retain their
stricter 4.5:1 floor on the chip fill, including every reachable interpolated
color. Alias roles share the union of their constraints. Unsatisfiable recipes
fail rather than return a palette below target.

`Palette::builtin` exposes shared named colors for each appearance;
`Palette::contrasts` reports the declared pairs, targets and computed ratios.
The public `contrast_ratio(Color, Color)` measures arbitrary drawn colors.
Attention pair measurements include the existing adaptation to opaque backing
colors. Arbitrary terminal fills, configured focus colors and translucent cards
retain their existing draw-time adaptation and contour rules. Badge contrast is
resolved before stale dimming and animation opacity; the palette table does not
certify every faded or antialiased pixel, image color or wallpaper.

The renderer currently uses dark. Configuration, selection/live switching,
per-mode default focus color, terminal defaults and installed light-surface proof
remain the theme follow-up beads' scope; a generated light palette does not prove
those integrations.

### Eon Bar

- Tabs show their one-based position and the directory leaf or `/` from Eon's tab
  launch directory. Long labels use middle ellipsis; hover shows the full path.
  Selection brightens the tab and its whole label; resting tab numbers are dimmer
  than their names. Keyboard focus adds a mint outline.
- Tab pills and quota, CPU, RAM and disk widgets share one height and
  centre line, starting half the card-title height below the window top. The
  allocated card areas start lower so the tops of the card title tabs sit one
  card gap below the pills. This extra space yields first on
  short windows, before the bar's top gap and pill height. Widgets use filled
  capsules in the unselected-tab fill, with neutral outlines and status dots.
  The read-only session label uses the idle fill with no outline. Its tooltip
  names the configured Sessions shortcut, and it is static text in the
  accessibility tree. The header controls share their centre.
- The Eon logo, in its own colours and two logical pixels shorter than the tab
  pills, leads the bar before the session label and tabs. Its centre is as far
  from the window's left edge as the bar's centre line is below the window top,
  and the next item starts as far after it as it is from the left edge. With a
  running-windows summary it is the **Window menu** button, with hover,
  pressed and keyboard-focus feedback and an accessible name. It keeps its slot when tabs overflow and tabs scroll beside it.
  Quota chips and the session label yield before the icon. Only a tiny width
  that cannot fit the icon, the minimum tab area and the trailing controls
  hides it; existing minimum geometry sets that threshold. Without a readable icon from Eon there is none and no gap.
- The Window menu opens by clicking the Eon icon, activating its accessible
  button, or pressing F6 then Tab to focus it and Enter or Space. It shows this
  window's name, ID and live-terminal count, Detach and Quit, and the other
  running windows with their counts and a Quit action each. These are Runtime's
  running-window facts; unknown counts and unresponsive windows say so. The
  menu stays available with shortcut hints and the sidebar off. Its icon keeps
  the minimum-width rule above. The hints-bar version is read-only.
  With Commands enabled, **Updates** opens that configured popup; search
  `update` to check or install through the product CLI's target and consent
  flow. It shares pointer, keyboard and accessible menu activation.
  Pointer activation waits for release over the pressed row; hover never scrolls.
  Arrow keys or Tab/Shift+Tab choose an action; Enter or Space activates it.
  Escape or a press outside closes the menu without activating what is behind
  it. Longer lists scroll; accessible buttons retain their target identities
  as windows appear or disappear. Detach keeps the window's terminals running.
  This window's Quit uses the existing busy-terminal prompt. Another window's
  Quit always confirms its name, ID and count before running
  `eon window stop ID --generation GEN --json` with the full typed ID and exact
  confirmed generation, so only that generation stops and any sibling started
  in the same namespace keeps running. ID and count have their own confirmation
  rows, and only the name is clipped. An ended target dismisses its prompt, and
  failures appear as a local notice. `eon window ls` reads the inventory,
  `eon quit` quits the caller's window, and `eon window stop ID [--generation GEN]`
  quits an addressed window or exact lifetime. Detach and opening this native
  menu are local view actions.
- New tab sits beside the last tab and pins to the tab-region edge when tabs
  overflow. Shortcut help, a plain `?`, then Close stay at the right. New tab,
  help and Close share their hover, pressed and mint keyboard-focus treatment;
  after a chip or reading, the button keeps the space chips keep
  between them. Close's `×` lies as far from the window's right edge as from
  its top. A small empty area lets users drag an undecorated window without
  taking clicks from tabs or controls.
- While input lock is active, the Eon Bar shows a read-only **LOCKED** badge
  just before Shortcuts. Its accessible description names the configured
  unlock chord. Other optional bar items yield before the badge. If the badge
  cannot fit beside the minimum tab area and the controls, it disappears
  whole. Shortcuts remains available from the bar and shows which key resumes
  Eon shortcuts.
- Codex and Claude facts show one read-only chip per window, five-hour then
  seven-day, each with its provider's mark (the monochrome OpenAI Blossom, or
  Anthropic's unaltered Claude Spark in Clay `#D97757`),
  its elapsed/total window position and remaining percentage. A window without
  a reset shows no position. Accessibility names the provider and that window,
  its remaining percentage, and how far into it the observation is, or that its
  reset time is unavailable. Hover lists the provider and window, then when it
  resets in local time, in the clock's time zone: the time alone today (`Resets
  at 18:30`), with the weekday within the next six days (`Resets Tue 18:30`),
  and with the date after that (`Resets 14 Nov 18:30`), so it stays right
  however old the reading is; `Has reset since this reading` once that time has
  passed, with no pace line then, or `Reset time unavailable`. Without a local
  time zone hover leaves the reset out, as the bar leaves out the clock. A hover
  shown across midnight keeps its wording until the bar next redraws, and the
  next hover reads the new day. Claude's model-scoped weekly
  windows follow its unscoped chips, one chip each in EONW order, with the
  scope before the position (`Fable 3d/7d 60%`); hover and accessibility name
  it, as in `Fable-only 7d window`. Chips disappear one by one, the one
  closest to the tabs first, before tabs, controls or dragging lose space.
  `old` stays visible on every stale chip; blocked and unknown Codex
  observations show one chip with their state. Missing facts and transport
  loss remove the affected chips.
  A window whose length is not a whole number of hours shows it in exact
  minutes, such as `90m`. A stale chip that cannot fit its label with `old`
  disappears rather than drop `old`. Hover and accessibility never show raw
  epoch timestamps.
- Google quota uses one read-only chip for each selected active model-group
  window, shaped like the Claude and Codex chips: Google's unaltered Gemini
  symbol, then `<position>/<duration> <remaining>%`, omitting the position and
  slash without a reset. The `Gemini Models` group's chips carry the bare symbol. Every other
  selected group's chips lead with the group's initial; when selected groups
  share an initial, each gets that initial numbered by its order among them in
  the configured widgets (`G1`, `G2`), so every selected group stays distinct. A stale chip retains `old`.
  Hover and accessibility identify Google's model group, period, remaining
  allowance, reset availability, local read time and freshness. Read time means
  the successful reader's completion, shown as a local date/time and UTC offset;
  without usable local time it says `Read time unavailable`. Disabled and missing
  windows have no chip. Chips follow the configured order and existing whole-chip
  hiding, window-menu room and tab/control priority. Google-only updates preserve
  navigation and coherent workspace notices. Workspace transport loss clears
  Google presentation with the other quota facts. The Gemini symbol keeps its
  supplied colours and transparency untinted in the same icon slot, padding and
  shared chip styling as the other provider marks.
- Quota, CPU, RAM, disk and GPU chip text stays neutral, at least 4.5:1 on the
  chip fill. System icons are neutral; provider marks keep their brand colours.
  A filled level dot sits at the right, centred on the shaped text ink. Its
  diameter is half the text padding and its text gap one third (6 and 4 logical
  pixels at default typography), rounded to physical pixels with a snapped
  origin. Measurement and drawing reserve the same space even when no dot is
  judged. One fixed recipe bounds supported layouts and keeps bar readings
  coherent; there is no separate widget style setting or progress meter.
- Each chip has a neutral CARD_OUTLINE capsule stroke; only Critical changes
  it to red. The stroke is 1 logical pixel, rounded to whole physical pixels
  with a minimum of 1, and its bounds snap to pixels. Normal readings have a
  neutral dot. Yellow, orange and red dots stay separate from mint keyboard
  focus. These read-only chips cannot take keyboard focus.
- Fresh quota with a reset grades the dot by pace once enough history has
  accumulated in the window: at least `min(duration / 10, 4h)` elapsed (30m for
  a 5h window, 4h for a 7d window) and either at least 5% used or 20% of the
  window elapsed, projecting the observed average rate linearly to reset. Before
  that the dot is a hollow ring in the neutral dot colour, at the dot's size and
  place, and hover says `Too early to judge pace`. When a provider moves a
  window's reset time materially before expiry (beyond
  `min(duration / 20, 5m)`), Venus drops prior usage and measures elapsed time
  and usage from that re-anchored reading instead. Venus tracks these reset
  anchors in memory per running window:
  tracks survive transient reading blips (missing provider, `Blocked`,
  `Unknown`, or reset-less snapshots) until the window expires, while a window
  opened after a reset has already moved does not see the prior reset
  (supervisor-side persistence belongs to `eon-9mzm5`). Judged quota dots follow
  a continuous scale from deep green with at least 10% of the window to spare,
  through lighter green on pace, yellow at 5% projected shortfall, orange at 10%
  and red at 25% or more. Colours interpolate between anchors. Only the red
  anchor also colours the outline. A window of a day or longer that would leave
  25% or more unused at reset has a blue dot instead of a green one. The dot and
  the hover use the same rounded number. It is rounded to 5 percentage points, or
  to the next multiple of 5 that covers the error of a whole-percent reading
  (`100 / elapsed%` points without a moved reset). Shorter windows keep the
  green dot and show the number on hover only. Exhausted fresh quota (0%
  remaining) is always judged and keeps at least a yellow dot, including close
  to reset or right after a reset move, without automatically becoming Critical.
  Stale, reset-less, blocked and unknown quota has no dot; its reserved width
  stays. Hover and accessibility describe pace in words; the numeric label
  reports remaining quota, not severity. After
  reset, hover drops its pace line; the dot and accessible description still
  reflect the reading. Status colours keep at least 4.5:1 on the chip fill.
- The CPU and RAM chips show whole-machine use as an icon and a percentage,
  such as `12%`, refreshed every 2 seconds. CPU covers the last 2 seconds and
  first appears 2 seconds after the window opens; on macOS user, system and
  nice time count as busy. RAM is MemTotal minus MemAvailable over MemTotal on
  Linux, and Activity Monitor's Memory Used over physical memory on macOS, and
  appears with its first reading, when the window opens. The icons are Symbols
  Nerd Font's `nf-oct-cpu` (U+F4BC) for CPU, `nf-fa-memory` (U+EFC5) for RAM
  and `nf-fa-hard_drive` (U+F0A0) for disk, drawn from that bundled face
  whatever the terminal font and its fallbacks; hover and accessibility name
  each reading in words. Percentages use the interface font, like quota chips
  and tab labels. Each reading reserves the widest percentage from 0% through
  100% for that font and scale, so its slot keeps that width at every reading,
  including 100%. Chip widths and neighbouring items never move as readings
  change. Each reading or quota icon is centred in a font-size square at the
  chip's left inset. The label starts one shared gap after the square (6
  logical pixels). Each icon keeps the same inset inside its chip.
  Accessibility says, for example, `CPU use 12% across 16 logical CPUs, over
  the last 2 seconds` and `RAM use 43%, 13.5 GiB of 31.3 GiB`; hover lists
  `CPU` then `16 logical CPUs`, and `RAM` then `13.5 GiB used of 31.3 GiB`, the
  same use the percentage comes from. A reading that cannot be taken
  shows no label, never 0%, until the next valid one. Other platforms show
  neither label. CPU hover's title appends the CPU name when available, as
  `CPU · 13th Gen Intel Core i5-13450HX`, with `(R)`, `(TM)` and `(C)` marks
  removed and spaces collapsed. The name is read once: Linux's `/proc/cpuinfo`
  `model name`, macOS's `machdep.cpu.brand_string`. The logical-CPU count line
  adds ` · 59 °C` when Linux hwmon exposes coretemp's `Package id 0` or
  k10temp's `Tctl` (or `Tdie` without Tctl); ACPI and board sensors are not CPU
  readings. macOS has no temperature reading. After the average, hover lists
  the busiest logical CPU over the same 2-second interval, `CPU 3 at 97%`,
  numbered from zero, then `Load 1.2 over 1 min`, from Linux's `/proc/loadavg`
  or macOS's `getloadavg`. A changed online CPU set or invalid per-CPU delta
  omits the busiest line; an unavailable detail omits only that detail.
  Accessibility appends the same name, temperature, busiest CPU and load,
  separated by semicolons.
- The opt-in GPU chip uses the bundled Symbols Nerd Font's expansion card
  (`nf-md-expansion_card`, U+F08AE) and the shared reading chip layout.
  It shows the busiest available NVIDIA GPU on Linux, with every discovered
  GPU's measured name, PCI address and reading in hover and accessibility.
  A suspended NVIDIA GPU displays `0%` and `asleep, not queried`, with no actual
  measurement. A missing or failed reading contributes no percentage; if no
  valid or suspended NVIDIA GPU remains the chip is absent. Unsupported Intel
  and AMD devices can appear in the hover but supply no utilization. The chip
  has no actions and a neutral outline. It yields before disk, RAM and CPU
  irrespective of configured display order. Eon's `gpu_interval_seconds`
  sets the vendor query interval for all Eon windows sharing an
  `XDG_RUNTIME_DIR`, rotating one NVIDIA device per interval. Sysfs/cache
  refresh every two seconds keeps sleep status current
  without a vendor query. Occluded windows stop scheduling these reads and
  refresh when visible again, subject to the shared query interval. Sampling does not use Venus's
  rendering adapter name. CLI/JSON parity for this sample belongs to
  `eon-agent-parity-a9g0.12`.
- The disk chip shows, as its icon and a percentage, the used share of the
  filesystem holding the path Eon's `[bar] disk_path` names, by default the
  home directory, as GNU df computes it from `statvfs` on Linux and macOS: used
  blocks over used plus available ones, so space reserved for root counts as
  neither, rounded up. It appears with its first reading when the window opens
  and refreshes every 30 seconds, since disk use changes slowly. The reading
  runs off the window's thread, so a slow or hung filesystem never freezes the
  window; the chip keeps its last reading meanwhile.
  Accessibility says, for example, `Disk use 80% of 929.4 GiB on /, 181.2 GiB
  free`, and hover lists `Disk · /` then `181.2 GiB free of 929.4 GiB`, naming
  the topmost directory above the path on the same filesystem (device),
  usually its mount point, or the path itself when that cannot be found.
  Sizes keep one decimal, like RAM's. A path that does not exist, or a
  reading that cannot be taken, shows no label, never 0%, until the next valid
  one. Other platforms show no label.
- CPU, RAM and disk dots share three inclusive use grades: yellow from 60%,
  orange from 75% and red from 90%, with a neutral dot below 60%. Only Critical
  also turns the outline red. The grade follows the
  whole percentage displayed, so CPU bursts show. A supported Linux CPU
  temperature also colours the CPU dot orange from 85 °C and red from 95 °C,
  using the stronger temperature or utilization severity. Hover adds
  `Running hot` and accessibility appends `; running hot` at either thermal
  level. Each chip names yellow as `Elevated use` in hover and `: elevated use`
  in accessibility. CPU names orange `Under high load` and red
  `Under heavy load`; RAM names orange `Under pressure` and red
  `Under heavy pressure`; disk names orange `Filling up` and red `Nearly full`.
  Accessibility uses the same words in lowercase after a colon, so colour is
  never the only signal. CPU also gives its average over the last 30 seconds:
  accessibility appends `; 45% on average over the last 30 seconds`, and hover
  lists `45% on average over the last 30 s` before the load line. The average
  needs a full window of unbroken readings, so it starts over after a failed
  reading or a stall. Yellow, orange and red are the quota pace scale's, at
  4.5:1 or more on the opaque chip fill, including over light terminal themes.
  Eon's `[bar]` sets each chip's notice, warning and critical percentage and
  the averaging window; equal percentage levels select the stronger grade.
  macOS uses the same levels.
- The clock shows local 24-hour `HH:MM` and changes within a second of each
  minute; after suspend or a system clock change it corrects within a minute.
  It sits at the left end of the bottom shortcut hints, one padding from the
  window edge, as plain text in the version label's terminal monospace and
  softened cyan, with no outline, on the version's row, as far from the left
  edge as the version ends from the right; it is five cells of terminal
  monospace wide so it never shifts the keycaps; it hides with the hints, and
  in windows too narrow for it beside their keycaps once the version has
  hidden. Its hover opens above it.
  Accessibility names the time, date and UTC offset, such as `Local time 14:05,
  Wednesday 21 October 2026, UTC−03:00`; hover lists the date then the offset,
  `Wednesday 21 October 2026` and `UTC−03:00`. When the local time zone
  cannot be determined, no clock shows, never UTC in its place.
- The version label names the supervising Eon that serves the window: alpha
  reads `EON α0.1.24`, beta `EON β0.2.0`, and stable `EON 1.0.0` with no
  symbol. The stage comes from immutable product build metadata, independently
  of the version number. Stage and version share regular
  terminal monospace and softened cyan, at the right end of the bottom shortcut
  hints, one padding from the window edge; it hides with the hints, and in
  windows too narrow for it beside their keycaps. Hover and the accessible name
  spell out the stage: `Eon alpha 0.1.24`, `Eon beta 0.2.0`, or `Eon 1.0.0`.
  Hover opens above the label. Updating the installation does
  not relabel a running supervisor. A version from an older supervisor without
  stage metadata stays unmarked, including after reloading Venus. Without a
  version from Eon, no label shows.
- Each item's hover is a short list, one fact per line: the first line names
  the item, except the clock's, whose date is self-evident, and the rest give
  only facts its chip does not show. Normal states stay quiet; stale data,
  blocked or unknown permission, high load, memory pressure and a filling or
  nearly full disk each add their own line. A quota hover reads, for example,
  `Codex 7d window`, `Resets Sun 21:00`, `Runs out about 1d18h before reset`
  (or `About 45% will go unused at this pace`, `Lasts until reset at this pace`
  when that share rounds to zero, `Too early to judge pace`, or
  `Used up until reset`), then `Data is stale`, `Permission blocked` or
  `Permission unknown` when so; blocked and unknown observations have no window,
  so their first line is `Codex quota`. Accessibility keeps one sentence per
  item with every fact, including what
  the chip shows.
- Eon's `[bar] widgets` chooses which of these items show and their order, left
  to right between the drag region and Shortcuts; the clock always sits at the
  left end of the shortcut hints and the version at their right end. By default
  the order
  is Codex 5h and 7d, Claude 5h and 7d then its scoped windows, CPU, RAM, disk,
  clock and version. A left-out quota window takes no room and is excluded from
  header fitting. `_5h` and `_7d` select only unscoped windows
  of those durations, and `claude_quota_scoped` selects every model-scoped
  Claude window. Codex's 5h widget also shows its one blocked or unknown
  observation when no windows are available. A left-out
  item has no chip, hover or accessible node, and a left-out CPU, RAM, disk, GPU or
  clock is never read and never wakes Venus. Accessibility order follows the
  visual order, so screen readers meet the clock after the panes, before the
  hints. The header items use only spare drag-region space and keep its minimum.
  Whatever the order, narrow windows hide GPU, disk, RAM and CPU, then whole quota
  chips, the chip closest to the tabs first. Quota chips yield before the session
  label and the Window-menu icon; tabs retain their minimum area and trailing
  controls retain their room. The icon keeps its slot while tabs overflow and
  scroll, disappearing only at the tiny-width limit described above. Fitting
  measures only selected chips' displayed text, so values and window positions
  can change which chips fit.
  No widget has an action or keyboard focus target, and none drags the window.
  Quota-only updates preserve navigation state and coherent workspace notices.

### Panes and popups

A tab shows one to four equal-width columns side by side. In each column one
pane expands in a vertical stack while every fitting pane header stays
visible. Each pane is its own rounded card, stacked without gaps in its
column's allocated card area. Even outer gaps surround and separate the
allocated column areas. Collapsed panes show a rounded title edge with corners turning toward the
expanded pane and sides continuing to the next card in that direction. The
expanded pane has a full rounded frame. Pane titles sit in a continuous raised
header band with controls at the right; the column card's top line above the
first pane carries its Stack tab. The final collapsed title keeps a compact gap in the bottom edge.
`border_width` sizes neutral outlines; `focus_border_width` sizes the selected
pane's outline. The visible shortcut footer sits bare in the margin below
the allocated column areas.
Selection, hover, and keyboard focus have distinct fills or outlines.

With pane frames on, each column has one continuous terminal-background fill,
from its Stack tab's contour down to the column's rounded bottom.
The last collapsed pane's label sits in that bottom edge, closing the stack with
one line. At the unscrolled bottom, columns and the Agents card share one snapped
painted bottom line. Its inset is half the title height, bounded by terminal
bottom padding minus the widest stroke, so frames stay clear of grid cells.
After resize rounding, the shared line moves outward as needed to leave a
full stroke beyond every visible terminal grid, within the allocated bottom.
A last expanded frame ends there inside its bottom padding when space permits.
When collapsed rows follow it, the expanded frame's painted bottom instead
sits one title row above the next label line. The same padding and rounded grid
bounds limit how far it rises; its rounded joints and the rows' sides meet
the raised edge. The column keeps its continuous background fill.
While a resize is pending, both edges also clear the retained frame's displayed
rows; the full rise returns when the resized frame arrives.
If a short, scrolled viewport cannot fit its bottom stroke below the grid, the
stroke stays below the grid and the card clips it. Terminal layout,
grids, header bands, hit targets and AccessKit bounds stay unchanged, as do
popup and frameless paint.
Last collapsed labels center on the line, clamped so their text boxes end at
or above the bottom of their unchanged title bands.
The Stack band, stacked title rows and the space between cards share the
expanded terminal's background colour and opacity. Pane header bands, including
lone and zoomed panes, keep that shared fill; terminal edge colours never extend
into header chrome. Outside the shared title contour and outer corners, the gaps and
footer stay the opaque bar colour. The Agents fill follows the same contour.
Header scrolling keeps the fill's top fixed. Frameless mode keeps terminal
background strips across the window below the bar, including the sidebar and
footer.

Each column card's top line carries a Stack tab, labelled `Stack` when the tab
has one column and `Stack 1`, `Stack 2`, ... from left to right when it has
several; Stack N holds the panes whose `column` is N in `eon session --json`.
The Stack band is one title row plus the tab's rise, a third of the title
padding (24 px at the default font). A first collapsed pane's title row starts
that far below the band's top (14 px below the Stack line at the default
font). The expanded pane's framed header, a lone and a zoomed pane's included,
has one continuous raised band: the edge runs straight over the fitted title,
empty middle and right action group between rounded outer corners. A collapsed
pane shows its title and any visible buttons in gaps in its row's line. The
last collapsed title sits in the column's bottom edge. When room permits, the
expanded band starts one collapsed row's height below the line of the
collapsed title above it, or below the Stack line when the first pane is
expanded (20 px at the default font), including a lone or zoomed pane. For the
first expanded pane, the space needed for that top gap precedes its header and
the remaining reserve follows its terminal. A column's terminal keeps one
height whichever pane is expanded. Tight text or stroke clearance leaves the
expanded title in a compact gap. The column's sides run from the Stack line
down to the first pane's rounded top corners in the neutral border colour and
width, even while that pane is selected. Headers scroll below the band. On a
window too short for the band, a first header and one padded terminal row, the
band yields whole and the label goes.

Each pane header reserves a right action group: Zoom (`□`, Restore `▣` while
zoomed) and Close (`×`). Only the tab's selected pane draws the buttons and
accepts clicks on them, except that a one-pane Stack always retains its
buttons when they fit. Moving keyboard focus to the Agents sidebar or away
from the window keeps that selection. A click in a hidden button's reserved
space selects the pane; a second click can activate its button. The title and
scrollback indicator still fit to the left of the reserved space, so hiding
buttons never shifts the title. The expanded pane's framed header keeps
visible controls in its band; collapsed rows use gaps in their lines only
for visible controls, and frameless headers keep them inline.
Both controls disappear together if two full targets cannot fit; tight
clearances retain a compact gap. Stack, Agents, popup and
dialog headings have no pane actions, and a popup covers the underlying headers.
Popup and Agents headings have a Hide button of their own, and each Stack tab
a Close button; both are described below.
Hover and press highlight the individual button. A one-pane tab keeps a dimmed,
disabled Zoom button in its slot.
Pane IDs and names adapt to the column's terminal background and opacity. A
bottom-edge title uses the opaque frame colour when its text needs one backing.
Hover uses the title pill's opaque fill for text contrast.

F6 cycles to pane chrome. Tab and Shift+Tab cycle the selected pane's title, Zoom
and Close, skipping disabled Zoom, then the selected Stack's Close while it
shows; Enter or Space activates a button. Up/Down
select another pane and return focus to its title. Action focus uses a transient
accent pill outline. Zoom first selects the named pane if necessary and then uses
Alt+Shift+Z's local view behavior; another action or zoom toggle cancels a pending
selection. Close targets its own pane exactly as Alt+W does, with the same
final-pane confirmation. When Close removes the focused button, keyboard focus
returns to the terminal. Escape cancels the prompt. Enter closes its held target.
Agents can use `eon pane close PANE`; zoom is window-local view state.
AccessKit retains both actions on every laid-out pane header whose targets
fit, including headers whose mouse buttons are hidden.

`[panels] heading` selects the heading position for Stacks, popups, Agents and
native dialogs. `"notch"` keeps the double notches described below.
`"connected"` (the default) joins them with a straight top edge at notch height
and the card's usual rounded outer corners, enclosing the existing title and
actions without a heading fill or separator. Titles, action targets, terminal
rows and pane header bands keep their positions. Tight headings retain the same
compact fallback.
The raised top outline stays neutral at `border_width`; the selected pane's
focus colour and width begin below the existing card-corner join. With pane
frames off, Stack and Agents labels remain plain; popup and dialog frames follow
the selected position. The setting applies when a window opens, reopens or
reloads with `eon window reload ID`.

A recovered tab without a live target is labelled Saved. A stopped terminal
heading shows whether the run ended or its Start was unconfirmed. A surviving
popup whose catalog entry disappeared keeps its saved title with a missing
catalog label. The accessibility tree exposes the same recovery states.

Popup and Agents headings have one Hide button (`–`) at the right, with the
name to its left. In the notch position, the button sits in a second notch
mirroring the title's. The popup's
button hides the shown popup exactly as `eon popup hide POPUP` does, and the
Agents button hides the sidebar as Alt+Shift+H and `eon sidebar hide` do. Hover
fills the button's pill, a held press turns it accent, and releasing over it
activates it; a press held while another popup takes the heading does nothing.
With pane frames off, the popup keeps its selected heading outline, and the
Agents button shows beside its plain label with no notch or outline. With
frames on, a heading without clearance for its tab keeps a compact title and
the button sits in its own gap in the top edge. A heading too narrow for a
full button shows none. With keyboard focus in the sidebar, Tab and Shift+Tab
move between its rows and Hide, Enter or Space activates it, and Up or Down
returns to the rows. F6 skips a sidebar with no rows, so Hide has no keyboard
stop there and Alt+Shift+H hides it. The popup's button has no keyboard stop.
Most popups still hide on their own shortcut; Sessions' key confirms its
selection instead, and quick search and Files switch to each other. Screen
readers list `Hide popup <name>` and `Hide agent sidebar` as buttons.

Each Stack tab has one Close button (`×`); the label fits to its left. In the
notch position, the button sits in the right notch. Every Stack shows it unless
a pane is zoomed or the tab is too narrow for a full button; with pane frames
off it sits beside the plain label with no notch or outline. Close always asks
first, whatever the Stack runs, even for one idle pane, and whatever
`warning_close_last_tab` is.
The prompt lists every terminal the close would stop, one row each, marks the
ones still running with `· running`, and for the last Stack of the last tab
says that it closes the session or quits the window. Esc keeps the Stack.
Enter closes exactly the listed terminals. It is ignored for the first moment
(400 ms) after the list appears, so a key pressed before the list could be
read never confirms it; press Enter again. If the Stack changed while the
prompt was open (a pane joined or left it, or the close became a final one),
Enter stops nothing and the prompt shows again from the new list, starting
"This Stack changed.". Tab reaches the selected Stack's Close after the
pane's own buttons; Enter or Space activates it and Up or Down returns to the
pane title. After a confirmed close, keyboard focus returns to the terminal.
Esc leaves focus where it was. Screen readers list `Close Stack` or
`Close Stack N` as a button on every visible Stack and can focus any of them.
Agents read the same list with `eon column close PANE --json`, which stops
nothing.

The expanded pane's header uses the continuous band above; collapsed pane
titles sit in their row's line. Stack tabs, popups, Agents and
native titled dialogs share a fitted tab style. Their outline rises seamlessly
from the left border over the fitted name,
then returns into the top edge with a tangent S curve spanning 1.5 times its
rise. The curve begins beside the visible text, including after truncation.
Stack, popup and Agents tab tops sit one card gap (8 px) below the bar's pills.
Popup, Agents and dialog tabs add no height or terminal rows inside their cards.
Each pane header uses the shared title row height. A Stack with several panes
reserves half a title row plus one tab rise (14 px at the default font) from
the terminal. A lone or zoomed pane reserves only half a title row (10 px at
the default font), costing about one terminal row. Multi-pane terminal
capacity is unchanged by the first-pane gap.
The reservation yields before the last padded terminal row on short windows.
A tab keeps its stroke clear of text and neighbouring chrome; where that
clearance cannot fit, the title keeps a compact gap in the top frame line.
A title is omitted only when it cannot fit. A tab keeps full accessibility
names and adds no input targets other than the Hide and Stack Close buttons
above; decorative
pane caps outside a header row do
not extend that row's click or accessibility bounds. The Stack label is a visual
heading only. Keyboard title focus colours the title's span of the continuous
pane edge; hover fills a rounded title pill. Button focus uses its accent pill
outline. Compact and frameless titles retain their focus pill.
Popup tabs keep their outline with pane frames off; Stack and Agents labels show
plain then, and the Stack band stays reserved. A Stack label uses the light
primary role on a light card, reading at 4.5:1 over both desktop extremes (or
the terminal's nominal colour when no fill-free ink clears both), and takes an
opaque bar fill only when a compact framed title crosses the frame edge. Dialog tabs stay inside
their existing dismissal bounds and use the dialog's opaque background; other
tabs inherit their terminal background colour and opacity.

Native list dialogs share one layout: Shortcuts, the Window menu and the quit
and close prompts.

- **Size.** Each dialog is sized to its content and centred between the Eon
  Bar and the hints bar while the window has room.
- **Rows.** Each label column is as wide as the widest label in it.
  Descriptions start after it and wrap in place at the width they draw in.
  Each row is as tall as its shaped lines, about 1.3 lines for one line, on
  whole pixels. Columns never pass the dialog's edge: a heading wider than
  the room left is clipped.
- **Columns.** Shortcuts flow their sections into the fewest balanced
  columns, up to three, that show every row without scrolling. A section
  continued in the next column repeats its heading.
- **Arrow keys.** Opposite arrow keys share one row unless a popup takes
  either key.
- **Scrolling.** Rows scroll only in a window too small for them. Only then
  does the Shortcuts footer mention scrolling.
- **Attention inbox.** It keeps the full height between the bars for its own
  rows.

Visible headers pair Eon's opaque pane
identity with Orbit's working directory. Home displays `~`, and its descendants
use `~/`; without `HOME`, paths stay absolute. Every column's expanded pane
presents live, unless Alt+Shift+Z shows the selected pane alone across the tab;
only the selected pane receives input. Ctrl+Alt+M adds
another column unless one would get fewer than 40 terminal columns.

Zoom shows one rounded card with the selected pane's label in its top edge,
including in a one-column tab with several panes. The other panes keep running
at their last sizes. Changing the active tab, selected pane or pane/column layout
ends zoom; toggling it again restores the columns at the current window size.
A one-pane tab refuses the toggle with a notice. The Restore mark `▣`, shared
with the pane header button, follows the tab's name in its label colour and
on the same baseline; it participates in tab width fitting. The marker
and `, zoomed` accessible name show while zoom is visible, and the pane panel
is named `Zoomed pane <label>`. Popups cover zoom and hide its marker until they close.

A fresh session or tab can begin with its Files popup, on quick search, and no
pane. Popups draw as one card over every column, with Eon's logical margins
around their terminal. Tabs remain available. A surviving tab without panes
shows the popup selected by Runtime. Focus may rest on the tab while its
terminal attaches. Hiding a keep-alive popup in a tab without panes leaves it
shown. A last-pane close in the only tab can leave a busy popup running. Its
confirmation asks whether to close the pane and names the possible effect on
the session or window.
Venus recovers retryable socket loss and detaches without ending Sessions.

The cursor tail follows pane, column and tab switches and workspace layout
changes within the window; only the selected column draws it. During
attachment it waits without drawing the old pane; motion resumes toward the
new pane's fresh cursor. Failures, hidden cursors,
focus loss, occlusion, native resize, and GPU recovery reset the effect.

### Window background and decorations

Eon workspace windows have no native title bar; the Eon Bar's empty area moves
them. eonbase keeps the desktop's decorations unless started with
`--no-decorations`.

Background opacity, Eon's `background_opacity`, applies to each terminal's
default background, including later default-background changes from the program,
to terminal padding, to the title rows and card gaps that share that background
(Panes and popups, above), and to the agent sidebar card, which takes the
background of the terminal in the leftmost visible column. A bare Venus launch
is opaque. Hovered and keyboard-focused agent rows stay opaque. Explicit cell
backgrounds, selection, inverse video, notices, focus outlines, text and the
cursor keep their own
colours, and the Eon Bar stays the opaque bar colour. With pane frames on,
so do the gaps and footer outside the
cards; with them off, the frameless terminal-background strips below the bar,
sidebar and footer included, take this opacity. See-through areas still take
clicks and keys, and accessibility is unchanged. A display that cannot present
premultiplied transparency refuses a translucent window before showing it rather
than drawing it opaque.

Background blur, Eon's `background_blur`, asks the compositor to blur what
shows through translucent pixels before the window first appears. It is
independent of opacity: an opaque background hides it. The compositor decides
whether and how strongly to blur; one that does not support blur ignores the
request, and the window still opens.

## Agents sidebar

The Agents heading uses the light primary role when it sits wholly on a light
card. It and the popup title adapt to terminal colour and opacity, with an
opaque bar fill when ink cannot stay legible across the translucent card or
the compact framed title's edge. Tab-group labels and the empty-sidebar hint
take the light palette's roles on a light card and read at 4.5:1 over both
desktop extremes, falling back to the terminal's nominal colour when no ink
clears both; on a dark card they keep the dark roles against the terminal's
nominal colour.

Sidebar and attention inbox rows identify Claude Code with Anthropic's standalone
Clawd symbol, Codex with OpenAI's official full-colour Codex app icon
(`codex-app-ga-logo.dfddfb85d7.png`, unaltered), OpenCode
(`app: "opencode"`) with its official transparent mark, and exact Antigravity
(`app: "antigravity"`) with Google Antigravity's official full-colour icon
(`Icon`), unaltered and without an app tile. When a mark falls below 3:1
against its row (Codex on a light card, for example), a thin silhouette halo
in black or white sits behind it, preferring the side that contrasts with the
mark when it meets 3:1 against the row. A dark card judges this against its
nominal colour, as card text does.
The complete canvases scale proportionally inside the row icon slot. Claude Code,
Codex, and Antigravity retain their supplied colours and transparency and are
never tinted. OpenCode alone selects the vendor's light or dark variant whose
outer stroke contrasts best with the row background, including its hover or
keyboard-focus fill. App marks are not dimmed when the record is stale.
The state glyph carries stale dimming.
Eon Bar quota chips retain their provider marks: the Claude Spark, OpenAI
Blossom (`EON-D3`), and Google's official unaltered Gemini symbol on Google
chips. Antigravity rows keep the untinted Antigravity icon, and no agent row
shows the Gemini symbol. Other app identifiers retain their existing label behavior.

Wheel and touchpad movement over the card scroll overflowing rows, using the
attention inbox's three cell heights per wheel step and direct pixel movement.
Scrolling preserves keyboard focus; keyboard navigation reveals its row.
Attention refreshes keep a viewport at the start pinned there, so new attention
at the top stays visible; otherwise they anchor a surviving visible row.
A thin neutral thumb, without a track, shows only during overflow. It sits in
the gutter between row bounds and the card edge, clear of row outlines and
popup markers. Its size and position reflect the viewport; its secondary text
colour adapts to 3:1 contrast against the sidebar background. The thumb shares
the inbox's scale-based dimensions and capsule shape and is an indicator.

An agent row uses the pane's pinned name when it has one, ahead of the agent's
own reported name. The app icon stays beside it. `eon pane rename` sets or clears
that pin; without one, rows keep their existing fallback: Claude Code's reported
session name, then the record title, then the app name (`Claude`, `Codex`,
`OpenCode`, `Antigravity`, or the reported app verbatim), else `agent`. Other apps' terminal
titles are not session names. With no record and no pin, the row says `status unavailable`.

The attention inbox uses the same name for panes in the shown session. Rows of
another session retain the reported-name/title/app fallback because the queue
carries no pane pin. Popup agents have no pane pin and keep that fallback too.
Rows retain their state, app icon, age, source pane ID or popup label and
needs-input message; their accessible names include the pin when present.

A sidebar pane row's second line ends with the pane's tag (set by `eon pane
rename PANE NAME --tag TAG`), in the line's muted colour, after the age, the pane
ID and any `+N` or `status stale`: `1h · p25 · eon-igae.25`. A pane without a
tag keeps the line unchanged. When the line does not fit, only the tag shortens,
keeping its start and end around `…` as tab labels do; the age, pane ID and
other items always stay whole, and a tag with no room even for `…` is left out.
The tag is plain text and is never read as a Beads ID. The row's accessible name
adds `tag eon-igae.25` after the pane ID, with the whole tag. Popup rows and the
attention inbox show no tag.

Popup-source rows from the shown session in the sidebar and attention inbox use
the same fill as pane rows. Two thin overlapping rounded-square outlines form
a window mark larger than the label text at the padded right edge, vertically
centered across the row; title, detail and message text stop before it. The
front square sits above and to the right, hiding the rear square's overlapping
stroke. Corners are proportional to each square's size, and interiors stay
hollow. The stroke follows popup cards' neutral `border_width`, reduced only
when it would fill the smaller squares. The mark takes the title color and
the stale-row palette (`eon-5bft1`, Lucca's "1 ok, do it" approval).
Row text retains at least 4.5:1 contrast against the terminal or highlight
background, including stale text. Resting rows use the palette matching their
card, light or dark, and their text reads at 4.5:1 on the card composited at
the configured background opacity over both a black and a white desktop. When
the painted backdrop range cannot support 4.5:1 with one ink colour, resting
row text adapts to the nominal terminal colour. The mark's size
scales with the sidebar font. The current row has a one-physical-pixel outline
in the configured focus colour, adapted only as needed for 3:1 against the
sidebar background, with no selection fill. Hover or keyboard focus adds the
dark highlight fill on every row, adapted only as needed for 1.5:1 against the background. The
current outline keeps its colour. Keyboard focus adds a mint one-pixel outline,
inset one pixel on the current row so both remain visible, adapted only as
needed for 3:1 against the row fill. Rows have no mint pressed flash. Current
text uses the primary role, adjusted for 4.5:1 contrast. Accessible names
include "popup" and, for the current row, "current".

Attention badges draw no backing at any opacity. Each glyph colour, before pulse opacity
and stale dimming, adapts only as needed for 3:1 against its surface; working and
background dots start in the configured focus colour. On a translucent row, the glyph
must contrast against the card at the configured background opacity over both black and
white. Only where no single colour reaches 3:1 against both does it retain its source
colour and take a black or white outline, whichever contrasts more with the glyph. The
outline follows the glyph's own shape, about one physical pixel wide, reduced only to
fit small glyphs without closing their gaps. Stale glyphs and outlines apply the
intentional 0.45 dimming multiplier after pulse opacity; either multiplier may reduce
instantaneous contrast below 3:1. No square or other backing shape is drawn.
Sidebar/inbox app-mark boxes target 0.6 of the two-line text block (1.19 line
heights), capped at 1.6 times the font size before snapping to the nearest
multiple of Clawd's eleven columns, bounded to 11–253 physical pixels. Default
1x/1.25x/1.5x/2x boxes are 22/22/33/44px. Status glyphs are secondary to app
identity: rounded font-sized boxes, bounded to 1–256px (16/20/24/32px by default).
Each box centres independently across the complete row, including a needs-input
message's third line, with its top floored to a whole physical pixel, including
after scrolling. Row heights and text line positions stay fixed. Half a cell
separates symbols and text. All four marks have exact 22/33/44px rasters, with no
draw-time scaling. For SVG-sourced marks (Clawd, OpenCode, and Antigravity),
other sizes sample the 256px fallback at glyph-cache time and can be softer.
Clawd is proportionally pitch-scaled with whole-pixel column starts and art
top, plus an approved sub-pixel right-edge trim, while the supplied SVG's
vertical pitch and overlapping cell edges retain fractional coverage.
OpenCode's and Antigravity's complete vectors are rasterized directly at each
box size. Codex's official mark ships only as a 104×104 transparent PNG:
its 22/33/44px rasters are derived once at asset-prep time via ImageMagick
Lanczos (never box filter) with metadata stripped for deterministic outputs,
non-default sizes 11 and 45–103px sample the 104px fallback through
`rasterize_bar_icon`, and sizes above 104px upscale from the 104px RGBA fallback.
Every sidebar and attention inbox row reserves this square
icon slot after the state glyph so row text aligns across built-in marks,
monograms, generic glyphs, and unavailable rows (popup rows keep both this left
slot and the right-edge popup marker without overlap). Built-in marks match
`app` case-sensitively (`claude-code`, `codex`, `opencode`, `antigravity`). Any
other nonempty `app` draws a monogram—its first ASCII letter or digit,
uppercased, in bold UI sans-serif ink-centred on an opaque neutral rounded tile
(corner radius `round(size / 4)`) filling the slot. An `app` without an ASCII
letter or digit, or a record without `app`, draws the Lucide `bot` alpha mask in
the row's contrast-adapted, stale-aware neutral palette (≥ 4.5:1 across the
backing's desktop luminance range where reachable; else ink fitted to both the
nominal backing and the cut grey, with a 1-physical-pixel black or white
glyph-shaped contour, whichever contrasts more with the ink, and no tile); a
terminal without records leaves the slot empty.
Monogram tiles use fixed neutral chrome tones from the resolved backing (≥ 1.5:1
against the desktop luminance range where reachable, else nominal; ≥ 4.5:1
letter-to-tile, dimmed when stale and restored on current) rather than hashed
colours so colour stays reserved for attention states.
Tab, session-label and edge badges retain their independent
0.75× font size and padding cap. Working's square spinner dots are 4px across
in default 1x sidebar/inbox rows and retain their 2px size on the bar. Row dots
and gaps scale with the status box; the contour stays about one physical
pixel, with clear gaps in the fitted grid.
Background uses three anti-aliased round dots with a gentle staggered pulse,
0.65–1.0 opacity over a three-second cycle, on the existing attention tick. The
same round coverage primitive draws Idle's small muted filled dot (diameter
0.35 of its status box, 5.6px at default 1x) and Unavailable's hollow ring,
including their optional glyph contour. These states remain visually distinct.
Idle's appearance stays fixed by Lucca's 2026-11-14 choice: “i dont want an
extra seting”. Existing font configuration scales the geometry; no additional
size, gap or dot controls multiply the supported layout/readability variants. Working retains its square braille dots.
The animation-off switch and CPU adapter guard keep Background's dots fully lit
and still. Compact Background dots use about 3px discs with clear gaps at 1x.
The popup marker keeps its independent 1.25× font-size box and hollow windows.
Bar corner badges retain contrast against both their pill and the surrounding
bar; overflow badges adapt against the visible tab fills beneath them.

Sidebar tab headings use a dimmed number followed by a primary name, each
adapted to retain 4.5:1 contrast against the sidebar's terminal background.
Headings have no selected state. Pane IDs retain their dimmed role and contrast
guard even on the focused pane. Hint keys, keycap legends, shortcut keys and
dialog group headings use grey text roles. Mint marks keyboard focus and
existing pressed states; the dialog scroll thumb is neutral. The splash and
scrollback label retain their own colours.

## Ownership

```text
Eon                     -> product policy, composition, distribution
Eon Runtime             -> session mechanisms, canonical EONW
Venus                   -> native presentation, interaction, client failure UX
Orbit                   -> PTYs, terminal state, session lifetime, wire authority
```

Venus consumes EONW v53 through the in-tree `eon-workspace-protocol` 0.1.0
crate. Eon supplies popup definitions, commands and geometry defaults. The
runtime validates configuration and owns live session and popup state,
Session mappings, and provider quota collection and normalization. Venus
consumes ORBF v3 and ORBS v16 through the in-tree `eon-orbit-protocol` 0.2.0 crate.
Venus owns presentation sockets, its Scene reducer and semantic input mapping.
Rune hosts the native window and redraw lifecycle. Orbit owns terminal state.

Each Eon pane references an independent Orbit terminal. Venus keeps
the EONW connection for workspace state/actions and one presentation connection
to the selected popup or each column's expanded pane. Runtime owns read-only
metadata observers for panes in every tab and session and supplies semantic
labels over EONW. Venus opens no separate label observers. Hidden terminals keep
running; the columns that zoom hides retain their presentation connections.

The accepted Scene retains atomic terminal text, caret and selection data.
Rune's single native AccessKit tree exposes pane and column chrome from left
to right, named Open and Copy actions for visible links, and bounded failure
notices including Orbit loss when the selected attachment lacks a Scene.
Native readers cannot read terminal text, caret or selection (VEN-C1).
[EON-C8](../../docs/CONTRACTS.md#eon-c8--durable-tab-and-pane-workspace)
records pending exact-candidate reader qualification.

Pane labels come from Runtime: the pane ID, then a pinned name, otherwise its
sanitized terminal title, otherwise its compact working directory. A differing
terminal directory adds ` · DIRECTORY`, using a relative or shorter compact path.
Labels keep explicit connecting, unavailable and offline states. The ID is dimmer
when the shared background and opacity permit readable contrast; narrow labels
keep the ID when it fits, while accessibility and close listings retain the full
bounded label. Metadata and names are display text, never command input.

## Platform and limits

This slice excludes arbitrary split trees, vertical splits, column resizing,
sidebars other than the agent sidebar (VEN-C30), popup command/lifetime
policy, persistent Venus configuration, background images, plugins, remote or
web access, packaging, and distribution.
Blur strength and live blur changes are also outside its scope.

Rune on the pinned Winit is Venus's sole native host. Linux uses native
Wayland and Vulkan. The Apple Silicon Nix-only preview uses AppKit and Metal
with the same Venus model and renderer. Venus owns the native clipboard
through wl-clipboard-rs on Linux and arboard on macOS. Linux uses data-control
for ordinary and primary selections. macOS maps all destinations to the
general pasteboard.

Releases through `v0.1.29` use the earlier direct Winit host. The partial
Apple Silicon foundation, clipboard and key observations in VEN-C16 apply
to their recorded artifacts. Apple Silicon proof for Retina-scale redraw,
renderer recovery, Kotoeri and other IMEs, dead keys, held-key repeat, focus
loss, physical trackpad gestures, the PNG-only and oversize-pasteboard
notices, OSC 52 writes, a host-access failure notice, lifecycle acceptance,
effects, Eon composition and native reader use remains open at the scopes
recorded in VEN-C16 and
[EON-C7](../../docs/CONTRACTS.md#eon-c7--native-linux-wayland-and-apple-silicon-macos).
