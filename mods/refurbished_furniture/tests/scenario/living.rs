//! 场景测试：装没装、连起来的样子、坐、弹、冲水（openspec 变更 refurbished-furniture-mod，`specs/refurbished-furniture/spec.md`）。

use crate::testkit::{FEET, Rig, TOP, block, st};
use game::{Action, Someone};
use glam::{DVec3, IVec3};
use refurbished_furniture::table::{TABLE, recipes};
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::place::{DOWN, UP, Use, vec};
use sim::player::{GameMode, Player};
use world::reg;

// refurbished-furniture / 默认不装 / 默认的游戏
#[test]
fn off_by_default() {
    assert!(modlist::optional("refurbished_furniture"));
    assert!(modlist::selected(None).unwrap().iter().all(|m| m.id != "refurbished_furniture"));
    // 注册表一个进程只有一份，别的测试要装上它，所以换个进程查
    const CHILD: &str = "RMC_TEST_FURNITURE_OFF";
    if std::env::var_os(CHILD).is_some() {
        modtest::install_test_mods();
        assert!(reg().blocks.iter().all(|b| !b.name.starts_with("refurbished_furniture:")));
        for n in ["oak_chair", "refurbished_furniture:oak_chair", "refurbished_furniture:wrench"] {
            assert!(reg().item(n).is_none(), "不该有 {n}");
        }
        println!("{CHILD}-DONE");
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["living::off_by_default", "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .expect("起不了子进程");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains(&format!("{CHILD}-DONE")), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
}

// refurbished-furniture / 默认不装 / 装上：每一行都登记了，每条配方的材料和成品都有
#[test]
fn everything_is_there() {
    let _r = Rig::new();
    for n in ["workbench", "oak_chair", "yellow_sofa", "light_fridge", "computer"] {
        let id = block(n);
        assert!(reg().block(id).name.starts_with("refurbished_furniture:"), "{n}");
        assert!(st(n, 1).is_some_and(|s| s.name().starts_with("refurbished_furniture:")), "{n} 有物品");
    }
    assert_eq!(reg().blocks.iter().filter(|b| b.name.starts_with("refurbished_furniture:")).count(), TABLE.blocks.len());
    let raw: serde_json::Value = serde_json::from_slice(include_bytes!("../../tables/recipes.json")).unwrap();
    let all = recipes();
    let n = |k: &str| raw[k].as_array().unwrap().len();
    let got = [all.bench.len(), all.oven.len(), all.freeze.len(), all.fry.len(), all.microwave.len(), all.toast.len(), all.slice.len(), all.combine.len()];
    assert_eq!(got, ["workbench", "oven", "freeze", "fry", "microwave", "toast", "slice", "combine"].map(n), "每条的成品都有");
    assert!(all.bench.iter().all(|b| b.need.iter().all(|(ids, _)| !ids.is_empty())), "工作站的材料都认得");
    for l in [&all.oven, &all.freeze, &all.fry, &all.microwave, &all.toast] {
        assert!(l.iter().all(|b| !b.0.is_empty()));
    }
}

// refurbished-furniture / 连起来的样子 / 三张沙发
#[test]
fn three_sofas() {
    let mut r = Rig::new();
    let far = sim::collide::Aabb::at_feet(DVec3::new(0.5, 64.0, -9.0), 0.6, 1.8);
    let at = [0, 1, 2].map(|x| IVec3::new(x, 64, 0));
    for p in at {
        let u = Use { pos: p + vec(DOWN), face: UP, point: p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), inside: false, yaw: 0.0, pitch: 60.0, shift: false };
        r.edit(|e| e.place(block("yellow_sofa"), u, &far)).expect("放得下");
    }
    let shape = |r: &Rig, p: IVec3| reg().get(r.at(p), "shape").expect("沙发有样子").to_string();
    let all = at.map(|p| shape(&r, p));
    assert!(all[0] != all[1] && all[1] != all[2] && all[0] != all[2], "左、中、右各一种：{all:?}");
    r.edit(|e| e.dig_quiet(at[1], None, true));
    let left = [at[0], at[2]].map(|p| shape(&r, p));
    assert_eq!(left, ["default", "default"], "单人的");
}

// refurbished-furniture / 坐、弹和冲水：椅子、凳子、沙发、马桶坐得下
#[test]
fn sitting() {
    let mut r = Rig::new();
    for (i, n) in ["oak_chair", "red_stool", "yellow_sofa", "oak_toilet"].into_iter().enumerate() {
        let p = r.put(n, [i as i32 * 3, 64, 0]);
        r.g.seat = None;
        if n == "oak_toilet" {
            // 空马桶头一下是放水
            r.click(p, [0.5, 0.5, 0.5], None, false);
            assert_eq!((r.home(p).amount, r.g.seat.is_none()), (1000, true));
        }
        r.click(p, [0.5, 0.5, 0.5], None, false);
        r.tick();
        assert_eq!(r.g.seat.map(|s| s.pos), Some(p), "{n}");
    }
}

// refurbished-furniture / 坐、弹和冲水 / 蹦床
#[test]
fn trampoline_bounces() {
    let mut r = Rig::new();
    let p = r.put("white_trampoline", [0, 64, 0]);
    let p2 = p.as_dvec3();
    r.g.player.pos = p2 + DVec3::new(0.5, 7.0, 0.5);
    r.g.player.delta = DVec3::ZERO;
    r.g.player.on_ground = false;
    let mut up = 0.0f64;
    for _ in 0..60 {
        r.tick();
        up = up.max(r.g.player.delta.y);
    }
    assert!(up > 0.3, "应弹起来，最快 {up}");
    assert_eq!(r.g.player.vitals.health, 20.0, "不摔伤");
    // 对照：没有蹦床要摔伤
    r.edit(|e| e.set(p, world::AIR));
    r.g.player.pos = p2 + DVec3::new(0.5, 7.0, 0.5);
    r.g.player.delta = DVec3::ZERO;
    r.g.player.on_ground = false;
    r.run(60);
    assert!(r.g.player.vitals.health < 20.0);
}

// refurbished-furniture / 坐、弹和冲水 / 冲马桶
#[test]
fn flushing() {
    let mut r = Rig::new();
    let p = r.put("oak_toilet", [0, 64, 0]);
    r.click(p, TOP, st("water_bucket", 1), false);
    assert_eq!(r.home(p).amount, 1000, "前提：有水");
    r.sweep();
    let pos = p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5);
    r.edit(|e| e.lv.events.push(sim::level::Event::Throw { pos, vel: DVec3::ZERO, stack: st("dirt", 1).unwrap() }));
    r.g.player.pos.z -= 6.0;
    r.run(2);
    assert_eq!(r.loose("dirt"), 1, "前提：丢进去了");
    // 点水箱那么高的地方是冲水
    r.click(p, TOP, None, false);
    r.run(3);
    assert_eq!(r.loose("dirt"), 0);
    assert!(r.g.seat.is_none(), "没有坐下去");
}

// mod-block-physics / 坐在方块上 / 坐下和站起来
#[test]
fn one_seat_one_person() {
    let mut r = Rig::new();
    let p = r.put("oak_chair", [0, 64, 0]);
    let mut s = Someone::new(Me::new("乙", 2), GameMode::Survival);
    s.player = Player::new(FEET, GameMode::Survival);
    (s.player.on_ground, s.spawned) = (true, true);
    let yi = r.g.join(s);
    let sit = |r: &mut Rig| {
        r.click(p, [0.5, 0.5, 0.5], None, false);
        r.tick();
    };
    sit(&mut r);
    assert_eq!(r.g.seat.map(|s| s.pos), Some(p));
    let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::splat(0.5), inside: false };
    let try_sit = |r: &mut Rig| {
        let w = &mut r.w;
        r.g.as_player(yi, |g| g.act(Action::UseItemOn { hit }, w)).unwrap();
        r.tick();
        r.g.as_player(yi, |g| g.seat.map(|s| s.pos)).unwrap()
    };
    assert_eq!(try_sit(&mut r), None, "有人坐着");
    r.g.hands_on.keys.shift = true;
    r.run(2);
    r.g.hands_on.keys.shift = false;
    assert!(r.g.seat.is_none(), "潜行就下来");
    assert_eq!(try_sit(&mut r), Some(p));
}

// mod-block-physics / 坐在方块上 / 凳子拆了
#[test]
fn the_seat_is_gone() {
    let mut r = Rig::new();
    let p = r.put("red_stool", [0, 64, 0]);
    r.click(p, [0.5, 0.5, 0.5], None, false);
    r.tick();
    assert!(r.g.seat.is_some(), "前提：坐着");
    r.edit(|e| e.dig_quiet(p, None, true));
    r.run(2);
    assert!(r.g.seat.is_none());
}

// mod-block-physics / 方块弹人 / 起跳更高
#[test]
fn trampoline_jumps_higher() {
    let mut r = Rig::new();
    let p = r.put("white_trampoline", [0, 64, 0]);
    let mut jump = |r: &mut Rig| {
        r.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let top = reg().collision(r.at(p)).iter().map(|b| b[4]).fold(0.0f32, f32::max);
        r.g.player.pos.y += top as f64;
        r.g.player.delta = DVec3::ZERO;
        r.g.player.on_ground = true;
        r.run(12);
        r.g.hands_on.keys.jump = true;
        let from = r.g.player.pos.y;
        let mut high = 0.0f64;
        for _ in 0..15 {
            r.tick();
            r.g.hands_on.keys.jump = false;
            high = high.max(r.g.player.pos.y - from);
        }
        high
    };
    let on = jump(&mut r);
    r.edit(|e| e.set(p, world::AIR));
    let off = jump(&mut r);
    assert!((1.2..1.3).contains(&off), "对照：平地上跳 {off}");
    assert!(on > off * 1.5, "蹦床上跳 {on}，平地上 {off}");
}

// mod-block-physics / 方块自己掉下去 / 底下空了
#[test]
fn a_plate_falls() {
    let mut r = Rig::new();
    let under = r.put("stone", [0, 66, 0]);
    let p = r.put("plate", [0, 67, 0]);
    let was = r.at(p);
    r.run(10);
    assert_eq!(r.at(p), was, "底下有东西就不掉");
    r.edit(|e| e.dig_quiet(under, None, true));
    r.run(40);
    assert_eq!(r.at(p), world::AIR);
    assert_eq!(r.at(IVec3::new(0, 64, 0)), was, "落到地上还是它");
}

// mod-block-physics / 碰到就挨打 / 吊扇打人
#[test]
fn fan_blades_hurt() {
    let mut r = Rig::new();
    let source = r.put("light_electricity_generator", [4, 64, 0]);
    r.put("stone", [0, 66, 0]);
    let far = sim::collide::Aabb::at_feet(DVec3::new(0.5, 64.0, -9.0), 0.6, 1.8);
    let p = IVec3::new(0, 65, 0);
    let name = reg().blocks.iter().map(|b| b.name).find(|n| n.ends_with("_ceiling_fan")).expect("有吊扇");
    let u = Use { pos: p + vec(UP), face: DOWN, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: -60.0, shift: false };
    r.edit(|e| e.place(reg().default_of(name).unwrap(), u, &far)).expect("挂得上");
    assert!(r.edit(|e| refurbished_furniture::power::wire_up(e, source, p, false)));
    // 站在叶片底下、轴的旁边：正对着轴时头顶被它压着，人会蹲下来（1.5 格高），刚好够不着叶片
    const UNDER: f64 = 1.3;
    let stand = |r: &mut Rig, z: f64| {
        r.g.player.pos = DVec3::new(0.5, 64.0, z);
        r.g.player.vitals.health = 20.0;
        // 吃饱了一直在回血：看这一段里最低到多少
        (0..20).fold(20.0f32, |low, _| {
            r.run(1);
            low.min(r.g.player.vitals.health)
        })
    };
    assert_eq!(stand(&mut r, UNDER), 20.0, "对照：没通电");
    r.fill(source, 0, "coal", 2);
    r.edit(|e| refurbished_furniture::power::toggle(e, source));
    r.run(3);
    assert!(r.lit(p), "前提：通了电");
    assert!(stand(&mut r, UNDER) < 20.0);
    r.run(20);
    assert_eq!(stand(&mut r, -6.5), 20.0, "走开以后不掉");
    r.g.player.mode = GameMode::Creative;
    assert_eq!(stand(&mut r, UNDER), 20.0, "创造模式不受伤");
}
