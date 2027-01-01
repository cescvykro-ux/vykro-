#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrType {
    I64,
    F64,
    Bool,
    Text,
    Unit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicBlock {
    pub label: String,
    pub instructions: Vec<IrInstruction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoweringError {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrInstruction {
    ConstI64(i64),
    ConstF64(u64),
    ConstBool(bool),
    ConstText(String),
    Copy(String),
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    LogicalNot,
    Less,
    Greater,
    Call(String, usize),
    Return,
    Show,
    Branch(String),
    BranchIf(String, String),
    Store(String),
    Load(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrFunction {
    pub name: String,
    pub parameters: Vec<(String, IrType)>,
    pub return_type: IrType,
    pub blocks: Vec<BasicBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrProgram {
    pub functions: Vec<IrFunction>,
    pub target_profile: Option<String>,
}

impl IrFunction {
    pub fn instructions(&self) -> impl Iterator<Item = &IrInstruction> {
        self.blocks
            .iter()
            .flat_map(|block| block.instructions.iter())
    }
}

pub fn lower_program(program: &crate::ast::Program) -> Result<IrProgram, LoweringError> {
    let mut functions = Vec::new();
    for item in &program.items {
        if let crate::ast::Item::Function(function) = item {
            functions.push(lower_function(function)?);
        }
    }
    Ok(IrProgram {
        functions,
        target_profile: None,
    })
}

fn lower_function(function: &crate::ast::Function) -> Result<IrFunction, LoweringError> {
    let parameters = function
        .parameters
        .iter()
        .map(|parameter| {
            (
                parameter.name.clone(),
                lower_type(parameter.type_annotation.as_ref()),
            )
        })
        .collect();
    let return_type = lower_type(function.return_type.as_ref());
    let mut instructions = Vec::new();
    for statement in &function.body.statements {
        lower_statement(statement, &mut instructions)?;
    }
    if return_type == IrType::Unit
        || instructions
            .last()
            .is_some_and(|instruction| matches!(instruction, IrInstruction::Return))
    {
    } else {
        instructions.push(IrInstruction::Return);
    }
    Ok(IrFunction {
        name: function.name.clone(),
        parameters,
        return_type,
        blocks: vec![BasicBlock {
            label: "entry".to_string(),
            instructions,
        }],
    })
}

fn lower_statement(
    statement: &crate::ast::Stmt,
    instructions: &mut Vec<IrInstruction>,
) -> Result<(), LoweringError> {
    use crate::ast::Stmt;
    match statement {
        Stmt::Let(binding) | Stmt::Const(binding) => {
            lower_expression(&binding.value, instructions)?;
            instructions.push(IrInstruction::Store(binding.name.clone()));
        }
        Stmt::Mut(binding) => {
            lower_expression(&binding.value, instructions)?;
            instructions.push(IrInstruction::Store(binding.name.clone()));
        }
        Stmt::Assignment(name, expression, _) => {
            lower_expression(expression, instructions)?;
            instructions.push(IrInstruction::Store(name.clone()));
        }
        Stmt::Expression(expression) => lower_expression(expression, instructions)?,
        Stmt::Show(expression, _) => {
            lower_expression(expression, instructions)?;
            instructions.push(IrInstruction::Show);
        }
        Stmt::Give(expression, _) => {
            lower_expression(expression, instructions)?;
            instructions.push(IrInstruction::Return);
        }
        Stmt::When(when, _) => {
            lower_expression(&when.condition, instructions)?;
            instructions.push(IrInstruction::BranchIf(
                "then".to_string(),
                "otherwise".to_string(),
            ));
            for statement in &when.then_block.statements {
                lower_statement(statement, instructions)?;
            }
            instructions.push(IrInstruction::Branch("join".to_string()));
            if let Some(otherwise) = &when.otherwise {
                for statement in &otherwise.statements {
                    lower_statement(statement, instructions)?;
                }
            }
            instructions.push(IrInstruction::Branch("join".to_string()));
        }
        Stmt::Repeat(repeat) => {
            lower_expression(&repeat.count, instructions)?;
            instructions.push(IrInstruction::BranchIf(
                "loop".to_string(),
                "join".to_string(),
            ));
            for statement in &repeat.body.statements {
                lower_statement(statement, instructions)?;
            }
            instructions.push(IrInstruction::Branch("loop".to_string()));
        }
    }
    Ok(())
}

fn lower_expression(
    expression: &crate::ast::Expr,
    instructions: &mut Vec<IrInstruction>,
) -> Result<(), LoweringError> {
    use crate::ast::Expr;
    match expression {
        Expr::Integer(value, _) => {
            let value = parse_i64(value).ok_or_else(|| LoweringError {
                message: format!("integer literal '{value}' is outside signed 64-bit range"),
            })?;
            instructions.push(IrInstruction::ConstI64(value));
        }
        Expr::Float(value, _) => {
            let value = value
                .replace('_', "")
                .parse::<f64>()
                .map_err(|error| LoweringError {
                    message: format!("invalid float literal '{value}': {error}"),
                })?;
            instructions.push(IrInstruction::ConstF64(value.to_bits()));
        }
        Expr::Text(value, _) => instructions.push(IrInstruction::ConstText(value.clone())),
        Expr::Bool(value, _) => instructions.push(IrInstruction::ConstBool(*value)),
        Expr::Identifier(name, _) => instructions.push(IrInstruction::Load(name.clone())),
        Expr::Unary(crate::ast::UnaryOp::Negate, expression, _) => {
            lower_expression(expression, instructions)?;
            instructions.push(IrInstruction::ConstI64(-1));
            instructions.push(IrInstruction::Multiply);
        }
        Expr::Unary(crate::ast::UnaryOp::Not, expression, _) => {
            lower_expression(expression, instructions)?;
            instructions.push(IrInstruction::LogicalNot);
        }
        Expr::Binary(left, operator, right, _) => {
            lower_expression(left, instructions)?;
            lower_expression(right, instructions)?;
            instructions.push(match operator {
                crate::ast::BinaryOp::Add => IrInstruction::Add,
                crate::ast::BinaryOp::Subtract => IrInstruction::Subtract,
                crate::ast::BinaryOp::Multiply => IrInstruction::Multiply,
                crate::ast::BinaryOp::Divide => IrInstruction::Divide,
                crate::ast::BinaryOp::Remainder => IrInstruction::Remainder,
                crate::ast::BinaryOp::Equal => IrInstruction::Equal,
                crate::ast::BinaryOp::NotEqual => IrInstruction::NotEqual,
                crate::ast::BinaryOp::Less => IrInstruction::Less,
                crate::ast::BinaryOp::LessEqual => IrInstruction::Less,
                crate::ast::BinaryOp::Greater => IrInstruction::Greater,
                crate::ast::BinaryOp::GreaterEqual => IrInstruction::Greater,
            });
        }
        Expr::Call(function, arguments, _) => {
            let name = match function.as_ref() {
                Expr::Identifier(name, _) => name.clone(),
                _ => {
                    return Err(LoweringError {
                        message: "IR lowering currently supports only named calls".to_string(),
                    });
                }
            };
            for argument in arguments {
                lower_expression(argument, instructions)?;
            }
            instructions.push(IrInstruction::Call(name, arguments.len()));
        }
        Expr::Group(expression, _) => lower_expression(expression, instructions)?,
        Expr::Member(_, _, _) => {
            return Err(LoweringError {
                message: "member access is not implemented in the typed IR".to_string(),
            });
        }
        Expr::Await(_, _) => {
            return Err(LoweringError {
                message: "await is not implemented in the typed IR".to_string(),
            });
        }
    }
    Ok(())
}

fn lower_type(type_expression: Option<&crate::ast::TypeExpr>) -> IrType {
    match type_expression.map(|type_expr| type_expr.name.as_str()) {
        Some("Int") => IrType::I64,
        Some("Float") => IrType::F64,
        Some("Bool") => IrType::Bool,
        Some("Text") => IrType::Text,
        _ => IrType::Unit,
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

pub fn verify(program: &IrProgram) -> Result<(), String> {
    for function in &program.functions {
        let mut has_return = false;
        for block in &function.blocks {
            if block.label.is_empty() {
                return Err(format!(
                    "function '{}' has an empty block label",
                    function.name
                ));
            }
            for instruction in &block.instructions {
                if matches!(instruction, IrInstruction::Return) {
                    has_return = true;
                }
            }
        }
        if function.return_type != IrType::Unit && !has_return {
            return Err(format!(
                "function '{}' with return type {:?} has no return instruction",
                function.name, function.return_type
            ));
        }
    }
    Ok(())
}

pub fn optimize(program: &mut IrProgram) {
    for function in &mut program.functions {
        for block in &mut function.blocks {
            fold_constants(block);
        }
    }
}

fn fold_constants(block: &mut BasicBlock) {
    let mut instructions = Vec::with_capacity(block.instructions.len());
    let mut index = 0;
    while index < block.instructions.len() {
        if index + 2 < block.instructions.len()
            && let (IrInstruction::ConstI64(left), IrInstruction::ConstI64(right), instruction) = (
                &block.instructions[index],
                &block.instructions[index + 1],
                &block.instructions[index + 2],
            )
        {
            let folded = match instruction {
                IrInstruction::Add => left.checked_add(*right),
                IrInstruction::Subtract => left.checked_sub(*right),
                IrInstruction::Multiply => left.checked_mul(*right),
                IrInstruction::Divide if *right != 0 => left.checked_div(*right),
                IrInstruction::Remainder if *right != 0 => left.checked_rem(*right),
                _ => None,
            };
            if let Some(folded) = folded {
                instructions.push(IrInstruction::ConstI64(folded));
                index += 3;
                continue;
            }
        }
        instructions.push(block.instructions[index].clone());
        index += 1;
    }
    block.instructions = instructions;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_returning_function() {
        let program = IrProgram {
            functions: vec![IrFunction {
                name: "add".to_string(),
                parameters: vec![
                    ("a".to_string(), IrType::I64),
                    ("b".to_string(), IrType::I64),
                ],
                return_type: IrType::I64,
                blocks: vec![BasicBlock {
                    label: "entry".to_string(),
                    instructions: vec![
                        IrInstruction::Copy("a".to_string()),
                        IrInstruction::Copy("b".to_string()),
                        IrInstruction::Add,
                        IrInstruction::Return,
                    ],
                }],
            }],
            target_profile: None,
        };
        assert!(verify(&program).is_ok());
    }

    #[test]
    fn rejects_missing_return() {
        let program = IrProgram {
            functions: vec![IrFunction {
                name: "broken".to_string(),
                parameters: vec![],
                return_type: IrType::I64,
                blocks: vec![BasicBlock {
                    label: "entry".to_string(),
                    instructions: vec![IrInstruction::ConstI64(1)],
                }],
            }],
            target_profile: None,
        };
        assert!(verify(&program).is_err());
    }

    #[test]
    fn lowers_and_folds_core_expression() {
        let mut lexer = crate::lexer::Lexer::new("do answer() -> Int { give 20 + 30 }");
        let tokens = lexer.lex();
        let (program, parse_errors) = crate::parser::Parser::new(tokens).parse();
        assert!(parse_errors.is_empty());
        let mut ir = lower_program(&program).expect("lowering should succeed");
        verify(&ir).expect("IR should verify");
        optimize(&mut ir);
        assert!(
            ir.functions[0]
                .instructions()
                .any(|instruction| { matches!(instruction, IrInstruction::ConstI64(50)) })
        );
    }

    #[test]
    fn rejects_unsupported_lowering() {
        let mut lexer =
            crate::lexer::Lexer::new("async do work() { give await network.get(\"x\") }");
        let tokens = lexer.lex();
        let (program, parse_errors) = crate::parser::Parser::new(tokens).parse();
        assert!(parse_errors.is_empty());
        assert!(lower_program(&program).is_err());
    }
}
