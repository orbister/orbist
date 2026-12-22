use std::fmt;

const SUBCOMMANDS: &[&str] = &[
    "add",
    "blame",
    "branch",
    "checkout",
    "cherry-pick",
    "clean",
    "commit",
    "describe",
    "diff",
    "fetch",
    "grep",
    "log",
    "ls-files",
    "merge",
    "mv",
    "pull",
    "push",
    "rebase",
    "remote",
    "reset",
    "restore",
    "rev-parse",
    "revert",
    "rm",
    "shortlog",
    "show",
    "stash",
    "status",
    "switch",
    "tag",
];

const PROGRAM_OPTIONS: &[&str] = &[
    "upload-pack",
    "receive-pack",
    "exec",
    "exec-path",
    "ext-diff",
    "open-files-in-pager",
    "output",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitLoss {
    TrackedChanges,
    UntrackedFiles,
    RemoteCommits,
    BranchCommits,
    Stashes,
    WorkingChanges,
}

impl fmt::Display for GitLoss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        orbist_trace::skip!("Pure wording of a Git loss for a refusal");
        f.write_str(match self {
            Self::TrackedChanges => "uncommitted changes to tracked files",
            Self::UntrackedFiles => "untracked files",
            Self::RemoteCommits => "remote commits that the pushed branch does not contain",
            Self::BranchCommits => "commits that only this branch contains",
            Self::Stashes => "stashed changes",
            Self::WorkingChanges => "uncommitted changes in the working tree",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GitEffect {
    Keeps,
    Discards(GitLoss),
    OverChanges,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GitRefusal {
    Empty,
    GlobalOption(String),
    Subcommand(String),
    ProgramOption(String),
    Unconfirmed { command: String, loss: GitLoss },
}

impl fmt::Display for GitRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        orbist_trace::skip!("Pure wording of a Git refusal; the caller records the outcome");
        match self {
            Self::Empty => f.write_str("name a Git subcommand"),
            Self::GlobalOption(option) => write!(
                f,
                "{option} is a Git option; start with a subcommand such as status or log"
            ),
            Self::Subcommand(name) => write!(f, "git {name} is not an allowed subcommand"),
            Self::ProgramOption(option) => {
                write!(
                    f,
                    "{option} runs another program or writes outside the repository"
                )
            }
            Self::Unconfirmed { command, loss } => write!(
                f,
                "git {command} discards {loss}; repeat with --confirm to continue"
            ),
        }
    }
}

impl std::error::Error for GitRefusal {}

fn long_name(argument: &str) -> Option<&str> {
    orbist_trace::skip!("Pure option parsing over Git arguments");
    let name = argument.strip_prefix("--")?;
    Some(name.split_once('=').map_or(name, |(name, _)| name))
}

fn is_long(argument: &str, option: &str) -> bool {
    orbist_trace::skip!("Pure option matching over Git arguments");
    long_name(argument).is_some_and(|name| !name.is_empty() && option.starts_with(name))
}

fn short_cluster(argument: &str) -> Option<&str> {
    orbist_trace::skip!("Pure option parsing over Git arguments");
    argument
        .strip_prefix('-')
        .filter(|rest| !rest.is_empty() && !rest.starts_with('-'))
}

fn has_short(argument: &str, letter: char) -> bool {
    orbist_trace::skip!("Pure option matching over Git arguments");
    short_cluster(argument).is_some_and(|cluster| cluster.contains(letter))
}

pub fn classify_git(arguments: &[&str]) -> Result<GitEffect, GitRefusal> {
    orbist_trace::skip!("Pure Git argument classification; the service records the outcome");
    let Some((&command, rest)) = arguments.split_first() else {
        return Err(GitRefusal::Empty);
    };
    if command.starts_with('-') {
        return Err(GitRefusal::GlobalOption(command.to_owned()));
    }
    if !SUBCOMMANDS.contains(&command) {
        return Err(GitRefusal::Subcommand(command.to_owned()));
    }
    let options: Vec<&str> = rest
        .iter()
        .copied()
        .take_while(|argument| *argument != "--")
        .filter(|argument| argument.starts_with('-'))
        .collect();
    let positional: Vec<&str> = rest
        .iter()
        .copied()
        .take_while(|argument| *argument != "--")
        .filter(|argument| !argument.starts_with('-'))
        .collect();
    for option in &options {
        let negated = option.starts_with("--no-");
        let program = !negated && PROGRAM_OPTIONS.iter().any(|name| is_long(option, name));
        let short = (command == "rebase" && has_short(option, 'x'))
            || (command == "grep" && has_short(option, 'O'));
        if program || short {
            return Err(GitRefusal::ProgramOption((*option).to_owned()));
        }
    }
    let any = |test: &dyn Fn(&str) -> bool| options.iter().any(|option| test(option));
    let long = |name: &'static str| move |option: &str| is_long(option, name);
    let short = |letter: char| move |option: &str| has_short(option, letter);
    let effect = match command {
        "reset" if any(&long("hard")) => GitEffect::Discards(GitLoss::TrackedChanges),
        "clean" if !any(&long("dry-run")) && !any(&short('n')) => {
            GitEffect::Discards(GitLoss::UntrackedFiles)
        }
        "push"
            if any(&long("force"))
                || any(&long("force-with-lease"))
                || any(&long("mirror"))
                || any(&long("delete"))
                || any(&long("prune"))
                || any(&short('f'))
                || any(&short('d'))
                || positional
                    .iter()
                    .skip(1)
                    .any(|refspec| refspec.starts_with(['+', ':'])) =>
        {
            GitEffect::Discards(GitLoss::RemoteCommits)
        }
        "branch"
            if any(&short('D'))
                || any(&short('M'))
                || any(&short('C'))
                || ((any(&long("delete")) || any(&short('d')))
                    && (any(&long("force")) || any(&short('f')))) =>
        {
            GitEffect::Discards(GitLoss::BranchCommits)
        }
        "stash" if matches!(positional.first(), Some(&("drop" | "clear" | "pop"))) => {
            GitEffect::Discards(GitLoss::Stashes)
        }
        "rm" if any(&long("force")) || any(&short('f')) => {
            GitEffect::Discards(GitLoss::TrackedChanges)
        }
        "checkout" | "restore" => GitEffect::OverChanges,
        "switch" if any(&long("discard-changes")) || any(&long("force")) || any(&short('f')) => {
            GitEffect::OverChanges
        }
        _ => GitEffect::Keeps,
    };
    Ok(effect)
}

pub fn admit_git(
    arguments: &[&str],
    working_changes: bool,
    confirmed: bool,
) -> Result<(), GitRefusal> {
    orbist_trace::skip!("Pure Git admission decision; the service records the outcome");
    let loss = match classify_git(arguments)? {
        GitEffect::Keeps => return Ok(()),
        GitEffect::OverChanges if !working_changes => return Ok(()),
        GitEffect::OverChanges => GitLoss::WorkingChanges,
        GitEffect::Discards(loss) => loss,
    };
    if confirmed {
        return Ok(());
    }
    Err(GitRefusal::Unconfirmed {
        command: arguments.join(" "),
        loss,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_options_before_the_subcommand_are_refused() {
        for option in [
            "-c",
            "-C",
            "--git-dir=/tmp",
            "--work-tree",
            "--exec-path=/tmp",
            "--config-env=core.pager=PAGER",
            "-p",
        ] {
            assert_eq!(
                classify_git(&[option, "status"]),
                Err(GitRefusal::GlobalOption(option.to_owned()))
            );
        }
        assert_eq!(classify_git(&[]), Err(GitRefusal::Empty));
    }

    #[test]
    fn only_ordinary_subcommands_run() {
        for command in [
            "config",
            "submodule",
            "bisect",
            "archive",
            "clone",
            "filter-branch",
        ] {
            assert_eq!(
                classify_git(&[command]),
                Err(GitRefusal::Subcommand(command.to_owned()))
            );
        }
        assert_eq!(classify_git(&["status"]), Ok(GitEffect::Keeps));
        assert_eq!(
            classify_git(&["log", "--oneline", "-5"]),
            Ok(GitEffect::Keeps)
        );
    }

    #[test]
    fn options_that_run_programs_are_refused_even_abbreviated() {
        for arguments in [
            &["fetch", "--upload-pack=touch /tmp/x", "origin"][..],
            &["pull", "--upload-p", "sh"][..],
            &["push", "--receive-pack=sh", "origin"][..],
            &["push", "--exec=sh", "origin"][..],
            &["rebase", "-x", "sh", "main"][..],
            &["rebase", "-ix", "sh"][..],
            &["rebase", "--exec", "sh"][..],
            &["grep", "-O", "x"][..],
            &["diff", "--ext-diff"][..],
            &["log", "--output=/etc/passwd"][..],
        ] {
            assert!(
                matches!(classify_git(arguments), Err(GitRefusal::ProgramOption(_))),
                "{arguments:?}"
            );
        }
        assert_eq!(
            classify_git(&["diff", "--no-ext-diff"]),
            Ok(GitEffect::Keeps)
        );
        assert_eq!(
            classify_git(&["log", "--", "--output=x"]),
            Ok(GitEffect::Keeps)
        );
    }

    #[test]
    fn destructive_commands_name_their_loss() {
        let table: &[(&[&str], GitEffect)] = &[
            (
                &["reset", "--hard"],
                GitEffect::Discards(GitLoss::TrackedChanges),
            ),
            (
                &["reset", "--ha", "HEAD~1"],
                GitEffect::Discards(GitLoss::TrackedChanges),
            ),
            (&["reset", "HEAD~1"], GitEffect::Keeps),
            (
                &["clean", "-fd"],
                GitEffect::Discards(GitLoss::UntrackedFiles),
            ),
            (&["clean", "-n"], GitEffect::Keeps),
            (
                &["push", "--force"],
                GitEffect::Discards(GitLoss::RemoteCommits),
            ),
            (
                &["push", "-f", "origin", "main"],
                GitEffect::Discards(GitLoss::RemoteCommits),
            ),
            (
                &["push", "origin", "+main"],
                GitEffect::Discards(GitLoss::RemoteCommits),
            ),
            (
                &["push", "origin", ":old"],
                GitEffect::Discards(GitLoss::RemoteCommits),
            ),
            (
                &["push", "--force-with-lease"],
                GitEffect::Discards(GitLoss::RemoteCommits),
            ),
            (&["push", "origin", "main"], GitEffect::Keeps),
            (
                &["branch", "-D", "topic"],
                GitEffect::Discards(GitLoss::BranchCommits),
            ),
            (
                &["branch", "-d", "-f", "topic"],
                GitEffect::Discards(GitLoss::BranchCommits),
            ),
            (&["branch", "-d", "topic"], GitEffect::Keeps),
            (&["stash", "drop"], GitEffect::Discards(GitLoss::Stashes)),
            (&["stash"], GitEffect::Keeps),
            (
                &["rm", "-f", "a"],
                GitEffect::Discards(GitLoss::TrackedChanges),
            ),
            (&["checkout", "--", "a"], GitEffect::OverChanges),
            (&["restore", "a"], GitEffect::OverChanges),
            (
                &["switch", "--discard-changes", "main"],
                GitEffect::OverChanges,
            ),
            (&["switch", "main"], GitEffect::Keeps),
        ];
        for (arguments, effect) in table {
            assert_eq!(classify_git(arguments), Ok(*effect), "{arguments:?}");
        }
    }

    #[test]
    fn destructive_commands_need_confirmation() {
        assert_eq!(
            admit_git(&["reset", "--hard"], false, false),
            Err(GitRefusal::Unconfirmed {
                command: "reset --hard".to_owned(),
                loss: GitLoss::TrackedChanges,
            })
        );
        assert_eq!(admit_git(&["reset", "--hard"], false, true), Ok(()));
        assert_eq!(admit_git(&["checkout", "--", "a"], false, false), Ok(()));
        assert_eq!(
            admit_git(&["checkout", "--", "a"], true, false),
            Err(GitRefusal::Unconfirmed {
                command: "checkout -- a".to_owned(),
                loss: GitLoss::WorkingChanges,
            })
        );
        assert_eq!(
            admit_git(&["checkout", "--", "a"], true, false)
                .unwrap_err()
                .to_string(),
            "git checkout -- a discards uncommitted changes in the working tree; repeat with --confirm to continue"
        );
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    use std::fmt::{Display, Write};

    #[kani::proof]
    #[kani::unwind(40)]
    fn git_loss_fmt__names_loss() {
        let loss = if kani::any() {
            GitLoss::Stashes
        } else {
            GitLoss::UntrackedFiles
        };
        let message = fmt::from_fn(|f| GitLoss::fmt(&loss, f));
        let mut output = String::new();
        assert!(write!(&mut output, "{message}").is_ok());
        assert_eq!(
            output,
            if loss == GitLoss::Stashes {
                "stashed changes"
            } else {
                "untracked files"
            }
        );
    }

    #[kani::proof]
    #[kani::unwind(40)]
    fn git_refusal_fmt__empty_command() {
        let message = fmt::from_fn(|f| GitRefusal::fmt(&GitRefusal::Empty, f));
        let mut output = String::new();
        assert!(write!(&mut output, "{message}").is_ok());
        assert_eq!(output, "name a Git subcommand");
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn long_name__drops_value() {
        assert_eq!(long_name("--a=b=c"), Some("a"));
        assert_eq!(long_name("-a"), None);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn is_long__nonempty_prefix() {
        assert!(is_long("--ha", "hard"));
        assert!(!is_long("--", "hard"));
        assert!(!is_long("--harder", "hard"));
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn short_cluster__single_dash() {
        assert_eq!(short_cluster("-ix"), Some("ix"));
        assert_eq!(short_cluster("-"), None);
        assert_eq!(short_cluster("--ix"), None);
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn has_short__cluster_membership() {
        assert!(has_short("-ix", 'x'));
        assert!(!has_short("-ix", 'f'));
        assert!(!has_short("--fx", 'x'));
        assert!(!has_short("--fx", 'f'));
    }

    #[kani::proof]
    #[kani::unwind(32)]
    fn classify_git__program_boundary() {
        assert!(matches!(
            classify_git(&["log", "--out=x"]),
            Err(GitRefusal::ProgramOption(_))
        ));
        assert_eq!(
            classify_git(&["log", "--", "--out=x"]),
            Ok(GitEffect::Keeps)
        );
    }

    const WORDS: &[&str] = &[
        "status",
        "reset",
        "--hard",
        "-c",
        "--upload-pack",
        "--",
        "push",
        "-f",
        "x",
        "checkout",
    ];

    #[kani::proof]
    #[kani::unwind(32)]
    fn admit_git__never_starts_with_an_option_or_skips_confirmation() {
        orbist_trace::skip!("Bounded proof harness; it records nothing");
        let length: usize = kani::any();
        kani::assume(length <= 3);
        let mut arguments = [""; 3];
        for slot in arguments.iter_mut().take(length) {
            let index: usize = kani::any();
            kani::assume(index < WORDS.len());
            *slot = WORDS[index];
        }
        let arguments = &arguments[..length];
        let changes: bool = kani::any();
        if admit_git(arguments, changes, false).is_ok() {
            kani::cover!(length == 3);
            assert!(!arguments[0].starts_with('-'));
            assert!(matches!(
                classify_git(arguments),
                Ok(GitEffect::Keeps) | Ok(GitEffect::OverChanges)
            ));
        }
    }
}
