use crate::process_mgr::EventSink;
use crate::toolchain::detect_shells;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

struct PtySession {
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    killer: Arc<Mutex<Box<dyn ChildKiller + Send>>>,
    alive: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct TerminalService {
    next_id: AtomicU64,
    sessions: Arc<Mutex<HashMap<u64, PtySession>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyOpened {
    pub pty_id: u64,
    pub program: String,
    pub label: String,
}

impl TerminalService {
    pub fn open(
        &self,
        shell_id: Option<&str>,
        cwd: Option<PathBuf>,
        cols: u16,
        rows: u16,
        sink: EventSink,
    ) -> Result<PtyOpened, String> {
        let shells = detect_shells();
        let chosen = match shell_id {
            Some(id) => shells
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| format!("requested shell '{id}' is not installed or not detected"))?,
            None => shells
                .first()
                .ok_or_else(|| "no system shell executable was detected on this machine".to_string())?,
        };

        let working_dir = cwd
            .filter(|p| p.is_dir())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.clamp(4, 200),
                cols: cols.clamp(20, 500),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("could not open PTY: {e}"))?;

        let mut cmd = CommandBuilder::new(&chosen.program);
        cmd.args(&chosen.args);
        cmd.cwd(&working_dir);
        #[cfg(windows)]
        cmd.env("TERM", "xterm-256color");
        #[cfg(not(windows))]
        cmd.env("TERM", "xterm-256color");

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("could not spawn shell '{}' in PTY: {e}", chosen.program))?;
        drop(pair.slave);

        let killer = child.clone_killer();
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("could not acquire PTY writer: {e}"))?;
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("could not acquire PTY reader: {e}"))?;
        let master = pair.master;

        let pty_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let alive = Arc::new(AtomicBool::new(true));
        let alive_reader = alive.clone();

        // Output reader thread: emits raw bytes (base64) so escape sequences arrive byte-exact.
        let out_sink = sink.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        out_sink(
                            "pty-output",
                            json!({
                                "ptyId": pty_id,
                                "bytesBase64": base64_encode(&buf[..n]),
                            }),
                        );
                    }
                    Err(_) => break,
                }
            }
            alive_reader.store(false, Ordering::SeqCst);
        });

        // Waiter thread: reaps child and notifies frontend with real exit code.
        let sessions_ref = self.sessions.clone();
        let alive_wait = alive.clone();
        let wait_sink = sink.clone();
        std::thread::spawn(move || {
            let code = match child.wait() {
                Ok(status) => status.exit_code() as i32,
                Err(_) => -1,
            };
            alive_wait.store(false, Ordering::SeqCst);
            if let Ok(mut map) = sessions_ref.lock() {
                map.remove(&pty_id);
            }
            wait_sink("pty-exit", json!({ "ptyId": pty_id, "exitCode": code }));
        });

        let session = PtySession {
            writer: Arc::new(Mutex::new(writer)),
            master: Arc::new(Mutex::new(master)),
            killer: Arc::new(Mutex::new(killer)),
            alive,
        };
        self.sessions
            .lock()
            .map_err(|_| "PTY sessions lock poisoned")?
            .insert(pty_id, session);

        Ok(PtyOpened {
            pty_id,
            program: chosen.program.clone(),
            label: chosen.label.clone(),
        })
    }

    pub fn write(&self, pty_id: u64, data: &str) -> Result<(), String> {
        let writer = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| "PTY sessions lock poisoned")?;
            map.get(&pty_id)
                .filter(|s| s.alive.load(Ordering::SeqCst))
                .map(|s| s.writer.clone())
                .ok_or_else(|| format!("terminal session {pty_id} is closed"))?
        };
        let mut guard = writer.lock().map_err(|_| "PTY writer lock poisoned")?;
        guard
            .write_all(data.as_bytes())
            .and_then(|_| guard.flush())
            .map_err(|e| format!("could not write to terminal: {e}"))
    }

    pub fn resize(&self, pty_id: u64, cols: u16, rows: u16) -> Result<(), String> {
        let master = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| "PTY sessions lock poisoned")?;
            map.get(&pty_id).map(|s| s.master.clone())
        };
        if let Some(master) = master {
            let guard = master.lock().map_err(|_| "PTY master lock poisoned")?;
            guard
                .resize(PtySize {
                    rows: rows.clamp(4, 200),
                    cols: cols.clamp(20, 500),
                    pixel_width: 0,
                    pixel_height: 0,
                })
                .map_err(|e| format!("could not resize PTY: {e}"))?;
        }
        Ok(())
    }

    pub fn close(&self, pty_id: u64) -> Result<(), String> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| "PTY sessions lock poisoned")?
            .remove(&pty_id);
        if let Some(session) = session {
            session.alive.store(false, Ordering::SeqCst);
            if let Ok(mut killer) = session.killer.lock() {
                let _ = killer.kill();
            }
        }
        Ok(())
    }

    pub fn close_all(&self) {
        if let Ok(mut map) = self.sessions.lock() {
            for (_, session) in map.drain() {
                session.alive.store(false, Ordering::SeqCst);
                if let Ok(mut killer) = session.killer.lock() {
                    let _ = killer.kill();
                }
            }
        }
    }
}

impl Drop for TerminalService {
    fn drop(&mut self) {
        self.close_all();
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() >= 2 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() == 3 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    fn val(ch: u8) -> Option<u32> {
        match ch {
            b'A'..=b'Z' => Some((ch - b'A') as u32),
            b'a'..=b'z' => Some((ch - b'a' + 26) as u32),
            b'0'..=b'9' => Some((ch - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let a = val(chunk[0]).ok_or("invalid base64")?;
        let b = val(chunk[1]).ok_or("invalid base64")?;
        let c = if chunk.len() > 2 && chunk[2] != b'=' {
            val(chunk[2]).ok_or("invalid base64")?
        } else {
            0
        };
        let d = if chunk.len() > 3 && chunk[3] != b'=' {
            val(chunk[3]).ok_or("invalid base64")?
        } else {
            0
        };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((triple >> 16) & 0xFF) as u8);
        if chunk.len() > 2 && chunk[2] != b'=' {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if chunk.len() > 3 && chunk[3] != b'=' {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}

fn app_sink(app: &tauri::AppHandle) -> EventSink {
    use tauri::Emitter;
    let app = app.clone();
    Arc::new(move |event, payload| {
        let _ = app.emit(event, payload);
    })
}

#[tauri::command]
pub async fn pty_open(
    shell_id: Option<String>,
    cwd: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
    app: tauri::AppHandle,
    term: tauri::State<'_, TerminalService>,
) -> Result<PtyOpened, String> {
    // `openpty` + spawn is local and fast; I/O threads run in background.
    term.open(
        shell_id.as_deref(),
        cwd.map(PathBuf::from),
        cols.unwrap_or(80),
        rows.unwrap_or(24),
        app_sink(&app),
    )
}

#[tauri::command]
pub fn pty_write(term: tauri::State<'_, TerminalService>, pty_id: u64, data: String) -> Result<(), String> {
    term.write(pty_id, &data)
}

#[tauri::command]
pub fn pty_resize(
    term: tauri::State<'_, TerminalService>,
    pty_id: u64,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    term.resize(pty_id, cols, rows)
}

#[tauri::command]
pub fn pty_close(term: tauri::State<'_, TerminalService>, pty_id: u64) -> Result<(), String> {
    term.close(pty_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[test]
    fn base64_roundtrip() {
        let sample = b"hello\r\n\x1b[31mred\x1b[0m\x00\xff";
        let enc = base64_encode(sample);
        assert_eq!(base64_decode(&enc).unwrap(), sample);
    }

    #[test]
    fn real_pty_shell_echoes_input_and_exits_on_close() {
        let service = TerminalService::default();
        let (tx, rx) = mpsc::channel::<(String, serde_json::Value)>();
        let sink: EventSink = Arc::new(move |name, payload| {
            let _ = tx.send((name.to_string(), payload));
        });
        let opened = service
            .open(None, None, 100, 30, sink)
            .expect("PTY opens with detected system shell");

        std::thread::sleep(Duration::from_millis(600));
        service
            .write(opened.pty_id, "echo VYKRO_PTY_OK\r")
            .expect("write echo command");

        let start = Instant::now();
        let mut collected = Vec::new();
        let mut saw_marker = false;
        while start.elapsed() < Duration::from_secs(10) {
            if let Ok((name, payload)) = rx.recv_timeout(Duration::from_millis(200))
                && name == "pty-output"
            {
                if let Some(b64) = payload["bytesBase64"].as_str()
                    && let Ok(bytes) = base64_decode(b64)
                {
                    collected.extend_from_slice(&bytes);
                }
            }
            if String::from_utf8_lossy(&collected).matches("VYKRO_PTY_OK").count() >= 2 {
                saw_marker = true;
                break;
            }
        }
        assert!(saw_marker, "expected echoed marker twice (input echo + output), got: {}", String::from_utf8_lossy(&collected));

        service.resize(opened.pty_id, 120, 40).unwrap();
        service.close(opened.pty_id).unwrap();
        // Allow waiter thread to reap.
        std::thread::sleep(Duration::from_millis(400));
    }
}
