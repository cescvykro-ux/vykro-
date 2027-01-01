use crate::VERSION;
use crate::ast::Program;
use crate::backend::{native, wasm};
use crate::diagnostics::Diagnostic;
use crate::interpreter::Interpreter;
use crate::ir::{lower_program, optimize, verify};
use crate::lexer::Lexer;
use crate::ownership;
use crate::package_manager::{Lockfile, Manifest};
use crate::package_manager::{generate_signing_key, sign_lockfile, verify_lockfile};
use crate::parser::Parser;
use crate::semantic::Analyzer;
use crate::studio;
use crate::tooling::formatter::format_program;
use crate::tooling::language_server::LanguageServer;
use crate::tooling::linter::lint;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

pub fn run(args: Vec<String>) -> Result<(), Diagnostic> {
    match args.first().map(String::as_str) {
        None | Some("--help") | Some("-h") => {
            print_help();
            Ok(())
        }
        Some("--version") | Some("-V") => {
            println!("vykro {VERSION}");
            Ok(())
        }
        Some("check") => check(args.get(1)),
        Some("run") => execute_file(args.get(1)),
        Some("build") => build_native(args.get(1)),
        Some("target") => target(args.get(1), args.get(2)),
        Some("new") => new_project(args.get(1)),
        Some("init") => init_project(),
        Some("test") => test_project(),
        Some("clean") => clean_project(),
        Some("inspect") => inspect_project(),
        Some("serve") => serve_web(args.get(1)),
        Some("lock") => lock_project(),
        Some("install") => install_project(),
        Some("add") => add_dependency(args.get(1), args.get(2)),
        Some("remove") => remove_dependency(args.get(1)),
        Some("fmt") => format_file(args.get(1)),
        Some("lint") => lint_file(args.get(1)),
        Some("lsp") => LanguageServer::new()
            .serve()
            .map_err(|error| Diagnostic::error(format!("language server failed: {error}"))),
        Some("studio") => studio_index(args.get(1)),
        Some("sign-lock") => sign_project_lock(),
        Some("verify-lock") => verify_project_lock(),
        Some(command) => Err(Diagnostic::error(format!(
            "unknown command '{command}'. Run 'vykro --help' for available commands."
        ))),
    }
}

fn print_help() {
    println!(
        "Vykro compiler {VERSION}\n\
         \n\
         Usage:\n\
         \tvykro --version\n\
         \tvykro check <file.vyk>\n\
         \tvykro run <file.vyk>\n\
         \tvykro build <file.vyk>\n\
         \tvykro target native <file.vyk>\n\
         \tvykro target wasm <file.vyk>\n\
         \tvykro new <project-name>\n\
         \tvykro init\n\
         \tvykro test\n\
         \tvykro clean\n\
         \tvykro inspect\n\
         \tvykro serve [port]\n\
         \tvykro lock\n\
         \tvykro install\n\
         \tvykro add <name> [version]\n\
         \tvykro remove <name>\n\
         \tvykro fmt <file.vyk>\n\
         \tvykro lint <file.vyk>\n\
         \tvykro lsp\n\
         \tvykro studio [project-path]\n\
         \tvykro sign-lock\n\
         \tvykro verify-lock\n\
         \n\
         Options:\n\
         \t-h, --help       Print this help\n\
         \t-V, --version    Print the compiler version"
    );
}

fn check(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg
        .map(PathBuf::from)
        .ok_or_else(|| Diagnostic::error("missing source file. Usage: vykro check <file.vyk>"))?;

    validate_source_path(&path)?;
    let source = std::fs::read_to_string(&path).map_err(|error| {
        Diagnostic::error(format!("could not read '{}': {error}", path.display()))
    })?;

    let mut lexer = Lexer::new(&source);
    let tokens = lexer.lex();
    if lexer.errors().is_empty() {
        let (program, parse_errors) = Parser::new(tokens).parse();
        if !parse_errors.is_empty() {
            for error in &parse_errors {
                eprintln!(
                    "{}:{}:{}: {}",
                    path.display(),
                    error.span.start_line,
                    error.span.start_column,
                    error.message
                );
            }
            return Err(Diagnostic::error(format!(
                "parsing failed with {} error(s)",
                parse_errors.len()
            )));
        }
        let semantic_errors = Analyzer::default().analyze(&program);
        if !semantic_errors.is_empty() {
            for error in &semantic_errors {
                eprintln!(
                    "{}:{}:{}: {}",
                    path.display(),
                    error.span.start_line,
                    error.span.start_column,
                    error.message
                );
            }
            return Err(Diagnostic::error(format!(
                "semantic analysis failed with {} error(s)",
                semantic_errors.len()
            )));
        }
        let ownership_errors = ownership::analyze(&program);
        if !ownership_errors.is_empty() {
            for error in &ownership_errors {
                eprintln!(
                    "{}:{}:{}: {}",
                    path.display(),
                    error.span.start_line,
                    error.span.start_column,
                    error.message
                );
            }
            return Err(Diagnostic::error(format!(
                "ownership analysis failed with {} error(s)",
                ownership_errors.len()
            )));
        }
        let mut ir = lower_program(&program)
            .map_err(|error| Diagnostic::error(format!("IR lowering failed: {}", error.message)))?;
        verify(&ir)
            .map_err(|error| Diagnostic::error(format!("IR verification failed: {error}")))?;
        optimize(&mut ir);
        println!(
            "checked '{}' ({} bytes, {} AST items)",
            path.display(),
            source.len(),
            program.items.len()
        );
        Ok(())
    } else {
        let errors = lexer.errors();
        for error in errors {
            eprintln!(
                "{}:{}:{}: {}",
                path.display(),
                error.span.start_line,
                error.span.start_column,
                error.message
            );
        }
        Err(Diagnostic::error(format!(
            "lexical analysis failed with {} error(s)",
            errors.len()
        )))
    }
}

fn parse_source(path: &Path) -> Result<Program, Diagnostic> {
    validate_source_path(path)?;
    let source = std::fs::read_to_string(path).map_err(|error| {
        Diagnostic::error(format!("could not read '{}': {error}", path.display()))
    })?;
    let mut lexer = Lexer::new(&source);
    let tokens = lexer.lex();
    if let Some(error) = lexer.errors().first() {
        return Err(Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        )));
    }
    let (program, parse_errors) = Parser::new(tokens).parse();
    if let Some(error) = parse_errors.first() {
        return Err(Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        )));
    }
    Ok(program)
}

fn format_file(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg
        .map(PathBuf::from)
        .ok_or_else(|| Diagnostic::error("missing source file. Usage: vykro fmt <file.vyk>"))?;
    let program = parse_source(&path)?;
    let formatted = format_program(&program);
    std::fs::write(&path, formatted).map_err(|error| {
        Diagnostic::error(format!("could not format '{}': {error}", path.display()))
    })
}

fn lint_file(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg
        .map(PathBuf::from)
        .ok_or_else(|| Diagnostic::error("missing source file. Usage: vykro lint <file.vyk>"))?;
    let program = parse_source(&path)?;
    let diagnostics = lint(&program);
    for diagnostic in &diagnostics {
        eprintln!(
            "{}:{}:{}: {}",
            path.display(),
            diagnostic.span.start_line,
            diagnostic.span.start_column,
            diagnostic.message
        );
    }
    if diagnostics.is_empty() {
        println!("lint passed '{}'", path.display());
        Ok(())
    } else {
        Err(Diagnostic::error(format!(
            "lint found {} warning(s)",
            diagnostics.len()
        )))
    }
}

fn sign_project_lock() -> Result<(), Diagnostic> {
    let root = std::env::current_dir()
        .map_err(|error| Diagnostic::error(format!("could not determine project root: {error}")))?;
    let lock_path = root.join("vykro.lock");
    let lockfile = Lockfile::read(&lock_path).map_err(Diagnostic::error)?;
    let signing_key = generate_signing_key();
    let (signature, public_key) = sign_lockfile(&lockfile, &signing_key);
    let directory = root.join(".vpm");
    std::fs::create_dir_all(&directory).map_err(|error| {
        Diagnostic::error(format!("could not create signing directory: {error}"))
    })?;
    let private_key = signing_key.to_bytes();
    std::fs::write(directory.join("private.key"), hex::encode(private_key))
        .map_err(|error| Diagnostic::error(format!("could not write private key: {error}")))?;
    std::fs::write(directory.join("public.key"), &public_key)
        .map_err(|error| Diagnostic::error(format!("could not write public key: {error}")))?;
    std::fs::write(directory.join("vykro.lock.sig"), &signature)
        .map_err(|error| Diagnostic::error(format!("could not write signature: {error}")))?;
    println!("signed vykro.lock");
    Ok(())
}

fn verify_project_lock() -> Result<(), Diagnostic> {
    let root = std::env::current_dir()
        .map_err(|error| Diagnostic::error(format!("could not determine project root: {error}")))?;
    let lock_path = root.join("vykro.lock");
    let lockfile = Lockfile::read(&lock_path).map_err(Diagnostic::error)?;
    let directory = root.join(".vpm");
    let public_key = std::fs::read_to_string(directory.join("public.key"))
        .map_err(|error| Diagnostic::error(format!("could not read public key: {error}")))?;
    let signature = std::fs::read_to_string(directory.join("vykro.lock.sig"))
        .map_err(|error| Diagnostic::error(format!("could not read signature: {error}")))?;
    verify_lockfile(&lockfile, signature.trim(), public_key.trim())
        .map_err(|error| Diagnostic::error(error.message))?;
    println!("lockfile signature verified");
    Ok(())
}

fn studio_index(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let root = path_arg
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let project = studio::index_project(&root).map_err(|error| Diagnostic::error(error.message))?;
    let json = serde_json::to_string_pretty(&project).map_err(|error| {
        Diagnostic::error(format!("could not serialize Studio project: {error}"))
    })?;
    println!("{json}");
    Ok(())
}

fn validate_source_path(path: &Path) -> Result<(), Diagnostic> {
    if path.extension().and_then(|extension| extension.to_str()) != Some("vyk") {
        return Err(Diagnostic::error(format!(
            "'{}' does not have the .vyk source extension",
            path.display()
        )));
    }

    if !path.is_file() {
        return Err(Diagnostic::error(format!(
            "source file '{}' was not found",
            path.display()
        )));
    }

    Ok(())
}

fn load_program(path: &Path) -> Result<Program, Diagnostic> {
    validate_source_path(path)?;
    let source = std::fs::read_to_string(path).map_err(|error| {
        Diagnostic::error(format!("could not read '{}': {error}", path.display()))
    })?;
    let mut lexer = Lexer::new(&source);
    let tokens = lexer.lex();
    if let Some(error) = lexer.errors().first() {
        return Err(Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        )));
    }
    let (program, parse_errors) = Parser::new(tokens).parse();
    if let Some(error) = parse_errors.first() {
        return Err(Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        )));
    }
    let semantic_errors = Analyzer::default().analyze(&program);
    if let Some(error) = semantic_errors.first() {
        return Err(Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        )));
    }
    if let Some(error) = ownership::analyze(&program).first() {
        return Err(Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        )));
    }
    let mut ir = lower_program(&program).map_err(|error| {
        Diagnostic::error(format!(
            "{}: IR lowering failed: {}",
            path.display(),
            error.message
        ))
    })?;
    verify(&ir).map_err(|error| {
        Diagnostic::error(format!(
            "{}: IR verification failed: {error}",
            path.display()
        ))
    })?;
    optimize(&mut ir);
    Ok(program)
}

fn execute_file(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg
        .map(PathBuf::from)
        .ok_or_else(|| Diagnostic::error("missing source file. Usage: vykro run <file.vyk>"))?;
    let program = load_program(&path)?;
    Interpreter::new().run(&program).map_err(|error| {
        Diagnostic::error(format!(
            "{}:{}:{}: {}",
            path.display(),
            error.span.start_line,
            error.span.start_column,
            error.message
        ))
    })
}

fn build_native(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    target_native(path_arg)
}

fn target(target_arg: Option<&String>, path_arg: Option<&String>) -> Result<(), Diagnostic> {
    match target_arg.map(String::as_str) {
        Some("native") => target_native(path_arg),
        Some("wasm") => target_wasm(path_arg),
        Some("web") => target_web(path_arg),
        Some("windows") | Some("linux") | Some("macos") => target_host_native(target_arg, path_arg),
        Some("android") => Err(Diagnostic::error(
            "Android target is planned; the Android SDK/toolchain integration is not implemented",
        )),
        Some("ios") => Err(Diagnostic::error(
            "iOS target is planned; the Apple toolchain integration is not implemented",
        )),
        Some(target) => Err(Diagnostic::error(format!(
            "unknown target '{target}'. Available targets: native, wasm, web"
        ))),
        None => Err(Diagnostic::error(
            "missing target. Usage: vykro target <native|wasm|web|...> <file.vyk>",
        )),
    }
}

fn target_native(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg
        .map(PathBuf::from)
        .ok_or_else(|| Diagnostic::error("missing source file. Usage: vykro build <file.vyk>"))?;
    let program = load_program(&path)?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("vykro");
    let output = PathBuf::from("target")
        .join("native")
        .join(if cfg!(windows) {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        });
    let artifact =
        native::build(&program, &output).map_err(|error| Diagnostic::error(error.message))?;
    println!("built native executable '{}'", artifact.display());
    Ok(())
}

fn target_wasm(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg.map(PathBuf::from).ok_or_else(|| {
        Diagnostic::error("missing source file. Usage: vykro target wasm <file.vyk>")
    })?;
    let program = load_program(&path)?;
    let module = wasm::build(&program).map_err(|error| Diagnostic::error(error.message))?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("vykro");
    let output = PathBuf::from("target")
        .join("wasm")
        .join(format!("{stem}.wasm"));
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            Diagnostic::error(format!("could not create output directory: {error}"))
        })?;
    }
    std::fs::write(&output, module).map_err(|error| {
        Diagnostic::error(format!("could not write '{}': {error}", output.display()))
    })?;
    println!("built WebAssembly module '{}'", output.display());
    Ok(())
}

fn target_web(path_arg: Option<&String>) -> Result<(), Diagnostic> {
    let path = path_arg.map(PathBuf::from).ok_or_else(|| {
        Diagnostic::error("missing source file. Usage: vykro target web <file.vyk>")
    })?;
    let program = load_program(&path)?;
    let module = wasm::build(&program).map_err(|error| Diagnostic::error(error.message))?;
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("vykro");
    let output = PathBuf::from("target").join("web");
    std::fs::create_dir_all(&output).map_err(|error| {
        Diagnostic::error(format!("could not create web target directory: {error}"))
    })?;
    let wasm_path = output.join(format!("{stem}.wasm"));
    std::fs::write(&wasm_path, module).map_err(|error| {
        Diagnostic::error(format!(
            "could not write '{}': {error}",
            wasm_path.display()
        ))
    })?;
    let css = r##":root {
  color-scheme: dark;
  --bg: #08090d;
  --panel: rgba(20, 22, 29, 0.88);
  --panel-strong: #161820;
  --border: rgba(255, 255, 255, 0.09);
  --text: #f5f7fb;
  --muted: #9da4b2;
  --accent: #b8f23d;
  --accent-dark: #86b82a;
  --cyan: #66d9ef;
  font-family: Inter, ui-sans-serif, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
}

* { box-sizing: border-box; }

body {
  margin: 0;
  min-width: 320px;
  min-height: 100vh;
  background:
    radial-gradient(circle at 85% 12%, rgba(184, 242, 61, 0.08), transparent 24rem),
    radial-gradient(circle at 10% 90%, rgba(102, 217, 239, 0.07), transparent 30rem),
    var(--bg);
  color: var(--text);
}

body::before {
  content: "";
  position: fixed;
  inset: 0;
  pointer-events: none;
  background-image:
    linear-gradient(rgba(255,255,255,.025) 1px, transparent 1px),
    linear-gradient(90deg, rgba(255,255,255,.025) 1px, transparent 1px);
  background-size: 48px 48px;
  mask-image: linear-gradient(to bottom, rgba(0,0,0,.7), transparent 80%);
}

.shell {
  position: relative;
  width: min(1120px, calc(100% - 40px));
  margin: 0 auto;
  padding: 28px 0 48px;
}

.topbar, .brand, .hero, .card header, .details div {
  display: flex;
  align-items: center;
}

.topbar { justify-content: space-between; min-height: 56px; }

.brand { gap: 11px; }
.brand-mark {
  display: grid;
  place-items: center;
  width: 38px;
  height: 38px;
  border-radius: 11px;
  background: var(--accent);
  color: #11140b;
  font-weight: 900;
  box-shadow: 0 10px 30px rgba(184, 242, 61, .16);
}
.brand strong, .brand small { display: block; }
.brand strong { font-size: 15px; letter-spacing: .02em; }
.brand small { margin-top: 2px; color: var(--muted); font-size: 11px; }

.status {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 12px;
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 8px 12px;
  background: rgba(14, 15, 20, .72);
}
.status span {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--accent);
  box-shadow: 0 0 12px var(--accent);
}

.hero {
  justify-content: space-between;
  gap: 32px;
  min-height: 260px;
  border-bottom: 1px solid var(--border);
}
.eyebrow, .card-kicker {
  margin: 0 0 12px;
  color: var(--accent);
  font-size: 11px;
  font-weight: 800;
  letter-spacing: .18em;
}
.hero h1 {
  margin: 0;
  max-width: 760px;
  font-size: clamp(48px, 9vw, 92px);
  line-height: .92;
  letter-spacing: -.065em;
}
.lede {
  margin: 20px 0 0;
  color: var(--muted);
  font-size: 16px;
}

.run-button {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  gap: 10px;
  border: 0;
  border-radius: 14px;
  padding: 15px 18px;
  background: var(--accent);
  color: #11140b;
  font: inherit;
  font-weight: 800;
  cursor: pointer;
  box-shadow: 0 16px 44px rgba(184, 242, 61, .12);
  transition: transform .16s ease, background .16s ease;
}
.run-button:hover { transform: translateY(-2px); background: #c7ff52; }
.run-button:active { transform: translateY(0); }
.run-button.loading { opacity: .72; pointer-events: none; }
.play-icon { font-size: 11px; }

.grid {
  display: grid;
  grid-template-columns: minmax(0, 1.7fr) minmax(260px, .7fr);
  gap: 18px;
  margin-top: 18px;
}
.card {
  border: 1px solid var(--border);
  border-radius: 18px;
  background: var(--panel);
  backdrop-filter: blur(18px);
  box-shadow: 0 24px 80px rgba(0,0,0,.24);
}
.card header {
  justify-content: space-between;
  min-height: 82px;
  padding: 18px 20px;
  border-bottom: 1px solid var(--border);
}
.card h2 { margin: 0; font-size: 18px; }
.card-kicker { margin-bottom: 7px; color: var(--muted); }
.icon-button {
  width: 34px;
  height: 34px;
  border: 1px solid var(--border);
  border-radius: 9px;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}
.icon-button:hover { color: var(--text); border-color: rgba(255,255,255,.18); }

.terminal {
  min-height: 245px;
  padding: 20px;
  font: 14px/1.7 "Cascadia Code", "SFMono-Regular", Consolas, monospace;
  overflow: auto;
}
.terminal-line { color: var(--text); }
.terminal-line span { color: var(--cyan); }
.terminal-line.muted { color: var(--muted); }
.terminal-line.success { color: var(--accent); }

.details { margin: 0; padding: 8px 20px 16px; }
.details div {
  justify-content: space-between;
  gap: 20px;
  min-height: 56px;
  border-bottom: 1px solid var(--border);
}
.details div:last-child { border-bottom: 0; }
.details dt { color: var(--muted); font-size: 13px; }
.details dd { margin: 0; font-size: 13px; text-align: right; }

@media (max-width: 760px) {
  .shell { width: min(100% - 28px, 1120px); padding-top: 16px; }
  .hero { align-items: flex-start; flex-direction: column; justify-content: center; min-height: 300px; }
  .hero h1 { font-size: clamp(44px, 16vw, 72px); }
  .grid { grid-template-columns: 1fr; }
  .run-button { width: 100%; justify-content: center; }
}
"##;
    std::fs::write(output.join("app.css"), css)
        .map_err(|error| Diagnostic::error(format!("could not write app.css: {error}")))?;
    let js = r##"const wasmName = "__VYKRO_MODULE__.wasm";
const runButton = document.querySelector("#run-button");
const terminal = document.querySelector("#terminal");
const status = document.querySelector("#connection-status");
const buildState = document.querySelector("#build-state");
const copyButton = document.querySelector("#copy-button");

function setStatus(text, active = true) {
  status.innerHTML = `<span></span> ${text}`;
  status.style.opacity = active ? "1" : ".72";
}

function appendLine(text, type = "") {
  const line = document.createElement("div");
  line.className = `terminal-line ${type}`;
  line.textContent = text;
  terminal.append(line);
  terminal.scrollTop = terminal.scrollHeight;
}

async function runApplication() {
  runButton.classList.add("loading");
  runButton.firstElementChild.textContent = "●";
  terminal.innerHTML = "";
  appendLine("vykro run --target web", "muted");
  setStatus("Starting");

  try {
    const response = await fetch(`./${wasmName}`);
    if (!response.ok) throw new Error(`Could not load WebAssembly module (${response.status})`);
    const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
    const result = instance.exports._start();
    appendLine(`application result: ${result}`, "success");
    buildState.textContent = "Running";
    setStatus("Running");
  } catch (error) {
    appendLine(`error: ${error.message}`, "");
    buildState.textContent = "Web error";
    setStatus("Unavailable", false);
  } finally {
    runButton.classList.remove("loading");
    runButton.firstElementChild.textContent = "▶";
  }
}

runButton.addEventListener("click", runApplication);
copyButton.addEventListener("click", async () => {
  await navigator.clipboard?.writeText(terminal.textContent);
  copyButton.textContent = "✓";
  setTimeout(() => { copyButton.textContent = "⧉"; }, 900);
});

setStatus("Ready");
appendLine("vykro runtime initialized", "muted");
"##
    .replace("__VYKRO_MODULE__", stem);
    std::fs::write(output.join("app.js"), js)
        .map_err(|error| Diagnostic::error(format!("could not write app.js: {error}")))?;
    let html = format!(
        r##"<!doctype html>
<html>
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>{stem} · Vykro</title>
    <link rel="stylesheet" href="./app.css">
  </head>
  <body>
    <main class="shell">
      <nav class="topbar">
        <div class="brand">
          <span class="brand-mark">V</span>
          <div>
            <strong>Vykro</strong>
            <small>Web runtime</small>
          </div>
        </div>
        <div class="status" id="connection-status"><span></span> Ready</div>
      </nav>

      <section class="hero">
        <div>
          <p class="eyebrow">NATIVE SPEED · WEB DELIVERY</p>
          <h1>{stem}</h1>
          <p class="lede">A compiled Vykro application running locally through WebAssembly.</p>
        </div>
        <button class="run-button" id="run-button" type="button">
          <span class="play-icon">▶</span>
          Run application
        </button>
      </section>

      <section class="grid">
        <article class="card output-card">
          <header>
            <div>
              <p class="card-kicker">RUNTIME</p>
              <h2>Output</h2>
            </div>
            <button class="icon-button" id="copy-button" type="button" aria-label="Copy output">⧉</button>
          </header>
          <div class="terminal" id="terminal">
            <div class="terminal-line muted"><span>vykro</span> loading runtime...</div>
          </div>
        </article>

        <article class="card details-card">
          <header>
            <div>
              <p class="card-kicker">BUILD</p>
              <h2>Application</h2>
            </div>
          </header>
          <dl class="details">
            <div><dt>Target</dt><dd>WebAssembly</dd></div>
            <div><dt>Module</dt><dd>{stem}.wasm</dd></div>
            <div><dt>State</dt><dd id="build-state">Compiled</dd></div>
          </dl>
        </article>
      </section>
    </main>
    <script type="module" src="./app.js"></script>
  </body>
</html>
"##
    );
    let html_path = output.join("index.html");
    std::fs::write(&html_path, html).map_err(|error| {
        Diagnostic::error(format!(
            "could not write '{}': {error}",
            html_path.display()
        ))
    })?;
    println!(
        "built web app artifacts '{}' and '{}'",
        html_path.display(),
        wasm_path.display()
    );
    Ok(())
}

fn target_host_native(
    target_arg: Option<&String>,
    path_arg: Option<&String>,
) -> Result<(), Diagnostic> {
    let requested = target_arg.map(String::as_str).unwrap_or("unknown");
    let host = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "unknown"
    };
    if requested != host {
        return Err(Diagnostic::error(format!(
            "{requested} cross-compilation is not implemented on this {host} host"
        )));
    }
    target_native(path_arg)
}

fn new_project(name_arg: Option<&String>) -> Result<(), Diagnostic> {
    let name = name_arg.ok_or_else(|| {
        Diagnostic::error("missing project name. Usage: vykro new <project-name>")
    })?;
    init_directory(&PathBuf::from(name), name)
}

fn init_project() -> Result<(), Diagnostic> {
    let directory = std::env::current_dir().map_err(|error| {
        Diagnostic::error(format!("could not determine current directory: {error}"))
    })?;
    let name = directory
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("vykro-project");
    init_directory(&directory, name)
}

fn init_directory(directory: &Path, name: &str) -> Result<(), Diagnostic> {
    let src = directory.join("src");
    std::fs::create_dir_all(&src).map_err(|error| {
        Diagnostic::error(format!(
            "could not create project directory '{}': {error}",
            directory.display()
        ))
    })?;
    std::fs::write(
        directory.join("vykro.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n"),
    )
    .map_err(|error| Diagnostic::error(format!("could not write vykro.toml: {error}")))?;
    std::fs::write(src.join("main.vyk"), "show \"Hello, Vykro\"\n")
        .map_err(|error| Diagnostic::error(format!("could not write src/main.vyk: {error}")))?;
    println!(
        "initialized Vykro project '{}' in '{}'",
        name,
        directory.display()
    );
    Ok(())
}

fn test_project() -> Result<(), Diagnostic> {
    let root = std::env::current_dir().map_err(|error| {
        Diagnostic::error(format!("could not determine current directory: {error}"))
    })?;
    let mut files = Vec::new();
    for directory_name in ["tests", "examples", "src"] {
        collect_vyk_files(&root.join(directory_name), &mut files);
    }
    if files.is_empty() {
        return Err(Diagnostic::error(
            "no .vyk test, example, or source files found",
        ));
    }
    let mut failures = 0usize;
    for file in &files {
        match load_program(file).and_then(|program| {
            Interpreter::new().run(&program).map_err(|error| {
                Diagnostic::error(format!(
                    "{}:{}:{}: {}",
                    file.display(),
                    error.span.start_line,
                    error.span.start_column,
                    error.message
                ))
            })
        }) {
            Ok(()) => println!("PASS {}", file.display()),
            Err(error) => {
                failures += 1;
                eprintln!("FAIL {}: {error}", file.display());
            }
        }
    }
    if failures == 0 {
        println!("{} test file(s) passed", files.len());
        Ok(())
    } else {
        Err(Diagnostic::error(format!(
            "{} of {} test file(s) failed",
            failures,
            files.len()
        )))
    }
}

fn collect_vyk_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_vyk_files(&path, files);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("vyk") {
            files.push(path);
        }
    }
}

fn clean_project() -> Result<(), Diagnostic> {
    let target = PathBuf::from("target");
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|error| {
            Diagnostic::error(format!("could not clean '{}': {error}", target.display()))
        })?;
    }
    println!("cleaned target directory");
    Ok(())
}

fn inspect_project() -> Result<(), Diagnostic> {
    let manifest_path = PathBuf::from("vykro.toml");
    let manifest = Manifest::from_file(&manifest_path).map_err(Diagnostic::error)?;
    println!(
        "{} {} ({} dependencies)",
        manifest.package.name,
        manifest.package.version,
        manifest.dependency_count()
    );
    for (name, dependency) in manifest.dependencies {
        match dependency {
            crate::package_manager::Dependency::Version(version) => {
                println!("{name} = {version}");
            }
            crate::package_manager::Dependency::Local { path } => {
                println!("{name} = local:{path}");
            }
            crate::package_manager::Dependency::Git { git, rev } => {
                println!(
                    "{name} = git:{git}{}",
                    rev.map(|rev| format!("#{rev}")).unwrap_or_default()
                );
            }
        }
    }
    Ok(())
}

fn lock_project() -> Result<(), Diagnostic> {
    let root = std::env::current_dir()
        .map_err(|error| Diagnostic::error(format!("could not determine project root: {error}")))?;
    let manifest_path = root.join("vykro.toml");
    let manifest = Manifest::from_file(&manifest_path).map_err(Diagnostic::error)?;
    let lockfile = Lockfile::resolve(&root, &manifest).map_err(Diagnostic::error)?;
    lockfile
        .write(&root.join("vykro.lock"))
        .map_err(Diagnostic::error)?;
    println!(
        "generated vykro.lock with {} dependency entry/entries",
        lockfile.dependencies.len()
    );
    Ok(())
}

fn install_project() -> Result<(), Diagnostic> {
    let root = std::env::current_dir()
        .map_err(|error| Diagnostic::error(format!("could not determine project root: {error}")))?;
    let manifest_path = root.join("vykro.toml");
    let manifest = Manifest::from_file(&manifest_path).map_err(Diagnostic::error)?;
    let lock_path = root.join("vykro.lock");
    let lockfile = if lock_path.is_file() {
        let existing = Lockfile::read(&lock_path).map_err(Diagnostic::error)?;
        let resolved = Lockfile::resolve(&root, &manifest).map_err(Diagnostic::error)?;
        if existing != resolved {
            return Err(Diagnostic::error(
                "vykro.lock is stale; run 'vykro lock' and review dependency changes",
            ));
        }
        existing
    } else {
        let resolved = Lockfile::resolve(&root, &manifest).map_err(Diagnostic::error)?;
        resolved.write(&lock_path).map_err(Diagnostic::error)?;
        resolved
    };
    println!(
        "dependencies verified: {} lock entry/entries",
        lockfile.dependencies.len()
    );
    Ok(())
}

fn add_dependency(
    name_arg: Option<&String>,
    version_arg: Option<&String>,
) -> Result<(), Diagnostic> {
    let name = name_arg.ok_or_else(|| {
        Diagnostic::error("missing dependency name. Usage: vykro add <name> [version]")
    })?;
    let root = std::env::current_dir()
        .map_err(|error| Diagnostic::error(format!("could not determine project root: {error}")))?;
    let manifest_path = root.join("vykro.toml");
    let mut manifest = Manifest::from_file(&manifest_path).map_err(Diagnostic::error)?;
    let version = version_arg.cloned().unwrap_or_else(|| "0.1.0".to_string());
    manifest.dependencies.insert(
        name.clone(),
        crate::package_manager::Dependency::Version(version.clone()),
    );
    let text = toml::to_string_pretty(&manifest)
        .map_err(|error| Diagnostic::error(format!("could not serialize manifest: {error}")))?;
    std::fs::write(&manifest_path, text).map_err(|error| {
        Diagnostic::error(format!(
            "could not write '{}': {error}",
            manifest_path.display()
        ))
    })?;
    lock_project()?;
    println!("added dependency '{name}' at version '{version}'");
    Ok(())
}

fn remove_dependency(name_arg: Option<&String>) -> Result<(), Diagnostic> {
    let name = name_arg
        .ok_or_else(|| Diagnostic::error("missing dependency name. Usage: vykro remove <name>"))?;
    let root = std::env::current_dir()
        .map_err(|error| Diagnostic::error(format!("could not determine project root: {error}")))?;
    let manifest_path = root.join("vykro.toml");
    let mut manifest = Manifest::from_file(&manifest_path).map_err(Diagnostic::error)?;
    if manifest.dependencies.remove(name).is_none() {
        return Err(Diagnostic::error(format!(
            "dependency '{name}' was not declared"
        )));
    }
    let text = toml::to_string_pretty(&manifest)
        .map_err(|error| Diagnostic::error(format!("could not serialize manifest: {error}")))?;
    std::fs::write(&manifest_path, text).map_err(|error| {
        Diagnostic::error(format!(
            "could not write '{}': {error}",
            manifest_path.display()
        ))
    })?;
    lock_project()?;
    println!("removed dependency '{name}'");
    Ok(())
}

fn decode_http_path(path: &str) -> Result<String, ()> {
    let path = path.split('?').next().unwrap_or(path);
    if path.is_empty() {
        return Ok("index.html".to_string());
    }
    if path.starts_with('\\')
        || path.starts_with('/')
        || path.contains(':')
        || path.chars().any(|character| character.is_control())
    {
        return Err(());
    }

    let bytes = path.as_bytes();
    let mut decoded = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(());
            }
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(());
            };
            decoded.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let decoded = String::from_utf8(decoded).map_err(|_| ())?;
    if decoded.starts_with('\\')
        || decoded.starts_with('/')
        || decoded.contains(':')
        || decoded.chars().any(|character| character.is_control())
    {
        return Err(());
    }
    if decoded
        .split(['/', '\\'])
        .any(|component| component == "..")
    {
        return Err(());
    }
    Ok(decoded)
}

fn resolve_web_file(root: &Path, relative: &str) -> Result<PathBuf, ()> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return Err(());
    }
    if path.components().any(|component| {
        matches!(
            component,
            std::path::Component::Prefix(_)
                | std::path::Component::RootDir
                | std::path::Component::ParentDir
        )
    }) {
        return Err(());
    }
    let candidate = root.join(path);
    let canonical = std::fs::canonicalize(&candidate).map_err(|_| ())?;
    if !canonical.starts_with(root) {
        return Err(());
    }
    Ok(canonical)
}

fn serve_web(port_arg: Option<&String>) -> Result<(), Diagnostic> {
    let port = match port_arg {
        Some(value) => value.parse::<u16>().map_err(|_| {
            Diagnostic::error(format!(
                "invalid port '{value}'. Use a value from 1 to 65535"
            ))
        })?,
        None => 8000,
    };
    if port == 0 {
        return Err(Diagnostic::error("port must be from 1 to 65535"));
    }
    let root = PathBuf::from("target").join("web");
    if !root.join("index.html").is_file() {
        return Err(Diagnostic::error(
            "web app not built. Run 'vykro target web <file.vyk>' first",
        ));
    }
    let address = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&address).map_err(|error| {
        Diagnostic::error(format!("could not start web server on {address}: {error}"))
    })?;
    println!("Vykro app available at http://{address}");
    println!("Press Ctrl+C to stop.");

    for connection in listener.incoming() {
        let mut stream = match connection {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("connection error: {error}");
                continue;
            }
        };
        let mut request = [0u8; 8192];
        let bytes_read = match stream.read(&mut request) {
            Ok(bytes_read) => bytes_read,
            Err(error) => {
                eprintln!("request read error: {error}");
                continue;
            }
        };
        if bytes_read == 0 {
            continue;
        }
        let request_text = String::from_utf8_lossy(&request[..bytes_read]);
        let path = request_text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("/");
        let relative = if path == "/" || path.is_empty() {
            "index.html"
        } else {
            path.trim_start_matches('/')
        };
        let relative = match decode_http_path(relative) {
            Ok(relative) => relative,
            Err(_) => {
                let response =
                    "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(response.as_bytes());
                continue;
            }
        };
        let canonical_root = match std::fs::canonicalize(&root) {
            Ok(root) => root,
            Err(_) => {
                let _ = stream.write_all(
                    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
        };
        let file_path = match resolve_web_file(&canonical_root, &relative) {
            Ok(file_path) => file_path,
            Err(_) => {
                let response =
                    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(response.as_bytes());
                continue;
            }
        };
        match std::fs::read(&file_path) {
            Ok(contents) => {
                let content_type = match file_path
                    .extension()
                    .and_then(|extension| extension.to_str())
                {
                    Some("html") => "text/html; charset=utf-8",
                    Some("css") => "text/css; charset=utf-8",
                    Some("js") => "text/javascript; charset=utf-8",
                    Some("wasm") => "application/wasm",
                    _ => "application/octet-stream",
                };
                let headers = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    contents.len()
                );
                let _ = stream.write_all(headers.as_bytes());
                let _ = stream.write_all(&contents);
            }
            Err(_) => {
                let body = b"Not Found";
                let response = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.write_all(body);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_source(contents: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("vykro-{unique}.vyk"));
        std::fs::write(&path, contents).expect("temporary source should be writable");
        path
    }

    #[test]
    fn check_accepts_a_lexically_valid_source_file() {
        let path = temporary_source("let language := \"Vykro\"\n");
        let result = check(Some(&path.as_os_str().to_string_lossy().to_string()));
        assert!(result.is_ok());
        std::fs::remove_file(path).expect("temporary source should be removable");
    }

    #[test]
    fn check_reports_a_lexical_error() {
        let path = temporary_source("let value := $\n");
        let result = check(Some(&path.as_os_str().to_string_lossy().to_string()));
        assert!(result.is_err());
        let diagnostic = result.expect_err("invalid character should fail checking");
        assert!(diagnostic.message.contains("lexical analysis failed"));
        std::fs::remove_file(path).expect("temporary source should be removable");
    }

    #[test]
    fn decodes_valid_web_paths_and_rejects_malformed_paths() {
        assert_eq!(decode_http_path("index.html"), Ok("index.html".to_string()));
        assert_eq!(
            decode_http_path("assets/app%20name.js"),
            Ok("assets/app name.js".to_string())
        );
        assert!(decode_http_path("../secret.txt").is_err());
        assert!(decode_http_path("C:%5Csecret.txt").is_err());
        assert!(decode_http_path("%ZZ").is_err());
    }

    #[test]
    fn resolves_only_files_inside_canonical_web_root() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("vykro-web-{unique}"));
        std::fs::create_dir_all(&root).expect("root should be created");
        std::fs::write(root.join("index.html"), "ok").expect("file should be written");
        let canonical = std::fs::canonicalize(&root).expect("root should canonicalize");
        assert!(resolve_web_file(&canonical, "index.html").is_ok());
        assert!(resolve_web_file(&canonical, "../secret.txt").is_err());
        assert!(resolve_web_file(&canonical, "C:\\secret.txt").is_err());
        std::fs::remove_dir_all(root).expect("root should be removable");
    }
}
