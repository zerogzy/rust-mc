//! 场景测试：方块电脑挂在服务器上，只由它所在的世界走刻（openspec 变更 level-identity，`specs/mod-server-data/spec.md`）。
//!
//! 引擎还没有几个世界轮着走，由测试换。

use crate::rig::{Flat, Rig, block};
use cc_system_devices::host::{KEY, unit};
use game::Action;
use glam::{DVec3, IVec3};
use sim::collide::BlockHit;
use sim::level::Level;
use world::{AIR, Identifier, reg};

const P: IVec3 = IVec3::new(0, 64, 0);
/// 打在命令行上、没有回车的字：电脑重开过就没有了。
const TYPED: &str = "> abc";

/// 右键 [`P`] 那台朝北的一面，走一刻。
fn click(r: &mut Rig) {
    let hit = BlockHit { pos: P, normal: IVec3::NEG_Z, point: DVec3::new(0.5, 64.5, 0.0), inside: false };
    r.g.act(Action::UseItemOn { hit }, &mut r.w);
    r.tick();
}

/// 服务器上有没有 `id` 号电脑，而且它的程序在跑。看的是电脑线程，不是方块上记的 `on`。
fn running(r: &Rig, id: u32) -> bool {
    let key = *KEY.get().expect("模组登记过");
    r.g.lv.shared.attachments.get(key).is_some_and(|c| {
        let mut store = c.lock();
        store.opened().is_some_and(|m| m.alive.contains_key(&id) && m.host.state(id).is_some_and(|s| s.0))
    })
}

/// 轮到另一个世界走。再调一次换回来。
fn switch(r: &mut Rig, lv: &mut Level, w: &mut Flat) {
    r.g.lv.pass_shared(lv);
    std::mem::swap(&mut r.g.lv, lv);
    std::mem::swap(&mut r.w, w);
}

/// mod-server-data / 共用的模组数据在服务器上 / 别的世界走刻不关这个世界的电脑
#[test]
fn other_level_ticking_keeps_the_computer_on() {
    let mut r = Rig::new();
    // 站在电脑北边，面前就是它的正面
    r.g.player.pos = DVec3::new(0.5, 64.0, -1.5);
    r.put("cc_system_devices:system_computer[facing=north,state=off]", P);
    click(&mut r);
    let id = r.opened();
    r.shows("开好机", |r| r.rows().iter().any(|l| l == ">"));
    r.types("abc");
    r.line(TYPED);
    assert!(running(&r, id), "世界甲里开着的电脑应记在服务器上");
    assert_eq!(r.edit(|e| unit(e, P).map(|u| (u.id, u.on))), Some((Some(id), true)), "前提：世界甲里那台开着");

    let mut lv = Level::new(2);
    lv.set_hooks(r.g.lv.hooks.clone());
    lv.dimension = Identifier::parse("rmc_test:other").unwrap();
    (lv.time, lv.save_dir) = (r.g.lv.time, r.g.lv.save_dir.clone());
    let mut w = Flat::default();
    switch(&mut r, &mut lv, &mut w);
    assert_eq!(r.at(P), AIR, "前提：世界乙同一格是空气");
    assert!(r.edit(|e| e.loaded_at(P)), "前提：世界乙那一格已经加载");
    assert!(r.g.lv.hooks.has_level_ticks(), "前提：世界乙走刻时会叫到模组");
    let before = r.g.lv.time;
    r.tick();
    assert_eq!(r.g.lv.time, before + 1, "前提：世界乙真的走了一刻");
    // 要在回世界甲之前看：关掉的话，回去以后方块会让它自己重新开机
    assert!(running(&r, id), "世界乙走了一刻，世界甲的电脑应还开着");

    switch(&mut r, &mut lv, &mut w);
    assert_eq!(reg().block(r.at(P)).name, reg().block(block("cc_system_devices:system_computer")).name, "前提：回到了世界甲");
    r.tick();
    assert!(running(&r, id), "回到世界甲以后还开着");
    assert_eq!(r.edit(|e| unit(e, P).map(|u| (u.id, u.on))), Some((Some(id), true)), "方块上也记着开着");
    // 没有重新开过机：打了一半的字还在
    click(&mut r);
    assert_eq!(r.opened(), id, "打开的还是那一台");
    r.line(TYPED);
    assert!(r.on(), "界面上也是开着的");
}
