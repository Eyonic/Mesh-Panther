//! The start and end G-code of a printer profile, as PrusaSlicer and
//! OrcaSlicer write them: text with `{sums}` and `{if ...}` in it, filled
//! in for the print at hand.

use std::collections::HashMap;

/// What a name in the text stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    /// Known, but not set.
    Nil,
}

/// The names the text may use; one with several values (one per
/// extruder, or across and up) is asked for as `name[0]`.
#[derive(Default)]
pub struct Names(pub HashMap<String, Vec<Value>>);

impl Names {
    pub fn number(&mut self, name: &str, value: f64) {
        self.0.insert(name.to_string(), vec![Value::Number(value)]);
    }

    pub fn numbers(&mut self, name: &str, values: &[f64]) {
        self.0.insert(name.to_string(), values.iter().map(|v| Value::Number(*v)).collect());
    }

    /// Every `key = value` line of a profile; numbers where they are.
    pub fn profile(&mut self, ini: &str) {
        for line in ini.lines() {
            let Some((key, value)) = line.split_once(" = ") else {
                continue;
            };
            let parts: Vec<Value> = value
                .split([',', ';'])
                .map(|part| {
                    let part = part.trim().trim_matches('"');
                    match part.trim_end_matches('%').parse::<f64>() {
                        Ok(n) => Value::Number(n),
                        Err(_) if part == "nil" => Value::Nil,
                        Err(_) => Value::Text(part.to_string()),
                    }
                })
                .collect();
            self.0.insert(key.trim().to_string(), parts);
        }
    }
}

fn shown(value: &Value) -> String {
    match value {
        Value::Number(n) if (n - n.round()).abs() < 1e-9 => format!("{}", n.round() as i64),
        Value::Number(n) => {
            let text = format!("{n:.4}");
            text.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        Value::Text(t) => t.clone(),
        Value::Nil => String::new(),
    }
}

struct Sum<'a> {
    text: &'a [u8],
    at: usize,
    names: &'a Names,
}

impl Sum<'_> {
    fn space(&mut self) {
        while self.at < self.text.len() && self.text[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn eat(&mut self, word: &str) -> bool {
        self.space();
        let w = word.as_bytes();
        if !self.text[self.at..].starts_with(w) {
            return false;
        }
        // (A word like "or" must end there: not the start of "order".)
        let wordy = w[0].is_ascii_alphabetic();
        if wordy && self.text.get(self.at + w.len()).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            return false;
        }
        self.at += w.len();
        true
    }

    fn number(&mut self, what: Value) -> Result<f64, String> {
        match what {
            Value::Number(n) => Ok(n),
            other => Err(format!("\"{}\" is not a number", shown(&other))),
        }
    }

    fn whole(&mut self) -> Result<Value, String> {
        let test = self.either()?;
        if !self.eat("?") {
            return Ok(test);
        }
        let yes = self.whole()?;
        if !self.eat(":") {
            return Err("a \"?\" without its \":\"".to_string());
        }
        let no = self.whole()?;
        Ok(if truth(&test) { yes } else { no })
    }

    fn either(&mut self) -> Result<Value, String> {
        let mut left = self.all()?;
        while self.eat("||") || self.eat("or") {
            let right = self.all()?;
            left = flag(truth(&left) || truth(&right));
        }
        Ok(left)
    }

    fn all(&mut self) -> Result<Value, String> {
        let mut left = self.compared()?;
        while self.eat("&&") || self.eat("and") {
            let right = self.compared()?;
            left = flag(truth(&left) && truth(&right));
        }
        Ok(left)
    }

    fn compared(&mut self) -> Result<Value, String> {
        let left = self.added()?;
        for sign in ["<=", ">=", "==", "!=", "<>", "<", ">"] {
            if self.eat(sign) {
                let right = self.added()?;
                if let (Value::Text(a), Value::Text(b)) = (&left, &right) {
                    return Ok(flag(match sign {
                        "==" => a == b,
                        _ => a != b,
                    }));
                }
                let (a, b) = (self.number(left)?, self.number(right)?);
                return Ok(flag(match sign {
                    "<=" => a <= b,
                    ">=" => a >= b,
                    "==" => (a - b).abs() < 1e-9,
                    "<" => a < b,
                    ">" => a > b,
                    _ => (a - b).abs() >= 1e-9,
                }));
            }
        }
        Ok(left)
    }

    fn added(&mut self) -> Result<Value, String> {
        let mut left = self.timed()?;
        loop {
            let sign = if self.eat("+") {
                1.0
            } else if self.eat("-") {
                -1.0
            } else {
                return Ok(left);
            };
            let right = self.timed()?;
            left = Value::Number(self.number(left)? + sign * self.number(right)?);
        }
    }

    fn timed(&mut self) -> Result<Value, String> {
        let mut left = self.one()?;
        loop {
            let times = if self.eat("*") {
                true
            } else if self.eat("/") {
                false
            } else {
                return Ok(left);
            };
            let right = self.one()?;
            let (a, b) = (self.number(left)?, self.number(right)?);
            if !times && b == 0.0 {
                return Err("a division by nothing".to_string());
            }
            left = Value::Number(if times { a * b } else { a / b });
        }
    }

    fn one(&mut self) -> Result<Value, String> {
        self.space();
        if self.eat("-") {
            let value = self.one()?;
            return Ok(Value::Number(-self.number(value)?));
        }
        if self.eat("!") || self.eat("not") {
            let value = self.one()?;
            return Ok(flag(!truth(&value)));
        }
        if self.eat("(") {
            let value = self.whole()?;
            return if self.eat(")") { Ok(value) } else { Err("a \"(\" without its \")\"".to_string()) };
        }
        let Some(&c) = self.text.get(self.at) else {
            return Err("it stops halfway".to_string());
        };
        if c == b'"' {
            let end = self.text[self.at + 1..].iter().position(|c| *c == b'"').ok_or("a text without its end")?;
            let text = String::from_utf8_lossy(&self.text[self.at + 1..self.at + 1 + end]).to_string();
            self.at += end + 2;
            return Ok(Value::Text(text));
        }
        if c.is_ascii_digit() || c == b'.' {
            let from = self.at;
            while self.text.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
                self.at += 1;
            }
            let text = std::str::from_utf8(&self.text[from..self.at]).unwrap_or("");
            return text.parse().map(Value::Number).map_err(|_| format!("\"{text}\" is not a number"));
        }
        if !(c.is_ascii_alphabetic() || c == b'_') {
            return Err(format!("a \"{}\" where a name or number should be", c as char));
        }
        let from = self.at;
        while self.text.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') {
            self.at += 1;
        }
        let name = std::str::from_utf8(&self.text[from..self.at]).unwrap_or("").to_string();
        if name == "true" || name == "false" {
            return Ok(flag(name == "true"));
        }
        if self.eat("(") {
            let mut given = Vec::new();
            if !self.eat(")") {
                loop {
                    given.push(self.whole()?);
                    if self.eat(")") {
                        break;
                    }
                    if !self.eat(",") {
                        return Err(format!("{name}( without its \")\""));
                    }
                }
            }
            let mut numbers = Vec::new();
            if name != "is_nil" {
                for v in &given {
                    numbers.push(self.number(v.clone())?);
                }
            }
            return match (name.as_str(), numbers.as_slice()) {
                ("is_nil", _) if given.len() == 1 => Ok(flag(given[0] == Value::Nil)),
                ("min", [a, b]) => Ok(Value::Number(a.min(*b))),
                ("max", [a, b]) => Ok(Value::Number(a.max(*b))),
                ("int", [a]) => Ok(Value::Number(a.trunc())),
                ("round", [a]) => Ok(Value::Number(a.round())),
                ("floor", [a]) => Ok(Value::Number(a.floor())),
                ("ceil", [a]) => Ok(Value::Number(a.ceil())),
                _ => Err(format!("{name}(...) is not known")),
            };
        }
        let values = self.names.0.get(&name).ok_or(format!("\"{name}\" is not known"))?;
        let mut which = 0;
        if self.eat("[") {
            let index = self.whole()?;
            which = self.number(index)? as usize;
            if !self.eat("]") {
                return Err(format!("{name}[ without its \"]\""));
            }
        }
        // (One value for all extruders is the value of each.)
        values.get(which).or(values.first()).cloned().ok_or(format!("\"{name}\" has no value"))
    }
}

fn truth(value: &Value) -> bool {
    match value {
        Value::Number(n) => *n != 0.0,
        Value::Text(t) => !t.is_empty(),
        Value::Nil => false,
    }
}

fn flag(on: bool) -> Value {
    Value::Number(if on { 1.0 } else { 0.0 })
}

fn worked_out(sum: &str, names: &Names) -> Result<Value, String> {
    let mut s = Sum { text: sum.as_bytes(), at: 0, names };
    let value = s.whole()?;
    s.space();
    if s.at < s.text.len() {
        return Err(format!("\"{}\" could not be read", sum.trim()));
    }
    Ok(value)
}

/// The text with every `{sum}`, `{if}` and `[name]` filled in. An error
/// says in plain words what could not be read.
pub fn filled(text: &str, names: &Names) -> Result<String, String> {
    let mut out = String::new();
    // Of each open {if}: whether its lines are kept now, whether one of
    // its branches was already taken, and whether what is around it is kept.
    let mut ifs: Vec<(bool, bool, bool)> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(['{', '[']) {
        let keeping = ifs.last().is_none_or(|i| i.0);
        if keeping {
            out.push_str(&rest[..open]);
        }
        let curly = rest.as_bytes()[open] == b'{';
        let Some(close) = rest[open..].find(if curly { '}' } else { ']' }) else {
            return Err("a \"{\" without its \"}\"".to_string());
        };
        let inside = rest[open + 1..open + close].trim();
        rest = &rest[open + close + 1..];
        if !curly {
            // The older way of writing a name: [name] or [name_0]. What is
            // not a known name is G-code of the printer's own, left as it is.
            let plain = inside.rsplit_once('_').filter(|(_, n)| n.parse::<usize>().is_ok()).map_or(inside, |(name, _)| name);
            if keeping {
                match names.0.get(inside).or(names.0.get(plain)).and_then(|v| v.first()) {
                    Some(value) => out.push_str(&shown(value)),
                    None => out.push_str(&format!("[{inside}]")),
                }
            }
            continue;
        }
        if let Some(test) = inside.strip_prefix("if ").or(inside.strip_prefix("if(").map(|_| &inside[2..])) {
            let on = keeping && truth(&worked_out(test, names)?);
            ifs.push((on, on, keeping));
        } else if let Some(test) = inside.strip_prefix("elsif ").or(inside.strip_prefix("elsif(").map(|_| &inside[5..])) {
            let Some(top) = ifs.last_mut() else {
                return Err("an {elsif} without its {if}".to_string());
            };
            let on = top.2 && !top.1 && truth(&worked_out(test, names)?);
            (top.0, top.1) = (on, top.1 || on);
        } else if inside == "else" {
            let Some(top) = ifs.last_mut() else {
                return Err("an {else} without its {if}".to_string());
            };
            (top.0, top.1) = (top.2 && !top.1, true);
        } else if inside == "endif" {
            if ifs.pop().is_none() {
                return Err("an {endif} without its {if}".to_string());
            }
        } else if keeping {
            out.push_str(&shown(&worked_out(inside, names)?));
        }
    }
    if !ifs.is_empty() {
        return Err("an {if} without its {endif}".to_string());
    }
    out.push_str(rest);
    Ok(out)
}
