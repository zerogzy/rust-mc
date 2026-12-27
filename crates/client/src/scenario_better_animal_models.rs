//! 场景测试：能力 better-animal-models（openspec 变更 better-animal-models-mod）：装上 Better Animal Models 时，
//! 牛猪羊鸡狼狐猫用它的模型、贴图和动作。
//!
//! 每个测试在子进程里装上这个模组和它自带的贴图（[`installed`]）；画一帧、取顶点的办法和 `scenario_vanilla_animal_models` 一样。
//! 高低的预期值是从 `data/models.txt` 另外用一段 Python 照 `ModelPart.translateAndRotate` 算出来的。

use sim::mob::{Kind, flag};

use crate::mobs::Herd;
use super::scenario_vanilla_animal_models::{draw, mob, points, span};
use crate::testkit::with_mods;
use crate::vanilla_mobs::KINDS;

const ID: &str = "betteranimalmodels";

fn installed(test: &str, body: impl FnOnce()) {
    let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
    with_mods(test, &[m], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled(ID, modlist::resources(ID).expect("应自带贴图"));
        modjar::install(jars).expect("装得上");
        body();
    });
}

macro_rules! here {
    ($n:literal) => {
        concat!(module_path!(), "::", $n)
    };
}

// better-animal-models / 换掉模型和贴图 / 站着的样子
#[test]
fn stands_on_the_ground() {
    installed(here!("stands_on_the_ground"), || {
        let (mut herd, models) = Herd::load_shared();
        let rows = [(Kind::Cow, 27.897, 13.948), (Kind::Pig, 16.891, 8.446), (Kind::Sheep, 22.443, 11.222), (Kind::Chicken, 18.381, 8.272), (Kind::Wolf, 21.463, 10.732), (Kind::Fox, 16.774, 8.387), (Kind::Cat, 12.043, 6.022)];
        for (k, adult, baby) in rows {
            for (small, want) in [(false, adult), (true, baby)] {
                let f = draw(&mut herd, &mob(k, small, flag::SHEARED));
                assert_eq!(f.mobs.len(), 1, "{k:?} 幼体 {small}：只有身体");
                // 剪了的羊毛缩成一个点，不算
                let p: Vec<_> = points(&f, &models, 0).chunks_exact(4).filter(|q| q.iter().any(|v| *v != q[0])).flatten().copied().collect();
                let (lo, hi) = span(&p);
                assert!((hi.y * 16.0 - want).abs() < 0.02, "{k:?} 幼体 {small}：应高 {want} 像素，是 {}", hi.y * 16.0);
                assert!(lo.y * 16.0 > -0.8 && lo.y < 0.01, "{k:?} 幼体 {small}：脚应踩在地上，在 {}", lo.y * 16.0);
            }
        }
    });
}

// better-animal-models / 换掉模型和贴图 / 贴图都有
#[test]
fn every_skin_is_bundled() {
    installed(here!("every_skin_is_bundled"), || {
        let log = world::log::Capture::start();
        let (mut herd, _) = Herd::load_shared();
        assert!(!log.lines().iter().any(|l| l.contains(ID)), "自带的贴图都该读得到：{:?}", log.lines());
        let mut seen = std::collections::HashSet::new();
        for k in KINDS {
            for v in 0..k.spec().variants.max(1) {
                for flags in [0, flag::TAME, flag::SLEEP] {
                    let mut m = mob(k, false, flags);
                    m.variant = v;
                    seen.insert(draw(&mut herd, &m).mobs[0].uv.map(|x| x as u32));
                }
            }
        }
        // 牛、猪、羊、鸡各 1，狼 2（野的、驯服的），狐狸 4，猫 11
        assert_eq!(seen.len(), 4 + 2 + 4 + 11, "每个花色各用一张：{seen:?}");
        assert!(log.lines().iter().all(|l| !l.contains("没声明过")), "{:?}", log.lines());
    });
}

// better-animal-models / 换掉模型和贴图 / 羊毛和项圈
#[test]
fn wool_and_collars() {
    installed(here!("wool_and_collars"), || {
        let (mut herd, _) = Herd::load_shared();
        let mut tints = |k, flags| {
            let mut m = mob(k, false, flags);
            m.color = 14;
            draw(&mut herd, &m).mobs.iter().map(|i| [0, 1, 2].map(|c| (i.tint[c] * 255.0).round() as u32)).collect::<Vec<_>>()
        };
        let (skin, red) = ([255; 3], [0xB0, 0x2E, 0x26]);
        assert_eq!(tints(Kind::Sheep, 0), [skin, red.map(|x| (x as f32 * 0.75).round() as u32)]);
        assert_eq!(tints(Kind::Sheep, flag::SHEARED), [skin]);
        for k in [Kind::Wolf, Kind::Cat] {
            assert_eq!(tints(k, 0), [skin]);
            assert_eq!(tints(k, flag::TAME), [skin, red]);
        }
    });
}

// better-animal-models / 照原件摆姿势 / 坐、睡、躺、吃草
#[test]
fn poses() {
    installed(here!("poses"), || {
        let (mut herd, models) = Herd::load_shared();
        let mut size = |k, flags, eat| {
            let mut m = mob(k, false, flags);
            m.eat = eat;
            let (lo, hi) = span(&points(&draw(&mut herd, &m), &models, 0));
            [lo.y * 16.0, hi.y * 16.0]
        };
        // 驯服的狼八成大，驯服的猫再乘九成；狐狸坐着沉 0.2 格、睡着沉 0.5 格
        let rows = [
            (Kind::Wolf, flag::TAME | flag::SIT, [0.111, 22.693]),
            (Kind::Fox, flag::SIT, [-2.635, 15.697]),
            (Kind::Cat, flag::TAME | flag::SIT, [0.560, 12.609]),
            (Kind::Cat, flag::TAME | flag::LIE, [3.916, 11.463]),
        ];
        for (k, flags, want) in rows {
            let got = size(k, flags, 0);
            assert!((0..2).all(|i| (got[i] - want[i]).abs() < 0.02), "{k:?} {flags:#x}：应在 {want:?}，在 {got:?}");
        }
        assert!(size(Kind::Fox, flag::SLEEP, 0)[1] < 8.1, "睡着的狐狸蜷着");
        assert!(size(Kind::Sheep, flag::SHEARED, 20)[1] < size(Kind::Sheep, flag::SHEARED, 0)[1] - 2.0, "羊低头吃草");
    });
}

// better-animal-models / 鸡笼 / 笼里的鸡
#[test]
fn caged_chicken() {
    installed(here!("caged_chicken"), || {
        let (mut herd, models) = Herd::load_shared();
        let mut m = mob(Kind::Chicken, false, 0);
        m.stand = 1.0;
        let hi = span(&points(&draw(&mut herd, &m), &models, 0)).1.y * 16.0;
        assert!((hi - 18.381 * 0.7).abs() < 0.02, "笼里的缩成七成，高 {hi}");
        let px = herd.portrait(Kind::Chicken, 64, 64, 29.0, [0.0; 2]);
        let drawn = px.chunks_exact(4).filter(|p| p[3] != 0).count();
        assert!((100..64 * 64).contains(&drawn), "界面里应画出一只鸡，{drawn} 个像素");
        assert!(px != herd.portrait(Kind::Chicken, 64, 64, 29.0, [1.0, 0.0]), "跟着鼠标转");
    });
}
