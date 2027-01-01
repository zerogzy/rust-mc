//! 搜索框的写法（JEI 的 SearchTokenizer）：空格 = 都要，| = 或者，-词 = 不要，"整句"，#标签。

/// 一个物品能被搜到的字（都是小写）。
pub struct Name {
    pub local: String,
    pub id: &'static str,
    pub tags: Vec<std::sync::Arc<str>>,
}

struct Word {
    not: bool,
    tag: bool,
    text: String,
}

/// 外层是“或者”，里层是“都要”。
pub struct Query(Vec<Vec<Word>>);

impl Query {
    pub fn parse(s: &str) -> Self {
        let mut groups = vec![Vec::new()];
        let (mut text, mut not, mut quoted) = (String::new(), false, false);
        let end = |groups: &mut Vec<Vec<Word>>, text: &mut String, not: &mut bool| {
            let t = std::mem::take(text);
            let tag = t.starts_with('#');
            let t = t.trim_start_matches('#').trim();
            if !t.is_empty() {
                groups.last_mut().unwrap().push(Word { not: *not, tag, text: t.into() });
            }
            *not = false;
        };
        for c in s.to_lowercase().chars() {
            match c {
                '"' => {
                    if quoted || !text.is_empty() && text != "#" {
                        end(&mut groups, &mut text, &mut not);
                    }
                    quoted = !quoted;
                }
                _ if quoted => text.push(c),
                '|' => {
                    end(&mut groups, &mut text, &mut not);
                    groups.push(Vec::new());
                }
                c if c.is_whitespace() => end(&mut groups, &mut text, &mut not),
                '-' if text.is_empty() => not = true,
                c => text.push(c),
            }
        }
        end(&mut groups, &mut text, &mut not);
        groups.retain(|g| !g.is_empty());
        Self(groups)
    }

    pub fn hit(&self, n: &Name) -> bool {
        let word = |w: &Word| w.not != if w.tag { n.tags.iter().any(|t| t.contains(&w.text)) } else { n.local.contains(&w.text) || n.id.contains(&w.text) };
        self.0.is_empty() || self.0.iter().any(|g| g.iter().all(word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let n = |local: &str, id: &'static str, tags: &[&'static str]| Name { local: local.into(), id, tags: tags.iter().copied().map(std::sync::Arc::from).collect() };
        let all = [n("橡木原木", "oak_log", &["logs"]), n("橡木木板", "oak_planks", &["planks"]), n("red stone", "redstone", &[])];
        let hits = |q: &str| all.iter().filter(|n| Query::parse(q).hit(n)).map(|n| n.id).collect::<Vec<_>>();
        assert_eq!(hits(""), ["oak_log", "oak_planks", "redstone"]);
        assert_eq!(hits("橡木 -木板"), ["oak_log"]);
        assert_eq!(hits("#planks | REDSTONE"), ["oak_planks", "redstone"]);
        assert_eq!(hits("\"d s\""), ["redstone"]);
        assert_eq!(hits("-橡木"), ["redstone"]);
        assert_eq!(hits("- | #"), ["oak_log", "oak_planks", "redstone"]);
    }
}
