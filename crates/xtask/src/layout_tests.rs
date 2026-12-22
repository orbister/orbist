use std::collections::BTreeMap;
use std::path::Path;

use quote::ToTokens;
use syn::{
    BinOp, Expr, ExprLit, ItemFn, Lit, Local, Macro, Member, Pat, Token,
    punctuated::Punctuated,
    visit::{self, Visit},
};

const TESTS: &str = "crates/desktop/tests";

fn inner(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(paren) => inner(&paren.expr),
        Expr::Group(group) => inner(&group.expr),
        Expr::Reference(reference) => inner(&reference.expr),
        _ => expr,
    }
}

fn number(expr: &Expr) -> Option<f64> {
    match inner(expr) {
        Expr::Lit(ExprLit {
            lit: Lit::Float(value),
            ..
        }) => value.base10_parse().ok(),
        Expr::Lit(ExprLit {
            lit: Lit::Int(value),
            ..
        }) => value.base10_parse().ok(),
        Expr::Call(call) => match (inner(&call.func), call.args.first()) {
            (Expr::Path(path), Some(value))
                if call.args.len() == 1
                    && path
                        .path
                        .segments
                        .last()
                        .is_some_and(|name| name.ident == "px") =>
            {
                number(value)
            }
            _ => None,
        },
        _ => None,
    }
}

#[derive(Default)]
struct Guesses {
    function: String,
    sizes: BTreeMap<String, bool>,
    found: Vec<String>,
}

impl Guesses {
    fn is_size(&self, expr: &Expr) -> bool {
        match inner(expr) {
            Expr::Field(field) => {
                matches!(&field.member, Member::Named(name) if name == "width" || name == "height")
                    && matches!(inner(&field.base), Expr::Field(base)
                        if matches!(&base.member, Member::Named(name) if name == "size"))
            }
            Expr::Path(path) => path
                .path
                .get_ident()
                .is_some_and(|name| self.sizes.get(&name.to_string()) == Some(&true)),
            Expr::Call(call) => call.args.len() == 1 && self.is_size(&call.args[0]),
            _ => false,
        }
    }

    fn guess(&self, size: &Expr, value: &Expr) -> bool {
        self.is_size(size) && number(value).is_some_and(|value| value > 0.0)
    }

    fn weak(&self, name: &str, arguments: &Punctuated<Expr, Token![,]>) -> bool {
        let mut arguments = arguments.iter();
        match (name, arguments.next(), arguments.next()) {
            ("assert" | "debug_assert", Some(condition), _) => match inner(condition) {
                Expr::Binary(binary) => match binary.op {
                    BinOp::Gt(_) | BinOp::Ge(_) => self.guess(&binary.left, &binary.right),
                    BinOp::Lt(_) | BinOp::Le(_) => self.guess(&binary.right, &binary.left),
                    BinOp::Eq(_) => {
                        self.guess(&binary.left, &binary.right)
                            || self.guess(&binary.right, &binary.left)
                    }
                    _ => false,
                },
                _ => false,
            },
            ("assert_eq" | "debug_assert_eq", Some(one), Some(other)) => {
                self.guess(one, other) || self.guess(other, one)
            }
            _ => false,
        }
    }
}

impl<'ast> Visit<'ast> for Guesses {
    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        self.function = item.sig.ident.to_string();
        self.sizes.clear();
        visit::visit_item_fn(self, item);
    }

    fn visit_local(&mut self, local: &'ast Local) {
        visit::visit_local(self, local);
        let mut pattern = &local.pat;
        if let Pat::Type(typed) = pattern {
            pattern = &typed.pat;
        }
        if let (Pat::Ident(name), Some(init)) = (pattern, &local.init) {
            let size = self.is_size(&init.expr);
            self.sizes.insert(name.ident.to_string(), size);
        }
    }

    fn visit_macro(&mut self, item: &'ast Macro) {
        let name = item
            .path
            .segments
            .last()
            .map_or_else(String::new, |name| name.ident.to_string());
        if let Ok(arguments) = item.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
            && self.weak(&name, &arguments)
        {
            let shown: Vec<_> = arguments
                .iter()
                .take(if name.ends_with("eq") { 2 } else { 1 })
                .map(|argument| argument.to_token_stream().to_string().replace(' ', ""))
                .collect();
            self.found
                .push(format!("{}: {name}!({})", self.function, shown.join(", ")));
        }
    }
}

fn guessed_sizes(source: &str) -> Result<Vec<String>, String> {
    let file = syn::parse_file(source).map_err(|error| error.to_string())?;
    let mut guesses = Guesses::default();
    guesses.visit_file(&file);
    Ok(guesses.found)
}

pub(super) fn check(root: &Path) -> Result<bool, String> {
    let mut files = Vec::new();
    super::locales::rust_files(&root.join(TESTS), &mut files)?;
    files.sort_unstable();
    let mut passed = true;
    for path in files {
        let shown = path.strip_prefix(root).unwrap_or(&path).display();
        let found = guessed_sizes(&super::read_text(&path)?)
            .map_err(|error| format!("{shown}: {error}"))?;
        for guess in found {
            eprintln!(
                "{shown}: {guess}: a guessed size can pass when the layout is broken. Compare with another element or use common::containment_problems"
            );
            passed = false;
        }
    }
    Ok(passed)
}

#[cfg(test)]
mod tests {
    use super::guessed_sizes;

    fn found(body: &str) -> usize {
        guessed_sizes(&format!("fn themes() {{ {body} }}"))
            .expect("valid Rust")
            .len()
    }

    #[test]
    fn guessed_sizes_are_reported_however_they_are_written() {
        for body in [
            "assert!(column.size.width > gpui::px(100.0));",
            "assert!(row.size.height >= px(24.), \"row\");",
            "assert!(px(100.0) <= column.size.width);",
            "assert!(f32::from(column.size.width) > 100.0);",
            "assert_eq!(column.size.width, px(680.0));",
            "assert_eq!(px(680.0), column.size.width, \"column\");",
            "let width = column.size.width; assert!(width > px(100.0));",
            "let width = f32::from(column.size.width); assert!(width >= 100.);",
        ] {
            assert_eq!(found(body), 1, "{body}");
        }
        assert_eq!(
            guessed_sizes("fn themes() { assert!(column.size.width > px(100.0)); }"),
            Ok(vec![
                "themes: assert!(column.size.width>px(100.0))".to_owned()
            ])
        );
    }

    #[test]
    fn drawn_relative_and_combined_sizes_pass() {
        for body in [
            "assert!(text.size.width > px(0.) && text.top() >= bottom);",
            "assert!(text.size.width > px(0.));",
            "assert!(card.size.width > button.size.width);",
            "assert_eq!(text.size.height, advice.size.height);",
            "assert!(label.size.width < px(320.0));",
            "assert!(text.right() > px(10.0));",
            "assert!(input.right() <= composer.right() && input.size.width >= px(112.));",
            "if chip.size.height > px(40.) {}",
            "let width = 5.0; assert!(width > 1.0);",
            "let width = column.size.width; let width = 3.0; assert!(width > 1.0);",
        ] {
            assert_eq!(found(body), 0, "{body}");
        }
    }
}
