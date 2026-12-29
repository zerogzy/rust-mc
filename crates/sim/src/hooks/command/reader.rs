//! 照抄 brigadier 1.3.10 `com/mojang/brigadier/StringReader` 和原版 26.3 `net/minecraft/commands/BrigadierExceptions.java` 的语言键
//! （mod-config-commands，design.md D6）。
//! 改动：位置按字数，不按 UTF-16。

use super::{CommandError, Text};

/// 一行和读到第几个字。
#[derive(Clone)]
pub(crate) struct Reader<'l> {
    pub text: &'l [char],
    pub cursor: usize,
}

impl Reader<'_> {
    pub fn can_read(&self, n: usize) -> bool {
        self.cursor + n <= self.text.len()
    }

    pub fn peek(&self) -> Option<char> {
        self.text.get(self.cursor).copied()
    }

    /// 在现在的位置出错（`createWithContext`）。
    pub fn error(&self, key: &'static str, args: &[&str]) -> CommandError {
        self.error_at(self.cursor, key, args)
    }

    pub fn error_at(&self, cursor: usize, key: &'static str, args: &[&str]) -> CommandError {
        CommandError { message: Text::translatable(key, args), at: Some((self.text.iter().collect(), cursor)) }
    }

    fn take_while(&mut self, ok: impl Fn(char) -> bool) -> String {
        let start = self.cursor;
        while self.peek().is_some_and(&ok) {
            self.cursor += 1;
        }
        self.text[start..self.cursor].iter().collect()
    }

    /// `readInt`、`readLong`、`readFloat`、`readDouble`：`expected`、`invalid` 是两种错误的语言键。
    pub fn read_number<T: std::str::FromStr>(&mut self, expected: &'static str, invalid: &'static str) -> Result<T, CommandError> {
        let start = self.cursor;
        let s = self.take_while(|c| c.is_ascii_digit() || c == '.' || c == '-');
        if s.is_empty() {
            return Err(self.error(expected, &[]));
        }
        s.parse().map_err(|_| {
            self.cursor = start;
            self.error(invalid, &[&s])
        })
    }

    pub fn read_unquoted(&mut self) -> String {
        self.take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
    }

    pub fn read_string(&mut self) -> Result<String, CommandError> {
        match self.peek() {
            Some(q @ ('"' | '\'')) => {
                self.cursor += 1;
                self.read_until(q)
            }
            _ => Ok(self.read_unquoted()),
        }
    }

    /// 玩家的名字，不用引号也能有中文等 ASCII 以外的字；ASCII 的照 [`Reader::read_string`]。
    /// 原版不加引号时只认 ASCII，这里有意不同（用户 2026-12-29 定：名字可以有中文）。
    pub fn read_name(&mut self) -> Result<String, CommandError> {
        match self.peek() {
            Some('"' | '\'') => self.read_string(),
            _ => Ok(self.take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+') || !c.is_ascii() && !c.is_whitespace() && !c.is_control())),
        }
    }

    /// `readStringUntil`
    fn read_until(&mut self, end: char) -> Result<String, CommandError> {
        let mut out = String::new();
        let mut escaped = false;
        while let Some(c) = self.peek() {
            if escaped {
                if c != end && c != '\\' {
                    return Err(self.error("parsing.quote.escape", &[&c.to_string()]));
                }
                out.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == end {
                self.cursor += 1;
                return Ok(out);
            } else {
                out.push(c);
            }
            self.cursor += 1;
        }
        Err(self.error("parsing.quote.expected.end", &[]))
    }

    pub fn read_bool(&mut self) -> Result<bool, CommandError> {
        let start = self.cursor;
        match self.read_string()?.as_str() {
            "" => Err(self.error("parsing.bool.expected", &[])),
            "true" => Ok(true),
            "false" => Ok(false),
            s => Err(self.error_at(start, "parsing.bool.invalid", &[s])),
        }
    }

    /// 下一个字必须是 `c`。
    pub fn expect(&mut self, c: char) -> Result<(), CommandError> {
        if self.peek() != Some(c) {
            return Err(self.error("parsing.expected", &[&c.to_string()]));
        }
        self.cursor += 1;
        Ok(())
    }

    pub fn skip_whitespace(&mut self) {
        self.take_while(char::is_whitespace);
    }

    pub fn rest(&mut self) -> String {
        self.take_while(|_| true)
    }
}
