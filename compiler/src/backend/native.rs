use crate::ast::*;
use crate::lexer::Span;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct NativeError {
    pub message: String,
    pub span: Option<Span>,
}

pub fn build(program: &Program, output: &Path) -> Result<PathBuf, NativeError> {
    let rust_source = generate_rust(program)?;
    let directory = output.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(directory).map_err(|error| NativeError {
        message: format!("could not create output directory: {error}"),
        span: None,
    })?;
    let source_path = directory.join("_vykro_native.rs");
    fs::write(&source_path, rust_source).map_err(|error| NativeError {
        message: format!("could not write generated Rust source: {error}"),
        span: None,
    })?;

    let rustc = std::env::var("RUSTC")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(dirs_toolchain_rustc);
    let status = Command::new(rustc)
        .arg(&source_path)
        .arg("-o")
        .arg(output)
        .status()
        .map_err(|error| NativeError {
            message: format!("could not start rustc: {error}"),
            span: None,
        })?;
    if status.success() {
        Ok(output.to_path_buf())
    } else {
        Err(NativeError {
            message: "rustc failed while compiling the generated native source".to_string(),
            span: None,
        })
    }
}

fn dirs_toolchain_rustc() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let candidate = PathBuf::from(profile.clone())
            .join(".rustup")
            .join("toolchains")
            .join("stable-x86_64-pc-windows-msvc")
            .join("bin")
            .join("rustc.exe");
        if candidate.is_file() {
            return candidate;
        }
        let unix_candidate = PathBuf::from(profile)
            .join(".rustup")
            .join("toolchains")
            .join("stable-x86_64-unknown-linux-gnu")
            .join("bin")
            .join("rustc");
        if unix_candidate.is_file() {
            return unix_candidate;
        }
    }
    PathBuf::from("rustc")
}

fn generate_rust(program: &Program) -> Result<String, NativeError> {
    let mut source = String::new();
    let mut main = String::from("fn main() {\n");

    for item in &program.items {
        match item {
            Item::Record(record) => {
                source.push_str("#[derive(Debug)]\nstruct ");
                source.push_str(&rust_identifier(&record.name));
                source.push_str(" {\n");
                for field in &record.fields {
                    source.push_str(&format!(
                        "{}: {},\n",
                        rust_identifier(&field.name),
                        rust_type(field.type_annotation.as_ref())
                    ));
                }
                source.push_str("}\n");
            }
            Item::Choice(choice) => {
                source.push_str("#[derive(Debug)]\nenum ");
                source.push_str(&rust_identifier(&choice.name));
                source.push_str(" {\n");
                for variant in &choice.variants {
                    source.push_str(&rust_identifier(&variant.name));
                    if !variant.payload_types.is_empty() {
                        source.push('(');
                        let types: Vec<String> = variant
                            .payload_types
                            .iter()
                            .map(|type_expr| rust_type(Some(type_expr)))
                            .collect();
                        source.push_str(&types.join(", "));
                        source.push(')');
                    }
                    source.push_str(",\n");
                }
                source.push_str("}\n");
            }
            Item::Function(function) => {
                source.push_str("fn ");
                source.push_str(&rust_identifier(&function.name));
                source.push('(');
                let parameters: Vec<String> = function
                    .parameters
                    .iter()
                    .map(|parameter| {
                        format!(
                            "{}: {}",
                            rust_identifier(&parameter.name),
                            rust_type(parameter.type_annotation.as_ref())
                        )
                    })
                    .collect();
                source.push_str(&parameters.join(", "));
                source.push(')');
                if let Some(return_type) = &function.return_type {
                    source.push_str(" -> ");
                    source.push_str(&rust_type(Some(return_type)));
                }
                source.push_str(" {\n");
                for statement in &function.body.statements {
                    source.push_str(&generate_statement(statement, 1)?);
                }
                source.push_str("}\n");
            }
            Item::Let(binding) => {
                main.push_str("let ");
                main.push_str(&rust_identifier(&binding.name));
                main.push_str(" = ");
                main.push_str(&generate_expr(&binding.value)?);
                main.push_str(";\n");
            }
            Item::Const(binding) => {
                main.push_str("let ");
                main.push_str(&rust_identifier(&binding.name));
                main.push_str(" = ");
                main.push_str(&generate_expr(&binding.value)?);
                main.push_str(";\n");
            }
            Item::Mut(binding) => {
                main.push_str("let mut ");
                main.push_str(&rust_identifier(&binding.name));
                main.push_str(" = ");
                main.push_str(&generate_expr(&binding.value)?);
                main.push_str(";\n");
            }
            Item::Statement(statement) => {
                main.push_str(&generate_statement(statement, 1)?);
            }
            Item::Use(_) => {}
        }
    }
    main.push_str("}\n");
    source.push_str(&main);
    Ok(source)
}

fn generate_statement(statement: &Stmt, indent: usize) -> Result<String, NativeError> {
    let padding = " ".repeat(indent * 4);
    match statement {
        Stmt::Let(binding) => Ok(format!(
            "{padding}let {} = {};\n",
            rust_identifier(&binding.name),
            generate_expr(&binding.value)?
        )),
        Stmt::Const(binding) => Ok(format!(
            "{padding}let {} = {};\n",
            rust_identifier(&binding.name),
            generate_expr(&binding.value)?
        )),
        Stmt::Mut(binding) => Ok(format!(
            "{padding}let mut {} = {};\n",
            rust_identifier(&binding.name),
            generate_expr(&binding.value)?
        )),
        Stmt::Assignment(name, value, _) => Ok(format!(
            "{padding}{} = {};\n",
            rust_identifier(name),
            generate_expr(value)?
        )),
        Stmt::Expression(expression) => Ok(format!("{padding}{};\n", generate_expr(expression)?)),
        Stmt::Show(expression, _) => Ok(format!(
            "{padding}println!(\"{{:?}}\", {});\n",
            generate_expr(expression)?
        )),
        Stmt::Give(expression, _) => {
            Ok(format!("{padding}return {};\n", generate_expr(expression)?))
        }
        Stmt::When(when, _) => {
            let mut output = format!("{padding}if {} {{\n", generate_expr(&when.condition)?);
            for statement in &when.then_block.statements {
                output.push_str(&generate_statement(statement, indent + 1)?);
            }
            output.push_str(&padding);
            output.push('}');
            if let Some(otherwise) = &when.otherwise {
                output.push_str(" else {\n");
                for statement in &otherwise.statements {
                    output.push_str(&generate_statement(statement, indent + 1)?);
                }
                output.push_str(&padding);
                output.push('}');
            }
            output.push('\n');
            Ok(output)
        }
        Stmt::Repeat(repeat) => {
            let mut output = format!(
                "{padding}for _ in 0..({}) {{\n",
                generate_expr(&repeat.count)?
            );
            for statement in &repeat.body.statements {
                output.push_str(&generate_statement(statement, indent + 1)?);
            }
            output.push_str(&padding);
            output.push_str("}\n");
            Ok(output)
        }
    }
}

fn generate_expr(expression: &Expr) -> Result<String, NativeError> {
    match expression {
        Expr::Integer(value, _) => {
            let normalized = value.replace('_', "");
            if normalized.starts_with("0x")
                || normalized.starts_with("0X")
                || normalized.starts_with("0b")
                || normalized.starts_with("0B")
                || normalized.starts_with("0o")
                || normalized.starts_with("0O")
            {
                Ok(format!("{}i64", normalized))
            } else {
                Ok(format!("{normalized}i64"))
            }
        }
        Expr::Float(value, _) => Ok(value.replace('_', "")),
        Expr::Text(value, _) => Ok(format!("{value:?}")),
        Expr::Bool(value, _) => Ok(value.to_string()),
        Expr::Identifier(name, _) => Ok(rust_identifier(name)),
        Expr::Unary(operator, expression, _) => {
            let operator = match operator {
                UnaryOp::Negate => "-",
                UnaryOp::Not => "!",
            };
            Ok(format!("({operator}{})", generate_expr(expression)?))
        }
        Expr::Binary(left, operator, right, _) => {
            let operator = match operator {
                BinaryOp::Add => "checked_add",
                BinaryOp::Subtract => "checked_sub",
                BinaryOp::Multiply => "checked_mul",
                BinaryOp::Divide => "checked_div",
                BinaryOp::Remainder => "checked_rem",
                BinaryOp::Equal => "==",
                BinaryOp::NotEqual => "!=",
                BinaryOp::Less => "<",
                BinaryOp::LessEqual => "<=",
                BinaryOp::Greater => ">",
                BinaryOp::GreaterEqual => ">=",
            };
            if matches!(
                operator,
                "checked_add" | "checked_sub" | "checked_mul" | "checked_div" | "checked_rem"
            ) {
                return Ok(format!(
                    "({}).{}({}).unwrap_or_else(|| panic!(\"integer overflow or invalid division\"))",
                    generate_expr(left)?,
                    operator,
                    generate_expr(right)?
                ));
            }
            Ok(format!(
                "({} {} {})",
                generate_expr(left)?,
                operator,
                generate_expr(right)?
            ))
        }
        Expr::Call(function, arguments, _) => {
            let function = match function.as_ref() {
                Expr::Identifier(name, _) => rust_identifier(name),
                _ => {
                    return Err(NativeError {
                        message: "native backend only supports named function calls".to_string(),
                        span: None,
                    });
                }
            };
            let arguments: Result<Vec<String>, NativeError> =
                arguments.iter().map(generate_expr).collect();
            Ok(format!("{function}({})", arguments?.join(", ")))
        }
        Expr::Group(expression, _) => Ok(format!("({})", generate_expr(expression)?)),
        Expr::Member(expression, member, _) => Ok(format!(
            "{}.{}",
            generate_expr(expression)?,
            rust_identifier(member)
        )),
        Expr::Await(_, span) => Err(NativeError {
            message: "await is not implemented by the native backend subset".to_string(),
            span: Some(*span),
        }),
    }
}

fn rust_identifier(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
        "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
        "use", "where", "while", "async", "await", "dyn",
    ];
    if KEYWORDS.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

fn rust_type(type_expression: Option<&TypeExpr>) -> String {
    match type_expression.map(|type_expr| type_expr.name.as_str()) {
        Some("Int") => "i64".to_string(),
        Some("UInt") => "u64".to_string(),
        Some("Float") => "f64".to_string(),
        Some("Bool") => "bool".to_string(),
        Some("Text") => "String".to_string(),
        Some("Void") => "()".to_string(),
        Some(name) => name.to_string(),
        None => "()".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn parse(source: &str) -> Program {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        assert!(lexer.errors().is_empty());
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty());
        program
    }

    #[test]
    fn escapes_rust_keyword_identifiers() {
        assert_eq!(rust_identifier("type"), "r#type");
        assert_eq!(rust_identifier("answer"), "answer");
        let program = parse("let type := 1\nshow type");
        let rust = generate_rust(&program).expect("generation should succeed");
        assert!(rust.contains("let r#type"));
        assert!(rust.contains("r#type"));
    }

    #[test]
    fn generates_checked_integer_operations() {
        let program = parse("do answer() -> Int { give 20 + 30 }");
        let rust = generate_rust(&program).expect("generation should succeed");
        assert!(rust.contains(".checked_add"));
    }
}
