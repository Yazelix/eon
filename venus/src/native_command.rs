//! Eon's private native CLI launch inputs, distinct from Venus's own wrapper environment.

use eon_workspace_protocol::launch::{NEW_WINDOW_PREFIX, new_window_environment, remove_inherited};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::PathBuf,
    process::Command,
};

#[derive(Clone, Debug)]
pub struct WindowCommand {
    executable: PathBuf,
    environment: Result<Option<BTreeMap<OsString, OsString>>, String>,
}

impl WindowCommand {
    pub fn new(
        executable: PathBuf,
        environment: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        Self {
            executable,
            environment: new_window_environment(environment).map_err(|_| {
                "Cannot run Eon window command: invalid private launch environment".to_owned()
            }),
        }
    }

    pub fn command(&self) -> Result<Command, String> {
        let environment = self.environment.as_ref().map_err(Clone::clone)?;
        let mut command = external_command(&self.executable);
        if let Some(environment) = environment {
            command.env_clear().envs(environment);
        }
        Ok(command)
    }
}

/// Browser/desktop children must not inherit Eon's private native launch snapshot.
pub fn external_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    remove_inherited(&mut command, NEW_WINDOW_PREFIX);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    #[test]
    fn native_window_uses_baseline_handoff() {
        let command = WindowCommand::new(
            "/bin/sh".into(),
            [
                (
                    eon_workspace_protocol::launch::NEW_WINDOW_ENVIRONMENT.into(),
                    "1".into(),
                ),
                ("EON_NEW_WINDOW_ENV_55534552".into(), "original user".into()),
                ("EON_NEW_WINDOW_ENV_454d505459".into(), "".into()),
                (
                    "EON_NEW_WINDOW_ENV_ff".into(),
                    OsString::from_vec(vec![255]),
                ),
                ("EON_ORBIT".into(), "expanded Venus environment".into()),
            ],
        );
        let mut child = command.command().unwrap();
        assert!(child.get_envs().any(|(name,value)| name.as_bytes() == [255] && value.unwrap().as_bytes() == [255]));
        let output = child.args(["-c", "test \"$USER\" = 'original user' && test \"${EMPTY+x}\" = x && test -z \"${EON_ORBIT+x}\" && test -z \"${EON_NEW_WINDOW_ENVIRONMENT+x}\" && printf clean"]).output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"clean");
        let partial = WindowCommand::new(
            "/must-not-run".into(),
            [("EON_NEW_WINDOW_ENV_".into(), "x".into())],
        );
        assert_eq!(
            partial.command().unwrap_err(),
            "Cannot run Eon window command: invalid private launch environment"
        );
    }
}
