use crate::Result;
use crate::wasm::{
    Cursor, DEFAULT_FUEL, DEFAULT_MEMORY, compile_wat_or_wasm, precompile_wasm,
    run_pure_json_cached, sync_registry,
};
use regex::Regex;
use rusqlite::{Connection, params};
use std::{fs, process::Command, sync::LazyLock};

#[derive(Clone, Copy)]
enum AggKind {
    Sum,
    Count,
    Min,
    Max,
}

#[derive(Clone, Copy)]
enum MapKind {
    One,
    Identity,
    Square,
    Abs,
    Mul(i64),
    Add(i64),
    FloorDiv(i64),
    Mod(i64),
}

pub struct Tier2Plan {
    agg: AggKind,
    map: MapKind,
    op: Option<&'static str>,
    pub sql: String,
}

impl Tier2Plan {
    pub fn has_filter(&self) -> bool {
        self.op.is_some()
    }
}

pub struct CompiledArtifact {
    pub abi: &'static str,
    pub source_lang: &'static str,
    pub wasm: Vec<u8>,
    pub sql: Option<String>,
    pub has_filter: bool,
}

const HEAP: &str = r#"(memory (export "memory") 16 256)
  (global $heap (mut i32) (i32.const 65536))
  (func (export "alloc") (param i32) (result i32) (local i32)
    (local.set 1 (global.get $heap))
    (global.set $heap (i32.add (global.get $heap) (local.get 0)))
    (local.get 1))"#;

const MATH: &str = r#"
  (func $py_div (param i64 i64) (result i64) (local i64 i64)
    (local.set 2 (i64.div_s (local.get 0) (local.get 1)))
    (local.set 3 (i64.rem_s (local.get 0) (local.get 1)))
    (if (i32.and (i64.ne (local.get 3) (i64.const 0)) (i32.ne (i64.lt_s (local.get 3) (i64.const 0)) (i64.lt_s (local.get 1) (i64.const 0))))
      (then (local.set 2 (i64.sub (local.get 2) (i64.const 1)))))
    (local.get 2))
  (func $py_mod (param i64 i64) (result i64) (local i64)
    (local.set 2 (i64.rem_s (local.get 0) (local.get 1)))
    (if (i32.and (i64.ne (local.get 2) (i64.const 0)) (i32.ne (i64.lt_s (local.get 2) (i64.const 0)) (i64.lt_s (local.get 1) (i64.const 0))))
      (then (local.set 2 (i64.add (local.get 2) (local.get 1)))))
    (local.get 2))
  (func $add (param i64 i64) (result i64) (local i64)
    (local.set 2 (i64.add (local.get 0) (local.get 1)))
    (if (i64.lt_s (i64.and (i64.xor (local.get 0) (local.get 2)) (i64.xor (local.get 1) (local.get 2))) (i64.const 0))
      (then unreachable))
    (local.get 2))
  (func $sub (param i64 i64) (result i64) (local i64)
    (local.set 2 (i64.sub (local.get 0) (local.get 1)))
    (if (i64.lt_s (i64.and (i64.xor (local.get 0) (local.get 1)) (i64.xor (local.get 0) (local.get 2))) (i64.const 0))
      (then unreachable))
    (local.get 2))
  (func $mul (param i64 i64) (result i64) (local i64 i32)
    (local.set 2 (i64.mul (local.get 0) (local.get 1)))
    (local.set 3 (if (result i32) (i64.ne (local.get 0) (i64.const 0))
      (then (i64.ne (i64.div_s (local.get 2) (local.get 0)) (local.get 1)))
      (else (i32.const 0))))
    (if (local.get 3) (then unreachable))
    (local.get 2))
  (func $min (param i64 i64) (result i64)
    (select (local.get 0) (local.get 1) (i64.lt_s (local.get 0) (local.get 1))))
  (func $max (param i64 i64) (result i64)
    (select (local.get 0) (local.get 1) (i64.gt_s (local.get 0) (local.get 1))))"#;

const FILTER_AGG: &str = r#"
  (func (export "run") (param i32 i32) (result i64)
    (local $end i32) (local $pos i32) (local $neg i32) (local $first i32) (local $ch i32)
    (local $out_start i32) (local $out_end i32) (local $digit i32) (local $has i32)
    (local $val i64) (local $limit i64) (local $acc i64) (local $magnitude i64) (local $mapped i64)
    (local.set $end (i32.add (local.get 0) (local.get 1)))
    (local.set $pos (local.get 0))
    (local.set $first (i32.const {first}))
    (block $done
      (loop $next
        (br_if $done (i32.ge_u (local.get $pos) (local.get $end)))
        (local.set $ch (i32.load8_u (local.get $pos)))
        (if (i32.or (i32.eq (local.get $ch) (i32.const 45))
                    (i32.and (i32.ge_u (local.get $ch) (i32.const 48)) (i32.le_u (local.get $ch) (i32.const 57))))
          (then
            (local.set $neg (i32.const 0))
            (local.set $val (i64.const 0))
            (if (i32.eq (local.get $ch) (i32.const 45))
              (then (local.set $neg (i32.const 1)) (local.set $pos (i32.add (local.get $pos) (i32.const 1)))))
            (block $digits
              (loop $more
                (br_if $digits (i32.ge_u (local.get $pos) (local.get $end)))
                (local.set $ch (i32.load8_u (local.get $pos)))
                (br_if $digits (i32.or (i32.lt_u (local.get $ch) (i32.const 48)) (i32.gt_u (local.get $ch) (i32.const 57))))
                (local.set $val (call $mul (local.get $val) (i64.const 10)))
                (local.set $val (call $add (local.get $val) (i64.extend_i32_u (i32.sub (local.get $ch) (i32.const 48)))))
                (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
                (br $more)))
            (if (local.get $neg) (then (local.set $val (call $sub (i64.const 0) (local.get $val)))))
            (if (i32.eqz (local.get $first))
              (then (local.set $limit (local.get $val)) (local.set $first (i32.const 1)))
              (else {keep} (if (then (local.set $mapped {map}) {acc} (local.set $has (i32.const 1))))))
            (br $next)))
        (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
        (br $next)))
    {empty}
    (local.set $out_end (i32.const 32800))
    (local.set $out_start (i32.const 32800))
    (if (i64.eqz (local.get $acc))
      (then
        (local.set $out_start (i32.sub (local.get $out_start) (i32.const 1)))
        (i32.store8 (local.get $out_start) (i32.const 48)))
      (else
        (local.set $neg (i64.lt_s (local.get $acc) (i64.const 0)))
        (local.set $magnitude (if (result i64) (local.get $neg)
          (then (call $sub (i64.const 0) (local.get $acc)))
          (else (local.get $acc))))
        (block $digits_left
          (loop $next_digit
            (br_if $digits_left (i64.eqz (local.get $magnitude)))
            (local.set $digit (i32.add (i32.wrap_i64 (i64.rem_u (local.get $magnitude) (i64.const 10))) (i32.const 48)))
            (local.set $out_start (i32.sub (local.get $out_start) (i32.const 1)))
            (i32.store8 (local.get $out_start) (local.get $digit))
            (local.set $magnitude (i64.div_u (local.get $magnitude) (i64.const 10)))
            (br $next_digit)))
        (if (local.get $neg)
          (then
            (local.set $out_start (i32.sub (local.get $out_start) (i32.const 1)))
            (i32.store8 (local.get $out_start) (i32.const 45))))))
    (i64.or (i64.shl (i64.extend_i32_u (local.get $out_start)) (i64.const 32))
            (i64.extend_i32_u (i32.sub (local.get $out_end) (local.get $out_start)))))"#;

const PICK: &str = "(if (i32.eqz (local.get $has)) (then (local.set $acc (local.get $mapped))) (else (local.set $acc (call ${pick} (local.get $mapped) (local.get $acc)))))";

const EMPTY: &str = "(if (i32.eqz (local.get $has)) (then unreachable))";

fn cmp_op(op: &str) -> Option<&'static str> {
    match op {
        ">" => Some("gt_s"),
        ">=" => Some("ge_s"),
        "<" => Some("lt_s"),
        "<=" => Some("le_s"),
        "==" => Some("eq"),
        "!=" => Some("ne"),
        _ => None,
    }
}

fn parse_map_expr(raw: &str, var: &str) -> Option<MapKind> {
    let expr = raw.replace(' ', "");
    let v = format!("int({var})");
    if expr == "1" {
        return Some(MapKind::One);
    }
    if expr == v {
        return Some(MapKind::Identity);
    }
    if [format!("{v}**2"), format!("{v}*{v}")].contains(&expr) {
        return Some(MapKind::Square);
    }
    if expr == format!("abs({v})") {
        return Some(MapKind::Abs);
    }
    let lead = |op: &str| {
        expr.strip_prefix(&format!("{v}{op}"))
            .and_then(|k| k.parse().ok())
    };
    let trail = |op: &str| {
        expr.strip_suffix(&format!("{op}{v}"))
            .and_then(|k| k.parse().ok())
    };
    lead("*")
        .map(MapKind::Mul)
        .or_else(|| trail("*").map(MapKind::Mul))
        .or_else(|| lead("+").map(MapKind::Add))
        .or_else(|| trail("+").map(MapKind::Add))
        .or_else(|| lead("-").map(|k| MapKind::Add(-k)))
        .or_else(|| lead("//").filter(|k| *k != 0).map(MapKind::FloorDiv))
        .or_else(|| lead("%").filter(|k| *k != 0).map(MapKind::Mod))
}

fn parse_src_sql(src: &str) -> Option<String> {
    static SOURCES: LazyLock<[Regex; 2]> = LazyLock::new(|| {
        [
            r#"(?s)^host\(\s*['"]reads['"]\s*,\s*\{\s*['"]code['"]\s*:\s*(['"])(.*?)(['"])\s*\}\s*\)\.splitlines\(\)\s*\[\s*1\s*:\s*\]$"#,
            r#"(?s)^walnut\.reads\(\s*(['"])(.*?)(['"])\s*\)\.splitlines\(\)\s*\[\s*1\s*:\s*\]$"#,
        ]
        .map(|pattern| Regex::new(pattern).unwrap())
    });
    let src = src.trim();
    SOURCES.iter().find_map(|re| {
        let c = re.captures(src)?;
        (c[1] == c[3]).then(|| c[2].to_string())
    })
}

pub fn parse_python_sql_tier2(code: &str) -> Option<Tier2Plan> {
    static AGGREGATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?s)^(.+?)\s+for\s+([a-zA-Z_]\w*)\s+in\s+(.+?)(?:\s+if\s+int\(\s*([a-zA-Z_]\w*)\s*\)\s*(>=|<=|==|!=|>|<)\s*value)?$",
        )
        .unwrap()
    });
    let body = |head: &str, brackets: bool| {
        let text = code.trim().strip_prefix(head)?.strip_suffix(')')?.trim();
        let inner = if brackets {
            text.strip_prefix('[')?.strip_suffix(']')?
        } else {
            text.strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(text)
        };
        Some(inner.trim())
    };
    let (agg, body) = [
        ("sum(", AggKind::Sum),
        ("min(", AggKind::Min),
        ("max(", AggKind::Max),
    ]
    .into_iter()
    .find_map(|(head, agg)| Some((agg, body(head, false)?)))
    .or_else(|| Some((AggKind::Count, body("len(", true)?)))?;
    let c = AGGREGATE.captures(body)?;
    let var = c[2].to_string();
    if c.get(4).is_some_and(|m| m.as_str() != var) {
        return None;
    }
    Some(Tier2Plan {
        agg,
        map: if matches!(agg, AggKind::Count) {
            MapKind::One
        } else {
            parse_map_expr(&c[1], &var)?
        },
        op: c.get(5).and_then(|m| cmp_op(m.as_str())),
        sql: parse_src_sql(&c[3])?,
    })
}

fn filter_agg_kernel(plan: &Tier2Plan) -> Result<Vec<u8>> {
    let scaled =
        |op: &'static str, k: i64| format!("(call ${op} (local.get $val) (i64.const {k}))");
    let map = match plan.map {
        MapKind::One => "(i64.const 1)".to_owned(),
        MapKind::Identity => "(local.get $val)".to_owned(),
        MapKind::Square => "(call $mul (local.get $val) (local.get $val))".to_owned(),
        MapKind::Abs => "(select (call $sub (i64.const 0) (local.get $val)) (local.get $val) (i64.lt_s (local.get $val) (i64.const 0)))".to_owned(),
        MapKind::Mul(k) => scaled("mul", k),
        MapKind::Add(k) => scaled("add", k),
        MapKind::FloorDiv(k) => scaled("py_div", k),
        MapKind::Mod(k) => scaled("py_mod", k),
    };
    let (acc, empty) = if let Some(pick) = match plan.agg {
        AggKind::Min => Some("min"),
        AggKind::Max => Some("max"),
        _ => None,
    } {
        (PICK.replace("{pick}", pick), EMPTY)
    } else {
        (
            "(local.set $acc (call $add (local.get $acc) (local.get $mapped)))".to_owned(),
            "",
        )
    };
    let keep = match plan.op {
        Some(op) => format!("(i64.{op} (local.get $val) (local.get $limit))"),
        None => "(i32.const 1)".to_owned(),
    };
    let run = FILTER_AGG
        .replace("{first}", &u8::from(plan.op.is_none()).to_string())
        .replace("{keep}", &keep)
        .replace("{map}", &map)
        .replace("{acc}", &acc)
        .replace("{empty}", empty);
    compile_wat_or_wasm(format!("(module {HEAP}{MATH}{run})").as_bytes())
}

struct ScalarParser<'a> {
    c: Cursor<'a>,
    temporaries: u32,
}

impl<'a> ScalarParser<'a> {
    fn operator(&mut self, tokens: &[(&str, &'static str)]) -> Option<&'static str> {
        self.c.skip_ws();
        let (token, op) = tokens
            .iter()
            .find(|(token, _)| self.c.bytes[self.c.pos..].starts_with(token.as_bytes()))?;
        self.c.pos += token.len();
        Some(op)
    }

    fn temporary(&mut self) -> u32 {
        self.temporaries += 1;
        self.temporaries
    }

    fn add(&mut self, out: &mut String) -> Option<()> {
        self.mul(out)?;
        while let Some(op) = self.operator(&[("+", "add"), ("-", "sub")]) {
            self.mul(out)?;
            out.push_str(&format!("call ${op} "));
        }
        Some(())
    }

    fn mul(&mut self, out: &mut String) -> Option<()> {
        self.unary(out)?;
        loop {
            self.c.skip_ws();
            if self.c.bytes[self.c.pos..].starts_with(b"**") {
                return Some(());
            }
            let Some(op) = self.operator(&[("//", "py_div"), ("*", "mul"), ("%", "py_mod")]) else {
                return Some(());
            };
            self.unary(out)?;
            out.push_str(&format!("call ${op} "));
        }
    }

    fn unary(&mut self, out: &mut String) -> Option<()> {
        if self.c.eat(b"-") {
            out.push_str("i64.const 0 ");
            self.unary(out)?;
            out.push_str("call $sub ");
            return Some(());
        }
        if self.c.eat(b"+") {
            return self.unary(out);
        }
        self.power(out)
    }

    fn power(&mut self, out: &mut String) -> Option<()> {
        self.atom(out)?;
        if !self.c.eat(b"**") {
            return Some(());
        }
        self.c.skip_ws();
        if !self.c.eat(b"2") {
            return None;
        }
        self.c.skip_ws();
        if self.c.pos < self.c.bytes.len() && self.c.bytes[self.c.pos].is_ascii_digit() {
            return None;
        }
        let t = self.temporary();
        out.push_str(&format!("local.tee {t} local.get {t} call $mul "));
        Some(())
    }

    fn atom(&mut self, out: &mut String) -> Option<()> {
        if self.c.eat(b"(") {
            self.add(out)?;
            return self.c.eat(b")").then_some(());
        }
        let start = self.c.pos;
        while self.c.bytes.get(self.c.pos).is_some_and(u8::is_ascii_digit) {
            self.c.pos += 1;
        }
        if self.c.pos > start {
            if self.c.pos < self.c.bytes.len()
                && matches!(self.c.bytes[self.c.pos], b'.' | b'e' | b'E')
            {
                return None;
            }
            let number: i64 = std::str::from_utf8(&self.c.bytes[start..self.c.pos])
                .ok()?
                .parse()
                .ok()?;
            out.push_str(&format!("i64.const {number} "));
            return Some(());
        }
        let (op, arity) = match self.c.ident()? {
            "value" => {
                out.push_str("local.get 0 ");
                return Some(());
            }
            "abs" => ("sub", 1),
            "min" => ("min", 2),
            "max" => ("max", 2),
            _ => return None,
        };
        if !self.c.eat(b"(") {
            return None;
        }
        self.add(out)?;
        if arity == 2 {
            if !self.c.eat(b",") {
                return None;
            }
            self.add(out)?;
        }
        if !self.c.eat(b")") {
            return None;
        }
        if arity == 1 {
            let t = self.temporary();
            out.push_str(&format!(
                "local.set {t} i64.const 0 local.get {t} call ${op} local.get {t} local.get {t} i64.const 0 i64.lt_s select "
            ));
        } else {
            out.push_str(&format!("call ${op} "));
        }
        Some(())
    }
}

fn scalar_kernel(code: &str) -> Result<Option<Vec<u8>>> {
    let mut parser = ScalarParser {
        c: Cursor::new(code.trim().as_bytes()),
        temporaries: 0,
    };
    let mut body = String::new();
    let parsed = parser.add(&mut body);
    parser.c.skip_ws();
    if parsed.is_none() || parser.c.pos != parser.c.bytes.len() {
        return Ok(None);
    }
    let locals = " (local i64)".repeat(parser.temporaries as usize);
    Ok(Some(compile_wat_or_wasm(
        format!("(module {MATH} (func (export \"run\") (param i64) (result i64){locals} {body}))")
            .as_bytes(),
    )?))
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
                let has_filter = plan.has_filter();
                return Ok(Some(CompiledArtifact {
                    abi: "udf-json-v1",
                    source_lang: "python-tier2",
                    wasm: filter_agg_kernel(&plan)?,
                    sql: Some(plan.sql),
                    has_filter,
                }));
            }
            let Some(wasm) = scalar_kernel(code)? else {
                return Ok(None);
            };
            Ok(Some(CompiledArtifact {
                abi: "udf-json-v1",
                source_lang: "python-tier2",
                wasm,
                sql: None,
                has_filter: false,
            }))
        }
        _ => Ok(None),
    }
}

fn build_rows_array_input(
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
    source: Option<&str>,
    schema_hash: &str,
    wasm: &[u8],
) -> Result<String> {
    let digest = crate::sha256(wasm);
    let pre = precompile_wasm(wasm);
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
            pre.as_ref().map(|p| p.1.as_slice()),
            pre.as_ref().map(|p| p.0.as_str()),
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
        Some(code),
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

pub fn execute_artifact_cached(
    wasm: &[u8],
    precompiled: Option<&(String, Vec<u8>)>,
    sql: Option<&str>,
    has_filter: bool,
    rows_output: Option<&str>,
    input_json: &str,
) -> Result<String> {
    let payload = match (sql, rows_output) {
        (Some(_), Some(rows)) => build_rows_array_input(input_json, rows, has_filter)?,
        _ => input_json.to_string(),
    };
    run_pure_json_cached(wasm, precompiled, "run", &payload)
}
