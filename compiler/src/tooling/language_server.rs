use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::semantic::Analyzer;
use crate::tooling::formatter::format_program;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};

#[derive(Debug)]
pub struct LanguageServer {
    documents: HashMap<String, String>,
}

impl LanguageServer {
    pub fn new() -> Self {
        Self {
            documents: HashMap::new(),
        }
    }

    pub fn serve(mut self) -> std::io::Result<()> {
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        let mut stdin = stdin.lock();
        let mut stdout = stdout.lock();
        while let Some(message) = read_message(&mut stdin)? {
            let Some(request) = parse_message(&message) else {
                continue;
            };
            if let Some(response) = self.handle(&request) {
                write_message(&mut stdout, &response)?;
            }
            if request.get("method").and_then(Value::as_str) == Some("exit") {
                break;
            }
        }
        Ok(())
    }

    pub fn handle(&mut self, request: &Value) -> Option<Value> {
        let method = request.get("method").and_then(Value::as_str)?;
        let id = request.get("id").cloned();
        match method {
            "initialize" => id.map(|id| {
                response(
                    id,
                    json!({
                        "capabilities": {
                            "textDocumentSync": 1,
                            "documentFormattingProvider": true,
                            "documentSymbolProvider": true,
                            "hoverProvider": true,
                            "completionProvider": {
                                "triggerCharacters": ["."]
                            },
                            "workspaceSymbolProvider": true,
                            "definitionProvider": true,
                            "referencesProvider": true,
                            "renameProvider": true,
                            "signatureHelpProvider": {
                                "triggerCharacters": ["(", ","]
                            }
                        },
                        "serverInfo": {
                            "name": "Vykro Language Server",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }),
                )
            }),
            "shutdown" => id.map(|id| response(id, Value::Null)),
            "textDocument/didOpen" => {
                if let Some(document) = request
                    .pointer("/params/textDocument")
                    .and_then(Value::as_object)
                {
                    if let (Some(uri), Some(text)) = (
                        document.get("uri").and_then(Value::as_str),
                        document.get("text").and_then(Value::as_str),
                    ) {
                        self.documents.insert(uri.to_string(), text.to_string());
                        return Some(self.publish_diagnostics(uri));
                    }
                }
                None
            }
            "textDocument/didChange" => {
                if let Some(uri) = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str)
                {
                    if let Some(text) = request
                        .pointer("/params/contentChanges/0/text")
                        .and_then(Value::as_str)
                    {
                        self.documents.insert(uri.to_string(), text.to_string());
                        return Some(self.publish_diagnostics(uri));
                    }
                }
                None
            }
            "textDocument/formatting" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let result = uri
                    .and_then(|uri| self.documents.get(uri))
                    .and_then(|text| format_document(text).ok())
                    .unwrap_or_default();
                id.map(|id| response(id, result))
            }
            "textDocument/documentSymbol" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let symbols = uri
                    .and_then(|uri| self.documents.get(uri))
                    .map(|text| document_symbols(text))
                    .unwrap_or_default();
                id.map(|id| response(id, Value::Array(symbols)))
            }
            "textDocument/completion" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let items = uri
                    .and_then(|uri| self.documents.get(uri))
                    .map(|text| completions(text))
                    .unwrap_or_default();
                id.map(|id| response(id, Value::Array(items)))
            }
            "workspace/symbol" => {
                let query = request
                    .pointer("/params/query")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                let mut symbols = Vec::new();
                for text in self.documents.values() {
                    for symbol in document_symbols(text) {
                        let name = symbol["name"].as_str().unwrap_or("").to_lowercase();
                        if query.is_empty() || name.contains(&query) {
                            symbols.push(symbol);
                        }
                    }
                }
                id.map(|id| response(id, Value::Array(symbols)))
            }
            "textDocument/hover" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let position = request.pointer("/params/position");
                let hover = match (uri, position) {
                    (Some(uri), Some(position)) => self
                        .documents
                        .get(uri)
                        .and_then(|text| hover_document(text, position)),
                    _ => None,
                };
                id.map(|id| response(id, hover.unwrap_or(Value::Null)))
            }
            "textDocument/definition" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let position = request.pointer("/params/position");
                let result = match (uri, position) {
                    (Some(uri), Some(position)) => self
                        .documents
                        .get(uri)
                        .map(|text| definition_locations(text, uri, position))
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                id.map(|id| response(id, Value::Array(result)))
            }
            "textDocument/references" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let position = request.pointer("/params/position");
                let result = match (uri, position) {
                    (Some(uri), Some(position)) => self
                        .documents
                        .get(uri)
                        .map(|text| reference_locations(text, uri, position))
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                id.map(|id| response(id, Value::Array(result)))
            }
            "textDocument/rename" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let position = request.pointer("/params/position");
                let new_name = request.pointer("/params/newName").and_then(Value::as_str);
                let result = match (uri, position, new_name) {
                    (Some(uri), Some(position), Some(new_name)) => self
                        .documents
                        .get(uri)
                        .map(|text| rename_edit(text, uri, position, new_name))
                        .unwrap_or_default(),
                    _ => json!({"changes": {}}),
                };
                id.map(|id| response(id, result))
            }
            "textDocument/signatureHelp" => {
                let uri = request
                    .pointer("/params/textDocument/uri")
                    .and_then(Value::as_str);
                let position = request.pointer("/params/position");
                let result = match (uri, position) {
                    (Some(uri), Some(position)) => self.documents.get(uri)
                        .and_then(|text| signature_help(text, position))
                        .unwrap_or_else(|| json!({"signatures": [], "activeSignature": 0, "activeParameter": 0})),
                    _ => json!({"signatures": [], "activeSignature": 0, "activeParameter": 0}),
                };
                id.map(|id| response(id, result))
            }
            _ => id.map(|id| response_error(id, -32601, "Method not found")),
        }
    }

    fn publish_diagnostics(&self, uri: &str) -> Value {
        let Some(text) = self.documents.get(uri) else {
            return json!({
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {"uri": uri, "diagnostics": []}
            });
        };
        let mut lexer = Lexer::new(text);
        let tokens = lexer.lex();
        let mut diagnostics = Vec::new();
        for error in lexer.errors() {
            diagnostics.push(diagnostic(
                error.span.start_line,
                error.span.start_column,
                error.span.end_line,
                error.span.end_column,
                &error.message,
            ));
        }
        if lexer.errors().is_empty() {
            let (program, parse_errors) = Parser::new(tokens).parse();
            for error in parse_errors {
                diagnostics.push(diagnostic(
                    error.span.start_line,
                    error.span.start_column,
                    error.span.end_line,
                    error.span.end_column,
                    &error.message,
                ));
            }
            if diagnostics.is_empty() {
                let semantic_errors = Analyzer::default().analyze(&program);
                for error in &semantic_errors {
                    diagnostics.push(diagnostic(
                        error.span.start_line,
                        error.span.start_column,
                        error.span.end_line,
                        error.span.end_column,
                        &error.message,
                    ));
                }
                if semantic_errors.is_empty() {
                    for error in crate::ownership::analyze(&program) {
                        diagnostics.push(diagnostic(
                            error.span.start_line,
                            error.span.start_column,
                            error.span.end_line,
                            error.span.end_column,
                            &error.message,
                        ));
                    }
                }
            }
        }
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "diagnostics": diagnostics}
        })
    }
}

impl Default for LanguageServer {
    fn default() -> Self {
        Self::new()
    }
}

fn response(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn response_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn diagnostic(
    start_line: usize,
    start_column: usize,
    end_line: usize,
    end_column: usize,
    message: &str,
) -> Value {
    json!({
        "range": {
            "start": {"line": start_line.saturating_sub(1), "character": start_column.saturating_sub(1)},
            "end": {"line": end_line.saturating_sub(1), "character": end_column.saturating_sub(1)}
        },
        "severity": 1,
        "source": "vykro",
        "message": message
    })
}

fn read_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<String>> {
    let mut content_length = None;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Ok(None);
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some(length) = line.strip_prefix("Content-Length:") {
            content_length = length.trim().parse::<usize>().ok();
        }
    }
    let length = match content_length {
        Some(length) => length,
        None => return Ok(None),
    };
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(Some(String::from_utf8_lossy(&body).into_owned()))
}

fn parse_message(message: &str) -> Option<Value> {
    serde_json::from_str(message).ok()
}

fn write_message<W: Write>(writer: &mut W, message: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(message)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn format_document(text: &str) -> Result<Value, String> {
    let mut lexer = Lexer::new(text);
    let tokens = lexer.lex();
    if let Some(error) = lexer.errors().first() {
        return Err(error.message.clone());
    }
    let (program, parse_errors) = Parser::new(tokens).parse();
    if let Some(error) = parse_errors.first() {
        return Err(error.message.clone());
    }
    let formatted = format_program(&program);
    Ok(json!([{
        "range": {
            "start": {"line": 0, "character": 0},
            "end": {"line": u32::MAX, "character": u32::MAX}
        },
        "newText": formatted
    }]))
}

fn completions(text: &str) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut push = |label: String, kind: i32, detail: &str, insert_text: Option<String>| {
        if label.is_empty() || !seen.insert(label.clone()) {
            return;
        }
        let mut item = json!({
            "label": label,
            "kind": kind,
            "detail": detail,
        });
        if let Some(insert) = insert_text {
            item["insertText"] = json!(insert);
            item["insertTextFormat"] = json!(2);
        }
        items.push(item);
    };

    const KEYWORDS: [&str; 17] = [
        "do", "give", "let", "mut", "const", "when", "otherwise", "repeat", "times", "show",
        "use", "record", "choice", "true", "false", "as", "with",
    ];
    for kw in KEYWORDS {
        push(kw.to_string(), 14, "keyword", None);
    }
    push("assert".to_string(), 3, "builtin function assert(condition[, message])", Some("assert(${1:condition})".to_string()));

    let mut lexer = Lexer::new(text);
    let tokens = lexer.lex();
    if lexer.errors().is_empty() {
        let (program, parse_errors) = Parser::new(tokens).parse();
        if parse_errors.is_empty() {
            for item in &program.items {
                match item {
                    crate::ast::Item::Function(function) => {
                        let labels: Vec<String> = function.parameters.iter().map(|p| p.name.clone()).collect();
                        let detail = format!("do {}({})", function.name, labels.join(", "));
                        let insert = if function.parameters.is_empty() {
                            Some(format!("{}()", function.name))
                        } else {
                            let placeholders: Vec<String> = function
                                .parameters
                                .iter()
                                .enumerate()
                                .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name))
                                .collect();
                            Some(format!("{}({})", function.name, placeholders.join(", ")))
                        };
                        push(function.name.clone(), 3, &detail, insert);
                        for param in &function.parameters {
                            push(param.name.clone(), 6, "parameter", None);
                        }
                    }
                    crate::ast::Item::Let(binding) | crate::ast::Item::Const(binding) => {
                        push(binding.name.clone(), 6, "binding", None);
                    }
                    crate::ast::Item::Mut(binding) => {
                        push(binding.name.clone(), 6, "mutable binding", None);
                    }
                    crate::ast::Item::Record(record) => {
                        push(record.name.clone(), 22, "record", None);
                    }
                    crate::ast::Item::Choice(choice) => {
                        push(choice.name.clone(), 23, "choice", None);
                    }
                    _ => {}
                }
            }
        }
    }

    // Include word-like identifiers already present in the buffer (e.g. inside incomplete code).
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            current.push(ch);
        } else {
            if current.len() >= 2 && current.as_bytes()[0].is_ascii_alphabetic() {
                push(current.clone(), 6, "identifier in document", None);
            }
            current.clear();
        }
    }
    if current.len() >= 2 && current.as_bytes()[0].is_ascii_alphabetic() {
        push(current, 6, "identifier in document", None);
    }
    items
}

fn document_symbols(text: &str) -> Vec<Value> {
    let mut lexer = Lexer::new(text);
    let tokens = lexer.lex();
    if !lexer.errors().is_empty() {
        return Vec::new();
    }
    let (program, parse_errors) = Parser::new(tokens).parse();
    if !parse_errors.is_empty() {
        return Vec::new();
    }
    let mut symbols = Vec::new();
    for item in program.items {
        match item {
            crate::ast::Item::Let(binding) => symbols.push(symbol_value(
                &binding.name,
                13,
                binding.span.start_line,
                binding.span.start_column,
            )),
            crate::ast::Item::Const(binding) => symbols.push(symbol_value(
                &binding.name,
                14,
                binding.span.start_line,
                binding.span.start_column,
            )),
            crate::ast::Item::Mut(binding) => symbols.push(symbol_value(
                &binding.name,
                13,
                binding.span.start_line,
                binding.span.start_column,
            )),
            crate::ast::Item::Function(function) => symbols.push(symbol_value(
                &function.name,
                12,
                function.span.start_line,
                function.span.start_column,
            )),
            crate::ast::Item::Record(record) => symbols.push(symbol_value(
                &record.name,
                23,
                record.span.start_line,
                record.span.start_column,
            )),
            crate::ast::Item::Choice(choice) => symbols.push(symbol_value(
                &choice.name,
                10,
                choice.span.start_line,
                choice.span.start_column,
            )),
            _ => {}
        }
    }
    symbols
}

fn symbol_value(name: &str, kind: i32, line: usize, column: usize) -> Value {
    json!({
        "name": name,
        "kind": kind,
        "range": {
            "start": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)},
            "end": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)}
        },
        "selectionRange": {
            "start": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)},
            "end": {"line": line.saturating_sub(1), "character": column.saturating_sub(1)}
        }
    })
}

fn word_at_position(text: &str, position: &Value) -> Option<(String, usize, usize)> {
    let line = position.get("line").and_then(Value::as_u64)? as usize;
    let character = position.get("character").and_then(Value::as_u64)? as usize;
    let selected_line = text.lines().nth(line)?;
    let character = character.min(selected_line.chars().count());
    let byte_character = selected_line
        .char_indices()
        .nth(character)
        .map(|(index, _)| index)
        .unwrap_or(selected_line.len());
    let before = &selected_line[..byte_character];
    let mut start = before
        .char_indices()
        .rev()
        .find_map(|(index, character)| {
            if character.is_alphanumeric() || character == '_' {
                Some(index)
            } else {
                None
            }
        })
        .unwrap_or(byte_character);
    while start > 0 {
        let previous = selected_line[..start].chars().next_back();
        if previous.is_some_and(|character| character.is_alphanumeric() || character == '_') {
            start -= previous.unwrap().len_utf8();
        } else {
            break;
        }
    }
    let rest = &selected_line[byte_character..];
    let end = byte_character
        + rest
            .char_indices()
            .take_while(|(_, character)| character.is_alphanumeric() || *character == '_')
            .map(|(index, character)| index + character.len_utf8())
            .last()
            .unwrap_or(0);
    let word = selected_line.get(start..end)?.to_string();
    if word.is_empty() {
        None
    } else {
        Some((word, line, byte_character))
    }
}

fn symbol_locations(text: &str, word: &str) -> Vec<(usize, usize)> {
    let mut locations = Vec::new();
    for (line_index, line) in text.lines().enumerate() {
        let mut offset = 0usize;
        for (index, _) in line.match_indices(word) {
            let byte_prefix = &line[..index];
            let character = byte_prefix.chars().count();
            let boundary_ok = line[..index]
                .chars()
                .next_back()
                .is_none_or(|character| !character.is_alphanumeric() && character != '_')
                && line[index + word.len()..]
                    .chars()
                    .next()
                    .is_none_or(|character| !character.is_alphanumeric() && character != '_');
            if boundary_ok {
                locations.push((line_index, character));
            }
            offset = index;
        }
        let _ = offset;
    }
    locations
}

fn location(uri: &str, line: usize, character: usize) -> Value {
    json!({
        "uri": uri,
        "range": {
            "start": {"line": line, "character": character},
            "end": {"line": line, "character": character}
        }
    })
}

fn definition_locations(text: &str, uri: &str, position: &Value) -> Vec<Value> {
    let Some((word, _, _)) = word_at_position(text, position) else {
        return Vec::new();
    };
    symbol_locations(text, &word)
        .into_iter()
        .take(1)
        .map(|(line, character)| location(uri, line, character))
        .collect()
}

fn reference_locations(text: &str, uri: &str, position: &Value) -> Vec<Value> {
    let Some((word, _, _)) = word_at_position(text, position) else {
        return Vec::new();
    };
    symbol_locations(text, &word)
        .into_iter()
        .map(|(line, character)| location(uri, line, character))
        .collect()
}

fn rename_edit(text: &str, uri: &str, position: &Value, new_name: &str) -> Value {
    let Some((word, _, _)) = word_at_position(text, position) else {
        return json!({"changes": {}});
    };
    let mut edits = Vec::new();
    for (line, character) in symbol_locations(text, &word) {
        edits.push(json!({
            "range": {
                "start": {"line": line, "character": character},
                "end": {"line": line, "character": character + word.chars().count()}
            },
            "newText": new_name
        }));
    }
    json!({"changes": {uri: edits}})
}

fn signature_help(text: &str, position: &Value) -> Option<Value> {
    let line = position.get("line").and_then(Value::as_u64)? as usize;
    let line_text = text.lines().nth(line)?;
    let open = line_text.rfind('(')?;
    let name = line_text[..open]
        .split_whitespace()
        .next_back()?
        .trim_end_matches(|character: char| !character.is_alphanumeric() && character != '_');
    Some(json!({
        "signatures": [{
            "label": format!("{name}(...)"),
            "parameters": []
        }],
        "activeSignature": 0,
        "activeParameter": 0
    }))
}

fn hover_document(text: &str, position: &Value) -> Option<Value> {
    let line = position.get("line").and_then(Value::as_u64)?;
    let character = position.get("character").and_then(Value::as_u64)? as usize;
    let selected_line = text.lines().nth(line as usize)?;
    let start = character.min(selected_line.len());
    let start = selected_line
        .char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= start)
        .last()
        .unwrap_or(0);
    let rest = &selected_line[start..];
    let word = rest.split_whitespace().next().unwrap_or("");
    let word =
        word.trim_matches(|character: char| !character.is_alphanumeric() && character != '_');
    if word.is_empty() {
        None
    } else {
        Some(json!({
            "contents": {
                "kind": "plaintext",
                "value": format!("Vykro identifier: {word}")
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_with_document_features() {
        let mut server = LanguageServer::new();
        let response = server
            .handle(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {}
            }))
            .unwrap();
        assert_eq!(response["result"]["capabilities"]["hoverProvider"], true);
    }

    #[test]
    fn formats_document() {
        let edits = format_document("let answer:=42\n").unwrap();
        let text = edits[0]["newText"].as_str().unwrap();
        assert!(text.contains("let answer := 42"));
    }

    #[test]
    fn parses_lsp_framing() {
        let mut cursor = std::io::Cursor::new(b"Content-Length: 2\r\n\r\n{}".to_vec());
        assert_eq!(read_message(&mut cursor).unwrap().unwrap(), "{}");
    }

    #[test]
    fn returns_document_symbols() {
        let symbols = document_symbols("do calculate() -> Int { give 42 }\n");
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0]["name"], "calculate");
    }

    #[test]
    fn emits_publish_diagnostics_notification() {
        let mut server = LanguageServer::new();
        server.documents.insert(
            "file:///broken.vyk".to_string(),
            "let value :=\n".to_string(),
        );
        let notification = server.publish_diagnostics("file:///broken.vyk");
        assert_eq!(notification["method"], "textDocument/publishDiagnostics");
        assert!(
            !notification["params"]["diagnostics"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}
