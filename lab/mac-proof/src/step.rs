//! Steps: each runs to its own deadline, writes its own log and ends with
//! one status; the summary renders them.

use serde_json::json;
use std::{
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// How long a killed child gets between TERM and KILL.
const GRACE: Duration = Duration::from_secs(10);
/// The most a command's captured stdout may hold: a memory bound only.
const MAX_OUTPUT: usize = 64 << 20;
pub const POLL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Pass,
    Fail,
    Timeout,
    /// A step it requires did not pass, the run's time limit had passed, or
    /// the step cannot run on this machine.
    Skipped,
    /// A dry run records the step without running it.
    Planned,
    /// Deliberately outside this platform's test scope, with no human check left.
    NotApplicable,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Pass => "pass",
            Status::Fail => "fail",
            Status::Timeout => "timeout",
            Status::Skipped => "skipped",
            Status::Planned => "planned",
            Status::NotApplicable => "not-applicable",
        }
    }

    fn accepted(self) -> bool {
        matches!(self, Self::Pass | Self::Planned | Self::NotApplicable)
    }
}

pub enum Failure {
    /// The deadline passed.
    Timeout,
    /// A command failed; its own output names the cause better than this.
    Command(String),
    /// A check of the tool's own failed; this message is the cause.
    Check(String),
    /// The step cannot run on this machine, so a person must check it.
    Unavailable(String),
    /// Explicitly excluded on this platform, with the exclusion checked.
    NotApplicable(String),
}

impl Failure {
    /// Why this failure happened, in a few words.
    pub fn message(&self) -> &str {
        match self {
            Self::Timeout => "timed out",
            Self::Command(message)
            | Self::Check(message)
            | Self::Unavailable(message)
            | Self::NotApplicable(message) => message,
        }
    }

    pub fn into_message(self) -> String {
        self.message().to_owned()
    }
}

pub type Outcome = Result<(), Failure>;

pub fn check(condition: bool, message: impl FnOnce() -> String) -> Outcome {
    if condition {
        Ok(())
    } else {
        Err(Failure::Check(message()))
    }
}

pub struct Log {
    file: File,
}

impl Log {
    pub fn new(file: File) -> Self {
        Log { file }
    }

    pub fn line(&mut self, text: &str) {
        let _ = writeln!(self.file, "{text}");
    }

    pub fn stdio(&self) -> io::Result<Stdio> {
        Ok(Stdio::from(self.file.try_clone()?))
    }

    /// Snapshots a Runner step's readable log without moving child write offsets.
    pub fn text(&self) -> io::Result<String> {
        let len = self
            .file
            .metadata()?
            .len()
            .try_into()
            .map_err(io::Error::other)?;
        let mut bytes = vec![0; len];
        self.file.read_exact_at(&mut bytes, 0)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Runs `command` with no stdin, as the leader of its own process group, until
/// it exits or `deadline` passes, with its output in `log`; either way its group
/// is stopped (eon-process). With `capture`, stdout is returned and also logged.
pub fn execute(
    log: &mut Log,
    command: &mut Command,
    deadline: Instant,
    capture: bool,
) -> Result<(ExitStatus, Vec<u8>), Failure> {
    execute_filtered(log, command, deadline, capture, Ok)
}

/// Filters captured stdout before either returning or logging it.
pub fn execute_filtered(
    log: &mut Log,
    command: &mut Command,
    deadline: Instant,
    capture: bool,
    filter: impl FnOnce(Vec<u8>) -> Result<Vec<u8>, Failure>,
) -> Result<(ExitStatus, Vec<u8>), Failure> {
    execute_output(
        log,
        command,
        deadline,
        capture,
        Some(GRACE),
        |log, stdout| {
            let stdout = filter(stdout)?;
            log.line(&String::from_utf8_lossy(&stdout));
            Ok(stdout)
        },
    )
}

/// Like `succeed` with capture, for a command that only reads and may be
/// killed outright: at `deadline` its process group gets KILL with no grace
/// after TERM, so the call ends about then. With `logged`, stdout is also
/// logged.
pub fn probe(
    log: &mut Log,
    command: &mut Command,
    deadline: Instant,
    logged: bool,
) -> Result<Vec<u8>, Failure> {
    let ran = execute_output(log, command, deadline, true, None, |log, stdout| {
        if logged {
            log.line(&String::from_utf8_lossy(&stdout));
        }
        Ok(stdout)
    })?;
    success(command, ran)
}

/// Like `succeed` with capture, but stdout stays out of the log.
pub fn capture_stdout(
    log: &mut Log,
    command: &mut Command,
    deadline: Instant,
) -> Result<Vec<u8>, Failure> {
    let ran = execute_output(log, command, deadline, true, Some(GRACE), |_, out| Ok(out))?;
    success(command, ran)
}

fn execute_output(
    log: &mut Log,
    command: &mut Command,
    deadline: Instant,
    capture: bool,
    grace: Option<Duration>,
    filter: impl FnOnce(&mut Log, Vec<u8>) -> Result<Vec<u8>, Failure>,
) -> Result<(ExitStatus, Vec<u8>), Failure> {
    log.line(&format!("$ {command:?}"));
    let stdio = (|| {
        command.stdin(Stdio::null()).stderr(log.stdio()?);
        command.stdout(if capture {
            Stdio::piped()
        } else {
            log.stdio()?
        });
        io::Result::Ok(())
    })();
    stdio.map_err(|error| Failure::Command(format!("cannot start: {error}")))?;
    let limits = eon_process::Limits {
        deadline: Some(deadline),
        grace,
        ..eon_process::Limits::new(Duration::ZERO, MAX_OUTPUT)
    };
    let output = eon_process::run(command, &limits).map_err(|error| match error {
        eon_process::Error::Timeout => {
            log.line("mac-proof: deadline passed; stopping it");
            Failure::Timeout
        }
        eon_process::Error::Spawn(error) => Failure::Command(format!("cannot start: {error}")),
        eon_process::Error::TooLarge => Failure::Command(format!("output over {MAX_OUTPUT} bytes")),
        error => Failure::Command(format!("{error:?}")),
    })?;
    let stdout = match capture {
        true => filter(log, output.stdout)?,
        false => Vec::new(),
    };
    Ok((output.status, stdout))
}

/// Like `execute`, but a nonzero exit fails the step.
pub fn succeed(
    log: &mut Log,
    command: &mut Command,
    deadline: Instant,
    capture: bool,
) -> Result<Vec<u8>, Failure> {
    let ran = execute(log, command, deadline, capture)?;
    success(command, ran)
}

/// Returns stdout, or fails the step naming `command`'s program on a nonzero exit.
fn success(command: &Command, (status, stdout): (ExitStatus, Vec<u8>)) -> Result<Vec<u8>, Failure> {
    if status.success() {
        return Ok(stdout);
    }
    let program = command.get_program().to_string_lossy();
    Err(Failure::Command(format!("{program} exited with {status}")))
}

struct Record {
    name: String,
    status: Status,
    duration: Duration,
    log: String,
    first_failure: Option<String>,
    /// Skipped because it, or a step it requires, could not run here.
    for_yu: bool,
}

/// Runs steps in order into `evidence/steps/NN-name.log` and keeps their records.
pub struct Runner {
    evidence: PathBuf,
    dry_run: bool,
    pub require_all: bool,
    /// No step runs past this.
    end: Instant,
    records: Vec<Record>,
    /// Written at the head of the summary.
    pub identity: Vec<(&'static str, String)>,
}

impl Runner {
    pub fn new(evidence: &Path, dry_run: bool, limit: Duration) -> io::Result<Self> {
        fs::create_dir_all(evidence.join("steps"))?;
        Ok(Runner {
            evidence: evidence.to_owned(),
            dry_run,
            require_all: false,
            end: Instant::now() + limit,
            records: Vec::new(),
            identity: Vec::new(),
        })
    }

    fn passed(&self, name: &str) -> bool {
        self.records
            .iter()
            .any(|record| record.name == name && record.status == Status::Pass)
    }

    pub fn status(&self, name: &str) -> Option<&str> {
        self.records
            .iter()
            .find(|record| record.name == name)
            .map(|record| record.status.as_str())
    }

    fn for_yu(&self, name: &str) -> bool {
        self.records
            .iter()
            .any(|record| record.name == name && record.for_yu)
    }

    /// Runs `body` unless a step in `requires` did not pass or the run's
    /// time limit has passed, then rewrites the summary. A dry run runs only
    /// bodies marked `always`.
    pub fn step<C>(
        &mut self,
        context: &mut C,
        name: &str,
        timeout: Duration,
        requires: &[&str],
        always: bool,
        body: impl FnOnce(&mut C, &mut Log, Instant) -> Outcome,
    ) -> io::Result<()> {
        let log = format!(
            "steps/{:02}-{}.log",
            self.records.len() + 1,
            name.replace(':', "-")
        );
        let mut file = Log {
            file: File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(self.evidence.join(&log))?,
        };
        let started = Instant::now();
        let missing: Vec<&str> = requires
            .iter()
            .copied()
            .filter(|required| !self.passed(required))
            .collect();
        let mut for_yu = false;
        let (status, message) = if self.dry_run && !always {
            file.line("mac-proof: dry run; not run");
            (Status::Planned, None)
        } else if !missing.is_empty() || started >= self.end {
            let message = if missing.is_empty() {
                "the run's time limit passed".to_owned()
            } else if missing.iter().all(|required| self.for_yu(required)) {
                for_yu = true;
                format!("needs {}, which could not run here", missing.join(", "))
            } else {
                format!("needs {}, which did not pass", missing.join(", "))
            };
            file.line(&format!("mac-proof: skipped: {message}"));
            (Status::Skipped, Some(message))
        } else {
            file.line(&format!(
                "mac-proof: step {name}, timeout {}",
                format_duration(timeout)
            ));
            match body(context, &mut file, self.end.min(started + timeout)) {
                Ok(()) => (Status::Pass, None),
                Err(Failure::Timeout) => (
                    Status::Timeout,
                    Some(format!(
                        "timed out after {}",
                        format_duration(started.elapsed())
                    )),
                ),
                Err(Failure::Command(message)) => {
                    file.line(&format!("mac-proof: {message}"));
                    let text = file.text().unwrap_or_default();
                    (Status::Fail, Some(first_failure(&text).unwrap_or(message)))
                }
                Err(Failure::Check(message)) => {
                    file.line(&format!("mac-proof: {message}"));
                    (Status::Fail, Some(message))
                }
                Err(Failure::Unavailable(message)) => {
                    file.line(&format!("mac-proof: skipped: {message}"));
                    for_yu = true;
                    (Status::Skipped, Some(message))
                }
                Err(Failure::NotApplicable(message)) => {
                    file.line(&format!("mac-proof: not-applicable: {message}"));
                    (Status::NotApplicable, Some(message))
                }
            }
        };
        let record = Record {
            name: name.to_owned(),
            status,
            duration: started.elapsed(),
            log,
            first_failure: message,
            for_yu,
        };
        progress(&format!(
            "{:<32} {:<8} {}",
            record.name,
            status.as_str(),
            format_duration(record.duration)
        ));
        self.records.push(record);
        self.write(false)?;
        Ok(())
    }

    pub fn left_for_yu(&self) -> usize {
        self.records
            .iter()
            .filter(|record| record.status == Status::Skipped && record.for_yu)
            .count()
    }

    /// Writes summary.json and summary.txt and returns whether every step
    /// passed, was planned, was not applicable, or was skipped for Yu. Until
    /// the last step has run (`complete`), their result is `incomplete`, so a
    /// run that dies midway reads as such.
    pub fn write(&self, complete: bool) -> io::Result<bool> {
        let identity = &self.identity;
        let passed = self.records.iter().all(|record| {
            if self.require_all {
                record.status == Status::Pass || (self.dry_run && record.status == Status::Planned)
            } else {
                record.status.accepted() || (record.status == Status::Skipped && record.for_yu)
            }
        });
        let result = match (complete, passed) {
            (false, _) => "incomplete",
            (true, true) => "pass",
            (true, false) => "fail",
        };
        fs::write(
            self.evidence.join("summary.json"),
            summary_json(&self.records, identity, self.dry_run, result) + "\n",
        )?;
        fs::write(
            self.evidence.join("summary.txt"),
            summary_text(&self.records, identity, self.dry_run, result),
        )?;
        Ok(passed)
    }
}

/// A line of progress for whoever watches; a closed stdout must not stop the run.
pub fn progress(text: &str) {
    let _ = writeln!(io::stdout(), "{text}");
}

/// The first log line that reads as a failure, from Cargo, rustc, Nix or a test.
fn first_failure(log: &str) -> Option<String> {
    log.lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("$ "))
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            line.contains("FAILED")
                || lower.contains("error:")
                || lower.contains("error[")
                || line.contains("panicked at")
        })
        .map(|line| line.chars().take(200).collect())
}

pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m{s:02}s"),
        (h, m, _) => format!("{h}h{m:02}m"),
    }
}

/// Reads `30s`, `90m` or `12h`.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let split = text.len().checked_sub(1)?;
    let (number, unit) = text.split_at_checked(split)?;
    let number: u64 = number.parse().ok().filter(|number| *number > 0)?;
    let scale = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        _ => return None,
    };
    Some(Duration::from_secs(number.checked_mul(scale)?))
}

fn summary_json(
    records: &[Record],
    identity: &[(&str, String)],
    dry_run: bool,
    result: &str,
) -> String {
    let steps: Vec<_> = records
        .iter()
        .map(|record| {
            json!({
                "name": record.name,
                "status": record.status.as_str(),
                "seconds": record.duration.as_secs(),
                "log": record.log,
                "first_failure": record.first_failure,
                "for_yu": record.for_yu,
            })
        })
        .collect();
    let mut summary = json!({
        "schema": 1,
        "result": result,
        "dry_run": dry_run,
        "steps": steps,
    });
    for (key, value) in identity {
        summary[*key] = json!(value);
    }
    serde_json::to_string_pretty(&summary).expect("a JSON value serializes")
}

fn summary_text(
    records: &[Record],
    identity: &[(&str, String)],
    dry_run: bool,
    result: &str,
) -> String {
    let failed = records
        .iter()
        .filter(|record| !record.status.accepted())
        .count();
    let remaining = if result == "pass" && failed > 0 {
        format!("{failed} left for Yu")
    } else {
        format!("{failed} not passed")
    };
    let mut text = format!(
        "mac-proof {}{}: {} steps, {remaining}\n",
        if dry_run { "dry run " } else { "" },
        result,
        records.len()
    );
    for (key, value) in identity {
        text += &format!("{key}: {value}\n");
    }
    text += &format!(
        "\n{:<32} {:<8} {:>7}  first failing line\n",
        "step", "status", "time"
    );
    for record in records {
        text += format!(
            "{:<32} {:<8} {:>7}  {}",
            record.name,
            record.status.as_str(),
            format_duration(record.duration),
            record.first_failure.as_deref().unwrap_or("")
        )
        .trim_end();
        text += "\n";
    }
    let for_yu: Vec<&Record> = records.iter().filter(|record| record.for_yu).collect();
    if !for_yu.is_empty() {
        text += "\nfor Yu, since they could not run here:\n";
        for record in for_yu {
            text += &format!(
                "  {:<30} {}\n",
                record.name,
                record.first_failure.as_deref().unwrap_or("")
            );
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("mac-proof-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn a_checked_platform_exclusion_is_not_left_for_yu_or_a_passed_dependency() {
        let evidence = scratch("platform-exclusion");
        let mut runner = Runner::new(&evidence, false, Duration::from_secs(60)).unwrap();
        let reason = "a listed Linux-only package compiles no tests on macOS";
        runner
            .step(&mut (), "test:rota-cli", POLL, &[], false, |_, log, _| {
                log.line("before snapshot");
                assert!(log.text().unwrap().contains("before snapshot"));
                log.line("after snapshot");
                Err(Failure::NotApplicable(reason.to_owned()))
            })
            .unwrap();
        assert!(runner.write(true).unwrap());
        assert_eq!(runner.left_for_yu(), 0);
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(evidence.join("summary.json")).unwrap()).unwrap();
        assert_eq!(summary["result"], "pass");
        assert_eq!(summary["steps"][0]["status"], "not-applicable");
        assert_eq!(summary["steps"][0]["for_yu"], false);
        assert_eq!(summary["steps"][0]["first_failure"], reason);
        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        assert!(text.starts_with("mac-proof pass: 1 steps, 0 not passed\n"));
        assert!(!text.contains("left for Yu"));
        let log = fs::read_to_string(evidence.join("steps/01-test-rota-cli.log")).unwrap();
        assert!(log.contains("before snapshot\nafter snapshot\n"));
        assert!(log.contains(reason));
        runner
            .step(&mut (), "picker", POLL, &[], false, |_, _, _| {
                Err(Failure::Unavailable("needs Accessibility".to_owned()))
            })
            .unwrap();
        assert!(runner.write(true).unwrap());
        assert_eq!(runner.left_for_yu(), 1);
        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        assert!(text.starts_with("mac-proof pass: 2 steps, 1 left for Yu\n"));
        runner
            .step(
                &mut (),
                "dependent",
                POLL,
                &["test:rota-cli"],
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap();
        assert!(!runner.write(true).unwrap());
        assert_eq!(runner.status("dependent"), Some("skipped"));
        assert_eq!(runner.left_for_yu(), 1);
        assert_eq!(
            runner.records[2].first_failure.as_deref(),
            Some("needs test:rota-cli, which did not pass")
        );
        fs::remove_dir_all(evidence).unwrap();
    }

    #[test]
    fn steps_after_a_failure_are_skipped_and_the_summary_names_its_line() {
        let evidence = scratch("runner");
        let mut runner = Runner::new(&evidence, false, Duration::from_secs(3600)).unwrap();
        runner.identity.push(("tree", "abc".to_owned()));
        let minute = Duration::from_secs(60);
        let mut ran = Vec::new();
        runner
            .step(
                &mut ran,
                "build",
                minute,
                &[],
                false,
                |ran, log, deadline| {
                    ran.push("build");
                    succeed(
                        log,
                        Command::new("sh")
                            // Output need not be UTF-8.
                            .args([
                                "-c",
                                r"printf 'compiling \377\n'; echo 'error: no space' >&2; exit 3",
                            ]),
                        deadline,
                        false,
                    )
                    .map(drop)
                },
            )
            .unwrap();
        runner
            .step(
                &mut ran,
                "test:a",
                minute,
                &["build"],
                false,
                |ran, _, _| {
                    ran.push("test:a");
                    Ok(())
                },
            )
            .unwrap();
        runner
            .step(&mut ran, "leftovers", minute, &[], false, |ran, _, _| {
                ran.push("leftovers");
                check(false, || "1 stale directory".to_owned())
            })
            .unwrap();
        assert_eq!(ran, ["build", "leftovers"]);
        let read = |name: &str| -> serde_json::Value {
            serde_json::from_slice(&fs::read(evidence.join(name)).unwrap()).unwrap()
        };
        assert_eq!(read("summary.json")["result"], "incomplete");
        assert!(!runner.write(true).unwrap());

        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "mac-proof fail: 3 steps, 3 not passed");
        assert_eq!(lines[1], "tree: abc");
        assert!(lines[4].starts_with("build ") && lines[4].ends_with("  error: no space"));
        assert!(
            lines[5].contains(" skipped ") && lines[5].ends_with("needs build, which did not pass")
        );
        assert!(lines[6].ends_with("1 stale directory"));

        let summary = read("summary.json");
        assert_eq!(summary["result"], "fail");
        assert_eq!(summary["tree"], "abc");
        assert_eq!(summary["steps"][1]["status"], "skipped");
        assert_eq!(summary["steps"][2]["log"], "steps/03-leftovers.log");
        let log = fs::read(evidence.join("steps/01-build.log")).unwrap();
        let log = String::from_utf8_lossy(&log);
        assert!(
            log.contains("compiling \u{fffd}\n") && log.contains("sh exited with exit status: 3")
        );
        fs::remove_dir_all(evidence).unwrap();
    }

    #[test]
    fn a_step_that_cannot_run_here_is_listed_for_yu_with_the_steps_that_need_it() {
        let evidence = scratch("for-yu");
        let mut runner = Runner::new(&evidence, false, Duration::from_secs(3600)).unwrap();
        let minute = Duration::from_secs(60);
        runner
            .step(&mut (), "launch", minute, &[], false, |_, _, _| Ok(()))
            .unwrap();
        runner
            .step(&mut (), "picker", minute, &["launch"], false, |_, _, _| {
                Err(Failure::Unavailable(
                    "needs Accessibility: not granted".to_owned(),
                ))
            })
            .unwrap();
        runner
            .step(&mut (), "broken", minute, &[], false, |_, _, _| {
                check(false, || "no window".to_owned())
            })
            .unwrap();
        for (name, requires) in [
            ("output", &["picker"][..]),
            ("focus", &["picker", "broken"]),
        ] {
            runner
                .step(
                    &mut (),
                    name,
                    minute,
                    requires,
                    false,
                    |_, _, _| unreachable!(),
                )
                .unwrap();
        }
        assert!(!runner.write(true).unwrap());
        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        let (_, for_yu) = text
            .split_once("\nfor Yu, since they could not run here:\n")
            .unwrap();
        let listed: Vec<(&str, &str)> = for_yu
            .lines()
            .filter_map(|line| line.trim().split_once(' '))
            .map(|(name, reason)| (name, reason.trim()))
            .collect();
        assert_eq!(
            listed,
            [
                ("picker", "needs Accessibility: not granted"),
                ("output", "needs picker, which could not run here"),
            ]
        );
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(evidence.join("summary.json")).unwrap()).unwrap();
        assert_eq!(summary["result"], "fail");
        let marks: Vec<_> = summary["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| (step["status"].as_str().unwrap(), step["for_yu"] == true))
            .collect();
        assert_eq!(
            marks,
            [
                ("pass", false),
                ("skipped", true),
                ("fail", false),
                ("skipped", true),
                ("skipped", false)
            ]
        );
        fs::remove_dir_all(evidence).unwrap();
    }

    #[test]
    fn a_run_passes_with_only_for_yu_skips_but_not_other_dependency_skips() {
        let evidence = scratch("for-yu-verdict");
        let mut runner = Runner::new(&evidence, false, Duration::from_secs(3600)).unwrap();
        let minute = Duration::from_secs(60);
        runner
            .step(&mut (), "launch", minute, &[], false, |_, _, _| Ok(()))
            .unwrap();
        runner
            .step(&mut (), "picker", minute, &["launch"], false, |_, _, _| {
                Err(Failure::Unavailable(
                    "needs Accessibility: not granted".to_owned(),
                ))
            })
            .unwrap();
        runner
            .step(
                &mut (),
                "output",
                minute,
                &["picker"],
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap();
        assert!(runner.write(true).unwrap());
        assert_eq!(runner.left_for_yu(), 2);
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(evidence.join("summary.json")).unwrap()).unwrap();
        assert_eq!(summary["result"], "pass");
        for index in [1, 2] {
            assert_eq!(summary["steps"][index]["status"], "skipped");
            assert_eq!(summary["steps"][index]["for_yu"], true);
        }
        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        assert!(text.starts_with("mac-proof pass: 3 steps, 2 left for Yu\n"));
        let (_, for_yu) = text
            .split_once("\nfor Yu, since they could not run here:\n")
            .unwrap();
        assert!(for_yu.contains("picker") && for_yu.contains("output"));

        runner
            .step(
                &mut (),
                "focus",
                minute,
                &["package"],
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap();
        assert!(!runner.write(true).unwrap());
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(evidence.join("summary.json")).unwrap()).unwrap();
        assert_eq!(summary["result"], "fail");
        assert_eq!(summary["steps"][3]["status"], "skipped");
        assert_eq!(summary["steps"][3]["for_yu"], false);
        assert_eq!(
            summary["steps"][3]["first_failure"],
            "needs package, which did not pass"
        );
        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        assert!(text.starts_with("mac-proof fail: 4 steps, 3 not passed\n"));
        fs::remove_dir_all(evidence).unwrap();
    }

    #[test]
    fn a_dry_run_runs_only_steps_marked_always_and_no_step_starts_past_the_limit() {
        let evidence = scratch("dry");
        let mut runner = Runner::new(&evidence, true, Duration::from_secs(3600)).unwrap();
        let minute = Duration::from_secs(60);
        runner
            .step(&mut (), "source", minute, &[], true, |_, _, _| Ok(()))
            .unwrap();
        runner
            .step(
                &mut (),
                "package",
                minute,
                &["source"],
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap();
        assert!(runner.write(true).unwrap());
        let statuses: Vec<_> = runner.records.iter().map(|record| record.status).collect();
        assert_eq!(statuses, [Status::Pass, Status::Planned]);
        let text = fs::read_to_string(evidence.join("summary.txt")).unwrap();
        assert!(text.starts_with("mac-proof dry run pass: 2 steps, 0 not passed\n"));
        fs::remove_dir_all(&evidence).unwrap();

        let mut runner = Runner::new(&evidence, false, Duration::ZERO).unwrap();
        runner
            .step(
                &mut (),
                "host",
                minute,
                &[],
                false,
                |_, _, _| unreachable!(),
            )
            .unwrap();
        assert!(!runner.write(true).unwrap());
        assert_eq!(runner.records[0].status, Status::Skipped);
        assert_eq!(
            runner.records[0].first_failure.as_deref(),
            Some("the run's time limit passed")
        );
        fs::remove_dir_all(evidence).unwrap();
    }

    #[test]
    fn a_probe_that_ignores_term_ends_at_its_deadline() {
        let evidence = scratch("probe");
        fs::create_dir_all(&evidence).unwrap();
        let mut log = Log {
            file: File::create(evidence.join("log")).unwrap(),
        };
        let started = Instant::now();
        let result = probe(
            &mut log,
            Command::new("sh").args(["-c", "trap '' TERM; sleep 600 & wait"]),
            started + Duration::from_millis(300),
            true,
        );
        assert!(matches!(result, Err(Failure::Timeout)));
        // Far inside the grace period a step's command gets.
        assert!(started.elapsed() < GRACE / 4, "{:?}", started.elapsed());
        // Fails when output waits for EOF: the leader's exit decides, not the sleep holding stdout.
        let ran = probe(
            &mut log,
            Command::new("sh").args(["-c", "sleep 600 & echo found"]),
            Instant::now() + GRACE,
            false,
        );
        assert_eq!(ran.ok().unwrap(), b"found\n");
        let text = fs::read_to_string(evidence.join("log")).unwrap();
        assert!(!text.contains("\nfound\n"), "{text}");
        fs::remove_dir_all(evidence).unwrap();
    }

    #[test]
    fn failure_lines_durations_and_their_text() {
        let log = "$ \"cargo\" \"test\" error: in argv\n\
                   test result: ok. 3 passed; 0 failed\n\
                   test pty::resize ... FAILED\n\
                   error: test failed, to rerun pass `--lib`\n";
        assert_eq!(
            first_failure(log).as_deref(),
            Some("test pty::resize ... FAILED")
        );
        assert_eq!(first_failure("warning: unused\nall good\n"), None);

        assert_eq!(parse_duration("90m"), Some(Duration::from_secs(5400)));
        assert_eq!(parse_duration("12h"), Some(Duration::from_secs(43200)));
        for bad in ["", "m", "0s", "5", "5d", "-5s", "1.5h"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(format_duration(Duration::from_secs(9)), "9s");
        assert_eq!(format_duration(Duration::from_secs(185)), "3m05s");
        assert_eq!(format_duration(Duration::from_secs(3720)), "1h02m");
    }
}
