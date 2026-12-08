//! Sizes can be typed as formulas: `2*hole_d + 6`, `width/2 - wall`,
//! `max(3, thick)`. Angles are in degrees.

use std::collections::HashMap;

/// The named sizes a formula may use.
#[derive(Clone, Debug, Default)]
pub struct Env {
    values: HashMap<String, f64>,
}

impl Env {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, name: &str, value: f64) {
        self.values.insert(name.to_string(), value);
    }

    pub fn get(&self, name: &str) -> Option<f64> {
        self.values.get(name).copied()
    }
}

const FUNCTIONS: [&str; 11] = [
    "min", "max", "sqrt", "abs", "sin", "cos", "tan", "round", "floor", "ceil", "pi",
];

/// Why `name` cannot be used for a named size, if it cannot.
pub fn name_problem(name: &str) -> Option<String> {
    let mut chars = name.chars();
    match chars.next() {
        None => return Some("A name is needed".into()),
        Some(c) if !(c.is_alphabetic() || c == '_') => {
            return Some("A name starts with a letter".into())
        }
        _ => {}
    }
    if !chars.all(|c| c.is_alphanumeric() || c == '_') {
        return Some("Only letters, digits and _ in a name".into());
    }
    if FUNCTIONS.contains(&name) {
        return Some(format!("\"{name}\" is already a function"));
    }
    None
}

/// Work out a formula. An empty one is an error.
pub fn eval(text: &str, env: &Env) -> Result<f64, String> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
        env,
    };
    parser.skip_space();
    if parser.pos == parser.chars.len() {
        return Err("no value".into());
    }
    let value = parser.sum()?;
    parser.skip_space();
    if parser.pos < parser.chars.len() {
        return Err(format!(
            "\"{text}\": did not expect \"{}\"",
            parser.chars[parser.pos]
        ));
    }
    if !value.is_finite() {
        return Err(format!("\"{text}\" has no finite value"));
    }
    Ok(value)
}

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    env: &'a Env,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_space();
        self.chars.get(self.pos).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> Result<f64, String> {
        let mut value = self.product()?;
        loop {
            if self.eat('+') {
                value += self.product()?;
            } else if self.eat('-') {
                value -= self.product()?;
            } else {
                return Ok(value);
            }
        }
    }

    fn product(&mut self) -> Result<f64, String> {
        let mut value = self.unary()?;
        loop {
            if self.eat('*') {
                value *= self.unary()?;
            } else if self.eat('/') {
                let by = self.unary()?;
                if by == 0.0 {
                    return Err("division by zero".into());
                }
                value /= by;
            } else {
                return Ok(value);
            }
        }
    }

    fn unary(&mut self) -> Result<f64, String> {
        if self.eat('-') {
            return Ok(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        let base = self.atom()?;
        if self.eat('^') {
            let power = self.unary()?;
            return Ok(base.powf(power));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<f64, String> {
        let Some(c) = self.peek() else {
            return Err("the formula stops too early".into());
        };
        if c == '(' {
            self.pos += 1;
            let value = self.sum()?;
            if !self.eat(')') {
                return Err("a \")\" is missing".into());
            }
            return Ok(value);
        }
        if c.is_ascii_digit() || c == '.' || c == ',' {
            let start = self.pos;
            while self
                .chars
                .get(self.pos)
                .is_some_and(|c| c.is_ascii_digit() || *c == '.')
            {
                self.pos += 1;
            }
            // "2,5" as the Dutch write it, but not the comma between
            // function arguments.
            if self.chars.get(self.pos) == Some(&',')
                && self
                    .chars
                    .get(self.pos + 1)
                    .is_some_and(|c| c.is_ascii_digit())
                && !self.chars[start..self.pos].contains(&'.')
                && self.depth_is_plain(start)
            {
                self.pos += 1;
                while self
                    .chars
                    .get(self.pos)
                    .is_some_and(|c| c.is_ascii_digit())
                {
                    self.pos += 1;
                }
            }
            let text: String = self.chars[start..self.pos]
                .iter()
                .map(|&c| if c == ',' { '.' } else { c })
                .collect();
            return text
                .parse::<f64>()
                .map_err(|_| format!("\"{text}\" is not a number"));
        }
        if c.is_alphabetic() || c == '_' {
            let start = self.pos;
            while self
                .chars
                .get(self.pos)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_')
            {
                self.pos += 1;
            }
            let name: String = self.chars[start..self.pos].iter().collect();
            if self.eat('(') {
                let mut args = vec![self.sum()?];
                while self.eat(',') || self.eat(';') {
                    args.push(self.sum()?);
                }
                if !self.eat(')') {
                    return Err("a \")\" is missing".into());
                }
                return call(&name, &args);
            }
            if name == "pi" {
                return Ok(std::f64::consts::PI);
            }
            return self
                .env
                .get(&name)
                .ok_or_else(|| format!("there is no size called \"{name}\""));
        }
        Err(format!("did not expect \"{c}\""))
    }

    /// True when position `at` is not inside a function call's brackets,
    /// where a comma separates arguments.
    fn depth_is_plain(&self, at: usize) -> bool {
        let mut depth = 0i32;
        let mut in_call = Vec::new();
        for i in 0..at {
            match self.chars[i] {
                '(' => {
                    let named = i > 0 && (self.chars[i - 1].is_alphanumeric());
                    in_call.push(named);
                    depth += 1;
                }
                ')' => {
                    in_call.pop();
                    depth -= 1;
                }
                _ => {}
            }
        }
        let _ = depth;
        !in_call.iter().any(|&named| named)
    }
}

fn call(name: &str, args: &[f64]) -> Result<f64, String> {
    let one = |f: fn(f64) -> f64| -> Result<f64, String> {
        if args.len() == 1 {
            Ok(f(args[0]))
        } else {
            Err(format!("{name}() takes one value"))
        }
    };
    match name {
        "min" => Ok(args.iter().copied().fold(f64::INFINITY, f64::min)),
        "max" => Ok(args.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        "sqrt" => {
            if args.len() == 1 && args[0] < 0.0 {
                Err("square root of a negative number".into())
            } else {
                one(f64::sqrt)
            }
        }
        "abs" => one(f64::abs),
        "sin" => one(|a| a.to_radians().sin()),
        "cos" => one(|a| a.to_radians().cos()),
        "tan" => one(|a| a.to_radians().tan()),
        "round" => one(f64::round),
        "floor" => one(f64::floor),
        "ceil" => one(f64::ceil),
        _ => Err(format!("there is no function called \"{name}\"")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        let mut env = Env::new();
        env.set("hole_d", 4.0);
        env.set("width", 60.0);
        env
    }

    #[test]
    fn arithmetic_and_names() {
        let env = env();
        assert_eq!(eval("2*hole_d + 6", &env), Ok(14.0));
        assert_eq!(eval("width/2 - (hole_d+1)", &env), Ok(25.0));
        assert_eq!(eval("-width", &env), Ok(-60.0));
        assert_eq!(eval("2^3", &env), Ok(8.0));
        assert_eq!(eval(" 12.5 ", &env), Ok(12.5));
    }

    #[test]
    fn functions_and_decimal_comma() {
        let env = env();
        assert_eq!(eval("max(3, hole_d)", &env), Ok(4.0));
        assert_eq!(eval("min(3, hole_d, 1)", &env), Ok(1.0));
        assert_eq!(eval("2,5 * 2", &env), Ok(5.0));
        assert_eq!(eval("max(2,5)", &env), Ok(5.0));
        assert!((eval("sin(30)", &env).unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(eval("sqrt(16)", &env), Ok(4.0));
    }

    #[test]
    fn mistakes_are_explained() {
        let env = env();
        assert!(eval("", &env).is_err());
        assert!(eval("2*", &env).is_err());
        assert!(eval("hol_d", &env).unwrap_err().contains("hol_d"));
        assert!(eval("1/0", &env).is_err());
        assert!(eval("(2+3", &env).is_err());
        assert!(eval("2 3", &env).is_err());
        assert!(eval("sqrt(-1)", &env).is_err());
    }

    #[test]
    fn names_are_checked() {
        assert!(name_problem("wall").is_none());
        assert!(name_problem("hole_d2").is_none());
        assert!(name_problem("2wall").is_some());
        assert!(name_problem("my size").is_some());
        assert!(name_problem("max").is_some());
        assert!(name_problem("").is_some());
    }
}
