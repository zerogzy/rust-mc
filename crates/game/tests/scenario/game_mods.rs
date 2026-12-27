//! 场景测试：枪和成片放置由权威一侧结算，只用权威 crate（openspec 变更 game-mods，`specs/game-authority/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::{EditWorld, Sight};
use game::effortless::pattern::{Pattern, Transformer};
use game::effortless::shape::{Hit, Mode};
use game::effortless::{Build, Plan, Res, Snapshot, State, Strategy, build};
use game::guns::data::data;
use game::guns::{GunAct, bench, stack};
use game::menu::UiAct;
use game::{Action, Game, NoHost, PlayerAct, Show, Ticked};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::{ModDef, SlotTable, SlotType};
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::{GameMode, Keys};
use std::collections::HashMap;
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

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn item(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("应有物品 {name}"))
}

/// 生存玩家站在平地上，手里拿着装了 n 发的枪。
fn armed(name: &str, n: u32) -> (Game, Flat) {
    let mut g = Game::new(FEET, GameMode::Survival);
    g.player.flying = false;
    let mut s = item(name, 1);
    stack::change(&mut s, |b| b.load(n));
    g.inv.items[0] = Some(s);
    (g, Flat::default())
}

fn loaded(g: &Game) -> u32 {
    stack::build(&g.inv.items[0].expect("手里应有枪")).loaded()
}

fn count(g: &Game, name: &str) -> u32 {
    g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

fn eye(g: &Game) -> DVec3 {
    g.player.pos + DVec3::Y * g.player.eye_height_target() as f64
}

/// 从眼睛朝 `to` 打一次，一共 `n` 发。
fn fire(g: &mut Game, w: &mut Flat, to: DVec3, n: usize, muzzle: DVec3) {
    let eye = eye(g);
    let dirs = vec![(to - eye).normalize(); n];
    g.act(Action::Gun(GunAct::Fire { off: false, aiming: true, eye, muzzle, dirs, target: None, seen: 0.0 }), w);
}

fn tick(g: &mut Game, w: &mut Flat) -> Ticked {
    g.tick(w, &mut NoHost::default())
}

// game-authority / 枪由权威一侧结算 / 打中动物
#[test]
fn 打中动物() {
    let (mut g, mut w) = armed("ak47", 30);
    g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 8.5), false, false);
    let before = g.mobs.list[0].health;
    let muzzle = eye(&g) + DVec3::Z;
    fire(&mut g, &mut w, DVec3::new(0.5, 64.7, 8.5), 1, muzzle);
    assert!(g.mobs.list[0].health < before, "牛应掉血");
    assert_eq!(loaded(&g), 29);
    assert!(g.shows.iter().any(|s| matches!(s, Show::Sound { sound, .. } if sound.starts_with("guns.") && !sound.starts_with("guns.hit"))), "应有开火声：{:?}", g.shows);
    assert!(g.shows.iter().any(|s| matches!(s, Show::GunHit { at, .. } if (at.z - 8.0).abs() < 1.5)), "应有弹道，到牛身上为止：{:?}", g.shows);
}

// lag-compensation / 即时命中的枪同样倒回 / 枪打跑动的生物
#[test]
fn 枪打跑动的生物() {
    let (mut g, mut w) = armed("ak47", 30);
    g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 8.5), false, false);
    let full = g.mobs.list[0].health;
    // 每刻横着跑两格
    let at = |t: u64| DVec3::new(0.5 + 2.0 * t as f64, 64.0, 8.5);
    for t in 1..=4 {
        tick(&mut g, &mut w);
        assert_eq!(g.mobs.tick_count(), t, "前提：生物走了一刻");
        g.mobs.list[0].pos = at(t);
        g.past.record(&g.mobs);
    }
    g.past.set_rtt([(g.id, std::time::Duration::from_millis(50))].into_iter());
    let eye = eye(&g);
    let mut shoot = |g: &mut Game, seen: f64| {
        let dirs = vec![(at(2) + DVec3::Y * 0.7 - eye).normalize()];
        g.act(Action::Gun(GunAct::Fire { off: false, aiming: true, eye, muzzle: eye + DVec3::Z, dirs, target: None, seen }), &mut w);
        g.mobs.list[0].health
    };
    assert_eq!(shoot(&mut g, 0.0), full, "对照：没说时刻的按现在算，打空");
    assert!(shoot(&mut g, 2.0) < full, "应打中画面上的那一只");
    assert_eq!(g.mobs.list[0].pos, at(4), "它留在现在的位置上");
}

// game-authority / 枪由权威一侧结算 / 没有弹药
#[test]
fn 没有弹药() {
    let (mut g, mut w) = armed("ak47", 0);
    g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 8.5), false, false);
    let before = g.mobs.list[0].health;
    let muzzle = eye(&g) + DVec3::Z;
    fire(&mut g, &mut w, DVec3::new(0.5, 64.7, 8.5), 1, muzzle);
    assert_eq!((g.mobs.list[0].health, loaded(&g)), (before, 0));
    assert!(g.shows.is_empty(), "{:?}", g.shows);
}

// game-authority / 枪由权威一侧结算 / 装弹不能凭空来
#[test]
fn 装弹不能凭空来() {
    let (mut g, mut w) = armed("ak47", 5);
    g.inv.items[9] = Some(item("ammo762", 3));
    g.act(Action::Gun(GunAct::Load { off: false, count: 30 }), &mut w);
    assert_eq!((loaded(&g), count(&g, "ammo762")), (8, 0));
    // 也不会超过弹匣
    g.inv.items[9] = Some(item("ammo762", 64));
    let full = stack::build(&g.inv.items[0].unwrap()).capacity();
    g.act(Action::Gun(GunAct::Load { off: false, count: 1000 }), &mut w);
    assert_eq!((loaded(&g), count(&g, "ammo762")), (full, 64 - (full - 8)));
}

// game-authority / 枪由权威一侧结算 / 不合理的开火被拒绝
#[test]
fn 不合理的开火被拒绝() {
    let (mut g, mut w) = armed("ak47", 30);
    let (at, near) = (DVec3::new(0.5, 65.0, 20.5), eye(&g) + DVec3::Z);
    fire(&mut g, &mut w, at, 2, near);
    assert_eq!(loaded(&g), 30, "一次只能打一发");
    fire(&mut g, &mut w, at, 0, near);
    assert_eq!(loaded(&g), 30, "一发也没有");
    let far = eye(&g) + DVec3::Z * 4.5;
    fire(&mut g, &mut w, at, 1, far);
    assert_eq!(loaded(&g), 30, "枪口太远");
    let away = eye(&g) + DVec3::X * 6.0;
    g.act(Action::Gun(GunAct::Fire { off: false, aiming: true, eye: away, muzzle: away, dirs: vec![DVec3::Z], target: None, seen: 0.0 }), &mut w);
    assert_eq!(loaded(&g), 30, "眼睛不在玩家身上");
    let eye = eye(&g);
    g.act(Action::Gun(GunAct::Fire { off: false, aiming: true, eye, muzzle: near, dirs: vec![DVec3::Z * 3.0], target: None, seen: 0.0 }), &mut w);
    assert_eq!(loaded(&g), 30, "方向不是单位长度");
    assert!(g.shows.is_empty(), "{:?}", g.shows);
    fire(&mut g, &mut w, at, 1, near);
    assert_eq!(loaded(&g), 29, "对照：合理的打得出去");
}

// game-authority / 枪由权威一侧结算 / 火箭自己飞
#[test]
fn 火箭自己飞() {
    let (mut g, mut w) = armed("smaw", 1);
    let wall = world::id_of("oak_planks").expect("应有木板");
    let cells: Vec<_> = (-3..=3).flat_map(|x| (64..69).map(move |y| ([x, y, 24], wall))).collect();
    w.apply(&cells);
    let muzzle = eye(&g) + DVec3::Z;
    fire(&mut g, &mut w, DVec3::new(0.5, 66.0, 24.0), 1, muzzle);
    assert_eq!(loaded(&g), 0);
    assert!(g.shows.iter().any(|s| matches!(s, Show::Launch(_))));
    let (mut z, mut flew, mut boom) = (muzzle.z, 0, false);
    for _ in 0..60 {
        let t = tick(&mut g, &mut w);
        boom |= t.guns.iter().any(|s| matches!(s, Show::Rumble { .. }));
        let Some(m) = t.missiles.first() else { break };
        assert!(m.pos[1].z > z, "应一直往前飞");
        (z, flew) = (m.pos[1].z, flew + 1);
    }
    assert!(flew > 1 && boom && g.arms.missiles.is_empty(), "飞了 {flew} 刻，炸了 {boom}");
    assert!(cells.iter().any(|(p, _)| w.0[p] == AIR), "墙应炸掉一块");
}

// game-authority / 枪由权威一侧结算：扔手雷扣一个，瞄着不能疾跑，长枪不进副手
#[test]
fn 手雷疾跑和副手() {
    let (mut g, mut w) = armed("ak47", 30);
    g.inv.items[1] = Some(item("grenade", 2));
    let eye = eye(&g);
    g.act(Action::Gun(GunAct::Throw { eye, dir: DVec3::Z }), &mut w);
    assert!(g.arms.missiles.is_empty(), "手里不是手雷");
    g.inv.selected = 1;
    g.act(Action::Gun(GunAct::Throw { eye, dir: DVec3::Z }), &mut w);
    assert_eq!((g.arms.missiles.len(), count(&g, "grenade")), (1, 1));

    g.inv.selected = 0;
    g.act(Action::PlayerInput { keys: Keys { forward: true, sprint: true, ..Default::default() }, aim: None, shift: false, look: None }, &mut w);
    for _ in 0..5 {
        tick(&mut g, &mut w);
    }
    assert!(g.player.sprinting, "前提：在疾跑");
    g.act(Action::Gun(GunAct::Hold { aiming: true, busy: false }), &mut w);
    assert!(!g.player.sprinting);
    tick(&mut g, &mut w);
    assert!(!g.player.sprinting, "瞄着的时候跑不起来");
    g.act(Action::Gun(GunAct::Hold { aiming: false, busy: false }), &mut w);
    tick(&mut g, &mut w);
    assert!(g.player.sprinting, "不瞄了又能跑");

    g.act(Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
    assert!(g.inv.offhand.is_none() && count(&g, "ak47") == 1, "长枪退回背包");
}

/// 从 a 到 b 放一条线。
fn line(a: IVec3, b: IVec3) -> Build {
    let hit = |pos: IVec3| Hit { pos, face: IVec3::Y, point: pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), inside: false };
    Build {
        state: State::Place,
        mode: Mode::Line,
        features: Default::default(),
        hits: vec![hit(a), hit(b)],
        pattern: Pattern::default(),
        snapshot: Snapshot::default(),
        seed: 1,
        strategy: Strategy::Disabled,
        reserved: 1,
        shift: false,
    }
}

const FROM: IVec3 = IVec3::new(-2, 64, 4);

fn stones(n: u8) -> (Game, Flat) {
    let mut g = Game::new(FEET, GameMode::Survival);
    g.player.flying = false;
    g.inv.items[0] = Some(item("stone", n));
    (g, Flat::default())
}

fn put(g: &mut Game, w: &mut Flat, b: Build) {
    g.act(Action::Build(Box::new(b)), w);
}

fn row(w: &Flat) -> Vec<BlockId> {
    (0..5).map(|i| w.block(FROM.x + i, FROM.y, FROM.z)).collect()
}

// game-authority / 成片放置由权威一侧结算 / 放一条线再撤销
#[test]
fn 放一条线再撤销() {
    let (mut g, mut w) = stones(10);
    // 生存模式拆石头要带着镐子
    g.inv.items[1] = Some(item("iron_pickaxe", 1));
    put(&mut g, &mut w, line(FROM, FROM + IVec3::X * 4));
    assert_eq!((row(&w), count(&g, "stone")), (vec![STONE; 5], 5));
    assert_eq!(g.built.take().map(|b| b.batch.affected()), Some(5));
    let back = |redo| Action::BuildHistory { redo, strategy: Strategy::Disabled, reserved: 1, shift: false };
    g.act(back(false), &mut w);
    assert_eq!(row(&w), vec![AIR; 5]);
    assert_eq!(g.built.take().map(|b| b.batch.affected()), Some(5));
    g.act(back(false), &mut w);
    assert!(g.built.is_none(), "没有可撤的了");
}

// game-authority / 成片放置由权威一侧结算 / 太大的不做
#[test]
fn 太大的不做() {
    let (mut g, mut w) = stones(10);
    let mut wall = line(FROM, FROM + IVec3::new(120, 120, 0));
    wall.mode = Mode::Wall;
    put(&mut g, &mut w, wall);
    // 下数不对、点得太远、坐标不是数
    let mut one = line(FROM, FROM + IVec3::X * 4);
    one.hits.pop();
    put(&mut g, &mut w, one);
    put(&mut g, &mut w, line(FROM + IVec3::X * 1000, FROM + IVec3::X * 1004));
    let mut nan = line(FROM, FROM + IVec3::X * 4);
    nan.hits[0].point.x = f64::NAN;
    put(&mut g, &mut w, nan);
    // 次数写 0 的阵列不起作用，也不能把别的阵列的倍数乘没
    let array = |count| Transformer::Array { name: String::new(), offset: [0, 1, 0], count };
    let mut hidden = line(FROM, FROM + IVec3::X * 4);
    hidden.pattern = Pattern { enabled: true, transformers: vec![array(30000), array(0)] };
    put(&mut g, &mut w, hidden);
    assert!(g.built.is_none() && w.0.is_empty(), "{:?}", w.0);
    assert_eq!(count(&g, "stone"), 10);
}

// game-authority / 成片放置由权威一侧结算 / 预览和真做一样
#[test]
fn 预览和真做一样() {
    // 石头不够 5 格，中间还挡着一块木板：有成有不成
    let (mut g, mut w) = stones(3);
    w.apply(&[([FROM.x + 1, FROM.y, FROM.z], world::id_of("oak_planks").unwrap())]);
    let b = line(FROM, FROM + IVec3::X * 4);
    let who = build::Who::of(&g.player, b.strategy, b.reserved, b.shift);
    let seen = {
        let v = Sight(&w);
        let mut e = sim::place::Edits::new(&v, &mut g.lv);
        let p = Plan { state: b.state, mode: b.mode, features: b.features, hits: &b.hits, pattern: &b.pattern, snapshot: &b.snapshot, seed: b.seed };
        let ops = p.ops(&g.inv, &who, &mut e);
        build::run(&ops, &who, &mut g.inv.clone(), &mut e, false).0
    };
    put(&mut g, &mut w, b);
    let done = g.built.take().expect("应做了").batch.done;
    // 成了的，预览记 Consume、真做记 Success
    let res = |r: Res| if r.ok() { Res::Success } else { r };
    let cells = |l: &[game::effortless::Done]| l.iter().map(|d| (d.op.pos, d.op.what, res(d.res))).collect::<Vec<_>>();
    assert_eq!(cells(&seen), cells(&done));
    assert!(done.iter().any(|d| d.res.ok()) && done.iter().any(|d| !d.res.ok()), "前提：有成有不成：{:?}", cells(&done));
}

fn ui(g: &mut Game, w: &mut Flat, a: UiAct) {
    g.act(Action::Ui(a), w);
}

fn parts(g: &Game) -> Vec<BlockId> {
    stack::build(&g.inv.selected_stack().unwrap()).parts.iter().map(|p| p.id).collect()
}

// game-authority / 界面不能整格改背包 / 装一个配不上的配件
#[test]
fn 装一个配不上的配件() {
    let (mut g, mut w) = armed("ak47", 0);
    let host = stack::build(&g.inv.selected_stack().unwrap());
    let all: Vec<BlockId> = data().defs.iter().filter(|d| d.part.is_some()).map(|d| d.id).collect();
    let good = *all.iter().find(|&&id| bench::takes(&host, id)).expect("前提：有装得上的");
    let bad = *all.iter().find(|&&id| !bench::takes(&host, id)).expect("前提：有装不上的");
    let was = parts(&g);
    let put = || UiAct::GunPart { path: "/".into(), at: None, shift: false };
    for id in [bad, STONE] {
        g.inv.carried = Some(Stack::new(id, 1));
        ui(&mut g, &mut w, put());
        assert_eq!((parts(&g), g.inv.carried), (was.clone(), Some(Stack::new(id, 1))), "枪和手上都不变");
        g.inv.items[20] = g.inv.carried.take();
        ui(&mut g, &mut w, UiAct::GunPartQuick { from: 20, path: "/".into() });
        assert_eq!((parts(&g), g.inv.items[20]), (was.clone(), Some(Stack::new(id, 1))));
    }
    // 装得上的：手上少一个，再点一下拆回手上；Shift 直接进出背包
    g.inv.items[20] = None;
    g.inv.carried = Some(Stack::new(good, 1));
    ui(&mut g, &mut w, put());
    assert_eq!((parts(&g).contains(&good), g.inv.carried), (true, None));
    let at = bench::category(good).map(String::from);
    ui(&mut g, &mut w, UiAct::GunPart { path: "/".into(), at: at.clone(), shift: false });
    assert_eq!((parts(&g), g.inv.carried.map(|s| (s.id, s.count))), (was.clone(), Some((good, 1))));
    g.inv.items[20] = g.inv.carried.take();
    ui(&mut g, &mut w, UiAct::GunPartQuick { from: 20, path: "/".into() });
    assert_eq!((parts(&g).contains(&good), g.inv.items[20]), (true, None));
    ui(&mut g, &mut w, UiAct::GunPart { path: "/".into(), at, shift: true });
    let bag = g.inv.items.iter().flatten().filter(|s| s.id == good).count();
    assert_eq!((parts(&g), g.inv.carried, bag), (was, None, 1));
}

// game-authority / 界面不能整格改背包 / 材料不够不能打印
#[test]
fn 材料不够不能打印() {
    let (mut g, mut w) = (Game::new(FEET, GameMode::Survival), Flat::default());
    let at = IVec3::new(2, 64, 0);
    let recipe = data().prints.iter().position(|p| p.need.iter().all(|n| !n.0.starts_with('#') && n.1 <= 64)).expect("前提：有直接写材料名的配方");
    let p = &data().prints[recipe];
    p.need.iter().enumerate().for_each(|(i, n)| g.inv.items[i] = Some(item(&n.0, n.1 as u8)));
    let full = g.inv.items;
    let made = |g: &Game| g.inv.items.iter().flatten().filter(|s| s.id == p.id).map(|s| s.count as u32).sum::<u32>();
    // 那里没有打印机
    ui(&mut g, &mut w, UiAct::GunPrint { pos: at, recipe });
    assert_eq!(g.inv.items, full);
    w.apply(&[([at.x, at.y, at.z], world::id_of("printer").unwrap())]);
    // 少一个
    sim::item::take(&mut g.inv.items[0], 1);
    let short = g.inv.items;
    ui(&mut g, &mut w, UiAct::GunPrint { pos: at, recipe });
    assert_eq!(g.inv.items, short, "材料不够：什么都不变");
    g.inv.items = full;
    // 够不着
    g.player.pos.x += 100.0;
    ui(&mut g, &mut w, UiAct::GunPrint { pos: at, recipe });
    assert_eq!(g.inv.items, full);
    g.player.pos.x -= 100.0;
    ui(&mut g, &mut w, UiAct::GunPrint { pos: at, recipe });
    assert_eq!((made(&g), g.inv.items.iter().flatten().count()), (p.count, 1), "材料用光，只剩成品");
}

// 投影仪、夜视仪、电子战背包：手里、头上、背上真是那件东西才改
#[test]
fn 开关只改对的东西() {
    use sim::tech::projector::Settings;
    // 只有背饰格的饰品栏
    static CURIOS: ModDef = ModDef { id: "curios", deps: &[], init: |r| r.player_slots(SlotType::new("back")) };
    let (mut g, mut w) = stones(1);
    g.inv.extra.install(&SlotTable::of(&sim::hooks::build(&[&CURIOS], &Default::default()).unwrap()));
    let wearing = |g: &Game| (g.inv.items, g.inv.armor, g.inv.extra.slots.clone());
    g.inv.armor[3] = Some(item("stone", 1));
    *g.inv.extra.slot_mut(game::extra::BACK).expect("应有背饰格") = Some(item("stone", 1));
    let was = wearing(&g);
    let set = Settings { rot: 6, mode: 9, pos: Some([1, 2, 3]), ..Default::default() };
    for a in [UiAct::NightVision, UiAct::Jammer, UiAct::Projector { off: false, settings: set.clone() }] {
        ui(&mut g, &mut w, a);
    }
    assert_eq!(wearing(&g), was);
    g.inv.items[0] = Some(item("projector", 1));
    ui(&mut g, &mut w, UiAct::Projector { off: false, settings: Settings { mb: Some("没有这种".into()), ..set.clone() } });
    assert_eq!(g.inv.items[0], Some(item("projector", 1)));
    ui(&mut g, &mut w, UiAct::Projector { off: false, settings: set });
    assert_eq!(Settings::of(g.inv.items[0].unwrap().tag), Settings { rot: 2, mode: 1, ..Default::default() });
}
