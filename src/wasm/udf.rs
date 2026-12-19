use crate::Result;
use crate::wasm::{Registry, compile_wat_or_wasm, entry, run_pure_json, run_pure_json_cached};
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
    fmt,
};

fn user_err(e: impl fmt::Display) -> rusqlite::Error {
    rusqlite::Error::UserFunctionError(e.to_string().into())
}

fn scalar_input_json(val: ValueRef<'_>) -> SqlResult<String> {
    Ok(match val {
        ValueRef::Null => "null".to_string(),
        ValueRef::Integer(n) => n.to_string(),
        ValueRef::Real(n) => n.to_string(),
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
        ValueRef::Blob(_) => return Err(user_err("expected JSON/scalar input")),
    })
}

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
            compile_wat_or_wasm(text.as_bytes()).map_err(user_err)
        },
    )?;
    db.create_scalar_function("wasm_eval", 3, flags, |ctx| {
        run_pure_json(
            &arg_bytes(ctx.get_raw(0)).map_err(user_err)?,
            &ctx.get::<String>(1)?,
            &scalar_input_json(ctx.get_raw(2))?,
        )
        .map_err(user_err)
    })?;
    let scalar = registry.clone();
    db.create_scalar_function("wasm_call", 3, flags, move |ctx| {
        let name = ctx.get::<String>(0)?;
        let func = ctx.get::<String>(1)?;
        let input = scalar_input_json(ctx.get_raw(2))?;
        let found =
            entry(&scalar, &name).ok_or_else(|| user_err(format!("unknown WASM module {name}")))?;
        run_pure_json_cached(&found.wasm, found.precompiled.as_ref(), &func, &input)
            .map_err(user_err)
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
        let mut used = [false; 3];
        for (constraint, mut usage) in info.constraints_and_usages() {
            if !constraint.is_usable()
                || constraint.operator() != IndexConstraintOp::SQLITE_INDEX_CONSTRAINT_EQ
            {
                continue;
            }
            let slot = match constraint.column() {
                COL_MODULE => 0,
                COL_FUNC => 1,
                COL_INPUT => 2,
                _ => continue,
            };
            if !used[slot] {
                used[slot] = true;
                usage.set_argv_index(slot as c_int + 1);
                usage.set_omit(true);
            }
        }
        if used[0] && used[1] {
            info.set_idx_num(if used[2] { 3 } else { 2 });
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
    fn filter(&mut self, idx_num: c_int, _: Option<&CStr>, args: &Filters<'_>) -> SqlResult<()> {
        self.rows.clear();
        self.pos = 0;
        let (module_bytes, precompiled) = match args.get::<Value>(0)? {
            Value::Blob(b) => (b, None),
            Value::Text(name_or_wat) => match entry(&self.registry, &name_or_wat) {
                Some(found) => (found.wasm, found.precompiled),
                None => (name_or_wat.into_bytes(), None),
            },
            _ => return Err(user_err("wasm_vtab requires module BLOB/name/WAT")),
        };
        let input = if idx_num >= 3 {
            value_to_json(args, 2)
        } else {
            "null".to_string()
        };
        let out = run_pure_json_cached(
            &module_bytes,
            precompiled.as_ref(),
            &args.get::<String>(1)?,
            &input,
        )
        .map_err(user_err)?;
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
            0 => ctx.set_result(self.pos as i64),
            1 => ctx.set_result(&self.rows[self.pos]),
            _ => ctx.set_result(&Value::Null),
        }
    }

    fn rowid(&self) -> SqlResult<i64> {
        Ok(self.pos as i64)
    }
}
