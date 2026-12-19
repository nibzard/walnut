use crate::wasm::Cursor;

struct Parser<'a> {
    c: Cursor<'a>,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            c: Cursor::new(src.as_bytes()),
        }
    }

    fn eat_digits(&mut self) -> bool {
        let start = self.c.pos;
        while self.c.bytes.get(self.c.pos).is_some_and(u8::is_ascii_digit) {
            self.c.pos += 1;
        }
        self.c.pos > start
    }

    fn eat_ident(&mut self, expected: &str) -> bool {
        self.c.skip_ws();
        let rest = &self.c.bytes[self.c.pos..];
        let eb = expected.as_bytes();
        if rest.len() >= eb.len() && &rest[..eb.len()] == eb {
            let next = rest.get(eb.len()).copied();
            if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != b'_') {
                self.c.pos += eb.len();
                return true;
            }
        }
        false
    }

    fn parse_string(&mut self) -> Option<String> {
        self.c.skip_ws();
        let raw = if matches!(self.c.bytes.get(self.c.pos), Some(b'r' | b'R'))
            && matches!(self.c.bytes.get(self.c.pos + 1), Some(b'\'' | b'"'))
        {
            self.c.pos += 1;
            true
        } else {
            false
        };
        let q = *self.c.bytes.get(self.c.pos)?;
        if q != b'\'' && q != b'"' {
            return None;
        }
        let triple = self.c.bytes.get(self.c.pos..self.c.pos + 3) == Some(&[q, q, q]);
        self.c.pos += if triple { 3 } else { 1 };
        let mut out = String::new();
        while self.c.pos < self.c.bytes.len() {
            if triple {
                if self.c.bytes.get(self.c.pos..self.c.pos + 3) == Some(&[q, q, q]) {
                    self.c.pos += 3;
                    return Some(out);
                }
            } else if self.c.bytes[self.c.pos] == q {
                self.c.pos += 1;
                return Some(out);
            } else if self.c.bytes[self.c.pos] == b'\n' || self.c.bytes[self.c.pos] == b'\r' {
                return None;
            }
            let b = self.c.bytes[self.c.pos];
            if b == b'\\' && !raw {
                self.c.pos += 1;
                let esc = *self.c.bytes.get(self.c.pos)?;
                self.c.pos += 1;
                match esc {
                    b'\\' => out.push('\\'),
                    b'\'' => out.push('\''),
                    b'"' => out.push('"'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'0' => out.push('\0'),
                    b'x' | b'u' => {
                        let width = if esc == b'x' { 2 } else { 4 };
                        let hex =
                            std::str::from_utf8(self.c.bytes.get(self.c.pos..self.c.pos + width)?)
                                .ok()?;
                        let v = u32::from_str_radix(hex, 16).ok()?;
                        out.push(char::from_u32(v)?);
                        self.c.pos += width;
                    }
                    other => {
                        out.push('\\');
                        out.push(other as char);
                    }
                }
            } else {
                let s = std::str::from_utf8(&self.c.bytes[self.c.pos..]).ok()?;
                let ch = s.chars().next()?;
                out.push(ch);
                self.c.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<String> {
        self.c.skip_ws();
        let start = self.c.pos;
        if self.c.bytes.get(self.c.pos) == Some(&b'-') {
            self.c.pos += 1;
        }
        self.eat_digits().then_some(())?;
        let mut is_float = false;
        if self.c.bytes.get(self.c.pos) == Some(&b'.') {
            is_float = true;
            self.c.pos += 1;
            self.eat_digits().then_some(())?;
        }
        if matches!(self.c.bytes.get(self.c.pos), Some(b'e' | b'E')) {
            is_float = true;
            self.c.pos += 1;
            if matches!(self.c.bytes.get(self.c.pos), Some(b'+' | b'-')) {
                self.c.pos += 1;
            }
            self.eat_digits().then_some(())?;
        }
        let next = self.c.bytes.get(self.c.pos).copied();
        if next.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return None;
        }
        let raw = std::str::from_utf8(&self.c.bytes[start..self.c.pos]).ok()?;
        if is_float {
            let v: f64 = raw.parse().ok()?;
            if !v.is_finite() {
                return None;
            }
        } else {
            raw.parse::<i64>().ok()?;
        }
        Some(raw.to_string())
    }

    fn parse_value(&mut self, depth: usize) -> Option<String> {
        if depth > 16 {
            return None;
        }
        let b = self.c.peek()?;
        match b {
            b'\'' | b'"' | b'r' | b'R' => {
                let s = self.parse_string()?;
                deser_json::to_string(&s).ok()
            }
            b'-' | b'0'..=b'9' => self.parse_number(),
            b'[' => self.parse_seq(b'[', b']', depth + 1),
            b'(' => self.parse_seq(b'(', b')', depth + 1),
            b'{' => self.parse_dict(depth + 1),
            _ => {
                if self.eat_ident("None") {
                    Some("null".into())
                } else if self.eat_ident("True") {
                    Some("true".into())
                } else if self.eat_ident("False") {
                    Some("false".into())
                } else if self.eat_ident("request") && self.c.peek() == Some(b'(') {
                    self.parse_request_call(depth + 1)
                } else {
                    None
                }
            }
        }
    }

    fn parse_seq(&mut self, open: u8, close: u8, depth: usize) -> Option<String> {
        if !self.c.eat(&[open]) {
            return None;
        }
        let items = self.parse_list(close, |p| p.parse_value(depth + 1))?;
        if !self.c.eat(&[close]) {
            return None;
        }
        Some(format!("[{}]", items.join(",")))
    }

    fn parse_list(
        &mut self,
        close: u8,
        mut item: impl FnMut(&mut Self) -> Option<String>,
    ) -> Option<Vec<String>> {
        let mut items = Vec::new();
        while self.c.peek()? != close {
            items.push(item(self)?);
            if !self.c.eat(b",") {
                break;
            }
        }
        Some(items)
    }

    fn parse_dict(&mut self, depth: usize) -> Option<String> {
        if !self.c.eat(b"{") {
            return None;
        }
        let mut pairs = Vec::new();
        while self.c.peek()? != b'}' {
            let k = self.parse_string()?;
            if !self.c.eat(b":") {
                return None;
            }
            let v = self.parse_value(depth + 1)?;
            pairs.push(format!("{}:{}", deser_json::to_string(&k).ok()?, v));
            if !self.c.eat(b",") {
                break;
            }
        }
        if !self.c.eat(b"}") {
            return None;
        }
        Some(format!("{{{}}}", pairs.join(",")))
    }

    fn parse_request_call(&mut self, depth: usize) -> Option<String> {
        if !self.c.eat(b"(") {
            return None;
        }
        let op = self.parse_string()?;
        let args = if self.c.eat(b",") {
            if self.c.peek() == Some(b')') {
                "null".to_string()
            } else {
                let v = self.parse_value(depth + 1)?;
                let _ = self.c.eat(b",");
                v
            }
        } else {
            "null".to_string()
        };
        if !self.c.eat(b")") {
            return None;
        }
        Some(format!(
            "{{\"operation\":{},\"arguments\":{args}}}",
            deser_json::to_string(&op).ok()?
        ))
    }
}

pub fn parse_request_expr(code: &str) -> Option<String> {
    let mut p = Parser::new(code.trim());
    let json = match p.c.peek()? {
        b'[' => {
            if !p.c.eat(b"[") {
                return None;
            }
            let items = p.parse_list(b']', |p| {
                p.eat_ident("request").then_some(())?;
                p.parse_request_call(1)
            })?;
            if !p.c.eat(b"]") {
                return None;
            }
            format!("[{}]", items.join(","))
        }
        _ => {
            if !p.eat_ident("request") {
                return None;
            }
            p.parse_request_call(1)?
        }
    };
    p.c.skip_ws();
    if p.c.pos == p.c.bytes.len() {
        Some(json)
    } else {
        None
    }
}
