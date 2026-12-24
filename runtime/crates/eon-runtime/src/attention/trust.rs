//! Startup folder-trust and `--add-dir` dialog detection over ORB-C17 visible
//! text (EON-C31). Recognizes only the four approved dialogs while no OSC 7501
//! record exists; zero heap allocations, bounded to the last 25 content lines.

use orbit_protocol::management::{ProgramKind, ProgramRecord, ProgramState};

const MAX_DIALOG_SPAN: usize = 24;
const MAX_CHOICE_ABOVE_FOOTER: usize = 3;
/// The line Claude Code adds under the `--add-dir` footer when a short pane cuts the header.
const CUT_ADD_DIR: &str = "Adding: /";
const ADD_DIR: TrustPrompt = TrustPrompt {
    app: "claude-code",
    title: "Adding a new directory",
    message: "Confirm directory access",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TrustPrompt {
    pub app: &'static str,
    pub title: &'static str,
    pub message: &'static str,
}

impl TrustPrompt {
    pub(super) fn into_record(self) -> ProgramRecord {
        ProgramRecord {
            id: String::new(),
            state: ProgramState::Blocked,
            kind: Some(ProgramKind::Permission),
            progress: None,
            app: self.app.into(),
            title: self.title.into(),
            message: self.message.into(),
            updated: 0,
            created: 0,
            changed: 0,
            previous: None,
            updated_age_ms: 0,
            changed_age_ms: 0,
        }
    }
}

struct Rule {
    header: &'static str,
    choices: [&'static str; 2],
    footer: (&'static str, &'static str),
    prompt: TrustPrompt,
}

/// The first two rules are the `--add-dir` dialog, the only one with `CUT_ADD_DIR`.
const RULES: [Rule; 5] = [
    Rule {
        header: "Adding a new directory:",
        choices: ["Yes, add it", "No, exit"],
        footer: ("Enter to confirm", "Esc to cancel"),
        prompt: ADD_DIR,
    },
    Rule {
        header: "Adding a new directory:",
        choices: ["Yes, add it", "No, start without it"],
        footer: ("enter to confirm", "esc to exit"),
        prompt: ADD_DIR,
    },
    Rule {
        header: "Quick safety check:",
        choices: ["Yes, I trust this folder", "No, exit"],
        footer: ("Enter to confirm", "Esc to cancel"),
        prompt: TrustPrompt {
            app: "claude-code",
            title: "Trust this folder?",
            message: "Confirm folder trust",
        },
    },
    Rule {
        header: "Trust this folder? Codex",
        choices: ["Trust and continue", "Back to Agent Command Center"],
        footer: ("enter continue", "esc back"),
        prompt: TrustPrompt {
            app: "codex",
            title: "Trust this folder?",
            message: "Confirm folder trust",
        },
    },
    Rule {
        header: "Do you trust the contents of this project?",
        choices: ["Yes, I trust this folder", "No, exit"],
        footer: ("↑/↓ Navigate", "enter Confirm"),
        prompt: TrustPrompt {
            app: "antigravity",
            title: "Trust this folder?",
            message: "Confirm folder trust",
        },
    },
];

fn clean_line(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    (!trimmed.chars().all(|c| c.is_whitespace() || c == '─')).then_some(trimmed)
}

fn clean_choice(line: &str) -> &str {
    let rest = line
        .strip_prefix(['❯', '›', '>'])
        .map_or(line, str::trim_start);
    rest.strip_prefix("1.")
        .or_else(|| rest.strip_prefix("2."))
        .map_or(rest, str::trim_start)
}

pub(super) fn detect(visible_text: &str) -> Option<TrustPrompt> {
    let screen = visible_text.trim_end();
    let (rest, last) = screen.rsplit_once('\n').unwrap_or_default();
    let cut = last.trim_start().starts_with(CUT_ADD_DIR);
    let body = if cut { rest } else { screen };
    let mut lines = [""; MAX_DIALOG_SPAN + 1];
    let content = body.lines().rev().filter_map(clean_line);
    for (slot, line) in lines.iter_mut().zip(content) {
        *slot = line;
    }
    let [footer, above @ ..] = &lines;
    let choices = &above[..MAX_CHOICE_ABOVE_FOOTER];
    let shown = |text: &str| choices.iter().any(|line| clean_choice(line) == text);
    let rules = if cut { &RULES[..2] } else { &RULES[..] };
    let rule = rules.iter().find(|rule| {
        footer.starts_with(rule.footer.0)
            && footer.ends_with(rule.footer.1)
            && rule.choices.into_iter().all(shown)
            && if cut {
                // Directly above the folder line: no blank or border row between them.
                body.trim_end_matches(' ').ends_with(footer)
            } else {
                above[2..].iter().any(|line| line.starts_with(rule.header))
            }
    })?;
    Some(rule.prompt)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::attention) const CLAUDE_ADD_DIR: &str =
        include_str!("trust/fixtures/claude-add-dir.txt");
    pub(in crate::attention) const CLAUDE_FOLDER_TRUST: &str =
        include_str!("trust/fixtures/claude-folder-trust.txt");
    pub(in crate::attention) const CODEX_FOLDER_TRUST: &str =
        include_str!("trust/fixtures/codex-folder-trust.txt");
    pub(in crate::attention) const AGY_FOLDER_TRUST: &str =
        include_str!("trust/fixtures/agy-folder-trust.txt");
    pub(in crate::attention) const HX_NEGATIVE: &str =
        include_str!("trust/fixtures/hx-claude-folder-trust.txt");
    pub(in crate::attention) const LESS_NEGATIVE: &str =
        include_str!("trust/fixtures/less-claude-add-dir.txt");
    const ADD_DIR_CURRENT: &str = include_str!("trust/fixtures/claude-add-dir-current.txt");
    const ADD_DIR_80X12: &str = include_str!("trust/fixtures/claude-add-dir-80x12.txt");
    const ADD_DIR_80X9: &str = include_str!("trust/fixtures/claude-add-dir-80x9.txt");
    const HX_SHORT: &str = include_str!("trust/fixtures/hx-claude-add-dir-80x12.txt");
    const LESS_SHORT: &str = include_str!("trust/fixtures/less-claude-add-dir-80x12.txt");

    #[test]
    fn recorded_agent_trust_dialogs_match_and_negatives_reject() {
        for (text, app, title) in [
            (CLAUDE_ADD_DIR, "claude-code", "Adding a new directory"),
            (ADD_DIR_CURRENT, "claude-code", "Adding a new directory"),
            (CLAUDE_FOLDER_TRUST, "claude-code", "Trust this folder?"),
            (CODEX_FOLDER_TRUST, "codex", "Trust this folder?"),
            (AGY_FOLDER_TRUST, "antigravity", "Trust this folder?"),
        ] {
            let prompt = detect(text).expect("recorded trust dialog must match");
            assert_eq!((prompt.app, prompt.title), (app, title));
        }

        for (name, text) in [
            ("recorded hx", HX_NEGATIVE.to_owned()),
            ("recorded less", LESS_NEGATIVE.to_owned()),
            ("short hx", HX_SHORT.to_owned()),
            ("short less", LESS_SHORT.to_owned()),
            ("80x9, one choice", ADD_DIR_80X9.to_owned()),
            ("folder line in a log", "Copying: /srv/a\nAdding: /srv/data\n".into()),
            ("folder line under another dialog", format!("{CLAUDE_FOLDER_TRUST} Adding: /srv/data\n")),
            ("prose", "Adding a new directory: click Yes, add it or No, exit.\n".into()),
            ("rust source", "let h = \"Quick safety check:\";\nlet a = \"Yes, I trust this folder\";\nlet b = \"No, exit\";\nlet f = \"Enter to confirm · Esc to cancel\";\n".into()),
            ("trailing line", format!("{CLAUDE_FOLDER_TRUST}\n$ ls\n")),
            ("no choices", "Quick safety check:\nEnter to confirm · Esc to cancel\n".into()),
            ("prompt", "user@host:~/repo$ \n".into()),
            ("empty", String::new()),
        ] {
            assert_eq!(detect(&text), None, "false positive on {name}");
        }
    }

    /// A pane recorded from Claude Code 2.1.354, and look-alikes that are each one edit away.
    #[test]
    fn a_short_pane_matches_by_the_folder_line_under_the_footer() {
        assert_eq!(detect(ADD_DIR_80X12), Some(ADD_DIR));
        let old = ADD_DIR_80X12.replace("start without it", "exit");
        let old = old.replace("enter to confirm", "Enter to confirm");
        let old = old.replace("esc to exit", "Esc to cancel");
        assert_eq!(detect(&old), Some(ADD_DIR), "2.1.333 wording");
        let folder = "Adding: /tmp/cap/extra\n";
        for (from, to) in [
            (folder, ""),
            (folder, "Adding: /tmp/cap/extra\n$ \n"),
            (folder, "Adding: /tmp/cap/extra\n────\n"),
            (folder, "Adding: relative/path\n"),
            (" Adding:", "> Adding:"),
            (" Adding:", "+ Adding:"),
            (" Adding:", "────\n Adding:"),
            (" Adding:", "\n Adding:"),
            ("enter to confirm", "press enter"),
            ("esc to exit", "esc to cancel"),
            ("Yes, add it", "Yes, I accept"),
            ("No, start without it", "No, exit"),
        ] {
            let text = ADD_DIR_80X12.replace(from, to);
            assert_eq!(detect(&text), None, "false positive on {from:?} to {to:?}");
        }
    }

    #[test]
    fn scan_span_and_anchor_boundaries_hold() {
        assert!(detect(&format!("{CLAUDE_FOLDER_TRUST}\n{}\n\n", "─".repeat(200))).is_some());
        assert_eq!(detect(&format!("{CLAUDE_FOLDER_TRUST}\nstatus\n")), None);
        let c = "❯ No, exit\n  Yes, I trust this folder\n";
        let f = "Enter to confirm · Esc to cancel\n";
        let span = |n| format!("Quick safety check:\n{}{c}{f}", "x\n".repeat(n));
        assert!(detect(&span(21)).is_some() && detect(&span(22)).is_none());
        let gap = |n| format!("Quick safety check:\n{c}{}{f}", "n\n".repeat(n));
        assert!(detect(&gap(1)).is_some() && detect(&gap(2)).is_none());
        let between = c.replace("exit\n", "exit\nQuick safety check:\n");
        assert_eq!(detect(&format!("{between}{f}")), None);
        assert!(detect(&format!("{}{CODEX_FOLDER_TRUST}", "line\n".repeat(30))).is_some());
    }
}
