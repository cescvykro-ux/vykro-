use crate::paths::find_vykro_bin;
use crate::process_mgr::EventSink;
use crate::toolchain::configure_no_window;
use crate::workspace::WorkspaceState;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

struct DapSession {
    stdin: Arc<Mutex<ChildStdin>>,
    child: Arc<Mutex<Child>>,
    next_seq: AtomicI64,
    pending: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>,
    alive: Arc<AtomicBool>,
    events: Arc<(Mutex<Vec<Value>>, Condvar)>,
}

#[derive(Clone, Default)]
pub struct DapService {
    inner: Arc<Mutex<Option<Arc<DapSession>>>>,
}

impl DapService {
    pub fn is_running(&self) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.alive.load(Ordering::SeqCst)))
            .unwrap_or(false)
    }

    pub fn start(&self, root: &Path, force: bool, sink: EventSink) -> Result<Value, String> {
        if !force && self.is_running() {
            return Ok(json!({ "alreadyRunning": true }));
        }
        self.stop();
        let binary = find_vykro_bin().ok_or(
            "cannot start Vykro DAP: vykro executable was not found (set VYKRO_BIN or build target/debug/vykro.exe)",
        )?;
        let mut cmd = Command::new(&binary);
        cmd.arg("dap")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_no_window(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to spawn '{}' dap: {e}", binary.display()))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("stdin piped")));
        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");

        let alive = Arc::new(AtomicBool::new(true));
        let pending: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let events: Arc<(Mutex<Vec<Value>>, Condvar)> = Arc::new((Mutex::new(Vec::new()), Condvar::new()));

        let stderr_sink = sink.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => stderr_sink("dap-stderr", json!({ "text": line.clone() })),
                }
            }
        });

        let pending_reader = pending.clone();
        let alive_reader = alive.clone();
        let events_reader = events.clone();
        let sink_reader = sink.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match vykro::debugger::read_dap_message(&mut reader) {
                    Ok(Some(msg)) => {
                        let msg_type = msg.get("type").and_then(Value::as_str).unwrap_or("");
                        if msg_type == "response" {
                            if let Some(seq) = msg.get("request_seq").and_then(Value::as_i64)
                                && let Ok(mut map) = pending_reader.lock()
                                && let Some(tx) = map.remove(&seq)
                            {
                                let _ = tx.send(msg.clone());
                            }
                        } else if msg_type == "event" {
                            if let Ok(mut list) = events_reader.0.lock() {
                                list.push(msg.clone());
                                if list.len() > 1000 {
                                    let excess = list.len() - 1000;
                                    list.drain(..excess);
                                }
                                events_reader.1.notify_all();
                            }
                            sink_reader("dap-event", msg);
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
            alive_reader.store(false, Ordering::SeqCst);
            if let Ok(mut map) = pending_reader.lock() {
                map.clear();
            }
            events_reader.1.notify_all();
            sink_reader("dap-adapter-closed", json!({}));
        });

        let session = Arc::new(DapSession {
            stdin: stdin.clone(),
            child: Arc::new(Mutex::new(child)),
            next_seq: AtomicI64::new(2),
            pending: pending.clone(),
            alive: alive.clone(),
            events: events.clone(),
        });
        *self.inner.lock().map_err(|_| "DAP lock poisoned")? = Some(session.clone());

        let init_resp = session_request(
            &session,
            "initialize",
            json!({ "adapterID": "vykro", "clientID": "vykro-studio", "clientName": "Vykro Studio" }),
            Duration::from_secs(15),
        )?;
        if init_resp.get("success").and_then(Value::as_bool) != Some(true) {
            self.stop();
            return Err(format!("vykro dap initialize failed: {}", init_resp["message"]));
        }
        let got_initialized = wait_for_event(
            &session.events,
            |e| e["event"].as_str() == Some("initialized"),
            Duration::from_secs(5),
        );
        if got_initialized.is_none() {
            self.stop();
            return Err("vykro dap did not emit initialized event".to_string());
        }
        Ok(init_resp.get("body").cloned().unwrap_or(Value::Null))
    }

    pub fn request(&self, command: &str, args: Value) -> Result<Value, String> {
        let session = self
            .inner
            .lock()
            .map_err(|_| "DAP lock poisoned")?
            .as_ref()
            .cloned()
            .filter(|s| s.alive.load(Ordering::SeqCst))
            .ok_or_else(|| "debug adapter is not running — start debugging first".to_string())?;
        session_request(&session, command, args, Duration::from_secs(20))
    }

    pub fn stop(&self) {
        let session = self.inner.lock().ok().and_then(|mut g| g.take());
        if let Some(session) = session {
            if let Ok(mut writer) = session.stdin.lock() {
                let seq = session.next_seq.fetch_add(1, Ordering::SeqCst);
                let _ = vykro::debugger::write_dap_message(
                    &mut *writer,
                    &json!({ "seq": seq, "type": "request", "command": "disconnect", "arguments": {} }),
                );
                let _ = writer.flush();
            }
            if let Ok(mut child) = session.child.lock() {
                std::thread::sleep(Duration::from_millis(150));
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

fn session_request(
    session: &Arc<DapSession>,
    command: &str,
    arguments: Value,
    timeout: Duration,
) -> Result<Value, String> {
    let seq = session.next_seq.fetch_add(1, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    session
        .pending
        .lock()
        .map_err(|_| "DAP pending lock poisoned")?
        .insert(seq, tx);
    {
        let mut writer = session.stdin.lock().map_err(|_| "DAP stdin lock poisoned")?;
        vykro::debugger::write_dap_message(
            &mut *writer,
            &json!({ "seq": seq, "type": "request", "command": command, "arguments": arguments }),
        )
        .and_then(|_| writer.flush())
        .map_err(|e| format!("could not write DAP request '{command}': {e}"))?;
    }
    rx.recv_timeout(timeout)
        .map_err(|e| format!("DAP request '{command}' timed out or adapter exited: {e}"))
}

fn wait_for_event(
    events: &Arc<(Mutex<Vec<Value>>, Condvar)>,
    pred: impl Fn(&Value) -> bool,
    timeout: Duration,
) -> Option<Value> {
    let deadline = Instant::now() + timeout;
    let mut guard = events.0.lock().ok()?;
    loop {
        if let Some(found) = guard.iter().find(|e| pred(e)).cloned() {
            return Some(found);
        }
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        let remaining = deadline - now;
        let (next_guard, _) = events.1.wait_timeout(guard, remaining).ok()?;
        guard = next_guard;
    }
}

fn app_sink(app: &tauri::AppHandle) -> EventSink {
    use tauri::Emitter;
    let app = app.clone();
    Arc::new(move |event, payload| {
        let _ = app.emit(event, payload);
    })
}

/// Orchestrates a complete debug launch sequence from Rust so protocol ordering is deterministic.
#[tauri::command]
pub async fn debug_launch(
    program: String,
    breakpoints: Vec<u64>,
    app: tauri::AppHandle,
    dap: tauri::State<'_, DapService>,
    workspace: tauri::State<'_, WorkspaceState>,
) -> Result<Value, String> {
    let guarded = workspace.guard_existing(&program)?;
    let root = workspace.current_root()?;
    let program_str = guarded.to_string_lossy().to_string();
    // Clone the service into an owned value so the 'static spawn_blocking closure
    // does not capture the borrowed `tauri::State`.
    let svc: DapService = (*dap).clone();
    let app_handle = app.clone();
    let sink = app_sink(&app_handle);
    tauri::async_runtime::spawn_blocking(move || {
        let caps = svc.start(&root, true, sink)?;
        let bp_list: Vec<Value> = breakpoints.iter().map(|line| json!({ "line": line })).collect();
        let bp_resp = svc.request(
            "setBreakpoints",
            json!({ "source": { "path": program_str }, "breakpoints": bp_list }),
        )?;
        if bp_resp.get("success").and_then(Value::as_bool) != Some(true) {
            svc.stop();
            return Err(format!(
                "setBreakpoints failed: {}",
                bp_resp["message"].as_str().unwrap_or("unknown DAP error")
            ));
        }
        let launch_resp = svc.request(
            "launch",
            json!({ "program": program_str, "stopOnEntry": false }),
        )?;
        if launch_resp.get("success").and_then(Value::as_bool) != Some(true) {
            let msg = launch_resp["message"]
                .as_str()
                .or_else(|| launch_resp.pointer("/body/error/format").and_then(Value::as_str))
                .unwrap_or("program failed to launch in Vykro DAP")
                .to_string();
            svc.stop();
            return Err(format!("Vykro DAP launch failed: {msg}"));
        }
        let cfg_resp = svc.request("configurationDone", json!({}))?;
        if cfg_resp.get("success").and_then(Value::as_bool) != Some(true) {
            svc.stop();
            return Err(format!(
                "configurationDone failed: {}",
                cfg_resp["message"].as_str().unwrap_or("unknown DAP error")
            ));
        }
        Ok(json!({ "capabilities": caps, "breakpoints": bp_resp["body"] }))
    })
    .await
    .map_err(|e| format!("debug launch task failed: {e}"))?
}

#[tauri::command]
pub async fn dap_request(
    command: String,
    args: Value,
    dap: tauri::State<'_, DapService>,
) -> Result<Value, String> {
    let svc: DapService = (*dap).clone();
    tauri::async_runtime::spawn_blocking(move || svc.request(&command, args))
        .await
        .map_err(|e| format!("DAP request task failed: {e}"))?
}

#[tauri::command]
pub fn dap_stop(dap: tauri::State<'_, DapService>) {
    dap.stop();
}

#[tauri::command]
pub fn dap_status(dap: tauri::State<'_, DapService>) -> bool {
    dap.is_running()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::temp_test_dir;

    #[test]
    fn real_dap_session_breaks_inspects_steps_and_exits_cleanly() {
        let root = temp_test_dir("dap_service_test");
        let file = root.join("prog.vyk");
        std::fs::write(
            &file,
            "do double_it(v: Int) -> Int {\n    give v * 2\n}\nmut result := 0\nresult = double_it(21)\nshow result\n",
        )
        .unwrap();
        let program_str = file.to_string_lossy().to_string();

        let (tx, _rx) = mpsc::channel::<Value>();
        let events_store = Arc::new(Mutex::new(Vec::<Value>::new()));
        let events_store_for_sink = events_store.clone();
        let sink: EventSink = Arc::new(move |event, payload| {
            if event == "dap-event" {
                if let Ok(mut list) = events_store_for_sink.lock() {
                    list.push(payload.clone());
                }
                let _ = tx.send(payload);
            }
        });

        let svc = DapService::default();
        svc.start(&root, true, sink).expect("dap start");

        let bp_resp = svc
            .request(
                "setBreakpoints",
                json!({ "source": { "path": program_str }, "breakpoints": [{ "line": 5 }] }),
            )
            .unwrap();
        assert_eq!(bp_resp["body"]["breakpoints"][0]["verified"], true);

        let launch_resp = svc
            .request("launch", json!({ "program": program_str, "stopOnEntry": false }))
            .unwrap();
        assert_eq!(launch_resp["success"], true, "launch response: {launch_resp}");
        svc.request("configurationDone", json!({})).unwrap();

        // Poll collected events for first stopped event.
        let wait_event = |pred: &dyn Fn(&Value) -> bool| -> Value {
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if let Ok(list) = events_store.lock()
                    && let Some(found) = list.iter().find(|e| pred(e)).cloned()
                {
                    return found;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("timed out waiting for DAP event predicate");
        };

        wait_event(&|e| e["event"] == "stopped");

        let st = svc.request("stackTrace", json!({ "threadId": 1 })).unwrap();
        let frames = st["body"]["stackFrames"].as_array().unwrap();
        assert!(!frames.is_empty());
        assert_eq!(frames[0]["line"], 5);
        let frame_id = frames[0]["id"].as_i64().unwrap();

        let scopes = svc.request("scopes", json!({ "frameId": frame_id })).unwrap();
        let scopes_arr = scopes["body"]["scopes"].as_array().unwrap();
        assert!(!scopes_arr.is_empty());
        let var_ref = scopes_arr[0]["variablesReference"].as_i64().unwrap();
        let vars = svc.request("variables", json!({ "variablesReference": var_ref })).unwrap();
        assert!(vars["body"]["variables"].is_array());

        svc.request(
            "setBreakpoints",
            json!({ "source": { "path": program_str }, "breakpoints": [] }),
        )
        .unwrap();
        svc.request("continue", json!({ "threadId": 1 })).unwrap();
        let exited = wait_event(&|e| e["event"] == "exited");
        assert_eq!(exited["body"]["exitCode"], 0);

        svc.stop();
        assert!(!svc.is_running());
        std::fs::remove_dir_all(&root).ok();
    }
}
