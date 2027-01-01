use crate::ast::*;

pub fn format_program(program: &Program) -> String {
    let mut output = String::new();
    for (index, item) in program.items.iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        output.push_str(&format_item(item, 0));
    }
    if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

fn format_item(item: &Item, indent: usize) -> String {
    match item {
        Item::Let(binding) => format_binding("let", binding, indent),
        Item::Const(binding) => format_binding("const", binding, indent),
        Item::Mut(binding) => format_binding("mut", binding, indent),
        Item::Function(function) => format_function(function, indent),
        Item::Record(record) => format_record(record, indent),
        Item::Choice(choice) => format_choice(choice, indent),
        Item::Use(use_item) => {
            format!("{}use {}\n", "    ".repeat(indent), use_item.path.join("."))
        }
        Item::Statement(statement) => format_statement(statement, indent),
    }
}

fn format_binding(keyword: &str, binding: &LetBinding, indent: usize) -> String {
    let mut output = format!("{}{} {}", "    ".repeat(indent), keyword, binding.name);
    if let Some(type_annotation) = &binding.type_annotation {
        output.push_str(&format!(": {}", format_type(type_annotation)));
    }
    output.push_str(&format!(" := {}\n", format_expression(&binding.value)));
    output
}

fn format_function(function: &Function, indent: usize) -> String {
    let padding = "    ".repeat(indent);
    let mut output = padding.clone();
    if function.is_async {
        output.push_str("async ");
    }
    output.push_str(&format!("do {}", function.name));
    output.push('(');
    let parameters: Vec<String> = function
        .parameters
        .iter()
        .map(|parameter| {
            if let Some(type_annotation) = &parameter.type_annotation {
                format!("{}: {}", parameter.name, format_type(type_annotation))
            } else {
                parameter.name.clone()
            }
        })
        .collect();
    output.push_str(&parameters.join(", "));
    output.push(')');
    if let Some(return_type) = &function.return_type {
        output.push_str(&format!(" -> {}", format_type(return_type)));
    }
    output.push(' ');
    output.push_str(&format_block_inline(&function.body, indent));
    output
}

fn format_record(record: &Record, indent: usize) -> String {
    let padding = "    ".repeat(indent);
    let mut output = format!("{padding}record {} {{\n", record.name);
    for field in &record.fields {
        output.push_str(&"    ".repeat(indent + 1));
        output.push_str(&field.name);
        if let Some(type_annotation) = &field.type_annotation {
            output.push_str(&format!(": {}", format_type(type_annotation)));
        }
        output.push('\n');
    }
    output.push_str(&format!("{padding}}}\n"));
    output
}

fn format_choice(choice: &Choice, indent: usize) -> String {
    let padding = "    ".repeat(indent);
    let mut output = format!("{padding}choice {} {{\n", choice.name);
    for variant in &choice.variants {
        output.push_str(&"    ".repeat(indent + 1));
        output.push_str(&variant.name);
        if !variant.payload_types.is_empty() {
            let payload: Vec<String> = variant.payload_types.iter().map(format_type).collect();
            output.push_str(&format!("({})", payload.join(", ")));
        }
        output.push('\n');
    }
    output.push_str(&format!("{padding}}}\n"));
    output
}

fn format_block_inline(block: &Block, indent: usize) -> String {
    if block.statements.is_empty() {
        return "{ }\n".to_string();
    }
    let mut output = "{\n".to_string();
    for statement in &block.statements {
        output.push_str(&format_statement(statement, indent + 1));
    }
    output.push_str(&format!("{}}}\n", "    ".repeat(indent)));
    output
}

fn format_statement(statement: &Stmt, indent: usize) -> String {
    match statement {
        Stmt::Let(binding) => format_binding("let", binding, indent),
        Stmt::Const(binding) => format_binding("const", binding, indent),
        Stmt::Mut(binding) => format_binding("mut", binding, indent),
        Stmt::Assignment(name, expression, _) => format!(
            "{}{} = {}\n",
            "    ".repeat(indent),
            name,
            format_expression(expression)
        ),
        Stmt::Expression(expression) => format!(
            "{}{}\n",
            "    ".repeat(indent),
            format_expression(expression)
        ),
        Stmt::Show(expression, _) => format!(
            "{}show {}\n",
            "    ".repeat(indent),
            format_expression(expression)
        ),
        Stmt::Give(expression, _) => format!(
            "{}give {}\n",
            "    ".repeat(indent),
            format_expression(expression)
        ),
        Stmt::When(when, _) => {
            let mut output = format!(
                "{}when {} ",
                "    ".repeat(indent),
                format_expression(&when.condition)
            );
            output.push_str(&format_block_inline(&when.then_block, indent));
            if let Some(otherwise) = &when.otherwise {
                output.push_str(&format!("{}otherwise ", "    ".repeat(indent)));
                output.push_str(&format_block_inline(otherwise, indent));
            }
            output
        }
        Stmt::Repeat(repeat) => format!(
            "{}repeat {} times {}",
            "    ".repeat(indent),
            format_expression(&repeat.count),
            format_block_inline(&repeat.body, indent)
        ),
    }
}

fn format_expression(expression: &Expr) -> String {
    match expression {
        Expr::Integer(value, _) => value.clone(),
        Expr::Float(value, _) => value.clone(),
        Expr::Text(value, _) => format!("{value:?}"),
        Expr::Bool(value, _) => value.to_string(),
        Expr::Identifier(name, _) => name.clone(),
        Expr::Unary(operator, expression, _) => {
            let operator = match operator {
                UnaryOp::Negate => "-",
                UnaryOp::Not => "!",
            };
            format!("({operator}{})", format_expression(expression))
        }
        Expr::Binary(left, operator, right, _) => {
            let operator = match operator {
                BinaryOp::Add => "+",
                BinaryOp::Subtract => "-",
                BinaryOp::Multiply => "*",
                BinaryOp::Divide => "/",
                BinaryOp::Remainder => "%",
                BinaryOp::Equal => "==",
                BinaryOp::NotEqual => "!=",
                BinaryOp::Less => "<",
                BinaryOp::LessEqual => "<=",
                BinaryOp::Greater => ">",
                BinaryOp::GreaterEqual => ">=",
            };
            format!(
                "{} {} {}",
                format_expression(left),
                operator,
                format_expression(right)
            )
        }
        Expr::Call(function, arguments, _) => {
            let arguments: Vec<String> = arguments.iter().map(format_expression).collect();
            format!("{}({})", format_expression(function), arguments.join(", "))
        }
        Expr::Group(expression, _) => format!("({})", format_expression(expression)),
        Expr::Member(expression, member, _) => {
            format!("{}.{}", format_expression(expression), member)
        }
        Expr::Await(expression, _) => format!("await {}", format_expression(expression)),
    }
}

fn format_type(type_expression: &TypeExpr) -> String {
    if type_expression.generics.is_empty() {
        type_expression.name.clone()
    } else {
        let generics: Vec<String> = type_expression.generics.iter().map(format_type).collect();
        format!("{}<{}>", type_expression.name, generics.join(", "))
    }
}
