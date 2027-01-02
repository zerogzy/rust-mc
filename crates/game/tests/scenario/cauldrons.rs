//! 场景测试：炼药锅照原版 26.3 对齐的几处（fix/vanilla-small-gaps-5）。每条测试上面写它照的是原版哪一段。

use game::access::EditWorld;
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::level::Event as Lv;
use sim::mob::Kind;
use sim::player::GameMode;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE, id_of, reg};

/// 炼药锅在哪。
const POT: IVec3 = IVec3::new(2, 64, 0);

/// y < 64 是石头，改过的格子记在表里。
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
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

fn block(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("前提：有方块 {name}"))
}

/// 装着 `level` 级东西的炼药锅（`water_cauldron`、`powder_snow_cauldron`）。
fn filled(name: &str, level: u8) -> BlockId {
    let id = reg().with(block(name), "level", &level.to_string());
    assert_eq!(reg().get(id, "level"), Some(level.to_string().as_str()), "前提：{name} 有 {level} 级");
    id
}

/// 玩家站在锅旁边，锅是 `pot`。
fn game(mode: GameMode, pot: BlockId) -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), mode);
    g.player.flying = false;
    g.player.on_ground = true;
    g.spawned = true;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    let mut w = Flat::default();
    w.apply(&[(POT.to_array(), pot)]);
    (g, w)
}

/// 锅现在是什么：(名字, 几级)。
fn pot(w: &Flat) -> (&'static str, Option<&'static str>) {
    let id = w.block(POT.x, POT.y, POT.z);
    (reg().block(id).name, reg().get(id, "level"))
}

/// 物品栏里的：(第几格, 名字, 几个)。
fn items(g: &Game) -> Vec<(usize, &'static str, u8)> {
    g.inv.items.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.name(), s.count))).collect()
}

// CauldronInteractions.shulkerBoxInteraction：不出声；洗出来的只有一个；创造模式手里的不少，洗好的照样放进物品栏
// （`createFilledResult` 的 `limitCreativeStackSize` 是假）
#[test]
fn 洗潜影盒() {
    let wash = |mode, count| {
        let (mut g, mut w) = game(mode, filled("water_cauldron", 3));
        // 带着名字：换了颜色别的都留着（`transmuteCopy`）
        let title = sim::item::Name::new("染色潜影盒");
        let dyed = Stack::named("red_shulker_box", count).unwrap().with_title(title.clone());
        g.inv.items[0] = Some(dyed);
        let hit = BlockHit { pos: POT, normal: IVec3::NEG_X, point: POT.as_dvec3() + DVec3::new(0.0, 0.5, 0.5), inside: false };
        g.act(Action::UseItemOn { hit }, &mut w);
        assert_eq!(pot(&w), ("water_cauldron", Some("2")), "用掉一级水");
        let sounds: Vec<_> = g.lv.events.iter().filter_map(|e| if let Lv::Sound { name, .. } = e { Some(name.to_string()) } else { None }).collect();
        assert!(sounds.is_empty(), "洗的时候不出声：{sounds:?}");
        let clean = g.inv.items.iter().flatten().find(|s| s.name() == "shulker_box").expect("洗好的在物品栏里");
        assert_eq!(clean.title(), &title, "名字还在");
        items(&g)
    };
    assert_eq!(wash(GameMode::Survival, 1), [(0, "shulker_box", 1)]);
    // 原版叠不起来，但命令给得出一叠：每次只洗一个
    assert_eq!(wash(GameMode::Survival, 3), [(0, "red_shulker_box", 2), (1, "shulker_box", 1)]);
    assert_eq!(wash(GameMode::Creative, 1), [(0, "red_shulker_box", 1), (1, "shulker_box", 1)]);
}

/// 锅底（4 像素高）正中间。
fn inside() -> DVec3 {
    POT.as_dvec3() + DVec3::new(0.5, 0.25, 0.5)
}

fn tick(g: &mut Game, w: &mut Flat, n: usize) {
    for _ in 0..n {
        g.tick(w, &mut NoHost::default());
    }
}

/// 让玩家站到 `at`。
fn stand(g: &mut Game, at: DVec3) {
    (g.player.pos, g.player.old_pos) = (at, at);
}

// LavaCauldronBlock.entityInside：点着、扣 4 滴血
#[test]
fn 岩浆锅烫人() {
    // 走一刻，返回 (血, 烧着没有)
    let burnt = |at| {
        let (mut g, mut w) = game(GameMode::Survival, block("lava_cauldron"));
        stand(&mut g, at);
        tick(&mut g, &mut w, 1);
        (g.player.vitals.health, g.player.vitals.fire > 250)
    };
    assert_eq!(burnt(inside()), (16.0, true));
    assert_eq!(burnt(POT.as_dvec3() + DVec3::new(0.0, 1.0, 0.5)), (20.0, false), "站在锅沿上");
    assert_eq!(burnt(POT.as_dvec3() + DVec3::new(-0.3, 0.0, 0.5)), (20.0, false), "贴着锅站");
}

#[test]
fn 岩浆锅烫生物() {
    let (mut g, mut w) = game(GameMode::Survival, block("lava_cauldron"));
    // 狼宽 0.6，站得进去；血 8
    let id = g.mobs.spawn(Kind::Wolf, inside(), false, false);
    assert_eq!(g.mobs.get(id).unwrap().health, 8.0, "前提");
    // 碰着什么每 10 刻看一次（`Mobs::hazards`），轮到哪一刻看编号
    for _ in 0..10 {
        tick(&mut g, &mut w, 1);
        if g.mobs.get(id).unwrap().on_fire() {
            break;
        }
    }
    let m = g.mobs.get(id).unwrap();
    assert_eq!((m.health, m.on_fire()), (4.0, true));
}

#[test]
fn 岩浆锅烧掉掉落物() {
    let left = |pot, name| {
        let (mut g, mut w) = game(GameMode::Survival, pot);
        // 在锅的那一头，离玩家远一点，捡不着
        stand(&mut g, DVec3::new(-5.5, 64.0, 0.5));
        g.drops.spawn_item(inside(), DVec3::ZERO, Stack::named(name, 1).unwrap(), 10);
        tick(&mut g, &mut w, 3);
        g.drops.list.len()
    };
    assert_eq!(left(block("lava_cauldron"), "stick"), 0);
    assert_eq!(left(filled("water_cauldron", 3), "stick"), 1, "对照：水锅");
}

/// 灭一次火以后锅变成什么（`LayeredCauldronBlock.handleEntityOnFireInside`：少一级，细雪化成水）。
const DOUSED: [(&str, u8, (&str, Option<&str>)); 4] = [
    ("water_cauldron", 3, ("water_cauldron", Some("2"))),
    ("water_cauldron", 1, ("cauldron", None)),
    ("powder_snow_cauldron", 3, ("water_cauldron", Some("2"))),
    ("powder_snow_cauldron", 1, ("cauldron", None)),
];

// LayeredCauldronBlock.entityInside
#[test]
fn 锅里灭火() {
    for (name, level, want) in DOUSED {
        let (mut g, mut w) = game(GameMode::Survival, filled(name, level));
        stand(&mut g, inside());
        tick(&mut g, &mut w, 2);
        assert_eq!(pot(&w), (name, Some(level.to_string().as_str())), "没着火的站进去不变");
        g.player.vitals.fire = 100;
        tick(&mut g, &mut w, 1);
        assert!(g.player.vitals.fire <= 0, "{name} {level} 级：灭了");
        assert_eq!(pot(&w), want);
        tick(&mut g, &mut w, 5);
        assert_eq!(pot(&w), want, "灭了以后不再少");
    }
}

#[test]
fn 生物在锅里灭火() {
    for (name, level, want) in DOUSED {
        let (mut g, mut w) = game(GameMode::Survival, filled(name, level));
        let id = g.mobs.spawn(Kind::Wolf, inside(), false, false);
        tick(&mut g, &mut w, 2);
        assert_eq!(pot(&w), (name, Some(level.to_string().as_str())), "没着火的站进去不变");
        g.mobs.get_mut(id).unwrap().ignite(100);
        tick(&mut g, &mut w, 1);
        assert!(!g.mobs.get(id).unwrap().on_fire(), "{name} {level} 级：灭了");
        assert_eq!(pot(&w), want);
        tick(&mut g, &mut w, 5);
        assert_eq!(pot(&w), want, "灭了以后不再少");
    }
}

// Entity.checkInsideBlocks：死了的不算。烧死的那一刻火还没灭，锅不少
#[test]
fn 烧死的不用掉一级() {
    // 走一刻：着火的数是 20 的倍数时扣 1 点血。返回 (死了没有, 锅几级)
    let player = |health| {
        let (mut g, mut w) = game(GameMode::Survival, filled("water_cauldron", 3));
        stand(&mut g, inside());
        (g.player.vitals.health, g.player.vitals.fire) = (health, 100);
        tick(&mut g, &mut w, 1);
        (g.player.vitals.dead.is_some(), pot(&w).1)
    };
    assert_eq!(player(20.0), (false, Some("2")), "对照");
    assert_eq!(player(1.0), (true, Some("3")));
    let mob = |health| {
        let (mut g, mut w) = game(GameMode::Survival, filled("water_cauldron", 3));
        let id = g.mobs.spawn(Kind::Wolf, inside(), false, false);
        let m = g.mobs.get_mut(id).unwrap();
        (m.health, m.fire) = (health, 100);
        tick(&mut g, &mut w, 1);
        (g.mobs.get(id).is_none_or(|m| !m.alive()), pot(&w).1)
    };
    assert_eq!(mob(8.0), (false, Some("2")), "对照");
    assert_eq!(mob(1.0), (true, Some("3")));
}

// ServerLevel.mayInteract：出生点保护里、世界边界外，火照样灭，锅不少
#[test]
fn 动不了的锅不少() {
    let douse = |set: fn(&mut Game, &mut Flat)| {
        let (mut g, mut w) = game(GameMode::Survival, filled("water_cauldron", 3));
        set(&mut g, &mut w);
        stand(&mut g, inside());
        g.player.vitals.fire = 100;
        tick(&mut g, &mut w, 1);
        assert!(g.player.vitals.fire <= 0, "灭了");
        pot(&w).1
    };
    assert_eq!(douse(|_, _| ()), Some("2"), "对照");
    assert_eq!(douse(|g, _| g.hands_on.guard = Some((POT, 0))), Some("3"), "出生点保护");
    // 边界是 ±1.5，锅在 x = 2
    assert_eq!(douse(|g, w| assert!(g.execute("worldborder set 3", PermissionLevel::Owners, w).error.is_none())), Some("3"), "世界边界外");
    assert_eq!(douse(|g, _| g.lv.client_side = true), Some("3"), "联机的客户端只预测火灭，锅等服务端说");
}
