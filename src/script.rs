use crate::Result;
use std::os::unix::process::CommandExt;
use std::{
    io::{self, Read, Seek, Write},
    process::{Command, Stdio},
    time::Duration,
};

pub fn child(legacy: bool) -> Result<()> {
    let mut code = String::new();
    io::stdin().take(128001).read_to_string(&mut code)?;
    if code.chars().count() > 32000 {
        return Err("Sandbox code exceeds 32000 characters".into());
    }
    let json = if legacy {
        crate::lua::legacy(&code)?
    } else {
        python(&code)?
    };
    if json.len() > 256000 {
        return Err("Sandbox result exceeds 256000 bytes".into());
    }
    print!("{json}");
    Ok(())
}

pub fn evaluate(code: &str, legacy: bool) -> Result<String> {
    if code.chars().count() > 32000 {
        return Err("Sandbox code exceeds 32000 characters".into());
    }
    let mut output = tempfile::tempfile()?;
    let mut errors = tempfile::tempfile()?;
    let mut child = Command::new(std::env::current_exe()?)
        .arg(if legacy {
            "--lua-child"
        } else {
            "--monty-child"
        })
        .env_clear()
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(output.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()?;
    let write = child
        .stdin
        .take()
        .ok_or("missing sandbox input")?
        .write_all(code.as_bytes());
    let status = crate::runtime::wait_child(&mut child, 4, "sandbox")?;
    if !status.success() {
        errors.rewind()?;
        let mut bytes = Vec::new();
        errors.take(500).read_to_end(&mut bytes)?;
        return Err(format!("Sandbox failed: {}", String::from_utf8_lossy(&bytes).trim()).into());
    }
    write?;
    output.rewind()?;
    let mut json = String::new();
    output.read_to_string(&mut json)?;
    Ok(json)
}
use monty::MontyRun;
use monty_types::{ObjectRef, PrintWriter, ResourceLimits, ResourceTracker};

fn python(code: &str) -> Result<String> {
    let limit = libc::rlimit {
        rlim_cur: 256 << 20,
        rlim_max: 256 << 20,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let source = format!(
        "def request(operation, arguments=None):\n    return {{'operation': operation, 'arguments': arguments}}\n{code}"
    );
    let mut runner = MontyRun::new(source, "walnut.py", vec![], Default::default())
        .map_err(|e| e.to_string())?;
    let limits = ResourceLimits {
        max_feed_duration: Some(Duration::from_secs(2)),
        max_recursion_depth: 128,
        ..Default::default()
    };
    let value = runner
        .run(vec![], ResourceTracker::new(limits), PrintWriter::Disabled)
        .map_err(|e| e.to_string())?;
    let mut json = String::new();
    encode(value.as_ref(), 0, &mut json)?;
    Ok(json)
}

fn encode(value: ObjectRef<'_>, depth: usize, out: &mut String) -> Result<()> {
    if depth > 12 || out.len() > 256000 {
        return Err("Python result exceeds output limits".into());
    }
    match value.type_name() {
        "NoneType" => out.push_str("null"),
        "bool" => out.push_str(if value.as_bool() == Some(true) {
            "true"
        } else {
            "false"
        }),
        "int" => out.push_str(
            &value
                .as_int()
                .ok_or("integer exceeds SQLite range")?
                .to_string(),
        ),
        "float" => out.push_str(&deser_json::to_string(
            &value
                .as_float()
                .filter(|n| n.is_finite())
                .ok_or("expected a finite number")?,
        )?),
        "str" => {
            let s = value.as_str().ok_or("expected a string")?;
            if s.len() > 256000 {
                return Err("string exceeds output limit".into());
            }
            out.push_str(&deser_json::to_string(&s)?);
        }
        "list" | "tuple" => {
            let items = value.items().ok_or("expected a sequence")?;
            if items.len() > 4000 {
                return Err("sequence exceeds 4000 entries".into());
            }
            out.push('[');
            for (i, item) in items.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                encode(item, depth + 1, out)?;
            }
            out.push(']');
        }
        "dict" => {
            let pairs = value.pairs().ok_or("expected a dictionary")?;
            if pairs.len() > 4000 {
                return Err("dictionary exceeds 4000 entries".into());
            }
            out.push('{');
            for (i, (k, v)) in pairs.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if k.as_str().is_none() {
                    return Err("use string keys".into());
                }
                encode(k, depth + 1, out)?;
                out.push(':');
                encode(v, depth + 1, out)?;
            }
            out.push('}');
        }
        _ => return Err("use a JSON-compatible final expression".into()),
    }
    Ok(())
}
