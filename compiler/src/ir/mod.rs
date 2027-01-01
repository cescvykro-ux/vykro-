use crate::ast::{self, BinaryOp, Expr, Item, Stmt, UnaryOp};
use std::collections::{HashMap, HashSet};

/// Name of the synthesized entry function containing global initializers and
/// top-level statements.
pub const ENTRY_FUNCTION: &str = "__vykro_entry";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrType {
    I64,
    F64,
    Bool,
    Text,
    Unit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BasicBlock {
    pub label: String,
    pub instructions: Vec<IrInstruction>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoweringError {
    pub message: String,
}

/// Stack-machine IR over an explicit control-flow graph.
///
/// Operand stack invariants guaranteed by `lower_program` and checked by `verify`:
/// - Every basic block starts with an empty operand stack.
/// - Within a block instructions push and pop typed values.
/// - Every block ends with exactly one terminator (`Return`, `Branch`, or `BranchIf`)
///   and no instructions after it.
/// - `BranchIf(true_label, false_label)` pops one `Bool` condition.
/// - `Return` pops one value matching the function return type for non-`Unit`
///   functions, and pops nothing for `Unit` functions.
/// - `Copy(name)` is an alias for `Load(name)` (pushes a copy of a named local slot).
#[derive(Debug, Clone, PartialEq)]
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
    LessEqual,
    Greater,
    GreaterEqual,
    Negate,
    Pop,
    Call(String, usize),
    Return,
    Show,
    Branch(String),
    BranchIf(String, String),
    Store(String),
    Load(String),
    LoadGlobal(String),
    StoreGlobal(String),
}

impl IrInstruction {
    pub fn is_terminator(&self) -> bool {
        matches!(
            self,
            IrInstruction::Return | IrInstruction::Branch(_) | IrInstruction::BranchIf(_, _)
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrFunction {
    pub name: String,
    pub parameters: Vec<(String, IrType)>,
    pub return_type: IrType,
    pub locals: Vec<(String, IrType)>,
    pub blocks: Vec<BasicBlock>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct IrProgram {
    pub functions: Vec<IrFunction>,
    pub globals: Vec<(String, IrType)>,
    pub target_profile: Option<String>,
}

impl IrFunction {
    pub fn instructions(&self) -> impl Iterator<Item = &IrInstruction> {
        self.blocks
            .iter()
            .flat_map(|block| block.instructions.iter())
    }
}

#[derive(Clone)]
struct FunctionSignature {
    parameters: Vec<IrType>,
    return_type: IrType,
}

pub fn lower_program(program: &ast::Program) -> Result<IrProgram, LoweringError> {
    let mut signatures: HashMap<String, FunctionSignature> = HashMap::new();
    for item in &program.items {
        if let Item::Function(function) = item {
            if function.name.starts_with("__vykro_") {
                return Err(LoweringError {
                    message: format!(
                        "function name '{}' is reserved for internal compiler symbols",
                        function.name
                    ),
                });
            }
            let parameters = function
                .parameters
                .iter()
                .map(|parameter| checked_type(parameter.type_annotation.as_ref()))
                .collect::<Result<Vec<_>, _>>()?;
            let return_type = checked_type(function.return_type.as_ref())?;
            signatures.insert(
                function.name.clone(),
                FunctionSignature {
                    parameters,
                    return_type,
                },
            );
        }
    }

    // Top-level bindings become global slots so functions can read them, matching
    // interpreter lexical scope 0 visibility.
    let mut globals: Vec<(String, IrType)> = Vec::new();
    let mut global_types: HashMap<String, IrType> = HashMap::new();
    for item in &program.items {
        match item {
            Item::Let(binding) | Item::Const(binding) | Item::Mut(binding) => {
                let ty = binding_type(binding, &global_types, &signatures)?;
                if global_types.contains_key(&binding.name) {
                    return Err(LoweringError {
                        message: format!("duplicate global binding '{}'", binding.name),
                    });
                }
                globals.push((binding.name.clone(), ty));
                global_types.insert(binding.name.clone(), ty);
            }
            _ => {}
        }
    }

    let mut functions = Vec::new();
    for item in &program.items {
        if let Item::Function(function) = item {
            functions.push(lower_function(
                function,
                &signatures,
                &global_types,
            )?);
        }
    }

    functions.push(lower_entry_function(program, &signatures, &global_types)?);

    Ok(IrProgram {
        functions,
        globals,
        target_profile: None,
    })
}

fn lower_entry_function(
    program: &ast::Program,
    signatures: &HashMap<String, FunctionSignature>,
    global_types: &HashMap<String, IrType>,
) -> Result<IrFunction, LoweringError> {
    let mut lowerer = FunctionLowerer::new(
        ENTRY_FUNCTION.to_string(),
        Vec::new(),
        IrType::Unit,
        signatures,
        global_types,
    );
    // Initialize globals in source order.
    lowerer.push_scope();
    for item in &program.items {
        match item {
            Item::Let(binding) | Item::Const(binding) | Item::Mut(binding) => {
                if lowerer.terminated {
                    break;
                }
                lowerer.lower_expression(&binding.value)?;
                lowerer.emit(IrInstruction::StoreGlobal(binding.name.clone()));
            }
            _ => {}
        }
    }
    // Then run top-level statements in source order (skipping binding items already
    // initialized into globals above, and declaration items).
    for item in &program.items {
        if lowerer.terminated {
            break;
        }
        if let Item::Statement(statement) = item {
            lowerer.lower_statement(statement)?;
        }
    }
    // If there are no top-level statements and the user defined a zero-argument `main`,
    // invoke it so `do main() { ... }` programs execute naturally from `_start`/`main`.
    let has_top_level_statements = program
        .items
        .iter()
        .any(|item| matches!(item, Item::Statement(_)));
    if !has_top_level_statements
        && let Some((_, sig)) = signatures.get_key_value("main")
        && sig.parameters.is_empty()
    {
        lowerer.emit(IrInstruction::Call("main".to_string(), 0));
        if sig.return_type != IrType::Unit {
            lowerer.emit(IrInstruction::Pop);
        }
    }
    lowerer.pop_scope();
    lowerer.finish()?;
    Ok(lowerer.build())
}

fn lower_function(
    function: &ast::Function,
    signatures: &HashMap<String, FunctionSignature>,
    global_types: &HashMap<String, IrType>,
) -> Result<IrFunction, LoweringError> {
    let parameters: Vec<(String, IrType)> = function
        .parameters
        .iter()
        .map(|parameter| {
            Ok((
                parameter.name.clone(),
                checked_type(parameter.type_annotation.as_ref())?,
            ))
        })
        .collect::<Result<Vec<_>, LoweringError>>()?;
    let return_type = checked_type(function.return_type.as_ref())?;
    let mut lowerer = FunctionLowerer::new(
        function.name.clone(),
        parameters,
        return_type,
        signatures,
        global_types,
    );
    lowerer.lower_block(&function.body)?;
    lowerer.finish()?;
    Ok(lowerer.build())
}

struct FunctionLowerer {
    name: String,
    parameters: Vec<(String, IrType)>,
    return_type: IrType,
    signatures: HashMap<String, FunctionSignature>,
    global_types: HashMap<String, IrType>,
    scopes: Vec<HashMap<String, (String, IrType)>>,
    local_types: HashMap<String, IrType>,
    locals: Vec<(String, IrType)>,
    blocks: Vec<BasicBlock>,
    current: String,
    terminated: bool,
    counter: usize,
}

impl FunctionLowerer {
    fn new(
        name: String,
        parameters: Vec<(String, IrType)>,
        return_type: IrType,
        signatures: &HashMap<String, FunctionSignature>,
        global_types: &HashMap<String, IrType>,
    ) -> Self {
        let mut scopes = vec![HashMap::new()];
        for (param_name, ty) in &parameters {
            scopes[0].insert(param_name.clone(), (param_name.clone(), *ty));
        }
        Self {
            name,
            parameters,
            return_type,
            signatures: signatures.clone(),
            global_types: global_types.clone(),
            scopes,
            local_types: HashMap::new(),
            locals: Vec::new(),
            blocks: vec![BasicBlock {
                label: "entry".to_string(),
                instructions: Vec::new(),
            }],
            current: "entry".to_string(),
            terminated: false,
            counter: 0,
        }
    }

    fn fresh_label(&mut self, prefix: &str) -> String {
        self.counter += 1;
        format!("{prefix}_{}", self.counter)
    }

    fn fresh_local(&mut self, base: &str, ty: IrType) -> String {
        self.counter += 1;
        let slot = format!("{base}__{counter}", counter = self.counter);
        self.locals.push((slot.clone(), ty));
        self.local_types.insert(slot.clone(), ty);
        slot
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn lookup_local(&self, name: &str) -> Option<(String, IrType)> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
            .cloned()
    }

    fn define_local(&mut self, name: &str, ty: IrType) -> String {
        if self.local_types.contains_key(name) {
            let slot = self.fresh_local(name, ty);
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(name.to_string(), (slot.clone(), ty));
            }
            slot
        } else {
            self.locals.push((name.to_string(), ty));
            self.local_types.insert(name.to_string(), ty);
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(name.to_string(), (name.to_string(), ty));
            }
            name.to_string()
        }
    }

    fn emit(&mut self, instruction: IrInstruction) {
        if self.terminated {
            return;
        }
        let is_terminator = instruction.is_terminator();
        if let Some(block) = self.blocks.iter_mut().find(|b| b.label == self.current) {
            block.instructions.push(instruction);
        }
        if is_terminator {
            self.terminated = true;
        }
    }

    fn start_block(&mut self, label: String) {
        self.blocks.push(BasicBlock {
            label: label.clone(),
            instructions: Vec::new(),
        });
        self.current = label;
        self.terminated = false;
    }

    fn lower_block(&mut self, block: &ast::Block) -> Result<(), LoweringError> {
        self.push_scope();
        for statement in &block.statements {
            if self.terminated {
                break;
            }
            self.lower_statement(statement)?;
        }
        self.pop_scope();
        Ok(())
    }

    fn lower_statement(&mut self, statement: &Stmt) -> Result<(), LoweringError> {
        match statement {
            Stmt::Let(binding) | Stmt::Const(binding) | Stmt::Mut(binding) => {
                self.lower_expression(&binding.value)?;
                let ty = binding_type(binding, &self.global_types, &self.signatures)?;
                let slot = self.define_local(&binding.name, ty);
                self.emit(IrInstruction::Store(slot));
            }
            Stmt::Assignment(name, expression, _) => {
                self.lower_expression(expression)?;
                if let Some((slot, _)) = self.lookup_local(name) {
                    self.emit(IrInstruction::Store(slot));
                } else if self.global_types.contains_key(name) {
                    self.emit(IrInstruction::StoreGlobal(name.clone()));
                } else {
                    return Err(LoweringError {
                        message: format!("assignment to unknown binding '{name}'"),
                    });
                }
            }
            Stmt::Expression(expression) => {
                let ty = self.lower_expression(expression)?;
                if ty != IrType::Unit {
                    self.emit(IrInstruction::Pop);
                }
            }
            Stmt::Show(expression, _) => {
                self.lower_expression(expression)?;
                self.emit(IrInstruction::Show);
            }
            Stmt::Give(expression, _) => {
                let ty = self.lower_expression(expression)?;
                if self.return_type == IrType::Unit {
                    if ty != IrType::Unit {
                        self.emit(IrInstruction::Pop);
                    }
                } else if ty == IrType::Unit {
                    return Err(LoweringError {
                        message: format!(
                            "function '{}' must return a value with 'give'",
                            self.name
                        ),
                    });
                }
                self.emit(IrInstruction::Return);
            }
            Stmt::When(when, _) => {
                self.lower_expression(&when.condition)?;
                let then_label = self.fresh_label("when_then");
                let join_label = self.fresh_label("when_join");
                let else_label = when
                    .otherwise
                    .as_ref()
                    .map(|_| self.fresh_label("when_else"));
                let false_target = else_label.clone().unwrap_or_else(|| join_label.clone());
                self.emit(IrInstruction::BranchIf(then_label.clone(), false_target));

                self.start_block(then_label);
                self.lower_block(&when.then_block)?;
                let then_reaches_join = !self.terminated;
                if then_reaches_join {
                    self.emit(IrInstruction::Branch(join_label.clone()));
                }

                let else_reaches_join = if let (Some(else_block), Some(label)) =
                    (&when.otherwise, else_label)
                {
                    self.start_block(label);
                    self.lower_block(else_block)?;
                    let reaches = !self.terminated;
                    if reaches {
                        self.emit(IrInstruction::Branch(join_label.clone()));
                    }
                    reaches
                } else {
                    true
                };

                if then_reaches_join || else_reaches_join {
                    self.start_block(join_label);
                }
            }
            Stmt::Repeat(repeat) => {
                let count_ty = self.lower_expression(&repeat.count)?;
                if count_ty != IrType::I64 {
                    return Err(LoweringError {
                        message: "repeat count must lower to Int".to_string(),
                    });
                }
                let counter_slot = self.fresh_local("__repeat_counter", IrType::I64);
                self.emit(IrInstruction::Store(counter_slot.clone()));

                let header_label = self.fresh_label("repeat_header");
                let body_label = self.fresh_label("repeat_body");
                let end_label = self.fresh_label("repeat_end");
                self.emit(IrInstruction::Branch(header_label.clone()));

                self.start_block(header_label.clone());
                self.emit(IrInstruction::Load(counter_slot.clone()));
                self.emit(IrInstruction::ConstI64(0));
                self.emit(IrInstruction::Greater);
                self.emit(IrInstruction::BranchIf(
                    body_label.clone(),
                    end_label.clone(),
                ));

                self.start_block(body_label);
                self.lower_block(&repeat.body)?;
                if !self.terminated {
                    self.emit(IrInstruction::Load(counter_slot.clone()));
                    self.emit(IrInstruction::ConstI64(1));
                    self.emit(IrInstruction::Subtract);
                    self.emit(IrInstruction::Store(counter_slot));
                    self.emit(IrInstruction::Branch(header_label));
                }

                self.start_block(end_label);
            }
        }
        Ok(())
    }

    fn lower_expression(&mut self, expression: &Expr) -> Result<IrType, LoweringError> {
        match expression {
            Expr::Integer(value, _) => {
                let value = parse_i64(value).ok_or_else(|| LoweringError {
                    message: format!("integer literal '{value}' is outside signed 64-bit range"),
                })?;
                self.emit(IrInstruction::ConstI64(value));
                Ok(IrType::I64)
            }
            Expr::Float(value, _) => {
                let value = value
                    .replace('_', "")
                    .parse::<f64>()
                    .map_err(|error| LoweringError {
                        message: format!("invalid float literal '{value}': {error}"),
                    })?;
                self.emit(IrInstruction::ConstF64(value.to_bits()));
                Ok(IrType::F64)
            }
            Expr::Text(value, _) => {
                self.emit(IrInstruction::ConstText(value.clone()));
                Ok(IrType::Text)
            }
            Expr::Bool(value, _) => {
                self.emit(IrInstruction::ConstBool(*value));
                Ok(IrType::Bool)
            }
            Expr::Identifier(name, _) => {
                if let Some((slot, ty)) = self.lookup_local(name) {
                    self.emit(IrInstruction::Load(slot));
                    Ok(ty)
                } else if let Some(ty) = self.global_types.get(name).copied() {
                    self.emit(IrInstruction::LoadGlobal(name.clone()));
                    Ok(ty)
                } else {
                    Err(LoweringError {
                        message: format!("unknown binding '{name}' in IR lowering"),
                    })
                }
            }
            Expr::Unary(UnaryOp::Negate, inner, _) => {
                let inner_ty = self.lower_expression(inner)?;
                if inner_ty != IrType::I64 && inner_ty != IrType::F64 {
                    return Err(LoweringError {
                        message: "unary '-' requires numeric operand in IR".to_string(),
                    });
                }
                self.emit(IrInstruction::Negate);
                Ok(inner_ty)
            }
            Expr::Unary(UnaryOp::Not, inner, _) => {
                self.lower_expression(inner)?;
                self.emit(IrInstruction::LogicalNot);
                Ok(IrType::Bool)
            }
            Expr::Binary(left, operator, right, _) => {
                let left_ty = self.lower_expression(left)?;
                let right_ty = self.lower_expression(right)?;
                let is_comparison = matches!(
                    operator,
                    BinaryOp::Equal
                        | BinaryOp::NotEqual
                        | BinaryOp::Less
                        | BinaryOp::LessEqual
                        | BinaryOp::Greater
                        | BinaryOp::GreaterEqual
                );
                let instruction = match operator {
                    BinaryOp::Add => IrInstruction::Add,
                    BinaryOp::Subtract => IrInstruction::Subtract,
                    BinaryOp::Multiply => IrInstruction::Multiply,
                    BinaryOp::Divide => IrInstruction::Divide,
                    BinaryOp::Remainder => IrInstruction::Remainder,
                    BinaryOp::Equal => IrInstruction::Equal,
                    BinaryOp::NotEqual => IrInstruction::NotEqual,
                    BinaryOp::Less => IrInstruction::Less,
                    BinaryOp::LessEqual => IrInstruction::LessEqual,
                    BinaryOp::Greater => IrInstruction::Greater,
                    BinaryOp::GreaterEqual => IrInstruction::GreaterEqual,
                };
                if left_ty != right_ty && !(left_ty == IrType::Bool && right_ty == IrType::I64) {
                    return Err(LoweringError {
                        message: format!(
                            "binary operator requires matching operand types ({left_ty:?} vs {right_ty:?})"
                        ),
                    });
                }
                self.emit(instruction);
                Ok(if is_comparison { IrType::Bool } else { left_ty })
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
                    self.lower_expression(argument)?;
                }
                if name == "assert" {
                    if !(1..=2).contains(&arguments.len()) {
                        return Err(LoweringError {
                            message: "'assert' expects 1 or 2 arguments".to_string(),
                        });
                    }
                    self.emit(IrInstruction::Call(name, arguments.len()));
                    return Ok(IrType::Unit);
                }
                let Some((param_count, return_type)) = self
                    .signatures
                    .get(&name)
                    .map(|sig| (sig.parameters.len(), sig.return_type))
                else {
                    return Err(LoweringError {
                        message: format!("call to unknown function '{name}' in IR lowering"),
                    });
                };
                if param_count != arguments.len() {
                    return Err(LoweringError {
                        message: format!(
                            "function '{name}' expects {param_count} arguments, found {}",
                            arguments.len()
                        ),
                    });
                }
                self.emit(IrInstruction::Call(name, arguments.len()));
                Ok(return_type)
            }
            Expr::Group(inner, _) => self.lower_expression(inner),
            Expr::Member(_, _, _) => Err(LoweringError {
                message: "member access is not implemented in the typed IR".to_string(),
            }),
            Expr::Await(_, _) => Err(LoweringError {
                message: "await is not implemented in the typed IR".to_string(),
            }),
        }
    }

    fn finish(&mut self) -> Result<(), LoweringError> {
        for block in &mut self.blocks {
            if !block
                .instructions
                .last()
                .is_some_and(IrInstruction::is_terminator)
            {
                if self.return_type != IrType::Unit && block.label == self.current {
                    return Err(LoweringError {
                        message: format!(
                            "function '{}' does not return a value on all control-flow paths",
                            self.name
                        ),
                    });
                }
                if self.return_type == IrType::Unit {
                    block.instructions.push(IrInstruction::Return);
                } else {
                    return Err(LoweringError {
                        message: format!(
                            "block '{}' in function '{}' does not terminate",
                            block.label, self.name
                        ),
                    });
                }
            }
        }
        Ok(())
    }

    fn build(self) -> IrFunction {
        IrFunction {
            name: self.name,
            parameters: self.parameters,
            return_type: self.return_type,
            locals: self.locals,
            blocks: self.blocks,
        }
    }
}

fn checked_type(type_expression: Option<&ast::TypeExpr>) -> Result<IrType, LoweringError> {
    match type_expression.map(|type_expr| type_expr.name.as_str()) {
        None | Some("Void") => Ok(IrType::Unit),
        Some("Int" | "UInt") => Ok(IrType::I64),
        Some("Float") => Ok(IrType::F64),
        Some("Bool") => Ok(IrType::Bool),
        Some("Text") => Ok(IrType::Text),
        Some(other) => Err(LoweringError {
            message: format!("type '{other}' is not supported by the native/Wasm typed IR backend"),
        }),
    }
}

fn binding_type(
    binding: &ast::LetBinding,
    globals: &HashMap<String, IrType>,
    signatures: &HashMap<String, FunctionSignature>,
) -> Result<IrType, LoweringError> {
    if let Some(annotation) = &binding.type_annotation {
        return checked_type(Some(annotation));
    }
    infer_expr_type(&binding.value, globals, signatures)
}

fn infer_expr_type(
    expression: &Expr,
    globals: &HashMap<String, IrType>,
    signatures: &HashMap<String, FunctionSignature>,
) -> Result<IrType, LoweringError> {
    match expression {
        Expr::Integer(_, _) => Ok(IrType::I64),
        Expr::Float(_, _) => Ok(IrType::F64),
        Expr::Text(_, _) => Ok(IrType::Text),
        Expr::Bool(_, _) => Ok(IrType::Bool),
        Expr::Identifier(name, _) => globals.get(name).copied().ok_or_else(|| LoweringError {
            message: format!("cannot infer type of local '{name}' without type annotation"),
        }),
        Expr::Unary(UnaryOp::Negate, inner, _) => infer_expr_type(inner, globals, signatures),
        Expr::Unary(UnaryOp::Not, _, _) => Ok(IrType::Bool),
        Expr::Binary(_, operator, left_or_right, _) => {
            if matches!(
                operator,
                BinaryOp::Equal
                    | BinaryOp::NotEqual
                    | BinaryOp::Less
                    | BinaryOp::LessEqual
                    | BinaryOp::Greater
                    | BinaryOp::GreaterEqual
            ) {
                Ok(IrType::Bool)
            } else {
                infer_expr_type(left_or_right, globals, signatures)
            }
        }
        Expr::Group(inner, _) => infer_expr_type(inner, globals, signatures),
        Expr::Call(function, _, _) => {
            if let Expr::Identifier(name, _) = function.as_ref() {
                if name == "assert" {
                    return Ok(IrType::Unit);
                }
                if let Some(sig) = signatures.get(name) {
                    return Ok(sig.return_type);
                }
            }
            Err(LoweringError {
                message: "cannot infer return type of call expression".to_string(),
            })
        }
        Expr::Member(_, _, _) | Expr::Await(_, _) => Err(LoweringError {
            message: "expression is not supported by the typed IR backend".to_string(),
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

/// Verifies CFG structure, label uniqueness and targets, local/global slot
/// declarations, call arity, stack depth/type safety, and return typing.
pub fn verify(program: &IrProgram) -> Result<(), String> {
    let mut signatures: HashMap<&str, (Vec<IrType>, IrType)> = HashMap::new();
    for function in &program.functions {
        if signatures
            .insert(
                function.name.as_str(),
                (
                    function
                        .parameters
                        .iter()
                        .map(|(_, ty)| *ty)
                        .collect(),
                    function.return_type,
                ),
            )
            .is_some()
        {
            return Err(format!("duplicate IR function '{}'", function.name));
        }
    }
    let global_types: HashMap<&str, IrType> = program
        .globals
        .iter()
        .map(|(name, ty)| (name.as_str(), *ty))
        .collect();

    for function in &program.functions {
        if function.blocks.is_empty() {
            return Err(format!("function '{}' has no basic blocks", function.name));
        }
        let mut labels = HashSet::new();
        for block in &function.blocks {
            if block.label.is_empty() {
                return Err(format!(
                    "function '{}' has an empty block label",
                    function.name
                ));
            }
            if !labels.insert(block.label.as_str()) {
                return Err(format!(
                    "function '{}' has duplicate block label '{}'",
                    function.name, block.label
                ));
            }
        }

        let mut local_types: HashMap<&str, IrType> = HashMap::new();
        for (name, ty) in function
            .parameters
            .iter()
            .chain(function.locals.iter())
        {
            if local_types.insert(name.as_str(), *ty).is_some() {
                return Err(format!(
                    "function '{}' declares duplicate local slot '{name}'",
                    function.name
                ));
            }
        }

        let label_to_index: HashMap<&str, usize> = function
            .blocks
            .iter()
            .enumerate()
            .map(|(idx, block)| (block.label.as_str(), idx))
            .collect();

        // Simulate stack types per block; every block must have an empty entry stack.
        for (block_idx, block) in function.blocks.iter().enumerate() {
            let mut stack: Vec<IrType> = Vec::new();
            if block.instructions.is_empty() {
                return Err(format!(
                    "function '{}' block '{}' is empty",
                    function.name, block.label
                ));
            }
            for (inst_idx, instruction) in block.instructions.iter().enumerate() {
                if inst_idx + 1 < block.instructions.len() && instruction.is_terminator() {
                    return Err(format!(
                        "function '{}' block '{}' has instructions after a terminator",
                        function.name, block.label
                    ));
                }
                match instruction {
                    IrInstruction::ConstI64(_) => stack.push(IrType::I64),
                    IrInstruction::ConstF64(_) => stack.push(IrType::F64),
                    IrInstruction::ConstBool(_) => stack.push(IrType::Bool),
                    IrInstruction::ConstText(_) => stack.push(IrType::Text),
                    IrInstruction::Load(name) | IrInstruction::Copy(name) => {
                        let ty = local_types.get(name.as_str()).copied().ok_or_else(|| {
                            format!(
                                "function '{}' block '{}' loads undeclared local '{name}'",
                                function.name, block.label
                            )
                        })?;
                        stack.push(ty);
                    }
                    IrInstruction::Store(name) => {
                        let expected = local_types.get(name.as_str()).copied().ok_or_else(|| {
                            format!(
                                "function '{}' block '{}' stores to undeclared local '{name}'",
                                function.name, block.label
                            )
                        })?;
                        let found = pop_stack(&mut stack, function, block, "Store")?;
                        if found != expected {
                            return Err(stack_type_error(function, block, "Store", expected, found));
                        }
                    }
                    IrInstruction::LoadGlobal(name) => {
                        let ty = global_types.get(name.as_str()).copied().ok_or_else(|| {
                            format!(
                                "function '{}' loads undeclared global '{name}'",
                                function.name
                            )
                        })?;
                        stack.push(ty);
                    }
                    IrInstruction::StoreGlobal(name) => {
                        let expected = global_types.get(name.as_str()).copied().ok_or_else(|| {
                            format!(
                                "function '{}' stores to undeclared global '{name}'",
                                function.name
                            )
                        })?;
                        let found = pop_stack(&mut stack, function, block, "StoreGlobal")?;
                        if found != expected {
                            return Err(stack_type_error(
                                function,
                                block,
                                "StoreGlobal",
                                expected,
                                found,
                            ));
                        }
                    }
                    IrInstruction::Pop => {
                        pop_stack(&mut stack, function, block, "Pop")?;
                    }
                    IrInstruction::Add
                    | IrInstruction::Subtract
                    | IrInstruction::Multiply
                    | IrInstruction::Divide
                    | IrInstruction::Remainder => {
                        let right = pop_stack(&mut stack, function, block, "binary arithmetic")?;
                        let left = pop_stack(&mut stack, function, block, "binary arithmetic")?;
                        if left != right || (left != IrType::I64 && left != IrType::F64) {
                            return Err(format!(
                                "function '{}' block '{}': arithmetic operands must both be Int or both be Float, found {left:?} and {right:?}",
                                function.name, block.label
                            ));
                        }
                        stack.push(left);
                    }
                    IrInstruction::Equal
                    | IrInstruction::NotEqual
                    | IrInstruction::Less
                    | IrInstruction::LessEqual
                    | IrInstruction::Greater
                    | IrInstruction::GreaterEqual => {
                        let right = pop_stack(&mut stack, function, block, "comparison")?;
                        let left = pop_stack(&mut stack, function, block, "comparison")?;
                        if left != right || left == IrType::Unit {
                            return Err(format!(
                                "function '{}' block '{}': comparison operands must have equal non-Unit types, found {left:?} and {right:?}",
                                function.name, block.label
                            ));
                        }
                        stack.push(IrType::Bool);
                    }
                    IrInstruction::LogicalNot => {
                        let found = pop_stack(&mut stack, function, block, "LogicalNot")?;
                        if found != IrType::Bool {
                            return Err(stack_type_error(
                                function,
                                block,
                                "LogicalNot",
                                IrType::Bool,
                                found,
                            ));
                        }
                        stack.push(IrType::Bool);
                    }
                    IrInstruction::Negate => {
                        let found = pop_stack(&mut stack, function, block, "Negate")?;
                        if found != IrType::I64 && found != IrType::F64 {
                            return Err(format!(
                                "function '{}' block '{}': Negate requires numeric operand, found {found:?}",
                                function.name, block.label
                            ));
                        }
                        stack.push(found);
                    }
                    IrInstruction::Show => {
                        pop_stack(&mut stack, function, block, "Show")?;
                    }
                    IrInstruction::Call(name, arg_count) => {
                        if name == "assert" {
                            if !(*arg_count == 1 || *arg_count == 2) {
                                return Err(format!(
                                    "function '{}' 'assert' expects 1 or 2 arguments, found {arg_count}",
                                    function.name
                                ));
                            }
                            for arg_index in (0..*arg_count).rev() {
                                let found = pop_stack(&mut stack, function, block, "assert")?;
                                let expected = if arg_index == 0 {
                                    IrType::Bool
                                } else {
                                    IrType::Text
                                };
                                if found != expected {
                                    return Err(stack_type_error(
                                        function,
                                        block,
                                        "assert",
                                        expected,
                                        found,
                                    ));
                                }
                            }
                        } else {
                            let Some((param_types, return_type)) =
                                signatures.get(name.as_str())
                            else {
                                return Err(format!(
                                    "function '{}' calls unknown IR function '{name}'",
                                    function.name
                                ));
                            };
                            if param_types.len() != *arg_count {
                                return Err(format!(
                                    "function '{}' calls '{name}' with {arg_count} arguments, expected {}",
                                    function.name,
                                    param_types.len()
                                ));
                            }
                            for expected in param_types.iter().rev() {
                                let found = pop_stack(&mut stack, function, block, "Call")?;
                                if found != *expected {
                                    return Err(stack_type_error(
                                        function,
                                        block,
                                        "Call argument",
                                        *expected,
                                        found,
                                    ));
                                }
                            }
                            if *return_type != IrType::Unit {
                                stack.push(*return_type);
                            }
                        }
                    }
                    IrInstruction::Return => {
                        if function.return_type != IrType::Unit {
                            let found = pop_stack(&mut stack, function, block, "Return")?;
                            if found != function.return_type {
                                return Err(stack_type_error(
                                    function,
                                    block,
                                    "Return",
                                    function.return_type,
                                    found,
                                ));
                            }
                        }
                        if !stack.is_empty() {
                            return Err(format!(
                                "function '{}' block '{}': Return leaves {} extra operand(s) on stack",
                                function.name,
                                block.label,
                                stack.len()
                            ));
                        }
                    }
                    IrInstruction::Branch(target) => {
                        if !label_to_index.contains_key(target.as_str()) {
                            return Err(format!(
                                "function '{}' block '{}' branches to unknown label '{target}'",
                                function.name, block.label
                            ));
                        }
                        if !stack.is_empty() {
                            return Err(format!(
                                "function '{}' block '{}': Branch requires empty operand stack (found {} value(s))",
                                function.name,
                                block.label,
                                stack.len()
                            ));
                        }
                    }
                    IrInstruction::BranchIf(true_target, false_target) => {
                        if !label_to_index.contains_key(true_target.as_str())
                            || !label_to_index.contains_key(false_target.as_str())
                        {
                            return Err(format!(
                                "function '{}' block '{}' branches to unknown label ('{true_target}' or '{false_target}')",
                                function.name, block.label
                            ));
                        }
                        let cond = pop_stack(&mut stack, function, block, "BranchIf")?;
                        if cond != IrType::Bool {
                            return Err(stack_type_error(
                                function,
                                block,
                                "BranchIf",
                                IrType::Bool,
                                cond,
                            ));
                        }
                        if !stack.is_empty() {
                            return Err(format!(
                                "function '{}' block '{}': BranchIf requires empty operand stack after condition",
                                function.name, block.label
                            ));
                        }
                    }
                }
            }
            if !block
                .instructions
                .last()
                .is_some_and(IrInstruction::is_terminator)
            {
                return Err(format!(
                    "function '{}' block '{}' does not end with a terminator",
                    function.name, block.label
                ));
            }
            if block_idx == 0 && block.label.is_empty() {
                return Err(format!("function '{}' entry block has no label", function.name));
            }
        }
    }
    Ok(())
}

fn pop_stack(
    stack: &mut Vec<IrType>,
    function: &IrFunction,
    block: &BasicBlock,
    context: &str,
) -> Result<IrType, String> {
    stack.pop().ok_or_else(|| {
        format!(
            "function '{}' block '{}': stack underflow in {context}",
            function.name, block.label
        )
    })
}

fn stack_type_error(
    function: &IrFunction,
    block: &BasicBlock,
    context: &str,
    expected: IrType,
    found: IrType,
) -> String {
    format!(
        "function '{}' block '{}': {context} expected {expected:?}, found {found:?}",
        function.name, block.label
    )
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
                IrInstruction::Add => left.checked_add(*right).map(IrInstruction::ConstI64),
                IrInstruction::Subtract => {
                    left.checked_sub(*right).map(IrInstruction::ConstI64)
                }
                IrInstruction::Multiply => {
                    left.checked_mul(*right).map(IrInstruction::ConstI64)
                }
                IrInstruction::Divide if *right != 0 => {
                    left.checked_div(*right).map(IrInstruction::ConstI64)
                }
                IrInstruction::Remainder if *right != 0 => {
                    left.checked_rem(*right).map(IrInstruction::ConstI64)
                }
                IrInstruction::Equal => Some(IrInstruction::ConstBool(left == right)),
                IrInstruction::NotEqual => Some(IrInstruction::ConstBool(left != right)),
                IrInstruction::Less => Some(IrInstruction::ConstBool(left < right)),
                IrInstruction::LessEqual => Some(IrInstruction::ConstBool(left <= right)),
                IrInstruction::Greater => Some(IrInstruction::ConstBool(left > right)),
                IrInstruction::GreaterEqual => Some(IrInstruction::ConstBool(left >= right)),
                _ => None,
            };
            if let Some(folded) = folded {
                instructions.push(folded);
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

    fn ir_function(name: &str, return_type: IrType, instructions: Vec<IrInstruction>) -> IrFunction {
        IrFunction {
            name: name.to_string(),
            parameters: vec![("a".to_string(), IrType::I64), ("b".to_string(), IrType::I64)],
            return_type,
            locals: Vec::new(),
            blocks: vec![BasicBlock {
                label: "entry".to_string(),
                instructions,
            }],
        }
    }

    #[test]
    fn verifies_returning_function() {
        let program = IrProgram {
            functions: vec![ir_function(
                "add",
                IrType::I64,
                vec![
                    IrInstruction::Copy("a".to_string()),
                    IrInstruction::Copy("b".to_string()),
                    IrInstruction::Add,
                    IrInstruction::Return,
                ],
            )],
            globals: Vec::new(),
            target_profile: None,
        };
        assert!(verify(&program).is_ok());
    }

    #[test]
    fn rejects_missing_return() {
        let mut function = ir_function("broken", IrType::I64, vec![IrInstruction::ConstI64(1)]);
        function.parameters.clear();
        let program = IrProgram {
            functions: vec![function],
            globals: Vec::new(),
            target_profile: None,
        };
        assert!(verify(&program).is_err());
    }

    #[test]
    fn rejects_bad_branch_target_and_stack_leak() {
        let mut function = ir_function(
            "bad_branch",
            IrType::Unit,
            vec![IrInstruction::Branch("missing".to_string())],
        );
        function.parameters.clear();
        let program = IrProgram {
            functions: vec![function],
            globals: Vec::new(),
            target_profile: None,
        };
        assert!(verify(&program).is_err());

        let leak = IrProgram {
            functions: vec![ir_function(
                "leak",
                IrType::Unit,
                vec![
                    IrInstruction::ConstI64(1),
                    IrInstruction::Branch("entry".to_string()),
                ],
            )],
            globals: Vec::new(),
            target_profile: None,
        };
        assert!(verify(&leak).is_err());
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
        assert!(ir.functions[0].instructions().any(
            |instruction| matches!(instruction, IrInstruction::ConstI64(50))
        ));
    }

    #[test]
    fn lowers_branch_loop_and_comparisons_to_real_cfg() {
        let source = "mut total := 0\nrepeat 4 times { total = total + 2 }\nwhen total >= 8 { show total } otherwise { show 0 }";
        let mut lexer = crate::lexer::Lexer::new(source);
        let tokens = lexer.lex();
        let (program, errors) = crate::parser::Parser::new(tokens).parse();
        assert!(errors.is_empty(), "{errors:?}");
        let ir = lower_program(&program).expect("lowering succeeds");
        verify(&ir).expect("CFG verifies");
        let entry = ir
            .functions
            .iter()
            .find(|f| f.name == ENTRY_FUNCTION)
            .expect("entry function exists");
        assert!(entry.blocks.len() >= 5, "expected multi-block CFG: {entry:#?}");
        assert!(entry.instructions().any(|i| matches!(i, IrInstruction::GreaterEqual)));
        assert!(!entry.instructions().any(|i| matches!(i, IrInstruction::LessEqual)));
        assert!(entry.instructions().any(|i| matches!(i, IrInstruction::Subtract)));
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
