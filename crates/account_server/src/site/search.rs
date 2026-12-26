//! 管理后台的搜索语句，照 `lorisleiva/laravel-search-string` 常用的那部分（account-web 的 design.md D11）：
//! `score>500 and not permission:1 sort:-score`。没写连接词的几个条件要都符合。

use std::cmp::Ordering;

/// 一行里一个字段的值。
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Int(i64),
    Text(String),
    Bool(bool),
    /// `年-月-日 时:分:秒`，按文字比就是按时间比；只写了日期的只比日期。
    Date(String),
}

/// 能搜的一种行。
pub trait Searchable {
    /// 没有这个字段是 `None`。同一种行有哪些字段是固定的。
    fn cell(&self, field: &str) -> Option<Cell>;
    /// 没写字段的词在这几个里找。
    const TEXTS: &'static [&'static str];
    /// 不是字段、但没写字段的词也要在里面找的文字。
    fn more_texts(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug, PartialEq)]
enum Token {
    Open,
    Close,
    And,
    Or,
    Not,
    Word(String),
    /// 引号括着的，不当字段名。
    Quoted(String),
    Compare(Compare),
    Comma,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Compare {
    Is,
    Less,
    LessOrIs,
    More,
    MoreOrIs,
}

#[derive(Debug)]
enum Node {
    All(Vec<Node>),
    Any(Vec<Node>),
    Not(Box<Node>),
    /// 字段和几个值里的一个对得上。
    Field(String, Compare, Vec<String>),
    /// 单独一个词：是真假字段就看它真不真，不然在文字里找。
    Word(String),
    Text(String),
}

/// 语句写错了。
#[derive(Debug, PartialEq)]
pub struct Wrong;

/// 括号和 `not` 最多套这么多层，免得把栈用完。
const MAX_DEPTH: usize = 50;

pub struct Query {
    root: Node,
    /// 字段和是不是倒序。
    sort: Vec<(String, bool)>,
}

fn tokens(text: &str) -> Result<Vec<Token>, Wrong> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(match c {
            c if c.is_whitespace() => continue,
            '(' => Token::Open,
            ')' => Token::Close,
            ',' => Token::Comma,
            ':' | '=' => Token::Compare(Compare::Is),
            '<' | '>' => {
                let or_is = chars.next_if_eq(&'=').is_some();
                Token::Compare(match (c, or_is) {
                    ('<', false) => Compare::Less,
                    ('<', true) => Compare::LessOrIs,
                    (_, false) => Compare::More,
                    (_, true) => Compare::MoreOrIs,
                })
            }
            '"' | '\'' => {
                let mut word = String::new();
                loop {
                    match chars.next().ok_or(Wrong)? {
                        end if end == c => break,
                        '\\' => word.push(chars.next().ok_or(Wrong)?),
                        other => word.push(other),
                    }
                }
                Token::Quoted(word)
            }
            first => {
                let mut word = String::from(first);
                while let Some(c) = chars.next_if(|c| !c.is_whitespace() && !"(),:=<>\"'".contains(*c)) {
                    word.push(c);
                }
                match word.to_lowercase().as_str() {
                    "and" => Token::And,
                    "or" => Token::Or,
                    "not" => Token::Not,
                    _ => Token::Word(word),
                }
            }
        });
    }
    Ok(out)
}

struct Parser {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    sort: Vec<(String, bool)>,
}

impl Parser {
    fn eat(&mut self, token: &Token) -> bool {
        self.tokens.next_if_eq(token).is_some()
    }

    fn any(&mut self, depth: usize) -> Result<Node, Wrong> {
        let mut parts = vec![self.all(depth)?];
        while self.eat(&Token::Or) {
            parts.push(self.all(depth)?);
        }
        Ok(Node::Any(parts))
    }

    fn all(&mut self, depth: usize) -> Result<Node, Wrong> {
        let mut parts = Vec::new();
        self.one(depth, &mut parts)?;
        loop {
            let and = self.eat(&Token::And);
            match self.tokens.peek() {
                None | Some(Token::Or | Token::Close) if !and => return Ok(Node::All(parts)),
                _ => self.one(depth, &mut parts)?,
            }
        }
    }

    /// 读一个条件。`sort:` 不是条件，记到一边。
    fn one(&mut self, depth: usize, out: &mut Vec<Node>) -> Result<(), Wrong> {
        if depth == 0 {
            return Err(Wrong);
        }
        out.push(match self.tokens.next().ok_or(Wrong)? {
            Token::Open => {
                let inner = self.any(depth - 1)?;
                if !self.eat(&Token::Close) {
                    return Err(Wrong);
                }
                inner
            }
            Token::Not => {
                let mut inner = Vec::new();
                self.one(depth - 1, &mut inner)?;
                Node::Not(Box::new(Node::All(inner)))
            }
            Token::Quoted(text) => Node::Text(text),
            Token::Word(word) => {
                let Some(Token::Compare(compare)) = self.tokens.next_if(|t| matches!(t, Token::Compare(_))) else {
                    out.push(Node::Word(word));
                    return Ok(());
                };
                let values = self.values()?;
                if word.eq_ignore_ascii_case("sort") && compare == Compare::Is {
                    self.sort.extend(values.iter().map(|v| match v.strip_prefix('-') {
                        Some(field) => (field.to_owned(), true),
                        None => (v.clone(), false),
                    }));
                    return Ok(());
                }
                if compare != Compare::Is && values.len() > 1 {
                    return Err(Wrong);
                }
                Node::Field(word, compare, values)
            }
            _ => return Err(Wrong),
        });
        Ok(())
    }

    fn values(&mut self) -> Result<Vec<String>, Wrong> {
        let mut out = Vec::new();
        loop {
            match self.tokens.next() {
                Some(Token::Word(v) | Token::Quoted(v)) => out.push(v),
                _ => return Err(Wrong),
            }
            if !self.eat(&Token::Comma) {
                return Ok(out);
            }
        }
    }
}

fn holds(order: Ordering, compare: Compare) -> bool {
    match compare {
        Compare::Is => order.is_eq(),
        Compare::Less => order.is_lt(),
        Compare::LessOrIs => order.is_le(),
        Compare::More => order.is_gt(),
        Compare::MoreOrIs => order.is_ge(),
    }
}

fn matches(cell: &Cell, compare: Compare, value: &str) -> Result<bool, Wrong> {
    Ok(match cell {
        Cell::Int(n) => holds(n.cmp(&value.parse().map_err(|_| Wrong)?), compare),
        Cell::Text(text) => holds(text.to_lowercase().cmp(&value.to_lowercase()), compare),
        Cell::Bool(b) => match value.to_lowercase().as_str() {
            "true" | "1" => *b,
            "false" | "0" => !*b,
            _ => return Err(Wrong),
        },
        Cell::Date(date) => {
            if !value.starts_with(|c: char| c.is_ascii_digit()) || !value.is_ascii() {
                return Err(Wrong);
            }
            let shown = &date[..date.len().min(value.len())];
            holds(shown.cmp(value), compare)
        }
    })
}

fn has_text<T: Searchable>(row: &T, word: &str) -> bool {
    let word = word.to_lowercase();
    T::TEXTS.iter().any(|f| matches!(row.cell(f), Some(Cell::Text(t)) if t.to_lowercase().contains(&word)))
        || row.more_texts().iter().any(|t| t.to_lowercase().contains(&word))
}

fn test<T: Searchable>(node: &Node, row: &T) -> Result<bool, Wrong> {
    // 不短路：写错的字段不管前面对没对上都要报
    let each = |nodes: &[Node]| nodes.iter().map(|n| test(n, row)).collect::<Result<Vec<_>, _>>();
    Ok(match node {
        Node::All(nodes) => each(nodes)?.iter().all(|b| *b),
        Node::Any(nodes) => each(nodes)?.iter().any(|b| *b),
        Node::Not(node) => !test(node, row)?,
        Node::Field(field, compare, values) => {
            let cell = row.cell(field).ok_or(Wrong)?;
            let found = values.iter().map(|v| matches(&cell, *compare, v)).collect::<Result<Vec<_>, _>>()?;
            found.contains(&true)
        }
        Node::Word(word) => match row.cell(word) {
            Some(Cell::Bool(b)) => b,
            _ => has_text(row, word),
        },
        Node::Text(text) => has_text(row, text),
    })
}

impl Query {
    pub fn parse(text: &str) -> Result<Query, Wrong> {
        let tokens = tokens(text)?;
        if tokens.is_empty() {
            return Ok(Query { root: Node::All(Vec::new()), sort: Vec::new() });
        }
        let mut parser = Parser { tokens: tokens.into_iter().peekable(), sort: Vec::new() };
        let root = parser.any(MAX_DEPTH)?;
        if parser.tokens.next().is_some() {
            return Err(Wrong);
        }
        Ok(Query { root, sort: parser.sort })
    }

    /// 符合的行，照 `sort:` 排；没写的保持原来的次序。
    pub fn run<'a, T: Searchable>(&self, rows: impl Iterator<Item = &'a T>) -> Result<Vec<&'a T>, Wrong> {
        let mut found = Vec::new();
        for row in rows {
            if test(&self.root, row)? {
                found.push(row);
            }
        }
        // 先排次要的，排序稳定
        for (field, backwards) in self.sort.iter().rev() {
            let mut keyed = Vec::with_capacity(found.len());
            for row in found {
                keyed.push((row.cell(field).ok_or(Wrong)?, row));
            }
            keyed.sort_by(|(a, _), (b, _)| {
                let order = match (a, b) {
                    (Cell::Int(a), Cell::Int(b)) => a.cmp(b),
                    (Cell::Bool(a), Cell::Bool(b)) => a.cmp(b),
                    (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
                    (Cell::Date(a), Cell::Date(b)) => a.cmp(b),
                    _ => Ordering::Equal,
                };
                if *backwards { order.reverse() } else { order }
            });
            found = keyed.into_iter().map(|(_, row)| row).collect();
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Row(i64, &'static str, bool, &'static str);

    impl Searchable for Row {
        const TEXTS: &'static [&'static str] = &["name"];

        fn cell(&self, field: &str) -> Option<Cell> {
            Some(match field {
                "score" => Cell::Int(self.0),
                "name" => Cell::Text(self.1.into()),
                "verified" => Cell::Bool(self.2),
                "at" => Cell::Date(self.3.into()),
                _ => return None,
            })
        }
    }

    const ROWS: [Row; 4] = [
        Row(1, "Ann", true, "2026-01-01 10:00:00"),
        Row(5, "Bob", false, "2026-01-02 10:00:00"),
        Row(5, "joann", true, "2026-01-03 10:00:00"),
        Row(9, "or", false, "2026-01-04 10:00:00"),
    ];

    fn run(text: &str) -> Result<Vec<&'static str>, Wrong> {
        Ok(Query::parse(text)?.run(ROWS.iter())?.iter().map(|r| r.1).collect())
    }

    #[test]
    fn finds() {
        for (text, names) in [
            ("", vec!["Ann", "Bob", "joann", "or"]),
            ("ann", vec!["Ann", "joann"]),
            ("name:ann", vec!["Ann"]),
            ("score>1 score<=5", vec!["Bob", "joann"]),
            ("score:1 or score:9", vec!["Ann", "or"]),
            ("score:1,9", vec!["Ann", "or"]),
            ("verified", vec!["Ann", "joann"]),
            ("not verified and score<9", vec!["Bob"]),
            ("not (score:5 or bob)", vec!["Ann", "or"]),
            ("score:1 or score:5 and bob", vec!["Ann", "Bob"]),
            ("\"or\"", vec!["or"]),
            ("at>2026-01-02", vec!["joann", "or"]),
            ("at:2026-01-02", vec!["Bob"]),
            ("at<'2026-01-02 11:00:00'", vec!["Ann", "Bob"]),
            ("sort:-score,name", vec!["or", "Bob", "joann", "Ann"]),
            ("verified sort:-score", vec!["joann", "Ann"]),
        ] {
            assert_eq!(run(text), Ok(names), "{text}");
        }
    }

    #[test]
    fn mistakes_are_reported() {
        for text in ["score>", "score>x", "(score:1", "score:1)", "a and", "or", "nosuch:1", "sort:nosuch", "\"a", "score:1,", "at:x", "not"] {
            assert_eq!(run(text), Err(Wrong), "{text}");
        }
        assert_eq!(run(&"(".repeat(100_000)), Err(Wrong));
        assert_eq!(run(&"not ".repeat(100_000)), Err(Wrong));
    }
}
