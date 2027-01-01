pub mod ast;
pub mod backend;
pub mod cli;
pub mod debugger;
pub mod diagnostics;
pub mod interpreter;
pub mod ir;
pub mod lexer;
pub mod ownership;
pub mod package_manager;
pub mod parser;
pub mod runtime;
pub mod semantic;
pub mod studio;
pub mod tooling;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
