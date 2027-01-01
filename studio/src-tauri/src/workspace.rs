use crate::paths::{canonical_clean, is_within, path_eq, strip_verbatim};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use tauri_plugin_dialog::DialogExt;

const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_TREE_NODES: usize = 25_000;
const SKIP_DIRS: [&str; 7] = [".git", "node_modules", "target", "dist", ".vpm", "build", ".idea"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceInfo {
    pub root: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub relative_path: String,
    pub is_dir: bool,
    pub children: Option<Vec<FileNode>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub path: String,
    pub content: String,
}

pub struct WorkspaceState {
    root: RwLock<Option<PathBuf>>,
    allowed_external: Mutex<HashSet<String>>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceState {
    pub fn new() -> Self {
        Self {
            root: RwLock::new(None),
            allowed_external: Mutex::new(HashSet::new()),
        }
    }

    pub fn open_root(&self, path: &Path) -> Result<WorkspaceInfo, String> {
        if !path.exists() {
            return Err(format!("folder '{}' does not exist", path.display()));
        }
        let canonical = canonical_clean(path)
            .map_err(|e| format!("could not canonicalize '{}': {e}", path.display()))?;
        if !canonical.is_dir() {
            return Err(format!("'{}' is not a directory", canonical.display()));
        }
        let info = info_for(&canonical);
        *self.root.write().map_err(|_| "workspace lock poisoned")? = Some(canonical);
        Ok(info)
    }

    pub fn close_root(&self) {
        if let Ok(mut guard) = self.root.write() {
            *guard = None;
        }
        if let Ok(mut ext) = self.allowed_external.lock() {
            ext.clear();
        }
    }

    pub fn current_root(&self) -> Result<PathBuf, String> {
        self.root
            .read()
            .map_err(|_| "workspace lock poisoned")?
            .clone()
            .ok_or_else(|| "no folder is open in Vykro Studio".to_string())
    }

    pub fn info(&self) -> Option<WorkspaceInfo> {
        self.root.read().ok().and_then(|g| g.as_ref().map(|p| info_for(p)))
    }

    /// Allows a path outside the workspace only when the user explicitly picked it
    /// through an OS file/save dialog (tracked in `allowed_external`).
    pub fn guard_existing(&self, raw: &str) -> Result<PathBuf, String> {
        let path = PathBuf::from(raw);
        let canonical = canonical_clean(&path)
            .map_err(|e| format!("could not access '{}': {e}", path.display()))?;
        if let Ok(root) = self.current_root()
            && is_within(&root, &canonical)
        {
            return Ok(canonical);
        }
        let key = crate::paths::normalize_key(&canonical);
        if self
            .allowed_external
            .lock()
            .map(|s| s.contains(&key))
            .unwrap_or(false)
        {
            return Ok(canonical);
        }
        Err(format!(
            "access denied: '{}' is outside the open workspace and was not explicitly opened via the system dialog",
            canonical.display()
        ))
    }

    pub fn guard_new_path(&self, raw: &str) -> Result<PathBuf, String> {
        let path = PathBuf::from(raw);
        // Walk up to the nearest existing ancestor so canonicalization resolves symlinks.
        let mut ancestor = path.as_path();
        let mut missing_segments: Vec<std::ffi::OsString> = Vec::new();
        loop {
            if ancestor.exists() {
                break;
            }
            match (ancestor.file_name(), ancestor.parent()) {
                (Some(name), Some(parent)) => {
                    missing_segments.push(name.to_os_string());
                    ancestor = parent;
                }
                _ => {
                    return Err(format!(
                        "no existing parent directory found for '{}'",
                        path.display()
                    ));
                }
            }
        }
        let canonical_ancestor = canonical_clean(ancestor).map_err(|e| {
            format!(
                "could not canonicalize '{}': {e}",
                ancestor.display()
            )
        })?;
        let root = self.current_root()?;
        if !is_within(&root, &canonical_ancestor) {
            return Err(format!(
                "access denied: '{}' resolves outside the open workspace '{}'",
                raw,
                root.display()
            ));
        }
        let mut result = canonical_ancestor;
        for seg in missing_segments.iter().rev() {
            let seg_path = Path::new(seg);
            if seg_path.components().count() != 1 {
                return Err(format!("invalid path segment '{}'", seg.to_string_lossy()));
            }
            result.push(seg);
        }
        Ok(strip_verbatim(&result))
    }

    pub fn guard_inside_workspace(&self, raw: &str) -> Result<PathBuf, String> {
        let resolved = if Path::new(raw).exists() {
            self.guard_existing(raw)?
        } else {
            self.guard_new_path(raw)?
        };
        let root = self.current_root()?;
        if !is_within(&root, &resolved) {
            return Err(format!(
                "operation restricted to workspace root: '{}' is outside '{}'",
                resolved.display(),
                root.display()
            ));
        }
        Ok(resolved)
    }

    fn register_external(&self, canonical: &Path) {
        if let Ok(mut set) = self.allowed_external.lock() {
            set.insert(crate::paths::normalize_key(canonical));
        }
    }

    pub fn read_file(&self, raw: &str) -> Result<FileContent, String> {
        let path = self.guard_existing(raw)?;
        let meta = std::fs::metadata(&path)
            .map_err(|e| format!("could not stat '{}': {e}", path.display()))?;
        if meta.is_dir() {
            return Err(format!("'{}' is a directory, not a file", path.display()));
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!(
                "'{}' is too large ({} bytes; limit {} bytes)",
                path.display(),
                meta.len(),
                MAX_FILE_BYTES
            ));
        }
        let content = std::fs::read_to_string(&path)
            .map_err(|e| format!("could not read '{}' as UTF-8 text: {e}", path.display()))?;
        Ok(FileContent {
            path: path.to_string_lossy().to_string(),
            content,
        })
    }

    pub fn write_file(&self, raw: &str, content: &str) -> Result<FileContent, String> {
        let path = self.guard_write_target(raw)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create '{}': {e}", parent.display()))?;
        }
        std::fs::write(&path, content)
            .map_err(|e| format!("could not write '{}': {e}", path.display()))?;
        let canonical = canonical_clean(&path).unwrap_or(path);
        Ok(FileContent {
            path: canonical.to_string_lossy().to_string(),
            content: content.to_string(),
        })
    }

    fn guard_write_target(&self, raw: &str) -> Result<PathBuf, String> {
        if Path::new(raw).exists() {
            let existing = self.guard_existing(raw)?;
            if existing.is_dir() {
                return Err(format!("'{}' is a directory", existing.display()));
            }
            return Ok(existing);
        }
        // Non-existent path: allow it if it was explicitly picked via a system dialog
        // (tracked in `allowed_external`), otherwise require it to be inside the workspace.
        let path = PathBuf::from(raw);
        let key = crate::paths::normalize_key(&path);
        if let Ok(root) = self.current_root()
            && is_within(&root, &path)
        {
            return self.guard_new_path(raw);
        }
        if self
            .allowed_external
            .lock()
            .map(|s| s.contains(&key))
            .unwrap_or(false)
        {
            return self.guard_new_path(raw);
        }
        Err(format!(
            "access denied: '{}' is outside the open workspace and was not explicitly opened via the system dialog",
            raw
        ))
    }

    pub fn list_tree(&self) -> Result<Vec<FileNode>, String> {
        let root = self.current_root()?;
        let mut budget = MAX_TREE_NODES;
        build_nodes(&root, &root, 0, 10, &mut budget)
    }

    pub fn create_entry(&self, parent_raw: &str, name: &str, is_dir: bool) -> Result<FileContent, String> {
        validate_entry_name(name)?;
        let parent = self.guard_inside_workspace(parent_raw)?;
        if !parent.is_dir() {
            return Err(format!("'{}' is not a directory", parent.display()));
        }
        let target = parent.join(name);
        if target.exists() {
            return Err(format!("'{}' already exists", target.display()));
        }
        if is_dir {
            std::fs::create_dir_all(&target)
                .map_err(|e| format!("could not create folder '{}': {e}", target.display()))?;
        } else {
            std::fs::write(&target, "")
                .map_err(|e| format!("could not create file '{}': {e}", target.display()))?;
        }
        Ok(FileContent {
            path: strip_verbatim(&target).to_string_lossy().to_string(),
            content: String::new(),
        })
    }

    pub fn rename_entry(&self, raw: &str, new_name: &str) -> Result<String, String> {
        validate_entry_name(new_name)?;
        let source = self.guard_existing(raw)?;
        let root = self.current_root()?;
        if path_eq(&source, &root) {
            return Err("cannot rename the workspace root folder".to_string());
        }
        if !is_within(&root, &source) {
            return Err("only files inside the workspace can be renamed".to_string());
        }
        let parent = source
            .parent()
            .ok_or_else(|| "path has no parent directory".to_string())?;
        let target = parent.join(new_name);
        if target.exists() {
            return Err(format!("'{}' already exists", target.display()));
        }
        std::fs::rename(&source, &target)
            .map_err(|e| format!("could not rename '{}': {e}", source.display()))?;
        Ok(strip_verbatim(&target).to_string_lossy().to_string())
    }

    pub fn delete_entry(&self, raw: &str) -> Result<(), String> {
        let target = self.guard_existing(raw)?;
        let root = self.current_root()?;
        if path_eq(&target, &root) {
            return Err("cannot delete the workspace root folder".to_string());
        }
        if !is_within(&root, &target) {
            return Err("only paths inside the workspace can be deleted".to_string());
        }
        if target.is_dir() {
            std::fs::remove_dir_all(&target)
                .map_err(|e| format!("could not delete folder '{}': {e}", target.display()))?;
        } else {
            std::fs::remove_file(&target)
                .map_err(|e| format!("could not delete file '{}': {e}", target.display()))?;
        }
        Ok(())
    }
}

fn info_for(canonical: &Path) -> WorkspaceInfo {
    let name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| canonical.to_string_lossy().to_string());
    WorkspaceInfo {
        root: canonical.to_string_lossy().to_string(),
        name,
    }
}

fn validate_entry_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("name cannot be empty".to_string());
    }
    if trimmed != name {
        return Err("name cannot start or end with whitespace".to_string());
    }
    if matches!(name, "." | "..") || name.contains('/') || name.contains('\\') || name.contains(':') {
        return Err(format!("'{name}' is not a valid single file/folder name"));
    }
    if name.contains('\0') {
        return Err("name cannot contain NUL".to_string());
    }
    Ok(())
}

fn build_nodes(
    root: &Path,
    dir: &Path,
    depth: usize,
    max_depth: usize,
    budget: &mut usize,
) -> Result<Vec<FileNode>, String> {
    if depth > max_depth || *budget == 0 {
        return Ok(Vec::new());
    }
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("could not list '{}': {e}", dir.display()))?;
    let mut items: Vec<(bool, String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let file_type = entry.file_type();
        let Ok(file_type) = file_type else { continue };
        // Skip symlinks during tree walk to prevent loops and escapes; explicit open still guarded.
        if file_type.is_symlink() {
            continue;
        }
        let is_dir = file_type.is_dir();
        if is_dir && SKIP_DIRS.iter().any(|skip| name.eq_ignore_ascii_case(skip)) {
            continue;
        }
        items.push((is_dir, name, path));
    }
    items.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    let mut nodes = Vec::new();
    for (is_dir, name, path) in items {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let clean = strip_verbatim(&path);
        let rel = clean
            .strip_prefix(strip_verbatim(root))
            .unwrap_or(&clean)
            .to_string_lossy()
            .replace('\\', "/");
        let children = if is_dir {
            Some(build_nodes(root, &path, depth + 1, max_depth, budget)?)
        } else {
            None
        };
        nodes.push(FileNode {
            name,
            path: clean.to_string_lossy().to_string(),
            relative_path: rel,
            is_dir,
            children,
        });
    }
    Ok(nodes)
}

// ---- Tauri commands ----

#[tauri::command]
pub fn open_workspace(path: String, state: tauri::State<'_, WorkspaceState>) -> Result<WorkspaceInfo, String> {
    state.open_root(Path::new(&path))
}

#[tauri::command]
pub fn close_workspace(state: tauri::State<'_, WorkspaceState>) -> Result<(), String> {
    state.close_root();
    Ok(())
}

#[tauri::command]
pub fn get_workspace(state: tauri::State<'_, WorkspaceState>) -> Option<WorkspaceInfo> {
    state.info()
}

#[tauri::command]
pub async fn pick_folder_dialog(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .map(|fp| fp.to_string())
    })
    .await
    .map_err(|e| format!("folder dialog task failed: {e}"))
}

#[tauri::command]
pub async fn pick_open_vyk_file_dialog(
    app: tauri::AppHandle,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<Option<FileContent>, String> {
    let picked: Option<PathBuf> = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("Vykro source", &["vyk"])
            .blocking_pick_file()
            .and_then(|fp| fp.into_path().ok())
    })
    .await
    .map_err(|e| format!("file dialog task failed: {e}"))?;
    let Some(picked) = picked else { return Ok(None) };
    let canonical = canonical_clean(&picked).map_err(|e| e.to_string())?;
    state.register_external(&canonical);
    state.read_file(&canonical.to_string_lossy()).map(Some)
}

#[tauri::command]
pub async fn pick_save_vyk_dialog(
    app: tauri::AppHandle,
    default_name: Option<String>,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<Option<String>, String> {
    let picked: Option<PathBuf> = tauri::async_runtime::spawn_blocking(move || {
        let mut builder = app.dialog().file().add_filter("Vykro source", &["vyk"]);
        if let Some(name) = default_name {
            builder = builder.set_file_name(&name);
        }
        builder
            .blocking_save_file()
            .and_then(|fp| fp.into_path().ok())
    })
    .await
    .map_err(|e| format!("save dialog task failed: {e}"))?;
    let Some(picked) = picked else { return Ok(None) };
    let mut with_ext = picked;
    if with_ext.extension().is_none() {
        with_ext.set_extension("vyk");
    }
    let target_str = with_ext.to_string_lossy().to_string();
    // Validate now so an outside-workspace save chosen explicitly is allowed for that exact path.
    if state.guard_new_path(&target_str).is_err() {
        state.register_external(&with_ext);
    }
    Ok(Some(target_str))
}

#[tauri::command]
pub fn list_workspace_tree(state: tauri::State<'_, WorkspaceState>) -> Result<Vec<FileNode>, String> {
    state.list_tree()
}

#[tauri::command]
pub fn read_workspace_file(
    path: String,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<FileContent, String> {
    state.read_file(&path)
}

#[tauri::command]
pub fn write_workspace_file(
    path: String,
    content: String,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<FileContent, String> {
    state.write_file(&path, &content)
}

#[tauri::command]
pub fn create_workspace_entry(
    parent: String,
    name: String,
    is_dir: bool,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<FileContent, String> {
    state.create_entry(&parent, &name, is_dir)
}

#[tauri::command]
pub fn rename_workspace_entry(
    path: String,
    new_name: String,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<String, String> {
    state.rename_entry(&path, &new_name)
}

#[tauri::command]
pub fn delete_workspace_entry(
    path: String,
    state: tauri::State<'_, WorkspaceState>,
) -> Result<(), String> {
    state.delete_entry(&path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;

    #[test]
    fn guarded_fs_allows_workspace_and_blocks_traversal_and_outsiders() {
        let root = temp_test_dir("ws_guard_root");
        let outside = temp_test_dir("ws_guard_outside");
        std::fs::write(outside.join("secret.vyk"), "show \"secret\"").unwrap();
        let ws = WorkspaceState::new();
        ws.open_root(&root).unwrap();

        let inside_file = root.join("src").join("main.vyk");
        ws.write_file(&inside_file.to_string_lossy(), "show \"hello\"\n")
            .unwrap();
        let read_back = ws.read_file(&inside_file.to_string_lossy()).unwrap();
        assert_eq!(read_back.content, "show \"hello\"\n");

        let traversal = root.join("..").join(outside.file_name().unwrap()).join("evil.vyk");
        assert!(ws
            .write_file(&traversal.to_string_lossy(), "bad")
            .is_err());
        assert!(ws.read_file(&outside.join("secret.vyk").to_string_lossy()).is_err());
        assert!(ws.delete_entry(&root.to_string_lossy()).is_err());
        assert!(ws.create_entry(&root.to_string_lossy(), "../escape.vyk", false).is_err());
        assert!(ws
            .rename_entry(&inside_file.to_string_lossy(), "..")
            .is_err());

        let tree = ws.list_tree().unwrap();
        assert!(tree.iter().any(|n| n.name == "src" && n.is_dir));

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn workspace_state_without_root_rejects_writes() {
        let ws = WorkspaceState::new();
        let dir = temp_test_dir("ws_no_root");
        assert!(ws
            .write_file(&dir.join("x.vyk").to_string_lossy(), "show 1")
            .is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
