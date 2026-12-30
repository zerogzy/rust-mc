//! 场景测试：没有附魔时打人、挨打的数值，改公式之前先钉住（openspec 变更 enchantment-effects，任务 1.2）。只用权威 crate。
//!
//! 数值是引擎现在算出来的，不全和 26.3 一样；这个变更会改的，在测试上方写明。
//! 底层没有盔甲物品（在 `vanilla_extra` 里），所以护甲值用属性给：四件铁的一共 15 点（2 + 5 + 6 + 2），没有韧性。

use game::access::EditWorld;
use game::{Action, Game, NoHost, Pointed};
use glam::DVec3;
use sim::Blocks;
use sim::attribute::Attribute;
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::mob::{Kind, PLAYER};
use sim::player::GameMode;
use sim::vitals::{Cause, Effect};
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 玩家正前方（+z）2 格。
const AHEAD: DVec3 = DVec3::new(0.5, 64.0, 2.5);
/// 上面那格旁边 1 格，横扫够得着。
const BESIDE: DVec3 = DVec3::new(1.5, 64.0, 2.5);
/// 牛的血调到这么多，打不死。
const COW_HEALTH: f32 = 40.0;
/// 剑和斧都早就蓄满了的刻数。
const FULL: u32 = 30;
/// 四件铁盔甲的护甲值。
const IRON: f64 = 15.0;

/// 生存的玩家站在 [`FEET`]，不自然生成生物。
struct Play {
    g: Game,
    w: Flat,
}

impl Play {
    fn new() -> Self {
        let mut g = Game::new(FEET, GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
        g.time.speed = 1.0;
        g.time.paused = false;
        assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
        Play { g, w: Flat::default() }
    }

    /// 手里换成 `tool`，再蓄 `charge` 刻的力。
    fn armed(tool: &str, charge: u32) -> Self {
        let mut p = Play::new();
        p.g.inv.items[0] = Some(Stack::named(tool, 1).unwrap_or_else(|| panic!("前提：有物品 {tool}")));
        p.charge(charge);
        p
    }

    /// 换了东西的那一刻从 0 蓄起，之后每刻加 1。
    fn charge(&mut self, n: u32) {
        for _ in 0..n + 1 {
            self.tick();
        }
        assert_eq!(self.g.hands_on.attack_strength(), n, "前提：蓄了 {n} 刻");
        assert!(self.g.player.on_ground && self.g.player.pos == FEET, "前提：站在原地，在 {}", self.g.player.pos);
    }

    fn tick(&mut self) {
        self.g.tick(&mut self.w, &mut NoHost::default());
    }

    #[track_caller]
    fn ok(&mut self, line: &str) {
        let o = self.g.execute(line, PermissionLevel::Gamemasters, &mut self.w);
        assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{line}：{:?} {:?}", o.error, o.results);
    }

    /// 站着不动的一头牛。
    fn cow(&mut self, at: DVec3) -> u32 {
        let id = self.g.mobs.spawn(Kind::Cow, at, false, false);
        let m = self.g.mobs.get_mut(id).unwrap();
        (m.health, m.vel, m.on_ground) = (COW_HEALTH, DVec3::ZERO, true);
        id
    }

    fn attack(&mut self, id: u32) {
        self.g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut self.w);
    }

    /// 牛掉了多少血。
    fn lost(&self, id: u32) -> f32 {
        COW_HEALTH - self.g.mobs.get(id).expect("牛没了").health
    }

    fn vel(&self, id: u32) -> DVec3 {
        self.g.mobs.get(id).expect("牛没了").vel
    }

    fn worn_out(&self) -> u16 {
        self.g.inv.items[0].clone().expect("手里的东西没了").damage
    }

    /// 狼打玩家一下（原始伤害 `damage`），经世界的一刻结算，得到掉了几点血。
    fn bitten(&mut self, damage: f32) -> f32 {
        assert_eq!(self.g.lv.difficulty, Difficulty::Normal, "前提：普通难度，伤害不缩放");
        let v = &self.g.player.vitals;
        assert_eq!((v.health, v.cooldown, v.absorption), (20.0, 0, 0.0), "前提：满血，不在受伤冷却里，没有黄心");
        self.g.mobs.out.hits.push((Kind::Wolf, damage, AHEAD, PLAYER));
        self.g.world_tick(&mut self.w, false);
        assert_eq!(self.g.player.vitals.hurt_time, 10, "前提：真的挨了打");
        20.0 - self.g.player.vitals.health
    }
}

#[track_caller]
fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-4, "是 {got}，应是 {want}");
}

#[track_caller]
fn near_vec(got: DVec3, want: DVec3) {
    assert!(got.distance(want) < 1e-9, "是 {got}，应是 {want}");
}

// ---------------- 打生物：伤害 ----------------

// 钻石剑 7 点
#[test]
fn 蓄满打一下() {
    let mut p = Play::armed("diamond_sword", FULL);
    let cow = p.cow(AHEAD);
    p.attack(cow);
    assert_eq!(p.lost(cow), 7.0);
    assert_eq!(p.g.hands_on.attack_strength(), 0, "蓄力从头来");
}

// 往下落的时候打：7 × 1.5
#[test]
fn 暴击() {
    let mut p = Play::armed("diamond_sword", FULL);
    let cow = p.cow(AHEAD);
    (p.g.player.on_ground, p.g.player.fall_distance) = (false, 0.5);
    assert!(!p.g.player.sprinting && !p.g.player.flying && p.g.player.water <= 0.0, "前提：没有疾跑、飞、泡在水里");
    p.attack(cow);
    assert_eq!(p.lost(cow), 10.5);
}

// 蓄了 5 刻：k = 5.5 × 1.6 / 20 = 0.44，7 × (0.2 + 0.44² × 0.8) = 2.48416；没过 0.9，往下落也不暴击
#[test]
fn 蓄力不满() {
    for falling in [false, true] {
        let mut p = Play::armed("diamond_sword", 5);
        let cow = p.cow(AHEAD);
        if falling {
            (p.g.player.on_ground, p.g.player.fall_distance) = (false, 0.5);
        }
        p.attack(cow);
        near(p.lost(cow), 2.48416);
    }
}

// 护甲 15：7 × (1 − (15 − 7 / 2) / 25) = 3.78
#[test]
fn 打有护甲的生物() {
    let mut p = Play::armed("diamond_sword", FULL);
    let cow = p.cow(AHEAD);
    let m = p.g.mobs.get_mut(cow).unwrap();
    m.set_attribute_base(Attribute::Armor, Some(IRON));
    assert_eq!((m.attribute_value(Attribute::Armor), m.attribute_value(Attribute::ArmorToughness)), (IRON, 0.0), "前提：护甲 15，没有韧性");
    p.attack(cow);
    near(p.lost(cow), 3.78);
}

// ---------------- 打生物：击退 ----------------

// 往后 0.4、往上 0.4
#[test]
fn 站着打的击退() {
    let mut p = Play::armed("diamond_sword", FULL);
    let cow = p.cow(AHEAD);
    p.attack(cow);
    assert_eq!(p.lost(cow), 7.0, "前提：打中了");
    near_vec(p.vel(cow), DVec3::new(0.0, 0.4, 0.4));
}

// 分两下：受伤自带的 0.4，再沿朝向 0.5，中间速度减半：0.4 / 2 + 0.5；往上最多 0.4（`Player.causeExtraKnockback`）
#[test]
fn 疾跑打的击退() {
    let mut p = Play::armed("diamond_sword", FULL);
    let cow = p.cow(AHEAD);
    p.g.player.sprinting = true;
    p.g.player.delta = DVec3::new(0.0, 0.0, 0.2);
    p.attack(cow);
    assert_eq!(p.lost(cow), 7.0, "前提：打中了，不算暴击");
    near_vec(p.vel(cow), DVec3::new(0.0, 0.4, 0.7));
    assert!(!p.g.player.sprinting, "自己不再疾跑");
    near_vec(p.g.player.delta, DVec3::new(0.0, 0.0, 0.12));
}

// 站在地上的生物平时带着一点往下的速度：第一下推到 −0.0784 / 2 + 0.4 = 0.3608，第二下照样算在地上，推满 0.4（`LivingEntity.knockback` 不改 `onGround`）
#[test]
fn 连着两下击退都算在地上() {
    for sprinting in [false, true] {
        let mut p = Play::armed("diamond_sword", FULL);
        let (cow, beside) = (p.cow(AHEAD), p.cow(BESIDE));
        for id in [cow, beside] {
            p.g.mobs.get_mut(id).unwrap().vel.y = -0.0784;
        }
        p.g.player.sprinting = sprinting;
        p.attack(cow);
        // 站着打：正中的只有一下，旁边的横扫两下；疾跑：正中的两下，不横扫
        let want = if sprinting { [0.4, -0.0784] } else { [0.3608, 0.4] };
        for (id, want) in [cow, beside].into_iter().zip(want) {
            assert!((p.vel(id).y - want).abs() < 1e-7, "疾跑 {sprinting}：{}，应是 {want}", p.vel(id).y);
        }
    }
}

// ---------------- 横扫 ----------------

// 旁边的掉 1 点，从玩家那边推开 0.4，速度减半，再沿朝向（+z）推 0.4（`Player.doSweepAttack`）；够不着的没事
#[test]
fn 横扫() {
    let mut p = Play::armed("diamond_sword", FULL);
    let (cow, beside, far) = (p.cow(AHEAD), p.cow(BESIDE), p.cow(AHEAD + DVec3::X * 4.0));
    p.attack(cow);
    assert_eq!([cow, beside, far].map(|id| p.lost(id)), [7.0, 1.0, 0.0]);
    let away = (BESIDE - FEET).normalize() * 0.4;
    near_vec(p.vel(beside), away * 0.5 + DVec3::new(0.0, 0.4, 0.4));
    assert_eq!(p.vel(far), DVec3::ZERO);
}

// 蓄力 10 刻是 0.84，不横扫；11 刻是 0.92，横扫。旁边的是 1 × 蓄力
#[test]
fn 横扫要蓄力过九成() {
    // 正中的：7 × (0.2 + k² × 0.8)
    for (charge, main, side) in [(10, 5.35136, 0.0), (11, 6.13984, 0.92)] {
        let mut p = Play::armed("diamond_sword", charge);
        let (cow, beside) = (p.cow(AHEAD), p.cow(BESIDE));
        p.attack(cow);
        near(p.lost(cow), main);
        near(p.lost(beside), side);
    }
}

// 斧、疾跑、暴击都不横扫
#[test]
fn 不横扫的几种() {
    for (tool, sprinting, falling, main) in [("diamond_axe", false, false, 9.0), ("diamond_sword", true, false, 7.0), ("diamond_sword", false, true, 10.5)] {
        let mut p = Play::armed(tool, FULL);
        let (cow, beside) = (p.cow(AHEAD), p.cow(BESIDE));
        p.g.player.sprinting = sprinting;
        if falling {
            (p.g.player.on_ground, p.g.player.fall_distance) = (false, 0.5);
        }
        p.attack(cow);
        assert_eq!((p.lost(cow), p.lost(beside)), (main, 0.0), "{tool}，疾跑 {sprinting}，下落 {falling}");
    }
}

// ---------------- 玩家挨打 ----------------

#[test]
fn 没有护甲挨打() {
    let mut p = Play::new();
    assert_eq!(p.g.player.vitals.guard_now().armor, 0.0, "前提：没有护甲");
    assert_eq!(p.bitten(4.0), 4.0);
}

// 4 × (1 − (15 − 4 / 2) / 25) = 1.92
#[test]
fn 四件铁盔甲的护甲挨打() {
    let mut p = Play::new();
    p.ok(&format!("attribute @s armor base set {IRON}"));
    let guard = p.g.player.vitals.guard_now();
    assert_eq!((guard.armor, guard.toughness), (IRON as f32, 0.0), "前提：护甲 15，没有韧性");
    near(p.bitten(4.0), 1.92);
}

// 每级减两成：4 × 0.6 = 2.4；和护甲一起是 1.92 × 0.6 = 1.152
#[test]
fn 抗性提升二级挨打() {
    for (armor, want) in [(0.0, 2.4), (IRON, 1.152)] {
        let mut p = Play::new();
        p.ok(&format!("attribute @s armor base set {armor}"));
        p.g.player.affect(Effect::Resistance, 200, 1);
        assert_eq!(p.g.player.vitals.amp(Effect::Resistance), Some(1), "前提：抗性提升 II");
        near(p.bitten(4.0), want);
    }
}

// 饿的伤害标了 bypasses_effects，抗性提升减不了（`LivingEntity.getDamageAfterMagicAbsorb`）
#[test]
fn 抗性提升减不了饿() {
    let mut p = Play::new();
    p.g.player.affect(Effect::Resistance, 200, 1);
    assert!(p.g.player.hurt(Cause::Starve, 1.0));
    assert_eq!(p.g.player.vitals.health, 19.0);
}

// ---------------- 耐久 ----------------

// 剑每下 1，斧每下 2
#[test]
fn 打一下武器掉的耐久() {
    for (tool, each) in [("diamond_sword", 1), ("diamond_axe", 2)] {
        let mut p = Play::armed(tool, FULL);
        assert_eq!(p.worn_out(), 0, "前提：{tool} 是新的");
        for n in 1..=3 {
            // 每下打一头新的，免得还在受伤的无敌时间里
            let cow = p.cow(AHEAD);
            p.attack(cow);
            assert!(p.lost(cow) > 0.0, "前提：打中了");
            assert_eq!(p.worn_out(), each * n, "{tool} 打了 {n} 下");
        }
    }
}

#[test]
fn 创造模式不掉耐久() {
    for tool in ["diamond_sword", "diamond_axe"] {
        let mut p = Play::armed(tool, FULL);
        p.g.player.mode = GameMode::Creative;
        let cow = p.cow(AHEAD);
        p.attack(cow);
        assert!(p.lost(cow) > 0.0, "前提：打中了");
        assert_eq!(p.worn_out(), 0, "{tool}");
    }
}

// 挨打每件掉 max(1, 伤害 / 4)，8 点伤害是每件 2（`LivingEntity.doHurtEquipment`）；`damage_on_hurt` 是否的不掉，标了不怕火的不怕岩浆。
// 底层没有盔甲物品，用写了 `equippable` 的铁剑代替：有耐久，能穿，没有护甲值
#[test]
fn 挨打掉盔甲的耐久() {
    let mut p = Play::new();
    for slot in ["feet", "legs", "chest", "head"] {
        p.ok(&format!("item replace entity @s armor.{slot} with iron_sword[equippable={{slot:\"{slot}\"}}]"));
    }
    // 走一刻，身上穿的算进去
    p.tick();
    let worn = |p: &Play| p.g.inv.armor.clone().map(|s| s.map(|s| (s.name(), s.durability(), s.damage)));
    assert_eq!(worn(&p), [Some(("iron_sword", 250, 0)); 4], "前提：四格都穿着有耐久的");
    assert_eq!(p.bitten(8.0), 8.0, "前提：挨了 8 点");
    p.tick();
    assert_eq!(worn(&p), [Some(("iron_sword", 250, 2)); 4]);

    p.ok("item replace entity @s armor.feet with iron_sword[equippable={slot:\"feet\",damage_on_hurt:false}]");
    p.ok("item replace entity @s armor.legs with iron_sword[equippable={slot:\"legs\"},damage_resistant={types:\"#minecraft:is_fire\"}]");
    p.tick();
    let v = &mut p.g.player.vitals;
    (v.health, v.cooldown) = (20.0, 0);
    assert!(p.g.player.hurt(Cause::Lava, 4.0));
    p.tick();
    assert_eq!(p.g.inv.armor.map(|s| s.unwrap().damage), [0, 0, 3, 3], "岩浆 4 点");
}

// `LivingEntity.hurtServer`：铁砧砸在头上，先按 8 点磨头盔（2），剩 6 点再磨一次四件（1）
#[test]
fn 铁砧砸头盔() {
    let mut p = Play::new();
    for (helmet, lost, worn) in [(false, 8.0, [Some(2), None]), (true, 6.0, [Some(1), Some(3)])] {
        p.ok("item replace entity @s armor.chest with iron_sword[equippable={slot:\"chest\"}]");
        if helmet {
            p.ok("item replace entity @s armor.head with iron_sword[equippable={slot:\"head\"}]");
        }
        p.tick();
        let v = &mut p.g.player.vitals;
        (v.health, v.cooldown) = (20.0, 0);
        assert!(p.g.player.hurt(Cause::Anvil, 8.0));
        assert_eq!(p.g.player.vitals.health, 20.0 - lost, "戴头盔：{helmet}");
        p.tick();
        let a = p.g.inv.armor.clone();
        assert_eq!([a[2].clone(), a[3].clone()].map(|s| s.map(|s| s.damage)), worn, "戴头盔：{helmet}");
    }
}
