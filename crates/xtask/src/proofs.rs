use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use syn::{
    Attribute, Expr, ExprCall, ExprMethodCall, ImplItem, Item, Macro, Meta, Token, Type, UseTree,
    punctuated::Punctuated,
    visit::{self, Visit},
};

const CRATES: [&str; 2] = ["crates/policy/src", "crates/routing/src"];

struct Production {
    line: usize,
    method: bool,
    label: String,
    harness: String,
}

struct Harness {
    name: String,
    line: usize,
    facts: Facts,
}

#[derive(Default)]
struct File {
    functions: Vec<Production>,
    harnesses: Vec<Harness>,
    errors: Vec<(usize, &'static str)>,
    proof_modules: usize,
}

pub(super) fn check(root: &Path, list: bool) -> Result<bool, String> {
    let mut clean = true;
    let mut functions = 0;
    let mut harnesses = 0;
    for dir in CRATES {
        let mut paths = Vec::new();
        sources(&root.join(dir), &mut paths)?;
        paths.sort();
        for path in paths {
            let shown = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let file = read(&shown, &super::read_text(&path)?)?;
            functions += file.functions.len();
            harnesses += file.harnesses.len();
            if list {
                for harness in &file.harnesses {
                    println!("{}", harness.name);
                }
            }
            clean &= report(&shown, &file);
        }
    }
    if functions == 0 {
        return Err(
            "No production functions found under crates/policy/src or crates/routing/src"
                .to_owned(),
        );
    }
    if clean {
        eprintln!("Found {harnesses} Kani harnesses for {functions} production functions.");
    } else {
        eprintln!(
            "fix: add a #[kani::proof] harness with the expected name in the same file's #[cfg(kani)] mod proofs; it must call the function and assert, and cover when it assumes"
        );
    }
    Ok(clean)
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", dir.display())),
    };
    for entry in entries {
        let path = entry
            .map_err(|error| format!("{}: {error}", dir.display()))?
            .path();
        if path.is_dir() {
            sources(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

impl Harness {
    fn target(&self, functions: &[Production]) -> Result<usize, &'static str> {
        let base = functions
            .iter()
            .map(|function| function.harness.as_str())
            .filter(|&name| {
                self.name == name
                    || self
                        .name
                        .strip_prefix(name)
                        .and_then(|suffix| suffix.strip_prefix("__"))
                        .is_some_and(|case| !case.is_empty())
            })
            .max_by_key(|name| name.len())
            .ok_or("has no matching production function")?;
        let mut calls = functions.iter().enumerate().filter(|(_, function)| {
            function.harness == base && self.facts.calls(function, &self.name)
        });
        let (index, _) = calls
            .next()
            .ok_or("no matching harness calls its target directly")?;
        if calls.next().is_some() {
            return Err("ambiguous target, use distinct qualified calls");
        }
        Ok(index)
    }
}

fn report(path: &str, file: &File) -> bool {
    let mut clean = true;
    for (line, message) in &file.errors {
        eprintln!("{path}:{line}: {message}");
        clean = false;
    }
    let mut names = BTreeSet::new();
    let mut covered = BTreeSet::new();
    for harness in &file.harnesses {
        let result = if names.insert(&harness.name) {
            harness.target(&file.functions)
        } else {
            Err("duplicate harness name")
        };
        let reason = match result {
            Err(reason) => reason,
            Ok(index) => {
                covered.insert(index);
                if !harness.facts.asserts {
                    "has no assertion"
                } else if harness.facts.assumes && !harness.facts.covers {
                    "uses kani::assume without kani::cover!"
                } else {
                    continue;
                }
            }
        };
        eprintln!(
            "{path}:{}: harness `{}` {reason}",
            harness.line, harness.name
        );
        clean = false;
    }
    for (index, function) in file.functions.iter().enumerate() {
        if covered.contains(&index) {
            continue;
        }
        eprintln!(
            "{path}:{}: `{}`: no harness; expected harness `{}` or `{}__<case>`",
            function.line, function.label, function.harness, function.harness
        );
        clean = false;
    }
    clean
}

fn read(path: &str, text: &str) -> Result<File, String> {
    let ast = syn::parse_file(text)
        .map_err(|error| format!("{path}: failed to parse Rust file: {error}"))?;
    let mut file = File::default();
    if !excluded(&ast.attrs) {
        items(&ast.items, &mut file, "");
    }
    Ok(file)
}

fn items(list: &[Item], file: &mut File, prefix: &str) {
    for item in list {
        match item {
            Item::Fn(function) if !excluded(&function.attrs) => {
                let name = function.sig.ident.to_string();
                file.functions.push(Production {
                    line: function.sig.ident.span().start().line,
                    label: format!("{prefix}{name}"),
                    harness: name,
                    method: false,
                });
            }
            Item::Impl(imp) if !excluded(&imp.attrs) => {
                let ty = type_name(&imp.self_ty);
                for member in &imp.items {
                    if let ImplItem::Fn(function) = member
                        && !excluded(&function.attrs)
                    {
                        let name = function.sig.ident.to_string();
                        file.functions.push(Production {
                            line: function.sig.ident.span().start().line,
                            label: format!("{prefix}{ty}::{name}"),
                            harness: format!("{}_{name}", snake(&ty)),
                            method: true,
                        });
                    }
                }
            }
            Item::Mod(module) if kani_cfg(&module.attrs) => {
                let line = module.ident.span().start().line;
                file.proof_modules += 1;
                if file.proof_modules > 1 {
                    file.errors
                        .push((line, "more than one #[cfg(kani)] module in this file"));
                }
                if module.ident != "proofs" || !enabled(&module.attrs, true) {
                    file.errors.push((line, "expected #[cfg(kani)] mod proofs"));
                } else if let Some((_, content)) = &module.content {
                    if !content.iter().any(super_glob) {
                        file.errors.push((line, "mod proofs requires use super::*"));
                    }
                    harnesses(content, file, prefix);
                } else {
                    file.errors.push((line, "mod proofs must be inline"));
                }
            }
            Item::Mod(module) if !excluded(&module.attrs) => {
                if let Some((_, content)) = &module.content {
                    items(content, file, &format!("{prefix}{}::", module.ident));
                }
            }
            _ => {}
        }
    }
}

fn super_glob(item: &Item) -> bool {
    matches!(item, Item::Use(import) if enabled(&import.attrs, true)
        && matches!(&import.tree, UseTree::Path(path) if path.ident == "super" && matches!(*path.tree, UseTree::Glob(_))))
}

fn harnesses(list: &[Item], file: &mut File, prefix: &str) {
    for item in list {
        if let Item::Fn(function) = item
            && proof(&function.attrs)
        {
            let line = function.sig.ident.span().start().line;
            if !enabled(&function.attrs, true) {
                file.errors.push((line, "proof disabled under cfg(kani)"));
                continue;
            }
            let mut facts = Facts {
                prefix: prefix.to_owned(),
                ..Facts::default()
            };
            facts.visit_block(&function.block);
            file.harnesses.push(Harness {
                name: function.sig.ident.to_string(),
                line,
                facts,
            });
        }
    }
}

fn type_name(ty: &Type) -> String {
    match ty {
        Type::Path(path) => path
            .path
            .segments
            .last()
            .map_or_else(String::new, |segment| segment.ident.to_string()),
        Type::Reference(reference) => type_name(&reference.elem),
        Type::Paren(inner) => type_name(&inner.elem),
        Type::Group(inner) => type_name(&inner.elem),
        other => quote::ToTokens::to_token_stream(other)
            .to_string()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect(),
    }
}

fn snake(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (index, &c) in chars.iter().enumerate() {
        if c.is_uppercase() && index > 0 {
            let before = chars[index - 1];
            let after = chars.get(index + 1);
            if before.is_lowercase()
                || before.is_ascii_digit()
                || before.is_uppercase() && after.is_some_and(|next| next.is_lowercase())
            {
                out.push('_');
            }
        }
        out.extend(c.to_lowercase());
    }
    out
}

fn excluded(attrs: &[Attribute]) -> bool {
    !enabled(attrs, false)
}

fn enabled(attrs: &[Attribute], kani: bool) -> bool {
    !attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|part| part.ident == "test")
            || attr.path().is_ident("cfg")
                && attr
                    .parse_args::<Meta>()
                    .is_ok_and(|meta| !possible(&meta, kani, true))
    })
}

fn kani_cfg(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<Meta>()
                .is_ok_and(|meta| matches!(meta, Meta::Path(path) if path.is_ident("kani")))
    })
}

fn possible(meta: &Meta, kani: bool, expected: bool) -> bool {
    if meta.path().is_ident("test") {
        return !expected;
    }
    if meta.path().is_ident("kani") {
        return kani == expected;
    }
    let Meta::List(list) = meta else { return true };
    let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
        return true;
    };
    if list.path.is_ident("not") {
        args.iter().any(|arg| possible(arg, kani, !expected))
    } else if list.path.is_ident("all") || list.path.is_ident("any") {
        if list.path.is_ident("all") == expected {
            args.iter().all(|arg| possible(arg, kani, expected))
        } else {
            args.iter().any(|arg| possible(arg, kani, expected))
        }
    } else {
        true
    }
}

fn proof(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|attr| matches!(&attr.meta, Meta::Path(path) if path_name(path) == "kani::proof"))
}

#[derive(Default)]
struct Facts {
    prefix: String,
    methods: BTreeSet<String>,
    calls: BTreeSet<String>,
    asserts: bool,
    assumes: bool,
    covers: bool,
}

fn path_name(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

impl Facts {
    fn calls(&self, function: &Production, harness: &str) -> bool {
        if function.method
            && let Some((_, method)) = function.label.rsplit_once("::")
            && self.methods.contains(method)
        {
            return true;
        }
        self.calls.iter().any(|call| {
            if let Some(name) = call.strip_prefix("crate::") {
                return name == function.label;
            }
            call != harness
                && format!(
                    "{}{}",
                    self.prefix,
                    call.strip_prefix("super::").unwrap_or(call)
                ) == function.label
        })
    }
}

impl<'ast> Visit<'ast> for Facts {
    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        let attrs = match stmt {
            syn::Stmt::Local(local) => &local.attrs,
            syn::Stmt::Macro(mac) => &mac.attrs,
            _ => return visit::visit_stmt(self, stmt),
        };
        if enabled(attrs, true) {
            visit::visit_stmt(self, stmt);
        }
    }

    fn visit_expr_macro(&mut self, expr: &'ast syn::ExprMacro) {
        if enabled(&expr.attrs, true) {
            self.visit_macro(&expr.mac);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if !enabled(&call.attrs, true) {
            return;
        }
        if let Expr::Path(path) = &*call.func {
            let name = path_name(&path.path);
            match name.as_str() {
                "kani::assert" => self.asserts = true,
                "kani::assume" => self.assumes = true,
                _ => {
                    self.calls.insert(name);
                }
            }
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if !enabled(&call.attrs, true) {
            return;
        }
        self.methods.insert(call.method.to_string());
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        let name = path_name(&mac.path);
        let builtin = name
            .strip_prefix("std::")
            .or_else(|| name.strip_prefix("core::"))
            .unwrap_or(&name);
        match builtin {
            "assert" | "assert_eq" | "assert_ne" => self.asserts = true,
            "kani::cover" if name == builtin => self.covers = true,
            "matches" => {
                if let Ok((value, guard)) = mac.parse_body_with(matches_args) {
                    self.visit_expr(&value);
                    if let Some(guard) = guard {
                        self.visit_expr(&guard);
                    }
                }
                return;
            }
            "vec" => {}
            _ => return,
        }
        if let Ok(args) = mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            for arg in &args {
                self.visit_expr(arg);
            }
        }
    }
}

fn matches_args(input: syn::parse::ParseStream<'_>) -> syn::Result<(Expr, Option<Expr>)> {
    let value = input.parse()?;
    input.parse::<Token![,]>()?;
    syn::Pat::parse_multi_with_leading_vert(input)?;
    let guard = if input.parse::<Option<Token![if]>>()?.is_some() {
        Some(input.parse()?)
    } else {
        None
    };
    input.parse::<Option<Token![,]>>()?;
    Ok((value, guard))
}
