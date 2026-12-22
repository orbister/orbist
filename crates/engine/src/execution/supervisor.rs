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
        if set_child_subreaper(Some(Pid::INIT)).is_err() {
            orbist_trace::event!("approval.protection_unavailable", "layer": "subreaper");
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
    let mut supervisor = Command::new(std::env::current_exe()?);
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

pub(super) fn stop(driver: &mut super::Driver) {
    orbist_trace::skip!("Closing the supervisor pipe requests cleanup before group teardown");
    if PREFIX.get().is_none() {
        return;
    }
    drop(driver.0.stderr().take());
    if let Ok(pid) = i32::try_from(driver.0.id())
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

fn adopted(leader: Option<Pid>) -> io::Result<bool> {
    orbist_trace::skip!("This single-threaded supervisor waits only for its own adopted children");
    let children = std::fs::read_to_string("/proc/thread-self/children")?;
    let mut found = false;
    for pid in children
        .split_whitespace()
        .filter_map(|id| Pid::from_raw(id.parse().ok()?))
    {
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
    orbist_trace::skip!("Forward the provider exit code and keep its input and output private");
    set_child_subreaper(Some(Pid::INIT))?;
    adopted(None)?;
    let mut child = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .spawn()?;
    let pid = Pid::from_child(&child);
    let control = io::stderr();
    let mut pipe = [PollFd::new(&control, PollFlags::empty())];
    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 50_000_000,
    };
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        adopted(Some(pid))?;
        if poll(&mut pipe, Some(&timeout))? != 0 {
            child.kill().ok();
            break child.wait()?;
        }
    };
    while adopted(None)? {}
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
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
