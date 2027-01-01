use crate::paths::{find_vykro_bin, path_to_file_uri};
use crate::process_mgr::EventSink;
use crate::toolchain::configure_no_window;
use crate::workspace::WorkspaceState;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

struct LspSession {
    stdin: Arc<Mutex<ChildStdin>>,
    child: Arc<Mutex<Child>>,
    next_id: AtomicI64,
    pending: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>,
    alive: Arc<AtomicBool>,
    capabilities: Value,
}

#[derive(Clone, Default)]
pub struct LspService {
    inner: Arc<Mutex<Option<Arc<LspSession>>>>,
}

fn write_framed(stdin: &Arc<Mutex<ChildStdin>>, value: &Value) -> Result<(), String> {
    let body = serde_json::to_vec(value).map_err(|e| format!("could not encode LSP JSON: {e}"))?;
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut guard = stdin.lock().map_err(|_| "LSP stdin lock poisoned")?;
    guard
        .write_all(header.as_bytes())
        .and_then(|_| guard.write_all(&body))
        .and_then(|_| guard.flush())
        .map_err(|e| format!("could not write to vykro lsp stdin: {e}"))
}

fn read_framed<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue;
        }
        if let Some((key, val)) = trimmed.split_once(':')
            && key.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = val.trim().parse::<usize>().ok();
        }
    }
    let len = content_length
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "missing Content-Length"))?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

impl LspService {
    pub fn is_running(&self) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.alive.load(Ordering::SeqCst)))
            .unwrap_or(false)
    }

    pub fn start(&self, root: &Path, force: bool, sink: EventSink) -> Result<Value, String> {
        if !force && self.is_running()
            && let Some(session) = self
                .inner
                .lock()
                .map_err(|_| "LSP lock poisoned")?
                .as_ref()
                .cloned()
        {
            return Ok(session.capabilities.clone());
        }
        self.stop();
        let binary = find_vykro_bin().ok_or(
            "cannot start Vykro LSP: vykro executable was not found (set VYKRO_BIN or build target/debug/vykro.exe)",
        )?;
        let mut cmd = Command::new(&binary);
        cmd.arg("lsp")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_no_window(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn '{}' lsp: {e}", binary.display()))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("stdin piped")));
        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");

        let alive = Arc::new(AtomicBool::new(true));
        let pending: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        // Drain stderr and surface diagnostics lines to the IDE log channel.
        let stderr_sink = sink.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        stderr_sink("lsp-stderr", json!({ "text": line.clone() }));
                    }
                }
            }
        });

        let pending_reader = pending.clone();
        let alive_reader = alive.clone();
        let sink_reader = sink.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_framed(&mut reader) {
                    Ok(Some(bytes)) => {
                        let Ok(msg) = serde_json::from_slice::<Value>(&bytes) else {
                            continue;
                        };
                        if msg.get("method").is_some() {
                            sink_reader("lsp-notification", msg.clone());
                        }
                        if msg.get("id").is_some()
                            && (msg.get("result").is_some() || msg.get("error").is_some())
                            && let Some(id) = msg["id"].as_i64()
                            && let Ok(mut map) = pending_reader.lock()
                            && let Some(tx) = map.remove(&id)
                        {
                            let _ = tx.send(msg);
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        sink_reader("lsp-stderr", json!({ "text": format!("LSP read error: {e}\n") }));
                        break;
                    }
                }
            }
            alive_reader.store(false, Ordering::SeqCst);
            if let Ok(mut map) = pending_reader.lock() {
                map.clear();
            }
            sink_reader("lsp-exited", json!({ "reason": "vykro lsp stdout stream closed" }));
        });

        let session = Arc::new(LspSession {
            stdin: stdin.clone(),
            child: Arc::new(Mutex::new(child)),
            next_id: AtomicI64::new(2),
            pending: pending.clone(),
            alive: alive.clone(),
            capabilities: Value::Null,
        });

        let root_uri = path_to_file_uri(root);
        let folder_name = root
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "workspace".to_string());
        let init_msg = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": {
                        "completion": { "completionItem": { "snippetSupport": true } },
                        "publishDiagnostics": {}
                    }
                },
                "workspaceFolders": [{ "uri": path_to_file_uri(root), "name": folder_name }]
            }
        });

        let (tx, rx) = mpsc::channel();
        pending.lock().map_err(|_| "LSP pending lock")?.insert(1, tx);
        write_framed(&stdin, &init_msg)?;
        let response = rx.recv_timeout(Duration::from_secs(15)).map_err(|e| {
            session.alive.store(false, Ordering::SeqCst);
            if let Ok(mut child) = session.child.lock() {
                let _ = child.kill();
            }
            format!("vykro lsp did not respond to initialize within 15s: {e}")
        })?;
        if response.get("error").is_some() {
            if let Ok(mut child) = session.child.lock() {
                let _ = child.kill();
            }
            return Err(format!("vykro lsp initialize returned error: {}", response["error"]));
        }
        let capabilities = response["result"]["capabilities"].clone();
        write_framed(
            &stdin,
            &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
        )?;

        // Store session with populated capabilities.
        let stored = Arc::new(LspSession {
            stdin: session.stdin.clone(),
            child: session.child.clone(),
            next_id: AtomicI64::new(2),
            pending: session.pending.clone(),
            alive: session.alive.clone(),
            capabilities: capabilities.clone(),
        });
        *self.inner.lock().map_err(|_| "LSP lock poisoned")? = Some(stored);
        sink("lsp-started", json!({ "rootUri": root_uri }));
        Ok(capabilities)
    }

    pub fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let session = self
            .inner
            .lock()
            .map_err(|_| "LSP lock poisoned")?
            .as_ref()
            .cloned()
            .filter(|s| s.alive.load(Ordering::SeqCst))
            .ok_or_else(|| "Vykro LSP server is not running".to_string())?;
        let id = session.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        session
            .pending
            .lock()
            .map_err(|_| "LSP pending lock poisoned")?
            .insert(id, tx);
        let msg = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if let Err(e) = write_framed(&session.stdin, &msg) {
            if let Ok(mut map) = session.pending.lock() {
                map.remove(&id);
            }
            return Err(e);
        }
        rx.recv_timeout(Duration::from_secs(15))
            .map_err(|e| format!("LSP request '{method}' timed out or server closed: {e}"))
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let session = self
            .inner
            .lock()
            .map_err(|_| "LSP lock poisoned")?
            .as_ref()
            .cloned()
            .filter(|s| s.alive.load(Ordering::SeqCst))
            .ok_or_else(|| "Vykro LSP server is not running".to_string())?;
        write_framed(
            &session.stdin,
            &json!({ "jsonrpc": "2.0", "method": method, "params": params }),
        )
    }

    pub fn stop(&self) {
        let session = self.inner.lock().ok().and_then(|mut g| g.take());
        if let Some(session) = session {
            let _ = write_framed(
                &session.stdin,
                &json!({ "jsonrpc": "2.0", "id": 999999, "method": "shutdown", "params": Value::Null }),
            );
            let _ = write_framed(
                &session.stdin,
                &json!({ "jsonrpc": "2.0", "method": "exit", "params": Value::Null }),
            );
            if let Ok(mut child) = session.child.lock() {
                std::thread::sleep(Duration::from_millis(120));
                let _ = child.kill();
                let _ = child.wait();
            }
            session.alive.store(false, Ordering::SeqCst);
            if let Ok(mut map) = session.pending.lock() {
                map.clear();
            }
        }
    }
}

fn app_sink(app: &tauri::AppHandle) -> EventSink {
    use tauri::Emitter;
    let app = app.clone();
    Arc::new(move |event, payload| {
        let _ = app.emit(event, payload);
    })
}

#[tauri::command]
pub async fn lsp_start(
    force: Option<bool>,
    app: tauri::AppHandle,
    lsp: tauri::State<'_, LspService>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Value, String> {
    let root = workspace.current_root()?;
    let svc: LspService = (*lsp).clone();
    let force = force.unwrap_or(false);
    let app_handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Sink lives inside spawned LSP threads; emit via app handle clone.
        svc.start(&root, force, app_sink(&app_handle))
    })
    .await
    .map_err(|e| format!("LSP start task failed: {e}"))?
}

#[tauri::command]
pub async fn lsp_request(
    method: String,
    params: Value,
    lsp: tauri::State<'_, LspService>,
) -> Result<Value, String> {
    let svc: LspService = (*lsp).clone();
    tauri::async_runtime::spawn_blocking(move || svc.request(&method, params))
        .await
        .map_err(|e| format!("LSP request task failed: {e}"))?
}

#[tauri::command]
pub async fn lsp_notify(
    method: String,
    params: Value,
    lsp: tauri::State<'_, LspService>,
) -> Result<(), String> {
    let svc: LspService = (*lsp).clone();
    tauri::async_runtime::spawn_blocking(move || svc.notify(&method, params))
        .await
        .map_err(|e| format!("LSP notify task failed: {e}"))?
}

#[tauri::command]
pub fn lsp_stop(lsp: tauri::State<'_, LspService>) {
    lsp.stop();
}

#[tauri::command]
pub fn lsp_status(lsp: tauri::State<'_, LspService>) -> bool {
    lsp.is_running()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;
    use std::time::Instant;

    #[test]
    fn real_lsp_session_reports_diagnostics_clears_them_and_completes() {
        let root = temp_test_dir("lsp_service_test");
        let file = root.join("main.vyk");
        let good_text = "do calc_value(n: Int) -> Int { give n + 1 }\nshow calc_value(3)\n";
        let bad_text = "do calc_value(n: Int) -> Int { give n + 1 }\nshow missing_thing_xyz\n";
        std::fs::write(&file, bad_text).unwrap();

        let (tx, rx) = mpsc::channel::<Value>();
        let sink: EventSink = Arc::new(move |event, payload| {
            if event == "lsp-notification" {
                let _ = tx.send(payload);
            }
        });
        let service = LspService::default();
        let caps = service.start(&root, true, sink).expect("LSP initialize succeeds");
        assert!(caps.get("completionProvider").is_some());
        assert!(service.is_running());

        let uri = path_to_file_uri(&file).to_string();
        service
            .notify(
                "textDocument/didOpen",
                json!({
                    "textDocument": { "uri": uri, "languageId": "vykro", "version": 1, "text": bad_text }
                }),
            )
            .unwrap();

        let find_diag = |want_error: bool| -> Value {
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if let Ok(msg) = rx.recv_timeout(Duration::from_millis(500))
                    && msg["method"] == "textDocument/publishDiagnostics"
                {
                    let diags = msg["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
                    if want_error && !diags.is_empty() {
                        return msg;
                    }
                    if !want_error && diags.is_empty() {
                        return msg;
                    }
                }
            }
            panic!("did not receive expected publishDiagnostics (want_error={want_error})");
        };

        let bad_diag = find_diag(true);
        assert!(bad_diag["params"]["diagnostics"][0]["range"]["start"]["line"].is_u64());

        let comp = service
            .request(
                "textDocument/completion",
                json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 5 } }),
            )
            .unwrap();
        let labels: Vec<&str> = comp["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["label"].as_str())
            .collect();
        assert!(labels.contains(&"calc_value"), "labels: {labels:?}");

        service
            .notify(
                "textDocument/didChange",
                json!({
                    "textDocument": { "uri": uri, "version": 2 },
                    "contentChanges": [{ "text": good_text }]
                }),
            )
            .unwrap();
        find_diag(false);

        service.stop();
        assert!(!service.is_running());
        std::fs::remove_dir_all(&root).ok();
    }
}
