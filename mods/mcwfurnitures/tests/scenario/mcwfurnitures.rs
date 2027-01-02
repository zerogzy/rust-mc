//! 场景测试：mcwfurnitures 能力（openspec 变更 mod-item-blockentity，任务 5.3，
//! 规格 `openspec/specs/mcwfurnitures/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景；测试名就是场景标题。
//!
//! 覆盖 21 个场景。其余 4 个在 client 层（`crates/client/src/scenario_mcwfurnitures.rs`）：
//! 「模组列表里有它」（默认的模组列表在 client 启动时装）、「创造模式物品页」（物品页在 client 的界面里）、
//! 「空手右键打开」（3 排 9 列、标题键要看 client 的界面）、「里面的东西随存档」（存档在 client）。
//!
//! 约定：
//! - 全局的模组 jar 表和注册表由 [`install`] 在本测试二进制里装一次：`run/mods/` 里有家具 jar 时先 `modjar::install`
//!   （战利品表、标签靠它），再 `modtest::install_mods(&[&mcwfurnitures::MOD])`。规格里要读 jar 的场景
//!   （「资源从 jar 读」，和要按 jar 里的战利品表掉东西的三个挖掘场景）先调 [`need_jar`]：找不到 jar 直接 panic，不空跑；
//!   其余场景不依赖 jar。因此不能用会先装测试模组的 `modtest::Game::new`、`modtest::block`、`modtest::stack`；
//!   一局用 [`game`] 照 `Game::with_seed` 的样子直接拼（`Game` 的字段都是公开的）；
//! - 测试世界是 `modtest::Flat`：y < 64 是石头，其余空气；玩家站在 (0.5,64,-4.5)，不挡 z ≥ -1 的格子；
//! - "玩家朝向"用原版 yaw：0 朝南（+z），90 朝西，180 朝北，-90 朝东；
//! - 放方块走 `Edits::place_as`（BlockItem.useOn：点下面那格的顶面，点在新格子的 (dx, dz) 处）；
//!   右键走 [`right_click`]（照 `modtest::Game::right_click` 的整套右键流程，多返回方块对主手的反应 `Did`）；
//!   "打开界面"是方块反应 `Did::Open(Menu::Chest(这一格, None))`，打开、关上界面时像 client 那样各调一次 `Edits::view`；
//! - 期望值一律来自规格。

use assets::Jar;
use assets::resource::{self, MISSING};
use modapi::{BlockId, DVec3, Env, IVec3, Slot, Stack, reg};
use modtest::modjar::{self, Jars};
use modtest::sim::hooks::Actor;
use modtest::sim::level::{Event as Ev, Level, View};
use modtest::sim::mob::Mobs;
use modtest::sim::place::{Edits, N, UP, Use};
use modtest::sim::player::{GameMode, Player};
use modtest::sim::uses::{Did, Hand, Menu};
use modtest::{Flat, Game, RulesDir};
use std::path::PathBuf;
use std::sync::Arc;

// ---------------- 辅助 ----------------

/// 家具 jar 的文件名（mod-resources「不随程序分发」）。
const JAR: &str = "mcw-furniture-3.4.2-mc26.3neoforge.jar";

/// 本机的 `run/mods/` 目录。
fn mods_dir() -> PathBuf {
    // 本 crate 在 mods/mcwfurnitures
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    root.join("run").join("mods")
}

/// 要读 jar 的场景先调：家具 jar 不在 `run/mods/` 里时 panic（不空跑）。之后照常 [`install`]。
fn need_jar() {
    let dir = mods_dir();
    if !dir.join(JAR).is_file() {
        panic!("缺家具模组的 jar：把 {JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display());
    }
    install();
    assert!(modjar::get().by_mod("mcwfurnitures").is_some(), "装上的模组 jar 表里应认出家具模组");
}

/// 装上模组 jar 表（`run/mods/` 里有家具 jar 时）和只有家具模组的全局注册表，一个进程只装一次；装不上时 panic。
fn install() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    let r = DONE.get_or_init(|| {
        let dir = mods_dir();
        if dir.join(JAR).is_file() {
            let mut jars = Jars::scan(&dir).map_err(|e| format!("扫 run/mods 失败：{e}"))?;
            jars.check(&["mcwfurnitures"], &[("mcwfurnitures", "3.4.2")]);
            if jars.by_mod("mcwfurnitures").is_none() {
                return Err("run/mods 里没认出家具模组".to_string());
            }
            modjar::install(jars).map_err(|e| format!("装不上模组 jar 表：{e}"))?;
        }
        modtest::install_mods(&[&mcwfurnitures::MOD])
    });
    if let Err(e) = r {
        panic!("装不上家具模组：{e}");
    }
}

/// 建一局（照 `Game::with_seed`，种子 1），事件总线用只有家具模组的列表建；玩家站在 (0.5,64,-4.5)，生存模式。
/// 规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    install();
    let rules = RulesDir::new();
    let hooks = Arc::new(modapi::build(&[&mcwfurnitures::MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let mut lv = Level::new(1);
    lv.set_hooks(hooks.clone());
    lv.clock = 6000;
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(hooks.clone());
    let player = Player::new(DVec3::new(0.5, 64.0, -4.5), GameMode::Survival);
    let g = Game { world: Flat::default(), lv, mobs, hooks, player, held: None, offhand: None, armor: [const { None }; 4], sneaking: false, life: Default::default(), prey: false, struck: Vec::new(), shot: Vec::new() };
    (g, rules)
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

/// 按名字造 `n` 个物品。
fn item(name: &str, n: u8) -> Stack {
    install();
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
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

const P0: IVec3 = IVec3::new(0, 64, 0);
const YAW_SOUTH: f32 = 0.0;
const YAW_WEST: f32 = 90.0;
const YAW_NORTH: f32 = 180.0;
const YAW_EAST: f32 = -90.0;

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
    let it = item(name, 1);
    let u = Use { pos: at - IVec3::Y, face: UP, point: DVec3::new(at.x as f64 + dx, at.y as f64, at.z as f64 + dz), inside: false, yaw, pitch: 30.0, shift: g.sneaking };
    let keep = std::mem::replace(&mut g.held, Some(it.clone()));
    let r = edit(g, |e, who| e.place_as(it.id, u, who));
    g.held = keep;
    let (p, _) = r.unwrap_or_else(|| panic!("在 {at} 放 {name} 没放下"));
    assert_eq!(p, at, "{name} 应放进 {at}");
    assert_eq!(ident(g, at), name, "{at} 应是 {name}");
}

/// 同 [`place_at`]，点在新格子的正中。
fn place(g: &mut Game, name: &str, at: IVec3, yaw: f32) {
    place_at(g, name, at, yaw, 0.5, 0.5);
}

fn hand<'a>(held: &'a mut Slot, eye: DVec3, main: bool, shift: bool) -> Hand<'a> {
    Hand {
        held,
        creative: false,
        hungry: true,
        ate: None,
        eye,
        give: Vec::new(),
        hotbar: main.then_some([const { None }; 9]),
        seated: false,
        meal: None,
        bag: None,
        shift,
        say: None,
        hurt: (modtest::sim::vitals::Cause::InFire, 0.0),
        sel: usize::MAX,
        effects: Vec::new(),
    }
}

/// 清掉到现在为止的事件，再走一次完整的右键（照 `modtest::Game::right_click`：右键方块事件 → 方块的反应 →
/// 物品自己的使用 → BlockItem.useOn 放方块；主手、副手各一遍），点 `pos` 的 `face` 面，点在 `pos` 加上 `point` 处。
/// 返回方块对主手的反应（主手那一遍方块没反应时是 `Did::Pass`）。
fn right_click(g: &mut Game, pos: IVec3, face: usize, point: DVec3) -> Did {
    use modtest::sim::hooks::UseItemOn;
    g.lv.events.clear();
    let st = g.world.block(pos);
    let fired = {
        let who = Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
        let mut ev = UseItemOn { pos, state: st, face: modtest::sim::place::vec(face), point: pos.as_dvec3() + point, inside: false, actor: &who, cancel: false };
        let cmds = g.lv.fire::<UseItemOn>(&g.world, &mut ev);
        (ev.cancel, cmds)
    };
    if fired.0 {
        g.apply(fired.1);
        return Did::Pass;
    }
    let shift = g.sneaking;
    let u = Use { pos, face, point: pos.as_dvec3() + point, inside: false, yaw: g.player.y_rot, pitch: g.player.x_rot, shift };
    let skip = shift && (g.held.is_some() || g.offhand.is_some());
    let eye = g.player.pos + DVec3::new(0.0, 1.62, 0.0);
    let mut main_did = Did::Pass;
    for off in [false, true] {
        let mut held = if off { g.offhand.clone() } else { g.held.clone() };
        let (done, did) = edit(g, |e, who| {
            let mut h = hand(&mut held, eye, !off, shift);
            if !skip && (!off || h.held.is_some()) {
                let did = e.use_block(&u, &mut h);
                if did != Did::Pass {
                    return (true, did);
                }
            }
            let Some(s) = h.held.clone() else { return (false, Did::Pass) };
            if e.use_item_on(&u, &mut h) != Did::Pass {
                return (true, Did::Pass);
            }
            if reg().as_block(s.id).is_some() {
                if e.place_as(s.id, u, who).is_some() {
                    h.spend();
                }
                return (true, Did::Pass);
            }
            (false, Did::Pass)
        });
        if off {
            g.offhand = held
        } else {
            g.held = held;
            main_did = did;
        }
        if done {
            break;
        }
    }
    g.apply(fired.1);
    main_did
}

/// 打开（`open` 为真）或关上 `p` 这一格的容器界面（`Edits::view`，client 打开、关上界面时调的同一个函数）。
fn view(g: &mut Game, p: IVec3, open: bool) {
    edit(g, |e, _| e.view(&Menu::Chest(p, None), open));
}

/// 北面（-z 那面）的正中。柜台四个朝向的形状在 z 上至少占 1/16..15/16，点在 z = 0 的面上。
fn north_face() -> DVec3 {
    DVec3::new(0.5, 0.5, 0.0)
}

/// `lv.events` 里的声音：(名字, 位置, 音量, 音高)。
fn sounds(g: &Game) -> Vec<(String, DVec3, f32, f32)> {
    g.lv.events.iter().filter_map(|e| if let Ev::Sound { name, pos, volume, pitch } = e { Some((name.clone(), *pos, *volume, *pitch)) } else { None }).collect()
}

/// `pos` 在不在格子 `p` 的范围 [p, p+1] 里。
fn inside(pos: DVec3, p: IVec3) -> bool {
    let (lo, hi) = (p.as_dvec3(), p.as_dvec3() + DVec3::ONE);
    pos.x >= lo.x && pos.x <= hi.x && pos.y >= lo.y && pos.y <= hi.y && pos.z >= lo.z && pos.z <= hi.z
}

/// 掉出来的东西：(物品名, 数量)，按名字排好。
fn drops(g: &Game) -> Vec<(String, u8)> {
    let mut d: Vec<(String, u8)> = g.drops().iter().map(|s| (s.name().to_string(), s.count)).collect();
    d.sort();
    d
}

/// 物品 `name` 的名字（和 `Stack::name` 一样的写法）。
fn iname(name: &str) -> String {
    item(name, 1).name().to_string()
}

/// 单位是 1/16 格的形状：每个盒子 ×16。
fn sixteenths(boxes: &[[f32; 6]]) -> Vec<[f32; 6]> {
    boxes.iter().map(|b| b.map(|x| x * 16.0)).collect()
}

/// 规格里的 24 种木头（`stripped_` 的放在后面）。
const WOODS: [&str; 12] = ["acacia", "birch", "cherry", "crimson", "dark_oak", "jungle", "mangrove", "oak", "pale_oak", "poplar", "spruce", "warped"];
const SUFFIXES: [&str; 4] = ["_counter", "_drawer_counter", "_double_drawer_counter", "_cupboard_counter"];

/// 规格拼出来的 96 个名字。
fn all_names() -> Vec<String> {
    let woods: Vec<String> = WOODS.iter().map(|w| w.to_string()).chain(WOODS.iter().map(|w| format!("stripped_{w}"))).collect();
    woods.iter().flat_map(|w| SUFFIXES.iter().map(move |s| format!("mcwfurnitures:{w}{s}"))).collect()
}

// ---------------- 模组和柜台方块注册 ----------------

// mcwfurnitures / 模组和柜台方块注册 / 96 个方块和方块物品都查得到
#[test]
fn 九十六个方块和方块物品都查得到() {
    install();
    let r = reg();
    let names = all_names();
    assert_eq!(names.len(), 96, "前提：拼出 96 个名字");
    for n in ["mcwfurnitures:oak_counter", "mcwfurnitures:stripped_pale_oak_double_drawer_counter", "mcwfurnitures:warped_cupboard_counter"] {
        assert!(names.iter().any(|x| x == n), "前提：拼出来的名字里有 {n}");
    }
    for n in &names {
        let b = r.default_of(n).unwrap_or_else(|| panic!("查不到方块 {n}"));
        assert_eq!(r.block_ident(b).as_str(), n, "按 {n} 查到的方块名");
        let it = r.item(n).unwrap_or_else(|| panic!("查不到物品 {n}"));
        let placed = r.as_block(it).unwrap_or_else(|| panic!("物品 {n} 放下去应是方块"));
        assert_eq!(placed.ident.as_str(), n, "物品 {n} 放下去应是方块 {n}");
    }
    // 需求正文：注册 96 个柜台方块和同名的方块物品
    let blocks = r.blocks.iter().filter(|b| b.ident.namespace() == "mcwfurnitures").count();
    let items = r.items.iter().filter(|i| i.ident.namespace() == "mcwfurnitures").count();
    assert_eq!(blocks, 96, "命名空间 mcwfurnitures 的方块应有 96 个");
    assert_eq!(items, 96, "命名空间 mcwfurnitures 的物品应有 96 个");
}

// mcwfurnitures / 模组和柜台方块注册 / 硬度和爆炸抗性
#[test]
fn 硬度和爆炸抗性() {
    for n in ["mcwfurnitures:oak_counter", "mcwfurnitures:crimson_cupboard_counter"] {
        // 先取状态（会先装注册表），再碰 reg()
        let id = state(n);
        let b = reg().block(id);
        assert_eq!(b.hardness, 2.0, "{n} 的硬度");
        assert_eq!(b.resistance, 2.3, "{n} 的爆炸抗性");
    }
}

// mcwfurnitures / 模组和柜台方块注册 / 资源从 jar 读
#[test]
fn 资源从jar读() {
    need_jar();
    let jars = modjar::get();
    let r = reg();
    let vanilla = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar）：模组模型的父模型、原版贴图在里面");
    let jar = Jar::open(&vanilla).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(jars);
    let fur = jars.by_mod("mcwfurnitures").expect("家具 jar");
    let rules = modtest::sim::rules::build(jars);
    let mut bad: Vec<String> = Vec::new();
    for n in all_names() {
        let path = n.trim_start_matches("mcwfurnitures:");
        let b = r.block(state(&n));
        // 方块状态文件
        if fur.read(&format!("assets/mcwfurnitures/blockstates/{path}.json")).is_none() {
            bad.push(format!("{n}：jar 里读不到方块状态文件"));
        }
        // 每个状态选中的模型都读到了，模型里的贴图都读到了（烘出来有面、没有缺失贴图）
        for s in b.base..b.base + b.count {
            let models = resource::state_models(&jar, s);
            if models.is_empty() {
                bad.push(format!("{}：没有选中任何模型", r.full_name(s)));
            }
            for m in models {
                let faces = resource::bake_model(&jar, &m.model, m.x, m.y, m.uvlock);
                if faces.is_empty() {
                    bad.push(format!("{}：模型 {} 烘出来没有面（没读到）", r.full_name(s), m.model));
                }
                let missing = faces.iter().filter(|f| f.texture == MISSING).count();
                if missing > 0 {
                    bad.push(format!("{}：模型 {} 有 {missing} 个面是缺失贴图", r.full_name(s), m.model));
                }
            }
        }
        // 战利品表：读到了，空手挖掉掉 1 个自己
        if fur.read(&format!("data/mcwfurnitures/loot_table/blocks/{path}.json")).is_none() {
            bad.push(format!("{n}：jar 里读不到战利品表 data/mcwfurnitures/loot_table/blocks/{path}.json"));
        }
        let above = |_: i32| world::AIR;
        let mut random = || 0.5;
        let d = rules.drops(modtest::sim::rules::Loot { block: b.base, tool: None, above: &above, random: &mut random });
        if d.len() != 1 || d[0].id != r.item(&n).unwrap() || d[0].count != 1 {
            bad.push(format!("{n}：按战利品表空手挖掉应掉 1 个自己，实际 {:?}", d.iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>()));
        }
    }
    assert!(bad.is_empty(), "有 {} 处资源没读到：\n{}", bad.len(), bad.join("\n"));

    // 英文名字和 jar 里 en_us.json 相同
    let raw = fur.read("assets/mcwfurnitures/lang/en_us.json").expect("jar 里应有 assets/mcwfurnitures/lang/en_us.json");
    let j: serde_json::Value = serde_json::from_slice(modjar::strip_bom(&raw)).expect("en_us.json 应是 JSON");
    let want = j["item.mcwfurnitures.oak_counter"].as_str().expect("jar 的 en_us.json 里应有 item.mcwfurnitures.oak_counter");
    let lang = resource::lang(&jar, "en_us");
    assert_eq!(lang.get("item.mcwfurnitures.oak_counter").map(String::as_str), Some(want), "游戏读到的 oak_counter 英文名字");
}

// ---------------- 朝向和形状 ----------------

// mcwfurnitures / 朝向和形状 / 放置时朝向跟着玩家
#[test]
fn 放置时朝向跟着玩家() {
    let (mut g, _r) = game();
    place(&mut g, "mcwfurnitures:oak_counter", v(0, 64, 0), YAW_NORTH);
    place(&mut g, "mcwfurnitures:oak_drawer_counter", v(2, 64, 0), YAW_EAST);
    assert_eq!(prop(&g, v(0, 64, 0), "facing"), Some("north"), "面朝北放下的 oak_counter");
    assert_eq!(prop(&g, v(2, 64, 0), "facing"), Some("east"), "面朝东放下的 oak_drawer_counter");
}

// mcwfurnitures / 朝向和形状 / 四个朝向的形状
#[test]
fn 四个朝向的形状() {
    let want = [
        ("north", [0.0, 0.0, 0.0, 16.0, 16.0, 15.0]),
        ("east", [1.0, 0.0, 0.0, 16.0, 16.0, 16.0]),
        ("south", [0.0, 0.0, 1.0, 16.0, 16.0, 16.0]),
        ("west", [0.0, 0.0, 0.0, 15.0, 16.0, 16.0]),
    ];
    for (f, b) in want {
        let id = state(&format!("mcwfurnitures:oak_counter[facing={f}]"));
        assert_eq!(sixteenths(reg().outline(id)), vec![b], "facing={f} 的轮廓形状（1/16 格）");
        assert_eq!(sixteenths(reg().collision(id)), sixteenths(reg().outline(id)), "facing={f} 的碰撞形状应和轮廓形状相同");
    }
}

// mcwfurnitures / 朝向和形状 / 四种后缀形状一样
#[test]
fn 四种后缀形状一样() {
    for n in ["oak_drawer_counter", "oak_double_drawer_counter", "oak_cupboard_counter"] {
        let id = state(&format!("mcwfurnitures:{n}[facing=south]"));
        assert_eq!(sixteenths(reg().outline(id)), vec![[0.0, 0.0, 1.0, 16.0, 16.0, 16.0]], "{n} 在 facing=south 时的轮廓形状（1/16 格）");
    }
}

// ---------------- 橱柜柜台的合页 ----------------

// mcwfurnitures / 橱柜柜台的合页 / 面朝北点在东半边
#[test]
fn 面朝北点在东半边() {
    let (mut g, _r) = game();
    place_at(&mut g, "mcwfurnitures:oak_cupboard_counter", P0, YAW_NORTH, 0.75, 0.5);
    assert_eq!(prop(&g, P0, "hinge"), Some("right"));
    assert_eq!(prop(&g, P0, "facing"), Some("north"));
}

// mcwfurnitures / 橱柜柜台的合页 / 面朝北点在西半边
#[test]
fn 面朝北点在西半边() {
    let (mut g, _r) = game();
    place_at(&mut g, "mcwfurnitures:oak_cupboard_counter", P0, YAW_NORTH, 0.25, 0.5);
    assert_eq!(prop(&g, P0, "hinge"), Some("left"));
}

// mcwfurnitures / 橱柜柜台的合页 / 另外三个朝向
//
// 规格只给了一个方向上的坐标，另一个取格子正中 0.5。
#[test]
fn 另外三个朝向() {
    let (mut g, _r) = game();
    let cases = [("南", v(0, 64, 0), YAW_SOUTH, 0.25, 0.5, "south"), ("西", v(2, 64, 0), YAW_WEST, 0.5, 0.25, "west"), ("东", v(4, 64, 0), YAW_EAST, 0.5, 0.75, "east")];
    for (what, at, yaw, dx, dz, facing) in cases {
        place_at(&mut g, "mcwfurnitures:oak_cupboard_counter", at, yaw, dx, dz);
        assert_eq!(prop(&g, at, "facing"), Some(facing), "前提：面朝{what}放下的 facing");
        assert_eq!(prop(&g, at, "hinge"), Some("right"), "面朝{what}、点在 dx={dx} dz={dz} 处放下的 hinge");
    }
}

// mcwfurnitures / 橱柜柜台的合页 / 正好在中线上
#[test]
fn 正好在中线上() {
    let (mut g, _r) = game();
    place_at(&mut g, "mcwfurnitures:oak_cupboard_counter", P0, YAW_NORTH, 0.5, 0.5);
    assert_eq!(prop(&g, P0, "hinge"), Some("left"));
}

// mcwfurnitures / 橱柜柜台的合页 / 抽屉柜台没有合页属性
#[test]
fn 抽屉柜台没有合页属性() {
    // 先取状态（会先装注册表），再碰 reg()
    let id = state("mcwfurnitures:oak_drawer_counter");
    let b = reg().block(id);
    let names: Vec<&str> = b.props.iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["facing"], "oak_drawer_counter 应只有 facing 一个属性");
}

// ---------------- 带储物的柜台右键打开 27 格 ----------------

// mcwfurnitures / 带储物的柜台右键打开 27 格 / 拿着别的物品右键也是打开
#[test]
fn 拿着别的物品右键也是打开() {
    let (mut g, _r) = game();
    place(&mut g, "mcwfurnitures:oak_cupboard_counter", P0, YAW_NORTH);
    g.held = Some(item("minecraft:cobblestone", 10));
    let did = right_click(&mut g, P0, N, north_face());
    assert_eq!(did, Did::Open(Menu::Chest(P0, None)), "拿着圆石右键侧面应打开 oak_cupboard_counter 的容器界面");
    assert_eq!(ident(&g, v(0, 64, -1)), "minecraft:air", "被点的那一面旁边不应放下圆石");
    assert_eq!(g.held.map(|s| (s.name(), s.count)), Some((item("minecraft:cobblestone", 1).name(), 10)), "手里的圆石数量不变");
}

// mcwfurnitures / 带储物的柜台右键打开 27 格 / 拿着同一种柜台右键是放置
#[test]
fn 拿着同一种柜台右键是放置() {
    let (mut g, _r) = game();
    place(&mut g, "mcwfurnitures:oak_drawer_counter", P0, YAW_NORTH);
    assert_eq!(g.player.mode, GameMode::Survival, "前提：生存模式");
    g.held = Some(item("mcwfurnitures:oak_drawer_counter", 1));
    g.player.y_rot = YAW_SOUTH;
    let did = right_click(&mut g, P0, N, north_face());
    assert!(!matches!(did, Did::Open(_)), "拿着同一种柜台右键不应打开界面，实际：{did:?}");
    assert_eq!(ident(&g, v(0, 64, -1)), "mcwfurnitures:oak_drawer_counter", "被点的北面旁边 (0,64,-1) 应放下了一个新的 oak_drawer_counter");
}

// mcwfurnitures / 带储物的柜台右键打开 27 格 / 拿着另一种柜台右键是打开
#[test]
fn 拿着另一种柜台右键是打开() {
    let (mut g, _r) = game();
    place(&mut g, "mcwfurnitures:oak_drawer_counter", P0, YAW_NORTH);
    g.held = Some(item("mcwfurnitures:birch_drawer_counter", 1));
    let did = right_click(&mut g, P0, N, north_face());
    assert_eq!(did, Did::Open(Menu::Chest(P0, None)), "拿着 birch_drawer_counter 右键应打开 oak_drawer_counter 的容器界面");
    assert_eq!(ident(&g, v(0, 64, -1)), "minecraft:air", "不应放下新的方块");
    let n = reg().blocks.iter().filter(|b| b.ident.as_str() == "mcwfurnitures:birch_drawer_counter").count();
    assert_eq!(n, 1, "前提：birch_drawer_counter 是注册过的方块");
    assert_eq!(g.held.map(|s| s.count), Some(1), "手里的 birch_drawer_counter 没被用掉（没放下新方块）");
}

// mcwfurnitures / 带储物的柜台右键打开 27 格 / 普通柜台不能存东西
#[test]
fn 普通柜台不能存东西() {
    let (mut g, _r) = game();
    place(&mut g, "mcwfurnitures:oak_counter", P0, YAW_NORTH);
    assert!(!g.lv.entities.contains_key(&P0), "oak_counter 这一格不应有方块实体");
    let did = right_click(&mut g, P0, N, north_face());
    assert!(!matches!(did, Did::Open(_)), "空手右键 oak_counter 不应打开界面，实际：{did:?}");
    assert!(!g.lv.entities.contains_key(&P0), "右键以后这一格也不应有方块实体");
}

// ---------------- 开关的声音 ----------------

/// 放下 `name`，空手右键打开（断言打开了），像 client 那样 `view` 打开、再 `view` 关上；返回这期间的声音。
fn open_close_sounds(name: &str) -> Vec<(String, DVec3, f32, f32)> {
    let (mut g, _r) = game();
    place(&mut g, name, P0, YAW_NORTH);
    let did = right_click(&mut g, P0, N, north_face());
    assert_eq!(did, Did::Open(Menu::Chest(P0, None)), "前提：空手右键 {name} 打开了它的容器界面");
    g.lv.events.clear();
    view(&mut g, P0, true);
    view(&mut g, P0, false);
    sounds(&g)
}

// mcwfurnitures / 开关的声音 / 抽屉柜台的开关声
#[test]
fn 抽屉柜台的开关声() {
    let s = open_close_sounds("mcwfurnitures:oak_drawer_counter");
    let names: Vec<&str> = s.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(names, vec!["mcwfurnitures:block.drawer_open", "mcwfurnitures:block.drawer_close"], "应先放一次 drawer_open、后放一次 drawer_close，实际：{s:?}");
    for (name, pos, vol, pitch) in &s {
        assert!(inside(*pos, P0), "{name} 应在 (0,64,0) 这一格的位置，实际在 {pos}");
        assert_eq!(*vol, 0.5, "{name} 的音量");
        assert!((0.9..1.0).contains(pitch), "{name} 的音高应在 [0.9, 1.0) 里，实际 {pitch}");
    }
}

// mcwfurnitures / 开关的声音 / 橱柜柜台的开关声
#[test]
fn 橱柜柜台的开关声() {
    let s = open_close_sounds("mcwfurnitures:oak_cupboard_counter");
    let names: Vec<&str> = s.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(names, vec!["mcwfurnitures:block.cabinet_open", "mcwfurnitures:block.cabinet_close"], "应先放一次 cabinet_open、后放一次 cabinet_close，实际：{s:?}");
    for (name, pos, vol, pitch) in &s {
        assert!(inside(*pos, P0), "{name} 应在 (0,64,0) 这一格的位置，实际在 {pos}");
        assert_eq!(*vol, 0.5, "{name} 的音量");
        // 需求正文：音高是 nextFloat() * 0.1 + 0.9
        assert!((0.9..1.0).contains(pitch), "{name} 的音高应在 [0.9, 1.0) 里，实际 {pitch}");
    }
}

// mcwfurnitures / 开关的声音 / 开关不改方块状态
#[test]
fn 开关不改方块状态() {
    let (mut g, _r) = game();
    let s = state("mcwfurnitures:oak_cupboard_counter[facing=east,hinge=right]");
    edit(&mut g, |e, _| e.set(P0, s));
    assert!(g.lv.entities.contains_key(&P0), "前提：写入 oak_cupboard_counter 后这一格有方块实体");
    let did = right_click(&mut g, P0, N, north_face());
    assert_eq!(did, Did::Open(Menu::Chest(P0, None)), "前提：空手右键打开了它的容器界面");
    view(&mut g, P0, true);
    assert_eq!(g.world.block(P0), s, "打开着时方块状态应还是 facing=east、hinge=right，实际 {}", reg().full_name(g.world.block(P0)));
    view(&mut g, P0, false);
    assert_eq!(g.world.block(P0), s, "关上以后方块状态应还是 facing=east、hinge=right，实际 {}", reg().full_name(g.world.block(P0)));
}

// ---------------- 拆掉时里面的东西掉出来 ----------------

/// 「生存模式挖掉有东西的柜台」的前提和动作：放下 oak_drawer_counter，格子 0 放 5 个圆石、格子 26 放 3 个面包，生存玩家挖掉。
fn dig_full_drawer(g: &mut Game) {
    place(g, "mcwfurnitures:oak_drawer_counter", P0, YAW_NORTH);
    {
        let be = g.lv.entities.get_mut(&P0).expect("前提：oak_drawer_counter 这一格有方块实体");
        assert_eq!(be.items.len(), 27, "前提：27 格");
        be.items[0] = Some(item("minecraft:cobblestone", 5));
        be.items[26] = Some(item("minecraft:bread", 3));
    }
    assert_eq!(g.player.mode, GameMode::Survival, "前提：生存模式");
    g.lv.events.clear();
    assert!(g.dig(P0), "生存玩家应能挖掉 oak_drawer_counter");
}

// mcwfurnitures / 拆掉时里面的东西掉出来 / 生存模式挖掉有东西的柜台
#[test]
fn 生存模式挖掉有东西的柜台() {
    need_jar();
    let (mut g, _r) = game();
    dig_full_drawer(&mut g);
    let mut want = vec![(iname("mcwfurnitures:oak_drawer_counter"), 1), (iname("minecraft:cobblestone"), 5), (iname("minecraft:bread"), 3)];
    want.sort();
    assert_eq!(drops(&g), want, "应正好多了三个掉落物：1 个 oak_drawer_counter、5 个圆石、3 个面包");
    assert!(!g.lv.entities.contains_key(&P0), "挖掉后这一格不应有方块实体");
}

// mcwfurnitures / 拆掉时里面的东西掉出来 / 再放下是空的
#[test]
fn 再放下是空的() {
    need_jar();
    let (mut g, _r) = game();
    dig_full_drawer(&mut g);
    let counter = item("mcwfurnitures:oak_drawer_counter", 1).id;
    let picked: Vec<Stack> = g.drops().into_iter().filter(|s| s.id == counter).collect();
    assert_eq!(picked.len(), 1, "前提：掉出来一个 oak_drawer_counter，实际掉落：{:?}", drops(&g));
    let s = picked[0].clone();
    assert_eq!(s.tag, 0, "掉出来的柜台物品里不应带原来的东西（tag 应是 0），实际 tag {}", s.tag);
    assert!(s.contents().is_empty(), "掉出来的柜台物品里不应带原来的东西，实际有 {:?}", s.contents());
    // 捡起来（拿在主手），对着下面那格石头的顶面放下
    g.held = Some(s);
    g.player.y_rot = YAW_NORTH;
    right_click(&mut g, P0 - IVec3::Y, UP, DVec3::new(0.5, 1.0, 0.5));
    assert_eq!(ident(&g, P0), "mcwfurnitures:oak_drawer_counter", "捡起来的 oak_drawer_counter 应放回了 (0,64,0)");
    let be = g.lv.entities.get(&P0).expect("新放下的这一格应有方块实体");
    assert_eq!(be.items.len(), 27, "新放下的方块实体应有 27 格");
    assert!(be.items.iter().all(|x| x.is_none()), "新放下的方块实体 27 格应全是空的，实际：{:?}", be.items);
}

// mcwfurnitures / 拆掉时里面的东西掉出来 / 普通柜台只掉自己
#[test]
fn 普通柜台只掉自己() {
    need_jar();
    let (mut g, _r) = game();
    place(&mut g, "mcwfurnitures:oak_counter", P0, YAW_NORTH);
    g.lv.events.clear();
    assert!(g.dig(P0), "生存玩家应能挖掉 oak_counter");
    assert_eq!(drops(&g), vec![(iname("mcwfurnitures:oak_counter"), 1)], "应只多了一个掉落物：1 个 oak_counter");
}
