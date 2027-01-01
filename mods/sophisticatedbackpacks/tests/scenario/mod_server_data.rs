//! 场景测试：背包的内容挂在服务器上，几个世界共用（openspec 变更 level-identity，`specs/mod-server-data/spec.md`）。
//!
//! 全走玩家的动作，内容从发给客户端的界面里看，不直接读附件。引擎还没有几个世界轮着走，由测试换。

use crate::testkit::{Flat, Rig, own, st};
use sim::level::Level;
use sim::player::GameMode;
use sophisticatedbackpacks::menu::{Cell, PackAct};
use sophisticatedbackpacks::net::{Ask, Tell};
use world::Identifier;

/// 打开身上的背包，返回里面有几个石头。
#[track_caller]
fn stones_in_pack(r: &mut Rig) -> u64 {
    let told = r.send(Ask::Open);
    let Some(view) = told.iter().find_map(|t| if let Tell::Open(v) = t { Some(v) } else { None }) else { panic!("背包应打开：{told:?}") };
    let (packs, ..) = view.unpack().expect("界面的内容解得开");
    packs.backpacks[view.pack].count(&st("stone", 1).unwrap())
}

/// mod-server-data / 共用的模组数据在服务器上 / 背包的内容
#[test]
fn backpack_contents_are_shared_between_levels() {
    let mut r = Rig::new(GameMode::Survival);
    r.g.inv.items[0] = own("backpack");
    r.g.inv.items[1] = st("stone", 5);
    assert_eq!(stones_in_pack(&mut r), 0, "前提：背包本来是空的");
    r.send(Ask::Act { revision: 0, seq: 1, act: PackAct::Quick(Cell::Inv(1)) });
    r.send(Ask::Act { revision: 0, seq: 2, act: PackAct::Close });
    assert_eq!(r.g.inv.items[1], None, "前提：石头离开了物品栏");
    assert_eq!(stones_in_pack(&mut r), 5, "前提：在世界甲里重新打开，石头在背包里");
    r.send(Ask::Act { revision: 0, seq: 1, act: PackAct::Close });

    // 轮到世界乙走，玩家带着背包过去
    let mut other = Level::new(2);
    other.set_hooks(r.hooks.clone());
    other.dimension = Identifier::parse("rmc_test:other").unwrap();
    r.g.lv.pass_shared(&mut other);
    std::mem::swap(&mut r.g.lv, &mut other);
    r.w = Flat::default();
    assert_eq!(stones_in_pack(&mut r), 5, "在世界乙里打开同一个背包，里面应有 5 个石头");
}
