//! 场景测试：mcwwindows 能力（openspec 变更 mod-registry，任务 10.2、12.2，
//! 规格 `openspec/specs/mcwwindows/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! "创造模式物品页"在 `crates/client/src/scenario_mcwwindows.rs`；其余场景都在本文件。
//!
//! 约定：
//! - 全局的模组 jar 表和注册表由 [`install`] 在本测试二进制里装一次：先 `modjar::install`（扫 `run/mods/`，
//!   方块标签、战利品表、配方靠它），再 `modtest::install_mods(&[&mcwwindows::MOD])`（建表时合并 jar 的方块标签）。
//!   规则表（`sim::rules`）第一次用时按全局 jar 表建，所以任何测试碰规则之前都先调 [`install`]。
//!   因此不能用会先装测试模组的 `modtest::Game::new`、`modtest::block`、`modtest::stack`；
//!   一局用 [`game`] 照 `Game::with_seed` 的样子直接拼（`Game` 的字段都是公开的），方块状态用 `reg().parse("名字[属性=值,…]")` 取；
//! - 测试世界是 `modtest::Flat`：y < 64 是石头，其余空气；
//! - "玩家朝向"用原版 yaw：0 朝南（+z），90 朝西，180 朝北，-90 朝东（`sim::place::from_yaw`）；
//! - 放方块走 `Edits::place_as`（BlockItem.useOn：点下面那格的顶面），不经过被点方块的右键；
//!   右键走 `Game::right_click`（整套右键流程）；
//! - 锤子留下的标记是全进程的（规格「锤子留下的全局标记」），测试又是并行跑的：用到连体窗 `oak_window` 的测试
//!   都先拿 [`oak_window_lock`]，互相不串；
//! - 期望值一律来自规格。

use modapi::{BlockId, DVec3, Env, IVec3, Slot, Stack, reg};
use modtest::modjar::{self, Jars};
use modtest::sim::hooks::Actor;
use modtest::sim::level::{Event as Ev, Level, View};
use modtest::sim::mob::Mobs;
use modtest::sim::place::{Edits, N, S, UP, Use};
use modtest::sim::player::{GameMode, Keys, Player};
use modtest::{Flat, Game, RulesDir};
use std::sync::{Arc, Mutex, MutexGuard};

// ---------------- 辅助 ----------------

/// 装上模组 jar 表（`run/mods/`）和只有窗户模组的全局注册表，一个进程只装一次；装不上时 panic。
fn install() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    let r = DONE.get_or_init(|| {
        let jar_path = modtest::windows_jar();
        let mut jars = Jars::scan(jar_path.parent().ok_or("窗户 jar 应在 run/mods 目录里")?).map_err(|e| format!("扫 run/mods 失败：{e}"))?;
        jars.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
        if jars.by_mod("mcwwindows").is_none() {
            return Err("run/mods 里没认出窗户模组".to_string());
        }
        modjar::install(jars).map_err(|e| format!("装不上模组 jar 表：{e}"))?;
        modtest::install_mods(&[&mcwwindows::MOD])
    });
    if let Err(e) = r {
        panic!("装不上窗户模组：{e}");
    }
}

/// 建一局（照 `Game::with_seed`，种子 1），事件总线用只有窗户模组的列表建。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    install();
    let rules = RulesDir::new();
    let hooks = Arc::new(modapi::build(&[&mcwwindows::MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let mut lv = Level::new(1);
    lv.set_hooks(hooks.clone());
    lv.clock = 6000;
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(hooks.clone());
    let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let g = Game { world: Flat::default(), lv, mobs, hooks, player, held: None, offhand: None, armor: [const { None }; 4], sneaking: false, life: Default::default(), prey: false, struck: Vec::new(), shot: Vec::new() };
    (g, rules)
}

/// 和 [`game`] 一样，但玩家站到 (0.5,64,-4.5)：不挡着在 z=0 这一排放方块、右键的格子。
fn game_away() -> (Game, RulesDir) {
    let (mut g, r) = game();
    let p = DVec3::new(0.5, 64.0, -4.5);
    g.player.pos = p;
    g.player.old_pos = p;
    (g, r)
}

/// 按 "名字[属性=值,…]" 取方块状态，并检查每个属性确实是这个值（`parse` 遇到没有的属性会原样跳过）。
fn state(spec: &str) -> BlockId {
    install();
    let r = reg();
    let id = r.parse(spec).unwrap_or_else(|| panic!("注册表里查不到方块 {spec}"));
    let (name, rest) = spec.split_once('[').unwrap_or((spec, ""));
    let want = if name.contains(':') { name.to_string() } else { format!("minecraft:{name}") };
    assert_eq!(r.block_ident(id).as_str(), want, "{spec} 应解析成方块 {want}");
    for kv in rest.trim_end_matches(']').split(',').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap();
        assert_eq!(r.get(id, k), Some(v), "{spec} 的属性 {k} 应是 {v}");
    }
    id
}

/// 按名字造一个物品。
fn item(name: &str) -> Stack {
    install();
    Stack::named(name, 1).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

/// 这一格的方块名（带命名空间）。
fn ident(g: &Game, p: IVec3) -> String {
    reg().block_ident(g.world.block(p)).as_str().to_string()
}

/// 这一格的属性 `k`（没有这个属性时是 None）。
fn prop(g: &Game, p: IVec3, k: &str) -> Option<&'static str> {
    reg().get(g.world.block(p), k)
}

fn v(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

/// 像 `Game` 的私有 `edit` 那样开一批改动，做完写回测试世界。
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

/// 玩家朝 `yaw` 把物品 `name` 放进 `at`：点 `at` 正下方那格的顶面，点在新格子的 (dx, dz) 处（BlockItem.useOn）。
/// 放的时候主手拿着这个物品，放完恢复。放不下或没放进 `at` 时失败。
fn place_at(g: &mut Game, name: &str, at: IVec3, yaw: f32, dx: f64, dz: f64) {
    let it = item(name);
    let u = Use { pos: at - IVec3::Y, face: UP, point: DVec3::new(at.x as f64 + dx, at.y as f64, at.z as f64 + dz), inside: false, yaw, pitch: 30.0, shift: g.sneaking };
    let keep = std::mem::replace(&mut g.held, Some(it.clone()));
    let r = edit(g, |e, who| e.place_as(it.id, u, who));
    g.held = keep;
    let (p, _) = r.unwrap_or_else(|| panic!("在 {at} 放 {name} 没放下"));
    assert_eq!(p, at, "{name} 应放进 {at}");
}

/// 同 [`place_at`]，点在新格子的正中。
fn place(g: &mut Game, name: &str, at: IVec3, yaw: f32) {
    place_at(g, name, at, yaw, 0.5, 0.5);
}

/// 清掉到现在为止的事件，再走一次完整的右键：点 `pos` 的 `face` 面，点在 `pos` 加上 `point` 处（格内坐标）。
fn click(g: &mut Game, pos: IVec3, face: usize, point: DVec3) {
    g.lv.events.clear();
    g.right_click(pos, face, pos.as_dvec3() + point);
}

/// `lv.events` 里的声音：(名字, 音量, 音调)。
fn sounds(g: &Game) -> Vec<(String, f32, f32)> {
    g.lv.events.iter().filter_map(|e| if let Ev::Sound { name, volume, pitch, .. } = e { Some((name.clone(), *volume, *pitch)) } else { None }).collect()
}

/// 名字是 `name` 的声音有几条。
fn count_sound(g: &Game, name: &str) -> usize {
    sounds(g).iter().filter(|s| s.0 == name).count()
}

/// 掉出来的东西里物品 `name` 一共几个。
fn dropped(g: &Game, name: &str) -> u32 {
    g.drops().iter().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

/// 玩家站在 (0.5,64,0.5)，朝 +x（原版 yaw 约定：0 朝 +z，-90 朝 +x）。
fn face_east(g: &mut Game) {
    let spawn = DVec3::new(0.5, 64.0, 0.5);
    g.player.pos = spawn;
    g.player.old_pos = spawn;
    g.player.y_rot = -90.0;
}

/// 只按着"前进"。
fn forward() -> Keys {
    Keys { forward: true, ..Default::default() }
}

/// 生存模式玩家站在地上、没有效果，拿 `tool` 挖 `id` 要几刻（照 26.3 `BlockBehaviour.getDestroyProgress`：
/// 每刻进度 = 挖掘速度 / 硬度 / (合适工具 30，否则 100)，进度到 1 挖完；速度和合适工具用 sim 的
/// `rules::mine_speed`、`rules::can_harvest`，它们按合并了 jar 的 `mineable/*` 标签算）。
fn dig_ticks(tool: Slot, id: BlockId) -> u32 {
    let h = reg().block(id).hardness;
    assert!(h >= 0.0, "{} 挖不动（硬度 {h}）", reg().full_name(id));
    if h == 0.0 {
        return 1;
    }
    let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let speed = modtest::sim::rules::mine_speed(tool.clone(), id) * player.dig_factor();
    let modifier = if modtest::sim::rules::can_harvest(tool, id) { 30.0 } else { 100.0 };
    (1.0 / (speed / h / modifier)).ceil() as u32
}

/// 超平坦地形（地面在 y=63）的一列里，在列内 (0,70,0) 放 `state`，算光照，返回 (0,69,0) 的天空光。
/// 天空光不随时刻变（时刻只影响天黑扣多少），"中午"不用另外设。
fn sky_light_under(state: BlockId) -> u16 {
    use world::mesh::Neighborhood;
    use world::terrain_gen::Terrain;
    install();
    let around = Terrain::flat().column(1, 1, 0).expect("超平坦的列");
    let mut c = (*Terrain::flat().column(0, 0, 0).expect("超平坦的列")).clone();
    c.set(0, 70, 0, state);
    let mut n = [0, 1, 2].map(|_| [0, 1, 2].map(|_| around.clone()));
    n[1][1] = Arc::new(c);
    let l = world::light::light_column(&Neighborhood(n));
    l.get(0, 69, 0) >> 4 & 15
}

/// 用到连体窗 `oak_window` 的测试互斥（锤子留下的标记是全进程的）。前一个测试 panic 了也照样拿。
fn oak_window_lock() -> MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

/// 北面（-z 那面）上，格内 x 处的点：平开窗 facing=north 的薄板从 z=7/16 开始。
fn north_face(x: f64) -> DVec3 {
    DVec3::new(x, 0.5, 7.0 / 16.0)
}

const YAW_NORTH: f32 = 180.0;
const YAW_EAST: f32 = -90.0;

// ---------------- 方块和物品 ----------------

// mcwwindows / 方块和物品 / 数量
#[test]
fn 数量() {
    install();
    let r = reg();
    let blocks = r.blocks.iter().filter(|b| b.ident.namespace() == "mcwwindows").count();
    let items = r.items.iter().filter(|i| i.ident.namespace() == "mcwwindows").count();
    assert_eq!(blocks, 346, "命名空间 mcwwindows 的方块应有 346 个");
    assert_eq!(items, 351, "命名空间 mcwwindows 的物品应有 351 个");
}

// ---------------- 平开窗的放置和开关 ----------------

// mcwwindows / 平开窗的放置和开关 / 放下
#[test]
fn 平开窗放下() {
    let (mut g, _r) = game_away();
    place(&mut g, "mcwwindows:oak_window2", v(0, 64, 0), YAW_NORTH);
    assert_eq!(g.world.block(v(0, 64, 0)), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
}

// mcwwindows / 平开窗的放置和开关 / 按点的位置往右开
#[test]
fn 按点的位置往右开() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    click(&mut g, v(0, 64, 0), N, north_face(0.3));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("open_right"));
    let s: Vec<_> = sounds(&g).into_iter().filter(|s| s.0 == "mcwwindows:block.window_open").collect();
    assert_eq!(s.len(), 1, "应发出一条 mcwwindows:block.window_open，实际声音：{:?}", sounds(&g));
    let (_, vol, pitch) = s[0];
    assert_eq!(vol, 0.5, "音量应是 0.5");
    assert!((0.8..0.9).contains(&pitch), "音调应不小于 0.8、小于 0.9，实际 {pitch}");
}

// mcwwindows / 平开窗的放置和开关 / 往左开
#[test]
fn 往左开() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    click(&mut g, v(0, 64, 0), N, north_face(0.7));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("open_left"));
}

// mcwwindows / 平开窗的放置和开关 / 关上
#[test]
fn 关上() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=open_left]"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("closed"));
    assert_eq!(count_sound(&g, "mcwwindows:block.window_close"), 1, "应发出一条 mcwwindows:block.window_close，实际声音：{:?}", sounds(&g));
}

// mcwwindows / 平开窗的放置和开关 / 拿着同种窗户右键是放一个
#[test]
fn 拿着同种窗户右键是放一个() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    g.held = Some(item("mcwwindows:oak_window2"));
    g.player.y_rot = YAW_NORTH;
    // 顶面：薄板 z 在 7/16..9/16，点在正中
    click(&mut g, v(0, 64, 0), UP, DVec3::new(0.5, 1.0, 0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("closed"), "被点的窗应还是 closed");
    assert_eq!(ident(&g, v(0, 65, 0)), "mcwwindows:oak_window2", "(0,65,0) 应放下了一个 oak_window2");
}

// ---------------- 平开窗竖着连动 ----------------

// mcwwindows / 平开窗竖着连动 / 三格一起开
#[test]
fn 三格一起开() {
    let (mut g, _r) = game_away();
    let w = state("mcwwindows:oak_window2[facing=north,windowstate=closed]");
    for y in 64..=66 {
        g.world.set(v(0, y, 0), w);
    }
    click(&mut g, v(0, 65, 0), N, north_face(0.3));
    for y in 64..=66 {
        assert_eq!(prop(&g, v(0, y, 0), "windowstate"), Some("open_right"), "(0,{y},0) 应是 open_right");
    }
    assert_eq!(count_sound(&g, "mcwwindows:block.window_open"), 1, "只应发出一条开窗声音，实际声音：{:?}", sounds(&g));
}

// mcwwindows / 平开窗竖着连动 / 朝向不同就停
#[test]
fn 朝向不同就停() {
    let (mut g, _r) = game_away();
    let w = state("mcwwindows:oak_window2[facing=north,windowstate=closed]");
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=east,windowstate=closed]"));
    g.world.set(v(0, 65, 0), w);
    g.world.set(v(0, 66, 0), w);
    click(&mut g, v(0, 65, 0), N, north_face(0.3));
    assert_eq!(prop(&g, v(0, 65, 0), "windowstate"), Some("open_right"));
    assert_eq!(prop(&g, v(0, 66, 0), "windowstate"), Some("open_right"));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("closed"), "facing=east 的那格应还是 closed");
}

// mcwwindows / 平开窗竖着连动 / 隔一格就停
#[test]
fn 隔一格就停() {
    let (mut g, _r) = game_away();
    let w = state("mcwwindows:oak_window2[facing=north,windowstate=closed]");
    g.world.set(v(0, 64, 0), w);
    g.world.set(v(0, 65, 0), state("stone"));
    g.world.set(v(0, 66, 0), w);
    // 规格没写点在哪：点在 x=0.3 处
    click(&mut g, v(0, 64, 0), N, north_face(0.3));
    let s = prop(&g, v(0, 64, 0), "windowstate");
    assert!(matches!(s, Some("open_left" | "open_right")), "(0,64,0) 应打开了，实际 {s:?}");
    assert_eq!(prop(&g, v(0, 66, 0), "windowstate"), Some("closed"), "(0,66,0) 应还是 closed");
}

// mcwwindows / 平开窗竖着连动 / 水平不连动
#[test]
fn 水平不连动() {
    let (mut g, _r) = game_away();
    let w = state("mcwwindows:oak_window2[facing=north,windowstate=closed]");
    g.world.set(v(0, 64, 0), w);
    g.world.set(v(1, 64, 0), w);
    click(&mut g, v(0, 64, 0), N, north_face(0.3));
    assert_ne!(prop(&g, v(0, 64, 0), "windowstate"), Some("closed"), "被点的那格应打开了（排除根本没反应）");
    assert_eq!(prop(&g, v(1, 64, 0), "windowstate"), Some("closed"), "(1,64,0) 应还是 closed");
}

// mcwwindows / 平开窗竖着连动 / 连动改掉锁
#[test]
fn 连动改掉锁() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=locked]"));
    g.world.set(v(0, 65, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    click(&mut g, v(0, 65, 0), N, north_face(0.3));
    assert_eq!(prop(&g, v(0, 65, 0), "windowstate"), Some("open_right"));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("open_right"), "上了锁的 (0,64,0) 也应被连动改成 open_right");
}

// ---------------- 钥匙上锁 ----------------

// mcwwindows / 钥匙上锁 / 上锁扩散
#[test]
fn 上锁扩散() {
    let (mut g, _r) = game_away();
    let w = state("mcwwindows:oak_window2[facing=north,windowstate=closed]");
    g.world.set(v(0, 64, 0), w);
    g.world.set(v(1, 64, 0), w);
    g.world.set(v(0, 66, 0), w);
    g.world.set(v(0, 65, 0), state("stone"));
    g.held = Some(item("mcwwindows:key"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    for p in [v(0, 64, 0), v(1, 64, 0), v(0, 66, 0)] {
        assert_eq!(prop(&g, p, "windowstate"), Some("locked"), "{p} 应是 locked");
    }
    assert_eq!(count_sound(&g, "minecraft:block.iron_trapdoor.close"), 1, "应发出一条 minecraft:block.iron_trapdoor.close，实际声音：{:?}", sounds(&g));
}

// mcwwindows / 钥匙上锁 / 解锁
#[test]
fn 解锁() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=locked]"));
    g.held = Some(item("mcwwindows:key"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("closed"));
}

// mcwwindows / 钥匙上锁 / 锁着的窗空手打不开
#[test]
fn 锁着的窗空手打不开() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=locked]"));
    click(&mut g, v(0, 64, 0), N, north_face(0.3));
    assert_eq!(prop(&g, v(0, 64, 0), "windowstate"), Some("locked"));
    assert!(sounds(&g).is_empty(), "不应发出声音，实际：{:?}", sounds(&g));
}

// ---------------- 平开窗的外形 ----------------

// mcwwindows / 平开窗的外形 / 开着能穿过
#[test]
fn 开着能穿过() {
    let (mut g, _r) = game();
    g.world.set(IVec3::new(1, 64, 0), state("mcwwindows:oak_window2[facing=east,windowstate=open_left]"));
    face_east(&mut g);
    g.walk(forward(), 40);
    assert!(g.player.pos.x > 2.0, "窗开着，玩家应走过了 x=2，实际 x = {}", g.player.pos.x);
}

// mcwwindows / 平开窗的外形 / 关着穿不过
#[test]
fn 关着穿不过() {
    let (mut g, _r) = game();
    g.world.set(IVec3::new(1, 64, 0), state("mcwwindows:oak_window2[facing=east,windowstate=closed]"));
    face_east(&mut g);
    for t in 0..40 {
        g.walk(forward(), 1);
        assert!(g.player.pos.x <= 1.1375, "第 {t} 刻玩家的 x 应不大于 1.1375（窗的薄板从 x=1.4375 开始，玩家半宽 0.3），实际是 {}", g.player.pos.x);
    }
    // 排除"根本没走"：玩家应往 +x 走到了贴着窗的地方附近
    assert!(g.player.pos.x > 0.6, "玩家应往 +x 走了，实际 x = {}", g.player.pos.x);
}

// mcwwindows / 平开窗的外形 / 被活塞推
#[test]
fn 被活塞推() {
    let (mut g, _r) = game_away();
    // 规格没写窗的朝向和开关：用 facing=north、closed
    g.world.set(v(0, 64, 0), state("piston[facing=east]"));
    g.world.set(v(1, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    // 活塞上面放红石块充能
    let power = state("redstone_block");
    edit(&mut g, |e, _| e.set(v(0, 65, 0), power));
    g.tick(10);
    assert_eq!(prop(&g, v(0, 64, 0), "extended"), Some("true"), "活塞应伸出去了（排除根本没推）");
    assert_ne!(ident(&g, v(1, 64, 0)), "mcwwindows:oak_window2", "(1,64,0) 不应还是 oak_window2");
    assert_ne!(ident(&g, v(2, 64, 0)), "mcwwindows:oak_window2", "(2,64,0) 不应是 oak_window2（窗不该被推过去）");
    assert_eq!(dropped(&g, "mcwwindows:oak_window2"), 1, "应掉出 1 个 oak_window2，实际掉落：{:?}", g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
}

// ---------------- 竖排窗的分段 ----------------

// mcwwindows / 竖排窗的分段 / 叠三格
#[test]
fn 竖排窗叠三格() {
    let (mut g, _r) = game_away();
    for y in 64..=66 {
        place(&mut g, "mcwwindows:oak_pane_window", v(0, y, 0), YAW_NORTH);
    }
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("below"));
    assert_eq!(prop(&g, v(0, 65, 0), "part"), Some("middle"));
    assert_eq!(prop(&g, v(0, 66, 0), "part"), Some("above"));
}

// mcwwindows / 竖排窗的分段 / 拆掉中间
#[test]
fn 竖排窗拆掉中间() {
    let (mut g, _r) = game_away();
    for y in 64..=66 {
        place(&mut g, "mcwwindows:oak_pane_window", v(0, y, 0), YAW_NORTH);
    }
    assert!(g.dig(v(0, 65, 0)), "挖 (0,65,0) 不应被取消");
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("base"));
    assert_eq!(prop(&g, v(0, 66, 0), "part"), Some("base"));
}

// ---------------- 连体窗的分段 ----------------

// mcwwindows / 连体窗的分段 / 一行三格
#[test]
fn 连体窗一行三格() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    for x in 0..3 {
        place(&mut g, "mcwwindows:oak_window", v(x, 64, 0), YAW_NORTH);
    }
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("single_r"));
    assert_eq!(prop(&g, v(1, 64, 0), "part"), Some("single_m"));
    assert_eq!(prop(&g, v(2, 64, 0), "part"), Some("single_l"));
}

// mcwwindows / 连体窗的分段 / 竖着三格
#[test]
fn 连体窗竖着三格() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    for y in 64..=66 {
        place(&mut g, "mcwwindows:oak_window", v(0, y, 0), YAW_NORTH);
    }
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("bottom"));
    assert_eq!(prop(&g, v(0, 65, 0), "part"), Some("middle"));
    assert_eq!(prop(&g, v(0, 66, 0), "part"), Some("top"));
}

// mcwwindows / 连体窗的分段 / 2×2
#[test]
fn 连体窗2x2() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    for p in [v(0, 64, 0), v(1, 64, 0), v(0, 65, 0), v(1, 65, 0)] {
        place(&mut g, "mcwwindows:oak_window", p, YAW_NORTH);
    }
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("bot_r"));
    assert_eq!(prop(&g, v(1, 64, 0), "part"), Some("bot_l"));
    assert_eq!(prop(&g, v(0, 65, 0), "part"), Some("top_r"));
    assert_eq!(prop(&g, v(1, 65, 0), "part"), Some("top_l"));
}

// mcwwindows / 连体窗的分段 / 不看邻居的朝向
#[test]
fn 连体窗不看邻居的朝向() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    // 别的测试可能留下了锤子的全局标记：先在远处朝北放一个同种窗把它清掉（规格「放下同种窗清掉标记」）。
    // 不靠下面那次朝东放下来清：规格「锤子留下的全局标记」写明放下同种连体窗都会清标记，但只有朝北放下时
    // 相邻的同种窗随之重算；标记还在时朝东放下，(0,64,0) 不会重算（见测试「朝东放下同种窗邻居不重算」）
    place(&mut g, "mcwwindows:oak_window", v(20, 64, 0), YAW_NORTH);
    // 规格没写 (0,64,0) 原来的 part：用 base（单独一格时的值）
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    // 玩家朝东放下的是 facing=east
    place(&mut g, "mcwwindows:oak_window", v(1, 64, 0), YAW_EAST);
    assert_eq!(prop(&g, v(1, 64, 0), "facing"), Some("east"), "朝东放下的应是 facing=east");
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("single_r"));
}

// ---------------- 用锤子换连体窗的样式 ----------------

// mcwwindows / 用锤子换连体窗的样式 / 锤子换样式
#[test]
fn 锤子换样式() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    g.held = Some(item("mcwwindows:hammer"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("top"));
}

// mcwwindows / 用锤子换连体窗的样式 / 最后一个回到第一个
#[test]
fn 最后一个回到第一个() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=single_r]"));
    g.held = Some(item("shears"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("base"));
}

// mcwwindows / 用锤子换连体窗的样式 / 空手没反应
#[test]
fn 连体窗空手没反应() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("base"));
}

// ---------------- 锤子留下的全局标记（照 26.3 原样） ----------------

// mcwwindows / 锤子留下的全局标记（照 26.3 原样） / 标记还在时拆邻居
#[test]
fn 标记还在时拆邻居() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=single_r]"));
    g.world.set(v(1, 64, 0), state("mcwwindows:oak_window[facing=north,part=single_l]"));
    // 规格没写 (5,64,0) 那个窗的朝向和样式：用 facing=north、base
    g.world.set(v(5, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    g.held = Some(item("mcwwindows:hammer"));
    click(&mut g, v(5, 64, 0), N, north_face(0.5));
    assert_ne!(prop(&g, v(5, 64, 0), "part"), Some("base"), "锤子应换了 (5,64,0) 的样式（排除根本没换）");
    g.held = None;
    assert!(g.dig(v(1, 64, 0)), "挖 (1,64,0) 不应被取消");
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("single_r"), "标记还在，(0,64,0) 不应因为邻居变化重算");
}

// mcwwindows / 锤子留下的全局标记（照 26.3 原样） / 放下同种窗清掉标记
#[test]
fn 放下同种窗清掉标记() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    g.held = Some(item("mcwwindows:hammer"));
    click(&mut g, v(0, 64, 0), N, north_face(0.5));
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("top"), "锤子应把它换成 top");
    g.held = None;
    place(&mut g, "mcwwindows:oak_window", v(1, 64, 0), YAW_NORTH);
    assert_eq!(prop(&g, v(1, 64, 0), "part"), Some("single_l"));
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("single_r"), "(0,64,0) 应被重算成 single_r");
}

// mcwwindows / 锤子留下的全局标记（照 26.3 原样） / 需求正文，规格没有单列场景：
// 「连体窗的标记在之后放下一个同种连体窗时清掉，放下时朝向北的，相邻的同种窗随之重算」
// ——标记还在时朝东放下同种窗，相邻的同种窗不随之重算；标记照样清掉，之后邻居变化又会重算。
#[test]
fn 朝东放下同种窗邻居不重算() {
    let _l = oak_window_lock();
    let (mut g, _r) = game_away();
    // (0,64,0) 是 facing=north、base；(0,65,0) 是它上面的同种窗（直接写进世界，不触发重算）
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    g.world.set(v(0, 65, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    // 锤子右键远处的同种窗，打上标记
    g.world.set(v(5, 64, 0), state("mcwwindows:oak_window[facing=north,part=base]"));
    g.held = Some(item("mcwwindows:hammer"));
    click(&mut g, v(5, 64, 0), N, north_face(0.5));
    assert_ne!(prop(&g, v(5, 64, 0), "part"), Some("base"), "锤子应换了 (5,64,0) 的样式（排除根本没换）");
    g.held = None;
    // 标记还在时，玩家朝东在 (1,64,0) 放一个 oak_window
    place(&mut g, "mcwwindows:oak_window", v(1, 64, 0), YAW_EAST);
    assert_eq!(prop(&g, v(1, 64, 0), "facing"), Some("east"), "前提：朝东放下的应是 facing=east");
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("base"), "朝东放下时相邻的同种窗不应随之重算");
    // 放下同种连体窗时标记清掉了：挖掉 (0,65,0)，(0,64,0) 按邻居重算（东边 (1,64,0) 是同种窗）
    assert!(g.dig(v(0, 65, 0)), "挖 (0,65,0) 不应被取消");
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("single_r"), "标记已清，(0,64,0) 应因为邻居变化重算成 single_r");
}

// mcwwindows / 锤子留下的全局标记（照 26.3 原样） / 哥特窗的标记不清
#[test]
fn 哥特窗的标记不清() {
    let (mut g, _r) = game_away();
    // 规格没写被锤子点的那个哥特窗的状态：用 facing=south、open=false 的默认样式
    g.world.set(v(10, 64, 0), state("mcwwindows:end_brick_gothic[facing=south,open=false]"));
    g.held = Some(item("mcwwindows:hammer"));
    click(&mut g, v(10, 64, 0), N, DVec3::new(0.5, 0.5, 0.5));
    g.held = None;
    let a = v(5, 64, 0);
    place(&mut g, "mcwwindows:end_brick_gothic", a, YAW_NORTH);
    place(&mut g, "mcwwindows:end_brick_gothic", a + IVec3::Y, YAW_NORTH);
    assert_eq!(prop(&g, a, "part"), Some("base"), "哥特窗的标记不清，A 不应因为上面放了同种窗重算");
}

// ---------------- 百叶窗 ----------------

// mcwwindows / 百叶窗 / 放下
#[test]
fn 百叶窗放下() {
    let (mut g, _r) = game_away();
    place(&mut g, "mcwwindows:oak_blinds", v(0, 64, 0), YAW_NORTH);
    assert_eq!(prop(&g, v(0, 64, 0), "facing"), Some("south"));
    assert_eq!(prop(&g, v(0, 64, 0), "blindsstate"), Some("open"));
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("top"));
}

// mcwwindows / 百叶窗 / 换状态并扩散
#[test]
fn 百叶窗换状态并扩散() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_blinds[facing=south,blindsstate=open]"));
    g.world.set(v(1, 64, 0), state("mcwwindows:oak_blinds[facing=east,blindsstate=raised]"));
    g.world.set(v(0, 65, 0), state("mcwwindows:oak_blinds[facing=south,blindsstate=closed]"));
    click(&mut g, v(0, 64, 0), N, DVec3::new(0.5, 0.5, 0.0));
    for p in [v(0, 64, 0), v(1, 64, 0), v(0, 65, 0)] {
        assert_eq!(prop(&g, p, "blindsstate"), Some("raised"), "{p} 应是 raised");
    }
    assert_eq!(count_sound(&g, "mcwwindows:block.blinds_close"), 1, "应发出一条 mcwwindows:block.blinds_close，实际声音：{:?}", sounds(&g));
}

// mcwwindows / 百叶窗 / 关上也不挡光
#[test]
fn 百叶窗关上也不挡光() {
    assert_eq!(sky_light_under(state("mcwwindows:oak_blinds[blindsstate=closed]")), 15);
}

// ---------------- 护窗板 ----------------

// mcwwindows / 护窗板 / 放下
#[test]
fn 护窗板放下() {
    let (mut g, _r) = game_away();
    place_at(&mut g, "mcwwindows:oak_shutter", v(0, 64, 0), YAW_NORTH, 0.7, 0.5);
    assert_eq!(prop(&g, v(0, 64, 0), "facing"), Some("east"));
    assert_eq!(prop(&g, v(0, 64, 0), "open"), Some("false"));
    assert_eq!(prop(&g, v(0, 64, 0), "hinge"), Some("right"));
}

// mcwwindows / 护窗板 / 往下能隔一格
#[test]
fn 护窗板往下能隔一格() {
    let (mut g, _r) = game_away();
    let s = state("mcwwindows:oak_shutter[facing=east,open=false]");
    g.world.set(v(0, 64, 0), s);
    g.world.set(v(0, 66, 0), s);
    click(&mut g, v(0, 66, 0), N, DVec3::new(0.5, 0.5, 0.0));
    assert_eq!(prop(&g, v(0, 66, 0), "open"), Some("true"));
    assert_eq!(prop(&g, v(0, 64, 0), "open"), Some("true"));
}

// mcwwindows / 护窗板 / 往上不能隔一格
#[test]
fn 护窗板往上不能隔一格() {
    let (mut g, _r) = game_away();
    let s = state("mcwwindows:oak_shutter[facing=east,open=false]");
    g.world.set(v(0, 64, 0), s);
    g.world.set(v(0, 66, 0), s);
    click(&mut g, v(0, 64, 0), N, DVec3::new(0.5, 0.5, 0.0));
    assert_eq!(prop(&g, v(0, 64, 0), "open"), Some("true"));
    assert_eq!(prop(&g, v(0, 66, 0), "open"), Some("false"));
}

// ---------------- 窗帘 ----------------

// mcwwindows / 窗帘 / 往后换
#[test]
fn 窗帘往后换() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:red_curtain[tied=none]"));
    click(&mut g, v(0, 64, 0), N, DVec3::new(0.5, 0.5, 0.0));
    assert_eq!(prop(&g, v(0, 64, 0), "tied"), Some("left"));
}

// mcwwindows / 窗帘 / 下蹲往前换
#[test]
fn 窗帘下蹲往前换() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:red_curtain[tied=none]"));
    g.sneak(true);
    click(&mut g, v(0, 64, 0), N, DVec3::new(0.5, 0.5, 0.0));
    assert_eq!(prop(&g, v(0, 64, 0), "tied"), Some("base_half_wave"));
}

// mcwwindows / 窗帘 / 能穿过
#[test]
fn 窗帘能穿过() {
    let (mut g, _r) = game();
    g.world.set(v(1, 64, 0), state("mcwwindows:red_curtain"));
    face_east(&mut g);
    g.walk(forward(), 40);
    assert!(g.player.pos.x > 2.0, "窗帘没有碰撞，玩家应走过了 x=2，实际 x = {}", g.player.pos.x);
}

// ---------------- 女儿墙 ----------------

// mcwwindows / 女儿墙 / 放上花盆
#[test]
fn 女儿墙放上花盆() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_log_parapet[part=empty]"));
    place(&mut g, "flower_pot", v(0, 65, 0), YAW_NORTH);
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("flower"));
}

// mcwwindows / 女儿墙 / 拿走花盆
#[test]
fn 女儿墙拿走花盆() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_log_parapet[part=empty]"));
    place(&mut g, "flower_pot", v(0, 65, 0), YAW_NORTH);
    assert!(g.dig(v(0, 65, 0)), "挖花盆不应被取消");
    assert_eq!(ident(&g, v(0, 65, 0)), "minecraft:air", "花盆应被挖掉了");
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("empty"));
}

// ---------------- 哥特窗 ----------------

// mcwwindows / 哥特窗 / 斜对角也连动
#[test]
fn 哥特窗斜对角也连动() {
    let (mut g, _r) = game_away();
    let s = state("mcwwindows:end_brick_gothic[facing=south,open=false]");
    g.world.set(v(0, 64, 0), s);
    g.world.set(v(1, 65, 0), s);
    click(&mut g, v(0, 64, 0), S, DVec3::new(0.5, 0.5, 1.0));
    assert_eq!(prop(&g, v(0, 64, 0), "open"), Some("true"));
    assert_eq!(prop(&g, v(1, 65, 0), "open"), Some("true"));
    assert_eq!(count_sound(&g, "mcwwindows:block.bars_open"), 1, "应发出一条 mcwwindows:block.bars_open，实际声音：{:?}", sounds(&g));
}

// mcwwindows / 哥特窗 / 没有深度上限
#[test]
fn 哥特窗没有深度上限() {
    let (mut g, _r) = game_away();
    let s = state("mcwwindows:end_brick_gothic[facing=south,open=false]");
    for x in 0..200 {
        g.world.set(v(x, 64, 0), s);
    }
    click(&mut g, v(0, 64, 0), S, DVec3::new(0.5, 0.5, 1.0));
    let shut: Vec<i32> = (0..200).filter(|&x| prop(&g, v(x, 64, 0), "open") != Some("true")).collect();
    assert!(shut.is_empty(), "200 格应全部 open=true，没开的 x：{shut:?}");
}

// ---------------- 马赛克玻璃和单向玻璃 ----------------

// mcwwindows / 马赛克玻璃和单向玻璃 / 马赛克玻璃叠三格
#[test]
fn 马赛克玻璃叠三格() {
    let (mut g, _r) = game_away();
    for y in 64..=66 {
        place(&mut g, "mcwwindows:white_mosaic_glass", v(0, y, 0), YAW_NORTH);
    }
    assert_eq!(prop(&g, v(0, 64, 0), "part"), Some("bottom"));
    assert_eq!(prop(&g, v(0, 65, 0), "part"), Some("middle"));
    assert_eq!(prop(&g, v(0, 66, 0), "part"), Some("top"));
}

// mcwwindows / 马赛克玻璃和单向玻璃 / 单向玻璃挡光 1 级
#[test]
fn 单向玻璃挡光1级() {
    assert_eq!(sky_light_under(state("mcwwindows:one_way_glass")), 14);
}

// ---------------- 和原版方块连接 ----------------

// mcwwindows / 和原版方块连接 / 玻璃板连上窗户
#[test]
fn 玻璃板连上窗户() {
    let (mut g, _r) = game_away();
    // 规格没写窗的朝向和开关：用 facing=north、closed
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    place(&mut g, "glass_pane", v(1, 64, 0), YAW_NORTH);
    assert_eq!(prop(&g, v(1, 64, 0), "west"), Some("true"));
}

// mcwwindows / 和原版方块连接 / 墙连上窗户
#[test]
fn 墙连上窗户() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    place(&mut g, "cobblestone_wall", v(1, 64, 0), YAW_NORTH);
    let w = prop(&g, v(1, 64, 0), "west");
    assert!(w.is_some(), "(1,64,0) 应是有 west 属性的墙，实际是 {}", ident(&g, v(1, 64, 0)));
    assert_ne!(w, Some("none"), "墙的 west 不应是 none");
}

// ---------------- 挖掘和掉落 ----------------

// mcwwindows / 挖掘和掉落 / 斧子比空手快
#[test]
fn 斧子比空手快() {
    let w = state("mcwwindows:oak_window2");
    let (hand, axe) = (dig_ticks(None, w), dig_ticks(Some(item("iron_axe")), w));
    assert!(axe < hand, "拿铁斧挖完用的刻数应比空手少：铁斧 {axe}，空手 {hand}");
}

// mcwwindows / 挖掘和掉落 / 镐子也算合适工具
#[test]
fn 镐子也算合适工具() {
    let w = state("mcwwindows:oak_window2");
    let (hand, pick) = (dig_ticks(None, w), dig_ticks(Some(item("iron_pickaxe")), w));
    assert!(pick < hand, "拿铁镐挖完用的刻数应比空手少：铁镐 {pick}，空手 {hand}");
}

// mcwwindows / 挖掘和掉落 / 空手挖马赛克玻璃掉自身
#[test]
fn 空手挖马赛克玻璃掉自身() {
    let (mut g, _r) = game_away();
    g.world.set(v(0, 64, 0), state("mcwwindows:white_mosaic_glass"));
    assert!(g.dig(v(0, 64, 0)), "挖掉马赛克玻璃不应被取消");
    assert_eq!(dropped(&g, "mcwwindows:white_mosaic_glass"), 1, "应掉出 1 个 white_mosaic_glass，实际掉落：{:?}", g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
}

// mcwwindows / 挖掘和掉落 / 炸掉也掉
#[test]
fn 炸掉也掉() {
    let (mut g, _r) = game_away();
    // 规格没写窗的朝向和开关：用 facing=north、closed。TNT 放在它南边两格，再在 TNT 南边放红石块点燃
    g.world.set(v(0, 64, 0), state("mcwwindows:oak_window2[facing=north,windowstate=closed]"));
    g.world.set(v(0, 64, 2), state("tnt"));
    let power = state("redstone_block");
    edit(&mut g, |e, _| e.set(v(0, 64, 3), power));
    assert_eq!(g.lv.tnt.len(), 1, "TNT 应被点着了");
    g.tick(100);
    assert!(g.lv.tnt.is_empty(), "TNT 应已经炸了");
    assert_ne!(ident(&g, v(0, 64, 0)), "mcwwindows:oak_window2", "(0,64,0) 的窗应被炸掉了");
    assert_eq!(dropped(&g, "mcwwindows:oak_window2"), 1, "应掉出 1 个 oak_window2，实际掉落：{:?}", g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
}

// ---------------- 不能当燃料（照 26.3 原样） ----------------

// mcwwindows / 不能当燃料（照 26.3 原样） / 放进熔炉燃料格
#[test]
fn 放进熔炉燃料格() {
    let (mut g, _r) = game_away();
    let furnace = state("furnace");
    let (p, control) = (v(3, 64, 3), v(6, 64, 3));
    let (ore, window, coal) = (item("iron_ore"), item("mcwwindows:oak_window2"), item("coal"));
    edit(&mut g, |e, _| {
        e.set(p, furnace);
        e.set(control, furnace);
        e.entity(p).items[0] = Some(ore.clone());
        e.entity(p).items[1] = Some(window);
        // 对照：同样放铁矿石、燃料换成煤的熔炉应点着（排除熔炉根本没在走）
        e.entity(control).items[0] = Some(ore);
        e.entity(control).items[1] = Some(coal);
    });
    g.tick(200);
    assert_eq!(prop(&g, control, "lit"), Some("true"), "对照：烧煤的熔炉应点着了");
    assert_eq!(prop(&g, p, "lit"), Some("false"), "放窗户当燃料的熔炉不应点着");
    let fuel = g.lv.entities[&p].items[1].clone();
    assert_eq!(fuel.map(|s| (s.name(), s.count)), Some(("mcwwindows:oak_window2", 1)), "燃料格应还是 1 个 oak_window2");
}
