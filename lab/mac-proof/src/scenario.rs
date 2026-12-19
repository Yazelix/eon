//! `scenario`: full Eon launched in the Mac's logged-in GUI session and driven
//! mostly through its own CLI, with keys and captures where macOS allows them.

use crate::{
    mac,
    picture::{Picture, Region, backdrop_shares, blend, check_blend, check_shares, png_dimensions},
    retina,
    step::{Failure, Log, Outcome, Runner, capture_stdout, check, execute, probe, succeed},
};
use orbit_protocol::session::{
    self as orbs, ClientMessage, KeyAction, KeyEvent, Modifiers, PhysicalKey, ServerMessage,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const MINUTE: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_millis(250);
/// How long a failure's evidence may take in all, and each part of it.
const EVIDENCE: Duration = Duration::from_secs(20);
const EVIDENCE_PART: Duration = Duration::from_secs(5);
const BLACK: [u8; 3] = [0; 3];
const DARK: [u8; 3] = [32; 3];
const LIGHT: [u8; 3] = [224; 3];
const OPACITY: f64 = 0.8;
/// The share of Venus's window that must differ from the desktop behind it.
const SHOWN: f64 = 0.05;
/// Rule 11 small-screen baseline in logical points and menu-bar headroom.
const SMALL_SCREEN: (u32, u32) = (1280, 800);
const MENU_BAR: u32 = 40;
/// The share of Venus's window that a key's view must change, and that
/// pressing it again must restore to within; also the share that the Kitty
/// image's magenta must gain.
const VIEW: f64 = 0.01;
/// A 2x2 magenta image stretched over 20 columns and 10 rows, sent with the
/// pixels inline, the only medium Orbit stores (ORB-C16).
const IMAGE: &str = r"\033_Ga=T,f=24,s=2,v=2,c=20,r=10;/wD//wD//wD//wD/\033\\";

/// What a step needs from the Mac beyond the package.
#[derive(Clone, Copy)]
enum Need {
    /// The tool's user logged in to the Mac's screen.
    Gui,
    /// Screen Recording for the process that runs the tool.
    Screen,
    /// Accessibility for the process that runs the tool, which lets it post
    /// key events.
    Keys,
}

impl Need {
    fn as_str(self) -> &'static str {
        match self {
            Need::Gui => "GUI login",
            Need::Screen => "Screen Recording",
            Need::Keys => "Accessibility",
        }
    }
}

type Body = fn(&mut Scenario, &mut Log, Instant) -> Outcome;
/// Whether a need is met, or why not.
type Availability = Result<(), String>;

struct Spec {
    name: &'static str,
    needs: &'static [Need],
    /// Steps that must have passed first.
    requires: &'static [&'static str],
    /// What a pass shows.
    proves: &'static str,
    /// Whether Eon's window shows afterwards, so a capture checks it.
    window: bool,
    timeout: Duration,
    body: Body,
}

const GUI: &[Need] = &[Need::Gui];
const KEYS: &[Need] = &[Need::Gui, Need::Keys];
const BOTH: &[Need] = &[Need::Gui, Need::Keys, Need::Screen];

const STEPS: &[Spec] = &[
    Spec {
        name: "session",
        needs: &[],
        requires: &[],
        proves: "records whether the tool's user holds the Mac's screen and whether Screen \
                 Recording and Accessibility are granted; steps that need what is missing are \
                 skipped for Yu",
        window: false,
        timeout: MINUTE,
        body: session,
    },
    Spec {
        name: "app-bundle",
        needs: KEYS,
        requires: &["session"],
        proves: "LaunchServices opens Eon.app with only the system PATH and private roots; \
                 its managed shell resolves the candidate's eon/hx and a user-profile-only \
                 command, and typing hx starts Helix. No terminal environment or \
                 shell-startup marker supplies the tools. This supplies run arguments; \
                 app-lifecycle covers no-argument LaunchServices launch, reopen, Venus-loss \
                 relaunch (keyed Detach with Accessibility) and Quit",
        window: false,
        timeout: Duration::from_secs(5 * 60),
        body: app_bundle,
    },
    Spec {
        name: "app-lifecycle",
        needs: GUI,
        requires: &["session"],
        proves: "Isolated dereferenced Eon.app copy (unique bundle ID, private-env wrapper): \
                 no-arg LaunchServices (`open -a`) cold launch as one Regular Dock app running \
                 bundled Contents/MacOS/.eon-venus-wrapped named Eon under a kernel-pinned supervisor, \
                 reopen (behind Finder, hidden; minimized with keys) without new supervisor or \
                 terminals, Venus-loss (`SIGKILL`) crash-relaunch without keys (or keyed \
                 Alt+Shift+D Detach with keys) + no-arg relaunch over surviving terminals, and \
                 native Quit (busy prompt focus-loss deferral, CLI Stop without keys or Escape \
                 cancel / Return confirm with keys, plus cold idle Quit) with cleanup; \
                 stop-incomplete stays in .59's unit test and physical-Mac checks in kz4p.67",
        window: false,
        timeout: Duration::from_secs(5 * 60),
        body: app_lifecycle,
    },
    Spec {
        name: "window-lifecycle",
        needs: GUI,
        requires: &["session"],
        proves: "`eon window new --no-anima` launches eon-venus (`shipping`) \
                 and captures a scale-1 PNG and capture-geometry.json. Captures are left for Yu \
                 without Screen Recording or on System Events -1743 (resize_error). The run \
                 checks hosted focus before reload and terminal liveness through kill, attach \
                 and reload, and requests attention on Present while Finder keeps focus. Native Quit keeps \
                 a busy window (keys: Escape cancels, Return confirms over Shortcuts, locked Command+Q \
                 reaches the shell), ends an idle one, and `open` of a bundle brings Venus back",
        window: false,
        timeout: Duration::from_secs(5 * 60),
        body: window_lifecycle,
    },
    Spec {
        name: "launch",
        needs: GUI,
        requires: &["session"],
        proves: "`eon run` from the package, with a private HOME, configuration and runtime \
                 root, answers `eon session --json` and shows a Venus window",
        window: true,
        timeout: Duration::from_secs(5 * 60),
        body: launch,
    },
    Spec {
        name: "identity",
        needs: GUI,
        requires: &["launch"],
        proves: "`eon versions` names aarch64-darwin for Eon and every component, \
                 `eon config dir` is the private configuration root, and `running.this.client` \
                 is `shipping`, and AppKit reports the CLI presenter's name as Eon",
        window: true,
        timeout: MINUTE,
        body: identity,
    },
    Spec {
        name: "retina",
        needs: GUI,
        requires: &["launch"],
        proves: "Venus logs a window scale factor of 2 or more and its window shows in a capture \
                 at that scale, on the main display as it is or switched for the step to a HiDPI \
                 mode it offers, else on a temporary HiDPI virtual display in a private \
                 environment (CI or the rented Mac). It never creates one on a person's own \
                 Mac. It first records each display's scale and modes in \
                 scenario/displays.json and system_profiler's report in \
                 scenario/system-profiler-displays.json; without Screen Recording, or a HiDPI \
                 display it can use, it is then skipped for Yu with the reason. It restores \
                 the main display and removes the virtual one before it ends, having asked \
                 macOS to undo its display changes too when the tool exits",
        window: true,
        timeout: Duration::from_secs(3 * 60),
        body: retina,
    },
    Spec {
        name: "picker",
        needs: KEYS,
        requires: &["launch"],
        proves: "Escape in quick search dismisses the first tab's Files pair, as a person \
                 closes it, and the tab's first pane runs the scenario's driver in the launch \
                 directory",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: picker,
    },
    Spec {
        name: "translucency",
        needs: BOTH,
        requires: &["picker"],
        proves: "Orbit's default background, black, is the reference; over light and dark \
                 backdrops, Venus's most common colour matches background_opacity * reference + \
                 (1 - background_opacity) * backdrop within the blend tolerance per channel, \
                 and the backdrop's share is within 0.05 of 1 - background_opacity. The reference \
                 and backdrops are measured through the same capture path; when something \
                 else lies behind Venus's window it is left for Yu. The light backdrop \
                 returns before the step ends",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: translucency,
    },
    Spec {
        name: "output",
        needs: KEYS,
        requires: &["picker"],
        proves: "a command in an Eon pane sees TERM=eon, which macOS's own tput resolves, \
                 EON_TERMINAL and a nonzero terminal size, read back through a file since no CLI \
                 reads a screen",
        window: true,
        timeout: MINUTE,
        body: output,
    },
    Spec {
        name: "panes",
        needs: KEYS,
        requires: &["picker"],
        proves: "`eon pane create` from outside Eon and with a command from inside it, and \
                 `eon tab create`, show in `eon session --json`",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: create,
    },
    Spec {
        name: "focus",
        needs: KEYS,
        requires: &["panes"],
        proves: "`eon focus` by pane ID, down and up moves the active tab and selected pane",
        window: true,
        timeout: MINUTE,
        body: focus,
    },
    Spec {
        name: "edit",
        needs: KEYS,
        requires: &["picker"],
        proves: "`eon edit` shows the fixture's contents in the selected Editor popup; \
                 the same popup remains selected afterwards and no pane is added or removed",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: edit,
    },
    Spec {
        name: "kitty",
        needs: BOTH,
        requires: &["picker"],
        proves: "a Kitty graphics image from a pane shows in Venus's window in a capture",
        window: true,
        timeout: MINUTE,
        body: kitty,
    },
    Spec {
        name: "keys",
        needs: KEYS,
        requires: &["picker"],
        proves: "Option+Shift+Y opens and hides the Files (Yazi) popup in `eon session \
                 --json`, and Command+V pastes `pbcopy` text, which replaces the Mac's clipboard, into a pane",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: keys,
    },
    Spec {
        name: "views",
        needs: BOTH,
        requires: &["picker"],
        proves: "Option+Shift+Z (zoom) and Option+/ (Shortcuts) each change Venus's window in a \
                 capture, and pressing them again restores it",
        window: true,
        timeout: MINUTE,
        body: views,
    },
    Spec {
        name: "detach",
        needs: KEYS,
        requires: &["picker"],
        proves: "Option+Shift+D ends Venus while the supervisor and its terminals live on, and \
                 `eon window attach` shows them again",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: detach,
    },
    Spec {
        name: "admission",
        needs: KEYS,
        requires: &["picker"],
        proves: "Orbit admits only Eon's Venus (ORB-C3): an ORBS client that is not Eon gets \
                 Busy, and the command it would type never runs, from a hidden tab's shell, a \
                 hidden popup's and, while Venus is detached, the shown tab's. Text Venus pastes \
                 reaches a new tab's shell, a popup's, and the tab's again after \
                 `eon window attach`, as `eon pane read` shows, and `eon pane send` runs a \
                 command in the hidden shell",
        window: true,
        timeout: Duration::from_secs(4 * 60),
        body: admission,
    },
    Spec {
        name: "crash",
        needs: GUI,
        requires: &["picker"],
        proves: "after Venus is killed, the supervisor and its terminals live on and \
                 `eon window attach` shows them again",
        window: true,
        timeout: Duration::from_secs(2 * 60),
        body: crash,
    },
    Spec {
        name: "adoption",
        needs: GUI,
        requires: &["picker"],
        proves: "after the supervisor is killed, its Orbit hosts live on and a new `eon` \
                 adopts their terminals (EON-C15)",
        window: true,
        timeout: Duration::from_secs(3 * 60),
        body: adoption,
    },
    Spec {
        name: "quit",
        needs: KEYS,
        requires: &["picker"],
        proves: "Command+Q quits the window as Option+Shift+Q does. While the driver runs, it \
                 keeps Venus and the terminals, where AppKit's quit would end Venus; Escape \
                 cancels, so Return alone then quits nothing; Command+Q and Return end Venus \
                 and the supervisor. In a new window whose one terminal is an idle shell, \
                 Command+Q alone ends both. A new window is then started for stop",
        window: true,
        timeout: Duration::from_secs(4 * 60),
        body: quit,
    },
    Spec {
        name: "stop",
        needs: GUI,
        requires: &["session"],
        proves: "`eon window stop all` stops the window and no process of the scenario is left",
        window: false,
        timeout: Duration::from_secs(2 * 60),
        body: stop,
    },
];

/// `mac-proof scenario --help`, from the step table.
pub fn help() -> String {
    let mut text = "\
mac-proof scenario: launch full Eon on this Mac's screen and drive it, mostly through the eon CLI

  --package PATH  the built Eon package (nix build .#packages.aarch64-darwin.default)
  --out DIR       a fresh directory for the evidence
  --timeout DUR   the run's time limit, as 30s, 90m or 12h (default 1h)
  --launch-only   run only session, launch, identity and stop, requiring a Metal frame
  --dry-run       run nothing, on any system, and plan every step

`run` ends with the same steps, on the package it built. Run it over SSH while the tool's user
is logged in to the Mac's screen. Accessibility (key events) and Screen Recording (captures) must
be granted once in System Settings > Privacy & Security to the program that runs the tool (for
SSH, the SSH server); nothing grants them silently. Automation for System Events (Apple Events
window resize in window-lifecycle) cannot be pre-added in System Settings: macOS prompts on the first
Apple Event (`mac-proof final` triggers this at start; System Settings lists the app only
afterwards), and over SSH macOS refuses immediately with -1743 so window-lifecycle skips resize,
records resize_error, and is left for Yu. Without Accessibility only app-lifecycle, window-lifecycle, launch,
identity, retina and stop run, since the first tab's Files pair takes a key. The key steps
bring Eon's window to the front, then post US-layout key codes to Venus's process: posting
alone would leave the desktop's focus alone, but whether Venus takes Option and Command chords
while inactive is unproven on a Mac. A step whose need is missing is skipped and listed for Yu
in summary.txt, as are steps whose missing prerequisites are all left for Yu. These skips do
not fail a normal run; with --launch-only, any skipped or unavailable step fails the run.

Steps, in order:
"
    .to_owned();
    for spec in STEPS {
        let needs: Vec<&str> = spec.needs.iter().map(|need| need.as_str()).collect();
        text += &format!(
            "  {:<9} needs {}; requires {}\n{}\n",
            spec.name,
            if needs.is_empty() {
                "nothing".to_owned()
            } else {
                needs.join(", ")
            },
            if spec.requires.is_empty() {
                "no step".to_owned()
            } else {
                spec.requires.join(", ")
            },
            wrap(spec.proves, 12)
        );
    }
    text += "
Evidence, beside the summaries: scenario/captures/NN-<label>.png, the dark and black backdrops
and the light desktop before launch and one capture after each step that shows the window,
where Venus's window must differ from the desktop behind it; translucency-light and
translucency-dark using Orbit's default background, black, as the reference; kitty's, views'
and retina's own captures; scenario/eon.log with what `eon` printed; scenario/logs with Eon's
own logs; and retina's scenario/displays.json and scenario/system-profiler-displays.json.
Retina uses a temporary HiDPI virtual display only in a private environment (CI or the rented
Mac), never on a person's own Mac (`final`). It restores the displays afterwards; macOS keeps
one ColorSync profile for its fixed identity, which leftovers logs as expected residue.

Left for Yu: Command+C on a pointer selection, the Eon Bar's CPU and RAM chips (no CLI reads
them yet: eon-agent-parity-a9g0.12), VoiceOver, Kotoeri input and blur.";
    text
}

fn wrap(text: &str, indent: usize) -> String {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("one line at least");
        if !line.is_empty() && indent + line.len() + 1 + word.len() > 96 {
            lines.push(word.to_owned());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
        .iter()
        .map(|line| format!("{:indent$}{line}", ""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs every scenario step, each also requiring `after`.
pub fn steps(runner: &mut Runner, scenario: &mut Scenario, after: &[&str]) -> io::Result<()> {
    for spec in STEPS {
        if scenario.launch_only && !matches!(spec.name, "session" | "launch" | "identity" | "stop")
        {
            continue;
        }
        let mut requires: Vec<&str> = after.iter().chain(spec.requires).copied().collect();
        if scenario.launch_only && spec.name == "stop" {
            requires = vec!["launch", "identity"];
        }
        runner.step(
            scenario,
            spec.name,
            spec.timeout,
            &requires,
            false,
            |scenario, log, deadline| scenario.perform(spec, log, deadline),
        )?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Environment {
    Private,
    User,
}

/// The backdrop process, with stdin held open until it is killed and reaped.
struct Backdrop {
    child: Child,
}

impl Backdrop {
    fn new(rgb: [u8; 3], log: &mut Log) -> Result<Backdrop, Failure> {
        let failed = |error: io::Error| Failure::Check(format!("backdrop: {error}"));
        let mut command = Command::new(std::env::current_exe().map_err(failed)?);
        command
            .arg("backdrop")
            .args(rgb.map(|channel| channel.to_string()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log.stdio().map_err(failed)?);
        log.line(&format!("$ {command:?} &"));
        let mut backdrop = Backdrop {
            child: command.spawn().map_err(failed)?,
        };
        let stdout = backdrop.child.stdout.take().expect("piped stdout");
        let (sender, ready) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) if line == "shown" => {
                        let _ = sender.send(Ok(()));
                        break;
                    }
                    Ok(_) => (),
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        break;
                    }
                }
            }
        });
        until(Instant::now() + Duration::from_secs(10), || {
            if let Some(status) = backdrop.child.try_wait().map_err(failed)? {
                return Err(Failure::Check(format!(
                    "backdrop exited before shown: {status}"
                )));
            }
            match ready.try_recv() {
                Ok(result) => result.map(|()| Some(())).map_err(failed),
                Err(_) => Ok(None),
            }
        })
        .map_err(|error| match error {
            Failure::Timeout => {
                Failure::Check("backdrop did not report shown within 10 s".to_owned())
            }
            other => other,
        })?;
        thread::sleep(Duration::from_secs(1));
        if let Some(status) = backdrop.child.try_wait().map_err(failed)? {
            return Err(Failure::Check(format!(
                "backdrop exited after shown: {status}"
            )));
        }
        Ok(backdrop)
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The virtual display's process, ended before waiting for its display to disappear.
struct VirtualDisplay {
    child: Child,
    id: u32,
}

impl VirtualDisplay {
    fn new(log: &mut Log) -> Result<Self, String> {
        let failed = |error: io::Error| format!("virtual display: {error}");
        let mut command = Command::new(std::env::current_exe().map_err(failed)?);
        command
            .arg("virtual-display")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log.stdio().map_err(failed)?);
        log.line(&format!("$ {command:?} &"));
        Ok(Self {
            child: command.spawn().map_err(failed)?,
            id: 0,
        })
    }

    fn ready(&mut self, log: &mut Log, deadline: Instant) -> Result<(), String> {
        let stdout = self.child.stdout.take().expect("piped stdout");
        let (sender, ready) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
            let _ = sender.send(result);
        });
        let ready_by = deadline.min(Instant::now() + Duration::from_secs(10));
        loop {
            self.running()?;
            match ready.try_recv() {
                Ok(Ok(line)) if line.is_empty() => (),
                Ok(Ok(line)) => {
                    self.id = line
                        .trim_end()
                        .strip_prefix("display ")
                        .and_then(|id| id.parse().ok())
                        .filter(|id| *id != 0)
                        .ok_or_else(|| {
                            format!("virtual display reported {line:?}, want display <id>")
                        })?;
                    log.line(&format!("mac-proof: virtual display {} created", self.id));
                    return Ok(());
                }
                Ok(Err(error)) => return Err(format!("virtual display: {error}")),
                Err(_) => (),
            }
            if Instant::now() >= ready_by {
                return Err("virtual display did not report display <id> within 10 s".to_owned());
            }
            thread::sleep(PAUSE.min(ready_by.saturating_duration_since(Instant::now())));
        }
    }

    fn running(&mut self) -> Result<(), String> {
        if let Some(status) = self
            .child
            .try_wait()
            .map_err(|error| format!("virtual display: {error}"))?
        {
            return Err(format!(
                "virtual display exited: {status}; its stderr is in this step's log"
            ));
        }
        Ok(())
    }

    fn mode(&mut self, log: &mut Log, deadline: Instant) -> Result<retina::Mode, String> {
        let ready_by = deadline.min(Instant::now() + Duration::from_secs(10));
        loop {
            self.running()?;
            let reason = match mac::displays() {
                Ok(displays) => {
                    log_displays(log, &displays);
                    if let Some(display) = displays.iter().find(|display| display.id == self.id) {
                        let modes: Vec<_> = display.modes.iter().map(ToString::to_string).collect();
                        log.line(&format!(
                            "mac-proof: virtual display {} offers {modes:?}",
                            self.id
                        ));
                        if let Some(mode) = retina::hidpi(&display.current, &display.modes) {
                            return Ok(mode);
                        }
                        format!(
                            "virtual display {} has no HiDPI desktop mode; it offers {modes:?}",
                            self.id
                        )
                    } else {
                        format!(
                            "virtual display {} never appeared among the active displays",
                            self.id
                        )
                    }
                }
                Err(error) => format!("reading the virtual display's modes: {error}"),
            };
            if Instant::now() >= ready_by {
                return Err(format!("{reason} after waiting up to 10 s"));
            }
            thread::sleep(PAUSE.min(ready_by.saturating_duration_since(Instant::now())));
        }
    }

    fn main(&mut self, log: &mut Log, deadline: Instant) -> Result<(), String> {
        let ready_by = deadline.min(Instant::now() + Duration::from_secs(10));
        loop {
            self.running()?;
            let reason = match mac::displays() {
                Ok(displays) => {
                    log_displays(log, &displays);
                    if displays.iter().any(|display| {
                        display.id == self.id && display.main && display.current.scale() >= 2.0
                    }) {
                        return Ok(());
                    }
                    format!(
                        "virtual display {} did not become the main display at scale 2 or more",
                        self.id
                    )
                }
                Err(error) => format!("reading the main display after mirroring: {error}"),
            };
            if Instant::now() >= ready_by {
                return Err(format!("{reason} after waiting up to 10 s"));
            }
            thread::sleep(PAUSE.min(ready_by.saturating_duration_since(Instant::now())));
        }
    }

    fn stop(&mut self) -> Outcome {
        self.child.stdin.take();
        let end = Instant::now() + Duration::from_secs(3);
        until(end, || {
            self.child
                .try_wait()
                .map_err(|error| Failure::Check(format!("ending the virtual display: {error}")))
        })
        .or_else(|error| {
            let killed = self
                .child
                .kill()
                .map_err(|error| Failure::Check(format!("killing the virtual display: {error}")));
            let reaped = self
                .child
                .wait()
                .map_err(|error| Failure::Check(format!("reaping the virtual display: {error}")));
            if matches!(error, Failure::Timeout) {
                killed.and(reaped)
            } else {
                Err(error)
            }
        })
        .and_then(|status| {
            check(status.success(), || {
                format!("virtual display exited with {status}")
            })
        })
    }
}

impl Drop for VirtualDisplay {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Scenario {
    environment: Environment,
    pub(crate) launch_only: bool,
    launch_pid: Option<u32>,
    personal_mac: bool,
    package: PathBuf,
    /// Where captures, Eon's output and its logs go.
    evidence: PathBuf,
    /// The private HOME, the launch directory and the driver's exchange.
    root: PathBuf,
    /// EON_RUNTIME_DIR, short enough for socket paths (103 bytes on macOS).
    runtime: PathBuf,
    /// True once `prepare` created `runtime`; prevents cleaning another run's root.
    runtime_owned: bool,
    /// Independent window ID for targeted diagnostics and launch.log retention.
    window: Option<String>,
    gui: Availability,
    screen: Availability,
    keys: Availability,
    supervisor: Option<Child>,
    app: bool,
    /// Kernel-pinned `(pid, start)` observed once for Venus's parent and app-copy launches.
    app_supervisor: Option<(u32, u64)>,
    app_pids: Vec<(u32, u64)>,
    app_pids_seen: usize,
    backdrop: Option<Backdrop>,
    /// Every process of the scenario seen so far, as pid -> `(command, kernel_start)`.
    seen: BTreeMap<u32, (String, u64)>,
    /// The desktop before launch.
    desktop: Option<Picture>,
    /// The dark backdrop before launch.
    dark: Option<Picture>,
    /// The black reference before launch.
    black: Option<Picture>,
    captures: u32,
    commands: u32,
    /// The pane that runs the driver.
    driver: String,
}

impl Scenario {
    pub(crate) fn new(
        package: PathBuf,
        evidence: PathBuf,
        environment: Environment,
        personal_mac: bool,
    ) -> Scenario {
        let id = std::process::id();
        let unprobed = || Err("not probed".to_owned());
        Scenario {
            environment,
            launch_only: false,
            launch_pid: None,
            personal_mac: personal_mac || matches!(environment, Environment::User),
            package,
            evidence: match environment {
                Environment::Private => evidence.join("scenario"),
                Environment::User => evidence,
            },
            root: std::env::temp_dir().join(format!("mac-proof-scenario-{id}")),
            runtime: PathBuf::from(format!("/tmp/es-{id}")),
            runtime_owned: false,
            window: None,
            gui: unprobed(),
            screen: unprobed(),
            keys: unprobed(),
            supervisor: None,
            app: false,
            app_supervisor: None,
            app_pids: Vec::new(),
            app_pids_seen: 0,
            backdrop: None,
            seen: BTreeMap::new(),
            desktop: None,
            dark: None,
            black: None,
            captures: 0,
            commands: 0,
            driver: String::new(),
        }
    }

    fn virtual_display_allowed(&self) -> bool {
        matches!(self.environment, Environment::Private) && !self.personal_mac
    }

    fn available(&self, need: Need) -> &Availability {
        match need {
            Need::Gui => &self.gui,
            Need::Screen => &self.screen,
            Need::Keys => &self.keys,
        }
    }

    pub(crate) fn gui_and_keys(&self) -> (Availability, Availability) {
        (self.gui.clone(), self.keys.clone())
    }

    fn show_backdrop(&mut self, rgb: [u8; 3], log: &mut Log) -> Outcome {
        self.backdrop = None;
        self.backdrop = Some(Backdrop::new(rgb, log)?);
        Ok(())
    }

    fn perform(&mut self, spec: &Spec, log: &mut Log, deadline: Instant) -> Outcome {
        for need in spec.needs {
            if let Err(reason) = self.available(*need) {
                return Err(Failure::Unavailable(format!(
                    "needs {}: {reason}",
                    need.as_str()
                )));
            }
        }
        (spec.body)(self, log, deadline)?;
        if self.launch_only || !spec.window || self.screen.is_err() {
            return Ok(());
        }
        self.shown(None, spec.name, log, deadline).map(drop)
    }

    /// Captures the screen until `pid`'s (or Venus's) largest window shows in it.
    fn shown(
        &mut self,
        pid: Option<u32>,
        label: &str,
        log: &mut Log,
        end: Instant,
    ) -> Result<(u32, [f64; 4], [f64; 2]), Failure> {
        let pid = match pid {
            Some(pid) => pid,
            None => self
                .venus(log, end)?
                .ok_or_else(|| Failure::Check("no Venus under the supervisor".into()))?,
        };
        let shown = end.min(Instant::now() + Duration::from_secs(30));
        loop {
            let (id, bounds, disp, reg) = window_info(pid).map_err(Failure::Check)?;
            log.line(&format!("mac-proof: window {id} of {pid} at {reg:?}"));
            let pic = self.capture(label, log, end)?;
            let pic = pic.crop(reg).map_err(Failure::Check)?;
            let changed = match &self.desktop {
                Some(d) => pic.changed(&d.crop(reg).map_err(Failure::Check)?),
                None => 1.0,
            };
            if !pic.blank() && changed >= SHOWN {
                return Ok((id, bounds, disp));
            }
            if Instant::now() >= shown {
                return Err(Failure::Check(format!(
                    "window of {pid} is blank or differs from desktop by {:.1}%",
                    changed * 100.0
                )));
            }
            self.captures -= 1;
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    pub(crate) fn work(&self) -> PathBuf {
        self.root.join("work")
    }

    fn exchange(&self) -> PathBuf {
        self.root.join("exchange")
    }

    fn eon_path(&self) -> PathBuf {
        self.package.join("bin/eon")
    }

    /// `eon` from the launch directory, with private Eon roots in either mode.
    pub(crate) fn eon(&self, arguments: &[&str]) -> Command {
        let home = self.home();
        let mut command = Command::new(self.eon_path());
        command.args(arguments).current_dir(self.work());
        if matches!(self.environment, Environment::Private) {
            command
                .env_clear()
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("LANG", "en_US.UTF-8")
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("XDG_STATE_HOME", home.join(".local/state"))
                .env("XDG_DATA_HOME", home.join(".local/share"))
                .env("XDG_CACHE_HOME", home.join(".cache"))
                .env("TMPDIR", &self.runtime);
            for name in ["USER", "LOGNAME"] {
                if let Some(value) = std::env::var_os(name) {
                    command.env(name, value);
                }
            }
        }
        command
            // A terminal's targeting variables must not escape into the private workspace.
            .env_remove("EON_WINDOW_RUNTIME_DIR")
            .env_remove("EON_TERMINAL")
            .env_remove("EON_TAB")
            .env("EON_CONFIG_HOME", home.join(".config/eon"))
            .env("STARSHIP_CONFIG", self.root.join("starship.toml"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("EON_RUNTIME_DIR", &self.runtime);
        command
    }

    pub(crate) fn prepare(&mut self) -> Outcome {
        let failed = |error: io::Error| Failure::Check(format!("preparing the scenario: {error}"));
        if self.root.exists() {
            fs::remove_dir_all(&self.root).map_err(failed)?;
        }
        std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700)
            .create(&self.root)
            .map_err(failed)?;
        for directory in [
            self.home().join(".config/eon"),
            self.work(),
            self.exchange(),
            self.evidence.join("captures"),
        ] {
            fs::create_dir_all(directory).map_err(failed)?;
        }
        fs::write(
            self.root.join("starship.toml"),
            "[hostname]\ndisabled = true\n[username]\ndisabled = true\n",
        )
        .map_err(failed)?;
        // A runtime root that exists may belong to another run.
        std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700)
            .create(&self.runtime)
            .map_err(failed)?;
        self.runtime_owned = true;
        Ok(())
    }

    fn launch_frames_path(&self) -> Result<PathBuf, Failure> {
        std::path::absolute(self.evidence.join("launch-frames.jsonl"))
            .map_err(|error| Failure::Check(format!("launch frame receipt path: {error}")))
    }

    fn start_command(&self, arguments: &[&str]) -> Result<Command, Failure> {
        let mut command = self.eon(arguments);
        if self.launch_only {
            command.env("EON_VENUS_FRAME_TIMINGS", self.launch_frames_path()?);
        }
        Ok(command)
    }

    /// Starts a supervisor in its own process group, its output in eon.log.
    pub(crate) fn start(&mut self, arguments: &[&str], log: &mut Log) -> Outcome {
        self.app = false;
        self.app_supervisor = None;
        let output = File::options()
            .create(true)
            .append(true)
            .open(self.evidence.join("eon.log"))
            .and_then(|file| Ok((file.try_clone()?, file)))
            .map_err(|error| Failure::Check(format!("eon.log: {error}")))?;
        let mut command = self.start_command(arguments)?;
        command
            .stdin(Stdio::null())
            .stdout(output.0)
            .stderr(output.1);
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        log.line(&format!("$ {command:?} &"));
        let child = command
            .spawn()
            .map_err(|error| Failure::Command(format!("cannot start eon: {error}")))?;
        log.line(&format!("mac-proof: supervisor pid {}", child.id()));
        self.supervisor = Some(child);
        Ok(())
    }

    fn app_command(&self, bundle: &Path) -> Command {
        let mut command = Command::new("/usr/bin/open");
        command.env_clear().args(["-n", "-W", "-a"]).arg(bundle);
        // LaunchServices does not inherit a shell's environment reliably; give
        // it only the isolated roots and the same minimal PATH as a Dock launch.
        for (name, value) in self.eon(&[]).get_envs() {
            if let Some(value) = value {
                command.arg("--env").arg(format!(
                    "{}={}",
                    name.to_string_lossy(),
                    value.to_string_lossy()
                ));
            }
        }
        let output = self.evidence.join("eon.log");
        command
            .args(["--stdout"])
            .arg(&output)
            .args(["--stderr"])
            .arg(output);
        // No command, so the pane runs the default shell, the only terminal that
        // leaves the busy list (EON-C11). The launch directory lies under the
        // root, which tags even a supervisor that fails before Venus appears, so
        // failure cleanup can identify it without scanning other Eons.
        command.args(["--args", "run", "--dir"]).arg(self.work());
        command
    }

    pub(crate) fn start_app(&mut self, bundle: &Path, log: &mut Log) -> Outcome {
        let mut command = self.app_command(bundle);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        log.line(&format!("$ {command:?} &"));
        self.supervisor = Some(
            command
                .spawn()
                .map_err(|error| Failure::Command(format!("open Eon.app: {error}")))?,
        );
        self.app = true;
        self.app_supervisor = None;
        Ok(())
    }

    fn supervisor_alive(&mut self) -> Outcome {
        match self.supervisor.as_mut() {
            Some(child) => {
                let exited = child.try_wait().ok().flatten();
                // `open -W` tracks the app dispatcher, which can exit before Venus opens.
                check(
                    exited.is_none() || (self.app && exited.is_some_and(|status| status.success())),
                    || format!("the supervisor exited: {}", exited.expect("exited")),
                )
            }
            None if self.app => Ok(()),
            None => Err(Failure::Check("no supervisor was started".to_owned())),
        }
    }

    /// `eon session --json`, which answers once the supervisor serves requests.
    fn workspace(&self, log: &mut Log, deadline: Instant) -> Result<Value, Failure> {
        match self.window.as_deref() {
            Some(id) => self.act(&["session", "--window", id], log, deadline),
            None => self.act(&["session"], log, deadline),
        }
    }

    /// Runs `eon ARGUMENTS --json` and returns its reply.
    fn act(&self, arguments: &[&str], log: &mut Log, deadline: Instant) -> Result<Value, Failure> {
        let mut arguments = arguments.to_vec();
        let at = arguments
            .iter()
            .position(|argument| *argument == "--")
            .unwrap_or(arguments.len());
        arguments.insert(at, "--json");
        let output = succeed(log, &mut self.eon(&arguments), deadline, true)?;
        serde_json::from_slice(&output)
            .map_err(|error| Failure::Check(format!("eon {}: {error}", arguments.join(" "))))
    }

    /// The scenario's processes now, which also joins them to `seen`.
    fn processes(&mut self, log: &mut Log, deadline: Instant) -> Result<Vec<Process>, Failure> {
        let listing = listing(log, deadline)?;
        Ok(self.own(&listing, log))
    }

    /// The scenario's processes in `listing`, which also joins them to `seen`.
    fn own(&mut self, listing: &[Process], log: &mut Log) -> Vec<Process> {
        self.own_with(listing, log, proc_start)
    }

    fn own_with(
        &mut self,
        listing: &[Process],
        log: &mut Log,
        start_of: impl Fn(u32) -> Option<u64>,
    ) -> Vec<Process> {
        // With the slash, the root of a run whose pid extends this one's
        // does not match. Only include `runtime` once `prepare` acquired it.
        let root = format!("{}/", self.root.display());
        let mut markers = vec![root.clone()];
        if self.runtime_owned {
            markers.push(format!("{}/", self.runtime.display()));
        }
        let mut roots: Vec<u32> = self.supervisor.iter().map(Child::id).collect();
        if self.app {
            let pkg = format!("{}/", self.package.display());
            if let Ok(raw) = fs::read_to_string(self.root.join("app-launch.pids")) {
                let done = raw.rsplit_once('\n').map_or("", |(h, _)| h);
                for line in done.lines().skip(self.app_pids_seen) {
                    self.app_pids_seen += 1;
                    if let Ok(pid) = line.trim().parse::<u32>()
                        && listing.iter().any(|p| {
                            p.pid == pid && (p.command.contains(&pkg) || p.command.contains(&root))
                        })
                        && let Some(s) = start_of(pid)
                    {
                        self.app_pids.push((pid, s));
                    }
                }
            }
            if self.app_supervisor.is_none() {
                self.app_supervisor = listing.iter().find_map(|p| {
                    let ok = p.name().contains("eon-venus")
                        && markers.iter().any(|m| p.command.contains(m))
                        && p.parent > 1
                        && listing.iter().any(|q| q.pid == p.parent);
                    ok.then(|| start_of(p.parent).map(|s| (p.parent, s)))?
                });
            }
            for (p, s) in self
                .app_supervisor
                .into_iter()
                .chain(self.app_pids.iter().copied())
            {
                if start_of(p) == Some(s) {
                    roots.push(p);
                }
            }
        }
        let ours = ours(listing, &roots, &markers);
        for p in &ours {
            if let Some(s) = start_of(p.pid)
                && self.seen.insert(p.pid, (p.command.clone(), s)) != Some((p.command.clone(), s))
            {
                log.line(&format!("mac-proof: process {} {}", p.pid, p.command));
            }
        }
        ours
    }

    /// Venus under the current supervisor.
    pub(crate) fn venus(
        &mut self,
        log: &mut Log,
        deadline: Instant,
    ) -> Result<Option<u32>, Failure> {
        let supervisor = self.supervisor.as_ref().map_or(0, Child::id);
        let processes = self.processes(log, deadline)?;
        let under = if self.app {
            processes
        } else {
            ours(&processes, &[supervisor], &[])
        };
        Ok(under
            .iter()
            .find(|process| process.name().contains("eon-venus"))
            .map(|process| process.pid))
    }

    fn child(&self, name: &str, ext: &str, prefix: &str) -> Self {
        let mut child = Self::new(
            self.package.clone(),
            self.evidence.join(name),
            Environment::Private,
            self.personal_mac,
        );
        (child.screen, child.keys) = (self.screen.clone(), self.keys.clone());
        child.root = self.root.with_extension(ext);
        child.runtime = PathBuf::from(format!("/tmp/{prefix}-{}", std::process::id()));
        child
    }

    fn wait_for_window(
        &mut self,
        log: &mut Log,
        end: Instant,
        mut find: impl FnMut(&mut Self, &mut Log) -> Result<Option<u32>, Failure>,
    ) -> Result<u32, Failure> {
        until(end, || {
            Ok(find(self, log)?.filter(|&pid| mac::windows(pid).is_ok_and(|(w, _)| !w.is_empty())))
        })
    }

    /// Venus under the supervisor once its window is on the screen, which
    /// may be a while after its process starts.
    pub(crate) fn wait_for_venus(&mut self, log: &mut Log, end: Instant) -> Result<u32, Failure> {
        log.line("mac-proof: waiting for Venus's window under the supervisor");
        self.wait_for_window(log, end, |s, log| s.venus(log, end))
    }

    fn lifecycle_window(
        &mut self,
        skip: u32,
        log: &mut Log,
        end: Instant,
    ) -> Result<Option<u32>, Failure> {
        if !self.runtime_owned {
            return Ok(None);
        }
        let Some(root) = self
            .window
            .as_deref()
            .and_then(|id| owned_window(&self.runtime, id))
        else {
            return Ok(None);
        };
        let ps = self.processes(log, end)?;
        let hit = |p: &&Process| p.pid != skip && lifecycle_presenter(p, &root);
        Ok(ps.iter().find(hit).map(|p| p.pid))
    }

    pub(crate) fn wait_for_workspace(
        &mut self,
        log: &mut Log,
        deadline: Instant,
    ) -> Result<Value, Failure> {
        log.line("mac-proof: waiting for eon session --json to answer");
        until(deadline, || {
            self.supervisor_alive()?;
            let mut command = self.eon(&["session", "--json"]);
            let (status, output) = execute(log, &mut command, deadline, true)?;
            Ok(status
                .success()
                .then(|| serde_json::from_slice(&output).ok())
                .flatten())
        })
    }

    /// Where the next capture goes in the evidence.
    fn next_capture(&mut self, label: &str) -> PathBuf {
        self.captures += 1;
        self.evidence
            .join(format!("captures/{:02}-{label}.png", self.captures))
    }

    /// `screencapture` of the main display into the evidence, read back small.
    fn capture(
        &mut self,
        label: &str,
        log: &mut Log,
        deadline: Instant,
    ) -> Result<Picture, Failure> {
        let png = self.next_capture(label);
        let bmp = self.root.join("capture.bmp");
        succeed(
            log,
            Command::new("screencapture")
                .args(["-x", "-t", "png"])
                .arg(&png),
            deadline,
            false,
        )?;
        succeed(
            log,
            Command::new("sips")
                .args(["-s", "format", "bmp", "-Z", "640"])
                .arg(&png)
                .arg("--out")
                .arg(&bmp),
            deadline,
            false,
        )?;
        let bytes = fs::read(&bmp)
            .map_err(|error| Failure::Check(format!("{}: {error}", bmp.display())))?;
        let _ = fs::remove_file(&bmp);
        Picture::from_bmp(&bytes)
            .map_err(|error| Failure::Check(format!("{}: {error}", png.display())))
    }

    /// A capture, and the part of it that Venus's window covers.
    fn window_capture(
        &mut self,
        label: &str,
        log: &mut Log,
        deadline: Instant,
    ) -> Result<(Picture, Region), Failure> {
        let venus = self
            .venus(log, deadline)?
            .ok_or_else(|| Failure::Check("no Venus under the supervisor".to_owned()))?;
        let region = window(venus).map_err(Failure::Check)?;
        log.line(&format!("mac-proof: Venus's window at {region:?}"));
        let picture = self.capture(label, log, deadline)?;
        let window = picture.crop(region).map_err(Failure::Check)?;
        Ok((window, region))
    }

    /// Brings Venus to the front and presses `keys` there.
    fn press(&mut self, keys: &[Key], log: &mut Log, deadline: Instant) -> Outcome {
        let venus = self.venus(log, deadline)?.ok_or_else(|| {
            Failure::Check("no Venus under the supervisor to send keys to".to_owned())
        })?;
        let keys: Vec<(u16, u64)> = keys.iter().map(|key| (key.code, key.flags)).collect();
        log.line(&format!("mac-proof: keys {keys:?} to Venus {venus}"));
        mac::press(venus, &keys).map_err(Failure::Check)
    }

    /// Puts `text` on the Mac's clipboard with `pbcopy`.
    fn copy(&self, text: &str, log: &mut Log, deadline: Instant) -> Outcome {
        let copied = self.root.join("copied");
        fs::write(&copied, text)
            .map_err(|error| Failure::Check(format!("{}: {error}", copied.display())))?;
        succeed(
            log,
            Command::new("/bin/sh")
                .args(["-c", r#"/usr/bin/pbcopy < "$0""#])
                .arg(&copied),
            deadline,
            false,
        )
        .map(drop)
    }

    /// Pastes `text`, a shell comment, into the terminal Venus shows until
    /// `eon pane read` finds it in pane or popup `target`. Return leaves the
    /// shell's line empty for what a stranger would type.
    fn typed(&mut self, target: &str, text: &str, log: &mut Log, deadline: Instant) -> Outcome {
        self.pasted(text, log, deadline, |scenario, log| {
            let reply = scenario.act(&["pane", "read", target], log, deadline)?;
            Ok(reply["text"]
                .as_str()
                .is_some_and(|shown| shown.contains(text))
                .then_some(()))
        })
    }

    /// Pastes `text` with Command+V and Return into the terminal Venus shows
    /// until `found` yields a value. Venus may not have attached when the
    /// first paste arrives, so it pastes again every five seconds: `text`
    /// must be safe to run more than once.
    fn pasted<T>(
        &mut self,
        text: &str,
        log: &mut Log,
        deadline: Instant,
        mut found: impl FnMut(&Scenario, &mut Log) -> Result<Option<T>, Failure>,
    ) -> Result<T, Failure> {
        self.copy(text, log, deadline)?;
        loop {
            self.press(&[PASTE, RETURN], log, deadline)?;
            let wait = deadline.min(Instant::now() + Duration::from_secs(5));
            match until(wait, || found(&*self, &mut *log)) {
                Err(Failure::Timeout) if Instant::now() < deadline => {}
                other => return other,
            }
        }
    }

    /// Logs what a failed step can still show while the scenario runs: the
    /// session, each pane's text, the scenario's processes and a capture.
    /// A personal Mac's pane text and screen stay out of it.
    fn failure_evidence(&mut self, log: &mut Log) {
        self.evidence_within(EVIDENCE, EVIDENCE_PART, log);
    }

    /// `failure_evidence` within `budget` in all and `share` for each
    /// command, its end included: a command still running then is killed
    /// outright. The failed step's own deadline may have passed. A part that
    /// fails is logged as unavailable and the rest goes on; once the budget
    /// is spent, no further command starts.
    fn evidence_within(&mut self, budget: Duration, share: Duration, log: &mut Log) {
        let end = Instant::now() + budget;
        let run = |log: &mut Log, command: &mut Command, logged: bool| {
            let now = Instant::now();
            if now >= end {
                return Err("the evidence budget is spent".to_owned());
            }
            probe(log, command, end.min(now + share), logged).map_err(Failure::into_message)
        };
        let missing = |log: &mut Log, what: &str, why: &str| {
            log.line(&format!(
                "mac-proof: failure evidence: {what} unavailable: {why}"
            ));
        };
        const PERSONAL: &str = "left out on a personal Mac";
        log.line("mac-proof: failure evidence: the session, pane text, processes and a capture");
        let eon_json = |args: &[&str]| {
            let mut a = args.to_vec();
            if let Some(id) = self.window.as_deref() {
                a.extend(["--window", id]);
            }
            a.push("--json");
            self.eon(&a)
        };
        let session = run(log, &mut eon_json(&["session"]), true).and_then(|reply| {
            serde_json::from_slice::<Value>(&reply).map_err(|error| error.to_string())
        });
        match session {
            Ok(_) if self.personal_mac => missing(log, "pane text", PERSONAL),
            Ok(session) => {
                for pane in panes(&session) {
                    if let Err(why) = run(log, &mut eon_json(&["pane", "read", &pane.id]), true) {
                        missing(log, &format!("{}'s text", pane.id), &why);
                    }
                }
            }
            Err(why) => missing(log, "the session and its pane text", &why),
        }
        // As `listing` does, with ps's output, every process's argv, unlogged.
        let listed = run(log, Command::new("id").arg("-u"), true).and_then(|user| {
            let all = run(
                log,
                Command::new("ps").args(["-A", "-ww", "-o", "uid=,pid=,ppid=,command="]),
                false,
            )?;
            Ok(parse_processes(
                &String::from_utf8_lossy(&all),
                String::from_utf8_lossy(&user).trim(),
            ))
        });
        match listed {
            Ok(listing) => {
                let processes = self.own(&listing, log);
                log.line(&format!(
                    "mac-proof: failure evidence: {} processes",
                    processes.len()
                ));
                for process in processes {
                    log.line(&format!(
                        "mac-proof: failure evidence: process {} of {}: {}",
                        process.pid, process.parent, process.command
                    ));
                }
            }
            Err(why) => missing(log, "the processes", &why),
        }
        let capture = match self.screen.clone() {
            _ if self.personal_mac => Err(PERSONAL.to_owned()),
            Err(reason) => Err(reason),
            Ok(()) => {
                let png = self.next_capture("failure");
                run(
                    log,
                    Command::new("screencapture")
                        .args(["-x", "-t", "png"])
                        .arg(png),
                    false,
                )
                .map(drop)
            }
        };
        if let Err(why) = capture {
            missing(log, "a capture", &why);
        }
    }

    /// Runs `script` in the driver's pane, which creates one pane, and
    /// returns that pane.
    fn new_pane(
        &mut self,
        script: &str,
        log: &mut Log,
        deadline: Instant,
    ) -> Result<Pane, Failure> {
        let before: BTreeSet<String> = panes(&self.workspace(log, deadline)?)
            .into_iter()
            .map(|pane| pane.id)
            .collect();
        self.inside(script, log, deadline)?;
        let after = panes(&self.workspace(log, deadline)?);
        let mut created = after.into_iter().filter(|pane| !before.contains(&pane.id));
        match (created.next(), created.next()) {
            (Some(pane), None) => Ok(pane),
            _ => Err(Failure::Check(format!(
                "`{script}` did not create one pane"
            ))),
        }
    }

    /// Runs `script` with /bin/sh in the driver's pane and returns its output.
    fn inside(
        &mut self,
        script: &str,
        log: &mut Log,
        deadline: Instant,
    ) -> Result<String, Failure> {
        self.commands += 1;
        log.line(&format!(
            "mac-proof: driver command {}: {script}",
            self.commands
        ));
        let (status, output) = exchange(&self.exchange(), self.commands, script, deadline)?;
        log.line(&output);
        check(status == "0", || {
            format!(
                "driver command {} exited {status}: {}",
                self.commands,
                output.trim()
            )
        })?;
        Ok(output)
    }

    /// Shows the driver's pane, which `eon focus` brings to the active tab.
    fn show_driver(&self, log: &mut Log, deadline: Instant) -> Outcome {
        check(!self.driver.is_empty(), || {
            "the driver's pane is unknown".to_owned()
        })?;
        self.act(&["focus", &self.driver], log, deadline).map(drop)
    }

    /// Every terminal of the workspace's panes; a terminal that ends takes
    /// its pane with it.
    fn terminals(&self, log: &mut Log, deadline: Instant) -> Result<BTreeSet<String>, Failure> {
        Ok(terminal_ids(&self.workspace(log, deadline)?))
    }

    /// Ends `venus` by `end`, then checks that the terminals outlived it and
    /// that `eon window attach` shows them again. Venus's end may add one: it
    /// dismisses the pending pair of the tab that `panes` created, which
    /// starts that tab's terminal (EON-C18).
    fn restart_venus(
        &mut self,
        venus: u32,
        end: impl FnOnce(&mut Scenario, &mut Log) -> Outcome,
        log: &mut Log,
        deadline: Instant,
    ) -> Outcome {
        let before = self.terminals(log, deadline)?;
        end(self, log)?;
        log.line(&format!("mac-proof: waiting for Venus {venus} to end"));
        until(deadline, || {
            Ok((self.venus(log, deadline)? != Some(venus)).then_some(()))
        })?;
        thread::sleep(Duration::from_secs(2));
        self.supervisor_alive()?;
        let after = self.terminals(log, deadline)?;
        check(before.is_subset(&after), || {
            format!("terminals {before:?} became {after:?} without Venus")
        })?;
        let again = self.reattach(log, deadline)?;
        check(again != venus, || "Venus did not restart".to_owned())?;
        let shown = self.terminals(log, deadline)?;
        check(shown == after, || {
            format!("terminals {after:?} came back as {shown:?}")
        })
    }

    pub(crate) fn reattach(&mut self, log: &mut Log, deadline: Instant) -> Result<u32, Failure> {
        succeed(log, &mut self.eon(&["window", "attach"]), deadline, false)?;
        self.wait_for_venus(log, deadline)
    }

    /// The scenario's processes still alive: those it finds now, and those
    /// seen before, which as orphans may no longer descend from a supervisor.
    fn survivors(&mut self, log: &mut Log, deadline: Instant) -> Result<Vec<Process>, Failure> {
        self.processes(log, deadline)?;
        Ok(self.live_survivors(listing(log, deadline)?, proc_start))
    }

    fn live_survivors(
        &self,
        ps: Vec<Process>,
        start_of: impl Fn(u32) -> Option<u64>,
    ) -> Vec<Process> {
        ps.into_iter()
            .filter(|p| {
                self.seen
                    .get(&p.pid)
                    .is_some_and(|(c, s)| c == &p.command && start_of(p.pid) == Some(*s))
            })
            .collect()
    }

    /// Kills what is left of the scenario by exact pid and removes its
    /// directories; returns what was still alive, or why it could not tell.
    pub(crate) fn clean(&mut self, log: &mut Log) -> Vec<String> {
        self.backdrop = None;
        let logs = self.home().join(".local/state/eon/logs");
        let copied = Command::new("cp")
            .arg("-R")
            .arg(&logs)
            .arg(self.evidence.join("logs"))
            .status();
        log.line(&format!(
            "mac-proof: copying {} into the evidence: {copied:?}",
            logs.display()
        ));
        if self.runtime_owned {
            let f = |p: &PathBuf| fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
            let log_of = |id: &str| owned_window(&self.runtime, id).map(|d| d.join("launch.log"));
            let w_scan = || {
                let it = fs::read_dir(self.runtime.join("w")).ok()?.flatten();
                it.filter_map(|e| log_of(&format!("w-{}", e.file_name().to_str()?)))
                    .filter(f)
                    .min()
            };
            let pref = self.window.as_deref().and_then(log_of).filter(f);
            if let Some(src) = pref.or_else(w_scan) {
                let c = fs::copy(&src, self.evidence.join("launch.log"));
                let p = src.display();
                log.line(&format!("mac-proof: copying {p} -> launch.log: {c:?}"));
            }
        }
        let mut left = Vec::new();
        if self.runtime_owned || self.supervisor.is_some() {
            match self.survivors(log, Instant::now() + MINUTE) {
                Ok(processes) => {
                    for process in processes {
                        if self
                            .seen
                            .get(&process.pid)
                            .is_some_and(|(_, start)| proc_start(process.pid) == Some(*start))
                        {
                            let _ = Command::new("kill")
                                .args(["-KILL", &process.pid.to_string()])
                                .status();
                            left.push(format!("{} {}", process.pid, process.command));
                        }
                    }
                }
                Err(_) => left.push("unknown: listing processes failed".to_owned()),
            }
        }
        if let Some(mut child) = self.supervisor.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.app_supervisor = None;
        self.app_pids.clear();
        self.app_pids_seen = 0;
        if self.runtime_owned {
            let _ = fs::remove_dir_all(&self.runtime);
            self.runtime_owned = false;
        }
        let _ = fs::remove_dir_all(&self.root);
        left
    }
}

impl Drop for Scenario {
    /// Whatever a failed or skipped `stop` left behind.
    fn drop(&mut self) {
        if (self.supervisor.is_some() || self.root.exists())
            && let Ok(file) = File::options()
                .create(true)
                .append(true)
                .open(self.evidence.join("eon.log"))
        {
            let mut log = Log::new(file);
            let left = self.clean(&mut log);
            log.line(&format!(
                "mac-proof: cleanup after the steps killed {left:?}"
            ));
        }
    }
}

/// Waits until `probe` yields a value, failing at `deadline`.
fn until<T>(
    deadline: Instant,
    mut probe: impl FnMut() -> Result<Option<T>, Failure>,
) -> Result<T, Failure> {
    loop {
        if let Some(value) = probe()? {
            return Ok(value);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        thread::sleep(PAUSE);
    }
}

/// A key as a macOS virtual key code (US layout) and CGEvent modifier flags.
#[derive(Clone, Copy)]
struct Key {
    code: u16,
    flags: u64,
}

const SHIFT: u64 = 0x2_0000;
const OPTION: u64 = 0x8_0000;
const COMMAND: u64 = 0x10_0000;
const ESCAPE: Key = Key { code: 53, flags: 0 };
const RETURN: Key = Key { code: 36, flags: 0 };
const FILES: Key = Key {
    code: 16,
    flags: OPTION | SHIFT,
};
const ZOOM: Key = Key {
    code: 6,
    flags: OPTION | SHIFT,
};
const DETACH: Key = Key {
    code: 2,
    flags: OPTION | SHIFT,
};
const SHORTCUTS: Key = Key {
    code: 44,
    flags: OPTION,
};
const PASTE: Key = Key {
    code: 9,
    flags: COMMAND,
};
const QUIT: Key = Key {
    code: 12,
    flags: COMMAND,
};
/// The scenario's own popup, a shell (`launch` configures it).
const SHELL_POPUP: Key = Key {
    code: 31,
    flags: OPTION | SHIFT,
};

/// Largest on-screen window of `pid`: `(window_id, bounds, display, region)`.
fn window_info(pid: u32) -> Result<(u32, [f64; 4], [f64; 2], Region), String> {
    let (ws, disp) = mac::windows(pid)?;
    let bounds: Vec<_> = ws.iter().map(|w| w.bounds).collect();
    let (i, reg) = largest_region(&bounds, disp)?;
    Ok((ws[i].id, ws[i].bounds, disp, reg))
}

/// Where the largest on-screen window of process `venus` lies on the main display.
fn window(venus: u32) -> Result<Region, String> {
    window_info(venus).map(|(_, _, _, region)| region)
}

/// Runs each command the harness drops into the exchange directory ($1), in
/// turn, from inside an Eon terminal. `ready` holds the directory it started
/// in; a command's output goes to N.out and its exit status to N.status,
/// and fd 3 is the terminal itself.
const DRIVER: &str = r#"start=$(pwd)
cd "$1" || exit 1
exec 3>&1
printf '%s\n' "$start" > ready.tmp && mv ready.tmp ready
n=1
while [ ! -e stop ]; do
  if [ -e "$n.cmd" ]; then
    /bin/sh "$n.cmd" > "$n.out" 2>&1
    echo "$?" > "$n.tmp"
    mv "$n.tmp" "$n.status"
    n=$((n + 1))
  else
    sleep 0.2
  fi
done
"#;

/// Hands command `n` to the driver in `directory` and waits for its exit
/// status and output.
fn exchange(
    directory: &Path,
    n: u32,
    script: &str,
    deadline: Instant,
) -> Result<(String, String), Failure> {
    let written = directory.join(format!("{n}.tmp-cmd"));
    fs::write(&written, script)
        .and_then(|()| fs::rename(&written, directory.join(format!("{n}.cmd"))))
        .map_err(|error| Failure::Check(format!("driver command {n}: {error}")))?;
    let status = until(deadline, || {
        Ok(fs::read_to_string(directory.join(format!("{n}.status"))).ok())
    })?;
    let output = fs::read_to_string(directory.join(format!("{n}.out"))).unwrap_or_default();
    Ok((status.trim().to_owned(), output))
}

/// Quotes `text` as one /bin/sh word.
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    parent: u32,
    pub command: String,
}

impl Process {
    /// The executable's file name.
    pub fn name(&self) -> &str {
        let program = self.command.split_whitespace().next().unwrap_or("");
        program.rsplit('/').next().unwrap_or(program)
    }
}

/// This user's processes.
pub fn listing(log: &mut Log, deadline: Instant) -> Result<Vec<Process>, Failure> {
    let user = succeed(log, Command::new("id").arg("-u"), deadline, true)?;
    let user = String::from_utf8_lossy(&user).trim().to_owned();
    // Every process, with no column cut short; BSD ps -U would leave out
    // those without a controlling terminal.
    let listing = capture_stdout(
        log,
        Command::new("ps").args(["-A", "-ww", "-o", "uid=,pid=,ppid=,command="]),
        deadline,
    )?;
    let processes = parse_processes(&String::from_utf8_lossy(&listing), &user);
    log.line(&format!(
        "mac-proof: {} processes for this user",
        processes.len()
    ));
    Ok(processes)
}

/// `ps -o uid=,pid=,ppid=,command=` lines of user id `user`.
fn parse_processes(listing: &str, user: &str) -> Vec<Process> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            if fields.next()? != user {
                return None;
            }
            let pid = fields.next()?.parse().ok()?;
            let parent = fields.next()?.parse().ok()?;
            Some(Process {
                pid,
                parent,
                command: fields.collect::<Vec<_>>().join(" "),
            })
        })
        .collect()
}

/// The processes in `roots` or whose command names a `marker`, and all
/// their descendants.
fn ours(listing: &[Process], roots: &[u32], markers: &[String]) -> Vec<Process> {
    let mut chosen: BTreeSet<u32> = listing
        .iter()
        .filter(|process| {
            roots.contains(&process.pid)
                || markers
                    .iter()
                    .any(|marker| process.command.contains(marker.as_str()))
        })
        .map(|process| process.pid)
        .collect();
    loop {
        let before = chosen.len();
        for process in listing {
            if chosen.contains(&process.parent) {
                chosen.insert(process.pid);
            }
        }
        if chosen.len() == before {
            break;
        }
    }
    listing
        .iter()
        .filter(|process| chosen.contains(&process.pid))
        .cloned()
        .collect()
}

/// Whether `eon session --json` shows one pane and no busy terminal: the
/// tab's default shell leads its own terminal (EON-C11).
fn idle_shell(workspace: &Value) -> bool {
    panes(workspace).len() == 1
        && workspace["busy"]["terminals"]
            .as_array()
            .is_some_and(Vec::is_empty)
}

/// Rejects a failed shell command while waiting for the app's Helix process.
fn helix_command(text: &str, personal_mac: bool) -> Outcome {
    let lower = text.to_ascii_lowercase();
    check(
        ![
            "invalid command",
            "command not found",
            "unknown command",
            ": not found",
            " not found.",
        ]
        .iter()
        .any(|error| lower.contains(error)),
        || {
            format!(
                "the app shell could not start Helix:\n{}",
                if personal_mac {
                    "pane text left out on a personal Mac"
                } else {
                    text
                }
            )
        },
    )
}

/// Which directory entry `path` is: its directory with symbolic links
/// resolved, and its own name as written, so that two links in one
/// directory to one file stay distinct.
fn entry(path: &Path) -> Result<PathBuf, String> {
    let (Some(directory), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(format!("{} names no directory entry", path.display()));
    };
    fs::canonicalize(directory)
        .map(|directory| directory.join(name))
        .map_err(|error| format!("{}: {error}", directory.display()))
}

/// Checks that `found` names the directory entries of `expected`, in order.
/// A package's files may be reached through a directory of links to it.
fn same_entries(found: &[PathBuf], expected: &[PathBuf]) -> Result<(), String> {
    let entries = |paths: &[PathBuf]| paths.iter().map(|path| entry(path)).collect();
    let differ = || format!("app shell resolved {found:?}, expected {expected:?}");
    let (found, expected): (Result<Vec<_>, _>, Result<Vec<_>, _>) =
        (entries(found), entries(expected));
    match (found, expected) {
        (Ok(found), Ok(expected)) if found == expected => Ok(()),
        (Err(error), _) | (_, Err(error)) => Err(format!("{}: {error}", differ())),
        _ => Err(differ()),
    }
}

#[derive(Debug, PartialEq)]
struct Pane {
    id: String,
    tab: String,
    terminal: String,
}

/// Every pane of `eon session --json`, tab by tab.
fn panes(workspace: &Value) -> Vec<Pane> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    workspace["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|tab| {
            tab["panes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |pane| Pane {
                    id: text(&pane["id"]),
                    tab: text(&tab["id"]),
                    terminal: text(&pane["terminal"]),
                })
        })
        .collect()
}

fn pane_ids(workspace: &Value) -> BTreeSet<String> {
    panes(workspace).into_iter().map(|pane| pane.id).collect()
}

fn active_tab(workspace: &Value) -> Option<&Value> {
    let active = workspace["active_tab"].as_str()?;
    workspace["tabs"]
        .as_array()?
        .iter()
        .find(|tab| tab["id"] == active)
}

/// The active tab and its selected pane.
fn selection(workspace: &Value) -> (String, String) {
    let active = workspace["active_tab"].as_str().unwrap_or_default();
    let pane = active_tab(workspace).and_then(|tab| tab["selected_pane"].as_str());
    (active.to_owned(), pane.unwrap_or_default().to_owned())
}

/// The active tab's shown popup.
fn shown_popup(workspace: &Value) -> Option<&Value> {
    let tab = active_tab(workspace)?;
    let shown = tab["selected_popup"].as_str()?;
    tab["popups"]
        .as_array()?
        .iter()
        .find(|popup| popup["id"] == shown)
}

/// The file is visible in the shown Editor, with the original panes intact.
fn edit_observed(workspace: &Value, before: &BTreeSet<String>, read: &Value, token: &str) -> bool {
    shown_popup(workspace).is_some_and(|popup| {
        popup["entry"] == "editor"
            && popup["id"]
                .as_str()
                .is_some_and(|id| !id.is_empty() && read["popup"] == id)
            && read["text"]
                .as_str()
                .is_some_and(|text| text.contains(token))
            && pane_ids(workspace) == *before
    })
}

/// Index and display-share region of the largest valid window in `windows`.
fn largest_region(
    windows: &[[f64; 4]],
    [across, down]: [f64; 2],
) -> Result<(usize, Region), String> {
    let largest = windows
        .iter()
        .enumerate()
        .filter(|(_, w)| w.iter().all(|n| n.is_finite()) && w[2] > 0.0 && w[3] > 0.0)
        .max_by(|(_, a), (_, b)| (a[2] * a[3]).total_cmp(&(b[2] * b[3])));
    match largest {
        Some((i, &[x, y, width, height])) if across > 0.0 && down > 0.0 => Ok((
            i,
            Region {
                x: x / across,
                y: y / down,
                width: width / across,
                height: height / down,
            },
        )),
        _ => Err(format!(
            "no on-screen window with an area among {windows:?} on a {across}x{down} display"
        )),
    }
}

/// Checks that `eon versions` names `target` for Eon and each component.
fn versions_name(report: &str, target: &str) -> Result<(), String> {
    let product = format!("eon {target}");
    let lines: Vec<&str> = report.lines().skip_while(|line| *line != product).collect();
    if lines.len() < 2 {
        return Err(format!("no `{product}` line followed by components"));
    }
    match lines
        .iter()
        .find(|line| !line.ends_with(&format!(" {target}")))
    {
        Some(line) => Err(format!("`{line}` names another target than {target}")),
        None => Ok(()),
    }
}

/// A grant's availability.
fn grant(granted: bool, need: Need) -> Availability {
    match granted {
        true => Ok(()),
        false => Err(format!(
            "not granted; grant {} once to the program that runs the tool (over SSH, sshd-keygen-wrapper) in System Settings > Privacy & Security, which takes a click on the Mac",
            need.as_str()
        )),
    }
}

/// Whether `user` holds the Mac's screen, from the owner of /dev/console.
fn console(owner: &str, user: &str) -> Availability {
    match owner {
        _ if owner == user => Ok(()),
        "root" | "" => Err(format!(
            "no one is logged in to the Mac's screen; log {user} in, or, with FileVault off, turn on automatic login with `sudo sysadminctl -autologin set -userName {user} -password -` and restart"
        )),
        _ => Err(format!("{owner} holds the Mac's screen, not {user}")),
    }
}

fn session(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).trim().to_owned();
    let user = text(succeed(log, Command::new("id").arg("-un"), deadline, true)?);
    let owner = text(succeed(
        log,
        Command::new("stat").args(["-f", "%Su", "/dev/console"]),
        deadline,
        true,
    )?);
    scenario.gui = console(&owner, &user);
    // Every other step needs the GUI login, so without it the grants do not
    // matter.
    if scenario.gui.is_ok() {
        let (screen, keys) = mac::grants().map_err(Failure::Check)?;
        scenario.screen = grant(screen, Need::Screen);
        scenario.keys = grant(keys, Need::Keys);
    }
    for need in [Need::Gui, Need::Screen, Need::Keys] {
        log.line(&format!(
            "mac-proof: {}: {}",
            need.as_str(),
            match scenario.available(need) {
                Ok(()) => "available",
                Err(reason) => reason,
            }
        ));
    }
    Ok(())
}

fn app_bundle(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let mut app = scenario.child("app", "app", "ea");
    let result = (|| {
        app.prepare()?;
        let failed = |error: io::Error| Failure::Check(format!("app fixture: {error}"));
        fs::write(
            app.home().join(".config/eon/config.toml"),
            "[anima]\nenabled = false\n",
        )
        .map_err(failed)?;
        let profile = app.home().join(".nix-profile/bin");
        fs::create_dir_all(&profile).map_err(failed)?;
        let probe = profile.join("eon-host-path-probe");
        fs::write(&probe, "#!/bin/sh\nprintf 'eon-host-path-ok\\n'\n").map_err(failed)?;
        fs::set_permissions(&probe, fs::Permissions::from_mode(0o700)).map_err(failed)?;
        for name in [".profile", ".bash_profile", ".zprofile", ".zshrc"] {
            fs::write(
                app.home().join(name),
                "export PATH=\"$HOME/.nix-profile/bin:$PATH\"\n",
            )
            .map_err(failed)?;
        }
        fs::create_dir_all(app.home().join(".config/fish")).map_err(failed)?;
        fs::write(
            app.home().join(".config/fish/config.fish"),
            "set -gx PATH $HOME/.nix-profile/bin $PATH\n",
        )
        .map_err(failed)?;
        app.start_app(&app.package.join("Applications/Eon.app"), log)?;
        app.wait_for_workspace(log, deadline)?;
        app.wait_for_venus(log, deadline)?;
        log.line("mac-proof: waiting for the default shell to leave the busy list");
        until(deadline, || {
            Ok(idle_shell(&app.workspace(log, deadline)?).then_some(()))
        })?;
        // A shell that leads its terminal may not read input yet, and the
        // terminal echoes what it has not read: only a command's effect shows
        // that the shell ran it. This one also shows where `--dir` put it.
        let started = app.root.join("started");
        let report = format!(
            "$env.PWD | save --force {}",
            quote(&started.to_string_lossy())
        );
        let directory = app.pasted(&report, log, deadline, |_, _| {
            Ok(fs::read_to_string(&started)
                .ok()
                .map(|text| PathBuf::from(text.trim()))
                .filter(|directory| directory.is_absolute()))
        })?;
        let work = app.work();
        let resolve = |path: &Path| {
            fs::canonicalize(path)
                .map_err(|error| Failure::Check(format!("{}: {error}", path.display())))
        };
        check(resolve(&directory)? == resolve(&work)?, || {
            format!(
                "the app's shell started in {}, not in --dir's {}",
                directory.display(),
                work.display()
            )
        })?;
        log.line(&format!(
            "mac-proof: the app's shell ran a pasted command in {}",
            directory.display()
        ));
        let paths = app.root.join("paths.json");
        let ran = app.root.join("host-tool");
        let text = format!(
            "which eon hx eon-host-path-probe | get path | to json | save --force {}; eon-host-path-probe | save --force {}; hx",
            quote(&paths.to_string_lossy()),
            quote(&ran.to_string_lossy())
        );
        app.copy(&text, log, deadline)?;
        app.press(&[PASTE, RETURN], log, deadline)?;
        let resolved: Vec<String> = until(deadline, || {
            Ok(fs::read(&paths)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok()))
        })?;
        let expected = vec![
            app.package.join("libexec/eon/bin/eon"),
            app.package.join("libexec/eon/bin/hx"),
            probe,
        ];
        let found: Vec<PathBuf> = resolved.iter().map(PathBuf::from).collect();
        same_entries(&found, &expected).map_err(Failure::Check)?;
        until(deadline, || {
            Ok(fs::read_to_string(&ran)
                .is_ok_and(|text| text.trim() == "eon-host-path-ok")
                .then_some(()))
        })?;
        log.line(&format!(
            "mac-proof: bundle shell resolved {resolved:?}; profile-only tool ran"
        ));
        let pane = selection(&app.workspace(log, deadline)?).1;
        until(deadline, || {
            let output = capture_stdout(
                log,
                &mut app.eon(&["pane", "read", &pane, "--json"]),
                deadline,
            )?;
            let reply: Value = serde_json::from_slice(&output)
                .map_err(|error| Failure::Check(format!("app pane read: {error}")))?;
            helix_command(reply["text"].as_str().unwrap_or_default(), app.personal_mac)?;
            Ok(app
                .processes(log, deadline)?
                .iter()
                .any(|process| matches!(process.name(), "hx" | ".hx-wrapped"))
                .then_some(()))
        })?;
        log.line("mac-proof: typing hx started the packaged Helix");
        if app.screen.is_ok() {
            app.window_capture("app-helix", log, deadline)?;
        }
        stop(&mut app, log, deadline)
    })();
    if result.is_err() {
        // A `stop` that failed has logged its own evidence and cleaned up.
        if app.supervisor.is_some() {
            app.failure_evidence(log);
        }
        app.clean(log);
    }
    result
}

fn proc_start(pid: u32) -> Option<u64> {
    let info = eon_process::process_info(pid).ok()??;
    (!info.ended).then_some(info.start)
}

fn open_app(bundle: &Path) -> Command {
    let mut c = Command::new("/usr/bin/open");
    c.env_clear().arg("-a").arg(bundle);
    c
}

fn set_bundle_id(plist: &str, id: &str) -> Result<String, String> {
    const K: &str = "<key>CFBundleIdentifier</key>";
    let (pre, rest) = plist.split_once(K).ok_or("missing CFBundleIdentifier")?;
    if rest.contains(K) {
        return Err("duplicate CFBundleIdentifier".into());
    }
    let trim = rest.trim_start();
    let ws = &rest[..rest.len() - trim.len()];
    let (_, tail) = trim
        .strip_prefix("<string>")
        .and_then(|s| s.split_once("</string>"))
        .ok_or("CFBundleIdentifier missing <string>")?;
    Ok(format!("{pre}{K}{ws}<string>{id}</string>{tail}"))
}

fn isolated_app_copy(
    src: &Path,
    dst: &Path,
    id: &str,
    env_cmd: &Command,
    pids: &Path,
) -> Result<PathBuf, String> {
    let err = |e: io::Error| format!("app copy: {e}");
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).map_err(err)?;
    }
    let st = Command::new("/bin/sh")
        .args(["-c", r#"cp -RL "$1" "$2" && chmod -R u+w "$2""#, "_"])
        .args([src, dst])
        .status()
        .map_err(err)?;
    if !st.success() {
        return Err(format!("app copy failed: {st}"));
    }
    let pp = dst.join("Contents/Info.plist");
    let plist = set_bundle_id(&fs::read_to_string(&pp).map_err(err)?, id)?;
    fs::write(&pp, plist).map_err(err)?;
    let cp = dst.join("Contents/Resources/bin/eon");
    let cli = fs::read_to_string(&cp).map_err(err)?;
    let (h, b) = cli
        .split_once('\n')
        .filter(|(h, _)| h.starts_with("#!"))
        .ok_or("copied Resources/bin/eon is not a script")?;
    let q = quote(&pids.display().to_string());
    fs::write(&cp, format!("{h}\nprintf '%s\\n' \"$$\" >> {q}\n{b}")).map_err(err)?;
    let exe = dst.join("Contents/MacOS/Eon");
    fs::rename(&exe, dst.join("Contents/MacOS/Eon-launcher")).map_err(err)?;
    let mut ea = String::new();
    for (k, v) in env_cmd.get_envs().filter_map(|(k, v)| Some((k, v?))) {
        ea += &format!(" {}={}", k.to_string_lossy(), quote(&v.to_string_lossy()));
    }
    let sh = format!("#!/bin/sh\nexec /usr/bin/env -i{ea} \"${{0%/*}}/Eon-launcher\" \"$@\"\n");
    fs::write(&exe, sh).map_err(err)?;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).map_err(err)?;
    Ok(dst.to_path_buf())
}

#[derive(Debug, PartialEq, Eq)]
enum VenusCheck {
    Matched,
    Retry(String),
    Fatal(String),
}

fn check_bundled_venus(id: &mac::AppIdentity, bundle: &Path, want: &str, pid: u32) -> VenusCheck {
    use VenusCheck::{Fatal, Matched, Retry};
    let Some(exe) = id.executable.as_deref() else {
        return Retry(format!("Venus {pid} has no executable"));
    };
    let Ok(w) = fs::canonicalize(bundle.join("Contents/MacOS/.eon-venus-wrapped")) else {
        return Fatal("bundled Venus missing".into());
    };
    let Ok(g) = fs::canonicalize(exe) else {
        return Fatal(format!("live Venus {} unreadable", exe.display()));
    };
    if g != w {
        return Fatal(format!("live Venus {} != {}", g.display(), w.display()));
    }
    if !id.regular_dock_app {
        return Fatal(format!("Venus {pid} is not a Regular Dock app"));
    }
    if id.bundle_id.as_deref() != Some(want) {
        return Retry(format!("Venus {pid} bundle {:?} != {want:?}", id.bundle_id));
    }
    if id.name.as_deref() != Some("Eon") {
        return Retry(format!("Venus {pid} application name {:?} != Eon", id.name));
    }
    if id.peers != [pid] {
        return Retry(format!("Dock peers {want}: {:?} != [{pid}]", id.peers));
    }
    Matched
}

fn busy_quit(
    p: &mut Scenario,
    pid: u32,
    pane: &str,
    check_modal_focus: bool,
    log: &mut Log,
    end: Instant,
    mut alive: impl FnMut(&mut Scenario, &mut Log, &str) -> Outcome,
) -> Outcome {
    let id = p.window.clone();
    let w = id.as_deref();
    let mut send = vec!["pane", "send"];
    let mut read = vec!["pane", "read"];
    if let Some(w) = w {
        send.extend(["--window", w]);
        read.extend(["--window", w]);
    }
    send.extend([pane, "--enter", "--force", "--", RUNE_BUSY]);
    read.push(pane);
    p.act(&send, log, end)?;
    until(end, || {
        let r = p.act(&read, log, end)?;
        Ok(pane_busy(&p.workspace(log, end)?, &r, pane).then_some(()))
    })?;
    let focus = |p: &Scenario, log: &mut Log, want: Option<&str>, why: &str| -> Outcome {
        if !check_modal_focus {
            return Ok(());
        }
        let dl = end.min(Instant::now() + MINUTE / 4);
        until(dl, || {
            let f = &p.workspace(log, dl)?["focus"];
            let ok = f["window_focused"] == true
                && want.map_or_else(|| f["target"].is_null(), |pn| f["target"]["pane"] == pn);
            Ok(ok.then_some(()))
        })
        .map_err(|e| failed_while(why, e))
    };
    focus(p, log, Some(pane), "terminal not focused before Quit")?;
    let quit = || mac::ask(pid, true).map_err(Failure::Check);
    quit().and_then(|()| quit())?;
    focus(p, log, None, "native Quit did not open busy prompt")?;
    alive(p, log, "two native Quits while busy")?;
    if p.keys.is_ok() {
        mac::press(pid, &[(ESCAPE.code, 0), (RETURN.code, 0)]).map_err(Failure::Check)?;
        alive(p, log, "Escape and Return")?;
        focus(p, log, Some(pane), "Escape did not dismiss prompt")?;
        mac::press(pid, &[(SHORTCUTS.code, SHORTCUTS.flags)]).map_err(Failure::Check)?;
        thread::sleep(Duration::from_secs(1));
        quit()?;
        ended(p, log, end, || drop(mac::press(pid, &[(RETURN.code, 0)])))
    } else {
        let t = w.unwrap_or("all");
        let sr = p.act(&["window", "stop", t], log, end)?;
        check_stop_reply(&sr, &format!("eon window stop {t}"))?;
        ended(p, log, end, || {})
    }
}

fn reopen_ways(
    p: &mut Scenario,
    v: u32,
    log: &mut Log,
    end: Instant,
    mut open: impl FnMut(&mut Log) -> Outcome,
    mut alive: impl FnMut(&mut Scenario, &mut Log, &str) -> Outcome,
) -> Outcome {
    let back = || mac::is_active(v) == Ok(true) && mac::windows(v).is_ok_and(|w| !w.0.is_empty());
    let off = || mac::windows(v).is_ok_and(|w| w.0.is_empty());
    for way in ["reopen behind Finder", "reopen hidden", "reopen minimized"] {
        let away = match way {
            "reopen hidden" => hide(v, end.min(Instant::now() + MINUTE / 6)).map(|()| true)?,
            "reopen minimized" => p.keys.is_ok() && minimize(v, log, end)?,
            _ => finder_focus(v, log, end.min(Instant::now() + MINUTE / 4)).map(|_| true)?,
        };
        let r_end = end.min(Instant::now() + MINUTE / 3);
        if away {
            let gone = || (way == "reopen behind Finder" && !back()) || off();
            until(r_end, || Ok(gone().then_some(()))).map_err(|e| failed_while(way, e))?;
            open(log)?;
            until(r_end, || Ok(back().then_some(()))).map_err(|e| failed_while(way, e))?;
            alive(p, log, way)?;
        }
    }
    Ok(())
}

fn app_lifecycle(scenario: &mut Scenario, log: &mut Log, end: Instant) -> Outcome {
    let mut app = scenario.child("app-lifecycle", "app-dock", "ed");
    let res = app_lifecycle_body(&mut app, log, end);
    if !app.runtime_owned {
        let _ = fs::remove_dir_all(&app.root);
        return res;
    }
    if res.is_err() {
        app.failure_evidence(log);
        let dl = Instant::now() + Duration::from_secs(15);
        let _ = app.act(&["window", "stop", "all"], log, dl);
    }
    let left = app.clean(log);
    let ok = check(left.is_empty(), || format!("app-lifecycle left: {left:?}"));
    settle(res, ok)
}

fn app_lifecycle_body(app: &mut Scenario, log: &mut Log, end: Instant) -> Outcome {
    let err = |e: io::Error| Failure::Check(format!("app-lifecycle io: {e}"));
    app.prepare()?;
    let cfg = app.home().join(".config/eon/config.toml");
    fs::write(cfg, "[anima]\nenabled = false\n").map_err(err)?;
    let bid = format!("org.yazelix.eon.test.app.{}", std::process::id());
    let src = app.package.join("Applications/Eon.app");
    let pids = app.root.join("app-launch.pids");
    let bundle = isolated_app_copy(&src, &app.root.join("Eon.app"), &bid, &app.eon(&[]), &pids)
        .map_err(Failure::Check)?;
    app.app = true;
    let open = |log: &mut Log| succeed(log, &mut open_app(&bundle), end, false).map(drop);
    let pres = |app: &mut Scenario, log: &mut Log| -> Result<(u32, (u32, u64)), Failure> {
        let mut why = "bundled Venus did not appear".to_owned();
        until(end, || {
            let ps = app.processes(log, end)?;
            let mut vs = ps.iter().filter(|p| p.name().contains("eon-venus"));
            let Some(v) = vs.next() else { return Ok(None) };
            check(vs.next().is_none(), || format!("duplicate Venus: {ps:?}"))?;
            let sup = (v.parent > 1 && ps.iter().any(|p| p.pid == v.parent))
                .then(|| proc_start(v.parent))
                .flatten();
            let Some(st) = sup else {
                why = format!("Venus {} parent {} not live", v.pid, v.parent);
                return Ok(None);
            };
            if !mac::windows(v.pid).is_ok_and(|(w, _)| !w.is_empty()) {
                why = format!("Venus {} has no window", v.pid);
                return Ok(None);
            }
            match mac::app_identity(v.pid).map(|i| check_bundled_venus(&i, &bundle, &bid, v.pid)) {
                Ok(VenusCheck::Matched) => Ok(Some((v.pid, (v.parent, st)))),
                Ok(VenusCheck::Fatal(e)) => Err(Failure::Check(e)),
                Ok(VenusCheck::Retry(e)) | Err(e) => {
                    why = e;
                    Ok(None)
                }
            }
        })
        .map_err(|e| failed_while(&why, e))
    };
    let idle = |app: &Scenario, log: &mut Log| -> Result<Value, Failure> {
        until(end, || {
            let ws = app.workspace(log, end)?;
            if idle_shell(&ws) && ws["running"]["others"].is_array() {
                return Ok(Some(ws));
            }
            if panes(&ws).is_empty()
                && let Some(id) = shown_popup(&ws).and_then(|p| p["id"].as_str())
                && !id.is_empty()
            {
                let _ = app.act(&["popup", "hide", id], log, end);
            }
            Ok(None)
        })
    };
    let one = |ws: &Value| ws["running"]["others"] == json!([]);

    // (a)+(b) Cold no-arg launch, bundled Regular Dock Venus, kernel-pinned supervisor identity.
    open(log)?;
    let ws0 = app.wait_for_workspace(log, end)?;
    let ok0 = ws0["running"]["this"]["client"] == "shipping";
    check(ok0, || format!("bad client: {ws0}"))?;
    let (v1, sup1) = pres(app, log)?;
    let ws1 = idle(app, log)?;
    let gen1 = ws1["generation"].as_str().filter(|g| !g.is_empty());
    let gen1 = gen1
        .ok_or_else(|| Failure::Check(format!("no gen: {ws1}")))?
        .to_owned();
    let (pane0, terms1) = (panes(&ws1)[0].id.clone(), terminal_ids(&ws1));
    let ok1 = one(&ws1) && !terms1.is_empty() && !terms1.contains("");
    check(ok1, || format!("bad launch: {ws1}"))?;
    let same = |a: &mut Scenario, l: &mut Log, w: (u32, (u32, u64)), why: &str| {
        let got = pres(a, l)?;
        check(got == w, || format!("{why}: {got:?} != {w:?}"))?;
        let ws = a.workspace(l, end)?;
        let ok = one(&ws) && ws["generation"] == gen1 && terminal_ids(&ws) == terms1;
        check(ok, || format!("{why}: {ws}"))
    };

    // (c) Reopen while running raises the same presenter without new supervisor or terminals.
    reopen_ways(app, v1, log, end, open, |a, l, w| same(a, l, (v1, sup1), w))?;

    // (d) Keyed Alt+Shift+D Detach (with keys) or Venus-loss SIGKILL crash-relaunch (hosted).
    let lbl = if app.keys.is_ok() {
        app.press(&[DETACH], log, end)?;
        "detach relaunch"
    } else {
        let mut k = Command::new("kill");
        succeed(log, k.args(["-KILL", &v1.to_string()]), end, false)?;
        "Venus-loss crash-relaunch"
    };
    until(end, || Ok(app.venus(log, end)?.is_none().then_some(())))?;
    let sup_ok = proc_start(sup1.0) == Some(sup1.1)
        && app.processes(log, end)?.iter().any(|p| p.pid == sup1.0);
    check(sup_ok, || format!("supervisor {sup1:?} lost after {lbl}"))?;
    let det = app.workspace(log, end)?;
    let det_ok = det["generation"] == gen1 && terminal_ids(&det) == terms1;
    check(det_ok, || format!("{lbl}: {det}"))?;
    open(log)?;
    let (v2, sup2) = pres(app, log)?;
    let ok2 = v2 != v1 && sup2 == sup1;
    check(ok2, || format!("{lbl}: ({v2},{sup2:?}) != ({v1},{sup1:?})"))?;
    same(app, log, (v2, sup1), lbl)?;

    // (e) Native Quit: busy prompt deferral (Escape/Return with keys, CLI Stop hosted) + idle Quit.
    open(log)?;
    busy_quit(app, v2, &pane0, true, log, end, |a, l, w| {
        thread::sleep(Duration::from_secs(2));
        same(a, l, (v2, sup1), w)
    })?;
    open(log)?;
    app.wait_for_workspace(log, end)?;
    let (v3, _) = pres(app, log)?;
    idle(app, log)?;
    mac::ask(v3, true).map_err(Failure::Check)?;
    ended(app, log, end, || drop(mac::ask(v3, true)))
}

fn terminal_ids(workspace: &Value) -> BTreeSet<String> {
    panes(workspace).into_iter().map(|p| p.terminal).collect()
}

fn is_reload_focus_refusal(r: &Value) -> bool {
    let e = &r["error"];
    e["code"] == "reload-refused" && e["detail"].as_str().is_some_and(|d| d.contains("focus"))
}

fn is_lower_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `dir` joined with each of `parts`, every one a real directory rather than a symlink.
fn real_dirs(dir: &Path, parts: &[&str]) -> Option<PathBuf> {
    parts.iter().try_fold(dir.to_path_buf(), |d, part| {
        let d = d.join(part);
        fs::symlink_metadata(&d).ok()?.is_dir().then_some(d)
    })
}

/// Independent window `id`'s directory: typed `w-<8hex>` (EON-C23) lives at `w/<8hex>`.
fn owned_window(runtime: &Path, id: &str) -> Option<PathBuf> {
    let hex = id.strip_prefix("w-").filter(|hex| is_lower_hex(hex, 8))?;
    real_dirs(runtime, &["w", hex])
}

/// The control socket of session reply `ws`'s generation, in window `id` or
/// else the default namespace at `runtime`.
fn workspace_socket(runtime: &Path, id: Option<&str>, ws: &Value) -> Option<PathBuf> {
    let root = id.map_or(Some(runtime.to_path_buf()), |id| owned_window(runtime, id));
    generation_socket(&root?, ws["generation"].as_str()?, id.is_some())
}

/// The Orbit socket of `terminal-N` beside the generation's control socket
/// `eon`, which `eon session --json` keeps INTERNAL (EON-C10).
fn orbit_socket(eon: &Path, terminal: &str) -> String {
    let name = match terminal {
        "terminal-1" => "orbit.sock".to_owned(),
        terminal => format!("{terminal}.sock"),
    };
    eon.with_file_name(name).to_string_lossy().into_owned()
}

fn generation_socket(window: &Path, generation: &str, independent: bool) -> Option<PathBuf> {
    let digest = generation.strip_prefix("g1-")?;
    if !is_lower_hex(digest, 32) {
        return None;
    }
    let parent = if independent {
        let missing = |name| {
            fs::symlink_metadata(window.join(name))
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        };
        match (missing("g"), missing("generations")) {
            (false, true) => "g",
            (true, false) => "generations",
            _ => return None,
        }
    } else {
        "generations"
    };
    let socket = real_dirs(window, &[parent, generation])?.join("eon.sock");
    fs::symlink_metadata(&socket)
        .ok()?
        .file_type()
        .is_socket()
        .then_some(socket)
}

fn lifecycle_presenter(process: &Process, window: &Path) -> bool {
    if !matches!(process.name(), "eon-venus" | ".eon-venus-wrapped") {
        return false;
    }
    let mut args = process.command.split_whitespace();
    let socket = args
        .find(|&arg| arg == "--workspace")
        .and_then(|_| args.next());
    let Some(socket) = socket.map(Path::new) else {
        return false;
    };
    let expected = socket
        .parent()
        .and_then(Path::file_name)
        .and_then(|id| id.to_str());
    expected
        .and_then(|generation| generation_socket(window, generation, true))
        .as_deref()
        == Some(socket)
}

fn is_apple_events_denied(s: &str) -> bool {
    let lo = s.to_ascii_lowercase();
    s.contains("-1743") || lo.contains("not authorized to send apple events")
}

fn check_lifecycle_reload(r: &Value, id: &str, venus: &str) -> Outcome {
    let ok = r["window"] == id && r["accepted"] == true && r["venus"] == venus;
    check(ok, || format!("unexpected reload reply for {id}: {r}"))
}

fn check_stop_reply(reply: &Value, cmd: &str) -> Outcome {
    fn a(v: &Value) -> &[Value] {
        v.as_array().map(Vec::as_slice).unwrap_or_default()
    }
    let mut it = a(&reply["windows"])
        .iter()
        .flat_map(|w| a(&w["results"]))
        .peekable();
    let ok = reply["schema_version"] == 1
        && it.peek().is_some()
        && it.all(|r| r.get("stopped").is_some());
    check(ok, || format!("{cmd} replied {reply}"))
}

#[derive(Clone, Default)]
struct CaptureReport {
    disp: Option<[f64; 2]>,
    win: Option<[f64; 4]>,
    px: Option<(u32, u32)>,
    png_written: bool,
    switched_to: Option<String>,
    switch_err: Option<String>,
    switch_skipped: bool,
    resize_err: Option<String>,
    cap_err: Option<String>,
    denied: bool,
    clamped: bool,
}

fn capture_gate(r: &CaptureReport, screen: bool) -> Result<Option<String>, Failure> {
    let cap = r.cap_err.as_deref().filter(|_| screen);
    let (re, sw) = (r.resize_err.as_deref(), r.switch_err.as_deref());
    if let Some(e) = cap.or(sw).or(re.filter(|e| !is_apple_events_denied(e))) {
        return Err(Failure::Check(e.to_owned()));
    }
    Ok(re.map(|e| format!("needs System Events Automation: {e}")))
}

fn geometry_json(r: &CaptureReport, ds: &[retina::Display]) -> Value {
    let ((rw, rh), main) = (SMALL_SCREEN, ds.iter().find(|d| d.main));
    let modes = |d: &retina::Display| d.modes.iter().map(ToString::to_string).collect::<Vec<_>>();
    let ok_w = |w: [f64; 4]| w[2] == f64::from(rw) && w[3] == f64::from(rh);
    let errs = [&r.cap_err, &r.resize_err, &r.switch_err];
    let clean = !r.denied && errs.iter().all(|e| e.is_none());
    let is1x = main.is_some_and(|d| d.current.is_1x());
    let achieved = clean && is1x && r.win.is_some_and(ok_w) && r.px == Some((rw, rh));
    json!({
        "requested_logical": [rw, rh], "requested_scale": 1, "display_logical": r.disp,
        "display_mode": main.map(|d| d.current.to_string()), "display_scale": main.map(|d| d.current.scale()),
        "offered_modes": main.map(modes).unwrap_or_default(), "switched_to": r.switched_to,
        "switch_skipped": r.switch_skipped, "switch_error": r.switch_err,
        "resize_error": r.resize_err, "screen_recording_denied": r.denied,
        "capture_png": r.png_written.then_some("captures/window-lifecycle-window.png"),
        "capture_error": r.cap_err, "window_bounds": r.win, "capture_pixels": r.px.map(|(w, h)| [w, h]),
        "achieved_1280x800": achieved, "runner_clamped": r.clamped,
    })
}

fn rule11_mode(cur: retina::Mode, modes: &[retina::Mode]) -> (Option<retina::Mode>, bool) {
    let (rw, rh) = SMALL_SCREEN;
    let k = |m: retina::Mode| (m.width, m.height, m.pixel_width, m.pixel_height);
    if let Some(t) = retina::desktop_at_least(modes, rw, rh + MENU_BAR) {
        return ((k(t) != k(cur)).then_some(t), false);
    }
    if cur.fits_1x(rw, rh + MENU_BAR) {
        return (None, false);
    }
    let fb = retina::desktop_at_least(modes, rw, rh).filter(|&m| k(m) != k(cur));
    (fb, true)
}

fn switch_rule11(personal: bool, rep: &mut CaptureReport, log: &mut Log) -> Option<mac::Switched> {
    let ds = mac::displays().map_err(|e| rep.switch_err = Some(e)).ok()?;
    log_displays(log, &ds);
    let Some(m) = ds.iter().find(|d| d.main) else {
        rep.switch_err = Some("no main display".into());
        return None;
    };
    let (mode, clamped) = rule11_mode(m.current, &m.modes);
    if personal {
        rep.switch_skipped = mode.is_some() || clamped;
        return None;
    }
    rep.clamped = clamped;
    let mode = mode?;
    match mac::switch(m.id, mode) {
        Ok(g) => {
            rep.switched_to = Some(mode.to_string());
            thread::sleep(Duration::from_millis(500));
            Some(g)
        }
        Err(e) => {
            (rep.clamped, rep.switch_err) = (false, Some(format!("switch {mode}: {e}")));
            None
        }
    }
}

fn lifecycle_live(p: &Scenario, pane: &str, tag: &str, log: &mut Log, end: Instant) -> Outcome {
    let id = p.window.as_deref().unwrap_or_default();
    let want = format!("mp_ok_{tag}");
    let cmd = format!("/bin/sh -c 'printf %s%s mp_ok_ {tag}'");
    let wait = end.min(Instant::now() + Duration::from_secs(30));
    let a = [
        "pane", "send", "--window", id, pane, "--enter", "--force", "--", &cmd,
    ];
    loop {
        p.act(&a, log, wait)?;
        let sl = wait.min(Instant::now() + Duration::from_secs(5));
        match until(sl, || {
            let mut c = p.eon(&["pane", "read", "--window", id, pane, "--json"]);
            let out = capture_stdout(log, &mut c, sl)?;
            let r: Value =
                serde_json::from_slice(&out).map_err(|e| Failure::Check(e.to_string()))?;
            Ok(r["text"]
                .as_str()
                .is_some_and(|t| t.contains(&want))
                .then_some(()))
        }) {
            Err(Failure::Timeout) if Instant::now() < wait => {}
            other => return other,
        }
    }
}

fn frame_adapter(frames: impl Read, pid: u32, killed: bool) -> Option<String> {
    let limit = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    (frames.take(limit + 1).read_to_end(&mut bytes).ok()? <= limit as usize).then_some(())?;
    let mut rows = serde_json::Deserializer::from_slice(&bytes).into_iter::<Value>();
    let start = match rows.next().transpose().ok()? {
        Some(v) if v["v"] == 2 && v["kind"] == "start" && v["pid"] == pid => v,
        _ => return (killed && bytes.is_empty()).then(String::new),
    };
    let adapter = start["adapter"].as_str()?.trim();
    let mixed = rows.any(|row| match row {
        Ok(v) => v["kind"] == "start" || v.get("pid").is_some_and(|owner| owner != pid),
        Err(e) => !killed || !e.is_eof(),
    });
    (!mixed && !adapter.is_empty()).then(|| adapter.to_owned())
}

fn read_receipts<R: Read>(files: [io::Result<R>; 3], pids: [u32; 3]) -> Result<String, Failure> {
    let mut adapter = String::new();
    for (i, (receipt, pid)) in files.into_iter().zip(pids).enumerate() {
        let file = receipt.map_err(|e| Failure::Check(format!("Rune frame receipt {pid}: {e}")))?;
        adapter = frame_adapter(file, pid, i == 0)
            .ok_or_else(|| Failure::Check(format!("invalid Rune frame receipt for {pid}")))?;
    }
    Ok(adapter)
}

enum FocusProbe {
    Activate,
    SystemEvents,
    Workspace,
}

const RELOAD_TIMEOUT: &str = "Rune window reload timed out";
const MACOS_NOT_KEY: &str = "macOS did not confirm one focused Rune window in front";

fn reload_focus(
    hosted: bool,
    waiting: &mut &'static str,
    mut probe: impl FnMut(FocusProbe) -> Result<Option<bool>, Failure>,
) -> Result<bool, Failure> {
    if !hosted {
        return probe(FocusProbe::Activate).map(|_| true);
    }
    let mismatch = (*waiting != RELOAD_TIMEOUT && *waiting != MACOS_NOT_KEY).then_some(*waiting);
    let mut query =
        |step, timeout| probe(step).map_err(|e| failed_while(mismatch.unwrap_or(timeout), e));
    if query(FocusProbe::SystemEvents, "macOS focus probe timed out")? != Some(true) {
        *waiting = MACOS_NOT_KEY;
        return Ok(false);
    }
    let focus = query(FocusProbe::Workspace, "Eon focus query timed out")?;
    *waiting = match focus {
        Some(true) => RELOAD_TIMEOUT,
        Some(false) => "macOS reports Rune key while Eon reports focus false",
        None => "Eon never reported Rune window focus",
    };
    Ok(focus == Some(true))
}

const RUNE_BUSY: &str = "/bin/sh -c 'printf %s%s rune_ busy; sleep 60'";
const RUNE_STARTED: &str = "rune_busy";

fn window_lifecycle_body(
    p: &mut Scenario,
    sw: &mut Option<mac::Switched>,
    log: &mut Log,
    end: Instant,
) -> Outcome {
    let failed = |e: io::Error| Failure::Check(format!("window-lifecycle io: {e}"));
    let venus = crate::run::wrapper_export(&p.eon_path(), "EON_VENUS")
        .filter(|path| Path::new(path).ends_with("bin/eon-venus"))
        .ok_or_else(|| Failure::Check("Eon's package does not export bin/eon-venus".into()))?;
    let (rw, rh) = SMALL_SCREEN;
    let mut rep = CaptureReport::default();
    (rep.denied, rep.cap_err) = (p.screen.is_err(), p.screen.as_ref().err().cloned());
    p.prepare()?;
    if p.screen.is_ok() {
        *sw = switch_rule11(p.personal_mac, &mut rep, log);
        p.show_backdrop(LIGHT, log)?;
        p.desktop = Some(p.capture("desktop", log, end)?);
    }
    let collect = !p.personal_mac;
    let dir = std::path::absolute(&p.evidence).map_err(failed)?;
    let frames = ["initial-", "attached-", ""]
        .map(|s| dir.join(format!("window-lifecycle-{s}frames.jsonl")));
    let retain_frames = |i: usize| {
        if collect {
            fs::rename(&frames[2], &frames[i]).map_err(failed)?;
        }
        Ok(())
    };
    let id = new_window(p, collect.then_some(frames[2].as_path()), log, end)?;
    let terms = |p: &Scenario, log: &mut Log, want: &BTreeSet<String>, sub: bool| {
        let got = p.terminals(log, end)?;
        let ok = !got.is_empty() && ((sub && want.is_subset(&got)) || got == *want);
        check(ok, || format!("terms {want:?} -> {got:?}")).map(|()| got)
    };
    let ws = until(end, || {
        let r = p.workspace(log, end)?;
        let ok = r["running"]["this"]["client"].is_string() && !panes(&r).is_empty();
        Ok(ok.then_some(r))
    })?;
    let client = &ws["running"]["this"]["client"];
    check(client == "shipping", || format!("bad client: {ws}"))?;
    let (pane0, before) = (panes(&ws)[0].id.clone(), terminal_ids(&ws));
    check(!before.contains(""), || format!("empty terminal id: {ws}"))?;
    let pid1 = p.wait_for_window(log, end, |p, log| p.lifecycle_window(0, log, end))?;
    lifecycle_live(p, &pane0, "init", log, end)?;
    let cap_res = if p.screen.is_ok() {
        mac::activate(pid1).map_err(Failure::Check)?;
        if p.keys.is_ok() {
            let s = format!(
                "tell application \"System Events\" to tell (first process whose unix id is {pid1})\n\
                 set position of window 1 to {{0, 0}}\nset size of window 1 to {{{rw}, {rh}}}\nend tell"
            );
            let t = end.min(Instant::now() + Duration::from_secs(10));
            let pos = log.text().map_or(0, |s| s.len());
            let mut osa = Command::new("osascript");
            match execute(log, osa.args(["-e", &s]), t, false) {
                Ok((st, _)) if st.success() => thread::sleep(Duration::from_millis(500)),
                Ok((st, _)) => {
                    let out = log.text().unwrap_or_default();
                    let mut msg = format!("osascript {rw}x{rh} exited {st}");
                    if is_apple_events_denied(out.get(pos..).unwrap_or("")) {
                        msg += ": not authorized to send Apple events (-1743)";
                    }
                    rep.resize_err = Some(msg);
                }
                Err(e) => rep.resize_err = Some(format!("osascript {rw}x{rh}: {}", e.message())),
            }
            if let Some(e) = &rep.resize_err {
                log.line(&format!("mac-proof: {e}"));
            }
        }
        (|| -> Outcome {
            let (wid, bounds, disp) = p.shown(Some(pid1), "window-lifecycle-screen", log, end)?;
            (rep.disp, rep.win) = (Some(disp), Some(bounds));
            let png = p.evidence.join("captures/window-lifecycle-window.png");
            let mut sc = Command::new("screencapture");
            sc.args(["-x", "-o", "-l", &wid.to_string()]).arg(&png);
            succeed(log, &mut sc, end, false)?;
            rep.png_written = png.is_file();
            let bytes = fs::read(&png).map_err(failed)?;
            rep.px = Some(png_dimensions(&bytes).map_err(Failure::Check)?);
            Ok(())
        })()
        .inspect_err(|e| rep.cap_err = Some(e.message().to_owned()))
    } else {
        Ok(())
    };
    let ds = mac::displays().unwrap_or_else(|e| {
        if p.screen.is_ok() && rep.cap_err.is_none() {
            rep.cap_err = Some(format!("displays: {e}"));
        }
        Vec::new()
    });
    let geom = geometry_json(&rep, &ds);
    fs::write(p.evidence.join("capture-geometry.json"), geom.to_string()).map_err(failed)?;
    log.line(&format!("mac-proof: window-lifecycle capture {geom}"));
    cap_res?;
    let auto_skip = capture_gate(&rep, p.screen.is_ok())?;
    retain_frames(0)?;
    let mut kill = Command::new("kill");
    succeed(log, kill.args(["-KILL", &pid1.to_string()]), end, false)?;
    until(end, || {
        Ok((p.lifecycle_window(0, log, end)? != Some(pid1)).then_some(()))
    })?;
    let detached = terms(p, log, &before, true)?;
    let (a_end, mut attach_err) = (end.min(Instant::now() + Duration::from_secs(60)), None);
    let pid2 = p
        .wait_for_window(log, a_end, |p, log| {
            if let Some(pid) = p.lifecycle_window(pid1, log, a_end)? {
                return Ok(Some(pid));
            }
            let mut att = p.eon(&["window", "attach", &id]);
            match execute(log, &mut att, a_end, false) {
                Ok((st, _)) if st.success() => attach_err = None,
                Ok((st, _)) => attach_err = Some(format!("window attach {id} exited {st}")),
                Err(Failure::Timeout) => return Err(Failure::Timeout),
                Err(e) => attach_err = Some(format!("window attach {id}: {}", e.message())),
            }
            Ok(None)
        })
        .map_err(|e| match (e, attach_err) {
            (Failure::Timeout, Some(why)) => Failure::Check(why),
            (e, _) => e,
        })?;
    let reattached = terms(p, log, &detached, false)?;
    lifecycle_live(p, &pane0, "attach", log, end)?;
    retain_frames(1)?;
    let r_end = end.min(Instant::now() + Duration::from_secs(30));
    let hosted = collect && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true");
    let mut waiting_for = RELOAD_TIMEOUT;
    let reload = until(r_end, || {
        check(Instant::now() < r_end, || waiting_for.to_owned())?;
        let focused = reload_focus(hosted, &mut waiting_for, |probe| match probe {
            FocusProbe::Activate => mac::activate(pid2).map(|()| None).map_err(Failure::Check),
            FocusProbe::Workspace => Ok(p.workspace(log, r_end)?["focus"]["window_focused"].as_bool()),
            FocusProbe::SystemEvents => {
                let script = format!(
                    "tell application \"System Events\" to tell (first process whose unix id is {pid2})\n\
                     set frontmost to true\ntry\nperform action \"AXRaise\" of window 1\nend try\n\
                     return frontmost and ((count of windows) is 1) and \
                     ((value of attribute \"AXFocusedWindow\") is not missing value)\nend tell"
                );
                let mut osa = Command::new("osascript");
                let key = succeed(log, osa.args(["-e", &script]), r_end, true)?;
                Ok(Some(key.trim_ascii() == b"true"))
            }
        })?;
        if !focused {
            return Ok(None);
        }
        let mut rel = p.eon(&["window", "reload", &id, "--json"]);
        let (st, out) = execute(log, &mut rel, r_end, true)?;
        let r: Value = serde_json::from_slice(&out).map_err(|e| Failure::Check(e.to_string()))?;
        match st.success() {
            true => Ok(Some(r)),
            false if is_reload_focus_refusal(&r) => Ok(None),
            false => Err(Failure::Check(format!("reload {id} exited {st}: {r}"))),
        }
    })
    .map_err(|error| failed_while(waiting_for, error))?;
    check_lifecycle_reload(&reload, &id, &venus)?;
    let pid3 = p.wait_for_window(log, end, |p, log| p.lifecycle_window(pid2, log, end))?;
    log.line(&format!(
        "mac-proof: window-lifecycle pids {pid1}->{pid2}->{pid3}"
    ));
    terms(p, log, &reattached, false)?;
    present_live(p, &id, pid3, &pane0, log, end)?;
    // Native Quit (eon-mac-launch-kz4p.59): Command+Q's close request, through AppKit.
    let quit = |pid| mac::ask(pid, true).map_err(Failure::Check);
    let alive = |p: &mut Scenario, log: &mut Log, pid, want: &BTreeSet<String>, after: &str| {
        thread::sleep(Duration::from_secs(2));
        let now = p.lifecycle_window(0, log, end)?;
        check(now == Some(pid), || format!("{after}: {now:?}"))?;
        terms(p, log, want, false).map(drop)
    };
    locked_command_q(p, &id, pid3, log, end)?;
    // Idle first, so a busy sample left from present_live cannot pass for this command, and then
    // RUNE_BUSY's own output, since a silent shell reads busy once its idle reply expires.
    shell(p, log, end)?;
    busy_quit(p, pid3, &pane0, false, log, end, |p, log, after| {
        alive(p, log, pid3, &reattached, after)
    })?;
    new_window(p, None, log, end)?;
    let pid4 = p.wait_for_window(log, end, |p, log| p.lifecycle_window(0, log, end))?;
    shell(p, log, end)?;
    quit(pid4)?;
    ended(p, log, end, || {})?;
    let id5 = new_window(p, None, log, end)?;
    let pid5 = p.wait_for_window(log, end, |p, log| p.lifecycle_window(0, log, end))?;
    let session = shell(p, log, end)?;
    let gen5 = session["generation"].as_str().unwrap_or("?");
    let sock = workspace_socket(&p.runtime, Some(&id5), &session).ok_or_else(|| {
        Failure::Check(format!("no workspace socket for {id5} generation {gen5}"))
    })?;
    let mut kill = Command::new("kill");
    succeed(log, kill.args(["-KILL", &pid5.to_string()]), end, false)?;
    until(end, || {
        Ok(p.lifecycle_window(0, log, end)?.is_none().then_some(()))
    })?;
    let app = reopen_bundle(&p.root, Path::new(&venus), std::process::id()).map_err(failed)?;
    let open = |log: &mut Log| {
        let mut cmd = reopen_launch(&app, Path::new(&venus), &sock);
        succeed(log, &mut cmd, end, false).map(drop)
    };
    open(log)?;
    let v = p.wait_for_window(log, end, |p, log| p.lifecycle_window(0, log, end))?;
    let before5 = p.terminals(log, end)?;
    locked_command_q(p, &id5, v, log, end)?;
    reopen_ways(p, v, log, end, open, |p, log, way| {
        alive(p, log, v, &before5, way)
    })?;
    quit(v)?;
    ended(p, log, end, || drop(mac::ask(v, true)))?;
    if collect {
        let adapter = read_receipts(frames.map(File::open), [pid1, pid2, pid3])?;
        log.line(&format!("mac-proof: Rune adapter for {pid3}: {adapter}"));
    }
    let skip = match &p.screen {
        Err(r) => Some(format!("needs {}: {r}", Need::Screen.as_str())),
        Ok(()) => auto_skip,
    };
    skip.map_or(Ok(()), |why| Err(Failure::Unavailable(why)))
}

/// A Present to the reloaded Venus while Finder is active (VEN-C14). Venus logs a fresh
/// attention request in `launch.log`, leaves focus with Finder, and answers a round trip.
fn present_live(
    p: &mut Scenario,
    id: &str,
    pid: u32,
    pane: &str,
    log: &mut Log,
    end: Instant,
) -> Outcome {
    let active = |pid| mac::is_active(pid).map_err(Failure::Check);
    let launch = owned_window(&p.runtime, id).map(|d| d.join("launch.log"));
    let launch = launch.ok_or_else(|| Failure::Check(format!("no window directory for {id}")))?;
    let seen = fs::metadata(&launch).map_or(0, |m| m.len());
    let p_end = end.min(Instant::now() + Duration::from_secs(15));
    let finder = finder_focus(pid, log, p_end)?;
    // Venus admits a Present only once its window has lost focus, and drops it silently before.
    until(p_end, || {
        succeed(log, &mut p.eon(&["window", "attach", id]), p_end, false)?;
        let diagnostics = fs::read(&launch).unwrap_or_default();
        Ok(attention_after(&diagnostics, seen))
    })
    .map_err(|e| failed_while("Venus logged no attention request for the Present", e))?;
    thread::sleep(Duration::from_secs(1));
    let (venus, holder) = (active(pid)?, active(finder)?);
    check(!venus && holder, || {
        format!("focus after Present: Venus {venus}, Finder {holder}")
    })?;
    let now = p.lifecycle_window(0, log, end)?;
    check(now == Some(pid), || {
        format!("Present replaced Venus {pid}: {now:?}")
    })?;
    lifecycle_live(p, pane, "present", log, end)
}

const FINDER: &str = "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder";

/// Activates this user's running Finder by `end` until it holds focus and Venus `pid` does not,
/// and returns Finder's pid. Unlike `open -a Finder`, activation opens no Finder window that
/// could linger into later captures. macOS 14+ decides activation itself, so this asks again.
fn finder_focus(pid: u32, log: &mut Log, end: Instant) -> Result<u32, Failure> {
    let active = |pid| mac::is_active(pid).map_err(Failure::Check);
    let finder = listing(log, end)?
        .into_iter()
        .find(|q| q.command.split_whitespace().next() == Some(FINDER));
    let finder = finder.ok_or_else(|| Failure::Check(format!("no {FINDER} to hold focus")))?;
    let focused = || Ok(active(finder.pid)? && !active(pid)?);
    let ask = || mac::activate(finder.pid);
    let what = "Finder never took focus from Venus";
    ask_until(what, end, focused, ask, Instant::now, thread::sleep)?;
    Ok(finder.pid)
}

/// Hides app `pid` by `end`, as another app would. AppKit refuses a hide while activation
/// passes between apps, as just after `open` brings Venus forward, so this asks until it is.
fn hide(pid: u32, end: Instant) -> Outcome {
    let hidden = || mac::is_hidden(pid).map_err(Failure::Check);
    let ask = || mac::ask(pid, false);
    let what = "app never hid";
    ask_until(what, end, hidden, ask, Instant::now, thread::sleep)
}

/// Asks `ask` until `done`, by `end` on the clock `now`, pausing up to PAUSE between looks and
/// accepting only a look that starts and ends before `end`. A refusal is asked again, and the
/// last one joins `what` when time runs out.
fn ask_until(
    what: &str,
    end: Instant,
    mut done: impl FnMut() -> Result<bool, Failure>,
    mut ask: impl FnMut() -> Result<(), String>,
    now: impl Fn() -> Instant,
    mut pause: impl FnMut(Duration),
) -> Outcome {
    let mut refused = None;
    while now() < end {
        if done()? {
            if now() < end {
                return Ok(());
            }
            break;
        }
        refused = ask().err().or(refused);
        pause(PAUSE.min(end.saturating_duration_since(now())));
    }
    Err(Failure::Check(match refused {
        None => what.to_owned(),
        Some(refused) => format!("{what}: {refused}"),
    }))
}

/// Whether the diagnostics written after the first `seen` bytes show an attention request.
fn attention_after(diagnostics: &[u8], seen: u64) -> Option<()> {
    let fresh = diagnostics.get(usize::try_from(seen).ok()?..)?;
    String::from_utf8_lossy(fresh)
        .contains("venus: Present: attention requested")
        .then_some(())
}

fn failed_while(what: &str, e: Failure) -> Failure {
    match e {
        Failure::Timeout => Failure::Check(what.to_owned()),
        e => e,
    }
}

/// A new Rune window in the work directory, which the scenario then targets,
/// writing Venus frame timings to `frames` when given.
fn new_window(
    p: &mut Scenario,
    frames: Option<&Path>,
    log: &mut Log,
    end: Instant,
) -> Result<String, Failure> {
    let mut new = p.eon(&["window", "new", "--no-anima"]);
    new.envs(frames.map(|f| ("EON_VENUS_FRAME_TIMINGS", f)));
    let out = succeed(log, new.arg("--dir").arg(p.work()), end, true)?;
    let id = String::from_utf8_lossy(&out).trim().to_owned();
    let ok = owned_window(&p.runtime, &id).is_some();
    check(ok, || format!("bad window id {id:?}"))?;
    p.window = Some(id.clone());
    Ok(id)
}

/// Waits until the targeted window's one shell is idle.
fn shell(p: &Scenario, log: &mut Log, end: Instant) -> Result<Value, Failure> {
    until(end, || {
        let ws = p.workspace(log, end)?;
        Ok(idle_shell(&ws).then_some(ws))
    })
}

/// Whether `read` shows RUNE_BUSY started and the busy terminals name `pane` with its terminal.
fn pane_busy(ws: &Value, read: &Value, pane: &str) -> bool {
    let started = read["text"].to_string().contains(RUNE_STARTED);
    let mut busy = ws["busy"]["terminals"].as_array().into_iter().flatten();
    let own = panes(ws).into_iter().find(|q| started && q.id == pane);
    own.is_some_and(|q| busy.any(|b| b["pane"] == pane && b["terminal"] == q.terminal.as_str()))
}

/// With keys, Command+Q under Input Lock on an idle shell reaches the shell. Were it still the
/// Quit item's key, AppKit's Quit would stop the window (VEN-C8 asks no idle window). Venus
/// takes the lock with its own Input Lock key, which it acts on only once it holds a snapshot,
/// and Runtime answers that toggle with the locked snapshot before `eon session` shows it.
fn locked_command_q(p: &mut Scenario, id: &str, pid: u32, log: &mut Log, end: Instant) -> Outcome {
    if p.keys.is_err() {
        return Ok(());
    }
    shell(p, log, end)?;
    let l_end = end.min(Instant::now() + MINUTE / 2);
    take_lock(
        l_end,
        Duration::from_secs(3),
        || Ok(p.act(&["session", "--window", id], log, l_end)?["input_locked"] == true),
        // Option+Shift+I, the default `[keys] input_lock`.
        || mac::press(pid, &[(34, OPTION | SHIFT)]).map_err(Failure::Check),
        Instant::now,
        || thread::sleep(PAUSE),
    )?;
    mac::press(pid, &[(QUIT.code, QUIT.flags)]).map_err(Failure::Check)?;
    thread::sleep(Duration::from_secs(3));
    let now = p.lifecycle_window(0, log, end)?;
    check(now == Some(pid), || format!("locked Command+Q: {now:?}"))?;
    p.act(&["--window", id, "unlock"], log, end).map(drop)
}

/// Presses until `locked`, by `end` on the clock `now`, running `pause` between looks. A press
/// waits `retry` to show, so a slow toggle is not undone by the next; one Venus drops before it
/// attaches is pressed again.
fn take_lock(
    end: Instant,
    retry: Duration,
    mut locked: impl FnMut() -> Result<bool, Failure>,
    mut press: impl FnMut() -> Outcome,
    now: impl Fn() -> Instant,
    mut pause: impl FnMut(),
) -> Outcome {
    let mut next = now();
    while !locked()? {
        check(now() < end, || "Venus never took Input Lock".into())?;
        if now() >= next {
            press()?;
            next = now() + retry;
        }
        pause();
    }
    Ok(())
}

/// Waits up to a minute for the scenario's processes to end, running `again` between looks.
fn ended(p: &mut Scenario, log: &mut Log, end: Instant, mut again: impl FnMut()) -> Outcome {
    let wait = end.min(Instant::now() + MINUTE);
    until(wait, || {
        if p.survivors(log, wait)?.is_empty() {
            return Ok(Some(()));
        }
        thread::sleep(Duration::from_secs(1));
        again();
        Ok(None)
    })
    .map_err(|e| failed_while("Venus or its window outlived Quit", e))
}

/// Minimizes `pid`'s window through System Events: false when Apple events are denied (-1743).
fn minimize(pid: u32, log: &mut Log, end: Instant) -> Result<bool, Failure> {
    let s = format!(
        "tell application \"System Events\" to set value of attribute \"AXMinimized\" of \
         window 1 of (first process whose unix id is {pid}) to true"
    );
    let pos = log.text().map_or(0, |s| s.len());
    let osa = execute(log, Command::new("osascript").args(["-e", &s]), end, false)?;
    let denied = is_apple_events_denied(log.text().unwrap_or_default().get(pos..).unwrap_or(""));
    check(osa.0.success() || denied, || {
        format!("osascript minimize exited {}", osa.0)
    })?;
    Ok(!denied)
}

/// `dir/RuneReopen.app`, bundling `venus`'s native executable so LaunchServices opens it
/// without relying on a script executable and delivers `open`'s reopen to it.
fn reopen_bundle(dir: &Path, venus: &Path, id: u32) -> io::Result<PathBuf> {
    let wrapped = fs::canonicalize(venus)?.with_file_name(".eon-venus-wrapped");
    if !wrapped.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("missing native Venus binary: {}", wrapped.display()),
        ));
    }
    let app = dir.join("RuneReopen.app");
    let exe = app.join("Contents/MacOS/eon-venus");
    fs::create_dir_all(app.join("Contents/MacOS"))?;
    fs::copy(&wrapped, &exe)?;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755))?;
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\
         <key>CFBundleExecutable</key><string>eon-venus</string>\n\
         <key>CFBundleIdentifier</key><string>org.yazelix.eon.test.reopen.{id}</string>\n\
         <key>CFBundleName</key><string>RuneReopen</string>\n\
         <key>CFBundlePackageType</key><string>APPL</string>\n\
         <key>CFBundleShortVersionString</key><string>1.0</string>\n\
         <key>CFBundleVersion</key><string>1</string>\n\
         <key>LSMinimumSystemVersion</key><string>14.0</string>\n\
         <key>NSHighResolutionCapable</key><true/>\n\
         </dict></plist>\n"
    );
    fs::write(app.join("Contents/Info.plist"), plist)?;
    Ok(app)
}

/// Launch/reopen command for `RuneReopen.app`, preserving `venus`'s font exports and private
/// workspace socket without `-n` so LaunchServices reopens the running presenter.
fn reopen_launch(bundle: &Path, venus: &Path, workspace: &Path) -> Command {
    let mut c = open_app(bundle);
    for var in ["EON_VENUS_FONT_DIRS", "EON_VENUS_UI_FONT_DIR"] {
        if let Some(val) = crate::run::wrapper_export(venus, var) {
            c.arg("--env").arg(format!("{var}={val}"));
        }
    }
    c.args(["--args", "--workspace"]).arg(workspace);
    c
}

fn window_lifecycle(scenario: &mut Scenario, log: &mut Log, end: Instant) -> Outcome {
    let (mut p, mut sw) = (scenario.child("window-lifecycle", "window", "p"), None);
    let result = window_lifecycle_body(&mut p, &mut sw, log, end);
    let restore = sw.map_or(Ok(()), |mut g| g.restore().map_err(Failure::Check));
    if !p.runtime_owned {
        let _ = fs::remove_dir_all(&p.root);
        return settle(result, restore);
    }
    if !matches!(result, Ok(()) | Err(Failure::Unavailable(_))) {
        p.failure_evidence(log);
    }
    let left = p.clean(log);
    let clean = check(left.is_empty(), || {
        format!("window-lifecycle left: {left:?}")
    });
    settle(settle(result, clean), restore)
}

fn launch(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let failed = |error: io::Error| Failure::Check(format!("preparing the scenario: {error}"));
    scenario.prepare()?;
    let config = scenario.home().join(".config/eon");
    // Anima would delay the first tab's pair by three seconds.
    fs::write(
        config.join("config.toml"),
        format!(
            "[anima]\nenabled = false\n\n[terminal]\nbackground_opacity = {OPACITY}\n\n\
             [popups.user-shell]\ncommand = [\"/bin/sh\"]\nkeybinding = \"Alt+Shift+O\"\n"
        ),
    )
    .map_err(failed)?;
    let driver = scenario.root.join("driver.sh");
    fs::write(&driver, DRIVER).map_err(failed)?;
    if !scenario.launch_only && scenario.screen.is_ok() {
        scenario.show_backdrop(DARK, log)?;
        scenario.dark = Some(scenario.capture("backdrop-dark", log, deadline)?);
        scenario.show_backdrop(BLACK, log)?;
        scenario.black = Some(scenario.capture("backdrop-black", log, deadline)?);
        scenario.show_backdrop(LIGHT, log)?;
        scenario.desktop = Some(scenario.capture("desktop", log, deadline)?);
    }
    let exchange = scenario.exchange();
    scenario.start(
        &[
            "run",
            "--",
            "/bin/sh",
            &driver.to_string_lossy(),
            &exchange.to_string_lossy(),
        ],
        log,
    )?;
    scenario.wait_for_workspace(log, deadline)?;
    scenario.launch_pid = Some(scenario.wait_for_venus(log, deadline)?);
    Ok(())
}

fn translucency(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    scenario.show_driver(log, deadline)?;
    let venus = scenario
        .venus(log, deadline)?
        .ok_or_else(|| Failure::Check("no Venus under the supervisor".to_owned()))?;
    let region = window(venus).map_err(Failure::Check)?;
    log.line(&format!("mac-proof: Venus's window at {region:?}"));
    let crop = |picture: &Option<Picture>| {
        picture
            .as_ref()
            .ok_or_else(|| Failure::Check("no backdrop capture before launch".to_owned()))?
            .crop(region)
            .map_err(Failure::Check)
    };
    let (light, dark, black) = (
        crop(&scenario.desktop)?,
        crop(&scenario.dark)?,
        crop(&scenario.black)?,
    );
    if !light.blank() || !dark.blank() || !black.blank() {
        return Err(Failure::Unavailable(
            "something besides the backdrop lies behind Venus's window; left for Yu; on macOS 27+, likely an unanswered screen-access dialog".to_owned(),
        ));
    }
    let (b_light, b_dark, c) = (light.dominant().0, dark.dominant().0, black.dominant().0);
    let expected_light = blend(c, b_light, OPACITY);
    let expected_dark = blend(c, b_dark, OPACITY);
    let references = format!(
        "B_light {b_light:?}, B_dark {b_dark:?}, C' {c:?}, background_opacity {OPACITY}, \
         expected light {expected_light:?}, expected dark {expected_dark:?}"
    );
    let observed = (|| {
        let p_light = scenario
            .capture("translucency-light", log, deadline)?
            .crop(region)
            .map_err(Failure::Check)?;
        let (p_light, light_share) = p_light.dominant();
        scenario.show_backdrop(DARK, log)?;
        let p_dark = scenario
            .capture("translucency-dark", log, deadline)?
            .crop(region)
            .map_err(Failure::Check)?;
        let (p_dark, dark_share) = p_dark.dominant();
        let colours = format!(
            "P_light {p_light:?} (share {light_share}), P_dark {p_dark:?} (share {dark_share}), \
             {references}"
        );
        let shares = backdrop_shares(p_light, p_dark, b_light, b_dark)
            .map_err(|error| Failure::Check(format!("{colours}; {error}")))?;
        let background: [f64; 3] = std::array::from_fn(|channel| {
            (f64::from(p_dark[channel]) - shares[channel] * f64::from(b_dark[channel]))
                / (1.0 - shares[channel])
        });
        let numbers =
            format!("{colours}; backdrop shares {shares:?}, implied background C {background:?}");
        log.line(&format!("mac-proof: {numbers}"));
        check(light_share >= 0.25 && dark_share >= 0.25, || {
            format!(
                "{numbers}; dominant shares must each be at least 0.25; \
                 straight-vs-premultiplied or linear-light blending may show this way"
            )
        })?;
        check_blend(p_light, expected_light)
            .map_err(|error| Failure::Check(format!("{numbers}; {error}")))?;
        check_blend(p_dark, expected_dark)
            .map_err(|error| Failure::Check(format!("{numbers}; {error}")))?;
        check_shares(shares, 1.0 - OPACITY)
            .map_err(|error| Failure::Check(format!("{numbers}; {error}")))
    })();
    // Restore the backdrop even after a failure.
    let backdrop = scenario.show_backdrop(LIGHT, log);
    observed.and(backdrop)
}

fn identity(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let pid = scenario
        .venus(log, deadline)?
        .ok_or_else(|| Failure::Check("no live Venus for application name check".into()))?;
    let app = mac::app_identity(pid).map_err(Failure::Check)?;
    check(app.name.as_deref() == Some("Eon"), || {
        format!("Venus {pid} application name {:?} != Eon", app.name)
    })?;
    log.line(&format!("mac-proof: Venus {pid} application name Eon"));
    let report = succeed(log, &mut scenario.eon(&["versions"]), deadline, true)?;
    versions_name(&String::from_utf8_lossy(&report), "aarch64-darwin").map_err(Failure::Check)?;
    let path = succeed(log, &mut scenario.eon(&["config", "dir"]), deadline, true)?;
    let path = String::from_utf8_lossy(&path).trim().to_owned();
    let expected = scenario.home().join(".config/eon");
    // macOS's temporary directories sit behind the /var and /tmp links.
    check(
        fs::canonicalize(&path).ok() == fs::canonicalize(&expected).ok(),
        || format!("eon config dir printed {path}, not {}", expected.display()),
    )?;
    let client = &scenario.workspace(log, deadline)?["running"]["this"]["client"];
    check(client == "shipping", || {
        format!("running.this.client is {client}, not \"shipping\"")
    })
}

fn log_displays(log: &mut Log, displays: &[retina::Display]) {
    for display in displays {
        log.line(&format!(
            "mac-proof: display {}{}{} runs {}; {} modes, HiDPI ones among them: {:?}",
            display.id,
            if display.main { ", the main one," } else { "" },
            if display.builtin { " (built in)" } else { "" },
            display.current,
            display.modes.len(),
            display
                .modes
                .iter()
                .filter(|mode| mode.scale() >= 2.0)
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        ));
    }
}

fn retina(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let failed = |error: io::Error| Failure::Check(format!("recording the displays: {error}"));
    let displays = mac::displays().map_err(Failure::Check)?;
    let original_ids: BTreeSet<_> = displays.iter().map(|display| display.id).collect();
    log_displays(log, &displays);
    fs::write(
        scenario.evidence.join("displays.json"),
        retina::report(&displays).to_string(),
    )
    .map_err(failed)?;
    let profile = retina::system_profiler(log, &["SPDisplaysDataType"], deadline)?;
    fs::write(
        scenario.evidence.join("system-profiler-displays.json"),
        profile.to_string(),
    )
    .map_err(failed)?;
    match retina::profiled(&profile) {
        Ok(profiled) => {
            for display in profiled {
                log.line(&format!(
                    "mac-proof: system_profiler: {}{} has {:?} pixels as {:?} points, scale {}",
                    display.name,
                    if display.main {
                        ", the main display,"
                    } else {
                        ""
                    },
                    display.pixels,
                    display.points,
                    display.scale()
                ));
            }
        }
        Err(error) => log.line(&format!(
            "mac-proof: system_profiler's report does not parse: {error}"
        )),
    }
    // The displays above stay recorded for Yu when the step cannot go on.
    if let Err(reason) = &scenario.screen {
        return Err(Failure::Unavailable(format!(
            "needs {}: {reason}",
            Need::Screen.as_str()
        )));
    }
    let main = displays
        .iter()
        .find(|display| display.main)
        .ok_or_else(|| Failure::Check("no main display among the active ones".to_owned()))?;
    let output = scenario.evidence.join("eon.log");
    let scales = || {
        retina::venus_scales(&String::from_utf8_lossy(
            &fs::read(&output).unwrap_or_default(),
        ))
    };
    // Venus's scale once the last it logged after the first `seen` is
    // `wanted`, as `fits` tells.
    let logged = |seen: usize,
                  wanted: &str,
                  fits: &dyn Fn(f64) -> bool,
                  log: &mut Log,
                  end: Instant| {
        until(end, || {
            Ok(scales()
                .get(seen..)
                .and_then(|new| new.last().copied())
                .filter(|scale| fits(*scale)))
        })
        .map_err(|_| {
            Failure::Check(format!(
                "Venus's window scale factor is not {wanted} after 30 seconds; eon.log has {:?}, the first {seen} from before",
                scales()
            ))
        })
        .inspect(|scale| {
            log.line(&format!(
                "mac-proof: Venus's window scale factor is {scale}"
            ))
        })
    };
    let mut switched = None;
    let mut virtual_display = None;
    let mut mirrored = None;
    let result = (|| {
        let seen = if main.current.scale() >= 2.0 {
            0
        } else if let Some(mode) = retina::hidpi(&main.current, &main.modes) {
            let seen = scales().len();
            log.line(&format!("mac-proof: switching the main display to {mode}"));
            switched = Some(mac::switch(main.id, mode).map_err(|error| {
                Failure::Unavailable(format!("cannot switch the main display to {mode}: {error}"))
            })?);
            seen
        } else {
            let missing = format!(
                "no HiDPI display: the main display runs {} and offers no HiDPI mode",
                main.current
            );
            let unavailable = |reason: String| Failure::Unavailable(format!("{missing}; {reason}"));
            if !scenario.virtual_display_allowed() {
                return Err(unavailable(
                    "a virtual display is not used on a person's own Mac".to_owned(),
                ));
            }
            if mac::in_mirror_set(main.id).map_err(unavailable)? {
                return Err(unavailable("the main display already belongs to a mirror set; the virtual display cannot take over".to_owned()));
            }
            virtual_display = Some(VirtualDisplay::new(log).map_err(unavailable)?);
            let display = virtual_display.as_mut().expect("created virtual display");
            display.ready(log, deadline).map_err(unavailable)?;
            let mode = display.mode(log, deadline).map_err(unavailable)?;
            let seen = scales().len();
            log.line(&format!("mac-proof: switching virtual display {} to {mode} and mirroring the main display to it", display.id));
            mirrored = Some(mac::mirror(main.id, display.id, mode).map_err(unavailable)?);
            display.main(log, deadline).map_err(unavailable)?;
            seen
        };
        let scale = logged(
            seen,
            "2 or more",
            &|scale| scale >= 2.0,
            log,
            deadline.min(Instant::now() + Duration::from_secs(30)),
        )?;
        scenario.shown(None, "retina", log, deadline)?;
        log.line(&format!(
            "mac-proof: Retina proved remotely: Venus's window at scale {scale} on the main display, in a capture"
        ));
        Ok(())
    })();
    let result = match (virtual_display.is_some(), result) {
        (true, Err(Failure::Command(reason))) => Err(Failure::Check(reason)),
        (true, Err(Failure::Timeout)) => Err(Failure::Check(
            "Retina capture did not finish before the step's deadline".to_owned(),
        )),
        (_, result) => result,
    };
    let cleanup = if let Some(mut display) = virtual_display {
        // Each cleanup runs even if an earlier one failed.
        let seen = scales().len().saturating_sub(1);
        let unmirrored = if let Some(mut mirrored) = mirrored {
            log.line("mac-proof: unmirroring the main display");
            mirrored.restore().map_err(Failure::Check)
        } else {
            Ok(())
        };
        log.line(&format!("mac-proof: ending virtual display {}", display.id));
        let stopped = display.stop();
        let removed = until(Instant::now() + Duration::from_secs(10), || {
            // Modes can be temporarily unreadable while macOS removes a display.
            Ok(mac::displays()
                .ok()
                .map(|displays| {
                    displays
                        .into_iter()
                        .map(|display| display.id)
                        .collect::<BTreeSet<_>>()
                })
                .filter(|ids| ids == &original_ids))
        })
        .map(drop)
        .map_err(|_| {
            Failure::Check(format!(
                "active display IDs did not return to {original_ids:?} within 10 s"
            ))
        });
        let original = main.current.scale();
        let returned = logged(
            seen,
            &format!("back at {original}"),
            &|scale| scale == original,
            log,
            Instant::now() + Duration::from_secs(30),
        )
        .map(drop);
        for cleanup in [&unmirrored, &stopped, &removed, &returned] {
            if let Err(Failure::Check(reason)) = cleanup {
                log.line(&format!("mac-proof: retina cleanup failed: {reason}"));
            }
        }
        unmirrored.and(stopped).and(removed).and(returned)
    } else {
        Ok(())
    };
    settle(result, cleanup)?;
    if let Some(mut switched) = switched {
        let seen = scales().len();
        log.line(&format!(
            "mac-proof: switching the main display back to {}",
            main.current
        ));
        switched.restore().map_err(Failure::Check)?;
        let original = main.current.scale();
        logged(
            seen,
            &format!("back at {original}"),
            &|scale| scale == original,
            log,
            Instant::now() + Duration::from_secs(30),
        )?;
    }
    Ok(())
}

fn settle(result: Outcome, cleanup: Outcome) -> Outcome {
    match (result, cleanup) {
        (Err(Failure::Unavailable(reason)), Err(Failure::Check(cleanup))) => {
            Err(Failure::Check(format!("{cleanup} (after: {reason})")))
        }
        (result, cleanup) => result.and(cleanup),
    }
}

fn picker(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let ready = scenario.exchange().join("ready");
    // The pair's quick search may not take keys yet when the window first shows.
    while !ready.is_file() {
        scenario.press(&[ESCAPE], log, deadline)?;
        log.line("mac-proof: waiting for the driver to start");
        let wait = deadline.min(Instant::now() + Duration::from_secs(10));
        match until(wait, || Ok(ready.is_file().then_some(()))) {
            Err(Failure::Timeout) if Instant::now() < deadline => {}
            other => other?,
        }
    }
    let started = fs::read_to_string(&ready).unwrap_or_default();
    let work = fs::canonicalize(scenario.work())
        .map_err(|error| Failure::Check(format!("the launch directory: {error}")))?;
    check(
        fs::canonicalize(started.trim()).is_ok_and(|started| started == work),
        || {
            format!(
                "the driver started in {}, not the launch directory {}",
                started.trim(),
                work.display()
            )
        },
    )?;
    let workspace = scenario.workspace(log, deadline)?;
    let panes = panes(&workspace);
    let [pane] = &panes[..] else {
        return Err(Failure::Check(format!(
            "want the driver's pane alone, found {panes:?}"
        )));
    };
    scenario.driver = pane.id.clone();
    Ok(())
}

fn output(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let output = scenario.inside(
        r#"printf '%s\n' "TERM=$TERM" "EON_TERMINAL=$EON_TERMINAL" "$(/usr/bin/tput longname)" "$(/bin/stty size <&3)""#,
        log,
        deadline,
    )?;
    let lines: Vec<&str> = output.lines().collect();
    // `stty size` prints rows and columns.
    let size: Vec<u32> = lines
        .get(3)
        .map(|line| line.split(' ').filter_map(|n| n.parse().ok()).collect())
        .unwrap_or_default();
    check(
        lines.first() == Some(&"TERM=eon")
            && lines
                .get(1)
                .is_some_and(|line| line.len() > "EON_TERMINAL=".len())
            && lines.get(2) == Some(&"Eon terminal")
            && matches!(size[..], [rows, columns] if rows > 0 && columns > 0),
        || format!("the pane's command printed {lines:?}"),
    )
}

fn create(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let before = scenario.workspace(log, deadline)?;
    let count = |workspace: &Value, tab: &str| {
        panes(workspace)
            .iter()
            .filter(|pane| pane.tab == tab)
            .count()
    };
    let tab = selection(&before).0;
    let tabs = before["tabs"].as_array().map_or(0, Vec::len);
    scenario.act(&["pane", "create", "--no-focus"], log, deadline)?;
    let eon = quote(&scenario.eon_path().to_string_lossy());
    scenario.inside(
        &format!("{eon} pane create --json --no-focus -- /bin/sleep 3600"),
        log,
        deadline,
    )?;
    scenario.act(&["tab", "create"], log, deadline)?;
    let after = scenario.workspace(log, deadline)?;
    let (panes_before, panes_after) = (count(&before, &tab), count(&after, &tab));
    let tabs_after = after["tabs"].as_array().map_or(0, Vec::len);
    check(
        panes_after == panes_before + 2 && tabs_after == tabs + 1,
        || {
            format!(
                "tab {tab} went from {panes_before} to {panes_after} panes and the workspace from {tabs} to {tabs_after} tabs"
            )
        },
    )
}

fn focus(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    scenario.show_driver(log, deadline)?;
    let workspace = scenario.workspace(log, deadline)?;
    let shown = selection(&workspace);
    let tab = panes(&workspace)
        .into_iter()
        .find(|pane| pane.id == scenario.driver)
        .map(|pane| pane.tab)
        .unwrap_or_default();
    check(shown == (tab.clone(), scenario.driver.clone()), || {
        format!("eon focus {} left {shown:?} selected", scenario.driver)
    })?;
    scenario.act(&["focus", "down"], log, deadline)?;
    let down = selection(&scenario.workspace(log, deadline)?);
    scenario.act(&["focus", "up"], log, deadline)?;
    let up = selection(&scenario.workspace(log, deadline)?);
    check(
        down.0 == tab && down.1 != scenario.driver && up == shown,
        || format!("down selected {down:?} and up {up:?}, from {shown:?}"),
    )
}

fn edit(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    scenario.show_driver(log, deadline)?;
    let file = scenario.work().join("scenario.txt");
    let token = format!("mp-edit-{}", std::process::id());
    fs::write(&file, format!("{token}\n"))
        .map_err(|error| Failure::Check(format!("{}: {error}", file.display())))?;
    let before = pane_ids(&scenario.workspace(log, deadline)?);
    scenario.act(&["edit", "--", "scenario.txt"], log, deadline)?;
    log.line("mac-proof: waiting for the Editor popup to show the file");
    let read = until(deadline, || {
        let workspace = scenario.workspace(log, deadline)?;
        let Some(popup) = shown_popup(&workspace)
            .filter(|popup| popup["entry"] == "editor")
            .and_then(|popup| popup["id"].as_str())
            .filter(|id| !id.is_empty())
        else {
            return Ok(None);
        };
        let read = scenario.act(&["pane", "read", popup], log, deadline)?;
        Ok(edit_observed(&workspace, &before, &read, &token).then_some(read))
    })?;
    let after = scenario.workspace(log, deadline)?;
    check(edit_observed(&after, &before, &read, &token), || {
        format!(
            "eon edit did not retain Editor {} with panes {before:?}: {after}",
            read["popup"]
        )
    })
}

fn kitty(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    scenario.show_driver(log, deadline)?;
    thread::sleep(Duration::from_secs(1));
    let (before, _) = scenario.window_capture("kitty-before", log, deadline)?;
    scenario.inside(&format!("printf '{IMAGE}' >&3"), log, deadline)?;
    thread::sleep(Duration::from_secs(2));
    let (after, _) = scenario.window_capture("kitty-after", log, deadline)?;
    let (was, is) = (before.magenta(), after.magenta());
    check(is - was >= VIEW, || {
        format!(
            "magenta covers {:.2}% of Venus's window after the image and {:.2}% before",
            is * 100.0,
            was * 100.0
        )
    })
}

fn keys(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    scenario.show_driver(log, deadline)?;
    scenario.press(&[FILES], log, deadline)?;
    log.line("mac-proof: waiting for the Files popup");
    until(deadline, || {
        Ok(shown_popup(&scenario.workspace(log, deadline)?)
            .is_some_and(|popup| popup["entry"] == "files")
            .then_some(()))
    })?;
    scenario.press(&[FILES], log, deadline)?;
    log.line("mac-proof: waiting for the Files popup to hide");
    until(deadline, || {
        Ok(shown_popup(&scenario.workspace(log, deadline)?)
            .is_none()
            .then_some(()))
    })?;

    // Command+V puts `pbcopy`'s text, which replaces the Mac's clipboard,
    // into a pane that reads one line.
    let token = format!("mac-proof paste {}", std::process::id());
    let pasted = scenario.root.join("pasted");
    scenario.copy(&token, log, deadline)?;
    // Renamed into place, so the harness never reads it half written.
    let reader = format!(
        r#"IFS= read -r line; printf %s "$line" > {0}.tmp && /bin/mv {0}.tmp {0}; exec /bin/sleep 3600"#,
        quote(&pasted.to_string_lossy())
    );
    let eon = quote(&scenario.eon_path().to_string_lossy());
    scenario.inside(
        &format!("{eon} pane create --json -- /bin/sh -c {}", quote(&reader)),
        log,
        deadline,
    )?;
    thread::sleep(Duration::from_secs(1));
    scenario.press(&[PASTE, RETURN], log, deadline)?;
    log.line("mac-proof: waiting for the pasted line");
    let line = until(deadline, || Ok(fs::read_to_string(&pasted).ok()))?;
    check(line == token, || {
        format!("the pane read {line:?}, not {token:?}")
    })
}

fn views(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    scenario.show_driver(log, deadline)?;
    let mut changes = Vec::new();
    for (name, key) in [("zoom", ZOOM), ("shortcuts", SHORTCUTS)] {
        let (before, region) = scenario.window_capture(&format!("{name}-before"), log, deadline)?;
        let mut toggle = |scenario: &mut Scenario, label: &str| {
            scenario.press(&[key], log, deadline)?;
            thread::sleep(Duration::from_secs(1));
            let picture = scenario.capture(label, log, deadline)?;
            picture.crop(region).map_err(Failure::Check)
        };
        let during = toggle(scenario, name)?;
        // The same key restores the view.
        let after = toggle(scenario, &format!("{name}-after"))?;
        changes.push((name, during.changed(&before), after.changed(&before)));
    }
    log.line(&format!(
        "mac-proof: share of Venus's window each key changed, then left changed: {changes:?}"
    ));
    // Something else on the screen would not also come and go with the key.
    check(
        changes
            .iter()
            .all(|(_, during, after)| *during >= VIEW && *after < VIEW),
        || format!("a key's view did not show and go in Venus's window: {changes:?}"),
    )
}

fn detach(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let venus = scenario.wait_for_venus(log, deadline)?;
    scenario.restart_venus(
        venus,
        |scenario, log| scenario.press(&[DETACH], log, deadline),
        log,
        deadline,
    )
}

fn admission(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let eon = quote(&scenario.eon_path().to_string_lossy());
    let marker = scenario.root.join("stranger");
    let id = std::process::id();
    scenario.show_driver(log, deadline)?;
    let hidden = scenario.new_pane(
        &format!("{eon} pane create --json --no-focus -- /bin/sh"),
        log,
        deadline,
    )?;
    let work = quote(&scenario.work().to_string_lossy());
    let shown = scenario.new_pane(
        &format!("{eon} tab create --json --dir {work} -- /bin/sh"),
        log,
        deadline,
    )?;
    scenario.typed(&shown.id, &format!("# mac-proof tab {id}"), log, deadline)?;

    scenario.press(&[SHELL_POPUP], log, deadline)?;
    log.line("mac-proof: waiting for the shell popup");
    let (popup, terminal, eon) = until(deadline, || {
        let workspace = scenario.workspace(log, deadline)?;
        let eon = workspace_socket(&scenario.runtime, scenario.window.as_deref(), &workspace);
        Ok(shown_popup(&workspace)
            .filter(|popup| popup["entry"] == "user-shell")
            .and_then(|popup| {
                Some((
                    popup["id"].as_str()?.to_owned(),
                    popup["terminal"].as_str()?.to_owned(),
                    eon?,
                ))
            }))
    })?;
    scenario.typed(&popup, &format!("# mac-proof popup {id}"), log, deadline)?;
    scenario.press(&[SHELL_POPUP], log, deadline)?;
    log.line("mac-proof: waiting for the shell popup to hide");
    until(deadline, || {
        Ok(shown_popup(&scenario.workspace(log, deadline)?)
            .is_none()
            .then_some(()))
    })?;
    // Venus lets go of the popup's terminal a moment after it hides, and
    // until then Orbit answers Busy to anyone.
    thread::sleep(Duration::from_secs(2));

    stranger(&orbit_socket(&eon, &hidden.terminal), &marker, log)?;
    stranger(&orbit_socket(&eon, &terminal), &marker, log)?;
    let sent = scenario.root.join("sent");
    let command = format!("/usr/bin/touch {}", quote(&sent.to_string_lossy()));
    scenario.act(
        &["pane", "send", &hidden.id, "--enter", "--", &command],
        log,
        deadline,
    )?;
    log.line("mac-proof: waiting for the command eon pane send typed");
    until(deadline, || Ok(sent.exists().then_some(())))?;

    let venus = scenario.wait_for_venus(log, deadline)?;
    scenario.press(&[DETACH], log, deadline)?;
    log.line(&format!("mac-proof: waiting for Venus {venus} to end"));
    until(deadline, || {
        Ok((scenario.venus(log, deadline)? != Some(venus)).then_some(()))
    })?;
    // Orbit sees Venus's connection close a moment later.
    thread::sleep(Duration::from_secs(2));
    stranger(&orbit_socket(&eon, &shown.terminal), &marker, log)?;
    scenario.reattach(log, deadline)?;
    scenario.typed(
        &shown.id,
        &format!("# mac-proof attach {id}"),
        log,
        deadline,
    )
}

/// eon-ahzkt's probe, from a process that is not Eon: an ORBS client says
/// Hello on `endpoint`, which Orbit must answer Busy and close (ORB-C3). Were
/// it admitted, it would type a command that creates `marker` and fail.
fn stranger(endpoint: &str, marker: &Path, log: &mut Log) -> Outcome {
    log.line(&format!("mac-proof: a stranger says Hello on {endpoint}"));
    let failed = |error: io::Error| Failure::Check(format!("the stranger on {endpoint}: {error}"));
    let mut stream = UnixStream::connect(endpoint).map_err(failed)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(failed)?;
    let encode = |message: &ClientMessage| {
        orbs::encode_client_message(message)
            .map_err(|error| Failure::Check(format!("encoding {message:?}: {error:?}")))
    };
    stream
        .write_all(&encode(&ClientMessage::Hello)?)
        .map_err(failed)?;
    let mut received = Vec::new();
    let (answer, length) = loop {
        let mut chunk = [0; 4096];
        let read = stream.read(&mut chunk).map_err(failed)?;
        check(read > 0, || {
            format!("Orbit on {endpoint} closed before it answered Hello")
        })?;
        received.extend_from_slice(&chunk[..read]);
        let length = orbs::server_message_len(&received).map_err(|error| {
            Failure::Check(format!("an ORBS header from {endpoint}: {error:?}"))
        })?;
        if let Some(length) = length.filter(|length| received.len() >= *length) {
            let answer = orbs::decode_server_message(&received[..length]).map_err(|error| {
                Failure::Check(format!("an ORBS message from {endpoint}: {error:?}"))
            })?;
            break (answer, length);
        }
    };
    if answer == ServerMessage::Busy {
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).map_err(failed)?;
        log.line("mac-proof: answered Busy, then closed");
        let after = received.len() - length + rest.len();
        return check(after == 0, || {
            format!("Orbit on {endpoint} sent {after} bytes after Busy")
        });
    }
    let enter = |action| {
        ClientMessage::Key(KeyEvent {
            action,
            key: PhysicalKey::ENTER,
            modifiers: Modifiers::empty(),
            consumed_modifiers: Modifiers::empty(),
            composing: false,
            text: None,
            unshifted_codepoint: None,
        })
    };
    let command = format!("/usr/bin/touch {}", quote(&marker.to_string_lossy()));
    for message in [
        ClientMessage::Paste(command.into_bytes()),
        enter(KeyAction::Press),
        enter(KeyAction::Release),
    ] {
        stream.write_all(&encode(&message)?).map_err(failed)?;
    }
    thread::sleep(Duration::from_secs(3));
    Err(Failure::Check(format!(
        "Orbit on {endpoint} answered a stranger's Hello with {}, and its command {}",
        format!("{answer:?}").chars().take(80).collect::<String>(),
        if marker.exists() {
            "ran"
        } else {
            "did not run within 3 s"
        }
    )))
}

fn crash(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let venus = scenario.wait_for_venus(log, deadline)?;
    scenario.restart_venus(
        venus,
        |_, log| {
            succeed(
                log,
                Command::new("kill").args(["-KILL", &venus.to_string()]),
                deadline,
                false,
            )
            .map(drop)
        },
        log,
        deadline,
    )
}

fn adoption(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let before = scenario.terminals(log, deadline)?;
    let hosts: Vec<Process> = scenario
        .processes(log, deadline)?
        .into_iter()
        .filter(|process| process.name() == "eon-orbit")
        .collect();
    check(!hosts.is_empty(), || {
        "no Orbit host to outlive the supervisor".to_owned()
    })?;
    let mut old = scenario
        .supervisor
        .take()
        .ok_or_else(|| Failure::Check("no supervisor was started".to_owned()))?;
    log.line(&format!("mac-proof: killing the supervisor {}", old.id()));
    let _ = old.kill();
    let _ = old.wait();
    thread::sleep(Duration::from_secs(2));
    let alive = listing(log, deadline)?;
    // Reparented now, so only pid and command still identify them.
    let lost: Vec<&Process> = hosts
        .iter()
        .filter(|host| {
            !alive
                .iter()
                .any(|process| (process.pid, &process.command) == (host.pid, &host.command))
        })
        .collect();
    check(lost.is_empty(), || {
        format!("Orbit hosts ended with the supervisor: {lost:?}")
    })?;
    scenario.start(&[], log)?;
    scenario.wait_for_workspace(log, deadline)?;
    scenario.wait_for_venus(log, deadline)?;
    let adopted = scenario.terminals(log, deadline)?;
    let missing: Vec<&String> = before.difference(&adopted).collect();
    check(missing.is_empty(), || {
        format!("the new supervisor did not adopt terminals {missing:?}; it shows {adopted:?}")
    })
}

fn quit(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    let venus = scenario.wait_for_venus(log, deadline)?;
    // The driver runs a command, so Quit asks first; an absent busy list asks too.
    let busy = scenario.workspace(log, deadline)?["busy"].take();
    check(
        busy.is_null()
            || busy["terminals"]
                .as_array()
                .is_some_and(|terminals| !terminals.is_empty()),
        || format!("want the driver busy, found {busy}"),
    )?;
    let before = scenario.terminals(log, deadline)?;
    for (keys, after) in [
        (QUIT, "Command+Q"),
        (ESCAPE, "Escape"),
        (RETURN, "Return after Escape"),
    ] {
        scenario.press(&[keys], log, deadline)?;
        // AppKit's quit, or a Stop, would end Venus within this pause.
        thread::sleep(Duration::from_secs(3));
        check(scenario.venus(log, deadline)? == Some(venus), || {
            format!("Venus {venus} ended after {after}")
        })?;
        scenario.supervisor_alive()?;
        let terminals = scenario.terminals(log, deadline)?;
        check(terminals == before, || {
            format!("terminals {before:?} became {terminals:?} after {after}")
        })?;
    }
    scenario.press(&[QUIT], log, deadline)?;
    thread::sleep(Duration::from_secs(1));
    scenario.press(&[RETURN], log, deadline)?;
    quit_ended(scenario, venus, log, deadline)?;

    scenario.start(&["run"], log)?;
    scenario.wait_for_workspace(log, deadline)?;
    let venus = scenario.wait_for_venus(log, deadline)?;
    log.line("mac-proof: waiting for an idle shell after quick search");
    until(deadline, || {
        // Escape closes quick search, which starts the tab's shell.
        scenario.press(&[ESCAPE], log, deadline)?;
        thread::sleep(Duration::from_secs(2));
        Ok(idle_shell(&scenario.workspace(log, deadline)?).then_some(()))
    })?;
    scenario.press(&[QUIT], log, deadline)?;
    quit_ended(scenario, venus, log, deadline)?;

    scenario.start(&["run"], log)?;
    scenario.wait_for_workspace(log, deadline)?;
    scenario.wait_for_venus(log, deadline).map(drop)
}

/// Waits up to a minute for Quit to end the supervisor and `venus`; AppKit's quit would end
/// only Venus.
fn quit_ended(scenario: &mut Scenario, venus: u32, log: &mut Log, deadline: Instant) -> Outcome {
    log.line(&format!(
        "mac-proof: waiting for the supervisor and Venus {venus} to end"
    ));
    let wait = deadline.min(Instant::now() + MINUTE);
    let status = until(wait, || {
        Ok(scenario
            .supervisor
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten()))
    })
    .map_err(|failure| match failure {
        Failure::Timeout => {
            Failure::Check("the supervisor still runs a minute after Quit".to_owned())
        }
        other => other,
    })?;
    log.line(&format!("mac-proof: the supervisor exited: {status}"));
    scenario.supervisor = None;
    until(wait, || {
        Ok((!listing(log, wait)?
            .iter()
            .any(|process| process.pid == venus && process.name().contains("eon-venus")))
        .then_some(()))
    })
}

fn metal_presented(bytes: &[u8], pid: u32) -> bool {
    let Some(adapter) = frame_adapter(bytes, pid, false) else {
        return false;
    };
    adapter.starts_with("software=false ")
        && adapter.contains("backend: Metal")
        && serde_json::Deserializer::from_slice(bytes)
            .into_iter::<Value>()
            .filter_map(Result::ok)
            .any(|row| {
                row["v"] == 2
                    && row["kind"] == "frame"
                    && row["present_ns"].as_u64().is_some_and(|ns| ns > 0)
            })
}

pub(crate) fn stop(scenario: &mut Scenario, log: &mut Log, deadline: Instant) -> Outcome {
    check(scenario.supervisor.is_some(), || {
        "no supervisor is running".to_owned()
    })?;
    scenario.processes(log, deadline)?;
    let reply = scenario.act(&["window", "stop", "all"], log, deadline);
    log.line("mac-proof: waiting for the supervisor to exit");
    let exited = until(deadline, || {
        Ok(scenario
            .supervisor
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten()))
    });
    // Orbit hosts and their children may still be ending.
    let settled = deadline.min(Instant::now() + Duration::from_secs(15));
    let _ = until(settled, || {
        Ok(scenario.survivors(log, settled)?.is_empty().then_some(()))
    });
    // `clean` ends what evidence could show. A process left behind needs
    // none: by then the supervisor is gone, and the failure names it.
    if reply.is_err() || exited.is_err() {
        scenario.failure_evidence(log);
    }
    let left = scenario.clean(log);
    let reply = reply?;
    check_stop_reply(&reply, "eon window stop all")?;
    exited?;
    check(left.is_empty(), || {
        format!("left behind, now killed: {left:?}")
    })?;
    if let Some(pid) = scenario.launch_pid.filter(|_| scenario.launch_only) {
        let rows = fs::read(scenario.launch_frames_path()?)
            .map_err(|error| Failure::Check(format!("launch frame receipt: {error}")))?;
        check(metal_presented(&rows, pid), || {
            format!("no Metal presentation from eon-venus PID {pid}")
        })?;
        log.line(&format!(
            "mac-proof: eon-venus PID {pid} presented on Metal"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Removes a test's directory, also when the test panics.
    struct Removed(PathBuf);

    impl Drop for Removed {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A fresh private directory, short enough for a Darwin socket path.
    fn private_dir() -> Removed {
        use std::os::unix::fs::DirBuilderExt;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let (pid, nanos) = (std::process::id(), now.unwrap().subsec_nanos());
        let dir = PathBuf::from(format!("/tmp/ms-{pid}-{nanos:x}"));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Removed(dir)
    }

    #[test]
    fn stop_replies_need_the_versioned_windows_root() {
        let stopped = r#"{"window":"w","results":[{"stopped":{"generation":"g"}}]}"#;
        for (reply, ok) in [
            (
                format!(r#"{{"schema_version":1,"windows":[{stopped}]}}"#),
                true,
            ),
            (format!("[{stopped}]"), false),
            (r#"{"schema_version":1,"windows":[]}"#.into(), false),
        ] {
            let reply: Value = serde_json::from_str(&reply).unwrap();
            assert_eq!(check_stop_reply(&reply, "stop").is_ok(), ok, "{reply}");
        }
    }

    #[test]
    fn workspace_socket_resolves_the_generation_socket_and_rejects_missing_ones() {
        let removed = private_dir();
        let rt = &removed.0;
        let (id, gen_id) = ("w-fb99dbd3", "g1-0123456789abcdef0123456789abcdef");
        let hex = &id[2..];
        let gen_dir = rt.join("w").join(hex).join("g").join(gen_id);
        fs::create_dir_all(&gen_dir).unwrap();
        let (ws, sock) = (json!({"generation": gen_id}), gen_dir.join("eon.sock"));
        // Darwin's sun_path holds 103 bytes, and /tmp resolves under /private.
        assert!(
            "/private".len() + sock.as_os_str().len() <= 103,
            "{}",
            sock.display()
        );
        assert_eq!(workspace_socket(rt, Some(id), &ws), None);
        fs::write(&sock, b"").unwrap();
        assert_eq!(workspace_socket(rt, Some(id), &ws), None);
        fs::remove_file(&sock).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        assert_eq!(workspace_socket(rt, Some(id), &ws), Some(sock.clone()));
        // Each directory on the way, as a symlink to the real one, hides the socket.
        let mut dir = rt.clone();
        for part in ["w", hex, "g", gen_id] {
            dir.push(part);
            let real = dir.with_extension("real");
            fs::rename(&dir, &real).unwrap();
            std::os::unix::fs::symlink(&real, &dir).unwrap();
            assert!(fs::metadata(&sock).unwrap().file_type().is_socket());
            assert_eq!(workspace_socket(rt, Some(id), &ws), None, "{part} linked");
            fs::remove_file(&dir).unwrap();
            fs::rename(&real, &dir).unwrap();
        }
        // Admission's resolver, given the endpoint-free reply `ws`: decoys are another
        // generation in the window and the default root's copy of this one.
        let default = rt.join("generations").join(gen_id).join("eon.sock");
        let decoy = gen_dir.with_file_name(format!("g1-{:032}/eon.sock", 0));
        let _decoys = [&default, &decoy].map(|s| {
            fs::create_dir_all(s.parent().unwrap()).unwrap();
            std::os::unix::net::UnixListener::bind(s).unwrap()
        });
        assert_eq!(workspace_socket(rt, None, &ws), Some(default));
        let (dir, socket) = (gen_dir.display(), |t| orbit_socket(&sock, t));
        assert_eq!(socket("terminal-1"), format!("{dir}/orbit.sock"));
        assert_eq!(socket("terminal-3"), format!("{dir}/terminal-3.sock"));
        assert_eq!(workspace_socket(rt, Some(id), &ws), Some(sock));
        let bad = [
            (id, json!({})),
            (id, json!({"generation": 7})),
            (id, json!({"generation": "../escape"})),
            (id, json!({"generation": gen_id.replace('a', "A")})),
            ("bad-id!!", json!({"generation": gen_id})),
            (hex, json!({"generation": gen_id})),
        ];
        for (w, v) in &bad {
            assert_eq!(workspace_socket(rt, Some(w), v), None, "{w} {v}");
        }
    }

    #[test]
    fn take_lock_presses_until_locked_and_waits_out_each_press() {
        // Each pause moves this clock on by PAUSE, so the test never sleeps.
        let t = std::cell::Cell::new(Instant::now());
        let (end, mut reads, mut presses) = (t.get() + MINUTE, 0, 0);
        let mut run = |by, retry, locks_at| {
            (reads, presses) = (0, 0);
            let lock = take_lock(
                by,
                retry,
                || {
                    reads += 1;
                    Ok(reads > locks_at)
                },
                || {
                    presses += 1;
                    Ok(())
                },
                || t.get(),
                || t.set(t.get() + PAUSE),
            );
            (lock, reads, presses)
        };
        assert!(matches!(run(end, Duration::ZERO, 0), (Ok(()), 1, 0)));
        assert!(matches!(run(end, Duration::ZERO, 3), (Ok(()), 4, 3)));
        assert!(matches!(run(end, MINUTE, 3), (Ok(()), 4, 1)));
        let late = run(t.get() + 4 * PAUSE, 2 * PAUSE, 99);
        assert!(matches!(late, (Err(Failure::Check(m)), 5, 2) if m.contains("Input Lock")));
    }

    #[test]
    fn ask_until_asks_again_after_refusals_until_done() {
        // Each pause moves this clock on by its length, so the test never sleeps.
        let t = std::cell::Cell::new(Instant::now());
        let (mut looks, mut asks) = (0, 0);
        let mut run = |by, hides_at, refusals, look_takes| {
            (looks, asks) = (0, 0);
            let hid = ask_until(
                "app never hid",
                by,
                || {
                    looks += 1;
                    t.set(t.get() + look_takes);
                    Ok(looks > hides_at)
                },
                || {
                    asks += 1;
                    if asks <= refusals {
                        Err("app 7 refused".into())
                    } else {
                        Ok(())
                    }
                },
                || t.get(),
                |d| t.set(t.get() + d),
            );
            (hid, looks, asks)
        };
        let refused = "app never hid: app 7 refused";
        let zero = Duration::ZERO;
        assert!(matches!(run(t.get() + MINUTE, 0, 99, zero), (Ok(()), 1, 0)));
        assert!(matches!(run(t.get() + MINUTE, 3, 99, zero), (Ok(()), 4, 3)));
        // The second pause stops at the deadline, where the third look would have seen it hidden.
        let end = t.get() + PAUSE + PAUSE / 2;
        let late = run(end, 2, 99, zero);
        assert!(matches!(late, (Err(Failure::Check(m)), 2, 2) if m == refused));
        assert_eq!(t.get(), end);
        // A look that starts before the deadline but sees it hidden only after it does not pass.
        let late = run(t.get() + PAUSE / 2, 0, 99, PAUSE);
        assert!(matches!(late, (Err(Failure::Check(m)), 1, 0) if m == "app never hid"));
        // An accepted ask after a refusal keeps that refusal for the timeout.
        let late = run(t.get() + 2 * PAUSE, 99, 1, zero);
        assert!(matches!(late, (Err(Failure::Check(m)), 2, 2) if m == refused));
        let late = run(t.get() + PAUSE, 99, 0, zero);
        assert!(matches!(late, (Err(Failure::Check(m)), 1, 1) if m == "app never hid"));
    }

    #[test]
    fn launch_requires_a_metal_frame_from_the_started_pid() {
        let start = r#"{"v":2,"kind":"start","pid":17,"adapter":"software=false AdapterInfo { backend: Metal }"}"#;
        let frame = r#"{"v":2,"kind":"frame","present_ns":1}"#;
        let receipt = format!("{start}\n{frame}\n");
        assert!(metal_presented(receipt.as_bytes(), 17));
        assert!(!metal_presented(receipt.as_bytes(), 18));
        assert!(!metal_presented(start.as_bytes(), 17));
        assert!(!metal_presented(
            receipt.replace("Metal", "Vulkan").as_bytes(),
            17
        ));
    }

    #[test]
    fn launch_only_passes_an_absolute_timings_path_matching_stop() {
        use std::ffi::OsStr;

        let cwd = std::env::current_dir().unwrap();
        for (environment, suffix) in [
            (
                Environment::Private,
                "relative-out/scenario/launch-frames.jsonl",
            ),
            (Environment::User, "relative-out/launch-frames.jsonl"),
        ] {
            let mut scenario = Scenario::new(
                PathBuf::from("/pkg"),
                PathBuf::from("relative-out"),
                environment,
                false,
            );
            let normal = scenario.start_command(&["--no-anima"]).ok().unwrap();
            assert!(
                normal
                    .get_envs()
                    .all(|(k, _)| k != OsStr::new("EON_VENUS_FRAME_TIMINGS"))
            );

            scenario.launch_only = true;
            let command = scenario.start_command(&["--no-anima"]).ok().unwrap();
            let timings = command
                .get_envs()
                .find_map(|(k, v)| (k == OsStr::new("EON_VENUS_FRAME_TIMINGS")).then_some(v))
                .flatten()
                .map(PathBuf::from)
                .expect("launch-only sets EON_VENUS_FRAME_TIMINGS");
            assert!(
                timings.is_absolute(),
                "timings path must be absolute: {timings:?}"
            );
            assert_eq!(timings, scenario.launch_frames_path().ok().unwrap());
            assert_eq!(timings, cwd.join(suffix));
        }
    }

    #[test]
    fn window_lifecycle_busy_command_runs_an_external_sleep_in_nushell() {
        let root = private_dir();
        // A stand-in that echoes its arguments, so the test never waits 60 seconds.
        let sleep = root.0.join("sleep");
        fs::write(&sleep, "#!/bin/sh\necho busy-child \"$@\"\n").unwrap();
        fs::set_permissions(&sleep, fs::Permissions::from_mode(0o755)).unwrap();
        let out = eon_process::run(
            Command::new("nu")
                .current_dir(&root.0)
                .args([
                    "--no-config-file",
                    "-c",
                    &format!("$env.PATH = [(pwd)]; {RUNE_BUSY}"),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped()),
            &eon_process::Limits::new(Duration::from_secs(10), 16 * 1024),
        );
        let out = out.unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let want = format!("{RUNE_STARTED}busy-child 60\n");
        assert_eq!(out.stdout, want.as_bytes());
    }

    #[test]
    fn a_reopen_bundle_runs_the_exact_venus_on_the_window_s_socket() {
        let tmp = private_dir();
        let odd = tmp.0.join("eon test's");
        fs::create_dir_all(&odd).unwrap();
        let (venus, sock) = (odd.join("eon-venus"), odd.join("eon.sock"));
        let wrapped = odd.join(".eon-venus-wrapped");
        fs::write(
            &venus,
            "#!/bin/sh\nexport EON_VENUS_FONT_DIRS='/f/a:/f/b'\nexport EON_VENUS_UI_FONT_DIR='/f/ui'\n",
        )
        .unwrap();
        fs::set_permissions(&venus, fs::Permissions::from_mode(0o755)).unwrap();
        let missing_dir = tmp.0.join("missing");
        assert!(reopen_bundle(&missing_dir, &venus, 42).is_err());
        assert!(!missing_dir.join("RuneReopen.app").exists());

        let native = b"\xcf\xfa\xed\xfe-native-venus";
        fs::write(&wrapped, native).unwrap();
        fs::set_permissions(&wrapped, fs::Permissions::from_mode(0o555)).unwrap();
        let app = reopen_bundle(&tmp.0, &venus, 42).unwrap();
        let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
        for key in [
            "<key>CFBundleExecutable</key><string>eon-venus</string>",
            "<key>CFBundleIdentifier</key><string>org.yazelix.eon.test.reopen.42</string>",
            "<key>CFBundlePackageType</key><string>APPL</string>",
            "<key>LSMinimumSystemVersion</key><string>14.0</string>",
        ] {
            assert!(plist.contains(key), "{key} in {plist}");
        }
        let exe = app.join("Contents/MacOS/eon-venus");
        assert_eq!(fs::read(&exe).unwrap(), native);
        assert_eq!(
            fs::metadata(&exe).unwrap().permissions().mode() & 0o300,
            0o300
        );

        let cmd = reopen_launch(&app, &venus, &sock);
        let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(cmd.get_program(), "/usr/bin/open");
        assert!(!args.iter().any(|a| a == "-n"));
        assert_eq!(
            args,
            [
                "-a",
                &app.to_string_lossy(),
                "--env",
                "EON_VENUS_FONT_DIRS=/f/a:/f/b",
                "--env",
                "EON_VENUS_UI_FONT_DIR=/f/ui",
                "--args",
                "--workspace",
                &sock.to_string_lossy(),
            ]
        );
    }

    #[test]
    fn window_lifecycle_uses_only_its_owned_generation_socket() {
        let root = std::env::temp_dir().join(format!("mp-sock-{}", std::process::id()));
        let window = root.join("w/0123abcd");
        let generation = "g1-0123456789abcdef0123456789abcdef";
        let generation_dir = window.join("generations").join(generation);
        fs::create_dir_all(&generation_dir).unwrap();
        let socket = generation_dir.join("eon.sock");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        assert_eq!(
            generation_socket(&window, generation, true).as_deref(),
            Some(socket.as_path())
        );
        assert!(generation_socket(&window, "../wrong", true).is_none());

        let presenter = |socket: &Path| Process {
            pid: 2,
            parent: 1,
            command: format!(
                "/nix/store/x/bin/.eon-venus-wrapped --workspace {} --supervised",
                socket.display()
            ),
        };
        assert!(lifecycle_presenter(&presenter(&socket), &window));
        assert!(!lifecycle_presenter(
            &presenter(&socket),
            &root.join("w/89abcdef")
        ));
        assert!(!lifecycle_presenter(
            &presenter(&window.join("eon.sock")),
            &window
        ));
        fs::create_dir(window.join("g")).unwrap();
        assert!(generation_socket(&window, generation, true).is_none());
        fs::remove_dir(window.join("g")).unwrap();
        fs::rename(window.join("generations"), window.join("g")).unwrap();
        let short = window.join("g").join(generation).join("eon.sock");
        assert_eq!(
            generation_socket(&window, generation, true),
            Some(short.clone())
        );
        assert!(lifecycle_presenter(&presenter(&short), &window));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn edit_requires_the_file_in_the_selected_editor_and_preserves_panes() {
        let workspace = json!({
            "active_tab": "t1",
            "tabs": [{"id": "t1", "selected_pane": "p1", "selected_popup": "u1",
                "panes": [{"id": "p1"}], "popups": [{"id": "u1", "entry": "editor"}]}]
        });
        let before = pane_ids(&workspace);
        let token = "mp-edit-42";
        let read = json!({"popup": "u1", "text": "1 mp-edit-42\n"});
        assert!(edit_observed(&workspace, &before, &read, token));
        for text in [Value::Null, json!(""), json!("a different file")] {
            let mut read = read.clone();
            read["text"] = text;
            assert!(!edit_observed(&workspace, &before, &read, token));
        }
        let mut other_read = read.clone();
        other_read["popup"] = json!("u2");
        assert!(!edit_observed(&workspace, &before, &other_read, token));
        for (pointer, value) in [
            ("/active_tab", json!("t2")),
            ("/tabs/0/selected_popup", Value::Null),
            ("/tabs/0/selected_popup", json!("u2")),
            ("/tabs/0/popups/0/entry", json!("files")),
            ("/tabs/0/popups/0/id", Value::Null),
            ("/tabs/0/popups/0/id", json!("")),
            ("/tabs/0/popups", json!([])),
            ("/tabs/0/panes", json!([])),
            ("/tabs/0/panes", json!([{"id": "p1"}, {"id": "p2"}])),
        ] {
            let mut after = workspace.clone();
            *after.pointer_mut(pointer).unwrap() = value;
            assert!(!edit_observed(&after, &before, &read, token), "{after}");
        }
        let empty_id = json!({"active_tab": "t1", "tabs": [{"id": "t1",
            "selected_popup": "", "panes": [{"id": "p1"}],
            "popups": [{"id": "", "entry": "editor"}]}]});
        let empty_read = json!({"popup": "", "text": token});
        assert!(!edit_observed(&empty_id, &before, &empty_read, token));
        assert_eq!(selection(&json!({})), (String::new(), String::new()));
        assert_eq!(
            selection(&json!({"active_tab": "missing", "tabs": []})),
            ("missing".to_owned(), String::new())
        );
    }

    #[test]
    fn app_launch_supplies_private_roots_but_no_managed_tools_or_shell_marker() {
        let scenario = Scenario::new(
            PathBuf::from("/package"),
            PathBuf::from("/evidence"),
            Environment::Private,
            true,
        );
        let command = scenario.app_command(Path::new("/package/Applications/Eon.app"));
        assert_eq!(command.get_program(), "/usr/bin/open");
        assert_eq!(command.get_envs().count(), 0);
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect();
        assert_eq!(
            &args[..4],
            ["-n", "-W", "-a", "/package/Applications/Eon.app"]
        );
        assert!(
            args.iter()
                .any(|arg| arg == "PATH=/usr/bin:/bin:/usr/sbin:/sbin")
        );
        assert!(
            args.iter()
                .any(|arg| arg == &format!("EON_RUNTIME_DIR={}", scenario.runtime.display()))
        );
        // No command follows, so the pane runs the default shell, and the
        // launch directory carries the root's marker for cleanup.
        let work = scenario.work().to_string_lossy().into_owned();
        assert_eq!(
            &args[args.len() - 4..],
            ["--args", "run", "--dir", work.as_str()]
        );
        assert!(work.contains(&format!("{}/", scenario.root.display())));
        for forbidden in [
            "EON_SESSION_BIN=",
            "EON_HX=",
            "EON_NU=",
            "__NIX_DARWIN",
            "__ETC_",
        ] {
            assert!(
                !args.iter().any(|arg| arg.contains(forbidden)),
                "{forbidden}: {args:?}"
            );
        }
    }

    #[test]
    fn helix_wait_rejects_command_errors_with_the_pane_text() {
        for diagnostic in [
            "eon: invalid command or arguments",
            "bash: hx: command not found",
            "zsh: command not found: hx",
            "fish: Unknown command: hx",
            "Error: nu::shell::external_command\nCommand `hx` not found.",
            "/bin/sh: hx: not found",
        ] {
            let text = format!("❯ hx\n{diagnostic}\n❯ ");
            let failure = helix_command(&text, false).expect_err("command failed");
            assert!(failure.message().contains(&text), "{}", failure.message());
            let personal = helix_command(&text, true).expect_err("command failed");
            let msg = personal.message();
            assert!(msg.contains("pane text left out on a personal Mac"));
            assert!(!msg.contains(&text));
        }
        for text in ["", "❯ hx", "Helix 25.07\nNORMAL"] {
            assert!(helix_command(text, false).is_ok(), "{text}");
        }
    }

    #[test]
    fn only_one_pane_and_no_busy_terminal_make_an_idle_shell() {
        let pane = json!({"id": "p1", "terminal": "terminal-1"});
        let reply = |panes: Value, busy: Value| {
            json!({
                "tabs": [{"id": "t1", "panes": panes}],
                "busy": {"terminals": busy, "omitted": 0},
            })
        };
        // Quick search is up: nothing is busy, but no pane runs yet.
        assert!(!idle_shell(&reply(json!([]), json!([]))));
        // A pane started with a command stays busy.
        let busy = json!([{"pane": "p1", "terminal": "terminal-1"}]);
        assert!(!idle_shell(&reply(json!([pane.clone()]), busy.clone())));
        assert!(idle_shell(&reply(json!([pane.clone()]), json!([]))));
        let started = json!({"text": format!("❯ {RUNE_BUSY}\n{RUNE_STARTED}")});
        let ws = reply(json!([pane.clone()]), busy.clone());
        assert!(pane_busy(&ws, &started, "p1"));
        // p1 reads busy, but RUNE_BUSY never printed: only its typed command line, or nothing.
        let typed = json!({"text": format!("❯ {RUNE_BUSY}\n")});
        for read in [typed, json!({"text": ""}), json!({})] {
            assert!(!pane_busy(&ws, &read, "p1"), "{read}");
        }
        // Not idle, yet not p1 running its own terminal: another pane, a stale
        // terminal, no pane, or an absent busy list, which does not tell.
        let other = json!({"id": "p2", "terminal": "terminal-2"});
        let other_busy = json!([{"pane": "p2", "terminal": "terminal-2"}]);
        let old_busy = json!([{"pane": "p1", "terminal": "old"}]);
        for stale in [
            reply(json!([pane.clone(), other.clone()]), json!([])),
            reply(json!([pane.clone(), other]), other_busy),
            reply(json!([pane.clone()]), old_busy),
            reply(json!([]), busy),
            json!({"tabs": [{"id": "t1", "panes": [pane]}]}),
        ] {
            assert!(!idle_shell(&stale), "{stale}");
            assert!(!pane_busy(&stale, &started, "p1"), "{stale}");
        }
    }

    #[test]
    fn a_directory_of_links_names_its_package_s_entries() {
        let root = std::env::temp_dir().join(format!("mac-proof-entries-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join("package/libexec/eon/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(root.join("product")).unwrap();
        fs::write(root.join("package/eon"), "").unwrap();
        for name in ["eon", "hx"] {
            std::os::unix::fs::symlink("../../../eon", bin.join(name)).unwrap();
        }
        std::os::unix::fs::symlink(root.join("package/libexec"), root.join("product/libexec"))
            .unwrap();
        let through = |base: &str, name: &str| root.join(base).join("libexec/eon/bin").join(name);
        let package = [through("package", "eon"), through("package", "hx")];
        let product = [through("product", "eon"), through("product", "hx")];
        assert_eq!(same_entries(&package, &product), Ok(()));
        // Both names link to one file, and still differ.
        let swapped = [through("package", "hx"), through("package", "eon")];
        let differ = same_entries(&swapped, &product).unwrap_err();
        assert!(differ.starts_with("app shell resolved "), "{differ}");
        assert!(same_entries(&package[..1], &product).is_err());
        let elsewhere = [root.join("package/eon"), through("package", "hx")];
        assert!(same_entries(&elsewhere, &product).is_err());
        let absent = same_entries(&[root.join("absent/eon")], &product[..1]).unwrap_err();
        assert!(absent.contains("absent: "), "{absent}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failure_evidence_records_what_it_cannot_get() {
        for (personal_mac, capture) in [(false, "not probed"), (true, "left out on a personal Mac")]
        {
            let path = std::env::temp_dir().join(format!(
                "mac-proof-evidence-{}-{personal_mac}.log",
                std::process::id()
            ));
            let mut log = Log::new(File::create(&path).unwrap());
            // No such package, so `eon session` cannot start.
            let mut scenario = Scenario::new(
                PathBuf::from("/package"),
                PathBuf::from("/evidence"),
                Environment::Private,
                personal_mac,
            );
            scenario.failure_evidence(&mut log);
            let text = fs::read_to_string(&path).unwrap();
            fs::remove_file(path).unwrap();
            for line in [
                "mac-proof: failure evidence: the session and its pane text unavailable: ",
                " processes\n",
                &format!("mac-proof: failure evidence: a capture unavailable: {capture}\n"),
            ] {
                assert!(text.contains(line), "{line:?} in {text}");
            }
        }
    }

    #[test]
    fn a_stalled_probe_ends_at_its_share_and_a_spent_budget_starts_no_other() {
        let root = std::env::temp_dir().join(format!("mac-proof-stalled-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // An `eon` that ignores TERM and never answers.
        fs::create_dir_all(root.join("package/bin")).unwrap();
        let eon = root.join("package/bin/eon");
        fs::write(&eon, "#!/bin/sh\ntrap '' TERM\nwhile :; do :; done\n").unwrap();
        fs::set_permissions(&eon, fs::Permissions::from_mode(0o700)).unwrap();
        let mut scenario = Scenario::new(
            root.join("package"),
            PathBuf::from("/evidence"),
            Environment::Private,
            false,
        );
        scenario.root = root.join("scenario");
        fs::create_dir_all(scenario.work()).unwrap();
        scenario.screen = Ok(());
        let mut log = Log::new(File::create(root.join("log")).unwrap());
        let (budget, started) = (Duration::from_millis(500), Instant::now());
        scenario.evidence_within(budget, budget, &mut log);
        let took = started.elapsed();
        // The session probe takes the whole budget and is killed at its
        // end, far inside the grace period a step's command gets.
        assert!(
            took >= budget && took < budget + Duration::from_secs(2),
            "{took:?}"
        );
        let text = fs::read_to_string(root.join("log")).unwrap();
        for line in [
            "mac-proof: failure evidence: the session and its pane text unavailable: timed out\n",
            "mac-proof: failure evidence: the processes unavailable: the evidence budget is spent\n",
            "mac-proof: failure evidence: a capture unavailable: the evidence budget is spent\n",
        ] {
            assert!(text.contains(line), "{line:?} in {text}");
        }
        // Only the session probe started.
        assert_eq!(text.matches("\n$ ").count(), 1, "{text}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unavailable_retina_setup_still_fails_if_cleanup_fails() {
        let unavailable = || Err(Failure::Unavailable("no HiDPI mode".to_owned()));
        assert!(matches!(
            settle(unavailable(), Err(Failure::Check("unmirror failed".to_owned()))),
            Err(Failure::Check(reason)) if reason == "unmirror failed (after: no HiDPI mode)"
        ));
        assert!(matches!(
            settle(unavailable(), Ok(())),
            Err(Failure::Unavailable(reason)) if reason == "no HiDPI mode"
        ));
    }

    #[test]
    fn only_private_runs_off_a_personal_mac_may_create_a_virtual_display() {
        for (environment, personal_mac, allowed) in [
            (Environment::Private, false, true),
            (Environment::Private, true, false),
            (Environment::User, false, false),
            (Environment::User, true, false),
        ] {
            let scenario = Scenario::new(
                PathBuf::from("/package"),
                PathBuf::from("/evidence"),
                environment,
                personal_mac,
            );
            assert_eq!(scenario.virtual_display_allowed(), allowed);
            if matches!(environment, Environment::User) {
                assert!(scenario.personal_mac);
            }
        }
    }

    #[test]
    fn user_environment_keeps_home_and_tmpdir_but_isolates_eon_targeting() {
        let scenario = Scenario::new(
            PathBuf::from("/package"),
            PathBuf::from("/evidence"),
            Environment::User,
            true,
        );
        let command = scenario.eon(&["run"]);
        let environment: BTreeMap<_, _> = command.get_envs().collect();
        for name in ["EON_WINDOW_RUNTIME_DIR", "EON_TERMINAL", "EON_TAB"] {
            assert_eq!(environment.get(std::ffi::OsStr::new(name)), Some(&None));
        }
        for name in [
            "HOME",
            "TMPDIR",
            "PATH",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
        ] {
            assert!(!environment.contains_key(std::ffi::OsStr::new(name)));
        }
        for (name, path) in [
            ("EON_CONFIG_HOME", scenario.home().join(".config/eon")),
            ("STARSHIP_CONFIG", scenario.root.join("starship.toml")),
            ("XDG_STATE_HOME", scenario.home().join(".local/state")),
            ("EON_RUNTIME_DIR", scenario.runtime.clone()),
        ] {
            assert_eq!(
                environment.get(std::ffi::OsStr::new(name)),
                Some(&Some(path.as_os_str()))
            );
        }
        assert_eq!(command.get_current_dir(), Some(scenario.work().as_path()));
        let private = Scenario::new(
            PathBuf::from("/package"),
            PathBuf::from("/evidence"),
            Environment::Private,
            true,
        );
        assert_eq!(
            private
                .eon(&["run"])
                .get_envs()
                .find(|(name, _)| *name == "STARSHIP_CONFIG")
                .and_then(|(_, value)| value),
            Some(private.root.join("starship.toml").as_os_str())
        );
    }

    #[test]
    fn preparation_hides_the_prompt_host_and_user() {
        let root = std::env::temp_dir().join(format!("mac-proof-prompt-{}", std::process::id()));
        let mut scenario = Scenario::new(
            PathBuf::from("/package"),
            root.join("evidence"),
            Environment::Private,
            true,
        );
        scenario.root = root.clone();
        scenario.runtime = root.join("runtime");
        assert!(scenario.prepare().is_ok());
        let config = fs::read_to_string(root.join("starship.toml"));
        fs::remove_dir_all(root).unwrap();
        assert_eq!(
            config.unwrap(),
            "[hostname]\ndisabled = true\n[username]\ndisabled = true\n"
        );
    }

    #[test]
    fn process_listing_returns_argv_without_logging_it() {
        let path = std::env::temp_dir().join(format!("mac-proof-ps-{}.log", std::process::id()));
        let mut log = Log::new(File::create(&path).unwrap());
        let processes = listing(&mut log, Instant::now() + MINUTE).ok().unwrap();
        let command = &processes
            .iter()
            .find(|process| process.pid == std::process::id())
            .expect("ps includes this test process")
            .command;
        let text = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(!text.contains(command));
        assert!(text.contains("uid=,pid=,ppid=,command="));
        assert!(text.contains(&format!("{} processes for this user", processes.len())));
    }
    #[test]
    fn the_driver_runs_each_command_in_turn_and_reports_it() {
        let directory =
            std::env::temp_dir().join(format!("mac-proof-driver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let script = directory.join("driver.sh");
        fs::write(&script, DRIVER).unwrap();
        let terminal = directory.join("terminal");
        let mut driver = Command::new("/bin/sh")
            .arg(&script)
            .arg(&directory)
            .current_dir("/")
            .stdout(File::create(&terminal).unwrap())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + MINUTE;
        let first = exchange(
            &directory,
            1,
            "printf 'out\\n'; printf 'tty\\n' >&3",
            deadline,
        );
        assert_eq!(first.ok(), Some(("0".to_owned(), "out\n".to_owned())));
        let second = exchange(&directory, 2, "echo failing >&2; exit 7", deadline);
        assert_eq!(second.ok(), Some(("7".to_owned(), "failing\n".to_owned())));
        fs::write(directory.join("stop"), "").unwrap();
        assert!(driver.wait().unwrap().success());
        assert_eq!(fs::read_to_string(directory.join("ready")).unwrap(), "/\n");
        assert_eq!(fs::read_to_string(&terminal).unwrap(), "tty\n");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn the_scenario_finds_its_own_processes_and_reads_eon_s_replies() {
        let listing = parse_processes(
            "  501    10     1 /nix/store/x-eon/bin/.eon-wrapped run -- /bin/sh /t/root/driver.sh\n\
             501    11    10 /nix/store/x-venus/bin/.eon-venus-wrapped --admission 3\n\
             501    12     1 /nix/store/x-orbit/bin/eon-orbit serve /tmp/es-9/generations/g1/terminal-1.sock\n\
             501    13    12 /bin/sleep 3600\n\
             501    14     1 /usr/bin/ssh other\n\
             501    16     1 /nix/store/x-orbit/bin/eon-orbit serve /tmp/es-90/generations/g1/terminal-1.sock\n\
             0      15    12 /usr/sbin/root-owned /tmp/es-9\n\
             garbage\n",
            "501",
        );
        assert_eq!(listing.len(), 6);
        let pids = |processes: Vec<Process>| -> Vec<u32> {
            processes.iter().map(|process| process.pid).collect()
        };
        assert_eq!(
            pids(ours(&listing, &[10], &["/tmp/es-9/".to_owned()])),
            [10, 11, 12, 13]
        );
        assert_eq!(listing[1].name(), ".eon-venus-wrapped");
        assert_eq!(pids(ours(&listing, &[10], &[])), [10, 11]);

        let workspace = json!({
            "active_tab": "t2",
            "tabs": [
                {"id": "t1", "selected_pane": "p1", "selected_popup": null, "popups": [],
                 "panes": [{"id": "p1", "terminal": "terminal-1"}]},
                {"id": "t2", "selected_pane": "p3", "selected_popup": "u1",
                 "popups": [{"id": "u1", "entry": "files"}],
                 "panes": [{"id": "p2", "terminal": "terminal-2"},
                           {"id": "p3", "terminal": "terminal-3"}]}
            ]
        });
        let found = panes(&workspace);
        assert_eq!(found.len(), 3);
        assert_eq!(
            found[2],
            Pane {
                id: "p3".to_owned(),
                tab: "t2".to_owned(),
                terminal: "terminal-3".to_owned(),
            }
        );
        assert_eq!(selection(&workspace), ("t2".to_owned(), "p3".to_owned()));
        assert_eq!(
            shown_popup(&workspace),
            Some(&json!({"id": "u1", "entry": "files"}))
        );
        assert_eq!(
            shown_popup(&json!({"active_tab": "t1", "tabs": workspace["tabs"]})),
            None
        );

        let report =
            "eon 0.9.0 g1-abc\neonw 23\neon aarch64-darwin\norbit 1 workspace aarch64-darwin";
        assert_eq!(versions_name(report, "aarch64-darwin"), Ok(()));
        assert!(
            versions_name(
                &report.replace("orbit 1 workspace aarch64", "orbit 1 workspace x86_64"),
                "aarch64-darwin"
            )
            .is_err()
        );
        assert!(versions_name("eon 0.9.0 g1-abc", "aarch64-darwin").is_err());

        // The largest window, in shares of the main display.
        assert_eq!(
            largest_region(
                &[[0.0, 0.0, 100.0, 50.0], [400.0, 0.0, 800.0, 600.0]],
                [1600.0, 800.0]
            ),
            Ok((
                1,
                Region {
                    x: 0.25,
                    y: 0.0,
                    width: 0.5,
                    height: 0.75
                }
            ))
        );
        assert!(
            largest_region(&[], [1600.0, 800.0]).is_err()
                && largest_region(&[[0.0, 0.0, 0.0, 600.0]], [1600.0, 800.0]).is_err()
        );
        assert_eq!(console("yu", "yu"), Ok(()));
        assert!(
            console("root", "yu")
                .unwrap_err()
                .contains("sysadminctl -autologin")
        );
    }

    #[test]
    fn attention_counts_only_lines_after_the_probe_starts() {
        let before = b"venus: Present: attention requested\n";
        let log = [
            &before[..],
            b"eon: started\n\xff\nvenus: Present: attention requested\n",
        ]
        .concat();
        let seen = before.len() as u64;
        assert_eq!(attention_after(&log, seen), Some(()));
        assert_eq!(attention_after(&log[..seen as usize + 16], seen), None);
        assert_eq!(attention_after(before, seen), None);
        assert_eq!(attention_after(before, seen + 1), None);
    }

    #[test]
    fn frame_adapter_uses_the_final_presenter_receipt() {
        let header =
            |pid| format!("{{\"v\":2,\"kind\":\"start\",\"pid\":{pid},\"adapter\":\"Metal\"}}\n");
        let (initial, attached, final_frames) = (header(10), header(20), header(30));
        let read = |i: usize, trace: &str| {
            let mut receipts = [initial.as_str(), attached.as_str(), final_frames.as_str()];
            receipts[i] = trace;
            read_receipts(receipts.map(|text| Ok(text.as_bytes())), [10, 20, 30]).ok()
        };
        for (i, trace, expected) in [
            (0, String::new(), Some("Metal")),
            (0, format!("{initial}{{\"v\":"), Some("Metal")),
            (0, header(99), None),
            (0, format!("{initial}{initial}"), None),
            (0, format!("{initial}!{initial}"), None),
            (1, String::new(), None),
            (1, header(99), None),
            (2, String::new(), None),
            (2, final_frames.replace("\"v\":2", "\"v\":1"), None),
            (2, final_frames.replace("\"start\"", "\"frame\""), None),
            (2, final_frames.replace("Metal", " "), None),
            (2, format!("{final_frames}{{\"v\":"), None),
            (2, format!("{final_frames}{attached}"), None),
            (2, format!(r#"{final_frames}{{"pid":99}}"#), None),
        ] {
            assert_eq!(read(i, &trace).as_deref(), expected, "receipt {i}: {trace}");
        }
    }

    #[test]
    fn reload_focus_routes_ssh_and_short_circuits_without_mac_key_focus() {
        for (hosted, key, want, expected) in [
            (false, false, true, &["activate"][..]),
            (true, false, false, &["System Events"][..]),
            (true, true, true, &["System Events", "workspace"][..]),
        ] {
            let mut calls = Vec::new();
            let mut waiting = RELOAD_TIMEOUT;
            let focus = reload_focus(hosted, &mut waiting, |probe| {
                let (name, value) = match probe {
                    FocusProbe::Activate => ("activate", None),
                    FocusProbe::SystemEvents => ("System Events", Some(key)),
                    FocusProbe::Workspace => ("workspace", Some(true)),
                };
                calls.push(name);
                Ok(value)
            });
            assert!(matches!(focus, Ok(value) if value == want));
            assert_eq!(calls, expected);
        }
    }

    #[test]
    fn reload_focus_attributes_deadlines_and_missing_reports() {
        const KEY: Result<Option<bool>, Failure> = Ok(Some(true));
        const TIMEOUT: Result<Option<bool>, Failure> = Err(Failure::Timeout);
        const UNFOCUSED: &str = "macOS reports Rune key while Eon reports focus false";
        const MISSING: &str = "Eon never reported Rune window focus";
        for (replies, expected) in [
            (vec![TIMEOUT], "macOS focus probe timed out"),
            (vec![KEY, TIMEOUT], "Eon focus query timed out"),
            (vec![KEY, Ok(Some(false)), KEY, TIMEOUT], UNFOCUSED),
            (vec![KEY, Ok(None), TIMEOUT], MISSING),
        ] {
            let (mut waiting, mut replies) = (RELOAD_TIMEOUT, replies.into_iter());
            let poll = || reload_focus(true, &mut waiting, |_| replies.next().unwrap());
            let result = std::iter::repeat_with(poll)
                .take(2)
                .find(|result| !matches!(result, Ok(false)))
                .expect("one of two polls timed out");
            let error = failed_while(waiting, result.expect_err("probe timed out"));
            assert_eq!(error.message(), expected);
        }
    }

    #[test]
    fn window_lifecycle_helpers_validate_reload_focus_and_geometry() {
        assert!(is_reload_focus_refusal(&json!({
            "error": {"code": "reload-refused", "detail": "window is not focused"}
        })));
        for not_focus in [
            json!({"error": {"code": "reload-refused", "detail": "cooldown active"}}),
            json!({"error": {"code": "other", "detail": "focus"}}),
            json!({"code": "reload-refused", "detail": "focus"}),
        ] {
            assert!(!is_reload_focus_refusal(&not_focus), "{not_focus}");
        }
        let (venus, win) = ("/nix/store/x/bin/eon-venus", "w-0123abcd");
        assert!(
            check_lifecycle_reload(
                &json!({"window": win, "accepted": true, "venus": venus}),
                win,
                venus
            )
            .is_ok()
        );
        for bad in [
            json!({"window": "w-deadbeef", "accepted": true, "venus": venus}),
            json!({"window": win, "accepted": false, "venus": venus}),
            json!({"window": win, "accepted": true, "venus": "/nix/store/y/bin/eon-venus"}),
        ] {
            assert!(check_lifecycle_reload(&bad, win, venus).is_err(), "{bad}");
        }
        assert!(is_apple_events_denied(
            "Not authorized to send Apple events (-1743)"
        ));
        assert!(is_apple_events_denied("err (-1743)") && !is_apple_events_denied("exited 1"));
        let mk = |w, h, pw, ph, hz| retina::Mode {
            width: w,
            height: h,
            pixel_width: pw,
            pixel_height: ph,
            refresh: hz,
            desktop: true,
        };
        let (m1024, m1280, m1440, m1440_120, m1440_2x, m1920) = (
            mk(1024, 768, 1024, 768, 60.0),
            mk(1280, 800, 1280, 800, 60.0),
            mk(1440, 900, 1440, 900, 60.0),
            mk(1440, 900, 1440, 900, 120.0),
            mk(1440, 900, 2880, 1800, 60.0),
            mk(1920, 1080, 1920, 1080, 60.0),
        );
        for (cur, ms, want) in [
            (m1280, vec![m1280, m1440], (Some(m1440), false)),
            (m1440, vec![m1440, m1920], (None, false)),
            (m1920, vec![m1440, m1920], (Some(m1440), false)),
            (m1440_120, vec![m1440], (None, false)),
            (m1024, vec![m1024, m1280], (Some(m1280), true)),
            (m1280, vec![m1024, m1280], (None, true)),
            (m1024, vec![m1024], (None, true)),
            (m1440_2x, vec![m1440_2x, m1440], (Some(m1440), false)),
            (m1920, vec![m1024], (None, false)),
        ] {
            assert_eq!(rule11_mode(cur, &ms), want, "{cur}");
        }
        let disp = |current| retina::Display {
            id: 1,
            main: true,
            builtin: false,
            current,
            modes: vec![current],
        };
        let (d1, d2) = ([disp(m1440)], [disp(m1440_2x)]);
        let base = CaptureReport {
            win: Some([0.0, 25.0, 1280.0, 800.0]),
            px: Some((1280, 800)),
            png_written: true,
            ..Default::default()
        };
        let (f, t) = (false, true);
        let mk = |edit: fn(&mut CaptureReport)| {
            let mut r = base.clone();
            edit(&mut r);
            r
        };
        let chk = |ds: &[retina::Display], r: CaptureReport, flags: [bool; 4]| {
            let j = geometry_json(&r, ds);
            let got = [
                j["achieved_1280x800"] == t,
                j["runner_clamped"] == t,
                j["screen_recording_denied"] == t,
                j["capture_png"].is_string(),
            ];
            assert_eq!(got, flags, "{j}");
            j
        };
        chk(&d1, base.clone(), [t, f, f, t]);
        chk(&[], base.clone(), [f, f, f, t]);
        chk(&d2, base.clone(), [f, f, f, t]);
        chk(
            &d1,
            mk(|r| r.win = Some([0.0, 25.0, 1280.4, 799.6])),
            [f, f, f, t],
        );
        chk(&d1, mk(|r| r.px = Some((2560, 1600))), [f, f, f, t]);
        let rj = chk(
            &d1,
            mk(|r| r.resize_err = Some("refused".into())),
            [f, f, f, t],
        );
        assert_eq!(rj["resize_error"], "refused");
        chk(
            &d1,
            mk(|r| r.cap_err = Some("displays: err".into())),
            [f, f, f, t],
        );
        let sj = chk(&d2, mk(|r| r.switch_skipped = true), [f, f, f, t]);
        assert!(sj["switch_skipped"] == t && sj["switch_error"].is_null());
        chk(
            &d1,
            mk(|r| {
                (r.win, r.px, r.clamped) =
                    (Some([0.0, 25.0, 1024.0, 743.0]), Some((1024, 743)), true)
            }),
            [f, t, f, t],
        );
        chk(&d1, mk(|r| r.switch_err = Some("err".into())), [f, f, f, t]);
        chk(
            &d1,
            mk(|r| (r.denied, r.png_written, r.cap_err) = (true, false, Some("no".into()))),
            [f, f, t, f],
        );
        let gate = |e: fn(&mut CaptureReport)| capture_gate(&mk(e), true);
        assert!(gate(|r| r.switch_err = Some("no main display".into())).is_err());
        assert!(matches!(gate(|r| r.switch_skipped = true), Ok(None)));
        assert!(gate(|r| r.resize_err = Some("osascript exited 1".into())).is_err());
        const AE: &str = "osascript exited 1: not authorized to send Apple events (-1743)";
        assert!(
            matches!(gate(|r| r.resize_err = Some(AE.into())), Ok(Some(m)) if m.contains("Automation"))
        );
        assert!(
            gate(|r| (r.resize_err, r.cap_err) = (Some(AE.into()), Some("err".into()))).is_err()
        );
        let tmp = std::env::temp_dir().join(format!("mac-proof-guard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        for dir in ["default", "0123abcd", "0123ABCD", "0123", "deadbeef"] {
            fs::create_dir_all(tmp.join("rt/w").join(dir)).unwrap();
        }
        fs::write(tmp.join("rt/w/default/launch.log"), "wrong\n").unwrap();
        fs::write(tmp.join("rt/w/0123abcd/launch.log"), "other\n").unwrap();
        fs::write(tmp.join("rt/w/deadbeef/launch.log"), "boot fail\n").unwrap();
        let rt = tmp.join("rt");
        // EON-C23 IDs are typed; each refused one names an existing directory or none.
        assert_eq!(owned_window(&rt, "w-0123abcd"), Some(rt.join("w/0123abcd")));
        for bad in [
            "0123abcd",
            "w-0123ABCD",
            "w-default",
            "default",
            "w-.",
            "w-..",
            "w-",
            "",
            "w-0123",
        ] {
            assert!(owned_window(&rt, bad).is_none(), "{bad:?}");
        }
        let mut s = Scenario::new("/pkg".into(), tmp.join("ev"), Environment::Private, false);
        (s.root, s.runtime, s.window) = (tmp.join("root"), rt.clone(), Some("w-deadbeef".into()));
        assert!(s.prepare().is_err() && !s.runtime_owned);
        let mut log = Log::new(File::create(tmp.join("log")).unwrap());
        let rt = s.runtime.display();
        let ps = parse_processes(
            &format!(
                "501 20 1 /x/eon-venus --workspace {rt}/w/0123abcd/generations/g1-0123456789abcdef0123456789abcdef/eon.sock\n501 21 1 /x/eon-venus --workspace /o/s\n"
            ),
            "501",
        );
        assert!(
            s.own(&ps, &mut log).is_empty() && s.clean(&mut log).is_empty() && s.runtime.is_dir()
        );
        let evidence = s.evidence.join("launch.log");
        assert!(!evidence.exists());
        s.runtime_owned = true;
        assert_eq!(s.own(&ps, &mut log).len(), 1);
        s.failure_evidence(&mut log);
        assert!(
            fs::read_to_string(tmp.join("log"))
                .unwrap()
                .contains("\"--window\" \"w-deadbeef\"")
        );
        // The selected window's own log wins over the first one `w_scan` finds.
        assert!(s.clean(&mut log).is_empty() && !s.runtime.exists());
        assert_eq!(fs::read_to_string(&evidence).unwrap(), "boot fail\n");
        // A selected window without a log falls back to the first typed one.
        fs::create_dir_all(tmp.join("rt/w/deadbeef")).unwrap();
        fs::create_dir_all(tmp.join("rt/w/0123abcd")).unwrap();
        fs::write(tmp.join("rt/w/0123abcd/launch.log"), "fallback\n").unwrap();
        s.runtime_owned = true;
        assert!(s.clean(&mut log).is_empty() && !s.runtime.exists());
        assert_eq!(fs::read_to_string(&evidence).unwrap(), "fallback\n");
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn isolated_app_copy_and_bundled_venus_tracking() {
        let tmp = private_dir();
        let (pkg, src) = (tmp.0.join("pkg"), tmp.0.join("pkg/Applications/Eon.app"));
        let c = src.join("Contents");
        for d in [pkg.join("bin"), c.join("MacOS"), c.join("Resources/bin")] {
            fs::create_dir_all(d).unwrap();
        }
        let mk = |p: PathBuf, b: &str| {
            fs::write(&p, b).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o555)).unwrap();
        };
        let rd = |p: PathBuf| fs::read_to_string(p).unwrap();
        let syml = |a: &str, b: PathBuf| std::os::unix::fs::symlink(a, b).unwrap();
        let ft = |p: &Path| fs::symlink_metadata(p).unwrap().file_type();
        let we = pkg.join("bin/.eon-wrapped");
        mk(we.clone(), "#!/bin/sh\nprintf 'ready\\n'\nread _\n");
        let eon_sh = format!(
            "#!/bin/sh\nexec {} \"$@\"\n",
            quote(&we.display().to_string())
        );
        mk(pkg.join("bin/eon"), &eon_sh);
        let link = c.join("Resources/bin/eon");
        syml("../../../../../bin/eon", link.clone());
        let pl = "<plist><dict><key>CFBundleIdentifier</key><string>com.yazelix.eon</string></dict></plist>\n";
        fs::write(c.join("Info.plist"), pl).unwrap();
        let ebin = pkg.join("bin/eon").to_string_lossy().into_owned();
        fs::write(c.join("Resources/eon-command"), ebin).unwrap();
        mk(c.join("MacOS/eon-venus"), "#!/bin/sh\n");
        mk(c.join("MacOS/.eon-venus-wrapped"), "#!/bin/sh\n");
        mk(
            c.join("MacOS/Eon"),
            "#!/bin/sh\nprintf '%s\\n%s\\n%s\\n%s\\n%s\\n%s\\n' \"$0\" \"$PATH\" \"$EON_RUNTIME_DIR\" \"$XDG_CONFIG_HOME\" \"${LEAKED:-clean}\" \"$#\"\nfor a in \"$@\"; do printf '[%s]\\n' \"$a\"; done\n",
        );
        let mut s = Scenario::new(pkg, tmp.0.join("ev"), Environment::Private, false);
        (s.root, s.runtime) = (tmp.0.join("root"), tmp.0.join("rt"));
        fs::create_dir_all(&s.root).unwrap();
        let (bid, pf) = (
            "org.yazelix.eon.test.app.42",
            s.root.join("app-launch.pids"),
        );
        let dst =
            isolated_app_copy(&src, &tmp.0.join("copy/Eon.app"), bid, &s.eon(&[]), &pf).unwrap();
        let (sp, cp) = (
            rd(c.join("Info.plist")),
            rd(dst.join("Contents/Info.plist")),
        );
        assert!(ft(&link).is_symlink() && ft(&dst.join("Contents/Resources/bin/eon")).is_file());
        assert!(sp.contains("com.yazelix.eon") && !cp.contains("com.yazelix.eon"));
        assert!(cp.contains(&format!("<string>{bid}</string>")));
        let run = |args: &[&str]| {
            let o = Command::new(dst.join("Contents/MacOS/Eon"))
                .args(args)
                .env("LEAKED", "host")
                .env("PATH", "/host/bin")
                .output()
                .unwrap();
            assert!(o.status.success(), "{o:?}");
            String::from_utf8(o.stdout).unwrap()
        };
        let h = format!(
            "{}\n/usr/bin:/bin:/usr/sbin:/sbin\n{}\n{}\nclean\n",
            dst.join("Contents/MacOS/Eon-launcher").display(),
            s.runtime.display(),
            s.home().join(".config").display()
        );
        assert_eq!(run(&[]), format!("{h}0\n"));
        let args = ["one two", "", "--", "-i", "FOO=bar"];
        let want = format!("{h}5\n[one two]\n[]\n[--]\n[-i]\n[FOO=bar]\n");
        assert_eq!(run(&args), want);
        let cmd = open_app(&dst);
        let oa: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(cmd.get_program(), "/usr/bin/open");
        assert_eq!(oa, ["-a", &dst.to_string_lossy()]);
        let dup = format!("{pl}{pl}");
        assert!(set_bundle_id("<dict/>", "x").is_err() && set_bundle_id(&dup, "x").is_err());
        let w = dst.join("Contents/MacOS/.eon-venus-wrapped");
        let wr = dst.join("Contents/MacOS/eon-venus");
        let st = tmp.0.join("store/.eon-venus-wrapped");
        fs::create_dir_all(st.parent().unwrap()).unwrap();
        fs::write(&st, "").unwrap();
        let vl = tmp.0.join("var-link");
        std::os::unix::fs::symlink(tmp.0.join("copy"), &vl).unwrap();
        let via = vl.join("Eon.app/Contents/MacOS/.eon-venus-wrapped");
        let chk = |exe: Option<&PathBuf>, id: Option<&str>, peers: &[u32], reg: bool| {
            let aid = mac::AppIdentity {
                bundle_id: id.map(str::to_owned),
                name: Some("Eon".into()),
                executable: exe.cloned(),
                peers: peers.to_vec(),
                regular_dock_app: reg,
            };
            check_bundled_venus(&aid, &dst, bid, 200)
        };
        assert_eq!(chk(Some(&w), Some(bid), &[200], true), VenusCheck::Matched);
        assert_eq!(
            chk(Some(&via), Some(bid), &[200], true),
            VenusCheck::Matched
        );
        for (exe, id, peers, reg, fatal) in [
            (Some(&st), Some(bid), &[200][..], true, true),
            (Some(&wr), Some(bid), &[200][..], true, true),
            (Some(&w), Some(bid), &[200][..], false, true),
            (None, Some(bid), &[200][..], true, false),
            (Some(&w), Some("com.yazelix.eon"), &[200][..], true, false),
            (Some(&w), Some(bid), &[199, 200][..], true, false),
            (Some(&w), Some(bid), &[][..], true, false),
        ] {
            let r = chk(exe, id, peers, reg);
            assert!(matches!(r, VenusCheck::Fatal(_)) == fatal && r != VenusCheck::Matched);
        }
        syml("/nonexistent/broken", c.join("Resources/broken"));
        let bad = tmp.0.join("bad/Eon.app");
        assert!(isolated_app_copy(&src, &bad, "x", &s.eon(&[]), &pf).is_err());
        (s.runtime_owned, s.app) = (true, true);
        let mut log = Log::new(File::create(tmp.0.join("log")).unwrap());
        let rt = s.runtime.display().to_string();
        let pids = |ps: Vec<Process>| ps.into_iter().map(|p| p.pid).collect::<Vec<_>>();
        let s1 = |p: u32| Some(u64::from(p) * 10);
        let s2 = |p: u32| Some(if p == 100 { 9999 } else { u64::from(p) * 10 });
        let sup = "501 100 1 /x/.eon-wrapped";
        let orb = format!("501 300 1 /x/eon-orbit serve {rt}/t");
        let p1 = parse_processes(
            &format!("{sup}\n501 200 100 /a/eon-venus {rt}/s\n{orb}\n"),
            "501",
        );
        assert_eq!(pids(s.own_with(&p1, &mut log, s1)), [100, 200, 300]);
        assert!(s.app_supervisor == Some((100, 1000)) && s.supervisor_alive().is_ok());
        let p2 = parse_processes(&format!("{sup}\n{orb}\n"), "501");
        assert_eq!(pids(s.own_with(&p2, &mut log, s1)), [100, 300]);
        let p3 = parse_processes(&format!("{sup}\n501 201 100 /a/eon-venus {rt}/s\n"), "501");
        assert_eq!(pids(s.own_with(&p3, &mut log, s2)), [201]);
        assert!(s.app_supervisor == Some((100, 1000)));
        assert!(s.live_survivors(p3, s2).iter().all(|p| p.pid != 100));
        let mut ch = Command::new(dst.join("Contents/Resources/bin/eon"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut buf = [0u8; 6];
        ch.stdout.take().unwrap().read_exact(&mut buf).unwrap();
        let (left, tag) = (s.clean(&mut log), format!("{} ", ch.id()));
        assert!(&buf == b"ready\n" && left.iter().any(|l| l.starts_with(&tag)));
        assert!(!ch.wait().unwrap().success());
    }
}
