use crate::number::float_repr;
use crate::repr::py_repr;
use std::fmt::Write;

/// A JSON value whose objects keep their keys in the order they were added.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// An object from key-value pairs, in order.
    pub fn obj<K: Into<String>>(pairs: impl IntoIterator<Item = (K, Json)>) -> Json {
        Json::Obj(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    /// The text Python's `json.dumps` writes by default: `", "` and `": "` between items, everything outside printable
    /// ASCII escaped as `\uXXXX`, and NaN and infinities as `NaN` and `Infinity`.
    pub fn dumps(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    /// Reads JSON as Python's `json.loads` does: objects keep their keys in order (a repeated key keeps its first place
    /// and its last value), numbers with a fraction or exponent are floats, and `NaN` and `Infinity` are accepted.
    pub fn parse(text: &str) -> Result<Json, String> {
        let mut reader = Reader { text: text.as_bytes(), at: 0 };
        reader.space();
        let value = reader.value(0)?;
        reader.space();
        if reader.at < reader.text.len() {
            return Err(format!("extra data at {}", reader.at));
        }
        Ok(value)
    }

    /// The value under `key`, when this is an object that has one.
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Sets `key`, where it already is or else at the end, when this is an object.
    pub fn insert(&mut self, key: &str, value: Json) {
        if let Json::Obj(pairs) = self {
            match pairs.iter_mut().find(|(k, _)| k == key) {
                Some((_, old)) => *old = value,
                None => pairs.push((key.to_owned(), value)),
            }
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    /// An integer, not a float that happens to be whole.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// Any number.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Int(n) => Some(*n as f64),
            Json::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Json]> {
        match self {
            Json::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(pairs) => Some(pairs),
            _ => None,
        }
    }

    /// Whether Python counts the value as true: everything but null, false, zero and empty strings, lists and objects.
    pub fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(b) => *b,
            Json::Int(n) => *n != 0,
            Json::Float(f) => *f != 0.0,
            Json::Str(s) => !s.is_empty(),
            Json::List(items) => !items.is_empty(),
            Json::Obj(pairs) => !pairs.is_empty(),
        }
    }

    /// The text Python's `str()` gives the value `json.loads` makes of this: strings as they are, the rest as `repr`.
    pub fn py_str(&self) -> String {
        match self {
            Json::Str(s) => s.clone(),
            other => other.py_repr(),
        }
    }

    /// The text Python's `repr()` gives the value `json.loads` makes of this, like `{'dpi': [400, 800], 'on': True}`.
    pub fn py_repr(&self) -> String {
        match self {
            Json::Null => "None".to_owned(),
            Json::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
            Json::Int(n) => n.to_string(),
            Json::Float(f) => float_repr(*f),
            Json::Str(s) => py_repr(s),
            Json::List(items) => format!("[{}]", items.iter().map(Json::py_repr).collect::<Vec<_>>().join(", ")),
            Json::Obj(pairs) => format!(
                "{{{}}}",
                pairs.iter().map(|(k, v)| format!("{}: {}", py_repr(k), v.py_repr())).collect::<Vec<_>>().join(", ")
            ),
        }
    }

    /// The text Python's `json.dumps(value, indent=N)` writes: one item per line, nested N spaces deeper.
    pub fn dumps_indented(&self, indent: usize) -> String {
        let mut out = String::new();
        self.write_indented(&mut out, indent, 0);
        out
    }

    fn write_indented(&self, out: &mut String, indent: usize, depth: usize) {
        let pad = |out: &mut String, depth: usize| {
            out.push('\n');
            out.push_str(&" ".repeat(indent * depth));
        };
        match self {
            Json::List(items) if !items.is_empty() => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    pad(out, depth + 1);
                    item.write_indented(out, indent, depth + 1);
                }
                pad(out, depth);
                out.push(']');
            }
            Json::Obj(pairs) if !pairs.is_empty() => {
                out.push('{');
                for (i, (key, value)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    pad(out, depth + 1);
                    write_str(key, out);
                    out.push_str(": ");
                    value.write_indented(out, indent, depth + 1);
                }
                pad(out, depth);
                out.push('}');
            }
            other => other.write(out),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(n) => out.push_str(&n.to_string()),
            Json::Float(f) => out.push_str(&float_json(*f)),
            Json::Str(s) => write_str(s, out),
            Json::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Json::Obj(pairs) => {
                out.push('{');
                for (i, (key, value)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write_str(key, out);
                    out.push_str(": ");
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

impl From<bool> for Json {
    fn from(b: bool) -> Json {
        Json::Bool(b)
    }
}

impl From<i64> for Json {
    fn from(n: i64) -> Json {
        Json::Int(n)
    }
}

impl From<f64> for Json {
    fn from(f: f64) -> Json {
        Json::Float(f)
    }
}

impl From<&str> for Json {
    fn from(s: &str) -> Json {
        Json::Str(s.to_owned())
    }
}

impl From<String> for Json {
    fn from(s: String) -> Json {
        Json::Str(s)
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(value: Option<T>) -> Json {
        value.map_or(Json::Null, Into::into)
    }
}

/// Deeper than this is refused rather than risking the stack. Python stops near here too, at its recursion limit.
const MAX_DEPTH: usize = 500;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, word: &str) -> bool {
        let found = self.text[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at {}", self.at))
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return self.fail("nested too deeply");
        }
        match self.text.get(self.at) {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.list(depth),
            Some(b'"') => self.string().map(Json::Str),
            Some(b'-' | b'0'..=b'9') => {
                if self.eat("-Infinity") {
                    Ok(Json::Float(f64::NEG_INFINITY))
                } else {
                    self.number()
                }
            }
            _ if self.eat("null") => Ok(Json::Null),
            _ if self.eat("true") => Ok(Json::Bool(true)),
            _ if self.eat("false") => Ok(Json::Bool(false)),
            _ if self.eat("NaN") => Ok(Json::Float(f64::NAN)),
            _ if self.eat("Infinity") => Ok(Json::Float(f64::INFINITY)),
            _ => self.fail("expecting a value"),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut value = Json::Obj(Vec::new());
        self.space();
        if self.eat("}") {
            return Ok(value);
        }
        loop {
            self.space();
            if self.text.get(self.at) != Some(&b'"') {
                return self.fail("expecting a property name");
            }
            let key = self.string()?;
            self.space();
            if !self.eat(":") {
                return self.fail("expecting ':'");
            }
            self.space();
            let item = self.value(depth + 1)?;
            value.insert(&key, item);
            self.space();
            if self.eat("}") {
                return Ok(value);
            }
            if !self.eat(",") {
                return self.fail("expecting ',' or '}'");
            }
        }
    }

    fn list(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.eat("]") {
            return Ok(Json::List(items));
        }
        loop {
            self.space();
            items.push(self.value(depth + 1)?);
            self.space();
            if self.eat("]") {
                return Ok(Json::List(items));
            }
            if !self.eat(",") {
                return self.fail("expecting ',' or ']'");
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at - start
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        self.eat("-");
        match self.text.get(self.at) {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return self.fail("expecting a value"),
        }
        let mut float = false;
        let before_fraction = self.at;
        if self.eat(".") {
            if self.digits() == 0 {
                self.at = before_fraction; // "1." is the number 1 followed by a stray "."
            } else {
                float = true;
            }
        }
        let before_exponent = self.at;
        if self.eat("e") || self.eat("E") {
            if !self.eat("+") {
                self.eat("-");
            }
            if self.digits() == 0 {
                self.at = before_exponent;
            } else {
                float = true;
            }
        }
        let text = std::str::from_utf8(&self.text[start..self.at]).expect("ASCII digits");
        // Python keeps integers of any size exactly; past i64 these become floats.
        match text.parse() {
            Ok(n) if !float => Ok(Json::Int(n)),
            _ => text.parse().map(Json::Float).or_else(|_| self.fail("bad number")),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.at..self.at + 4).and_then(|d| std::str::from_utf8(d).ok());
        match digits.and_then(|d| u32::from_str_radix(d, 16).ok().filter(|_| d.bytes().all(|b| b.is_ascii_hexdigit())))
        {
            Some(unit) => {
                self.at += 4;
                Ok(unit)
            }
            None => self.fail("bad \\u escape"),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let Some(&byte) = self.text.get(self.at) else {
                return self.fail("unterminated string");
            };
            self.at += 1;
            match byte {
                b'"' => return Ok(String::from_utf8(out).expect("whole UTF-8 characters from a str")),
                b'\\' => {
                    let Some(&escape) = self.text.get(self.at) else {
                        return self.fail("unterminated string");
                    };
                    self.at += 1;
                    let c = match escape {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let unit = self.hex4()?;
                            let pair = (0xD800..0xDC00).contains(&unit) && self.text[self.at..].starts_with(b"\\u");
                            let low = if pair {
                                let back = self.at;
                                self.at += 2;
                                let low = self.hex4()?;
                                if (0xDC00..0xE000).contains(&low) {
                                    Some(low)
                                } else {
                                    self.at = back;
                                    None
                                }
                            } else {
                                None
                            };
                            let code = low.map_or(unit, |low| 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00));
                            // A lone surrogate can't be held in a Rust string.
                            char::from_u32(code).unwrap_or('\u{fffd}')
                        }
                        _ => return self.fail("bad escape"),
                    };
                    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                0..0x20 => return self.fail("control character in a string"),
                _ => out.push(byte),
            }
        }
    }
}

fn float_json(f: f64) -> String {
    if f.is_nan() {
        "NaN".to_owned()
    } else if f.is_infinite() {
        if f > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        float_repr(f)
    }
}

fn write_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{unit:04x}");
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::Json;

    #[test]
    fn matches_python_dumps() {
        let value = Json::obj([
            ("ready", Json::Bool(true)),
            ("level", Json::Null),
            ("mv", Json::Int(3950)),
            ("bands", Json::List(vec![Json::Float(0.0), Json::Float(-2.5), Json::Float(1e16)])),
            ("name", Json::from("a\"b\\c\nd\u{7f}é\u{1F600}\u{fffd}")),
            ("empty", Json::List(vec![])),
            ("none", Json::obj::<&str>([])),
        ]);
        // json.dumps of the same dict in Python 3.14
        let want = r#"{"ready": true, "level": null, "mv": 3950, "bands": [0.0, -2.5, 1e+16], "name": "a\"b\\c\nd\u007f\u00e9\ud83d\ude00\ufffd", "empty": [], "none": {}}"#;
        assert_eq!(value.dumps(), want);
    }

    #[test]
    fn indented_like_python() {
        let value = Json::obj([
            (
                "rules",
                Json::List(vec![Json::obj([("window", Json::from("BeamNG")), ("preset", Json::from("gaming"))])]),
            ),
            ("default", Json::obj([("preset", Json::from("typing"))])),
            ("none", Json::List(vec![])),
        ]);
        // json.dumps(value, indent=2) in Python 3.14
        let want = "{\n  \"rules\": [\n    {\n      \"window\": \"BeamNG\",\n      \"preset\": \"gaming\"\n    }\n  ],\n  \"default\": {\n    \"preset\": \"typing\"\n  },\n  \"none\": []\n}";
        assert_eq!(value.dumps_indented(2), want);
    }

    #[test]
    fn reads_like_python() {
        let text = r#" {"b": [1, -2.5, 1e2, 0.0, NaN, -Infinity], "a": {"x": null, "y": true}, "s": "\u00e9\ud83d\ude00\n", "b": 3} "#;
        let value = Json::parse(text).unwrap();
        // json.loads keeps a repeated key where it first appeared, with its last value
        assert_eq!(value.as_obj().unwrap().iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["b", "a", "s"]);
        assert_eq!(value.get("b"), Some(&Json::Int(3)));
        assert_eq!(value.get("s").and_then(Json::as_str), Some("\u{e9}\u{1F600}\n"));
        let list = Json::parse("[1, -2.5, 1e2, 0.0, -0]").unwrap();
        // repr() of what json.loads gives, in Python 3.14
        assert_eq!(list.py_repr(), "[1, -2.5, 100.0, 0.0, 0]");
        assert_eq!(value.get("a").unwrap().py_repr(), "{'x': None, 'y': True}");
        for bad in ["", "[1,]", "{\"a\" 1}", "01", "[1] x", "\"\t\"", "nul", "-", "\"\\x\""] {
            assert!(Json::parse(bad).is_err(), "{bad:?}");
        }
        assert!(Json::parse(&"[".repeat(10_000)).is_err());
    }

    #[test]
    fn truth_and_str_like_python() {
        let falsy = ["null", "false", "0", "0.0", "\"\"", "[]", "{}"];
        assert!(falsy.iter().all(|t| !Json::parse(t).unwrap().truthy()));
        assert_eq!(Json::parse("\"it's\"").unwrap().py_str(), "it's");
        assert_eq!(Json::parse("\"it's\"").unwrap().py_repr(), "\"it's\"");
        let mut obj = Json::parse("{\"a\": 1, \"b\": 2}").unwrap();
        obj.insert("a", Json::Int(5));
        obj.insert("c", Json::Null);
        assert_eq!(obj.dumps(), "{\"a\": 5, \"b\": 2, \"c\": null}");
    }

    #[test]
    fn special_floats() {
        let value = Json::List(vec![Json::Float(f64::NAN), Json::Float(f64::INFINITY), Json::Float(f64::NEG_INFINITY)]);
        assert_eq!(value.dumps(), "[NaN, Infinity, -Infinity]");
    }
}
