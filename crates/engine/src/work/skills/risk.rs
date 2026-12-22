#[derive(Clone, Copy)]
struct FlagPolicy<'a> {
    short: &'a str,
    long_exact: &'a str,
    long_prefix: &'a str,
    allow_positional: bool,
    respect_double_dash: bool,
    allow_numeric_short: bool,
    short_digit_prefixes: &'a str,
    arg_prefix: &'a str,
    exact_single_dash: &'a str,
}

impl<'a> FlagPolicy<'a> {
    const fn basic(
        short: &'a str,
        long_exact: &'a str,
        long_prefix: &'a str,
        allow_positional: bool,
        respect_double_dash: bool,
    ) -> Self {
        orbist_trace::skip!("Const constructor for standard read-only command flag policies");
        Self {
            short,
            long_exact,
            long_prefix,
            allow_positional,
            respect_double_dash,
            allow_numeric_short: false,
            short_digit_prefixes: "",
            arg_prefix: "",
            exact_single_dash: "",
        }
    }
}

const FIND_SAFE: &str = "\
-name -iname -path -ipath -regex -iregex -type -maxdepth -mindepth -size -mtime -mmin \
-atime -amin -ctime -cmin -empty -readable -writable -executable -newer -perm -user -group \
-not -and -or -a -o -print -print0 -ls -prune -depth -follow -l -h -p";

const GIT_POLICIES: &[(&str, FlagPolicy<'static>)] = &[
    (
        "status",
        FlagPolicy::basic(
            "sbuz",
            "--short --branch --porcelain --untracked-files --ignored --show-stash --ahead-behind --no-ahead-behind",
            "--porcelain= --untracked-files=",
            true,
            true,
        ),
    ),
    (
        "log",
        FlagPolicy::basic(
            "n",
            "--oneline --stat --shortstat --numstat --graph --decorate --all --abbrev-commit --no-merges --merges --first-parent --reverse",
            "--max-count= --decorate= --author= --since= --until= --grep= --pretty= --format=",
            true,
            true,
        ),
    ),
    (
        "diff",
        FlagPolicy::basic(
            "uwbp",
            "--stat --shortstat --numstat --name-only --name-status --cached --staged --summary --check --no-color --color --ignore-all-space --ignore-space-change --no-index --patch",
            "--color= --unified=",
            true,
            true,
        ),
    ),
    (
        "show",
        FlagPolicy::basic(
            "su",
            "--stat --shortstat --numstat --name-only --name-status --no-patch --oneline --no-color --color",
            "--pretty= --format= --unified= --color=",
            true,
            true,
        ),
    ),
    (
        "branch",
        FlagPolicy::basic(
            "arv",
            "--all --remotes --list --show-current --no-color --color",
            "",
            false,
            false,
        ),
    ),
    (
        "rev-parse",
        FlagPolicy::basic(
            "",
            "--show-toplevel --git-dir --git-common-dir --abbrev-ref --short --verify --is-inside-work-tree --symbolic-full-name",
            "",
            true,
            true,
        ),
    ),
    (
        "ls-files",
        FlagPolicy::basic(
            "cmdoisz",
            "--cached --modified --deleted --others --ignored --exclude-standard --stage --error-unmatch",
            "",
            true,
            true,
        ),
    ),
    (
        "ls-tree",
        FlagPolicy::basic(
            "rdtlz",
            "--long --name-only --name-status --full-name --full-tree",
            "",
            true,
            true,
        ),
    ),
    (
        "blame",
        FlagPolicy::basic("lnsew", "--line-porcelain --porcelain", "", true, true),
    ),
    (
        "describe",
        FlagPolicy::basic(
            "",
            "--tags --always --long --dirty --exact-match",
            "--abbrev= --match=",
            true,
            true,
        ),
    ),
    (
        "shortlog",
        FlagPolicy::basic("sne", "--summary --numbered --email --all", "", true, true),
    ),
    (
        "grep",
        FlagPolicy::basic(
            "nivwlcefhz",
            "--line-number --ignore-case --invert-match --word-regexp --files-with-matches --files-without-match --count --extended-regexp --fixed-strings --cached --untracked --no-index --heading --break",
            "",
            true,
            true,
        ),
    ),
    ("cat-file", FlagPolicy::basic("tspe", "", "", true, true)),
];

const HEAD_TAIL_POLICY: FlagPolicy<'static> = FlagPolicy {
    short: "qvznc",
    long_exact: "--lines --bytes --quiet --silent --verbose --zero-terminated",
    long_prefix: "--lines= --bytes=",
    allow_positional: true,
    respect_double_dash: true,
    allow_numeric_short: true,
    short_digit_prefixes: "nc",
    arg_prefix: "",
    exact_single_dash: "",
};

const COMMAND_POLICIES: &[(&str, FlagPolicy<'static>)] = &[
    (
        "ls",
        FlagPolicy::basic(
            "lah1rtsdfinpqgkmucx",
            "--all --almost-all --human-readable --reverse --recursive --directory --classify --color --group-directories-first --full-time --no-group --numeric-uid-gid --size",
            "--color=",
            true,
            true,
        ),
    ),
    (
        "cat",
        FlagPolicy::basic(
            "nbestvau",
            "--number --number-nonblank --show-ends --squeeze-blank --show-tabs --show-nonprinting --show-all",
            "",
            true,
            true,
        ),
    ),
    ("head", HEAD_TAIL_POLICY),
    ("tail", HEAD_TAIL_POLICY),
    (
        "wc",
        FlagPolicy::basic(
            "lwcm",
            "--lines --words --bytes --chars --max-line-length",
            "",
            true,
            true,
        ),
    ),
    (
        "grep",
        FlagPolicy::basic(
            "ivnclrefgpwxhqsaizbma",
            "--ignore-case --invert-match --line-number --count --files-with-matches --files-without-match --recursive --extended-regexp --fixed-strings --word-regexp --line-regexp --only-matching --with-filename --no-filename --quiet --silent --no-messages --color",
            "--color= --include= --exclude= --exclude-dir= --max-count= --after-context= --before-context= --context=",
            true,
            true,
        ),
    ),
    (
        "rg",
        FlagPolicy::basic(
            "isvnclfwxohquapabcmtgdl",
            "--hidden --no-ignore --files --files-with-matches --files-without-match --count --line-number --no-line-number --ignore-case --smart-case --case-sensitive --invert-match --fixed-strings --word-regexp --line-regexp --only-matching --with-filename --no-filename --quiet --json --stats",
            "--color= --glob= --iglob= --type= --type-not= --max-depth= --max-count= --after-context= --before-context= --context= --sort= --sortr=",
            true,
            true,
        ),
    ),
    (
        "find",
        FlagPolicy {
            exact_single_dash: FIND_SAFE,
            ..FlagPolicy::basic("", "", "", true, false)
        },
    ),
    (
        "pwd",
        FlagPolicy::basic("lp", "--logical --physical", "", false, false),
    ),
    ("which", FlagPolicy::basic("as", "", "", true, true)),
    (
        "stat",
        FlagPolicy::basic(
            "ltfc",
            "--dereference --terse --file-system",
            "--format= --printf=",
            true,
            true,
        ),
    ),
    (
        "file",
        FlagPolicy::basic(
            "bilhznks",
            "--brief --mime --mime-type --mime-encoding --dereference --no-dereference --uncompress --no-pad --keep-going --special-files",
            "",
            true,
            true,
        ),
    ),
    (
        "tree",
        FlagPolicy::basic(
            "adfilncpughsdfqrtlp",
            "--noreport --dirsfirst",
            "--sort= --charset=",
            true,
            true,
        ),
    ),
    (
        "date",
        FlagPolicy {
            arg_prefix: "+",
            exact_single_dash: "-u -r -i",
            ..FlagPolicy::basic(
                "",
                "--utc --universal --rfc-email --iso-8601",
                "--iso-8601= --rfc-3339=",
                false,
                false,
            )
        },
    ),
    ("whoami", FlagPolicy::basic("", "", "", false, false)),
    (
        "hostname",
        FlagPolicy::basic(
            "sfid",
            "--short --fqdn --ip-address --all-ip-addresses --domain",
            "",
            false,
            false,
        ),
    ),
    (
        "uname",
        FlagPolicy::basic(
            "asnrvmpo",
            "--all --kernel-name --nodename --kernel-release --machine",
            "",
            false,
            false,
        ),
    ),
    (
        "id",
        FlagPolicy::basic("ugnr", "--user --group --name --real", "", true, false),
    ),
    (
        "df",
        FlagPolicy::basic(
            "htik",
            "--human-readable --print-type --inodes",
            "",
            true,
            true,
        ),
    ),
    (
        "du",
        FlagPolicy::basic(
            "shack",
            "--summarize --human-readable --all --total",
            "--max-depth=",
            true,
            true,
        ),
    ),
    (
        "basename",
        FlagPolicy::basic("az", "--multiple --zero", "", true, true),
    ),
    ("dirname", FlagPolicy::basic("z", "--zero", "", true, true)),
    (
        "realpath",
        FlagPolicy::basic(
            "emsqz",
            "--canonicalize-existing --canonicalize-missing --strip --quiet --zero",
            "",
            true,
            true,
        ),
    ),
    (
        "readlink",
        FlagPolicy::basic(
            "femnqz",
            "--canonicalize --canonicalize-existing --no-newline --quiet --zero",
            "",
            true,
            true,
        ),
    ),
    (
        "lsblk",
        FlagPolicy::basic(
            "afjlno",
            "--all --fs --json --list --nodeps",
            "",
            true,
            true,
        ),
    ),
    (
        "diff",
        FlagPolicy::basic(
            "uqrnwb",
            "--unified --brief --recursive --ignore-all-space --ignore-space-change",
            "--unified=",
            true,
            true,
        ),
    ),
    (
        "cmp",
        FlagPolicy::basic("ls", "--verbose --quiet --silent", "", true, true),
    ),
    (
        "sha256sum",
        FlagPolicy::basic("ct", "--check --text --binary", "", true, true),
    ),
    (
        "md5sum",
        FlagPolicy::basic("ct", "--check --text --binary", "", true, true),
    ),
    ("echo", FlagPolicy::basic("ne", "", "", true, false)),
    ("printf", FlagPolicy::basic("", "", "", true, true)),
];

#[must_use]
pub fn classify_step_risk(step: &str) -> &'static str {
    orbist_trace::skip!("Pure allowlist risk classifier for skill preview steps");
    let lower = step.to_ascii_lowercase();
    let secrets = [
        "secret",
        "token",
        "password",
        "credential",
        "keychain",
        "keyring",
        "vault",
        "api key",
        "api_key",
    ];
    if secrets.iter().any(|word| lower.contains(word)) {
        return "secrets";
    }
    let network = [
        "curl ",
        "wget ",
        "ssh ",
        "scp ",
        "rsync ",
        "nc ",
        "netcat ",
        "http://",
        "https://",
        "fetch",
        "webhook",
        "deploy",
        "git push",
        "git fetch",
        "git pull",
        "git clone",
        "gh ",
        "open pr",
        "publish",
        "upload",
        "send ",
    ];
    if network.iter().any(|word| lower.contains(word)) || lower.trim() == "gh" {
        return "network";
    }
    if is_allowlisted_read_only(&lower) {
        return "read-only";
    }
    "writes"
}

fn has_shell_composition(lower: &str) -> bool {
    orbist_trace::skip!("Rejects pipes, redirects, chaining, subshells and substitutions");
    lower.contains("${") || lower.chars().any(composes)
}

const fn composes(ch: char) -> bool {
    orbist_trace::skip!("Pure check of one character that can chain or nest commands");
    matches!(
        ch,
        '|' | '>' | '<' | ';' | '&' | '(' | ')' | '`' | '\n' | '\r'
    )
}

fn token_in(list: &str, needle: &str) -> bool {
    orbist_trace::skip!("Zero-allocation lookup in a whitespace-delimited allowlist");
    list.split_ascii_whitespace().any(|item| item == needle)
}

fn flags_ok(args: &[&str], policy: &FlagPolicy<'_>) -> bool {
    orbist_trace::skip!("Unified allowlist flag scanner for read-only commands");
    let mut after_dd = false;
    for arg in args {
        if policy.respect_double_dash && !after_dd && *arg == "--" {
            after_dd = true;
            continue;
        }
        if after_dd {
            if !policy.allow_positional {
                return false;
            }
            continue;
        }
        if !policy.arg_prefix.is_empty() && arg.starts_with(policy.arg_prefix) {
            continue;
        }
        if arg.starts_with("--") {
            let exact = token_in(policy.long_exact, arg);
            let prefixed = policy
                .long_prefix
                .split_ascii_whitespace()
                .any(|p| arg.starts_with(p));
            if !exact && !prefixed {
                return false;
            }
        } else if arg.starts_with('-') && *arg != "-" {
            if token_in(policy.exact_single_dash, arg) {
                continue;
            }
            let rest = &arg[1..];
            let numeric = policy.allow_numeric_short
                && !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_digit());
            let prefixed_digits = !policy.short_digit_prefixes.is_empty()
                && rest.len() > 1
                && rest.starts_with(|ch| policy.short_digit_prefixes.contains(ch))
                && rest[1..].bytes().all(|b| b.is_ascii_digit());
            let short_chars = !policy.short.is_empty()
                && !rest.is_empty()
                && rest.chars().all(|ch| policy.short.contains(ch));
            if !numeric && !prefixed_digits && !short_chars {
                return false;
            }
        } else if !policy.allow_positional {
            return false;
        }
    }
    true
}

fn lookup_policy<'a>(table: &'a [(&str, FlagPolicy<'a>)], cmd: &str) -> Option<&'a FlagPolicy<'a>> {
    orbist_trace::skip!("Looks up a read-only command policy by program or git subcommand");
    table.iter().find(|(name, _)| *name == cmd).map(|(_, p)| p)
}

fn is_allowlisted_read_only(lower: &str) -> bool {
    orbist_trace::skip!("Strict per-command and per-flag allowlist without shell composition");
    if has_shell_composition(lower) {
        return false;
    }
    let mut tokens = lower.split_whitespace();
    let Some(program) = tokens.next() else {
        return false;
    };
    let args: Vec<&str> = tokens.collect();
    if program == "git" {
        return args
            .split_first()
            .and_then(|(sub, rest)| lookup_policy(GIT_POLICIES, sub).map(|p| flags_ok(rest, p)))
            .unwrap_or(false);
    }
    lookup_policy(COMMAND_POLICIES, program).is_some_and(|p| flags_ok(&args, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_safe_read_only_commands() {
        for safe in [
            "ls -la",
            "cat README.md",
            "head -n 20 src/main.rs",
            "head -n20 src/main.rs",
            "head -20 src/main.rs",
            "tail -n 5 app.log",
            "wc -l Cargo.toml",
            "grep foo bar.txt",
            "rg pattern crates/",
            "find . -name '*.rs'",
            "pwd",
            "stat Cargo.toml",
            "date -u +%Y-%m-%d",
            "git status",
            "git log -n 5",
            "git diff HEAD~1",
            "git show HEAD",
            "git branch --show-current",
            "git rev-parse HEAD",
        ] {
            assert_eq!(classify_step_risk(safe), "read-only", "{safe}");
        }
    }

    #[test]
    fn rejects_unsafe_commands_flags_and_shell_composition() {
        for unsafe_step in [
            "mv a b",
            "chmod 755 script.sh",
            "chown root:root file",
            "git reset --hard HEAD",
            "kill -9 1234",
            "rm -rf target",
            "cp a b",
            "touch new.txt",
            "mkdir foo",
            "find . -name '*.tmp' -delete",
            "find . -exec sh -c id {} ;",
            "rg --pre=sh foo .",
            "git diff --output=out.patch",
            "git diff --ext-diff",
            "git grep -O vim foo",
            "git grep --open-files-in-pager=less foo",
            "tree -o out.txt",
            "rg --hostname-bin=sh foo .",
            "date -s yesterday",
            "date 12220000",
            "date -ur",
            "head -s foo",
            "file -C",
            "hostname evil",
            "git branch -D main",
            "git branch new-branch",
            "git -c core.pager=sh status",
            "Read PR #42",
            "FOO=bar ls",
            "",
            "   ",
            "cat a | head",
            "echo hi > out.txt",
            "cat < in.txt",
            "ls; pwd",
            "ls && pwd",
            "ls || pwd",
            "(ls)",
            "echo $(id)",
            "echo `id`",
            "echo ${HOME}",
            "ls\npwd",
            "ls &",
        ] {
            assert_ne!(
                classify_step_risk(unsafe_step),
                "read-only",
                "{unsafe_step:?}"
            );
        }
    }

    #[test]
    fn fuzz_checks_read_only_invariants() {
        let hazards = [
            "|", ">", "<", ";", "&&", "||", "(", ")", "$(", "${", "`", "\n", "\r", "&",
        ];
        for (cmd, _) in COMMAND_POLICIES {
            for hazard in hazards {
                let sample = format!("{cmd} arg {hazard} tail");
                assert_ne!(classify_step_risk(&sample), "read-only", "{sample:?}");
            }
        }
        for (sub, _) in GIT_POLICIES {
            for hazard in hazards {
                let sample = format!("git {sub} arg {hazard} tail");
                assert_ne!(classify_step_risk(&sample), "read-only", "{sample:?}");
            }
        }
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let alphabet: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789 _-./|><;&()$`\n";
        for _ in 0..2000 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let len = ((seed >> 32) % 32) as usize + 1;
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                s.push(alphabet[((seed >> 40) as usize) % alphabet.len()] as char);
            }
            if classify_step_risk(&s) == "read-only" {
                let lower = s.to_ascii_lowercase();
                assert!(!has_shell_composition(&lower), "{s:?}");
                let first = lower.split_whitespace().next().unwrap_or("");
                assert!(
                    first == "git" || lookup_policy(COMMAND_POLICIES, first).is_some(),
                    "unexpected read-only command: {s:?}"
                );
            }
        }
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn composes__operators_do_and_plain_arguments_do_not() {
        let ch: char = kani::any();
        let composed = composes(ch);
        let plain = ch.is_ascii_alphanumeric()
            | (ch == ' ')
            | (ch == '-')
            | (ch == '_')
            | (ch == '.')
            | (ch == '/')
            | (ch == '=')
            | (ch == ':');
        assert!(!(plain & composed));
        assert!(composed | (ch != '|') & (ch != '&') & (ch != ';') & (ch != '`'));
        assert!(composed | (ch != '<') & (ch != '>') & (ch != '(') & (ch != ')'));
        assert!(composed | (ch != '\n') & (ch != '\r'));
        kani::cover!(composed);
        kani::cover!(plain);
    }
}
