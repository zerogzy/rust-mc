//! 方块、物品、标签、资源的名字：`命名空间:路径`。照原版 26.3 `net/minecraft/resources/Identifier.java`
//! （openspec 变更 mod-registry，design.md D2）。
//!
//! - 命名空间只能由 `a-z 0-9 _ . -` 组成，不能是 `..`；路径只能由 `a-z 0-9 _ . - /` 组成（可以是空的，原版也允许）。
//! - 解析时在第一个 `:` 处断开；没有 `:`，或者 `:` 在开头，命名空间是 `minecraft`。
//! - 字符串驻留成 `&'static str`（同一个名字只存一份），`Identifier` 是 `Copy`，比较就是比字符串。
//!   驻留要加锁、第一次见到的名字要分配，所以每帧、每刻的热路径上不要解析名字（按名字查方块见 `blocks`）。

use std::fmt;

/// 原版的命名空间。
pub const MINECRAFT: &str = "minecraft";

/// 驻留的名字。
static TABLE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<&'static str>>> = std::sync::LazyLock::new(Default::default);

/// `命名空间:路径`。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Identifier {
    /// 整个名字 `ns:path`（驻留的）。
    full: &'static str,
    /// `:` 在 `full` 里的位置。
    colon: u32,
}

/// 名字不合法。信息里含有被解析的整个字符串。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdError(pub String);

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for IdError {}

impl Identifier {
    /// `minecraft:air`（常量，比较按字符串，和驻留的那份相等）。
    pub const AIR: Identifier = Identifier { full: "minecraft:air", colon: 9 };

    /// 照 `Identifier.parse` / `bySeparator`：不合法时报错。
    pub fn parse(s: &str) -> Result<Identifier, IdError> {
        let (ns, path) = split(s);
        if !valid_namespace(ns) {
            // assertValidNamespace："Non [a-z0-9_.-] character in namespace of identifier: ns:path"
            return Err(IdError(format!("名字“{s}”不合法：命名空间“{ns}”只能用 a-z 0-9 _ . -，不能是 ..")));
        }
        if !valid_path(path) {
            return Err(IdError(format!("名字“{s}”不合法：路径“{path}”只能用 a-z 0-9 _ . - /")));
        }
        Ok(Self::intern(ns, path))
    }

    /// 照 `Identifier.tryParse`：不合法时返回 None。
    pub fn try_parse(s: &str) -> Option<Identifier> {
        let (ns, path) = split(s);
        (valid_namespace(ns) && valid_path(path)).then(|| Self::intern(ns, path))
    }

    /// 查已经驻留的名字，没有就返回 None，不新驻留。给不可信的输入用：驻留的名字永远不释放。
    pub fn get(s: &str) -> Option<Identifier> {
        let (ns, path) = split(s);
        let colon = u32::try_from(ns.len()).ok()?;
        let long;
        let key = if s.find(':').is_some_and(|i| i > 0) {
            s
        } else {
            long = format!("{ns}:{path}");
            &long
        };
        if key == Self::AIR.full {
            return Some(Self::AIR); // 常量不经过驻留表
        }
        let full = *TABLE.lock().unwrap_or_else(|e| e.into_inner()).get(key)?;
        Some(Identifier { full, colon })
    }

    /// 照 `Identifier.fromNamespaceAndPath`：不合法时报错。
    pub fn of(ns: &str, path: &str) -> Result<Identifier, IdError> {
        if !valid_namespace(ns) || !valid_path(path) {
            return Err(IdError(format!("名字“{ns}:{path}”不合法：命名空间只能用 a-z 0-9 _ . -（不能是 ..），路径只能用 a-z 0-9 _ . - /")));
        }
        Ok(Self::intern(ns, path))
    }

    /// 命名空间。
    pub fn namespace(&self) -> &'static str {
        &self.full[..self.colon as usize]
    }

    /// 路径。
    pub fn path(&self) -> &'static str {
        &self.full[self.colon as usize + 1..]
    }

    /// 整个名字 `ns:path`。
    pub fn as_str(&self) -> &'static str {
        self.full
    }

    /// 注册表里方块、物品的名字：原版的（`minecraft`）只写路径，别的写全。
    pub fn short(&self) -> &'static str {
        if self.namespace() == "minecraft" { self.path() } else { self.full }
    }

    /// 已经检查过的命名空间和路径 → 驻留的名字。先在栈上拼出 `ns:path` 去查，第一次见到的名字才分配、驻留。
    fn intern(ns: &str, path: &str) -> Identifier {
        // 原版不限长短（`Identifier.parse` 只查字符）；Java 的字符串也到不了 4 GiB
        let colon = u32::try_from(ns.len()).expect("命名空间不到 4 GiB");
        let len = ns.len() + 1 + path.len();
        let mut buf = [0u8; 256];
        let long;
        let key: &str = if len <= buf.len() {
            buf[..ns.len()].copy_from_slice(ns.as_bytes());
            buf[ns.len()] = b':';
            buf[ns.len() + 1..len].copy_from_slice(path.as_bytes());
            // 检查过的命名空间和路径只有 ASCII
            std::str::from_utf8(&buf[..len]).expect("名字不是 ASCII")
        } else {
            long = format!("{ns}:{path}");
            &long
        };
        let mut t = TABLE.lock().unwrap_or_else(|e| e.into_inner());
        let full = match t.get(key) {
            Some(&f) => f,
            None => {
                let f: &'static str = Box::leak(key.to_owned().into_boxed_str());
                t.insert(f);
                f
            }
        };
        Identifier { full, colon }
    }
}

/// `bySeparator`：在第一个 `:` 断开；没有 `:` 或 `:` 在开头时命名空间是 `minecraft`。
fn split(s: &str) -> (&str, &str) {
    match s.find(':') {
        Some(0) => (MINECRAFT, &s[1..]),
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (MINECRAFT, s),
    }
}

/// 照 `Identifier.compareTo`：先比路径，再比命名空间。
impl Ord for Identifier {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.path().cmp(o.path()).then_with(|| self.namespace().cmp(o.namespace()))
    }
}

impl PartialOrd for Identifier {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.full)
    }
}

impl fmt::Debug for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identifier({})", self.full)
    }
}

/// `Identifier.isValidNamespace`。
pub fn valid_namespace(ns: &str) -> bool {
    ns != ".." && ns.bytes().all(|c| c == b'_' || c == b'-' || c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'.')
}

/// `Identifier.isValidPath`。
pub fn valid_path(path: &str) -> bool {
    path.bytes().all(|c| c == b'_' || c == b'-' || c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'/' || c == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原版 validNamespaceChar / validPathChar 允许的字符，逐个对照 0..128 的每个字符。
    #[test]
    fn chars_match_vanilla() {
        for c in 0u8..128 {
            let ns = c == b'_' || c == b'-' || (b'a'..=b'z').contains(&c) || (b'0'..=b'9').contains(&c) || c == b'.';
            let path = ns || c == b'/';
            let s = (c as char).to_string();
            assert_eq!(valid_namespace(&s), ns, "命名空间字符 {c}");
            assert_eq!(valid_path(&s), path, "路径字符 {c}");
        }
        // 非 ASCII 一律不行
        assert!(!valid_namespace("石") && !valid_path("石"));
    }

    #[test]
    fn dot_dot_and_empty() {
        // isValidNamespace 只拒绝 ".."；"." 和 "..." 可以
        assert!(!valid_namespace(".."));
        assert!(valid_namespace(".") && valid_namespace("..."));
        // 路径里的 .. 原版不管
        assert!(valid_path("../x"));
        // 空路径原版允许：minecraft: → minecraft:（空路径）
        let e = Identifier::parse("minecraft:").unwrap();
        assert_eq!((e.namespace(), e.path()), ("minecraft", ""));
        assert_eq!(Identifier::parse("").unwrap().as_str(), "minecraft:");
        // 空命名空间（"" 传给 of）原版 isValidNamespace 也允许
        assert_eq!(Identifier::of("", "x").unwrap().as_str(), ":x");
        assert!(Identifier::parse("..:x").is_err() && Identifier::try_parse("..:x").is_none());
    }

    #[test]
    fn first_colon_splits() {
        // a:b:c 的路径是 b:c，有 : 不合法
        assert!(Identifier::parse("a:b:c").is_err());
        assert_eq!(Identifier::parse(":a/b").unwrap().as_str(), "minecraft:a/b");
    }

    #[test]
    fn air_const() {
        assert_eq!(Identifier::AIR, Identifier::parse("air").unwrap());
        assert_eq!((Identifier::AIR.namespace(), Identifier::AIR.path()), ("minecraft", "air"));
    }

    #[test]
    fn interned_and_ordered() {
        let a = Identifier::parse("rmc_test_a:widget").unwrap();
        let b = Identifier::of("rmc_test_a", "widget").unwrap();
        assert!(std::ptr::eq(a.as_str(), b.as_str()));
        assert_eq!(a, b);
        // compareTo：先比路径
        let x = Identifier::parse("z:a").unwrap();
        let y = Identifier::parse("a:b").unwrap();
        assert!(x < y);
    }

    #[test]
    fn get_does_not_intern() {
        assert_eq!(Identifier::get("rmc_test_get:x"), None);
        assert_eq!(Identifier::get("rmc_test_get:x"), None);
        let a = Identifier::parse("rmc_test_get:x").unwrap();
        assert_eq!(Identifier::get("rmc_test_get:x"), Some(a));
        let b = Identifier::parse("rmc_test_get_b").unwrap();
        for s in ["rmc_test_get_b", ":rmc_test_get_b", "minecraft:rmc_test_get_b"] {
            assert_eq!(Identifier::get(s), Some(b));
        }
        assert_eq!(Identifier::get("air"), Some(Identifier::AIR));
        assert_eq!(Identifier::get("a:b:c"), None);
    }

    /// 比栈上缓冲长的名字也一样驻留。
    #[test]
    fn long_names_interned() {
        let path = "p/".repeat(200);
        let a = Identifier::of("rmc_test_a", &path).unwrap();
        let b = Identifier::parse(&format!("rmc_test_a:{path}")).unwrap();
        assert!(std::ptr::eq(a.as_str(), b.as_str()));
        assert_eq!(a.path(), path);
    }

    /// 命名空间多长都行（26.3 `Identifier.parse`、`tryParse` 只查字符）。
    #[test]
    fn namespace_has_no_length_limit() {
        for len in [65_535, 65_536, 70_000] {
            let ns = "n".repeat(len);
            let s = format!("{ns}:x");
            assert_eq!(Identifier::get(&s), None);
            let id = Identifier::parse(&s).unwrap();
            assert_eq!((id.namespace().len(), id.path()), (len, "x"));
            assert_eq!([Identifier::try_parse(&s), Identifier::get(&s), Identifier::of(&ns, "x").ok()], [Some(id); 3]);
            // 长的里面有不许用的字符，照样是错误
            assert!(Identifier::parse(&format!("{ns}A:x")).is_err() && Identifier::try_parse(&format!("{ns}A:x")).is_none());
        }
    }
}
