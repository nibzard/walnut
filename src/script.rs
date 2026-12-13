use crate::Result;
use monty::{Dump, MontyRun, RunProgress, Session, SessionRef, dump};
use monty_types::{MontyObject, ObjectRef, PrintWriter, ResourceLimits, ResourceTracker};
use std::os::unix::process::CommandExt;
use std::{
    io::{self, Read, Seek, Write},
    process::Command,
    time::Duration,
};

const MAX_SNAPSHOT: usize = 4_194_304;
const PRELUDE: &str = "def request(operation, arguments=None):\n    return {'operation': operation, 'arguments': arguments}\ndef read(path, offset=0, size=None):\n    import base64\n    args = {'path': path, 'offset': offset}\n    if size is not None:\n        args['size'] = size\n    data = host('read_bytes', args)\n    if not data.startswith('bytes:'):\n        raise ValueError(data)\n    return base64.b64decode(data[6:])\n";

fn lines(error: &str) -> String {
    static LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"File "walnut\.py", line (\d+)"#).unwrap()
    });
    let offset = PRELUDE.matches('\n').count();
    LINE.replace_all(error, |c: &regex::Captures| match c[1].parse::<usize>() {
        Ok(n) if n > offset => format!("File \"walnut.py\", line {}", n - offset),
        _ => "File \"walnut.py\", helper".to_string(),
    })
    .into_owned()
}

pub enum Step {
    Finished(String),
    Call(String, Vec<u8>),
}

fn frame(writer: &mut impl Write, body: &[u8]) -> Result<()> {
    writer.write_all(&u32::try_from(body.len())?.to_le_bytes())?;
    writer.write_all(body)?;
    Ok(())
}

fn read_frame(reader: &mut impl Read, max: usize) -> Result<Vec<u8>> {
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if len > max {
        return Err("sandbox frame too large".into());
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    Ok(body)
}

pub fn child(resuming: bool) -> Result<()> {
    let limit = libc::rlimit {
        rlim_cur: 256 << 20,
        rlim_max: 256 << 20,
    };
    if unsafe { libc::setrlimit(libc::RLIMIT_AS, &limit) } != 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut input = io::stdin().lock();
    let progress = if resuming {
        let bytes = read_frame(&mut input, MAX_SNAPSHOT)?;
        let result = String::from_utf8(read_frame(&mut input, 256000)?)?;
        let Session::Running(state) = Dump::load(&bytes)?.state else {
            return Err("expected a running script".into());
        };
        let call = state.into_function_call().ok_or("expected a host call")?;
        call.resume(MontyObject::string(result), PrintWriter::Disabled)
            .map_err(|e| lines(&e.to_string()))?
    } else {
        let mut code = String::new();
        input.take(128001).read_to_string(&mut code)?;
        if code.chars().count() > 32000 {
            return Err("Sandbox code exceeds 32000 characters".into());
        }
        let source = format!("{PRELUDE}{code}");
        let runner = MontyRun::new(source, "walnut.py", vec!["host".into()], Default::default())
            .map_err(|e| lines(&e.to_string()))?;
        let limits = ResourceLimits {
            max_feed_duration: Some(Duration::from_secs(2)),
            max_recursion_depth: 128,
            ..Default::default()
        };
        runner
            .start(
                vec![MontyObject::function("host", None)],
                ResourceTracker::new(limits),
                PrintWriter::Disabled,
            )
            .map_err(|e| lines(&e.to_string()))?
    };
    let mut json = String::new();
    match &progress {
        RunProgress::Complete(value) => encode(value.as_ref(), 0, &mut json)?,
        RunProgress::FunctionCall(call)
            if call.function_name == "host" && call.object_id.is_none() =>
        {
            if call.args.args().len() != 2 || call.args.kwargs().len() != 0 {
                return Err("use host(operation, arguments)".into());
            }
            let op = call
                .args
                .arg(0)
                .and_then(|v| v.as_str())
                .ok_or("expected an operation name")?;
            let args = call.args.arg(1).ok_or("missing arguments")?;
            if args.type_name() != "dict" {
                return Err("expected a dictionary of host arguments".into());
            }
            json = format!(
                "{{\"operation\":{},\"arguments\":",
                deser_json::to_string(&op)?
            );
            encode(args, 0, &mut json)?;
            json.push('}');
        }
        RunProgress::NameLookup(lookup) => {
            return Err(format!("unknown name {}", lookup.name).into());
        }
        _ => {
            return Err(
                "direct operating system access, external modules and async calls are disabled"
                    .into(),
            );
        }
    }
    if json.len() > 256000 {
        return Err("Sandbox result exceeds 256000 bytes".into());
    }
    if matches!(progress, RunProgress::FunctionCall(_)) {
        let bytes = dump("walnut.py", None, &[], SessionRef::Running(&progress))?;
        if bytes.len() > MAX_SNAPSHOT {
            return Err("Monty snapshot exceeds 4 MiB".into());
        }
        let mut out = io::stdout().lock();
        out.write_all(&[0])?;
        frame(&mut out, json.as_bytes())?;
        frame(&mut out, &bytes)?;
    } else {
        print!("{json}");
    }
    Ok(())
}

pub fn evaluate(code: &str, resume: Option<(&[u8], &str)>) -> Result<Step> {
    if code.chars().count() > 32000 {
        return Err("Sandbox code exceeds 32000 characters".into());
    }
    let mut input = tempfile::tempfile()?;
    if let Some((bytes, result)) = resume {
        frame(&mut input, bytes)?;
        frame(&mut input, result.as_bytes())?;
    } else {
        input.write_all(code.as_bytes())?;
    }
    input.rewind()?;
    let mut output = tempfile::tempfile()?;
    let mut errors = tempfile::tempfile()?;
    #[cfg(target_os = "linux")]
    let executable = "/proc/self/exe";
    #[cfg(not(target_os = "linux"))]
    let executable = std::env::current_exe()?;
    let mut child = Command::new(executable)
        .arg(if resume.is_some() {
            "--monty-resume"
        } else {
            "--monty-child"
        })
        .env_clear()
        .process_group(0)
        .stdin(input)
        .stdout(output.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()?;
    let status = crate::runtime::wait_child(&mut child, 4, "sandbox")?;
    if !status.success() {
        errors.rewind()?;
        let mut bytes = Vec::new();
        errors.take(500).read_to_end(&mut bytes)?;
        return Err(format!("Sandbox failed: {}", String::from_utf8_lossy(&bytes).trim()).into());
    }
    output.rewind()?;
    let mut tag = [0];
    output.read_exact(&mut tag)?;
    if tag[0] == 0 {
        return Ok(Step::Call(
            String::from_utf8(read_frame(&mut output, 256000)?)?,
            read_frame(&mut output, MAX_SNAPSHOT)?,
        ));
    }
    output.rewind()?;
    let mut json = String::new();
    output.read_to_string(&mut json)?;
    Ok(Step::Finished(json))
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
