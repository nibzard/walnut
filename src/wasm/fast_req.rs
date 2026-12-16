struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn eat(&mut self, b: u8) -> bool {
        if self.peek() == Some(b) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_ident(&mut self, expected: &str) -> bool {
        self.skip_ws();
        let rest = &self.bytes[self.pos..];
        let eb = expected.as_bytes();
        if rest.len() >= eb.len() && &rest[..eb.len()] == eb {
            let next = rest.get(eb.len()).copied();
            if next.is_none_or(|c| !c.is_ascii_alphanumeric() && c != b'_') {
                self.pos += eb.len();
                return true;
            }
        }
        false
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        let raw = if matches!(self.bytes.get(self.pos), Some(b'r' | b'R'))
            && matches!(self.bytes.get(self.pos + 1), Some(b'\'' | b'"'))
        {
            self.pos += 1;
            true
        } else {
            false
        };
        let q = *self.bytes.get(self.pos)?;
        if q != b'\'' && q != b'"' {
            return None;
        }
        let triple = self.bytes.get(self.pos..self.pos + 3) == Some(&[q, q, q]);
        self.pos += if triple { 3 } else { 1 };
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            if triple {
                if self.bytes.get(self.pos..self.pos + 3) == Some(&[q, q, q]) {
                    self.pos += 3;
                    return Some(out);
                }
            } else if self.bytes[self.pos] == q {
                self.pos += 1;
                return Some(out);
            } else if self.bytes[self.pos] == b'\n' || self.bytes[self.pos] == b'\r' {
                return None;
            }
            let b = self.bytes[self.pos];
            if b == b'\\' && !raw {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'\\' => out.push('\\'),
                    b'\'' => out.push('\''),
                    b'"' => out.push('"'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'0' => out.push('\0'),
                    b'x' => {
                        let hex =
                            std::str::from_utf8(self.bytes.get(self.pos..self.pos + 2)?).ok()?;
                        let v = u32::from_str_radix(hex, 16).ok()?;
                        out.push(char::from_u32(v)?);
                        self.pos += 2;
                    }
                    b'u' => {
                        let hex =
                            std::str::from_utf8(self.bytes.get(self.pos..self.pos + 4)?).ok()?;
                        let v = u32::from_str_radix(hex, 16).ok()?;
                        out.push(char::from_u32(v)?);
                        self.pos += 4;
                    }
                    other => {
                        out.push('\\');
                        out.push(other as char);
                    }
                }
            } else {
                let s = std::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                let ch = s.chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return None;
        }
        let mut is_float = false;
        if self.bytes.get(self.pos) == Some(&b'.') {
            is_float = true;
            self.pos += 1;
            let fstart = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == fstart {
                return None;
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let estart = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == estart {
                return None;
            }
        }
        let next = self.bytes.get(self.pos).copied();
        if next.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return None;
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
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
        let b = self.peek()?;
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
                } else if self.eat_ident("request") && self.peek() == Some(b'(') {
                    self.parse_request_call(depth + 1)
                } else {
                    None
                }
            }
        }
    }

    fn parse_seq(&mut self, open: u8, close: u8, depth: usize) -> Option<String> {
        if !self.eat(open) {
            return None;
        }
        let mut items = Vec::new();
        while self.peek()? != close {
            items.push(self.parse_value(depth + 1)?);
            if !self.eat(b',') {
                break;
            }
        }
        if !self.eat(close) {
            return None;
        }
        Some(format!("[{}]", items.join(",")))
    }

    fn parse_dict(&mut self, depth: usize) -> Option<String> {
        if !self.eat(b'{') {
            return None;
        }
        let mut pairs = Vec::new();
        while self.peek()? != b'}' {
            let k = self.parse_string()?;
            if !self.eat(b':') {
                return None;
            }
            let v = self.parse_value(depth + 1)?;
            pairs.push(format!("{}:{}", deser_json::to_string(&k).ok()?, v));
            if !self.eat(b',') {
                break;
            }
        }
        if !self.eat(b'}') {
            return None;
        }
        Some(format!("{{{}}}", pairs.join(",")))
    }

    fn parse_request_call(&mut self, depth: usize) -> Option<String> {
        if !self.eat(b'(') {
            return None;
        }
        let op = self.parse_string()?;
        let args = if self.eat(b',') {
            if self.peek() == Some(b')') {
                "null".to_string()
            } else {
                let v = self.parse_value(depth + 1)?;
                let _ = self.eat(b',');
                v
            }
        } else {
            "null".to_string()
        };
        if !self.eat(b')') {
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
    let json = match p.peek()? {
        b'[' => {
            if !p.eat(b'[') {
                return None;
            }
            let mut items = Vec::new();
            while p.peek()? != b']' {
                if !p.eat_ident("request") {
                    return None;
                }
                items.push(p.parse_request_call(1)?);
                if !p.eat(b',') {
                    break;
                }
            }
            if !p.eat(b']') {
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
    p.skip_ws();
    if p.pos == p.bytes.len() {
        Some(json)
    } else {
        None
    }
}
