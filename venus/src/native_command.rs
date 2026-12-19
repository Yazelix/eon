//! Eon's private native CLI launch inputs, distinct from Venus's own wrapper environment.

use eon_workspace_protocol::launch::{NEW_WINDOW_PREFIX, new_window_environment, remove_inherited};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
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

/// Browser/desktop children use the environment before Venus's distribution wrapper.
pub fn external_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    remove_inherited(&mut command, NEW_WINDOW_PREFIX);
    restore_venus_environment(&mut command, std::env::vars_os());
    command
}

fn restore_venus_environment(
    command: &mut Command,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) {
    for (name, value) in environment {
        let Some(variable) = name
            .to_str()
            .and_then(|name| name.strip_prefix("EON_VENUS_SAVED_"))
        else {
            continue;
        };
        if matches!(
            variable,
            "LD_LIBRARY_PATH" | "XDG_DATA_DIRS" | "VK_DRIVER_FILES"
        ) {
            match value.as_bytes() {
                b"-" => {
                    command.env_remove(variable);
                }
                [b'+', original @ ..] => {
                    command.env(variable, OsString::from_vec(original.to_vec()));
                }
                _ => (),
            }
        }
        command.env_remove(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_children_restore_the_original_driver_environment() {
        let mut command = Command::new("/bin/sh");
        command
            .env("LD_LIBRARY_PATH", "/staged")
            .env("VK_DRIVER_FILES", "/pinned")
            .env("XDG_DATA_DIRS", "/pinned/share");
        restore_venus_environment(
            &mut command,
            [
                (
                    "EON_VENUS_SAVED_LD_LIBRARY_PATH".into(),
                    "+/host/lib".into(),
                ),
                ("EON_VENUS_SAVED_VK_DRIVER_FILES".into(), "-".into()),
                ("EON_VENUS_SAVED_XDG_DATA_DIRS".into(), "+".into()),
            ],
        );
        let env: BTreeMap<_, _> = command.get_envs().collect();
        assert_eq!(
            env[OsStr::new("LD_LIBRARY_PATH")],
            Some(OsStr::new("/host/lib"))
        );
        assert_eq!(env[OsStr::new("VK_DRIVER_FILES")], None);
        assert_eq!(env[OsStr::new("XDG_DATA_DIRS")], Some(OsStr::new("")));
        assert_eq!(env[OsStr::new("EON_VENUS_SAVED_VK_DRIVER_FILES")], None);
    }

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
