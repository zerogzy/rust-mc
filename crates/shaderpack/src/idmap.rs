//! `block.properties`、`item.properties`、`entity.properties`、`particle.properties`：编号对到名字的表。
//! 照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/{IdMap,materialmap/BlockEntry}.java；
//! 粒子照同一仓库 26.3-new 分支 a396565e。没有文件时的老编号表（LegacyIdMap）不做。

use crate::props;
use std::collections::BTreeMap;

/// 名字，已补上命名空间。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockState {
    /// 例如 `minecraft:oak_stairs`
    pub name: String,
    pub props: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderLayer {
    Solid,
    Cutout,
    CutoutMipped,
    Translucent,
}

/// `block.<编号>` 里的一项：方块（可以只限定几个属性）或 `%标签`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockEntry {
    pub id: i32,
    pub name: String,
    pub is_tag: bool,
    pub props: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdMaps {
    pub blocks: Vec<BlockEntry>,
    pub layers: BTreeMap<String, RenderLayer>,
    pub items: BTreeMap<String, i32>,
    pub entities: BTreeMap<String, i32>,
    pub particles: BTreeMap<String, i32>,
}

impl IdMaps {
    /// 方块状态的编号。`props` 要给全这个状态的属性；`tags(标签, 方块)` 回答方块在不在标签里（名字都带命名空间）。
    /// 一个状态在几个编号里都写了时，取文件里先写的；直接写的方块优先于标签（BlockMaterialMapping 用 putIfAbsent，先填方块再填标签）。
    pub fn block(&self, state: &BlockState, tags: &dyn Fn(&str, &str) -> bool) -> Option<i32> {
        // 方块没有的属性不当条件，照 Iris 只是不管它
        let fits = |e: &&BlockEntry| e.props.iter().all(|(k, v)| state.props.get(k).is_none_or(|x| x == v));
        let direct = self.blocks.iter().filter(|e| !e.is_tag && e.name == state.name).find(fits);
        direct.or_else(|| self.blocks.iter().filter(|e| e.is_tag && tags(&e.name, &state.name)).find(fits)).map(|e| e.id)
    }

    pub(crate) fn parse_blocks(&mut self, text: &str, warnings: &mut Vec<String>) {
        for (k, v) in props::parse(&unglue(text)) {
            if let Some(layer) = k.strip_prefix("layer.") {
                let layer = match layer {
                    "solid" => RenderLayer::Solid,
                    "cutout" => RenderLayer::Cutout,
                    "cutout_mipped" => RenderLayer::CutoutMipped,
                    "translucent" => RenderLayer::Translucent,
                    _ => {
                        warnings.push(format!("block.properties 的 {k}：不认识的渲染层"));
                        continue;
                    }
                };
                for w in v.split_whitespace() {
                    if w.starts_with('%') {
                        warnings.push(format!("block.properties 的 {k}：渲染层不能用标签 {w}"));
                    } else {
                        self.layers.insert(full(w), layer);
                    }
                }
                continue;
            }
            let Some(id) = k.strip_prefix("block.").and_then(|n| n.parse().ok()) else {
                warnings.push(format!("block.properties 的 {k}：不认识的键"));
                continue;
            };
            for w in v.split_whitespace() {
                let Some((name, props, ok)) = block(w) else {
                    warnings.push(format!("block.properties 的 {k}：{w} 写错了"));
                    continue;
                };
                if !ok {
                    warnings.push(format!("block.properties 的 {k}：{w} 里的属性要写成 名字=值，写错的那个不管"));
                }
                self.blocks.push(BlockEntry { id, name, is_tag: w.starts_with('%'), props });
            }
        }
    }

    /// 物品、实体、粒子的表。`kind` 是 `item`、`entity`、`particle`。后写的盖掉先写的（IdMap.parseIdMap）。
    pub(crate) fn parse_simple(kind: &str, text: &str, warnings: &mut Vec<String>) -> BTreeMap<String, i32> {
        let mut out = BTreeMap::new();
        for (k, v) in props::parse(&unglue(text)) {
            let Some(id) = k.strip_prefix(kind).and_then(|k| k.strip_prefix('.')).and_then(|n| n.parse().ok()) else {
                warnings.push(format!("{kind}.properties 的 {k}：不认识的键"));
                continue;
            };
            for w in v.split_whitespace() {
                if w.contains('=') {
                    warnings.push(format!("{kind}.properties 的 {k}：{w} 不能带状态"));
                } else {
                    out.insert(full(w), id);
                }
            }
        }
        out
    }
}

/// 上一行末尾多写了反斜杠、下一行又是新的 `block.` 时断开（IdMap.loadProperties 的两个替换）。
fn unglue(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for l in text.lines() {
        if l.starts_with("block.") && out.ends_with("\\\n") {
            out.truncate(out.len() - 2);
            out.push('\n');
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

fn full(name: &str) -> String {
    if name.contains(':') { name.into() } else { format!("minecraft:{name}") }
}

/// `[%][命名空间:]名字[:属性=值…]`（BlockEntry.java）。写错的属性跳过，最后一个给假。
fn block(s: &str) -> Option<(String, Vec<(String, String)>, bool)> {
    let s = s.trim_start_matches('%');
    let mut parts = s.split(':').peekable();
    let first = parts.next().filter(|f| !f.is_empty() && !f.contains('='))?;
    let name = match parts.peek() {
        Some(p) if !p.contains('=') => format!("{first}:{}", parts.next()?),
        _ => full(first),
    };
    let parts: Vec<&str> = parts.collect();
    let good = |p: &&str| p.split_once('=').filter(|(k, v)| !k.is_empty() && !v.is_empty() && !v.contains('=')).map(|(k, v)| (k.into(), v.into()));
    let props: Vec<_> = parts.iter().filter_map(good).collect();
    let ok = props.len() == parts.len();
    Some((name, props, ok))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries() {
        let p = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(block("stone"), Some(("minecraft:stone".into(), vec![], true)));
        assert_eq!(block("a:b:x=1:y=2"), Some(("a:b".into(), p(&[("x", "1"), ("y", "2")]), true)));
        assert_eq!(block("%logs:axis=y"), Some(("minecraft:logs".into(), p(&[("axis", "y")]), true)));
        assert_eq!(block("a:b:c:x=1"), Some(("a:b".into(), p(&[("x", "1")]), false)));
        assert_eq!(block("=1"), None);
    }

    #[test]
    fn trailing_backslash_does_not_eat_the_next_block() {
        let mut m = IdMaps::default();
        let mut w = Vec::new();
        m.parse_blocks("block.1=stone \\\nblock.2=dirt \\\n sand\nfoo=1\n", &mut w);
        let got: Vec<_> = m.blocks.iter().map(|b| (b.id, b.name.as_str())).collect();
        assert_eq!(got, [(1, "minecraft:stone"), (2, "minecraft:dirt"), (2, "minecraft:sand")]);
        assert_eq!(w.len(), 1);
    }
}
