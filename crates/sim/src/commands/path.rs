//! NBT 路径，照抄原版 26.3 `net/minecraft/commands/arguments/NbtPathArgument`（design.md D1）。
//! 改动：原版收集可变引用的列表再逐个改，这里递归走到每个目标、对它调函数，次序一样。

use super::nbt::{Compound, Tag, merge};
use super::snbt::read_compound;
use crate::hooks::command::reader::Reader;
use crate::hooks::command::{CommandError, Text};
use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq)]
enum Node {
    /// `CompoundChildNode`
    Child(String),
    /// `MatchObjectNode`
    MatchChild(String, Compound),
    /// `MatchRootObjectNode`
    MatchRoot(Compound),
    /// `IndexedElementNode`
    Index(i32),
    /// `AllElementsNode`
    All,
    /// `MatchElementNode`
    MatchElement(Compound),
}

/// 解析好的路径。
#[derive(Clone, Debug, PartialEq)]
pub struct NbtPath {
    original: String,
    /// 节点，和它在原文里到哪为止（报错时显示这一段）。
    nodes: Vec<(Node, usize)>,
}

fn error(key: &'static str, args: &[&str]) -> CommandError {
    CommandError::new(Text::translatable(key, args))
}

fn fits(pattern: &Compound, t: &Tag) -> bool {
    Tag::Compound(pattern.clone()).matches(Some(t))
}

fn real_index(i: i32, len: usize) -> Option<usize> {
    let i = if i < 0 { len as i64 + i as i64 } else { i as i64 };
    (0..len as i64).contains(&i).then_some(i as usize)
}

impl Node {
    /// `createPreferredParentTag`
    fn parent(&self) -> Tag {
        match self {
            Node::Child(_) | Node::MatchChild(..) | Node::MatchRoot(_) => Tag::compound(),
            _ => Tag::List(Vec::new()),
        }
    }

    /// `getTag`
    fn get<'t>(&self, t: &Cow<'t, Tag>, out: &mut Vec<Cow<'t, Tag>>) {
        // 借来的接着借，临时造的（数组元素）下面不会再有东西
        let Cow::Borrowed(t) = t else { return };
        match self {
            Node::Child(n) => out.extend(t.as_compound().and_then(|c| c.get(n)).map(Cow::Borrowed)),
            Node::MatchChild(n, p) => out.extend(t.as_compound().and_then(|c| c.get(n)).filter(|v| fits(p, v)).map(Cow::Borrowed)),
            Node::MatchRoot(p) => out.extend(Some(*t).filter(|t| fits(p, t)).map(Cow::Borrowed)),
            Node::Index(i) => {
                if let Some(i) = t.collection_len().and_then(|n| real_index(*i, n)) {
                    match t {
                        Tag::List(l) => out.push(Cow::Borrowed(&l[i])),
                        _ => out.extend(t.element(i).map(Cow::Owned)),
                    }
                }
            }
            Node::All => match t {
                Tag::List(l) => out.extend(l.iter().map(Cow::Borrowed)),
                _ => out.extend((0..t.collection_len().unwrap_or(0)).filter_map(|i| t.element(i)).map(Cow::Owned)),
            },
            Node::MatchElement(p) => {
                if let Tag::List(l) = t {
                    out.extend(l.iter().filter(|v| fits(p, v)).map(Cow::Borrowed));
                }
            }
        }
    }

    /// `getOrCreateTag`：对选中的（没有时造的）每一个调 `f`。数组的元素不能再往里改，当作没选中。
    fn each(&self, t: &mut Tag, make: &dyn Fn() -> Tag, f: &mut dyn FnMut(&mut Tag) -> Result<(), CommandError>) -> Result<(), CommandError> {
        match self {
            Node::Child(n) => {
                if let Tag::Compound(c) = t {
                    f(c.entry(n.clone()).or_insert_with(make))?;
                }
            }
            Node::MatchChild(n, p) => {
                if let Tag::Compound(c) = t {
                    let v = c.entry(n.clone()).or_insert_with(|| Tag::Compound(p.clone()));
                    if fits(p, v) {
                        f(v)?;
                    }
                }
            }
            Node::MatchRoot(p) => {
                if fits(p, t) {
                    f(t)?;
                }
            }
            Node::Index(i) => {
                if let Tag::List(l) = t
                    && let Some(i) = real_index(*i, l.len())
                {
                    f(&mut l[i])?;
                }
            }
            Node::All => {
                if let Tag::List(l) = t {
                    if l.is_empty() {
                        l.push(make());
                    }
                    for v in l {
                        f(v)?;
                    }
                }
            }
            Node::MatchElement(p) => {
                if let Tag::List(l) = t {
                    if !l.iter().any(|v| fits(p, v)) {
                        l.push(Tag::Compound(p.clone()));
                    }
                    for v in l.iter_mut().filter(|v| fits(p, v)) {
                        f(v)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// 只走已经有的（`remove` 用），不造。
    fn each_existing(&self, t: &mut Tag, f: &mut dyn FnMut(&mut Tag)) {
        match self {
            Node::Child(n) => {
                if let Tag::Compound(c) = t
                    && let Some(v) = c.get_mut(n)
                {
                    f(v);
                }
            }
            Node::MatchChild(n, p) => {
                if let Tag::Compound(c) = t
                    && let Some(v) = c.get_mut(n).filter(|v| fits(p, v))
                {
                    f(v);
                }
            }
            Node::MatchRoot(p) => {
                if fits(p, t) {
                    f(t);
                }
            }
            Node::Index(i) => {
                if let Tag::List(l) = t
                    && let Some(i) = real_index(*i, l.len())
                {
                    f(&mut l[i]);
                }
            }
            Node::All => {
                if let Tag::List(l) = t {
                    l.iter_mut().for_each(f);
                }
            }
            Node::MatchElement(p) => {
                if let Tag::List(l) = t {
                    l.iter_mut().filter(|v| fits(p, v)).for_each(f);
                }
            }
        }
    }

    /// `setTag`：改了几个。
    fn set(&self, t: &mut Tag, v: &Tag) -> i32 {
        match self {
            Node::Child(n) => {
                let Tag::Compound(c) = t else { return 0 };
                (c.insert(n.clone(), v.clone()).as_ref() != Some(v)) as i32
            }
            Node::MatchChild(n, p) => {
                let Tag::Compound(c) = t else { return 0 };
                match c.get_mut(n) {
                    Some(old) if fits(p, old) && old != v => {
                        *old = v.clone();
                        1
                    }
                    _ => 0,
                }
            }
            Node::MatchRoot(_) => 0,
            Node::Index(i) => {
                let Some(i) = t.collection_len().and_then(|n| real_index(*i, n)) else { return 0 };
                (t.element(i).as_ref() != Some(v) && t.set_element(i, v.clone())) as i32
            }
            Node::All => {
                let Some(n) = t.collection_len() else { return 0 };
                if n == 0 {
                    let _ = t.insert_element(0, v.clone());
                    return 1;
                }
                let changed = (0..n).filter(|i| t.element(*i).as_ref() != Some(v)).count();
                if changed == 0 {
                    return 0;
                }
                t.clear_elements();
                for i in 0..n {
                    if t.insert_element(i, v.clone()) != Ok(true) {
                        return 0;
                    }
                }
                changed as i32
            }
            Node::MatchElement(p) => {
                let Tag::List(l) = t else { return 0 };
                if l.is_empty() {
                    l.push(v.clone());
                    return 1;
                }
                let mut n = 0;
                for x in l.iter_mut().filter(|x| fits(p, x)) {
                    if x != v {
                        *x = v.clone();
                        n += 1;
                    }
                }
                n
            }
        }
    }

    /// `removeTag`：去掉了几个。
    fn remove(&self, t: &mut Tag) -> i32 {
        match self {
            Node::Child(n) => match t {
                Tag::Compound(c) => c.remove(n).is_some() as i32,
                _ => 0,
            },
            Node::MatchChild(n, p) => match t {
                Tag::Compound(c) if c.get(n).is_some_and(|v| fits(p, v)) => c.remove(n).is_some() as i32,
                _ => 0,
            },
            Node::MatchRoot(_) => 0,
            Node::Index(i) => match t.collection_len().and_then(|n| real_index(*i, n)) {
                Some(i) => {
                    t.remove_element(i);
                    1
                }
                None => 0,
            },
            Node::All => {
                let n = t.collection_len().unwrap_or(0);
                t.clear_elements();
                n as i32
            }
            Node::MatchElement(p) => {
                let Tag::List(l) = t else { return 0 };
                let n = l.len();
                l.retain(|v| !fits(p, v));
                (n - l.len()) as i32
            }
        }
    }
}

impl NbtPath {
    /// `NbtPathArgument.parse`
    pub(crate) fn read(r: &mut Reader) -> Result<Self, CommandError> {
        let start = r.cursor;
        let mut nodes = Vec::new();
        while r.peek().is_some_and(|c| c != ' ') {
            let node = Self::node(r, nodes.is_empty())?;
            nodes.push((node, r.cursor - start));
            if let Some(c) = r.peek()
                && !matches!(c, ' ' | '[' | '{')
            {
                r.expect('.')?;
            }
        }
        if nodes.is_empty() {
            return Err(r.error("arguments.nbtpath.node.invalid", &[]));
        }
        Ok(Self { original: r.text[start..r.cursor].iter().collect(), nodes })
    }

    fn node(r: &mut Reader, first: bool) -> Result<Node, CommandError> {
        let name = match r.peek() {
            Some('"' | '\'') => r.read_string()?,
            Some('[') => {
                r.cursor += 1;
                return Ok(match r.peek() {
                    Some('{') => {
                        let p = read_compound(r)?;
                        r.expect(']')?;
                        Node::MatchElement(p)
                    }
                    Some(']') => {
                        r.cursor += 1;
                        Node::All
                    }
                    _ => {
                        let i = r.read_number("parsing.int.expected", "parsing.int.invalid")?;
                        r.expect(']')?;
                        Node::Index(i)
                    }
                });
            }
            Some('{') => {
                if !first {
                    return Err(r.error("arguments.nbtpath.node.invalid", &[]));
                }
                return Ok(Node::MatchRoot(read_compound(r)?));
            }
            _ => {
                let start = r.cursor;
                while r.peek().is_some_and(|c| !matches!(c, ' ' | '"' | '\'' | '[' | ']' | '.' | '{' | '}')) {
                    r.cursor += 1;
                }
                r.text[start..r.cursor].iter().collect()
            }
        };
        if name.is_empty() {
            return Err(r.error("arguments.nbtpath.node.invalid", &[]));
        }
        Ok(if r.peek() == Some('{') { Node::MatchChild(name, read_compound(r)?) } else { Node::Child(name) })
    }

    pub fn parse(s: &str) -> Result<Self, CommandError> {
        let text: Vec<char> = s.chars().collect();
        Self::read(&mut Reader { text: &text, cursor: 0 })
    }

    pub fn as_str(&self) -> &str {
        &self.original
    }

    fn not_found(&self, i: usize) -> CommandError {
        let s: String = self.original.chars().take(self.nodes[i].1).collect();
        error("arguments.nbtpath.nothing_found", &[&s])
    }

    /// `NbtPath.get`：一个都没有时报错。
    pub fn get(&self, t: &Tag) -> Result<Vec<Tag>, CommandError> {
        let mut now = vec![Cow::Borrowed(t)];
        for (i, (n, _)) in self.nodes.iter().enumerate() {
            let mut next = Vec::new();
            now.iter().for_each(|t| n.get(t, &mut next));
            if next.is_empty() {
                return Err(self.not_found(i));
            }
            now = next;
        }
        Ok(now.into_iter().map(Cow::into_owned).collect())
    }

    /// `NbtPath.countMatching`
    pub fn count(&self, t: &Tag) -> usize {
        self.get(t).map_or(0, |l| l.len())
    }

    /// 走到倒数第 `last` 个节点之前的每个父标签（`getOrCreateParents`），对它调 `f`。某一层一个都没有时报错。
    fn parents(&self, t: &mut Tag, f: &mut dyn FnMut(&mut Tag) -> Result<(), CommandError>) -> Result<(), CommandError> {
        // 原版逐层收集，哪一层空了就报哪一层
        let mut seen = vec![false; self.nodes.len()];
        self.walk(t, 0, self.nodes.len() - 1, &mut seen, f)?;
        match (0..self.nodes.len() - 1).find(|i| !seen[*i]) {
            Some(i) => Err(self.not_found(i)),
            None => Ok(()),
        }
    }

    fn walk(&self, t: &mut Tag, i: usize, end: usize, seen: &mut [bool], f: &mut dyn FnMut(&mut Tag) -> Result<(), CommandError>) -> Result<(), CommandError> {
        if i == end {
            return f(t);
        }
        let make = || self.nodes[i + 1].0.parent();
        self.nodes[i].0.each(t, &make, &mut |t| {
            seen[i] = true;
            self.walk(t, i + 1, end, seen, f)
        })
    }

    fn last(&self) -> &Node {
        &self.nodes[self.nodes.len() - 1].0
    }

    /// `NbtPath.set`：改了几个。
    pub fn set(&self, t: &mut Tag, v: &Tag) -> Result<i32, CommandError> {
        if v.too_deep(self.nodes.len()) {
            return Err(error("arguments.nbtpath.too_deep", &[]));
        }
        let mut n = 0;
        self.parents(t, &mut |t| {
            n += self.last().set(t, v);
            Ok(())
        })?;
        Ok(n)
    }

    /// `getOrCreate`：对选中的每个标签调 `f`，没有时先造一个 `make()`。
    fn or_create(&self, t: &mut Tag, make: &dyn Fn() -> Tag, f: &mut dyn FnMut(&mut Tag) -> Result<(), CommandError>) -> Result<(), CommandError> {
        self.parents(t, &mut |t| self.last().each(t, make, f))
    }

    /// `NbtPath.insert`：往选中的每个列表里插，`index` 负数从后面数。返回改了几个列表。
    pub fn insert(&self, t: &mut Tag, index: i32, list: &[Tag]) -> Result<i32, CommandError> {
        if list.iter().any(|v| v.too_deep(self.nodes.len())) {
            return Err(error("arguments.nbtpath.too_deep", &[]));
        }
        let mut n = 0;
        self.or_create(t, &|| Tag::List(Vec::new()), &mut |t| {
            let Some(len) = t.collection_len() else {
                return Err(error("commands.data.modify.expected_list", &[&t.to_string()]));
            };
            let mut at = if index < 0 { len as i64 + index as i64 + 1 } else { index as i64 };
            let mut modified = false;
            for v in list {
                let done = usize::try_from(at).map_err(|_| ()).and_then(|i| t.insert_element(i, v.clone()));
                match done {
                    Ok(true) => {
                        at += 1;
                        modified = true;
                    }
                    Ok(false) => {}
                    Err(()) => return Err(error("commands.data.modify.invalid_index", &[&at.to_string()])),
                }
            }
            n += modified as i32;
            Ok(())
        })?;
        Ok(n)
    }

    /// `DataCommands` 的 `modify … merge`：把 `from` 并进选中的每个复合标签。
    pub fn merge(&self, t: &mut Tag, from: &Compound) -> Result<i32, CommandError> {
        let mut n = 0;
        self.or_create(t, &Tag::compound, &mut |t| {
            let Tag::Compound(c) = t else {
                return Err(error("commands.data.modify.expected_object", &[&t.to_string()]));
            };
            let old = c.clone();
            merge(c, from);
            n += (old != *c) as i32;
            Ok(())
        })?;
        Ok(n)
    }

    /// `NbtPath.remove`：去掉了几个。
    pub fn remove(&self, t: &mut Tag) -> i32 {
        fn go(p: &NbtPath, t: &mut Tag, i: usize) -> i32 {
            if i + 1 == p.nodes.len() {
                return p.last().remove(t);
            }
            let mut n = 0;
            p.nodes[i].0.each_existing(t, &mut |t| n += go(p, t, i + 1));
            n
        }
        go(self, t, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::snbt::parse;
    use super::*;

    fn p(s: &str) -> NbtPath {
        NbtPath::parse(s).unwrap_or_else(|e| panic!("{s}：{e:?}"))
    }

    #[test]
    fn set_creates_parents() {
        let mut t = Tag::compound();
        assert_eq!(p("a.b[].c").set(&mut t, &Tag::Int(1)), Ok(1));
        assert_eq!(t.to_string(), "{a:{b:[{c:1}]}}");
        assert_eq!(p("a.b[{c:2}].d").set(&mut t, &Tag::Int(3)), Ok(1));
        assert_eq!(t.to_string(), "{a:{b:[{c:1},{c:2,d:3}]}}");
        assert_eq!(p("a.b[{c:2}].d").set(&mut t, &Tag::Int(3)), Ok(0));
    }

    #[test]
    fn missing_index_names_the_prefix() {
        let mut t = parse("{l:[1]}").unwrap();
        let e = p("l[3].x").set(&mut t, &Tag::Int(1)).unwrap_err();
        assert_eq!((e.key(), e.args()), (Some("arguments.nbtpath.nothing_found"), &["l[3]".to_string()][..]));
    }

    #[test]
    fn insert_and_remove() {
        let mut t = parse("{l:[1,2],a:[I;5,6]}").unwrap();
        assert_eq!(p("l").insert(&mut t, -1, &[Tag::Int(3)]), Ok(1));
        assert_eq!(p("l").insert(&mut t, 0, &[Tag::Int(0)]), Ok(1));
        assert_eq!(p("a").insert(&mut t, 1, &[Tag::Byte(7)]), Ok(1));
        assert_eq!(t.to_string(), "{a:[I;5,7,6],l:[0,1,2,3]}");
        assert_eq!(p("l").insert(&mut t, 9, &[Tag::Int(0)]).unwrap_err().key(), Some("commands.data.modify.invalid_index"));
        assert_eq!(p("l[-1]").remove(&mut t), 1);
        assert_eq!(p("a[]").remove(&mut t), 3);
        assert_eq!(t.to_string(), "{a:[I;],l:[0,1,2]}");
        assert_eq!(p("a[0]").count(&t), 0);
    }

    #[test]
    fn quoted_names_and_root_match() {
        let t = parse("{'a b':{x:1},k:2}").unwrap();
        assert_eq!(p("\"a b\".x").get(&t), Ok(vec![Tag::Int(1)]));
        assert_eq!(p("{k:2}").count(&t), 1);
        assert_eq!(p("{k:3}").count(&t), 0);
        assert_eq!(NbtPath::parse("a.").map(|p| p.as_str().to_string()), Ok("a.".into()));
        assert_eq!(NbtPath::parse("a{b").unwrap_err().key().map(|k| k.is_empty()), Some(false));
    }
}
