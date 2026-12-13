use crate::Result;
use mlua::{Function, Lua, Value, chunk::ChunkMode};
fn encode(value: Value, depth: usize, budget: &mut usize) -> Result<String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("Lua result exceeds its output limit")?;
    Ok(match value {
        Value::Nil => "null".into(),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Number(n) if n.is_finite() => deser_json::to_string(&n)?,
        Value::String(s) => {
            *budget = budget
                .checked_sub(s.as_bytes().len())
                .ok_or("Lua result exceeds its output limit")?;
            deser_json::to_string(&s.to_str()?.as_ref())?
        }
        Value::Table(t) if depth < 12 && t.raw_len() <= 4000 => {
            let mut array = std::collections::BTreeMap::new();
            let mut fields = Vec::new();
            for entry in t.pairs::<Value, Value>() {
                let (k, v) = entry?;
                if fields.len() + array.len() >= 4000 {
                    return Err("Lua table exceeds 4000 entries".into());
                }
                let child = encode(v, depth + 1, budget)?;
                match k {
                    Value::Integer(i) if i > 0 => {
                        array.insert(i, child);
                    }
                    Value::String(s) => fields.push(format!(
                        "{}:{child}",
                        encode(Value::String(s), depth + 1, budget)?
                    )),
                    _ => return Err("use string keys or sequential integer keys".into()),
                }
            }
            if array.is_empty() {
                format!("{{{}}}", fields.join(","))
            } else if fields.is_empty()
                && array.contains_key(&(array.len() as i64))
                && array.keys().copied().eq(1..=array.len() as i64)
            {
                format!("[{}]", array.into_values().collect::<Vec<_>>().join(","))
            } else {
                return Err("use string keys or sequential integer keys".into());
            }
        }
        _ => return Err("return a bounded Lua value or table".into()),
    })
}

pub fn legacy(code: &str) -> Result<String> {
    let lua = Lua::new();
    lua.set_memory_limit(8_000_000)?;
    let env = lua.create_table()?;
    for name in [
        "assert", "error", "ipairs", "next", "pairs", "select", "tonumber", "tostring", "type",
        "math", "string", "table", "utf8",
    ] {
        env.set(name, lua.globals().get::<Value>(name)?)?;
    }
    let request: Function = lua
        .load("return function(op,args) return {operation=op,arguments=args} end")
        .call(())?;
    env.set("request", request)?;
    let value = lua
        .load(code)
        .set_name("walnut")
        .set_mode(ChunkMode::Text)
        .set_environment(env)
        .call::<Value>(())?;
    let json = encode(value, 0, &mut 128000)?;
    Ok(json)
}
