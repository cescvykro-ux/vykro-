use crate::ast::*;
use crate::lexer::Span;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(String),
    Unit,
    Record(String, HashMap<String, Value>),
    Choice(String, Vec<Value>),
}

impl Value {
    fn from_integer(text: &str) -> Result<Self, RuntimeError> {
        let integer = if text.starts_with("0x") || text.starts_with("0X") {
            i64::from_str_radix(&text[2..].replace('_', ""), 16)
        } else if text.starts_with("0b") || text.starts_with("0B") {
            i64::from_str_radix(&text[2..].replace('_', ""), 2)
        } else if text.starts_with("0o") || text.starts_with("0O") {
            i64::from_str_radix(&text[2..].replace('_', ""), 8)
        } else {
            text.replace('_', "").parse::<i64>()
        };
        integer.map(Value::Int).map_err(|error| {
            RuntimeError::new(
                format!("invalid integer literal '{text}': {error}"),
                Span::zero(),
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeError {
    pub message: String,
    pub span: Span,
}

impl RuntimeError {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }
}

#[derive(Clone)]
struct Binding {
    value: Value,
    mutable: bool,
}

#[derive(Clone)]
struct FunctionValue {
    function: Function,
}

type OutputCallback = Box<dyn FnMut(&str)>;

pub struct Interpreter {
    scopes: Vec<HashMap<String, Binding>>,
    functions: HashMap<String, FunctionValue>,
    records: HashMap<String, Record>,
    choices: HashMap<String, Choice>,
    output: Option<OutputCallback>,
    debugger: Option<std::sync::Arc<crate::debugger::DebugController>>,
    debug_seq: usize,
    call_frames: Vec<DebugCallFrame>,
}

struct DebugCallFrame {
    name: String,
    call_line: u32,
    call_column: u32,
    scope_start: usize,
}

impl Interpreter {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            records: HashMap::new(),
            choices: HashMap::new(),
            output: None,
            debugger: None,
            debug_seq: 0,
            call_frames: Vec::new(),
        }
    }

    /// Redirects `show` output lines to a callback instead of process stdout.
    pub fn with_output(mut self, output: impl FnMut(&str) + 'static) -> Self {
        self.output = Some(Box::new(output));
        self
    }

    /// Attaches a debugger controller that is consulted before every statement.
    pub fn with_debugger(
        mut self,
        controller: std::sync::Arc<crate::debugger::DebugController>,
    ) -> Self {
        self.debugger = Some(controller);
        self
    }

    pub fn run(mut self, program: &Program) -> Result<(), RuntimeError> {
        for item in &program.items {
            if let Item::Function(function) = item {
                self.functions.insert(
                    function.name.clone(),
                    FunctionValue {
                        function: function.clone(),
                    },
                );
            }
            if let Item::Record(record) = item {
                self.records.insert(record.name.clone(), record.clone());
            }
            if let Item::Choice(choice) = item {
                self.choices.insert(choice.name.clone(), choice.clone());
            }
        }
        for item in &program.items {
            match item {
                Item::Let(binding) | Item::Const(binding) => {
                    self.debug_before(binding.span)?;
                    self.run_binding(binding, false)?;
                }
                Item::Mut(binding) => {
                    self.debug_before(binding.span)?;
                    self.run_binding(binding, true)?;
                }
                Item::Function(function) => {
                    self.functions.insert(
                        function.name.clone(),
                        FunctionValue {
                            function: function.clone(),
                        },
                    );
                }
                Item::Record(record) => {
                    self.records.insert(record.name.clone(), record.clone());
                }
                Item::Choice(choice) => {
                    self.choices.insert(choice.name.clone(), choice.clone());
                }
                Item::Use(_) => {}
                Item::Statement(statement) => {
                    self.run_statement(statement)?;
                }
            }
        }
        Ok(())
    }

    fn run_binding(&mut self, binding: &LetBinding, mutable: bool) -> Result<(), RuntimeError> {
        let value = self.eval(&binding.value)?;
        self.define(binding.name.clone(), Binding { value, mutable });
        Ok(())
    }

    fn run_block(&mut self, block: &Block) -> Result<Option<Value>, RuntimeError> {
        self.push_scope();
        let mut returned = None;
        for statement in &block.statements {
            if let Some(value) = self.run_statement(statement)? {
                returned = Some(value);
                break;
            }
        }
        self.pop_scope();
        Ok(returned)
    }

    fn debug_before(&mut self, span: Span) -> Result<(), RuntimeError> {
        if let Some(controller) = self.debugger.clone() {
            let line = span.start_line as u32;
            let column = span.start_column as u32;
            let seq = self.debug_seq;
            let depth = self.call_frames.len();
            let keep_running = controller.before_statement(line, column, depth, seq, || {
                self.snapshot_frames(line, column)
            });
            if !keep_running {
                return Err(RuntimeError::new("debug session terminated", span));
            }
        }
        self.debug_seq = self.debug_seq.wrapping_add(1);
        Ok(())
    }

    fn run_statement(&mut self, statement: &Stmt) -> Result<Option<Value>, RuntimeError> {
        let span = stmt_span(statement);
        self.debug_before(span)?;
        self.run_statement_inner(statement)
    }

    fn snapshot_frames(
        &self,
        current_line: u32,
        current_column: u32,
    ) -> Vec<crate::debugger::FrameSnapshot> {
        use crate::debugger::{FrameSnapshot, VariableSnapshot, format_value, value_type_name};
        let collect_vars = |end: usize| -> Vec<VariableSnapshot> {
            let mut merged: std::collections::BTreeMap<&str, &Value> =
                std::collections::BTreeMap::new();
            for scope in self.scopes.iter().take(end) {
                for (name, binding) in scope {
                    merged.insert(name.as_str(), &binding.value);
                }
            }
            merged
                .into_iter()
                .map(|(name, value)| VariableSnapshot {
                    name: name.to_string(),
                    type_name: value_type_name(value).to_string(),
                    value: format_value(value),
                })
                .collect()
        };
        if self.call_frames.is_empty() {
            return vec![FrameSnapshot {
                name: "<top-level>".to_string(),
                line: current_line,
                column: current_column,
                variables: collect_vars(self.scopes.len()),
            }];
        }
        let mut frames = Vec::new();
        for (idx, frame) in self.call_frames.iter().enumerate().rev() {
            let is_innermost = idx + 1 == self.call_frames.len();
            let (line, column) = if is_innermost {
                (current_line, current_column)
            } else {
                let callee = &self.call_frames[idx + 1];
                (callee.call_line, callee.call_column)
            };
            let var_end = if is_innermost {
                self.scopes.len()
            } else {
                self.call_frames[idx + 1].scope_start
            };
            frames.push(FrameSnapshot {
                name: frame.name.clone(),
                line,
                column,
                variables: collect_vars(var_end),
            });
        }
        frames
    }

    fn run_statement_inner(&mut self, statement: &Stmt) -> Result<Option<Value>, RuntimeError> {
        match statement {
            Stmt::Let(binding) => {
                self.run_binding(binding, false)?;
                Ok(None)
            }
            Stmt::Const(binding) => {
                self.run_binding(binding, false)?;
                Ok(None)
            }
            Stmt::Mut(binding) => {
                self.run_binding(binding, true)?;
                Ok(None)
            }
            Stmt::Assignment(name, value, span) => {
                let value = self.eval(value)?;
                let binding = self.lookup_mut(name).ok_or_else(|| {
                    RuntimeError::new(format!("undefined variable '{name}'"), *span)
                })?;
                if !binding.mutable {
                    return Err(RuntimeError::new(
                        format!("cannot assign to immutable binding '{name}'"),
                        *span,
                    ));
                }
                binding.value = value;
                Ok(None)
            }
            Stmt::Expression(expression) => {
                self.eval(expression)?;
                Ok(None)
            }
            Stmt::Show(expression, _) => {
                let value = self.eval(expression)?;
                let text = value_to_text(&value);
                if let Some(output) = self.output.as_mut() {
                    output(&text);
                } else {
                    println!("{text}");
                }
                Ok(None)
            }
            Stmt::Give(expression, _) => Ok(Some(self.eval(expression)?)),
            Stmt::When(when, _) => {
                let condition = self.eval(&when.condition)?;
                if truthy(&condition) {
                    self.run_block(&when.then_block)
                } else if let Some(otherwise) = &when.otherwise {
                    self.run_block(otherwise)
                } else {
                    Ok(None)
                }
            }
            Stmt::Repeat(repeat) => {
                let count = self.eval(&repeat.count)?;
                let count = match count {
                    Value::Int(count) if count >= 0 => count,
                    _ => {
                        return Err(RuntimeError::new(
                            "repeat count must be a non-negative Int",
                            repeat_count_span(&repeat.count),
                        ));
                    }
                };
                for _ in 0..count {
                    if let Some(value) = self.run_block(&repeat.body)? {
                        return Ok(Some(value));
                    }
                }
                Ok(None)
            }
        }
    }

    fn eval(&mut self, expression: &Expr) -> Result<Value, RuntimeError> {
        match expression {
            Expr::Integer(text, span) => Value::from_integer(text).map_err(|mut error| {
                error.span = *span;
                error
            }),
            Expr::Float(text, span) => text
                .replace('_', "")
                .parse::<f64>()
                .map(Value::Float)
                .map_err(|error| {
                    RuntimeError::new(format!("invalid float literal '{text}': {error}"), *span)
                }),
            Expr::Text(text, _) => Ok(Value::Text(text.clone())),
            Expr::Bool(value, _) => Ok(Value::Bool(*value)),
            Expr::Identifier(name, span) => self
                .lookup(name)
                .cloned()
                .map(|binding| binding.value)
                .ok_or_else(|| RuntimeError::new(format!("undefined variable '{name}'"), *span)),
            Expr::Unary(operator, expression, span) => {
                let value = self.eval(expression)?;
                match operator {
                    UnaryOp::Negate => match value {
                        Value::Int(value) => value
                            .checked_neg()
                            .map(Value::Int)
                            .ok_or_else(|| RuntimeError::new("integer overflow", *span)),
                        Value::Float(value) => Ok(Value::Float(-value)),
                        _ => Err(RuntimeError::new("unary '-' requires numeric input", *span)),
                    },
                    UnaryOp::Not => match value {
                        Value::Bool(value) => Ok(Value::Bool(!value)),
                        _ => Err(RuntimeError::new("unary '!' requires Bool input", *span)),
                    },
                }
            }
            Expr::Binary(left, operator, right, span) => {
                let left = self.eval(left)?;
                let right = self.eval(right)?;
                match operator {
                    BinaryOp::Add => checked_numeric_binary(left, right, IntOperation::Add, *span),
                    BinaryOp::Subtract => {
                        checked_numeric_binary(left, right, IntOperation::Subtract, *span)
                    }
                    BinaryOp::Multiply => {
                        checked_numeric_binary(left, right, IntOperation::Multiply, *span)
                    }
                    BinaryOp::Divide => match (left, right) {
                        (_, Value::Int(0)) | (_, Value::Float(0.0)) => {
                            Err(RuntimeError::new("division by zero", *span))
                        }
                        (Value::Int(left), Value::Int(right)) => left
                            .checked_div(right)
                            .map(Value::Int)
                            .ok_or_else(|| RuntimeError::new("integer division overflow", *span)),
                        (Value::Float(left), Value::Float(right)) => Ok(Value::Float(left / right)),
                        _ => Err(RuntimeError::new(
                            "division requires compatible numeric operands",
                            *span,
                        )),
                    },
                    BinaryOp::Remainder => match (left, right) {
                        (_, Value::Int(0)) => Err(RuntimeError::new("remainder by zero", *span)),
                        (Value::Int(left), Value::Int(right)) => left
                            .checked_rem(right)
                            .map(Value::Int)
                            .ok_or_else(|| RuntimeError::new("integer remainder overflow", *span)),
                        _ => Err(RuntimeError::new(
                            "remainder requires integer operands",
                            *span,
                        )),
                    },
                    BinaryOp::Equal => Ok(Value::Bool(left == right)),
                    BinaryOp::NotEqual => Ok(Value::Bool(left != right)),
                    BinaryOp::Less => compare(left, right, |a, b| a < b, |a, b| a < b, *span),
                    BinaryOp::LessEqual => {
                        compare(left, right, |a, b| a <= b, |a, b| a <= b, *span)
                    }
                    BinaryOp::Greater => compare(left, right, |a, b| a > b, |a, b| a > b, *span),
                    BinaryOp::GreaterEqual => {
                        compare(left, right, |a, b| a >= b, |a, b| a >= b, *span)
                    }
                }
            }
            Expr::Call(function, arguments, span) => {
                let name = match function.as_ref() {
                    Expr::Identifier(name, _) => name.as_str(),
                    _ => {
                        return Err(RuntimeError::new(
                            "only named function calls are implemented",
                            *span,
                        ));
                    }
                };
                if name == "assert" && !self.functions.contains_key(name) {
                    if !(1..=2).contains(&arguments.len()) {
                        return Err(RuntimeError::new(
                            format!(
                                "function 'assert' expects 1 or 2 arguments, found {}",
                                arguments.len()
                            ),
                            *span,
                        ));
                    }
                    let condition = self.eval(&arguments[0])?;
                    let message = if arguments.len() == 2 {
                        match self.eval(&arguments[1])? {
                            Value::Text(text) => text,
                            _ => {
                                return Err(RuntimeError::new(
                                    "assert message must be Text",
                                    *span,
                                ));
                            }
                        }
                    } else {
                        "assertion failed".to_string()
                    };
                    return match condition {
                        Value::Bool(true) => Ok(Value::Unit),
                        Value::Bool(false) => Err(RuntimeError::new(message, *span)),
                        _ => Err(RuntimeError::new("assert condition must be Bool", *span)),
                    };
                }
                let function = self.functions.get(name).cloned().ok_or_else(|| {
                    RuntimeError::new(format!("undefined function '{name}'"), *span)
                })?;
                if arguments.len() != function.function.parameters.len() {
                    return Err(RuntimeError::new(
                        format!(
                            "function '{name}' expects {} arguments, found {}",
                            function.function.parameters.len(),
                            arguments.len()
                        ),
                        *span,
                    ));
                }
                let mut argument_values = Vec::new();
                for argument in arguments {
                    argument_values.push(self.eval(argument)?);
                }
                self.push_scope();
                let scope_start = self.scopes.len() - 1;
                self.call_frames.push(DebugCallFrame {
                    name: name.to_string(),
                    call_line: span.start_line as u32,
                    call_column: span.start_column as u32,
                    scope_start,
                });
                for (parameter, value) in function.function.parameters.iter().zip(argument_values) {
                    self.define(
                        parameter.name.clone(),
                        Binding {
                            value,
                            mutable: false,
                        },
                    );
                }
                let result = self.run_block(&function.function.body);
                self.call_frames.pop();
                self.pop_scope();
                Ok(result?.unwrap_or(Value::Unit))
            }
            Expr::Group(expression, _) => self.eval(expression),
            Expr::Member(_, _, span) => Err(RuntimeError::new(
                "member access is parsed but not implemented by the interpreter",
                *span,
            )),
            Expr::Await(_, span) => Err(RuntimeError::new(
                "async operations are parsed but not implemented by the interpreter",
                *span,
            )),
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn define(&mut self, name: String, binding: Binding) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, binding);
        }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|scope| scope.get(name))
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut Binding> {
        self.scopes
            .iter_mut()
            .rev()
            .find_map(|scope| scope.get_mut(name))
    }
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn stmt_span(statement: &Stmt) -> Span {
    match statement {
        Stmt::Let(b) | Stmt::Const(b) | Stmt::Mut(b) => b.span,
        Stmt::Assignment(_, _, span)
        | Stmt::Show(_, span)
        | Stmt::Give(_, span)
        | Stmt::When(_, span) => *span,
        Stmt::Expression(expr) => expr_span(expr),
        Stmt::Repeat(r) => repeat_count_span(&r.count),
    }
}

pub(crate) fn expr_span(expression: &Expr) -> Span {
    match expression {
        Expr::Integer(_, s)
        | Expr::Float(_, s)
        | Expr::Text(_, s)
        | Expr::Bool(_, s)
        | Expr::Identifier(_, s)
        | Expr::Unary(_, _, s)
        | Expr::Binary(_, _, _, s)
        | Expr::Call(_, _, s)
        | Expr::Group(_, s)
        | Expr::Member(_, _, s)
        | Expr::Await(_, s)
        | Expr::List(_, s)
        | Expr::Record(_, s) => *s,
        
    }
}

pub(crate) fn repeat_count_span(expression: &Expr) -> Span {
    match expression {
        Expr::Integer(_, span)
        | Expr::Float(_, span)
        | Expr::Text(_, span)
        | Expr::Bool(_, span)
        | Expr::Identifier(_, span)
        | Expr::Unary(_, _, span)
        | Expr::Binary(_, _, _, span)
        | Expr::Call(_, _, span)
        | Expr::Group(_, span)
        | Expr::Member(_, _, span)
        | Expr::Await(_, span)
        | Expr::List(_, span)
        | Expr::Record(_, span) => *span,
    }
}

enum IntOperation {
    Add,
    Subtract,
    Multiply,
}

fn checked_numeric_binary(
    left: Value,
    right: Value,
    operation: IntOperation,
    span: Span,
) -> Result<Value, RuntimeError> {
    match (left, right) {
        (Value::Int(left), Value::Int(right)) => {
            let result = match operation {
                IntOperation::Add => left.checked_add(right),
                IntOperation::Subtract => left.checked_sub(right),
                IntOperation::Multiply => left.checked_mul(right),
            };
            result
                .map(Value::Int)
                .ok_or_else(|| RuntimeError::new("integer overflow", span))
        }
        (Value::Float(left), Value::Float(right)) => {
            let result = match operation {
                IntOperation::Add => left + right,
                IntOperation::Subtract => left - right,
                IntOperation::Multiply => left * right,
            };
            Ok(Value::Float(result))
        }
        _ => Err(RuntimeError::new(
            "numeric operator requires compatible numeric operands",
            span,
        )),
    }
}

fn compare(
    left: Value,
    right: Value,
    int_operation: impl Fn(i64, i64) -> bool,
    float_operation: impl Fn(f64, f64) -> bool,
    span: Span,
) -> Result<Value, RuntimeError> {
    match (left, right) {
        (Value::Int(left), Value::Int(right)) => Ok(Value::Bool(int_operation(left, right))),
        (Value::Float(left), Value::Float(right)) => Ok(Value::Bool(float_operation(left, right))),
        _ => Err(RuntimeError::new(
            "ordering operator requires compatible numeric operands",
            span,
        )),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Int(value) => *value != 0,
        Value::Text(value) => !value.is_empty(),
        Value::Float(value) => *value != 0.0,
        Value::Unit => false,
        Value::Record(_, _) | Value::Choice(_, _) => true,
    }
}

fn value_to_text(value: &Value) -> String {
    match value {
        Value::Int(value) => value.to_string(),
        Value::Float(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Text(value) => value.clone(),
        Value::Unit => "Void".to_string(),
        Value::Record(name, _) => format!("{name} record"),
        Value::Choice(name, _) => name.clone(),
    }
}

impl Span {
    fn zero() -> Span {
        Span {
            start: 0,
            end: 0,
            start_line: 1,
            start_column: 1,
            end_line: 1,
            end_column: 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;
    use crate::semantic::Analyzer;

    fn run(source: &str) -> Result<(), RuntimeError> {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        assert!(lexer.errors().is_empty());
        let (program, parse_errors) = Parser::new(tokens).parse();
        assert!(parse_errors.is_empty());
        assert!(Analyzer::default().analyze(&program).is_empty());
        Interpreter::new().run(&program)
    }

    #[test]
    fn executes_mutation_condition_loop_and_function() {
        assert!(run(
            "mut counter := 0\nrepeat 3 times { counter = counter + 1 }\ndo add(a: Int, b: Int) -> Int { give a + b }\nwhen counter == 3 { show add(20, 30) }"
        ).is_ok());
    }

    #[test]
    fn rejects_division_by_zero() {
        let result = run("show 10 / 0");
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("division by zero"));
    }

    #[test]
    fn assert_builtin_passes_and_fails_with_real_message_and_output_callback() {
        assert!(run("assert(2 + 2 == 4, \"math broken\")\nassert(true)").is_ok());
        let err = run("let x := 3\nassert(x > 5, \"x must exceed five\")")
            .expect_err("assert should fail");
        assert!(err.message.contains("x must exceed five"), "got {err:?}");

        let lines = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = lines.clone();
        let mut lexer = Lexer::new("show 20 + 30\nshow \"done\"");
        let tokens = lexer.lex();
        let (program, _) = Parser::new(tokens).parse();
        Interpreter::new()
            .with_output(move |line| sink.borrow_mut().push(line.to_string()))
            .run(&program)
            .expect("run with output sink");
        assert_eq!(&*lines.borrow(), &["50".to_string(), "done".to_string()]);
    }
}
