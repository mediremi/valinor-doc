//! JSON, as it's written: whoever opens an object or a list closes it.

use std::fmt::Write;

#[derive(Default)]
pub struct Json {
    pub out: String,
}

impl Json {
    /// A comma, unless what comes is the first or a key's.
    fn separate(&mut self) {
        if !matches!(self.out.as_bytes().last(), None | Some(b'{' | b'[' | b':')) {
            self.out.push(',');
        }
    }

    pub fn open(&mut self, bracket: char) {
        self.separate();
        self.out.push(bracket);
    }

    pub fn close(&mut self, bracket: char) {
        self.out.push(bracket);
    }

    /// The name of what comes next.
    pub fn key(&mut self, key: &str) -> &mut Self {
        self.string(key);
        self.out.push(':');
        self
    }

    pub fn string(&mut self, text: &str) {
        self.separate();
        self.out.push('"');
        for c in text.chars() {
            match c {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\n' => self.out.push_str("\\n"),
                '\t' => self.out.push_str("\\t"),
                c if c < ' ' => {
                    let _ = write!(self.out, "\\u{:04x}", c as u32);
                },
                c => self.out.push(c),
            }
        }
        self.out.push('"');
    }

    /// A number with two decimals at most, or 0 if it isn't one.
    pub fn number(&mut self, number: f64) {
        self.separate();
        let number = if number.is_finite() { number } else { 0.0 };
        let _ = write!(self.out, "{}", (number * 100.0).round() / 100.0 + 0.0);
    }

    pub fn numbers(&mut self, numbers: &[f64]) {
        self.open('[');
        for &number in numbers {
            self.number(number);
        }
        self.close(']');
    }

    pub fn boolean(&mut self, is_true: bool) {
        self.separate();
        self.out.push_str(if is_true { "true" } else { "false" });
    }

    pub fn null(&mut self) {
        self.separate();
        self.out.push_str("null");
    }

    /// A key that's only there if it's true.
    pub fn flag(&mut self, key: &str, is_true: bool) {
        if is_true {
            self.key(key).boolean(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_after_something_has_a_comma_before_it() {
        let mut json = Json::default();
        json.open('{');
        json.key("a{")
            .numbers(&[1.0, -0.001, 2.505, 1e6, f64::NAN, f64::INFINITY]);
        json.key("b").string("\"\\\n\u{1}ñ😀[");
        json.flag("c", false);
        json.flag("d", true);
        json.key("e").open('[');
        json.close(']');
        json.key("f").null();
        json.close('}');
        let whole =
            r#"{"a{":[1,0,2.51,1000000,0,0],"b":"\"\\\n\u0001ñ😀[","d":true,"e":[],"f":null}"#;
        assert_eq!(json.out, whole);
    }
}
