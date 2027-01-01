use crate::paths::find_on_path;
use crate::process_mgr::capture_command;
use crate::workspace::WorkspaceState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileStatus {
    pub code: String,
    pub path: String,
    pub full_path: String,
    pub staged: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusResult {
    pub git_available: bool,
    pub is_repo: bool,
    pub branch: Option<String>,
    pub repo_root: Option<String>,
    pub files: Vec<GitFileStatus>,
    pub clean: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffResult {
    pub diff: String,
    pub is_binary: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitInfo {
    pub hash: String,
    pub subject: String,
}

fn git_program() -> Result<PathBuf, String> {
    find_on_path("git").ok_or_else(|| "git executable was not found on PATH".to_string())
}

fn git_output(root: &Path, args: &[String]) -> Result<(Option<i32>, String, String), String> {
    let git = git_program()?;
    capture_command(&git, args, root, Duration::from_secs(20))
}

fn str_args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub fn query_status(root: &Path) -> Result<GitStatusResult, String> {
    if find_on_path("git").is_none() {
        return Ok(GitStatusResult {
            git_available: false,
            is_repo: false,
            branch: None,
            repo_root: None,
            files: Vec::new(),
            clean: true,
            reason: Some("git executable is not installed or not on PATH".to_string()),
        });
    }
    let (code, _, stderr) = git_output(root, &str_args(&["rev-parse", "--is-inside-work-tree"]))?;
    if code != Some(0) {
        let msg = stderr.trim();
        return Ok(GitStatusResult {
            git_available: true,
            is_repo: false,
            branch: None,
            repo_root: None,
            files: Vec::new(),
            clean: true,
            reason: Some(if msg.is_empty() {
                "current folder is not inside a Git repository".to_string()
            } else {
                msg.to_string()
            }),
        });
    }

    let (_, top_out, _) = git_output(root, &str_args(&["rev-parse", "--show-toplevel"]))?;
    let repo_root_str = top_out.trim().to_string();
    let repo_root = PathBuf::from(&repo_root_str);

    let (sym_code, sym_out, _) =
        git_output(root, &str_args(&["symbolic-ref", "--short", "-q", "HEAD"]))?;
    let branch = if sym_code == Some(0) && !sym_out.trim().is_empty() {
        Some(sym_out.trim().to_string())
    } else {
        let (_, abbrev_out, _) = git_output(root, &str_args(&["rev-parse", "--short", "HEAD"]))?;
        if abbrev_out.trim().is_empty() {
            Some("HEAD".to_string())
        } else {
            Some(abbrev_out.trim().to_string())
        }
    };

    let (_, z_out, _) = git_output(root, &str_args(&["status", "--porcelain=v1", "-z"]))?;
    let mut files = Vec::new();
    let mut parts = z_out.split('\0');
    while let Some(record) = parts.next() {
        if record.len() < 3 {
            continue;
        }
        let code_xy = &record[..2];
        let rel = record.get(3..).unwrap_or("").trim();
        if rel.is_empty() {
            continue;
        }
        if code_xy.contains('R') || code_xy.contains('C') {
            let _orig = parts.next();
        }
        let x = code_xy.chars().next().unwrap_or(' ');
        let staged = x != ' ' && x != '?';
        let clean_code = code_xy.trim().to_string();
        let full = repo_root.join(rel);
        files.push(GitFileStatus {
            code: if clean_code.is_empty() { "?".to_string() } else { clean_code },
            path: rel.to_string(),
            full_path: full.to_string_lossy().to_string(),
            staged,
        });
    }

    Ok(GitStatusResult {
        git_available: true,
        is_repo: true,
        branch,
        repo_root: Some(repo_root_str),
        clean: files.is_empty(),
        files,
        reason: None,
    })
}

pub fn query_diff(root: &Path, abs_path: Option<&Path>, staged: bool) -> Result<GitDiffResult, String> {
    let git = git_program()?;
    let mut args = vec!["diff".to_string(), "--no-color".to_string()];
    if staged {
        args.push("--cached".to_string());
    }
    args.push("--".to_string());
    if let Some(p) = abs_path {
        let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
        args.push(rel);
    }
    let (_, stdout, stderr) = capture_command(&git, &args, root, Duration::from_secs(20))?;
    let is_binary = stdout.contains("GIT binary patch") || stdout.contains("Binary files differ");
    if stdout.trim().is_empty() && !stderr.trim().is_empty() {
        return Err(stderr.trim().to_string());
    }
    Ok(GitDiffResult { diff: stdout, is_binary })
}

pub fn query_log(root: &Path) -> Result<Vec<GitCommitInfo>, String> {
    let git = git_program()?;
    let (code, stdout, stderr) = capture_command(
        &git,
        &str_args(&[
            "log",
            "--no-color",
            "--pretty=format:%h%x09%s",
            "-n",
            "50",
        ]),
        root,
        Duration::from_secs(15),
    )?;
    if code != Some(0) {
        if stderr.to_lowercase().contains("does not have any commits")
            || stderr.contains("bad default revision")
            || stderr.contains("your current branch")
        {
            return Ok(Vec::new());
        }
        return Err(stderr.trim().to_string());
    }
    Ok(stdout
        .lines()
        .filter_map(|line| {
            let (hash, subject) = line.split_once('\t')?;
            Some(GitCommitInfo {
                hash: hash.to_string(),
                subject: subject.to_string(),
            })
        })
        .collect())
}

#[tauri::command]
pub async fn git_status(
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<GitStatusResult, String> {
    let root = workspace.current_root()?;
    tauri::async_runtime::spawn_blocking(move || query_status(&root))
        .await
        .map_err(|e| format!("git status task failed: {e}"))?
}

#[tauri::command]
pub async fn git_diff(
    path: Option<String>,
    staged: Option<bool>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<GitDiffResult, String> {
    let root = workspace.current_root()?;
    let guarded = match path.as_deref() {
        Some(p) => Some(workspace.guard_existing(p)?),
        None => None,
    };
    tauri::async_runtime::spawn_blocking(move || {
        query_diff(&root, guarded.as_deref(), staged.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("git diff task failed: {e}"))?
}

#[tauri::command]
pub async fn git_log(
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Vec<GitCommitInfo>, String> {
    let root = workspace.current_root()?;
    tauri::async_runtime::spawn_blocking(move || query_log(&root))
        .await
        .map_err(|e| format!("git log task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;

    #[test]
    fn non_repo_reports_disabled_reason_and_real_repo_diff_works() {
        let plain = temp_test_dir("git_plain");
        let st = query_status(&plain).unwrap();
        assert!(!st.is_repo);
        assert!(st.reason.is_some());

        let repo = temp_test_dir("git_real_repo");
        assert!(std::process::Command::new("git")
            .arg("init")
            .arg(&repo)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false));
        let run_git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
        };
        run_git(&["config", "user.email", "studio-test@vykro.local"]);
        run_git(&["config", "user.name", "Studio Test"]);
        run_git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(repo.join("main.vyk"), "show 1\n").unwrap();
        run_git(&["add", "main.vyk"]);
        run_git(&["commit", "-m", "initial"]);
        std::fs::write(repo.join("main.vyk"), "show 2\n").unwrap();

        let st2 = query_status(&repo).unwrap();
        assert!(st2.is_repo);
        assert_eq!(st2.files.len(), 1);
        assert_eq!(st2.files[0].path, "main.vyk");
        assert!(st2.branch.is_some());
        let target = repo.join("main.vyk");
        let diff = query_diff(&repo, Some(&target), false).unwrap();
        assert!(diff.diff.contains("-show 1"), "diff was: {}", diff.diff);
        assert!(diff.diff.contains("+show 2"), "diff was: {}", diff.diff);
        let log = query_log(&repo).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].subject, "initial");

        std::fs::remove_dir_all(&plain).ok();
        std::fs::remove_dir_all(&repo).ok();
    }
}
