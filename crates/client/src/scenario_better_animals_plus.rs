//! 场景测试：能力 better-animals-plus（openspec 变更 better-animals-plus-mod）里画面的那些：十二种动物的模型、贴图、眼睛。
//!
//! 每个测试在子进程里装上这个模组和它自带的资源（[`installed`]）；画一帧、取顶点的办法和 `scenario_vanilla_animal_models` 一样。

use sim::mob::{Kind, flag};

use super::scenario_vanilla_animal_models::{draw, mob, points, span};
use crate::mobs::Herd;
use crate::testkit::with_mods;

const ID: &str = "betteranimalsplus";

/// 名字、花色数、不同的贴图一共几张（成体、幼体、驯服的、夜里的）、成体和幼体大约几格高。
const ANIMALS: [(&str, u8, usize); 12] = [
    ("deer", 4, 5),
    ("reindeer", 4, 4),
    ("gazelle", 5, 5),
    ("boar", 3, 4),
    ("brownbear", 1, 2),
    ("blackbear", 2, 4),
    ("feralwolf", 6, 12),
    ("coyote", 1, 2),
    ("badger", 3, 3),
    ("squirrel", 3, 3),
    ("pheasant", 2, 3),
    ("turkey", 4, 5),
];

fn installed(test: &str, body: impl FnOnce()) {
    let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
    with_mods(test, &[m], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled(ID, modlist::resources(ID).expect("应自带贴图"));
        modjar::install(jars).expect("装得上");
        body();
    });
}

fn kind(name: &str) -> Kind {
    Kind::named(&format!("{ID}:{name}")).unwrap_or_else(|| panic!("没有 {name}"))
}

macro_rules! here {
    ($n:literal) => {
        concat!(module_path!(), "::", $n)
    };
}

// better-animals-plus / 模型和贴图 / 站在地上
#[test]
fn stands_on_the_ground() {
    installed(here!("stands_on_the_ground"), || {
        let (mut herd, models) = Herd::load_shared();
        for (name, coats, _) in ANIMALS {
            for v in 0..coats {
                let mut tall = [0.0; 2];
                for (k, baby) in [false, true].into_iter().enumerate() {
                    let mut m = mob(kind(name), baby, flag::TAME);
                    m.variant = v;
                    let f = draw(&mut herd, &m);
                    assert_eq!(f.mobs.len(), 1, "{name} 花色 {v} 幼体 {baby}：驯服了的只画身体");
                    let p = points(&f, &models, 0);
                    assert!(p.iter().all(|p| p.is_finite()));
                    let (lo, hi) = span(&p);
                    assert!(lo.y > -0.15 && lo.y < 0.1, "{name} 花色 {v} 幼体 {baby}：脚应踩在地上，在 {}", lo.y);
                    tall[k] = hi.y;
                }
                assert!(tall[1] < tall[0] * 0.75, "{name} 花色 {v}：幼体矮，{tall:?}");
            }
        }
    });
}

// better-animals-plus / 模型和贴图 / 贴图都有
#[test]
fn every_skin_is_bundled() {
    installed(here!("every_skin_is_bundled"), || {
        let log = world::log::Capture::start();
        let (mut herd, _) = Herd::load_shared();
        assert!(!log.lines().iter().any(|l| l.contains(ID)), "自带的贴图都该读得到：{:?}", log.lines());
        for (name, coats, want) in ANIMALS {
            let mut seen = std::collections::HashSet::new();
            for v in 0..coats {
                for (baby, flags) in [(false, 0), (true, 0), (false, flag::TAME), (false, flag::PROWL)] {
                    let mut m = mob(kind(name), baby, flags);
                    m.variant = v;
                    seen.insert(draw(&mut herd, &m).mobs[0].uv.map(|x| x as u32));
                }
            }
            assert_eq!(seen.len(), want, "{name}");
        }
        assert!(log.lines().iter().all(|l| !l.contains("没声明过")), "{:?}", log.lines());
    });
}

// better-animals-plus / 模型和贴图 / 夜里发亮的眼睛
#[test]
fn eyes_glow() {
    installed(here!("eyes_glow"), || {
        let (mut herd, _) = Herd::load_shared();
        // 每个实例：是不是全亮的那一层
        let mut layers = |name, flags| draw(&mut herd, &mob(kind(name), false, flags)).mobs.iter().map(|i| i.info[1] != 0).collect::<Vec<_>>();
        assert_eq!(layers("feralwolf", 0), [false, true], "没驯服的野狼眼睛发亮");
        assert_eq!(layers("feralwolf", flag::TAME), [false]);
        assert_eq!(layers("coyote", 0), [false], "郊狼白天不亮");
        assert_eq!(layers("coyote", flag::PROWL), [false, true]);
    });
}
