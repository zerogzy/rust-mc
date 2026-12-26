//! 场景测试 waddles（刷怪蛋、模型的面数、贴图从 jar 读进图集），由测试子代理写。
//!
//! 规格：`openspec/specs/waddles/spec.md` 的需求「刷怪蛋」「模型」「贴图」里要 client 的场景。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 要全局注册表（类型表、物品注册表）的测试用 `testkit::with_mods` 在子进程里装模组列表里的 `waddles`
//!   （client 不直接依赖 waddles，从 `modlist::ALL` 里按 id 取），子进程里的事件总线就是 `crate::hooks::shared()`；
//! - 刷怪蛋两个场景照 `scenario_entity_types.rs` 的写法：右键走真实的 `Interact`（按下右键、走一刻），
//!   玩家站在 (0.5,64,0.5) 的石头上朝 +Z；
//! - 面数：`Herd::load_shared()` 加载生物模型，`ModMobs::layer_quads` 查层的面数；
//! - 贴图：读本机 `run/mods/`（`paths::mods()`，按编译时的源码目录找）里的 Waddles jar，只留 `waddles`
//!   （`Jars::check`），在子进程里 `modjar::install`；jar 不在时 panic。对照的像素直接用 zip 打开 jar 文件读出 `adelie.png`，
//!   用 `assets::decode_png` 解。读本机 jar 的测试函数名以 `jar_` 开头（本机测试清单按 `scenario_waddles::jar_` 过滤）；
//! - 画一帧：相机在原点、朝 -Z，企鹅放在前方 4 格；`shadow = true` 且离得近，不走视锥剔除；
//! - 期望值一律来自规格。

use crate::interact::{EditWorld};
use crate::testkit::Interact;
use crate::inventory::{Inventory, Stack};
use crate::mobs::Herd;
use crate::testkit::{Flat, nobody, with_mods};
use glam::{DVec3, IVec3, Mat4, Vec3};
use modapi::Identifier;
use modapi::client::model::ModelLayerLocation;
use sim::hooks::ModDef;
use sim::level::Level;
use sim::mob::{Kind, Mob, Mobs};
use sim::player::{GameMode, Player};
use std::io::Read;
use world::BlockId;
use world::blocks::reg;

// ---------------- 名字 ----------------

const PENGUIN: &str = "waddles:adelie_penguin";
const EGG: &str = "waddles:adelie_penguin_spawn_egg";
/// 成体企鹅的贴图（声明的名字）和它在 jar 里的条目。
const ADELIE: &str = "waddles:textures/entity/penguin/adelie.png";
const ADELIE_ENTRY: &str = "assets/waddles/textures/entity/penguin/adelie.png";

/// 模组列表里的 `waddles`。
fn waddles() -> &'static ModDef {
    modlist::ALL.iter().copied().find(|m| m.id == "waddles").expect("模组列表里应有 waddles")
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).unwrap_or_else(|e| panic!("测试里的名字应合法：{e}"))
}

fn penguin() -> Kind {
    Kind::named(PENGUIN).unwrap_or_else(|| panic!("类型表里应有 {PENGUIN}"))
}

fn egg_id() -> BlockId {
    reg().item(EGG).unwrap_or_else(|| panic!("物品注册表里应有 {EGG}"))
}

fn eggs(n: u8) -> Stack {
    Stack::new(egg_id(), n)
}

fn block(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 某种生物（活着的）。
fn of_kind(mobs: &Mobs, k: Kind) -> Vec<&Mob> {
    mobs.list.iter().filter(|m| m.kind == k && m.alive()).collect()
}

// ---------------- 右键用的一局 ----------------

/// 一个玩家、物品栏、测试世界（y < 64 是石头）、Level、Mobs 和交互状态；Level、Mobs 装上子进程里的事件总线。
struct Rig {
    p: Player,
    inv: Inventory,
    w: Flat,
    lv: Level,
    mobs: Mobs,
    it: Interact,
}

impl Rig {
    /// 玩家站在 (0.5,64,0.5) 的石头上，朝 +Z（y_rot = 0）。
    fn new(mode: GameMode) -> Self {
        let h = crate::hooks::shared();
        let mut lv = Level::new(1);
        lv.set_hooks(h.clone());
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(h);
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), mode);
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);
        Self { p, inv: Inventory::default(), w: Flat::default(), lv, mobs, it: Interact::default() }
    }

    /// 俯仰对准 `target`（偏航不变，目标都在 x = 0.5 上）。
    fn aim(&mut self, target: DVec3) {
        let d = target - (self.p.pos + DVec3::Y * self.p.eye_height_target() as f64);
        self.p.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    }

    /// 按下一次右键，走一刻交互。
    fn right_click(&mut self) {
        self.it.press_use();
        self.it.tick(&mut self.p, false, &mut self.inv, &mut self.w, &mut self.lv, &mut nobody(&mut self.mobs));
        self.it.ready_use();
    }

    /// 物品栏里企鹅刷怪蛋的总数。
    fn eggs_held(&self) -> u32 {
        let id = egg_id();
        self.inv.items.iter().flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum()
    }

    /// (0,63,1) 换成草方块，对准它顶面的中心。
    fn aim_grass(&mut self) {
        self.w.apply(&[([0, 63, 1], block("grass_block"))]);
        self.aim(DVec3::new(0.5, 64.0, 1.5));
    }

    /// 在 (0.5,64,2.5) 放一只成体 `kind`，对准它身体的中间；返回编号。
    fn mob_ahead(&mut self, kind: Kind) -> u32 {
        let id = self.mobs.spawn(kind, DVec3::new(0.5, 64.0, 2.5), false, false);
        let m = self.mobs.list.iter().find(|m| m.id == id).expect("刚放的生物应在列表里");
        assert!(!m.baby(), "前提：放的是成体");
        let h = m.height();
        self.aim(DVec3::new(0.5, 64.0 + h / 2.0, 2.5));
        id
    }
}

// ---------------- 刷怪蛋 ----------------

// waddles / 刷怪蛋 / 用蛋放一只企鹅
#[test]
fn 用蛋放一只企鹅() {
    with_mods(concat!(module_path!(), "::用蛋放一只企鹅"), &[waddles()], || {
        let mut g = Rig::new(GameMode::Creative);
        g.aim_grass();
        g.inv.items[0] = Some(eggs(1));
        assert!(g.mobs.list.is_empty(), "前提：世界里还没有生物");
        g.right_click();
        let found = of_kind(&g.mobs, penguin());
        assert_eq!(found.len(), 1, "应多了一只 {PENGUIN}，现在的生物：{:?}", g.mobs.list.iter().map(|m| m.kind.spec().name).collect::<Vec<_>>());
        assert_eq!(g.mobs.list.len(), 1, "只应多出这一只");
        let m = found[0];
        assert_eq!(m.pos.floor().as_ivec3(), IVec3::new(0, 64, 1), "应在草方块 (0,63,1) 上方那一格：{}", m.pos);
        assert!(!m.baby(), "放出来的应是成体");
        assert_eq!(m.health, 8.0, "血量应是 8");
    });
}

// waddles / 刷怪蛋 / 蛋点在企鹅身上
#[test]
fn 蛋点在企鹅身上() {
    with_mods(concat!(module_path!(), "::蛋点在企鹅身上"), &[waddles()], || {
        let mut g = Rig::new(GameMode::Survival);
        let parent = g.mob_ahead(penguin());
        g.inv.items[0] = Some(eggs(2));
        g.right_click();
        let found = of_kind(&g.mobs, penguin());
        let babies: Vec<&&Mob> = found.iter().filter(|m| m.baby()).collect();
        assert_eq!(found.len(), 2, "应多了一只企鹅（原来 1 只）：{:?}", g.mobs.list.iter().map(|m| (m.kind.spec().name, m.baby())).collect::<Vec<_>>());
        assert_eq!(babies.len(), 1, "多出来的应是幼体");
        assert_ne!(babies[0].id, parent, "幼体是新的一只");
        assert_eq!(g.eggs_held(), 1, "手里应剩 1 个");
    });
}

// ---------------- 模型 ----------------

/// 层 `<模型名>#<层名>`。
fn layer(model: &str, name: &'static str) ->ModelLayerLocation {
    ModelLayerLocation::new(id(model), name)
}

// waddles / 模型 / 一共多少个面
#[test]
fn 一共多少个面() {
    with_mods(concat!(module_path!(), "::一共多少个面"), &[waddles()], || {
        let (herd, _) = Herd::load_shared();
        let mm = herd.modded().expect("模组列表里有 waddles 时应加载了模组生物");
        assert_eq!(mm.layer_quads(&layer("waddles:penguin", "penguin")), Some(48), "waddles:penguin#penguin 应有 48 个面");
        assert_eq!(mm.layer_quads(&layer("waddles:penguin_baby", "penguin_baby")), Some(48), "waddles:penguin_baby#penguin_baby 应有 48 个面");
    });
}

// ---------------- 贴图 ----------------

/// 在子进程里：扫本机 `run/mods/`，只留 `waddles`，装成全局的模组 jar 表；返回 Waddles jar 的路径。jar 不在时 panic。
fn install_waddles_jar() -> std::path::PathBuf {
    let dir = crate::paths::mods();
    let mut jars = modjar::Jars::scan(&dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    let path = jars
        .by_mod("waddles")
        .unwrap_or_else(|| panic!("缺 Waddles 的 jar：把 Waddles-neoforge-26.3-0.15.0.jar 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display()))
        .path
        .clone()
        .expect("从目录里扫出来的 jar 有路径");
    jars.check(&["waddles"], &[]);
    modjar::install(jars).unwrap_or_else(|e| panic!("装模组 jar 表失败：{e}"));
    path
}

/// 直接用 zip 打开 jar 文件，读条目 `name`。
fn read_jar_entry(jar: &std::path::Path, name: &str) -> Vec<u8> {
    let f = std::fs::File::open(jar).unwrap_or_else(|e| panic!("打不开 {}：{e}", jar.display()));
    let mut z = zip::ZipArchive::new(f).unwrap_or_else(|e| panic!("{} 不是 zip：{e}", jar.display()));
    let mut e = z.by_name(name).unwrap_or_else(|e| panic!("{} 里没有 {name}：{e}", jar.display()));
    let mut out = Vec::new();
    e.read_to_end(&mut out).unwrap_or_else(|e| panic!("读不出 {name}：{e}"));
    out
}

/// 一只成体企鹅，在相机前方 (0, 0, -4)。
fn adult_penguin() -> Mob {
    let mut m = Mob::default();
    m.kind = penguin();
    m.id = 1;
    m.pos = DVec3::new(0.0, 0.0, -4.0);
    m.old = m.pos;
    m.health = 8.0;
    m.on_ground = true;
    assert!(!m.baby(), "前提：放的是成体");
    m
}

/// 图集里从 `uv`（左上角，像素）起 `w`×`h` 的像素，按行排成 RGBA。
fn region(skin: &gfx::Skin, uv: [f32; 2], w: u32, h: u32) -> Vec<u8> {
    let (x0, y0) = (uv[0] as u32, uv[1] as u32);
    assert!(x0 + w <= skin.width && y0 + h <= skin.height, "{uv:?} 起 {w}×{h} 超出了图集 {}×{}", skin.width, skin.height);
    let mut out = Vec::new();
    for y in y0..y0 + h {
        let i = ((y * skin.width + x0) * 4) as usize;
        out.extend_from_slice(&skin.pixels[i..i + (w * 4) as usize]);
    }
    out
}

// waddles / 贴图 / 贴图从 jar 读进图集
#[test]
fn jar_贴图从jar读进图集() {
    with_mods(concat!(module_path!(), "::jar_贴图从jar读进图集"), &[waddles()], || {
        let jar = install_waddles_jar();
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let lines = log.lines();
        let bad: Vec<&String> = lines.iter().filter(|l| (l.contains("贴图") && l.contains("读不到")) || l.contains("textures/entity/penguin")).collect();
        assert!(bad.is_empty(), "加载时不应有贴图读不到的警告：{bad:?}");

        let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
        let m = adult_penguin();
        let f = herd.frame(std::iter::once(&m), &[], DVec3::ZERO, &cam, 1.0, 0.0, false, true, |_, _, _| (15, 0));
        assert_eq!(f.mobs.len(), 1, "这一帧应有这只企鹅的 1 个实例");
        let uv = f.mobs[0].uv;
        let mm = herd.modded().expect("应加载了模组生物");
        assert_eq!(Some(uv), mm.texture_at(id(ADELIE)), "成体企鹅的实例应指向 {ADELIE} 在图集里的位置");

        let want = assets::decode_png(&read_jar_entry(&jar, ADELIE_ENTRY)).unwrap_or_else(|e| panic!("解不开 jar 里的 adelie.png：{e}"));
        assert_eq!((want.width, want.height), (32, 32), "前提：jar 里的 adelie.png 是 32×32");
        let got = region(&models.skins, uv, 32, 32);
        let diff = got.chunks_exact(4).zip(want.pixels.chunks_exact(4)).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "实例指向的 32×32 像素应和 jar 里的 adelie.png 一样，有 {diff} 个不同");
    });
}
