use crate::ast::{BinaryOp, Expr, Program};
use wasm_encoder::{
    CodeSection, ExportKind, ExportSection, Function, FunctionSection, Instruction, Module,
    TypeSection, ValType,
};

#[derive(Debug)]
pub struct WasmError {
    pub message: String,
}

pub fn build(program: &Program) -> Result<Vec<u8>, WasmError> {
    let function = program.items.iter().find_map(|item| match item {
        crate::ast::Item::Function(function) => Some(function),
        _ => None,
    });

    let mut module = Module::new();
    let mut types = TypeSection::new();
    types.ty().function([], [ValType::I64]);
    module.section(&types);

    let mut functions = FunctionSection::new();
    functions.function(0);
    module.section(&functions);

    let mut exports = ExportSection::new();
    exports.export("_start", ExportKind::Func, 0);
    module.section(&exports);

    let mut code = CodeSection::new();
    let mut wasm_function = Function::new([]);
    match function.and_then(|function| function.body.statements.first()) {
        Some(crate::ast::Stmt::Give(expression, _)) => {
            emit_expression(&mut wasm_function, expression)?;
        }
        _ => {
            wasm_function.instruction(&Instruction::I64Const(0));
        }
    }
    wasm_function.instruction(&Instruction::End);
    code.function(&wasm_function);
    module.section(&code);

    Ok(module.finish())
}

fn emit_expression(function: &mut Function, expression: &Expr) -> Result<(), WasmError> {
    match expression {
        Expr::Integer(value, _) => {
            let value = parse_i64(value).ok_or_else(|| WasmError {
                message: format!("Wasm backend cannot encode integer literal '{value}'"),
            })?;
            function.instruction(&Instruction::I64Const(value));
            Ok(())
        }
        Expr::Binary(left, operator, right, _) => {
            emit_expression(function, left)?;
            emit_expression(function, right)?;
            let combined = match operator {
                BinaryOp::Add => Instruction::I64Add,
                BinaryOp::Subtract => Instruction::I64Sub,
                BinaryOp::Multiply => Instruction::I64Mul,
                BinaryOp::Equal => Instruction::I64Eq,
                BinaryOp::Less => Instruction::I64LtS,
                BinaryOp::LessEqual => Instruction::I64LeS,
                BinaryOp::Greater => Instruction::I64GtS,
                BinaryOp::GreaterEqual => Instruction::I64GeS,
                _ => return Err(WasmError {
                    message: "Wasm backend does not support this integer operator".to_string(),
                }),
            };
            function.instruction(&combined);
            Ok(())
        }
        _ => Err(WasmError {
            message: "Wasm backend currently supports only integer literals and integer arithmetic expressions".to_string(),
        }),
    }
}

fn parse_i64(value: &str) -> Option<i64> {
    let normalized = value.replace('_', "");
    if normalized.starts_with("0x") || normalized.starts_with("0X") {
        i64::from_str_radix(&normalized[2..], 16).ok()
    } else if normalized.starts_with("0b") || normalized.starts_with("0B") {
        i64::from_str_radix(&normalized[2..], 2).ok()
    } else if normalized.starts_with("0o") || normalized.starts_with("0O") {
        i64::from_str_radix(&normalized[2..], 8).ok()
    } else {
        normalized.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    #[test]
    fn produces_valid_wasm_module_for_integer_expression() {
        let mut lexer = Lexer::new("do answer() -> Int { give 20 + 30 }");
        let tokens = lexer.lex();
        let (program, parse_errors) = Parser::new(tokens).parse();
        assert!(parse_errors.is_empty());
        let bytes = build(&program).expect("Wasm module should build");
        wasmparser::validate(&bytes).expect("Wasm module should validate");
    }
}
