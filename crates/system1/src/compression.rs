use super::{Output, PrunePolicy, Tool, valid_ranges};
use std::{cmp::Reverse, collections::BTreeSet, ops::Range};

fn plain(bytes: &[u8]) -> Option<&str> {
    let s = std::str::from_utf8(bytes).ok()?;
    (!s.trim_start().starts_with(['{', '[', '<'])
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\x1b')))
    .then_some(s)
}
fn normalized(s: &str) -> String {
    orbist_trace::skip!("Normalizes output without recording its contents");
    if s.is_ascii() && !s.contains('\x1b') {
        return s.trim().to_ascii_lowercase();
    }
    let mut chars = s.trim().chars().peekable();
    let mut clean = String::new();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.next_if_eq(&'[').is_some() {
            chars.find(|ch| ('@'..='~').contains(ch));
        } else {
            clean.extend(c.to_lowercase());
        }
    }
    clean
}
fn diagnostic(line: &str) -> bool {
    orbist_trace::skip!("Classifies diagnostic lines without recording output");
    line.contains("error")
        || line.contains("warn")
        || line.contains("fail")
        || line.contains("panic")
        || line.contains("fatal")
        || line.contains("backtrace")
        || line.contains("traceback")
        || line.contains("exception")
        || line.contains("stack")
        || line.contains("caused by")
        || line.contains("assert")
        || line.contains(" at ")
        || line.as_bytes().windows(2).any(|pair| {
            pair[0] == b':' && pair[1].is_ascii_digit()
                || pair[0].is_ascii_digit() && pair[1] == b':'
        })
}
#[must_use]
pub fn compress(original: &Output, target_bytes: u32, spans: Option<&[Range<u32>]>) -> Output {
    orbist_trace::skip!("Keeps mandatory lines without logging private command output");
    let (Some(out), Some(err)) = (plain(&original.stdout), plain(&original.stderr)) else {
        return original.clone();
    };
    let target = target_bytes as usize;
    if out.len() + err.len() <= target {
        return original.clone();
    }
    let stdout: Vec<_> = out.split_inclusive('\n').collect();
    let stderr: Vec<_> = err.split_inclusive('\n').collect();
    compress_lines([&stdout, &stderr], original.exit, target, spans)
}
fn compress_lines(
    lines: [&[&str]; 2],
    exit: Option<i32>,
    target: usize,
    spans: Option<&[Range<u32>]>,
) -> Output {
    orbist_trace::skip!("Selects output lines without recording their text");
    let count = lines[0].len() + lines[1].len();
    let spans = spans.filter(|rs| valid_ranges(rs) && rs.iter().all(|r| r.end as usize <= count));
    let mut remaining = target;
    let mut index = 0usize;
    let mut optional = vec![];
    let mut keep = vec![false; count];
    for stream in &lines {
        let mut previous = String::new();
        let mut stack = false;
        for (i, line) in stream.iter().enumerate() {
            let clean = normalized(line);
            stack = clean.contains("backtrace")
                || clean.contains("traceback")
                || clean.contains("stack")
                || (stack && !clean.is_empty());
            let chosen = spans.is_some_and(|rs| {
                rs.get(rs.partition_point(|r| r.end as usize <= index))
                    .is_some_and(|r| r.start as usize <= index)
            });
            if i == 0 || i + 1 == stream.len() || stack || diagnostic(&clean) || chosen {
                keep[index] = true;
                remaining = remaining.saturating_sub(line.len());
            } else if spans.is_none() && clean != previous {
                optional.push((index, line.len()));
            }
            previous = clean;
            index += 1;
        }
    }
    for (i, size) in optional {
        if size <= remaining {
            keep[i] = true;
            remaining -= size;
        }
    }
    let mut mask = keep.into_iter();
    let [stdout, stderr] = lines.map(|v| {
        v.iter()
            .copied()
            .filter(|_| mask.next() == Some(true))
            .collect::<String>()
            .into_bytes()
    });
    Output {
        stdout,
        stderr,
        exit,
    }
}
#[must_use]
pub fn prune(tools: &[Tool], policy: &PrunePolicy) -> Vec<usize> {
    let mut left = policy.max_bytes;
    let mut selected = vec![false; tools.len()];
    let mut ranked = vec![];
    for (i, t) in tools.iter().enumerate() {
        if policy.called.contains(&t.name) || policy.required.contains(&t.name) {
            selected[i] = true;
            left = left.saturating_sub(t.schema_bytes);
        } else {
            ranked.push((Reverse(t.relevance), &t.name, i));
        }
    }
    ranked.sort_unstable();
    for (_, _, i) in ranked {
        if let Some(next) = left.checked_sub(tools[i].schema_bytes) {
            selected[i] = true;
            left = next;
        }
    }
    (0..tools.len()).filter(|&i| selected[i]).collect()
}
fn terms(text: &str) -> BTreeSet<String> {
    orbist_trace::skip!("Extracts distinct whole words without logging their contents");
    let mut words = BTreeSet::new();
    words.extend(
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.len() >= 3)
            .map(str::to_owned),
    );
    words
}
#[must_use]
pub fn relevance(context: &str, name: &str, description: &str) -> u32 {
    orbist_trace::skip!("Only the number of matching terms contributes to the rank");
    let wanted = terms(context);
    let offered = terms(&[name, " ", description].concat());
    u32::try_from(offered.iter().filter(|word| wanted.contains(*word)).count()).unwrap_or(u32::MAX)
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn plain__structured_and_binary_data_are_opaque() {
        let ch: u8 = kani::any();
        let bytes = [ch];
        let accepted = super::plain(&bytes).is_some();
        let allowed = matches!(ch, b'\t' | b'\n' | b'\r' | 27 | 32..=126)
            && !matches!(ch, b'{' | b'[' | b'<');
        assert_eq!(accepted, allowed);
        kani::cover!(accepted && ch == 27);
        kani::cover!(!accepted && ch == 255);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn normalized__case_and_ansi_do_not_mask_diagnostics() {
        assert_eq!(super::normalized(" A "), "a");
        assert_eq!(super::normalized("\x1b[31mA"), "a");
    }

    #[kani::proof]
    #[kani::unwind(13)]
    fn diagnostic__warnings_failures_and_source_locations_are_mandatory() {
        assert!(super::diagnostic("warn"));
        assert!(super::diagnostic("fail"));
        assert!(super::diagnostic("error"));
        assert!(super::diagnostic("a:4"));
        assert!(!super::diagnostic("ok"));
    }

    fn output(stdout: &[u8], stderr: &[u8]) -> Output {
        Output {
            stdout: stdout.into(),
            stderr: stderr.into(),
            exit: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn compress__opaque_stream_keeps_both_streams_and_exit() {
        let original = output(&[0xff], b"e");
        let result = super::compress(&original, kani::any(), None);
        assert_eq!(result, original);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn compress__nonempty_head_survives_zero_target() {
        let original = output(b"a", b"");
        assert_eq!(super::compress(&original, 0, None), original);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn compress_lines__head_tail_and_diagnostics_survive_a_zero_target() {
        let original = output(b"a\nwarn\nb", b"e");
        let result =
            super::compress_lines([&["a\n", "warn\n", "b"], &["e"]], original.exit, 0, None);
        assert_eq!(result, original);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn compress_lines__valid_spans_cannot_replace_mandatory_lines() {
        let original = output(b"a\nx\nb", b"");
        let keep = kani::any();
        let spans = [if keep { 1..2 } else { 2..1 }];
        let result =
            super::compress_lines([&["a\n", "x\n", "b"], &[]], original.exit, 0, Some(&spans));
        assert_eq!(result.exit, original.exit);
        assert!(result.stderr.is_empty());
        assert_eq!(
            result.stdout.as_slice(),
            if keep { &b"a\nx\nb"[..] } else { &b"a\nb"[..] }
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn prune__called_tools_survive_over_budget() {
        let tools = [
            Tool {
                name: "a".into(),
                schema_bytes: kani::any(),
                relevance: 0,
            },
            Tool {
                name: "b".into(),
                schema_bytes: kani::any(),
                relevance: u32::MAX,
            },
        ];
        let policy = PrunePolicy {
            max_bytes: kani::any(),
            required: vec![],
            called: vec!["a".into()],
        };
        let result = super::prune(&tools, &policy);
        assert_eq!(result[0], 0);
        let room = policy.max_bytes.saturating_sub(tools[0].schema_bytes);
        assert_eq!(result.contains(&1), tools[1].schema_bytes <= room);
        kani::cover!(policy.max_bytes < tools[0].schema_bytes && result.len() == 1);
        kani::cover!(result.len() == 2 && tools[1].schema_bytes > 0);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn prune__required_tools_survive_over_budget() {
        let tools = [
            Tool {
                name: "a".into(),
                schema_bytes: kani::any(),
                relevance: 0,
            },
            Tool {
                name: "b".into(),
                schema_bytes: kani::any(),
                relevance: u32::MAX,
            },
        ];
        let policy = PrunePolicy {
            max_bytes: kani::any(),
            required: vec!["a".into()],
            called: vec![],
        };
        let result = super::prune(&tools, &policy);
        assert_eq!(result[0], 0);
        let room = policy.max_bytes.saturating_sub(tools[0].schema_bytes);
        assert_eq!(result.contains(&1), tools[1].schema_bytes <= room);
        kani::cover!(policy.max_bytes < tools[0].schema_bytes && result.len() == 1);
        kani::cover!(result.len() == 2 && tools[1].schema_bytes > 0);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn prune__higher_relevance_then_name_breaks_a_budget_tie() {
        let tools = [
            Tool {
                name: "b".into(),
                schema_bytes: 1,
                relevance: kani::any(),
            },
            Tool {
                name: "a".into(),
                schema_bytes: 1,
                relevance: kani::any(),
            },
        ];
        let policy = PrunePolicy {
            max_bytes: 1,
            required: Vec::new(),
            called: Vec::new(),
        };
        let result = super::prune(&tools, &policy);
        assert_eq!(result.len(), 1);
        assert_eq!(
            result[0],
            usize::from(tools[1].relevance >= tools[0].relevance)
        );
        kani::cover!(tools[0].relevance == tools[1].relevance);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn terms__only_whole_terms_of_at_least_three_bytes() {
        let words = super::terms("ABC");
        assert_eq!(words.len(), 1);
        assert!(words.contains("abc"));
        let short = super::terms("xy");
        assert!(short.is_empty());
        std::mem::forget((words, short));
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn relevance__counts_only_shared_terms() {
        assert_eq!(super::relevance("abc", "ABC", ""), 1);
        assert_eq!(super::relevance("abc", "x", ""), 0);
    }
}
