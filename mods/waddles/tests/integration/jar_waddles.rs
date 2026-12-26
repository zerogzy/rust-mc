//! 读真实 jar 的测试：waddles（openspec 变更 mod-entities，specs/waddles/spec.md）。
//!
//! 读本机仓库 `run/mods/` 里的 Waddles jar（[`WADDLES_JAR`]，只读，不随程序分发）。jar 不在时测试失败（panic，信息里写明缺哪个
//! jar、找的是哪个目录），不许悄悄跳过：CI 上没有这个 jar，这个文件只在本机全量测试里跑。
//!
//! - jar 表用 `modjar::Jars::scan(run/mods)` 自己建，不装全局；名单用 `sim::hooks::build_all_in(.., &jars)` 建，不装全局注册表。
//! - 游戏的模组列表在 `crates/modlist`，waddles 还没加进去（第 10 组加），这里的模组列表用 `&[&waddles::MOD]`。
//!
//! - 需求「模组和资源」的两条要物品注册表、原版 jar（翻译表的底、`item/generated` 父模型、草色图）：[`setup`] 像游戏启动那样
//!   扫 `run/mods/`、按模组列表 `[waddles]` 拿掉别的 jar（`Jars::check`）、装成全局的（`modjar::install`），再装带 waddles 的
//!   全局注册表（`modtest::install_mods`），一个测试二进制只装一次。上面那条不碰全局，不受影响。原版 jar 用
//!   `assets::find_jar(None)` 找本机的，找不到同样失败。
//! - 物品的翻译键照 26.3 `Item.getDescriptionId`（`Util.makeDescriptionId("item", id)`）：`item.<命名空间>.<路径>`，路径里的
//!   `/` 换成 `.`；翻译表用 `assets::resource::lang`（原版和模组 jar 的 `lang/`，当前语言没有的键用 `en_us` 的）。
//! - 图标：`assets::bake::bake` 把全部方块和物品烘一遍，额外贴图里点名 jar 里的那张和缺失贴图，拿它们的层号和物品外观
//!   （平面物品的 `ItemLook::flat`）比。
//!
//! 覆盖：需求「自然生成」的"寒冷带的名单多了企鹅"；需求「模组和资源」的"刷怪蛋的名字从 jar 的语言文件来""刷怪蛋的图标从 jar 来"。
//! 以后别的读 jar 的场景也加在这个文件里。

use assets::Jar;
use modtest::modjar::{self, Jars};
use modtest::sim;
use modtest::RulesDir;
use sim::hooks::{Built, Env, build_all_in};
use sim::mob::Kind;
use sim::mob::kind::builtin_locals;
use sim::mob::types::Band;
use std::path::PathBuf;
use std::sync::OnceLock;

/// 企鹅的种类名。
const PENGUIN: &str = "waddles:adelie_penguin";
/// 企鹅刷怪蛋的物品名。
const EGG: &str = "waddles:adelie_penguin_spawn_egg";
/// 刷怪蛋的贴图（物品模型 `waddles:item/adelie_penguin_spawn_egg` 的 `layer0`），jar 里是
/// `assets/waddles/textures/item/adelie_penguin_spawn_egg.png`。
const EGG_TEXTURE: &str = "waddles:item/adelie_penguin_spawn_egg";
/// Waddles jar 的文件名。
const WADDLES_JAR: &str = "Waddles-neoforge-26.3-0.15.0.jar";

/// 本机仓库的 `run/mods` 目录，里面要有 [`WADDLES_JAR`]；没有就 panic。
fn mods_dir() -> PathBuf {
    // 本 crate 在 mods/waddles
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let dir = root.join("run").join("mods");
    if !dir.join(WADDLES_JAR).is_file() {
        panic!("缺 Waddles 的 jar：把 {WADDLES_JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display());
    }
    dir
}

/// 扫本机 `run/mods/` 建 jar 表，用模组列表 `[waddles]` 启动（不装全局）。
fn boot() -> Built {
    let dir = mods_dir();
    let jars = Jars::scan(&dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
    let j = jars.by_mod("waddles").unwrap_or_else(|| panic!("{} 里应认出模组 waddles", dir.display()));
    assert_eq!(j.version, "0.15.0", "前提：run/mods 里的 Waddles jar 是 0.15.0 版");
    let rules = RulesDir::new();
    build_all_in(&[&waddles::MOD], &Env { rules_dir: rules.path().to_path_buf() }, &jars).expect("waddles 启动成功")
}

/// 像游戏启动那样装全局的模组 jar 表（只留模组列表 `[waddles]` 里的）和带 waddles 的全局注册表，一个测试二进制只装一次；
/// 返回全局的 jar 表。装不上时 panic，写明原因。
fn setup() -> &'static Jars {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    let dir = mods_dir();
    let r = DONE.get_or_init(|| {
        let mut jars = Jars::scan(&dir).map_err(|e| format!("扫 {} 失败：{e}", dir.display()))?;
        jars.check(&["waddles"], &[("waddles", "0.15.0")]);
        match jars.by_mod("waddles") {
            Some(j) if j.version == "0.15.0" => {}
            Some(j) => return Err(format!("前提：run/mods 里的 Waddles jar 应是 0.15.0 版，实际是 {}", j.version)),
            None => return Err(format!("{} 里应认出模组 waddles", dir.display())),
        }
        modjar::install(jars).map_err(|e| format!("装不上模组 jar 表：{e}"))?;
        modtest::install_mods(&[&waddles::MOD]).map_err(|e| format!("装不上带 waddles 的注册表：{e}"))
    });
    if let Err(e) = r {
        panic!("{e}");
    }
    modjar::get()
}

/// 原版 jar + 全局模组 jar 表（[`setup`] 装的）的读取器。找不到本机的原版 jar 时 panic。
fn game_jar() -> Jar {
    let jars = setup();
    let p = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），翻译表的底和平面物品的父模型在里面");
    Jar::open(&p).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(jars)
}

/// 刷怪蛋在注册表里的背包编号（要先 [`setup`]）。
fn egg_id() -> world::BlockId {
    world::reg().item(EGG).unwrap_or_else(|| panic!("注册表里应有物品 {EGG}"))
}

fn penguin_of(built: &Built) -> Kind {
    built.entities.iter().find(|t| t.spec.name == PENGUIN).map(|t| t.kind).expect("启动后注册了企鹅类型")
}

// waddles / 自然生成 / 寒冷带的名单多了企鹅；mod-worldgen / 生成项的群系修改器 / Waddles 的修改器不受影响
#[test]
fn cold_band_list_gains_penguin() {
    let log = world::log::Capture::start();
    let built = boot();
    assert!(!log.has("add_penguin_spawn"), "不应有关于 Waddles 群系修改器的警告：{:?}", log.lines());
    let k = penguin_of(&built);
    let table = built.spawns.as_ref().expect("有 Waddles jar 时应建出自然生成名单（群系修改器加了企鹅）");
    let mut want: Vec<(Kind, u32)> = builtin_locals(Band::Cold).to_vec();
    assert_eq!(want.len(), 5, "前提：寒冷带原有 5 项");
    want.push((k, 10));
    assert_eq!(table.list(Band::Cold), want.as_slice(), "寒冷带的名单应是原有 5 项后面多一项企鹅、权重 10");
    assert_eq!(table.herd(k), Some([1, 4]), "企鹅一群应是 1～4 只");
    for b in Band::ALL.into_iter().filter(|&b| b != Band::Cold) {
        let list = table.list(b);
        assert!(!list.iter().any(|&(x, _)| x == k), "{b:?} 带的名单里不应有企鹅：{list:?}");
    }
}

// waddles / 模组和资源 / 刷怪蛋的名字从 jar 的语言文件来
#[test]
fn spawn_egg_name_from_jar_lang() {
    let jar = game_jar();
    let r = world::reg();
    let it = r.item_of(egg_id()).unwrap_or_else(|| panic!("{EGG} 应是注册表里的物品"));
    // 26.3 Item.getDescriptionId：Util.makeDescriptionId("item", id)
    let key = format!("item.{}.{}", it.ident.namespace(), it.ident.path().replace('/', "."));
    assert_eq!(key, "item.waddles.adelie_penguin_spawn_egg", "前提：{EGG} 的翻译键");
    for (code, want) in [("zh_cn", "阿德利企鹅刷怪蛋"), ("en_us", "Adélie Penguin Spawn Egg")] {
        let table = assets::resource::lang(&jar, code);
        let shown = table.get(&key).map_or(key.as_str(), String::as_str);
        assert_eq!(shown, want, "语言 {code} 时 {EGG} 的显示名");
    }
}

// waddles / 模组和资源 / 刷怪蛋的图标从 jar 来
#[test]
fn spawn_egg_icon_from_jar() {
    let jar = game_jar();
    // 前提：jar 里的那张贴图是 16×16
    let png = modjar::get()
        .by_mod("waddles")
        .and_then(|j| j.read("assets/waddles/textures/item/adelie_penguin_spawn_egg.png"))
        .expect("Waddles jar 里应有 assets/waddles/textures/item/adelie_penguin_spawn_egg.png");
    let img = assets::decode_png(&png).unwrap_or_else(|e| panic!("jar 里的刷怪蛋贴图解不开：{e}"));
    assert_eq!((img.width, img.height), (16, 16), "前提：jar 里的刷怪蛋贴图是 16×16");

    // 烘焙全部方块和物品；额外点名 jar 里的那张和缺失贴图，拿到它们在 16×16 贴图数组里的层号
    const MISSING: &str = "missingno";
    let baked = assets::bake::bake(&jar, &[EGG_TEXTURE.to_string(), MISSING.to_string()]).unwrap_or_else(|e| panic!("烘焙失败：{e:?}"));
    let want = baked.extra.get(EGG_TEXTURE).unwrap_or_else(|| panic!("jar 里的贴图 {EGG_TEXTURE} 应读得到（烘焙结果的额外贴图里没有它）")).0;
    let missing = baked.extra.get(MISSING).expect("缺失贴图应在额外贴图里").0;
    assert_eq!(want & world::visual::BIG, 0, "{EGG_TEXTURE} 应放在 16×16 的贴图数组里（16×16 的图）");
    assert_ne!(want, missing, "{EGG_TEXTURE} 不应是缺失贴图");

    // 烘出来的刷怪蛋：平面物品，一层贴图，就是 jar 里的那张
    let look = baked.visuals.item(egg_id()).unwrap_or_else(|| panic!("烘焙结果里应有 {EGG} 的外观"));
    let layers: Vec<u32> = look.flat.iter().map(|f| f.0).collect();
    assert_eq!(layers, vec![want], "{EGG} 的图标应只用 jar 里的贴图 {EGG_TEXTURE}（层 {want}；缺失贴图是层 {missing}）");
    assert!(!look.quads.is_empty(), "{EGG} 的外观应有面（平面物品按贴图挤出厚度）");
}
