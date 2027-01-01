//! Native object-code backend: verified Vykro IR -> Cranelift -> `.obj` -> `.exe`.
//!
//! Unlike `backend::native` (which transpiles to Rust source and invokes `rustc`),
//! this backend lowers `crate::ir` directly to machine code via Cranelift and links
//! the resulting COFF object with a small C runtime shim (for formatted console
//! output and checked division) using MSVC `cl.exe` and `lld-link`/`link.exe`.

use crate::ast::Program;
use crate::ir::{
    lower_program, optimize, verify, IrFunction, IrInstruction, IrProgram, IrType, ENTRY_FUNCTION,
};
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{AbiParam, Block, FuncRef, GlobalValue, InstBuilder, MemFlags, Signature, types};
use cranelift_codegen::settings;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub struct CraneliftError {
    pub message: String,
}

impl CraneliftError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

const RUNTIME_C_SOURCE: &str = r#"#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <limits.h>

void vykro_print_i64(long long v) { printf("%lld\n", v); }
void vykro_print_f64(double v) { printf("%.15g\n", v); }
void vykro_print_bool(long long v) { puts(v ? "true" : "false"); }
void vykro_print_str(const char* s) { puts(s ? s : ""); }
long long vykro_str_eq(const char* a, const char* b) { return strcmp(a, b) == 0 ? 1 : 0; }
long long vykro_str_cmp(const char* a, const char* b) { return (long long)strcmp(a, b); }
double vykro_fmod(double a, double b) { return fmod(a, b); }
long long vykro_checked_div(long long a, long long b) {
    if (b == 0) { fprintf(stderr, "runtime error: division by zero\n"); exit(101); }
    if (a == LLONG_MIN && b == -1) { fprintf(stderr, "runtime error: integer overflow\n"); exit(101); }
    return a / b;
}
long long vykro_checked_rem(long long a, long long b) {
    if (b == 0) { fprintf(stderr, "runtime error: division by zero\n"); exit(101); }
    if (a == LLONG_MIN && b == -1) { fprintf(stderr, "runtime error: integer overflow\n"); exit(101); }
    return a % b;
}
void vykro_overflow(void) { fprintf(stderr, "runtime error: integer overflow\n"); exit(101); }
void vykro_assert_fail(const char* msg) {
    fprintf(stderr, "%s\n", (msg && *msg) ? msg : "assertion failed");
    exit(101);
}
"#;

#[derive(Debug, Clone)]
pub struct NativeToolchain {
    pub vcvars: PathBuf,
    pub linker: PathBuf,
    pub uses_lld: bool,
}

pub fn build(program: &Program, output: &Path) -> Result<PathBuf, CraneliftError> {
    let mut ir = lower_program(program).map_err(|e| CraneliftError::new(e.message))?;
    verify(&ir).map_err(CraneliftError::new)?;
    optimize(&mut ir);
    build_ir(&ir, output)
}

pub fn build_ir(ir: &IrProgram, output: &Path) -> Result<PathBuf, CraneliftError> {
    if !cfg!(windows) {
        return Err(CraneliftError::new(
            "Cranelift native linking is currently implemented for Windows MSVC hosts",
        ));
    }
    let object_bytes = emit_object(ir)?;
    let absolute_output = std::path::absolute(output)
        .map_err(|e| CraneliftError::new(format!("invalid output path: {e}")))?;
    let output_dir = absolute_output
        .parent()
        .ok_or_else(|| CraneliftError::new("output path has no parent directory"))?;
    std::fs::create_dir_all(output_dir).map_err(|e| {
        CraneliftError::new(format!(
            "could not create native output directory '{}': {e}",
            output_dir.display()
        ))
    })?;

    let stem = absolute_output
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("vykro_program");
    let object_path = output_dir.join(format!("{stem}.obj"));
    std::fs::write(&object_path, object_bytes).map_err(|e| {
        CraneliftError::new(format!("could not write '{}': {e}", object_path.display()))
    })?;

    let toolchain = probe_native_toolchain()?;
    let rt_c_path = output_dir.join("vykro_rt.c");
    let rt_obj_path = output_dir.join("vykro_rt.obj");
    let need_rt_compile = match std::fs::read_to_string(&rt_c_path) {
        Ok(existing) => existing != RUNTIME_C_SOURCE || !rt_obj_path.is_file(),
        Err(_) => true,
    };
    if need_rt_compile {
        std::fs::write(&rt_c_path, RUNTIME_C_SOURCE).map_err(|e| {
            CraneliftError::new(format!("could not write runtime shim source: {e}"))
        })?;
    }

    let bat_path = output_dir.join(format!("{stem}_link.bat"));
    let mut bat = String::from("@echo off\r\n");
    bat.push_str(&format!(
        "call \"{}\" >nul\r\nif errorlevel 1 (echo vcvars64.bat failed >&2 & exit /b 10)\r\n",
        toolchain.vcvars.display()
    ));
    if need_rt_compile {
        bat.push_str(&format!(
            "cl.exe /nologo /O2 /MD /c \"{}\" /Fo\"{}\"\r\nif errorlevel 1 (echo failed to compile Vykro C runtime shim >&2 & exit /b 11)\r\n",
            rt_c_path.display(),
            rt_obj_path.display()
        ));
    }
    bat.push_str(&format!(
        "\"{}\" /nologo /OUT:\"{}\" /SUBSYSTEM:CONSOLE \"{}\" \"{}\"\r\nif errorlevel 1 (echo native link failed >&2 & exit /b 12)\r\n",
        toolchain.linker.display(),
        absolute_output.display(),
        object_path.display(),
        rt_obj_path.display()
    ));
    std::fs::write(&bat_path, bat).map_err(|e| {
        CraneliftError::new(format!("could not write link script: {e}"))
    })?;

    let run = Command::new("cmd.exe")
        .arg("/d")
        .arg("/c")
        .arg(&bat_path)
        .output()
        .map_err(|e| CraneliftError::new(format!("could not start native linker: {e}")))?;
    let _ = std::fs::remove_file(&bat_path);
    if !run.status.success() {
        let stderr = String::from_utf8_lossy(&run.stderr);
        let stdout = String::from_utf8_lossy(&run.stdout);
        return Err(CraneliftError::new(format!(
            "native toolchain failed (status {}):\n{}{}",
            run.status,
            stdout.trim(),
            if stderr.trim().is_empty() {
                String::new()
            } else {
                format!("\n{}", stderr.trim())
            }
        )));
    }
    if !absolute_output.is_file() {
        return Err(CraneliftError::new(format!(
            "linker reported success but '{}' was not produced",
            absolute_output.display()
        )));
    }
    Ok(absolute_output)
}

pub fn probe_native_toolchain() -> Result<NativeToolchain, CraneliftError> {
    let vcvars = find_vcvars64().ok_or_else(|| {
        CraneliftError::new(
            "Visual Studio C++ toolchain (vcvars64.bat) was not found; install Visual Studio Build Tools with the Desktop C++ workload or set VYKRO_VCVARS",
        )
    })?;
    if let Ok(custom_lld) = std::env::var("VYKRO_LLD_LINK") {
        let path = PathBuf::from(custom_lld);
        if path.is_file() {
            return Ok(NativeToolchain {
                vcvars,
                linker: path,
                uses_lld: true,
            });
        }
    }
    if let Some(lld) = find_lld_link() {
        return Ok(NativeToolchain {
            vcvars,
            linker: lld,
            uses_lld: true,
        });
    }
    // Fall back to MSVC link.exe located via vcvars environment in a .bat script.
    Ok(NativeToolchain {
        vcvars,
        linker: PathBuf::from("link.exe"),
        uses_lld: false,
    })
}

fn find_vcvars64() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("VYKRO_VCVARS") {
        let path = PathBuf::from(custom);
        if path.is_file() {
            return Some(path);
        }
    }
    let pf86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
    let vswhere = PathBuf::from(&pf86)
        .join("Microsoft Visual Studio")
        .join("Installer")
        .join("vswhere.exe");
    if vswhere.is_file()
        && let Ok(output) = Command::new(&vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ])
            .output()
        && output.status.success()
    {
        let install = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !install.is_empty() {
            let candidate = PathBuf::from(install)
                .join("VC")
                .join("Auxiliary")
                .join("Build")
                .join("vcvars64.bat");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for root_var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(root) = std::env::var(root_var) {
            let vs_root = PathBuf::from(root).join("Microsoft Visual Studio");
            if let Some(found) = search_vcvars_in(&vs_root) {
                return Some(found);
            }
        }
    }
    None
}

fn search_vcvars_in(vs_root: &Path) -> Option<PathBuf> {
    let mut version_dirs: Vec<PathBuf> = std::fs::read_dir(vs_root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    version_dirs.sort();
    version_dirs.reverse();
    for version_dir in version_dirs {
        for edition in ["Community", "Professional", "Enterprise", "BuildTools"] {
            let candidate = version_dir
                .join(edition)
                .join("VC")
                .join("Auxiliary")
                .join("Build")
                .join("vcvars64.bat");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_lld_link() -> Option<PathBuf> {
    // Prefer rustup toolchain sysroot lld-link.
    if let Ok(output) = Command::new("rustc").args(["--print", "sysroot"]).output()
        && output.status.success()
    {
        let sysroot = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim().to_string());
        let candidate = sysroot
            .join("lib")
            .join("rustlib")
            .join("x86_64-pc-windows-msvc")
            .join("bin")
            .join("gcc-ld")
            .join("lld-link.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let toolchains = PathBuf::from(profile).join(".rustup").join("toolchains");
        if let Ok(entries) = std::fs::read_dir(&toolchains) {
            for entry in entries.flatten() {
                let candidate = entry
                    .path()
                    .join("lib")
                    .join("rustlib")
                    .join("x86_64-pc-windows-msvc")
                    .join("bin")
                    .join("gcc-ld")
                    .join("lld-link.exe");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn user_symbol(name: &str) -> String {
    format!("vykro_user_{name}")
}

fn clif_type(ty: IrType, ptr_ty: types::Type) -> types::Type {
    match ty {
        IrType::I64 => types::I64,
        IrType::F64 => types::F64,
        IrType::Bool => types::I8,
        IrType::Text => ptr_ty,
        IrType::Unit => ptr_ty,
    }
}

pub fn emit_object(ir: &IrProgram) -> Result<Vec<u8>, CraneliftError> {
    let isa_builder = cranelift_native::builder()
        .map_err(|e| CraneliftError::new(format!("host ISA not supported: {e}")))?;
    let isa = isa_builder
        .finish(settings::Flags::new(settings::builder()))
        .map_err(|e| CraneliftError::new(format!("could not build ISA: {e}")))?;
    let mut module = ObjectModule::new(
        ObjectBuilder::new(isa, "vykro_module", cranelift_module::default_libcall_names())
            .map_err(|e| CraneliftError::new(format!("object builder error: {e}")))?,
    );
    let ptr_ty = module.target_config().pointer_type();

    // Declare C runtime shim imports (non-variadic for ABI safety).
    let mut shim_ids: HashMap<&'static str, FuncId> = HashMap::new();
    let shim_sigs: [(&'static str, Vec<types::Type>, Option<types::Type>); 12] = [
        ("vykro_print_i64", vec![types::I64], None),
        ("vykro_print_f64", vec![types::F64], None),
        ("vykro_print_bool", vec![types::I64], None),
        ("vykro_print_str", vec![ptr_ty], None),
        ("vykro_str_eq", vec![ptr_ty, ptr_ty], Some(types::I64)),
        ("vykro_str_cmp", vec![ptr_ty, ptr_ty], Some(types::I64)),
        ("vykro_fmod", vec![types::F64, types::F64], Some(types::F64)),
        ("vykro_checked_div", vec![types::I64, types::I64], Some(types::I64)),
        ("vykro_checked_rem", vec![types::I64, types::I64], Some(types::I64)),
        ("vykro_overflow", vec![], None),
        ("vykro_assert_fail", vec![ptr_ty], None),
        ("vykro_noop_unused", vec![], None),
    ];
    for (name, params, ret) in shim_sigs {
        if name == "vykro_noop_unused" {
            continue;
        }
        let mut sig = module.make_signature();
        for p in params {
            sig.params.push(AbiParam::new(p));
        }
        if let Some(r) = ret {
            sig.returns.push(AbiParam::new(r));
        }
        let id = module
            .declare_function(name, Linkage::Import, &sig)
            .map_err(|e| CraneliftError::new(format!("declare {name}: {e}")))?;
        shim_ids.insert(name, id);
    }

    // Pre-declare all user functions with collision-free symbol names.
    let mut user_ids: HashMap<String, FuncId> = HashMap::new();
    let mut user_sigs: HashMap<String, (Vec<IrType>, IrType)> = HashMap::new();
    let mut user_clif_sigs: HashMap<String, Signature> = HashMap::new();
    for function in &ir.functions {
        let mut sig = module.make_signature();
        for (_, ty) in &function.parameters {
            sig.params.push(AbiParam::new(clif_type(*ty, ptr_ty)));
        }
        if function.return_type != IrType::Unit {
            sig.returns.push(AbiParam::new(clif_type(function.return_type, ptr_ty)));
        }
        user_clif_sigs.insert(function.name.clone(), sig.clone());
        let symbol = user_symbol(&function.name);
        let id = module
            .declare_function(&symbol, Linkage::Export, &sig)
            .map_err(|e| CraneliftError::new(format!("declare function '{}': {e}", function.name)))?;
        user_ids.insert(function.name.clone(), id);
        user_sigs.insert(
            function.name.clone(),
            (
                function.parameters.iter().map(|(_, t)| *t).collect(),
                function.return_type,
            ),
        );
    }

    // Collect string constants into read-only data objects.
    let mut string_data: HashMap<String, DataId> = HashMap::new();
    for function in &ir.functions {
        for instruction in function.instructions() {
            if let IrInstruction::ConstText(text) = instruction
                && !string_data.contains_key(text)
            {
                let data_id = declare_string_data(&mut module, &format!("str_{}", string_data.len()), text)?;
                string_data.insert(text.clone(), data_id);
            }
        }
    }
    let default_assert_data = declare_string_data(&mut module, "assert_msg_default", "assertion failed")?;

    // Mutable global slots (8-byte aligned, zero-initialized; initialized in entry fn).
    let mut global_data: HashMap<String, DataId> = HashMap::new();
    for (index, (name, _)) in ir.globals.iter().enumerate() {
        let data_id = module
            .declare_data(&format!("vykro_global_{index}"), Linkage::Local, true, false)
            .map_err(|e| CraneliftError::new(format!("declare global '{name}': {e}")))?;
        let mut desc = DataDescription::new();
        desc.define_zeroinit(8);
        desc.set_align(8);
        module
            .define_data(data_id, &desc)
            .map_err(|e| CraneliftError::new(format!("define global '{name}': {e}")))?;
        global_data.insert(name.clone(), data_id);
    }

    for function in &ir.functions {
        let func_id = user_ids[&function.name];
        let mut ctx = module.make_context();
        ctx.func.signature = user_clif_sigs[&function.name].clone();
        ctx.func.name = cranelift_codegen::ir::UserFuncName::user(0, func_id.as_u32());

        // Pre-declare function and data references before creating FunctionBuilder.
        let mut shim_refs: HashMap<&'static str, FuncRef> = HashMap::new();
        for (name, id) in &shim_ids {
            shim_refs.insert(*name, module.declare_func_in_func(*id, &mut ctx.func));
        }
        let mut user_refs: HashMap<String, FuncRef> = HashMap::new();
        for (name, id) in &user_ids {
            user_refs.insert(name.clone(), module.declare_func_in_func(*id, &mut ctx.func));
        }
        let mut string_refs: HashMap<String, GlobalValue> = HashMap::new();
        for (text, data_id) in &string_data {
            string_refs.insert(text.clone(), module.declare_data_in_func(*data_id, &mut ctx.func));
        }
        let default_assert_gv = module.declare_data_in_func(default_assert_data, &mut ctx.func);
        let mut global_refs: HashMap<String, GlobalValue> = HashMap::new();
        for (name, data_id) in &global_data {
            global_refs.insert(name.clone(), module.declare_data_in_func(*data_id, &mut ctx.func));
        }

        let global_types: HashMap<String, IrType> =
            ir.globals.iter().cloned().collect();
        let mut fbc = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbc);
            lower_ir_function_body(
                &mut b,
                function,
                ptr_ty,
                &user_sigs,
                &global_types,
                &shim_refs,
                &user_refs,
                &string_refs,
                default_assert_gv,
                &global_refs,
            )?;
            b.finalize();
        }

        module
            .define_function(func_id, &mut ctx)
            .map_err(|e| CraneliftError::new(format!("Cranelift failed on '{}': {e}", function.name)))?;
        module.clear_context(&mut ctx);
    }

    // C entry point `main` (called by MSVC CRT startup) runs the IR entry function.
    let main_id = module
        .declare_function("main", Linkage::Export, &{
            let mut sig = module.make_signature();
            sig.returns.push(AbiParam::new(types::I32));
            sig
        })
        .map_err(|e| CraneliftError::new(format!("declare C main: {e}")))?;
    let mut ctx = module.make_context();
    ctx.func.signature = {
        let mut sig = module.make_signature();
        sig.returns.push(AbiParam::new(types::I32));
        sig
    };
    if let Some(entry_id) = user_ids.get(ENTRY_FUNCTION) {
        let entry_ref = module.declare_func_in_func(*entry_id, &mut ctx.func);
        let mut fbc = FunctionBuilderContext::new();
        {
            let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbc);
            let entry = b.create_block();
            b.switch_to_block(entry);
            b.seal_block(entry);
            b.ins().call(entry_ref, &[]);
            let zero = b.ins().iconst(types::I32, 0);
            b.ins().return_(&[zero]);
            b.finalize();
        }
        module
            .define_function(main_id, &mut ctx)
            .map_err(|e| CraneliftError::new(format!("define C main: {e}")))?;
    }
    module.clear_context(&mut ctx);

    let product = module.finish();
    product
        .emit()
        .map_err(|e| CraneliftError::new(format!("emit object failed: {e}")))
}

fn declare_string_data(
    module: &mut ObjectModule,
    symbol: &str,
    text: &str,
) -> Result<DataId, CraneliftError> {
    let data_id = module
        .declare_data(symbol, Linkage::Local, false, false)
        .map_err(|e| CraneliftError::new(format!("declare string data: {e}")))?;
    let mut bytes = text.as_bytes().to_vec();
    bytes.push(0);
    let mut desc = DataDescription::new();
    desc.define(bytes.into_boxed_slice());
    desc.set_align(1);
    module
        .define_data(data_id, &desc)
        .map_err(|e| CraneliftError::new(format!("define string data: {e}")))?;
    Ok(data_id)
}

#[allow(clippy::too_many_arguments)]
fn lower_ir_function_body(
    b: &mut FunctionBuilder<'_>,
    function: &IrFunction,
    ptr_ty: types::Type,
    user_sigs: &HashMap<String, (Vec<IrType>, IrType)>,
    global_types: &HashMap<String, IrType>,
    shim_refs: &HashMap<&'static str, FuncRef>,
    user_refs: &HashMap<String, FuncRef>,
    string_refs: &HashMap<String, GlobalValue>,
    default_assert_gv: GlobalValue,
    global_refs: &HashMap<String, GlobalValue>,
) -> Result<(), CraneliftError> {
    let mut blocks_map: HashMap<String, Block> = HashMap::new();
    for block in &function.blocks {
        blocks_map.insert(block.label.clone(), b.create_block());
    }

    let mut variables: HashMap<String, Variable> = HashMap::new();
    for (name, ty) in function.parameters.iter().chain(function.locals.iter()) {
        variables.insert(name.clone(), b.declare_var(clif_type(*ty, ptr_ty)));
    }

    // Shared overflow trap-continuation target (terminates via C exit shim).
    let overflow_block = b.create_block();

    let entry_label = &function.blocks[0].label;
    let entry_block = blocks_map[entry_label];
    b.append_block_params_for_function_params(entry_block);
    b.switch_to_block(entry_block);
    for (index, (name, _)) in function.parameters.iter().enumerate() {
        let block_param = b.block_params(entry_block)[index];
        b.def_var(variables[name], block_param);
    }

    for block in &function.blocks {
        let clif_block = blocks_map[&block.label];
        if block.label != *entry_label {
            b.switch_to_block(clif_block);
        }
        let mut stack: Vec<(cranelift_codegen::ir::Value, IrType)> = Vec::new();
        for instruction in &block.instructions {
            match instruction {
                IrInstruction::ConstI64(value) => {
                    let v = b.ins().iconst(types::I64, *value);
                    stack.push((v, IrType::I64));
                }
                IrInstruction::ConstF64(bits) => {
                    let v = b.ins().f64const(f64::from_bits(*bits));
                    stack.push((v, IrType::F64));
                }
                IrInstruction::ConstBool(value) => {
                    let v = b.ins().iconst(types::I8, if *value { 1 } else { 0 });
                    stack.push((v, IrType::Bool));
                }
                IrInstruction::ConstText(text) => {
                    let gv = string_refs.get(text).copied().ok_or_else(|| {
                        CraneliftError::new("missing string data reference")
                    })?;
                    let addr = b.ins().symbol_value(ptr_ty, gv);
                    stack.push((addr, IrType::Text));
                }
                IrInstruction::Load(name) | IrInstruction::Copy(name) => {
                    let ty = local_ir_type(function, name)?;
                    let val = b.use_var(variables[name]);
                    stack.push((val, ty));
                }
                IrInstruction::Store(name) => {
                    let (val, _) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on Store")
                    })?;
                    b.def_var(variables[name], val);
                }
                IrInstruction::LoadGlobal(name) => {
                    let ty = global_types.get(name).copied().ok_or_else(|| {
                        CraneliftError::new(format!("unknown global '{name}'"))
                    })?;
                    let gv = global_refs.get(name).copied().ok_or_else(|| {
                        CraneliftError::new(format!("unknown global '{name}'"))
                    })?;
                    let addr = b.ins().symbol_value(ptr_ty, gv);
                    let val = b.ins().load(clif_type(ty, ptr_ty), MemFlags::new(), addr, 0);
                    stack.push((val, ty));
                }
                IrInstruction::StoreGlobal(name) => {
                    let (val, _) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on StoreGlobal")
                    })?;
                    let gv = global_refs.get(name).copied().ok_or_else(|| {
                        CraneliftError::new(format!("unknown global '{name}'"))
                    })?;
                    let addr = b.ins().symbol_value(ptr_ty, gv);
                    b.ins().store(MemFlags::new(), val, addr, 0);
                }
                IrInstruction::Pop => {
                    stack.pop().ok_or_else(|| CraneliftError::new("stack underflow on Pop"))?;
                }
                IrInstruction::Add
                | IrInstruction::Subtract
                | IrInstruction::Multiply
                | IrInstruction::Divide
                | IrInstruction::Remainder => {
                    let (right, rty) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on binary op")
                    })?;
                    let (left, lty) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on binary op")
                    })?;
                    if rty != lty {
                        return Err(CraneliftError::new("mismatched binary operand types"));
                    }
                    let result = match (instruction, lty) {
                        (IrInstruction::Add, IrType::F64) => b.ins().fadd(left, right),
                        (IrInstruction::Subtract, IrType::F64) => b.ins().fsub(left, right),
                        (IrInstruction::Multiply, IrType::F64) => b.ins().fmul(left, right),
                        (IrInstruction::Divide, IrType::F64) => b.ins().fdiv(left, right),
                        (IrInstruction::Remainder, IrType::F64) => {
                            let inst = b.ins().call(shim_refs["vykro_fmod"], &[left, right]);
                            b.inst_results(inst)[0]
                        }
                        (IrInstruction::Divide, IrType::I64) => {
                            let inst = b.ins().call(shim_refs["vykro_checked_div"], &[left, right]);
                            b.inst_results(inst)[0]
                        }
                        (IrInstruction::Remainder, IrType::I64) => {
                            let inst = b.ins().call(shim_refs["vykro_checked_rem"], &[left, right]);
                            b.inst_results(inst)[0]
                        }
                        (_, IrType::I64) => {
                            let (res, overflow) = match instruction {
                                IrInstruction::Add => b.ins().sadd_overflow(left, right),
                                IrInstruction::Subtract => b.ins().ssub_overflow(left, right),
                                IrInstruction::Multiply => b.ins().smul_overflow(left, right),
                                _ => unreachable!(),
                            };
                            let cont = b.create_block();
                            b.ins().brif(overflow, overflow_block, &[], cont, &[]);
                            b.switch_to_block(cont);
                            res
                        }
                        _ => {
                            return Err(CraneliftError::new(
                                "unsupported operand type for arithmetic",
                            ));
                        }
                    };
                    stack.push((result, lty));
                }
                IrInstruction::Equal
                | IrInstruction::NotEqual
                | IrInstruction::Less
                | IrInstruction::LessEqual
                | IrInstruction::Greater
                | IrInstruction::GreaterEqual => {
                    let (right, rty) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on comparison")
                    })?;
                    let (left, _) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on comparison")
                    })?;
                    let cmp_val = match rty {
                        IrType::F64 => {
                            let cc = match instruction {
                                IrInstruction::Equal => FloatCC::Equal,
                                IrInstruction::NotEqual => FloatCC::NotEqual,
                                IrInstruction::Less => FloatCC::LessThan,
                                IrInstruction::LessEqual => FloatCC::LessThanOrEqual,
                                IrInstruction::Greater => FloatCC::GreaterThan,
                                IrInstruction::GreaterEqual => FloatCC::GreaterThanOrEqual,
                                _ => unreachable!(),
                            };
                            b.ins().fcmp(cc, left, right)
                        }
                        IrType::Text => {
                            if matches!(
                                instruction,
                                IrInstruction::Equal | IrInstruction::NotEqual
                            ) {
                                let inst = b.ins().call(shim_refs["vykro_str_eq"], &[left, right]);
                                let eq_i64 = b.inst_results(inst)[0];
                                let cc = if matches!(instruction, IrInstruction::Equal) {
                                    IntCC::NotEqual
                                } else {
                                    IntCC::Equal
                                };
                                b.ins().icmp_imm(cc, eq_i64, 0)
                            } else {
                                let inst = b.ins().call(shim_refs["vykro_str_cmp"], &[left, right]);
                                let cmp_i64 = b.inst_results(inst)[0];
                                let zero = b.ins().iconst(types::I64, 0);
                                let cc = match instruction {
                                    IrInstruction::Less => IntCC::SignedLessThan,
                                    IrInstruction::LessEqual => IntCC::SignedLessThanOrEqual,
                                    IrInstruction::Greater => IntCC::SignedGreaterThan,
                                    IrInstruction::GreaterEqual => {
                                        IntCC::SignedGreaterThanOrEqual
                                    }
                                    _ => unreachable!(),
                                };
                                b.ins().icmp(cc, cmp_i64, zero)
                            }
                        }
                        _ => {
                            let cc = match instruction {
                                IrInstruction::Equal => IntCC::Equal,
                                IrInstruction::NotEqual => IntCC::NotEqual,
                                IrInstruction::Less => IntCC::SignedLessThan,
                                IrInstruction::LessEqual => IntCC::SignedLessThanOrEqual,
                                IrInstruction::Greater => IntCC::SignedGreaterThan,
                                IrInstruction::GreaterEqual => IntCC::SignedGreaterThanOrEqual,
                                _ => unreachable!(),
                            };
                            b.ins().icmp(cc, left, right)
                        }
                    };
                    stack.push((cmp_val, IrType::Bool));
                }
                IrInstruction::LogicalNot => {
                    let (val, _) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on LogicalNot")
                    })?;
                    let result = b.ins().icmp_imm(IntCC::Equal, val, 0);
                    stack.push((result, IrType::Bool));
                }
                IrInstruction::Negate => {
                    let (val, ty) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on Negate")
                    })?;
                    let result = if ty == IrType::F64 {
                        b.ins().fneg(val)
                    } else {
                        let zero = b.ins().iconst(types::I64, 0);
                        let (res, overflow) = b.ins().ssub_overflow(zero, val);
                        let cont = b.create_block();
                        b.ins().brif(overflow, overflow_block, &[], cont, &[]);
                        b.switch_to_block(cont);
                        res
                    };
                    stack.push((result, ty));
                }
                IrInstruction::Show => {
                    let (val, ty) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on Show")
                    })?;
                    match ty {
                        IrType::I64 => {
                            b.ins().call(shim_refs["vykro_print_i64"], &[val]);
                        }
                        IrType::F64 => {
                            b.ins().call(shim_refs["vykro_print_f64"], &[val]);
                        }
                        IrType::Bool => {
                            let extended = b.ins().uextend(types::I64, val);
                            b.ins().call(shim_refs["vykro_print_bool"], &[extended]);
                        }
                        IrType::Text => {
                            b.ins().call(shim_refs["vykro_print_str"], &[val]);
                        }
                        IrType::Unit => {
                            return Err(CraneliftError::new("cannot show Void value"));
                        }
                    }
                }
                IrInstruction::Call(name, arg_count) => {
                    if name == "assert" {
                        let msg_ptr = if *arg_count == 2 {
                            let (ptr, _) = stack.pop().ok_or_else(|| {
                                CraneliftError::new("stack underflow on assert message")
                            })?;
                            ptr
                        } else {
                            b.ins().symbol_value(ptr_ty, default_assert_gv)
                        };
                        let (cond, _) = stack.pop().ok_or_else(|| {
                            CraneliftError::new("stack underflow on assert condition")
                        })?;
                        let cont = b.create_block();
                        let fail = b.create_block();
                        b.ins().brif(cond, cont, &[], fail, &[]);
                        b.switch_to_block(fail);
                        b.ins().call(shim_refs["vykro_assert_fail"], &[msg_ptr]);
                        b.ins().jump(fail, &[]);
                        b.switch_to_block(cont);
                    } else {
                        let mut args = Vec::with_capacity(*arg_count);
                        for _ in 0..*arg_count {
                            let (val, _) = stack.pop().ok_or_else(|| {
                                CraneliftError::new(format!("stack underflow calling '{name}'"))
                            })?;
                            args.push(val);
                        }
                        args.reverse();
                        let fref = user_refs.get(name).copied().ok_or_else(|| {
                            CraneliftError::new(format!("unknown function '{name}'"))
                        })?;
                        let inst = b.ins().call(fref, &args);
                        if let Some((_, ret_ty)) = user_sigs.get(name)
                            && *ret_ty != IrType::Unit
                        {
                            let res = b.inst_results(inst)[0];
                            stack.push((res, *ret_ty));
                        }
                    }
                }
                IrInstruction::Return => {
                    if function.return_type != IrType::Unit {
                        let (val, _) = stack.pop().ok_or_else(|| {
                            CraneliftError::new("stack underflow on Return")
                        })?;
                        b.ins().return_(&[val]);
                    } else {
                        b.ins().return_(&[]);
                    }
                }
                IrInstruction::Branch(target) => {
                    let dest = blocks_map.get(target).copied().ok_or_else(|| {
                        CraneliftError::new(format!("unknown branch target '{target}'"))
                    })?;
                    b.ins().jump(dest, &[]);
                }
                IrInstruction::BranchIf(true_target, false_target) => {
                    let (cond, _) = stack.pop().ok_or_else(|| {
                        CraneliftError::new("stack underflow on BranchIf")
                    })?;
                    let t = blocks_map.get(true_target).copied().ok_or_else(|| {
                        CraneliftError::new(format!("unknown branch target '{true_target}'"))
                    })?;
                    let f = blocks_map.get(false_target).copied().ok_or_else(|| {
                        CraneliftError::new(format!("unknown branch target '{false_target}'"))
                    })?;
                    b.ins().brif(cond, t, &[], f, &[]);
                }
            }
        }
        if !stack.is_empty() {
            return Err(CraneliftError::new(format!(
                "block '{}' did not consume its operand stack",
                block.label
            )));
        }
    }

    // Emit shared overflow failure block (calls exit(101) C shim, then self-loops
    // to satisfy Cranelift's terminator requirement on unreachable instructions).
    b.switch_to_block(overflow_block);
    b.ins().call(shim_refs["vykro_overflow"], &[]);
    b.ins().jump(overflow_block, &[]);

    b.seal_all_blocks();
    Ok(())
}

fn local_ir_type(function: &IrFunction, name: &str) -> Result<IrType, CraneliftError> {
    function
        .parameters
        .iter()
        .chain(function.locals.iter())
        .find(|(slot, _)| slot == name)
        .map(|(_, ty)| *ty)
        .ok_or_else(|| CraneliftError::new(format!("unknown local '{name}'")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn parse_source(source: &str) -> Program {
        let mut lexer = Lexer::new(source);
        let tokens = lexer.lex();
        let (program, errors) = Parser::new(tokens).parse();
        assert!(errors.is_empty(), "parse errors: {errors:?}");
        program
    }

    fn compile_source(source: &str) -> Vec<u8> {
        let program = parse_source(source);
        let ir = lower_program(&program).expect("lower");
        verify(&ir).expect("verify");
        emit_object(&ir).expect("emit object")
    }

    #[test]
    fn emits_coff_object_for_functions_loops_and_branches() {
        let bytes = compile_source(
            "do fib(n: Int) -> Int { when n <= 1 { give n } otherwise { give fib(n - 1) + fib(n - 2) } }\nmut total := 0\nrepeat 5 times { total = total + 3 }\nshow fib(8)\nshow total",
        );
        // x86_64 COFF object starts with machine type 0x8664 (little-endian 64 86).
        assert_eq!(&bytes[0..2], &[0x64, 0x86], "expected AMD64 COFF object header");
        assert!(bytes.len() > 256);
    }

    #[cfg(windows)]
    fn build_and_run_exe(source: &str, stem: &str) -> std::process::Output {
        let dir = std::env::temp_dir().join(format!(
            "vykro_cranelift_test_{}_{}_{}",
            stem,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(format!("{stem}.exe"));
        let program = parse_source(source);
        build(&program, &exe).expect("native build should produce .exe");
        assert!(exe.is_file());
        let mz = std::fs::read(&exe).unwrap();
        assert_eq!(&mz[0..2], b"MZ", "output must be a PE executable");
        let output = std::process::Command::new(&exe).output().expect("run .exe");
        let _ = std::fs::remove_dir_all(&dir);
        output
    }

    #[test]
    #[cfg(windows)]
    fn compiles_and_executes_real_native_executable() {
        let source = concat!(
            "do fib(n: Int) -> Int {\n",
            "    when n <= 1 { give n } otherwise { give fib(n - 1) + fib(n - 2) }\n",
            "}\n",
            "do classify(x: Float) -> Bool { give x >= 2.5 }\n",
            "mut total := 0\n",
            "repeat 5 times { total = total + 3 }\n",
            "let greeting := \"hello native\"\n",
            "show greeting\n",
            "show fib(10)\n",
            "show total\n",
            "show -7 / 2\n",
            "show 2.5 * 4.0\n",
            "when classify(3.0) { show true } otherwise { show false }\n",
            "assert(total == 15, \"repeat loop count wrong\")\n",
        );
        let output = build_and_run_exe(source, "full_prog");
        assert!(
            output.status.success(),
            "exe failed: {}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<&str> = stdout.lines().map(str::trim_end).collect();
        assert_eq!(
            lines,
            vec!["hello native", "55", "15", "-3", "10", "true"],
            "unexpected native program output: {stdout:?}"
        );
    }

    #[test]
    #[cfg(windows)]
    fn failing_assertion_and_division_by_zero_exit_nonzero() {
        let failed = build_and_run_exe("assert(1 > 2, \"boom\")", "bad_assert");
        assert_eq!(failed.status.code(), Some(101));
        assert!(String::from_utf8_lossy(&failed.stderr).contains("boom"));

        let div0 = build_and_run_exe("let x := 10\nlet y := 0\nshow x / y", "div_zero");
        assert_eq!(div0.status.code(), Some(101));
        assert!(String::from_utf8_lossy(&div0.stderr).contains("division by zero"));
    }
}
