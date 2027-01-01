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
        // 火、带电的光圈、史莱姆外壳的贴图：只要登记在册，放在哪一层不要紧
        let sprites = ["block/fire_0", "block/fire_1", "entity/creeper/creeper_armor", "entity/slime/slime"].map(|n| (n.to_string(), (7, [1.0; 2])));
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
    let f = herd.frame(&mut verts, std::iter::once(m), &[], DVec3::ZERO, &cam, 1.0, 0.0, true, |_, _, _| (15, 0), |_| world::AIR);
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

// vanilla-extra-variants / 外观和掉落 / 画得出来
#[test]
fn jar_every_variant_has_a_look() {
    installed(here!("jar_every_variant_has_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        // 高（像素）照 26.3 的模型算：尸壳大 1.0625 倍，小的不放大；沼骸的蘑菇比头高 3，剪了就是骷髅；洞穴蜘蛛是蜘蛛的 0.7
        let variants = [
            ("husk", false, false, 32.5 * 1.0625, 1),
            ("husk", true, false, 15.15, 1),
            ("stray", false, false, 32.5, 2),
            ("bogged", false, false, 35.0, 2),
            ("bogged", false, true, 32.5, 2),
            ("parched", false, false, 32.2, 1),
            ("cave_spider", false, false, 13.0 * 0.7, 2),
        ];
        for (name, baby, sheared, tall, layers) in variants {
            let mut m = one(name, baby);
            m.set(flag::SHEARED, sheared);
            let (f, _) = draw(&mut herd, &m);
            let (lo, hi) = span(&points(&f, &models, 0));
            assert!(lo.y > -0.15 && lo.y < 0.1, "{name} 幼体 {baby}：脚应踩在地上，在 {}", lo.y);
            assert!((hi.y * 16.0 - tall).abs() < 0.2, "{name} 幼体 {baby} 剪过 {sheared}：应高 {tall} 像素，是 {}", hi.y * 16.0);
            assert_eq!(f.mobs.len(), layers, "{name}：流浪者、沼骸外面多一层衣服，蜘蛛多一层发亮的眼睛");
        }
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-variants / 骷髅变流浪者：发抖的左右一下一下地转
#[test]
fn converting_mobs_shake() {
    installed(here!("converting_mobs_shake"), || {
        let (mut herd, _) = Herd::load_shared();
        let mut root = |converting: bool| {
            let mut m = one("skeleton", false);
            m.set(flag::CONVERTING, converting);
            draw(&mut herd, &m).0.mobs[0].root
        };
        assert_ne!(root(true), root(false));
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

// player-bow / 拉弓的样子 / 骷髅的弓；别人看得见
#[test]
fn drawn_bows_show_on_others() {
    installed(here!("drawn_bows_show_on_others"), || {
        // 弓的第 k 个模型有 k + 1 个面：数顶点就知道画的是哪一个
        let names = modapi::client::item_model::ItemModels::of(&crate::hooks::shared()).expect("登记过弓").names().to_vec();
        assert_eq!(names, ["bow", "bow_pulling_0", "bow_pulling_1", "bow_pulling_2", "potion", "splash_potion", "lingering_potion", "tipped_arrow", "shield", "shield_blocking"].map(|n| format!("minecraft:item/{n}")));
        world::visual::set_modded(names);
        let mut v = world::visual::fallback();
        let q = v.quads.len() as u32;
        v.quads.push(world::visual::Quad { pos: [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], uv: [[0.0; 2]; 4], layer: 0, flags: 0, tint: 0xFF_FFFF, pad: 0 });
        v.alts.resize_with(world::visual::MODDED_START, Default::default);
        v.alts.extend((1..=4).map(|n| world::visual::ItemLook { quads: vec![q; n], ..Default::default() }));
        world::visual::set(v);
        let (mut herd, _) = Herd::load_shared();
        let mut m = one("skeleton", false);
        m.set_item_slot(EquipmentSlot::MainHand, sim::item::Stack::named("minecraft:bow", 1));
        let mut shown = |m: &Mob| draw(&mut herd, m).1.solid.len() / 6;
        assert_eq!(shown(&m), 1, "没拉");
        m.set(flag::USING_ITEM, true);
        let (at, mut seen) = (m.pos, Vec::new());
        for _ in 0..20 {
            m.limbs(at, true);
            seen.push(shown(&m));
        }
        assert_eq!([seen[0], seen[11], seen[12], seen[16], seen[17], seen[19]], [2, 2, 3, 3, 4, 4]);
        m.set(flag::USING_ITEM, false);
        m.limbs(at, true);
        assert_eq!(shown(&m), 1, "松了");
        // 别的玩家拉了几刻也是自己数
        let mut p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        p.holding = 1;
        let mut other = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        for _ in 0..14 {
            other.follow_shown(&p.shown(), DVec3::ZERO, [0.0; 3], true);
        }
        assert_eq!((other.holding, other.held_for), (1, 13));
        p.holding = 0;
        other.follow_shown(&p.shown(), DVec3::ZERO, [0.0; 3], true);
        assert_eq!((other.holding, other.held_for), (0, 0));
    });
}

// vanilla-extra-shields / 盾牌的样子：平时和举着各用一套摆法，四边形都是板子加把手；图案换成叠好的贴图
#[test]
fn raised_shields_use_the_blocking_display() {
    installed(here!("raised_shields_use_the_blocking_display"), || {
        let names = modapi::client::item_model::ItemModels::of(&crate::hooks::shared()).expect("登记过模型").names().to_vec();
        let at = |n: &str| names.iter().position(|m| *m == format!("minecraft:item/{n}")).unwrap_or_else(|| panic!("没登记 {n}"));
        let (idle, raised) = (at("shield"), at("shield_blocking"));
        world::visual::set_modded(names.clone());
        let mut v = world::visual::fallback();
        v.alts.resize_with(world::visual::MODDED_START, Default::default);
        // 拿摆法里的平移认是哪一套
        v.alts.extend((0..names.len()).map(|n| world::visual::ItemLook { gui: world::visual::Display { trans: [n as f32, 0.0, 0.0], ..Default::default() }, ..Default::default() }));
        world::visual::set(v);
        let shield = sim::item::Stack::named("minecraft:shield", 1).expect("应有盾牌");
        let paint = |s: &sim::item::Stack, used| crate::gui::held_by(used, || crate::blockitem::paint_stack(s, false, crate::blockitem::At::Hand)).expect("画得出来");
        for (used, model) in [(None, idle), (Some(0), raised), (Some(40), raised)] {
            assert_eq!(paint(&shield, used).look.gui.trans[0], model as f32, "用了 {used:?} 刻");
        }
        // 自己举着的时候，掉在地上的、挂在展示框里的、另一只手里的都不跟着变
        crate::gui::USING.store((shield.id as u64) << 32 | 1, std::sync::atomic::Ordering::Relaxed);
        for at in [crate::blockitem::At::Ground, crate::blockitem::At::Gui] {
            assert_eq!(crate::blockitem::paint_stack(&shield, false, at).expect("画得出来").look.gui.trans[0], idle as f32, "没人拿着的");
        }
        let mut p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        (p.holding, p.held_for) = (1, 7);
        assert_eq!([false, true].map(|off| crate::gui::in_hand(&p, false, off, &shield)), [Some(7), None], "只有举着的那只手");
        let special = |s: &sim::item::Stack| crate::blockitem::special_of(s).expect("盾牌自己给四边形");
        let mut red = shield.clone();
        sim::components::apply(&mut red, &[("minecraft:base_color".to_string(), Some(sim::commands::nbt::Tag::String("red".into())))].into());
        let (plain, red) = (special(&shield), special(&red));
        assert_eq!((plain.faces.len(), red.faces.len()), (12, 12));
        assert!(plain.faces.iter().all(|f| !f.layered) && plain.layers.is_empty(), "没装饰过的只有底图");
        assert!(red.faces.iter().all(|f| f.layered), "装饰过的整个都叠图案");
        assert_eq!(red.layers.iter().map(|l| l.color).collect::<Vec<_>>(), [0xB0_2E26], "只有底色一层");
        assert_ne!(plain.base, red.base, "底图不一样");
    });
}

// player-bow / 拉弓的样子 / 视野收窄：自己这边预测出来的那份也得知道在拉弓
#[test]
fn the_drawing_client_knows_it() {
    installed(here!("the_drawing_client_knows_it"), || {
        let mut d = crate::scenario_block_prediction::Duo::new(net::Scheme::Quic, sim::player::GameMode::Creative, "minecraft:bow");
        d.p.x_rot = -30.0; // 朝天，别点着地
        d.press_and_hold(5);
        assert_eq!((d.p.holding, d.p.drawing_bow), (1, true), "拉着");
        assert!(d.p.held_for >= 3, "拉了 {} 刻", d.p.held_for);
    });
}

// vanilla-extra-shields / 盾牌的样子：自己这边预测出来的那份也得知道举着
#[test]
fn the_blocking_client_knows_it() {
    installed(here!("the_blocking_client_knows_it"), || {
        let mut d = crate::scenario_block_prediction::Duo::new(net::Scheme::Quic, sim::player::GameMode::Survival, "minecraft:shield");
        d.p.x_rot = -30.0; // 朝天，别点着地
        d.press_and_hold(5);
        assert_eq!((d.p.holding, d.p.drawing_bow), (1, false), "举着");
        assert!(d.p.held_for >= 3, "举了 {} 刻", d.p.held_for);
        let dips = d.hand.events.iter().filter(|e| matches!(e, crate::interact::Event::ItemUsed)).count();
        assert_eq!(dips, 1, "举起来的那一下手先落下去");
    });
}

// vanilla-extra-shields / 盾牌物品 / 对着人和生物举
#[test]
fn a_shield_goes_up_in_front_of_players_and_mobs() {
    installed(here!("a_shield_goes_up_in_front_of_players_and_mobs"), || {
        use crate::interact::Event;
        use sim::player::GameMode;
        let duo = |held| {
            let mut d = crate::scenario_block_prediction::Duo::new(net::Scheme::Quic, GameMode::Survival, held);
            d.p.x_rot = 0.0;
            d
        };
        // 前面 1.5 格放一只，两边都有
        let face = |held, kind, tame: bool| {
            let mut d = duo(held);
            let id = d.s.game.mobs.spawn(kind, d.p.pos + DVec3::Z * 1.5, false, false);
            let i = d.s.game.mobs.find(id).unwrap();
            d.s.game.mobs.list[i].set(flag::TAME, tame);
            d.mobs.list.push(d.s.game.mobs.list[i].clone());
            // 矮的要低头才指得着
            d.p.x_rot = if kind.spec().size[1] < 1.6 { 38.0 } else { 0.0 };
            d
        };
        let swings = |d: &crate::scenario_block_prediction::Duo| d.hand.events.iter().filter(|e| matches!(e, Event::Swing)).count();
        let mut person = duo("minecraft:shield");
        person.it.people.push((9, sim::Aabb::at_feet(person.p.pos + DVec3::Z * 1.5, 0.6, 1.8)));
        for (what, mut d) in [("玩家", person), ("僵尸", face("minecraft:shield", kind("zombie"), false))] {
            d.press_and_hold(3);
            assert!(d.it.tick_hit.is_none(), "前提：没指着方块");
            assert_eq!(d.p.holding, 1, "对着{what}：自己这边当场举着");
            assert_eq!(swings(&d), 0, "对着{what}：不挥手");
            assert_eq!(d.hand.events.iter().filter(|e| matches!(e, Event::ItemUsed)).count(), 1, "对着{what}：手落一下");
            (0..2).for_each(|_| d.serve());
            assert_eq!(d.s.game.player.holding, 1, "对着{what}：服务端也举着");
        }
        // 理人的只挥手；东西少没少等服务端
        let mut cow = face("wheat", Kind::Cow, false);
        cow.press_and_hold(1);
        assert_eq!((swings(&cow), cow.p.holding, cow.mobs.list.len()), (1, 0, 1), "喂牛");
        assert_eq!(cow.mobs.list[0].love, 0, "牛有没有吃是服务端的事");
        // 驯服了的猜不出它理不理
        let mut wolf = face("minecraft:shield", Kind::Wolf, true);
        wolf.press_and_hold(2);
        assert_eq!(wolf.p.holding, 0, "驯服了的狼");
        assert!(swings(&wolf) > 0);
    });
}

// vanilla-extra-shields / 斧头停用盾牌 / 联机：客户端看到冷却就放下，一直按着也不再举
#[test]
fn a_disabled_shield_goes_down_on_the_client() {
    installed(here!("a_disabled_shield_goes_down_on_the_client"), || {
        let mut d = crate::scenario_block_prediction::Duo::new(net::Scheme::Quic, sim::player::GameMode::Survival, "minecraft:shield");
        d.p.x_rot = -60.0;
        d.press_and_hold(8);
        assert_eq!(d.p.holding, 1, "前提：举着");
        let shield = sim::item::Stack::named("minecraft:shield", 1).unwrap();
        d.p.cooldowns.add(&shield, 100);
        d.press_and_hold(1);
        assert_eq!(d.p.holding, 0, "当场放下");
        d.press_and_hold(20);
        assert_eq!(d.p.holding, 0, "冷却里一直按着");
    });
}

/// `evaluateWhichHandsToRender`：拉着弓时另一只手不画，不拉时两只都画；按着用别的东西不影响。
#[test]
fn drawing_a_bow_hides_the_other_hand() {
    installed(here!("drawing_a_bow_hides_the_other_hand"), || {
        crate::testkit::install_item_visuals();
        let st = |name: &str| sim::item::Stack::named(name, 1).or_else(|| panic!("没有物品 {name}"));
        let (bow, stone) = (st("minecraft:bow"), st("stone"));
        let n = |main: sim::item::Slot, off: sim::item::Slot, used: u8| {
            let mut p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
            p.holding = used;
            let mut h = crate::hand::Hands::default();
            for _ in 0..20 {
                h.tick(&p, 0, main.clone());
                h.tick_off(off.clone());
            }
            let mut v = Verts::default();
            h.build(&mut v, &p, 1.0, Mat4::IDENTITY, [1.0, 0.0], None, &crate::modworld::ModRender::none());
            v.solid.len()
        };
        for (main, off, used) in [(bow.clone(), stone.clone(), 1), (stone, bow, 2)] {
            let (idle, drawing) = (n(main.clone(), off.clone(), 0), n(main.clone(), off.clone(), used));
            assert_eq!(idle - drawing, 36, "只少了另一只手的石头");
            assert_eq!(n(main, off, 3 - used), idle, "用着的是石头，不是弓");
        }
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

// vanilla-extra-variants / 骷髅变流浪者 / 冻到一半存档；剪沼骸 / 剪一次（随存档）
#[test]
fn saved_variants_come_back_the_same() {
    installed(here!("saved_variants_come_back_the_same"), || {
        use server::world::save::{LevelData, PlayerData, WorldData};
        use vanilla_extra::skeleton::SkeletonData;
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(hooks.clone());
        for (n, name) in ["skeleton", "bogged"].into_iter().enumerate() {
            let id = mobs.spawn(kind(name), DVec3::new(n as f64 * 3.0, 64.0, 0.5), false, false);
            let d = mobs.get_mut(id).unwrap().data_mut::<SkeletonData>().unwrap();
            if name == "skeleton" {
                (d.freezing.affliction_time, d.freezing.conversion_time) = (140, Some(77));
            } else {
                d.sheared = true;
            }
        }
        let p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        let w = WorldData::capture("", 7, 0.0, PlayerData::capture(&p, &Default::default()), &game::Drops::new(), LevelData::default(), &mobs);
        let w: WorldData = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        let mut back = Mobs::new(1);
        back.set_hooks(hooks);
        w.restore_mobs(&mut back);
        let look = |m: &Mob| m.data::<SkeletonData>().map(|d| (d.freezing.affliction_time, d.freezing.conversion_time, d.sheared));
        assert_eq!(back.list.iter().map(look).collect::<Vec<_>>(), [Some((140, Some(77), false)), Some((0, None, true))]);
    });
}

// vanilla-extra-slime-bat / 样子
#[test]
fn jar_slimes_and_bats_have_a_look() {
    installed(here!("jar_slimes_and_bats_have_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        for size in [1, 2, 4] {
            let mut m = one("slime", false);
            vanilla_extra::slime::set_size(&mut m, size);
            let (f, verts) = draw(&mut herd, &m);
            let (lo, hi) = span(&points(&f, &models, 0));
            let n = size as f32;
            // 里层 6 × 6 × 6，离地 1 像素
            assert!((lo.y * 16.0 - n).abs() < 0.1 && (hi.y * 16.0 - 7.0 * n).abs() < 0.1 && (hi.x * 16.0 - 3.25 * n).abs() < 0.1, "大小 {size}：{lo} 到 {hi}");
            // 外层一个 8 × 8 × 8 的半透明方块
            assert_eq!(verts.glass.len(), 36, "大小 {size}");
            let ends = verts.glass.iter().map(|v| v.pos[1]).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
            assert!(ends.0.abs() < 0.01 && (ends.1 - 0.5 * n).abs() < 0.01, "大小 {size}：外层从 {} 到 {}", ends.0, ends.1);
        }
        // 26.3 AbstractCubeMob.tick：落地 targetSquish = -0.5，压扁，矮了宽了；起跳是 1.0，拉长，高了窄了
        let mut m = one("slime", false);
        let tall = |m: &Mob, herd: &mut Herd| span(&points(&draw(herd, m).0, &models, 0)).1;
        let calm = tall(&m, &mut herd);
        let mut squished = |by: f32| {
            let d = m.data_mut::<vanilla_extra::slime::SlimeData>().expect("史莱姆自己的字段");
            (d.old_squish, d.squish) = (by, by);
            tall(&m, &mut herd)
        };
        let (flat, long) = (squished(-0.5), squished(1.0));
        assert!(flat.y < calm.y * 0.8 && flat.x > calm.x * 1.2, "{calm} → {flat}");
        assert!(long.y > calm.y * 1.2 && long.x < calm.x * 0.8, "{calm} → {long}");
        // 蝙蝠
        let mut m = one("bat", false);
        let mut shape = |m: &Mob, clock: f32| {
            let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
            herd.clock = clock;
            points(&herd.frame(&mut Verts::default(), std::iter::once(m), &[], DVec3::ZERO, &cam, 1.0, 1.0, true, |_, _, _| (15, 0), |_| world::AIR), &models, 0)
        };
        let mut moves = |m: &mut Mob, resting: bool| {
            m.data_mut::<vanilla_extra::bat::BatData>().expect("蝙蝠自己的字段").resting = resting;
            let a = shape(m, 3.0);
            let b = shape(m, 7.0);
            // 半秒一圈里最宽的时候（26.3 `BAT_FLYING`：0.076 秒翅膀摊平，0.15 秒翅尖已经折回来）
            let wide = (0..20).map(|i| span(&shape(m, i as f32 * 0.5))).map(|(lo, hi)| hi.x - lo.x).fold(0.0f32, f32::max);
            (a.iter().zip(&b).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max), wide)
        };
        let (still, hung) = moves(&mut m, true);
        let (flap, open) = moves(&mut m, false);
        assert!(still < 1e-4, "挂着的不动：{still}");
        assert!(flap > 0.1, "飞着的扇翅膀：{flap}");
        assert!(open > hung * 1.3, "挂着时翅膀合着：{hung}，飞着最宽 {open}");
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-magma-cube / 样子 / 分开的八片
#[test]
fn jar_magma_cubes_have_a_look() {
    installed(here!("jar_magma_cubes_have_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let mut m = one("magma_cube", false);
        let mut at = |squish: f32| {
            let d = m.data_mut::<vanilla_extra::slime::SlimeData>().expect("岩浆怪自己的字段");
            (d.old_squish, d.squish) = (squish, squish);
            let p = points(&draw(&mut herd, &m).0, &models, 0);
            let mut ys: Vec<f32> = p.iter().map(|v| v.y * 16.0).collect();
            ys.sort_by(f32::total_cmp);
            ys
        };
        let calm = at(0.0);
        assert!(calm[0].abs() < 0.1 && (calm[calm.len() - 1] - 8.0).abs() < 0.1, "{} 到 {}", calm[0], calm[calm.len() - 1]);
        // MagmaCubeModel.setupAnim：第 i 片往上挪 (4 - i) × 1.7 像素，再整个拉长 5/3 倍（大小 1、程度 1）
        let long = at(1.0);
        let (lo, hi) = (-3.0 * 1.7 * 5.0 / 3.0, (8.0 + 4.0 * 1.7) * 5.0 / 3.0);
        assert!((long[0] - lo).abs() < 0.1 && (long[long.len() - 1] - hi).abs() < 0.1, "{} 到 {}，应是 {lo} 到 {hi}", long[0], long[long.len() - 1]);
        // 片厚 1 像素，缝 1.7 像素；最上面两片之间没有芯
        let gap = long.iter().copied().filter(|y| *y < hi - 5.0 / 3.0 - 0.1).fold(f32::MIN, f32::max);
        assert!((hi - 5.0 / 3.0 - gap - 1.7 * 5.0 / 3.0).abs() < 0.1, "最上面那道缝下沿在 {gap}");
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-polar-bear / 北极熊的样子 / 站着和趴着
#[test]
fn jar_polar_bears_have_a_look() {
    installed(here!("jar_polar_bears_have_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let mut shape = |m: &Mob| points(&draw(&mut herd, m).0, &models, 0);
        let mut m = one("polar_bear", false);
        let four = shape(&m);
        let (lo, hi) = span(&four);
        assert!(lo.y.abs() < 0.1 && (1.3..1.8).contains(&hi.y), "四脚着地：{lo} 到 {hi}");
        m.data_mut::<vanilla_extra::polar_bear::PolarBearData>().expect("北极熊自己的字段").stand = [6, 6];
        let tall = span(&shape(&m)).1.y;
        assert!(tall > hi.y + 1.0, "站起来：{tall}，四脚着地：{}", hi.y);
        let mut m = one("polar_bear", false);
        (m.walk, m.stride, m.stride_o) = (2.0, 1.0, 1.0);
        let swing = shape(&m).iter().zip(&four).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
        assert!(swing > 0.2, "走着时腿在摆：{swing}");
        let cub = span(&shape(&one("polar_bear", true)));
        assert!(cub.0.y.abs() < 0.1 && cub.1.y < hi.y * 0.5, "小的：{} 到 {}", cub.0, cub.1);
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-iron-golem / 样子 / 贴图
#[test]
fn jar_iron_golems_have_a_look() {
    use vanilla_extra::iron_golem::IronGolem;
    installed(here!("jar_iron_golems_have_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let m = one("iron_golem", false);
        let (f, _) = draw(&mut herd, &m);
        let still = points(&f, &models, 0);
        let (lo, hi) = span(&still);
        assert!(lo.y > -0.15 && lo.y < 0.1, "脚应踩在地上，在 {}", lo.y);
        assert!((hi.y * 16.0 - 43.0).abs() < 0.2, "照 26.3 的模型应高 43 像素，是 {}", hi.y * 16.0);
        assert_eq!(f.mobs.len(), 1, "满血的没有裂纹那一层");
        // 三种裂纹：身上多一层，和身体摆在一处，各用各的贴图
        let mut skins = vec![f.mobs[0].uv];
        for (cracks, health) in [(1, 60.0), (2, 40.0), (3, 20.0)] {
            let mut m = m.clone();
            m.health = health;
            m.data_mut::<IronGolem>().expect("铁傀儡自己的字段").cracks = cracks;
            let (f, _) = draw(&mut herd, &m);
            assert_eq!(f.mobs.len(), 2, "{health} 血：多一层裂纹");
            assert!(f.mobs[0].uv == skins[0] && f.mobs[0].root == f.mobs[1].root, "{health} 血：裂纹叠在身体上");
            assert!(!skins.contains(&f.mobs[1].uv), "{health} 血：另一张贴图");
            skins.push(f.mobs[1].uv);
        }
        // 走路、打人时在动
        let mut moved = |set: &dyn Fn(&mut Mob)| {
            let mut m = m.clone();
            set(&mut m);
            points(&draw(&mut herd, &m).0, &models, 0).iter().zip(&still).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max)
        };
        let walk = moved(&|m| (m.walk, m.stride, m.stride_o) = (2.0, 1.0, 1.0));
        assert!(walk > 0.2, "走着时胳膊腿在摆：{walk}");
        let punch = moved(&|m| m.data_mut::<IronGolem>().expect("铁傀儡自己的字段").attack_tick = 6);
        assert!(punch > 0.5, "打人时抡胳膊：{punch}");
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-iron-golem / 铁傀儡 / 存盘
#[test]
fn saved_iron_golem_comes_back_the_same() {
    installed(here!("saved_iron_golem_comes_back_the_same"), || {
        use server::world::save::{LevelData, PlayerData, WorldData};
        use vanilla_extra::iron_golem::IronGolem;
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let mut mobs = Mobs::new(1);
        mobs.set_hooks(hooks.clone());
        // 玩家堆的、恼怒着的一只；旁边一只村里的，什么都没有
        for (x, health, made, anger) in [(0.5, 63.0, true, 333), (4.5, 100.0, false, 0)] {
            let id = mobs.spawn(kind("iron_golem"), DVec3::new(x, 64.0, 0.5), false, false);
            let m = mobs.get_mut(id).unwrap();
            m.health = health;
            let d = m.data_mut::<IronGolem>().expect("铁傀儡自己的字段");
            (d.player_created, d.anger.time) = (made, anger);
        }
        let p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        let w = WorldData::capture("", 7, 0.0, PlayerData::capture(&p, &Default::default()), &game::Drops::new(), LevelData::default(), &mobs);
        let w: WorldData = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
        let mut back = Mobs::new(1);
        back.set_hooks(hooks);
        w.restore_mobs(&mut back);
        let look = |m: &Mob| {
            let d = m.data::<IronGolem>().expect("铁傀儡自己的字段");
            (m.kind, m.pos, m.health, d.player_created, d.anger.time)
        };
        let k = kind("iron_golem");
        let want = [(k, DVec3::new(0.5, 64.0, 0.5), 63.0, true, 333), (k, DVec3::new(4.5, 64.0, 0.5), 100.0, false, 0)];
        assert_eq!(back.list.iter().map(look).collect::<Vec<_>>(), want);
    });
}

// vanilla-extra-enderman / 末影人 / 样子
#[test]
fn jar_endermen_have_a_look() {
    installed(here!("jar_endermen_have_a_look"), || {
        // 抱着的方块照方块的样子画，后备的样子里只有这几种有面
        crate::testkit::install_item_visuals();
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let mut m = one("enderman", false);
        let (f, bare) = draw(&mut herd, &m);
        let (lo, hi) = span(&points(&f, &models, 0));
        assert!(lo.y.abs() < 0.1 && (2.7..3.0).contains(&hi.y), "站着：{lo} 到 {hi}");
        let set = |m: &mut Mob, creepy: bool, carried: Option<&str>| {
            let d = m.data_mut::<vanilla_extra::enderman::EndermanData>().expect("末影人自己的字段");
            (d.creepy, d.carried) = (creepy, carried.map(|n| world::reg().default_of(n).unwrap()));
        };
        set(&mut m, true, None);
        let open = span(&points(&draw(&mut herd, &m).0, &models, 0)).1;
        assert!((open.y - hi.y - 5.0 / 16.0).abs() < 0.03, "张嘴头抬 5 像素：{} → {}", hi.y, open.y);
        set(&mut m, false, Some(crate::testkit::ITEM_MODELS[0]));
        let (_, held) = draw(&mut herd, &m);
        assert!(held.solid.len() > bare.solid.len(), "抱着的方块多画几个面");
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-zombie-villager / 衣服和职业 / 样子
#[test]
fn jar_zombie_villagers_wear_their_job() {
    installed(here!("jar_zombie_villagers_wear_their_job"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        // 身体、衣服、职业、几级的徽章；小的只有身体和衣服
        for (baby, profession, tall, layers) in [(false, 0, 34.5, 2), (false, 5, 34.5, 4), (false, 11, 34.5, 3), (true, 5, 16.3, 2)] {
            let mut m = one("zombie_villager", baby);
            m.data_mut::<vanilla_extra::zombie::ZombieData>().expect("僵尸的字段").villager.profession = Some(profession);
            let (f, _) = draw(&mut herd, &m);
            let (lo, hi) = span(&points(&f, &models, 0));
            assert!(lo.y > -0.15 && lo.y < 0.1, "幼体 {baby}：脚在 {}", lo.y);
            assert!((hi.y * 16.0 - tall).abs() < 0.2, "幼体 {baby}：应高 {tall} 像素，是 {}", hi.y * 16.0);
            assert_eq!(f.mobs.len(), layers, "幼体 {baby} 职业 {profession}");
        }
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-villager / 村民 / 样子
#[test]
fn jar_villagers_wear_their_job() {
    use vanilla_extra::villager::Villager;
    use vanilla_extra::zombie_villager::{PROFESSIONS, TYPES};
    installed(here!("jar_villagers_wear_their_job"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let mut look = |ty: u8, profession: u8, baby: bool| {
            let mut m = one("villager", baby);
            let d = m.data_mut::<Villager>().expect("村民自己的字段");
            (d.ty, d.profession, d.level) = (ty, profession, 3);
            draw(&mut herd, &m).0
        };
        for (ty, (clothes, _)) in TYPES.iter().enumerate() {
            for (profession, name) in PROFESSIONS.iter().enumerate() {
                // 身体、衣服、职业、几级的徽章；小的只有身体和衣服
                let want = match *name {
                    "none" => 2,
                    "nitwit" => 3,
                    _ => 4,
                };
                assert_eq!(look(ty as u8, profession as u8, false).mobs.len(), want, "{clothes} 的 {name}");
                assert_eq!(look(ty as u8, profession as u8, true).mobs.len(), 2, "{clothes} 的小 {name}");
            }
        }
        // 脚踩着地；头顶（帽子外扩 0.51）离脚 34.51 像素，整个缩到 0.9375（`villagerLikeScale`）
        let (lo, hi) = span(&points(&look(2, 5, false), &models, 0));
        assert!(lo.y.abs() < 0.1 && (hi.y * 16.0 - 32.35).abs() < 0.2, "{lo} 到 {hi}");
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// entity-rendering / 几层贴在一起的先后 / 换了模型的那一层
#[test]
fn jar_later_layers_cover_earlier_ones() {
    use vanilla_extra::villager::Villager;
    use vanilla_extra::zombie_villager::PROFESSIONS;
    installed(here!("jar_later_layers_cover_earlier_ones"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let (mut herd, _) = Herd::load_shared();
        // 衣服那一层：铁匠的用有帽子的模型，农民、渔夫、图书管理员的用没帽子的，职业和徽章都用有帽子的
        for name in ["armorer", "farmer", "fisherman", "librarian"] {
            let profession = PROFESSIONS.iter().position(|p| *p == name).expect("有这种职业") as u8;
            let mut villager = one("villager", false);
            let d = villager.data_mut::<Villager>().expect("村民自己的字段");
            (d.ty, d.profession, d.level) = (2, profession, 5);
            let mut zombie = one("zombie_villager", false);
            let d = &mut zombie.data_mut::<vanilla_extra::zombie::ZombieData>().expect("僵尸的字段").villager;
            (d.ty, d.profession, d.level) = (2, Some(profession), 5);
            for (m, dir) in [(villager, "villager"), (zombie, "zombie_villager")] {
                let f = draw(&mut herd, &m).0;
                let drawn: Vec<_> = f.draws.iter().flat_map(|d| &f.mobs[d.first as usize..(d.first + d.count) as usize]).map(|i| Some(i.uv)).collect();
                let at = |path: String| herd.modded().texture_at(modapi::Identifier::of("minecraft", &format!("textures/entity/{dir}/{path}.png")).expect("名字合法"));
                let want = [at(dir.into()), at("type/plains".into()), at(format!("profession/{name}")), at("profession_level/diamond".into())];
                assert!(want.iter().all(Option::is_some), "前提：{dir} 的贴图都在图集里：{want:?}");
                assert_eq!(drawn, want, "{dir} 的 {name}：应先画身体，再画衣服、职业、徽章");
            }
        }
    });
}

// vanilla-extra-water-mobs / 样子 / 鱼
#[test]
fn jar_fish_have_a_look() {
    use vanilla_extra::fish::{FishData, PATTERNS, pack_variant};
    installed(here!("jar_fish_have_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let mut look = |name: &str, wet: bool, set: &dyn Fn(&mut FishData)| {
            let mut m = one(name, false);
            m.wet = wet;
            set(m.data_mut::<FishData>().expect("鱼自己的字段"));
            let (f, _) = draw(&mut herd, &m);
            let hi = span(&points(&f, &models, 0)).1;
            (hi.y * 16.0, f)
        };
        // 最高的那片鳍离脚多少像素，照 26.3 的模型算；河豚一上一下地漂，第 0 刻在最高，抬 1.28
        let table = [("cod", 0, 0, 5.0), ("salmon", 0, 0, 4.25), ("salmon", 1, 0, 8.5), ("salmon", 2, 0, 12.75), ("tropical_fish", 0, 0, 6.5), ("tropical_fish", 1, 0, 12.0), ("pufferfish", 0, 0, 5.28), ("pufferfish", 0, 1, 8.99), ("pufferfish", 0, 2, 12.28)];
        for (name, variant, puff, tall) in table {
            let (hi, _) = look(name, true, &|d| (d.variant, d.puff) = (variant, puff));
            assert!((hi - tall).abs() < 0.2, "{name} {variant} {puff}：应高 {tall} 像素，是 {hi}");
        }
        // 离了水侧躺着
        assert!(look("salmon", false, &|_| ()).0 < 6.0);
        // 热带鱼：底色一层，花纹一层，各染各的
        for (_, p) in PATTERNS {
            let (_, f) = look("tropical_fish", true, &|d| d.variant = pack_variant((p, 1, 7)));
            assert_eq!(f.mobs.len(), 2);
            for (i, dye) in [1, 7].into_iter().enumerate() {
                assert_eq!(f.mobs[i].tint[..3], modapi::client::entity::dye_color(dye)[..], "第 {i} 层");
            }
        }
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

// vanilla-extra-water-mobs / 样子 / 鱿鱼
#[test]
fn jar_squid_have_a_look() {
    use vanilla_extra::squid::SquidData;
    installed(here!("jar_squid_have_a_look"), || {
        assert!(crate::paths::jar().is_some(), "要本机的原版 jar");
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        for name in ["squid", "glow_squid"] {
            for (baby, tall) in [(false, 12.8), (true, 6.4)] {
                let mut m = one(name, baby);
                let (f, _) = draw(&mut herd, &m);
                let (_, hi) = span(&points(&f, &models, 0));
                assert!((hi.y * 16.0 - tall).abs() < 0.2, "{name} 幼体 {baby}：应高 {tall} 像素，是 {}", hi.y * 16.0);
                // 横过来：身子朝前伸
                m.data_mut::<SquidData>().expect("鱿鱼自己的字段").x_body_rot = [-90.0; 2];
                let flat = span(&points(&draw(&mut herd, &m).0, &models, 0));
                assert!(flat.1.z - flat.0.z > flat.1.y - flat.0.y, "横着游：{flat:?}");
                // 触手张开：更宽
                let d = m.data_mut::<SquidData>().unwrap();
                (d.x_body_rot, d.tentacle_angle) = ([0.0; 2], [0.7; 2]);
                let wide = span(&points(&draw(&mut herd, &m).0, &models, 0)).1.x;
                assert!(wide > hi.x * 1.5, "{} → {wide}", hi.x);
            }
        }
        // 发光的自己有光，刚挨了打没有
        let mut m = one("glow_squid", false);
        let mut lit = |dark: i32| {
            m.data_mut::<SquidData>().unwrap().dark_ticks = dark;
            draw(&mut herd, &m).0.mobs[0].light[1]
        };
        assert_eq!((lit(0), lit(100)), (1.0, 0.0));
        assert!((lit(5) - 7.0 / 15.0).abs() < 1e-6, "快亮回来的时候半亮");
        assert!(log.lines().is_empty(), "贴图都该读得到：{:?}", log.lines());
    });
}

/// 村民的九种工作方块。
const WORKSTATIONS: [&str; 9] = ["smoker", "blast_furnace", "cartography_table", "fletching_table", "smithing_table", "loom", "grindstone", "lectern", "brewing_stand"];

// vanilla-extra-workstations / 看得见 / 贴图读得到
#[test]
fn jar_workstations_have_textures() {
    use world::visual::Look;
    installed(here!("jar_workstations_have_textures"), || {
        let path = crate::paths::jar().expect("要本机的原版 jar");
        let jar = assets::Jar::open(&path).unwrap_or_else(|e| panic!("打不开原版 jar：{e}"));
        let log = world::log::Capture::start();
        let missing = assets::bake::MISSING;
        let baked = assets::bake::bake(&jar, &[missing.to_string()]).unwrap_or_else(|e| panic!("烘焙失败：{e}"));
        let missing = baked.extra[missing].0;
        let (r, v) = (world::blocks::reg(), &baked.visuals);
        for name in WORKSTATIONS {
            let b = r.find(name).unwrap_or_else(|| panic!("没有方块 {name}"));
            for s in b.base..b.base + b.count {
                let what = world::name_of(s);
                // 这个状态每个候选模型用到的贴图层
                let models: Vec<Vec<u32>> = match v.look(s) {
                    Look::Cube(c) => c.list.iter().map(|(_, m)| m.iter().map(|&m| v.materials[m as usize].base).collect()).collect(),
                    Look::Parts { parts, .. } => parts.iter().flat_map(|c| &c.list).map(|(_, m)| v.models[*m as usize].iter().map(|e| v.quads[e.quad as usize].layer).collect()).collect(),
                    _ => Vec::new(),
                };
                assert!(!models.is_empty() && models.iter().all(|m| !m.is_empty()), "{what} 应有面");
                assert!(models.iter().flatten().all(|&l| l != missing), "{what} 用到了缺失贴图");
                assert_ne!(v.particle[s as usize].0, missing, "{what} 的碎屑是缺失贴图");
            }
            let item = r.item(name).unwrap_or_else(|| panic!("没有物品 {name}"));
            let look = v.item(item).unwrap_or_else(|| panic!("物品 {name} 没有外观"));
            assert!(!look.quads.is_empty(), "物品 {name} 应有面");
            assert!(look.quads.iter().all(|&q| v.quads[q as usize].layer != missing), "物品 {name} 用到了缺失贴图");
        }
        let bad: Vec<String> = log.lines().into_iter().filter(|l| WORKSTATIONS.iter().any(|n| l.contains(n))).collect();
        assert!(bad.is_empty(), "不该有它们的警告：{bad:?}");
    });
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 右键开界面（标题；右键打开哪个界面在模组的场景测试里）
#[test]
fn jar_smoker_and_blast_furnace_titles() {
    use crate::gui::{Gui, canvas::Canvas, screen::Screen};
    installed(here!("jar_smoker_and_blast_furnace_titles"), || {
        let path = crate::paths::jar().expect("要本机的原版 jar，字体和译名在里面");
        let mut g = Gui::new(Some(assets::Jar::open(&path).unwrap_or_else(|e| panic!("打不开原版 jar：{e}"))), None, "en_us");
        g.size = (427.0, 240.0);
        let at = glam::IVec3::new(0, 64, 0);
        // 画出来的字：每个顶点取图集里的哪一点
        let uvs = |cv: &Canvas| cv.verts.iter().map(|v| v.uv).collect::<Vec<_>>();
        for (name, key) in [("smoker", "container.smoker"), ("blast_furnace", "container.blast_furnace")] {
            let state = world::blocks::reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"));
            let title = g.tr(key);
            assert_ne!(title, key, "前提：原版语言文件里有 {key}");
            let mut want = Canvas::new(1.0, g.atlas.white);
            g.text(&mut want, &title, 0.0, 0.0, 0xFF40_4040, false);
            let want = uvs(&want);
            assert!(!want.is_empty(), "前提：标题画得出字");
            let mut sc = Screen::block(sim::uses::Menu::Furnace(at), state, &sim::level::Level::new(1), g.size, &Default::default());
            let mut cv = Canvas::new(1.0, g.atlas.white);
            sc.draw(&mut g, &mut cv, &::game::Game::new(DVec3::ZERO, sim::player::GameMode::Survival), &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            assert!(uvs(&cv).windows(want.len()).any(|w| w == want), "{name} 的界面上应写着“{title}”");
        }
    });
}

// vanilla-extra-workstations / 烟熏炉和高炉 / 存了再读
#[test]
fn half_done_blast_furnace_survives_saving() {
    use modtest::sim::level::{BlockEntity, Level};
    use server::world::save::LevelData;
    use std::{collections::HashMap, sync::Arc};
    installed(here!("half_done_blast_furnace_survives_saving"), || {
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let r = world::blocks::reg();
        let at = glam::IVec3::new(3, 64, 5);
        let st = |name: &str, n: u8| sim::item::Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"));
        let inside = |lv: &Level| {
            let be = &lv.entities[&at];
            ([0, 1, 2].map(|i| be.items[i].clone().map(|s| (s.name(), s.count))), be.data)
        };
        let mut g = modtest::Game::with_hooks(hooks.clone(), 1);
        let state = r.default_of("blast_furnace").expect("没有方块 blast_furnace");
        g.world.set(at, state);
        g.lv.restore(at, sim::level::kind(state), BlockEntity { items: vec![Some(st("raw_iron", 3)), Some(st("coal", 2)), None], ..Default::default() });
        g.tick(140);
        let before = inside(&g.lv);
        // 第 1 刻点着（800 刻），第 100 刻出了一个，第二个烧了 40 刻
        assert_eq!(before.0, [Some(("raw_iron", 2)), Some(("coal", 1)), Some(("iron_ingot", 1))], "前提：烧到一半");
        assert_eq!(before.1[..3], [661, 800, 40], "前提：剩余燃烧、这份燃料总共、进度");

        let lit = sim::level::View::block(&g.world, at);
        assert_eq!(r.get(lit, "lit"), Some("true"), "前提：点着");
        let data: LevelData = serde_json::from_str(&serde_json::to_string(&LevelData::capture(&g.lv, None)).unwrap()).unwrap();
        let mut back = modtest::Game::with_hooks(hooks, 1);
        back.world.set(at, lit);
        let column = HashMap::from([((at.x & 15) as u32 | ((at.z & 15) as u32) << 4 | (at.y as u32) << 8, lit)]);
        data.restore(&mut back.lv, &HashMap::from([((at.x >> 4, at.z >> 4), Arc::new(column))]));
        assert_eq!(inside(&back.lv), before, "读回来和存的时候一样");
        back.tick(59);
        assert_eq!(inside(&back.lv).0[2], Some(("iron_ingot", 1)), "还差一刻");
        back.tick(1);
        assert_eq!(inside(&back.lv).0, [Some(("raw_iron", 1)), Some(("coal", 1)), Some(("iron_ingot", 2))], "按时出铁锭");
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

/// 装着这种药水的一个物品。
fn filled(item: &str, potion: &str) -> sim::item::Stack {
    let id = world::blocks::reg().item(item).unwrap_or_else(|| panic!("没有物品 {item}"));
    modapi::Potion::parse(&format!("minecraft:{potion}")).unwrap_or_else(|| panic!("没有药水 {potion}")).stack(id, 1)
}

/// 界面里物品那 45 格从头滚到尾，一共摆了哪些。
fn creative_page(tab: usize) -> Vec<sim::item::Stack> {
    creative_grid(crate::gui::screen::Tab::Items(tab), "")
}

/// 这一页（搜索页带着搜索词）从头滚到尾摆了哪些。
fn creative_grid(tab: crate::gui::screen::Tab, search: &str) -> Vec<sim::item::Stack> {
    use crate::gui::Gui;
    use crate::gui::canvas::Canvas;
    use crate::gui::screen::{Screen, SlotRef};
    let game = game::Game::new(DVec3::new(0.5, 64.0, 0.5), sim::player::GameMode::Creative);
    let mut gui = Gui::new(None, None, "zh_cn");
    gui.size = (640.0, 360.0);
    let mut sc = Screen::open(true, tab, gui.size, &[[false; 2]; 4]);
    sc.search = search.into();
    let mut cv = Canvas::new(1.0, gui.atlas.white);
    sc.draw(&mut gui, &mut cv, &game, &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
    let shown = |sc: &Screen| -> Vec<Option<sim::item::Stack>> {
        (0..45)
            .map(|k| {
                let (x, y) = sc.center_of(SlotRef::Grid(k)).expect("物品页有 45 格");
                sc.under(&game.inv, x, y)
            })
            .collect()
    };
    let mut now = shown(&sc);
    let mut all = now.clone();
    // 滚一格正好下移一行，每次只多出最后一行；滚到底就不动了
    for _ in 0..1000 {
        sc.wheel(0.0, 0.0, -1.0);
        let next = shown(&sc);
        if next == now {
            return all.into_iter().flatten().collect();
        }
        assert_eq!(next[..36], now[9..], "前提：滚一格下移一行");
        all.extend_from_slice(&next[36..]);
        now = next;
    }
    panic!("滚不到底");
}

// vanilla-extra-potions / 药水和物品 / 创造模式物品栏
#[test]
fn creative_screen_shows_every_potion() {
    installed(here!("creative_screen_shows_every_potion"), || {
        let potions: Vec<_> = modapi::alchemy::all().collect();
        assert_eq!(potions.len(), 46, "前提：登记了 46 种");
        // 食物与饮品是第 7 页，战斗用品是第 6 页
        for (tab, items) in [(7, &["potion", "splash_potion", "lingering_potion"][..]), (6, &["tipped_arrow"])] {
            let page = creative_page(tab);
            let got: Vec<_> = page.iter().filter(|s| modapi::PotionContents::of(s).is_some()).map(|s| (s.name(), modapi::PotionContents::of(s).and_then(|c| c.potion))).collect();
            let want: Vec<_> = items.iter().flat_map(|&i| potions.iter().map(move |&p| (i, Some(p)))).collect();
            assert_eq!(got.len(), 46 * items.len(), "第 {tab} 页摆了几样");
            assert_eq!(got, want, "第 {tab} 页的次序");
        }
        // 搜索看每一叠自己的名字和提示文字；没有语言文件时名字就是键：长效的和普通的都叫 …effect.leaping
        let found = creative_grid(crate::gui::screen::Tab::Search, "effect.leaping");
        let of = |i: &str| found.iter().filter(|s| s.name() == i).filter_map(|s| modapi::PotionContents::of(s)?.potion).map(|p| p.get().id.as_str().to_owned()).collect::<Vec<_>>();
        for i in ["potion", "splash_potion", "lingering_potion", "tipped_arrow"] {
            assert_eq!(of(i), ["minecraft:leaping", "minecraft:long_leaping", "minecraft:strong_leaping"], "{i}");
        }
        assert_eq!(found.len(), 12, "没有别的：{:?}", found.iter().map(|s| s.name()).collect::<Vec<_>>());
    });
}

// vanilla-extra-potions / 药水随存档和联机 / 存了再读
#[test]
fn saved_potions_come_back_the_same() {
    installed(here!("saved_potions_come_back_the_same"), || {
        use game::inventory::Inventory;
        use modapi::{MobEffectInstance, PotionContents};
        use server::world::save::PlayerData;
        use sim::vitals::Effect;
        let plain = filled("potion", "long_night_vision");
        let want = PotionContents {
            potion: modapi::Potion::parse("minecraft:healing"),
            custom_color: Some(0x12_3456),
            custom_effects: vec![
                MobEffectInstance::new(Effect::Speed, 200, 1).ambient(true),
                MobEffectInstance::new(Effect::parse("minecraft:oozing").expect("有渗浆"), 300, 0).visible(false).show_icon(false),
            ],
            custom_name: None,
        };
        let mut custom = filled("potion", "water");
        want.put(&mut custom);
        let mut inv = Inventory { items: [const { None }; 36], ..Default::default() };
        (inv.items[3], inv.items[20]) = (Some(plain), Some(custom));
        let p = sim::player::Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        let text = serde_json::to_string(&PlayerData::capture(&p, &inv)).unwrap();
        // 存的是写法，不是这次开游戏的编号
        assert!(text.contains("minecraft:long_night_vision") && text.contains("minecraft:oozing"), "{text}");
        let mut back = Inventory { items: [const { None }; 36], ..Default::default() };
        let rest = serde_json::from_str::<PlayerData>(&text).unwrap().restore(&mut back);
        assert!(rest.is_empty());
        assert_eq!(back.items, inv.items);
        let of = |k: usize| PotionContents::of(&back.items[k].clone().expect("还在")).expect("有药水内容").clone();
        assert_eq!(of(3), PotionContents { potion: modapi::Potion::parse("minecraft:long_night_vision"), ..Default::default() });
        assert_eq!(of(20), want);
    });
}

// 审查意见：短写法收下以后统一成长的，收得下、发不出去的药水不收
#[test]
fn potions_too_long_to_send_are_refused() {
    installed(here!("potions_too_long_to_send_are_refused"), || {
        let packet = |n: usize| {
            let mut p = server::stack::plain(&filled("potion", "water"));
            let mut o = protocol::FriendlyByteBuf::new();
            o.write_utf_max(&format!("{{\"minecraft:potion_contents\":{{custom_effects:[{}]}}}}", vec!["{id:luck}"; n].join(",")), 1 << 18).expect("写得下");
            p.components[0].1 = o.into_vec().into();
            server::stack::read(&p)
        };
        let small = packet(10).expect("短的照收").expect("是一个药水");
        assert_eq!(modapi::PotionContents::of(&small).map(|c| c.custom_effects.len()), Some(10));
        assert!(packet(20_000).is_err(), "写成长的有几十万个字");
    });
}

// vanilla-extra-potions / 药水随存档和联机 / 联机（手里的；需求正文：地上的、颜色一样）
#[test]
fn others_see_the_same_potion() {
    use crate::scenario_player_attachments::Party;
    installed(here!("others_see_the_same_potion"), || {
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let held = filled("potion", "healing");
        let mut p = Party::new(&[m]);
        p.enter("Alice", 0);
        p.enter("Bob", 4);
        p.there("Alice", |g| {
            g.inv.items = [const { None }; 36];
            (g.inv.items[0], g.inv.selected) = (Some(held), 0);
        });
        let same = |s: &sim::item::Stack| {
            s.name() == "potion" && modapi::PotionContents::of(s).is_some_and(|c| c.is("minecraft:healing") && c.color() == 0xF8_2423)
        };
        let alice = protocol::Uuid::offline_player("Alice");
        p.wait("Bob 看见 Alice 手里的治疗药水", |p| {
            let people = p.client("Bob").c.replica.entities.people.list();
            people.iter().find(|x| x.uuid == alice).and_then(|x| x.inv.selected_stack()).is_some_and(|s| same(&s))
        });
        // 等 Alice 自己也拿着，再丢到地上
        p.wait("Alice 手里有了", |p| p.client("Alice").c.game.inv.selected_stack().is_some_and(|s| same(&s)));
        p.client("Alice").act(game::Action::PlayerAction { action: game::PlayerAct::DropItem, pos: glam::IVec3::ZERO, direction: glam::IVec3::ZERO });
        p.wait("Bob 看见地上的治疗药水", |p| p.client("Bob").c.replica.entities.drops().iter().any(|d| same(&d.stack)));
    });
}

// mod-particles / 身上的效果冒粒子 / 别的客户端看得到
#[test]
fn others_see_effect_particles() {
    use crate::scenario_player_attachments::Party;
    installed(here!("others_see_effect_particles"), || {
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let mut p = Party::new(&[m]);
        p.enter("Alice", 0);
        p.enter("Bob", 4);
        p.there("Alice", |g| g.player.add_effect(modapi::MobEffectInstance::new(sim::vitals::Effect::Speed, 100_000, 0)));
        for who in ["Alice", "Bob"] {
            p.wait(&format!("{who} 看见 Alice 身上冒迅捷的粒子"), |p| {
                let at = p.there("Alice", |g| g.player.pos);
                let want = [0x33, 0xEB, 0xFF].map(|c| c as f32 / 255.0);
                let near = |x: &modapi::client::particle::SpriteParticle| x.pos.distance(at) < 3.0 && x.color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3);
                p.client(who).fx.world.fx.iter().any(|(id, x)| id.as_str() == "minecraft:entity_effect" && near(x))
            });
        }
    });
}

// tipped-arrows / 药箭的粒子 / 别人看得到、药没了、普通的箭
#[test]
fn others_see_a_tipped_arrow() {
    use crate::options::Act;
    use crate::scenario_player_attachments::Party;
    const BOTH: [&str; 2] = ["Alice", "Bob"];
    /// `MobEffects.POISON` 的颜色，不透明。
    const POISON: i32 = 0xFF87_A363_u32 as i32;
    /// `custom_color` 没写最高 8 位的红色。
    const CLEAR_RED: i32 = 0xFF_0000;

    /// 返回每个人那边：箭（位置、颜色、扎着没有），这一刻刚冒的 `entity_effect`（位置、颜色）。
    /// 刚冒的是 `born` 刻大的，见下面怎么定的。
    type Seen = (Option<(DVec3, i32, bool)>, Vec<(DVec3, [f32; 3])>);
    fn look(p: &mut Party, who: &str, born: i32) -> Seen {
        let r = p.client(who);
        let shot = r.c.replica.entities.shots().iter().find_map(|s| s.arrow.as_ref().map(|a| (s.pos, a.color, a.in_ground)));
        let fresh = r.fx.world.fx.iter().filter(|(id, x)| id.as_str() == "minecraft:entity_effect" && x.age == born).map(|(_, x)| (x.pos, x.color)).collect();
        (shot, fresh)
    }
    /// 这个人那边的箭还要抖几刻；看不见箭是 None。
    fn shake_of(p: &mut Party, who: &str) -> Option<u8> {
        p.client(who).c.replica.entities.shots().iter().find_map(|s| s.arrow.as_ref()).map(|a| a.shake)
    }

    installed(here!("others_see_a_tipped_arrow"), || {
        assert_eq!(crate::drawopts::particles(), 0, "前提：粒子全部放");
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let mut p = Party::new(&[m]);
        p.server.execute_console("gamerule spawn_mobs false");
        p.server.game_mut().mobs.list.clear();
        for (who, x) in BOTH.into_iter().zip([0, 4]) {
            p.enter(who, x);
        }
        let mut clear = filled("tipped_arrow", "poison");
        let red = sim::alchemy::PotionContents { custom_color: Some(CLEAR_RED as u32), ..sim::alchemy::PotionContents::of(&clear).expect("有药水").clone() };
        red.put(&mut clear);
        // (哪一支, 箭上的颜色, 粒子的颜色, 飞着扎着冒不冒)。没写最高 8 位的，原版的粒子是全透明的（`ColorParticleOption.getAlpha`），
        // 当成不冒；失效那一下的 20 个是不透明的（`create(type, r, g, b)`）
        let table = [(sim::item::Stack::named("arrow", 1).expect("有箭"), -1, [0; 3], false), (filled("tipped_arrow", "poison"), POISON, [0x87, 0xA3, 0x63], true), (clear, CLEAR_RED, [0xFF, 0, 0], false)];
        for (ammo, color, rgb, steady) in table {
            let tipped = ammo.name() == "tipped_arrow";
            p.there("Alice", |g| {
                g.mobs.shots.clear();
                g.inv.items = [const { None }; 36];
                (g.inv.items[0], g.inv.items[9], g.inv.selected) = (sim::item::Stack::named("bow", 1), Some(ammo.clone()), 0);
            });
            p.wait("Alice 手里有弓、包里有箭，上一支没了", |p| {
                let inv = &p.client("Alice").c.game.inv;
                let ready = inv.selected_stack().is_some_and(|s| s.name() == "bow") && inv.items[9].as_ref() == Some(&ammo);
                // 上一支冒的粒子也散完了
                let quiet = |r: &crate::scenario_remote_world::Remote| r.c.replica.entities.shots().is_empty() && !r.fx.world.fx.iter().any(|(id, _)| id.as_str() == "minecraft:entity_effect");
                ready && BOTH.iter().all(|who| quiet(p.client(who)))
            });
            // 真的按住右键再松开，朝南，稍微往上，别飞出看得见粒子的 32 格
            let me = p.client("Alice");
            (me.c.game.player.y_rot, me.c.game.player.x_rot) = (0.0, -10.0);
            me.c.act(Act::Use, true);
            p.run(10);
            p.client("Alice").c.act(Act::Use, false);

            let rgb = rgb.map(|c| c as f32 / 255.0);
            // 刚冒的粒子是几刻大：第一次看见粒子时最小的那个
            let mut born = [None::<i32>; 2];
            // 飞着的时候看了几刻；看见落地的那一刻冒了几个；那以后每刻冒几个
            let (mut flew, mut landing, mut ground) = ([0; 2], [None::<usize>; 2], [Vec::<usize>::new(), Vec::new()]);
            let mut last = [None::<(DVec3, i32, bool)>; 2];
            // 看见落地的那一刻起，每刻还要抖几刻
            let mut shakes = [Vec::<u8>::new(), Vec::new()];
            for t in 0.. {
                assert!(t < 900, "太久了：{last:?}");
                p.run(1);
                for (i, who) in BOTH.into_iter().enumerate() {
                    let youngest = p.client(who).fx.world.fx.iter().filter(|(id, _)| id.as_str() == "minecraft:entity_effect").map(|(_, x)| x.age).min();
                    if !tipped {
                        assert_eq!(youngest, None, "{who}：普通的箭不冒");
                    }
                    born[i] = born[i].or(youngest);
                    let (shot, fresh) = look(&mut p, who, born[i].unwrap_or(0));
                    let Some((pos, c, stuck)) = shot else {
                        assert_eq!(last[i], None, "{who}：箭一直在");
                        continue;
                    };
                    for (at, c) in &fresh {
                        assert!(at.distance(pos) < 2.0, "{who}：冒在箭旁边，箭在 {pos}，粒子在 {at}");
                        assert!(c.iter().zip(rgb).all(|(a, b)| (a - b).abs() < 1e-3), "{who}：颜色 {c:?}");
                    }
                    match last[i] {
                        // 连着两刻都在飞，上一刻就收到了颜色（一直收不到的话下面 `flew` 不够）
                        Some((_, was, false)) if !stuck && was == color => {
                            assert_eq!(c, color, "{who}：箭上的颜色");
                            assert_eq!(fresh.len(), if steady { 2 } else { 0 }, "{who}：飞的时候每刻两个");
                            flew[i] += 1;
                        }
                        Some((_, _, false)) if stuck => landing[i] = Some(fresh.len()),
                        Some((_, _, true)) => ground[i].push(fresh.len()),
                        _ => {}
                    }
                    let shake = shake_of(&mut p, who).expect("有箭");
                    if stuck {
                        shakes[i].push(shake);
                    } else {
                        assert_eq!(shake, 0, "{who}：飞着不抖");
                    }
                    last[i] = Some((pos, c, stuck));
                }
                // 普通的看它扎 30 刻，药箭看到失效以后再过 60 刻
                let enough = if tipped { 60 } else { 30 };
                let done = |g: &Vec<usize>| if tipped { g.iter().rposition(|&n| n > 0).is_some_and(|k| g[k] == 20 && g.len() - k > enough) } else { g.len() > enough };
                if ground.iter().all(done) {
                    break;
                }
            }
            for (i, who) in BOTH.into_iter().enumerate() {
                assert!(flew[i] >= 5, "{who}：前提：看它飞了 {} 刻", flew[i]);
                // 落地那一刻是 7，之后每刻少 1，到 0 为止（`AbstractArrow.shakeTime`）。走完这一刻才收到落地的话，
                // 下一刻才算落地那一刻，会看见两次 7
                let s = &shakes[i];
                let late = s[..2] == [7, 7];
                if steady {
                    assert_eq!(late, landing[i] == Some(2), "{who}：抖动和粒子说的落地是同一刻：{s:?}");
                }
                let s = &s[late as usize..];
                assert!(s.starts_with(&[7, 6, 5, 4, 3, 2, 1, 0]) && s[8..].iter().all(|&n| n == 0), "{who}：抖 7 刻，之后不再抖：{s:?}");
                if !tipped {
                    continue;
                }
                let g = &ground[i];
                assert_eq!(g.iter().filter(|&&n| n == 20).count(), 1, "{who}：失效时一次冒 20 个：{g:?}");
                let gone = g.iter().position(|&n| n == 20).unwrap();
                let puffs: Vec<usize> = (0..gone).filter(|&k| g[k] > 0).collect();
                if steady {
                    assert!(puffs.iter().all(|&k| g[k] == 1) && puffs.windows(2).all(|w| w[1] - w[0] == 5), "{who}：扎着时每 5 刻一个：{g:?}");
                    assert!(puffs.len() >= 110, "{who}：扎了大约 600 刻，冒了 {} 次", puffs.len());
                    // 头一个在落地那一刻（`inGroundTime` 是 0）。冒完粒子才收到落地的话，那一刻还照飞着的冒了 2 个，头一个在下一刻
                    let first = match landing[i] {
                        Some(1) => 4,
                        Some(2) => 0,
                        n => panic!("{who}：落地那一刻冒了 {n:?} 个"),
                    };
                    assert_eq!(puffs[0], first, "{who}：落地冒了 {:?} 个，之后 {g:?}", landing[i]);
                } else {
                    assert_eq!((landing[i], puffs.len()), (Some(0), 0), "{who}：失效以前不冒：{g:?}");
                }
                assert_eq!(last[i].map(|l| l.1), Some(-1), "{who}：颜色没了");
            }

            // 走远了再回来：第一次看见时就扎着的不抖（`onSyncedDataUpdated` 的 `firstTick`）。和药水无关，普通的箭看一次就够
            if tipped {
                continue;
            }
            let stuck = p.there("Alice", |g| g.mobs.shots[0].clone());
            p.tp("Bob", 1000);
            p.wait("Bob 看不见箭了", |p| shake_of(p, "Bob").is_none());
            // 路上花的刻数说不准，箭扎满 1200 刻会消失：换回走以前的样子
            p.there("Alice", |g| g.mobs.shots = vec![stuck]);
            p.server.execute_console("tp Bob 4.5 -60 0.5");
            let mut seen = 0;
            for t in 0.. {
                assert!(t < 2000, "Bob 一直没再看见箭");
                p.run(1);
                match shake_of(&mut p, "Bob") {
                    Some(n) => assert_eq!(n, 0, "看见以后第 {seen} 刻在抖"),
                    None => {
                        assert_eq!(seen, 0, "箭还在");
                        continue;
                    }
                }
                seen += 1;
                if seen == 20 {
                    break;
                }
            }
            assert!(p.client("Bob").c.replica.entities.shots()[0].arrow.as_ref().is_some_and(|a| a.in_ground), "前提：看见的是扎着的");
            p.tp("Bob", 4);
        }
    });
}

// thrown-potions / 碎裂看得见听得见 / 另一个客户端看见（粒子；测试里没有声音设备，声音看下一个测试收到的事件）
#[test]
fn others_see_a_splash_potion_break() {
    use crate::scenario_player_attachments::Party;
    installed(here!("others_see_a_splash_potion_break"), || {
        assert_eq!(crate::drawopts::particles(), 0, "前提：粒子全部放");
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let bottle = filled("splash_potion", "healing");
        let mut p = Party::new(&[m]);
        p.enter("Alice", 0);
        p.enter("Bob", 4);
        p.there("Alice", |g| {
            g.inv.items = [const { None }; 36];
            (g.inv.items[0], g.inv.selected) = (Some(bottle), 0);
        });
        p.wait("Alice 手里有了", |p| p.client("Alice").c.game.inv.selected_stack().is_some_and(|s| s.name() == "splash_potion"));
        // 真的按一下右键，朝南平视，前面是空的
        let me = p.client("Alice");
        (me.c.game.player.y_rot, me.c.game.player.x_rot) = (0.0, 0.0);
        me.c.act(crate::options::Act::Use, true);
        p.run(1);
        p.client("Alice").c.act(crate::options::Act::Use, false);
        let mut at = None;
        p.wait("飞起来了", |p| {
            at = p.there("Alice", |g| g.lv.thrown.first().map(|t| t.pos));
            at.is_some()
        });
        // (位置, 颜色 0..255)
        let burst = |p: &mut Party| -> Vec<(DVec3, [f32; 3])> {
            let fx = &p.client("Bob").fx.world.fx;
            fx.iter().filter(|(id, _)| id.as_str() == "minecraft:instant_effect").map(|(_, x)| (x.pos, x.color.map(|c| c * 255.0))).collect()
        };
        p.wait("Bob 看见碎了", |p| {
            at = p.there("Alice", |g| g.lv.thrown.first().map(|t| t.pos)).or(at);
            !burst(p).is_empty()
        });
        assert!(p.there("Alice", |g| g.lv.thrown.is_empty() && g.inv.items[0].is_none()), "碎了，手里没了");
        let (at, list) = (at.expect("飞过"), burst(&mut p));
        assert_eq!(list.len(), 100, "LevelEventHandler.potionSplashParticles");
        // 颜色 F82423，每个粒子整个乘一个 0.75～1 的亮度；存成整数，差不到 1
        let bright: Vec<f32> = list.iter().map(|(_, c)| c[0] / 248.0).collect();
        for ((pos, c), b) in list.iter().zip(&bright) {
            assert!(pos.distance(at) < 8.0, "在碎的地方 {at} 旁边：{pos}");
            assert!((0.747..=1.001).contains(b) && (c[1] - 36.0 * b).abs() <= 1.0 && (c[2] - 35.0 * b).abs() <= 1.0, "颜色 {c:?}");
        }
        let (min, max) = bright.iter().fold((1.0f32, 0.0f32), |(a, z), b| (a.min(*b), z.max(*b)));
        assert!(max - min > 0.1, "每个的亮度各抽各的：{min}～{max}");
    });
}

// area-effect-cloud / 云随存档和联机 / 存了再读
#[test]
fn clouds_come_back_the_same() {
    installed(here!("clouds_come_back_the_same"), || {
        use modapi::Cloud;
        use server::world::save::LevelData;
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let at = DVec3::new(6.5, 64.0, 0.5);
        let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), sim::player::GameMode::Creative);
        c.news();
        let mut w = crate::testkit::Flat::default();
        c.game.set_me(sim::commands::Me::new("甲", 7));
        let id = c.game.id;
        // 每个数都和默认的、和滞留药水的不一样，少存一个就看得出来
        let made = Cloud { duration: 700, wait_time: 12, reapplication_delay: 33, duration_on_use: -7, radius_on_use: -0.4, radius_per_tick: -0.004, ..Cloud::lingering(at, filled("lingering_potion", "night_vision"), id) };
        c.game.lv.clouds.push(made);
        for _ in 0..100 {
            c.game.tick(&mut w, &mut game::NoHost);
        }
        let [was] = &c.game.lv.clouds[..] else { panic!("应正好有一朵云") };
        assert_eq!((was.age, was.owner), (100, Some([0, 0, 0, 7])), "前提：走了 100 刻，知道是谁的");
        assert!((was.radius - (3.0 - 0.004 * 89.0)).abs() < 1e-3, "前提：缩了 89 次：{}", was.radius);
        let was = was.clone();
        let text = serde_json::to_string(&LevelData::capture(&c.game.lv, None)).unwrap();
        assert!(text.contains("minecraft:night_vision"), "存的是写法：{text}");
        let data: LevelData = serde_json::from_str(&text).unwrap();
        c.game.lv.clouds.clear();
        data.restore(&mut c.game.lv, &Default::default());
        let same = |a: &Cloud| Cloud { by: 0, key: 0, uses: 0, victims: Vec::new(), ..a.clone() };
        assert_eq!(c.game.lv.clouds.iter().map(same).collect::<Vec<_>>(), [same(&was)]);
        // 接着走；他在场，还算他的
        c.game.tick(&mut w, &mut game::NoHost);
        let now = &c.game.lv.clouds[0];
        assert_eq!((now.age, now.by), (101, id));
        assert!((now.radius - (was.radius - 0.004)).abs() < 1e-5, "{} → {}", was.radius, now.radius);
    });
}

// 审查测试（area-effect-cloud / 云随存档和联机）：存档里写坏的刻数加起来不溢出。不查溢出的编译（release）里会绕成负数，
// 所以看的是云还照不照道理走
#[test]
fn absurd_cloud_ticks_do_not_overflow() {
    installed(here!("absurd_cloud_ticks_do_not_overflow"), || {
        use modapi::Cloud;
        use server::world::save::LevelData;
        server::world::save::install_codecs(&crate::hooks::shared());
        const MAX: i32 = i32::MAX;
        // (改哪几个数, 30 刻以后还在不在, 被站在里面的玩家用了几次)
        let table: [(&[(&str, i32)], bool, std::ops::RangeInclusive<u32>); 5] = [
            (&[("Age", MAX), ("Duration", MAX), ("WaitTime", MAX), ("ReapplicationDelay", MAX), ("DurationOnUse", MAX)], true, 1..=1),
            (&[("Age", MAX), ("Duration", -1)], true, 1..=2),
            (&[("ReapplicationDelay", MAX)], true, 1..=1),
            (&[("DurationOnUse", MAX)], true, 2..=2),
            // 早就过了期限
            (&[("Age", MAX), ("WaitTime", i32::MIN)], false, 0..=0),
        ];
        for (numbers, stays, uses) in table {
            let at = DVec3::new(0.5, 64.0, 0.5);
            let mut c = crate::camera::Controller::new(at, sim::player::GameMode::Creative);
            c.news();
            let mut w = crate::testkit::Flat::default();
            c.game.lv.clouds.push(Cloud::lingering(at, filled("lingering_potion", "night_vision"), 0));
            let mut v = serde_json::to_value(LevelData::capture(&c.game.lv, None)).unwrap();
            for &(key, n) in numbers {
                let slot = &mut v["clouds"][0][key];
                assert!(slot.is_i64(), "前提：存档里有 {key}");
                *slot = n.into();
            }
            let data: LevelData = serde_json::from_str(&v.to_string()).unwrap();
            c.game.lv.clouds.clear();
            data.restore(&mut c.game.lv, &Default::default());
            assert_eq!(c.game.lv.clouds.len(), 1, "前提：读回来了");
            for _ in 0..30 {
                c.game.tick(&mut w, &mut game::NoHost);
            }
            assert_eq!(c.game.lv.clouds.len(), stays as usize, "{numbers:?}：还在不在");
            if let [cloud] = &c.game.lv.clouds[..] {
                assert!(!cloud.waiting() && uses.contains(&cloud.uses), "{numbers:?}：{cloud:?}");
            }
        }
    });
}

// area-effect-cloud / 云随存档和联机 / 另一个客户端看到
#[test]
fn others_see_the_cloud_shrink() {
    use crate::scenario_player_attachments::Party;
    installed(here!("others_see_the_cloud_shrink"), || {
        assert_eq!(crate::drawopts::particles(), 0, "前提：粒子全部放");
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let mut p = Party::new(&[m]);
        p.enter("Alice", 0);
        p.enter("Bob", 12);
        let at = p.there("Alice", |g| {
            let at = g.player.pos + DVec3::X * 6.0;
            g.lv.throw_item(at + DVec3::Y * 0.5, DVec3::NEG_Y, filled("lingering_potion", "night_vision"), 0.05, g.id);
            at
        });
        let mine = |p: &mut Party| p.client("Bob").c.game.lv.clouds.first().map(|c| (c.radius, c.color(), c.pos));
        let theirs = |p: &mut Party| p.there("Alice", |g| g.lv.clouds.first().map(|c| (c.radius, c.uses)));
        // Bob 那边云的范围里的药水粒子：(几刻大, 位置, 颜色)
        let puffs = |p: &mut Party| -> Vec<(i32, DVec3, [f32; 3])> {
            let fx = &p.client("Bob").fx.world.fx;
            fx.iter().filter(|(id, x)| id.as_str() == "minecraft:entity_effect" && x.pos.distance(at) < 4.0).map(|(_, x)| (x.age, x.pos, x.color)).collect()
        };
        p.wait("Bob 看见云", |p| mine(p).is_some());
        let mut old = theirs(&mut p).expect("服务端有云");
        // 被用掉以前的半径、过了几刻；Bob 上一刻看到的半径；刚冒的粒子是几刻大
        let (mut used, mut seen, mut born) = (None::<(f32, u32)>, mine(&mut p).unwrap().0, None);
        let (mut ticks, mut checked, mut out) = (0, 0, false);
        loop {
            // 踩进去，被用掉一次就出来
            if ticks == 60 {
                p.server.execute_console("tp Bob 6.5 -60 0.5");
            } else if old.1 == 1 && !out {
                p.server.execute_console("tp Bob 12.5 -60 0.5");
                out = true;
            }
            p.run(1);
            ticks += 1;
            assert!(ticks < 700, "一直不散：{old:?}");
            let Some(real) = theirs(&mut p) else { break };
            used = if real.1 != old.1 { Some((old.0, 0)) } else { used.map(|(r, n)| (r, n + 1)) };
            old = real;
            let Some((radius, color, pos)) = mine(&mut p) else {
                assert!(real.0 < 0.55, "第 {ticks} 刻：服务端还有 {}，Bob 那边没了", real.0);
                continue;
            };
            assert_eq!(color & 0xFF_FFFF, 0xC2_FF66);
            assert!(pos.distance(at) < 0.1, "{pos}");
            // 被用掉的消息在路上的那几刻，Bob 看到的还是用掉以前的
            let late = used.is_some_and(|(r, n)| n <= 10 && (r - radius).abs() <= 0.05);
            assert!((real.0 - radius).abs() <= 0.05 || late, "第 {ticks} 刻：Bob 看到 {radius}，服务端是 {}", real.0);
            // 等完以后每刻冒 ⌈πr²⌉ 个，在圈里，是药水的颜色；Bob 站在里面时他身上冒的分不开，不看
            let away = p.client("Bob").c.game.player.pos.distance(at) > 5.0;
            if radius < 2.9 && away && old.1 <= 1 {
                let list = puffs(&mut p);
                let youngest = list.iter().map(|x| x.0).min().expect("冒着粒子");
                assert_eq!(*born.get_or_insert(youngest), youngest, "第 {ticks} 刻没冒");
                let fresh: Vec<_> = list.iter().filter(|x| x.0 == youngest).collect();
                let count = |r: f32| (std::f32::consts::PI * r * r).ceil() as usize;
                assert!(fresh.len() == count(radius) || fresh.len() == count(seen), "第 {ticks} 刻半径 {radius}，冒了 {} 个", fresh.len());
                for (_, x, c) in fresh {
                    assert!((*x - at).with_y(0.0).length() < seen.max(radius) as f64 + 0.1 && (x.y - at.y).abs() < 0.3, "应在圈里：{x}");
                    let want = [0xC2, 0xFF, 0x66].map(|c| c as f32 / 255.0);
                    assert!(c.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-2), "颜色 {c:?}");
                }
                checked += 1;
            }
            seen = radius;
        }
        assert!(ticks >= 200 && checked >= 200, "前提：看了 {ticks} 刻，粒子数了 {checked} 刻");
        assert_eq!(old.1, 1, "前提：被用掉过一次");
        p.wait("云没了，粒子散完", |p| mine(p).is_none() && puffs(p).is_empty());
        for _ in 0..20 {
            p.run(1);
            assert!(puffs(&mut p).is_empty(), "不再冒");
        }
    });
}

// thrown-potions / 碎裂看得见听得见 / 另一个客户端看见（收到的事件：2007 带颜色 F82423，1054 是碎瓶声）
#[test]
fn splash_events_reach_the_client() {
    installed(here!("splash_events_reach_the_client"), || {
        let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), sim::player::GameMode::Creative);
        c.news();
        let mut w = crate::testkit::Flat::default();
        c.game.lv.throw_item(DVec3::new(6.5, 64.5, 0.5), DVec3::NEG_Y, filled("splash_potion", "healing"), 0.05, 0);
        let mut got = Vec::new();
        for _ in 0..3 {
            let mut t = c.game.tick(&mut w, &mut game::NoHost);
            // 发出去、收回来，取客户端拿到的
            let crate::camera::Controller { game, local, replica, .. } = &mut c;
            local.ticked(game, &mut t, &w, replica);
            got.extend(replica.effects.take());
        }
        assert!(c.game.lv.thrown.is_empty(), "前提：碎了");
        let events: Vec<_> = got.iter().filter_map(|s| if let game::Show::LevelEvent { event, pos, data } = s { Some((*event, pos.floor().as_ivec3(), *data)) } else { None }).collect();
        let cell = glam::IVec3::new(6, 64, 0);
        assert_eq!(events, [(2007, cell, 0xF8_2423), (1054, cell, 0)]);
    });
}

// mob-effect-behaviour / 死的时候起作用的效果 / 蓄风推开周围的（玩家的速度是原来的加上推力；design.md D9 的 `rmc:player_push`）
#[test]
fn a_burst_adds_to_a_runner() {
    use crate::options::Act;
    use crate::scenario_player_attachments::Party;
    installed(here!("a_burst_adds_to_a_runner"), || {
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let mut p = Party::new(&[m]);
        p.enter("Alice", 0);
        let me = p.client("Alice");
        me.c.game.player.y_rot = 0.0;
        me.c.act(Act::Forward, true);
        me.c.act(Act::Sprint, true);
        p.run(30);
        let mut old = p.client("Alice").c.game.player.delta;
        assert!(old.z > 0.1 && old.x.abs() < 1e-6, "前提：往南跑稳了：{old}");
        let before = p.there("Alice", |g| {
            // 20 刻以后她大约跑到 5.6 格外，牛在那里的西边
            let at = g.player.pos + DVec3::new(-2.5, 0.0, 5.6);
            let cow = g.mobs.spawn(Kind::Cow, at, false, false);
            let charged = sim::vitals::Effect::parse("minecraft:wind_charged").expect("有蓄风");
            g.mobs.get_mut(cow).unwrap().effects.push(sim::effect::MobEffectInstance::new(charged, 1000, 0));
            g.player.pushed
        });
        p.server.execute_console("kill @e[type=minecraft:cow]");
        assert!(p.there("Alice", |g| g.mobs.list.iter().all(|m| m.kind != Kind::Cow || !m.alive())), "前提：牛死了");

        // 每帧一刻：稳稳地跑时速度不变，推到的那一刻正好多出服务端推的那么多
        let mut kick = None;
        for t in 0..80 {
            p.run(1);
            let now = p.client("Alice").c.game.player.delta;
            if (now - old).length() > 0.05 {
                kick = Some((t, now));
                break;
            }
            old = now;
        }
        let push = p.there("Alice", |g| g.player.pushed) - before;
        let (t, now) = kick.unwrap_or_else(|| panic!("80 刻里没被推；服务端推了 {push}"));
        assert!(push.x > 0.2 && push.y > 0.0, "前提：往东、往上推：{push}");
        assert!((now - old - push).abs().max_element() < 1e-3, "第 {t} 刻：原来 {old}，推了 {push}，变成 {now}");
        assert_eq!(p.there("Alice", |g| g.player.vitals.health), 20.0, "不伤人");

        // 只推一次；真的往东飘走了，服务器也认
        let from = p.client("Alice").c.game.player.pos;
        let mut last = now.x;
        for _ in 0..20 {
            p.run(1);
            let x = p.client("Alice").c.game.player.delta.x;
            assert!(x <= last + 1e-6, "又推了一次：{last} → {x}");
            last = x;
        }
        let to = p.client("Alice").c.game.player.pos;
        assert!(to.x - from.x > 0.3 && to.z - from.z > 2.0, "边跑边飘：从 {from} 到 {to}");
        assert!((p.there("Alice", |g| g.player.pos) - to).length() < 1.5, "服务器那边也在那里");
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

// vanilla-extra-potions / 药水和物品 / 提示文字（语言文件里的 %% 是一个 %）
#[test]
fn jar_potion_tooltip_reads_like_vanilla() {
    installed(here!("jar_potion_tooltip_reads_like_vanilla"), || {
        let jar = assets::Jar::open(&crate::paths::jar().expect("要本机的原版 jar")).expect("打得开");
        let gui = crate::gui::Gui::new(Some(jar), None, "en_us");
        let text = |potion: &str| crate::gui::screen::stack_lines(&gui, &filled("potion", potion)).into_iter().map(|l| l.0).collect::<Vec<_>>();
        assert_eq!(text("swiftness"), ["Potion of Swiftness", "Speed (03:00)", "", "When Applied:", "+20% Speed"]);
        assert_eq!(text("turtle_master"), ["Potion of the Turtle Master", "Slowness IV (00:20)", "Resistance III (00:20)", "", "When Applied:", "-60% Speed"]);
    });
}

// ---------------- 酿造台（openspec 变更 vanilla-extra-brewing，specs/vanilla-extra-brewing/spec.md） ----------------

/// 同 [`installed`]，酿造配方也读进来：它们在官方 jar 里，规则表头一次用到时才读，所以在那之前给。
fn brewing(test: &str, body: impl FnOnce()) {
    installed(test, || {
        modjar::set_official(Some(crate::paths::jar().expect("要本机的原版 jar，酿造配方在里面")));
        body();
    });
}

fn some(name: &str, n: u8) -> sim::item::Stack {
    sim::item::Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 在 `at` 放一个里面有 `items` 的酿造台。
fn stand_with(g: &mut modtest::Game, at: glam::IVec3, items: &[(usize, sim::item::Stack)]) {
    let state = world::blocks::reg().default_of("brewing_stand").expect("有酿造台");
    let mut e = sim::place::Edits::new(&g.world, &mut g.lv);
    e.set(at, state);
    for (i, s) in items.iter().cloned() {
        e.entity(at).items[i] = Some(s);
    }
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, s) in changed {
        g.world.set(p.into(), s);
    }
}

/// 还剩几刻、还剩几次燃料。
fn brewed(lv: &sim::level::Level, at: glam::IVec3) -> (i32, i32) {
    let s = lv.entities.get(&at).and_then(|b| b.extra.get::<vanilla_extra::brewing::Stand>()).expect("酿造台有自己的数据");
    (s.brew_time, s.fuel)
}

// vanilla-extra-brewing / 酿造台的界面 / 酿到一半（数照 26.3 `BrewingStandScreen`）；需求正文：标题居中、起过名字的显示名字、空格子有图标
#[test]
fn jar_brewing_stand_screen() {
    use crate::gui::{Gui, canvas::Canvas, screen::Screen};
    brewing(here!("jar_brewing_stand_screen"), || {
        let jar = assets::Jar::open(&crate::paths::jar().expect("要本机的原版 jar")).unwrap_or_else(|e| panic!("打不开原版 jar：{e}"));
        let mut gui = Gui::new(Some(jar), None, "en_us");
        gui.size = (427.0, 240.0);
        // 176×166 的界面居中，左上角在这
        let (left, top) = (125.0, 37.0);
        let at = glam::IVec3::new(4, 65, 4);
        let hooks = crate::hooks::shared();
        let menu = sim::uses::Menu::Mod(at, sim::menu::MenuTypes::of(&hooks).by_name("minecraft:brewing_stand").expect("酿造台有菜单"));
        let show = |lv: &sim::level::Level, gui: &mut Gui| {
            let state = world::blocks::reg().default_of("brewing_stand").expect("有酿造台");
            let mut sc = Screen::try_block(menu, state, lv, gui.size, &Default::default()).expect("应打得开");
            sc.watch(lv.entities.get(&at).cloned());
            let mut cv = Canvas::new(1.0, gui.atlas.white);
            sc.draw(gui, &mut cv, &::game::Game::new(DVec3::ZERO, sim::player::GameMode::Survival), &mut |_: &mut Gui, _: &mut Canvas, _: [f32; 4], _: f32, _: (f32, f32)| {});
            cv
        };
        // 精灵 `name` 画了哪几块：[界面里的 x、y、宽、高、取的是第几行起]
        let parts = |gui: &mut Gui, cv: &Canvas, name: &str| -> Vec<[f32; 5]> {
            let r = gui.sprite(&format!("container/{name}")).unwrap_or_else(|| panic!("前提：原版有精灵 {name}"));
            let [x0, y0, x1, y1] = [r.x, r.y, r.x + r.w, r.y + r.h].map(|v| v as f32);
            let inside = |uv: [f32; 2]| (x0..=x1).contains(&uv[0]) && (y0..=y1).contains(&uv[1]);
            // 一个四边形六个顶点，第一个是左上角，第三个是右下角
            let quads = cv.verts.chunks(6).filter(|q| inside(q[0].uv) && inside(q[2].uv));
            quads.map(|q| [q[0].pos[0] - left, q[0].pos[1] - top, q[2].pos[0] - q[0].pos[0], q[2].pos[1] - q[0].pos[1], q[0].uv[1] - y0]).collect()
        };

        let mut g = modtest::Game::with_hooks(hooks.clone(), 1);
        stand_with(&mut g, at, &[]);
        let cv = show(&g.lv, &mut gui);
        assert_eq!(parts(&mut gui, &cv, "slot/potion"), [[56.0, 51.0, 16.0, 16.0, 0.0], [79.0, 58.0, 16.0, 16.0, 0.0], [102.0, 51.0, 16.0, 16.0, 0.0]], "空着的瓶子格");
        assert_eq!(parts(&mut gui, &cv, "slot/brewing_fuel"), [[17.0, 17.0, 16.0, 16.0, 0.0]], "空着的燃料格");
        for name in ["fuel_length", "brew_progress", "bubbles"] {
            assert_eq!(parts(&mut gui, &cv, &format!("brewing_stand/{name}")), Vec::<[f32; 5]>::new(), "没在酿，不画 {name}");
        }

        stand_with(&mut g, at, &[(1, filled("potion", "water")), (3, some("nether_wart", 1)), (4, some("blaze_powder", 2))]);
        g.tick(201);
        assert_eq!(brewed(&g.lv, at), (200, 19), "前提：酿到第 200 刻");
        let cv = show(&g.lv, &mut gui);
        assert_eq!(parts(&mut gui, &cv, "slot/potion").len(), 2, "有瓶子的那格不画图标");
        assert_eq!(parts(&mut gui, &cv, "slot/brewing_fuel").len(), 0);
        assert_eq!(parts(&mut gui, &cv, "brewing_stand/brew_progress"), [[97.0, 16.0, 9.0, 14.0, 0.0]], "箭头高 28，画上面一半");
        // ⌈18 × 19 ÷ 20⌉ = 18，条长 18
        assert_eq!(parts(&mut gui, &cv, "brewing_stand/fuel_length"), [[60.0, 44.0, 18.0, 4.0, 0.0]]);
        // 剩 200、198……188 刻时的高：`BUBBLELENGTHS[剩余 / 2 % 7]`；从底下 (63, 43) 往上长，是 0 时不画
        for h in [20.0, 24.0, 29.0, 0.0, 6.0, 11.0, 16.0] {
            let cv = show(&g.lv, &mut gui);
            let want: &[[f32; 5]] = if h > 0.0 { &[[63.0, 43.0 - h, 12.0, h, 29.0 - h]] } else { &[] };
            assert_eq!(parts(&mut gui, &cv, "brewing_stand/bubbles"), want, "剩 {} 刻的气泡", brewed(&g.lv, at).0);
            g.tick(2);
        }

        // 标题在 ((176 − 宽) / 2, 6)
        for name in ["", "Potion Shop"] {
            g.lv.entities.get_mut(&at).unwrap().title = sim::item::Name::new(name);
            let title = if name.is_empty() { gui.tr("container.brewing") } else { name.to_string() };
            assert_ne!(title, "container.brewing", "前提：语言文件里有");
            let cv = show(&g.lv, &mut gui);
            let x = ((176 - gui.text_width(&title) as i32) / 2) as f32;
            let mut want = Canvas::new(1.0, gui.atlas.white);
            gui.text(&mut want, &title, left + x, top + 6.0, 0xFF40_4040, false);
            let look = |cv: &Canvas| cv.verts.iter().map(|v| (v.pos, v.uv)).collect::<Vec<_>>();
            let want = look(&want);
            assert!(!want.is_empty() && look(&cv).windows(want.len()).any(|w| w == want), "“{title}”应居中写着");
        }
    });
}

// vanilla-extra-brewing / 酿造台存档 / 酿到一半存档
#[test]
fn half_done_brewing_survives_saving() {
    use server::world::save::LevelData;
    use std::{collections::HashMap, sync::Arc};
    brewing(here!("half_done_brewing_survives_saving"), || {
        let hooks = crate::hooks::shared();
        server::world::save::install_codecs(&hooks);
        let at = glam::IVec3::new(3, 64, 5);
        let water = filled("potion", "water");
        let mut g = modtest::Game::with_hooks(hooks.clone(), 1);
        stand_with(&mut g, at, &[(0, water.clone()), (2, water), (3, some("nether_wart", 2)), (4, some("blaze_powder", 3))]);
        g.tick(151);
        assert_eq!(brewed(&g.lv, at), (250, 19), "前提：酿到第 150 刻");
        let before = g.lv.entities[&at].items.clone();

        let state = sim::level::View::block(&g.world, at);
        let data: LevelData = serde_json::from_str(&serde_json::to_string(&LevelData::capture(&g.lv, None)).unwrap()).unwrap();
        let mut back = modtest::Game::with_hooks(hooks, 1);
        back.world.set(at, state);
        let column = HashMap::from([((at.x & 15) as u32 | ((at.z & 15) as u32) << 4 | (at.y as u32) << 8, state)]);
        data.restore(&mut back.lv, &HashMap::from([((at.x >> 4, at.z >> 4), Arc::new(column))]));
        assert_eq!((brewed(&back.lv, at), &back.lv.entities[&at].items), ((250, 19), &before), "读回来和存的时候一样");

        back.tick(249);
        assert_eq!((brewed(&back.lv, at), &back.lv.entities[&at].items), ((1, 19), &before), "还差一刻");
        back.tick(1);
        let awkward = Some(filled("potion", "awkward"));
        assert_eq!(brewed(&back.lv, at), (0, 19), "没有多用燃料");
        assert_eq!(back.lv.entities[&at].items, [awkward.clone(), None, awkward, Some(some("nether_wart", 1)), Some(some("blaze_powder", 2))]);
    });
}

// vanilla-extra-brewing / 酿造台的界面 / 两个人同时看
#[test]
fn two_players_watch_the_same_stand() {
    use crate::options::Act;
    use crate::scenario_player_attachments::Party;
    use game::menu::{ContainerInput, SlotRef};
    use game::{Action, Show};
    const BOTH: [&str; 2] = ["Alice", "Bob"];
    brewing(here!("two_players_watch_the_same_stand"), || {
        let m = modlist::ALL.iter().copied().find(|m| m.id == ID).expect("模组列表里应有它");
        let mut p = Party::new(&[m]);
        p.enter("Alice", 0);
        p.enter("Bob", 4);
        let at = glam::IVec3::new(2, -60, 2);
        p.server.execute_console("setblock 2 -60 2 minecraft:brewing_stand");
        p.run(5);
        for who in BOTH {
            p.there(who, |g| g.inv.items = [const { None }; 36]);
        }
        p.wait("两个人都空着手", |p| BOTH.iter().all(|w| p.client(w).c.game.inv.items == [const { None }; 36]));
        let stand = p.server.block(at.x, at.y, at.z).expect("前提：酿造台放上了");
        p.wait("两个人都看得见酿造台", |p| BOTH.iter().all(|w| p.client(w).block(at.to_array()) == Some(stand)));
        // 各自看着中间那根杆，按一下右键
        for who in BOTH {
            let r = p.client(who);
            let me = &mut r.c.game.player;
            let d = at.as_dvec3() + DVec3::new(0.5, 0.5, 0.5) - (me.pos + DVec3::Y * me.eye_height_target() as f64);
            me.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            me.x_rot = (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32;
            r.alone();
            r.c.act(Act::Use, true);
            r.c.act(Act::Use, false);
        }
        p.wait("两个人都打开了",|p| BOTH.iter().all(|w| p.client(w).c.replica.inventory.menu.id != 0));

        // Alice 从物品栏里 Shift 点进去：水瓶、地狱疣、烈焰粉
        let things = [(9, filled("potion", "water"), 0), (10, some("nether_wart", 1), 3), (11, some("blaze_powder", 1), 4)];
        p.there("Alice", |g| things.iter().for_each(|(k, s, _)| g.inv.items[*k] = Some(s.clone())));
        p.wait("Alice 收到了东西", |p| p.client("Alice").c.game.inv.items[11].is_some());
        for (k, s, to) in things {
            let a = p.client("Alice");
            let menu = &a.c.replica.inventory.menu;
            let slot_num = menu.slots.iter().position(|&r| r == SlotRef::Inv(k)).expect("菜单里有物品栏") as i16;
            let container_id = menu.id;
            a.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::QuickMove });
            // 烈焰粉马上烧掉，燃料格又空了
            if to != 4 {
                p.wait("Bob 看见放进来了", |p| p.client("Bob").c.replica.inventory.menu.bag.get(to) == Some(&Some(s.clone())));
            }
        }
        for who in BOTH {
            p.wait("看见开始酿了，燃料剩 19 次", |p| matches!(p.client(who).c.replica.block_entities.get(at).and_then(|b| b.extra.get::<vanilla_extra::brewing::Stand>()), Some(s) if s.fuel == 19 && s.brew_time > 0));
        }
        let left = |p: &mut Party, who: &str| p.client(who).c.replica.block_entities.get(at).and_then(|b| b.extra.get::<vanilla_extra::brewing::Stand>()).map(|s| s.brew_time).expect("看得见进度");
        let was = BOTH.map(|w| left(&mut p, w));
        p.run(40);
        for (who, was) in BOTH.into_iter().zip(was) {
            assert!(left(&mut p, who) < was, "{who} 看见的进度应往前走");
        }

        // 快酿好时不再走客户端的帧（帧里会把声音放掉），直接收包，看两边各收到什么
        p.wait("快酿好了", |p| brewed(&p.server.game_mut().lv, at).0 <= 20);
        let mut heard = [0, 0];
        for _ in 0..200 {
            p.server.tick();
            for (who, n) in BOTH.into_iter().zip(&mut heard) {
                let c = &mut p.client(who).c;
                crate::replica::deliver(&mut c.local.connection, &mut c.replica);
                *n += c.replica.effects.take().iter().filter(|s| matches!(s, Show::LevelEvent { event: 1035, pos, .. } if pos.floor().as_ivec3() == at)).count();
            }
            crate::scenario_remote_world::nap();
        }
        assert_eq!(heard, [1, 1], "两个人各听到一声");
        for who in BOTH {
            assert_eq!(p.client(who).c.replica.inventory.menu.bag[0], Some(filled("potion", "awkward")), "{who} 看见酿好了");
        }
    });
}
