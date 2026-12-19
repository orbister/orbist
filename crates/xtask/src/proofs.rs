use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use proc_macro2::{TokenStream, TokenTree};
use syn::{
    Attribute, Expr, ExprCall, ExprMethodCall, ImplItem, Item, Macro, Meta, Token, Type,
    punctuated::Punctuated,
    visit::{self, Visit},
};

const CRATES: [&str; 2] = ["crates/policy/src", "crates/routing/src"];

struct Production {
    line: usize,
    name: String,
    label: String,
    harness: String,
}

struct Harness {
    name: String,
    line: usize,
    calls: BTreeSet<String>,
    asserts: bool,
    assumes: bool,
    covers: bool,
}

#[derive(Default)]
struct File {
    functions: Vec<Production>,
    harnesses: Vec<Harness>,
    extra_modules: Vec<usize>,
    proof_modules: usize,
}

pub(super) fn check(root: &Path) -> Result<bool, String> {
    let mut clean = true;
    let mut functions = 0;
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
            clean &= report(&shown, &file);
        }
    }
    if functions == 0 {
        return Err(
            "No production functions found under crates/policy/src or crates/routing/src"
                .to_owned(),
        );
    }
    if !clean {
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

fn report(path: &str, file: &File) -> bool {
    let mut clean = true;
    for line in &file.extra_modules {
        eprintln!("{path}:{line}: more than one #[cfg(kani)] module in this file");
        clean = false;
    }
    for harness in &file.harnesses {
        if harness.assumes && !harness.covers {
            eprintln!(
                "{path}:{}: harness `{}` uses kani::assume without kani::cover!",
                harness.line, harness.name
            );
            clean = false;
        }
    }
    for function in &file.functions {
        let matching: Vec<_> = file
            .harnesses
            .iter()
            .filter(|harness| {
                harness.name == function.harness
                    || harness.name.starts_with(&format!("{}__", function.harness))
            })
            .collect();
        let reason = if matching.is_empty() {
            "no harness"
        } else if !matching
            .iter()
            .any(|harness| harness.calls.contains(&function.name))
        {
            "no matching harness calls it"
        } else if !matching
            .iter()
            .any(|harness| harness.calls.contains(&function.name) && harness.asserts)
        {
            "the harness that calls it has no assertion"
        } else {
            continue;
        };
        eprintln!(
            "{path}:{}: `{}`: {reason}; expected harness `{}` or `{}__<case>`",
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
        items(&ast.items, &mut file);
    }
    Ok(file)
}

fn items(list: &[Item], file: &mut File) {
    for item in list {
        match item {
            Item::Fn(function) if !excluded(&function.attrs) => {
                let name = function.sig.ident.to_string();
                file.functions.push(Production {
                    line: function.sig.ident.span().start().line,
                    label: name.clone(),
                    harness: name.clone(),
                    name,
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
                            label: format!("{ty}::{name}"),
                            harness: format!("{}_{name}", snake(&ty)),
                            name,
                        });
                    }
                }
            }
            Item::Mod(module) if kani_cfg(&module.attrs) => {
                file.proof_modules += 1;
                if file.proof_modules > 1 {
                    file.extra_modules.push(module.ident.span().start().line);
                }
                if let Some((_, content)) = &module.content {
                    harnesses(content, file);
                }
            }
            Item::Mod(module) if !excluded(&module.attrs) => {
                if let Some((_, content)) = &module.content {
                    items(content, file);
                }
            }
            _ => {}
        }
    }
}

fn harnesses(list: &[Item], file: &mut File) {
    for item in list {
        match item {
            Item::Fn(function) if proof(&function.attrs) => {
                let mut facts = Facts::default();
                facts.visit_block(&function.block);
                file.harnesses.push(Harness {
                    name: function.sig.ident.to_string(),
                    line: function.sig.ident.span().start().line,
                    calls: facts.calls,
                    asserts: facts.asserts,
                    assumes: facts.assumes,
                    covers: facts.covers,
                });
            }
            Item::Mod(module) => {
                if let Some((_, content)) = &module.content {
                    harnesses(content, file);
                }
            }
            _ => {}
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
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|part| part.ident == "test")
            || attr.path().is_ident("cfg")
                && attr.parse_args::<Meta>().is_ok_and(|meta| gated(&meta))
    })
}

fn kani_cfg(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<Meta>()
                .is_ok_and(|meta| meta.path().is_ident("kani"))
    })
}

fn gated(meta: &Meta) -> bool {
    let Meta::List(list) = meta else {
        return meta.path().is_ident("test") || meta.path().is_ident("kani");
    };
    list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .is_ok_and(|nested| {
            list.path.is_ident("all") && nested.iter().any(gated)
                || list.path.is_ident("any") && nested.iter().all(gated)
        })
}

fn proof(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let segments: Vec<_> = attr
            .path()
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        segments == ["kani", "proof"]
    })
}

#[derive(Default)]
struct Facts {
    calls: BTreeSet<String>,
    asserts: bool,
    assumes: bool,
    covers: bool,
}

fn tail(path: &syn::Path) -> (Option<String>, String) {
    let mut segments = path.segments.iter().rev();
    let last = segments
        .next()
        .map_or_else(String::new, |segment| segment.ident.to_string());
    (
        segments.next().map(|segment| segment.ident.to_string()),
        last,
    )
}

fn idents(tokens: TokenStream, out: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            TokenTree::Ident(ident) => {
                out.insert(ident.to_string());
            }
            TokenTree::Group(group) => idents(group.stream(), out),
            _ => {}
        }
    }
}

impl<'ast> Visit<'ast> for Facts {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(path) = &*call.func {
            let (parent, last) = tail(&path.path);
            if parent.as_deref() == Some("kani") {
                match last.as_str() {
                    "assert" => self.asserts = true,
                    "assume" => self.assumes = true,
                    _ => {}
                }
            }
            self.calls.insert(last);
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        self.calls.insert(call.method.to_string());
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        let (parent, last) = tail(&mac.path);
        match last.as_str() {
            "assert" | "assert_eq" | "assert_ne" => self.asserts = true,
            "cover" if parent.as_deref() == Some("kani") => self.covers = true,
            _ => {}
        }
        match mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            Ok(args) => {
                for arg in &args {
                    self.visit_expr(arg);
                }
            }
            Err(_) => idents(mac.tokens.clone(), &mut self.calls),
        }
    }
}
