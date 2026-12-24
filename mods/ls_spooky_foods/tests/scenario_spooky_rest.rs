//! 场景测试：Spooky Foods 吃完后的其余分支（openspec 变更 mod-effects-particles，规格 mod-effects 最后一条需求，
//! design.md D6～D9、D13）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 吃完走 `sim::item_behavior::settle`，拿到交出的命令；着火、冻结、爆炸、粒子、生成生物按命令断言，要看执行结果的
//!   再用 [`Game::apply`]、[`Game::live`] 执行。点燃和玩家受爆炸伤害在 client 执行，不在本文件；
//! - 玩家站在 x、z 都不是整数、z 是负数的地方，位置写死成原点、取整取错方向都能抓出来；
//! - 期望值照规格写死在本文件里，不从 `ls_spooky_foods::table` 读。

use modapi::{BlockId, DVec3, Effect, ExplosionInteraction, IVec3, Identifier, ParticleCmd, reg};
use modtest::sim::hooks::Cmd;
use modtest::sim::item_behavior::settle;
use modtest::sim::player::{GameMode, Player};
use modtest::{Game, RulesDir};

// ---------------- 辅助 ----------------

/// 玩家脚下的位置，和它所在的格。
const FEET: DVec3 = DVec3::new(10.3, 64.0, -7.6);
const CELL: IVec3 = IVec3::new(10, 64, -8);

/// 一局：装好 Spooky Foods，满血的生存玩家站在 [`FEET`]。物品行为在全局表里，事件总线不用带模组。
/// 返回的规则目录要留到测试结束，drop 时自己删。
fn game(seed: u64) -> (Game, RulesDir) {
    modtest::install_test_mods_with(&[&ls_spooky_foods::MOD]);
    let d = RulesDir::new();
    let mut g = Game::with_seed(&[], d.path(), seed).expect("建一局");
    g.player = Player::new(FEET, GameMode::Survival);
    (g, d)
}

fn item(name: &str) -> BlockId {
    let full = format!("ls_spooky_foods:{name}");
    reg().item(&full).unwrap_or_else(|| panic!("查不到物品 {full}"))
}

/// 吃完一个，返回交出的命令，不执行。
fn eat(g: &mut Game, name: &str) -> Vec<Cmd> {
    let it = item(name);
    let food = g.player.vitals.food;
    g.player.vitals.food = 0;
    let cmds = settle(&mut g.player, it, &mut g.lv);
    assert!(g.player.vitals.food > 0, "{name} 没有真的吃下去");
    g.player.vitals.food = food;
    cmds
}

/// 玩家身上这种效果的（剩余刻, 等级）。
fn effect(g: &Game, e: Effect) -> Option<(i32, u8)> {
    g.player.vitals.effects.iter().find(|x| x.0 == e).map(|x| (x.1, x.2))
}

/// 命令里的生成生物，连延后命令里面的一起找。
fn spawns(cmds: &[Cmd], out: &mut Vec<(Identifier, IVec3)>) {
    for c in cmds {
        match c {
            Cmd::SpawnMob { entity, pos } => out.push((*entity, *pos)),
            Cmd::After { cmds, .. } => spawns(cmds, out),
            _ => {}
        }
    }
}

/// 吃 1000 次，按先后返回交出的生成生物；每只都要在玩家所在的格，一次最多各种一只。
fn spawns_of_1000(name: &str, seed: u64) -> Vec<Identifier> {
    let (mut g, _d) = game(seed);
    let mut all = Vec::new();
    for i in 0..1000 {
        let mut one = Vec::new();
        spawns(&eat(&mut g, name), &mut one);
        for (k, (id, pos)) in one.iter().enumerate() {
            assert_eq!(*pos, CELL, "{name} 第 {i} 次生成 {id} 的位置应是玩家所在的格");
            assert!(one[..k].iter().all(|x| x.0 != *id), "{name} 第 {i} 次一口气生成了两只 {id}");
        }
        all.extend(one.into_iter().map(|x| x.0));
    }
    all
}

// ---------------- 场景 ----------------

// mod-effects / Spooky Foods 吃完后的其余分支 / 岩浆曲奇先着火后抗火
#[test]
fn magma_cookie_burns_then_resists_fire() {
    let (mut g, _d) = game(1);
    let cmds = eat(&mut g, "magma_cookie");
    // 15 秒 = 300 刻，由 client 执行
    assert_eq!(cmds.iter().filter(|c| matches!(c, Cmd::Fire(_))).collect::<Vec<_>>(), [&Cmd::Fire(15)], "当刻点燃 15 秒：{cmds:?}");
    assert!(!cmds.iter().any(|c| matches!(c, Cmd::Potion(Effect::FireResistance, ..))), "当刻不该有抗火：{cmds:?}");
    let later: Vec<_> = cmds.iter().filter_map(|c| if let Cmd::After { ticks, cmds } = c { Some((*ticks, cmds.clone())) } else { None }).collect();
    assert_eq!(later, [(80, vec![Cmd::Potion(Effect::FireResistance, 540, 1)])], "延后 80 刻加抗火 540 刻等级 1");

    // 走一遍：交出的那一刻加上之后 79 刻都没有，第 80 刻加上（Game::live 的数法）
    g.apply(cmds);
    assert_eq!(effect(&g, Effect::FireResistance), None, "刚吃完没有抗火");
    g.live(80);
    assert_eq!(effect(&g, Effect::FireResistance), None, "还没到 80 刻");
    g.live(1);
    assert_eq!(effect(&g, Effect::FireResistance), Some((540, 1)), "80 刻后加上抗火");
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 冰冻腐肉
#[test]
fn frozen_rotten_flesh_freezes() {
    let (mut g, _d) = game(1);
    assert_eq!(g.player.vitals.frozen, 0, "吃之前没冻着");
    let cmds = eat(&mut g, "frozen_rotten_flesh");
    assert_eq!(cmds.iter().filter(|c| matches!(c, Cmd::Freeze(_))).collect::<Vec<_>>(), [&Cmd::Freeze(240)], "冻结设成 240：{cmds:?}");
    g.apply(cmds);
    assert_eq!(g.player.vitals.frozen, 240, "冻结刻数");
    assert_eq!(effect(&g, Effect::Resistance), Some((340, 1)), "抗性提升 340 刻等级 1");
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 泥巴面包给虚弱
#[test]
fn mud_bread_gives_weakness() {
    let (mut g, _d) = game(1);
    let cmds = eat(&mut g, "mud_bread");
    g.apply(cmds);
    assert_eq!(effect(&g, Effect::Weakness), Some((700, 0)), "虚弱 700 刻等级 0，实际：{:?}", g.player.vitals.effects);
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 苦力怕蛋糕爆炸但炸不伤自己
//
// 玩家受的爆炸伤害在 client 算，这里守住它的前提：抗性提升等级 10 的命令排在爆炸前面。
#[test]
fn creeper_cake_explodes_after_resistance() {
    let (mut g, _d) = game(1);
    let dirt = modtest::block("dirt");
    for x in -3..=3 {
        for y in 1..=4 {
            for z in -3..=3 {
                g.world.set(CELL + IVec3::new(x, -y, z), dirt);
            }
        }
    }
    let cmds = eat(&mut g, "creeper_cake");
    let booms: Vec<_> = cmds.iter().filter(|c| matches!(c, Cmd::Explode { .. })).collect();
    assert_eq!(booms, [&Cmd::Explode { pos: FEET, power: 2.0, interaction: ExplosionInteraction::Tnt }], "在脚下炸一次，威力 2、TNT：{cmds:?}");
    let boom = cmds.iter().position(|c| matches!(c, Cmd::Explode { .. })).unwrap();
    let guard = cmds.iter().position(|c| *c == Cmd::Potion(Effect::Resistance, 60, 10));
    assert!(guard.is_some_and(|i| i < boom), "抗性提升等级 10 要在爆炸前面：{cmds:?}");

    assert_eq!(g.at(CELL - IVec3::Y), dirt, "炸之前脚下是泥土");
    g.apply(cmds);
    assert_eq!(g.at(CELL - IVec3::Y), modapi::AIR, "脚下的泥土被炸掉");
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 幽匿牛排放音爆
#[test]
fn sculk_steak_emits_one_sonic_boom() {
    let (mut g, _d) = game(1);
    let cmds = eat(&mut g, "sculk_steak");
    g.apply(cmds);
    let got: Vec<ParticleCmd> = g.particles();
    assert_eq!(got.len(), 1, "恰好放一次粒子：{got:?}");
    let p = got[0];
    assert_eq!(p.particle.as_str(), "minecraft:sonic_boom");
    assert_eq!(p.pos, FEET, "位置是玩家脚下");
    assert_eq!(p.count, 0, "数量参数");
    // 数量是 0 时速度参数是 dist × speed
    assert_eq!(p.dist * p.speed, DVec3::new(0.0, 2.0, 0.0), "速度");
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 变质鸡肉碗一成概率出鸡
#[test]
fn spoiled_chicken_bowl_spawns_chicken_ten_percent() {
    // 位置在 spawns_of_1000 里查
    let got = spawns_of_1000("spoiled_chicken_bowl", 12345);
    let n = got.iter().filter(|id| id.as_str() == "minecraft:chicken").count();
    assert!((60..=140).contains(&n), "1000 次里生成鸡 {n} 次，应在 60..=140");
}

// mod-effects / Spooky Foods 吃完后的其余分支 / 生成的种类和概率和字节码一致
#[test]
fn spawned_kinds_and_chances_match_table() {
    // (物品, [(生物, 1000 次里的期望次数)])；空的是不生成生物的七种
    let table: [(&str, &[(&str, i32)]); 14] = [
        ("ender_egg", &[("minecraft:enderman", 400), ("minecraft:endermite", 200)]),
        ("fireball_lollipop", &[("minecraft:blaze", 200)]),
        ("phantom_ghast_drink", &[("minecraft:phantom", 200)]),
        ("skeleton_bone_broth", &[("minecraft:skeleton", 200)]),
        ("mud_bread", &[("minecraft:silverfish", 100)]),
        ("spoiled_chicken_bowl", &[("minecraft:chicken", 100)]),
        ("sculk_steak", &[("minecraft:warden", 40)]),
        ("ashen_apple", &[]),
        ("creeper_cake", &[]),
        ("frozen_rotten_flesh", &[]),
        ("magma_cookie", &[]),
        ("rotten_apple", &[]),
        ("slimy_honeycomb", &[]),
        ("spider_eye_soup", &[]),
    ];
    let mut bad = Vec::new();
    for (name, want) in table {
        let got = spawns_of_1000(name, 2024);
        for (id, expect) in want {
            let n = got.iter().filter(|g| g.as_str() == *id).count() as i32;
            // 4% 减 5 个百分点到了 0 以下，所以另外要求至少出过一次
            if n == 0 || (n - expect).abs() > 50 {
                bad.push(format!("{name}：{id} 出了 {n} 次，应是 {expect}±50"));
            }
        }
        let mut extra: Vec<&str> = got.iter().map(|g| g.as_str()).filter(|g| want.iter().all(|w| w.0 != *g)).collect();
        extra.sort_unstable();
        extra.dedup();
        if !extra.is_empty() {
            bad.push(format!("{name}：多出了 {extra:?}"));
        }
    }
    assert!(bad.is_empty(), "和对照表不一致：\n{}", bad.join("\n"));
}
