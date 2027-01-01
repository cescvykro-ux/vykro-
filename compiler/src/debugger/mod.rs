//! Real interpreter-backed debugger and Debug Adapter Protocol (DAP) server.
//!
//! Architecture:
//! - `DebugController` is shared between the IDE/DAP thread and the interpreter
//!   worker thread via `Arc`. Breakpoints, step modes, pause, and termination are
//!   synchronized with a `Mutex` + `Condvar`.
//! - The interpreter calls `DebugController::before_statement` before executing
//!   every statement. When a stop condition matches, the interpreter thread
//!   publishes a `StopSnapshot` (call stack and variable values) and blocks on
//!   the condvar until resumed or terminated.
//! - `serve_dap` / `serve_dap_io` implement DAP (`Content-Length` JSON-RPC framing)
//!   over stdin/stdout or arbitrary streams for `vykro dap`.

use crate::interpreter::Value;
use serde_json::{Value as JsonValue, json};
use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, Read, Write};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepMode {
    Continue,
    PauseRequested,
    StepInto { from_depth: usize, from_seq: usize },
    StepOver { from_depth: usize, from_seq: usize },
    StepOut { from_depth: usize, from_seq: usize },
}

#[derive(Debug, Clone)]
pub struct FrameSnapshot {
    pub name: String,
    pub line: u32,
    pub column: u32,
    pub variables: Vec<VariableSnapshot>,
}

#[derive(Debug, Clone)]
pub struct VariableSnapshot {
    pub name: String,
    pub type_name: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct StopSnapshot {
    pub reason: String,
    pub frames: Vec<FrameSnapshot>, // innermost first
}

#[derive(Debug, Clone)]
pub enum DebuggerEvent {
    Stopped(StopSnapshot),
    Output { text: String, stderr: bool },
}

struct ControlState {
    paused: bool,
    terminated: bool,
    mode: StepMode,
    last_stop_seq: usize,
    last_stop_depth: usize,
}

struct SharedControl {
    state: Mutex<ControlState>,
    condvar: Condvar,
    breakpoints: Mutex<BTreeSet<u32>>,
}

pub struct DebugController {
    shared: SharedControl,
    event_tx: mpsc::Sender<DebuggerEvent>,
}

impl DebugController {
    pub fn new(event_tx: mpsc::Sender<DebuggerEvent>) -> Arc<Self> {
        Arc::new(Self {
            shared: SharedControl {
                state: Mutex::new(ControlState {
                    paused: false,
                    terminated: false,
                    mode: StepMode::Continue,
                    last_stop_seq: 0,
                    last_stop_depth: 0,
                }),
                condvar: Condvar::new(),
                breakpoints: Mutex::new(BTreeSet::new()),
            },
            event_tx,
        })
    }

    pub fn set_breakpoints(&self, lines: &[u32]) {
        let mut bp = self
            .shared
            .breakpoints
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        bp.clear();
        for line in lines {
            if *line > 0 {
                bp.insert(*line);
            }
        }
    }

    pub fn request_pause(&self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.terminated {
            state.mode = StepMode::PauseRequested;
        }
        drop(state);
        self.shared.condvar.notify_all();
    }

    pub fn terminate(&self) {
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.terminated = true;
            state.paused = false;
        }
        self.shared.condvar.notify_all();
    }

    pub fn resume(&self, mode: StepMode) {
        {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if !state.terminated {
                state.mode = mode;
                state.paused = false;
            }
        }
        self.shared.condvar.notify_all();
    }

    pub fn resume_continue(&self) {
        self.resume(StepMode::Continue);
    }

    pub fn resume_step_into(&self) {
        let (seq, depth) = self.last_stop_position();
        self.resume(StepMode::StepInto {
            from_depth: depth,
            from_seq: seq,
        });
    }

    pub fn resume_step_over(&self) {
        let (seq, depth) = self.last_stop_position();
        self.resume(StepMode::StepOver {
            from_depth: depth,
            from_seq: seq,
        });
    }

    pub fn resume_step_out(&self) {
        let (seq, depth) = self.last_stop_position();
        self.resume(StepMode::StepOut {
            from_depth: depth,
            from_seq: seq,
        });
    }

    fn last_stop_position(&self) -> (usize, usize) {
        let state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        (state.last_stop_seq, state.last_stop_depth)
    }

    pub fn is_terminated(&self) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .terminated
    }

    /// Called by `Interpreter` before each statement. Blocks while paused at a
    /// breakpoint/step/pause stop. Returns `false` if the session was terminated.
    pub fn before_statement(
        &self,
        line: u32,
        _column: u32,
        depth: usize,
        seq: usize,
        snapshot_factory: impl FnOnce() -> Vec<FrameSnapshot>,
    ) -> bool {
        let reason = {
            let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.terminated {
                return false;
            }
            let stop_reason = match state.mode {
                StepMode::Continue => {
                    let bp = self
                        .shared
                        .breakpoints
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if bp.contains(&line) {
                        Some("breakpoint")
                    } else {
                        None
                    }
                }
                StepMode::PauseRequested => Some("pause"),
                StepMode::StepInto { from_seq, .. } => {
                    if seq != from_seq {
                        Some("step")
                    } else {
                        None
                    }
                }
                StepMode::StepOver {
                    from_depth,
                    from_seq,
                } => {
                    if seq != from_seq && depth <= from_depth {
                        Some("step")
                    } else {
                        None
                    }
                }
                StepMode::StepOut { from_depth, .. } => {
                    // Stop once execution returns to a shallower call depth.
                    // At top-level (from_depth == 0) step-out runs to breakpoint/end.
                    if from_depth > 0 && depth < from_depth {
                        Some("step")
                    } else {
                        None
                    }
                }
            };

            let Some(reason) = stop_reason else {
                return !state.terminated;
            };

            state.paused = true;
            state.mode = StepMode::Continue;
            state.last_stop_seq = seq;
            state.last_stop_depth = depth;
            reason
        };

        let frames = snapshot_factory();
        let _ = self.event_tx.send(DebuggerEvent::Stopped(StopSnapshot {
            reason: reason.to_string(),
            frames,
        }));

        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        while state.paused && !state.terminated {
            let (next, _) = self
                .shared
                .condvar
                .wait_timeout(state, Duration::from_millis(250))
                .unwrap_or_else(|e| e.into_inner());
            state = next;
        }
        !state.terminated
    }
}

pub fn value_type_name(value: &Value) -> &'static str {
    match value {
        Value::Int(_) => "Int",
        Value::Float(_) => "Float",
        Value::Bool(_) => "Bool",
        Value::Text(_) => "Text",
        Value::Unit => "Void",
        Value::Record(_, _) => "Record",
        Value::Choice(_, _) => "Choice",
    }
}

pub fn format_value(value: &Value) -> String {
    match value {
        Value::Int(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Bool(v) => v.to_string(),
        Value::Text(v) => format!("\"{v}\""),
        Value::Unit => "Void".to_string(),
        Value::Record(name, fields) => {
            let mut keys: Vec<&String> = fields.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| format!("{k}: {}", format_value(&fields[*k])))
                .collect();
            format!("{name} {{ {} }}", inner.join(", "))
        }
        Value::Choice(name, args) => {
            if args.is_empty() {
                name.clone()
            } else {
                let inner: Vec<String> = args.iter().map(format_value).collect();
                format!("{name}({})", inner.join(", "))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Debug Adapter Protocol implementation
// ---------------------------------------------------------------------------

const DAP_CONTENT_LENGTH_PREFIX: &str = "Content-Length:";

pub fn write_dap_message(writer: &mut impl Write, message: &JsonValue) -> std::io::Result<()> {
    let body = serde_json::to_vec(message)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

pub fn read_dap_message(reader: &mut impl BufRead) -> std::io::Result<Option<JsonValue>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            if content_length.is_some() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "EOF inside DAP headers",
                ));
            }
            return Ok(None);
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(DAP_CONTENT_LENGTH_PREFIX) {
            content_length = Some(rest.trim().parse::<usize>().map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid Content-Length")
            })?);
        }
    }
    let len = content_length.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "missing Content-Length")
    })?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let value = serde_json::from_slice(&body)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(Some(value))
}

struct LaunchConfig {
    program: String,
    stop_on_entry: bool,
}

pub fn serve_dap() -> Result<(), String> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    serve_dap_io(Box::new(stdin), Box::new(stdout))
}

pub fn serve_dap_io(
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
) -> Result<(), String> {
    let writer = Arc::new(Mutex::new(writer));
    let (request_tx, request_rx) = mpsc::channel::<JsonValue>();
    let (event_tx, event_rx) = mpsc::channel::<DebuggerEvent>();

    std::thread::spawn(move || {
        let mut buffered = std::io::BufReader::new(reader);
        while let Ok(Some(msg)) = read_dap_message(&mut buffered) {
            if request_tx.send(msg).is_err() {
                break;
            }
        }
    });

    let mut seq: i64 = 1;
    let mut next_var_ref: i64 = 100;
    let mut var_refs: HashMap<i64, Vec<VariableSnapshot>> = HashMap::new();
    let mut last_stopped_frames: Vec<FrameSnapshot> = Vec::new();
    let mut controller: Option<Arc<DebugController>> = None;
    let mut launch: Option<LaunchConfig> = None;
    let mut breakpoints: Vec<u32> = Vec::new();
    let mut started = false;
    let mut program_finished = false;
    let exit_code = Arc::new(AtomicI32::new(0));
    let mut thread_handle: Option<std::thread::JoinHandle<()>> = None;

    let send_response = |seq: &mut i64,
                         request: &JsonValue,
                         success: bool,
                         body: JsonValue,
                         message: Option<&str>|
     -> Result<(), String> {
        let mut response = json!({
            "seq": *seq,
            "type": "response",
            "request_seq": request["seq"].as_i64().unwrap_or(0),
            "command": request["command"].as_str().unwrap_or(""),
            "success": success,
            "body": body,
        });
        if let Some(msg) = message {
            response["message"] = json!(msg);
        }
        *seq += 1;
        let mut w = writer.lock().unwrap_or_else(|e| e.into_inner());
        write_dap_message(&mut *w, &response).map_err(|e| format!("DAP write failed: {e}"))
    };

    let send_event = |seq: &mut i64, event: &str, body: JsonValue| -> Result<(), String> {
        let msg = json!({
            "seq": *seq,
            "type": "event",
            "event": event,
            "body": body,
        });
        *seq += 1;
        let mut w = writer.lock().unwrap_or_else(|e| e.into_inner());
        write_dap_message(&mut *w, &msg).map_err(|e| format!("DAP write failed: {e}"))
    };

    loop {
        while let Ok(event) = event_rx.try_recv() {
            match event {
                DebuggerEvent::Output { text, stderr } => {
                    let category = if stderr { "stderr" } else { "stdout" };
                    send_event(
                        &mut seq,
                        "output",
                        json!({ "category": category, "output": format!("{text}\n") }),
                    )?;
                }
                DebuggerEvent::Stopped(snapshot) => {
                    last_stopped_frames = snapshot.frames.clone();
                    var_refs.clear();
                    send_event(
                        &mut seq,
                        "stopped",
                        json!({
                            "reason": snapshot.reason,
                            "threadId": 1,
                            "allThreadsStopped": true,
                        }),
                    )?;
                }
            }
        }

        if let Some(handle) = &thread_handle
            && handle.is_finished()
            && !program_finished
        {
            program_finished = true;
            if let Some(h) = thread_handle.take() {
                let _ = h.join();
            }
            send_event(&mut seq, "exited", json!({ "exitCode": exit_code.load(Ordering::SeqCst) }))?;
            send_event(&mut seq, "terminated", json!({}))?;
        }

        match request_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(request) => {
                let command = request["command"].as_str().unwrap_or("").to_string();
                match command.as_str() {
                    "initialize" => {
                        send_response(
                            &mut seq,
                            &request,
                            true,
                            json!({
                                "supportsConfigurationDoneRequest": true,
                                "supportsTerminateRequest": true,
                                "supportsFunctionBreakpoints": false,
                                "supportsConditionalBreakpoints": false,
                                "supportsHitConditionalBreakpoints": false,
                                "supportsEvaluateForHovers": false,
                                "supportsSetVariable": false,
                                "supportsRestartRequest": false,
                            }),
                            None,
                        )?;
                        send_event(&mut seq, "initialized", json!({}))?;
                    }
                    "setBreakpoints" => {
                        let source_path = request["arguments"]["source"]["path"]
                            .as_str()
                            .unwrap_or("")
                            .to_string();
                        let requested: Vec<u32> = request["arguments"]["breakpoints"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|b| b["line"].as_u64().map(|l| l as u32))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let executable_lines = executable_statement_lines(&source_path);
                        let mut response_bps = Vec::new();
                        let mut verified_lines = Vec::new();
                        for line in &requested {
                            let verified = executable_lines
                                .as_ref()
                                .map(|set| set.contains(line))
                                .unwrap_or(true);
                            if verified {
                                verified_lines.push(*line);
                            }
                            response_bps.push(json!({ "verified": verified, "line": line }));
                        }
                        breakpoints = verified_lines;
                        if let Some(ctrl) = &controller {
                            ctrl.set_breakpoints(&breakpoints);
                        }
                        send_response(
                            &mut seq,
                            &request,
                            true,
                            json!({ "breakpoints": response_bps }),
                            None,
                        )?;
                    }
                    "launch" => {
                        let program = request["arguments"]["program"]
                            .as_str()
                            .ok_or_else(|| "launch request missing program path".to_string())?
                            .to_string();
                        let stop_on_entry =
                            request["arguments"]["stopOnEntry"].as_bool().unwrap_or(false);
                        if let Err(error) = read_and_parse_program(&program) {
                            send_response(&mut seq, &request, false, json!({}), Some(&error))?;
                            continue;
                        }
                        launch = Some(LaunchConfig {
                            program,
                            stop_on_entry,
                        });
                        send_response(&mut seq, &request, true, json!({}), None)?;
                    }
                    "configurationDone" => {
                        send_response(&mut seq, &request, true, json!({}), None)?;
                        if !started && let Some(cfg) = launch.as_ref() {
                            started = true;
                            start_program(
                                cfg,
                                breakpoints.clone(),
                                &event_tx,
                                &mut controller,
                                &mut thread_handle,
                                &exit_code,
                            );
                        }
                    }
                    "threads" => {
                        send_response(
                            &mut seq,
                            &request,
                            true,
                            json!({ "threads": [{ "id": 1, "name": "main" }] }),
                            None,
                        )?;
                    }
                    "stackTrace" => {
                        let source_ref = launch.as_ref().map(|l| {
                            json!({
                                "path": l.program,
                                "name": std::path::Path::new(&l.program)
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| l.program.clone()),
                            })
                        });
                        let stack_frames: Vec<JsonValue> = last_stopped_frames
                            .iter()
                            .enumerate()
                            .map(|(idx, frame)| {
                                json!({
                                    "id": idx + 1,
                                    "name": frame.name,
                                    "line": frame.line,
                                    "column": frame.column,
                                    "source": source_ref,
                                })
                            })
                            .collect();
                        send_response(
                            &mut seq,
                            &request,
                            true,
                            json!({
                                "stackFrames": stack_frames,
                                "totalFrames": last_stopped_frames.len(),
                            }),
                            None,
                        )?;
                    }
                    "scopes" => {
                        let frame_id =
                            request["arguments"]["frameId"].as_u64().unwrap_or(1) as usize;
                        let mut scopes = Vec::new();
                        if let Some(frame) = last_stopped_frames.get(frame_id.saturating_sub(1)) {
                            let reference = next_var_ref;
                            next_var_ref += 1;
                            var_refs.insert(reference, frame.variables.clone());
                            scopes.push(json!({
                                "name": "Variables",
                                "variablesReference": reference,
                                "expensive": false,
                            }));
                        }
                        send_response(&mut seq, &request, true, json!({ "scopes": scopes }), None)?;
                    }
                    "variables" => {
                        let reference = request["arguments"]["variablesReference"]
                            .as_i64()
                            .unwrap_or(0);
                        let vars = var_refs.get(&reference).cloned().unwrap_or_default();
                        let body_vars: Vec<JsonValue> = vars
                            .iter()
                            .map(|v| {
                                json!({
                                    "name": v.name,
                                    "value": v.value,
                                    "type": v.type_name,
                                    "variablesReference": 0,
                                })
                            })
                            .collect();
                        send_response(&mut seq, &request, true, json!({ "variables": body_vars }), None)?;
                    }
                    "evaluate" => {
                        let expression = request["arguments"]["expression"]
                            .as_str()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let frame_id = request["arguments"]["frameId"].as_u64().unwrap_or(1) as usize;
                        let frame = last_stopped_frames
                            .get(frame_id.saturating_sub(1))
                            .or_else(|| last_stopped_frames.first());
                        let found = frame.and_then(|f| {
                            f.variables.iter().find(|v| v.name == expression)
                        });
                        match found {
                            Some(var) => {
                                send_response(
                                    &mut seq,
                                    &request,
                                    true,
                                    json!({
                                        "result": var.value,
                                        "type": var.type_name,
                                        "variablesReference": 0,
                                    }),
                                    None,
                                )?;
                            }
                            None => {
                                send_response(
                                    &mut seq,
                                    &request,
                                    false,
                                    json!({}),
                                    Some("only variable lookup is supported in evaluate"),
                                )?;
                            }
                        }
                    }
                    "continue" => {
                        if let Some(ctrl) = &controller {
                            ctrl.resume_continue();
                        }
                        send_response(
                            &mut seq,
                            &request,
                            true,
                            json!({ "allThreadsContinued": true }),
                            None,
                        )?;
                    }
                    "next" => {
                        if let Some(ctrl) = &controller {
                            ctrl.resume_step_over();
                        }
                        send_response(&mut seq, &request, true, json!({}), None)?;
                    }
                    "stepIn" => {
                        if let Some(ctrl) = &controller {
                            ctrl.resume_step_into();
                        }
                        send_response(&mut seq, &request, true, json!({}), None)?;
                    }
                    "stepOut" => {
                        if let Some(ctrl) = &controller {
                            ctrl.resume_step_out();
                        }
                        send_response(&mut seq, &request, true, json!({}), None)?;
                    }
                    "pause" => {
                        if let Some(ctrl) = &controller {
                            ctrl.request_pause();
                        }
                        send_response(&mut seq, &request, true, json!({}), None)?;
                    }
                    "terminate" | "disconnect" => {
                        if let Some(ctrl) = &controller {
                            ctrl.terminate();
                        }
                        send_response(&mut seq, &request, true, json!({}), None)?;
                        break;
                    }
                    _ => {
                        send_response(
                            &mut seq,
                            &request,
                            false,
                            json!({}),
                            Some(&format!("unsupported DAP request '{command}'")),
                        )?;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(ctrl) = &controller {
                    ctrl.terminate();
                }
                break;
            }
        }
    }

    if let Some(ctrl) = &controller {
        ctrl.terminate();
    }
    if let Some(h) = thread_handle.take() {
        let _ = h.join();
    }
    Ok(())
}

fn read_and_parse_program(path: &str) -> Result<crate::ast::Program, String> {
    let source =
        std::fs::read_to_string(path).map_err(|e| format!("could not read '{path}': {e}"))?;
    let mut lexer = crate::lexer::Lexer::new(&source);
    let tokens = lexer.lex();
    if let Some(first) = lexer.errors().first() {
        return Err(format!(
            "lexical error at line {}: {}",
            first.span.start_line, first.message
        ));
    }
    let (program, errors) = crate::parser::Parser::new(tokens).parse();
    if let Some(first) = errors.first() {
        return Err(format!(
            "parse error at line {}: {}",
            first.span.start_line, first.message
        ));
    }
    let semantic_errors = crate::semantic::Analyzer::default().analyze(&program);
    if let Some(first) = semantic_errors.first() {
        return Err(format!(
            "semantic error at line {}: {}",
            first.span.start_line, first.message
        ));
    }
    let ownership_errors = crate::ownership::analyze(&program);
    if let Some(first) = ownership_errors.first() {
        return Err(format!(
            "ownership error at line {}: {}",
            first.span.start_line, first.message
        ));
    }
    Ok(program)
}

fn start_program(
    cfg: &LaunchConfig,
    breakpoints: Vec<u32>,
    event_tx: &mpsc::Sender<DebuggerEvent>,
    controller_slot: &mut Option<Arc<DebugController>>,
    thread_handle: &mut Option<std::thread::JoinHandle<()>>,
    exit_code: &Arc<AtomicI32>,
) {
    let ctrl = DebugController::new(event_tx.clone());
    if cfg.stop_on_entry {
        ctrl.request_pause();
    }
    ctrl.set_breakpoints(&breakpoints);
    *controller_slot = Some(ctrl.clone());

    let program_path = cfg.program.clone();
    let out_tx = event_tx.clone();
    let err_tx = event_tx.clone();
    let exit_flag = exit_code.clone();
    let ctrl_for_thread = ctrl.clone();
    *thread_handle = Some(std::thread::spawn(move || {
        let result = run_debuggee(&program_path, ctrl_for_thread.clone(), move |text, stderr| {
            let _ = out_tx.send(DebuggerEvent::Output {
                text: text.to_string(),
                stderr,
            });
        });
        let code = match result {
            Ok(()) => 0,
            Err(_) if ctrl_for_thread.is_terminated() => 0,
            Err(message) => {
                let _ = err_tx.send(DebuggerEvent::Output {
                    text: format!("runtime error: {message}"),
                    stderr: true,
                });
                101
            }
        };
        exit_flag.store(code, Ordering::SeqCst);
    }));
}

fn run_debuggee(
    program_path: &str,
    controller: Arc<DebugController>,
    mut output: impl FnMut(&str, bool) + 'static,
) -> Result<(), String> {
    let program = read_and_parse_program(program_path)?;
    crate::interpreter::Interpreter::new()
        .with_output(move |text| output(text, false))
        .with_debugger(controller)
        .run(&program)
        .map_err(|e| e.message)
}

fn executable_statement_lines(path: &str) -> Option<BTreeSet<u32>> {
    let program = read_and_parse_program(path).ok()?;
    let mut lines = BTreeSet::new();
    collect_statement_lines(&program, &mut lines);
    Some(lines)
}

use crate::interpreter::stmt_span;

fn collect_statement_lines(program: &crate::ast::Program, lines: &mut BTreeSet<u32>) {
    use crate::ast::{Item, Stmt};
    fn visit_block(block: &crate::ast::Block, lines: &mut BTreeSet<u32>) {
        for stmt in &block.statements {
            visit_stmt(stmt, lines);
        }
    }
    fn visit_stmt(stmt: &Stmt, lines: &mut BTreeSet<u32>) {
        lines.insert(stmt_span(stmt).start_line as u32);
        match stmt {
            Stmt::When(w, _) => {
                visit_block(&w.then_block, lines);
                if let Some(other) = &w.otherwise {
                    visit_block(other, lines);
                }
            }
            Stmt::Repeat(r) => {
                visit_block(&r.body, lines);
            }
            _ => {}
        }
    }
    for item in &program.items {
        match item {
            Item::Let(b) | Item::Const(b) | Item::Mut(b) => {
                lines.insert(b.span.start_line as u32);
            }
            Item::Function(f) => visit_block(&f.body, lines),
            Item::Statement(stmt) => visit_stmt(stmt, lines),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interpreter::Interpreter;
    use std::time::Instant;

    fn recv_stopped(rx: &mpsc::Receiver<DebuggerEvent>, timeout_ms: u64) -> StopSnapshot {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(remaining > Duration::ZERO, "timed out waiting for stop event");
            match rx.recv_timeout(remaining) {
                Ok(DebuggerEvent::Stopped(snapshot)) => return snapshot,
                Ok(DebuggerEvent::Output { .. }) => continue,
                Err(e) => panic!("expected stop event: {e}"),
            }
        }
    }

    fn var_in_frame<'a>(frame: &'a FrameSnapshot, name: &str) -> Option<&'a str> {
        frame
            .variables
            .iter()
            .find(|v| v.name == name)
            .map(|v| v.value.as_str())
    }

    const DEBUG_PROGRAM: &str = r#"do square(n: Int) -> Int {
    let squared := n * n
    give squared
}
mut total := 0
let items := 3
repeat 3 times {
    let step_value := square(items)
    total = total + step_value
}
show total
"#;

    #[test]
    fn controller_breakpoints_and_steps_report_real_values() {
        let dir = std::env::temp_dir().join(format!("vykro_dbg_unit_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("prog.vyk");
        std::fs::write(&file, DEBUG_PROGRAM).unwrap();
        let source = DEBUG_PROGRAM;
        let mut lexer = crate::lexer::Lexer::new(source);
        let tokens = lexer.lex();
        let (program, errors) = crate::parser::Parser::new(tokens).parse();
        assert!(errors.is_empty(), "{errors:?}");

        let (tx, rx) = mpsc::channel();
        let ctrl = DebugController::new(tx);
        // Line 6 is `let step_value := square(items)` (1-based).
        // Line 8 is `let step_value := square(items)` (1-based).
        ctrl.set_breakpoints(&[8]);
        let ctrl_clone = ctrl.clone();
        let handle = std::thread::spawn(move || {
            Interpreter::new()
                .with_output(|_| {})
                .with_debugger(ctrl_clone)
                .run(&program)
        });

        // First breakpoint hit: items == 3, before step_value bound, total == 0.
        let stop1 = recv_stopped(&rx, 5000);
        assert_eq!(stop1.reason, "breakpoint");
        let inner = &stop1.frames[0];
        assert_eq!(inner.line, 8);
        assert_eq!(var_in_frame(inner, "items"), Some("3"));
        assert_eq!(var_in_frame(inner, "total"), Some("0"));
        assert!(var_in_frame(inner, "step_value").is_none());

        // Step over `square(items)` -> stays at top level on line 9, step_value == 9.
        ctrl.resume_step_over();
        let stop2 = recv_stopped(&rx, 5000);
        assert_eq!(stop2.reason, "step");
        assert_eq!(stop2.frames[0].line, 9);
        assert_eq!(var_in_frame(&stop2.frames[0], "step_value"), Some("9"));

        // Continue to second iteration breakpoint -> total == 9.
        ctrl.resume_continue();
        let stop3 = recv_stopped(&rx, 5000);
        assert_eq!(stop3.frames[0].line, 8);
        assert_eq!(var_in_frame(&stop3.frames[0], "total"), Some("9"));

        // Step into square(items) -> lands inside square on line 2 with n == 3.
        ctrl.resume_step_into();
        let stop4 = recv_stopped(&rx, 5000);
        assert_eq!(stop4.frames[0].name, "square");
        assert_eq!(var_in_frame(&stop4.frames[0], "n"), Some("3"));

        // Step out of square -> returns to caller frame at line 9.
        ctrl.resume_step_out();
        let stop5 = recv_stopped(&rx, 5000);
        assert!(stop5.frames[0].name != "square");
        assert_eq!(stop5.frames[0].line, 9);

        // Remove breakpoints before continuing to completion; otherwise `continue`
        // intentionally stops at the next breakpoint hit (line 8).
        ctrl.set_breakpoints(&[]);
        ctrl.resume_continue();
        assert!(handle.join().unwrap().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct ChannelReader {
        rx: mpsc::Receiver<Vec<u8>>,
        buf: Vec<u8>,
        pos: usize,
    }

    impl Read for ChannelReader {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            while self.pos >= self.buf.len() {
                match self.rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(chunk) => {
                        self.buf = chunk;
                        self.pos = 0;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
                }
            }
            let n = (self.buf.len() - self.pos).min(out.len());
            out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    struct SharedWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn drain_messages(buffer: &[u8]) -> Vec<JsonValue> {
        let mut cursor = std::io::Cursor::new(buffer.to_vec());
        let mut out = Vec::new();
        while let Ok(Some(msg)) = read_dap_message(&mut cursor) {
            out.push(msg);
        }
        out
    }

    #[test]
    fn dap_session_over_stdio_protocol_breaks_inspects_and_continues() {
        let dir = std::env::temp_dir().join(format!("vykro_dap_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("prog.vyk");
        std::fs::write(&file, DEBUG_PROGRAM).unwrap();
        let path_str = file.to_string_lossy().to_string();

        let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>();
        let out_buf = Arc::new(Mutex::new(Vec::new()));
        let reader = ChannelReader {
            rx: in_rx,
            buf: Vec::new(),
            pos: 0,
        };
        let writer = SharedWriter(out_buf.clone());
        let server = std::thread::spawn(move || serve_dap_io(Box::new(reader), Box::new(writer)));

        let send = |seq: i64, command: &str, args: JsonValue| {
            let msg = json!({
                "seq": seq,
                "type": "request",
                "command": command,
                "arguments": args,
            });
            let mut bytes = Vec::new();
            write_dap_message(&mut bytes, &msg).unwrap();
            in_tx.send(bytes).unwrap();
        };

        let mut cursor_offset = 0usize;
        let mut next_seq = 1i64;
        let mut request_seq = |command: &str, args: JsonValue| -> i64 {
            let s = next_seq;
            next_seq += 1;
            send(s, command, args);
            s
        };
        let wait_for = |pred: &dyn Fn(&JsonValue) -> bool,
                        out_buf: &Arc<Mutex<Vec<u8>>>,
                        cursor_offset: &mut usize|
         -> JsonValue {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                assert!(Instant::now() < deadline, "timed out waiting for DAP message");
                {
                    let buf = out_buf.lock().unwrap();
                    let slice = &buf[*cursor_offset..];
                    let mut cur = std::io::Cursor::new(slice);
                    let mut consumed = 0usize;
                    while let Ok(Some(msg)) = read_dap_message(&mut cur) {
                        consumed = cur.position() as usize;
                        if pred(&msg) {
                            *cursor_offset += consumed;
                            return msg;
                        }
                    }
                    *cursor_offset += consumed;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };

        let req_init = request_seq("initialize", json!({ "adapterID": "vykro" }));
        let init_resp = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_init,
            &out_buf,
            &mut cursor_offset,
        );
        assert_eq!(init_resp["success"], true);

        let _bp_event = wait_for(
            &|m| m["type"] == "event" && m["event"] == "initialized",
            &out_buf,
            &mut cursor_offset,
        );

        let bp_line = 8u32;
        let req_bp = request_seq(
            "setBreakpoints",
            json!({
                "source": { "path": path_str },
                "breakpoints": [{ "line": bp_line }, { "line": 999 }],
            }),
        );
        let bp_resp = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_bp,
            &out_buf,
            &mut cursor_offset,
        );
        assert_eq!(bp_resp["body"]["breakpoints"][0]["verified"], true);
        assert_eq!(bp_resp["body"]["breakpoints"][1]["verified"], false);

        let req_launch = request_seq(
            "launch",
            json!({ "program": path_str, "stopOnEntry": false }),
        );
        wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_launch,
            &out_buf,
            &mut cursor_offset,
        );
        let req_cfg = request_seq("configurationDone", json!({}));
        wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_cfg,
            &out_buf,
            &mut cursor_offset,
        );

        let stopped1 = wait_for(
            &|m| m["type"] == "event" && m["event"] == "stopped",
            &out_buf,
            &mut cursor_offset,
        );
        assert_eq!(stopped1["body"]["reason"], "breakpoint");

        let req_stack = request_seq("stackTrace", json!({ "threadId": 1 }));
        let stack_resp = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_stack,
            &out_buf,
            &mut cursor_offset,
        );
        let frames = stack_resp["body"]["stackFrames"].as_array().unwrap();
        assert_eq!(frames[0]["line"], 8);
        let frame_id = frames[0]["id"].as_i64().unwrap();

        let req_scopes = request_seq("scopes", json!({ "frameId": frame_id }));
        let scopes_resp = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_scopes,
            &out_buf,
            &mut cursor_offset,
        );
        let var_ref = scopes_resp["body"]["scopes"][0]["variablesReference"]
            .as_i64()
            .unwrap();

        let req_vars = request_seq("variables", json!({ "variablesReference": var_ref }));
        let vars_resp = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_vars,
            &out_buf,
            &mut cursor_offset,
        );
        let vars = vars_resp["body"]["variables"].as_array().unwrap();
        let items_var = vars.iter().find(|v| v["name"] == "items").expect("items var");
        assert_eq!(items_var["value"], "3");

        // Evaluate watch expression for variable `total`.
        let req_eval = request_seq(
            "evaluate",
            json!({ "expression": "total", "frameId": frame_id }),
        );
        let eval_resp = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_eval,
            &out_buf,
            &mut cursor_offset,
        );
        assert_eq!(eval_resp["body"]["result"], "0");

        // Next (step over) -> line 7 with step_value == 9.
        let req_next = request_seq("next", json!({ "threadId": 1 }));
        wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_next,
            &out_buf,
            &mut cursor_offset,
        );
        wait_for(
            &|m| m["type"] == "event" && m["event"] == "stopped",
            &out_buf,
            &mut cursor_offset,
        );
        let req_stack2 = request_seq("stackTrace", json!({ "threadId": 1 }));
        let stack2 = wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_stack2,
            &out_buf,
            &mut cursor_offset,
        );
        assert_eq!(stack2["body"]["stackFrames"][0]["line"], 9);

        // Remove breakpoints and continue to completion.
        let req_bp2 = request_seq(
            "setBreakpoints",
            json!({ "source": { "path": path_str }, "breakpoints": [] }),
        );
        wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_bp2,
            &out_buf,
            &mut cursor_offset,
        );
        let req_cont = request_seq("continue", json!({ "threadId": 1 }));
        wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_cont,
            &out_buf,
            &mut cursor_offset,
        );
        let exited = wait_for(
            &|m| m["type"] == "event" && m["event"] == "exited",
            &out_buf,
            &mut cursor_offset,
        );
        assert_eq!(exited["body"]["exitCode"], 0);
        wait_for(
            &|m| m["type"] == "event" && m["event"] == "terminated",
            &out_buf,
            &mut cursor_offset,
        );

        let req_disc = request_seq("disconnect", json!({}));
        wait_for(
            &|m| m["type"] == "response" && m["request_seq"] == req_disc,
            &out_buf,
            &mut cursor_offset,
        );
        assert!(server.join().unwrap().is_ok());

        let all = drain_messages(&out_buf.lock().unwrap());
        let stdout_text: String = all
            .iter()
            .filter(|m| m["type"] == "event" && m["event"] == "output" && m["body"]["category"] == "stdout")
            .map(|m| m["body"]["output"].as_str().unwrap_or(""))
            .collect();
        assert!(stdout_text.contains("27"), "expected show output 27, got {stdout_text:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
