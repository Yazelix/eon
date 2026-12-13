//! `proof-helper seat`: one short-lived virtual keyboard, pointer, input
//! method or clipboard client on the installed harness's private Sway.
use crate::{frames::seat, launcher::OutputSize, suite::interrupt};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;

const LIMIT: Duration = Duration::from_secs(10);
const BUTTON_LEFT: u32 = 0x110;
/// Consecutive evdev codes, from the first character of each row.
const ROWS: [(u32, &str); 4] = [
    (2, "1234567890-="),
    (16, "qwertyuiop[]"),
    (30, "asdfghjkl;'`"),
    (43, "\\zxcvbnm,./"),
];
const NAMED: [(&str, u32); 11] = [
    ("Escape", 1),
    ("BackSpace", 14),
    ("Tab", 15),
    ("Return", 28),
    ("space", 57),
    ("F6", 64),
    ("Up", 103),
    ("Left", 105),
    ("Right", 106),
    ("Down", 108),
    ("XF86Paste", 183),
];
const MODIFIERS: [(&str, u32); 4] = [("shift", 1), ("ctrl", 4), ("alt", 8), ("super", 64)];

pub(super) fn run(args: &[String]) -> Result<i32> {
    let in_bwrap = fs::read_to_string("/proc/1/comm").is_ok_and(|comm| comm.trim() == "bwrap");
    if !in_bwrap || std::env::var_os("EON_BENCH_PANE").is_none() {
        return Err("proof-helper seat requires the private installed harness".into());
    }
    interrupt::install()?;
    let (own, nested) = split(args);
    match own {
        [verb, chords @ ..] if verb == "key" => key(chords, &nested),
        [verb, steps @ ..] if verb == "pointer" => pointer(steps, &nested),
        [verb, preedit, commit] if verb == "ime" => ime(preedit, commit, &nested),
        [verb, mime, file, sends] if verb == "serve" => serve(mime, file, sends, &nested),
        [verb, rest @ ..] if verb == "clip-read" && nested.is_empty() => clip_read(rest),
        _ => Err(super::USAGE.into()),
    }
}

/// Splits `ARGS [-- VERB...]...` into the verb's own arguments and the
/// proof-helper verbs to run while its input is held.
fn split(args: &[String]) -> (&[String], Vec<&[String]>) {
    let mut parts = args.split(|arg| arg == "--");
    (parts.next().unwrap_or_default(), parts.collect())
}

/// Runs each nested verb in turn; the first nonzero code or error ends the chain.
fn chain(nested: &[&[String]]) -> Result<i32> {
    for verb in nested {
        let code = super::run(verb)?;
        if code != 0 {
            return Ok(code);
        }
    }
    Ok(0)
}

fn socket() -> Result<PathBuf> {
    let var = |name| std::env::var_os(name).ok_or(format!("missing {name}"));
    Ok(PathBuf::from(var("XDG_RUNTIME_DIR")?).join(var("WAYLAND_DISPLAY")?))
}

/// A chord such as `ctrl+shift+v`: its depressed modifier mask, and its
/// evdev key unless the chord is modifiers alone.
fn chord(text: &str) -> Result<(u32, Option<u32>)> {
    let (mut mask, mut key) = (0, None);
    for part in text.split('+') {
        if let Some((_, bit)) = MODIFIERS.iter().find(|(name, _)| *name == part) {
            mask |= bit;
        } else if key.is_none() {
            key = Some(code(part).ok_or_else(|| format!("unknown key {part:?} in {text:?}"))?);
        } else {
            return Err(format!("chord {text:?} names two keys"));
        }
    }
    Ok((mask, key))
}

fn code(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return ROWS
            .iter()
            .find_map(|(first, row)| row.find(c).map(|i| first + i as u32));
    }
    NAMED
        .iter()
        .find(|(named, _)| *named == name)
        .map(|(_, code)| *code)
}

fn key(chords: &[String], nested: &[&[String]]) -> Result<i32> {
    let chords = chords
        .iter()
        .map(|c| chord(c))
        .collect::<Result<Vec<_>>>()?;
    let (last, taps) = chords.split_last().ok_or("seat key needs a chord")?;
    let mut keyboard = seat::Keyboard::new(&socket()?)?;
    for &chord in taps {
        press(&keyboard, chord, true)?;
        press(&keyboard, chord, false)?;
    }
    press(&keyboard, *last, true)?;
    keyboard.roundtrip()?;
    let code = chain(nested);
    press(&keyboard, *last, false)?;
    keyboard.roundtrip()?;
    code
}

/// Presses `key` with `mask` held, or releases both.
fn press(keyboard: &seat::Keyboard, (mask, key): (u32, Option<u32>), down: bool) -> Result<()> {
    if down {
        keyboard.modifiers(mask)?;
    }
    if let Some(key) = key {
        keyboard.key(key, down)?;
    }
    if !down {
        keyboard.modifiers(0)?;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Move(u32, u32),
    Button(bool),
    Click,
    Scroll,
}

fn step(token: &str) -> Result<Step> {
    let bad = || format!("unknown pointer step {token:?}");
    Ok(match token {
        "down" => Step::Button(true),
        "up" => Step::Button(false),
        "click" => Step::Click,
        "scroll" => Step::Scroll,
        _ => {
            let (x, y) = token.split_once(',').ok_or_else(bad)?;
            let (x, y) = (x.parse().map_err(|_| bad())?, y.parse().map_err(|_| bad())?);
            if u64::from(x) >= OutputSize::DEFAULT.width
                || u64::from(y) >= OutputSize::DEFAULT.height
            {
                return Err(bad());
            }
            Step::Move(x, y)
        }
    })
}

fn pointer(steps: &[String], nested: &[&[String]]) -> Result<i32> {
    let steps = steps.iter().map(|s| step(s)).collect::<Result<Vec<_>>>()?;
    let extent = (
        OutputSize::DEFAULT.width as u32,
        OutputSize::DEFAULT.height as u32,
    );
    let mut pointer = seat::Pointer::new(&socket()?)?;
    let mut held = false;
    for step in steps {
        match step {
            Step::Move(x, y) => pointer.move_to(x, y, extent)?,
            Step::Button(down) => {
                pointer.button(BUTTON_LEFT, down)?;
                held = down;
            }
            Step::Click => {
                pointer.button(BUTTON_LEFT, true)?;
                pointer.button(BUTTON_LEFT, false)?;
            }
            Step::Scroll => pointer.scroll(false)?,
        }
    }
    pointer.roundtrip()?;
    let code = chain(nested);
    if held {
        pointer.button(BUTTON_LEFT, false)?;
        pointer.roundtrip()?;
    }
    code
}

fn ime(preedit: &str, commit: &str, nested: &[&[String]]) -> Result<i32> {
    let mut echo = seat::Echo::new(&socket()?)?;
    if !echo.wait_active(Instant::now() + LIMIT)? {
        eprintln!(
            "seat ime: no text input activated within {}s",
            LIMIT.as_secs()
        );
        return Ok(124);
    }
    if !preedit.is_empty() {
        echo.preedit(preedit)?;
    }
    let code = chain(nested);
    echo.text("", commit)?;
    code
}

fn serve(mime: &str, file: &str, sends: &str, nested: &[&[String]]) -> Result<i32> {
    let sends = sends
        .parse()
        .map_err(|_| format!("SENDS {sends:?} is not a count"))?;
    let bytes = fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let mut clipboard = seat::Clipboard::new(&socket()?)?;
    clipboard.set(mime, &bytes)?;
    // The nested verbs run beside a pump, so requests are answered meanwhile.
    std::thread::scope(move |scope| {
        let nested = scope.spawn(move || chain(nested));
        while !nested.is_finished() {
            if let Err(e) = clipboard.pump(Duration::from_millis(100)) {
                drop(clipboard);
                return Err(e);
            }
        }
        let code = nested.join().map_err(|_| "a nested verb panicked")??;
        if code != 0 {
            return Ok(code);
        }
        let answered = clipboard.answered(sends, Instant::now() + LIMIT)?;
        println!("sends={} short={}", clipboard.sends(), clipboard.short());
        Ok(match (answered, clipboard.short()) {
            (false, _) => 124,
            (true, 0) => 0,
            (true, _) => 1,
        })
    })
}

fn clip_read(args: &[String]) -> Result<i32> {
    let (primary, args) = match args {
        [flag, rest @ ..] if flag == "--primary" => (true, rest),
        _ => (false, args),
    };
    let (out, needle) = match args {
        [out] => (out, ""),
        [out, needle] => (out, needle.as_str()),
        _ => return Err(super::USAGE.into()),
    };
    let mut clipboard = seat::Clipboard::new(&socket()?)?;
    let deadline = Instant::now() + LIMIT;
    let found = clipboard.read(primary, deadline, |text| {
        String::from_utf8_lossy(text).contains(needle)
    })?;
    let Some(text) = found else {
        eprintln!(
            "seat clip-read: no selection containing {needle:?} within {}s",
            LIMIT.as_secs()
        );
        return Ok(124);
    };
    fs::write(out, text).map_err(|e| format!("{out}: {e}"))?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_map_to_mask_and_evdev_code() {
        // Each row's first and last character catches an off-by-one base.
        for (text, want) in [
            ("1", (0, Some(2))),
            ("=", (0, Some(13))),
            ("q", (0, Some(16))),
            ("]", (0, Some(27))),
            ("a", (0, Some(30))),
            ("`", (0, Some(41))),
            ("\\", (0, Some(43))),
            ("/", (0, Some(53))),
            ("ctrl+shift+v", (5, Some(47))),
            ("alt+/", (8, Some(53))),
            ("super+Return", (64, Some(28))),
            ("F6", (0, Some(64))),
            ("XF86Paste", (0, Some(183))),
            ("ctrl", (4, None)),
        ] {
            assert_eq!(chord(text), Ok(want), "{text}");
        }
        for bad in ["", "hyper+a", "ctrl+a+b", "Enter", "A"] {
            assert!(chord(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn pointer_steps_parse_and_stay_on_the_output() {
        assert_eq!(step("0,799"), Ok(Step::Move(0, 799)));
        assert_eq!(step("down"), Ok(Step::Button(true)));
        assert_eq!(step("click"), Ok(Step::Click));
        for bad in ["1280,0", "0,800", "1,", "x,1", "drag"] {
            assert!(step(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn nested_verbs_split_at_each_marker() {
        let args: Vec<String> = [
            "key",
            "x",
            "--",
            "wait-pane",
            "w",
            "p",
            "x",
            "--",
            "seat",
            "key",
            "y",
        ]
        .map(String::from)
        .into();
        let (own, nested) = split(&args);
        assert_eq!(own, &args[..2]);
        assert_eq!(nested, [&args[3..7], &args[8..]]);
    }
}
