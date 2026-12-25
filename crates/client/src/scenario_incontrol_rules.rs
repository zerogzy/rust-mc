//! client 层的 InControl 场景测试（openspec 变更 vanilla-parity，`specs/incontrol-rules/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。只放要看物品栏格子、地上掉落、睡觉、死亡、重生、
//! 重新进世界的场景（design.md D12）；规则读得对不对、交出了哪些命令在 `mods/incontrol/tests/scenario_incontrol_rules.rs`。
//!
//! 约定：
//! - InControl 注册的附件类型 `incontrol:tick_counter` 在全局注册表里（design.md D5），所以每个测试本体用 [`with_incontrol`]
//!   在子进程里跑：子进程最先用含 `incontrol` 的模组列表装上全局注册表，别的测试先碰了注册表也不影响；
//! - 每个测试的事件总线用自己的规则目录 `sim::hooks::build` 出来，规则目录是系统临时目录下的 `rmc-test-*`（`modtest::RulesDir`），
//!   世界目录也是 `rmc-test-*`（`save::testkit::temp_root`），测完删掉；
//! - 挖方块走 `Interact::tick`（结尾执行 `lv.events` 里的玩家命令）；玩家每刻走 `hooks::player_tick`（交出的命令当场执行）；
//!   死亡、重生用 `Controller` 的玩家、物品栏、`Level` 和它的 `respawn`；重新进世界走 `session` 的打开、保存、关闭；
//! - "第 1 格"是 `inv.items[0]`；期望值一律来自规格。

use crate::hooks;
use crate::interact::{EditWorld, Interact};
use crate::inventory::{Inventory, Stack};
use crate::testkit::{Flat, nobody};
use glam::{DVec3, IVec3};
use modtest::RulesDir;
use sim::Blocks;
use sim::hooks::{Env, Hooks, ModDef, build, build_all};
use sim::level::{Event, Level};
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use std::collections::BTreeMap;
use std::sync::Arc;
use world::AIR;
use world::blocks::reg;

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_INCONTROL";

/// 游戏模组列表里的 InControl（client 只经 `modlist` 依赖它）。
fn incontrol() -> &'static ModDef {
    let mods = modlist::selected(Some(&["incontrol"])).unwrap_or_else(|e| panic!("模组列表里应有 incontrol：{e}"));
    assert_eq!(mods.len(), 1, "应只选中 incontrol");
    mods[0]
}

/// 照 `testkit::with_test_mods`：父进程把同一个测试二进制当子进程再跑一遍，只跑 `test` 这一个测试；
/// 子进程里最先用模组列表 `[incontrol]` 装上全局注册表（规则目录用临时的），再跑 `body`。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
fn with_incontrol(test: &str, body: impl FnOnce()) {
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        let rules = RulesDir::new();
        build_all(&[incontrol()], &Env { rules_dir: rules.path().to_path_buf() })
            .and_then(|b| b.install())
            .unwrap_or_else(|e| panic!("装不上含 incontrol 的全局注册表：{e}"));
        drop(rules);
        body();
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, name)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    print!("{}", text(&out.stdout));
    eprint!("{}", text(&out.stderr));
    let ran = text(&out.stdout).contains("1 passed") || text(&out.stdout).contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {name}");
    assert!(out.status.success(), "测试 {name} 在子进程里失败了（输出见上）");
}

// ---------------- 规则和事件总线 ----------------

/// InControl 的 7 个规则文件。
const FILES: [&str; 7] = ["spawn.json", "loot.json", "breakevents.json", "placeevents.json", "leftclicks.json", "rightclicks.json", "effects.json"];

/// 规则目录里先把 7 个文件都写成 `[]`，再写 `name`；用它建只装 InControl 的事件总线。返回的目录要留着，drop 时删掉。
fn rules(name: &str, json: &str) -> (RulesDir, Arc<Hooks>) {
    let d = RulesDir::new();
    for f in FILES {
        d.write(f, "[]");
    }
    d.write(name, json);
    let h = build(&[incontrol()], &Env { rules_dir: d.path().to_path_buf() }).unwrap_or_else(|e| panic!("InControl 应通过启动检查：{e}"));
    (d, Arc::new(h))
}

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

fn block_id(name: &str) -> world::BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 物品栏 36 格的样子：(名字, 个数)。
fn snapshot(inv: &Inventory) -> Vec<Option<(&'static str, u8)>> {
    inv.items.iter().map(|s| s.map(|s| (s.name(), s.count))).collect()
}

/// 物品栏各格（主栏、盔甲、副手、鼠标上、合成格）里的东西：名字 → 总个数。
fn inv_contents(inv: &Inventory) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    let slots = inv.items.iter().chain(inv.armor.iter()).chain(std::iter::once(&inv.offhand)).chain(std::iter::once(&inv.carried)).chain(inv.craft.iter());
    for s in slots.flatten() {
        *m.entry(s.name()).or_insert(0) += s.count as u32;
    }
    m
}

/// 物品栏里的钻石总数。
fn diamonds(inv: &Inventory) -> u32 {
    inv_contents(inv).get("diamond").copied().unwrap_or(0)
}

/// `events` 里落到地上（`Scatter`、`Pop`、`Throw`）的某种物品总数。
fn on_ground(events: &[Event], name: &str) -> u32 {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Scatter { stack, .. } | Event::Pop { stack, .. } | Event::Throw { stack, .. } => (stack.name() == name).then_some(stack.count as u32),
            _ => None,
        })
        .sum()
}

// ---------------- give 给物品的做法 ----------------

/// 要挖的泥土：玩家站在 (0.5,64,0.5) 朝 +Z，泥土在正前方脚边的 (0,64,1)（不挖脚下那格，玩家挖的时候不会掉下去）。
const DIRT: IVec3 = IVec3::new(0, 64, 1);

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level、Mobs 和交互状态，都装上同一套事件总线。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    mobs: Mobs,
    it: Interact,
}

impl Rig {
    /// 生存模式玩家站在 (0.5,64,0.5) 的石头上，朝 +Z；物品栏 36 格和副手清空，选中第 1 格。
    fn new(h: &Arc<Hooks>) -> Self {
        let mut lv = Level::new(1);
        lv.set_hooks(h.clone());
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(h.clone());
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
        let mut inv = Inventory::default();
        inv.items = [None; 36];
        inv.offhand = None;
        inv.selected = 0;
        Self { p, inv, w: Flat::default(), lv, mobs, it: Interact::default() }
    }

    fn tick(&mut self) {
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
    }

    /// 俯仰对准 `target`（偏航不变，朝 +Z）。
    fn aim(&mut self, target: DVec3) {
        let d = target - (self.p.pos + DVec3::Y * self.p.eye_height_target() as f64);
        self.p.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }

    /// 在 [`DIRT`] 放一块泥土，对准它按住左键挖到挖掉为止（最多 200 刻），松手。返回这期间出现过的世界事件。
    fn dig_dirt(&mut self) -> Vec<Event> {
        self.w.apply(&[(DIRT.to_array(), block_id("dirt"))]);
        self.aim(DIRT.as_dvec3() + DVec3::splat(0.5));
        self.lv.events.clear();
        self.it.press_attack();
        self.it.attack_down = true;
        let mut n = 0;
        while self.w.block(DIRT.x, DIRT.y, DIRT.z) != AIR && n < 200 {
            self.tick();
            n += 1;
        }
        self.it.attack_down = false;
        assert_eq!(self.w.block(DIRT.x, DIRT.y, DIRT.z), AIR, "前提：200 刻内应挖掉泥土（挖了 {n} 刻）");
        self.lv.events.drain(..).collect()
    }
}

const GIVE_100: &str = r#"[{"block": "minecraft:dirt", "give": {"item": "minecraft:diamond", "count": 100}}]"#;

// incontrol-rules / give 给物品的做法 / 超过 64 个的拆开放
#[test]
fn give_splits_over_64() {
    with_incontrol(concat!(module_path!(), "::give_splits_over_64"), || {
        let (_d, h) = rules("breakevents.json", GIVE_100);
        let mut g = Rig::new(&h);
        assert!(g.inv.items[g.inv.selected].is_none(), "前提：玩家空手");
        let log = g.dig_dirt();
        let s = snapshot(&g.inv);
        assert_eq!(s[0], Some(("diamond", 64)), "第 1 格应是 64 个钻石：{s:?}");
        assert_eq!(s[1], Some(("diamond", 36)), "第 2 格应是 36 个钻石：{s:?}");
        assert!(s[2..].iter().all(|x| x.is_none()), "其余格应是空的：{s:?}");
        assert_eq!(on_ground(&log, "diamond"), 0, "地上不应有钻石：{log:?}");
    });
}

// incontrol-rules / give 给物品的做法 / 放不全时再掉出一整份
#[test]
fn give_partial_drops_whole_amount() {
    with_incontrol(concat!(module_path!(), "::give_partial_drops_whole_amount"), || {
        let (_d, h) = rules("breakevents.json", GIVE_100);
        let mut g = Rig::new(&h);
        // 规格没说哪一格空着；空着的不是选中的那一格
        const EMPTY: usize = 20;
        for (i, s) in g.inv.items.iter_mut().enumerate() {
            if i != EMPTY {
                *s = Some(stack("stone", 64));
            }
        }
        assert_eq!(g.p.pos, DVec3::new(0.5, 64.0, 0.5), "前提：玩家站在 (0.5,64,0.5)");
        let log = g.dig_dirt();
        let s = snapshot(&g.inv);
        assert_eq!(s[EMPTY], Some(("diamond", 64)), "空着的那一格应是 64 个钻石：{s:?}");
        assert!(s.iter().enumerate().filter(|(i, _)| *i != EMPTY).all(|(_, x)| *x == Some(("stone", 64))), "其余格应还是石头：{s:?}");
        assert_eq!(on_ground(&log, "diamond"), 100, "应另外掉出一共 100 个钻石：{log:?}");
        let starts: Vec<DVec3> = log.iter().filter_map(|e| if let Event::Throw { pos, stack, .. } = e { (stack.name() == "diamond").then_some(*pos) } else { None }).collect();
        assert!(!starts.is_empty(), "钻石应是从玩家身上掉出的掉落物：{log:?}");
        for pos in &starts {
            assert!((*pos - DVec3::new(0.5, 65.05, 0.5)).length() < 1e-6, "掉落的起点应在 (0.5,65.05,0.5)：{pos}");
        }
    });
}

// incontrol-rules / give 给物品的做法 / 一点也放不下
#[test]
fn give_none_fits() {
    with_incontrol(concat!(module_path!(), "::give_none_fits"), || {
        let (_d, h) = rules("breakevents.json", r#"[{"block": "minecraft:dirt", "give": {"item": "minecraft:diamond", "count": 3}}]"#);
        let mut g = Rig::new(&h);
        for s in g.inv.items.iter_mut() {
            *s = Some(stack("stone", 64));
        }
        let before = snapshot(&g.inv);
        let log = g.dig_dirt();
        assert_eq!(snapshot(&g.inv), before, "物品栏不应有变化");
        assert!(g.inv.offhand.is_none(), "副手也不应多出东西");
        assert_eq!(on_ground(&log, "diamond"), 3, "应掉出 3 个钻石：{log:?}");
    });
}

// ---------------- 玩家效果规则按每个玩家的刻数看 ----------------

const EFFECT_RULE: &str = r#"[{"timeout": 20, "give": "minecraft:diamond"}]"#;

/// 玩家进世界时世界的游戏刻，故意不是 20 的倍数（新规格不看游戏刻，design.md D5）。
const JOIN_TICK: u64 = 1005;

/// 生存模式的 `Controller` 站在 (0.5,64,0.5)，装上这套事件总线，物品栏各格清空。
fn controller(h: &Arc<Hooks>) -> crate::camera::Controller {
    let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.lv.set_hooks(h.clone());
    c.game.inv.items = [None; 36];
    c.game.inv.armor = [None; 4];
    c.game.inv.offhand = None;
    c.game.inv.carried = None;
    c.game.inv.craft = [None; 9];
    c
}

/// 对 `Controller` 走一刻玩家每刻事件（client 每刻的真实路径，交出的命令当场执行），之后把 `lv.events` 挪进 `log`。
fn ctl_tick(c: &mut crate::camera::Controller, w: &mut Flat, n: u64, log: &mut Vec<Event>) {
    hooks::player_tick(n, &mut c.game.player, &mut c.game.inv, w, &mut c.game.lv, &mut c.interact.note);
    log.extend(c.game.lv.events.drain(..));
}

// incontrol-rules / 玩家效果规则按每个玩家的刻数看 / 睡着时照常给
#[test]
fn effects_while_asleep() {
    with_incontrol(concat!(module_path!(), "::effects_while_asleep"), || {
        let (_d, h) = rules("effects.json", EFFECT_RULE);
        let mut c = controller(&h);
        let mut w = Flat::default();
        let mut log = Vec::new();
        c.game.player.vitals.asleep = true;
        for n in JOIN_TICK..JOIN_TICK + 40 {
            ctl_tick(&mut c, &mut w, n, &mut log);
        }
        assert!(c.game.player.vitals.asleep, "前提：这 40 刻里玩家一直睡着");
        assert_eq!(diamonds(&c.game.inv), 2, "物品栏里应多了 2 个钻石：{:?}", inv_contents(&c.game.inv));
    });
}

// incontrol-rules / 玩家效果规则按每个玩家的刻数看 / 死着时给的重生后没有了
#[test]
fn effects_while_dead_gone_after_respawn() {
    with_incontrol(concat!(module_path!(), "::effects_while_dead_gone_after_respawn"), || {
        let (_d, h) = rules("effects.json", EFFECT_RULE);
        let mut c = controller(&h);
        let mut w = Flat::default();
        let mut log = Vec::new();
        c.game.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        assert!(!c.game.player.alive(), "前提：玩家进世界以后马上死亡");
        for n in JOIN_TICK..JOIN_TICK + 40 {
            ctl_tick(&mut c, &mut w, n, &mut log);
        }
        assert!(!c.game.player.alive(), "前提：这 40 刻里玩家一直死着");
        assert_eq!(diamonds(&c.game.inv), 2, "重生前物品栏里应有 2 个钻石：{:?}", inv_contents(&c.game.inv));
        c.respawn();
        log.extend(c.game.lv.events.drain(..));
        assert!(c.game.player.alive(), "前提：重生后玩家活着");
        assert!(inv_contents(&c.game.inv).is_empty(), "重生后物品栏应是空的：{:?}", inv_contents(&c.game.inv));
        assert_eq!(on_ground(&log, "diamond"), 0, "地上不应有钻石：{log:?}");
    });
}

// incontrol-rules / 玩家效果规则按每个玩家的刻数看 / 重生后接着数
#[test]
fn effects_count_continues_after_respawn() {
    with_incontrol(concat!(module_path!(), "::effects_count_continues_after_respawn"), || {
        let (_d, h) = rules("effects.json", EFFECT_RULE);
        let mut c = controller(&h);
        let mut w = Flat::default();
        let mut log = Vec::new();
        let mut n = JOIN_TICK;
        for _ in 0..10 {
            ctl_tick(&mut c, &mut w, n, &mut log);
            n += 1;
        }
        assert!(c.game.player.alive(), "前提：前 10 刻玩家活着");
        c.game.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
        assert!(!c.game.player.alive(), "前提：玩家死亡");
        for _ in 0..5 {
            ctl_tick(&mut c, &mut w, n, &mut log);
            n += 1;
        }
        assert!(!c.game.player.alive(), "前提：这 5 刻里玩家一直死着");
        c.respawn();
        log.extend(c.game.lv.events.drain(..));
        assert!(c.game.player.alive(), "前提：重生后玩家活着");
        assert_eq!(diamonds(&c.game.inv), 0, "前提：重生后物品栏里没有钻石：{:?}", inv_contents(&c.game.inv));
        for k in 1..=5 {
            ctl_tick(&mut c, &mut w, n, &mut log);
            n += 1;
            let got = diamonds(&c.game.inv);
            if k < 5 {
                assert_eq!(got, 0, "重生后的第 {k} 刻物品栏不应多出钻石：{:?}", inv_contents(&c.game.inv));
            } else {
                assert_eq!(got, 1, "重生后的第 5 刻物品栏应多了 1 个钻石：{:?}", inv_contents(&c.game.inv));
            }
        }
    });
}

/// 重新进世界的场景：打开、保存、关闭世界走 `session::open` / `session::save` / `session::close`（照
/// `scenario_mod_events.rs` 的 `level_events`），世界建在系统临时目录下的 `rmc-test-*`，丢掉时等存档线程写完再删掉。
mod reopen {
    use super::{EFFECT_RULE, JOIN_TICK, diamonds, inv_contents, rules, with_incontrol};
    use crate::gui::menu::NewWorld;
    use crate::options::Options;
    use crate::save::{self, testkit::temp_root};
    use crate::session::{self, Config, Info, Opened};
    use modtest::RulesDir;
    use sim::hooks::Hooks;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// 存档根目录下的世界目录名。
    const NAME: &str = "rmc-test-world";

    fn config<'a>(root: &'a Path, options: &'a Options, pools: &Arc<jobs::Pools>, hooks: &Arc<Hooks>) -> Config<'a> {
        Config { root, view: 2, lod_levels: 1, pools: pools.clone(), options, seed: 7, earth: None, preset: None, bench: false, eye: 0.0, start: None, time: None, hooks: hooks.clone() }
    }

    struct World {
        o: Option<Opened>,
        ents: crate::entities::World,
        hooks: Arc<Hooks>,
        pools: Arc<jobs::Pools>,
        options: Options,
        root: PathBuf,
        _rules: RulesDir,
    }

    impl World {
        fn new(tag: &str) -> Self {
            let (rules, hooks) = rules("effects.json", EFFECT_RULE);
            let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
            let pools = Arc::new(jobs::build_pools(&topo));
            Self { o: None, ents: crate::entities::World::new(), hooks, pools, options: Options::default(), root: temp_root(tag), _rules: rules }
        }

        /// 新建一个世界并打开（超平坦、生存模式）。
        fn create(&mut self) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("建存档失败：{e}"));
            assert!(l.world.is_none(), "前提：新世界还没有 world.json");
            let new = NewWorld { name: NAME.into(), seed: 7, creative: false, earth: None, preset: None };
            self.ents = crate::entities::World::new();
            let cfg = config(&self.root, &self.options, &self.pools, &self.hooks);
            self.o = Some(session::open(&cfg, Some(l), Some(&new), NAME, &mut self.ents).expect("打开世界"));
        }

        /// 读档打开之前保存过的世界。
        fn reopen(&mut self) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
            assert!(l.world.is_some(), "前提：存档里应有 world.json");
            self.ents = crate::entities::World::new();
            let cfg = config(&self.root, &self.options, &self.pools, &self.hooks);
            self.o = Some(session::open(&cfg, Some(l), None, NAME, &mut self.ents).expect("打开世界"));
        }

        fn save(&mut self) {
            let o = self.o.as_mut().expect("世界没打开");
            let sv = o.save.as_mut().expect("这个世界应读写存档");
            session::save(sv, &mut o.streamer, &o.lod, &mut o.camera, &self.ents, Info { name: &o.name, seed: o.seed, earth: o.earth, time: o.time, bare: &o.bare });
        }

        fn close(&mut self) {
            let mut o = self.o.take().expect("世界没打开");
            session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, &self.ents, Info { name: &o.name, seed: o.seed, earth: o.earth, time: o.time, bare: &o.bare });
        }

        /// 走一刻玩家每刻事件（client 每刻的真实路径），返回之后物品栏里的钻石数。
        fn tick(&mut self, n: u64) -> u32 {
            let o = self.o.as_mut().expect("世界没打开");
            let mut note = None;
            crate::hooks::player_tick(n, &mut o.camera.game.player, &mut o.camera.game.inv, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &mut o.camera.game.lv, &mut note);
            diamonds(&o.camera.game.inv)
        }

        fn inv(&self) -> &crate::inventory::Inventory {
            &self.o.as_ref().expect("世界没打开").camera.game.inv
        }
    }

    impl Drop for World {
        fn drop(&mut self) {
            if let Some(mut o) = self.o.take()
                && let Some(mut s) = o.save.take()
            {
                s.finish();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    // incontrol-rules / 玩家效果规则按每个玩家的刻数看 / 重新进世界从 1 数起
    #[test]
    fn effects_count_restarts_on_reopen() {
        with_incontrol(concat!(module_path!(), "::effects_count_restarts_on_reopen"), || {
            let mut g = World::new("ic-reopen");
            g.create();
            assert_eq!(diamonds(g.inv()), 0, "前提：新世界里物品栏没有钻石");
            let mut n = JOIN_TICK;
            for _ in 0..15 {
                assert_eq!(g.tick(n), 0, "前提：进世界以后的前 15 刻不应给钻石");
                n += 1;
            }
            g.save();
            g.close();
            g.reopen();
            let base = diamonds(g.inv());
            assert_eq!(base, 0, "前提：重新打开后物品栏里没有钻石：{:?}", inv_contents(g.inv()));
            for k in 1..=20 {
                let got = g.tick(n);
                n += 1;
                if k < 20 {
                    assert_eq!(got, 0, "重新打开后的第 {k} 刻物品栏里不应有钻石：{:?}", inv_contents(g.inv()));
                } else {
                    assert_eq!(got, 1, "重新打开后的第 20 刻以后应有 1 个钻石：{:?}", inv_contents(g.inv()));
                }
            }
        });
    }
}
