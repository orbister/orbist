use std::{env, ffi::OsString, path::PathBuf, process::ExitCode};

use orbist_protocol::{LocalReply, LocalRequest, SessionCleanupOptions};

fn socket_exists(folder: &std::path::Path) -> bool {
    orbist_trace::skip!("Checks whether a local coordinator socket exists before connecting");
    #[cfg(unix)]
    {
        crate::local_socket(folder).is_ok_and(|path| path.exists())
    }
    #[cfg(not(unix))]
    {
        folder.join("service.lock").exists()
    }
}

fn resolve_state(explicit: Option<PathBuf>, folder: Option<PathBuf>) -> Option<PathBuf> {
    orbist_trace::skip!("Resolves the local coordinator state path without logging user paths");
    explicit
        .or_else(|| env::var_os("ORBIST_DATA_DIR").map(PathBuf::from))
        .or_else(|| folder.filter(|path| socket_exists(path)))
        .or_else(|| crate::state::directory(None, "coordinator").ok())
}

const USAGE: &str = "Usage: orbist task clean <task-id> [OPTIONS]

Options:
  --state <PATH>            Coordinator state directory
  --keep-process            Leave registered leftover processes running
  --keep-session            Keep the resumable provider session
  --keep-open               Keep the task on the stage and active lists
  --delete-history          Permanently delete transcript, turns and history on every synced peer
  --confirm-delete-history  Explicit second confirmation required with --delete-history
  --yes                     Confirm running the cleanup";

#[derive(Debug, PartialEq, Eq)]
struct CleanArgs {
    task: String,
    state: Option<PathBuf>,
    options: SessionCleanupOptions,
    yes: bool,
}

fn parse_clean_args(rest: &[OsString]) -> Result<CleanArgs, String> {
    orbist_trace::skip!("Pure CLI argument parser for orbist task clean");
    let mut args = rest.iter().peekable();
    let Some(sub) = args.next().and_then(|s| s.to_str()) else {
        return Err(USAGE.to_owned());
    };
    if matches!(sub, "--help" | "-h") {
        return Err(USAGE.to_owned());
    }
    if sub != "clean" {
        return Err(format!("Unknown task subcommand '{sub}'.\n{USAGE}"));
    }
    let mut task = None;
    let mut state = None;
    let mut options = SessionCleanupOptions::default();
    let mut yes = false;
    while let Some(arg) = args.next() {
        let Some(text) = arg.to_str() else {
            return Err("Invalid UTF-8 argument".to_owned());
        };
        match text {
            "--help" | "-h" => return Err(USAGE.to_owned()),
            "--state" => {
                let Some(path) = args.next() else {
                    return Err("Missing value for --state".to_owned());
                };
                state = Some(PathBuf::from(path));
            }
            "--keep-process" => options.stop_process = false,
            "--keep-session" => options.forget_session = false,
            "--keep-open" => options.close_task = false,
            "--delete-history" => options.delete_history = true,
            "--confirm-delete-history" => options.delete_history_confirmed = true,
            "--yes" | "-y" => yes = true,
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown option '{flag}'.\n{USAGE}"));
            }
            id if task.is_none() => task = Some(id.to_owned()),
            extra => return Err(format!("Unexpected argument '{extra}'.\n{USAGE}")),
        }
    }
    let Some(task) = task else {
        return Err(format!("Missing <task-id>.\n{USAGE}"));
    };
    Ok(CleanArgs {
        task,
        state,
        options,
        yes,
    })
}

#[allow(clippy::too_many_lines)]
pub(crate) fn run(rest: &[OsString], folder: Option<PathBuf>) -> ExitCode {
    orbist_trace::skip!("CLI task entrypoint delegates traced operations to the local service");
    let parsed = match parse_clean_args(rest) {
        Ok(parsed) => parsed,
        Err(message) => {
            if message == USAGE {
                orbist_trace::out!("{message}");
                return ExitCode::SUCCESS;
            }
            orbist_trace::err!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let Some(state) = resolve_state(parsed.state, folder) else {
        orbist_trace::err!("Cannot locate Orbist coordinator state directory. Pass --state PATH.");
        return ExitCode::FAILURE;
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(error) => {
            orbist_trace::err!("Cannot start CLI runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async {
        if !parsed.yes || (parsed.options.delete_history && !parsed.options.delete_history_confirmed)
        {
            match crate::local::call(
                &state,
                &LocalRequest::PreviewCleanSession {
                    task: parsed.task.clone(),
                },
            )
            .await
            {
                Ok(LocalReply::Output(preview)) => {
                    orbist_trace::out!("Cleanup preview for {}:", parsed.task);
                    orbist_trace::out!(
                        "  records={}, turns={}, inbox_messages={}, checkpoints={}, pinned={}, has_dependents={}, running={}",
                        preview["records"],
                        preview["turns"],
                        preview["inbox_messages"],
                        preview["checkpoints"],
                        preview["pinned"],
                        preview["has_dependents"],
                        preview["running"],
                    );
                    if parsed.options.delete_history && !parsed.options.delete_history_confirmed {
                        orbist_trace::err!(
                            "Pass --confirm-delete-history --yes to permanently delete transcript and history on every synced peer."
                        );
                    } else {
                        orbist_trace::err!("Pass --yes to confirm cleaning up this session.");
                    }
                    ExitCode::FAILURE
                }
                Ok(LocalReply::Refused { reason }) => {
                    orbist_trace::err!("Refused: {reason}");
                    ExitCode::FAILURE
                }
                Ok(other) => {
                    orbist_trace::err!("Unexpected coordinator reply: {other:?}");
                    ExitCode::FAILURE
                }
                Err(error) => {
                    orbist_trace::err!("Cannot reach Orbist coordinator: {error}");
                    ExitCode::FAILURE
                }
            }
        } else {
            match crate::local::call(
                &state,
                &LocalRequest::CleanSession {
                    task: parsed.task.clone(),
                    options: parsed.options,
                    request_id: None,
                },
            )
            .await
            {
                Ok(LocalReply::Output(outcome)) => {
                    orbist_trace::out!("{outcome}");
                    ExitCode::SUCCESS
                }
                Ok(LocalReply::Refused { reason }) => {
                    orbist_trace::err!("Refused: {reason}");
                    ExitCode::FAILURE
                }
                Ok(other) => {
                    orbist_trace::err!("Unexpected coordinator reply: {other:?}");
                    ExitCode::FAILURE
                }
                Err(error) => {
                    orbist_trace::err!("Cannot reach Orbist coordinator: {error}");
                    ExitCode::FAILURE
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean_defaults_and_flags() {
        let args: Vec<OsString> = ["clean", "task-42", "--yes"]
            .into_iter()
            .map(OsString::from)
            .collect();
        let parsed = parse_clean_args(&args).unwrap();
        assert_eq!(parsed.task, "task-42");
        assert!(parsed.yes);
        assert_eq!(parsed.options, SessionCleanupOptions::default());

        let delete_args: Vec<OsString> = [
            "clean",
            "task-42",
            "--keep-process",
            "--delete-history",
            "--confirm-delete-history",
            "--yes",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let parsed = parse_clean_args(&delete_args).unwrap();
        assert!(!parsed.options.stop_process);
        assert!(parsed.options.delete_history);
        assert!(parsed.options.delete_history_confirmed);
    }

    #[test]
    fn parses_keep_flags_state_and_rejects_invalid_invocations() {
        let keep_all: Vec<OsString> = [
            "clean",
            "task-9",
            "--state",
            "/tmp/orbist-state",
            "--keep-process",
            "--keep-session",
            "--keep-open",
            "-y",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let parsed = parse_clean_args(&keep_all).unwrap();
        assert_eq!(parsed.task, "task-9");
        assert_eq!(parsed.state, Some(PathBuf::from("/tmp/orbist-state")));
        assert!(parsed.yes);
        assert!(!parsed.options.stop_process);
        assert!(!parsed.options.forget_session);
        assert!(!parsed.options.close_task);
        assert!(!parsed.options.delete_history);
        assert!(!parsed.options.delete_history_confirmed);

        for invalid in [
            vec![],
            vec!["other", "task-1"],
            vec!["clean"],
            vec!["clean", "task-1", "--state"],
            vec!["clean", "task-1", "--bogus"],
            vec!["clean", "task-1", "extra"],
        ] {
            let args: Vec<OsString> = invalid.into_iter().map(OsString::from).collect();
            assert!(
                parse_clean_args(&args).is_err(),
                "expected error for {args:?}"
            );
        }

        let help: Vec<OsString> = ["clean", "--help"]
            .into_iter()
            .map(OsString::from)
            .collect();
        assert_eq!(parse_clean_args(&help), Err(USAGE.to_owned()));
    }
}
