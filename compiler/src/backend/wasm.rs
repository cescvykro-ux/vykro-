//! WebAssembly backend: verified Vykro IR -> binary `.wasm` module.
//!
//! The generated module exports:
//! - `memory` (linear memory holding UTF-8 string literals, NUL-terminated)
//! - `_start` (the program entry function: global initializers + top-level code)
//! - `__vykro_top` (alias for `_start`)
//! - each user function by its Vykro name (callable directly from JS)
//!
//! Host imports required under module namespace `env`:
//! - `show_i64(value: i64)`
//! - `show_f64(value: f64)`
//! - `show_bool(value: i32)` (`0` or `1`)
//! - `show_text(ptr: i32, len: i32)` (UTF-8 bytes in `memory`)
//! - `fmod(a: f64, b: f64) -> f64` (IEEE-754 remainder for float `%`)
//! - `assert_fail(ptr: i32, len: i32)` (called on failed `assert`; host throws)

use crate::ast::Program;
use crate::ir::{
    lower_program, optimize, verify, IrFunction, IrInstruction, IrProgram, IrType, ENTRY_FUNCTION,
};
use std::borrow::Cow;
use std::collections::HashMap;
use wasm_encoder::{
    BlockType, CodeSection, ConstExpr, DataSection, EntityType, ExportKind, ExportSection,
    Function, FunctionSection, GlobalSection, GlobalType, Ieee64, ImportSection, Instruction,
    MemArg, MemorySection, MemoryType, Module, TypeSection, ValType,
};

#[derive(Debug)]
pub struct WasmError {
    pub message: String,
}

impl WasmError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

const NUM_IMPORTS: u32 = 6;
const SHOW_I64: u32 = 0;
const SHOW_F64: u32 = 1;
const SHOW_BOOL: u32 = 2;
const SHOW_TEXT: u32 = 3;
const FMOD: u32 = 4;
const ASSERT_FAIL: u32 = 5;

const DATA_BASE: u32 = 1024;

pub fn build(program: &Program) -> Result<Vec<u8>, WasmError> {
    let mut ir = lower_program(program).map_err(|e| WasmError::new(e.message))?;
    verify(&ir).map_err(WasmError::new)?;
    optimize(&mut ir);
    build_ir(&ir)
}

pub fn build_ir(ir: &IrProgram) -> Result<Vec<u8>, WasmError> {
    verify(ir).map_err(WasmError::new)?;

    let entry_position = ir
        .functions
        .iter()
        .position(|f| f.name == ENTRY_FUNCTION)
        .ok_or_else(|| WasmError::new("IR program is missing entry function"))?;

    // Function index space:
    // [0..NUM_IMPORTS) = env imports
    // [NUM_IMPORTS .. NUM_IMPORTS + ir.functions.len()) = IR functions in order
    // strlen_index, str_cmp_index after those
    let strlen_index = NUM_IMPORTS + ir.functions.len() as u32;
    let str_cmp_index = strlen_index + 1;

    let mut function_indices: HashMap<&str, u32> = HashMap::new();
    for (pos, function) in ir.functions.iter().enumerate() {
        function_indices.insert(function.name.as_str(), NUM_IMPORTS + pos as u32);
    }
    let entry_wasm_index = NUM_IMPORTS + entry_position as u32;

    // Global index space: 0 = __vykro_inited (i32 mutable), 1.. = user globals.
    let mut global_indices: HashMap<&str, u32> = HashMap::new();
    for (pos, (name, _)) in ir.globals.iter().enumerate() {
        global_indices.insert(name.as_str(), 1 + pos as u32);
    }

    // Lay out string literals in linear memory starting at DATA_BASE.
    let mut string_offsets: HashMap<String, u32> = HashMap::new();
    let mut data_segments: Vec<(ConstExpr, Vec<u8>)> = Vec::new();
    let mut next_offset = DATA_BASE;
    for function in &ir.functions {
        for instruction in function.instructions() {
            if let IrInstruction::ConstText(text) = instruction
                && !string_offsets.contains_key(text)
            {
                let offset = next_offset;
                let mut bytes = text.as_bytes().to_vec();
                bytes.push(0);
                next_offset += bytes.len() as u32;
                string_offsets.insert(text.clone(), offset);
                data_segments.push((ConstExpr::i32_const(offset as i32), bytes));
            }
        }
    }
    let default_assert_msg = "assertion failed";
    let default_assert_ptr = if string_offsets.contains_key(default_assert_msg) {
        string_offsets[default_assert_msg]
    } else {
        let offset = next_offset;
        let mut bytes = default_assert_msg.as_bytes().to_vec();
        bytes.push(0);
        next_offset += bytes.len() as u32;
        data_segments.push((ConstExpr::i32_const(offset as i32), bytes));
        offset
    };
    let memory_pages = u64::from(next_offset).div_ceil(65536).max(1);

    let mut module = Module::new();

    // Type section: 0..=5 host signatures, then per-IR-function signatures.
    let mut types = TypeSection::new();
    types.ty().function([ValType::I64], []); // 0: show_i64
    types.ty().function([ValType::F64], []); // 1: show_f64
    types.ty().function([ValType::I32], []); // 2: show_bool
    types.ty().function([ValType::I32, ValType::I32], []); // 3: show_text
    types.ty().function([ValType::F64, ValType::F64], [ValType::F64]); // 4: fmod
    types.ty().function([ValType::I32, ValType::I32], []); // 5: assert_fail
    for function in &ir.functions {
        types.ty().function(
            function
                .parameters
                .iter()
                .map(|(_, ty)| wasm_val_type(*ty))
                .collect::<Vec<_>>(),
            match function.return_type {
                IrType::Unit => Vec::new(),
                other => vec![wasm_val_type(other)],
            },
        );
    }
    // Helper types: strlen (i32)->i32, str_cmp (i32,i32)->i32
    let strlen_type_index = types.len();
    types.ty().function([ValType::I32], [ValType::I32]);
    let str_cmp_type_index = types.len();
    types.ty().function([ValType::I32, ValType::I32], [ValType::I32]);
    module.section(&types);

    let mut imports = ImportSection::new();
    imports.import("env", "show_i64", EntityType::Function(0));
    imports.import("env", "show_f64", EntityType::Function(1));
    imports.import("env", "show_bool", EntityType::Function(2));
    imports.import("env", "show_text", EntityType::Function(3));
    imports.import("env", "fmod", EntityType::Function(4));
    imports.import("env", "assert_fail", EntityType::Function(5));
    module.section(&imports);

    let mut functions_section = FunctionSection::new();
    for (index, _) in ir.functions.iter().enumerate() {
        functions_section.function(NUM_IMPORTS + index as u32);
    }
    functions_section.function(strlen_type_index);
    functions_section.function(str_cmp_type_index);
    module.section(&functions_section);

    let mut memories = MemorySection::new();
    memories.memory(MemoryType {
        minimum: memory_pages,
        maximum: None,
        memory64: false,
        shared: false,
        page_size_log2: None,
    });
    module.section(&memories);

    let mut globals = GlobalSection::new();
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &ConstExpr::i32_const(0),
    );
    for (_, ty) in &ir.globals {
        let (vt, init) = global_init(*ty);
        globals.global(
            GlobalType {
                val_type: vt,
                mutable: true,
                shared: false,
            },
            &init,
        );
    }
    module.section(&globals);

    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("_start", ExportKind::Func, entry_wasm_index);
    exports.export("__vykro_top", ExportKind::Func, entry_wasm_index);
    for function in &ir.functions {
        if function.name != ENTRY_FUNCTION {
            exports.export(&function.name, ExportKind::Func, function_indices[function.name.as_str()]);
        }
    }
    module.section(&exports);

    let mut code = CodeSection::new();
    for function in &ir.functions {
        let wasm_fn = lower_wasm_function(
            ir,
            function,
            &function_indices,
            &global_indices,
            &string_offsets,
            default_assert_ptr,
            strlen_index,
            str_cmp_index,
            entry_wasm_index,
        )?;
        code.function(&wasm_fn);
    }
    code.function(&emit_strlen_function());
    code.function(&emit_str_cmp_function());
    module.section(&code);

    let mut data = DataSection::new();
    for (offset, bytes) in &data_segments {
        data.active(0, offset, bytes.iter().copied());
    }
    module.section(&data);

    Ok(module.finish())
}

fn wasm_val_type(ty: IrType) -> ValType {
    match ty {
        IrType::I64 | IrType::Bool => ValType::I64,
        IrType::F64 => ValType::F64,
        IrType::Text | IrType::Unit => ValType::I32,
    }
}

fn global_init(ty: IrType) -> (ValType, ConstExpr) {
    match ty {
        IrType::I64 | IrType::Bool => (ValType::I64, ConstExpr::i64_const(0)),
        IrType::F64 => (ValType::F64, ConstExpr::f64_const(Ieee64::from(0.0))),
        IrType::Text | IrType::Unit => (ValType::I32, ConstExpr::i32_const(0)),
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_wasm_function(
    ir: &IrProgram,
    function: &IrFunction,
    function_indices: &HashMap<&str, u32>,
    global_indices: &HashMap<&str, u32>,
    string_offsets: &HashMap<String, u32>,
    default_assert_ptr: u32,
    strlen_index: u32,
    str_cmp_index: u32,
    entry_wasm_index: u32,
) -> Result<Function, WasmError> {
    // Build local index table: params first, then declared locals, then scratch locals.
    let mut local_indices = HashMap::new();
    let mut extra_locals: Vec<ValType> = Vec::new();
    let param_count = function.parameters.len() as u32;
    for (pos, (name, _)) in function.parameters.iter().enumerate() {
        local_indices.insert(name.clone(), pos as u32);
    }
    for (name, _) in &function.locals {
        let idx = param_count + extra_locals.len() as u32;
        let ty = function
            .locals
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| *t)
            .unwrap_or(IrType::I64);
        local_indices.insert(name.clone(), idx);
        extra_locals.push(wasm_val_type(ty));
    }
    // Scratch locals:
    // scratch_text (i32) and scratch_i64 (i64)
    let scratch_text_index = param_count + extra_locals.len() as u32;
    extra_locals.push(ValType::I32);
    let scratch_i64_index = param_count + extra_locals.len() as u32;
    extra_locals.push(ValType::I64);
    // $block_state local (i32)
    let state_local = param_count + extra_locals.len() as u32;
    extra_locals.push(ValType::I32);

    let local_ty = |name: &str| -> Result<IrType, WasmError> {
        function
            .parameters
            .iter()
            .chain(function.locals.iter())
            .find(|(slot, _)| slot == name)
            .map(|(_, ty)| *ty)
            .ok_or_else(|| WasmError::new(format!("unknown local slot '{name}'")))
    };
    let global_ty = |name: &str| -> Result<IrType, WasmError> {
        ir.globals
            .iter()
            .find(|(slot, _)| slot == name)
            .map(|(_, ty)| *ty)
            .ok_or_else(|| WasmError::new(format!("unknown global '{name}'")))
    };

    let n = function.blocks.len() as u32;
    let label_to_block_index: HashMap<&str, u32> = function
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.label.as_str(), i as u32))
        .collect();

    // Global initializer prefix in ENTRY_FUNCTION block 0.
    let mut init_prefix_end = 0usize;
    let is_entry = function.name == ENTRY_FUNCTION;
    if is_entry && !ir.globals.is_empty() {
        let mut store_count = 0usize;
        for (idx, instruction) in function.blocks[0].instructions.iter().enumerate() {
            if matches!(instruction, IrInstruction::StoreGlobal(_)) {
                store_count += 1;
                if store_count == ir.globals.len() {
                    init_prefix_end = idx + 1;
                    break;
                }
            }
        }
    }

    let local_decls: Vec<(u32, ValType)> = extra_locals.into_iter().map(|ty| (1u32, ty)).collect();
    let mut out = Function::new(local_decls);

    // Exported functions initialize globals lazily on first direct call.
    if is_entry && init_prefix_end > 0 {
        out.instruction(&Instruction::Block(BlockType::Empty));
        out.instruction(&Instruction::GlobalGet(0));
        out.instruction(&Instruction::BrIf(0));
        out.instruction(&Instruction::I32Const(1));
        out.instruction(&Instruction::GlobalSet(0));
        emit_flat_instructions(
            &function.blocks[0].instructions[..init_prefix_end],
            &local_indices,
            global_indices,
            string_offsets,
            function_indices,
            ir,
            strlen_index,
            str_cmp_index,
            default_assert_ptr,
            scratch_text_index,
            scratch_i64_index,
            &mut out,
        )?;
        out.instruction(&Instruction::End);
    } else if !is_entry {
        out.instruction(&Instruction::GlobalGet(0));
        out.instruction(&Instruction::I32Eqz);
        out.instruction(&Instruction::If(BlockType::Empty));
        out.instruction(&Instruction::Call(entry_wasm_index));
        out.instruction(&Instruction::End);
    }

    // Dispatch loop handling arbitrary CFG branches within structured Wasm.
    out.instruction(&Instruction::Block(BlockType::Empty)); // $exit
    out.instruction(&Instruction::Loop(BlockType::Empty)); // $dispatch
    for _ in 0..n {
        out.instruction(&Instruction::Block(BlockType::Empty)); // $case_k
    }
    // Inside all N case blocks, depth (N-1-s) targets $case_{N-1-s} whose `end`
    // lands right before the body of IR block `s`. Selector `s` therefore maps
    // to br_table immediate `N-1-s`.
    out.instruction(&Instruction::LocalGet(state_local));
    let table_targets: Vec<u32> = (0..n).rev().collect();
    out.instruction(&Instruction::BrTable(Cow::Borrowed(&table_targets), n + 1));

    // Bodies in reverse order: innermost case end corresponds to block N-1.
    for s in (0..n).rev() {
        out.instruction(&Instruction::End); // close one $case_k block
        // Open labels from innermost here: [remaining s case blocks, $dispatch, $exit]
        // br to $dispatch has depth s; br to $exit has depth s + 1.
        let block = &function.blocks[s as usize];
        let skip_start = if is_entry && block.label == function.blocks[0].label {
            init_prefix_end
        } else {
            0
        };
        let mut stack: Vec<IrType> = Vec::new();
        for instruction in &block.instructions[skip_start..] {
            emit_wasm_instruction(
                instruction,
                &mut stack,
                function,
                ir,
                &local_indices,
                &local_ty,
                global_indices,
                &global_ty,
                string_offsets,
                function_indices,
                default_assert_ptr,
                strlen_index,
                str_cmp_index,
                scratch_text_index,
                scratch_i64_index,
                &mut out,
            )?;
        }
        if !stack.is_empty() {
            return Err(WasmError::new(format!(
                "block '{}' left {} operand(s) on Wasm stack at terminator",
                block.label,
                stack.len()
            )));
        }
        match block.instructions.last() {
            Some(IrInstruction::Return) => {
                out.instruction(&Instruction::Return);
            }
            Some(IrInstruction::Branch(target)) => {
                let target_idx = label_to_block_index[target.as_str()];
                out.instruction(&Instruction::I32Const(target_idx as i32));
                out.instruction(&Instruction::LocalSet(state_local));
                out.instruction(&Instruction::Br(s));
            }
            Some(IrInstruction::BranchIf(true_target, false_target)) => {
                // Condition (i64) was already pushed on Wasm stack by emit_wasm_instruction.
                out.instruction(&Instruction::I32WrapI64);
                out.instruction(&Instruction::If(BlockType::Empty));
                out.instruction(&Instruction::I32Const(
                    label_to_block_index[true_target.as_str()] as i32,
                ));
                out.instruction(&Instruction::LocalSet(state_local));
                out.instruction(&Instruction::Br(s + 1));
                out.instruction(&Instruction::Else);
                out.instruction(&Instruction::I32Const(
                    label_to_block_index[false_target.as_str()] as i32,
                ));
                out.instruction(&Instruction::LocalSet(state_local));
                out.instruction(&Instruction::Br(s + 1));
                out.instruction(&Instruction::End);
            }
            _ => {
                return Err(WasmError::new(format!(
                    "block '{}' has no valid IR terminator",
                    block.label
                )));
            }
        }
        out.instruction(&Instruction::Unreachable);
    }

    // End $case_0 already closed in loop above (s=0 closed the last one). Close $dispatch loop and $exit block.
    out.instruction(&Instruction::Unreachable);
    out.instruction(&Instruction::End); // $dispatch
    out.instruction(&Instruction::End); // $exit
    // Unreachable fallback return value to satisfy function result typing.
    if function.return_type != IrType::Unit {
        match function.return_type {
            IrType::F64 => { out.instruction(&Instruction::F64Const(Ieee64::from(0.0))); },
            _ => { out.instruction(&Instruction::I64Const(0)); },
        };
        if function.return_type == IrType::Text {
            out.instruction(&Instruction::Drop);
            out.instruction(&Instruction::I32Const(0));
        }
    }
    out.instruction(&Instruction::End);
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn emit_flat_instructions(
    instructions: &[IrInstruction],
    local_indices: &HashMap<String, u32>,
    global_indices: &HashMap<&str, u32>,
    string_offsets: &HashMap<String, u32>,
    function_indices: &HashMap<&str, u32>,
    ir: &IrProgram,
    strlen_index: u32,
    str_cmp_index: u32,
    default_assert_ptr: u32,
    scratch_text_index: u32,
    scratch_i64_index: u32,
    out: &mut Function,
) -> Result<(), WasmError> {
    let dummy_function = IrFunction {
        name: String::new(),
        parameters: Vec::new(),
        return_type: IrType::Unit,
        locals: Vec::new(),
        blocks: Vec::new(),
    };
    let local_ty = |name: &str| -> Result<IrType, WasmError> {
        ir.globals
            .iter()
            .find(|(slot, _)| slot == name)
            .map(|(_, ty)| *ty)
            .ok_or_else(|| WasmError::new(format!("unknown local '{name}' in init")))
    };
    let global_ty = |name: &str| -> Result<IrType, WasmError> {
        ir.globals
            .iter()
            .find(|(slot, _)| slot == name)
            .map(|(_, ty)| *ty)
            .ok_or_else(|| WasmError::new(format!("unknown global '{name}'")))
    };
    let mut stack: Vec<IrType> = Vec::new();
    for instruction in instructions {
        emit_wasm_instruction(
            instruction,
            &mut stack,
            &dummy_function,
            ir,
            local_indices,
            &local_ty,
            global_indices,
            &global_ty,
            string_offsets,
            function_indices,
            default_assert_ptr,
            strlen_index,
            str_cmp_index,
            scratch_text_index,
            scratch_i64_index,
            out,
        )?;
    }
    if !stack.is_empty() {
        return Err(WasmError::new("global initializer prefix left values on stack"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_wasm_instruction(
    instruction: &IrInstruction,
    stack: &mut Vec<IrType>,
    _function: &IrFunction,
    ir: &IrProgram,
    local_indices: &HashMap<String, u32>,
    local_ty: &dyn Fn(&str) -> Result<IrType, WasmError>,
    global_indices: &HashMap<&str, u32>,
    global_ty: &dyn Fn(&str) -> Result<IrType, WasmError>,
    string_offsets: &HashMap<String, u32>,
    function_indices: &HashMap<&str, u32>,
    default_assert_ptr: u32,
    strlen_index: u32,
    str_cmp_index: u32,
    scratch_text_index: u32,
    scratch_i64_index: u32,
    out: &mut Function,
) -> Result<(), WasmError> {
    match instruction {
        IrInstruction::ConstI64(v) => {
            out.instruction(&Instruction::I64Const(*v));
            stack.push(IrType::I64);
        }
        IrInstruction::ConstBool(b) => {
            out.instruction(&Instruction::I64Const(i64::from(*b)));
            stack.push(IrType::Bool);
        }
        IrInstruction::ConstF64(bits) => {
            out.instruction(&Instruction::F64Const(Ieee64::from(f64::from_bits(*bits))));
            stack.push(IrType::F64);
        }
        IrInstruction::ConstText(text) => {
            let offset = string_offsets
                .get(text)
                .copied()
                .ok_or_else(|| WasmError::new("missing string literal offset"))?;
            out.instruction(&Instruction::I32Const(offset as i32));
            stack.push(IrType::Text);
        }
        IrInstruction::Load(name) | IrInstruction::Copy(name) => {
            let idx = local_indices
                .get(name)
                .copied()
                .ok_or_else(|| WasmError::new(format!("unknown local '{name}'")))?;
            out.instruction(&Instruction::LocalGet(idx));
            stack.push(local_ty(name)?);
        }
        IrInstruction::Store(name) => {
            let idx = local_indices
                .get(name)
                .copied()
                .ok_or_else(|| WasmError::new(format!("unknown local '{name}'")))?;
            out.instruction(&Instruction::LocalSet(idx));
            stack.pop().ok_or_else(|| WasmError::new("stack underflow Store"))?;
        }
        IrInstruction::LoadGlobal(name) => {
            let idx = global_indices
                .get(name.as_str())
                .copied()
                .ok_or_else(|| WasmError::new(format!("unknown global '{name}'")))?;
            out.instruction(&Instruction::GlobalGet(idx));
            stack.push(global_ty(name)?);
        }
        IrInstruction::StoreGlobal(name) => {
            let idx = global_indices
                .get(name.as_str())
                .copied()
                .ok_or_else(|| WasmError::new(format!("unknown global '{name}'")))?;
            out.instruction(&Instruction::GlobalSet(idx));
            stack.pop().ok_or_else(|| WasmError::new("stack underflow StoreGlobal"))?;
        }
        IrInstruction::Pop => {
            out.instruction(&Instruction::Drop);
            stack.pop().ok_or_else(|| WasmError::new("stack underflow Pop"))?;
        }
        IrInstruction::Add
        | IrInstruction::Subtract
        | IrInstruction::Multiply
        | IrInstruction::Divide
        | IrInstruction::Remainder => {
            let right = stack.pop().ok_or_else(|| WasmError::new("stack underflow arith"))?;
            let left = stack.pop().ok_or_else(|| WasmError::new("stack underflow arith"))?;
            if left != right {
                return Err(WasmError::new("arithmetic operand type mismatch"));
            }
            match (instruction, left) {
                (IrInstruction::Add, IrType::I64) => { out.instruction(&Instruction::I64Add); },
                (IrInstruction::Subtract, IrType::I64) => { out.instruction(&Instruction::I64Sub); },
                (IrInstruction::Multiply, IrType::I64) => { out.instruction(&Instruction::I64Mul); },
                (IrInstruction::Divide, IrType::I64) => { out.instruction(&Instruction::I64DivS); },
                (IrInstruction::Remainder, IrType::I64) => { out.instruction(&Instruction::I64RemS); },
                (IrInstruction::Add, IrType::F64) => { out.instruction(&Instruction::F64Add); },
                (IrInstruction::Subtract, IrType::F64) => { out.instruction(&Instruction::F64Sub); },
                (IrInstruction::Multiply, IrType::F64) => { out.instruction(&Instruction::F64Mul); },
                (IrInstruction::Divide, IrType::F64) => { out.instruction(&Instruction::F64Div); },
                (IrInstruction::Remainder, IrType::F64) => {
                    out.instruction(&Instruction::Call(FMOD));
                }
                _ => return Err(WasmError::new("unsupported arithmetic type")),
            };
            stack.push(left);
        }
        IrInstruction::Equal
        | IrInstruction::NotEqual
        | IrInstruction::Less
        | IrInstruction::LessEqual
        | IrInstruction::Greater
        | IrInstruction::GreaterEqual => {
            let right = stack.pop().ok_or_else(|| WasmError::new("stack underflow cmp"))?;
            let left = stack.pop().ok_or_else(|| WasmError::new("stack underflow cmp"))?;
            if left != right {
                return Err(WasmError::new("comparison operand type mismatch"));
            }
            match left {
                IrType::I64 | IrType::Bool => {
                    let inst = match instruction {
                        IrInstruction::Equal => Instruction::I64Eq,
                        IrInstruction::NotEqual => Instruction::I64Ne,
                        IrInstruction::Less => Instruction::I64LtS,
                        IrInstruction::LessEqual => Instruction::I64LeS,
                        IrInstruction::Greater => Instruction::I64GtS,
                        IrInstruction::GreaterEqual => Instruction::I64GeS,
                        _ => unreachable!(),
                    };
                    out.instruction(&inst);
                }
                IrType::F64 => {
                    let inst = match instruction {
                        IrInstruction::Equal => Instruction::F64Eq,
                        IrInstruction::NotEqual => Instruction::F64Ne,
                        IrInstruction::Less => Instruction::F64Lt,
                        IrInstruction::LessEqual => Instruction::F64Le,
                        IrInstruction::Greater => Instruction::F64Gt,
                        IrInstruction::GreaterEqual => Instruction::F64Ge,
                        _ => unreachable!(),
                    };
                    out.instruction(&inst);
                }
                IrType::Text => {
                    // Compare via $str_cmp: result is i32 (-1/0/1); equal -> eqz,
                    // not-equal -> != 0, ordering compares cmp result against 0.
                    out.instruction(&Instruction::Call(str_cmp_index));
                    match instruction {
                        IrInstruction::Equal => { out.instruction(&Instruction::I32Eqz); },
                        IrInstruction::NotEqual => {
                            out.instruction(&Instruction::I32Const(0));
                            out.instruction(&Instruction::I32Ne);
                        }
                        IrInstruction::Less => {
                            out.instruction(&Instruction::I32Const(0));
                            out.instruction(&Instruction::I32LtS);
                        }
                        IrInstruction::LessEqual => {
                            out.instruction(&Instruction::I32Const(0));
                            out.instruction(&Instruction::I32LeS);
                        }
                        IrInstruction::Greater => {
                            out.instruction(&Instruction::I32Const(0));
                            out.instruction(&Instruction::I32GtS);
                        }
                        IrInstruction::GreaterEqual => {
                            out.instruction(&Instruction::I32Const(0));
                            out.instruction(&Instruction::I32GeS);
                        }
                        _ => unreachable!(),
                    };
                }
                IrType::Unit => return Err(WasmError::new("cannot compare Void values")),
            }
            out.instruction(&Instruction::I64ExtendI32U);
            stack.push(IrType::Bool);
        }
        IrInstruction::LogicalNot => {
            let value = stack.pop().ok_or_else(|| WasmError::new("stack underflow Not"))?;
            if value != IrType::Bool {
                return Err(WasmError::new("LogicalNot expects Bool"));
            }
            out.instruction(&Instruction::I64Eqz);
            out.instruction(&Instruction::I64ExtendI32U);
            stack.push(IrType::Bool);
        }
        IrInstruction::Negate => {
            let value = stack.pop().ok_or_else(|| WasmError::new("stack underflow Negate"))?;
            match value {
                IrType::I64 => {
                    out.instruction(&Instruction::I64Const(-1));
                    out.instruction(&Instruction::I64Mul);
                }
                IrType::F64 => { out.instruction(&Instruction::F64Neg); },
                _ => return Err(WasmError::new("Negate expects numeric operand")),
            }
            stack.push(value);
        }
        IrInstruction::Show => {
            let ty = stack.pop().ok_or_else(|| WasmError::new("stack underflow Show"))?;
            match ty {
                IrType::I64 => { out.instruction(&Instruction::Call(SHOW_I64)); },
                IrType::F64 => { out.instruction(&Instruction::Call(SHOW_F64)); },
                IrType::Bool => {
                    out.instruction(&Instruction::I32WrapI64);
                    out.instruction(&Instruction::Call(SHOW_BOOL));
                }
                IrType::Text => {
                    out.instruction(&Instruction::LocalTee(scratch_text_index));
                    out.instruction(&Instruction::LocalGet(scratch_text_index));
                    out.instruction(&Instruction::Call(strlen_index));
                    out.instruction(&Instruction::Call(SHOW_TEXT));
                }
                IrType::Unit => return Err(WasmError::new("cannot show Void value")),
            };
        }
        IrInstruction::Call(name, arg_count) => {
            if name == "assert" {
                // IR evaluates arguments left-to-right: stack is [cond_i64, msg_ptr_i32?]
                // with the optional message pointer on top.
                if *arg_count == 2 {
                    out.instruction(&Instruction::LocalSet(scratch_text_index));
                    out.instruction(&Instruction::LocalSet(scratch_i64_index));
                    stack.pop();
                    stack.pop();
                } else {
                    out.instruction(&Instruction::LocalSet(scratch_i64_index));
                    stack.pop();
                    out.instruction(&Instruction::I32Const(default_assert_ptr as i32));
                    out.instruction(&Instruction::LocalSet(scratch_text_index));
                }
                out.instruction(&Instruction::LocalGet(scratch_i64_index));
                out.instruction(&Instruction::I64Eqz);
                out.instruction(&Instruction::If(BlockType::Empty));
                out.instruction(&Instruction::LocalGet(scratch_text_index));
                out.instruction(&Instruction::LocalGet(scratch_text_index));
                out.instruction(&Instruction::Call(strlen_index));
                out.instruction(&Instruction::Call(ASSERT_FAIL));
                out.instruction(&Instruction::End);
            } else {
                let wasm_index = function_indices.get(name.as_str()).copied().ok_or_else(|| {
                    WasmError::new(format!("unknown function '{name}'"))
                })?;
                for _ in 0..*arg_count {
                    stack.pop().ok_or_else(|| WasmError::new("stack underflow Call"))?;
                }
                out.instruction(&Instruction::Call(wasm_index));
                if let Some(target_fn) = ir.functions.iter().find(|f| f.name == name.as_str())
                    && target_fn.return_type != IrType::Unit
                {
                    stack.push(target_fn.return_type);
                }
            }
        }
        IrInstruction::Return => {
            if !stack.is_empty() {
                stack.pop();
            }
            // Return instruction emitted by block terminator handler.
        }
        IrInstruction::Branch(_) => {
            // Handled by block terminator emission.
        }
        IrInstruction::BranchIf(_, _) => {
            let cond = stack.pop().ok_or_else(|| WasmError::new("stack underflow BranchIf"))?;
            if cond != IrType::Bool {
                return Err(WasmError::new("BranchIf expects Bool condition"));
            }
            // Re-push condition value on Wasm stack: emit instructions popped it logically
            // only, Wasm value remains on stack; keep consistent by not emitting pop here.
        }
    }
    Ok(())
}

fn emit_strlen_function() -> Function {
    // param 0: ptr (i32), local 1: len (i32)
    let mut f = Function::new([(1, ValType::I32)]);
    f.instruction(&Instruction::Loop(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(0));
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::I32Load8U(MemArg {
        offset: 0,
        align: 0,
        memory_index: 0,
    }));
    f.instruction(&Instruction::I32Eqz);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::Return);
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(1));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End); // loop
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::End); // function
    f
}

fn emit_str_cmp_function() -> Function {
    // params 0: a (i32), 1: b (i32); locals 2: i, 3: ba, 4: bb (i32)
    let memarg = || MemArg {
        offset: 0,
        align: 0,
        memory_index: 0,
    };
    let mut f = Function::new([(3, ValType::I32)]);
    f.instruction(&Instruction::Loop(BlockType::Empty));
    // ba = load8_u(a + i)
    f.instruction(&Instruction::LocalGet(0));
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::I32Load8U(memarg()));
    f.instruction(&Instruction::LocalSet(3));
    // bb = load8_u(b + i)
    f.instruction(&Instruction::LocalGet(1));
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::I32Load8U(memarg()));
    f.instruction(&Instruction::LocalSet(4));
    // if ba != bb { return ba > bb ? 1 : -1 }
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::I32Ne);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::LocalGet(4));
    f.instruction(&Instruction::I32GtU);
    f.instruction(&Instruction::If(BlockType::Result(ValType::I32)));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::Else);
    f.instruction(&Instruction::I32Const(-1));
    f.instruction(&Instruction::End);
    f.instruction(&Instruction::Return);
    f.instruction(&Instruction::End);
    // if ba == 0 { return 0 }
    f.instruction(&Instruction::LocalGet(3));
    f.instruction(&Instruction::I32Eqz);
    f.instruction(&Instruction::If(BlockType::Empty));
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::Return);
    f.instruction(&Instruction::End);
    // i += 1
    f.instruction(&Instruction::LocalGet(2));
    f.instruction(&Instruction::I32Const(1));
    f.instruction(&Instruction::I32Add);
    f.instruction(&Instruction::LocalSet(2));
    f.instruction(&Instruction::Br(0));
    f.instruction(&Instruction::End); // loop
    f.instruction(&Instruction::I32Const(0));
    f.instruction(&Instruction::End); // function
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;
    use std::path::PathBuf;
    use std::process::Command;

    fn build_source(source: &str) -> Vec<u8> {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty(), "parse errors: {errors:?}");
        build(&program).expect("wasm build")
    }

    #[test]
    fn produces_valid_wasm_module_for_integer_expression() {
        let bytes = build_source("do answer() -> Int { give 20 + 30 }");
        wasmparser::validate(&bytes).expect("Wasm module should validate");
    }

    fn node_binary() -> PathBuf {
        if let Ok(output) = Command::new("where").arg("node.exe").output()
            && output.status.success()
        {
            let first = String::from_utf8_lossy(&output.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if !first.is_empty() && PathBuf::from(&first).is_file() {
                return PathBuf::from(first);
            }
        }
        PathBuf::from(r"C:\Program Files\nodejs\node.exe")
    }

    fn run_in_node(source: &str, call_expr: &str) -> (bool, String) {
        let bytes = build_source(source);
        wasmparser::validate(&bytes).expect("module must pass wasmparser::validate");
        let dir = std::env::temp_dir().join(format!(
            "vykro_wasm_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let wasm_path = dir.join("module.wasm");
        std::fs::write(&wasm_path, &bytes).unwrap();
        let script = format!(
            r#"
import fs from 'node:fs';
const bytes = fs.readFileSync({wasm:?});
const lines = [];
const decoder = new TextDecoder();
let instance;
const env = {{
  show_i64(v) {{ lines.push(v.toString()); }},
  show_f64(v) {{ lines.push(String(Number(v.toPrecision(15)))); }},
  show_bool(v) {{ lines.push(v ? 'true' : 'false'); }},
  show_text(ptr, len) {{
    lines.push(decoder.decode(new Uint8Array(instance.exports.memory.buffer, ptr, len)));
  }},
  fmod(a, b) {{ return a % b; }},
  assert_fail(ptr, len) {{
    throw new Error(decoder.decode(new Uint8Array(instance.exports.memory.buffer, ptr, len)));
  }},
}};
try {{
  const result = await WebAssembly.instantiate(bytes, {{ env }});
  instance = result.instance;
  const value = (() => {{ const r = {call_expr}; return r === undefined ? null : String(r); }})();
  console.log(JSON.stringify({{ ok: true, lines, value }}));
}} catch (e) {{
  console.log(JSON.stringify({{ ok: false, lines, error: String(e && e.message || e) }}));
  process.exit(101);
}}
"#,
            wasm = wasm_path.to_string_lossy().replace('\\', "/"),
            call_expr = call_expr,
        );
        let script_path = dir.join("run.mjs");
        std::fs::write(&script_path, script).unwrap();
        let node = node_binary();
        let output = Command::new(&node)
            .arg(&script_path)
            .output()
            .expect("node runs wasm test");
        let _ = std::fs::remove_dir_all(&dir);
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if stdout.trim().is_empty() {
            panic!("node produced no JSON output: {stderr}");
        }
        let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).expect("valid JSON");
        let ok = parsed["ok"].as_bool().unwrap_or(false);
        let payload = if ok {
            let mut s = serde_json::to_string(&parsed["lines"]).unwrap();
            if !parsed["value"].is_null() {
                s.push('|');
                s.push_str(parsed["value"].as_str().unwrap_or(""));
            }
            s
        } else {
            parsed["error"].as_str().unwrap_or("unknown error").to_string()
        };
        (ok, payload)
    }

    #[test]
    fn executes_variables_loops_branches_floats_and_strings_in_wasm() {
        let source = concat!(
            "do fib(n: Int) -> Int {\n",
            "    when n <= 1 { give n } otherwise { give fib(n - 1) + fib(n - 2) }\n",
            "}\n",
            "let base := 100\n",
            "mut total := 0\n",
            "repeat 4 times { total = total + 7 }\n",
            "show fib(10)\n",
            "show base + total\n",
            "show 5.5 % 2.0\n",
            "when \"abc\" < \"abd\" { show \"text ordering works\" } otherwise { show \"wrong\" }\n",
            "show \"done\"\n",
        );
        let (ok, payload) = run_in_node(source, "instance.exports._start()");
        assert!(ok, "wasm failed: {payload}");
        assert_eq!(
            payload,
            "[\"55\",\"128\",\"1.5\",\"text ordering works\",\"done\"]"
        );
    }

    #[test]
    fn exports_callable_functions_with_lazy_global_initialization() {
        let source = concat!(
            "let offset := 7\n",
            "do add_offset(n: Int) -> Int { give n + offset }\n",
            "do pi() -> Float { give 3.5 }\n",
        );
        let (ok, payload) = run_in_node(source, "instance.exports.add_offset(15n)");
        assert!(ok, "wasm failed: {payload}");
        assert_eq!(payload, "[]|22");

        let (ok2, payload2) = run_in_node(source, "instance.exports.pi()");
        assert!(ok2);
        assert_eq!(payload2, "[]|3.5");
    }

    #[test]
    fn assert_failure_throws_host_error_in_wasm() {
        let source = "let x := 4\nassert(x > 10, \"x too small in wasm\")";
        let (ok, payload) = run_in_node(source, "instance.exports._start()");
        assert!(!ok, "expected assertion failure, got {payload}");
        assert!(payload.contains("x too small in wasm"), "got {payload}");
    }
}
