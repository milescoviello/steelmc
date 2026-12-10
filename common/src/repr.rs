use std::fmt::Write;

/// A string as Python's `repr` writes it: in single quotes, or double quotes when it holds a single quote and no double
/// one, with backslashes, that quote and unprintable characters escaped.
pub fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7f..0xa1).contains(&(c as u32)) || c == '\u{ad}' => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Bytes as Python's `repr` writes them: `b'...'`, printable ASCII as itself and everything else escaped.
pub fn py_bytes_repr(bytes: &[u8]) -> String {
    let quote = if bytes.contains(&b'\'') && !bytes.contains(&b'"') { '"' } else { '\'' };
    let mut out = format!("b{quote}");
    for &b in bytes {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            _ if char::from(b) == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(char::from(b)),
            _ => {
                let _ = write!(out, "\\x{b:02x}");
            }
        }
    }
    out.push(quote);
    out
}

#[cfg(test)]
mod tests {
    use super::{py_bytes_repr, py_repr};

    #[test]
    fn bytes_like_python() {
        // repr() of the same bytes in Python 3.14
        assert_eq!(py_bytes_repr(&[0x01]), "b'\\x01'");
        assert_eq!(py_bytes_repr(&[0x3B]), "b';'");
        assert_eq!(py_bytes_repr(&[0x81, 0x7F]), "b'\\x81\\x7f'");
        assert_eq!(py_bytes_repr(b"it's"), "b\"it's\"");
        assert_eq!(py_bytes_repr(b""), "b''");
    }

    #[test]
    fn matches_python_repr() {
        // repr() of the same strings in Python 3.14
        let cases = [
            ("W", "'W'"),
            ("it's", "\"it's\""),
            ("say \"hi\" it's", "'say \"hi\" it\\'s'"),
            ("a\\b", "'a\\\\b'"),
            ("tab\there\n", "'tab\\there\\n'"),
            ("\u{7f}\u{1}", "'\\x7f\\x01'"),
            ("é", "'é'"),
            ("", "''"),
        ];
        for (text, want) in cases {
            assert_eq!(py_repr(text), want, "{text:?}");
        }
    }
}
