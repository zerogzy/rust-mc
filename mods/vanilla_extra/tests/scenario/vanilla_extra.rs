//! 场景测试：vanilla-extra（openspec 变更 vanilla-extra-mobs，specs/vanilla-extra/spec.md），不读官方 jar 的。

use modtest::{Game, RulesDir};
use sim::mob::Kind;

use modtest::sim;

/// 四种怪物。
const MOBS: [&str; 4] = ["creeper", "skeleton", "spider", "zombie"];

/// 装上 `vanilla_extra`（一个进程只装一次）。官方 jar 的路径也在这里给，有没有都行：读它的测试在 `vanilla_extra_jar`。
pub fn setup() {
    modjar::set_official(assets::find_jar(None));
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
}

pub fn kind(name: &str) -> Kind {
    setup();
    Kind::named(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("按全名查得到 minecraft:{name}"))
}

/// 只装 `vanilla_extra` 的一局；规则目录随返回值一起活着。
pub fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let g = Game::new(&[&vanilla_extra::MOD], rules.path()).expect("vanilla_extra 启动成功");
    (g, rules)
}

// vanilla-extra / 开关 / 放开关文件（注册了什么；开关文件本身在 modload 的场景测试 mods_folder）
#[test]
fn registers_vanilla_names() {
    setup();
    let r = world::reg();
    for name in MOBS {
        let k = kind(name);
        assert_eq!(k.spec().name, format!("minecraft:{name}"), "存档名");
        let egg = format!("{name}_spawn_egg");
        let item = r.item(&format!("minecraft:{egg}")).unwrap_or_else(|| panic!("没有 {egg}"));
        assert_eq!(r.item(&egg), Some(item), "不写命名空间的就是原版的");
        assert_eq!(r.item_of(item).unwrap().name, egg, "原版物品在注册表里是短名");
        assert_eq!(Kind::of_spawn_egg(&egg), Some(k), "{egg} 放的是 {name}");
    }
    for name in ["bow", "arrow"] {
        let item = r.item(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("没有 {name}"));
        assert_eq!(r.item_ident(item).unwrap().as_str(), format!("minecraft:{name}"));
        assert!(r.tabs[6].iter().any(|&k| r.items[k as usize].name == name), "{name} 在战斗用品页");
    }
}
