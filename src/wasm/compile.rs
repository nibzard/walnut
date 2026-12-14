use crate::Result;
use crate::wasm::{
    DEFAULT_FUEL, DEFAULT_MEMORY, compile_wat_or_wasm, precompile_wasm, run_pure_json_cached,
    sync_registry,
};
use regex::Regex;
use rusqlite::{Connection, params};
use std::{fs, process::Command, sync::LazyLock};
use wasm_encoder::{
    BlockType, CodeSection, ExportKind, ExportSection, Function, FunctionSection, GlobalSection,
    GlobalType, Instruction as Ins, MemArg, MemArgTarget, MemorySection, MemoryType, Module,
    TypeSection, ValType,
};

#[derive(Clone, Copy)]
pub enum AggKind {
    Sum,
    Count,
}

#[derive(Clone, Copy)]
pub enum MapKind {
    One,
    Identity,
    Square,
}

#[derive(Clone, Copy)]
pub enum CmpOp {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
    Ne,
}

pub struct Tier2Plan {
    pub agg: AggKind,
    pub map: MapKind,
    pub op: CmpOp,
    pub sql: String,
}

pub struct CompiledArtifact {
    pub abi: &'static str,
    pub source_lang: &'static str,
    pub wasm: Vec<u8>,
    pub sql: Option<String>,
}

fn mem0() -> MemArg {
    MemArg {
        offset: 0,
        align: 0,
        target: MemArgTarget::Memory(0),
        ordering: None,
    }
}

pub fn parse_python_sql_tier2(code: &str) -> Option<Tier2Plan> {
    static RE_SUM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)^sum\(\s*(.+?)\s+for\s+([a-zA-Z_]\w*)\s+in\s+host\(\s*['"]reads['"]\s*,\s*\{\s*['"]code['"]\s*:\s*(['"])(.*?)(['"])\s*\}\s*\)\.splitlines\(\)\[1:\]\s+if\s+int\(\s*([a-zA-Z_]\w*)\s*\)\s*(>=|<=|==|!=|>|<)\s*value\s*\)$"#,
        )
        .unwrap()
    });
    static RE_LEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)^len\(\[\s*1?\s*[^\]]*\s+for\s+([a-zA-Z_]\w*)\s+in\s+host\(\s*['"]reads['"]\s*,\s*\{\s*['"]code['"]\s*:\s*(['"])(.*?)(['"])\s*\}\s*\)\.splitlines\(\)\[1:\]\s+if\s+int\(\s*([a-zA-Z_]\w*)\s*\)\s*(>=|<=|==|!=|>|<)\s*value\s*\]\)$"#,
        )
        .unwrap()
    });
    let trimmed = code.trim();
    if let Some(c) = RE_SUM.captures(trimmed) {
        let expr = c[1].replace(' ', "");
        let var = &c[2];
        if c[3] != c[5] || &c[6] != var {
            return None;
        }
        let map = if expr == format!("int({var})**2") || expr == format!("int({var})*int({var})") {
            MapKind::Square
        } else if expr == format!("int({var})") {
            MapKind::Identity
        } else if expr == "1" {
            MapKind::One
        } else {
            return None;
        };
        let op = match &c[7] {
            ">" => CmpOp::Gt,
            ">=" => CmpOp::Ge,
            "<" => CmpOp::Lt,
            "<=" => CmpOp::Le,
            "==" => CmpOp::Eq,
            "!=" => CmpOp::Ne,
            _ => return None,
        };
        return Some(Tier2Plan {
            agg: AggKind::Sum,
            map,
            op,
            sql: c[4].to_string(),
        });
    }
    if let Some(c) = RE_LEN.captures(trimmed) {
        let var = &c[1];
        if c[2] != c[4] || &c[5] != var {
            return None;
        }
        let op = match &c[6] {
            ">" => CmpOp::Gt,
            ">=" => CmpOp::Ge,
            "<" => CmpOp::Lt,
            "<=" => CmpOp::Le,
            "==" => CmpOp::Eq,
            "!=" => CmpOp::Ne,
            _ => return None,
        };
        return Some(Tier2Plan {
            agg: AggKind::Count,
            map: MapKind::One,
            op,
            sql: c[3].to_string(),
        });
    }
    None
}

pub fn encode_filter_agg(plan: &Tier2Plan) -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function([ValType::I32], [ValType::I32]);
    types
        .ty()
        .function([ValType::I32, ValType::I32], [ValType::I64]);

    let mut funcs = FunctionSection::new();
    funcs.function(0);
    funcs.function(1);

    let mut mems = MemorySection::new();
    mems.memory(MemoryType {
        minimum: 16,
        maximum: Some(256),
        memory64: false,
        shared: false,
        page_size_log2: None,
    });

    let mut globals = GlobalSection::new();
    globals.global(
        GlobalType {
            val_type: ValType::I32,
            mutable: true,
            shared: false,
        },
        &wasm_encoder::ConstExpr::i32_const(65536),
    );

    let mut exports = ExportSection::new();
    exports.export("memory", ExportKind::Memory, 0);
    exports.export("alloc", ExportKind::Func, 0);
    exports.export("run", ExportKind::Func, 1);

    let mut alloc_fn = Function::new([(1, ValType::I32)]);
    alloc_fn
        .instruction(&Ins::GlobalGet(0))
        .instruction(&Ins::LocalSet(1))
        .instruction(&Ins::GlobalGet(0))
        .instruction(&Ins::LocalGet(0))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::GlobalSet(0))
        .instruction(&Ins::LocalGet(1))
        .instruction(&Ins::End);

    let mut run_fn = Function::new([(8, ValType::I32), (4, ValType::I64)]);
    let (ptr, len) = (0, 1);
    let (end, pos, neg, has_thresh, ch, out_start, out_end, digit) = (2, 3, 4, 5, 6, 7, 8, 9);
    let (val, thresh, acc, abs_acc) = (10, 11, 12, 13);

    run_fn
        .instruction(&Ins::LocalGet(ptr))
        .instruction(&Ins::LocalGet(len))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::LocalSet(end))
        .instruction(&Ins::LocalGet(ptr))
        .instruction(&Ins::LocalSet(pos))
        .instruction(&Ins::I32Const(0))
        .instruction(&Ins::LocalSet(has_thresh))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::LocalSet(acc));

    run_fn.instruction(&Ins::Block(BlockType::Empty));
    run_fn.instruction(&Ins::Loop(BlockType::Empty));
    run_fn
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::LocalGet(end))
        .instruction(&Ins::I32GeU)
        .instruction(&Ins::BrIf(1));

    run_fn
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::I32Load8U(mem0()))
        .instruction(&Ins::LocalSet(ch));

    run_fn
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(45))
        .instruction(&Ins::I32Eq)
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(48))
        .instruction(&Ins::I32GeU)
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(57))
        .instruction(&Ins::I32LeU)
        .instruction(&Ins::I32And)
        .instruction(&Ins::I32Or)
        .instruction(&Ins::If(BlockType::Empty));

    run_fn
        .instruction(&Ins::I32Const(0))
        .instruction(&Ins::LocalSet(neg))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::LocalSet(val));

    run_fn
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(45))
        .instruction(&Ins::I32Eq)
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::LocalSet(neg))
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::LocalSet(pos))
        .instruction(&Ins::End);

    run_fn.instruction(&Ins::Block(BlockType::Empty));
    run_fn.instruction(&Ins::Loop(BlockType::Empty));
    run_fn
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::LocalGet(end))
        .instruction(&Ins::I32GeU)
        .instruction(&Ins::BrIf(1))
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::I32Load8U(mem0()))
        .instruction(&Ins::LocalSet(ch))
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(48))
        .instruction(&Ins::I32LtU)
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(57))
        .instruction(&Ins::I32GtU)
        .instruction(&Ins::I32Or)
        .instruction(&Ins::BrIf(1))
        .instruction(&Ins::LocalGet(val))
        .instruction(&Ins::I64Const(10))
        .instruction(&Ins::I64Mul)
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(48))
        .instruction(&Ins::I32Sub)
        .instruction(&Ins::I64ExtendI32U)
        .instruction(&Ins::I64Add)
        .instruction(&Ins::LocalSet(val))
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::LocalSet(pos))
        .instruction(&Ins::Br(0))
        .instruction(&Ins::End)
        .instruction(&Ins::End);

    run_fn
        .instruction(&Ins::LocalGet(neg))
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::LocalGet(val))
        .instruction(&Ins::I64Sub)
        .instruction(&Ins::LocalSet(val))
        .instruction(&Ins::End);

    run_fn
        .instruction(&Ins::LocalGet(has_thresh))
        .instruction(&Ins::I32Eqz)
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::LocalGet(val))
        .instruction(&Ins::LocalSet(thresh))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::LocalSet(has_thresh))
        .instruction(&Ins::Else)
        .instruction(&Ins::LocalGet(val))
        .instruction(&Ins::LocalGet(thresh));

    match plan.op {
        CmpOp::Gt => run_fn.instruction(&Ins::I64GtS),
        CmpOp::Ge => run_fn.instruction(&Ins::I64GeS),
        CmpOp::Lt => run_fn.instruction(&Ins::I64LtS),
        CmpOp::Le => run_fn.instruction(&Ins::I64LeS),
        CmpOp::Eq => run_fn.instruction(&Ins::I64Eq),
        CmpOp::Ne => run_fn.instruction(&Ins::I64Ne),
    };
    run_fn.instruction(&Ins::If(BlockType::Empty));
    run_fn.instruction(&Ins::LocalGet(acc));
    match (plan.agg, plan.map) {
        (AggKind::Count, _) | (AggKind::Sum, MapKind::One) => {
            run_fn.instruction(&Ins::I64Const(1));
        }
        (AggKind::Sum, MapKind::Identity) => {
            run_fn.instruction(&Ins::LocalGet(val));
        }
        (AggKind::Sum, MapKind::Square) => {
            run_fn
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::I64Mul);
        }
    }
    run_fn
        .instruction(&Ins::I64Add)
        .instruction(&Ins::LocalSet(acc))
        .instruction(&Ins::End)
        .instruction(&Ins::End)
        .instruction(&Ins::Br(1))
        .instruction(&Ins::End);

    run_fn
        .instruction(&Ins::LocalGet(pos))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::LocalSet(pos))
        .instruction(&Ins::Br(0))
        .instruction(&Ins::End)
        .instruction(&Ins::End);

    run_fn
        .instruction(&Ins::I32Const(32800))
        .instruction(&Ins::LocalSet(out_end))
        .instruction(&Ins::I32Const(32800))
        .instruction(&Ins::LocalSet(out_start));

    run_fn
        .instruction(&Ins::LocalGet(acc))
        .instruction(&Ins::I64Eqz)
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::I32Sub)
        .instruction(&Ins::LocalSet(out_start))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I32Const(48))
        .instruction(&Ins::I32Store8(mem0()))
        .instruction(&Ins::Else)
        .instruction(&Ins::LocalGet(acc))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64LtS)
        .instruction(&Ins::LocalSet(neg))
        .instruction(&Ins::LocalGet(neg))
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::LocalGet(acc))
        .instruction(&Ins::I64Sub)
        .instruction(&Ins::LocalSet(abs_acc))
        .instruction(&Ins::Else)
        .instruction(&Ins::LocalGet(acc))
        .instruction(&Ins::LocalSet(abs_acc))
        .instruction(&Ins::End);

    run_fn.instruction(&Ins::Block(BlockType::Empty));
    run_fn.instruction(&Ins::Loop(BlockType::Empty));
    run_fn
        .instruction(&Ins::LocalGet(abs_acc))
        .instruction(&Ins::I64Eqz)
        .instruction(&Ins::BrIf(1))
        .instruction(&Ins::LocalGet(abs_acc))
        .instruction(&Ins::I64Const(10))
        .instruction(&Ins::I64RemU)
        .instruction(&Ins::I32WrapI64)
        .instruction(&Ins::I32Const(48))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::LocalSet(digit))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::I32Sub)
        .instruction(&Ins::LocalSet(out_start))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::LocalGet(digit))
        .instruction(&Ins::I32Store8(mem0()))
        .instruction(&Ins::LocalGet(abs_acc))
        .instruction(&Ins::I64Const(10))
        .instruction(&Ins::I64DivU)
        .instruction(&Ins::LocalSet(abs_acc))
        .instruction(&Ins::Br(0))
        .instruction(&Ins::End)
        .instruction(&Ins::End);

    run_fn
        .instruction(&Ins::LocalGet(neg))
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::I32Sub)
        .instruction(&Ins::LocalSet(out_start))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I32Const(45))
        .instruction(&Ins::I32Store8(mem0()))
        .instruction(&Ins::End)
        .instruction(&Ins::End);

    run_fn
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I64ExtendI32U)
        .instruction(&Ins::I64Const(32))
        .instruction(&Ins::I64Shl)
        .instruction(&Ins::LocalGet(out_end))
        .instruction(&Ins::LocalGet(out_start))
        .instruction(&Ins::I32Sub)
        .instruction(&Ins::I64ExtendI32U)
        .instruction(&Ins::I64Or)
        .instruction(&Ins::End);

    let mut codes = CodeSection::new();
    codes.function(&alloc_fn);
    codes.function(&run_fn);

    let mut module = Module::new();
    module
        .section(&types)
        .section(&funcs)
        .section(&mems)
        .section(&globals)
        .section(&exports)
        .section(&codes);
    module.finish()
}

pub fn parse_scalar_python(code: &str) -> Option<(i64, i64, i64)> {
    let s: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if s == "value*value" || s == "value**2" {
        return Some((1, 0, 0));
    }
    if s == "value" {
        return Some((0, 1, 0));
    }
    if let Some(rest) = s.strip_prefix("value+")
        && let Ok(c) = rest.parse::<i64>()
    {
        return Some((0, 1, c));
    }
    if let Some(rest) = s.strip_prefix("value-")
        && let Ok(c) = rest.parse::<i64>()
    {
        return Some((0, 1, -c));
    }
    if let Some(rest) = s.strip_prefix("value*")
        && let Ok(b) = rest.parse::<i64>()
    {
        return Some((0, b, 0));
    }
    None
}

pub fn encode_quadratic(a: i64, b: i64, c: i64) -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function([ValType::I64], [ValType::I64]);
    let mut funcs = FunctionSection::new();
    funcs.function(0);
    let mut exports = ExportSection::new();
    exports.export("run", ExportKind::Func, 0);
    let mut f = Function::new([]);
    f.instruction(&Ins::I64Const(a))
        .instruction(&Ins::LocalGet(0))
        .instruction(&Ins::I64Mul)
        .instruction(&Ins::LocalGet(0))
        .instruction(&Ins::I64Mul)
        .instruction(&Ins::I64Const(b))
        .instruction(&Ins::LocalGet(0))
        .instruction(&Ins::I64Mul)
        .instruction(&Ins::I64Add)
        .instruction(&Ins::I64Const(c))
        .instruction(&Ins::I64Add)
        .instruction(&Ins::End);
    let mut codes = CodeSection::new();
    codes.function(&f);
    let mut module = Module::new();
    module
        .section(&types)
        .section(&funcs)
        .section(&exports)
        .section(&codes);
    module.finish()
}

pub fn compile_rustc(code: &str) -> Result<Vec<u8>> {
    let dir = tempfile::TempDir::new()?;
    let src = dir.path().join("skill.rs");
    let out = dir.path().join("skill.wasm");
    fs::write(&src, code)?;
    let output = Command::new("rustc")
        .args([
            "--target",
            "wasm32-unknown-unknown",
            "--crate-type",
            "cdylib",
            "-C",
            "opt-level=2",
            "-o",
        ])
        .arg(&out)
        .arg(&src)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "rustc wasm compile failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(fs::read(&out)?)
}

pub fn compile_candidate(
    db: Option<&Connection>,
    language: &str,
    code: &str,
) -> Result<Option<CompiledArtifact>> {
    match language {
        "wat" | "wasm" => Ok(Some(CompiledArtifact {
            abi: "udf-json-v1",
            source_lang: if language == "wat" { "wat" } else { "wasm" },
            wasm: compile_wat_or_wasm(code.as_bytes())?,
            sql: None,
        })),
        "python" => {
            if let Some(plan) = parse_python_sql_tier2(code) {
                return Ok(Some(CompiledArtifact {
                    abi: "udf-json-v1",
                    source_lang: "python-tier2",
                    wasm: encode_filter_agg(&plan),
                    sql: Some(plan.sql),
                }));
            }
            if let Some((a, b, c)) = parse_scalar_python(code) {
                return Ok(Some(CompiledArtifact {
                    abi: "udf-json-v1",
                    source_lang: "python-tier2",
                    wasm: encode_quadratic(a, b, c),
                    sql: None,
                }));
            }
            Ok(None)
        }
        "rust" => {
            let enabled = db
                .and_then(|conn| crate::team::cfg(conn, "wasm_rustc", 0).ok())
                .unwrap_or(0)
                != 0;
            if !enabled {
                return Ok(None);
            }
            Ok(Some(CompiledArtifact {
                abi: "udf-json-v1",
                source_lang: "rust",
                wasm: compile_rustc(code)?,
                sql: None,
            }))
        }
        _ => Ok(None),
    }
}

pub fn build_rows_array_input(threshold_json: &str, rows_output: &str) -> Result<String> {
    let thresh: i64 = threshold_json
        .trim()
        .parse()
        .map_err(|_| "Tier-2 kernel requires integer threshold input")?;
    let mut nums = Vec::new();
    nums.push(thresh.to_string());
    for line in rows_output.lines().skip(1) {
        let cell = line.trim();
        if cell.is_empty() {
            continue;
        }
        let n: i64 = cell
            .parse()
            .map_err(|_| "Tier-2 kernel requires integer query rows")?;
        nums.push(n.to_string());
    }
    Ok(format!("[{}]", nums.join(",")))
}

pub fn save_artifact(
    db: &Connection,
    skill: &str,
    code: &str,
    schema_hash: &str,
    compiled: &CompiledArtifact,
) -> Result<String> {
    let digest = crate::sha256(&compiled.wasm);
    let source_sha = crate::sha256(code);
    let (pre_key, pre_bytes) = precompile_wasm(&compiled.wasm);
    db.execute(
        "INSERT OR REPLACE INTO _wasm_artifacts(digest,name,abi,source_lang,source_sha256,source,wasm,precompiled,precompiled_key,fuel_limit,memory_bytes,schema_hash)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            digest,
            skill,
            compiled.abi,
            compiled.source_lang,
            source_sha,
            code,
            compiled.wasm,
            pre_bytes,
            pre_key,
            DEFAULT_FUEL as i64,
            DEFAULT_MEMORY as i64,
            schema_hash
        ],
    )?;
    sync_registry(db)?;
    Ok(digest)
}

pub fn try_promote(
    db: &Connection,
    skill: &str,
    language: &str,
    code: &str,
    schema_hash: &str,
) -> Result<Option<String>> {
    let Some(compiled) = compile_candidate(Some(db), language, code)? else {
        return Ok(None);
    };
    let digest = save_artifact(db, skill, code, schema_hash, &compiled)?;
    Ok(Some(digest))
}

pub fn execute_artifact(
    wasm: &[u8],
    sql: Option<&str>,
    rows_output: Option<&str>,
    input_json: &str,
) -> Result<String> {
    execute_artifact_cached(wasm, None, sql, rows_output, input_json)
}

pub fn execute_artifact_cached(
    wasm: &[u8],
    precompiled: Option<(&str, &[u8])>,
    sql: Option<&str>,
    rows_output: Option<&str>,
    input_json: &str,
) -> Result<String> {
    let payload = match (sql, rows_output) {
        (Some(_), Some(rows)) => build_rows_array_input(input_json, rows)?,
        _ => input_json.to_string(),
    };
    run_pure_json_cached(wasm, precompiled, "run", &payload, DEFAULT_FUEL, DEFAULT_MEMORY)
}
