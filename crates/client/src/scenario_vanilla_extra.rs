//! 场景测试：能力 vanilla-extra（openspec 变更 vanilla-extra-mobs）里画面的那些：四种怪物的模型、贴图、盔甲、手里的东西、火。
//!
//! 每个测试在子进程里装上这个模组。名字以 `jar_` 开头的要读本机的原版 jar，找不到就失败。

use glam::{DVec3, Mat4, Vec3};
use modapi::EquipmentSlot;
use sim::mob::{Kind, Mob, Mobs, flag};

use super::scenario_vanilla_animal_models::{points, span};
use crate::blockitem::Verts;
use crate::mobs::Herd;
use crate::testkit::with_mods;

const ID: &str = "vanilla_extra";
const NAMES: [&str; 4] = ["creeper", "skeleton", "spider", "zombie"];

fn installed(test: &str, body: impl FnOnce()) {
    let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
    with_mods(test, &[m], || {
        // 火和带电的光圈的贴图：只要登记在册，放在哪一层不要紧
        let sprites = ["block/fire_0", "block/fire_1", "entity/creeper/creeper_armor"].map(|n| (n.to_string(), (7, [1.0; 2])));
        crate::entities::SPRITES.first(sprites.into_iter().collect());
        body();
    });
}

fn kind(name: &str) -> Kind {
    Kind::named(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("没有 {name}"))
}

/// 放在相机前面 4 格的一只，朝着 +z。
fn one(name: &str, baby: bool) -> Mob {
    let mut mobs = Mobs::new(1);
    let id = mobs.spawn(kind(name), DVec3::new(0.0, 0.0, -4.0), baby, false);
    let m = mobs.get_mut(id).unwrap();
    (m.yaw, m.yaw_o, m.head, m.head_o) = (0.0, 0.0, 0.0, 0.0);
    m.clone()
}

fn draw(herd: &mut Herd, m: &Mob) -> (gfx::MobFrame, Verts) {
    let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
    let mut verts = Verts::default();
    let f = herd.frame(&mut verts, std::iter::once(m), &[], DVec3::ZERO, &cam, 1.0, 0.0, true, |_, _, _| (15, 0));
    (f, verts)
}

macro_rules! here {
    ($n:literal) => {
        concat!(module_path!(), "::", $n)
    };
}

// vanilla-extra / 外观和声音 / 画得出来
#[test]
fn jar_every_mob_has_a_look() {
    installed(here!("jar_every_mob_has_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        // 高（像素）照 26.3 的模型算
        for (name, baby, tall) in [("creeper", false, 26.0), ("skeleton", false, 32.5), ("spider", false, 13.0), ("zombie", false, 32.5), ("zombie", true, 15.15)] {
            assert!(herd.modded().has_renderer(kind(name)), "{name}");
            let (f, _) = draw(&mut herd, &one(name, baby));
            let (lo, hi) = span(&points(&f, &models, 0));
            assert!(lo.y > -0.15 && lo.y < 0.1, "{name} 幼体 {baby}：脚应踩在地上，在 {}", lo.y);
            assert!((hi.y * 16.0 - tall).abs() < 0.2, "{name} 幼体 {baby}：应高 {tall} 像素，是 {}", hi.y * 16.0);
        }
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra / 外观和声音 / 穿着的画在身上
#[test]
fn worn_armour_is_drawn() {
    installed(here!("worn_armour_is_drawn"), || {
        let (mut herd, _) = Herd::load_shared();
        let slots = [(EquipmentSlot::Feet, "boots"), (EquipmentSlot::Legs, "leggings"), (EquipmentSlot::Chest, "chestplate"), (EquipmentSlot::Head, "helmet")];
        for (name, baby) in [("zombie", false), ("zombie", true), ("skeleton", false)] {
            for (material, layers) in [("iron", 1), ("golden", 1), ("leather", 2)] {
                let mut m = one(name, baby);
                for (n, (slot, piece)) in slots.into_iter().enumerate() {
                    m.set_item_slot(slot, Some(sim::item::Stack::named(&format!("minecraft:{material}_{piece}"), 1).expect("有这件")));
                    let (f, _) = draw(&mut herd, &m);
                    assert_eq!(f.mobs.len(), 1 + (n + 1) * layers, "{name} 幼体 {baby}：身体加 {} 件 {material}", n + 1);
                    assert!(f.mobs.iter().all(|i| i.root == f.mobs[0].root), "盔甲和身体摆在一处");
                }
            }
        }
    });
}

// vanilla-extra / 外观和声音 / 快炸的苦力怕发白、带电的有光圈
#[test]
fn creeper_flashes_and_glows() {
    installed(here!("creeper_flashes_and_glows"), || {
        use vanilla_extra::creeper::CreeperData;
        let (mut herd, models) = Herd::load_shared();
        let mut m = one("creeper", false);
        let (calm, verts) = draw(&mut herd, &m);
        assert_eq!((calm.mobs[0].tint[3], verts.glass.len()), (0.0, 0));
        let wide = |f: &gfx::MobFrame| span(&points(f, &models, 0)).1.x;
        let before = wide(&calm);
        // 28 刻胀满；(swelling × 10) 是奇数时发白
        let d = m.data_mut::<CreeperData>().expect("苦力怕自己的字段");
        (d.old_swell, d.swell, d.powered) = (26, 26, true);
        let (f, verts) = draw(&mut herd, &m);
        let white = ((26.0f32 / 28.0) * 15.0).floor() / 15.0 * 0.75;
        assert!((f.mobs[0].tint[3] + white).abs() < 1e-5, "负的是变白：{}", f.mobs[0].tint[3]);
        assert!(wide(&f) > before * 1.2, "胀大了");
        assert_eq!(verts.glass.len(), 6 * 6 * 6, "六个零件、每个六个面");
        // 受伤的红盖过白
        m.hurt = 5;
        assert_eq!(draw(&mut herd, &m).0.mobs[0].tint[3], 0.3);
    });
}

// vanilla-extra / 外观和声音 / 着火的有火苗
#[test]
fn burning_mobs_show_flames() {
    installed(here!("burning_mobs_show_flames"), || {
        let (mut herd, _) = Herd::load_shared();
        let mut m = one("zombie", false);
        assert!(draw(&mut herd, &m).1.solid.is_empty());
        m.ignite(100);
        let v = draw(&mut herd, &m).1.solid;
        // 宽 0.6 × 1.4 = 0.84，高 1.95 ÷ 0.84 ÷ 0.45 = 5.2：六层
        assert_eq!(v.len(), 6 * 6);
        let top = v.iter().map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!((top - (1.4 + 5.0 * 0.45) * 0.84).abs() < 0.01, "最高的火苗在 {top}");
        assert!(v.iter().all(|v| v.light[1] == 1.0), "火自己是亮的");
    });
}

// vanilla-extra / 外观和声音 / 走路和举手
#[test]
fn zombies_reach_out() {
    installed(here!("zombies_reach_out"), || {
        let (mut herd, models) = Herd::load_shared();
        let mut reach = |name, flags| {
            let mut m = one(name, false);
            m.flags |= flags;
            span(&points(&draw(&mut herd, &m).0, &models, 0)).1.z * 16.0
        };
        // 僵尸平时就往前举着手，追人时举得更平；骷髅垂着手
        assert!(reach("zombie", 0) > 9.0);
        assert!(reach("zombie", flag::AGGRESSIVE) > 9.0);
        assert!(reach("skeleton", 0) < 5.0);
        assert!(reach("skeleton", flag::AGGRESSIVE) > 9.0, "没有弓的扑上来打");
    });
}

// vanilla-extra / 存档 / 存了再读
#[test]
fn saved_mobs_come_back_the_same() {
    installed(here!("saved_mobs_come_back_the_same"), || {
        use server::world::save::{LevelData, PlayerData, WorldData};
        use vanilla_extra::creeper::CreeperData;
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(hooks.clone());
        for (n, name) in NAMES.into_iter().enumerate() {
            let id = mobs.spawn(kind(name), DVec3::new(n as f64 * 3.0, 64.0, 0.5), name == "zombie", false);
            let m = mobs.get_mut(id).unwrap();
            m.health = 7.0 + n as f32;
            if name == "creeper" {
                let d = m.data_mut::<CreeperData>().unwrap();
                (d.powered, d.max_swell, d.explosion_radius) = (true, 20, 5);
            }
            if name == "skeleton" {
                m.set_item_slot(EquipmentSlot::MainHand, sim::item::Stack::named("minecraft:bow", 1));
            }
        }
        let p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        let w = WorldData::capture("", 7, 0.0, PlayerData::capture(&p, &Default::default()), &game::Drops::new(), LevelData::default(), &mobs);
        let w: WorldData = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        let mut back = Mobs::new(1);
        back.set_hooks(hooks);
        w.restore_mobs(&mut back);
        assert_eq!(back.list.len(), 4);
        let look = |m: &Mob| {
            let hand = m.item_by_slot(EquipmentSlot::MainHand).map(|s| s.name());
            let boom = m.data::<CreeperData>().map(|d| (d.powered, d.max_swell, d.explosion_radius));
            (m.kind, m.pos, m.health, m.baby(), hand, boom)
        };
        assert_eq!(back.list.iter().map(look).collect::<Vec<_>>(), mobs.list.iter().map(look).collect::<Vec<_>>());
        assert_eq!(look(&back.list[0]).5, Some((true, 20, 5)));
        assert!(back.list[3].baby());
    });
}

// game-authority / 附近有怪物时睡不着 / 旁边有僵尸；离得够远、不是怪物、创造模式
#[test]
fn monsters_nearby_keep_you_awake() {
    use game::{Game, Out};
    use sim::player::GameMode;
    installed(here!("monsters_nearby_keep_you_awake"), || {
        let r = world::blocks::reg();
        let head = r.with(r.with(r.default_of("red_bed").unwrap(), "facing", "north"), "part", "head");
        let bed = glam::IVec3::new(0, 64, 0);
        let w = Beds(head, r.with(head, "part", "foot"));
        // 床头底面中心在 (0.5, 64, 0.5)；僵尸宽 0.6、高 1.95
        for (kind, at, mode, sleeps) in [
            (kind("zombie"), [8.7, 64.0, 0.5], GameMode::Survival, false),
            (kind("zombie"), [8.9, 64.0, 0.5], GameMode::Survival, true),
            (kind("zombie"), [0.5, 68.9, 0.5], GameMode::Survival, false),
            (kind("zombie"), [0.5, 69.1, 0.5], GameMode::Survival, true),
            (kind("zombie"), [0.5, 57.1, 0.5], GameMode::Survival, false),
            (kind("zombie"), [0.5, 57.0, 0.5], GameMode::Survival, true),
            (kind("zombie"), [2.5, 64.0, 0.5], GameMode::Creative, true),
            (Kind::Cow, [2.5, 64.0, 0.5], GameMode::Survival, true),
        ] {
            let what = format!("{} 在 {at:?}，{mode:?}", kind.spec().name);
            let mut g = Game::new(DVec3::new(2.5, 64.0, 0.5), mode);
            g.lv.day = 15000.0;
            assert!(g.lv.is_night(), "前提：夜里");
            g.mobs.spawn(kind, DVec3::from(at), false, false);
            g.lie_down(bed, &w);
            assert_eq!(g.sleep.is_some(), sleeps, "{what}");
            assert_eq!(g.out.iter().any(|o| matches!(o, Out::Say("block.minecraft.bed.not_safe", _))), !sleeps, "{what}");
            assert_eq!(g.spawn.map(|s| s.0), Some(bed), "{what}：重生点照样改");
        }
    });
}

/// 平地上一张朝北的床：床头、床尾。
struct Beds(world::BlockId, world::BlockId);

impl sim::Blocks for Beds {
    fn block(&self, x: i32, y: i32, z: i32) -> world::BlockId {
        match (x, y, z) {
            (0, 64, 0) => self.0,
            (0, 64, 1) => self.1,
            _ if y < 64 => world::STONE,
            _ => world::AIR,
        }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}
