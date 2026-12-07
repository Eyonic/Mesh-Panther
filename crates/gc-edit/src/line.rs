//! Reading and rewriting single G-code lines without disturbing anything
//! that is not being changed (spacing, comments, unknown parameters).

use std::ops::Range;

/// Byte offset of the start of every line, plus the text length at the end,
/// so line `i` is `text[starts[i]..starts[i + 1]]` including its newline.
pub fn line_starts(text: &[u8]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(text.len() / 24 + 2);
    starts.push(0);
    for (i, &b) in text.iter().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    if *starts.last().unwrap() != text.len() {
        starts.push(text.len());
    }
    starts
}

/// Number of lines described by a `line_starts` table.
pub fn line_count(starts: &[usize]) -> usize {
    starts.len().saturating_sub(1)
}

/// A line split into what the machine reads and the rest.
pub struct Line<'a> {
    /// The command part, without leading spaces, comment or line ending.
    pub code: &'a [u8],
    /// Leading whitespace.
    pub indent: &'a [u8],
    /// Everything after the code: spaces, `; comment`, line ending.
    pub tail: &'a [u8],
}

impl<'a> Line<'a> {
    pub fn parse(raw: &'a [u8]) -> Line<'a> {
        let indent_len = raw
            .iter()
            .take_while(|b| **b == b' ' || **b == b'\t')
            .count();
        let rest = &raw[indent_len..];
        let mut end = rest
            .iter()
            .position(|&b| b == b';' || b == b'\n' || b == b'\r')
            .unwrap_or(rest.len());
        while end > 0 && (rest[end - 1] == b' ' || rest[end - 1] == b'\t') {
            end -= 1;
        }
        Line {
            indent: &raw[..indent_len],
            code: &rest[..end],
            tail: &rest[end..],
        }
    }

    /// The comment text after `;`, trimmed, if the line has one.
    pub fn comment(&self) -> Option<&'a [u8]> {
        let at = self.tail.iter().position(|&b| b == b';')?;
        let mut c = &self.tail[at + 1..];
        while let [rest @ .., last] = c {
            if last.is_ascii_whitespace() {
                c = rest;
            } else {
                break;
            }
        }
        while let [first, rest @ ..] = c {
            if first.is_ascii_whitespace() {
                c = rest;
            } else {
                break;
            }
        }
        Some(c)
    }

    /// `(letter, number)` for classic commands such as `G1` or `M104`.
    pub fn command(&self) -> Option<(u8, u32)> {
        let (letter, number, _) = self.command_and_args()?;
        Some((letter, number))
    }

    fn command_and_args(&self) -> Option<(u8, u32, usize)> {
        let mut code = self.code;
        let mut offset = 0;
        // Optional line number: N123 G1 ...
        if code.len() > 1 && code[0].eq_ignore_ascii_case(&b'N') && code[1].is_ascii_digit() {
            let mut i = 1;
            while i < code.len() && code[i].is_ascii_digit() {
                i += 1;
            }
            while i < code.len() && code[i] == b' ' {
                i += 1;
            }
            offset = i;
            code = &code[i..];
        }
        let letter = code.first()?.to_ascii_uppercase();
        if !matches!(letter, b'G' | b'M' | b'T') || !code.get(1)?.is_ascii_digit() {
            return None;
        }
        let mut i = 1;
        let mut number = 0u32;
        while i < code.len() && code[i].is_ascii_digit() {
            number = number
                .wrapping_mul(10)
                .wrapping_add((code[i] - b'0') as u32);
            i += 1;
        }
        if i < code.len() && code[i] == b'.' {
            return None; // sub-codes like G38.2
        }
        Some((letter, number, offset + i))
    }

    /// The first word of the line, upper-cased, for Klipper-style commands.
    pub fn word(&self) -> String {
        let end = self
            .code
            .iter()
            .position(|b| b.is_ascii_whitespace())
            .unwrap_or(self.code.len());
        String::from_utf8_lossy(&self.code[..end]).to_ascii_uppercase()
    }

    /// Letter parameters of a classic command, with where each number sits
    /// inside `self.code`.
    pub fn params(&self) -> Vec<Param> {
        let Some((_, _, start)) = self.command_and_args() else {
            return Vec::new();
        };
        let code = self.code;
        let mut out = Vec::new();
        let mut i = start;
        while i < code.len() {
            let b = code[i];
            if b == b'*' {
                break; // checksum
            }
            if !b.is_ascii_alphabetic() {
                i += 1;
                continue;
            }
            let letter = b.to_ascii_uppercase();
            let num_start = i + 1;
            let mut j = num_start;
            if j < code.len() && (code[j] == b'-' || code[j] == b'+') {
                j += 1;
            }
            let digits_start = j;
            while j < code.len() && (code[j].is_ascii_digit() || code[j] == b'.') {
                j += 1;
            }
            let value = if j > digits_start {
                std::str::from_utf8(&code[num_start..j])
                    .ok()
                    .and_then(|s| s.parse::<f64>().ok())
            } else {
                None
            };
            out.push(Param {
                letter,
                value,
                span: num_start..j,
            });
            i = j.max(i + 1);
        }
        out
    }

    pub fn get(&self, letter: u8) -> Option<f64> {
        self.params()
            .into_iter()
            .find(|p| p.letter == letter)
            .and_then(|p| p.value)
    }

    /// Rebuild the line with some parameter values replaced and, optionally,
    /// new parameters added after the existing ones.
    pub fn rewrite(&self, replace: &[(u8, String)], append: &[(u8, String)]) -> Vec<u8> {
        let params = self.params();
        let mut out =
            Vec::with_capacity(self.indent.len() + self.code.len() + self.tail.len() + 24);
        out.extend_from_slice(self.indent);
        let mut at = 0;
        for p in &params {
            if let Some((_, text)) = replace.iter().find(|(l, _)| *l == p.letter) {
                out.extend_from_slice(&self.code[at..p.span.start]);
                out.extend_from_slice(text.as_bytes());
                at = p.span.end;
            }
        }
        out.extend_from_slice(&self.code[at..]);
        for (letter, text) in append {
            out.push(b' ');
            out.push(*letter);
            out.extend_from_slice(text.as_bytes());
        }
        out.extend_from_slice(self.tail);
        out
    }
}

pub struct Param {
    pub letter: u8,
    pub value: Option<f64>,
    /// Where the number is in the line's code.
    pub span: Range<usize>,
}

/// A number the way slicers write it: fixed decimals, no trailing zeros.
pub fn num(value: f64, decimals: usize) -> String {
    let mut s = format!("{value:.decimals$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}

/// The value of `KEY=value` in a Klipper-style command, with its position.
pub fn key_value(code: &[u8], key: &str) -> Option<(Range<usize>, String)> {
    let mut i = 0;
    while i < code.len() {
        while i < code.len() && code[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < code.len() && !code[i].is_ascii_whitespace() {
            i += 1;
        }
        let word = &code[start..i];
        if let Some(eq) = word.iter().position(|&b| b == b'=') {
            if word[..eq].eq_ignore_ascii_case(key.as_bytes()) {
                let value = String::from_utf8_lossy(&word[eq + 1..]).into_owned();
                return Some((start + eq + 1..i, value));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_code_and_comment() {
        let l = Line::parse(b"  G1 X1.5 Y-2 E.04 F1800 ; wall\n");
        assert_eq!(l.code, b"G1 X1.5 Y-2 E.04 F1800");
        assert_eq!(l.comment(), Some(&b"wall"[..]));
        assert_eq!(l.command(), Some((b'G', 1)));
        assert_eq!(l.get(b'X'), Some(1.5));
        assert_eq!(l.get(b'Y'), Some(-2.0));
        assert_eq!(l.get(b'E'), Some(0.04));
        assert_eq!(l.get(b'Z'), None);
    }

    #[test]
    fn rewrite_keeps_everything_else() {
        let l = Line::parse(b"G1 X1.5 Y-2 E.04 F1800 ; wall\r\n");
        let out = l.rewrite(&[(b'X', "10".into()), (b'F', "900".into())], &[]);
        assert_eq!(out, b"G1 X10 Y-2 E.04 F900 ; wall\r\n");
        let out = Line::parse(b"G1 X5\n").rewrite(&[(b'X', "1".into())], &[(b'Y', "2".into())]);
        assert_eq!(out, b"G1 X1 Y2\n");
    }

    #[test]
    fn comments_and_macros_are_not_commands() {
        assert_eq!(Line::parse(b";TYPE:Perimeter\n").command(), None);
        assert_eq!(Line::parse(b"START_PRINT BED_TEMP=60\n").command(), None);
        assert_eq!(
            Line::parse(b"START_PRINT BED_TEMP=60\n").word(),
            "START_PRINT"
        );
        assert_eq!(Line::parse(b"N12 G1 X3*55\n").get(b'X'), Some(3.0));
    }

    #[test]
    fn numbers_and_key_values() {
        assert_eq!(num(1.5, 3), "1.5");
        assert_eq!(num(2.0, 3), "2");
        assert_eq!(num(-0.0001, 3), "0");
        assert_eq!(num(0.04567, 5), "0.04567");
        let (span, v) =
            key_value(b"START_PRINT EXTRUDER_TEMP=215 BED_TEMP=60", "bed_temp").unwrap();
        assert_eq!(v, "60");
        assert_eq!(&b"START_PRINT EXTRUDER_TEMP=215 BED_TEMP=60"[span], b"60");
    }

    #[test]
    fn line_table() {
        let starts = line_starts(b"a\nbb\nccc");
        assert_eq!(starts, vec![0, 2, 5, 8]);
        assert_eq!(line_count(&starts), 3);
        assert_eq!(line_count(&line_starts(b"a\n")), 1);
        assert_eq!(line_count(&line_starts(b"")), 0);
    }
}
