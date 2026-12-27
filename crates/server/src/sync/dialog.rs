//! 对话框的注册表，和命令打开、关掉的对话框（openspec 变更 net-dialogs-camera，design.md D1、D2）。
//! 照 `ServerPlayer.openDialog`、`DialogCommand`、`RegistrySynchronization`。两个方向的转换都在这里，
//! 客户端的那一半在 `client/src/replica/dialog.rs`。

use game::Game;
use net::Bytes;
use protocol::game::commands::{self as wire, ClientboundClearDialog, ClientboundDialogs, ClientboundShowDialog, DialogEntry, DialogTag};
use protocol::{ConnectionHandle, Registry, RegistryAccess, RegistryEntry};
use sim::commands::dialog::{Dialog, Dialogs};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use world::Identifier;

fn key() -> Identifier {
    Identifier::of(world::id::MINECRAFT, "dialog").expect("合法的名字")
}

#[derive(Default)]
pub struct Seen {
    /// 他手里的注册表；None = 没给过。
    given: Option<Registry>,
    /// 上次比过的是哪一份，没换就不用再比。
    last: Option<Arc<Dialogs>>,
}

impl Seen {
    /// `at_join` = 配置阶段给他的全部注册表。
    pub fn new(at_join: &RegistryAccess) -> Seen {
        Seen { given: at_join.registry(key()).cloned(), last: None }
    }

    /// 收的人是 `game.id`，要给他的对话框拿走。
    pub fn send(&mut self, game: &mut Game, to: &ConnectionHandle) {
        let now = game.cmd.engine.dialogs();
        if !self.last.as_ref().is_some_and(|l| Arc::ptr_eq(l, now)) {
            self.last = Some(now.clone());
            let r = registry(now);
            // 没给过的，手里是空的
            if self.given.as_ref().map_or(!r.is_empty(), |g| *g != r) {
                let _ = to.send(whole(&r));
            }
            self.given = Some(r);
        }
        if game.cmd.dialogs.is_empty() {
            return;
        }
        for d in std::mem::take(&mut game.cmd.dialogs) {
            let _ = match d {
                Some(d) => to.send(ClientboundShowDialog { dialog: holder(game.cmd.engine.dialogs(), &d) }),
                None => to.send(ClientboundClearDialog {}),
            };
        }
    }
}

/// 照 `Holder<Dialog>`：注册过的给名字。
fn holder(all: &Dialogs, d: &Arc<Dialog>) -> wire::Dialog {
    let named = all.iter().find(|(_, x)| Arc::ptr_eq(x, d)).and_then(|(id, _)| Identifier::try_parse(id));
    named.map_or_else(|| wire::Dialog::Inline(bytes(d)), wire::Dialog::Registered)
}

fn bytes(d: &Dialog) -> Bytes {
    d.to_bytes().into()
}

fn registry(all: &Dialogs) -> Registry {
    let entries: Vec<RegistryEntry> = all.iter().filter_map(|(id, d)| Some(RegistryEntry { id: Identifier::try_parse(id)?, data: bytes(d), known_pack: None })).collect();
    let index: HashMap<Identifier, u32> = entries.iter().zip(0..).map(|(e, i)| (e.id, i)).collect();
    let mut b = RegistryAccess::builder().dynamic(key(), entries);
    for (tag, members) in all.tags() {
        let Some(tag) = Identifier::try_parse(tag) else { continue };
        b = b.tag(key(), tag, members.iter().filter_map(|m| index.get(&Identifier::try_parse(m)?).copied()).collect());
    }
    b.build().expect("名字是表的键，不会重复").registry(key()).expect("刚放进去").clone()
}

/// 本机的方块、物品，加上这些对话框：专用服务器配置阶段给的。
pub fn registries(all: &Dialogs) -> Arc<RegistryAccess> {
    Arc::new((*protocol::content::registries()).clone().with(registry(all)))
}

fn whole(r: &Registry) -> ClientboundDialogs {
    ClientboundDialogs {
        entries: r.entries().iter().map(|e| DialogEntry { id: e.id, data: e.data.clone() }).collect(),
        tags: r.tags().iter().map(|(id, m)| DialogTag { id: *id, members: m.clone() }).collect(),
    }
}

/// 客户端读一个对话框。
pub fn read(data: &[u8]) -> Result<Arc<Dialog>, String> {
    Dialog::from_bytes(data).map(Arc::new)
}

fn load<'a>(entries: impl Iterator<Item = (Identifier, &'a [u8])>, tags: impl Iterator<Item = (Identifier, &'a [u32])>) -> Dialogs {
    let mut all = BTreeMap::new();
    let mut names = Vec::new();
    for (id, data) in entries {
        names.push(id.to_string());
        match read(data) {
            Ok(d) => _ = all.insert(id.to_string(), d),
            Err(e) => eprintln!("服务器给的对话框 {id} 读不出来：{e}"),
        }
    }
    let member = |i: &u32| names.get(*i as usize).cloned();
    Dialogs::received(all, tags.map(|(t, m)| (t.to_string(), m.iter().filter_map(member).collect())).collect())
}

/// 客户端从配置阶段收到的注册表里取；没有是空的。
pub fn joined(all: &RegistryAccess) -> Dialogs {
    let Some(r) = all.registry(key()) else { return Dialogs::default() };
    load(r.entries().iter().map(|e| (e.id, &e.data[..])), r.tags().iter().map(|(t, m)| (*t, &m[..])))
}

/// 客户端收到整个换掉的。
pub fn replaced(p: &ClientboundDialogs) -> Dialogs {
    load(p.entries.iter().map(|e| (e.id, &e.data[..])), p.tags.iter().map(|t| (t.id, &t.members[..])))
}
