//! 场景测试：挂在服务器上的模组数据（openspec 变更 level-identity，`specs/mod-server-data/spec.md`），在 client 这一层的部分。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。这里是「服务器上的数据随存档保存」2 个、「模组问得到维度」2 个；
//! 「挂在服务器上的数据」在 `crates/sim/tests/scenario/mod_server_data.rs`。
//!
//! 约定（同 `scenario_mod_attachments.rs`、`scenario_mod_events.rs` 的 `level_events`）：
//! - 打开、保存、关闭世界走 `session::open`、`session::save`、`session::close`，和游戏里同一条路；世界建在系统临时目录下的
//!   `rmc-test-*`，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 要用 `rmc_test_a` 的附件、要自己注册方块的，测试本体在子进程里跑（`with_test_mods`、`with_mods`）；
//! - 「每一种上下文」不用存档，放在这里是因为世界每刻、服务端任务、当场改世界的一步由 `game::Game` 触发，sim 的测试够不着。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::testkit::{with_mods, with_test_mods};
use game::access::EditWorld;
use game::{Action, NoHost};
use glam::{DVec3, IVec3};
use modtest::{RulesDir, TEST_A, counter, scratch};
use sim::behavior::{BlockBehaviour, BlockCtx};
use sim::collide::BlockHit;
use sim::hooks::command::literal;
use sim::hooks::{AttachmentType, Cmd, Env, Hooks, LevelLoad, LevelSave, LevelUnload, MobSpawn, ModDef, Prio, Registrar, TaskCx, Tasks, UseItemOn, build};
use sim::item::Stack;
use sim::level::Level;
use sim::player::GameMode;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use world::blocks::{BlockProps, reg};
use world::{AIR, BlockId, Identifier, STONE};

// ---------------- 存档 ----------------

/// 存档根目录下的世界目录名。
const NAME: &str = "rmc-test-world";

fn hooks_of(mods: &[&ModDef]) -> Arc<Hooks> {
    let rules = RulesDir::new();
    Arc::new(build(mods, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}")))
}

/// 一个临时存档根目录和打开着的世界。丢掉时先等存档线程写完，再删掉整个根目录。
struct Rig {
    o: Option<Opened>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Self {
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        Self { o: None, pools: Arc::new(jobs::build_pools(&topo)), options: Options::default(), root: temp_root(tag) }
    }

    /// 用这组模组打开世界：还没有存档就新建一个超平坦的，有就读档。
    fn open(&mut self, hooks: &Arc<Hooks>) {
        assert!(self.o.is_none(), "前提：上一次打开的世界关了");
        let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let new = NewWorld { name: NAME.into(), seed: 7, creative: false, allow_commands: false, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
        let new = l.world.is_none().then_some(&new);
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 7,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: hooks.clone(),
        };
        self.o = Some(session::open(&cfg, Some(l), new, NAME).unwrap_or_else(|e| panic!("打开世界失败：{e}")));
    }

    fn lv(&mut self) -> &mut Level {
        &mut self.o.as_mut().expect("世界没打开").camera.game.lv
    }

    fn save(&mut self) {
        let o = self.o.as_mut().expect("世界没打开");
        let sv = o.save.as_mut().expect("这个世界应读写存档");
        session::save(sv, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(mut o) = self.o.take()
            && let Some(mut s) = o.save.take()
        {
            s.finish();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// 另一个有附件的模组：`rmc_test_keep:kept`，随存档。
static KEEP: ModDef = ModDef {
    id: "rmc_test_keep",
    deps: &[],
    init: |r| {
        r.attachment("kept", AttachmentType::builder(|| 0u32).serialize().build());
    },
};

/// 服务器上 `rmc_test_a:counter` 是 7、`rmc_test_a:scratch` 是 9、`rmc_test_keep:kept` 是 4，保存并关闭。
fn saved(tag: &str, hooks: &Arc<Hooks>) -> Rig {
    let mut g = Rig::new(tag);
    g.open(hooks);
    let data = &mut g.lv().shared.attachments;
    data.set_data(counter(hooks), 7);
    data.set_data(scratch(hooks), 9);
    data.set_data(hooks.attachment("rmc_test_keep:kept").expect("装着 rmc_test_keep"), 4u32);
    g.close();
    g
}

/// mod-server-data / 服务器上的数据随存档保存 / 读回来
#[test]
fn 读回来() {
    with_test_mods(concat!(module_path!(), "::读回来"), || {
        let hooks = hooks_of(&[&TEST_A, &KEEP]);
        let mut g = saved("server-data", &hooks);
        g.open(&hooks);
        let data = &g.lv().shared.attachments;
        assert_eq!(data.get(counter(&hooks)).copied(), Some(7), "重新打开后服务器上的 rmc_test_a:counter");
        assert!(!data.has_data(scratch(&hooks)), "重新打开后服务器上不应有 rmc_test_a:scratch");
    });
}

/// mod-server-data / 服务器上的数据随存档保存 / 认不得的
#[test]
fn 认不得的() {
    with_test_mods(concat!(module_path!(), "::认不得的"), || {
        let mut g = saved("server-unknown", &hooks_of(&[&TEST_A, &KEEP]));
        let without = hooks_of(&[&KEEP]);
        assert!(without.attachment_type("rmc_test_a:counter").is_none(), "前提：这份模组列表认不得 rmc_test_a:counter");
        let log = world::log::Capture::start();
        g.open(&without);
        assert!(log.has("rmc_test_a:counter"), "日志里应有一条含 rmc_test_a:counter 的警告：{:?}", log.lines());
        // 需求正文：跳过认不得的，其余照常读
        let kept = without.attachment::<u32>("rmc_test_keep:kept").expect("装着 rmc_test_keep");
        assert_eq!(g.lv().shared.attachments.get(kept).copied(), Some(4), "认得的 rmc_test_keep:kept 应照常读回来");
    });
}

// ---------------- 加载、保存、卸载 ----------------

thread_local! {
    /// 世界事件的处理器按先后记下的：(哪个事件, 事件里那个世界的维度, 上下文说的维度)。
    static LEVEL_EVENTS: RefCell<Vec<(&'static str, &'static str, &'static str)>> = const { RefCell::new(Vec::new()) };
}

fn note_level(event: &'static str, level: &Level, ctx: Identifier) {
    LEVEL_EVENTS.with_borrow_mut(|l| l.push((event, level.dimension.as_str(), ctx.as_str())));
}

fn record_level_events(r: &mut Registrar) {
    r.on::<LevelLoad>(Prio::Normal, |ev, ctx| note_level("加载", ev.level, ctx.dimension()));
    r.on::<LevelSave>(Prio::Normal, |ev, ctx| note_level("保存", ev.level, ctx.dimension()));
    r.on::<LevelUnload>(Prio::Normal, |ev, ctx| note_level("卸载", ev.level, ctx.dimension()));
}
const LEVEL_REC: ModDef = ModDef { id: "rmc_test_level_dimension", deps: &[], init: record_level_events };

/// mod-server-data / 模组问得到维度 / 加载、保存、卸载
#[test]
fn 加载保存卸载() {
    let mut g = Rig::new("server-dimension");
    g.open(&hooks_of(&[&LEVEL_REC]));
    g.save();
    g.close();
    let home = "minecraft:overworld";
    // 关闭时还要保存一次，所以保存有两条
    let want = ["加载", "保存", "保存", "卸载"].map(|e| (e, home, home));
    assert_eq!(LEVEL_EVENTS.take(), want, "记下的（事件，事件里那个世界的维度，上下文的维度）");
}

// ---------------- 每一种上下文 ----------------

const CAVE: &str = "rmc_test:cave";

const CONTEXTS: [&str; 7] = ["右键方块", "生物生成", "世界每刻", "服务端任务", "一条指令", "当场改世界的一步", "方块的随机刻"];

/// 记下的：(哪种上下文, 维度)。只有 [`每一种上下文`] 的子进程往里写。
static SEEN: Mutex<Vec<(&str, &str)>> = Mutex::new(Vec::new());

fn note(context: &'static str, dimension: Identifier) {
    SEEN.lock().unwrap().push((context, dimension.as_str()));
}

/// 会随机刻的方块，随机刻里记下维度。
struct Probe;

impl BlockBehaviour for Probe {
    fn random_tick(&self, c: &mut BlockCtx, _: BlockId, _: IVec3) {
        note("方块的随机刻", c.dimension());
    }
}

/// 只有一件的任务队列；里面的值 = 办过了。
struct OneTask(AtomicBool);

impl Tasks for OneTask {
    fn pending(&self) -> bool {
        !self.0.load(Ordering::Relaxed)
    }
    fn run_one(&self, cx: &mut TaskCx, _: Instant) -> bool {
        if self.0.swap(true, Ordering::Relaxed) {
            return false;
        }
        note("服务端任务", cx.dimension());
        true
    }
    fn waiting(&self) -> usize {
        self.pending() as usize
    }
    fn stopped(&self) {}
    fn on_wake(&self, _: Box<dyn Fn() + Send + Sync>) {}
}

fn ask_everywhere(r: &mut Registrar) {
    r.block("probe", BlockProps::of().random_ticks(), Probe);
    r.on::<UseItemOn>(Prio::Normal, |_, ctx| {
        note("右键方块", ctx.dimension());
        ctx.cmd(Cmd::edit(|cx| note("当场改世界的一步", cx.dimension())));
    });
    r.on::<MobSpawn>(Prio::Normal, |_, ctx| note("生物生成", ctx.dimension()));
    r.on_level_tick(|ev| note("世界每刻", ev.dimension()));
    r.tasks(OneTask(AtomicBool::new(false)));
    r.register_commands(|d| {
        d.register(literal("rmctest").executes(|c| {
            // 执行者和事件上下文都问得到
            note("一条指令", c.source.dimension());
            note("一条指令", c.ctx.dimension());
            Ok(1)
        }));
    });
}
static ASK: ModDef = ModDef { id: "rmc_test_dimension", deps: &[], init: ask_everywhere };

/// y < 64 是石头；区块 (1, 0) 的 y 64..80 那一段全是 `probe`，每刻的随机刻一定挑得中。
struct Cave {
    probe: BlockId,
    over: HashMap<[i32; 3], BlockId>,
}

impl sim::Blocks for Cave {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let ground = if y < 64 { STONE } else { AIR };
        let base = if (x >> 4, y >> 4, z >> 4) == (1, 4, 0) { self.probe } else { ground };
        self.over.get(&[x, y, z]).copied().unwrap_or(base)
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Cave {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.over.extend(list.iter().copied());
        !list.is_empty()
    }
    /// 世界从 0 开始，y 64..80 是第 4 段。
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        if (cx, cz) == (1, 0) { 1 << 4 } else { 0 }
    }
}

/// mod-server-data / 模组问得到维度 / 每一种上下文
#[test]
fn 每一种上下文() {
    with_mods(concat!(module_path!(), "::每一种上下文"), &[&ASK], || {
        let hooks = crate::hooks::shared();
        let mut w = Cave { probe: reg().default_of("rmc_test_dimension:probe").expect("注册过 probe"), over: HashMap::new() };
        let mut g = game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks);
        g.lv.dimension = Identifier::parse(CAVE).unwrap();
        g.player.on_ground = true;
        g.inv = Default::default();
        g.inv.items[g.inv.selected] = Stack::named("cow_spawn_egg", 1);

        // 走一刻：世界每刻、随机刻；生物那边也在这时知道自己在哪个维度
        g.tick(&mut w, &mut NoHost);
        // 拿着刷怪蛋右键地面：右键方块、它交出的一步、放出来的牛
        let pos = IVec3::new(0, 63, 2);
        let hit = BlockHit { pos, normal: IVec3::Y, point: DVec3::new(0.5, 64.0, 2.5), inside: false };
        g.act(Action::UseItemOn { hit }, &mut w);
        let said = g.run_line("/rmctest", &mut w);
        g.run_mod_tasks(&mut w, Instant::now() + Duration::from_secs(60));
        // 右键事件交出的命令最迟在这一刻里执行
        g.tick(&mut w, &mut NoHost);

        let seen = SEEN.lock().unwrap();
        let wrong: Vec<String> = CONTEXTS
            .iter()
            .filter_map(|&context| {
                let mut got: Vec<&str> = seen.iter().filter(|s| s.0 == context).map(|s| s.1).collect();
                got.sort_unstable();
                got.dedup();
                match got[..] {
                    [] => Some(format!("{context}：没有记下")),
                    [CAVE] => None,
                    _ => Some(format!("{context}：记下的是 {got:?}")),
                }
            })
            .collect();
        assert!(wrong.is_empty(), "7 种上下文都应记下 {CAVE}，不对的：{wrong:?}（指令的反馈：{said:?}）");
    });
}
