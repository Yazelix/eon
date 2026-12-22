//! Runtime's launch boundary with Venus: the `[bar]` settings it passes as Venus flags, the font
//! family rule both check, and the private new-window environment handoff for Venus's children.

use crate::v52::MAX_QUOTA_SCOPE_BYTES;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fmt::Write,
    os::unix::ffi::{OsStrExt, OsStringExt},
    process::Command,
};

/// The Eon Bar's fixed widget names; `google_quota:SCOPE:PERIOD` selectors are the rest.
pub const BAR_WIDGETS: [&str; 11] = [
    "codex_quota_5h",
    "codex_quota_7d",
    "claude_quota_5h",
    "claude_quota_7d",
    "claude_quota_scoped",
    "cpu",
    "ram",
    "disk",
    "gpu",
    "clock",
    "version",
];
/// Google quota selector periods and the minutes each covers.
pub const GOOGLE_QUOTA_PERIODS: [(&str, u32); 2] = [("5h", 300), ("7d", 10080)];

/// The scope and minutes of `google_quota:SCOPE:PERIOD`; commas and earlier colons are scope.
pub fn google_quota(name: &str) -> Option<(&str, u32)> {
    let (scope, period) = name.strip_prefix("google_quota:")?.rsplit_once(':')?;
    let (_, minutes) = GOOGLE_QUOTA_PERIODS
        .iter()
        .find(|(name, _)| *name == period)?;
    (!scope.is_empty()
        && scope.len() <= MAX_QUOTA_SCOPE_BYTES
        && !scope.chars().any(char::is_control))
    .then_some((scope, *minutes))
}

/// The chips with use levels, in flag order.
pub const CHIPS: [&str; 3] = ["ram", "cpu", "disk"];
/// The use level names, lowest first.
pub const LEVELS: [&str; 3] = ["notice", "warning", "critical"];
/// Use, in whole percent, from which a chip is yellow (notice), orange (warning) and red (critical).
pub type Levels = [u8; 3];

/// When the Eon Bar's RAM, CPU and disk chips colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarLoad {
    pub ram: Levels,
    pub cpu: Levels,
    pub disk: Levels,
    /// How many seconds of CPU use the average in the CPU chip's hover covers.
    pub cpu_average_seconds: u16,
    /// CPU temperatures in Celsius from which the CPU chip is orange and red.
    pub cpu_temperature_celsius: [u8; 2],
}

/// One chip's levels: the given ones, with omitted `defaults` moved to follow them (notice drops
/// to warning, critical rises to it, warning stays between); errors name the disordered pair.
pub fn levels(given: [Option<u8>; 3], defaults: Levels) -> Result<Levels, [&'static str; 2]> {
    let [notice, warning, critical] = given;
    let [mut low, mut middle, mut high]: Levels =
        std::array::from_fn(|level| given[level].unwrap_or(defaults[level]));
    if warning.is_none() {
        if notice.is_some() && critical.is_some() && low > high {
            return Err(["notice", "critical"]);
        }
        if notice.is_some() {
            middle = middle.max(low);
        }
        if critical.is_some() {
            middle = middle.min(high);
        }
    }
    if notice.is_none() {
        low = low.min(middle);
    }
    if critical.is_none() {
        high = high.max(middle);
    }
    if low > middle {
        return Err(["notice", "warning"]);
    }
    if middle > high {
        return Err(["warning", "critical"]);
    }
    Ok([low, middle, high])
}

/// Whether `name` is a font family: nonempty, trimmed, at most 128 UTF-8 bytes, without controls.
pub fn font_family(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.len() <= 128
        && !name.chars().any(char::is_control)
}

/// Every new-window handoff variable starts with this; no external child inherits one.
pub const NEW_WINDOW_PREFIX: &str = "EON_NEW_WINDOW_";
/// The Eon executable Venus runs for a new window.
pub const NEW_WINDOW_EXECUTABLE: &str = "EON_NEW_WINDOW_EXECUTABLE";
/// `1` when the handoff carries the launching environment.
pub const NEW_WINDOW_ENVIRONMENT: &str = "EON_NEW_WINDOW_ENVIRONMENT";
const NEW_WINDOW_VARIABLE: &str = "EON_NEW_WINDOW_ENV_";
/// Launch capture is private to one launch.
pub const LAUNCH_CAPTURE_PREFIX: &str = "EON_LAUNCH_";
// The routed generation, the delegated attach lifetime, and a process's Eon terminal and tab.
pub const ROUTE_MARKER: &str = "EON_ROUTED";
pub const DELEGATION_MARKER: &str = "EON_ATTACH_DELEGATED";
pub const TERMINAL_VARIABLE: &str = "EON_TERMINAL";
pub const TAB_VARIABLE: &str = "EON_TAB";
/// The directory whose DDS socket one window's Files Yazis and `ya` share.
pub const FILES_DDS_VARIABLE: &str = "EON_YAZI_DDS_DIR";
/// The route, delegation, terminal, tab and Files DDS markers, which never reach a new window.
pub const TERMINAL_MARKERS: [&str; 5] = [
    ROUTE_MARKER,
    DELEGATION_MARKER,
    TERMINAL_VARIABLE,
    TAB_VARIABLE,
    FILES_DDS_VARIABLE,
];

/// The handoff variable that carries the variable `name`: its bytes in lowercase hex.
pub fn new_window_variable(name: &OsStr) -> String {
    let mut variable = NEW_WINDOW_VARIABLE.to_owned();
    for byte in name.as_bytes() {
        write!(variable, "{byte:02x}").expect("writing to a String");
    }
    variable
}

/// The handoff is malformed, of an unknown version, or partial (version or variables alone).
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidHandoff;

/// The launching environment that the handoff in `environment` carries, without private launch
/// variables and terminal markers; none when `environment` holds no handoff.
pub fn new_window_environment(
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<Option<BTreeMap<OsString, OsString>>, InvalidHandoff> {
    let mut version = None;
    let mut baseline = BTreeMap::new();
    for (name, value) in environment {
        if name == NEW_WINDOW_ENVIRONMENT {
            if version.replace(value).is_some() {
                return Err(InvalidHandoff);
            }
        } else if let Some(hex) = name.as_bytes().strip_prefix(NEW_WINDOW_VARIABLE.as_bytes()) {
            if hex.is_empty() || !hex.len().is_multiple_of(2) {
                return Err(InvalidHandoff);
            }
            let nibble = |byte| match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                _ => None,
            };
            let bytes: Vec<u8> = hex
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[high, low]| Some(nibble(*high)? * 16 + nibble(*low)?))
                .collect::<Option<_>>()
                .ok_or(InvalidHandoff)?;
            if bytes.contains(&0)
                || bytes.contains(&b'=')
                || value.as_bytes().contains(&0)
                || baseline.insert(OsString::from_vec(bytes), value).is_some()
            {
                return Err(InvalidHandoff);
            }
        }
    }
    match version {
        None if baseline.is_empty() => Ok(None),
        Some(version) if version == "1" && !baseline.is_empty() => {
            baseline.retain(|name, _| {
                let name = name.as_bytes();
                !name.starts_with(NEW_WINDOW_PREFIX.as_bytes())
                    && !name.starts_with(LAUNCH_CAPTURE_PREFIX.as_bytes())
                    && !TERMINAL_MARKERS
                        .iter()
                        .any(|marker| marker.as_bytes() == name)
            });
            Ok(Some(baseline))
        }
        _ => Err(InvalidHandoff),
    }
}

/// Removes every variable starting with `prefix` that `command` would inherit or set.
pub fn remove_inherited<'a>(command: &'a mut Command, prefix: &str) -> &'a mut Command {
    let names: Vec<_> = std::env::vars_os()
        .map(|(name, _)| name)
        .chain(command.get_envs().map(|(name, _)| name.to_owned()))
        .filter(|name| name.as_bytes().starts_with(prefix.as_bytes()))
        .collect();
    names.into_iter().fold(command, Command::env_remove)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_levels_follow_the_given_ones_and_disorder_names_the_pair() {
        for (given, expected) in [
            ([None, Some(50), None], Ok([50, 50, 90])),
            ([None, Some(95), None], Ok([60, 95, 95])),
            ([Some(80), None, None], Ok([80, 80, 90])),
            ([Some(95), None, None], Ok([95, 95, 95])),
            ([None, None, Some(40)], Ok([40, 40, 40])),
            ([Some(50), None, Some(85)], Ok([50, 75, 85])),
            ([Some(80), None, Some(85)], Ok([80, 80, 85])),
            ([None, Some(50), Some(85)], Ok([50, 50, 85])),
            ([Some(1), None, Some(100)], Ok([1, 75, 100])),
            ([Some(76), Some(75), None], Err(["notice", "warning"])),
            ([None, Some(75), Some(74)], Err(["warning", "critical"])),
            ([Some(95), None, Some(90)], Err(["notice", "critical"])),
        ] {
            assert_eq!(levels(given, [60, 75, 90]), expected, "{given:?}");
        }
    }

    #[test]
    fn new_window_handoff_round_trips_retained_names_and_refuses_partial_or_unknown() {
        let encode = |pairs: &[(&[u8], &[u8])]| {
            let mut environment = vec![(NEW_WINDOW_ENVIRONMENT.into(), "1".into())];
            environment.extend(pairs.iter().map(|(name, value)| {
                let name = OsString::from_vec(name.to_vec());
                (
                    new_window_variable(&name).into(),
                    OsString::from_vec(value.to_vec()),
                )
            }));
            new_window_environment(environment)
        };
        let retained: [(&[u8], &[u8]); 3] = [
            (b"USER", b"original user"),
            (b"EMPTY", b""),
            (&[255], &[255]),
        ];
        let expected = retained.map(|(name, value)| {
            (
                OsString::from_vec(name.into()),
                OsString::from_vec(value.into()),
            )
        });
        // Private launch variables and terminal markers are dropped, whatever their encoding.
        let mut pairs: Vec<(&[u8], &[u8])> = TERMINAL_MARKERS
            .iter()
            .map(|name| (name.as_bytes(), &b"x"[..]))
            .collect();
        pairs.extend([
            (&b"EON_NEW_WINDOW_X"[..], &b"x"[..]),
            (b"EON_LAUNCH_FACTS", b"x"),
        ]);
        pairs.extend(retained);
        assert_eq!(encode(&pairs), Ok(Some(BTreeMap::from(expected))));
        assert_eq!(new_window_environment([]), Ok(None));
        for fields in [
            vec![(NEW_WINDOW_ENVIRONMENT, "1")],
            vec![(NEW_WINDOW_ENVIRONMENT, "2")],
            vec![("EON_NEW_WINDOW_ENV_55", "user")],
            vec![(NEW_WINDOW_ENVIRONMENT, "1"), ("EON_NEW_WINDOW_ENV_", "x")],
            vec![
                (NEW_WINDOW_ENVIRONMENT, "1"),
                ("EON_NEW_WINDOW_ENV_FF", "x"),
            ],
            vec![
                (NEW_WINDOW_ENVIRONMENT, "1"),
                ("EON_NEW_WINDOW_ENV_3d", "x"),
            ],
            vec![
                (NEW_WINDOW_ENVIRONMENT, "1"),
                ("EON_NEW_WINDOW_ENV_00", "x"),
            ],
        ] {
            let fields = fields.into_iter().map(|(k, v)| (k.into(), v.into()));
            assert_eq!(new_window_environment(fields), Err(InvalidHandoff));
        }
    }
}
