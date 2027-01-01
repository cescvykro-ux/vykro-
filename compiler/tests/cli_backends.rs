//! End-to-end tests spawning the real `vykro` binary.

use serde_json::{Value, json};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn vykro_bin() -> &'static str {
    env!("CARGO_BIN_EXE_vykro")
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("vykro_it_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cli_check_json_reports_errors_with_exit_code_1_and_clean_files_exit_0() {
    let dir = temp_dir("check_json");
    let bad = dir.join("bad.vyk");
    std::fs::write(&bad, "let x := 1\nwhen x { show missing_symbol_xyz }").unwrap();
    let output = Command::new(vykro_bin())
        .arg("check")
        .arg("--json")
        .arg(&bad)
        .output()
        .expect("run vykro check --json");
    assert_eq!(output.status.code(), Some(1), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let parsed: Value = serde_json::from_str(stdout.trim()).expect("stdout must be pure JSON array");
    let arr = parsed.as_array().expect("array");
    assert!(!arr.is_empty());
    let first = &arr[0];
    assert_eq!(first["severity"], "error");
    assert_eq!(first["file"], bad.display().to_string());
    assert!(first["line"].as_u64().unwrap() >= 1);
    assert!(first["column"].as_u64().unwrap() >= 1);
    assert!(!first["message"].as_str().unwrap().is_empty());

    let good = dir.join("good.vyk");
    std::fs::write(&good, "let x := 21\nshow x * 2").unwrap();
    let ok_output = Command::new(vykro_bin())
        .arg("check")
        .arg("--json")
        .arg(&good)
        .output()
        .unwrap();
    assert_eq!(ok_output.status.code(), Some(0));
    let ok_parsed: Value = serde_json::from_str(String::from_utf8_lossy(&ok_output.stdout).trim()).unwrap();
    assert!(ok_parsed.as_array().unwrap().iter().all(|d| d["severity"] != "error"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_run_uses_interpreter_and_build_produces_cranelift_exe() {
    let dir = temp_dir("run_build");
    let src = dir.join("app.vyk");
    std::fs::write(
        &src,
        "do main() -> Int {\n    let mut_sum := 0\n    mut acc := mut_sum\n    repeat 5 times {\n        acc = acc + 11\n    }\n    show acc\n    give acc\n}\n",
    )
    .unwrap();
    // Note: `let mut_sum` is immutable; assigning to `acc` (mut) is allowed.
    std::fs::write(
        &src,
        "do fib(n: Int) -> Int {\n    when n <= 1 { give n } otherwise { give fib(n - 1) + fib(n - 2) }\n}\nshow fib(10)\nshow fib(6)\n",
    )
    .unwrap();

    let run_out = Command::new(vykro_bin()).arg("run").arg(&src).output().unwrap();
    assert!(
        run_out.status.success(),
        "vykro run failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    let run_stdout = String::from_utf8_lossy(&run_out.stdout);
    assert!(run_stdout.contains("55"), "expected 55 in run output: {run_stdout}");
    assert!(run_stdout.contains("8"), "expected 8 in run output: {run_stdout}");

    let exe_path = dir.join("app_native.exe");
    let build_out = Command::new(vykro_bin())
        .arg("build")
        .arg(&src)
        .arg("-o")
        .arg(&exe_path)
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "vykro build failed: stdout={} stderr={}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr)
    );
    assert!(exe_path.is_file(), "native .exe should exist at {exe_path:?}");
    let run_exe = Command::new(&exe_path).output().expect("execute built .exe");
    assert_eq!(run_exe.status.code(), Some(0));
    let exe_stdout = String::from_utf8_lossy(&run_exe.stdout);
    assert!(exe_stdout.contains("55"), "exe printed {exe_stdout}");
    assert!(exe_stdout.contains("8"), "exe printed {exe_stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_target_wasm_emits_valid_module() {
    let dir = temp_dir("wasm_target");
    let src = dir.join("web_app.vyk");
    std::fs::write(&src, "do answer() -> Int { give 20 + 30 }").unwrap();
    let out = Command::new(vykro_bin())
        .current_dir(&dir)
        .arg("target")
        .arg("wasm")
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "target wasm failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Locate emitted .wasm under target/wasm* directories.
    fn find_wasm(root: &Path) -> Option<PathBuf> {
        for entry in std::fs::read_dir(root).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = find_wasm(&path) {
                    return Some(found);
                }
            } else if path.extension().and_then(|s| s.to_str()) == Some("wasm") {
                return Some(path);
            }
        }
        None
    }
    let search_root = if dir.join("target").exists() {
        dir.join("target")
    } else {
        PathBuf::from("target")
    };
    let wasm = find_wasm(&search_root).expect("expected emitted .wasm file");
    let bytes = std::fs::read(&wasm).unwrap();
    wasmparser::validate(&bytes).expect("emitted .wasm must validate");
    let _ = std::fs::remove_dir_all(&dir);
}

fn write_lsp_or_dap<W: Write>(writer: &mut W, msg: &Value) {
    let body = serde_json::to_vec(msg).unwrap();
    write!(writer, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
    writer.write_all(&body).unwrap();
    writer.flush().unwrap();
}

fn read_lsp_frame_timeout(rx: &std::sync::mpsc::Receiver<Vec<u8>>) -> Option<Value> {
    let buf = rx.recv_timeout(Duration::from_secs(10)).ok()?;
    let body_start = buf.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    serde_json::from_slice(&buf[body_start..]).ok()
}

#[test]
fn real_lsp_process_serves_initialize_and_completions() {
    let mut child = Command::new(vykro_bin())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn vykro lsp");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut headers = Vec::new();
            let mut line = Vec::new();
            loop {
                line.clear();
                match std::io::BufRead::read_until(&mut reader, b'\n', &mut line) {
                    Ok(0) => return,
                    Ok(_) => {}
                    Err(_) => return,
                }
                headers.extend_from_slice(&line);
                if line == b"\r\n" || line == b"\n" {
                    break;
                }
            }
            let header_text = String::from_utf8_lossy(&headers);
            let mut len = 0usize;
            for l in header_text.lines() {
                if let Some(rest) = l.strip_prefix("Content-Length:") {
                    len = rest.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; len];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
            headers.extend_from_slice(&body);
            if tx.send(headers).is_err() {
                return;
            }
        }
    });

    write_lsp_or_dap(&mut stdin, &json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}
    }));
    let init_resp = read_lsp_frame_timeout(&rx).expect("initialize response");
    assert_eq!(init_resp["result"]["capabilities"]["completionProvider"]["triggerCharacters"][0], ".");
    assert_eq!(init_resp["result"]["capabilities"]["workspaceSymbolProvider"], true);

    let uri = "file:///test_completion.vyk";
    write_lsp_or_dap(&mut stdin, &json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": { "uri": uri, "languageId": "vykro", "version": 1,
                "text": "do compute_value(n: Int) -> Int { give n + 1 }\nlet local_value := 4\nshow local_value\n" }
        }
    }));
    // Read publishDiagnostics notification
    let diag_msg = read_lsp_frame_timeout(&rx).expect("diagnostics notification");
    assert_eq!(diag_msg["method"], "textDocument/publishDiagnostics");

    write_lsp_or_dap(&mut stdin, &json!({
        "jsonrpc": "2.0", "id": 2, "method": "textDocument/completion",
        "params": { "textDocument": { "uri": uri }, "position": { "line": 2, "character": 5 } }
    }));
    let comp_resp = read_lsp_frame_timeout(&rx).expect("completion response");
    let labels: Vec<&str> = comp_resp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["label"].as_str())
        .collect();
    assert!(labels.contains(&"compute_value"), "missing function completion: {labels:?}");
    assert!(labels.contains(&"local_value"), "missing local binding completion: {labels:?}");
    assert!(labels.contains(&"when"), "missing keyword completion: {labels:?}");

    write_lsp_or_dap(&mut stdin, &json!({ "jsonrpc": "2.0", "id": 3, "method": "shutdown", "params": null }));
    let _ = read_lsp_frame_timeout(&rx);
    write_lsp_or_dap(&mut stdin, &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }));
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn real_dap_process_launches_breaks_and_exits_cleanly() {
    let dir = temp_dir("dap_proc");
    let file = dir.join("prog.vyk");
    std::fs::write(
        &file,
        "do double_it(v: Int) -> Int {\n    give v * 2\n}\nmut result := 0\nresult = double_it(21)\nshow result\n",
    )
    .unwrap();
    let path_str = file.to_string_lossy().to_string();

    let mut child = Command::new(vykro_bin())
        .arg("dap")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn vykro dap");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            match vykro::debugger::read_dap_message(&mut reader) {
                Ok(Some(msg)) => {
                    if tx.send(msg).is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });

    let mut send = |cmd: &str, seq: i64, args: Value| {
        let mut buf = Vec::new();
        vykro::debugger::write_dap_message(
            &mut buf,
            &json!({ "seq": seq, "type": "request", "command": cmd, "arguments": args }),
        )
        .unwrap();
        stdin.write_all(&buf).unwrap();
        stdin.flush().unwrap();
    };

    let recv_matching = |pred: &dyn Fn(&Value) -> bool, rx: &std::sync::mpsc::Receiver<Value>| -> Value {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(msg) = rx.recv_timeout(Duration::from_millis(500))
                && pred(&msg)
            {
                return msg;
            }
        }
        panic!("timed out waiting for DAP predicate");
    };

    send("initialize", 1, json!({ "adapterID": "vykro-test" }));
    recv_matching(&|m| m["type"] == "response" && m["command"] == "initialize", &rx);
    recv_matching(&|m| m["event"] == "initialized", &rx);
    // Breakpoint on `result = double_it(21)` at line 5.
    send("setBreakpoints", 2, json!({ "source": { "path": path_str }, "breakpoints": [{ "line": 5 }] }));
    let bp_resp = recv_matching(&|m| m["type"] == "response" && m["command"] == "setBreakpoints", &rx);
    assert_eq!(bp_resp["body"]["breakpoints"][0]["verified"], true);
    send("launch", 3, json!({ "program": path_str }));
    recv_matching(&|m| m["type"] == "response" && m["command"] == "launch" && m["success"] == true, &rx);
    send("configurationDone", 4, json!({}));
    recv_matching(&|m| m["event"] == "stopped", &rx);

    send("stackTrace", 5, json!({ "threadId": 1 }));
    let st = recv_matching(&|m| m["command"] == "stackTrace", &rx);
    assert_eq!(st["body"]["stackFrames"][0]["line"], 5);

    send("setBreakpoints", 6, json!({ "source": { "path": path_str }, "breakpoints": [] }));
    recv_matching(&|m| m["command"] == "setBreakpoints" && m["request_seq"] == 6, &rx);
    send("continue", 7, json!({ "threadId": 1 }));
    let exited = recv_matching(&|m| m["event"] == "exited", &rx);
    assert_eq!(exited["body"]["exitCode"], 0);

    send("disconnect", 8, json!({}));
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
    let _ = std::fs::remove_dir_all(&dir);
}
