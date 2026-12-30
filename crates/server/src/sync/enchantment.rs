//! 附魔的注册表（openspec 变更 vanilla-extra-enchantments，design.md D3）。配置阶段给一份，重读数据包以后内容变了再给一份，
//! 照 `sync/dialog.rs` 的做法。两个方向的转换都在这里，客户端的那一半在 `client/src/replica/mod.rs`。

use game::Game;
use protocol::game::commands::{ClientboundEnchantments, EnchantmentEntry, EnchantmentTag};
use protocol::{ConnectionHandle, Registry, RegistryAccess, RegistryEntry};
use sim::enchantment::{Enchantment, Enchantments};
use std::sync::Arc;
use world::Identifier;

/// 客户端最多收几种。原版没有上限；创造模式搜索页每种每级一本书，坏的服务器发几万种会把客户端卡死。
const MAX: usize = 1024;

fn key() -> Identifier {
    Identifier::of(world::id::MINECRAFT, "enchantment").expect("合法的名字")
}

#[derive(Default)]
pub struct Seen {
    /// 他手里的注册表；None = 没给过。
    given: Option<Registry>,
    /// 上次比过的是哪一份，没换就不用再比。
    last: Option<Arc<Enchantments>>,
}

impl Seen {
    /// `at_join` = 配置阶段给他的全部注册表。
    pub fn new(at_join: &RegistryAccess) -> Seen {
        Seen { given: at_join.registry(key()).cloned(), last: None }
    }

    pub fn send(&mut self, game: &Game, to: &ConnectionHandle) {
        let now = game.cmd.engine.enchantments();
        if self.last.as_ref().is_some_and(|l| Arc::ptr_eq(l, now)) {
            return;
        }
        self.last = Some(now.clone());
        let r = registry(now);
        // 没给过的，手里是空的
        if self.given.as_ref().map_or(!r.is_empty(), |g| *g != r) {
            let _ = to.send(whole(&r));
        }
        self.given = Some(r);
    }
}

/// 编号和 [`Enchantments::index`] 一样。
pub(super) fn registry(all: &Enchantments) -> Registry {
    let entries: Vec<RegistryEntry> = all.iter().filter_map(|e| Some(RegistryEntry { id: Identifier::try_parse(&e.id)?, data: e.to_bytes().into(), known_pack: None })).collect();
    let mut b = RegistryAccess::builder().dynamic(key(), entries);
    for (tag, members) in all.tags() {
        let Some(tag) = Identifier::try_parse(tag) else { continue };
        b = b.tag(key(), tag, members.iter().filter_map(|m| all.index(m).map(|i| i as u32)).collect());
    }
    b.build().expect("名字是表的键，不会重复").registry(key()).expect("刚放进去").clone()
}

fn whole(r: &Registry) -> ClientboundEnchantments {
    ClientboundEnchantments {
        entries: r.entries().iter().map(|e| EnchantmentEntry { id: e.id, data: e.data.clone() }).collect(),
        tags: r.tags().iter().map(|(id, m)| EnchantmentTag { id: *id, members: m.clone() }).collect(),
    }
}

/// 读不懂的那一条跳过，别的照用。
fn load<'a>(entries: impl Iterator<Item = (Identifier, &'a [u8])>, tags: impl Iterator<Item = (Identifier, &'a [u32])>) -> Enchantments {
    let (mut list, mut names) = (Vec::new(), Vec::new());
    for (id, data) in entries {
        if names.len() == MAX {
            world::log::warn(format!("服务器给的附魔超过 {MAX} 种，后面的不要"));
            break;
        }
        names.push(id.to_string());
        match Enchantment::from_bytes(id.as_str(), data) {
            Ok(e) => list.push(Arc::new(e)),
            Err(e) => world::log::warn(format!("服务器给的附魔 {id} 读不出来：{e}")),
        }
    }
    let member = |i: &u32| names.get(*i as usize).cloned();
    Enchantments::new(list, tags.map(|(t, m)| (t.to_string(), m.iter().filter_map(member).collect())).collect())
}

/// 客户端从配置阶段收到的注册表里取；没有是空的。
pub fn joined(all: &RegistryAccess) -> Enchantments {
    let Some(r) = all.registry(key()) else { return Enchantments::default() };
    load(r.entries().iter().map(|e| (e.id, &e.data[..])), r.tags().iter().map(|(t, m)| (*t, &m[..])))
}

/// 客户端收到整个换掉的。
pub fn replaced(p: &ClientboundEnchantments) -> Enchantments {
    load(p.entries.iter().map(|e| (e.id, &e.data[..])), p.tags.iter().map(|t| (t.id, &t.members[..])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_many_are_cut() {
        let json = br#"{"description":"x","supported_items":"minecraft:stick","weight":1,"max_level":1,"anvil_cost":1,"slots":["any"],"min_cost":{"base":1,"per_level_above_first":0},"max_cost":{"base":1,"per_level_above_first":0}}"#;
        let ids: Vec<_> = (0..MAX + 5).map(|i| Identifier::of("rmc_many", &format!("e{i:04}")).unwrap()).collect();
        let tag = Identifier::of("rmc_many", "all").unwrap();
        let members = [0, MAX as u32 - 1, MAX as u32];
        let got = load(ids.iter().map(|id| (*id, &json[..])), [(tag, &members[..])].into_iter());
        assert_eq!(got.len(), MAX);
        assert_eq!(got.tagged("rmc_many:all").count(), 2, "指着不要的那些的标签成员也没有");
    }
}
