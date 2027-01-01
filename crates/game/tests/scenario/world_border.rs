//! 场景测试：世界边界（openspec 变更 commands-world，`specs/world-border/spec.md`、design.md D1–D3）。
//!
//! 每条测试上面写它守的场景；规格里没有单独场景的，写明出自哪一节。能走 `Game::tick`、命令、玩家动作的都走真实入口。
//! 「远处不画」由 `crates/client/src/border.rs` 的单元测试守；D5（强制加载）不属于这份规格。
//! 边界都以 0、0 为中心：`worldborder set 20` 就是四条边各在 ±10。

use game::access::{EditWorld, Sight};
use game::interact::Event;
use game::{Action, Game, NoHost, PlayerAct, Pointed};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::border::{Border, MAX_CENTER, Status};
use sim::collide::BlockHit;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::level::{BlockEntity, Event as Lv, Falling, kind};
use sim::mob::{Kind, flag};
use sim::player::{GameMode, Keys};
use sim::things::{Frame, Stand};
use sim::uses::Menu;
use sim::vitals::Cause;
use std::collections::{HashMap, HashSet};
use world::{AIR, BlockId, GRASS, STONE, id_of, reg};

// ---------------- 世界和一刻 ----------------

/// 最高一格是 y = 63 的平地，最上面一层是 `top`，改过的格子记在表里。
struct Flat {
    top: BlockId,
    cells: HashMap<[i32; 3], BlockId>,
}

impl Default for Flat {
    fn default() -> Self {
        Self { top: STONE, cells: HashMap::new() }
    }
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.cells.get(&[x, y, z]).copied().unwrap_or(match y {
            ..63 => STONE,
            63 => self.top,
            _ => AIR,
        })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.cells.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

/// 生存玩家站在 `pos`，不在飞，物品栏空着；边界是默认的。
fn game_at(pos: DVec3) -> (Game, Flat) {
    let mut g = Game::new(pos, GameMode::Survival);
    g.player.flying = false;
    g.player.on_ground = true;
    g.spawned = true;
    g.time.speed = 1.0;
    g.time.paused = false;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    (g, Flat::default())
}

fn game() -> (Game, Flat) {
    game_at(DVec3::new(0.5, 64.0, 0.5))
}

/// 执行一条命令，报错就失败。
fn run(g: &mut Game, w: &mut Flat, line: &str) {
    let o = g.execute(line, PermissionLevel::Owners, w);
    assert!(o.error.is_none(), "{line}：{:?}", o.error);
}

fn tick(g: &mut Game, w: &mut Flat, n: usize) {
    for _ in 0..n {
        g.tick(w, &mut NoHost::default());
    }
}

/// 从现在起一直按着这些键。
fn press(g: &mut Game, w: &mut Flat, keys: Keys) {
    g.act(Action::PlayerInput { keys, aim: None, shift: false, look: None }, w);
}

fn forward() -> Keys {
    Keys { forward: true, ..Default::default() }
}

fn at(w: &Flat, p: IVec3) -> BlockId {
    w.block(p.x, p.y, p.z)
}

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("前提：有物品 {name}"))
}

/// 差不到十万分之一格。
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

/// 朝东（x 变大）的偏航角。
const EAST: f32 = -90.0;

// ---------------- 大小和渐变 ----------------

/// 「大小和渐变」的正文：默认值
#[test]
fn defaults_match_vanilla() {
    let (g, _) = game();
    let b = &g.lv.border;
    assert_eq!((b.center(), b.size()), ((0.0, 0.0), 59999968.0));
    assert_eq!((b.damage_per_block, b.safe_zone, b.warning_blocks, b.warning_time), (0.2, 5.0, 5, 300));
    assert_eq!((b.status(), b.lerp_time()), (Status::Stationary, 0));
}

/// 场景：走完停在目标
#[test]
fn lerp_stops_at_target() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 100");
    run(&mut g, &mut w, "worldborder set 60 20t");
    assert_eq!(g.lv.border.size(), 100.0, "下一刻才开始变");
    // 每刻一步、按比例：20 刻缩 40 格，一刻 2 格
    for n in 1..=20 {
        tick(&mut g, &mut w, 1);
        assert!(close(g.lv.border.size(), 100.0 - 2.0 * n as f64), "第 {n} 刻是 {}", g.lv.border.size());
    }
    for _ in 0..10 {
        tick(&mut g, &mut w, 1);
        assert_eq!((g.lv.border.size(), g.lv.border.lerp_time(), g.lv.border.status()), (60.0, 0, Status::Stationary));
    }
}

/// 场景：冻结
#[test]
fn freeze_pauses_lerp() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 100");
    run(&mut g, &mut w, "worldborder set 60 20t");
    tick(&mut g, &mut w, 10);
    assert!(close(g.lv.border.size(), 80.0), "前提：走到一半，实际 {}", g.lv.border.size());
    run(&mut g, &mut w, "tick freeze");
    let half = g.lv.border.clone();
    tick(&mut g, &mut w, 20);
    assert_eq!(g.lv.border, half, "冻结时不变");
    run(&mut g, &mut w, "tick unfreeze");
    tick(&mut g, &mut w, 5);
    assert!(close(g.lv.border.size(), 70.0), "解冻以后接着变，实际 {}", g.lv.border.size());
    tick(&mut g, &mut w, 5);
    assert_eq!((g.lv.border.size(), g.lv.border.status()), (60.0, Status::Stationary));
}

/// 「大小和渐变」的正文、design.md D1：四条边不超过 ±29999984
#[test]
fn edges_are_clamped() {
    let mut b = Border::default();
    b.set_center(20_000_000.0, -20_000_000.0);
    let e = b.bounds();
    assert_eq!((e.max_x, e.min_z), (MAX_CENTER, -MAX_CENTER));
    assert_eq!(MAX_CENTER, 29_999_984.0);
    // 没碰到限制的那两条照算
    assert_eq!((e.min_x, e.max_z), (-9_999_984.0, 9_999_984.0));
}

// ---------------- 挡住移动 ----------------

/// 场景：玩家走不出去
#[test]
fn player_cannot_walk_out() {
    // 四个方向都试：偏航角、朝哪
    for (yaw, dir) in [(EAST, DVec3::X), (90.0, -DVec3::X), (0.0, DVec3::Z), (180.0, -DVec3::Z)] {
        for jump in [false, true] {
            let (mut g, mut w) = game_at(dir * 8.0 + DVec3::Y * 64.0);
            run(&mut g, &mut w, "worldborder set 20");
            g.player.y_rot = yaw;
            press(&mut g, &mut w, Keys { jump, ..forward() });
            for _ in 0..40 {
                tick(&mut g, &mut w, 1);
                assert!(g.player.pos.dot(dir) + 0.3 <= 10.0 + 1e-5, "朝 {dir} 走出去了：{}", g.player.pos);
            }
            assert!(close(g.player.pos.dot(dir) + 0.3, 10.0), "朝 {dir}（跳 {jump}）身体应贴着边界，在 {}", g.player.pos);
        }
    }
}

/// 场景：玩家走不出去（对照：没有边界时同样 40 刻走过了 x = 10）
#[test]
fn player_walks_past_without_border() {
    let (mut g, mut w) = game_at(DVec3::new(8.0, 64.0, 0.5));
    g.player.y_rot = EAST;
    press(&mut g, &mut w, forward());
    tick(&mut g, &mut w, 40);
    assert!(g.player.pos.x > 12.0, "在 {}", g.player.pos);
}

/// design.md D2：上台阶那次也看边界——边界外贴着一块台阶，不能踩上去
#[test]
fn player_cannot_step_up_out() {
    let slab = id_of("minecraft:stone_slab").expect("前提：有石台阶");
    assert!(reg().is(slab, "type", "bottom"), "前提：默认是下半块");
    let walk = |border: bool| {
        let (mut g, mut w) = game_at(DVec3::new(8.0, 64.0, 0.5));
        w.apply(&[([10, 64, 0], slab), ([11, 64, 0], slab)]);
        if border {
            run(&mut g, &mut w, "worldborder set 20");
        }
        g.player.y_rot = EAST;
        press(&mut g, &mut w, forward());
        tick(&mut g, &mut w, 14);
        g.player.pos
    };
    let free = walk(false);
    assert!(free.x > 10.0 && free.y > 64.4, "前提：没有边界时踩上去了，在 {free}");
    let p = walk(true);
    assert!(close(p.x, 9.7) && close(p.y, 64.0), "在 {p}");
}

/// design.md D2：墙是取整以后的边框——边界在 9.5，挡在 10
#[test]
fn wall_is_rounded_outward() {
    let (mut g, mut w) = game_at(DVec3::new(8.0, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 19");
    g.player.y_rot = EAST;
    press(&mut g, &mut w, forward());
    tick(&mut g, &mut w, 40);
    assert!(close(g.player.pos.x + 0.3, 10.0), "在 {}", g.player.pos);
}

/// 场景：从外面回来
#[test]
fn player_walks_back_in() {
    let (mut g, mut w) = game_at(DVec3::new(15.0, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    g.player.y_rot = 90.0;
    press(&mut g, &mut w, forward());
    tick(&mut g, &mut w, 60);
    let p = g.player.pos;
    assert!(p.x < 9.0 && p.x > -10.0, "应走回里面，在 {p}");
    assert!(close(p.y, 64.0), "没被墙顶起来，在 {p}");
}

/// 「挡住移动」的正文：已经在外面的不受阻挡，也能往更远处走
#[test]
fn player_outside_walks_away() {
    let (mut g, mut w) = game_at(DVec3::new(12.0, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    g.player.y_rot = EAST;
    press(&mut g, &mut w, forward());
    tick(&mut g, &mut w, 20);
    assert!(g.player.pos.x > 14.0, "在 {}", g.player.pos);
}

/// 「挡住移动」的正文：在东边外面往南走，南边那条边也不挡
#[test]
fn player_outside_passes_the_other_edge() {
    let (mut g, mut w) = game_at(DVec3::new(15.0, 64.0, 8.0));
    run(&mut g, &mut w, "worldborder set 20");
    g.player.y_rot = 0.0;
    press(&mut g, &mut w, forward());
    tick(&mut g, &mut w, 20);
    assert!(g.player.pos.z > 10.5, "在 {}", g.player.pos);
}

/// 场景：生物和掉落物
#[test]
fn mob_and_item_stay_inside() {
    // 每刻都往东推；返回羊和掉落物的东边
    let push = |border: bool| {
        let (mut g, mut w) = game();
        if border {
            run(&mut g, &mut w, "worldborder set 20");
        }
        let id = g.mobs.spawn(Kind::Sheep, DVec3::new(8.0, 64.0, 3.5), false, false);
        g.drops.spawn_item(DVec3::new(8.0, 64.0, -3.5), DVec3::ZERO, stack("stone", 1), 10);
        for _ in 0..40 {
            let i = g.mobs.find(id).expect("羊应还在");
            g.mobs.list[i].vel.x = 0.3;
            g.drops.list[0].delta.x = 0.3;
            tick(&mut g, &mut w, 1);
        }
        (g.mobs.get(id).expect("羊应还在").bbox().max.x, g.drops.list[0].bbox().max.x)
    };
    let (sheep, item) = push(false);
    assert!(sheep > 12.0 && item > 12.0, "前提：没有边界时推出去了，羊 {sheep}，掉落物 {item}");
    let (sheep, item) = push(true);
    assert!(close(sheep, 10.0), "羊的东边在 {sheep}");
    assert!(close(item, 10.0), "掉落物的东边在 {item}");
}

/// 「挡住移动」的正文：下落的方块
#[test]
fn falling_block_stays_inside() {
    let fall = |border: bool| {
        let (mut g, mut w) = game();
        if border {
            run(&mut g, &mut w, "worldborder set 20");
        }
        let pos = DVec3::new(8.0, 100.0, 3.5);
        g.lv.falling.push(Falling { pos, old: pos, vel: DVec3::ZERO, id: id_of("minecraft:sand").unwrap(), time: 0, fall: 0.0, key: 0 });
        for _ in 0..20 {
            g.lv.falling[0].vel.x = 0.3;
            tick(&mut g, &mut w, 1);
        }
        let p = g.lv.falling[0].pos;
        assert!(p.y < 99.0, "前提：在往下掉，在 {p}");
        p.x + 0.49
    };
    assert!(fall(false) > 12.0, "前提：没有边界时出去了");
    let east = fall(true);
    assert!(close(east, 10.0), "东边在 {east}");
}

/// 从 `eye` 朝 `dir` 扔一个鸡蛋，走到它碎，返回碎在哪。
fn egg(g: &mut Game, w: &mut Flat, eye: DVec3, dir: DVec3) -> DVec3 {
    assert!(g.mobs.throw_egg("egg", eye, dir), "前提：扔得出鸡蛋");
    for _ in 0..100 {
        // 只走世界这一步：碎的事件留在 `lv.events` 里
        g.world_tick(w, false);
        if g.mobs.shots.is_empty() {
            let bits = g.lv.events.iter().find_map(|e| if let Lv::Bits { pos, .. } = e { Some(*pos) } else { None });
            return bits.expect("碎了应有碎屑");
        }
    }
    panic!("鸡蛋飞了 100 刻还没碎");
}

/// design.md D2：弹丸从里面飞到外面时在边界上命中；从外面往里飞不挡
#[test]
fn projectile_breaks_on_border() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 20");
    let p = egg(&mut g, &mut w, DVec3::new(6.0, 70.0, 3.5), DVec3::X);
    assert!((p.x - 10.0).abs() < 1e-3 && p.y > 68.0, "应碎在边界上，碎在 {p}");

    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 20");
    let p = egg(&mut g, &mut w, DVec3::new(15.0, 70.0, 3.5), -DVec3::X);
    assert!(p.x < 5.0, "从外面应飞进来，碎在 {p}");
}

/// design.md D2（照 `clipIncludingBorder`）：同一刻里先出边界、再碰到外面的方块，也算打在边界上
#[test]
fn projectile_hits_border_before_block_outside() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 20");
    w.apply(&[([11, 70, 3], STONE)]);
    // 一刻飞 1.5 格：9.6 → 11.1，边界在 10，石头的面在 11
    let p = egg(&mut g, &mut w, DVec3::new(9.6, 70.6, 3.5), DVec3::X);
    assert!((p.x - 10.0).abs() < 1e-3, "应碎在边界上，碎在 {p}");
}

/// design.md D2：扔出去的瓶子在边界上就碎了，砸不到外面的气球
#[test]
fn thrown_bottle_does_not_break_block_outside() {
    let balloon = reg().default_of("balloon").expect("前提：有一砸就破的气球");
    let survives = |border: bool| {
        let (mut g, mut w) = game();
        if border {
            run(&mut g, &mut w, "worldborder set 20");
        }
        w.apply(&[([11, 69, 3], STONE), ([11, 70, 3], balloon)]);
        // 一刻飞 2 格：9.6 → 11.6，从气球中间穿过
        g.lv.throw_item(DVec3::new(9.6, 70.2, 3.5), DVec3::X * 2.0, stack("glass_bottle", 1), 0.03, 0);
        g.world_tick(&mut w, false);
        assert!(g.lv.thrown.is_empty(), "这一刻就该碎");
        w.block(11, 70, 3) == balloon
    };
    assert!(!survives(false), "前提：没有边界时砸得碎");
    assert!(survives(true), "边界外的气球不该破");
}

// ---------------- 边界外受伤 ----------------

/// 边界到 ±10，玩家站在 (x, 64, 0.5)，走 `ticks` 刻掉多少血。
fn lost(x: f64, buffer: f64, per_block: f64, ticks: usize) -> f32 {
    let (mut g, mut w) = game_at(DVec3::new(x, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    (g.lv.border.safe_zone, g.lv.border.damage_per_block) = (buffer, per_block);
    assert_eq!(g.player.vitals.health, 20.0, "前提：满血");
    tick(&mut g, &mut w, ticks);
    20.0 - g.player.vitals.health
}

/// 场景：超出缓冲
#[test]
fn hurts_beyond_buffer() {
    assert_eq!(lost(40.0, 5.0, 0.2, 1), 5.0, "超出 25 格，每格 0.2");
    assert_eq!(lost(40.0, 5.0, 0.2, 3), 5.0, "受伤的无敌时间里不再扣");
    // 需求正文：取整、至少 1；每格 0 时不受伤
    assert_eq!(lost(24.0, 5.0, 0.2, 1), 1.0, "9 × 0.2 = 1.8，取整是 1");
    assert_eq!(lost(16.0, 5.0, 0.2, 1), 1.0, "1 × 0.2 不到 1，算 1");
    assert_eq!(lost(40.0, 5.0, 0.0, 20), 0.0, "每格伤害是 0");
}

/// 场景：缓冲以内
#[test]
fn no_harm_within_buffer() {
    assert_eq!(lost(14.0, 5.0, 0.2, 20), 0.0);
    // design.md D3：缓冲是 0 时，身子探出去、脚的中心还在里面不受伤，中心出去了才受
    assert_eq!((lost(9.9, 0.0, 0.2, 5), lost(10.1, 0.0, 0.2, 1)), (0.0, 1.0));
}

/// 场景：死亡消息
#[test]
fn death_message() {
    let (mut g, mut w) = game_at(DVec3::new(40.0, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    run(&mut g, &mut w, "worldborder damage amount 100");
    tick(&mut g, &mut w, 1);
    assert!(!g.player.alive(), "前提：玩家死了");
    assert_eq!(g.player.vitals.dead.as_deref(), Some("death.attack.outsideBorder"));
}

/// design.md D3：先看卡在墙里，两样只算一样
#[test]
fn in_wall_takes_precedence() {
    let (mut g, mut w) = game_at(DVec3::new(40.5, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    // 只堵头那一格的话人会趴下，眼睛就不在墙里了
    w.apply(&[([40, 64, 0], STONE), ([40, 65, 0], STONE)]);
    tick(&mut g, &mut w, 1);
    assert_eq!(20.0 - g.player.vitals.health, 1.0, "只有窒息的 1 点，不是边界的 5 点");
}

/// 「边界外受伤」的正文：生物不受伤
#[test]
fn mobs_are_not_hurt() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 20");
    let id = g.mobs.spawn(Kind::Sheep, DVec3::new(40.5, 64.0, 0.5), false, false);
    let before = g.mobs.get(id).unwrap().health;
    tick(&mut g, &mut w, 40);
    let m = g.mobs.get(id).expect("羊应还在");
    assert!(m.pos.x > 20.0, "前提：还在外面，在 {}", m.pos);
    assert_eq!(m.health, before);
}

// ---------------- 边界外不能动 ----------------

/// 玩家在 x = 8.5 拿着铁斧，箱子在 `chest`，边界到 ±10。
fn by_chest(chest: IVec3) -> (Game, Flat) {
    let (mut g, mut w) = game_at(DVec3::new(8.5, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    let id = id_of("minecraft:chest").unwrap();
    w.apply(&[(chest.to_array(), id)]);
    g.lv.restore(chest, kind(id), BlockEntity { items: vec![None; sim::level::slot_count(id)], ..Default::default() });
    g.inv.items[0] = Some(stack("iron_axe", 1));
    (g, w)
}

/// 场景：挖和点
#[test]
fn cannot_dig_or_use_outside() {
    // 边界里最后一格、边界外第一格
    let (inside, outside) = (IVec3::new(9, 64, 1), IVec3::new(10, 64, 1));
    for (chest, works) in [(inside, true), (outside, false)] {
        for action in [PlayerAct::StartDestroyBlock, PlayerAct::MoveDestroyBlock] {
            let (mut g, mut w) = by_chest(chest);
            g.act(Action::PlayerAction { action, pos: chest, direction: -IVec3::X }, &mut w);
            tick(&mut g, &mut w, 3);
            assert_eq!(g.hands_on.digging().0, works, "{chest} {action:?}：在挖没有");
            tick(&mut g, &mut w, 60);
            assert_eq!(at(&w, chest) == AIR, works, "{chest} {action:?}：挖掉没有");
        }
        let (mut g, mut w) = by_chest(chest);
        let hit = BlockHit { pos: chest, normal: -IVec3::X, point: chest.as_dvec3() + DVec3::new(0.0625, 0.5, 0.5), inside: false };
        g.act(Action::UseItemOn { hit }, &mut w);
        let open = g.hands_on.events.iter().any(|e| matches!(e, Event::Open(Menu::Chest(p, _)) if *p == chest));
        assert_eq!(open, works, "{chest}：箱子打开没有，{:?}", g.hands_on.events);
    }
}

/// 边界里、边界外各站一处（脚的 x），和里面的才有反应。
const PLACES: [(f64, bool); 2] = [(9.5, true), (10.5, false)];

/// 场景：打外面的生物
#[test]
fn cannot_hit_or_shear_mob_outside() {
    for (x, works) in PLACES {
        let sheep = || {
            let (mut g, mut w) = game_at(DVec3::new(8.5, 64.0, 0.5));
            run(&mut g, &mut w, "worldborder set 20");
            let id = g.mobs.spawn(Kind::Sheep, DVec3::new(x, 64.0, 1.5), false, false);
            (g, w, id)
        };
        let (mut g, mut w, id) = sheep();
        let before = g.mobs.get(id).unwrap().health;
        g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut w);
        assert_eq!(g.mobs.get(id).unwrap().health < before, works, "羊在 x = {x}：受伤没有");

        let (mut g, mut w, id) = sheep();
        let shears = stack("shears", 1);
        g.inv.items[0] = Some(shears.clone());
        g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::new(x, 64.5, 1.5) }, &mut w);
        assert_eq!(g.mobs.get(id).unwrap().has(flag::SHEARED), works, "羊在 x = {x}：剪了没有");
        assert_eq!(g.inv.items[0] != Some(shears), works, "羊在 x = {x}：剪刀磨损没有");
    }
}

/// 「边界外不能动」的正文：盔甲架和展示框在原版也是实体，在外面一样不能打、不能点
#[test]
fn cannot_touch_stand_or_frame_outside() {
    for (x, works) in PLACES {
        let (mut g, mut w) = game_at(DVec3::new(8.5, 64.0, 0.5));
        run(&mut g, &mut w, "worldborder set 20");
        let pos = DVec3::new(x, 64.0, 1.5);
        g.lv.stands.push(Stand { pos, old: pos, vel: DVec3::ZERO, yaw: 0.0, gear: [const { None }; 3], hit: 0, on_ground: true, key: 0 });
        g.lv.frames.push(Frame { pos: IVec3::new(x.floor() as i32, 65, 0), dir: 2, glow: false, item: None, rot: 0 });
        let (stand, frame) = (Pointed::Stand(0), Pointed::Frame(0));

        g.inv.items[0] = Some(stack("carved_pumpkin", 1));
        g.act(Action::Interact { entity: stand, location: pos + DVec3::Y * 1.7 }, &mut w);
        assert_eq!(g.lv.stands[0].gear.iter().any(Option::is_some), works, "x = {x}：盔甲架戴上没有");
        g.inv.items[0] = Some(stack("stone", 1));
        g.act(Action::Interact { entity: frame, location: pos }, &mut w);
        assert_eq!(g.lv.frames[0].item.is_some(), works, "x = {x}：展示框放进去没有");

        // 盔甲架连打两下就拆；展示框先掉里面的东西，再打才掉框
        for _ in 0..2 {
            g.act(Action::Attack { entity: stand }, &mut w);
            g.act(Action::Attack { entity: frame }, &mut w);
        }
        assert_eq!((g.lv.stands.is_empty(), g.lv.frames.is_empty()), (works, works), "x = {x}：拆掉没有");
    }
}

/// 「边界外不能动」的正文：站在外面的 `interaction` 实体，左键、右键都不记
#[test]
fn interaction_outside_records_nothing() {
    for (x, works) in PLACES {
        // 眼睛高 65.62，朝东平看，正对着它
        let (mut g, mut w) = game_at(DVec3::new(8.5, 64.0, 0.5));
        g.player.y_rot = EAST;
        run(&mut g, &mut w, "worldborder set 20");
        run(&mut g, &mut w, &format!("summon interaction {x} 65.0 0.5"));
        let noted = |g: &Game, key: &str| g.cmd.engine.things()[0].data.get(key).is_some();
        assert!(!noted(&g, "attack") && !noted(&g, "interaction"), "前提：还没人点过");
        g.act(Action::Punch, &mut w);
        assert_eq!((noted(&g, "attack"), noted(&g, "interaction")), (works, false), "x = {x}：左键");
        g.act(Action::UseItem, &mut w);
        assert_eq!((noted(&g, "attack"), noted(&g, "interaction")), (works, works), "x = {x}：右键");
    }
}

/// 场景：往外放
#[test]
fn can_place_outward() {
    let (mut g, mut w) = game_at(DVec3::new(7.5, 64.0, 0.5));
    run(&mut g, &mut w, "worldborder set 20");
    let last = IVec3::new(9, 64, 0);
    w.apply(&[(last.to_array(), STONE)]);
    g.inv.items[0] = Some(stack("stone", 3));
    let hit = |pos: IVec3| BlockHit { pos, normal: IVec3::X, point: pos.as_dvec3() + DVec3::new(1.0, 0.5, 0.5), inside: false };
    g.act(Action::UseItemOn { hit: hit(last) }, &mut w);
    assert_eq!((at(&w, last + IVec3::X), g.inv.items[0].clone().unwrap().count), (STONE, 2), "应放在边界外第一格");
    // 点中的那一格在外面就不行
    g.act(Action::UseItemOn { hit: hit(last + IVec3::X) }, &mut w);
    assert_eq!((at(&w, last + IVec3::X * 2), g.inv.items[0].clone().unwrap().count), (AIR, 2));
}

/// 床头那一格在边界外的床放不下（`AbstractBedBlock.getStateForPlacement` 的 `isWithinBounds(relative)`）
#[test]
fn bed_head_must_be_inside() {
    // 点 x 这一列的地面，朝东放床：床脚在 x、床头在 x + 1
    let bed = |x: i32| {
        let (mut g, mut w) = game_at(DVec3::new(7.5, 64.0, 0.5));
        run(&mut g, &mut w, "worldborder set 20");
        g.inv.items[0] = Some(stack("red_bed", 1));
        (g.player.y_rot, g.player.x_rot) = (EAST, 45.0);
        let floor = IVec3::new(x, 63, 0);
        g.act(Action::UseItemOn { hit: BlockHit { pos: floor, normal: IVec3::Y, point: floor.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false } }, &mut w);
        let part = |x| reg().get(at(&w, IVec3::new(x, 64, 0)), "part");
        (part(x), part(x + 1), g.inv.items[0].is_none())
    };
    assert_eq!(bed(8), (Some("foot"), Some("head"), true), "对照：床头在边界里最后一格");
    assert_eq!(bed(9), (None, None, false), "床头在边界外第一格");
}

/// design.md D3：桶另查命中的那一格——舀不了边界外的水
#[test]
fn bucket_checks_the_hit_block() {
    let scoop = |border: bool| {
        let (mut g, mut w) = game_at(DVec3::new(8.5, 64.0, 0.5));
        if border {
            run(&mut g, &mut w, "worldborder set 20");
        }
        w.apply(&[([10, 64, 0], world::terrain_gen::water())]);
        g.inv.items[0] = Some(stack("bucket", 1));
        // 往东、往下 45° 看：视线在 x = 10 时高 64.1，正好进水
        (g.player.y_rot, g.player.x_rot) = (EAST, 45.0);
        g.act(Action::UseItem, &mut w);
        (g.inv.items[0].clone().map(|s| s.name()), w.block(10, 64, 0) == AIR)
    };
    assert_eq!(scoop(false), (Some("water_bucket"), true), "前提：没有边界时舀得到");
    assert_eq!(scoop(true), (Some("bucket"), false));
}

/// 「边界外不能动」的正文：边界外不自然生成生物（要整个区块都在里面，`canSpawnEntitiesInChunk`）
#[test]
fn no_natural_spawn_outside() {
    // 在 x = 12 附近放很多群羊，返回它们都在哪一列
    let spawn = |border: bool| -> HashSet<i32> {
        let (mut g, mut w) = game();
        w.top = GRASS;
        if border {
            // 边在 ±24：区块 0（0..=15）整个在里面，区块 1（16..=31）只有一半在里面
            run(&mut g, &mut w, "worldborder set 48");
        }
        // 走一刻，边界抄给生物
        tick(&mut g, &mut w, 1);
        g.mobs.list.clear();
        let env = g.mob_env();
        for _ in 0..40 {
            g.mobs.spawn_group(&Sight(&w), Kind::Sheep, 14, 8, &env);
        }
        g.mobs.list.iter().map(|m| m.pos.x.floor() as i32 >> 4).collect()
    };
    assert_eq!(spawn(false), HashSet::from([0, 1]), "前提：没有边界时两个区块都有");
    assert_eq!(spawn(true), HashSet::from([0]));
}

/// 活塞在 (x, 64, 3) 朝东，前面接着放 `front`，通上电走几刻；返回伸出来没有，和这一局。边界到 ±10。
fn piston(border: bool, x: i32, front: &[&str]) -> (bool, Game, Flat) {
    piston_of("piston", border, x, front)
}

/// 同 [`piston`]，活塞是 `block` 这一种。
fn piston_of(block: &str, border: bool, x: i32, front: &[&str]) -> (bool, Game, Flat) {
    let (mut g, mut w) = game();
    if border {
        run(&mut g, &mut w, "worldborder set 20");
    }
    run(&mut g, &mut w, &format!("setblock {x} 64 3 {block}[facing=east]"));
    for (i, name) in front.iter().enumerate() {
        run(&mut g, &mut w, &format!("setblock {} 64 3 {name}", x + 1 + i as i32));
    }
    run(&mut g, &mut w, &format!("setblock {} 64 3 redstone_block", x - 1));
    tick(&mut g, &mut w, 8);
    (reg().is(w.block(x, 64, 3), "extended", "true"), g, w)
}

/// 场景：活塞推外面的方块
#[test]
fn piston_cannot_push_block_outside() {
    let (out, _, w) = piston(false, 8, &["stone", "stone"]);
    assert!(out && w.block(11, 64, 3) == STONE, "前提：没有边界时推得动");
    let (out, _, w) = piston(true, 8, &["stone", "stone"]);
    assert!(!out, "活塞不该伸出来");
    assert_eq!([9, 10, 11].map(|x| w.block(x, 64, 3)), [STONE, STONE, AIR]);
}

/// 场景：活塞往外推
#[test]
fn piston_pushes_into_air_outside() {
    let (out, mut g, mut w) = piston(true, 8, &["stone"]);
    assert!(out, "活塞应伸出来");
    let name = |w: &Flat, x: i32| reg().block(w.block(x, 64, 3)).name;
    assert_eq!(name(&w, 9), "piston_head", "里面的活塞头照常落定");
    for n in 0..20 {
        assert_eq!(name(&w, 10), "moving_piston", "又走了 {n} 刻：外面的石头应停在半路");
        tick(&mut g, &mut w, 1);
    }
    run(&mut g, &mut w, "worldborder set 100");
    tick(&mut g, &mut w, 5);
    assert_eq!(w.block(10, 64, 3), STONE, "边界变大以后应落定");
    assert!(g.lv.moving.is_empty(), "没有还在动的");
    assert_eq!((name(&w, 8), name(&w, 9)), ("piston", "piston_head"), "还通着电，活塞不缩回去");
}

/// `block` 这种活塞把石头推到边界外，再断电。
fn unpowered(block: &str) -> (Game, Flat) {
    let (out, mut g, mut w) = piston_of(block, true, 8, &["stone"]);
    assert!(out, "前提：{block} 伸出来了");
    assert_eq!(cell_name(&w, 10), "moving_piston", "前提：石头停在边界外的半路上");
    run(&mut g, &mut w, "setblock 7 64 3 air");
    (g, w)
}

/// (x, 64, 3) 是什么方块。
fn cell_name(w: &Flat, x: i32) -> &'static str {
    reg().block(w.block(x, 64, 3)).name
}

/// `block` 这种活塞在 x = 8，已经缩回去、停稳了。
fn assert_retracted(w: &Flat, block: &str) {
    assert_eq!((cell_name(w, 8), cell_name(w, 9)), (block, "air"), "应缩回去了");
    assert!(reg().is(w.block(8, 64, 3), "extended", "false"));
}

/// 场景：断电收回（普通活塞）
#[test]
fn piston_retracts_from_stuck_block() {
    let (mut g, mut w) = unpowered("piston");
    tick(&mut g, &mut w, 8);
    assert_retracted(&w, "piston");
    assert_eq!(cell_name(&w, 10), "moving_piston", "石头还停在半路");
    run(&mut g, &mut w, "worldborder set 100");
    tick(&mut g, &mut w, 5);
    assert_eq!(w.block(10, 64, 3), STONE, "边界变大以后石头照样落定");
}

/// 场景：断电收回（粘性活塞）
#[test]
fn sticky_piston_drops_stuck_block() {
    let (mut g, mut w) = unpowered("sticky_piston");
    tick(&mut g, &mut w, 1);
    assert_eq!(w.block(10, 64, 3), STONE, "石头应当场落定");
    tick(&mut g, &mut w, 8);
    assert_retracted(&w, "sticky_piston");
    assert_eq!(w.block(10, 64, 3), STONE, "没被拉回来");
    assert!(g.lv.moving.is_empty(), "没有还在动的");
}

/// 「边界外不能动」的原版细节（`PistonBaseBlock.isPushable` 先看边界再看空气）：活塞头要伸到边界外时，前面是空气也不伸
#[test]
fn piston_head_does_not_leave() {
    assert!(piston(false, 9, &[]).0, "前提：没有边界时伸得出来");
    assert!(!piston(true, 9, &[]).0);
}

/// 场景：方块实体
#[test]
fn furnace_outside_stops() {
    let (mut g, mut w) = game();
    let p = IVec3::new(12, 64, 3);
    let id = reg().with(id_of("minecraft:furnace").unwrap(), "lit", "true");
    w.apply(&[(p.to_array(), id)]);
    let items = vec![Some(stack("raw_iron", 8)), Some(stack("coal", 8)), None];
    g.lv.restore(p, kind(id), BlockEntity { items, data: [1000, 1600, 0, 200], ..Default::default() });
    // 还能烧多久、这一个烧了多久
    let state = |g: &Game| (g.lv.entities[&p].data[0], g.lv.entities[&p].data[2]);
    run(&mut g, &mut w, "worldborder set 100");
    tick(&mut g, &mut w, 10);
    assert_eq!(state(&g), (990, 10), "前提：在里面时烧着");
    run(&mut g, &mut w, "worldborder set 20");
    tick(&mut g, &mut w, 20);
    assert_eq!(state(&g), (990, 10), "到了外面应停在原来的进度");
    assert!(reg().is(at(&w, p), "lit", "true"), "样子也不变");
    run(&mut g, &mut w, "worldborder set 100");
    tick(&mut g, &mut w, 5);
    assert_eq!(state(&g), (985, 15), "边界变大以后接着烧");
}

// ---------------- 出生点 ----------------

/// 世界出生点在 `spawn`、边界宽 100 格，玩家在远处死了重生，40 个不同的随机起点各落在哪。
fn respawns(spawn: IVec3) -> Vec<DVec3> {
    (0..40)
        .map(|n| {
            let (mut g, mut w) = game_at(DVec3::new(30.5, 64.0, 30.5));
            run(&mut g, &mut w, "worldborder set 100");
            g.world_spawn = Some(spawn);
            for _ in 0..n {
                g.lv.int(2);
            }
            g.player.hurt(Cause::Void, 99.0);
            assert!(!g.player.alive(), "前提：玩家死了");
            g.respawn();
            assert!(g.ready(&w) && g.spawned && g.player.alive(), "都加载好了，应该已经落地");
            g.player.pos
        })
        .collect()
}

/// 这些落脚处离 (x, z) 那一格最远几格（x、z 里大的那个）。
fn spread(list: &[DVec3], x: i32, z: i32) -> i32 {
    list.iter().map(|p| (p.x.floor() as i32 - x).abs().max((p.z.floor() as i32 - z).abs())).max().unwrap()
}

/// 场景：出生点在外面
#[test]
fn respawn_at_border_center() {
    // 高度也不能照搬原来的
    for y in [64, 200] {
        let list = respawns(IVec3::new(500, y, 500));
        assert!(spread(&list, 0, 0) <= 10, "应在 0、0 附近：{list:?}");
        assert!(list.iter().all(|p| p.y == 64.0), "应站在地面上：{list:?}");
    }
    // 指南针也指那里
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 100");
    g.world_spawn = Some(IVec3::new(500, 64, 500));
    assert_eq!((g.home().x, g.home().z), (0.5, 0.5));
}

/// 「出生点」的正文：找落脚处的半径不超过到边界的距离，最少 1
#[test]
fn respawn_radius_fits_border() {
    // 离边 10 格以上：照规则的 10 格；离边 3 格：3 格；贴着边：1 格
    for (x, radius) in [(20, 10), (47, 3), (49, 1)] {
        let list = respawns(IVec3::new(x, 64, 0));
        let far = spread(&list, x, 0);
        assert!(far <= radius, "出生点 x = {x}：最远 {far} 格，不该超过 {radius}");
        // 起点是随机的，40 次里总有离得远的
        assert!(far * 2 > radius, "出生点 x = {x}：最远才 {far} 格，半径应是 {radius}");
    }
}

// ---------------- 看得见 ----------------

/// 场景：颜色
#[test]
fn colors() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "worldborder set 100");
    assert_eq!(g.lv.border.status().color(), 0x20A0FF, "不变");
    run(&mut g, &mut w, "worldborder set 200 100t");
    tick(&mut g, &mut w, 1);
    assert_eq!(g.lv.border.status().color(), 0x40FF80, "变大");
    run(&mut g, &mut w, "worldborder set 50 100t");
    tick(&mut g, &mut w, 1);
    assert_eq!(g.lv.border.status().color(), 0xFF3030, "变小");
}

fn assert_red(b: &Border, distance: f64, want: f32) {
    let got = b.warning(distance);
    assert!((got - want).abs() < 1e-6, "离边界 {distance} 格：应是 {want}，实际 {got}");
}

/// 场景：红边
#[test]
fn warning_strength() {
    let b = Border::default();
    assert_eq!(b.warning_blocks, 5, "前提");
    for (distance, want) in [(4.0, 0.2), (1.0, 0.8), (6.0, 0.0), (5.0, 0.0), (-3.0, 1.0)] {
        assert_red(&b, distance, want);
    }
}

/// 「看得见」的正文、design.md D4：边界在变时按变化速度放大警告距离，不超过还差的
#[test]
fn warning_grows_with_speed() {
    let mut b = Border::default();
    // 每刻 0.5 格 × 300 刻 = 150 格，还差 500 格
    b.lerp(1000.0, 500.0, 1000);
    assert_red(&b, 75.0, 0.5);
    assert_red(&b, 150.0, 0.0);
    // 同样的速度，只差 20 格
    b.lerp(1000.0, 980.0, 40);
    assert_red(&b, 10.0, 0.5);
    assert_red(&b, 20.0, 0.0);
}

// ---------------- 随存档 ----------------

/// 存成 JSON 文本再读回来。
fn reopen(b: &Border) -> Border {
    let text = b.save().expect("不是默认的边界应写进存档").to_string();
    let v = Some(text.parse().expect("存的应是 JSON"));
    Border::restore(v.as_ref())
}

/// 场景：存档再打开
#[test]
fn saved_and_reopened() {
    let (mut g, mut w) = game();
    for line in [
        "worldborder center 10.5 -20.0",
        "worldborder damage amount 1.5",
        "worldborder damage buffer 2",
        "worldborder warning distance 9",
        "worldborder warning time 40t",
        "worldborder set 100",
        "worldborder set 50 100t",
    ] {
        run(&mut g, &mut w, line);
    }
    tick(&mut g, &mut w, 50);
    let mut old = g.lv.border.clone();
    assert!(close(old.size(), 75.0), "前提：变到一半，实际 {}", old.size());

    let mut new = reopen(&old);
    assert_eq!((new.center(), new.size(), new.lerp_time(), new.lerp_target()), ((10.5, -20.0), old.size(), 50, 50.0));
    assert_eq!((new.damage_per_block, new.safe_zone, new.warning_blocks, new.warning_time), (1.5, 2.0, 9, 40));
    assert_eq!(new.status(), Status::Shrinking);
    for n in 1..=50 {
        old.tick();
        new.tick();
        assert!(close(old.size(), new.size()) && old.lerp_time() == new.lerp_time(), "第 {n} 刻：{} 和 {}", old.size(), new.size());
    }
    assert_eq!((new.size(), new.status()), (50.0, Status::Stationary));
    // 不在变的也一样
    assert_eq!(reopen(&new), new);
}

/// 「随存档」的正文：没有这一项的存档是默认的边界（默认的也不写）
#[test]
fn missing_entry_is_default() {
    assert_eq!(Border::restore(None), Border::default());
    assert!(Border::default().save().is_none());
}
