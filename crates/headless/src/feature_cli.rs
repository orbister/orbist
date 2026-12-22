use std::{fs, io, path::PathBuf};

use clap::{Args, Subcommand};
use orbist_domain::projects::{GitTarget, ProjectId};
use orbist_protocol::LocalRequest;

use crate::run::RunError;

const STATE_HELP: &str = "State directory (default: orbist/coordinator under $XDG_STATE_HOME, ~/.local/state or %LOCALAPPDATA%)";

#[derive(Subcommand)]
pub(crate) enum LessonAction {
    #[command(about = "Teach a durable lesson for a project")]
    Teach {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Numeric project ID")]
        project: u64,
        #[arg(long, help = "Lesson text to save for the project")]
        lesson: String,
    },
    #[command(about = "Recall applicable lessons and episodes for a project")]
    Recall {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Numeric project ID")]
        project: u64,
    },
}

#[derive(Subcommand)]
pub(crate) enum CommandAction {
    #[command(about = "Allow shell commands for one task")]
    Allow {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
        #[arg(
            long,
            help = "How many times the same command may fail in a row before the task's commands stop"
        )]
        limit: u32,
    },
    #[command(about = "Withdraw the command grant for a task")]
    Withdraw {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
    },
    #[command(about = "Run one shell command under a task's command grant")]
    Run {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
        #[arg(long, help = "Shell command to run in the task's run directory")]
        command: String,
    },
    #[command(about = "Read the recorded command grant and outputs for a task")]
    Record {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum HistoryAction {
    #[command(about = "Pin a task so retention keeps it")]
    Pin {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
    },
    #[command(about = "Record a task's close timestamp")]
    Close {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
        #[arg(long, help = "Close timestamp in Unix milliseconds")]
        at: u64,
    },
    #[command(about = "Delete closed, unpinned, unblocked tasks older than cutoff")]
    Retain {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Cutoff timestamp in Unix milliseconds")]
        cutoff: u64,
        #[arg(long, help = "Confirm deletion of expired tasks")]
        confirm: bool,
    },
    #[command(about = "Export scrubbed task history as JSON")]
    Export {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum ArtifactAction {
    #[command(about = "Share a file or image from the task's project folder")]
    Share {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
        #[arg(
            long,
            help = "Relative path inside the project folder; .env files and .git are refused"
        )]
        name: String,
    },
    #[command(about = "Read a shared artifact and its metadata")]
    Open {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
        #[arg(long, help = "Shared artifact name")]
        name: String,
    },
}

#[derive(Args)]
pub(crate) struct RepositoriesArgs {
    #[arg(long, help = STATE_HELP)]
    pub state: Option<PathBuf>,
    #[arg(long, help = "Numeric project ID")]
    pub project: u64,
}

#[derive(Args)]
pub(crate) struct GitArgs {
    #[arg(long, help = STATE_HELP)]
    pub state: Option<PathBuf>,
    #[arg(long, help = "Numeric project ID")]
    pub project: u64,
    #[arg(long, help = "Repository index within the project")]
    pub repository: u64,
    #[arg(long, help = "Expected selection revision for the repository")]
    pub revision: u64,
    #[arg(
        long,
        help = "Run a command that discards work, such as reset --hard, clean or a forced push"
    )]
    pub confirm: bool,
    #[arg(
        trailing_var_arg = true,
        allow_hyphen_values = true,
        required = true,
        help = "Git subcommand and its arguments, after --"
    )]
    pub arguments: Vec<String>,
}

#[derive(Subcommand)]
pub(crate) enum SpecAction {
    #[command(about = "Publish content to a project's configured living spec")]
    Publish {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Numeric project ID")]
        project: u64,
        #[arg(long, help = "Unique update identifier for idempotency")]
        update: String,
        #[arg(long, default_value = "", help = "Expected base content digest")]
        base: String,
        #[arg(long, conflicts_with = "file", help = "Spec content text")]
        content: Option<String>,
        #[arg(long, help = "Read spec content from a UTF-8 file")]
        file: Option<PathBuf>,
    },
    #[command(about = "Record a criterion, check result, or finish a task")]
    Evidence {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Task ID")]
        task: String,
        #[arg(long, help = "Criterion text to require on the task")]
        criterion: Option<String>,
        #[arg(long, help = "Check output or summary to record")]
        check: Option<String>,
        #[arg(long, help = "Mark the task finished after recording evidence")]
        finish: bool,
    },
    #[command(about = "Record a user correction for preference suggestions")]
    Correction {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Numeric project ID")]
        project: u64,
        #[arg(long, help = "Correction text")]
        text: String,
        #[arg(long, help = "Evidence supporting the correction")]
        evidence: String,
    },
    #[command(about = "Record a task failure for guard suggestions")]
    Failure {
        #[arg(long, help = STATE_HELP)]
        state: Option<PathBuf>,
        #[arg(long, help = "Numeric project ID")]
        project: u64,
        #[arg(long, help = "Failure summary")]
        text: String,
        #[arg(long, help = "Evidence supporting the failure")]
        evidence: String,
        #[arg(long, help = "Whether the failure is reproducible")]
        reproducible: bool,
    },
}

pub(crate) fn lesson_request(action: LessonAction) -> (Option<PathBuf>, LocalRequest) {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    match action {
        LessonAction::Teach {
            state,
            project,
            lesson,
        } => (state, LocalRequest::TeachLesson { project, lesson }),
        LessonAction::Recall { state, project } => (state, LocalRequest::RecallLessons { project }),
    }
}

pub(crate) fn command_request(action: CommandAction) -> (Option<PathBuf>, LocalRequest) {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    match action {
        CommandAction::Allow { state, task, limit } => {
            (state, LocalRequest::AllowCommands { task, limit })
        }
        CommandAction::Withdraw { state, task } => (state, LocalRequest::WithdrawCommands { task }),
        CommandAction::Run {
            state,
            task,
            command,
        } => (state, LocalRequest::RunCommand { task, command }),
        CommandAction::Record { state, task } => (state, LocalRequest::CommandRecord { task }),
    }
}

pub(crate) fn history_request(action: HistoryAction) -> (Option<PathBuf>, LocalRequest) {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    match action {
        HistoryAction::Pin { state, task } => (state, LocalRequest::PinTask { task }),
        HistoryAction::Close { state, task, at } => (state, LocalRequest::CloseTask { task, at }),
        HistoryAction::Retain {
            state,
            cutoff,
            confirm,
        } => (
            state,
            LocalRequest::RetainTasks {
                cutoff,
                confirmed: confirm,
            },
        ),
        HistoryAction::Export { state } => (state, LocalRequest::ExportHistory),
    }
}

pub(crate) fn artifact_request(action: ArtifactAction) -> (Option<PathBuf>, LocalRequest) {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    match action {
        ArtifactAction::Share { state, task, name } => {
            (state, LocalRequest::ShareArtifact { task, name })
        }
        ArtifactAction::Open { state, task, name } => {
            (state, LocalRequest::OpenArtifact { task, name })
        }
    }
}

pub(crate) fn repositories_request(args: RepositoriesArgs) -> (Option<PathBuf>, LocalRequest) {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    (
        args.state,
        LocalRequest::ListRepositories {
            project: args.project,
        },
    )
}

pub(crate) fn git_request(args: GitArgs) -> (Option<PathBuf>, LocalRequest) {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    let target = GitTarget {
        project: ProjectId(args.project),
        repository: args.repository,
        revision: args.revision,
    };
    (
        args.state,
        LocalRequest::RunGit {
            target,
            arguments: args.arguments,
            confirmed: args.confirm,
        },
    )
}

pub(crate) fn spec_request(
    action: SpecAction,
) -> Result<(Option<PathBuf>, LocalRequest), RunError> {
    orbist_trace::skip!("Converts CLI arguments into a local service request");
    match action {
        SpecAction::Publish {
            state,
            project,
            update,
            base,
            content,
            file,
        } => {
            let body = match (content, file) {
                (Some(text), None) => text,
                (None, Some(path)) => fs::read_to_string(path)?,
                _ => {
                    return Err(io::Error::other("supply either --content or --file").into());
                }
            };
            Ok((
                state,
                LocalRequest::PublishSpec {
                    project,
                    update,
                    base,
                    content: body,
                },
            ))
        }
        SpecAction::Evidence {
            state,
            task,
            criterion,
            check,
            finish,
        } => Ok((
            state,
            LocalRequest::RecordEvidence {
                task,
                criterion,
                check,
                finish,
            },
        )),
        SpecAction::Correction {
            state,
            project,
            text,
            evidence,
        } => Ok((
            state,
            LocalRequest::NoteCorrection {
                project,
                correction: text,
                evidence,
            },
        )),
        SpecAction::Failure {
            state,
            project,
            text,
            evidence,
            reproducible,
        } => Ok((
            state,
            LocalRequest::NoteFailure {
                project,
                failure: text,
                evidence,
                reproducible,
            },
        )),
    }
}
