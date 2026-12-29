//! 场景测试：游戏规则和难度在玩家身上起的作用
//! （openspec 变更 commands-rules，`specs/commands-world-rules/spec.md`）。
//!
//! 需求「关于伤害和玩家的规则起作用」里 `drowning_damage`、`fall_damage`、`fire_damage`、`freeze_damage`、
//! `natural_health_regeneration` 的场景，需求「难度」里饥饿、饿到几点血为止、和平回血回饥饿、随难度变的伤害的场景。
//! 每条都测默认时的表现和改了以后的表现。
//!
//! 数值照原版 26.3：`Player.isInvulnerableTo`、`Player.hurtServer`（随难度缩放）、`FoodData.tick`、
//! `ServerPlayer.tickRegeneration`。
//!
//! 测试世界 y < 64 是石头，玩家站在 (0.5, 64, 0.5)，生存模式，没穿盔甲。规则和难度改在 `Game::lv` 上，
//! 每刻由 `Level::brief` 抄给玩家（`Game::walk`、`Game::hurt_player` 里已经调）。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block};
use sim::gamerules::{Difficulty, Rule};
use sim::mob::Kind;
use sim::player::{GameMode, Keys, Player};
use sim::vitals::{Cause, FREEZE, MAX_AIR};
use world::blocks::reg;

fn game() -> Game {
    let rules = RulesDir::new();
    Game::new(&[], rules.path()).expect("建一局")
}

/// 关掉一条布尔规则。
fn off(g: &mut Game, r: Rule) {
    assert!(g.lv.game_rules.set(r, 0), "{} 关不掉", r.def().id);
}

/// 开回一条布尔规则。
fn on(g: &mut Game, r: Rule) {
    assert!(g.lv.game_rules.set(r, 1), "{} 开不回来", r.def().id);
}

/// 玩家过一刻：抄规则、移动、再结算活着的那些事（像 client 每刻那样）。
fn step(g: &mut Game, keys: Keys) {
    g.walk(keys, 1);
    g.player.live(&g.world);
}

fn run(g: &mut Game, keys: Keys, n: u32) {
    for _ in 0..n {
        step(g, keys);
    }
}

fn still() -> Keys {
    Keys::default()
}

/// 饥饿值 10：既不自然回血（要 18 以上），也不挨饿，血量的变化只来自要测的那种伤害。
fn no_regen(g: &mut Game) {
    g.player.vitals.food = 10;
    g.player.vitals.saturation = 0.0;
}

/// 在玩家周围 3×3、从地面往上 `height` 格填上 `name`。
fn fill(g: &Game, name: &str, height: i32) {
    let b = block(name);
    for y in 64..64 + height {
        for z in -1..=1 {
            for x in -1..=1 {
                g.world.set(IVec3::new(x, y, z), b);
            }
        }
    }
}

// ───────────────────────── fall_damage ─────────────────────────

/// 生存模式的玩家从 20 格高摔到地上，返回落地后的血量。
fn fall_20(g: &mut Game) -> f32 {
    g.player = Player::new(DVec3::new(0.5, 84.0, 0.5), GameMode::Survival);
    no_regen(g);
    run(g, still(), 80);
    assert!(g.player.on_ground && g.player.pos.y == 64.0, "80 刻以后该已经落到地上：{:?}", g.player.pos);
    g.player.vitals.health
}

/// 场景「关掉摔落伤害」和「默认值下四种伤害照旧」的摔落那一条。
#[test]
fn 摔落伤害的开关() {
    // 默认：20 格摔 17 点（安全距离 3 格）
    let mut g = game();
    assert_eq!(fall_20(&mut g), 3.0, "默认规则下从 20 格高摔下来该掉 17 点血");
    assert!(g.player.alive());

    // 关掉：血量不变
    let mut g = game();
    off(&mut g, Rule::FALL_DAMAGE);
    assert_eq!(fall_20(&mut g), 20.0, "fall_damage 是 false 时摔落不该掉血");
    assert!(g.player.hurts.is_empty(), "fall_damage 是 false 时不该记受伤：{:?}", g.player.hurts);

    // 再开回来：又摔得疼了
    on(&mut g, Rule::FALL_DAMAGE);
    assert_eq!(fall_20(&mut g), 3.0, "fall_damage 开回来以后摔落该照旧掉血");
}

/// 摔落一类的伤害（原版标签 `is_fall`：摔落、摔在石笋上）都归 `fall_damage` 管；别的规则管不着它。
#[test]
fn 摔落一类的伤害都归摔落规则管() {
    for cause in [Cause::Fall, Cause::Stalagmite] {
        let mut g = game();
        off(&mut g, Rule::FALL_DAMAGE);
        assert!(!g.hurt_player(cause, 5.0), "fall_damage 是 false 时 {cause:?} 不该伤到玩家");
        assert_eq!(g.player.vitals.health, 20.0, "fall_damage 是 false 时 {cause:?} 不该掉血");

        let mut g = game();
        off(&mut g, Rule::DROWNING_DAMAGE);
        off(&mut g, Rule::FIRE_DAMAGE);
        off(&mut g, Rule::FREEZE_DAMAGE);
        assert!(g.hurt_player(cause, 5.0), "别的三条规则关了，{cause:?} 照样伤到玩家");
        assert_eq!(g.player.vitals.health, 15.0, "别的三条规则关了，{cause:?} 照样掉 5 点血");
    }
}

// ───────────────────────── drowning_damage ─────────────────────────

/// 玩家泡在水里，氧气耗尽以后又过 100 刻，返回血量。
fn drown(g: &mut Game) -> f32 {
    fill(g, "water", 8);
    no_regen(g);
    let down = Keys { shift: true, ..Default::default() };
    // 先把氧气耗尽（300 刻，留一点余量）
    let mut n = 0;
    while g.player.vitals.air > 0 {
        step(g, down);
        n += 1;
        assert!(n <= MAX_AIR + 10, "玩家泡在水里 {n} 刻氧气还没耗尽：{}", g.player.vitals.air);
    }
    assert!(g.player.eye_water, "玩家的眼睛该在水里");
    assert_eq!(g.player.vitals.health, 20.0, "氧气刚耗尽时还没掉血");
    run(g, down, 100);
    g.player.vitals.health
}

/// 场景「关掉溺水伤害」和「默认值下四种伤害照旧」的溺水那一条。
#[test]
fn 溺水伤害的开关() {
    // 默认：氧气耗尽以后每 20 刻掉 2 点，100 刻掉 5 次
    let mut g = game();
    assert_eq!(drown(&mut g), 10.0, "默认规则下氧气耗尽以后 100 刻该掉 10 点血");

    // 关掉：血量不变
    let mut g = game();
    off(&mut g, Rule::DROWNING_DAMAGE);
    assert_eq!(drown(&mut g), 20.0, "drowning_damage 是 false 时溺水不该掉血");
    assert!(g.player.vitals.air <= 0, "关掉溺水伤害以后氧气照样是耗尽的：{}", g.player.vitals.air);
    assert!(g.player.hurts.is_empty(), "drowning_damage 是 false 时不该记受伤：{:?}", g.player.hurts);

    // 别的三条关了不影响溺水
    let mut g = game();
    off(&mut g, Rule::FALL_DAMAGE);
    off(&mut g, Rule::FIRE_DAMAGE);
    off(&mut g, Rule::FREEZE_DAMAGE);
    assert_eq!(drown(&mut g), 10.0, "别的三条规则关了，溺水照样掉血");
}

/// player-state / 氧气的增减 / 水下呼吸在水里回氧气、创造模式在水里回氧气、效果没了又开始少（`LivingEntity.baseTick`）
#[test]
fn 水里回氧气() {
    use sim::vitals::Effect;
    let down = Keys { shift: true, ..Default::default() };
    let mut g = game();
    fill(&g, "water", 8);
    no_regen(&mut g);
    while g.player.vitals.air > 100 {
        step(&mut g, down);
    }
    assert!(g.player.eye_water && g.player.vitals.air == 100, "前提：眼睛在水里，氧气用到 100：{}", g.player.vitals.air);

    g.player.vitals.effects.push((Effect::WaterBreathing, 1000, 0));
    run(&mut g, down, 10);
    assert_eq!(g.player.vitals.air, 140, "有水下呼吸，每刻加 4");
    run(&mut g, down, 60);
    assert!(g.player.eye_water, "一直在水里");
    assert_eq!(g.player.vitals.air, MAX_AIR, "加满为止");
    g.player.vitals.effects.clear();
    run(&mut g, down, 10);
    assert_eq!(g.player.vitals.air, MAX_AIR - 10, "没有效果了又每刻少 1");

    g.player.vitals.air = 100;
    g.player.set_mode(GameMode::Creative);
    run(&mut g, down, 10);
    assert!(g.player.eye_water, "创造模式也还在水里");
    assert_eq!(g.player.vitals.air, 140, "创造模式每刻加 4");
}

// ───────────────────────── fire_damage ─────────────────────────

/// 场景「关掉火的伤害」和「默认值下四种伤害照旧」的岩浆那一条：生存模式的玩家站在岩浆里 40 刻。
#[test]
fn 岩浆伤害的开关() {
    // 默认：岩浆每次 4 点，受伤后 10 刻里不再掉，40 刻掉 4 次
    let mut g = game();
    fill(&g, "lava", 1);
    no_regen(&mut g);
    run(&mut g, still(), 40);
    assert!(g.player.lava > 0.0, "玩家该泡在岩浆里");
    assert_eq!(g.player.vitals.health, 4.0, "默认规则下站在岩浆里 40 刻该掉 16 点血");

    // 关掉：血量不变
    let mut g = game();
    off(&mut g, Rule::FIRE_DAMAGE);
    fill(&g, "lava", 1);
    no_regen(&mut g);
    run(&mut g, still(), 40);
    assert!(g.player.lava > 0.0, "玩家该泡在岩浆里");
    assert_eq!(g.player.vitals.health, 20.0, "fire_damage 是 false 时站在岩浆里不该掉血");
    assert!(g.player.hurts.is_empty(), "fire_damage 是 false 时不该记受伤：{:?}", g.player.hurts);

    // 中途开回来：下一刻起照旧掉血（规则每刻抄给玩家）
    on(&mut g, Rule::FIRE_DAMAGE);
    run(&mut g, still(), 40);
    assert_eq!(g.player.vitals.health, 4.0, "fire_damage 开回来以后站在岩浆里 40 刻该掉 16 点血");
}

/// 需求里点名的「站在火里」「营火」：站在火里、站在点着的营火上各 40 刻。
#[test]
fn 火和营火伤害的开关() {
    for name in ["fire", "campfire"] {
        let place = |g: &Game| {
            let b = block(name);
            if name == "campfire" {
                assert!(reg().is(b, "lit", "true"), "营火默认该是点着的");
            }
            g.world.set(IVec3::new(0, 64, 0), b);
        };

        let mut g = game();
        place(&g);
        no_regen(&mut g);
        run(&mut g, still(), 40);
        assert!(g.player.vitals.health < 20.0, "默认规则下站在 {name} 里 40 刻该掉血");

        let mut g = game();
        off(&mut g, Rule::FIRE_DAMAGE);
        place(&g);
        no_regen(&mut g);
        run(&mut g, still(), 40);
        assert_eq!(g.player.vitals.health, 20.0, "fire_damage 是 false 时站在 {name} 里不该掉血");
    }
}

/// 火一类的伤害（原版标签 `is_fire`：站在火里和营火、身上着火、岩浆、烫脚）都归 `fire_damage` 管；别的规则管不着它。
#[test]
fn 火一类的伤害都归火规则管() {
    for cause in [Cause::InFire, Cause::OnFire, Cause::Lava, Cause::HotFloor] {
        let mut g = game();
        assert!(g.hurt_player(cause, 3.0), "默认规则下 {cause:?} 该伤到玩家");
        assert_eq!(g.player.vitals.health, 17.0, "默认规则下 {cause:?} 该掉 3 点血");

        let mut g = game();
        off(&mut g, Rule::FIRE_DAMAGE);
        assert!(!g.hurt_player(cause, 3.0), "fire_damage 是 false 时 {cause:?} 不该伤到玩家");
        assert_eq!(g.player.vitals.health, 20.0, "fire_damage 是 false 时 {cause:?} 不该掉血");
        assert_eq!(g.player.vitals.hurt_time, 0, "fire_damage 是 false 时 {cause:?} 不该有受伤的反应");

        let mut g = game();
        off(&mut g, Rule::DROWNING_DAMAGE);
        off(&mut g, Rule::FALL_DAMAGE);
        off(&mut g, Rule::FREEZE_DAMAGE);
        assert!(g.hurt_player(cause, 3.0), "别的三条规则关了，{cause:?} 照样伤到玩家");
        assert_eq!(g.player.vitals.health, 17.0, "别的三条规则关了，{cause:?} 照样掉 3 点血");
    }
}

// ───────────────────────── freeze_damage ─────────────────────────

/// 玩家在细雪里冻满以后又过 100 刻，返回（血量，这 100 刻里照原版该冻伤几次）。
/// 原版 `LivingEntity.aiStep`：`tickCount % 40 == 0` 且冻满时掉 1 点。
fn freeze(g: &mut Game) -> (f32, u32) {
    fill(g, "powder_snow", 2);
    no_regen(g);
    let mut n = 0;
    while g.player.vitals.frozen < FREEZE {
        step(g, still());
        n += 1;
        assert!(n <= FREEZE + 10, "玩家在细雪里 {n} 刻还没冻满：{}", g.player.vitals.frozen);
    }
    // 冻满之前不算（那时掉的血不在场景里）
    g.player.vitals.health = 20.0;
    g.player.hurts.clear();
    let mut due = 0;
    for _ in 0..100 {
        g.walk(still(), 1);
        due += u32::from(g.player.tick_count % 40 == 0);
        g.player.live(&g.world);
    }
    assert_eq!(g.player.vitals.frozen, FREEZE, "这 100 刻里玩家该一直是冻满的");
    assert!((2..=3).contains(&due), "100 刻里该有 2 或 3 个 40 刻的整数倍：{due}");
    (g.player.vitals.health, due)
}

/// 场景「关掉冻伤」和「默认值下四种伤害照旧」的冻伤那一条。
#[test]
fn 冻伤的开关() {
    // 默认：冻满以后每 40 刻掉 1 点
    let mut g = game();
    let (health, due) = freeze(&mut g);
    assert_eq!(health, 20.0 - due as f32, "默认规则下冻满以后 100 刻该掉 {due} 点血");

    // 关掉：血量不变
    let mut g = game();
    off(&mut g, Rule::FREEZE_DAMAGE);
    let (health, _) = freeze(&mut g);
    assert_eq!(health, 20.0, "freeze_damage 是 false 时冻满了也不该掉血");
    assert!(g.player.hurts.is_empty(), "freeze_damage 是 false 时不该记受伤：{:?}", g.player.hurts);

    // 别的三条关了不影响冻伤
    let mut g = game();
    off(&mut g, Rule::DROWNING_DAMAGE);
    off(&mut g, Rule::FALL_DAMAGE);
    off(&mut g, Rule::FIRE_DAMAGE);
    let (health, due) = freeze(&mut g);
    assert_eq!(health, 20.0 - due as f32, "别的三条规则关了，冻伤照样掉血");
}

/// 四条规则都关了，不归它们管的伤害照旧（原版 `Player.isInvulnerableTo` 只看四个标签）。
#[test]
fn 四条规则管不着别的伤害() {
    for cause in [Cause::Cactus, Cause::Magic, Cause::InWall, Cause::Starve, Cause::Lightning, Cause::Generic] {
        let mut g = game();
        for r in [Rule::DROWNING_DAMAGE, Rule::FALL_DAMAGE, Rule::FIRE_DAMAGE, Rule::FREEZE_DAMAGE] {
            off(&mut g, r);
        }
        assert!(g.hurt_player(cause, 3.0), "四条规则都关了，{cause:?} 照样伤到玩家");
        assert_eq!(g.player.vitals.health, 17.0, "四条规则都关了，{cause:?} 照样掉 3 点血");
    }
    // 四类各自只归自己那条管：关一条，另外三类照旧
    let kinds = [(Rule::DROWNING_DAMAGE, Cause::Drown), (Rule::FALL_DAMAGE, Cause::Fall), (Rule::FIRE_DAMAGE, Cause::Lava), (Rule::FREEZE_DAMAGE, Cause::Freeze)];
    for (r, _) in kinds {
        for (other, cause) in kinds {
            let mut g = game();
            off(&mut g, r);
            let hit = g.hurt_player(cause, 3.0);
            assert_eq!(hit, other != r, "只关 {} 时 {cause:?} 伤不伤得到玩家", r.def().id);
            assert_eq!(g.player.vitals.health, if other != r { 17.0 } else { 20.0 }, "只关 {} 时 {cause:?} 以后的血量", r.def().id);
        }
    }
}

// ───────────────────────── natural_health_regeneration ─────────────────────────

/// 场景「关掉自然回血」：饥饿值 20、饱和大于 0、血量 10，过 200 刻。
#[test]
fn 吃饱了回血的开关() {
    let start = |g: &mut Game| {
        g.player.vitals.health = 10.0;
        assert_eq!(g.player.vitals.food, 20, "新玩家的饥饿值该是 20");
        assert!(g.player.vitals.saturation > 0.0, "新玩家的饱和该大于 0");
    };

    // 默认：回血
    let mut g = game();
    start(&mut g);
    run(&mut g, still(), 200);
    assert!(g.player.vitals.health > 10.0, "默认规则下吃饱了 200 刻该回血：{}", g.player.vitals.health);

    // 关掉：血量还是 10，饱和也没花
    let mut g = game();
    off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
    start(&mut g);
    let saturation = g.player.vitals.saturation;
    run(&mut g, still(), 200);
    assert_eq!(g.player.vitals.health, 10.0, "natural_health_regeneration 是 false 时吃饱了不该回血");
    assert_eq!(g.player.vitals.saturation, saturation, "不回血就不该花饱和");
    assert_eq!(g.player.vitals.food, 20, "不回血就不该花饥饿值");
}

/// 原版 `FoodData.tick` 的第二条回血（饥饿值 18 以上、没有饱和，每 80 刻回 1 点）也归这条规则管。
#[test]
fn 没有饱和时慢回血的开关() {
    let start = |g: &mut Game| {
        g.player.vitals.health = 10.0;
        g.player.vitals.food = 19;
        g.player.vitals.saturation = 0.0;
    };

    // 默认：第 80、160 刻各回 1 点（每次花 6 点消耗，饥饿值 19 → 18 → 17）
    let mut g = game();
    start(&mut g);
    run(&mut g, still(), 200);
    assert_eq!(g.player.vitals.health, 12.0, "默认规则下饥饿值 19、没有饱和，200 刻该回 2 点血");

    let mut g = game();
    off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
    start(&mut g);
    run(&mut g, still(), 200);
    assert_eq!(g.player.vitals.health, 10.0, "natural_health_regeneration 是 false 时不该回血");
    assert_eq!(g.player.vitals.food, 19, "不回血就不该花饥饿值");
}

// ───────────────────────── 难度：饥饿 ─────────────────────────

/// 饥饿值是 0、血量 20 的玩家在 `d` 难度下过 2000 刻。
fn starve(d: Difficulty) -> Game {
    let mut g = game();
    g.lv.difficulty = d;
    g.player.vitals.food = 0;
    g.player.vitals.saturation = 0.0;
    run(&mut g, still(), 2000);
    g
}

/// 场景「饿到掉血的下限」：简单停在 10，普通停在 1，困难饿死。
#[test]
fn 饿到掉血的下限随难度变() {
    let g = starve(Difficulty::Easy);
    assert_eq!((g.player.vitals.health, g.player.alive()), (10.0, true), "简单难度饿到 10 点血为止");

    let g = starve(Difficulty::Normal);
    assert_eq!((g.player.vitals.health, g.player.alive()), (1.0, true), "普通难度饿到 1 点血为止");

    let g = starve(Difficulty::Hard);
    assert!(!g.player.alive(), "困难难度该饿死，血量 {}", g.player.vitals.health);
    assert_eq!(g.player.vitals.health, 0.0);
    assert_eq!(g.player.vitals.dead.as_deref(), Some("death.attack.starve"), "死因该是饿死");
}

/// 饿着掉血是每 80 刻 1 点（原版 `FoodData.tick`），三种难度在到下限之前掉得一样快。
#[test]
fn 饿着每八十刻掉一点血() {
    for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
        let mut g = game();
        g.lv.difficulty = d;
        g.player.vitals.food = 0;
        g.player.vitals.saturation = 0.0;
        run(&mut g, still(), 79);
        assert_eq!(g.player.vitals.health, 20.0, "{}：第 79 刻还没掉血", d.name());
        run(&mut g, still(), 1);
        assert_eq!(g.player.vitals.health, 19.0, "{}：第 80 刻掉 1 点血", d.name());
        run(&mut g, still(), 80 * 4);
        assert_eq!(g.player.vitals.health, 15.0, "{}：400 刻掉 5 点血", d.name());
    }
}

/// 需求「和平时饥饿值不掉」：消耗攒够 4 点时，没有饱和就扣 1 点饥饿值，和平难度不扣；有饱和时哪种难度都先扣饱和
/// （原版 `FoodData.tick`）。和平这一边关掉 `natural_health_regeneration`，免得每 10 刻回的那 1 点盖住结果。
#[test]
fn 和平时饥饿值不掉() {
    // (难度, 过一刻以后的饥饿值)
    for (d, food) in [(Difficulty::Peaceful, 10), (Difficulty::Easy, 9), (Difficulty::Normal, 9), (Difficulty::Hard, 9)] {
        let mut g = game();
        g.lv.difficulty = d;
        off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
        g.player.vitals.food = 10;
        g.player.vitals.saturation = 0.0;
        g.player.vitals.exhaustion = 4.5;
        step(&mut g, still());
        assert_eq!(g.player.vitals.food, food, "{}：消耗攒够 4 点、没有饱和时的饥饿值", d.name());
        assert_eq!(g.player.vitals.exhaustion, 0.5, "{}：消耗该扣掉 4 点", d.name());

        // 有饱和：扣饱和，饥饿值不动
        let mut g = game();
        g.lv.difficulty = d;
        off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
        g.player.vitals.food = 10;
        g.player.vitals.saturation = 2.0;
        g.player.vitals.exhaustion = 4.5;
        step(&mut g, still());
        assert_eq!((g.player.vitals.food, g.player.vitals.saturation), (10, 1.0), "{}：有饱和时先扣饱和", d.name());
    }

    // 和平难度一直攒消耗，饥饿值始终不掉
    let mut g = game();
    g.lv.difficulty = Difficulty::Peaceful;
    off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
    g.player.vitals.food = 10;
    g.player.vitals.saturation = 0.0;
    for _ in 0..50 {
        g.player.vitals.exhaustion = 4.5;
        step(&mut g, still());
    }
    assert_eq!(g.player.vitals.food, 10, "和平难度消耗再多饥饿值也不掉");
    // 对照：普通难度同样的 50 次，饥饿值掉光
    let mut g = game();
    off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
    g.player.vitals.food = 10;
    g.player.vitals.saturation = 0.0;
    for _ in 0..50 {
        g.player.vitals.exhaustion = 4.5;
        step(&mut g, still());
    }
    assert_eq!(g.player.vitals.food, 0, "普通难度同样的消耗饥饿值掉到 0");
}

// ───────────────────────── 难度：和平回血回饥饿 ─────────────────────────

/// 血量 10、饥饿值 10 的玩家在 `d` 难度下过 200 刻。
fn rest(d: Difficulty, regen: bool) -> Game {
    let mut g = game();
    g.lv.difficulty = d;
    if !regen {
        off(&mut g, Rule::NATURAL_HEALTH_REGENERATION);
    }
    g.player.vitals.health = 10.0;
    g.player.vitals.food = 10;
    run(&mut g, still(), 200);
    g
}

/// 场景「和平回血回饥饿」：200 刻以后血量 20、饥饿值 20；别的难度不回。
#[test]
fn 和平回血回饥饿() {
    let g = rest(Difficulty::Peaceful, true);
    assert_eq!(g.player.vitals.health, 20.0, "和平难度 200 刻以后血量该是 20");
    assert_eq!(g.player.vitals.food, 20, "和平难度 200 刻以后饥饿值该是 20");

    // 对照：别的难度饥饿值 10 时既不回血也不回饥饿
    for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
        let g = rest(d, true);
        assert_eq!(g.player.vitals.health, 10.0, "{}：饥饿值 10 时不回血", d.name());
        assert_eq!(g.player.vitals.food, 10, "{}：饥饿值不会自己回", d.name());
    }
}

/// 和平回血回饥饿的快慢（原版 `ServerPlayer.tickRegeneration`）：每 20 刻回 1 点血和 1 点饱和，每 10 刻回 1 点饥饿值。
/// 饥饿值停在 17 以下的这一段里，血只来自和平这一条（吃饱了回血要 18 以上）。
#[test]
fn 和平回血回饥饿的快慢() {
    let mut g = game();
    g.lv.difficulty = Difficulty::Peaceful;
    g.player.vitals.health = 10.0;
    g.player.vitals.food = 10;
    g.player.vitals.saturation = 0.0;
    // 40 刻里有 2 个 20 刻的整数倍、4 个 10 刻的整数倍
    run(&mut g, still(), 40);
    assert_eq!(g.player.vitals.health, 12.0, "和平难度 40 刻回 2 点血");
    assert_eq!(g.player.vitals.food, 14, "和平难度 40 刻回 4 点饥饿值");
    assert_eq!(g.player.vitals.saturation, 2.0, "和平难度 40 刻回 2 点饱和");
}

/// 场景「和平时关掉自然回血」：血量 10、饥饿值 10，过 200 刻，都不变。
#[test]
fn 和平时关掉自然回血() {
    let g = rest(Difficulty::Peaceful, false);
    assert_eq!(g.player.vitals.health, 10.0, "和平难度、natural_health_regeneration 是 false 时血量不变");
    assert_eq!(g.player.vitals.food, 10, "和平难度、natural_health_regeneration 是 false 时饥饿值不变");
    assert_eq!(g.player.vitals.saturation, 5.0, "和平难度、natural_health_regeneration 是 false 时饱和不变");
}

// ───────────────────────── 难度：随难度变的伤害 ─────────────────────────

/// 没穿盔甲的玩家在 `d` 难度下挨一下，返回（有没有受伤，掉了几点血，这局）。
fn hit(d: Difficulty, cause: Cause, damage: f32) -> (bool, f32, Game) {
    let mut g = game();
    g.lv.difficulty = d;
    let hurt = g.hurt_player(cause, damage);
    let lost = 20.0 - g.player.vitals.health;
    (hurt, lost, g)
}

/// 场景「生物伤害按难度缩放」：原始伤害 4，和平、简单、普通、困难依次掉 0、3、4、6 点血。爆炸同样缩放。
#[test]
fn 生物和爆炸的伤害按难度缩放() {
    for cause in [Cause::Mob(Kind::Wolf), Cause::Explosion] {
        for (d, want) in [(Difficulty::Peaceful, 0.0), (Difficulty::Easy, 3.0), (Difficulty::Normal, 4.0), (Difficulty::Hard, 6.0)] {
            let (hurt, lost, g) = hit(d, cause, 4.0);
            assert_eq!(lost, want, "{}：{cause:?} 原始伤害 4 该掉 {want} 点血", d.name());
            assert_eq!(hurt, want > 0.0, "{}：{cause:?} 算不算受伤", d.name());
            if d == Difficulty::Peaceful {
                // 原版 `damage == 0.0F ? false : ...`：不算受伤，没有受伤的反应
                assert_eq!(g.player.vitals.hurt_time, 0, "和平难度被 {cause:?} 打不该有受伤的反应");
                assert_eq!(g.player.vitals.cooldown, 0, "和平难度被 {cause:?} 打不该进受伤后的无敌时间");
                assert!(g.player.hurts.is_empty(), "和平难度被 {cause:?} 打不该记受伤：{:?}", g.player.hurts);
            } else {
                // 记下的受伤：最后掉的血是缩放以后的
                assert_eq!(g.player.hurts.len(), 1, "{}：该记一次受伤", d.name());
                assert_eq!(g.player.hurts[0].0, cause);
                assert_eq!(g.player.hurts[0].1, want, "{}：记下的掉血数", d.name());
            }
        }
    }
}

/// 简单难度的 `min(d/2+1, d)`：小伤害不会被放大（原始 1 还是 1，原始 2 还是 2），大伤害减半加一；困难是 1.5 倍。
#[test]
fn 缩放公式的几个点() {
    let mob = Cause::Mob(Kind::Wolf);
    // (原始伤害, 简单, 困难)
    for (damage, easy, hard) in [(1.0, 1.0, 1.5), (2.0, 2.0, 3.0), (3.0, 2.5, 4.5), (6.0, 4.0, 9.0), (10.0, 6.0, 15.0)] {
        assert_eq!(hit(Difficulty::Peaceful, mob, damage).1, 0.0, "和平：原始伤害 {damage}");
        assert_eq!(hit(Difficulty::Easy, mob, damage).1, easy, "简单：原始伤害 {damage}");
        assert_eq!(hit(Difficulty::Normal, mob, damage).1, damage, "普通：原始伤害 {damage}");
        assert_eq!(hit(Difficulty::Hard, mob, damage).1, hard, "困难：原始伤害 {damage}");
    }
    // 困难难度原始伤害 14 就是 21 点：打死
    let (_, _, g) = hit(Difficulty::Hard, mob, 14.0);
    assert!(!g.player.alive(), "困难难度原始伤害 14 该打死满血的玩家");
    let (_, lost, g) = hit(Difficulty::Normal, mob, 14.0);
    assert!(g.player.alive() && lost == 14.0, "普通难度原始伤害 14 打不死满血的玩家");
}

/// 不随难度变的伤害（摔落、仙人掌、魔法、溺水、岩浆、饿、闪电）在四种难度下都一样，和平难度也照掉。
#[test]
fn 别的伤害不随难度变() {
    for cause in [Cause::Fall, Cause::Cactus, Cause::Magic, Cause::Drown, Cause::Lava, Cause::Starve, Cause::Lightning] {
        for d in Difficulty::ALL {
            let (hurt, lost, _) = hit(d, cause, 4.0);
            assert!(hurt, "{}：{cause:?} 该伤到玩家", d.name());
            assert_eq!(lost, 4.0, "{}：{cause:?} 原始伤害 4 该掉 4 点血", d.name());
        }
    }
}

/// 难度每刻抄给玩家：同一局里改难度，下一下就按新难度算。
#[test]
fn 改了难度下一下就按新的算() {
    let mob = Cause::Mob(Kind::Wolf);
    let mut g = game();
    no_regen(&mut g);
    assert!(g.hurt_player(mob, 4.0));
    assert_eq!(g.player.vitals.health, 16.0, "普通：掉 4 点");
    // 过了受伤后的无敌时间再打
    run(&mut g, still(), 30);
    g.lv.difficulty = Difficulty::Peaceful;
    assert!(!g.hurt_player(mob, 4.0), "改成和平以后生物打不伤玩家");
    assert_eq!(g.player.vitals.health, 16.0, "和平：不掉血");
    g.lv.difficulty = Difficulty::Easy;
    assert!(g.hurt_player(mob, 4.0));
    assert_eq!(g.player.vitals.health, 13.0, "简单：掉 3 点");
    run(&mut g, still(), 30);
    g.lv.difficulty = Difficulty::Hard;
    assert!(g.hurt_player(mob, 4.0));
    assert_eq!(g.player.vitals.health, 7.0, "困难：掉 6 点");
}
