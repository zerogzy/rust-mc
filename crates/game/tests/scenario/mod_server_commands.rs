//! 场景测试：模组指令读世界、改玩家的接口（openspec 变更 ftb-essentials-mod，`specs/mod-server-commands/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。测试模组 `rmc_test_srv` 是本文件里的 `ModDef`，只订阅事件、注册指令，
//! 不注册内容，所以用 `sim::hooks::build` 建事件总线就够，不用装全局注册表；指令都经 `Game::command` 走宿主。
//! 「模组自带的文字」那几个场景在 `crates/client/src/scenario_mod_language.rs`。
//!
//! 事件处理器的记录放进 `thread_local!`：处理器在测试自己的线程里同步调用，每个测试只看到自己的。

use game::access::EditWorld;
use game::command::{Lines, RED, WHITE};
use game::menu::HERE;
use game::{Action, Game, NoHost, Out};
use glam::{DVec3, IVec3};
use real_earth::stub::{self, Stub};
use sim::Blocks;
use sim::hooks::command::{ArgumentType, ChatFormatting, CommandDispatcher, CommandError, Text, argument, literal};
use sim::hooks::server::VanillaMenu;
use sim::hooks::{Cmd, Env, ModDef, PlayerLoggedIn, Prio, Registrar, build};
use sim::item::Stack;
use sim::level::{BlockEntity, kind, slot_count};
use sim::player::{GameMode, Keys};
use sim::uses::Menu;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::collections::HashMap;
use std::sync::Arc;
use world::generated::Generated;
use world::terrain_gen::Terrain;
use world::{AIR, BlockId, GRASS, Identifier, STONE};

// ---------------- 测试模组 ----------------

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 箱子在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);
/// 没加载的那一列。
const FAR: (i32, i32) = (10000, 0);

thread_local! {
    /// 登录事件触发了几次。
    static LOGINS: Cell<u32> = const { Cell::new(0) };
    /// `/rmctest uuid` 执行时读到的参数。
    static UUIDS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

static MOD: ModDef = ModDef { id: "rmc_test_srv", deps: &[], init };

fn init(r: &mut Registrar) {
    r.on::<PlayerLoggedIn>(Prio::Normal, |_, ctx| {
        LOGINS.set(LOGINS.get() + 1);
        ctx.cmd(Cmd::Give(Stack::named("diamond", 1).expect("应有钻石")));
    });
    r.register_commands(|d: &mut CommandDispatcher| {
        d.register(
            literal("rmctest")
                .then(literal("gold").executes(|c| {
                    c.send_success(Text::literal("金").color(ChatFormatting::Gold));
                    Ok(1)
                }))
                .then(literal("plain").executes(|c| {
                    c.send_success(Text::literal("白"));
                    Ok(1)
                }))
                .then(literal("fail").executes(|c| {
                    c.send_failure(Text::literal("红"));
                    Ok(0)
                }))
                .then(literal("slot").then(argument("n", ArgumentType::INTEGER).executes(|c| {
                    let s = c.source.server.item(c.get_integer("n") as usize);
                    c.send_success(Text::literal(s.map_or("空".to_string(), |s| format!("{} {}", s.count, s.name()))));
                    Ok(1)
                })))
                .then(literal("ground").executes(|c| {
                    let y = c.source.server.surface(FAR.0, FAR.1);
                    c.send_success(Text::literal(format!("{y:?}")));
                    Ok(1)
                }))
                .then(literal("tp").executes(|c| {
                    c.ctx.cmd(Cmd::Teleport { pos: DVec3::new(100.5, 80.0, 0.5), rot: Some([90.0, 0.0]) });
                    Ok(1)
                }))
                .then(literal("craft").executes(|c| {
                    c.ctx.cmd(Cmd::OpenMenu { menu: VanillaMenu::Crafting, title: None });
                    Ok(1)
                }))
                .then(literal("speed").then(argument("v", ArgumentType::FLOAT).executes(|c| {
                    let id = Identifier::parse("rmc_test_srv:speed").expect("名字应合法");
                    let amount = Some(c.get_float("v"));
                    c.ctx.cmd(Cmd::SetSpeedModifier { id, amount });
                    Ok(1)
                })))
                .then(literal("set").then(argument("n", ArgumentType::INTEGER).executes(|c| {
                    let slot = c.get_integer("n") as usize;
                    c.ctx.cmd(Cmd::SetInventorySlot { slot, stack: Stack::named("dirt", 5) });
                    Ok(1)
                })))
                .then(literal("fill").executes(|c| {
                    // 先读箱子里原来有几个，再放 5 个石头；放不下时反馈是错误
                    c.with_level(|l| {
                        let Some(items) = l.items(AT, IVec3::Y) else { return Err(CommandError::new(Text::literal("没有箱子"))) };
                        let had: u32 = items.iter().flatten().map(|s| s.count as u32).sum();
                        match l.insert(AT, IVec3::Y, Stack::named("stone", 5).expect("应有石头")) {
                            None => Ok(vec![Text::literal(format!("{} 格，原有 {had} 个", items.len()))]),
                            Some(left) => Err(CommandError::new(Text::literal(format!("剩 {} 个放不下", left.count)))),
                        }
                    });
                    Ok(1)
                }))
                .then(literal("uuid").then(argument("id", ArgumentType::Uuid).executes(|c| {
                    let id = c.get_string("id").to_string();
                    UUIDS.with_borrow_mut(|v| v.push(id));
                    Ok(1)
                }))),
        );
    });
}

// ---------------- 测试世界 ----------------

/// y < 64 是石头，改过的格子记在表里。给了 `terrain` 时只有原点周围 128 格加载了，别的列只能问地形。
#[derive(Default)]
struct Flat {
    over: HashMap<[i32; 3], BlockId>,
    terrain: Option<Terrain>,
    /// 读了几次没加载的列里的方块。
    peeked: AtomicU32,
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if !self.column_loaded(x, z) {
            self.peeked.fetch_add(1, Relaxed);
            return AIR;
        }
        self.over.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.terrain.is_none() || x.abs().max(z.abs()) < 128
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.over.extend(list.iter().copied());
        !list.is_empty()
    }
    fn terrain(&self) -> Option<&Terrain> {
        self.terrain.as_ref()
    }
}

/// 装着测试模组，生存玩家站在平地上，两手空着。
fn game() -> (Game, Flat) {
    let mut g = Game::new(FEET, GameMode::Survival);
    g.lv.set_hooks(Arc::new(build(&[&MOD], &Env::default()).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}"))));
    g.player.flying = false;
    g.player.on_ground = true;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    LOGINS.set(0);
    UUIDS.with_borrow_mut(Vec::clear);
    (g, Flat::default())
}

fn ticks(g: &mut Game, w: &mut Flat, n: u32) {
    for _ in 0..n {
        g.tick(w, &mut NoHost::default());
    }
}

/// 假翻译：语言键原样返回。
fn tr(key: &str, _: &[String]) -> String {
    key.to_string()
}

fn run(g: &mut Game, w: &mut Flat, line: &str) -> Lines {
    g.command(line, w, &tr)
}

/// 聊天栏里的一行。
fn line(text: &str, color: u32) -> Lines {
    vec![(text.to_string(), color)]
}

// ---------------- 玩家登录事件 ----------------

// mod-server-commands / 玩家登录事件 / 打开世界
#[test]
fn 打开世界触发一次登录() {
    let (mut g, mut w) = game();
    assert_eq!(LOGINS.get(), 0, "前提：还没走刻");
    ticks(&mut g, &mut w, 1);
    assert_eq!(LOGINS.get(), 1, "第一刻就触发");
    let diamonds = |g: &Game| g.inv.items.iter().flatten().filter(|s| s.name() == "diamond").map(|s| s.count as u32).sum::<u32>();
    assert_eq!(diamonds(&g), 1, "处理器交出的命令当场执行");
    ticks(&mut g, &mut w, 4);
    assert_eq!((LOGINS.get(), diamonds(&g)), (1, 1));
}

// mod-server-commands / 玩家登录事件 / 重生
#[test]
fn 重生不触发登录() {
    let (mut g, mut w) = game();
    ticks(&mut g, &mut w, 5);
    assert_eq!(LOGINS.get(), 1, "前提：打开世界触发了 1 次");
    g.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
    assert!(!g.player.alive(), "前提：玩家死了");
    ticks(&mut g, &mut w, 1);
    g.respawn();
    assert!(g.ready(&w), "前提：重生点加载好了");
    assert!(g.player.alive(), "前提：玩家重生了");
    ticks(&mut g, &mut w, 5);
    assert_eq!(LOGINS.get(), 1);
}

// ---------------- 带颜色的反馈 ----------------

// mod-server-commands / 带颜色的反馈 / 金色的一行
#[test]
fn 金色的一行() {
    let (mut g, mut w) = game();
    // ChatFormatting.GOLD 是 0xFFAA00
    assert_eq!(run(&mut g, &mut w, "/rmctest gold"), line("金", 0xFFFF_AA00));
}

// mod-server-commands / 带颜色的反馈 / 没有颜色
#[test]
fn 没有颜色的反馈() {
    let (mut g, mut w) = game();
    assert_eq!(run(&mut g, &mut w, "/rmctest plain"), line("白", WHITE));
    // 需求正文：没带颜色时失败是红的
    assert_eq!(run(&mut g, &mut w, "/rmctest fail"), line("红", RED));
}

// ---------------- 指令读服务端 ----------------

// mod-server-commands / 指令读服务端 / 读物品栏
#[test]
fn 读物品栏() {
    let (mut g, mut w) = game();
    g.inv.items[20] = Stack::named("stone", 7);
    assert_eq!(run(&mut g, &mut w, "/rmctest slot 20"), line("7 stone", WHITE));
    assert_eq!(run(&mut g, &mut w, "/rmctest slot 19"), line("空", WHITE));
}

// mod-server-commands / 指令读服务端 / 读没加载的地面
#[test]
fn 读没加载的地面() {
    let (mut g, mut w) = game();
    // 地形的地面在 y = 71，和加载了的那些列（63）不一样，读错了列看得出来
    w.terrain = Some(stub::terrain(Stub::flat(71, GRASS, "Cfa"), None, &Generated::default()));
    assert!(!w.column_loaded(FAR.0, FAR.1), "前提：那一列没加载");
    assert_eq!(run(&mut g, &mut w, "/rmctest ground"), line("Some(72)", WHITE));
    assert!(!w.column_loaded(FAR.0, FAR.1), "不应因此加载");
    assert_eq!((w.peeked.load(Relaxed), w.over.len()), (0, 0), "没加载的列里的方块不该去读，世界也不该变");
}

// 补充（变异检查）：加载了的列里，水面算地面，树叶不算（MOTION_BLOCKING_NO_LEAVES）
#[test]
fn 加载了的地面算水不算树叶() {
    let (mut g, mut w) = game();
    let id = |name: &str| world::id_of(name).unwrap_or_else(|| panic!("应有 {name}"));
    let column = |y, id| ([FAR.0, y, FAR.1], id);
    w.apply(&[column(70, id("oak_leaves"))]);
    assert_eq!(run(&mut g, &mut w, "/rmctest ground"), line("Some(64)", WHITE), "树叶不算");
    w.apply(&[column(64, id("water")), column(65, id("water"))]);
    assert_eq!(run(&mut g, &mut w, "/rmctest ground"), line("Some(66)", WHITE), "水面算");
}

// ---------------- 改玩家的命令 ----------------

// mod-server-commands / 改玩家的命令 / 传送
#[test]
fn 传送() {
    let (mut g, mut w) = game();
    g.player.delta = DVec3::new(0.3, -0.5, 0.2);
    (g.player.y_rot, g.player.x_rot) = (10.0, 20.0);
    run(&mut g, &mut w, "/rmctest tp");
    let p = &g.player;
    assert_eq!((p.pos, p.delta), (DVec3::new(100.5, 80.0, 0.5), DVec3::ZERO));
    assert_eq!((p.y_rot, p.x_rot), (90.0, 0.0));
}

// 补充（变异检查）：落点被堵着也落在说好的地方，不往上挪
#[test]
fn 传送进墙里不挪() {
    let (mut g, mut w) = game();
    w.apply(&[80, 81].map(|y| ([100, y, 0], STONE)));
    run(&mut g, &mut w, "/rmctest tp");
    assert!(g.ready(&w), "前提：那里加载好了");
    assert_eq!(g.player.pos, DVec3::new(100.5, 80.0, 0.5));
}

// mod-server-commands / 改玩家的命令 / 打开菜单
#[test]
fn 打开工作台() {
    let (mut g, mut w) = game();
    assert!(g.menu.menu.is_none(), "前提：没开着方块的容器");
    run(&mut g, &mut w, "/rmctest craft");
    assert_eq!(g.menu.menu, Some(Menu::Craft(HERE)));
    let opened = g.out.iter().filter(|o| matches!(o, Out::Open { menu: Menu::Craft(p), .. } if *p == HERE)).count();
    assert_eq!(opened, 1, "应通知界面打开一次");
}

/// 先发这几行指令，再按住前进走稳，返回一刻走多远。
fn pace(lines: &[&str]) -> f64 {
    let (mut g, mut w) = game();
    for l in lines {
        run(&mut g, &mut w, l);
    }
    let keys = Keys { forward: true, ..Default::default() };
    g.act(Action::PlayerInput { keys, aim: None, shift: false, look: None }, &mut w);
    ticks(&mut g, &mut w, 30);
    let from = g.player.pos;
    ticks(&mut g, &mut w, 1);
    g.player.pos.distance(from)
}

// mod-server-commands / 改玩家的命令 / 换掉同一个修饰符
#[test]
fn 同一个修饰符换掉() {
    let base = pace(&[]);
    assert!(base > 0.05, "前提：在走，实际一刻 {base}");
    let half = pace(&["/rmctest speed 0.5"]) / base;
    assert!((half - 1.5).abs() < 1e-3, "加 50% 应是 1.5 倍，实际 {half}");
    let both = pace(&["/rmctest speed 0.5", "/rmctest speed 1.0"]) / base;
    assert!((both - 2.0).abs() < 1e-3, "先加 50% 再加 100% 应是 2 倍，实际 {both}");
}

// mod-server-commands / 改玩家的命令 / 编号超出
#[test]
fn 物品栏编号超出() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/rmctest set 5");
    assert_eq!(g.inv.items[5], Stack::named("dirt", 5), "前提：编号对的放得进去");
    g.inv.items[35] = Stack::named("stone", 7);
    let all = |g: &Game| (g.inv.items.clone(), g.inv.armor.clone(), g.inv.offhand.clone(), g.inv.carried.clone());
    let before = all(&g);
    run(&mut g, &mut w, "/rmctest set 99");
    assert_eq!(all(&g), before);
    assert!(w.over.is_empty() && g.lv.events.is_empty(), "也不该掉到世界里");
}

// ---------------- 规格外的补充 ----------------

/// 放一个箱子，里面是 `items`。
fn chest(g: &mut Game, w: &mut Flat, items: impl Fn(usize) -> Option<Stack>) {
    let id = world::id_of("chest").expect("应有箱子");
    w.apply(&[(AT.to_array(), id)]);
    let items = (0..slot_count(id)).map(items).collect();
    g.lv.restore(AT, kind(id), BlockEntity { items, ..Default::default() });
}

/// 箱子里这种东西一共几个。
fn count(g: &Game, name: &str) -> u32 {
    let b = g.lv.entities.get(&AT).expect("箱子应有方块实体");
    b.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

// 补充（design.md D2 的 `with_level`）：从箱子读、往箱子里放，指令返回时已经放好
#[test]
fn 当场往箱子里放() {
    let (mut g, mut w) = game();
    chest(&mut g, &mut w, |i| if i == 4 { Stack::named("diamond", 3) } else { None });
    assert_eq!(run(&mut g, &mut w, "/rmctest fill"), line("27 格，原有 3 个", WHITE));
    assert_eq!((count(&g, "stone"), count(&g, "diamond")), (5, 3));
}

// 补充（design.md D2 的 `with_level`）：放不下时反馈是错误
#[test]
fn 箱子满了反馈是错误() {
    let (mut g, mut w) = game();
    chest(&mut g, &mut w, |_| Stack::named("dirt", 64));
    assert_eq!(run(&mut g, &mut w, "/rmctest fill"), line("剩 5 个放不下", RED));
    assert_eq!((count(&g, "stone"), count(&g, "dirt")), (0, 27 * 64));
}

// 补充（design.md D2 的 `ArgumentType::Uuid`）：读对，写法统一成小写、补齐位数
#[test]
fn 读对_uuid() {
    let (mut g, mut w) = game();
    assert_eq!(run(&mut g, &mut w, "/rmctest uuid 01234567-89AB-cdef-0123-456789ABCDEF"), Lines::new());
    assert_eq!(run(&mut g, &mut w, "/rmctest uuid 1-2-3-4-5"), Lines::new());
    UUIDS.with_borrow(|v| assert_eq!(*v, ["01234567-89ab-cdef-0123-456789abcdef", "00000001-0002-0003-0004-000000000005"]));
}

// 补充（design.md D2 的 `ArgumentType::Uuid`）：读错报 argument.uuid.invalid，不执行
#[test]
fn 读错_uuid() {
    let (mut g, mut w) = game();
    for bad in ["nope", "1-2-3-4", "0123456789abcdef"] {
        let lines = run(&mut g, &mut w, &format!("/rmctest uuid {bad}"));
        assert_eq!(lines.first(), Some(&("argument.uuid.invalid".to_string(), RED)), "{bad}：{lines:?}");
    }
    UUIDS.with_borrow(|v| assert!(v.is_empty(), "读错了不该执行：{v:?}"));
}
