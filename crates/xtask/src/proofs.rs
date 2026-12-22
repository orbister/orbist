use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use syn::{
    Attribute, Expr, ExprCall, ExprMethodCall, ImplItem, Item, Macro, Meta, Token, Type, UseTree,
    punctuated::Punctuated,
    visit::{self, Visit},
};

type Groups = BTreeMap<String, BTreeMap<String, Vec<String>>>;
type Unrun = BTreeMap<String, String>;
type Exempt = BTreeMap<String, Unrun>;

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

pub(super) fn check(root: &Path, args: &[OsString]) -> Result<bool, String> {
    let (list, all, selected) = match args {
        [] => (false, false, None),
        [flag] if flag == "--all-functions" => (false, true, None),
        [flag] if flag == "--list" => (true, false, None),
        [flag, name] if flag == "--list" => {
            (true, false, Some(name.to_str().ok_or("Invalid group")?))
        }
        _ => return Err("Usage: cargo xtask proofs [--list [GROUP] | --all-functions]".into()),
    };
    let manifest = super::read_text(&root.join(".config/kani.toml"))?;
    let mut table: toml::Table =
        toml::from_str(&manifest).map_err(|e| format!(".config/kani.toml: {e}"))?;
    let unrun: Unrun = table
        .remove("unrun")
        .map(toml::Value::try_into)
        .transpose()
        .map_err(|e| format!(".config/kani.toml [unrun]: {e}"))?
        .unwrap_or_default();
    let switches: Unrun = table
        .remove("kani-cfg")
        .map(toml::Value::try_into)
        .transpose()
        .map_err(|e| format!(".config/kani.toml [kani-cfg]: {e}"))?
        .unwrap_or_default();
    let exempt: Exempt = table
        .remove("exempt")
        .map(toml::Value::try_into)
        .transpose()
        .map_err(|e| format!(".config/kani.toml [exempt]: {e}"))?
        .unwrap_or_default();
    let groups: Groups = toml::Value::Table(table)
        .try_into()
        .map_err(|e| format!(".config/kani.toml: {e}"))?;
    let mut packages = BTreeSet::new();
    let mut clean = true;
    for (group, members) in groups {
        if selected.is_some_and(|name| name != group) {
            continue;
        }
        if members.is_empty() {
            return Err(format!("Empty Kani group: {group}"));
        }
        for (package, targets) in members {
            if !packages.insert(package.clone()) {
                return Err(format!("Duplicate Kani package: {package}"));
            }
            let trivial = exempt.get(&package).cloned().unwrap_or_default();
            clean &= check_package(root, &package, &targets, &trivial, list, all)?;
        }
    }
    if packages.is_empty() {
        return Err(
            "No Kani packages selected. Check .config/kani.toml and the group name.".into(),
        );
    }
    if selected.is_none() && !list {
        let (problems, listed) = ungrouped_harnesses(root, &packages, &unrun)?;
        for problem in &problems {
            eprintln!("{problem}");
        }
        eprintln!(
            "{listed} harnesses in packages without a Kani group are listed in [unrun] and are not proved"
        );
        clean &= problems.is_empty();
        let problems = kani_switches(root, &switches)?;
        for problem in &problems {
            eprintln!("{problem}");
        }
        clean &= problems.is_empty();
    }
    if !clean {
        eprintln!(
            "fix: add a #[kani::proof] harness with the expected name in the same file's #[cfg(kani)] mod proofs; it must call the function and assert, and cover when it assumes"
        );
    }
    Ok(clean)
}

fn check_package(
    root: &Path,
    package: &str,
    targets: &[String],
    trivial: &Unrun,
    list: bool,
    all: bool,
) -> Result<bool, String> {
    let slug = package.strip_prefix("orbist-").unwrap_or(package);
    if slug.is_empty() || !slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err(format!("Invalid Kani package: {package}"));
    }
    let dir = root.join("crates").join(slug).join("src");
    let mut paths = Vec::new();
    sources(&dir, &mut paths)?;
    paths.sort();
    let mut required: BTreeSet<_> = targets.iter().map(String::as_str).collect();
    if required.is_empty() || required.len() != targets.len() {
        return Err(format!("{package}: empty or duplicate Kani targets"));
    }
    let strict = required.remove("*") || all;
    let mut exempt: BTreeSet<&str> = trivial.keys().map(String::as_str).collect();
    let mut clean = true;
    if !trivial.is_empty() && !targets.iter().any(|target| target == "*") {
        eprintln!("{package}: [exempt] applies only to packages that require every function");
        clean = false;
    }
    for (label, reason) in trivial {
        if reason.trim().is_empty() {
            eprintln!("{package}: [exempt] {label}: give the reason");
            clean = false;
        }
    }
    let mut functions = 0;
    let mut harnesses = 0;
    let mut covered = 0;
    let mut modules = BTreeMap::new();
    let mut files = Vec::new();
    for path in paths {
        files.push((read(&path, &mut modules)?, path));
    }
    for (source, path) in files {
        if path.ancestors().any(|p| modules.get(p) == Some(&false)) {
            continue;
        }
        let file = path
            .strip_prefix(&dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let shown = format!("crates/{slug}/src/{file}");
        functions += source.functions.len();
        harnesses += source.harnesses.len();
        if list {
            for harness in &source.harnesses {
                println!("{}", harness.name);
            }
        }
        let (ok, count) = report(&shown, &file, &source, strict, &mut required, &mut exempt);
        clean &= ok;
        covered += count;
    }
    if functions == 0 {
        return Err(format!(
            "No production functions found under crates/{slug}/src"
        ));
    }
    for missing in required {
        eprintln!("{package}: unknown Kani target {missing}");
        clean = false;
    }
    for stale in exempt {
        eprintln!("{package}: [exempt] {stale} names no production function; delete the entry");
        clean = false;
    }
    eprintln!(
        "{package}: {harnesses} Kani harnesses, {covered}/{functions} production functions with a direct harness"
    );
    Ok(clean && harnesses > 0)
}

fn ungrouped_harnesses(
    root: &Path,
    grouped: &BTreeSet<String>,
    unrun: &Unrun,
) -> Result<(Vec<String>, usize), String> {
    let mut problems = Vec::new();
    let mut listed = 0;
    let mut stale: BTreeSet<&str> = unrun.keys().map(String::as_str).collect();
    for (key, reason) in unrun {
        if reason.trim().is_empty() {
            problems.push(format!(
                ".config/kani.toml [unrun] {key}: give the reason and issue"
            ));
        }
    }
    let crates = root.join("crates");
    let mut dirs = Vec::new();
    for entry in fs::read_dir(&crates).map_err(|e| format!("{}: {e}", crates.display()))? {
        let path = entry
            .map_err(|e| format!("{}: {e}", crates.display()))?
            .path();
        if path.join("Cargo.toml").is_file() {
            dirs.push(path);
        }
    }
    dirs.sort();
    for dir in dirs {
        let manifest: toml::Table = toml::from_str(&super::read_text(&dir.join("Cargo.toml"))?)
            .map_err(|e| format!("{}: {e}", dir.join("Cargo.toml").display()))?;
        let Some(package) = manifest
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
        else {
            continue;
        };
        if grouped.contains(package) {
            continue;
        }
        let mut paths = Vec::new();
        sources(&dir.join("src"), &mut paths)?;
        paths.sort();
        for path in paths {
            let shown = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let text = super::read_text(&path)?;
            let lines: Vec<&str> = text.lines().collect();
            for (at, line) in lines.iter().enumerate() {
                if line.trim() != "#[kani::proof]" {
                    continue;
                }
                let name = lines[at + 1..]
                    .iter()
                    .map(|line| line.trim())
                    .find(|line| !line.starts_with("#["))
                    .and_then(proof_name)
                    .unwrap_or_default();
                let key = format!("{shown}:{name}");
                if stale.remove(key.as_str()) {
                    listed += 1;
                } else {
                    problems.push(format!(
                        "{shown}:{}: harness `{name}` is in {package}, which has no group in .config/kani.toml, so nothing runs it. Put the pure decision in orbist-policy or another crate Kani builds, prove it there and call it from {package}",
                        at + 1
                    ));
                }
            }
        }
    }
    for key in stale {
        problems.push(format!(
            ".config/kani.toml [unrun] {key}: the harness no longer exists; delete the entry"
        ));
    }
    Ok((problems, listed))
}

fn kani_switches(root: &Path, listed: &Unrun) -> Result<Vec<String>, String> {
    let mut problems = Vec::new();
    let mut stale: BTreeSet<&str> = listed.keys().map(String::as_str).collect();
    for (path, reason) in listed {
        if reason.trim().is_empty() {
            problems.push(format!(
                ".config/kani.toml [kani-cfg] {path}: give the reason"
            ));
        }
    }
    let mut paths = Vec::new();
    sources(&root.join("crates"), &mut paths)?;
    paths.sort();
    for path in paths {
        let shown = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if !shown.contains("/src/") {
            continue;
        }
        let text = super::read_text(&path)?;
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (at, line) in lines.iter().enumerate() {
            if !switches_on_kani(line) {
                continue;
            }
            let attributes = lines[at + 1..]
                .iter()
                .take_while(|next| next.starts_with("#["));
            let mut item = lines[at + 1..]
                .iter()
                .skip_while(|next| next.starts_with("#["));
            let proof = attributes.into_iter().any(|next| *next == "#[kani::proof]")
                || item.next().is_some_and(|next| {
                    next.trim_start_matches("pub ")
                        .trim_start_matches("pub(crate) ")
                        == "mod proofs {"
                });
            if proof {
                continue;
            }
            if !stale.remove(shown.as_str()) && !listed.contains_key(&shown) {
                problems.push(format!(
                    "{shown}:{}: product code differs under Kani, so proofs would not check what runs. Prove a pure function that both builds call, or list {shown} in [kani-cfg] of .config/kani.toml with the reason",
                    at + 1
                ));
            }
        }
    }
    for path in stale {
        problems.push(format!(
            ".config/kani.toml [kani-cfg] {path}: the file no longer switches on Kani; delete the entry"
        ));
    }
    Ok(problems)
}

fn switches_on_kani(line: &str) -> bool {
    let attribute = line.starts_with("#[cfg(") || line.starts_with("#[cfg_attr(");
    let inline = line.contains("cfg!(");
    (attribute || inline)
        && line.contains("kani")
        && line != "#[cfg_attr(kani, derive(kani::Arbitrary))]"
        && !line.starts_with("#[cfg(kani)] mod proofs {")
}

fn proof_name(line: &str) -> Option<&str> {
    let rest = line
        .trim_start_matches("pub(crate) ")
        .trim_start_matches("pub ")
        .trim_start_matches("async ")
        .strip_prefix("fn ")?;
    rest.split(['(', '<']).next().map(str::trim)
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

fn report(
    path: &str,
    relative: &str,
    file: &File,
    strict: bool,
    required: &mut BTreeSet<&str>,
    exempt: &mut BTreeSet<&str>,
) -> (bool, usize) {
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
                let Some(problem) = harness.facts.violation() else {
                    continue;
                };
                problem
            }
        };
        eprintln!(
            "{path}:{}: harness `{}` {reason}",
            harness.line, harness.name
        );
        clean = false;
    }
    for (index, function) in file.functions.iter().enumerate() {
        let label = format!("{relative}:{}", function.label);
        let mandated = required.remove(label.as_str());
        if exempt.remove(label.as_str()) {
            if covered.contains(&index) || mandated {
                eprintln!(
                    "{path}:{}: `{}` is in [exempt] but also has a harness or a named obligation; delete the exemption",
                    function.line, function.label
                );
                clean = false;
            }
            continue;
        }
        if covered.contains(&index) || !(strict || mandated) {
            continue;
        }
        eprintln!(
            "{path}:{}: `{}`: no harness; expected harness `{}` or `{}__<case>`",
            function.line, function.label, function.harness, function.harness
        );
        clean = false;
    }
    (clean, covered.len())
}

fn read(path: &Path, modules: &mut BTreeMap<PathBuf, bool>) -> Result<File, String> {
    let ast = syn::parse_file(&super::read_text(path)?)
        .map_err(|error| format!("{}: failed to parse Rust file: {error}", path.display()))?;
    let mut file = File::default();
    if !excluded(&ast.attrs) {
        for item in &ast.items {
            if let Item::Mod(module) = item
                && module.content.is_none()
            {
                let active = !excluded(&module.attrs);
                for child in module_paths(path, module) {
                    *modules.entry(child).or_default() |= active;
                }
            }
        }
        items(&ast.items, &mut file, "");
    }
    Ok(file)
}

fn module_paths(source: &Path, module: &syn::ItemMod) -> Vec<PathBuf> {
    for attr in &module.attrs {
        if attr.path().is_ident("path")
            && let Meta::NameValue(pair) = &attr.meta
            && let Expr::Lit(expr) = &pair.value
            && let syn::Lit::Str(path) = &expr.lit
        {
            return vec![source.with_file_name(path.value())];
        }
    }
    let mut dir = source.with_extension("");
    if matches!(
        dir.file_name().and_then(|s| s.to_str()),
        Some("lib" | "main" | "mod")
    ) {
        dir.pop();
    }
    let path = dir.join(module.ident.to_string());
    vec![path.with_extension("rs"), path]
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
            Item::Trait(item) if !excluded(&item.attrs) => {
                let ty = &item.ident;
                for member in &item.items {
                    if let syn::TraitItem::Fn(function) = member
                        && function.default.is_some()
                        && !excluded(&function.attrs)
                    {
                        let name = &function.sig.ident;
                        file.functions.push(Production {
                            line: name.span().start().line,
                            label: format!("{prefix}{ty}::{name}"),
                            harness: format!("{}_{name}", snake(&ty.to_string())),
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
    fn violation(&self) -> Option<&'static str> {
        if !self.asserts {
            Some("has no assertion")
        } else if self.assumes && !self.covers {
            Some("uses kani::assume without kani::cover!")
        } else {
            None
        }
    }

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
                && function.label.strip_prefix(&self.prefix)
                    == Some(call.strip_prefix("super::").unwrap_or(call))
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

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(2)]
    fn facts_violation__every_assumption_requires_cover_and_every_case_an_assertion() {
        let facts = Facts {
            asserts: kani::any(),
            assumes: kani::any(),
            covers: kani::any(),
            ..Default::default()
        };
        let ok = facts.violation().is_none();
        assert_eq!(ok, facts.asserts && (!facts.assumes || facts.covers));
        kani::cover!(ok && facts.assumes);
        kani::cover!(!ok && facts.assumes && facts.asserts);
        std::mem::forget(facts);
    }

    fn function(name: &str) -> Production {
        Production {
            line: 1,
            label: name.into(),
            harness: name.into(),
            method: false,
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn facts_calls__a_free_function_cannot_be_covered_by_calling_the_harness() {
        let mut facts = Facts::default();
        facts.calls.insert(String::from("f"));
        let target = function("f");
        assert!(!facts.calls(&target, "f"));
        assert!(facts.calls(&target, "f__a"));
        assert!(!facts.calls(&function("g"), "f__a"));
        std::mem::forget(facts);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn harness_target__a_similar_name_without_a_direct_call_is_insufficient() {
        let mut facts = Facts::default();
        let correct_call = kani::any();
        facts
            .calls
            .insert(if correct_call { "f".into() } else { "g".into() });
        let harness = Harness {
            name: "f__x".into(),
            line: 2,
            facts,
        };
        let functions = [function("f")];
        let actual = harness.target(&functions);
        assert_eq!(actual.is_ok(), correct_call);
        if correct_call {
            assert_eq!(actual.unwrap(), 0);
        }
        std::mem::forget((harness, functions));
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn snake__method_prefixes_keep_acronyms_together() {
        assert_eq!(super::snake("ABCd"), "ab_cd");
        assert_eq!(super::snake("A1B"), "a1_b");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Test = Result<(), Box<dyn std::error::Error>>;

    fn write(root: &Path, path: &str, text: &str) -> Test {
        let path = root.join(path);
        fs::create_dir_all(path.parent().ok_or("no parent")?)?;
        fs::write(path, text)?;
        Ok(())
    }

    #[test]
    fn harnesses_outside_every_group_must_be_listed_and_listed_ones_must_exist() -> Test {
        let root = tempfile::tempdir()?;
        let root = root.path();
        write(
            root,
            "crates/core/Cargo.toml",
            "[package]\nname = \"orbist-core\"\n",
        )?;
        write(
            root,
            "crates/core/src/lib.rs",
            "#[kani::proof]\nfn proved() {}\n",
        )?;
        write(
            root,
            "crates/app/Cargo.toml",
            "[package]\nname = \"orbist-app\"\n",
        )?;
        write(
            root,
            "crates/app/src/ui/keys.rs",
            "#[cfg(kani)]\n#[kani::proof]\n#[kani::unwind(2)]\nfn listed() {}\nmod proofs {\n    #[kani::proof]\n    fn new_case() {}\n}\n",
        )?;
        let grouped = BTreeSet::from(["orbist-core".to_owned()]);
        let reason = "The GPUI crate does not build under Kani (#329)".to_owned();
        let mut unrun = Unrun::from([(
            "crates/app/src/ui/keys.rs:listed".to_owned(),
            reason.clone(),
        )]);
        let (problems, listed) = ungrouped_harnesses(root, &grouped, &unrun)?;
        assert_eq!(listed, 1);
        assert_eq!(problems.len(), 1);
        assert!(
            problems[0]
                .starts_with("crates/app/src/ui/keys.rs:6: harness `new_case` is in orbist-app")
        );
        unrun.insert("crates/app/src/ui/keys.rs:new_case".into(), reason.clone());
        unrun.insert("crates/app/src/ui/keys.rs:removed".into(), reason);
        let (problems, listed) = ungrouped_harnesses(root, &grouped, &unrun)?;
        assert_eq!(listed, 2);
        assert_eq!(
            problems,
            [
                ".config/kani.toml [unrun] crates/app/src/ui/keys.rs:removed: the harness no longer exists; delete the entry"
            ]
        );
        unrun.remove("crates/app/src/ui/keys.rs:removed");
        unrun.insert("crates/app/src/ui/keys.rs:listed".into(), " ".into());
        let (problems, listed) = ungrouped_harnesses(root, &grouped, &unrun)?;
        assert_eq!(listed, 2);
        assert_eq!(
            problems,
            [
                ".config/kani.toml [unrun] crates/app/src/ui/keys.rs:listed: give the reason and issue"
            ]
        );
        unrun.clear();
        let grouped = BTreeSet::from(["orbist-core".to_owned(), "orbist-app".to_owned()]);
        assert_eq!(
            ungrouped_harnesses(root, &grouped, &unrun)?,
            (Vec::new(), 0)
        );
        Ok(())
    }

    #[test]
    fn product_code_that_switches_on_kani_must_be_listed() -> Test {
        let root = tempfile::tempdir()?;
        let root = root.path();
        write(
            root,
            "crates/core/src/lib.rs",
            "#[cfg_attr(kani, derive(kani::Arbitrary))]\nstruct A;\n#[cfg(kani)]\nmod proofs {\n}\n#[cfg(kani)] mod proofs {}\n#[cfg(kani)]\n#[kani::proof]\nfn case() {}\n",
        )?;
        write(
            root,
            "crates/core/src/store.rs",
            "#[cfg(not(kani))]\ntype Failure = u8;\n",
        )?;
        write(
            root,
            "crates/core/tests/model.rs",
            "#[cfg(kani)]\nfn helper() {}\n",
        )?;
        let mut listed = Unrun::new();
        assert_eq!(
            kani_switches(root, &listed)?,
            [
                "crates/core/src/store.rs:1: product code differs under Kani, so proofs would not check what runs. Prove a pure function that both builds call, or list crates/core/src/store.rs in [kani-cfg] of .config/kani.toml with the reason"
            ]
        );
        listed.insert(
            "crates/core/src/store.rs".into(),
            "redb is not modeled".into(),
        );
        assert_eq!(kani_switches(root, &listed)?, Vec::<String>::new());
        listed.insert("crates/core/src/lib.rs".into(), "stale".into());
        assert_eq!(
            kani_switches(root, &listed)?,
            [
                ".config/kani.toml [kani-cfg] crates/core/src/lib.rs: the file no longer switches on Kani; delete the entry"
            ]
        );
        Ok(())
    }
}
