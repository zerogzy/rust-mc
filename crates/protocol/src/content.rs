//! 本机的方块表和物品表，给配置阶段的编号对照用（openspec 变更 net-id-tables，design.md D3）。
//!
//! 网上的方块状态和物品写的是编号，编号是启动时照模组列表排的。对照的包照 NeoForge（`FrozenRegistryPacket`）：
//! 名字缺了，收的时候就断开。NeoForge 接着会换成服务端的编号，我们不换号，所以编号对不上也不能玩，见 [`check`]。

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock};

use world::blocks::reg;

use crate::component::Component;
use crate::registry::{RegistryAccess, RegistrySnapshot};
use world::Identifier;

static LOCAL: LazyLock<Arc<RegistryAccess>> = LazyLock::new(|| {
    let r = reg();
    // 方块的编号是它的第一个状态，前面的方块多一个状态，后面的就全对不上，这样状态数不同也看得出来
    let blocks = r.blocks.iter().map(|b| (b.base, b.ident)).collect();
    let items = r.items.iter().enumerate().map(|(i, item)| (i as u32, item.ident)).collect();
    let [block, item] = keys();
    let of = |ids| RegistrySnapshot { ids, aliases: Vec::new() };
    let built = RegistryAccess::builder().built_in(block, of(blocks)).built_in(item, of(items)).build();
    Arc::new(built.expect("方块表和物品表里没有重复的名字和编号"))
});

fn keys() -> [Identifier; 2] {
    ["block", "item"].map(|n| Identifier::of(world::id::MINECRAFT, n).expect("合法的名字"))
}

/// 本机的表。服务端放进 `ServerData::registries`，客户端是 `ClientOptions::registries` 的默认值。
pub fn registries() -> Arc<RegistryAccess> {
    LOCAL.clone()
}

/// 进了游戏以后，客户端拿收到的编号和本机的比；不一样时是断开的理由，里面写着哪些命名空间不一样。
pub fn check(received: &RegistryAccess) -> Result<(), Component> {
    let mut wrong = BTreeSet::new();
    for key in keys() {
        let (Some(mine), Some(theirs)) = (LOCAL.registry(key), received.registry(key)) else { continue };
        let ids = mine.snapshot().into_iter().flat_map(|s| &s.ids);
        wrong.extend(ids.filter(|(id, name)| theirs.id_of(*name) != Some(*id)).map(|(_, name)| name.namespace()));
    }
    if wrong.is_empty() {
        return Ok(());
    }
    let list = wrong.into_iter().collect::<Vec<_>>().join(", ");
    Err(Component::literal(format!("和服务器的方块、物品对不上，两边要装一样的模组。不一样的：{list}")))
}
