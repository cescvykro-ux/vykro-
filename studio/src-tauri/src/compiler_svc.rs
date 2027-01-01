use crate::workspace::WorkspaceState;
use std::path::{Path, PathBuf};
use vykro::cli::CheckDiagnostic;

fn collect_vyk_files(dir: &Path, out: &mut Vec<PathBuf>, max: usize) {
    if out.len() >= max {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= max {
            return;
        }
        let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "node_modules" | "target" | "dist" | ".vpm" | "build"
            ) {
                continue;
            }
            collect_vyk_files(&path, out, max);
        } else if path.extension().and_then(|s| s.to_str()) == Some("vyk") {
            out.push(path);
        }
    }
}

pub fn check_buffer(path: &Path, text: &str) -> Vec<CheckDiagnostic> {
    vykro::cli::check_source(path, text, false)
}

pub fn check_all_workspace_files(root: &Path) -> Vec<CheckDiagnostic> {
    let mut files = Vec::new();
    collect_vyk_files(root, &mut files, 500);
    let mut all = Vec::new();
    for file in files {
        if let Ok(text) = std::fs::read_to_string(&file) {
            all.extend(check_buffer(&file, &text));
        }
    }
    all
}

#[tauri::command]
pub async fn check_vyk_file(
    path: String,
    content: Option<String>,
    include_ir: Option<bool>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Vec<CheckDiagnostic>, String> {
    let resolved = workspace.guard_existing(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let text = match content {
            Some(c) => c,
            None => std::fs::read_to_string(&resolved)
                .map_err(|e| format!("could not read '{}': {e}", resolved.display()))?,
        };
        Ok(vykro::cli::check_source(
            &resolved,
            &text,
            include_ir.unwrap_or(false),
        ))
    })
    .await
    .map_err(|e| format!("check task failed: {e}"))?
}

#[tauri::command]
pub async fn check_all_files(
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Vec<CheckDiagnostic>, String> {
    let root = workspace.current_root()?;
    tauri::async_runtime::spawn_blocking(move || Ok(check_all_workspace_files(&root)))
        .await
        .map_err(|e| format!("project check task failed: {e}"))?
}

#[tauri::command]
pub fn project_index(
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<serde_json::Value, String> {
    let root = workspace.current_root()?;
    let index = vykro::studio::index_project(&root).map_err(|e| e.message)?;
    serde_json::to_value(&index).map_err(|e| format!("could not serialize project index: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;

    #[test]
    fn check_buffer_reports_real_semantic_and_ownership_errors() {
        let diags = check_buffer(Path::new("main.vyk"), "let x := missing_name\nshow x\n");
        assert!(diags.iter().any(|d| d.severity == "error"));
        let clean = check_buffer(Path::new("main.vyk"), "do main() -> Int { give 40 + 2 }\nshow main()\n");
        assert!(
            clean.iter().all(|d| d.severity != "error"),
            "unexpected errors on clean program: {clean:?}"
        );
    }

    #[test]
    fn check_all_finds_broken_files_recursively_skipping_target() {
        let dir = temp_test_dir("check_all");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("src").join("bad.vyk"), "show unknown_xyz\n").unwrap();
        std::fs::write(dir.join("target").join("ignored.vyk"), "show also_unknown\n").unwrap();
        let all = check_all_workspace_files(&dir);
        assert!(all.iter().any(|d| d.file.contains("bad.vyk")));
        assert!(!all.iter().any(|d| d.file.contains("ignored.vyk")));
        std::fs::remove_dir_all(&dir).ok();
    }
}
