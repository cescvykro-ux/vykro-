use crate::workspace::WorkspaceState;
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    pub query: String,
    pub case_sensitive: Option<bool>,
    pub regex: Option<bool>,
    pub whole_word: Option<bool>,
    pub include_glob: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    pub file: String,
    pub relative_path: String,
    pub line: u32,
    pub column: u32,
    pub line_text: String,
    pub preview_start: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub matches: Vec<SearchMatch>,
    pub files_searched: usize,
    pub truncated: bool,
    pub error: Option<String>,
}

const MAX_MATCHES: usize = 5_000;
const MAX_FILES: usize = 10_000;
const MAX_FILE_SIZE: u64 = 2 * 1024 * 1024;

fn matches_include(rel: &str, pattern: &str) -> bool {
    let pat = pattern.trim();
    if pat.is_empty() {
        return true;
    }
    // Supports comma-separated patterns like "*.vyk,*.toml" and simple substring filters.
    for raw_part in pat.split(',') {
        let part = raw_part.trim().replace('\\', "/");
        if part.is_empty() {
            continue;
        }
        if part == "*" || part == "*.*" {
            return true;
        }
        if let Some(suffix) = part.strip_prefix("*.")
            && !part.contains('/')
            && rel.to_lowercase().ends_with(&format!(".{suffix}").to_lowercase())
        {
            return true;
        }
        if rel.to_lowercase().contains(&part.to_lowercase()) {
            return true;
        }
    }
    false
}

pub fn search_workspace(
    root: &Path,
    options: &SearchOptions,
) -> Result<SearchResult, String> {
    if options.query.is_empty() {
        return Ok(SearchResult {
            matches: Vec::new(),
            files_searched: 0,
            truncated: false,
            error: None,
        });
    }
    let pattern = if options.regex.unwrap_or(false) {
        options.query.clone()
    } else {
        regex::escape(&options.query)
    };
    let pattern = if options.whole_word.unwrap_or(false) {
        format!(r"\b(?:{pattern})\b")
    } else {
        pattern
    };
    let re = RegexBuilder::new(&pattern)
        .case_insensitive(!options.case_sensitive.unwrap_or(false))
        .size_limit(10 * (1 << 20))
        .build()
        .map_err(|e| format!("invalid search pattern: {e}"))?;

    let mut files = Vec::new();
    collect_files(root, root, &mut files, options.include_glob.as_deref());
    files.sort();

    let mut matches = Vec::new();
    let mut files_searched = 0usize;
    let mut truncated = false;

    'outer: for file in files {
        if files_searched >= MAX_FILES {
            truncated = true;
            break;
        }
        let Ok(meta) = std::fs::metadata(&file) else {
            continue;
        };
        if meta.len() > MAX_FILE_SIZE {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        files_searched += 1;
        let rel = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for (line_idx, line_text) in content.lines().enumerate() {
            for m in re.find_iter(line_text) {
                if m.start() == m.end() {
                    continue;
                }
                let col = line_text[..m.start()].chars().count() as u32 + 1;
                let char_start = line_text[..m.start()].chars().count();
                let preview: String = line_text
                    .chars()
                    .skip(char_start.saturating_sub(10))
                    .take(220)
                    .collect();
                let preview_col = col.saturating_sub(char_start.saturating_sub(10) as u32);
                matches.push(SearchMatch {
                    file: file.to_string_lossy().to_string(),
                    relative_path: rel.clone(),
                    line: (line_idx + 1) as u32,
                    column: col,
                    line_text: preview,
                    preview_start: preview_col.saturating_sub(1),
                });
                if matches.len() >= MAX_MATCHES {
                    truncated = true;
                    break 'outer;
                }
            }
        }
    }

    Ok(SearchResult {
        matches,
        files_searched,
        truncated,
        error: None,
    })
}

fn collect_files(_root: &Path, dir: &Path, out: &mut Vec<PathBuf>, include: Option<&str>) {
    if out.len() >= MAX_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_FILES {
            return;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if ft.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | "node_modules" | "target" | "dist" | ".vpm" | "build"
            ) {
                continue;
            }
            collect_files(_root, &path, out, include);
        } else if matches_include(&name, include.unwrap_or("")) {
            out.push(path);
        }
    }
}

#[tauri::command]
pub async fn search_in_workspace(
    options: SearchOptions,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<SearchResult, String> {
    let root = workspace.current_root()?;
    tauri::async_runtime::spawn_blocking(move || search_workspace(&root, &options))
        .await
        .map_err(|e| format!("search task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;

    #[test]
    fn search_finds_literal_regex_case_and_skips_target_and_git() {
        let dir = temp_test_dir("search_test");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("src").join("a.vyk"), "do Compute() -> Int { give 1 }\n// compute twice\n").unwrap();
        std::fs::write(dir.join("target").join("gen.vyk"), "compute\n").unwrap();
        std::fs::write(dir.join(".git").join("HEAD"), "compute\n").unwrap();

        let ci = search_workspace(
            &dir,
            &SearchOptions {
                query: "compute".to_string(),
                case_sensitive: Some(false),
                regex: None,
                whole_word: None,
                include_glob: None,
            },
        )
        .unwrap();
        assert_eq!(ci.matches.len(), 2);
        assert!(ci.matches.iter().all(|m| m.relative_path == "src/a.vyk"));

        let cs = search_workspace(
            &dir,
            &SearchOptions {
                query: "compute".to_string(),
                case_sensitive: Some(true),
                regex: None,
                whole_word: None,
                include_glob: Some("*.vyk".to_string()),
            },
        )
        .unwrap();
        assert_eq!(cs.matches.len(), 1);
        assert_eq!(cs.matches[0].column, 5);

        std::fs::remove_dir_all(&dir).ok();
    }
}
