use std::{
    ffi::OsString,
    io,
    process::{Command, ExitCode, Stdio},
    sync::OnceLock,
};

use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{
        Pid, PidfdFlags, Signal, WaitOptions, kill_process, pidfd_open, set_child_subreaper,
        waitpid,
    },
};

const SUPERVISE: &str = "--supervise-managed-run";
static PREFIX: OnceLock<Vec<String>> = OnceLock::new();

pub fn supervise_runs(prefix: &[&str]) {
    orbist_trace::skip!("Initialize service protections once before starting workers");
    PREFIX.get_or_init(|| {
        if std::fs::metadata(children()).is_err() {
            orbist_trace::event!("approval.protection_unavailable", "layer": "orphan_cleanup");
        }
        if !super::peers::delegated() {
            orbist_trace::event!("approval.protection_unavailable", "layer": "cgroup");
        }
        prefix.iter().map(ToString::to_string).collect()
    });
}

pub(super) fn wrap(command: Command) -> io::Result<Command> {
    orbist_trace::skip!("Keep the run's private arguments and scoped environment out of traces");
    let Some(prefix) = PREFIX.get() else {
        return Ok(command);
    };
    wrap_with(&command, prefix)
}

fn program() -> io::Result<std::path::PathBuf> {
    orbist_trace::skip!("Start the running build even after an update replaced its file");
    let running = std::path::PathBuf::from("/proc/self/exe");
    if running.exists() {
        return Ok(running);
    }
    std::env::current_exe()
}

fn wrap_with(command: &Command, prefix: &[String]) -> io::Result<Command> {
    orbist_trace::skip!("Copy only the explicit provider environment");
    let mut supervisor = Command::new(program()?);
    supervisor
        .args(prefix)
        .arg(SUPERVISE)
        .arg(command.get_program())
        .args(command.get_args())
        .env_clear()
        .envs(
            command
                .get_envs()
                .filter_map(|(key, value)| Some((key, value?))),
        )
        .stderr(Stdio::piped());
    Ok(supervisor)
}

pub(super) fn enabled() -> bool {
    orbist_trace::skip!("Only wrapped providers have a supervisor control pipe");
    PREFIX.get().is_some()
}

pub(super) fn stop(driver: &mut super::Driver) {
    orbist_trace::skip!("Closing the supervisor pipe requests cleanup before group teardown");
    if !enabled() {
        return;
    }
    drop(driver.child.stderr().take());
    if let Ok(pid) = i32::try_from(driver.child.id())
        && let Some(pid) = Pid::from_raw(pid)
        && let Ok(fd) = pidfd_open(pid, PidfdFlags::empty())
    {
        let mut fds = [PollFd::new(&fd, PollFlags::IN)];
        let _exited = poll(
            &mut fds,
            Some(&Timespec {
                tv_sec: 1,
                tv_nsec: 0,
            }),
        );
    }
}

fn children() -> String {
    orbist_trace::skip!("Adopted orphans join the thread group leader's child list");
    format!("/proc/self/task/{}/children", std::process::id())
}

fn child_ids(children: &str) -> impl Iterator<Item = Pid> {
    orbist_trace::skip!("Parse the kernel child list without logging process IDs");
    children
        .split_whitespace()
        .filter_map(|id| Pid::from_raw(id.parse().ok()?))
}

fn adopted(leader: Option<Pid>) -> io::Result<bool> {
    orbist_trace::skip!("This single-threaded supervisor waits only for its own adopted children");
    adopted_in(&children(), leader)
}

fn adopted_in(list: &str, leader: Option<Pid>) -> io::Result<bool> {
    orbist_trace::skip!("Read one kernel child list without logging process IDs");
    let children = match std::fs::read_to_string(list) {
        Ok(children) => children,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut found = false;
    for pid in child_ids(&children) {
        if Some(pid) == leader {
            continue;
        }
        found = true;
        if matches!(waitpid(Some(pid), WaitOptions::NOHANG), Ok(None)) && leader.is_none() {
            kill_process(pid, Signal::KILL)?;
            let _status = waitpid(Some(pid), WaitOptions::empty())?;
        }
    }
    Ok(found)
}

fn supervise(program: &OsString, args: &[OsString]) -> io::Result<ExitCode> {
    use std::os::unix::process::ExitStatusExt;
    orbist_trace::skip!("Forward the provider exit code and keep its input and output private");
    set_child_subreaper(Some(Pid::INIT))?;
    adopted(None)?;
    let mut child = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .spawn()?;
    let status = monitor(&mut child, adopted)?;
    while adopted(None)? {}
    if let Some(signal) = status.signal() {
        use nix::sys::signal;
        signal::raise(signal::Signal::try_from(signal)?)?;
        return Ok(ExitCode::from(u8::try_from(128 + signal).unwrap_or(1)));
    }
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

fn monitor(
    child: &mut std::process::Child,
    inspect: impl Fn(Option<Pid>) -> io::Result<bool>,
) -> io::Result<std::process::ExitStatus> {
    orbist_trace::skip!("Reap the provider before returning any supervision error");
    let pid = Pid::from_child(child);
    let control = io::stderr();
    let mut pipe = [PollFd::new(&control, PollFlags::empty())];
    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 50_000_000,
    };
    let result = (|| loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        inspect(Some(pid))?;
        if poll(&mut pipe, Some(&timeout))? != 0 {
            child.kill().ok();
            return child.wait();
        }
    })();
    if result.is_err() {
        child.kill().ok();
        child.wait().ok();
    }
    result
}

#[must_use]
pub fn supervised_run(args: &[OsString]) -> Option<ExitCode> {
    orbist_trace::skip!("The private runner executes before the service or tracing runtime starts");
    let [_, flag, program, rest @ ..] = args else {
        return None;
    };
    if flag != SUPERVISE || std::env::var_os("ORBIST_MANAGED_RUN")?.as_os_str() != "1" {
        return None;
    }
    Some(supervise(program, rest).unwrap_or(ExitCode::FAILURE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_child(test: &str, variable: &str) -> io::Result<bool> {
        if std::env::var_os(variable).is_some() {
            return Ok(true);
        }
        let status = Command::new(std::env::current_exe()?)
            .args(["--exact", &format!("execution::supervisor::tests::{test}")])
            .env(variable, "1")
            .status()?;
        assert!(status.success());
        Ok(false)
    }

    #[test]
    fn the_service_leaves_child_exit_status_to_its_waiter() -> io::Result<()> {
        if !in_child(
            "the_service_leaves_child_exit_status_to_its_waiter",
            "ORBIST_WAITER_TEST",
        )? {
            return Ok(());
        }
        supervise_runs(&[]);
        assert_eq!(rustix::process::child_subreaper()?, None);
        let mut library = Command::new("/bin/sh").args(["-c", "exit 19"]).spawn()?;
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(library.wait()?.code(), Some(19));
        Ok(())
    }

    #[test]
    fn the_run_supervisor_reaps_only_adopted_children() -> io::Result<()> {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        if !in_child(
            "the_run_supervisor_reaps_only_adopted_children",
            "ORBIST_REAPER_TEST",
        )? {
            return Ok(());
        }
        set_child_subreaper(Some(Pid::INIT))?;
        let mut direct = Command::new("/bin/sh").args(["-c", "exit 19"]).spawn()?;
        let (read, write) = io::pipe()?;
        let output = Command::new("/bin/sh")
            .stdin(read)
            .args(["-c", "exec 3<&0; /bin/cat <&3 >/dev/null 2>&1 & echo $!"])
            .output()?;
        let pid = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .map_err(io::Error::other)?;
        let child = Pid::from_raw(pid).ok_or(io::ErrorKind::InvalidData)?;
        drop(write);
        let _exit = waitid(
            WaitId::Pid(child),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )?;
        adopted(Some(Pid::from_child(&direct)))?;
        assert_eq!(direct.wait()?.code(), Some(19));
        assert_eq!(
            rustix::process::test_kill_process(child),
            Err(rustix::io::Errno::SRCH)
        );
        Ok(())
    }

    #[test]
    fn runs_start_after_an_update_replaced_the_program() -> io::Result<()> {
        if std::env::var_os("ORBIST_REPLACED_TEST").is_some() {
            std::fs::remove_file(std::env::current_exe()?)?;
            let wrapped = wrap_with(&Command::new("/bin/true"), &[])?;
            let status = Command::new(wrapped.get_program())
                .args(["--exact", "--list", "none"])
                .stdout(Stdio::null())
                .status()?;
            assert!(status.success());
            return Ok(());
        }
        let folder = tempfile::tempdir()?;
        let copy = folder.path().join("orbist-previous");
        std::fs::copy(std::env::current_exe()?, &copy)?;
        let status = Command::new(&copy)
            .args([
                "--exact",
                "execution::supervisor::tests::runs_start_after_an_update_replaced_the_program",
            ])
            .env("ORBIST_REPLACED_TEST", "1")
            .status()?;
        assert!(status.success());
        assert!(!copy.exists());
        Ok(())
    }

    #[test]
    fn runs_finish_when_the_kernel_has_no_child_list() -> io::Result<()> {
        let missing = format!("/proc/self/task/{}/children", u32::MAX);
        assert!(!adopted_in(&missing, None)?);
        let mut child = Command::new("/bin/sh").args(["-c", "exit 7"]).spawn()?;
        let status = monitor(&mut child, |leader| adopted_in(&missing, leader))?;
        assert_eq!(status.code(), Some(7));
        Ok(())
    }

    #[test]
    fn provider_is_stopped_on_child_list_error() -> io::Result<()> {
        let mut child = Command::new("/bin/cat").stdin(Stdio::piped()).spawn()?;
        let error = monitor(&mut child, |_| Err(io::ErrorKind::NotFound.into()))
            .err()
            .ok_or(io::ErrorKind::InvalidData)?;
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(child.try_wait()?.is_some());
        Ok(())
    }

    #[test]
    fn wrapping_preserves_scoped_path_and_home() -> io::Result<()> {
        let mut command = Command::new("/bin/sh");
        command
            .env_clear()
            .env("PATH", "/usr/bin")
            .env("HOME", "/home/scoped");
        let wrapped = wrap_with(&command, &[])?;
        for (name, value) in command.get_envs() {
            assert!(wrapped.get_envs().any(|pair| pair == (name, value)));
        }
        Ok(())
    }
}
