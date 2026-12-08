use rustix::process::Pid;

pub(super) fn positive_pid(pid: i32) -> Option<Pid> {
    if pid > 0 { Pid::from_raw(pid) } else { None }
}
