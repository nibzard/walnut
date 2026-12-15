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
    Min,
    Max,
}

#[derive(Clone, Copy)]
pub enum MapKind {
    One,
    Identity,
    Square,
    Abs,
    Mul(i64),
    Add(i64),
    FloorDiv(i64),
    Mod(i64),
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
    pub op: Option<CmpOp>,
    pub sql: String,
}

pub struct CompiledArtifact {
    pub abi: &'static str,
    pub source_lang: &'static str,
    pub wasm: Vec<u8>,
    pub sql: Option<String>,
    pub has_filter: bool,
}

fn mem0() -> MemArg {
    MemArg {
        offset: 0,
        align: 0,
        target: MemArgTarget::Memory(0),
        ordering: None,
    }
}

fn parse_cmp_op(op: &str) -> Option<CmpOp> {
    match op {
        ">" => Some(CmpOp::Gt),
        ">=" => Some(CmpOp::Ge),
        "<" => Some(CmpOp::Lt),
        "<=" => Some(CmpOp::Le),
        "==" => Some(CmpOp::Eq),
        "!=" => Some(CmpOp::Ne),
        _ => None,
    }
}

fn parse_map_expr(raw: &str, var: &str) -> Option<MapKind> {
    let expr = raw.replace(' ', "");
    if expr == "1" {
        return Some(MapKind::One);
    }
    let v = format!("int({var})");
    if expr == v {
        return Some(MapKind::Identity);
    }
    if expr == format!("{v}**2") || expr == format!("{v}*{v}") {
        return Some(MapKind::Square);
    }
    if expr == format!("abs({v})") {
        return Some(MapKind::Abs);
    }
    if let Some(rest) = expr.strip_prefix(&format!("{v}*"))
        && let Ok(k) = rest.parse::<i64>()
    {
        return Some(MapKind::Mul(k));
    }
    if let Some(rest) = expr.strip_suffix(&format!("*{v}"))
        && let Ok(k) = rest.parse::<i64>()
    {
        return Some(MapKind::Mul(k));
    }
    if let Some(rest) = expr.strip_prefix(&format!("{v}+"))
        && let Ok(k) = rest.parse::<i64>()
    {
        return Some(MapKind::Add(k));
    }
    if let Some(rest) = expr.strip_suffix(&format!("+{v}"))
        && let Ok(k) = rest.parse::<i64>()
    {
        return Some(MapKind::Add(k));
    }
    if let Some(rest) = expr.strip_prefix(&format!("{v}-"))
        && let Ok(k) = rest.parse::<i64>()
    {
        return Some(MapKind::Add(-k));
    }
    if let Some(rest) = expr.strip_prefix(&format!("{v}//"))
        && let Ok(k) = rest.parse::<i64>()
        && k != 0
    {
        return Some(MapKind::FloorDiv(k));
    }
    if let Some(rest) = expr.strip_prefix(&format!("{v}%"))
        && let Ok(k) = rest.parse::<i64>()
        && k != 0
    {
        return Some(MapKind::Mod(k));
    }
    None
}

fn parse_src_sql(src: &str) -> Option<String> {
    static RE_HOST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)^host\(\s*['"]reads['"]\s*,\s*\{\s*['"]code['"]\s*:\s*(['"])(.*?)(['"])\s*\}\s*\)\.splitlines\(\)\s*\[\s*1\s*:\s*\]$"#,
        )
        .unwrap()
    });
    static RE_WALNUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)^walnut\.reads\(\s*(['"])(.*?)(['"])\s*\)\.splitlines\(\)\s*\[\s*1\s*:\s*\]$"#,
        )
        .unwrap()
    });
    if let Some(c) = RE_HOST.captures(src.trim())
        && c[1] == c[3]
    {
        return Some(c[2].to_string());
    }
    if let Some(c) = RE_WALNUT.captures(src.trim())
        && c[1] == c[3]
    {
        return Some(c[2].to_string());
    }
    None
}

pub fn parse_python_sql_tier2(code: &str) -> Option<Tier2Plan> {
    static RE_FILTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)^(.+?)\s+for\s+([a-zA-Z_]\w*)\s+in\s+(.+)\s+if\s+int\(\s*([a-zA-Z_]\w*)\s*\)\s*(>=|<=|==|!=|>|<)\s*value$"#,
        )
        .unwrap()
    });
    static RE_NOFILTER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)^(.+?)\s+for\s+([a-zA-Z_]\w*)\s+in\s+(.+)$"#).unwrap());
    let trimmed = code.trim();
    let (agg, body) = if let Some(b) = trimmed
        .strip_prefix("sum(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let inner = b.trim();
        let inner = inner
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(inner)
            .trim();
        (AggKind::Sum, inner)
    } else if let Some(b) = trimmed
        .strip_prefix("min(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let inner = b.trim();
        let inner = inner
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(inner)
            .trim();
        (AggKind::Min, inner)
    } else if let Some(b) = trimmed
        .strip_prefix("max(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let inner = b.trim();
        let inner = inner
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(inner)
            .trim();
        (AggKind::Max, inner)
    } else if let Some(b) = trimmed
        .strip_prefix("len(")
        .and_then(|s| s.strip_suffix(')'))
        .map(str::trim)
        .and_then(|s| s.strip_prefix('['))
        .and_then(|s| s.strip_suffix(']'))
        .map(str::trim)
    {
        (AggKind::Count, b)
    } else {
        return None;
    };
    let (elem, var, src_raw, op) = if let Some(c) = RE_FILTER.captures(body) {
        let var = c[2].to_string();
        if &c[4] != var {
            return None;
        }
        (
            c[1].to_string(),
            var,
            c[3].to_string(),
            Some(parse_cmp_op(&c[5])?),
        )
    } else if let Some(c) = RE_NOFILTER.captures(body) {
        (c[1].to_string(), c[2].to_string(), c[3].to_string(), None)
    } else {
        return None;
    };
    let sql = parse_src_sql(&src_raw)?;
    let map = if matches!(agg, AggKind::Count) {
        MapKind::One
    } else {
        parse_map_expr(&elem, &var)?
    };
    Some(Tier2Plan { agg, map, op, sql })
}

fn emit_py_div_fn() -> Function {
    let mut f = Function::new([(2, ValType::I64)]);
    let (a, b, q, r) = (0, 1, 2, 3);
    f.instruction(&Ins::LocalGet(a))
        .instruction(&Ins::LocalGet(b))
        .instruction(&Ins::I64DivS)
        .instruction(&Ins::LocalSet(q))
        .instruction(&Ins::LocalGet(a))
        .instruction(&Ins::LocalGet(b))
        .instruction(&Ins::I64RemS)
        .instruction(&Ins::LocalSet(r))
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64Ne)
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64LtS)
        .instruction(&Ins::LocalGet(b))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64LtS)
        .instruction(&Ins::I32Ne)
        .instruction(&Ins::I32And)
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::LocalGet(q))
        .instruction(&Ins::I64Const(1))
        .instruction(&Ins::I64Sub)
        .instruction(&Ins::LocalSet(q))
        .instruction(&Ins::End)
        .instruction(&Ins::LocalGet(q))
        .instruction(&Ins::End);
    f
}

fn emit_py_mod_fn() -> Function {
    let mut f = Function::new([(1, ValType::I64)]);
    let (a, b, r) = (0, 1, 2);
    f.instruction(&Ins::LocalGet(a))
        .instruction(&Ins::LocalGet(b))
        .instruction(&Ins::I64RemS)
        .instruction(&Ins::LocalSet(r))
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64Ne)
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64LtS)
        .instruction(&Ins::LocalGet(b))
        .instruction(&Ins::I64Const(0))
        .instruction(&Ins::I64LtS)
        .instruction(&Ins::I32Ne)
        .instruction(&Ins::I32And)
        .instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::LocalGet(b))
        .instruction(&Ins::I64Add)
        .instruction(&Ins::LocalSet(r))
        .instruction(&Ins::End)
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::End);
    f
}

fn emit_checked_fn(op: Ins<'static>) -> Function {
    let mut f = Function::new([(1, ValType::I64)]);
    let (a, b, r) = (0, 1, 2);
    f.instruction(&Ins::LocalGet(a))
        .instruction(&Ins::LocalGet(b))
        .instruction(&op)
        .instruction(&Ins::LocalSet(r));
    match op {
        Ins::I64Add => {
            f.instruction(&Ins::LocalGet(a))
                .instruction(&Ins::LocalGet(r))
                .instruction(&Ins::I64Xor)
                .instruction(&Ins::LocalGet(b))
                .instruction(&Ins::LocalGet(r))
                .instruction(&Ins::I64Xor)
                .instruction(&Ins::I64And)
                .instruction(&Ins::I64Const(0))
                .instruction(&Ins::I64LtS);
        }
        Ins::I64Sub => {
            f.instruction(&Ins::LocalGet(a))
                .instruction(&Ins::LocalGet(b))
                .instruction(&Ins::I64Xor)
                .instruction(&Ins::LocalGet(a))
                .instruction(&Ins::LocalGet(r))
                .instruction(&Ins::I64Xor)
                .instruction(&Ins::I64And)
                .instruction(&Ins::I64Const(0))
                .instruction(&Ins::I64LtS);
        }
        _ => {
            f.instruction(&Ins::LocalGet(a))
                .instruction(&Ins::I64Const(0))
                .instruction(&Ins::I64Ne)
                .instruction(&Ins::If(BlockType::Result(ValType::I32)))
                .instruction(&Ins::LocalGet(r))
                .instruction(&Ins::LocalGet(a))
                .instruction(&Ins::I64DivS)
                .instruction(&Ins::LocalGet(b))
                .instruction(&Ins::I64Ne)
                .instruction(&Ins::Else)
                .instruction(&Ins::I32Const(0))
                .instruction(&Ins::End);
        }
    }
    f.instruction(&Ins::If(BlockType::Empty))
        .instruction(&Ins::Unreachable)
        .instruction(&Ins::End)
        .instruction(&Ins::LocalGet(r))
        .instruction(&Ins::End);
    f
}

pub fn encode_filter_agg(plan: &Tier2Plan) -> Vec<u8> {
    let mut types = TypeSection::new();
    types.ty().function([ValType::I32], [ValType::I32]);
    types
        .ty()
        .function([ValType::I64, ValType::I64], [ValType::I64]);
    types
        .ty()
        .function([ValType::I32, ValType::I32], [ValType::I64]);

    let mut funcs = FunctionSection::new();
    funcs.function(0);
    funcs.function(1);
    funcs.function(1);
    funcs.function(2);
    funcs.function(1);
    funcs.function(1);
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
    exports.export("run", ExportKind::Func, 3);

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

    let mut run_fn = Function::new([(9, ValType::I32), (5, ValType::I64)]);
    let (ptr, len) = (0, 1);
    let (end, pos, neg, has_thresh, ch, out_start, out_end, digit, has_any) =
        (2, 3, 4, 5, 6, 7, 8, 9, 10);
    let (val, thresh, acc, abs_acc, mapped) = (11, 12, 13, 14, 15);

    run_fn
        .instruction(&Ins::LocalGet(ptr))
        .instruction(&Ins::LocalGet(len))
        .instruction(&Ins::I32Add)
        .instruction(&Ins::LocalSet(end))
        .instruction(&Ins::LocalGet(ptr))
        .instruction(&Ins::LocalSet(pos))
        .instruction(&Ins::I32Const(if plan.op.is_some() { 0 } else { 1 }))
        .instruction(&Ins::LocalSet(has_thresh))
        .instruction(&Ins::I32Const(0))
        .instruction(&Ins::LocalSet(has_any))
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
        .instruction(&Ins::Call(6))
        .instruction(&Ins::LocalGet(ch))
        .instruction(&Ins::I32Const(48))
        .instruction(&Ins::I32Sub)
        .instruction(&Ins::I64ExtendI32U)
        .instruction(&Ins::Call(4))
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
        .instruction(&Ins::Call(5))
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
        .instruction(&Ins::Else);

    if let Some(cmp) = plan.op {
        run_fn
            .instruction(&Ins::LocalGet(val))
            .instruction(&Ins::LocalGet(thresh));
        match cmp {
            CmpOp::Gt => run_fn.instruction(&Ins::I64GtS),
            CmpOp::Ge => run_fn.instruction(&Ins::I64GeS),
            CmpOp::Lt => run_fn.instruction(&Ins::I64LtS),
            CmpOp::Le => run_fn.instruction(&Ins::I64LeS),
            CmpOp::Eq => run_fn.instruction(&Ins::I64Eq),
            CmpOp::Ne => run_fn.instruction(&Ins::I64Ne),
        };
    } else {
        run_fn.instruction(&Ins::I32Const(1));
    }

    run_fn.instruction(&Ins::If(BlockType::Empty));
    match (plan.agg, plan.map) {
        (AggKind::Count, _) | (_, MapKind::One) => {
            run_fn.instruction(&Ins::I64Const(1));
        }
        (_, MapKind::Identity) => {
            run_fn.instruction(&Ins::LocalGet(val));
        }
        (_, MapKind::Square) => {
            run_fn
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::Call(6));
        }
        (_, MapKind::Abs) => {
            run_fn
                .instruction(&Ins::I64Const(0))
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::Call(5))
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::I64Const(0))
                .instruction(&Ins::I64LtS)
                .instruction(&Ins::Select);
        }
        (_, MapKind::Mul(k)) => {
            run_fn
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::I64Const(k))
                .instruction(&Ins::Call(6));
        }
        (_, MapKind::Add(k)) => {
            run_fn
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::I64Const(k))
                .instruction(&Ins::Call(4));
        }
        (_, MapKind::FloorDiv(k)) => {
            run_fn
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::I64Const(k))
                .instruction(&Ins::Call(1));
        }
        (_, MapKind::Mod(k)) => {
            run_fn
                .instruction(&Ins::LocalGet(val))
                .instruction(&Ins::I64Const(k))
                .instruction(&Ins::Call(2));
        }
    }
    run_fn.instruction(&Ins::LocalSet(mapped));
    match plan.agg {
        AggKind::Sum | AggKind::Count => {
            run_fn
                .instruction(&Ins::LocalGet(acc))
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::Call(4))
                .instruction(&Ins::LocalSet(acc));
        }
        AggKind::Min => {
            run_fn
                .instruction(&Ins::LocalGet(has_any))
                .instruction(&Ins::I32Eqz)
                .instruction(&Ins::If(BlockType::Empty))
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::LocalSet(acc))
                .instruction(&Ins::Else)
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::LocalGet(acc))
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::LocalGet(acc))
                .instruction(&Ins::I64LtS)
                .instruction(&Ins::Select)
                .instruction(&Ins::LocalSet(acc))
                .instruction(&Ins::End);
        }
        AggKind::Max => {
            run_fn
                .instruction(&Ins::LocalGet(has_any))
                .instruction(&Ins::I32Eqz)
                .instruction(&Ins::If(BlockType::Empty))
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::LocalSet(acc))
                .instruction(&Ins::Else)
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::LocalGet(acc))
                .instruction(&Ins::LocalGet(mapped))
                .instruction(&Ins::LocalGet(acc))
                .instruction(&Ins::I64GtS)
                .instruction(&Ins::Select)
                .instruction(&Ins::LocalSet(acc))
                .instruction(&Ins::End);
        }
    }
    run_fn
        .instruction(&Ins::I32Const(1))
        .instruction(&Ins::LocalSet(has_any))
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

    if matches!(plan.agg, AggKind::Min | AggKind::Max) {
        run_fn
            .instruction(&Ins::LocalGet(has_any))
            .instruction(&Ins::I32Eqz)
            .instruction(&Ins::If(BlockType::Empty))
            .instruction(&Ins::Unreachable)
            .instruction(&Ins::End);
    }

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
        .instruction(&Ins::Call(5))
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
    codes.function(&emit_py_div_fn());
    codes.function(&emit_py_mod_fn());
    codes.function(&run_fn);
    codes.function(&emit_checked_fn(Ins::I64Add));
    codes.function(&emit_checked_fn(Ins::I64Sub));
    codes.function(&emit_checked_fn(Ins::I64Mul));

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

enum ScalarExpr {
    Value,
    Lit(i64),
    Neg(Box<ScalarExpr>),
    Abs(Box<ScalarExpr>),
    Square(Box<ScalarExpr>),
    Add(Box<ScalarExpr>, Box<ScalarExpr>),
    Sub(Box<ScalarExpr>, Box<ScalarExpr>),
    Mul(Box<ScalarExpr>, Box<ScalarExpr>),
    FloorDiv(Box<ScalarExpr>, Box<ScalarExpr>),
    Mod(Box<ScalarExpr>, Box<ScalarExpr>),
    Min(Box<ScalarExpr>, Box<ScalarExpr>),
    Max(Box<ScalarExpr>, Box<ScalarExpr>),
}

struct ScalarParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ScalarParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn eat(&mut self, lit: &[u8]) -> bool {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn ident(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_alphabetic() || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            return std::str::from_utf8(&self.bytes[start..self.pos]).ok();
        }
        None
    }

    fn parse_add(&mut self) -> Option<ScalarExpr> {
        let mut lhs = self.parse_mul()?;
        loop {
            if self.eat(b"+") {
                lhs = ScalarExpr::Add(Box::new(lhs), Box::new(self.parse_mul()?));
            } else if self.eat(b"-") {
                lhs = ScalarExpr::Sub(Box::new(lhs), Box::new(self.parse_mul()?));
            } else {
                return Some(lhs);
            }
        }
    }

    fn parse_mul(&mut self) -> Option<ScalarExpr> {
        let mut lhs = self.parse_unary()?;
        loop {
            self.skip_ws();
            if self.bytes[self.pos..].starts_with(b"**") {
                return Some(lhs);
            }
            if self.eat(b"//") {
                lhs = ScalarExpr::FloorDiv(Box::new(lhs), Box::new(self.parse_unary()?));
            } else if self.eat(b"*") {
                lhs = ScalarExpr::Mul(Box::new(lhs), Box::new(self.parse_unary()?));
            } else if self.eat(b"%") {
                lhs = ScalarExpr::Mod(Box::new(lhs), Box::new(self.parse_unary()?));
            } else {
                return Some(lhs);
            }
        }
    }

    fn parse_unary(&mut self) -> Option<ScalarExpr> {
        if self.eat(b"-") {
            return Some(ScalarExpr::Neg(Box::new(self.parse_unary()?)));
        }
        if self.eat(b"+") {
            return self.parse_unary();
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> Option<ScalarExpr> {
        let base = self.parse_atom()?;
        if self.eat(b"**") {
            self.skip_ws();
            if !self.eat(b"2") {
                return None;
            }
            self.skip_ws();
            if self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                return None;
            }
            return Some(ScalarExpr::Square(Box::new(base)));
        }
        Some(base)
    }

    fn parse_atom(&mut self) -> Option<ScalarExpr> {
        self.skip_ws();
        if self.eat(b"(") {
            let e = self.parse_add()?;
            if !self.eat(b")") {
                return None;
            }
            return Some(e);
        }
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos > start {
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'.' | b'e' | b'E') {
                return None;
            }
            let num: i64 = std::str::from_utf8(&self.bytes[start..self.pos])
                .ok()?
                .parse()
                .ok()?;
            return Some(ScalarExpr::Lit(num));
        }
        let name = self.ident()?;
        if name == "value" {
            return Some(ScalarExpr::Value);
        }
        if !self.eat(b"(") {
            return None;
        }
        let first = self.parse_add()?;
        match name {
            "abs" => {
                if !self.eat(b")") {
                    return None;
                }
                Some(ScalarExpr::Abs(Box::new(first)))
            }
            "min" => {
                if !self.eat(b",") {
                    return None;
                }
                let second = self.parse_add()?;
                if !self.eat(b")") {
                    return None;
                }
                Some(ScalarExpr::Min(Box::new(first), Box::new(second)))
            }
            "max" => {
                if !self.eat(b",") {
                    return None;
                }
                let second = self.parse_add()?;
                if !self.eat(b")") {
                    return None;
                }
                Some(ScalarExpr::Max(Box::new(first), Box::new(second)))
            }
            _ => None,
        }
    }
}

fn emit_scalar(expr: &ScalarExpr, ins: &mut Vec<Ins<'static>>, next_local: &mut u32) {
    let mut alloc = || {
        let id = *next_local;
        *next_local += 1;
        id
    };
    match expr {
        ScalarExpr::Value => ins.push(Ins::LocalGet(0)),
        ScalarExpr::Lit(n) => ins.push(Ins::I64Const(*n)),
        ScalarExpr::Neg(a) => {
            ins.push(Ins::I64Const(0));
            emit_scalar(a, ins, next_local);
            ins.push(Ins::Call(4));
        }
        ScalarExpr::Abs(a) => {
            let tmp = alloc();
            emit_scalar(a, ins, next_local);
            ins.push(Ins::LocalSet(tmp));
            ins.push(Ins::I64Const(0));
            ins.push(Ins::LocalGet(tmp));
            ins.push(Ins::Call(4));
            ins.push(Ins::LocalGet(tmp));
            ins.push(Ins::LocalGet(tmp));
            ins.push(Ins::I64Const(0));
            ins.push(Ins::I64LtS);
            ins.push(Ins::Select);
        }
        ScalarExpr::Square(a) => {
            let tmp = alloc();
            emit_scalar(a, ins, next_local);
            ins.push(Ins::LocalTee(tmp));
            ins.push(Ins::LocalGet(tmp));
            ins.push(Ins::Call(5));
        }
        ScalarExpr::Add(a, b) => {
            emit_scalar(a, ins, next_local);
            emit_scalar(b, ins, next_local);
            ins.push(Ins::Call(3));
        }
        ScalarExpr::Sub(a, b) => {
            emit_scalar(a, ins, next_local);
            emit_scalar(b, ins, next_local);
            ins.push(Ins::Call(4));
        }
        ScalarExpr::Mul(a, b) => {
            emit_scalar(a, ins, next_local);
            emit_scalar(b, ins, next_local);
            ins.push(Ins::Call(5));
        }
        ScalarExpr::FloorDiv(a, b) => {
            emit_scalar(a, ins, next_local);
            emit_scalar(b, ins, next_local);
            ins.push(Ins::Call(0));
        }
        ScalarExpr::Mod(a, b) => {
            emit_scalar(a, ins, next_local);
            emit_scalar(b, ins, next_local);
            ins.push(Ins::Call(1));
        }
        ScalarExpr::Min(a, b) => {
            let la = alloc();
            let lb = alloc();
            emit_scalar(a, ins, next_local);
            ins.push(Ins::LocalSet(la));
            emit_scalar(b, ins, next_local);
            ins.push(Ins::LocalSet(lb));
            ins.push(Ins::LocalGet(la));
            ins.push(Ins::LocalGet(lb));
            ins.push(Ins::LocalGet(la));
            ins.push(Ins::LocalGet(lb));
            ins.push(Ins::I64LtS);
            ins.push(Ins::Select);
        }
        ScalarExpr::Max(a, b) => {
            let la = alloc();
            let lb = alloc();
            emit_scalar(a, ins, next_local);
            ins.push(Ins::LocalSet(la));
            emit_scalar(b, ins, next_local);
            ins.push(Ins::LocalSet(lb));
            ins.push(Ins::LocalGet(la));
            ins.push(Ins::LocalGet(lb));
            ins.push(Ins::LocalGet(la));
            ins.push(Ins::LocalGet(lb));
            ins.push(Ins::I64GtS);
            ins.push(Ins::Select);
        }
    }
}

pub fn compile_scalar_python(code: &str) -> Option<Vec<u8>> {
    let mut p = ScalarParser {
        bytes: code.trim().as_bytes(),
        pos: 0,
    };
    let expr = p.parse_add()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return None;
    }
    let mut types = TypeSection::new();
    types
        .ty()
        .function([ValType::I64, ValType::I64], [ValType::I64]);
    types.ty().function([ValType::I64], [ValType::I64]);
    let mut funcs = FunctionSection::new();
    funcs.function(0);
    funcs.function(0);
    funcs.function(1);
    funcs.function(0);
    funcs.function(0);
    funcs.function(0);
    let mut exports = ExportSection::new();
    exports.export("run", ExportKind::Func, 2);
    let mut ins = Vec::new();
    let mut next_local = 1u32;
    emit_scalar(&expr, &mut ins, &mut next_local);
    let mut f = Function::new([(next_local - 1, ValType::I64)]);
    for i in &ins {
        f.instruction(i);
    }
    f.instruction(&Ins::End);
    let mut codes = CodeSection::new();
    codes.function(&emit_py_div_fn());
    codes.function(&emit_py_mod_fn());
    codes.function(&f);
    codes.function(&emit_checked_fn(Ins::I64Add));
    codes.function(&emit_checked_fn(Ins::I64Sub));
    codes.function(&emit_checked_fn(Ins::I64Mul));
    let mut module = Module::new();
    module
        .section(&types)
        .section(&funcs)
        .section(&exports)
        .section(&codes);
    Some(module.finish())
}

pub fn compile_rustc(code: &str) -> Result<CompiledArtifact> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    if code.len() > 1_000_000 {
        return Err("Rust source exceeds 1 MB".into());
    }
    let dir = tempfile::TempDir::new()?;
    let src = dir.path().join("skill.rs");
    let out = dir.path().join("skill.wasm");
    fs::write(&src, code)?;
    let errors = dir.path().join("diagnostics");
    let mut command = Command::new("rustc");
    command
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
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&errors)?)
        .process_group(0);
    unsafe {
        command.pre_exec(|| {
            for (resource, bytes) in [
                (libc::RLIMIT_FSIZE, 64 << 20),
                (libc::RLIMIT_AS, 4_u64 << 30),
            ] {
                let limit = libc::rlimit {
                    rlim_cur: bytes,
                    rlim_max: bytes,
                };
                if libc::setrlimit(resource, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    if !crate::runtime::wait_child(&mut child, 30, "rustc")?.success() {
        use std::io::Read;
        let mut message = Vec::new();
        fs::File::open(errors)?
            .take(4096)
            .read_to_end(&mut message)?;
        return Err(format!(
            "rustc wasm compile failed: {}",
            String::from_utf8_lossy(&message)
        )
        .into());
    }
    Ok(CompiledArtifact {
        abi: "udf-json-v1",
        source_lang: "rust",
        wasm: fs::read(out)?,
        sql: None,
        has_filter: false,
    })
}

pub fn compile_candidate(language: &str, code: &str) -> Result<Option<CompiledArtifact>> {
    match language {
        "wat" | "wasm" => Ok(Some(CompiledArtifact {
            abi: "udf-json-v1",
            source_lang: if language == "wat" { "wat" } else { "wasm" },
            wasm: compile_wat_or_wasm(code.as_bytes())?,
            sql: None,
            has_filter: false,
        })),
        "python" => {
            if let Some(plan) = parse_python_sql_tier2(code) {
                return Ok(Some(CompiledArtifact {
                    abi: "udf-json-v1",
                    source_lang: "python-tier2",
                    wasm: encode_filter_agg(&plan),
                    sql: Some(plan.sql),
                    has_filter: plan.op.is_some(),
                }));
            }
            if let Some(wasm) = compile_scalar_python(code) {
                return Ok(Some(CompiledArtifact {
                    abi: "udf-json-v1",
                    source_lang: "python-tier2",
                    wasm,
                    sql: None,
                    has_filter: false,
                }));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

pub fn build_rows_array_input(
    threshold_json: &str,
    rows_output: &str,
    has_filter: bool,
) -> Result<String> {
    let mut nums = Vec::new();
    if has_filter {
        let thresh: i64 = threshold_json
            .trim()
            .parse()
            .map_err(|_| "Tier-2 kernel requires integer threshold input")?;
        nums.push(thresh.to_string());
    }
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

pub fn save_entry(
    db: &Connection,
    skill: &str,
    abi: &str,
    source_lang: &str,
    source_sha256: &str,
    source: &str,
    schema_hash: &str,
    wasm: &[u8],
) -> Result<String> {
    let digest = crate::sha256(wasm);
    let (pre_key, pre_bytes) = precompile_wasm(wasm);
    db.execute(
        "INSERT OR REPLACE INTO _wasm_artifacts(digest,name,abi,source_lang,source_sha256,source,wasm,precompiled,precompiled_key,fuel_limit,memory_bytes,schema_hash)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            digest,
            skill,
            abi,
            source_lang,
            source_sha256,
            source,
            wasm,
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

pub fn save_artifact(
    db: &Connection,
    skill: &str,
    code: &str,
    schema_hash: &str,
    compiled: &CompiledArtifact,
) -> Result<String> {
    let source_sha = crate::sha256(code);
    save_entry(
        db,
        skill,
        compiled.abi,
        compiled.source_lang,
        &source_sha,
        code,
        schema_hash,
        &compiled.wasm,
    )
}

pub fn try_promote(
    db: &Connection,
    skill: &str,
    language: &str,
    code: &str,
    schema_hash: &str,
) -> Result<Option<String>> {
    let Some(compiled) = compile_candidate(language, code)? else {
        return Ok(None);
    };
    let digest = save_artifact(db, skill, code, schema_hash, &compiled)?;
    Ok(Some(digest))
}

pub fn execute_artifact(
    wasm: &[u8],
    sql: Option<&str>,
    has_filter: bool,
    rows_output: Option<&str>,
    input_json: &str,
) -> Result<String> {
    execute_artifact_cached(wasm, None, sql, has_filter, rows_output, input_json)
}

pub fn execute_artifact_cached(
    wasm: &[u8],
    precompiled: Option<(&str, &[u8])>,
    sql: Option<&str>,
    has_filter: bool,
    rows_output: Option<&str>,
    input_json: &str,
) -> Result<String> {
    let payload = match (sql, rows_output) {
        (Some(_), Some(rows)) => build_rows_array_input(input_json, rows, has_filter)?,
        _ => input_json.to_string(),
    };
    run_pure_json_cached(
        wasm,
        precompiled,
        "run",
        &payload,
        DEFAULT_FUEL,
        DEFAULT_MEMORY,
    )
}
