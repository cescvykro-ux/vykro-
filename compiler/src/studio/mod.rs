use crate::ast::{Item, Program};
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::semantic::Analyzer;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StudioDocument {
    pub uri: String,
    pub symbols: Vec<StudioSymbol>,
    pub diagnostics: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StudioSymbol {
    pub name: String,
    pub kind: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StudioProject {
    pub name: String,
    pub root: String,
    pub targets: Vec<String>,
    pub documents: Vec<StudioDocument>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioError {
    pub message: String,
}

pub fn index_project(root: &Path) -> Result<StudioProject, StudioError> {
    if !root.is_dir() {
        return Err(StudioError {
            message: format!("project root '{}' is not a directory", root.display()),
        });
    }
    let manifest_path = root.join("vykro.toml");
    let name = if manifest_path.is_file() {
        crate::package_manager::Manifest::from_file(&manifest_path)
            .map(|manifest| manifest.package.name)
            .unwrap_or_else(|_| root_name(root))
    } else {
        root_name(root)
    };
    let mut targets = Vec::new();
    if manifest_path.is_file() {
        if let Ok(manifest) = crate::package_manager::Manifest::from_file(&manifest_path) {
            if let Some(application) = manifest.application {
                targets = application.targets;
            }
        }
    }
    targets.sort();
    targets.dedup();

    let mut files = Vec::new();
    collect_vyk_files(root, &mut files);
    files.sort();
    let mut documents = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).map_err(|error| StudioError {
            message: format!("could not read '{}': {error}", file.display()),
        })?;
        let mut lexer = Lexer::new(&text);
        let tokens = lexer.lex();
        let lexical_errors = lexer.errors().len();
        let mut symbols = Vec::new();
        let mut diagnostic_count = lexical_errors;
        if lexical_errors == 0 {
            let (program, parse_errors) = Parser::new(tokens).parse();
            diagnostic_count += parse_errors.len();
            if parse_errors.is_empty() {
                diagnostic_count += Analyzer::default().analyze(&program).len();
                symbols = symbols_for_program(&program);
            }
        }
        documents.push(StudioDocument {
            uri: file_to_uri(&file),
            symbols,
            diagnostics: diagnostic_count,
        });
    }
    Ok(StudioProject {
        name,
        root: root.to_string_lossy().replace('\\', "/"),
        targets,
        documents,
    })
}

fn root_name(root: &Path) -> String {
    root.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("vykro-project")
        .to_string()
}

fn collect_vyk_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) != Some("target") {
                collect_vyk_files(&path, files);
            }
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("vyk") {
            files.push(path);
        }
    }
}

fn file_to_uri(path: &Path) -> String {
    format!(
        "file:///{}",
        path.to_string_lossy()
            .replace('\\', "/")
            .trim_start_matches('/')
    )
}

fn symbols_for_program(program: &Program) -> Vec<StudioSymbol> {
    let mut symbols = Vec::new();
    for item in &program.items {
        match item {
            Item::Let(binding) => symbols.push(StudioSymbol {
                name: binding.name.clone(),
                kind: "variable".to_string(),
                line: binding.span.start_line,
                column: binding.span.start_column,
            }),
            Item::Const(binding) => symbols.push(StudioSymbol {
                name: binding.name.clone(),
                kind: "constant".to_string(),
                line: binding.span.start_line,
                column: binding.span.start_column,
            }),
            Item::Mut(binding) => symbols.push(StudioSymbol {
                name: binding.name.clone(),
                kind: "mutable-variable".to_string(),
                line: binding.span.start_line,
                column: binding.span.start_column,
            }),
            Item::Function(function) => symbols.push(StudioSymbol {
                name: function.name.clone(),
                kind: "function".to_string(),
                line: function.span.start_line,
                column: function.span.start_column,
            }),
            Item::Record(record) => symbols.push(StudioSymbol {
                name: record.name.clone(),
                kind: "record".to_string(),
                line: record.span.start_line,
                column: record.span.start_column,
            }),
            Item::Choice(choice) => symbols.push(StudioSymbol {
                name: choice.name.clone(),
                kind: "choice".to_string(),
                line: choice.span.start_line,
                column: choice.span.start_column,
            }),
            Item::Use(_) | Item::Statement(_) => {}
        }
    }
    symbols.sort_by(|left, right| {
        (left.line, left.column, left.name.as_str()).cmp(&(
            right.line,
            right.column,
            right.name.as_str(),
        ))
    });
    symbols
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn indexes_real_vyk_project() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("vykro-studio-{unique}"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("vykro.toml"),
            "[package]\nname = \"studio-demo\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src/main.vyk"),
            "let answer := 42\ndo calculate() -> Int { give answer }\n",
        )
        .unwrap();
        let project = index_project(&root).unwrap();
        assert_eq!(project.name, "studio-demo");
        assert_eq!(project.documents.len(), 1);
        assert_eq!(project.documents[0].diagnostics, 0);
        assert_eq!(project.documents[0].symbols.len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}
