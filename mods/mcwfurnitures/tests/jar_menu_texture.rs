//! 场景测试：试点 Macaw 家具的界面和贴图（openspec 变更 mod-menus，规格 `mod-menus`「试点 Macaw 家具的菜单和界面」）。
//!
//! 单独成一个程序：全局模组 jar 表和注册表一个进程只能装一次，这里要装真的家具 jar。
//!
//! 要读本机 `run/mods/` 里的家具 jar（只读），找不到直接失败。同一条需求的其余场景在 `scenario_mod_menus_pilot.rs`。

use modapi::client::menu::MenuScreens;
use modapi::{Env, MenuTypes};
use modtest::RulesDir;
use modtest::modjar::{self, Jars};

/// 家具 jar 的文件名（mod-resources「不随程序分发」）。
const JAR: &str = "mcw-furniture-3.4.2-mc26.3neoforge.jar";
const MENU: &str = "mcwfurnitures:example_chest";

/// 本机 `run/mods/` 目录；家具 jar 不在里面时 panic。
fn mods_dir() -> std::path::PathBuf {
    // 本 crate 在 mods/mcwfurnitures
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let dir = root.join("run").join("mods");
    if !dir.join(JAR).is_file() {
        panic!("缺家具模组的 jar：把 {JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display());
    }
    dir
}

/// PNG 文件头里的宽高（IHDR，大端）。
fn png_size(b: &[u8]) -> (u32, u32) {
    assert!(b.len() >= 24, "文件太短，不是 PNG：{} 字节", b.len());
    assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n", "应是 PNG 文件");
    assert_eq!(&b[12..16], b"IHDR", "PNG 第一块应是 IHDR");
    let n = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    (n(16), n(20))
}

// mod-menus / 试点 Macaw 家具的菜单和界面 / 界面和贴图
#[test]
fn 界面和贴图() {
    let mut jars = Jars::scan(&mods_dir()).unwrap_or_else(|e| panic!("扫 run/mods 失败：{e}"));
    jars.check(&["mcwfurnitures"], &[("mcwfurnitures", "3.4.2")]);
    modjar::install(jars).unwrap_or_else(|e| panic!("装不上模组 jar 表：{e}"));
    modtest::install_mods(&[&mcwfurnitures::MOD]).unwrap_or_else(|e| panic!("装不上家具模组：{e}"));
    let rules = RulesDir::new();
    let hooks = modapi::build(&[&mcwfurnitures::MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}"));

    let key = MenuTypes::of(&hooks).by_name(MENU).unwrap_or_else(|| panic!("查不到菜单类型 {MENU}"));
    let screen = MenuScreens::get(&hooks, key).unwrap_or_else(|| panic!("{MENU} 没有注册界面"));
    assert_eq!(screen.texture, "mcwfurnitures:textures/gui/generic_27.png", "背景贴图");
    assert_eq!(screen.size, (176, 166), "界面宽高");
    assert_eq!(screen.texture_size, (256, 256), "界面里写的贴图宽高");

    // 按界面里写的贴图名去 jar 里找
    let (ns, path) = screen.texture.split_once(':').expect("贴图名带命名空间");
    let file = format!("assets/{ns}/{path}");
    let jar = modjar::get().by_mod("mcwfurnitures").expect("run/mods 里应认出家具模组");
    let png = jar.read(&file).unwrap_or_else(|| panic!("{} 里没有 {file}", jar.file_name));
    assert_eq!(png_size(&png), (256, 256), "{file} 的宽高");
}
