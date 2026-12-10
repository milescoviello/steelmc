use crate::number::float_repr;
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
    fn special_floats() {
        let value = Json::List(vec![Json::Float(f64::NAN), Json::Float(f64::INFINITY), Json::Float(f64::NEG_INFINITY)]);
        assert_eq!(value.dumps(), "[NaN, Infinity, -Infinity]");
    }
}
