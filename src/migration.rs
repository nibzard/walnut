use regex::Regex;
use std::sync::LazyLock;

struct Parser<'a>(&'a str);

impl Parser<'_> {
    fn take(&mut self, s: &str) -> bool {
        if let Some(rest) = self.0.trim_start().strip_prefix(s) {
            self.0 = rest;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Option<String> {
        if depth > 16 {
            return None;
        }
        static FIELD: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^([a-zA-Z_]\w*)\s*=").unwrap());
        static ATOM: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r#"^(?:'[^'\\\r\n]*'|"[^"\\\r\n]*"|true|false|-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?)"#,
            )
            .unwrap()
        });
        if self.take("{") {
            let mut fields = Vec::new();
            let map = FIELD.is_match(self.0.trim_start()) || self.0.trim_start().starts_with('}');
            while !self.take("}") {
                let prefix = if map {
                    let s = self.0.trim_start();
                    let caps = FIELD.captures(s)?;
                    self.0 = &s[caps.get(0)?.end()..];
                    format!("\"{}\":", &caps[1])
                } else {
                    String::new()
                };
                fields.push(prefix + &self.value(depth + 1)?);
                if !self.take(",") {
                    if !self.take("}") {
                        return None;
                    }
                    break;
                }
            }
            let items = fields.join(",");
            return Some(if map {
                format!("{{{items}}}")
            } else {
                format!("[{items}]")
            });
        }
        let s = self.0.trim_start();
        let atom = ATOM.find(s)?.as_str();
        self.0 = &s[atom.len()..];
        Some(
            match atom {
                "true" => "True",
                "false" => "False",
                s => s,
            }
            .into(),
        )
    }
}

pub fn translate(code: &str) -> Option<String> {
    if code.len() > 32000 || code.contains("--") {
        return None;
    }
    let s = code
        .trim()
        .strip_prefix("return")?
        .strip_prefix(char::is_whitespace)?
        .trim();
    static MATH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[0-9]{1,6}(?:\s*[-+*]\s*[0-9]{1,6}){1,2}$").unwrap());
    if MATH.is_match(s) {
        return Some(s.into());
    }
    let mut p = Parser(s);
    let result = if p.take("request") {
        if !p.take("(") || !p.0.trim_start().starts_with(['\'', '"']) {
            return None;
        }
        let op = p.value(0)?;
        if !p.take(",") || !p.0.trim_start().starts_with('{') {
            return None;
        }
        let args = p.value(0)?;
        if !p.take(")") || !args.starts_with('{') {
            return None;
        }
        format!("request({op},{args})")
    } else {
        p.value(0)?
    };
    p.0.trim().is_empty().then_some(result)
}

pub fn saved(db: &rusqlite::Connection) -> crate::Result<()> {
    let rows=db.prepare("SELECT skill,body FROM skills WHERE section='lua' AND skill NOT IN (SELECT skill FROM skills WHERE section='python')")?
        .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (skill, body) in rows {
        if let Some(code) = translate(&body) {
            db.execute(
                "INSERT OR IGNORE INTO _legacy_skills VALUES (?,?)",
                [&skill, &body],
            )?;
            db.execute(
                "UPDATE skills SET section='python',body=? WHERE skill=? AND section='lua'",
                [code, skill],
            )?;
        }
    }
    Ok(())
}
