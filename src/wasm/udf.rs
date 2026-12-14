use crate::Result;
use crate::wasm::{
    DEFAULT_FUEL, DEFAULT_MEMORY, Registry, compile_wat_or_wasm, run_pure_json,
    run_pure_json_cached,
};
use rusqlite::{
    Connection, Result as SqlResult,
    functions::FunctionFlags,
    types::{Value, ValueRef},
    vtab::{
        Context, Filters, IndexConstraintOp, IndexInfo, Module, VTab, VTabConnection, VTabCursor,
        Values, sqlite3_vtab, sqlite3_vtab_cursor,
    },
};
use std::{
    borrow::Cow,
    ffi::{CStr, c_int},
};

fn arg_bytes(val: ValueRef<'_>) -> Result<Vec<u8>> {
    match val {
        ValueRef::Blob(b) => Ok(b.to_vec()),
        ValueRef::Text(t) => Ok(t.to_vec()),
        _ => Err("expected WASM BLOB or WAT TEXT".into()),
    }
}

fn json_elements(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return vec![text.to_string()];
    }
    let bytes = trimmed.as_bytes();
    let mut items = Vec::new();
    let mut i = 1usize;
    while i < bytes.len() - 1 {
        while i < bytes.len() - 1 && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() - 1 {
            break;
        }
        let start = i;
        let mut depth = 0i32;
        let mut in_str = false;
        let mut esc = false;
        while i < bytes.len() - 1 {
            let b = bytes[i];
            if in_str {
                if esc {
                    esc = false;
                } else if b == b'\\' {
                    esc = true;
                } else if b == b'"' {
                    in_str = false;
                }
            } else {
                match b {
                    b'"' => in_str = true,
                    b'[' | b'{' => depth += 1,
                    b']' | b'}' => {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    b',' if depth == 0 => break,
                    _ => {}
                }
            }
            i += 1;
        }
        let piece = trimmed[start..i].trim();
        if !piece.is_empty() {
            items.push(piece.to_string());
        }
    }
    if items.is_empty() && trimmed == "[]" {
        Vec::new()
    } else if items.is_empty() {
        vec![text.to_string()]
    } else {
        items
    }
}

pub fn register(db: &Connection, registry: Registry) -> Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    db.create_scalar_function(
        "wasm_wat",
        1,
        flags | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| {
            let text = ctx.get::<String>(0)?;
            compile_wat_or_wasm(text.as_bytes())
                .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))
        },
    )?;
    db.create_scalar_function("wasm_eval", 3, flags, |ctx| {
        let module = arg_bytes(ctx.get_raw(0))
            .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))?;
        let func = ctx.get::<String>(1)?;
        let input = match ctx.get_raw(2) {
            ValueRef::Null => "null".to_string(),
            ValueRef::Integer(n) => n.to_string(),
            ValueRef::Real(n) => n.to_string(),
            ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
            ValueRef::Blob(_) => {
                return Err(rusqlite::Error::UserFunctionError(
                    "expected JSON/scalar input".into(),
                ));
            }
        };
        run_pure_json(&module, &func, &input, DEFAULT_FUEL, DEFAULT_MEMORY)
            .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))
    })?;
    let reg_scalar = registry.clone();
    db.create_scalar_function("wasm_call", 3, flags, move |ctx| {
        let name = ctx.get::<String>(0)?;
        let func = ctx.get::<String>(1)?;
        let input = match ctx.get_raw(2) {
            ValueRef::Null => "null".to_string(),
            ValueRef::Integer(n) => n.to_string(),
            ValueRef::Real(n) => n.to_string(),
            ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
            ValueRef::Blob(_) => {
                return Err(rusqlite::Error::UserFunctionError(
                    "expected JSON/scalar input".into(),
                ));
            }
        };
        let entry = {
            let guard = reg_scalar.read().unwrap_or_else(|e| e.into_inner());
            guard.get(&name).cloned()
        }
        .ok_or_else(|| {
            rusqlite::Error::UserFunctionError(format!("unknown WASM module {name}").into())
        })?;
        run_pure_json_cached(
            &entry.wasm,
            entry
                .precompiled
                .as_ref()
                .map(|(k, b)| (k.as_str(), b.as_slice())),
            &func,
            &input,
            DEFAULT_FUEL,
            DEFAULT_MEMORY,
        )
        .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))
    })?;
    const VTAB: Module<WasmTab> = Module::eponymous_only_module();
    db.create_module("wasm_vtab", &VTAB, Some(registry))?;
    Ok(())
}

#[repr(C)]
struct WasmTab {
    base: sqlite3_vtab,
    registry: Registry,
}

unsafe impl Send for WasmTab {}

const COL_MODULE: c_int = 2;
const COL_FUNC: c_int = 3;
const COL_INPUT: c_int = 4;

unsafe impl VTab for WasmTab {
    type Aux = Registry;
    type Cursor<'a>
        = WasmTabCursor
    where
        Self: 'a;

    fn connect(
        _: &mut VTabConnection,
        aux: Option<&Self::Aux>,
        _: &str,
        _: &str,
        _: &str,
        _: &[&str],
    ) -> SqlResult<(Cow<'static, CStr>, Self)> {
        let registry = aux.cloned().unwrap_or_default();
        let tab = Self {
            base: sqlite3_vtab::default(),
            registry,
        };
        Ok((
            Cow::Borrowed(c"CREATE TABLE x(idx INTEGER, value TEXT, module HIDDEN, func HIDDEN, input HIDDEN)"),
            tab,
        ))
    }

    fn best_index(&self, info: &mut IndexInfo) -> SqlResult<bool> {
        let mut mod_ok = false;
        let mut fn_ok = false;
        let mut in_ok = false;
        for (constraint, mut usage) in info.constraints_and_usages() {
            if !constraint.is_usable()
                || constraint.operator() != IndexConstraintOp::SQLITE_INDEX_CONSTRAINT_EQ
            {
                continue;
            }
            match constraint.column() {
                COL_MODULE if !mod_ok => {
                    mod_ok = true;
                    usage.set_argv_index(1);
                    usage.set_omit(true);
                }
                COL_FUNC if !fn_ok => {
                    fn_ok = true;
                    usage.set_argv_index(2);
                    usage.set_omit(true);
                }
                COL_INPUT if !in_ok => {
                    in_ok = true;
                    usage.set_argv_index(3);
                    usage.set_omit(true);
                }
                _ => {}
            }
        }
        if mod_ok && fn_ok {
            info.set_idx_num(if in_ok { 3 } else { 2 });
            info.set_estimated_cost(10.0);
            info.set_estimated_rows(50);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn open(&self) -> SqlResult<Self::Cursor<'_>> {
        Ok(WasmTabCursor {
            base: sqlite3_vtab_cursor::default(),
            registry: self.registry.clone(),
            rows: Vec::new(),
            pos: 0,
        })
    }
}

#[repr(C)]
struct WasmTabCursor {
    base: sqlite3_vtab_cursor,
    registry: Registry,
    rows: Vec<String>,
    pos: usize,
}

fn value_to_json(values: &Values<'_>, idx: usize) -> String {
    match values.get::<Value>(idx) {
        Ok(Value::Null) => "null".into(),
        Ok(Value::Integer(n)) => n.to_string(),
        Ok(Value::Real(n)) => n.to_string(),
        Ok(Value::Text(t)) => t,
        Ok(Value::Blob(_)) | Err(_) => "null".into(),
    }
}

unsafe impl VTabCursor for WasmTabCursor {
    fn filter(
        &mut self,
        idx_num: c_int,
        _: Option<&CStr>,
        args: &Filters<'_>,
    ) -> SqlResult<()> {
        self.rows.clear();
        self.pos = 0;
        let (module_bytes, precompiled) = match args.get::<Value>(0)? {
            Value::Blob(b) => (b, None),
            Value::Text(name_or_wat) => {
                let maybe_reg = {
                    let guard = self.registry.read().unwrap_or_else(|e| e.into_inner());
                    guard.get(&name_or_wat).cloned()
                };
                match maybe_reg {
                    Some(entry) => (entry.wasm, entry.precompiled),
                    None => (name_or_wat.into_bytes(), None),
                }
            }
            _ => {
                return Err(rusqlite::Error::UserFunctionError(
                    "wasm_vtab requires module BLOB/name/WAT".into(),
                ));
            }
        };
        let func = args.get::<String>(1)?;
        let input = if idx_num >= 3 {
            value_to_json(args, 2)
        } else {
            "null".into()
        };
        let out = run_pure_json_cached(
            &module_bytes,
            precompiled
                .as_ref()
                .map(|(k, b)| (k.as_str(), b.as_slice())),
            &func,
            &input,
            DEFAULT_FUEL,
            DEFAULT_MEMORY,
        )
        .map_err(|e| rusqlite::Error::UserFunctionError(e.to_string().into()))?;
        self.rows = json_elements(&out);
        Ok(())
    }

    fn next(&mut self) -> SqlResult<()> {
        self.pos += 1;
        Ok(())
    }

    fn eof(&self) -> bool {
        self.pos >= self.rows.len()
    }

    fn column(&self, ctx: &mut Context, i: c_int) -> SqlResult<()> {
        match i {
            0 => ctx.set_result(&(self.pos as i64)),
            1 => ctx.set_result(&self.rows[self.pos]),
            _ => ctx.set_result(&Value::Null),
        }
    }

    fn rowid(&self) -> SqlResult<i64> {
        Ok(self.pos as i64)
    }
}
