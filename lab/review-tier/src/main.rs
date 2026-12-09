//! Review tier classifier for slices landing on `edge`.
//!
//! `review-tier classify <edge> <candidate>` decides how much review a
//! candidate commit needs (high, medium or low) from the paths and lines it
//! changes since its merge base with `edge`. The classifier that judges is
//! the one committed on the landing target: the tool refuses to run unless
//! its own source matches `<edge>:lab/review-tier`; run it from that edge
//! commit's checkout with `nix develop -c cargo run -q --manifest-path
//! lab/Cargo.toml -p review-tier -- classify …`. REVIEW.md says what each
//! tier requires, and docs/AGENT-RULES.md "Proof and Review" binds it.
//!
//! After the review tier output, `classify` adds reasons for each path's
//! Darwin level and ends with `darwin: <level> (<legs>)`. The legs are
//! empty for `none`, `workspace-tests` for `ci` and `proof`, and include
//! `build` when a changed path matches a build rule. `rules` lists both
//! sets of policy. Lowering a Darwin level needs Lucca's recorded approval.
//!
//! `review-tier record render <input.toml>` and `record check <bead>
//! [<revision>]` write and verify the close record the lead stores on each
//! landed bead; `record` documents the format.
//!
//! `review-tier proof-check <bead> <candidate> <proof.md> <classify-output>`
//! lints a proof record before review, reading the word lists that
//! `EON_PRIVATE_WORDS_FILE` and `EON_FLEET_WORDS_FILE` name; `proof` documents it.
//!
//! Exit codes: 0 success; 1 when `eval check` finds a failing case, `record
//! check` a missing, invalid or mismatched record, or `proof-check` a finding;
//! 2 for a usage, git, parse, provenance or word-list error, with `error: …`
//! on stderr and nothing on stdout.
//! Callers treat 2 as High.
#![warn(unused_crate_dependencies)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

mod classify;
mod eval;
mod git;
mod proof;
mod record;
mod rules;

use classify::Verdict;
use git::Git;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(crate) fn is_lower_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// This crate's path in the repository, which `classify` requires to match
/// the edge commit.
const SOURCE: &str = "lab/review-tier";

const USAGE: &str = "usage: review-tier classify <edge> <candidate> | rules | eval check \
                     | eval prepare [--export-diff] <case-id> <dir> | eval score <case-id> <report-file> \
                     | record render <input.toml> | record check <bead> [<revision>] \
                     | proof-check <bead> <candidate> <proof.md> <classify-output> \
                     (word lists: EON_PRIVATE_WORDS_FILE, EON_FLEET_WORDS_FILE)";

fn main() -> ExitCode {
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string())
        .collect()
    {
        Ok(args) => args,
        Err(_) => return fail("arguments must be UTF-8".into()),
    };
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => fail(error),
    }
}

fn fail(error: Box<dyn std::error::Error>) -> ExitCode {
    eprintln!("error: {error}");
    ExitCode::from(2)
}

/// Runs one command; `Ok(false)` means `eval check` found a failing case or
/// `record check` or `proof-check` a bad record.
fn run(args: &[String]) -> Result<bool> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = match args.as_slice() {
        ["classify", edge, candidate] => {
            git::check_revision(edge)?;
            git::check_revision(candidate)?;
            classify(&Git::current()?, edge, candidate)?
        }
        ["rules"] => format!("{}\n{}", rules::render(), rules::render_darwin()),
        ["eval", "check"] => return eval::check(&Git::current()?),
        ["eval", "prepare", id, dir] => eval::prepare(&Git::current()?, id, Path::new(dir), false)?,
        ["eval", "prepare", "--export-diff", id, dir] => {
            eval::prepare(&Git::current()?, id, Path::new(dir), true)?
        }
        ["eval", "score", id, report] => {
            format!(
                "{}\n",
                eval::score(&Git::current()?, id, Path::new(report))?
            )
        }
        ["record", "render", input] => {
            format!("{}\n", record::render(&Git::current()?, Path::new(input))?)
        }
        ["record", "check", bead] => return record_check(bead, "HEAD"),
        ["record", "check", bead, revision] => return record_check(bead, revision),
        ["proof-check", bead, candidate, proof, classify] => {
            git::check_revision(bead)?;
            git::check_revision(candidate)?;
            let git = Git::current()?;
            let files = [proof.as_ref(), classify.as_ref()];
            return report(proof::check(&git, bead, candidate, files)?);
        }
        _ => return Err(USAGE.into()),
    };
    print!("{output}");
    Ok(true)
}

fn record_check(bead: &str, revision: &str) -> Result<bool> {
    git::check_revision(bead)?;
    git::check_revision(revision)?;
    report(record::check(&Git::current()?, bead, revision)?)
}

/// Prints a check's summary, or each finding; `false` when there are findings.
fn report(outcome: std::result::Result<String, Vec<String>>) -> Result<bool> {
    match &outcome {
        Ok(summary) => println!("{summary}"),
        Err(findings) => findings.iter().for_each(|f| println!("finding: {f}")),
    }
    Ok(outcome.is_ok())
}

fn classify(git: &Git, edge: &str, candidate: &str) -> Result<String> {
    let edge = git.commit(edge)?;
    let candidate = git.commit(candidate)?;
    check_provenance(git, &edge)?;
    let classifier = git.rev_parse(&format!("{edge}:{SOURCE}"))?;
    let base = git.merge_base(&edge, &candidate)?;
    let base_tree = git.tree(&base)?;
    let candidate_tree = git.tree(&candidate)?;
    let verdicts = classify_trees(git, &base_tree, &candidate_tree)?;
    Ok(format!(
        "tier: {}\nclassifier: edge {edge} review-tier tree {classifier}\n\
         base: {base} tree {base_tree}\ncandidate: {candidate} tree {candidate_tree}\n{}{}",
        classify::slice_tier(&verdicts),
        classify::render(&verdicts),
        classify::render_darwin(&verdicts),
    ))
}

/// Requires this binary's source directory to be the repository's
/// `lab/review-tier` with no difference from `edge`.
fn check_provenance(git: &Git, edge: &str) -> Result<()> {
    check_source_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?,
        &git.root().canonicalize()?,
    )?;
    git.require_clean(edge, SOURCE)
}

/// Fails unless `source`, relative to the repository `root`, is `SOURCE`.
fn check_source_dir(source: &Path, root: &Path) -> Result<()> {
    if source.strip_prefix(root).ok() != Some(Path::new(SOURCE)) {
        return Err(format!(
            "classifier source {} is not {SOURCE} in {}",
            source.display(),
            root.display()
        )
        .into());
    }
    Ok(())
}

/// Classifies the diff between two trees; shared by `classify` and the eval.
fn classify_trees(git: &Git, base_tree: &str, candidate_tree: &str) -> Result<Vec<Verdict>> {
    let mut changes = classify::parse_raw(&git.raw_diff(base_tree, candidate_tree)?)?;
    let rust: Vec<_> = changes
        .iter()
        .map(|change| change.path.as_str())
        .filter(|path| path.ends_with(".rs"))
        .collect();
    if !rust.is_empty() {
        let mut macos = git.macos_sources(base_tree, &rust)?;
        macos.extend(git.macos_sources(candidate_tree, &rust)?);
        for change in &mut changes {
            change.macos_cfg = macos.contains(&change.path);
        }
    }
    let source: Vec<&str> = changes
        .iter()
        .filter(|change| classify::needs_lines(change))
        .map(|change| change.path.as_str())
        .collect();
    let lines = if source.is_empty() {
        BTreeMap::new()
    } else {
        classify::parse_line_diff(&git.line_diff(base_tree, candidate_tree, &source)?, &source)?
    };
    classify::classify(&changes, &lines, |path| {
        Ok(git.names(base_tree, path)? || git.names(candidate_tree, path)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_args(args: &[&str]) -> Result<bool> {
        run(&args
            .iter()
            .map(|arg| String::from(*arg))
            .collect::<Vec<_>>())
    }

    #[test]
    fn usage_and_option_like_arguments_are_errors() {
        assert!(run_args(&[]).is_err());
        assert!(run_args(&["classify", "edge"]).is_err());
        assert!(run_args(&["eval", "unknown"]).is_err());
        assert!(run_args(&["eval", "prepare", "--diff", "R01", "x"]).is_err());
        let error = run_args(&["eval", "prepare", "--export-diff", "R999", "x"]).unwrap_err();
        assert_ne!(error.to_string(), USAGE);
        let error = run_args(&["classify", "--output=/tmp/x", "HEAD"]).unwrap_err();
        assert!(error.to_string().contains("invalid revision"));
        let error = run_args(&["classify", "HEAD", "-n"]).unwrap_err();
        assert!(error.to_string().contains("invalid revision"));
    }

    #[test]
    fn classifier_source_must_be_its_path_under_the_toplevel() {
        let root = Path::new("/repo");
        assert!(check_source_dir(Path::new("/repo/lab/review-tier"), root).is_ok());
        for source in [
            "/other/lab/review-tier",
            "/repo/eon/tools/review-tier",
            "/repo/lab/review-tier/src",
            "/repo/eon/tools/archive-notices",
            "/repo",
        ] {
            let error = check_source_dir(Path::new(source), root).unwrap_err();
            assert!(error.to_string().contains("is not lab/review-tier"));
        }
    }
}
