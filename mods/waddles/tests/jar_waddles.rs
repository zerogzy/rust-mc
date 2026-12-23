//! 读真实 jar 的测试：waddles（openspec 变更 mod-entities，specs/waddles/spec.md）。
//!
//! 读本机仓库 `run/mods/` 里的 Waddles jar（[`WADDLES_JAR`]，只读，不随程序分发）。jar 不在时测试失败（panic，信息里写明缺哪个
//! jar、找的是哪个目录），不许悄悄跳过：CI 上没有这个 jar，这个文件只在本机全量测试里跑。
//!
//! - jar 表用 `modjar::Jars::scan(run/mods)` 自己建，不装全局；名单用 `sim::hooks::build_all_in(.., &jars)` 建，不装全局注册表。
//! - 游戏的模组列表在 `crates/modlist`，waddles 还没加进去（第 10 组加），这里的模组列表用 `&[&waddles::MOD]`。
//!
//! 覆盖：需求「自然生成」的"寒冷带的名单多了企鹅"。以后别的读 jar 的场景也加在这个文件里。

use modtest::modjar::Jars;
use modtest::sim;
use modtest::RulesDir;
use sim::hooks::{Built, Env, build_all_in};
use sim::mob::Kind;
use sim::mob::kind::builtin_locals;
use sim::mob::types::Band;
use std::path::PathBuf;

/// 企鹅的种类名。
const PENGUIN: &str = "waddles:adelie_penguin";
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

fn penguin_of(built: &Built) -> Kind {
    built.entities.iter().find(|t| t.spec.name == PENGUIN).map(|t| t.kind).expect("启动后注册了企鹅类型")
}

// waddles / 自然生成 / 寒冷带的名单多了企鹅
#[test]
fn cold_band_list_gains_penguin() {
    let built = boot();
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
