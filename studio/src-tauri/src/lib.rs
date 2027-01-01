pub mod ai_svc;
pub mod compiler_svc;
pub mod dap_client;
pub mod git_svc;
pub mod lsp_client;
pub mod paths;
pub mod process_mgr;
pub mod search_svc;
pub mod terminal;
pub mod toolchain;
pub mod vpm_svc;
pub mod workspace;

use dap_client::DapService;
use lsp_client::LspService;
use process_mgr::ProcessManager;
use serde::Serialize;
use std::path::{Path, PathBuf};
use terminal::TerminalService;
use tauri::Manager;
use workspace::WorkspaceState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocEntry {
    pub relative_path: String,
    pub title: String,
    pub size_bytes: u64,
}

fn docs_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let manifest_docs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("docs");
    if manifest_docs.is_dir()
        && let Ok(canon) = canonicalize_dir(&manifest_docs)
    {
        return Ok(canon);
    }
    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = resource_dir.join("docs");
        if bundled.is_dir() {
            return canonicalize_dir(&bundled);
        }
    }
    Err("Vykro documentation directory was not found (checked repository docs/ and bundled resources)".to_string())
}

fn canonicalize_dir(path: &Path) -> Result<PathBuf, String> {
    let c = path.canonicalize().map_err(|e| e.to_string())?;
    Ok(paths::strip_verbatim(&c))
}

fn collect_markdown(base: &Path, dir: &Path, out: &mut Vec<DocEntry>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_markdown(base, &path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("md") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let title = text
                .lines()
                .find_map(|l| l.strip_prefix("# ").map(str::trim))
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    path.file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                });
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            out.push(DocEntry {
                relative_path: rel,
                title,
                size_bytes: size,
            });
        }
    }
}

#[tauri::command]
fn list_docs(app: tauri::AppHandle) -> Result<Vec<DocEntry>, String> {
    let base = docs_root(&app)?;
    let mut out = Vec::new();
    collect_markdown(&base, &base, &mut out);
    Ok(out)
}

#[tauri::command]
fn read_doc(app: tauri::AppHandle, relative_path: String) -> Result<String, String> {
    if relative_path.contains("..") || relative_path.starts_with('/') || relative_path.starts_with('\\') {
        return Err("invalid documentation path".to_string());
    }
    let base = docs_root(&app)?;
    let candidate = base.join(relative_path.replace('/', "\\"));
    let canonical = candidate
        .canonicalize()
        .map_err(|e| format!("documentation file not found: {e}"))?;
    let canonical = paths::strip_verbatim(&canonical);
    if !paths::is_within(&base, &canonical) {
        return Err("documentation path escapes docs directory".to_string());
    }
    if canonical.extension().and_then(|s| s.to_str()) != Some("md") {
        return Err("only Markdown (.md) documents are served".to_string());
    }
    std::fs::read_to_string(&canonical).map_err(|e| format!("could not read document: {e}"))
}

#[tauri::command]
fn reveal_in_explorer(path: String, workspace: tauri::State<'_, WorkspaceState>) -> Result<(), String> {
    let target = workspace.guard_existing(&path)?;
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("explorer.exe");
        cmd.arg(format!("/select,{}", target.to_string_lossy()));
        toolchain::configure_no_window(&mut cmd);
        cmd.spawn()
            .map_err(|e| format!("could not launch Explorer: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("Reveal in Explorer is only implemented on Windows".to_string())
    }
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

fn cleanup_all(app: &tauri::AppHandle) {
    if let Some(pm) = app.try_state::<ProcessManager>() {
        pm.kill_all();
    }
    if let Some(term) = app.try_state::<TerminalService>() {
        term.close_all();
    }
    if let Some(lsp) = app.try_state::<LspService>() {
        lsp.stop();
    }
    if let Some(dap) = app.try_state::<DapService>() {
        dap.stop();
    }
}

pub fn run() {
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(WorkspaceState::new())
        .manage(ProcessManager::new())
        .manage(LspService::default())
        .manage(DapService::default())
        .manage(TerminalService::default())
        .invoke_handler(tauri::generate_handler![
            workspace::open_workspace,
            workspace::close_workspace,
            workspace::get_workspace,
            workspace::pick_folder_dialog,
            workspace::pick_open_vyk_file_dialog,
            workspace::pick_save_vyk_dialog,
            workspace::list_workspace_tree,
            workspace::read_workspace_file,
            workspace::write_workspace_file,
            workspace::create_workspace_entry,
            workspace::rename_workspace_entry,
            workspace::delete_workspace_entry,
            toolchain::get_toolchain_report,
            toolchain::list_available_shells,
            toolchain::probe_android_devices,
            process_mgr::start_job,
            process_mgr::cancel_job,
            process_mgr::list_running_jobs,
            compiler_svc::check_vyk_file,
            compiler_svc::check_all_files,
            compiler_svc::project_index,
            lsp_client::lsp_start,
            lsp_client::lsp_request,
            lsp_client::lsp_notify,
            lsp_client::lsp_stop,
            lsp_client::lsp_status,
            dap_client::debug_launch,
            dap_client::dap_request,
            dap_client::dap_stop,
            dap_client::dap_status,
            terminal::pty_open,
            terminal::pty_write,
            terminal::pty_resize,
            terminal::pty_close,
            git_svc::git_status,
            git_svc::git_diff,
            git_svc::git_log,
            vpm_svc::get_vpm_overview,
            search_svc::search_in_workspace,
            ai_svc::get_ai_config,
            ai_svc::set_ai_config,
            ai_svc::ai_chat,
            ai_svc::preview_ai_edits,
            ai_svc::apply_ai_edits,
            list_docs,
            read_doc,
            reveal_in_explorer,
            quit_app,
        ]);

    builder = builder.on_window_event(|window, event| {
        if let tauri::WindowEvent::CloseRequested { .. } = event {
            cleanup_all(window.app_handle());
        }
    });

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building Vykro Studio Tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            cleanup_all(app_handle);
        }
    });
}
