//! 场景测试：能力 vanilla-animal-models（openspec 变更 vanilla-animal-models）：没装 Better Animal Models 时，
//! 牛猪羊鸡狼狐猫照原版画。
//!
//! 装哪些老模组一个进程只能定一次，别的测试是全装着的，所以每个测试都在子进程里跑，开头先定成一个都不装（[`vanilla`]）。
//! 名字以 `jar_` 开头的要读本机的原版 jar，找不到就失败；其余的没有 jar 时贴图是紫黑格子，不影响结果。

use glam::{DVec3, Mat4, Vec3};
use sim::mob::{Kind, Mob, flag};

use crate::mobs::Herd;
use crate::vanilla_mobs::{KINDS, content};
use crate::testkit::in_child;

fn vanilla(test: &str, body: impl FnOnce()) {
    in_child(test, || {
        world::old::choose(&[]).expect("子进程里先定成一个都不装");
        body();
    });
}

fn mob(kind: Kind, baby: bool, flags: u32) -> Mob {
    let mut m = Mob::default();
    (m.kind, m.flags, m.id, m.on_ground, m.peck) = (kind, flags, 1, true, 100);
    m.pos = DVec3::new(0.0, 0.0, -4.0);
    m.old = m.pos;
    m.age = if baby { -24000 } else { 0 };
    m.health = m.max_hp();
    m
}

fn draw(herd: &mut Herd, m: &Mob) -> gfx::MobFrame {
    let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
    herd.frame(std::iter::once(m), &[], DVec3::ZERO, &cam, 1.0, 0.0, false, true, |_, _, _| (15, 0))
}

fn mat(r: &gfx::Rows) -> Mat4 {
    Mat4::from_cols_array_2d(&[r[0], r[1], r[2], [0.0, 0.0, 0.0, 1.0]]).transpose()
}

/// 画出来的顶点（世界里的格，动物在原点）：第 `n` 个实例。
fn points(f: &gfx::MobFrame, models: &gfx::MobModels, n: usize) -> Vec<Vec3> {
    let d = f.draws.iter().find(|d| (d.first as usize..(d.first + d.count) as usize).contains(&n)).expect("每个实例都有一次绘制");
    let i = &f.mobs[n];
    let root = mat(&i.root);
    let at = |b: &[u8], i: usize| f32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let faces = &models.vertices[d.first_quad as usize * 96..(d.first_quad + d.quads) as usize * 96];
    faces.chunks_exact(24).map(|v| (root * mat(&f.bones[i.info[0] as usize + v[23] as usize])).transform_point3(Vec3::new(at(v, 0), at(v, 4), at(v, 8)) / 16.0) + Vec3::Z * 4.0).collect()
}

/// 最矮、最高、最左右、最前后。
fn span(p: &[Vec3]) -> (Vec3, Vec3) {
    (p.iter().copied().reduce(Vec3::min).unwrap(), p.iter().copied().reduce(Vec3::max).unwrap())
}

macro_rules! here {
    ($n:literal) => {
        concat!(module_path!(), "::", $n)
    };
}

// vanilla-animal-models / 照原版的模型画 / 站着的样子
#[test]
fn stands_like_vanilla() {
    vanilla(here!("stands_like_vanilla"), || {
        let (mut herd, models) = Herd::load(None);
        // 高（格）照 26.3 的模型算：最高的方块顶到 24.016 像素的距离 ÷ 16
        let tall = [(Kind::Cow, 25.0, 16.0), (Kind::Pig, 16.0, 10.0), (Kind::Sheep, 22.0, 13.0), (Kind::Chicken, 15.0, 6.0), (Kind::Wolf, 15.5, 10.99), (Kind::Fox, 11.5, 10.0)];
        for (k, adult, baby) in tall {
            for (small, h) in [(false, adult), (true, baby)] {
                let mut m = mob(k, small, flag::SHEARED);
                m.color = 0;
                let f = draw(&mut herd, &m);
                assert_eq!(f.mobs.len(), 1, "{k:?} 幼体 {small}：只有身体");
                let (lo, hi) = span(&points(&f, &models, 0));
                assert!((lo.y - 0.001).abs() < 0.01, "{k:?} 幼体 {small}：脚应踩在地上，在 {}", lo.y);
                assert!((hi.y * 16.0 - h).abs() < 0.1, "{k:?} 幼体 {small}：应高 {h} 像素，是 {}", hi.y * 16.0);
            }
        }
        // 猫缩成八成
        let (lo, hi) = span(&points(&draw(&mut herd, &mob(Kind::Cat, false, 0)), &models, 0));
        assert!((lo.y.abs() < 0.01) && (hi.y * 16.0 - 12.0 * 0.8).abs() < 0.1, "猫：{} 到 {}", lo.y, hi.y * 16.0);
    });
}

// vanilla-animal-models / 照原版的模型画 / 走路
#[test]
fn legs_swing_in_pairs() {
    vanilla(here!("legs_swing_in_pairs"), || {
        let (mut herd, models) = Herd::load(None);
        let mut m = mob(Kind::Cow, false, 0);
        (m.stride, m.stride_o, m.walk) = (0.5, 0.5, 0.5); // walk - stride × (1 - pt) = 0：摆到头
        let p = points(&draw(&mut herd, &m), &models, 0);
        let still = points(&draw(&mut herd, &mob(Kind::Cow, false, 0)), &models, 0);
        // 腿长 12 像素，转 1.4 × 0.5 弧度；牛朝 +z 站着，右边是 -x。取每条腿最低的一圈看前后挪了多少
        let foot = |v: &[Vec3], x: f32, z: f32| {
            let near: Vec<usize> = (0..still.len()).filter(|&i| still[i].y < 0.01 && still[i].x * x > 0.0 && still[i].z * z > 0.0).collect();
            near.iter().map(|&i| v[i].z).sum::<f32>() / near.len() as f32
        };
        let moved = |x, z| foot(&p, x, z) - foot(&still, x, z);
        let want = 0.7f32.sin() * 12.0 / 16.0;
        let all = [(-1.0, -1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0)].map(|(x, z)| moved(x, z));
        assert!(all.iter().all(|d| (d.abs() - want).abs() < 0.02), "每条腿应挪 {want}：{all:?}");
        assert!(all[0] * all[1] > 0.0 && all[2] * all[3] > 0.0 && all[0] * all[2] < 0.0, "对角的两条一起动：{all:?}");
    });
}

// vanilla-animal-models / 羊毛和项圈 / 染过色的羊
#[test]
fn wool_and_collars() {
    vanilla(here!("wool_and_collars"), || {
        let (mut herd, models) = Herd::load(None);
        let mut tints = |k, baby, flags, color| {
            let mut m = mob(k, baby, flags);
            m.color = color;
            let f = draw(&mut herd, &m);
            assert!(f.mobs.iter().all(|i| i.root == f.mobs[0].root), "外加的层和身体摆在一处");
            f.mobs.iter().map(|i| [0, 1, 2].map(|c| (i.tint[c] * 255.0).round() as u32)).collect::<Vec<_>>()
        };
        const SKIN: [u32; 3] = [255; 3];
        // 红色染料是 B02E26，羊毛是它的四分之三（取整）
        let red = [0xB0 * 3 / 4, 0x2E * 3 / 4, 0x26 * 3 / 4];
        assert_eq!(tints(Kind::Sheep, false, 0, 0), [SKIN, [0xE6; 3]], "白羊没有底毛");
        let mut got = tints(Kind::Sheep, false, 0, 14);
        got.sort();
        assert_eq!(got, [red, red, SKIN], "红羊有底毛和羊毛");
        assert_eq!(tints(Kind::Sheep, false, flag::SHEARED, 14).len(), 2, "剪了毛还有底毛");
        assert_eq!(tints(Kind::Sheep, true, 0, 14).len(), 2, "小羊没有底毛");
        for k in [Kind::Wolf, Kind::Cat] {
            assert_eq!(tints(k, false, 0, 14), [SKIN], "野的没有项圈");
            assert_eq!(tints(k, false, flag::TAME, 14), [SKIN, [0xB0, 0x2E, 0x26]], "{k:?} 的项圈是染料的颜色");
            assert_eq!(tints(k, true, flag::TAME, 14).len(), 2);
        }
        assert!(!models.vertices.is_empty());
    });
}

// vanilla-animal-models / 坐、睡、躺、吃草 / 各种姿势
#[test]
fn poses() {
    vanilla(here!("poses"), || {
        let (mut herd, models) = Herd::load(None);
        let mut shape = |k, baby, flags, eat| {
            let mut m = mob(k, baby, flags);
            m.eat = eat;
            let p = points(&draw(&mut herd, &m), &models, 0);
            assert!(p.iter().all(|v| v.is_finite()));
            // 不画的部件（睡着的狐狸的腿）整块缩成一个点，不算
            p.chunks_exact(4).filter(|q| q.iter().any(|v| *v != q[0])).flatten().map(|v| *v * 16.0).collect::<Vec<_>>()
        };
        for k in [Kind::Wolf, Kind::Fox, Kind::Cat] {
            for baby in [false, true] {
                let (stand, sit) = (shape(k, baby, flag::TAME, 0), shape(k, baby, flag::TAME | flag::SIT, 0));
                // 原版的狼坐下时头不动，所以看挪得最多的一点，不看高度
                let moved = stand.iter().zip(&sit).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
                let low = span(&sit).0.y;
                assert!(low > -2.5 && moved > 3.0, "{k:?} 幼体 {baby}：坐下应和站着不一样，也不陷进地里：最低 {low}，最多挪了 {moved}");
            }
        }
        // 照 `setSittingPose` 手算的最低点：狼是转了 45 度的身体的下角，狐狸是尾巴尖，原版就低过地面一点
        for (k, want) in [(Kind::Wolf, -1.055), (Kind::Fox, -2.27)] {
            let low = span(&shape(k, false, flag::TAME | flag::SIT, 0)).0.y;
            assert!((low - want).abs() < 0.01, "{k:?} 坐着的最低点应在 {want}，在 {low}");
        }
        let mut size = |k, baby, flags, eat| span(&shape(k, baby, flags, eat));
        // 睡着的狐狸不画腿，侧躺着：矮了
        let (stand, sleep) = (size(Kind::Fox, false, 0, 0), size(Kind::Fox, false, flag::SLEEP, 0));
        assert!(sleep.1.y < stand.1.y - 1.0, "{} {}", sleep.1.y, stand.1.y);
        // 躺着的猫整只侧过来：宽度换成原来的高度方向
        let (stand, lie) = (size(Kind::Cat, false, 0, 0), size(Kind::Cat, false, flag::LIE, 0));
        assert!(lie.1.y - lie.0.y < stand.1.y - stand.0.y && lie.1.x - lie.0.x > (stand.1.x - stand.0.x) * 1.5, "{lie:?} {stand:?}");
        // 羊低头吃草：头往下 9 像素
        let (up, down) = (size(Kind::Sheep, false, flag::SHEARED, 0).1.y, size(Kind::Sheep, false, flag::SHEARED, 20).1.y);
        assert!(up - down > 3.0, "{up} {down}");
    });
}

// vanilla-animal-models / 装上 Better Animal Models / 用它的模型
#[test]
fn mod_models_come_back() {
    in_child(here!("mod_models_come_back"), || {
        world::old::choose(&["betteranimalmodels"]).unwrap();
        let (herd, _) = Herd::load(None);
        assert!(herd.modded().is_none(), "这时不该有原版的模型");
    });
}

/// 每种动物、每个花色用到的贴图原版 jar 里都有，大小和模型的一样（对不上时贴图会错位）。
#[test]
fn jar_every_texture_is_there() {
    vanilla(here!("jar_every_texture_is_there"), || {
        let mut jar = assets::Jar::open(&crate::paths::jar().expect("找不到本机的原版 26.3 客户端 jar")).expect("打得开");
        let c = content();
        for (ty, make) in &c.renderers {
            let find = |at: &modapi::client::model::ModelLayerLocation| c.layer(at).map(|f| f());
            let r = make(&mut modapi::client::entity::EntityRendererContext::new(&find, ty.id)).expect("建得出来");
            assert!(!r.textures().is_empty());
            for t in r.textures() {
                let img = assets::decode_png(&jar.read(&format!("assets/minecraft/{}", t.path())).unwrap_or_else(|e| panic!("{e}"))).unwrap();
                let name = format!("{}{}", ty.id.path(), if t.path().contains("_baby") { "_baby" } else { "" });
                let def = c.layers.iter().find(|l| l.0.to_string().contains(&format!(":{name}#main"))).unwrap_or_else(|| panic!("没有层 {name}")).1();
                assert_eq!((img.width, img.height), (def.tex_width, def.tex_height), "{t}");
            }
        }
        assert_eq!(c.renderers.len(), KINDS.len());
    });
}

// vanilla-animal-models / 换资源包时动物跟着换 / 换上带动物贴图的包：加载这一半（一帧里换上由视图 `packs:swap` 看）
#[test]
fn jar_pack_replaces_texture() {
    vanilla(here!("jar_pack_replaces_texture"), || {
        let dir = std::env::temp_dir().join(format!("rmc-test-animal-pack-{}", std::process::id()));
        let cow = dir.join("红牛/assets/minecraft/textures/entity/cow");
        std::fs::create_dir_all(&cow).unwrap();
        std::fs::write(dir.join("红牛/pack.mcmeta"), r#"{"pack":{"description":"测试","min_format":97,"max_format":97}}"#).unwrap();
        assets::write_png(&cow.join("cow_temperate.png"), 64, 64, &[255, 0, 0, 255].repeat(64 * 64)).unwrap();
        let found = assets::packs::discover(&dir);
        let ids: Vec<String> = found.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), 1);
        let path = crate::paths::jar().expect("找不到本机的原版 26.3 客户端 jar");
        let load = |s: assets::packs::Selection| {
            let mut jar = assets::Jar::open(&path).expect("打得开").with_packs(std::sync::Arc::new(s));
            Herd::load_from(None, Some(&mut jar)).1.skins.pixels
        };
        let (plain, red) = (load(Default::default()), load(assets::packs::Selection::pick(&ids, &found)));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(plain.len(), red.len());
        let changed: Vec<&[u8]> = plain.chunks_exact(4).zip(red.chunks_exact(4)).filter(|(a, b)| a != b).map(|(_, b)| b).collect();
        assert!(changed.len() > 1000 && changed.len() <= 64 * 64, "只该换牛那一张，换了 {} 个像素", changed.len());
        assert!(changed.iter().all(|p| *p == [255, 0, 0, 255]), "换上的是包里的颜色");
    });
}
