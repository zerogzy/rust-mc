//! mod-fluids 能力在 client 层的场景测试（openspec 变更 mod-fluids，规格 `specs/mod-fluids/spec.md`）：
//! 「桶」里真实右键的六个场景、「模组流体的画面」、「模组流体的存档」。其余场景（含发射器）在 `crates/sim/tests/`。
//!
//! 约定：
//! - 每个测试用 [`with_mods`] 在子进程里装 `modtest::testfluid::MOD`（`rmc_test_fluid`）跑；期望值来自规格；
//! - 桶走 [`Rig::right_click`]：玩家站在 (0.5, 64, 0.5) 朝 +Z，y < 64 是石头，操作的都是正前方 x = 0、z = 2 那一列；
//! - 要和"不带模组"对照的两个测试（网格里分得清、旧存档）再开一个不装模组的进程（[`without_mods`]），
//!   结果写进 `rmc-test-*` 临时目录，装了模组的进程去读；
//! - 存档走 `LevelData::capture` 加 `save::testkit::write`（和游戏里保存同一条路）、`save::open` 加 `LevelData::restore`；
//! - 名字以 `jar_` 开头的两个要读本机的原版 jar（`assets::find_jar`），找不到时失败。

use crate::inventory::{Inventory, Stack};
use crate::save::testkit::{self, put, temp_root};
use crate::save::{self, LevelData};
use crate::testkit::{Flat, Rig, with_mods};
use glam::{DVec3, IVec3};
use modapi::client::fluid::{FluidModel, FluidModelsRegistrar};
use modtest::testfluid::{self, EMPTY_SOUND, SYRUP_TINT};
use sim::Blocks;
use sim::hooks::{Env, ModDef, Registrar};
use sim::level::{Event, Level};
use sim::place::Edits;
use sim::player::GameMode;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use world::blocks::{BlockProps, FIRST_MOD, FluidProps, FluidTypeProps, LAVA, WATER, reg};
use world::mesh::{FLUID_BIT, MODEL_BIT, P, fluid_kind, mesh_section, pidx};
use world::visual::FluidLook;
use world::{AIR, BlockId, STONE};

const SYRUP: &str = "rmc_test_fluid:syrup";
const GLUE: &str = "rmc_test_fluid:glue";
const SYRUP_BUCKET: &str = "rmc_test_fluid:syrup_bucket";

// ---------------- 辅助 ----------------

/// 临时目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 不装模组的那个进程的环境变量：值是交换结果用的目录。
const NO_MODS: &str = "RMC_TEST_FLUIDS_NO_MODS";

/// 现在是不是在 [`without_mods`] 开的进程里；是的话返回交换结果用的目录。
fn no_mods_dir() -> Option<PathBuf> {
    std::env::var_os(NO_MODS).map(PathBuf::from)
}

/// 在另一个不装模组的进程里跑同一个测试，等它跑完。那个进程里测试开头的 [`no_mods_dir`] 是 `dir`。
fn without_mods(test: &str, dir: &Path) {
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(NO_MODS, dir)
        .output()
        .expect("跑不起子进程");
    let text = String::from_utf8_lossy(&out.stdout);
    // 父进程按"1 passed"认自己的子进程，这里的输出只在失败时打出来
    assert!(out.status.success() && text.contains("1 passed"), "不带模组的那一半失败了：\n{text}\n{}", String::from_utf8_lossy(&out.stderr));
}

/// 方块的某个 `level`（0 是源）。
fn liquid(name: &str, level: u32) -> BlockId {
    let r = reg();
    let base = r.default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"));
    let id = r.with(base, "level", &level.to_string());
    assert_eq!(r.get(id, "level"), Some(level.to_string().as_str()), "{name} 应有 level={level}");
    id
}

/// 正前方那一列里的一格。
fn ahead(y: i32) -> IVec3 {
    IVec3::new(0, y, 2)
}

/// 手里拿一个 `held` 的玩家。
fn rig(mode: GameMode, held: &str) -> Rig {
    let mut g = Rig::new(crate::hooks::shared(), mode);
    let s = g.inv.selected;
    g.inv.items[s] = Some(Stack::named(held, 1).unwrap_or_else(|| panic!("没有物品 {held}")));
    g
}

/// 手里的东西：名字和个数。
fn hand(g: &Rig) -> Option<(&'static str, u8)> {
    g.inv.items[g.inv.selected].clone().map(|s| (s.name(), s.count))
}

fn at(g: &Rig, p: IVec3) -> String {
    world::name_of(g.w.block(p.x, p.y, p.z))
}

/// 对准 `target` 右键一次。
fn click(g: &mut Rig, target: DVec3) {
    g.aim(target);
    g.right_click();
}

/// 石头地面那一格顶面的正中间。
const FLOOR: DVec3 = DVec3::new(0.5, 64.0, 2.5);

// ---------------- 桶 ----------------

// 能力 mod-fluids / 需求 桶 / 场景 倒出来
#[test]
fn 倒出来() {
    with_mods(concat!(module_path!(), "::倒出来"), &[&testfluid::MOD], || {
        let mut g = rig(GameMode::Survival, SYRUP_BUCKET);
        click(&mut g, FLOOR);
        assert_eq!(at(&g, ahead(64)), world::name_of(liquid(SYRUP, 0)), "石头上面那格应是 syrup 源");
        assert_eq!(hand(&g), Some(("bucket", 1)), "手里应是空桶");
        let n = g.lv.events.iter().filter(|e| matches!(e, Event::Sound { name, .. } if name.trim_start_matches("minecraft:") == EMPTY_SOUND)).count();
        assert_eq!(n, 1, "登记的倒出声音 {EMPTY_SOUND} 应响一次");
    });
}

// 能力 mod-fluids / 需求 桶 / 场景 舀回来
#[test]
fn 舀回来() {
    with_mods(concat!(module_path!(), "::舀回来"), &[&testfluid::MOD], || {
        let mut g = rig(GameMode::Survival, "bucket");
        g.w.0.insert(ahead(64).to_array(), liquid(SYRUP, 0));
        click(&mut g, ahead(64).as_dvec3() + 0.5);
        assert_eq!(g.w.block(0, 64, 2), AIR, "舀掉的那格应是空气，是 {}", at(&g, ahead(64)));
        assert_eq!(hand(&g), Some((SYRUP_BUCKET, 1)));
    });
}

// 能力 mod-fluids / 需求 桶 / 场景 流动的舀不起来
#[test]
fn 流动的舀不起来() {
    with_mods(concat!(module_path!(), "::流动的舀不起来"), &[&testfluid::MOD], || {
        let mut g = rig(GameMode::Survival, "bucket");
        let flowing = liquid(SYRUP, 2);
        g.w.0.insert(ahead(64).to_array(), flowing);
        let target = ahead(64).as_dvec3() + DVec3::new(0.5, 0.3, 0.5);
        click(&mut g, target);
        assert_eq!(at(&g, ahead(64)), world::name_of(flowing), "流动的 syrup 不应变");
        assert_eq!(hand(&g), Some(("bucket", 1)), "手里应还是空桶");
        // 确认上面的右键真的对着这一格：换成源，同样的视线就舀得起来
        g.w.0.insert(ahead(64).to_array(), liquid(SYRUP, 0));
        click(&mut g, target);
        assert_eq!(hand(&g), Some((SYRUP_BUCKET, 1)), "前提：视线应对着这一格");
    });
}

// 能力 mod-fluids / 需求 桶 / 场景 创造模式
#[test]
fn 创造模式() {
    with_mods(concat!(module_path!(), "::创造模式"), &[&testfluid::MOD], || {
        let mut g = rig(GameMode::Creative, SYRUP_BUCKET);
        click(&mut g, FLOOR);
        assert_eq!(at(&g, ahead(64)), world::name_of(liquid(SYRUP, 0)), "石头上面那格应是 syrup 源");
        assert_eq!(hand(&g), Some((SYRUP_BUCKET, 1)), "创造模式手里不变");
    });
}

// 能力 mod-fluids / 需求 桶 / 场景 不灌进含水方块
#[test]
fn 不灌进含水方块() {
    with_mods(concat!(module_path!(), "::不灌进含水方块"), &[&testfluid::MOD], || {
        let slab = world::id_of("minecraft:stone_slab[type=bottom,waterlogged=false]").expect("应有下半的石头台阶");
        let mut g = rig(GameMode::Survival, SYRUP_BUCKET);
        g.w.0.insert(ahead(64).to_array(), slab);
        // 下半台阶的顶面在半格高
        click(&mut g, ahead(64).as_dvec3() + 0.5);
        assert_eq!(at(&g, ahead(64)), world::name_of(slab), "台阶不应变");
        assert_eq!(at(&g, ahead(65)), world::name_of(liquid(SYRUP, 0)), "台阶上面那格应是 syrup 源");
    });
}

// 能力 mod-fluids / 需求 桶 / 场景 没有桶的流体
#[test]
fn 没有桶的流体() {
    with_mods(concat!(module_path!(), "::没有桶的流体"), &[&testfluid::MOD], || {
        let mut g = rig(GameMode::Survival, "bucket");
        g.w.0.insert(ahead(64).to_array(), liquid(GLUE, 0));
        click(&mut g, ahead(64).as_dvec3() + 0.5);
        assert_eq!(g.w.block(0, 64, 2), AIR, "glue 源应被拿掉，是 {}", at(&g, ahead(64)));
        assert_eq!(hand(&g), Some(("bucket", 1)), "手里应还是空桶");
    });
}

// ---------------- 模组流体的画面 ----------------

/// 用本机的原版 jar、装好的模组登记的画面烘焙材质（和游戏启动时同一个入口）。
fn bake() -> (assets::Jar, assets::bake::Baked) {
    let p = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），流体的贴图在里面");
    let jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开原版 jar：{e}"));
    let baked = assets::bake::bake_with_fluids(&jar, &[], &crate::fluid_play::sprites).unwrap_or_else(|e| panic!("烘焙失败：{e}"));
    (jar, baked)
}

fn look(b: &assets::bake::Baked, id: &str) -> FluidLook {
    let (kind, _) = reg().fluid(id).unwrap_or_else(|| panic!("没有流体 {id}"));
    b.visuals.fluids[(kind - FIRST_MOD) as usize]
}

/// 16×16 数组里第 `layer` 层最大那级的像素。
fn pixels(b: &assets::bake::Baked, layer: u32) -> &[u8] {
    &b.layers[layer as usize][..16 * 16 * 4]
}

/// 贴图里从 (x0, y0) 起的 16×16 块。
fn crop(img: &assets::Rgba, x0: u32, y0: u32) -> Vec<u8> {
    (0..256).flat_map(|i| img.get(x0 + i % 16, y0 + i / 16)).collect()
}

fn texture(jar: &assets::Jar, id: &str) -> assets::Rgba {
    jar.another().texture(id.trim_start_matches("minecraft:")).unwrap_or_else(|e| panic!("读不出贴图 {id}：{e}"))
}

/// sRGB 的一个分量 → 线性。
fn linear(c: u32) -> f32 {
    let c = (c & 255) as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

// 能力 mod-fluids / 需求 模组流体的画面 / 场景 用登记的贴图和颜色
#[test]
fn jar_用登记的贴图和颜色() {
    with_mods(concat!(module_path!(), "::jar_用登记的贴图和颜色"), &[&testfluid::MOD], || {
        let (jar, b) = bake();
        let l = look(&b, SYRUP);
        // 动画的第一帧在最上面
        let still = texture(&jar, testfluid::STILL);
        assert_eq!(still.width, 16, "前提：静止贴图宽 16");
        assert!(pixels(&b, l.still) == crop(&still, 0, 0), "静止层（{}）的像素应是 {}", l.still, testfluid::STILL);
        // 流动的 32×32 切成四块，占连着的四层：左上、右上、左下、右下
        let flow = texture(&jar, testfluid::FLOWING);
        assert_eq!(flow.width, 32, "前提：流动贴图宽 32");
        assert!(!l.whole, "32×32 的流动贴图应切成四块");
        for k in 0..4 {
            assert!(pixels(&b, l.flowing + k) == crop(&flow, k % 2 * 16, k / 2 * 16), "流动层第 {k} 块（{}）的像素应是 {} 的那一块", l.flowing + k, testfluid::FLOWING);
        }
        let overlay = l.overlay.expect("登记了隔玻璃的贴图");
        assert!(pixels(&b, overlay) == crop(&texture(&jar, testfluid::OVERLAY), 0, 0), "隔玻璃层的像素应是 {}", testfluid::OVERLAY);
        // 颜色按线性存
        let want = [linear(SYRUP_TINT >> 16), linear(SYRUP_TINT >> 8), linear(SYRUP_TINT)];
        assert!(l.tint.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "颜色应是登记的 {want:?}，是 {:?}", l.tint);
    });
}

// 能力 mod-fluids / 需求 模组流体的画面 / 场景 没登记的画成缺失贴图
#[test]
fn jar_没登记的画成缺失贴图() {
    with_mods(concat!(module_path!(), "::jar_没登记的画成缺失贴图"), &[&testfluid::MOD], || {
        let log = world::log::Capture::start();
        let (_, b) = bake();
        let l = look(&b, GLUE);
        // 26.3 MissingTextureAtlasSprite：8×8 一格的紫黑相间，左上角是黑的
        let missing: Vec<u8> = (0..256).flat_map(|i| if (i % 16 < 8) != (i / 16 < 8) { [0xF8, 0, 0xF8, 0xFF] } else { [0, 0, 0, 0xFF] }).collect();
        for (what, layer) in [("静止", l.still), ("流动", l.flowing)] {
            assert!(pixels(&b, layer) == missing, "glue 的{what}层（{layer}）应是缺失贴图");
        }
        assert!(log.has(GLUE), "应有一条含 {GLUE} 的警告，有：{:?}", log.lines());
    });
}

fn goo(r: &mut Registrar, models: u32) {
    let ty = r.fluid_type("goo", FluidTypeProps::of());
    let goo = r.fluid("goo", "flowing_goo", ty, FluidProps::of());
    r.fluid_block("goo", goo, BlockProps::liquid());
    for _ in 0..models {
        r.register_fluid_model(goo, FluidModel::new(testfluid::STILL, testfluid::FLOWING));
    }
}

// 能力 mod-fluids / 需求 模组流体的画面 / 场景 重复登记报错
#[test]
fn 重复登记报错() {
    static ONCE: ModDef = ModDef { id: "rmc_test_goo", deps: &[], init: |r| goo(r, 1) };
    static TWICE: ModDef = ModDef { id: "rmc_test_goo", deps: &[], init: |r| goo(r, 2) };
    with_mods(concat!(module_path!(), "::重复登记报错"), &[&testfluid::MOD], || {
        let rules = modtest::RulesDir::new();
        let build = |m: &ModDef| sim::hooks::build_all(&[&testfluid::MOD, m], &Env { rules_dir: rules.path().to_path_buf() }).map(|_| ());
        assert_eq!(build(&ONCE), Ok(()), "前提：只登记一次时能启动");
        let e = build(&TWICE).expect_err("登记两次应报错");
        assert!(e.contains("rmc_test_goo:goo"), "报错里应含有流体的 id：{e}");
    });
}

/// 一个流体面：格子、朝向（`mesh::DIRS` 的下标）、是不是背面、两个字和中心。
struct Face {
    cell: [u32; 3],
    dir: u32,
    back: bool,
    words: [u32; 2],
    center: [f32; 3],
}

/// 网格化一个只有这几格、其余是空气的区段，取出全部流体面。
fn fluid_mesh(cells: &[([usize; 3], BlockId)]) -> Vec<Face> {
    let mut padded = vec![AIR; P * P * P];
    for &([x, y, z], id) in cells {
        padded[pidx(x + 1, y + 1, z + 1)] = id;
    }
    let m = mesh_section(&padded, [0, 4, 0], false, true).expect("有流体的区段应有网格");
    let all = m.translucent.iter().copied().chain(m.faces.iter().map(|&f| (f, [0.0; 3])));
    all.map(|(f, center)| (f as u32, (f >> 32) as u32, center))
        .filter(|(w0, ..)| w0 & MODEL_BIT != 0 && w0 & FLUID_BIT != 0)
        .map(|(w0, w1, center)| Face { cell: [w0 & 15, w0 >> 4 & 15, w0 >> 8 & 15], dir: w0 >> 20 & 7, back: w0 & 1 << 13 != 0, words: [w0, w1], center })
        .collect()
}

/// 某一格的面写成文字（排好序），两个进程之间比较用。
fn dump(faces: &[Face], cell: [usize; 3]) -> String {
    let mut l: Vec<String> = faces.iter().filter(|f| f.cell == cell.map(|v| v as u32)).map(|f| format!("{:08x} {:08x} {:?}", f.words[0], f.words[1], f.center)).collect();
    l.sort();
    l.join("\n")
}

// 能力 mod-fluids / 需求 模组流体的画面 / 场景 网格里分得清
#[test]
fn 网格里分得清() {
    const NAME: &str = concat!(module_path!(), "::网格里分得清");
    const CELLS: [[usize; 3]; 3] = [[3, 3, 3], [7, 7, 7], [11, 11, 11]];
    let vanilla = || [(CELLS[0], liquid("water", 0)), (CELLS[1], liquid("lava", 0))];
    // 不带模组的进程：只有水和岩浆，把它们的面写下来
    if let Some(dir) = no_mods_dir() {
        assert!(reg().fluid(SYRUP).is_none(), "前提：这个进程没装流体模组");
        let f = fluid_mesh(&vanilla());
        fs::write(dir.join("water"), dump(&f, CELLS[0])).unwrap();
        fs::write(dir.join("lava"), dump(&f, CELLS[1])).unwrap();
        return;
    }
    with_mods(NAME, &[&testfluid::MOD], || {
        let syrup = reg().fluid(SYRUP).expect("应有 syrup").0;
        let [w, l] = vanilla();
        let f = fluid_mesh(&[w, l, (CELLS[2], liquid(SYRUP, 0))]);
        for (cell, kind) in CELLS.into_iter().zip([WATER, LAVA, syrup]) {
            let of: Vec<&Face> = f.iter().filter(|f| f.cell == cell.map(|v| v as u32)).collect();
            let mut dirs: Vec<u32> = of.iter().filter(|f| !f.back).map(|f| f.dir).collect();
            dirs.sort();
            assert_eq!(dirs, [0, 1, 2, 3, 4, 5], "编号 {kind} 的那格应正好有 6 个朝外的面，每个朝向一个");
            for x in of {
                assert_eq!(fluid_kind(x.words[0]), kind, "{cell:?} 朝向 {} 的面上的流体编号", x.dir);
            }
        }
        let root = Root(temp_root("fluid-mesh"));
        without_mods(NAME, &root.0);
        for (what, cell) in [("water", CELLS[0]), ("lava", CELLS[1])] {
            let old = fs::read_to_string(root.0.join(what)).expect("不带模组的进程应写下结果");
            assert!(!old.is_empty(), "前提：不带模组时 {what} 有面");
            assert_eq!(dump(&f, cell), old, "{what} 的面应和没有模组时一样");
        }
    });
}

// 能力 mod-fluids / 需求 模组流体的画面 / 场景 不同流体之间有面
#[test]
fn 不同流体之间有面() {
    with_mods(concat!(module_path!(), "::不同流体之间有面"), &[&testfluid::MOD], || {
        // 水在 syrup 的 +X 边：syrup 出朝 +X（0）的面，水出朝 -X（1）的面
        let shared = |right: BlockId| {
            let f = fluid_mesh(&[([5, 5, 5], liquid(SYRUP, 0)), ([6, 5, 5], right)]);
            let n = |x: u32, dir: u32| f.iter().filter(|f| f.cell == [x, 5, 5] && f.dir == dir && !f.back).count();
            [n(5, 0), n(6, 1)]
        };
        assert_eq!(shared(liquid("water", 0)), [1, 1], "syrup 和水相邻的那一面，两边应各出一个面");
        assert_eq!(shared(liquid(SYRUP, 0)), [0, 0], "对照：两格 syrup 之间没有面");
    });
}

// ---------------- 模组流体的存档 ----------------

/// 读出来的方块改动，全部格子。
fn cells(l: &save::Loaded) -> BTreeMap<[i32; 3], BlockId> {
    l.edits
        .iter()
        .flat_map(|(&(cx, cz), e)| e.iter().map(move |(&i, &id)| ([cx * 16 + (i & 15) as i32, (i >> 8) as i32, cz * 16 + (i >> 4 & 15) as i32], id)))
        .collect()
}

fn write_world(root: &Path, w: &BTreeMap<[i32; 3], BlockId>, lv: &Level) {
    let mut edits = HashMap::new();
    for (&p, &id) in w {
        put(&mut edits, p.into(), id);
    }
    testkit::write(root, "w", &edits, testkit::world(&Inventory::default(), LevelData::capture(lv, None))).unwrap_or_else(|e| panic!("保存失败：{e}"));
}

/// 世界走 `n` 刻，改动写回去。
fn run(w: &mut Flat, lv: &mut Level, n: u32) {
    for _ in 0..n {
        let changed = lv.tick(&|p: IVec3| w.block(p.x, p.y, p.z), IVec3::new(0, 64, 0), 2);
        w.0.extend(changed);
    }
}

fn sorted(w: &Flat) -> BTreeMap<[i32; 3], BlockId> {
    w.0.iter().map(|(&p, &id)| (p, id)).collect()
}

/// 编号换成名字，断言失败时看得懂。
fn names(w: &BTreeMap<[i32; 3], BlockId>) -> BTreeMap<[i32; 3], String> {
    w.iter().map(|(&p, &id)| (p, world::name_of(id))).collect()
}

// 能力 mod-fluids / 需求 模组流体的存档 / 场景 存了再读
#[test]
fn 存了再读() {
    with_mods(concat!(module_path!(), "::存了再读"), &[&testfluid::MOD], || {
        let mut w = Flat::default();
        let mut lv = Level::new(1);
        lv.set_hooks(crate::hooks::shared());
        // 放下源（会排计划刻），流速 10 刻，走 15 刻只流开一圈
        let placed = {
            let view = |p: IVec3| w.block(p.x, p.y, p.z);
            let mut e = Edits::new(&view, &mut lv);
            e.set(IVec3::new(0, 64, 0), liquid(SYRUP, 0));
            e.flush();
            e.finish()
        };
        w.0.extend(placed);
        run(&mut w, &mut lv, 15);
        assert_eq!((w.block(1, 64, 0), w.block(2, 64, 0)), (liquid(SYRUP, 2), AIR), "前提：存档时流到一半");

        let before = sorted(&w);
        let root = Root(temp_root("fluid-save"));
        write_world(&root.0, &before, &lv);
        let l = save::open(&root.0, "w").unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let back = cells(&l);
        assert_eq!(names(&back), names(&before), "读出来的每一格应和存之前一样");

        let data = l.world.as_ref().expect("存档里应该有 world.json");
        let mut lv2 = Level::new(data.seed as u64);
        lv2.set_hooks(crate::hooks::shared());
        data.overworld.level.restore(&mut lv2, &l.edits);
        let mut w2 = Flat(back.into_iter().collect());
        run(&mut w, &mut lv, 200);
        run(&mut w2, &mut lv2, 200);
        assert_eq!(w.block(3, 64, 0), liquid(SYRUP, 6), "前提：没存过档的流到了第 3 格");
        let stopped = sorted(&w);
        run(&mut w, &mut lv, 50);
        assert_eq!(names(&sorted(&w)), names(&stopped), "前提：已经停了");
        assert_eq!(names(&sorted(&w2)), names(&stopped), "停下来以后应和没存过档的一样");
    });
}

// 能力 mod-fluids / 需求 模组流体的存档 / 场景 旧存档
#[test]
fn 旧存档() {
    const NAME: &str = concat!(module_path!(), "::旧存档");
    // 不带模组的进程：存一整个区块的一层石头，上面是水和岩浆的每一种状态；每一格的编号和名字另外记一份
    if let Some(dir) = no_mods_dir() {
        assert!(reg().fluid(SYRUP).is_none(), "前提：这个进程没装流体模组");
        let mut w = BTreeMap::new();
        for x in 0..16 {
            for z in 0..16 {
                w.insert([x, 64, z], STONE);
            }
            w.insert([x, 65, 2], liquid("water", x as u32));
            w.insert([x, 65, 9], liquid("lava", x as u32));
        }
        write_world(&dir, &w, &Level::new(1));
        let list: Vec<String> = w.iter().map(|([x, y, z], &id)| format!("{x} {y} {z} {id} {}", world::name_of(id))).collect();
        fs::write(dir.join("cells.txt"), list.join("\n")).unwrap();
        return;
    }
    with_mods(NAME, &[&testfluid::MOD], || {
        assert!(reg().fluid(SYRUP).is_some(), "前提：这个进程装了流体模组");
        let root = Root(temp_root("fluid-old"));
        without_mods(NAME, &root.0);
        let want: BTreeSet<String> = fs::read_to_string(root.0.join("cells.txt")).expect("不带模组的进程应写下每一格").lines().map(str::to_string).collect();
        assert_eq!(want.len(), 16 * 16 + 32, "前提：一层石头加水和岩浆各 16 种状态");
        let l = save::open(&root.0, "w").unwrap_or_else(|e| panic!("读存档失败：{e}"));
        let got: BTreeSet<String> = cells(&l).iter().map(|([x, y, z], &id)| format!("{x} {y} {z} {id} {}", world::name_of(id))).collect();
        assert_eq!(got, want, "每一格应和存之前是同一个方块状态");
    });
}
