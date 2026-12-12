use crate::util::Result;
use crate::{bail, err};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Value>),
    Obj(BTreeMap<String, Value>),
}

impl Value {
    pub fn get(&self, key: &str) -> &Value {
        match self {
            Value::Obj(m) => m.get(key).unwrap_or(&Value::Null),
            _ => &Value::Null,
        }
    }

    pub fn at(&self, i: usize) -> &Value {
        match self {
            Value::Arr(v) => v.get(i).unwrap_or(&Value::Null),
            _ => &Value::Null,
        }
    }

    pub fn path(&self, keys: &[&str]) -> &Value {
        keys.iter().fold(self, |v, k| match k.parse::<usize>() {
            Ok(i) if matches!(v, Value::Arr(_)) => v.at(i),
            _ => v.get(k),
        })
    }

    pub fn str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    pub fn bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn arr(&self) -> &[Value] {
        match self {
            Value::Arr(v) => v,
            _ => &[],
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn text(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_json(),
        }
    }

    pub fn to_json(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }

    fn write(&self, o: &mut String) {
        match self {
            Value::Null => o.push_str("null"),
            Value::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            Value::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    o.push_str(&format!("{}", *n as i64));
                } else if n.is_finite() {
                    o.push_str(&format!("{n}"));
                } else {
                    o.push_str("null");
                }
            }
            Value::Str(s) => o.push_str(&quote(s)),
            Value::Arr(v) => {
                o.push('[');
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    x.write(o);
                }
                o.push(']');
            }
            Value::Obj(m) => {
                o.push('{');
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    o.push_str(&quote(k));
                    o.push(':');
                    x.write(o);
                }
                o.push('}');
            }
        }
    }
}

pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

pub fn s(x: &str) -> Value {
    Value::Str(x.to_string())
}

pub fn n(x: f64) -> Value {
    Value::Num(x)
}

pub fn parse(text: &str) -> Result<Value> {
    let mut p = Parser { b: text.as_bytes(), i: 0, depth: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        bail!("extra text after JSON");
    }
    Ok(v)
}

pub fn find_object(text: &str) -> Option<Value> {
    let b = text.as_bytes();
    let mut start = 0;
    while let Some(off) = text[start..].find('{') {
        let at = start + off;
        let mut p = Parser { b, i: at, depth: 0 };
        if let Ok(v @ Value::Obj(_)) = p.value() {
            return Some(v);
        }
        start = at + 1;
    }
    None
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn eat(&mut self, word: &str) -> Result<()> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(())
        } else {
            bail!("bad JSON near position {}", self.i)
        }
    }

    fn value(&mut self) -> Result<Value> {
        self.depth += 1;
        if self.depth > 200 {
            bail!("JSON nested too deeply");
        }
        self.ws();
        let v = match self.peek().ok_or_else(|| err!("JSON ended early"))? {
            b'{' => {
                self.i += 1;
                let mut m = BTreeMap::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        let k = self.string()?;
                        self.ws();
                        self.eat(":")?;
                        let v = self.value()?;
                        m.insert(k, v);
                        self.ws();
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                break;
                            }
                            _ => bail!("expected , or }} in JSON"),
                        }
                    }
                }
                Value::Obj(m)
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                } else {
                    loop {
                        v.push(self.value()?);
                        self.ws();
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                break;
                            }
                            _ => bail!("expected , or ] in JSON"),
                        }
                    }
                }
                Value::Arr(v)
            }
            b'"' => Value::Str(self.string()?),
            b't' => {
                self.eat("true")?;
                Value::Bool(true)
            }
            b'f' => {
                self.eat("false")?;
                Value::Bool(false)
            }
            b'n' => {
                self.eat("null")?;
                Value::Null
            }
            _ => {
                let start = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                let t = std::str::from_utf8(&self.b[start..self.i]).unwrap_or("");
                Value::Num(t.parse().map_err(|_| err!("bad number in JSON"))?)
            }
        };
        self.depth -= 1;
        Ok(v)
    }

    fn hex4(&mut self) -> Result<u32> {
        let h = self.b.get(self.i..self.i + 4).ok_or_else(|| err!("short \\u escape"))?;
        self.i += 4;
        u32::from_str_radix(std::str::from_utf8(h).unwrap_or(""), 16).map_err(|_| err!("bad \\u escape"))
    }

    fn string(&mut self) -> Result<String> {
        if self.peek() != Some(b'"') {
            bail!("expected a string in JSON");
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i).ok_or_else(|| err!("unfinished string in JSON"))?;
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or_else(|| err!("unfinished escape"))?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xd800..0xdc00).contains(&cp) && self.b[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let lo = self.hex4()?;
                                cp = 0x10000 + ((cp - 0xd800) << 10) + (lo.wrapping_sub(0xdc00) & 0x3ff);
                            }
                            let ch = char::from_u32(cp).unwrap_or('\u{fffd}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        x => out.push(x),
                    }
                }
                x => out.push(x),
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_writes() {
        let v = parse(r#"{"a":[1,2.5,"x\né😀"],"b":{"c":true,"d":null},"e":-3}"#).unwrap();
        assert_eq!(v.path(&["a", "2"]).str(), Some("x\né😀"));
        assert_eq!(v.path(&["b", "c"]).bool(), Some(true));
        assert_eq!(v.get("e").num(), Some(-3.0));
        assert_eq!(parse(&v.to_json()).unwrap(), v);
        assert!(parse("{\"a\":}").is_err());
        assert!(parse("[1,2").is_err());
    }

    #[test]
    fn finds_an_object_in_chatter() {
        let t = "Sure! Here you go:\n```json\n{\"tool\": \"read\", \"path\": \"src/a{b}.rs\"}\n```";
        let v = find_object(t).unwrap();
        assert_eq!(v.get("tool").str(), Some("read"));
        assert_eq!(v.get("path").str(), Some("src/a{b}.rs"));
        assert!(find_object("no json here { nope").is_none());
    }

    #[test]
    fn numbers_escapes_and_limits() {
        let v = parse(" { \"a\" : 1e3 , \"b\":-0.5,\"c\":12345678901,\"d\":[],\"e\":{} } ").unwrap();
        assert_eq!(v.get("a").num(), Some(1000.0));
        assert_eq!(v.get("b").num(), Some(-0.5));
        assert_eq!(v.get("c").to_json(), "12345678901");
        assert_eq!(v.get("d").arr().len(), 0);
        assert_eq!(v.get("missing"), &Value::Null);
        assert_eq!(v.path(&["d", "3", "x"]), &Value::Null);
        let tricky = "tab\there \u{1} \"q\" \\ é 😀";
        assert_eq!(parse(&quote(tricky)).unwrap().str(), Some(tricky));
        assert!(quote("\u{1}").contains("\\u0001"));
        let deep = "[".repeat(300) + &"]".repeat(300);
        assert!(parse(&deep).unwrap_err().0.contains("deeply"));
        assert!(parse("\"open").is_err());
        assert!(parse("tru").is_err());
        assert!(parse("1 2").is_err());
        assert_eq!(n(2.5).to_json(), "2.5");
        assert_eq!(n(f64::NAN).to_json(), "null");
        assert_eq!(obj(vec![("k", s("v"))]).to_json(), "{\"k\":\"v\"}");
        assert_eq!(Value::Num(3.0).text(), "3");
        assert_eq!(Value::Str(" 7 ".into()).num(), Some(7.0));
    }

    #[test]
    fn finds_the_first_valid_object() {
        let v = find_object("{broken {\"tool\":\"list\",\"note\":\"a } inside\"} {\"tool\":\"later\"}").unwrap();
        assert_eq!(v.get("tool").str(), Some("list"));
        assert_eq!(v.get("note").str(), Some("a } inside"));
        assert!(find_object("[1,2,3]").is_none());
    }
}
