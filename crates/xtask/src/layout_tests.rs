use std::path::Path;

use ra_ap_rustc_lexer::TokenKind;

const TESTS: &str = "crates/desktop/tests";

fn guessed_sizes(source: &str) -> Vec<usize> {
    let tokens: Vec<_> = super::rust_tokens(source)
        .scan(1, |line, (kind, text)| {
            let start = *line;
            *line += text.matches('\n').count();
            Some((kind, text, start))
        })
        .filter(|(kind, _, _)| *kind != TokenKind::Whitespace)
        .collect();
    let asserted_size = |at: usize| {
        let mut start = at;
        while start > 0 && (tokens[start - 1].0 == TokenKind::Ident || tokens[start - 1].1 == ".") {
            start -= 1;
        }
        at >= start + 5
            && matches!(tokens[at - 1].1, "width" | "height")
            && tokens[at - 3].1 == "size"
            && start >= 3
            && tokens[start - 1].1 == "("
            && tokens[start - 2].1 == "!"
            && tokens[start - 3].1 == "assert"
    };
    let minimum = |mut at: usize| {
        if tokens.get(at).is_some_and(|token| token.1 == "=") {
            at += 1;
        }
        if tokens.get(at).is_some_and(|token| token.1 == "gpui") {
            at += 3;
        }
        let call = tokens.get(at).is_some_and(|token| token.1 == "px")
            && tokens.get(at + 1).is_some_and(|token| token.1 == "(")
            && tokens.get(at + 3).is_some_and(|token| token.1 == ")")
            && tokens
                .get(at + 4)
                .is_some_and(|token| matches!(token.1, "," | ")"));
        call.then(|| tokens.get(at + 2)?.1.replace('_', "").parse::<f64>().ok())
            .flatten()
    };
    (0..tokens.len())
        .filter(|&at| {
            tokens[at].1 == ">"
                && asserted_size(at)
                && minimum(at + 1).is_some_and(|size| size > 0.0)
        })
        .map(|at| tokens[at].2)
        .collect()
}

pub(super) fn check(root: &Path) -> Result<bool, String> {
    let mut files = Vec::new();
    super::locales::rust_files(&root.join(TESTS), &mut files)?;
    files.sort_unstable();
    let mut passed = true;
    for path in files {
        for line in guessed_sizes(&super::read_text(&path)?) {
            eprintln!(
                "{}:{line}: a guessed minimum size passes when the layout is broken. Compare with another element or use common::containment_problems",
                path.strip_prefix(root).unwrap_or(&path).display()
            );
            passed = false;
        }
    }
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::guessed_sizes;

    #[test]
    fn a_guessed_minimum_size_is_reported() {
        let source = "fn themes() {\n    assert!(column.size.width > gpui::px(100.0));\n    assert!(\n        row.size.height\n            >= px(24.),\n        \"row\"\n    );\n}\n";
        assert_eq!(guessed_sizes(source), [2, 5]);
    }

    #[test]
    fn drawn_and_relative_sizes_pass() {
        let source = "fn themes() {\n    assert!(text.size.width > px(0.) && text.top() >= bottom);\n    assert!(card.size.width > button.size.width);\n    assert!(label.size.width < px(320.0));\n    assert!(text.right() > px(10.0));\n    assert!(input.right() <= composer.right() && input.size.width >= px(112.));\n    if chip.size.height > px(40.) {}\n}\n";
        assert_eq!(guessed_sizes(source), Vec::<usize>::new());
    }
}
