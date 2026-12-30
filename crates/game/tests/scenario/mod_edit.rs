//! 场景测试：模组自己做一批改动的命令 `Cmd::Edit`（openspec 变更 effortless-mod，`specs/mod-events/spec.md`）。

use game::access::EditWorld;
use game::bus::apply;
use game::inventory::Inventory;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::{Cmd, PlayerItems};
use sim::item::Stack;
use sim::level::Level;
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use world::{AIR, BlockId, STONE};

#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const AT: IVec3 = IVec3::new(3, 64, 0);

fn run(cmds: Vec<Cmd>, inv: &mut Inventory) -> Flat {
    let (mut p, mut w, mut lv) = (Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival), Flat::default(), Level::new(1));
    apply(cmds, &mut p, inv, &mut w, &mut lv, &mut None);
    w
}

/// mod-events / 模组自己做一批改动 / 放方块并扣物品
#[test]
fn places_and_takes_items() {
    let mut inv = Inventory::default();
    inv.items = [const { None }; 36];
    inv.items[0] = Stack::named("stone", 10);
    inv.offhand = Stack::named("torch", 2);
    let step = Cmd::edit(|cx| {
        cx.edits.set(AT, STONE);
        let s = cx.items.slots[0].clone().expect("应看得到第 0 格");
        cx.items.slots[0] = s.with(s.count - 1);
        cx.items.slots[PlayerItems::OFFHAND] = None;
        cx.cmds.push(Cmd::Give(Stack::named("dirt", 1).unwrap()));
    });
    let w = run(vec![step], &mut inv);
    assert_eq!(w.block(AT.x, AT.y, AT.z), STONE, "世界里应有那块石头");
    assert_eq!((inv.items[0].clone(), inv.offhand), (Stack::named("stone", 9), None));
    assert_eq!(inv.items[1], Stack::named("dirt", 1), "接着执行的命令看到的是写回以后的物品栏");
}

/// mod-events / 模组自己做一批改动 / 排在前后的命令按次序
#[test]
fn runs_in_order_with_other_commands() {
    let seen: Arc<Mutex<Vec<BlockId>>> = Arc::default();
    let look = || {
        let seen = seen.clone();
        Cmd::edit(move |cx| seen.lock().unwrap().push(cx.edits.get(AT)))
    };
    run(vec![look(), Cmd::SetBlock(AT, STONE), look()], &mut Inventory::default());
    assert_eq!(*seen.lock().unwrap(), [AIR, STONE]);
}

/// mod-events / 模组自己做一批改动 / 盔甲、鼠标拿着的也写得回去
#[test]
fn writes_back_armor_and_carried() {
    let mut inv = Inventory::default();
    inv.armor[2] = Stack::named("iron_chestplate", 1);
    inv.carried = Stack::named("stone", 5);
    let step = Cmd::edit(|cx| {
        assert_eq!(cx.items.armor[2], Stack::named("iron_chestplate", 1), "看得到身上穿的");
        cx.items.armor[2] = None;
        cx.items.carried = cx.items.carried.clone().and_then(|s| s.with(2));
    });
    run(vec![step], &mut inv);
    assert_eq!((inv.armor[2].clone(), inv.carried), (None, Stack::named("stone", 2)));
}

/// mod-events / 模组连着生物一起改 / 让生物掉血再接着做
#[test]
fn edits_mobs_along_with_the_world() {
    use sim::mob::{Kind, Mobs};
    let hooks = Arc::new(sim::hooks::build(&[], &Default::default()).unwrap());
    let mut g = game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks);
    let mut w = Flat::default();
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 5.5), false, false);
    g.inv.items[0] = Stack::named("stone", 3);
    let seen: Arc<Mutex<Vec<BlockId>>> = Arc::default();
    let after = seen.clone();
    let step = Cmd::edit_mobs(move |cx| {
        assert!(cx.bbox_seen(id, 0.0).is_none(), "没说时刻的按现在算");
        let m = cx.mobs.get_mut(id).expect("看得到生物");
        m.health -= 4.0;
        cx.edits.set(AT, STONE);
        cx.items.slots[0] = None;
        let after = after.clone();
        cx.cmds.push(Cmd::edit(move |cx| after.lock().unwrap().push(cx.edits.get(AT))));
    });
    g.lv.asks.push(step);
    let before = g.mobs.get(id).unwrap().health;
    g.tick(&mut w, &mut game::NoHost::default());
    assert_eq!(g.mobs.get(id).map(|m| m.health), Some(before - 4.0));
    assert_eq!((w.block(AT.x, AT.y, AT.z), g.inv.items[0].clone()), (STONE, None));
    assert_eq!(*seen.lock().unwrap(), [STONE], "接着执行的看得到改过的世界");
}

/// mod-events / 模组连着生物一起改 / 世界停着不走
#[test]
fn level_tick_stops_with_the_world() {
    use std::sync::atomic::{AtomicU32, Ordering};
    static TICKS: AtomicU32 = AtomicU32::new(0);
    static COUNTS: sim::hooks::ModDef = sim::hooks::ModDef {
        id: "rmc_test_level_tick",
        deps: &[],
        init: |r| {
            r.on_level_tick(|_| {
                TICKS.fetch_add(1, Ordering::Relaxed);
            });
        },
    };
    let mut g = game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.lv.set_hooks(Arc::new(sim::hooks::build(&[&COUNTS], &Default::default()).unwrap()));
    let mut w = Flat::default();
    let mut two = |g: &mut game::Game| (0..2).for_each(|_| drop(g.tick(&mut w, &mut game::NoHost::default())));
    two(&mut g);
    assert_eq!(TICKS.load(Ordering::Relaxed), 2);
    g.lv.tick.set_frozen(true);
    two(&mut g);
    assert_eq!(TICKS.load(Ordering::Relaxed), 2, "停着不调");
}

/// mod-events / 模组打得到玩家 / 模组的子弹
#[test]
fn a_mod_shoots_a_player() {
    use game::{NoHost, Someone};
    use sim::commands::Me;
    use sim::gamerules::Rule;
    // (规则, 伤害, 剩多少血)
    for (pvp, damage, left) in [(true, 6.0, 14.0), (false, 6.0, 20.0), (true, 100.0, 0.0)] {
        let mut g = game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.lv.set_hooks(Arc::new(sim::hooks::build(&[], &Default::default()).unwrap()));
        g.lv.game_rules.set(Rule::PVP, pvp as i32);
        g.set_me(Me::new("甲", 1));
        let mut yi = Someone::new(Me::new("乙", 2), GameMode::Survival);
        yi.player = Player::new(DVec3::new(0.5, 64.0, 6.5), GameMode::Survival);
        (yi.player.on_ground, yi.spawned) = (true, true);
        let yi = g.join(yi);
        let mut w = Flat::default();
        g.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
        assert_eq!(g.body_of(yi).unwrap().vitals.health, 20.0, "前提：乙满血");
        let hit: Arc<Mutex<Vec<bool>>> = Arc::default();
        let out = hit.clone();
        g.lv.asks.push(Cmd::edit_mobs(move |cx| {
            assert!(cx.others.get(yi).is_some(), "看得到乙");
            assert!(cx.others.get(cx.id).is_none(), "自己不算别的玩家");
            out.lock().unwrap().push(cx.others.shoot(cx.id, yi, cx.edits, cx.mobs, cx.player.pos, damage));
        }));
        g.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
        let b = g.body_of(yi).unwrap();
        assert_eq!((hit.lock().unwrap().as_slice(), b.vitals.health), (&[pvp][..], left), "pvp = {pvp}，伤害 {damage}");
        if left > 0.0 {
            assert_eq!(b.pos.z > 6.5 || b.delta.z > 0.0, pvp, "pvp = {pvp}：打中了才被往后推");
        } else {
            let said = b.vitals.dead.clone().expect("应死了");
            assert!(said.contains('甲'), "死亡消息要写是谁：{said}");
        }
    }
}
