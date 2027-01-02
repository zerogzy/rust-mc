//! 场景测试：方块电脑挂在服务器上，只由它所在的世界走刻（openspec 变更 level-identity，`specs/mod-server-data/spec.md`）。
//!
//! level-identity 的场景手动换世界。level-set 的场景由游戏每刻轮流走。

use crate::rig::{AT, Flat, Rig, block};
use cc_system_devices::host::{KEY, turn_on_block, unit};
use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::gamerules::Rule;
use sim::level::Level;
use sim::mob::{Kind, Mobs};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use world::dimension::overworld;
use world::{AIR, BlockId, Identifier, reg};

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

/// 每个维度各有一份平地，区块始终留在内存里。
struct TwoLevels {
    active: Identifier,
    levels: HashMap<Identifier, Flat>,
}

impl Blocks for TwoLevels {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.levels[&self.active].block(x, y, z)
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.levels[&self.active].column_loaded(x, z)
    }
}

impl EditWorld for TwoLevels {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.levels.get_mut(&self.active).expect("当前维度有平地").apply(list)
    }

    fn roof(&self, x: i32, z: i32) -> i32 {
        self.levels[&self.active].roof(x, z)
    }

    fn turn_to(&mut self, to: Identifier) -> bool {
        if !self.levels.contains_key(&to) {
            return false;
        }
        self.active = to;
        true
    }
}

/// level-set / 停下的世界里的电脑关掉 / 世界停下来
#[test]
fn computer_expires_when_its_level_stops() {
    let mut r = Rig::new();
    let (main, cave) = (overworld(), Identifier::parse("rmc_test:cave").unwrap());
    let mut w = TwoLevels { active: main, levels: HashMap::from([(main, std::mem::take(&mut r.w)), (cave, Flat::default())]) };
    let g = &mut r.g;
    assert!(g.present, "前提：主世界有玩家");
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));

    let mut lv = Level::new(2);
    lv.dimension = cave;
    lv.save_dir = g.lv.save_dir.clone();
    lv.set_hooks(g.lv.hooks.clone());
    g.add_level(lv);

    let off = block("cc_system_devices:system_computer[facing=north,state=off]");
    let start = |g: &mut Game, w: &mut TwoLevels| {
        edit(w, &mut g.lv, |e| {
            assert!(e.loaded_at(AT), "前提：电脑所在的区块已加载");
            e.set(AT, off);
            turn_on_block(e, AT).expect("前提：电脑能开机")
        })
    };
    let main_id = start(g, &mut w);
    let cave_id = g
        .in_level(cave, &mut w, |g, w| {
            assert!(!g.present, "前提：洞里没有玩家");
            g.lv.forceloads.insert((0, 0));
            start(g, w)
        })
        .expect("前提：洞穴已加入游戏");
    assert_ne!(main_id, cave_id, "前提：两台电脑各有自己的编号");

    let key = *KEY.get().expect("模组登记过");
    let alive = |g: &Game, id| {
        let data = g.lv.shared.attachments.get(key).expect("服务器有电脑数据");
        let mut store = data.lock();
        store.opened().expect("电脑运行时已打开数据").alive.contains_key(&id)
    };
    assert!(alive(g, main_id) && alive(g, cave_id), "前提：开着的名单里有两台电脑");

    let mut host = NoHost::default();
    // 先走过空世界的 300 刻期限，确认强制加载能让洞里的电脑一直开着。
    for _ in 0..310 {
        g.tick(&mut w, &mut host);
    }
    assert!(alive(g, cave_id), "洞穴强制加载期间，电脑应还开着");
    assert!(alive(g, main_id), "主世界的电脑应还开着");

    g.in_level(cave, &mut w, |g, _| {
        assert!(g.lv.forceloads.remove(&(0, 0)), "前提：移除了洞穴的强制加载区块");
        assert!(g.lv.forceloads.is_empty() && g.lv.forced.is_empty(), "前提：洞穴没有剩下的强制加载");
    })
    .expect("洞穴仍在游戏里");
    let before = g.lv.time;
    for tick in 1..=500 {
        g.tick(&mut w, &mut host);
        assert!(alive(g, main_id), "第 {tick} 刻：主世界的电脑应还开着");
        if tick == 200 {
            assert!(alive(g, cave_id), "洞穴还没到停下的期限，电脑应还开着");
        }
    }
    assert_eq!(g.lv.time, before + 500, "前提：移除以后走了 500 个游戏刻");
    assert!(!alive(g, cave_id), "洞穴停下以后，电脑应从开着的名单里去掉");
}

/// `id` 号电脑的标签：测试里的程序用它报告走到了哪一步。
fn label(r: &Rig, id: u32) -> Option<String> {
    let key = *KEY.get().expect("模组登记过");
    r.g.lv.shared.attachments.get(key)?.lock().opened()?.host.state(id)?.2
}

/// 走 `n` 刻，每刻给电脑线程一点时间。
fn ticks(r: &mut Rig, n: u32) {
    for _ in 0..n {
        r.tick();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 走到标签以 `start` 开头，返回标签。
fn until(r: &mut Rig, id: u32, start: &str) -> String {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        ticks(r, 1);
        match label(r, id) {
            Some(l) if l.starts_with(start) => return l,
            l => assert!(Instant::now() < end, "等不到标签 {start}，现在是 {l:?}"),
        }
    }
}

/// 睡半秒，再数雷达看得见几头牛。
const SCAN: &str = r#"
print("started")
sleep(0.5)
os.setComputerLabel("awake")
local n = 0
for _, e in ipairs(radar.scan(64).living) do
    if e.type == "minecraft:cow" then n = n + 1 end
end
os.setComputerLabel("cows " .. n)
"#;

/// mod-server-data / 共用的模组数据在服务器上 / design.md D5：时钟只跟主世界走，雷达等电脑所在的世界走刻时再看
#[test]
fn radar_waits_for_the_level_of_the_computer() {
    let mut r = Rig::new();
    let id = r.open();
    r.write(id, "go.lua", SCAN);
    // 开好机以后把这个世界改成别的维度：主世界另外建一个，那边没有牛
    r.g.lv.dimension = Identifier::parse("rmc_test:other").unwrap();
    r.g.mobs.spawn(Kind::Cow, DVec3::new(4.5, 64.0, 4.5), false, false);
    r.types("go");
    r.enter();
    r.line("started");
    ticks(&mut r, 40);
    assert_eq!(label(&r, id), None, "别的维度走了 40 刻，睡 10 刻的程序不应醒：时钟只跟主世界走");

    let mut lv = Level::new(2);
    lv.set_hooks(r.g.lv.hooks.clone());
    (lv.time, lv.save_dir) = (r.g.lv.time, r.g.lv.save_dir.clone());
    let mut w = Flat::default();
    let mut mobs = Mobs::new(2);
    mobs.set_hooks(r.g.lv.hooks.clone());
    switch(&mut r, &mut lv, &mut w);
    std::mem::swap(&mut r.g.mobs, &mut mobs);
    until(&mut r, id, "awake");
    ticks(&mut r, 20);
    assert_eq!(label(&r, id).as_deref(), Some("awake"), "主世界走的时候，别的维度的雷达不应有结果");

    switch(&mut r, &mut lv, &mut w);
    std::mem::swap(&mut r.g.mobs, &mut mobs);
    assert_eq!(until(&mut r, id, "cows"), "cows 1", "看见的是电脑所在的世界里的牛");
}
