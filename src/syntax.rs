use crate::{Result, local};
use std::{
    fs::File,
    io::{Read, Seek},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
};

const PYTHON: &str = "import sys
try:
    compile(sys.stdin.buffer.read(), sys.argv[1], 'exec', dont_inherit=True)
except (SyntaxError, ValueError) as e:
    sys.exit(f'line {getattr(e, \"lineno\", None)}: {getattr(e, \"msg\", e)}')";

struct Checker {
    argv: Vec<&'static str>,
    copy: &'static str,
    valid: &'static str,
}

fn checker(name: &str, text: &str) -> Option<Checker> {
    let (_, extension) = name.rsplit_once('.')?;
    let module = || {
        text.lines()
            .any(|line| line.starts_with("import ") || line.starts_with("export "))
    };
    let (argv, copy, valid) = match extension {
        "py" => (vec!["python3", "-I", "-c", PYTHON, "file"], "check.py", ""),
        "rs" => (vec!["rustfmt", "--edition", "2024"], "check.rs", ""),
        "sh" | "bash" => (vec!["bash", "-n"], "check.sh", ""),
        "go" => (vec!["gofmt", "-e"], "check.go", "package p\n"),
        "mjs" => (vec!["node", "--check", "check.mjs"], "check.mjs", ""),
        "js" if module() => (vec!["node", "--check", "check.mjs"], "check.mjs", ""),
        "js" | "cjs" => (vec!["node", "--check", "check.cjs"], "check.cjs", ""),
        _ => return None,
    };
    Some(Checker { argv, copy, valid })
}

impl Checker {
    fn errors(&self, text: &str) -> Result<Option<String>> {
        let folder = tempfile::tempdir()?;
        let copy = folder.path().join(self.copy);
        std::fs::write(&copy, text)?;
        let mut errors = tempfile::tempfile()?;
        let mut command = Command::new(self.argv[0]);
        command
            .args(&self.argv[1..])
            .current_dir(folder.path())
            .env_clear()
            .process_group(0)
            .stdin(File::open(&copy)?)
            .stdout(Stdio::null())
            .stderr(errors.try_clone()?);
        for key in ["PATH", "HOME", "RUSTUP_HOME", "CARGO_HOME"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        let status = crate::runtime::wait_child(&mut command.spawn()?, 5, "syntax check")?;
        if status.success() {
            return Ok(None);
        }
        if status.code().is_none() {
            return Err("the checker stopped".into());
        }
        errors.rewind()?;
        let mut data = Vec::new();
        errors.take(4000).read_to_end(&mut data)?;
        let path = copy.to_string_lossy().into_owned();
        let output = String::from_utf8_lossy(&data)
            .replace(&path, "file")
            .replace(self.copy, "file");
        if output.contains("error[internal]") {
            return Err("the formatter failed".into());
        }
        let lines: Vec<&str> = output
            .lines()
            .filter(|line| {
                !line.trim().is_empty()
                    && !line.starts_with("    at ")
                    && !line.starts_with("Node.js v")
            })
            .collect();
        Ok(Some(local::clip(&lines.join("\n"), 600).to_string()))
    }

    fn confirmed(&self, text: &str) -> Option<String> {
        let errors = self.errors(text).ok()??;
        self.errors(self.valid).ok()?.is_none().then_some(errors)
    }
}

fn json(text: &str) -> Option<String> {
    let db = rusqlite::Connection::open_in_memory().ok()?;
    let (valid, at): (bool, i64) = db
        .query_row(
            "SELECT json_valid(?1), json_error_position(?1)",
            [text],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok()?;
    if valid {
        return None;
    }
    if at == 0 {
        return Some("valid JSON5 but not strict JSON".into());
    }
    let line = text
        .chars()
        .take(at as usize - 1)
        .filter(|c| *c == '\n')
        .count()
        + 1;
    Some(format!("line {line}: malformed JSON"))
}

fn errors(name: &str, text: &str) -> Option<String> {
    if name.ends_with(".json") {
        let comments = name.starts_with("tsconfig") || name.starts_with("jsconfig");
        return json(text).filter(|e| !comments || e.starts_with("line"));
    }
    checker(name, text)?.confirmed(text)
}

pub fn note(name: &str, before: Option<&str>, after: &str) -> String {
    let Some(found) = errors(name, after) else {
        return String::new();
    };
    let earlier = if before.is_some_and(|text| errors(name, text).is_some()) {
        " The file also failed before this edit."
    } else {
        ""
    };
    format!("\nSyntax check failed.{earlier}\n{found}")
}
