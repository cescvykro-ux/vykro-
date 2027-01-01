use crate::paths::find_vykro_bin;
use crate::toolchain::configure_no_window;
use crate::workspace::WorkspaceState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type EventSink = Arc<dyn Fn(&str, Value) + Send + Sync>;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VpmAction {
    Lock,
    Install,
    Add,
    Remove,
    SignLock,
    VerifyLock,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GitAction {
    Stage,
    Unstage,
    Commit,
}

/// Explicitly allowlisted job requests. There is intentionally NO variant that
/// accepts an arbitrary executable or arbitrary raw command line.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobRequest {
    RunFile { file: String },
    BuildFile { file: String, output: Option<String> },
    BuildAndRun { file: String },
    TargetWasm { file: String },
    TargetWeb { file: String },
    RunWasm { file: String },
    TestProject,
    LintFile { file: String },
    FormatFile { file: String },
    NewProject { parent_dir: String, name: String },
    Vpm {
        action: VpmAction,
        name: Option<String>,
        version: Option<String>,
    },
    Git {
        action: GitAction,
        message: Option<String>,
        paths: Option<Vec<String>>,
    },
}

#[derive(Debug, Clone)]
pub struct StepSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub display: String,
    pub write_file_first: Option<(PathBuf, String)>,
}

#[derive(Debug, Clone)]
pub struct JobPlan {
    pub label: String,
    pub kind_label: String,
    pub steps: Vec<StepSpec>,
    pub artifact_on_success: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningJobInfo {
    pub job_id: u64,
    pub label: String,
    pub kind: String,
}

struct RunningEntry {
    current_child: Arc<Mutex<Option<Child>>>,
    cancelled: Arc<AtomicBool>,
    label: String,
    kind: String,
}

struct Inner {
    next_id: AtomicU64,
    running: Mutex<HashMap<u64, RunningEntry>>,
}

#[derive(Clone)]
pub struct ProcessManager {
    inner: Arc<Inner>,
}

impl Default for ProcessManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                next_id: AtomicU64::new(1),
                running: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn list_running(&self) -> Vec<RunningJobInfo> {
        self.inner
            .running
            .lock()
            .map(|map| {
                map.iter()
                    .map(|(id, entry)| RunningJobInfo {
                        job_id: *id,
                        label: entry.label.clone(),
                        kind: entry.kind.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn start_job(
        &self,
        workspace: &WorkspaceState,
        request: JobRequest,
        sink: EventSink,
    ) -> Result<u64, String> {
        let plan = build_plan(workspace, &request)?;
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let cancelled = Arc::new(AtomicBool::new(false));
        let current_child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        self.inner
            .running
            .lock()
            .map_err(|_| "process manager lock poisoned")?
            .insert(
                id,
                RunningEntry {
                    current_child: current_child.clone(),
                    cancelled: cancelled.clone(),
                    label: plan.label.clone(),
                    kind: plan.kind_label.clone(),
                },
            );

        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name(format!("vykro-job-{id}"))
            .spawn(move || {
                run_plan(id, plan, cancelled, current_child, inner, sink);
            })
            .map_err(|e| format!("could not spawn job worker thread: {e}"))?;
        Ok(id)
    }

    pub fn cancel_job(&self, job_id: u64) -> Result<bool, String> {
        let guard = self
            .inner
            .running
            .lock()
            .map_err(|_| "process manager lock poisoned")?;
        let Some(entry) = guard.get(&job_id) else {
            return Ok(false);
        };
        entry.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = entry.current_child.lock()
            && let Some(child) = slot.as_mut()
        {
            let _ = child.kill();
        }
        Ok(true)
    }

    pub fn kill_all(&self) {
        if let Ok(map) = self.inner.running.lock() {
            for entry in map.values() {
                entry.cancelled.store(true, Ordering::SeqCst);
                if let Ok(mut slot) = entry.current_child.lock()
                    && let Some(child) = slot.as_mut()
                {
                    let _ = child.kill();
                }
            }
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Ok(map) = self.running.lock() {
            for entry in map.values() {
                entry.cancelled.store(true, Ordering::SeqCst);
            }
        }
    }
}

fn validate_pkg_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if ok {
        Ok(())
    } else {
        Err(format!("invalid package name '{name}': expected [A-Za-z0-9][A-Za-z0-9_-]*"))
    }
}

fn validate_version_req(version: &str) -> Result<(), String> {
    let ok = !version.is_empty()
        && version.len() <= 64
        && version.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '.' | '+' | '-' | '^' | '~' | '*' | '=' | '<' | '>' | ' ')
        });
    if ok {
        Ok(())
    } else {
        Err(format!("invalid version requirement '{version}'"))
    }
}

pub fn default_native_output(root: &Path, source_file: &Path) -> PathBuf {
    let stem = source_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("vykro");
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    root.join("target")
        .join("native")
        .join(format!("{stem}{suffix}"))
}

pub fn build_plan(workspace: &WorkspaceState, request: &JobRequest) -> Result<JobPlan, String> {
    match request {
        JobRequest::NewProject { parent_dir, name } => {
            validate_pkg_name(name)?;
            let parent = PathBuf::from(parent_dir);
            if !parent.is_dir() {
                return Err(format!(
                    "parent directory '{}' does not exist or is not a folder",
                    parent.display()
                ));
            }
            if parent.join(name).exists() {
                return Err(format!(
                    "target project folder '{}' already exists",
                    parent.join(name).display()
                ));
            }
            let vykro = find_vykro_bin()
                .ok_or_else(|| "vykro compiler binary not found; build vykro first".to_string())?;
            let cwd = parent.canonicalize().unwrap_or(parent);
            return Ok(JobPlan {
                label: format!("vykro new {name}"),
                kind_label: "new_project".to_string(),
                steps: vec![StepSpec {
                    program: vykro,
                    args: vec!["new".to_string(), name.clone()],
                    cwd: cwd.clone(),
                    display: format!("vykro new {name}  (in {})", cwd.display()),
                    write_file_first: None,
                }],
                artifact_on_success: Some(cwd.join(name).to_string_lossy().to_string()),
            });
        }
        JobRequest::TestProject => {
            let root = workspace.current_root()?;
            let vykro = require_vykro()?;
            return Ok(JobPlan {
                label: "vykro test".to_string(),
                kind_label: "test".to_string(),
                steps: vec![StepSpec {
                    program: vykro,
                    args: vec!["test".to_string()],
                    cwd: root.clone(),
                    display: format!("vykro test  (in {})", root.display()),
                    write_file_first: None,
                }],
                artifact_on_success: None,
            });
        }
        JobRequest::Vpm { action, name, version } => {
            let root = workspace.current_root()?;
            if !root.join("vykro.toml").is_file() {
                return Err(format!(
                    "no vykro.toml manifest found in '{}' — VPM commands require a Vykro package",
                    root.display()
                ));
            }
            let vykro = require_vykro()?;
            let (label, args) = match action {
                VpmAction::Lock => ("vykro lock".to_string(), vec!["lock".to_string()]),
                VpmAction::Install => ("vykro install".to_string(), vec!["install".to_string()]),
                VpmAction::SignLock => (
                    "vykro sign-lock".to_string(),
                    vec!["sign-lock".to_string()],
                ),
                VpmAction::VerifyLock => (
                    "vykro verify-lock".to_string(),
                    vec!["verify-lock".to_string()],
                ),
                VpmAction::Add => {
                    let pkg = name.as_deref().ok_or("add requires a package name")?;
                    validate_pkg_name(pkg)?;
                    let mut a = vec!["add".to_string(), pkg.to_string()];
                    if let Some(ver) = version.as_deref().filter(|s| !s.trim().is_empty()) {
                        validate_version_req(ver)?;
                        a.push(ver.to_string());
                    }
                    (format!("vykro {}", a.join(" ")), a)
                }
                VpmAction::Remove => {
                    let pkg = name.as_deref().ok_or("remove requires a package name")?;
                    validate_pkg_name(pkg)?;
                    (format!("vykro remove {pkg}"), vec!["remove".to_string(), pkg.to_string()])
                }
            };
            return Ok(JobPlan {
                label: label.clone(),
                kind_label: "vpm".to_string(),
                steps: vec![StepSpec {
                    program: vykro,
                    args,
                    cwd: root.clone(),
                    display: format!("{label}  (in {})", root.display()),
                    write_file_first: None,
                }],
                artifact_on_success: None,
            });
        }
        JobRequest::Git {
            action,
            message,
            paths,
        } => {
            let root = workspace.current_root()?;
            let git = crate::paths::find_on_path("git")
                .ok_or_else(|| "git executable was not found on PATH".to_string())?;
            let (label, mut args) = match action {
                GitAction::Stage => ("git add".to_string(), vec!["add".to_string(), "--".to_string()]),
                GitAction::Unstage => (
                    "git unstage".to_string(),
                    vec!["reset".to_string(), "-q".to_string(), "HEAD".to_string(), "--".to_string()],
                ),
                GitAction::Commit => {
                    let msg = message
                        .as_deref()
                        .map(str::trim)
                        .filter(|m| !m.is_empty())
                        .ok_or("commit message cannot be empty")?;
                    if msg.contains('\0') {
                        return Err("commit message cannot contain NUL".to_string());
                    }
                    (
                        "git commit".to_string(),
                        vec!["commit".to_string(), "-m".to_string(), msg.to_string(), "--".to_string()],
                    )
                }
            };
            let rel_paths: Vec<String> = match action {
                GitAction::Commit if paths.as_ref().map(|p| p.is_empty()).unwrap_or(true) => Vec::new(),
                _ => {
                    let raw_paths = paths
                        .as_ref()
                        .filter(|p| !p.is_empty())
                        .ok_or("at least one file path is required for staging")?;
                    raw_paths
                        .iter()
                        .map(|p| {
                            let guarded = workspace.guard_inside_workspace(p)?;
                            let rel = guarded
                                .strip_prefix(&root)
                                .unwrap_or(&guarded)
                                .to_string_lossy()
                                .replace('\\', "/");
                            Ok(rel)
                        })
                        .collect::<Result<Vec<_>, String>>()?
                }
            };
            if matches!(action, GitAction::Commit) && !rel_paths.is_empty() {
                // `git commit -- <paths>` commits only those paths; if user staged separately allow plain commit.
                args.extend(rel_paths.clone());
                let display = format!("git commit -m <message> -- {}  (in {})", rel_paths.join(" "), root.display());
                return Ok(JobPlan {
                    label,
                    kind_label: "git".to_string(),
                    steps: vec![StepSpec {
                        program: git,
                        args,
                        cwd: root.clone(),
                        display,
                        write_file_first: None,
                    }],
                    artifact_on_success: None,
                });
            }
            if matches!(action, GitAction::Commit) {
                // Remove trailing `--` when committing all staged changes.
                args.retain(|a| a != "--");
            } else {
                args.extend(rel_paths);
            }
            let display = format!("{}  (in {})", args.join(" "), root.display());
            return Ok(JobPlan {
                label,
                kind_label: "git".to_string(),
                steps: vec![StepSpec {
                    program: git,
                    args,
                    cwd: root.clone(),
                    display,
                    write_file_first: None,
                }],
                artifact_on_success: None,
            });
        }
        _ => {}
    }

    // Remaining variants require a `.vyk` source file inside the workspace.
    let root = workspace.current_root()?;
    let vykro = require_vykro()?;
    let (label, kind_label, steps, artifact): (String, &str, Vec<StepSpec>, Option<String>) = match request {
        JobRequest::RunFile { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            (
                format!("Run (interpreter) {}", display_name(&path)),
                "run",
                vec![vykro_step(&vykro, &root, &["run".into(), path.to_string_lossy().to_string()], None)],
                None,
            )
        }
        JobRequest::BuildFile { file, output } => {
            let path = workspace.guard_inside_workspace(file)?;
            let out = match output {
                Some(custom) if !custom.trim().is_empty() => {
                    workspace.guard_new_path(custom)?
                }
                _ => default_native_output(&root, &path),
            };
            let out_str = out.to_string_lossy().to_string();
            (
                format!("Build native {}", display_name(&path)),
                "build",
                vec![vykro_step(
                    &vykro,
                    &root,
                    &[
                        "build".into(),
                        path.to_string_lossy().to_string(),
                        "-o".into(),
                        out_str.clone(),
                    ],
                    None,
                )],
                Some(out_str),
            )
        }
        JobRequest::BuildAndRun { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            let out = default_native_output(&root, &path);
            let out_str = out.to_string_lossy().to_string();
            (
                format!("Build & run native {}", display_name(&path)),
                "build_and_run",
                vec![
                    vykro_step(
                        &vykro,
                        &root,
                        &[
                            "build".into(),
                            path.to_string_lossy().to_string(),
                            "-o".into(),
                            out_str.clone(),
                        ],
                        None,
                    ),
                    StepSpec {
                        program: out.clone(),
                        args: Vec::new(),
                        cwd: root.clone(),
                        display: format!("\"{}\"  (compiled native binary)", out.display()),
                        write_file_first: None,
                    },
                ],
                Some(out_str),
            )
        }
        JobRequest::TargetWasm { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            let wasm_out = wasm_output_path(&root, &path);
            (
                format!("Build WebAssembly {}", display_name(&path)),
                "target_wasm",
                vec![vykro_step(
                    &vykro,
                    &root,
                    &["target".into(), "wasm".into(), path.to_string_lossy().to_string()],
                    None,
                )],
                Some(wasm_out.to_string_lossy().to_string()),
            )
        }
        JobRequest::TargetWeb { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            let web_out = root.join("target").join("web");
            (
                format!("Build Web app {}", display_name(&path)),
                "target_web",
                vec![vykro_step(
                    &vykro,
                    &root,
                    &["target".into(), "web".into(), path.to_string_lossy().to_string()],
                    None,
                )],
                Some(web_out.to_string_lossy().to_string()),
            )
        }
        JobRequest::RunWasm { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            let node = crate::paths::find_on_path("node").ok_or(
                "Node.js is required to execute WebAssembly modules locally and was not found on PATH",
            )?;
            let wasm_out = wasm_output_path(&root, &path);
            let runner_path = root
                .join("target")
                .join("wasm")
                .join("__vykro_studio_node_host.mjs");
            let wasm_for_js = wasm_out.to_string_lossy().replace('\\', "/");
            let runner_js = node_wasm_host_js(&wasm_for_js);
            (
                format!("Build & run WASM (Node) {}", display_name(&path)),
                "run_wasm",
                vec![
                    vykro_step(
                        &vykro,
                        &root,
                        &["target".into(), "wasm".into(), path.to_string_lossy().to_string()],
                        None,
                    ),
                    StepSpec {
                        program: node,
                        args: vec![runner_path.to_string_lossy().to_string()],
                        cwd: root.clone(),
                        display: format!(
                            "node {}  (executes {})",
                            runner_path.display(),
                            wasm_out.display()
                        ),
                        write_file_first: Some((runner_path, runner_js)),
                    },
                ],
                Some(wasm_out.to_string_lossy().to_string()),
            )
        }
        JobRequest::LintFile { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            (
                format!("Lint {}", display_name(&path)),
                "lint",
                vec![vykro_step(
                    &vykro,
                    &root,
                    &["lint".into(), path.to_string_lossy().to_string()],
                    None,
                )],
                None,
            )
        }
        JobRequest::FormatFile { file } => {
            let path = workspace.guard_inside_workspace(file)?;
            (
                format!("Format {}", display_name(&path)),
                "format",
                vec![vykro_step(
                    &vykro,
                    &root,
                    &["fmt".into(), path.to_string_lossy().to_string()],
                    None,
                )],
                Some(path.to_string_lossy().to_string()),
            )
        }
        _ => unreachable!(),
    };

    Ok(JobPlan {
        label,
        kind_label: kind_label.to_string(),
        steps,
        artifact_on_success: artifact,
    })
}

fn wasm_output_path(root: &Path, source_file: &Path) -> PathBuf {
    let stem = source_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("vykro");
    root.join("target").join("wasm").join(format!("{stem}.wasm"))
}

fn node_wasm_host_js(wasm_forward_slash_path: &str) -> String {
    format!(
        r#"import fs from "node:fs";
const decoder = new TextDecoder();
let instance = null;
function readWasmString(ptr, len) {{
  return decoder.decode(new Uint8Array(instance.exports.memory.buffer, ptr, len));
}}
const env = {{
  show_i64(value) {{ console.log(value.toString()); }},
  show_f64(value) {{ console.log(String(Number(value.toPrecision(15)))); }},
  show_bool(value) {{ console.log(value ? "true" : "false"); }},
  show_text(ptr, len) {{ console.log(readWasmString(ptr, len)); }},
  fmod(a, b) {{ return a % b; }},
  assert_fail(ptr, len) {{ throw new Error(readWasmString(ptr, len)); }},
}};
const bytes = fs.readFileSync({wasm_path:?});
const {{ instance: mod }} = await WebAssembly.instantiate(bytes, {{ env }});
instance = mod;
instance.exports._start();
"#,
        wasm_path = wasm_forward_slash_path
    )
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

fn require_vykro() -> Result<PathBuf, String> {
    find_vykro_bin().ok_or_else(|| {
        "vykro compiler executable was not found (expected target/debug/vykro.exe or target/release/vykro.exe, or VYKRO_BIN)"
            .to_string()
    })
}

fn vykro_step(
    vykro: &Path,
    cwd: &Path,
    args: &[String],
    write_file_first: Option<(PathBuf, String)>,
) -> StepSpec {
    let args_display = args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    StepSpec {
        program: vykro.to_path_buf(),
        args: args.to_vec(),
        cwd: cwd.to_path_buf(),
        display: format!("vykro {args_display}  (in {})", cwd.display()),
        write_file_first,
    }
}

struct ChildOutcome {
    code: Option<i32>,
    cancelled: bool,
    spawn_error: Option<String>,
    _stdout: String,
    _stderr: String,
}

fn run_plan(
    job_id: u64,
    plan: JobPlan,
    cancelled: Arc<AtomicBool>,
    current_child: Arc<Mutex<Option<Child>>>,
    inner: Arc<Inner>,
    sink: EventSink,
) {
    let started = Instant::now();
    let command_summary = plan
        .steps
        .first()
        .map(|s| s.display.clone())
        .unwrap_or_default();
    sink(
        "process-started",
        json!({
            "jobId": job_id,
            "label": plan.label,
            "kind": plan.kind_label,
            "command": command_summary,
        }),
    );

    let mut final_code: Option<i32> = Some(0);
    let mut was_cancelled = false;
    let mut failed = false;

    for (index, step) in plan.steps.iter().enumerate() {
        if cancelled.load(Ordering::SeqCst) {
            was_cancelled = true;
            final_code = None;
            break;
        }
        if let Some((target, contents)) = &step.write_file_first
            && let Err(e) = std::fs::create_dir_all(target.parent().unwrap_or(&step.cwd))
                .and_then(|_| std::fs::write(target, contents))
        {
                sink(
                    "process-output",
                    json!({
                        "jobId": job_id,
                        "stream": "stderr",
                        "text": format!("error: could not write helper file '{}': {e}\n", target.display()),
                    }),
                );
                failed = true;
                final_code = None;
                break;
        }

        sink(
            "process-step",
            json!({
                "jobId": job_id,
                "stepIndex": index,
                "totalSteps": plan.steps.len(),
                "command": step.display,
            }),
        );
        sink(
            "process-output",
            json!({ "jobId": job_id, "stream": "system", "text": format!("$ {}\n", step.display) }),
        );

        let outcome = run_child_streaming(job_id, step, &cancelled, &current_child, &sink);
        if let Some(err) = outcome.spawn_error {
            sink(
                "process-output",
                json!({
                    "jobId": job_id,
                    "stream": "stderr",
                    "text": format!("error: failed to start '{}': {err}\n", step.program.display()),
                }),
            );
            failed = true;
            final_code = None;
            break;
        }
        if outcome.cancelled || cancelled.load(Ordering::SeqCst) {
            was_cancelled = true;
            final_code = outcome.code;
            sink(
                "process-output",
                json!({ "jobId": job_id, "stream": "system", "text": "[cancelled by user]\n".to_string() }),
            );
            break;
        }
        if outcome.code != Some(0) {
            failed = true;
            final_code = outcome.code;
            break;
        }
    }

    if let Ok(mut map) = inner.running.lock() {
        map.remove(&job_id);
    }
    let duration_ms = started.elapsed().as_millis() as u64;
    let success = !failed && !was_cancelled && final_code == Some(0);
    let artifact = if success {
        plan.artifact_on_success.clone()
    } else {
        None
    };
    sink(
        "process-exit",
        json!({
            "jobId": job_id,
            "label": plan.label,
            "kind": plan.kind_label,
            "exitCode": final_code,
            "success": success,
            "cancelled": was_cancelled,
            "durationMs": duration_ms,
            "artifact": artifact,
        }),
    );
}

fn run_child_streaming(
    job_id: u64,
    step: &StepSpec,
    cancelled: &Arc<AtomicBool>,
    current_child: &Arc<Mutex<Option<Child>>>,
    sink: &EventSink,
) -> ChildOutcome {
    let mut cmd = Command::new(&step.program);
    cmd.args(&step.args)
        .current_dir(&step.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_no_window(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return ChildOutcome {
                code: None,
                cancelled: false,
                spawn_error: Some(e.to_string()),
                _stdout: String::new(),
                _stderr: String::new(),
            };
        }
    };

    let stdout_pipe = child.stdout.take().expect("stdout piped");
    let stderr_pipe = child.stderr.take().expect("stderr piped");
    let stdout_capture = Arc::new(Mutex::new(Vec::<u8>::new()));
    let stderr_capture = Arc::new(Mutex::new(Vec::<u8>::new()));

    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();

    let spawn_reader = |pipe: Box<dyn Read + Send>,
                        stream_name: &'static str,
                        capture: Arc<Mutex<Vec<u8>>>,
                        tx: std::sync::mpsc::Sender<()>| {
        let sink = sink.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(pipe);
            let mut buf = Vec::with_capacity(4096);
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) => break,
                    Ok(_) => {
                        if let Ok(mut cap) = capture.lock() {
                            cap.extend_from_slice(&buf);
                        }
                        let text = String::from_utf8_lossy(&buf).replace("\r\n", "\n");
                        sink(
                            "process-output",
                            json!({ "jobId": job_id, "stream": stream_name, "text": text }),
                        );
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(());
        })
    };

    let _h_out = spawn_reader(
        Box::new(stdout_pipe),
        "stdout",
        stdout_capture.clone(),
        done_tx.clone(),
    );
    let _h_err = spawn_reader(
        Box::new(stderr_pipe),
        "stderr",
        stderr_capture.clone(),
        done_tx.clone(),
    );
    drop(done_tx);

    if let Ok(mut slot) = current_child.lock() {
        *slot = Some(child);
    }

    let exit_code: Option<i32> = loop {
        let mut was_killed_for_cancel = false;
        let status_result = match current_child.lock() {
            Ok(mut slot) => match slot.as_mut() {
                Some(c) => {
                    if cancelled.load(Ordering::SeqCst) {
                        let _ = c.kill();
                        was_killed_for_cancel = true;
                    }
                    c.try_wait()
                }
                None => break None,
            },
            Err(_) => break None,
        };
        match status_result {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {
                let _ = was_killed_for_cancel;
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                if let Ok(mut slot) = current_child.lock()
                    && let Some(c) = slot.as_mut()
                {
                    let _ = c.kill();
                }
                break None;
            }
        }
    };

    if let Ok(mut slot) = current_child.lock()
        && let Some(mut c) = slot.take()
    {
        let _ = c.wait();
    }

    // Bound waits on reader completion so a surviving grandchild holding the pipe open
    // cannot hang the job worker; handles drop (detach) once our timeout elapses.
    for _ in 0..2 {
        let _ = done_rx.recv_timeout(Duration::from_secs(3));
    }

    let stdout_bytes = stdout_capture.lock().map(|v| v.clone()).unwrap_or_default();
    let stderr_bytes = stderr_capture.lock().map(|v| v.clone()).unwrap_or_default();
    ChildOutcome {
        code: exit_code,
        cancelled: cancelled.load(Ordering::SeqCst),
        spawn_error: None,
        _stdout: String::from_utf8_lossy(&stdout_bytes).to_string(),
        _stderr: String::from_utf8_lossy(&stderr_bytes).to_string(),
    }
}

/// Synchronous bounded capture helper for short CLI queries (git status/diff/log, etc.).
pub fn capture_command(
    program: &Path,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_no_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not spawn '{}': {e}", program.display()))?;
    let stdout_pipe = child.stdout.take().unwrap();
    let stderr_pipe = child.stderr.take().unwrap();
    let out_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let err_buf = Arc::new(Mutex::new(Vec::<u8>::new()));

    fn pump(mut pipe: Box<dyn Read + Send>, buf: Arc<Mutex<Vec<u8>>>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Ok(mut b) = buf.lock() {
                            b.extend_from_slice(&chunk[..n]);
                        }
                    }
                }
            }
        })
    }
    let h1 = pump(Box::new(stdout_pipe), out_buf.clone());
    let h2 = pump(Box::new(stderr_pipe), err_buf.clone());

    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "command '{}' timed out after {} ms",
                        program.display(),
                        timeout.as_millis()
                    ));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("error waiting on '{}': {e}", program.display()));
            }
        }
    };
    let _ = h1.join();
    let _ = h2.join();
    let stdout = String::from_utf8_lossy(&out_buf.lock().map(|v| v.clone()).unwrap_or_default())
        .replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&err_buf.lock().map(|v| v.clone()).unwrap_or_default())
        .replace("\r\n", "\n");
    Ok((code, stdout, stderr))
}

// ---- Tauri commands ----

fn app_sink(app: &tauri::AppHandle) -> EventSink {
    use tauri::Emitter;
    let app = app.clone();
    Arc::new(move |event, payload| {
        let _ = app.emit(event, payload);
    })
}

#[tauri::command]
pub fn start_job(
    request: JobRequest,
    app: tauri::AppHandle,
    manager: tauri::State<'_, ProcessManager>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<u64, String> {
    manager.start_job(&workspace, request, app_sink(&app))
}

#[tauri::command]
pub fn cancel_job(
    job_id: u64,
    manager: tauri::State<'_, ProcessManager>,
) -> Result<bool, String> {
    manager.cancel_job(job_id)
}

#[tauri::command]
pub fn list_running_jobs(
    manager: tauri::State<'_, ProcessManager>,
) -> Vec<RunningJobInfo> {
    manager.list_running()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;
    use std::sync::mpsc;

    type TestSinkOut = (EventSink, Arc<Mutex<Vec<(String, Value)>>>, mpsc::Receiver<Value>);

    fn make_test_sink() -> TestSinkOut {
        let events = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = mpsc::channel::<Value>();
        let events_c = events.clone();
        let sink: EventSink = Arc::new(move |name, payload| {
            if let Ok(mut v) = events_c.lock() {
                v.push((name.to_string(), payload.clone()));
            }
            if name == "process-exit" {
                let _ = tx.send(payload);
            }
        });
        (sink, events, rx)
    }

    fn wait_exit(rx: &mpsc::Receiver<Value>, secs: u64) -> Value {
        rx.recv_timeout(Duration::from_secs(secs))
            .expect("job did not emit process-exit in time")
    }

    #[test]
    fn run_file_streams_real_interpreter_output_and_exit_zero() {
        let dir = temp_test_dir("pm_run_file");
        let src = dir.join("main.vyk");
        std::fs::write(&src, "do fib(n: Int) -> Int { when n <= 1 { give n } otherwise { give fib(n - 1) + fib(n - 2) } }\nshow fib(10)\n").unwrap();
        let ws = WorkspaceState::new();
        ws.open_root(&dir).unwrap();
        let pm = ProcessManager::new();
        let (sink, events, rx) = make_test_sink();
        let job_id = pm
            .start_job(
                &ws,
                JobRequest::RunFile {
                    file: src.to_string_lossy().to_string(),
                },
                sink,
            )
            .unwrap();
        let exit = wait_exit(&rx, 20);
        assert_eq!(exit["jobId"], job_id);
        assert_eq!(exit["success"], true, "exit payload: {exit}");
        let combined = events
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| n == "process-output")
            .map(|(_, p)| p["text"].as_str().unwrap_or("").to_string())
            .collect::<String>();
        assert!(combined.contains("55"), "combined output was: {combined}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn build_and_run_compiles_real_exe_then_runs_it() {
        let dir = temp_test_dir("pm_build_run");
        let src = dir.join("calc.vyk");
        std::fs::write(&src, "do answer() -> Int { give 6 * 7 }\nshow answer()\n").unwrap();
        let ws = WorkspaceState::new();
        ws.open_root(&dir).unwrap();
        let pm = ProcessManager::new();
        let (sink, events, rx) = make_test_sink();
        pm.start_job(
            &ws,
            JobRequest::BuildAndRun {
                file: src.to_string_lossy().to_string(),
            },
            sink,
        )
        .unwrap();
        let exit = wait_exit(&rx, 60);
        assert_eq!(exit["success"], true, "exit payload: {exit}");
        let artifact = exit["artifact"].as_str().expect("artifact path");
        assert!(Path::new(artifact).is_file(), "expected .exe at {artifact}");
        if cfg!(windows) {
            assert!(artifact.to_lowercase().ends_with(".exe"));
        }
        let combined = events
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, p)| {
                n == "process-output" && p["stream"].as_str() != Some("system")
            })
            .map(|(_, p)| p["text"].as_str().unwrap_or("").to_string())
            .collect::<String>();
        assert!(combined.contains("42"), "native program stdout was: {combined}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cancellation_kills_long_running_child_and_reports_cancelled() {
        let dir = temp_test_dir("pm_cancel");
        let src = dir.join("slow.vyk");
        std::fs::write(
            &src,
            "mut acc := 0\nrepeat 200000000 times {\n  acc = acc + 1\n}\nshow acc\n",
        )
        .unwrap();
        let ws = WorkspaceState::new();
        ws.open_root(&dir).unwrap();
        let pm = ProcessManager::new();
        let (sink, _events, rx) = make_test_sink();
        let job_id = pm
            .start_job(
                &ws,
                JobRequest::RunFile {
                    file: src.to_string_lossy().to_string(),
                },
                sink,
            )
            .unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(pm.cancel_job(job_id).unwrap());
        let exit = wait_exit(&rx, 15);
        assert_eq!(exit["cancelled"], true, "exit payload: {exit}");
        assert_eq!(exit["success"], false);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_arbitrary_injection_names_and_outside_workspace_paths() {
        let dir = temp_test_dir("pm_validate_root");
        let outside = temp_test_dir("pm_validate_out");
        std::fs::write(outside.join("evil.vyk"), "show 1").unwrap();
        let ws = WorkspaceState::new();
        ws.open_root(&dir).unwrap();

        let bad_pkg = JobRequest::Vpm {
            action: VpmAction::Add,
            name: Some("pkg; rm -rf".to_string()),
            version: None,
        };
        assert!(build_plan(&ws, &bad_pkg).is_err());

        let outside_run = JobRequest::RunFile {
            file: outside.join("evil.vyk").to_string_lossy().to_string(),
        };
        assert!(build_plan(&ws, &outside_run).is_err());

        // Invalid VPM name fails even before manifest lookup if we test validate_pkg_name directly.
        assert!(validate_pkg_name("ok_pkg-1").is_ok());
        assert!(validate_pkg_name("bad/pkg").is_err());
        assert!(validate_version_req("^1.2.0").is_ok());
        assert!(validate_version_req("1.0; whoami").is_err());

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn run_wasm_executes_real_module_in_node_when_available() {
        if crate::paths::find_on_path("node").is_none() {
            return;
        }
        let dir = temp_test_dir("pm_run_wasm");
        let src = dir.join("web.vyk");
        std::fs::write(&src, "do answer() -> Int { give 40 + 2 }\nshow answer()\n").unwrap();
        let ws = WorkspaceState::new();
        ws.open_root(&dir).unwrap();
        let pm = ProcessManager::new();
        let (sink, events, rx) = make_test_sink();
        pm.start_job(
            &ws,
            JobRequest::RunWasm {
                file: src.to_string_lossy().to_string(),
            },
            sink,
        )
        .unwrap();
        let exit = wait_exit(&rx, 45);
        assert_eq!(exit["success"], true, "wasm run exit payload: {exit}");
        let combined = events
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, p)| n == "process-output" && p["stream"].as_str() == Some("stdout"))
            .map(|(_, p)| p["text"].as_str().unwrap_or("").to_string())
            .collect::<String>();
        assert!(combined.contains("42"), "node wasm stdout was: {combined}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
