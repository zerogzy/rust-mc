//! 场景测试：Macaw 家具原 jar 走兼容桥（openspec 变更 compat-bridge-3，specs/compat-bridge-furniture/spec.md，design.md D10）。
//! 「链接检查」在 `jar_compat_bridge.rs` 的 `pilot_jars_link`，「试玩」的三个场景在 client 的 `bridge_furniture.rs`。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。jar 从仓库的 `run/mods/` 复制到临时目录再装；找不到 jar、Java 25 时直接失败，
//! 不跳过。
//!
//! JVM 和全局注册表一个进程只能装一次，所以测试本体都在子进程里跑：
//! - 移植版有的 96 个柜台：同一段脚本在两个子进程里各跑一次（[`both`]），一个装移植版、一个走桥，各自把结果写成文本，父进程逐行比；
//! - 移植版没有的家具：只走桥（[`alone`]），期望值照规格写死在脚本里。
//!
//! 约定：
//! - 测试世界是 `modtest::Flat`（y < 64 是石头，其余空气），玩家站在 (0.5,64,-4.5)，不挡要放方块的地方；
//! - 打开界面照 client：右键得到 `Did::Open`，再调 `Edits::view` 打开、关上。移植版在 `view` 里放打开的声音，走桥在右键里就放了
//!   （design.md D4），所以声音从右键之前收到 `view` 打开之后；
//! - 声音比名字和音量，音调是随机的，不比；掉落比总数，不比位置。

use crate::common::{TURN, TempDir, options, subdir};
use glam::{DVec3, IVec3};
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuPart, MenuScreens};
use modjar::Jars;
use modtest::Game;
use serde_json::{Value, json};
use sim::block_entity;
use sim::hooks::{Actor, Env, Hooks};
use sim::item::{Slot, Stack};
use sim::level::{self, BlockEntity, Event as Ev, View};
use sim::menu::{MenuTypes, SlotAt};
use sim::place::{Edits, N, UP, Use};
use sim::uses::{Did, Hand, Menu};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::blocks::{flag, reg};
use world::log::Capture;
use world::{AIR, BlockId};

const JAR: &str = "mcw-furniture-3.4.2-mc26.3neoforge.jar";
/// 模组 id，也是命名空间。
const NS: &str = "mcwfurnitures";
/// 带储物的家具共用的方块实体类型，和它的标题（`StorageTileEntity.getDefaultName`）。
const STORAGE: &str = "mcwfurnitures:furniture_storage";
const TITLE: &str = "mcwfurnitures.container.threerows";
/// 没有方块打开它的菜单（`ContainerInit`）。
const EXAMPLE_CHEST: &str = "mcwfurnitures:example_chest";

/// `run/mods/` 里的模组 jar，只读。
fn mod_jar(file: &str) -> PathBuf {
    let p = options().java_dir.join("mods").join(file);
    assert!(p.is_file(), "缺模组 jar：把 {file} 放到仓库的 run/mods 目录里（找的是 {}）", p.display());
    p
}

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：要跑的测试名、装法、做哪一步、父进程建好的临时目录。
const CHILD: &str = "RMC_TEST_BRIDGE_FURNITURE_CHILD";
const CHILD_HOW: &str = "RMC_TEST_BRIDGE_FURNITURE_HOW";
const CHILD_STEP: &str = "RMC_TEST_BRIDGE_FURNITURE_STEP";
const CHILD_DIR: &str = "RMC_TEST_BRIDGE_FURNITURE_DIR";
/// 子进程最多跑多久。
const CHILD_LIMIT: Duration = Duration::from_secs(300);

/// 装法：Rust 移植版、走桥。
const PORTED: &str = "ported";
const BRIDGED: &str = "bridged";

/// 步骤：跑脚本（大多数测试只有这一步）、写存档、读存档。
const RUN: &str = "run";
const WRITE: &str = "write";
const READ: &str = "read";

/// 子进程写结果的文件。
const OUT: &str = "out.txt";

/// 子进程要做的事。
struct Child {
    how: String,
    step: String,
    dir: PathBuf,
}

/// 当前进程是不是跑测试 `test` 的子进程。
fn child_of(test: &str) -> Option<Child> {
    (std::env::var(CHILD).as_deref() == Ok(test)).then(|| Child {
        how: std::env::var(CHILD_HOW).expect("父进程应给装法"),
        step: std::env::var(CHILD_STEP).expect("父进程应给步骤"),
        dir: std::env::var_os(CHILD_DIR).expect("父进程应给临时目录").into(),
    })
}

/// 把自己这个测试程序再跑一遍、只跑 `test`，等它结束；退出码不是 0 或者超时就失败，报错里有子进程的输出。返回 stderr。
fn run_child(test: &str, how: &str, step: &str, dir: &Path) -> String {
    let mut child = Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args(["--exact", &format!("jar_compat_bridge_furniture::{test}"), "--nocapture"])
        .env(CHILD, test)
        .env(CHILD_HOW, how)
        .env(CHILD_STEP, step)
        .env(CHILD_DIR, dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("跑不起子进程");
    // 边跑边读，管道满了子进程会卡住
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let end = Instant::now() + CHILD_LIMIT;
    let status = loop {
        if let Some(s) = child.try_wait().expect("等子进程") {
            break Some(s);
        }
        if Instant::now() >= end {
            // 只结束自己启动的这一个
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (out, err) = (out.join().unwrap(), err.join().unwrap());
    let text = format!("---- 子进程 stdout ----\n{out}\n---- 子进程 stderr ----\n{err}");
    let Some(status) = status else { panic!("{test}（{how}，{step}）的子进程超过 {} 秒没结束，已结束它\n{text}", CHILD_LIMIT.as_secs()) };
    assert_eq!(status.code(), Some(0), "{test}（{how}，{step}）在子进程里失败了\n{text}");
    // 名字写错时一个测试也不跑，退出码也是 0
    assert!(out.contains("1 passed"), "子进程里没有跑到 {test}\n{text}");
    err
}

/// 另开线程读到底。
fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = r.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    })
}

/// 子进程 stderr 里的错误日志（`错误：` 开头的行）。
fn errors_in(err: &str) -> Vec<String> {
    err.lines().filter(|l| l.starts_with("错误：")).map(str::to_string).collect()
}

fn read_out(d: &TempDir) -> String {
    std::fs::read_to_string(d.0.join(OUT)).expect("子进程应写了结果")
}

/// 两边写出来的结果。
struct Results {
    ported: String,
    bridged: String,
    /// 走桥那边的错误日志。
    errors: Vec<String>,
}

/// `script` 在两个子进程里各跑一次（移植版、走桥，同时跑），父进程拿到两边的结果；子进程里跑完返回 None。
fn both(test: &str, script: fn(&Started) -> String) -> Option<Results> {
    if let Some(c) = child_of(test) {
        let s = start(&c.dir, &c.how);
        std::fs::write(c.dir.join(OUT), script(&s)).expect("写结果");
        return None;
    }
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (TempDir::new(), TempDir::new());
    let err = std::thread::scope(|s| {
        let ported = s.spawn(|| run_child(test, PORTED, RUN, &a.0));
        let err = run_child(test, BRIDGED, RUN, &b.0);
        if let Err(e) = ported.join() {
            std::panic::resume_unwind(e);
        }
        err
    });
    Some(Results { ported: read_out(&a), bridged: read_out(&b), errors: errors_in(&err) })
}

/// 只走桥，在子进程里跑 `script`（断言写在里面）；跑完后走桥那边不能有错误日志。
fn alone(test: &str, script: fn(&Started)) {
    if let Some(c) = child_of(test) {
        return script(&start(&c.dir, &c.how));
    }
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = TempDir::new();
    let errors = errors_in(&run_child(test, BRIDGED, RUN, &dir.0));
    assert!(errors.is_empty(), "走桥的日志里有错误：{errors:#?}");
}

// ---------------- 启动 ----------------

struct Started {
    hooks: Arc<Hooks>,
    /// 启动和加载配置时写的警告和错误。
    log: Vec<String>,
}

/// 完整的启动，只有 [`JAR`] 一个模组：扫 `<dir>/mods` → 桥 → 检查 → 装 jar 表 → 建注册表并冻结 → 加载配置
/// （随后触发启动阶段的事件）。装法是 [`PORTED`] 时装 Rust 移植版、jar 只读资源；是 [`BRIDGED`] 时一个 Rust 模组也不装，jar 走桥。
fn start(dir: &Path, how: &str) -> Started {
    let log = Capture::start();
    let mods = subdir(dir, "mods");
    std::fs::copy(mod_jar(JAR), mods.join(JAR)).unwrap_or_else(|e| panic!("复制不了 {JAR}：{e}"));

    let ported: &[&str] = match how {
        PORTED => &[NS],
        BRIDGED => &[],
        _ => panic!("不认识的装法 {how}"),
    };
    let mut jars = Jars::scan(&mods).expect("扫模组目录");
    let bridged = jvmbridge::load(&mut jars, ported, &options());
    // 装错了边，对照就成了自己比自己
    assert_eq!(bridged.len(), usize::from(how == BRIDGED), "{how}：桥装上的模组个数，日志：{:#?}", log.lines());
    assert_eq!(jvmbridge::started(), how == BRIDGED, "{how}：JVM 启动了没有");
    let ids: Vec<&str> = ported.iter().copied().chain(bridged.iter().map(|m| m.id)).collect();
    jars.check(&ids, &[]);
    modjar::install(jars).expect("装模组 jar 表");
    let hooks = modlist::start_with(Some(ported), &bridged, &Env { rules_dir: subdir(dir, "rules") }).unwrap_or_else(|e| panic!("启动失败：{e}"));
    hooks.load_configs(&subdir(dir, "config")).unwrap_or_else(|e| panic!("加载配置失败：{e}"));
    Started { hooks: Arc::new(hooks), log: log.lines() }
}

// ---------------- 结果 ----------------

/// 结果的一行：归到哪一项、是什么、值。前两项合起来不能重复。
fn line(out: &mut String, item: &str, key: &str, value: &str) {
    for s in [item, key, value] {
        assert!(!s.contains(['\t', '\n', '\r']), "结果里不能有制表符和换行：{s:?}");
    }
    out.push_str(&format!("{item}\t{key}\t{value}\n"));
}

/// 一边的结果：（哪一项，是什么）→ 值。
fn parse(text: &str) -> BTreeMap<(&str, &str), &str> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        let mut f = l.splitn(3, '\t');
        let (Some(item), Some(key), Some(value)) = (f.next(), f.next(), f.next()) else { panic!("结果的这一行不对：{l:?}") };
        assert!(m.insert((item, key), value).is_none(), "结果里 {item} 的 {key} 写了两次");
    }
    m
}

/// 逐行比两边的结果；一样时是 None，否则是报错用的说明：不同的总行数、前 40 处。
fn difference(ported: &str, bridged: &str) -> Option<String> {
    let (a, b) = (parse(ported), parse(bridged));
    assert!(!a.is_empty(), "移植版那边一行结果也没有");
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).copied().collect();
    let bad: Vec<_> = keys.into_iter().filter(|k| a.get(k) != b.get(k)).collect();
    if bad.is_empty() {
        return None;
    }
    let mut out = format!("移植版 {} 行，走桥 {} 行，不同的有 {} 行，前 40 处：", a.len(), b.len(), bad.len());
    for k in bad.iter().take(40) {
        let show = |v: Option<&&str>| v.copied().unwrap_or("（没有这一行）").to_string();
        out += &format!("\n{} | {}\n    移植版：{}\n    走桥：  {}", k.0, k.1, show(a.get(k)), show(b.get(k)));
    }
    Some(out)
}

/// 两边一样，而且走桥那边没有错误日志。
fn assert_same(what: &str, r: &Results) {
    if let Some(d) = difference(&r.ported, &r.bridged) {
        panic!("家具原 jar 和移植版的{what}不一致：{d}\n走桥那边的错误日志：{:#?}", r.errors);
    }
    assert!(r.errors.is_empty(), "走桥那边的日志里有错误：{:#?}", r.errors);
}

/// 结果里键是 `key`、值满足 `f` 的有几行。对照之前用来确认移植版那边真的走到了要比的情况。
fn count(text: &str, key: &str, f: impl Fn(&str) -> bool) -> usize {
    parse(text).iter().filter(|((_, k), v)| *k == key && f(v)).count()
}

// ---------------- 名字 ----------------

/// 24 种木头。
const WOODS: [&str; 24] = [
    "oak", "birch", "spruce", "jungle", "acacia", "dark_oak", "crimson", "warped", "mangrove", "cherry", "pale_oak", "poplar",
    "stripped_oak", "stripped_birch", "stripped_spruce", "stripped_jungle", "stripped_acacia", "stripped_dark_oak", "stripped_crimson", "stripped_warped", "stripped_mangrove", "stripped_cherry", "stripped_pale_oak", "stripped_poplar",
];
/// 移植版有的四种柜台；后三种带储物。
const COUNTERS: [&str; 4] = ["counter", "drawer_counter", "double_drawer_counter", "cupboard_counter"];
/// 移植版没有的、带储物的家具（jar 的 `BlockInit` 里用 `TallFurniture`、`WideFurniture`、`StorageCounter`、`CupboardCounter`
/// 和它们的子类注册的）：衣柜、书柜、抽屉、吊柜。
const OTHER_STORAGE: [&str; 15] = [
    "wardrobe", "modern_wardrobe", "double_wardrobe", "bookshelf", "bookshelf_cupboard",
    "drawer", "double_drawer", "triple_drawer", "large_drawer", "lower_triple_drawer", "bookshelf_drawer", "lower_bookshelf_drawer",
    "kitchen_cabinet", "double_kitchen_cabinet", "glass_kitchen_cabinet",
];

/// 每种木头各一个 `suffixes`，完整 id。
fn names(suffixes: &[&str]) -> Vec<String> {
    WOODS.iter().flat_map(|w| suffixes.iter().map(move |s| format!("{NS}:{w}_{s}"))).collect()
}

fn default_state(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

/// 磨损 7 的铁剑。
fn worn_sword() -> Stack {
    Stack { damage: 7, ..stack("minecraft:iron_sword", 1) }
}

/// 编号对应的物品的完整 id。
fn item_id(id: BlockId) -> &'static str {
    reg().item_of(id).unwrap_or_else(|| panic!("编号 {id} 不是物品")).ident.as_str()
}

/// 一格物品写成文字。
fn slot(s: Slot) -> String {
    s.map_or("空".into(), |s| format!("{}×{}（损坏 {}）", item_id(s.id), s.count, s.damage))
}

/// 状态的全部属性，按名字排：两边属性的先后不影响结果。
fn props(id: BlockId) -> String {
    let r = reg();
    let mut v: Vec<String> = r.block(id).props.iter().map(|p| format!("{}={}", p.name, r.get(id, p.name).expect("自己的属性"))).collect();
    v.sort_unstable();
    v.join(",")
}

/// 状态的完整写法：方块 id 加全部属性。
fn state_text(id: BlockId) -> String {
    format!("{}[{}]", reg().block_ident(id).as_str(), props(id))
}

// ---------------- 世界里的操作 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);
/// 面朝南、西、北、东的 yaw。
const YAWS: [(&str, f32); 4] = [("南", 0.0), ("西", 90.0), ("北", 180.0), ("东", -90.0)];
const YAW_NORTH: f32 = 180.0;
const YAW_EAST: f32 = -90.0;

/// 建一局，玩家站在 (0.5,64,-4.5)，生存模式，空手。
fn game(s: &Started) -> Game {
    let mut g = Game::with_hooks(s.hooks.clone(), 1);
    g.player.pos = DVec3::new(0.5, 64.0, -4.5);
    g.player.old_pos = g.player.pos;
    g
}

/// 开一批改动，做完写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits, &Actor) -> R) -> R {
    let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e, &who);
    e.flush();
    let l = e.finish();
    drop(e);
    for (p, b) in l {
        g.world.set(IVec3::from(p), b);
    }
    r
}

/// 把 `p` 设成 `id`（`Edits::set`），确认放成了这种方块。
fn set(g: &mut Game, p: IVec3, id: BlockId) {
    edit(g, |e, _| e.set(p, id));
    assert!(reg().same_block(g.world.block(p), id), "前提：{p} 应是 {}，实际 {}", state_text(id), state_text(g.world.block(p)));
}

/// 玩家朝 `yaw` 把方块物品 `name` 放进 `at`：点 `at` 正下方那格的顶面，点在新格子的 (dx, dz) 处。返回放成的状态。
fn place(g: &mut Game, name: &str, at: IVec3, yaw: f32, dx: f64, dz: f64) -> BlockId {
    let it = stack(name, 1);
    let u = Use { pos: at - IVec3::Y, face: UP, point: at.as_dvec3() + DVec3::new(dx, 0.0, dz), inside: false, yaw, pitch: 30.0, shift: false };
    let keep = g.held.replace(it.clone());
    let r = edit(g, |e, who| e.place_as(it.id, u, who));
    g.held = keep;
    let (p, _) = r.unwrap_or_else(|| panic!("在 {at} 放 {name} 没放下"));
    assert_eq!(p, at, "{name} 应放进 {at}");
    g.world.block(at)
}

/// 主手右键 `pos` 的北面正中，先后照 `modtest::Game::right_click`：方块自己的反应 → 物品自己的使用 → 放方块。
/// 返回方块的反应；方块没反应时是 `Did::Pass`（后面放没放下看世界）。
fn right_click(g: &mut Game, pos: IVec3) -> Did {
    let u = Use { pos, face: N, point: pos.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), inside: false, yaw: g.player.y_rot, pitch: g.player.x_rot, shift: false };
    let eye = g.player.pos + DVec3::new(0.0, 1.62, 0.0);
    let mut held = g.held.clone();
    let did = edit(g, |e, who| {
        let mut h = Hand {
            held: &mut held,
            creative: false,
            hungry: true,
            ate: None,
            eye,
            give: Vec::new(),
            hotbar: Some([const { None }; 9]),
            seated: false,
            meal: None,
            bag: None,
            shift: false,
            say: None,
            hurt: (sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        let did = e.use_block(&u, &mut h);
        if did != Did::Pass {
            return did;
        }
        if let Some(s) = h.held.clone()
            && e.use_item_on(&u, &mut h) == Did::Pass
            && reg().as_block(s.id).is_some()
            && e.place_as(s.id, u, who).is_some()
        {
            h.spend();
        }
        Did::Pass
    });
    g.held = held;
    did
}

/// 打开（`open` 为真）或关上界面（client 打开、关上界面时调的同一个函数）。
fn view(g: &mut Game, m: Menu, open: bool) {
    edit(g, |e, _| e.view(&m, open));
}

/// 到现在为止的声音（名字和音量），取走全部事件。
fn take_sounds(g: &mut Game) -> String {
    let events = std::mem::take(&mut g.lv.events);
    let v: Vec<String> = events.iter().filter_map(|e| if let Ev::Sound { name, volume, .. } = e { Some(format!("{name} 音量 {volume:?}")) } else { None }).collect();
    v.join("、")
}

/// `p` 这一格方块实体里的东西：第几格和里面是什么，空格子不写；开头是格子数。
fn contents(g: &Game, p: IVec3) -> String {
    let Some(be) = g.lv.entities.get(&p) else { return "没有方块实体".into() };
    let v: Vec<String> = be.items.iter().enumerate().filter(|(_, s)| s.is_some()).map(|(i, s)| format!("{i} {}", slot(s.clone()))).collect();
    format!("{} 格：{}", be.items.len(), v.join("、"))
}

/// 往 `p` 这一格的方块实体里放东西。
fn fill(g: &mut Game, p: IVec3, items: &[(usize, Stack)]) {
    edit(g, |e, _| {
        let be = e.entity(p);
        for (i, s) in items.iter().cloned() {
            be.items[i] = Some(s);
        }
    });
}

/// 拆成空气，清掉手里的东西和事件，给下一个方块用。
fn clear(g: &mut Game, cells: &[IVec3]) {
    for &p in cells {
        set(g, p, AIR);
    }
    g.held = None;
    g.lv.events.clear();
}

// ---------------- 家具 jar 装得上 ----------------

// compat-bridge-furniture / 家具 jar 装得上 / 注册的内容
#[test]
fn furniture_jar_registers() {
    alone("furniture_jar_registers", |s| {
        let r = reg();
        // jar 的 BlockInit 注册 776 个方块，每个恰好有一个同名的方块状态文件；名字从 jar 里列，不另抄一份
        const DIR: &str = "assets/mcwfurnitures/blockstates/";
        let jar = modjar::get().by_mod(NS).expect("jar 表里应有家具 jar");
        let list = jar.list(DIR);
        let mut want: BTreeSet<&str> = list.iter().filter_map(|f| f.strip_prefix(DIR)?.strip_suffix(".json")).collect();
        assert_eq!(want.len(), 776, "前提：jar 里方块状态文件的个数");
        let blocks: BTreeSet<&str> = r.blocks.iter().filter(|b| b.ident.namespace() == NS).map(|b| b.ident.path()).collect();
        let diff: Vec<_> = want.symmetric_difference(&blocks).collect();
        assert!(diff.is_empty(), "注册的方块和 jar 的不一样，差 {} 个：{:?}\n日志：{:#?}", diff.len(), &diff[..diff.len().min(40)], s.log);

        // ItemInit：每个方块的物品，另有两种合成用的
        want.extend(["cabinet_door", "cabinet_drawer"]);
        let items: BTreeSet<&str> = r.items.iter().filter(|i| i.ident.namespace() == NS).map(|i| i.ident.path()).collect();
        let diff: Vec<_> = want.symmetric_difference(&items).collect();
        assert!(diff.is_empty(), "注册的物品和 jar 的不一样，差 {} 个：{:?}\n日志：{:#?}", diff.len(), &diff[..diff.len().min(40)], s.log);

        assert!(block_entity::exists(STORAGE), "应有方块实体类型 {STORAGE}，日志：{:#?}", s.log);
        let menu = MenuTypes::of(&s.hooks).by_name(EXAMPLE_CHEST).unwrap_or_else(|| panic!("应有菜单 {EXAMPLE_CHEST}，日志：{:#?}", s.log));
        assert!(MenuScreens::get(&s.hooks, menu).is_some(), "菜单 {EXAMPLE_CHEST} 应登记了界面");

        let tabs: Vec<_> = r.mod_tabs.iter().filter(|t| t.id.namespace() == NS).collect();
        assert_eq!(tabs.len(), 1, "应有一个创造模式物品页，日志：{:#?}", s.log);
        assert_eq!((tabs[0].id.as_str(), tabs[0].title.as_str(), item_id(tabs[0].icon)), ("mcwfurnitures:furnitures", "itemGroup.mcwfurnitures", "mcwfurnitures:oak_wardrobe"), "物品页的 id、标题、图标");
        assert!(!r.tabs[tabs[0].index].is_empty(), "物品页里应有东西");
    });
}

// ---------------- 柜台和移植版一致 ----------------

// compat-bridge-furniture / 柜台和移植版一致 / 方块本身
#[test]
fn furniture_counter_blocks_match_port() {
    let Some(r) = both("furniture_counter_blocks_match_port", |_| {
        let r = reg();
        let mut out = String::new();
        for name in names(&COUNTERS) {
            let base = default_state(&name);
            let b = r.block(base);
            let mut list: Vec<String> = b
                .props
                .iter()
                .map(|p| {
                    let mut v = p.values.clone();
                    v.sort_unstable();
                    format!("{}：{}", p.name, v.join("|"))
                })
                .collect();
            list.sort_unstable();
            line(&mut out, &name, "属性", &list.join("、"));
            line(&mut out, &name, "默认状态", &props(base));
            line(&mut out, &name, "硬度", &format!("{:?}", b.hardness));
            line(&mut out, &name, "抗爆", &format!("{:?}", b.resistance));
            for id in b.base..b.base + b.count {
                let at = props(id);
                line(&mut out, &name, &format!("{at} 的轮廓"), &format!("{:?}", r.outline(id)));
                line(&mut out, &name, &format!("{at} 的碰撞"), &format!("{:?}", r.collision(id)));
                line(&mut out, &name, &format!("{at} 比较器读不读"), &r.state(id).flag(flag::ANALOG).to_string());
            }
        }
        out
    }) else {
        return;
    };
    assert_same("柜台方块本身", &r);
}

// compat-bridge-furniture / 柜台和移植版一致 / 放置
#[test]
fn furniture_counter_placement_matches_port() {
    let Some(r) = both("furniture_counter_placement_matches_port", |s| {
        // 点在哪：橱柜柜台的合页看点在哪半边。dx、dz 一大一小，用错了坐标也看得出来
        const POINTS: [(f64, f64); 3] = [(0.25, 0.75), (0.75, 0.25), (0.5, 0.5)];
        let mut g = game(s);
        let mut out = String::new();
        for name in names(&COUNTERS) {
            for (to, yaw) in YAWS {
                for (dx, dz) in POINTS {
                    let placed = place(&mut g, &name, P0, yaw, dx, dz);
                    line(&mut out, &name, &format!("朝{to} 点在 {dx} {dz}"), &state_text(placed));
                    clear(&mut g, &[P0]);
                }
            }
        }
        out
    }) else {
        return;
    };
    // 前提：两种合页都放出来过
    for hinge in ["hinge=left", "hinge=right"] {
        assert!(r.ported.contains(hinge), "移植版那边应放出过 {hinge}");
    }
    assert_same("柜台放下的状态", &r);
}

/// 漏斗搬 3 个圆石用的位置，离 [`P0`] 远一点。
const P_HOPPER: IVec3 = IVec3::new(8, 64, 0);

// compat-bridge-furniture / 柜台和移植版一致 / 打开和存取
//
// 需求正文里的「漏斗存取」也在这里。
#[test]
fn furniture_counter_use_matches_port() {
    let Some(r) = both("furniture_counter_use_matches_port", |s| {
        let mut g = game(s);
        let mut out = String::new();
        let beside = P0 - IVec3::Z;
        for name in names(&COUNTERS) {
            let placed = place(&mut g, &name, P0, YAW_NORTH, 0.5, 0.5);
            let ty = block_entity::of_state(placed);
            line(&mut out, &name, "方块实体", &ty.map_or("没有".into(), |t| format!("{} {} 格 标题 {}", t.id.as_str(), t.ty.slots, t.ty.title)));
            for (what, held) in [("空手", None), ("拿石头", Some(stack("minecraft:stone", 16))), ("拿自己", Some(stack(&name, 3)))] {
                g.held = held.clone();
                g.lv.events.clear();
                let did = right_click(&mut g, P0);
                line(&mut out, &name, &format!("{what} 右键"), &format!("{did:?}"));
                line(&mut out, &name, &format!("{what} 旁边和手里"), &format!("{} {}", state_text(g.world.block(beside)), slot(g.held.clone())));
                if let Did::Open(m) = did {
                    view(&mut g, m, true);
                    line(&mut out, &name, &format!("{what} 打开的声音"), &take_sounds(&mut g));
                    line(&mut out, &name, &format!("{what} 打开以后"), &contents(&g, P0));
                    // 第一次打开时是空的，开着时放进去，后两次打开应还在
                    if held.is_none() {
                        fill(&mut g, P0, &[(0, stack("minecraft:cobblestone", 5)), (13, stack("minecraft:stone", 64)), (26, worn_sword())]);
                    }
                    view(&mut g, m, false);
                    line(&mut out, &name, &format!("{what} 关上的声音"), &take_sounds(&mut g));
                    line(&mut out, &name, &format!("{what} 关上以后"), &contents(&g, P0));
                    line(&mut out, &name, &format!("{what} 关上以后的方块"), &state_text(g.world.block(P0)));
                }
                set(&mut g, beside, AIR);
            }
            clear(&mut g, &[P0]);
        }

        // 漏斗：上面的往柜台里放，下面的从柜台里抽
        let hopper = reg().parse("minecraft:hopper[facing=down]").expect("原版漏斗");
        let cobble = stack("minecraft:cobblestone", 3);
        for suffix in &COUNTERS[1..] {
            let name = format!("{NS}:oak_{suffix}");
            let (above, below) = (P_HOPPER + IVec3::Y, P_HOPPER - IVec3::Y);
            set(&mut g, P_HOPPER, default_state(&name));
            set(&mut g, above, hopper);
            fill(&mut g, above, &[(0, cobble.clone())]);
            g.tick(40);
            line(&mut out, &name, "漏斗放进去", &format!("柜台 {}；漏斗 {}", contents(&g, P_HOPPER), contents(&g, above)));
            clear(&mut g, &[above, P_HOPPER]);

            set(&mut g, P_HOPPER, default_state(&name));
            fill(&mut g, P_HOPPER, &[(0, cobble.clone())]);
            set(&mut g, below, hopper);
            g.tick(40);
            line(&mut out, &name, "漏斗抽出来", &format!("柜台 {}；漏斗 {}", contents(&g, P_HOPPER), contents(&g, below)));
            clear(&mut g, &[below, P_HOPPER]);
        }
        out
    }) else {
        return;
    };
    // 前提：移植版那边 72 个带储物的都打开了、有声音、东西还在，漏斗真的搬了
    let opened = |v: &str| v.starts_with("Open(Chest(");
    assert_eq!(count(&r.ported, "空手 右键", opened), 72, "移植版空手右键打开的个数");
    assert_eq!(count(&r.ported, "拿石头 右键", opened), 72, "移植版拿着石头右键打开的个数");
    assert_eq!(count(&r.ported, "拿自己 右键", opened), 0, "移植版拿着自己右键打开的个数");
    assert_eq!(count(&r.ported, "空手 打开的声音", |v| v.contains("_open")), 72, "移植版有打开声音的个数");
    assert_eq!(count(&r.ported, "拿石头 打开以后", |v| v.contains("minecraft:iron_sword×1（损坏 7）")), 72, "移植版再打开时东西还在的个数");
    let moved = "0 minecraft:cobblestone×3（损坏 0）";
    assert_eq!(count(&r.ported, "漏斗放进去", |v| v.starts_with(&format!("柜台 27 格：{moved}；"))), 3, "移植版漏斗放进柜台的个数");
    assert_eq!(count(&r.ported, "漏斗抽出来", |v| v.ends_with(moved)), 3, "移植版漏斗从柜台抽出来的个数");
    assert_same("柜台打开和存取", &r);
}

// compat-bridge-furniture / 柜台和移植版一致 / 挖掉
#[test]
fn furniture_counter_drops_match_port() {
    let Some(r) = both("furniture_counter_drops_match_port", |s| {
        let mut g = game(s);
        let mut out = String::new();
        for name in names(&COUNTERS) {
            let placed = place(&mut g, &name, P0, YAW_NORTH, 0.5, 0.5);
            if block_entity::of_state(placed).is_some() {
                fill(&mut g, P0, &[(0, stack("minecraft:cobblestone", 5)), (4, worn_sword()), (13, stack("minecraft:stone", 64)), (26, stack("minecraft:cobblestone", 2))]);
            }
            g.lv.events.clear();
            assert!(g.dig(P0), "应能挖掉 {name}");
            let mut sum: BTreeMap<String, u32> = BTreeMap::new();
            for d in g.drops() {
                *sum.entry(format!("{}（损坏 {}）", item_id(d.id), d.damage)).or_default() += u32::from(d.count);
            }
            line(&mut out, &name, "掉的东西", &format!("{sum:?}"));
            line(&mut out, &name, "挖掉以后", &format!("{} {}", state_text(g.world.block(P0)), contents(&g, P0)));
            clear(&mut g, &[P0]);
        }
        out
    }) else {
        return;
    };
    // 前提：移植版那边带储物的把里面的东西撒出来了，每个都掉了自己
    assert_eq!(count(&r.ported, "掉的东西", |v| v.contains("\"minecraft:cobblestone（损坏 0）\": 7") && v.contains("\"minecraft:iron_sword（损坏 7）\": 1")), 72, "移植版撒出里面东西的个数");
    assert_eq!(count(&r.ported, "掉的东西", |v| v.contains("_counter（损坏 0）\": 1")), 96, "移植版掉了自己的个数");
    assert_same("柜台挖掉时掉的东西", &r);
}

// ---------------- 存了再读 ----------------

/// 存档文件。
const SAVE: &str = "save.json";

/// 三种带储物的柜台各放一个，隔开一格。
fn saved_counters() -> [(String, IVec3); 3] {
    [1, 2, 3].map(|i| (format!("{NS}:oak_{}", COUNTERS[i]), P0 + IVec3::X * (2 * i as i32)))
}

/// 把 `p` 这一格写成存档里的样子。
///
/// 真正的存档文件由 client 读写，这里依赖不到。这里只写和两种装法有关的内容：方块按 `Registry::full_id`，物品按完整 id，
/// 方块实体自己的数据按 `Extra::save`。编号不能写进去：两边的注册表不一样大，编号对不上。
fn save_cell(g: &Game, p: IVec3) -> Value {
    let be = g.lv.entities.get(&p).unwrap_or_else(|| panic!("{p} 应有方块实体"));
    let items: Vec<Value> = be.items.iter().map(|s| s.clone().map_or(Value::Null, |s| json!({ "id": item_id(s.id), "count": s.count, "damage": s.damage }))).collect();
    json!({ "pos": p.to_array(), "block": reg().full_id(g.world.block(p)), "items": items, "extra": be.extra.save() })
}

/// 读回一格：方块写进世界，方块实体用 `Level::restore` 放回。返回位置。
fn load_cell(g: &mut Game, v: &Value) -> IVec3 {
    let p: [i32; 3] = std::array::from_fn(|i| v["pos"][i].as_i64().expect("位置") as i32);
    let p = IVec3::from(p);
    let name = v["block"].as_str().expect("方块");
    let id = reg().parse(name).unwrap_or_else(|| panic!("存档里的方块 {name} 认不得"));
    let items = v["items"].as_array().expect("格子").iter().map(|s| {
        let name = s["id"].as_str()?;
        let num = |k: &str| s[k].as_u64().unwrap_or_else(|| panic!("{name} 没有 {k}"));
        Some(Stack { damage: num("damage") as u16, ..stack(name, num("count") as u8) })
    });
    let mut be = BlockEntity { items: items.collect(), extra: block_entity::fresh_extra(id), ..Default::default() };
    if let Some(tag) = v["extra"].as_object() {
        be.extra.load(tag);
    }
    g.world.set(p, id);
    g.lv.restore(p, level::kind(id), be);
    p
}

// compat-bridge-furniture / 柜台和移植版一致 / 存了再读
#[test]
fn furniture_counter_save_reads_back() {
    const TEST: &str = "furniture_counter_save_reads_back";
    if let Some(c) = child_of(TEST) {
        let s = start(&c.dir, &c.how);
        let mut g = game(&s);
        let file = c.dir.join(SAVE);
        if c.step == WRITE {
            let mut cells = Vec::new();
            for (name, p) in saved_counters() {
                place(&mut g, &name, p, YAW_EAST, 0.5, 0.5);
                // 开着的时候放进去再关上，让 Java 那边的方块实体也走一遍
                let did = right_click(&mut g, p);
                assert_eq!(did, Did::Open(Menu::Chest(p, None)), "前提：右键 {name} 应打开");
                view(&mut g, Menu::Chest(p, None), true);
                fill(&mut g, p, &[(0, stack("minecraft:cobblestone", 5)), (13, worn_sword())]);
                view(&mut g, Menu::Chest(p, None), false);
                cells.push(save_cell(&g, p));
            }
            std::fs::write(file, Value::from(cells).to_string()).expect("写存档");
            return;
        }
        assert_eq!(c.step, READ, "不认识的步骤");
        let cells: Value = serde_json::from_str(&std::fs::read_to_string(file).expect("读存档")).expect("存档是 json");
        let mut out = String::new();
        for v in cells.as_array().expect("存档是一列格子") {
            let p = load_cell(&mut g, v);
            let id = g.world.block(p);
            let name = reg().block_ident(id).as_str();
            line(&mut out, name, "状态", &props(id));
            line(&mut out, name, "读回来", &contents(&g, p));
            // 走桥时打开会让 Java 重建方块实体、关上会写回，东西不能变
            let did = right_click(&mut g, p);
            line(&mut out, name, "右键", if did == Did::Open(Menu::Chest(p, None)) { "打开" } else { "没打开" });
            view(&mut g, Menu::Chest(p, None), true);
            view(&mut g, Menu::Chest(p, None), false);
            line(&mut out, name, "开关一次以后", &contents(&g, p));
        }
        std::fs::write(c.dir.join(OUT), out).expect("写结果");
        return;
    }

    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let from = TempDir::new();
    let errors = errors_in(&run_child(TEST, BRIDGED, WRITE, &from.0));
    assert!(errors.is_empty(), "写存档时走桥的日志里有错误：{errors:#?}");

    let mut want = String::new();
    for (name, _) in saved_counters() {
        let state = if name.ends_with("_cupboard_counter") { "facing=east,hinge=left" } else { "facing=east" };
        let items = "27 格：0 minecraft:cobblestone×5（损坏 0）、13 minecraft:iron_sword×1（损坏 7）";
        line(&mut want, &name, "状态", state);
        line(&mut want, &name, "读回来", items);
        line(&mut want, &name, "右键", "打开");
        line(&mut want, &name, "开关一次以后", items);
    }
    for how in [PORTED, BRIDGED] {
        let dir = TempDir::new();
        std::fs::copy(from.0.join(SAVE), dir.0.join(SAVE)).expect("复制存档");
        let errors = errors_in(&run_child(TEST, how, READ, &dir.0));
        assert_eq!(read_out(&dir), want, "{how} 读走桥写的存档，错误日志：{errors:#?}");
        assert!(errors.is_empty(), "{how} 读存档时有错误：{errors:#?}");
    }
}

// ---------------- 移植版没有的家具 ----------------

/// 在 [`P0`] 放下 `container`，27 格都塞满石头，东边放一个读它的比较器，走 4 刻，返回比较器的输出。做完拆掉。
fn comparator_reads(g: &mut Game, container: BlockId) -> u16 {
    let at = P0 + IVec3::X;
    set(g, P0, container);
    let full: Vec<(usize, Stack)> = (0..27).map(|i| (i, stack("minecraft:stone", 64))).collect();
    fill(g, P0, &full);
    // facing 是输入那一面：朝西 = 读西边的 P0
    set(g, at, reg().parse("minecraft:comparator[facing=west]").expect("原版比较器"));
    g.tick(4);
    let out = g.lv.entities.get(&at).expect("比较器应有方块实体").data[0];
    clear(g, &[at, P0]);
    out
}

// compat-bridge-furniture / 移植版没有的家具 / 别的储物家具
//
// 需求正文里的「比较器对着带储物的读到 0」也在这里。
#[test]
fn furniture_storage_opens_three_rows() {
    alone("furniture_storage_opens_three_rows", |s| {
        let r = reg();
        // 带方块实体的正好是这些：72 个柜台，另外 15 种各 24 个
        let mut want = names(&COUNTERS[1..]);
        want.extend(names(&OTHER_STORAGE));
        want.sort_unstable();
        let mut have: Vec<String> = r.blocks.iter().filter(|b| b.ident.namespace() == NS && block_entity::of_state(b.base).is_some()).map(|b| b.ident.as_str().to_string()).collect();
        have.sort_unstable();
        assert_eq!(have.len(), 432, "带方块实体的方块个数");
        assert_eq!(have, want, "带方块实体的方块");

        let mut g = game(s);
        let mut bad = Vec::new();
        for name in &have {
            let id = default_state(name);
            let t = block_entity::of_state(id).expect("上面筛过");
            if (t.id.as_str(), t.ty.slots, t.ty.title) != (STORAGE, 27, TITLE) {
                bad.push(format!("{name}：类型 {}，{} 格，标题 {}", t.id.as_str(), t.ty.slots, t.ty.title));
            }
            set(&mut g, P0, id);
            let did = right_click(&mut g, P0);
            // 三排 = 对着这一格的箱子界面，27 格
            let m = Menu::Chest(P0, None);
            if did == Did::Open(m) {
                view(&mut g, m, true);
                view(&mut g, m, false);
            } else {
                bad.push(format!("{name}：右键的结果是 {did:?}"));
            }
            let slots = g.lv.entities.get(&P0).map(|b| b.items.len());
            if slots != Some(27) {
                bad.push(format!("{name}：世界里的格子数是 {slots:?}"));
            }
            clear(&mut g, &[P0]);
        }
        assert!(bad.is_empty(), "有 {} 处不对，前 40 处：\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));

        // 对照：同一个位置塞满的原版箱子读到 15，说明比较器接对了
        assert_eq!(comparator_reads(&mut g, default_state("minecraft:chest")), 15, "对照：塞满的原版箱子");
        // 四个储物类各一种
        for name in ["oak_wardrobe", "oak_drawer", "oak_double_kitchen_cabinet", "oak_kitchen_cabinet"] {
            assert_eq!(comparator_reads(&mut g, default_state(&format!("{NS}:{name}"))), 0, "比较器对着塞满的 {name}");
        }
    });
}

// compat-bridge-furniture / 移植版没有的家具 / 椅子和沙发
#[test]
fn furniture_seats_heights() {
    alone("furniture_seats_heights", |s| {
        // 椅子类用 ChairEntity，沙发类用 CouchEntity，jar 里每一类方块各一个
        const SEATS: [(&str, f64); 6] = [("oak_chair", 0.7), ("oak_modern_chair", 0.7), ("oak_striped_chair", 0.7), ("oak_stool_chair", 0.7), ("red_couch", 0.4), ("red_chaise", 0.4)];
        let mut g = game(s);
        for (i, (name, height)) in SEATS.into_iter().enumerate() {
            // x、z 都不是 0，z 是负数，取整取错方向、位置写死都看得出来
            let p = IVec3::new(3 + 2 * i as i32, 64, -7);
            set(&mut g, p, default_state(&format!("{NS}:{name}")));
            let did = right_click(&mut g, p);
            let Did::Ride { pos, at, .. } = did else { panic!("右键 {name} 应坐下，实际 {did:?}") };
            assert_eq!(pos, p, "{name}：右键的是哪一格");
            let want = p.as_dvec3() + DVec3::new(0.5, height, 0.5);
            assert!((at - want).abs().max_element() < 1e-6, "{name}：坐的位置应是 {want}，实际 {at}");
            // 没有真的坐上去，走一刻让座位自己消失，再试下一个
            jvmbridge::set_riding(None);
            g.tick(1);
        }
    });
}

/// 假的画图接口：记下贴图块和文字，别的不管。
#[derive(Default)]
struct Canvas {
    /// (贴图, 位置, 从贴图的哪里取, 大小, 贴图总大小)。
    blits: Vec<(String, (i32, i32), (f32, f32), (i32, i32), (i32, i32))>,
    texts: Vec<String>,
}

impl GuiGraphics for Canvas {
    fn gui_width(&self) -> i32 {
        427
    }
    fn gui_height(&self) -> i32 {
        240
    }
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, _color: u32) {
        self.blits.push((texture.to_owned(), (x, y), (u, v), (width, height), (texture_width, texture_height)));
    }
    fn blit_sprite(&mut self, _sprite: &str, _x: i32, _y: i32, _width: i32, _height: i32, _color: u32) {}
    fn text(&mut self, s: &str, _x: i32, _y: i32, _color: u32, _shadow: bool) {
        self.texts.push(s.to_owned());
    }
    fn text_width(&mut self, s: &str) -> i32 {
        6 * s.chars().count() as i32
    }
    fn fill(&mut self, _x0: i32, _y0: i32, _x1: i32, _y1: i32, _color: u32) {}
}

// compat-bridge-furniture / 移植版没有的家具 / example_chest 的界面
#[test]
fn furniture_example_chest_screen() {
    alone("furniture_example_chest_screen", |s| {
        let key = MenuTypes::of(&s.hooks).by_name(EXAMPLE_CHEST).expect("应有菜单 example_chest");
        let ty = MenuTypes::of(&s.hooks).get(key).expect("按句柄应取得到菜单类型");
        let logic = ty.logic.as_ref().expect("走桥的菜单规则应由 Java 现算");
        let screen = MenuScreens::get(&s.hooks, key).expect("应登记了界面");
        let painter = screen.painter.as_ref().expect("走桥的界面应由 Java 画");

        assert!(jvmbridge::show_menu(EXAMPLE_CHEST), "应能直接打开 {EXAMPLE_CHEST}");
        let slots = logic.slots().expect("打开以后应有格子");
        assert_eq!(slots.len(), 63, "格子数");
        for (i, m) in slots.iter().enumerate() {
            // 前 27 个指向玩家物品栏第 0 到 26 格；接着背包 27 格，快捷栏 9 格
            let (player, k, y) = match i {
                0..27 => (i, i, 18),
                27..54 => (i - 27 + 9, i - 27, 84),
                _ => (i - 54, i - 54, 142),
            };
            let want = (SlotAt::Player(player as u8), 8 + (k % 9) as i16 * 18, y + (k / 9) as i16 * 18);
            assert_eq!((m.at, m.x, m.y), want, "第 {i} 个格子");
        }

        assert_eq!(painter.open(), Some((176, 166)), "界面的宽高");
        let mut c = Canvas::default();
        painter.draw(&mut c, MenuPart::Below { mouse: (0, 0), partial: 0.5 });
        painter.draw(&mut c, MenuPart::Above);
        painter.close();
        // 在 427×240 里居中
        let want = ("mcwfurnitures:textures/gui/generic_27.png".to_string(), (125, 37), (0.0, 0.0), (176, 166), (256, 256));
        assert_eq!(c.blits, [want], "一帧里画的贴图");
        assert!(c.texts.is_empty(), "不应画文字：{:?}", c.texts);
    });
}
