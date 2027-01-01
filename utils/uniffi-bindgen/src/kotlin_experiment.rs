//! Opt-in measurements/experiments layered over pinned upstream generation.
//! Async eligibility and exact helper symbols come from ComponentInterface,
//! never source-name guesses. A fail-closed lexer edits declarations only.

use anyhow::{Context, Result, bail, ensure};
use camino::{Utf8Path, Utf8PathBuf};
use clap::Parser;
use serde_json::json;
use std::{collections::BTreeSet, fs};
use uniffi_bindgen::{BindgenLoader, BindgenPaths, ComponentInterface, GlobalConfig};

#[derive(Parser)]
#[command(name = "fumo-bindgen kotlin-experiment")]
pub struct Args {
    /// UDL or compiled library. The ordinary `generate` command is unchanged.
    pub source: Utf8PathBuf,
    #[arg(long)]
    pub out_dir: Utf8PathBuf,
    #[arg(long)]
    pub config: Option<Utf8PathBuf>,
    #[arg(long = "crate")]
    pub crate_filter: Option<String>,
    #[arg(long)]
    pub metadata_no_deps: bool,
    /// Diagnostic Android Trace sections; independent of helper omission.
    #[arg(long)]
    pub trace_init: bool,
    /// Experimental; keep false until cold registration timing is measured.
    #[arg(long)]
    pub omit_unused_futures: bool,
}

#[derive(Clone, Copy, Default)]
struct Options {
    trace_init: bool,
    omit_unused_futures: bool,
}

pub fn run(args: Args) -> Result<()> {
    let mut paths = BindgenPaths::default();
    let config = if let Some(path) = &args.config {
        let (config, roots) = GlobalConfig::from_file(path)?;
        if let Some(roots) = roots {
            paths.add_layer(roots);
        }
        config
    } else {
        GlobalConfig::default()
    };
    paths.add_cargo_metadata_layer(args.metadata_no_deps)?;
    let loader = BindgenLoader::new(paths, config);
    let metadata = loader.load_metadata(&args.source)?;
    let mut components = loader.load_cis(metadata)?;
    for ci in &mut components {
        ci.derive_ffi_funcs()?;
    }
    if let Some(filter) = &args.crate_filter {
        ensure!(
            components.iter().any(|ci| ci.crate_name() == filter),
            "Unknown crate {filter}"
        );
        components.retain(|ci| ci.crate_name() == filter);
    }
    // Keep upstream package naming, exclusions, renames, checksums and callback
    // lowering untouched. No formatting makes exact declaration edits auditable.
    uniffi::generate(uniffi::GenerateOptions {
        languages: vec![uniffi::TargetLanguage::Kotlin],
        source: args.source,
        out_dir: args.out_dir.clone(),
        config_override: args.config,
        crate_filter: args.crate_filter,
        metadata_no_deps: args.metadata_no_deps,
        format: false,
    })?;
    let options = Options {
        trace_init: args.trace_init,
        omit_unused_futures: args.omit_unused_futures,
    };
    let mut files = Vec::new();
    collect_kotlin(&args.out_dir, &mut files)?;
    let mut writes = Vec::new();
    let mut reports = Vec::new();
    for ci in components {
        let expected = format!("{}.kt", ci.namespace());
        let matching: Vec<_> = files
            .iter()
            .filter(|p| p.file_name() == Some(expected.as_str()))
            .collect();
        ensure!(
            matching.len() == 1,
            "Expected one Kotlin file for {}, found {}",
            ci.namespace(),
            matching.len()
        );
        let path = matching[0];
        let source = fs::read_to_string(path)?;
        let (rewritten, removed) = transform(&ci, &source, options)?;
        reports.push(
            json!({"component": ci.namespace(), "crate": ci.crate_name(),
            "hasAsyncFunctions": ci.has_async_fns(),
            "hasAsyncCallbacks": ci.has_async_callback_interface_definition(),
            "futureHelpersAvailable": future_symbols(&ci).len(), "futureHelpersRemoved": removed,
            "nativeDeclarationsBefore": declarations(&source)?.len(),
            "nativeDeclarationsAfter": declarations(&rewritten)?.len(),
            "initTracing": options.trace_init, "file": path}),
        );
        if rewritten != source {
            writes.push((path.clone(), rewritten));
        }
    }
    // Validate every component before changing any upstream-generated output.
    for (path, contents) in writes {
        fs::write(path, contents)?;
    }
    fs::write(
        args.out_dir.join("fumo-uniffi-report.json"),
        serde_json::to_string_pretty(&reports)? + "\n",
    )?;
    println!("{}", serde_json::to_string_pretty(&reports)?);
    Ok(())
}

fn collect_kotlin(root: &Utf8Path, files: &mut Vec<Utf8PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let path = Utf8PathBuf::from_path_buf(entry?.path())
            .map_err(|_| anyhow::anyhow!("Non UTF-8 output path"))?;
        if path.is_dir() {
            collect_kotlin(&path, files)?;
        } else if path.extension() == Some("kt") {
            files.push(path);
        }
    }
    Ok(())
}

fn future_symbols(ci: &ComponentInterface) -> BTreeSet<String> {
    ci.iter_futures_ffi_function_definitions()
        .map(|f| f.name().to_owned())
        .collect()
}

fn transform(ci: &ComponentInterface, source: &str, options: Options) -> Result<(String, usize)> {
    let mut result = source.to_owned();
    let mut removed = 0;
    if options.omit_unused_futures
        && !ci.has_async_fns()
        && !ci.has_async_callback_interface_definition()
    {
        let symbols = future_symbols(ci);
        let declarations = declarations(source)?;
        let actual: BTreeSet<_> = declarations
            .iter()
            .filter(|d| symbols.contains(&d.name))
            .map(|d| d.name.clone())
            .collect();
        ensure!(
            actual == symbols,
            "{}: generated helper declarations differ from pinned component metadata",
            ci.namespace()
        );
        let mut ranges: Vec<_> = declarations
            .into_iter()
            .filter(|d| symbols.contains(&d.name))
            .collect();
        removed = ranges.len();
        ensure!(
            removed == symbols.len(),
            "Duplicate future helper declarations"
        );
        ranges.sort_by_key(|d| std::cmp::Reverse(d.start));
        for d in ranges {
            result.replace_range(d.start..d.end, "");
        }
    }
    if options.trace_init {
        result = trace_object(
            &result,
            "IntegrityCheckingUniffiLib",
            ci.namespace(),
            "Integrity",
        )?;
        result = trace_object(&result, "UniffiLib", ci.namespace(), "Init")?;
    }
    Ok((result, removed))
}

#[derive(Debug)]
struct Token<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

/// Kotlin lexical boundaries, including nested comments and quoted/backtick
/// names. Text inside strings/comments can never become a declaration or brace.
fn tokens(source: &str) -> Result<Vec<Token<'_>>> {
    let b = source.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i..].starts_with(b"/*") {
            i += 2;
            let mut depth = 1;
            while i < b.len() && depth > 0 {
                if b[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if b[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            ensure!(depth == 0, "Unterminated Kotlin comment");
            continue;
        }
        let start = i;
        if b[i..].starts_with(b"\"\"\"") {
            i += 3;
            let end = source[i..]
                .find("\"\"\"")
                .context("Unterminated raw Kotlin string")?;
            i += end + 3;
        } else if matches!(b[i], b'\"' | b'\'') {
            let quote = b[i];
            i += 1;
            let mut closed = false;
            while i < b.len() {
                if b[i] == b'\\' {
                    i += 2;
                } else if b[i] == quote {
                    i += 1;
                    closed = true;
                    break;
                } else {
                    i += 1;
                }
            }
            ensure!(closed, "Unterminated Kotlin literal");
        } else if b[i] == b'`' {
            i += 1;
            let end = source[i..]
                .find('`')
                .context("Unterminated Kotlin backtick identifier")?;
            i += end + 1;
        } else if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
        } else {
            i += source[i..].chars().next().unwrap().len_utf8();
        }
        out.push(Token {
            text: &source[start..i],
            start,
            end: i,
        });
    }
    Ok(out)
}

fn matched(ts: &[Token<'_>], open: usize, left: &str, right: &str) -> Result<usize> {
    ensure!(ts[open].text == left, "Expected {left}");
    let mut depth = 0;
    for (i, t) in ts.iter().enumerate().skip(open) {
        if t.text == left {
            depth += 1;
        } else if t.text == right {
            depth -= 1;
            if depth == 0 {
                return Ok(i);
            }
        }
    }
    bail!("Unbalanced Kotlin {left}{right}")
}

fn object_body(ts: &[Token<'_>], name: &str) -> Result<(usize, usize)> {
    let found: Vec<_> = (0..ts.len().saturating_sub(2))
        .filter(|&i| ts[i].text == "object" && ts[i + 1].text == name && ts[i + 2].text == "{")
        .collect();
    ensure!(found.len() == 1, "Expected one Kotlin object {name}");
    let open = found[0] + 2;
    Ok((open, matched(ts, open, "{", "}")?))
}

struct Declaration {
    name: String,
    start: usize,
    end: usize,
}

fn declarations(source: &str) -> Result<Vec<Declaration>> {
    let ts = tokens(source)?;
    let (open, close) = object_body(&ts, "UniffiLib")?;
    let mut depth = 0;
    let mut result = Vec::new();
    for i in open + 1..close {
        match ts[i].text {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        if depth != 0 || ts[i].text != "external" {
            continue;
        }
        ensure!(
            ts[i + 1].text == "fun" && ts[i + 3].text == "(",
            "Unsupported external declaration"
        );
        let end_args = matched(&ts, i + 3, "(", ")")?;
        ensure!(
            ts[end_args + 1].text == ":",
            "Expected explicit JNA return type"
        );
        let mut last = end_args + 2;
        while last + 2 < close && ts[last + 1].text == "." {
            last += 2;
        }
        let start = source[..ts[i].start].rfind('\n').map_or(0, |p| p + 1);
        ensure!(
            source[start..ts[i].start].trim().is_empty(),
            "External declaration must start its line"
        );
        let end = source[ts[last].end..]
            .find('\n')
            .map_or(source.len(), |p| ts[last].end + p + 1);
        ensure!(
            source[ts[last].end..end].trim().is_empty(),
            "Unexpected Kotlin declaration suffix"
        );
        result.push(Declaration {
            name: ts[i + 2].text.to_owned(),
            start,
            end,
        });
    }
    Ok(result)
}

fn trace_object(source: &str, object: &str, namespace: &str, kind: &str) -> Result<String> {
    ensure!(
        namespace
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "Unsafe trace namespace"
    );
    let ts = tokens(source)?;
    let (open, close) = object_body(&ts, object)?;
    let mut init = None;
    let mut depth = 0;
    for i in open + 1..close {
        if depth == 0 && ts[i].text == "init" && ts[i + 1].text == "{" {
            ensure!(init.is_none(), "Multiple Kotlin initializers");
            init = Some((i + 1, matched(&ts, i + 1, "{", "}")?));
        }
        match ts[i].text {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
    }
    let (begin, end) = init.context("Missing Kotlin init block")?;
    let body_start = ts[begin].end;
    let body_end = ts[end].start;
    let mut body = source[body_start..body_end].to_owned();
    let mut calls = Vec::new();
    for i in begin + 1..end.saturating_sub(3) {
        let receiver = ts[i].text;
        if (receiver == "Native" || receiver.starts_with("uniffiCallbackInterface"))
            && ts[i + 1].text == "."
            && ts[i + 2].text == "register"
            && ts[i + 3].text == "("
        {
            let last = matched(&ts, i + 3, "(", ")")?;
            let label = if receiver == "Native" {
                "Register"
            } else {
                "Callback"
            };
            calls.push((ts[i].start - body_start, ts[last].end - body_start, label));
        }
    }
    ensure!(
        calls
            .iter()
            .filter(|(_, _, label)| *label == "Register")
            .count()
            == 1,
        "Expected one JNA registration"
    );
    for (a, b, label) in calls.into_iter().rev() {
        let original = body[a..b].to_owned();
        body.replace_range(a..b, &format!("android.os.Trace.beginSection(\"FumoUniffi.{namespace}.{kind}.{label}\")\n        try {{\n            {original}\n        }} finally {{ android.os.Trace.endSection() }}"));
    }
    let wrapped = format!(
        "\n        android.os.Trace.beginSection(\"FumoUniffi.{namespace}.{kind}\")\n        try {{{body}\n        }} finally {{ android.os.Trace.endSection() }}\n    "
    );
    let mut result = source.to_owned();
    result.replace_range(body_start..body_end, &wrapped);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Scratch(Utf8PathBuf);
    impl Scratch {
        fn new() -> Self {
            let name = format!(
                "fumo-uniffi-fixture-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = Utf8PathBuf::from_path_buf(std::env::temp_dir().join(name)).unwrap();
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> (ComponentInterface, String) {
        let input =
            Utf8PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("src/fixtures/{name}.udl"));
        let idl = fs::read_to_string(input).unwrap();
        let mut ci = ComponentInterface::from_webidl(&idl, "fumo_bindgen").unwrap();
        ci.derive_ffi_funcs().unwrap();
        let scratch = Scratch::new();
        fs::create_dir_all(scratch.0.join("src")).unwrap();
        fs::write(
            scratch.0.join("Cargo.toml"),
            "[package]\nname=\"fumo-bindgen\"\nversion=\"0.0.0\"\n",
        )
        .unwrap();
        let source = scratch.0.join(format!("src/{name}.udl"));
        fs::write(&source, idl).unwrap();
        // This exercises upstream's real async Kotlin generator, rather than
        // fabricating a boolean or a synthetic future declaration list.
        uniffi::generate(uniffi::GenerateOptions {
            source,
            out_dir: scratch.0.clone(),
            languages: vec![uniffi::TargetLanguage::Kotlin],
            format: false,
            metadata_no_deps: true,
            ..Default::default()
        })
        .unwrap();
        let path = scratch.0.join(format!("uniffi/{0}/{0}.kt", ci.namespace()));
        (ci, fs::read_to_string(path).unwrap())
    }

    #[test]
    fn default_output_is_exact_upstream_output() {
        let (ci, source) = fixture("sync");
        let (output, count) = transform(&ci, &source, Options::default()).unwrap();
        assert_eq!(output, source);
        assert_eq!(count, 0);
    }

    #[test]
    fn sync_omits_only_exact_metadata_helpers_and_keeps_callback_integrity() {
        let (ci, source) = fixture("sync");
        assert!(!ci.has_async_fns());
        let (output, count) = transform(
            &ci,
            &source,
            Options {
                omit_unused_futures: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(count, 48);
        let before: BTreeSet<_> = declarations(&source)
            .unwrap()
            .into_iter()
            .map(|d| d.name)
            .collect();
        let after: BTreeSet<_> = declarations(&output)
            .unwrap()
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(
            before.difference(&after).cloned().collect::<BTreeSet<_>>(),
            future_symbols(&ci)
        );
        assert!(after.is_subset(&before));
        assert!(output.contains("uniffiCallbackInterfaceObserver.register(this)"));
        assert!(output.contains("uniffiCheckContractApiVersion(this)"));
        assert!(output.contains("uniffiCheckApiChecksums(this)"));
        for function in ci.iter_user_ffi_function_definitions() {
            assert!(
                output.contains(function.name()),
                "Missing real export {}",
                function.name()
            );
        }
        for function in ci.iter_rust_buffer_ffi_function_definitions() {
            assert!(
                output.contains(function.name()),
                "Missing RustBuffer helper {}",
                function.name()
            );
        }
    }

    #[test]
    fn real_async_function_keeps_all_helpers_and_suspend_call() {
        let (ci, source) = fixture("async");
        assert!(ci.has_async_fns());
        assert!(source.contains("suspend fun"));
        let (output, count) = transform(
            &ci,
            &source,
            Options {
                omit_unused_futures: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(count, 0);
        assert_eq!(output, source);
    }

    #[test]
    fn real_async_callback_keeps_helpers_and_registered_vtable() {
        let (ci, source) = fixture("async_callback");
        assert!(ci.has_async_callback_interface_definition());
        assert!(source.contains("suspend fun"));
        let (output, count) = transform(
            &ci,
            &source,
            Options {
                omit_unused_futures: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(count, 0);
        assert_eq!(output, source);
        assert!(output.contains("uniffiCallbackInterfaceObserver.register(this)"));
    }

    #[test]
    fn refuses_partial_or_duplicate_helper_lists() {
        let (ci, source) = fixture("sync");
        let d = declarations(&source)
            .unwrap()
            .into_iter()
            .find(|d| future_symbols(&ci).contains(&d.name))
            .unwrap();
        let mut missing = source.clone();
        missing.replace_range(d.start..d.end, "");
        let options = Options {
            omit_unused_futures: true,
            ..Default::default()
        };
        assert!(transform(&ci, &missing, options).is_err());
        let mut duplicate = source.clone();
        duplicate.insert_str(d.start, &source[d.start..d.end]);
        assert!(transform(&ci, &duplicate, options).is_err());
    }

    #[test]
    fn init_trace_preserves_callbacks_checks_and_external_order() {
        let (ci, source) = fixture("sync");
        // A valid generated external init call is preserved in the same order.
        let source = source.replace("uniffiCallbackInterfaceObserver.register(this)",
            "uniffiCallbackInterfaceObserver.register(this)\n        uniffi.external_fixture.uniffiEnsureInitialized()");
        let (output, _) = transform(
            &ci,
            &source,
            Options {
                trace_init: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            declarations(&source).unwrap().len(),
            declarations(&output).unwrap().len()
        );
        assert!(output.contains("FumoUniffi.sync_fixture.Integrity.Register"));
        assert!(output.contains("FumoUniffi.sync_fixture.Init.Register"));
        assert!(output.contains("FumoUniffi.sync_fixture.Init.Callback"));
        assert!(output.contains("finally { android.os.Trace.endSection() }"));
        assert!(
            output
                .find("uniffiCallbackInterfaceObserver.register(this)")
                .unwrap()
                < output
                    .find("uniffi.external_fixture.uniffiEnsureInitialized()")
                    .unwrap()
        );
        assert!(output.contains("uniffiCheckContractApiVersion(this)"));
        assert!(output.contains("uniffiCheckApiChecksums(this)"));
    }

    #[test]
    fn lexer_ignores_declaration_and_brace_text_in_strings_and_nested_comments() {
        let (ci, source) = fixture("sync");
        let header = "/* { /* nested */ external fun fake(): Unit } */\nval fixtureText = \"object UniffiLib { external fun fake() }\"\n";
        let decorated = format!("{header}{source}");
        let (output, removed) = transform(
            &ci,
            &decorated,
            Options {
                omit_unused_futures: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(removed, 48);
        assert!(output.starts_with(header));
    }
}
