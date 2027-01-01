use crate::workspace::WorkspaceState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConfigPublic {
    pub configured: bool,
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
    pub api_key_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiStoredConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

fn config_file_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("vykro-studio").join("ai-config.json")
}

pub fn load_stored_config() -> AiStoredConfig {
    let from_file = std::fs::read_to_string(config_file_path())
        .ok()
        .and_then(|s| serde_json::from_str::<AiStoredConfig>(&s).ok());
    let mut cfg = from_file.unwrap_or(AiStoredConfig {
        base_url: String::new(),
        model: String::new(),
        api_key: None,
    });
    if let Ok(url) = std::env::var("VYKRO_AI_BASE_URL") {
        cfg.base_url = url;
    }
    if let Ok(model) = std::env::var("VYKRO_AI_MODEL") {
        cfg.model = model;
    }
    if let Ok(key) = std::env::var("VYKRO_AI_API_KEY") {
        cfg.api_key = Some(key);
    }
    cfg
}

fn public_from(cfg: &AiStoredConfig) -> AiConfigPublic {
    let has_file_key = cfg
        .api_key
        .as_deref()
        .map(|k| !k.trim().is_empty())
        .unwrap_or(false);
    let has_env_key = std::env::var("VYKRO_AI_API_KEY")
        .map(|k| !k.trim().is_empty())
        .unwrap_or(false);
    let base_url = cfg.base_url.trim().to_string();
    let model = cfg.model.trim().to_string();
    AiConfigPublic {
        configured: !base_url.is_empty() && !model.is_empty(),
        base_url,
        model,
        has_api_key: has_file_key || has_env_key,
        api_key_source: if has_env_key {
            "environment (VYKRO_AI_API_KEY)".to_string()
        } else if has_file_key {
            "config file".to_string()
        } else {
            "none".to_string()
        },
    }
}

pub fn save_config(base_url: &str, model: &str, api_key: Option<&str>, clear_key: bool) -> Result<AiConfigPublic, String> {
    let url = base_url.trim();
    if !url.is_empty() && !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("base URL must start with http:// or https://".to_string());
    }
    let mut existing = load_stored_config();
    existing.base_url = url.to_string();
    existing.model = model.trim().to_string();
    if clear_key {
        existing.api_key = None;
    } else if let Some(key) = api_key {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            existing.api_key = Some(trimmed.to_string());
        }
    }
    let path = config_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not create AI config dir: {e}"))?;
    }
    let json_text = serde_json::to_string_pretty(&existing).map_err(|e| e.to_string())?;
    std::fs::write(&path, json_text).map_err(|e| format!("could not write AI config: {e}"))?;
    Ok(public_from(&load_stored_config()))
}

pub fn effective_api_key(cfg: &AiStoredConfig) -> Option<String> {
    std::env::var("VYKRO_AI_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .or_else(|| cfg.api_key.clone().filter(|k| !k.trim().is_empty()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatResult {
    pub content: String,
    pub model: String,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
}

/// Performs a real HTTP POST to an OpenAI-compatible `/chat/completions` endpoint.
pub fn call_chat_completion(cfg: &AiStoredConfig, messages: &[AiMessage], temperature: Option<f32>) -> Result<AiChatResult, String> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() || cfg.model.trim().is_empty() {
        return Err("AI endpoint is not configured. Set Base URL and Model in the AI panel first.".to_string());
    }
    if messages.is_empty() {
        return Err("cannot send an empty message list".to_string());
    }
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let mut body = json!({
        "model": cfg.model.trim(),
        "messages": messages.iter().map(|m| json!({ "role": m.role, "content": m.content })).collect::<Vec<_>>(),
        "stream": false,
    });
    if let Some(t) = temperature {
        body["temperature"] = json!(t);
    }
    let body_str = serde_json::to_string(&body).map_err(|e| e.to_string())?;

    let mut req = ureq::post(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build()
        .header("Content-Type", "application/json")
        .header("Accept", "application/json");
    if let Some(key) = effective_api_key(cfg) {
        req = req.header("Authorization", format!("Bearer {key}"));
    }

    let mut response = req
        .send(body_str.as_str())
        .map_err(|e| format!("AI HTTP request to '{url}' failed: {e}"))?;
    let status = response.status().as_u16();
    let mut buf = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(8 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| format!("could not read AI response body: {e}"))?;
    let text = String::from_utf8_lossy(&buf).to_string();
    if !(200..300).contains(&status) {
        let detail: String = text.chars().take(1200).collect();
        return Err(format!("AI endpoint returned HTTP {status}: {detail}"));
    }
    let parsed: Value = serde_json::from_str(&text).map_err(|e| {
        let detail: String = text.chars().take(600).collect();
        format!("AI endpoint response was not valid JSON ({e}): {detail}")
    })?;
    let content = parsed
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            parsed
                .pointer("/choices/0/text")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .ok_or_else(|| {
            let detail: String = text.chars().take(600).collect();
            format!("AI response did not contain choices[0].message.content: {detail}")
        })?;
    Ok(AiChatResult {
        content,
        model: parsed
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(cfg.model.trim())
            .to_string(),
        prompt_tokens: parsed.pointer("/usage/prompt_tokens").and_then(Value::as_u64),
        completion_tokens: parsed.pointer("/usage/completion_tokens").and_then(Value::as_u64),
    })
}

// ---- Unified diff (Myers algorithm) ----

#[derive(Debug, Clone, PartialEq, Eq)]
enum DiffOp {
    Keep(String),
    Del(String),
    Ins(String),
}

fn myers_ops(a: &[String], b: &[String]) -> Vec<DiffOp> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let max = n + m;
    if max == 0 {
        return Vec::new();
    }
    let offset = max + 1;
    let width = (2 * max + 3) as usize;
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut v = vec![0isize; width];
    let mut found_d = None;

    for d in 0..=max {
        trace.push(v.clone());
        for k in (-d..=d).step_by(2) {
            let idx = (k + offset) as usize;
            let x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut x = x;
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found_d = Some(d);
                break;
            }
        }
        if let Some(d) = found_d {
            // Rebuild path backwards from (n, m).
            let mut ops_rev = Vec::new();
            let mut x = n;
            let mut y = m;
            for depth in (1..=d).rev() {
                let prev_v = &trace[depth as usize];
                let k = x - y;
                let idx = (k + offset) as usize;
                let prev_k = if k == -depth || (k != depth && prev_v[idx - 1] < prev_v[idx + 1]) {
                    k + 1
                } else {
                    k - 1
                };
                let prev_x = prev_v[(prev_k + offset) as usize];
                let prev_y = prev_x - prev_k;
                while x > prev_x && y > prev_y {
                    ops_rev.push(DiffOp::Keep(a[(x - 1) as usize].clone()));
                    x -= 1;
                    y -= 1;
                }
                if x == prev_x {
                    ops_rev.push(DiffOp::Ins(b[(y - 1) as usize].clone()));
                    y -= 1;
                } else {
                    ops_rev.push(DiffOp::Del(a[(x - 1) as usize].clone()));
                    x -= 1;
                }
            }
            while x > 0 && y > 0 {
                ops_rev.push(DiffOp::Keep(a[(x - 1) as usize].clone()));
                x -= 1;
                y -= 1;
            }
            while x > 0 {
                ops_rev.push(DiffOp::Del(a[(x - 1) as usize].clone()));
                x -= 1;
            }
            while y > 0 {
                ops_rev.push(DiffOp::Ins(b[(y - 1) as usize].clone()));
                y -= 1;
            }
            ops_rev.reverse();
            return ops_rev;
        }
    }
    Vec::new()
}

fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n').map(str::to_string).collect()
}

pub fn unified_diff(path_label: &str, old_text: &str, new_text: &str) -> String {
    let a = split_lines(old_text);
    let b = split_lines(new_text);
    if a == b {
        return String::new();
    }
    let ops = myers_ops(&a, &b);
    let n = ops.len();
    let mut old_pos = vec![1usize; n + 1];
    let mut new_pos = vec![1usize; n + 1];
    for (i, op) in ops.iter().enumerate() {
        old_pos[i + 1] = old_pos[i]
            + match op {
                DiffOp::Keep(_) | DiffOp::Del(_) => 1,
                DiffOp::Ins(_) => 0,
            };
        new_pos[i + 1] = new_pos[i]
            + match op {
                DiffOp::Keep(_) | DiffOp::Ins(_) => 1,
                DiffOp::Del(_) => 0,
            };
    }

    let context = 3usize;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < n {
        if matches!(ops[i], DiffOp::Keep(_)) {
            i += 1;
            continue;
        }
        let mut last_change = i;
        let mut look = i + 1;
        while look < n {
            if matches!(ops[look], DiffOp::Keep(_)) {
                let mut keep_end = look;
                while keep_end < n && matches!(ops[keep_end], DiffOp::Keep(_)) {
                    keep_end += 1;
                }
                if keep_end < n && keep_end - look <= context * 2 {
                    last_change = keep_end;
                    look = keep_end;
                    // Find actual last change index of this merged span below.
                    continue;
                } else {
                    break;
                }
            } else {
                last_change = look;
                look += 1;
            }
        }
        // Recompute exact last change index within [i, look).
        let mut real_last = i;
        for (idx_op, op) in ops.iter().enumerate().take(look).skip(i) {
            if !matches!(op, DiffOp::Keep(_)) {
                real_last = idx_op;
            }
        }
        let _ = last_change;
        let start = i.saturating_sub(context);
        let end = (real_last + 1 + context).min(n);
        if let Some(prev) = ranges.last_mut() {
            if start <= prev.1 {
                prev.1 = prev.1.max(end);
            } else {
                ranges.push((start, end));
            }
        } else {
            ranges.push((start, end));
        }
        i = real_last + 1;
    }

    let mut out = String::new();
    out.push_str(&format!("--- a/{path_label}\n+++ b/{path_label}\n"));
    for (r_idx, (start, end)) in ranges.iter().enumerate() {
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        for op in &ops[*start..*end] {
            match op {
                DiffOp::Keep(_) => {
                    old_count += 1;
                    new_count += 1;
                }
                DiffOp::Del(_) => old_count += 1,
                DiffOp::Ins(_) => new_count += 1,
            }
        }
        let mut old_start = old_pos[*start];
        let mut new_start = new_pos[*start];
        if old_count == 0 {
            old_start = old_start.saturating_sub(1);
        }
        if new_count == 0 {
            new_start = new_start.saturating_sub(1);
        }
        if r_idx > 0 {
            out.push('\n');
        }
        out.push_str(&format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"));
        for op in &ops[*start..*end] {
            match op {
                DiffOp::Keep(line) => {
                    out.push(' ');
                    push_diff_line(&mut out, line);
                }
                DiffOp::Del(line) => {
                    out.push('-');
                    push_diff_line(&mut out, line);
                }
                DiffOp::Ins(line) => {
                    out.push('+');
                    push_diff_line(&mut out, line);
                }
            }
        }
    }
    out
}

fn push_diff_line(out: &mut String, line: &str) {
    out.push_str(line);
    if !line.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
}

// ---- Structured proposed edits ----

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedEdit {
    pub path: String,
    pub new_content: String,
    pub expected_original: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPreview {
    pub path: String,
    pub original: String,
    pub proposed: String,
    pub unified_diff: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditApplyResult {
    pub path: String,
    pub applied: bool,
    pub message: String,
}

pub fn build_preview(workspace: &WorkspaceState, edit: &ProposedEdit) -> Result<EditPreview, String> {
    let guarded = workspace.guard_existing(&edit.path)?;
    let current = std::fs::read_to_string(&guarded)
        .map_err(|e| format!("could not read '{}': {e}", guarded.display()))?;
    if let Some(expected) = &edit.expected_original
        && expected != &current
    {
        return Err(format!(
            "file '{}' changed since the diff was generated — re-run preview before applying",
            guarded.display()
        ));
    }
    let label = guarded
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| guarded.to_string_lossy().to_string());
    let diff = unified_diff(&label, &current, &edit.new_content);
    Ok(EditPreview {
        path: guarded.to_string_lossy().to_string(),
        changed: !diff.is_empty(),
        unified_diff: diff,
        original: current,
        proposed: edit.new_content.clone(),
    })
}

pub fn apply_previewed(workspace: &WorkspaceState, edit: &ProposedEdit) -> EditApplyResult {
    match build_preview(workspace, edit) {
        Ok(preview) if !preview.changed => EditApplyResult {
            path: preview.path,
            applied: false,
            message: "no changes to apply".to_string(),
        },
        Ok(preview) => match std::fs::write(&preview.path, &preview.proposed) {
            Ok(()) => EditApplyResult {
                path: preview.path,
                applied: true,
                message: "file updated".to_string(),
            },
            Err(e) => EditApplyResult {
                path: preview.path,
                applied: false,
                message: format!("write failed: {e}"),
            },
        },
        Err(e) => EditApplyResult {
            path: edit.path.clone(),
            applied: false,
            message: e,
        },
    }
}

/// Extracts ```vykro-edit path="..." blocks from a real model response.
pub fn extract_edit_blocks(reply: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = reply;
    while let Some(pos) = rest.find("```vykro-edit") {
        rest = &rest[pos + "```vykro-edit".len()..];
        let Some(nl) = rest.find('\n') else { break };
        let info = &rest[..nl];
        let body_after_nl = &rest[nl + 1..];
        let Some(end) = body_after_nl.find("```") else { break };
        let block_body = &body_after_nl[..end];
        if let Some(p_attr) = info.split("path=").nth(1) {
            let trimmed = p_attr.trim_start();
            let quote_char = trimmed.chars().next().unwrap_or('"');
            if quote_char == '"' || quote_char == '\'' {
                let after_q = &trimmed[1..];
                if let Some(end_q) = after_q.find(quote_char) {
                    let p = &after_q[..end_q];
                    out.push((p.to_string(), block_body.to_string()));
                }
            }
        }
        rest = &body_after_nl[end + 3..];
    }
    out
}

// ---- Tauri commands ----

#[tauri::command]
pub fn get_ai_config() -> AiConfigPublic {
    public_from(&load_stored_config())
}

#[tauri::command]
pub async fn set_ai_config(
    base_url: String,
    model: String,
    api_key: Option<String>,
    clear_key: Option<bool>,
) -> Result<AiConfigPublic, String> {
    tauri::async_runtime::spawn_blocking(move || {
        save_config(&base_url, &model, api_key.as_deref(), clear_key.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("AI config task failed: {e}"))?
}

#[tauri::command]
pub async fn ai_chat(
    messages: Vec<AiMessage>,
    temperature: Option<f32>,
) -> Result<AiChatResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = load_stored_config();
        call_chat_completion(&cfg, &messages, temperature)
    })
    .await
    .map_err(|e| format!("AI request task failed: {e}"))?
}

#[tauri::command]
pub fn preview_ai_edits(
    edits: Vec<ProposedEdit>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Vec<EditPreview>, String> {
    edits.iter().map(|e| build_preview(&workspace, e)).collect()
}

#[tauri::command]
pub fn apply_ai_edits(
    edits: Vec<ProposedEdit>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Vec<EditApplyResult>, String> {
    Ok(edits.iter().map(|e| apply_previewed(&workspace, e)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn myers_unified_diff_roundtrip_and_hunks() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n";
        let new = "a\nb\nc\nD2\ne\nf\ng\nh\ni\nj\nk\nL\n";
        let diff = unified_diff("main.vyk", old, new);
        assert!(diff.contains("@@"), "diff: {diff}");
        assert!(diff.contains("-d\n+D2"), "diff: {diff}");
        assert!(diff.contains("+L\n"), "diff: {diff}");
        assert!(unified_diff("main.vyk", old, old).is_empty());
    }

    #[test]
    fn unified_diff_applies_back_to_exact_target_for_multiple_hunks() {
        let old_lines: Vec<String> = (1..=30).map(|i| format!("line_{i}\n")).collect();
        let mut new_lines = old_lines.clone();
        new_lines[2] = "changed_3\n".to_string();
        new_lines[19] = "changed_20\nchanged_20b\n".to_string();
        new_lines.insert(0, "header\n".to_string());
        new_lines.pop();
        let old = old_lines.concat();
        let new = new_lines.concat();
        let diff = unified_diff("f.vyk", &old, &new);

        // Apply unified hunks with a small real parser to verify reconstruction.
        let mut result = String::new();
        let mut cursor = 0usize; // 0-based index into old_lines
        let lines: Vec<&str> = diff.lines().collect();
        let mut i = 2; // skip --- / +++
        while i < lines.len() {
            if !lines[i].starts_with("@@") {
                i += 1;
                continue;
            }
            let rest = lines[i].trim_start_matches("@@ -").replace(" @@", "");
            let old_spec = rest.split(' ').next().unwrap_or("");
            let mut parts = old_spec.split(',');
            let old_start: usize = parts.next().unwrap().parse().unwrap();
            let old_count: usize = parts.next().unwrap_or("1").parse().unwrap();
            if old_count > 0 {
                while cursor < old_start - 1 {
                    result.push_str(&old_lines[cursor]);
                    cursor += 1;
                }
            }
            i += 1;
            while i < lines.len() && !lines[i].starts_with("@@") {
                let prefix = lines[i].chars().next().unwrap_or(' ');
                let text = &lines[i][1..];
                match prefix {
                    ' ' => {
                        result.push_str(text);
                        result.push('\n');
                        cursor += 1;
                    }
                    '-' => {
                        cursor += 1;
                    }
                    '+' => {
                        result.push_str(text);
                        result.push('\n');
                    }
                    _ => {}
                }
                i += 1;
            }
        }
        while cursor < old_lines.len() {
            result.push_str(&old_lines[cursor]);
            cursor += 1;
        }
        assert_eq!(result, new);
    }

    #[test]
    fn proposed_edits_require_expected_original_and_respect_workspace_guard() {
        let root = temp_test_dir("ai_guard_root");
        let outside = temp_test_dir("ai_guard_out");
        let file = root.join("main.vyk");
        std::fs::write(&file, "show 1\n").unwrap();
        std::fs::write(outside.join("s.vyk"), "secret\n").unwrap();

        let ws = WorkspaceState::new();
        ws.open_root(&root).unwrap();

        let ok_preview = build_preview(
            &ws,
            &ProposedEdit {
                path: file.to_string_lossy().to_string(),
                new_content: "show 2\n".to_string(),
                expected_original: Some("show 1\n".to_string()),
            },
        );
        assert!(ok_preview.unwrap().changed);

        // Stale expected content rejected.
        let stale = build_preview(
            &ws,
            &ProposedEdit {
                path: file.to_string_lossy().to_string(),
                new_content: "show 3\n".to_string(),
                expected_original: Some("show 999\n".to_string()),
            },
        );
        assert!(stale.is_err());

        // Outside workspace rejected.
        let out = apply_previewed(
            &ws,
            &ProposedEdit {
                path: outside.join("s.vyk").to_string_lossy().to_string(),
                new_content: "evil".to_string(),
                expected_original: None,
            },
        );
        assert!(!out.applied);
        assert_eq!(std::fs::read_to_string(outside.join("s.vyk")).unwrap(), "secret\n");

        // Correct expected applies for real.
        let applied = apply_previewed(
            &ws,
            &ProposedEdit {
                path: file.to_string_lossy().to_string(),
                new_content: "show 2\n".to_string(),
                expected_original: Some("show 1\n".to_string()),
            },
        );
        assert!(applied.applied, "{}", applied.message);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "show 2\n");

        std::fs::remove_dir_all(&root).ok();
        std::fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn extract_edit_blocks_parses_fenced_blocks() {
        let reply = "Here is the fix:\n```vykro-edit path=\"src/main.vyk\"\nshow 42\n```\nDone.";
        let blocks = extract_edit_blocks(reply);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].0, "src/main.vyk");
        assert_eq!(blocks[0].1, "show 42\n");
    }

    #[test]
    fn real_http_roundtrip_to_local_openai_compatible_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0u8; content_length];
            reader.read_exact(&mut body).unwrap();
            let req_json: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(req_json["model"], "test-model");
            let reply = serde_json::to_string(&json!({
                "model": "test-model",
                "choices": [{ "index": 0, "message": { "role": "assistant", "content": "Hello from real HTTP" }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 5, "completion_tokens": 6 }
            }))
            .unwrap();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.len(),
                reply
            );
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
        });

        let cfg = AiStoredConfig {
            base_url: format!("http://{addr}/v1"),
            model: "test-model".to_string(),
            api_key: Some("test-key".to_string()),
        };
        let result = call_chat_completion(
            &cfg,
            &[AiMessage {
                role: "user".to_string(),
                content: "hi".to_string(),
            }],
            None,
        )
        .unwrap();
        assert_eq!(result.content, "Hello from real HTTP");
        assert_eq!(result.completion_tokens, Some(6));
        handle.join().unwrap();
    }
}
