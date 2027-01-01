//! 场景测试：enchantment-effects 的「武器的附魔」「盔甲的附魔」（openspec 变更 enchantment-effects，任务 2.1）。附魔从官方 26.3 jar 里读，
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 走 `game::Game` 的真路径：物品用 `item replace` 命令给，打人用 `Action::Attack`，挨打经世界的一刻结算。
//! 没有附魔时的数值另有 `crates/game/tests/scenario/combat_numbers.rs` 钉着。
//! 标了 `pub` 的辅助，`enchantment_wear_jar`（掉耐久、诅咒）也用。

use crate::vanilla_extra::{kind, setup};
use game::access::EditWorld;
use game::{Action, Game, NoHost, Pointed, Show};
use glam::DVec3;
use modtest::commandhost::CommandGame;
use modtest::sim;
use sim::Blocks;
use sim::attribute::Attribute;
use sim::enchantment::{ENCHANTMENTS, read};
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::command::PermissionLevel;
use sim::hooks::{Living, LivingDamagePost, LivingIncomingDamage, ModDef, Prio, Registrar};
use sim::item::Slot;
use sim::mob::{Kind, PLAYER};
use sim::player::GameMode;
use sim::vitals::Effect;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

fn jar() -> PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(HashMap<[i32; 3], BlockId>);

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

pub const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 玩家正前方（+z）2 格。
pub const AHEAD: DVec3 = DVec3::new(0.5, 64.0, 2.5);
/// 上面那格旁边 1 格，横扫够得着。
const BESIDE: DVec3 = DVec3::new(1.5, 64.0, 2.5);
/// 挨打的生物的血调到这么多，打不死。
const HEALTH: f32 = 40.0;
/// 剑早就蓄满了的刻数，也够受伤冷却（20 刻）过去。
const FULL: u32 = 30;
/// 盔甲格的名字，按 `Inventory::armor` 的次序。
const SLOTS: [&str; 4] = ["feet", "legs", "chest", "head"];

/// 附魔的名字（不带命名空间）和等级。
pub type Ench<'a> = &'a [(&'a str, i32)];

/// 没有附魔。
pub const NONE: Ench<'static> = &[];

/// 装着 `vanilla_extra`、附魔从 jar 里读的一局：生存的玩家站在 [`FEET`]，普通难度，不自然生成生物，不自己回血。
pub struct Play {
    pub g: Game,
    pub w: Flat,
    /// 最近一刻放了哪些声音（`Ticked::shows`）。
    pub heard: Vec<String>,
    /// 数据包和规则的临时目录跟着它删。
    _packs: CommandGame,
}

impl Play {
    pub fn new() -> Self {
        Self::over(crate::enchantments::game(Some(&jar())))
    }

    /// 用 `c` 的模组和命令引擎（附魔在里面）。
    pub fn over(mut c: CommandGame) -> Self {
        let mut g = Game::new(FEET, GameMode::Survival);
        g.lv.set_hooks(c.host.game.hooks.clone());
        g.mobs.set_hooks(c.host.game.hooks.clone());
        g.cmd.engine = std::mem::take(&mut c.commands);
        assert!(g.cmd.engine.enchantments().len() >= 43, "前提：读到了 jar 里的附魔");
        g.player.on_ground = true;
        g.spawned = true;
        (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
        for rule in [Rule::SPAWN_MOBS, Rule::NATURAL_HEALTH_REGENERATION, Rule::ADVANCE_WEATHER] {
            assert!(g.lv.game_rules.set(rule, 0));
        }
        assert_eq!(g.lv.difficulty, Difficulty::Normal, "前提：普通难度，伤害不缩放");
        Play { g, w: Flat::default(), heard: Vec::new(), _packs: c }
    }

    pub fn tick(&mut self) {
        let t = self.g.tick(&mut self.w, &mut NoHost::default());
        self.heard = t.shows.iter().filter_map(|s| if let Show::Sound { sound, .. } = s { Some(sound.to_string()) } else { None }).collect();
    }

    #[track_caller]
    pub fn ok(&mut self, line: &str) {
        let o = self.g.execute(line, PermissionLevel::Gamemasters, &mut self.w);
        assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{line}：{:?} {:?}", o.error, o.results);
    }

    /// 主手换成 `item`，再 [`Self::ready`]。
    #[track_caller]
    pub fn hold(&mut self, item: &str, ench: Ench) {
        self.ok(&format!("item replace entity @s weapon.mainhand with {}", text(item, ench)));
        carries(self.g.inv.items[0].clone(), item, ench);
        self.ready();
    }

    /// 穿上一件；要再 [`Self::ready`] 才算进身上。
    #[track_caller]
    pub fn wear(&mut self, slot: &str, item: &str, ench: Ench) {
        self.ok(&format!("item replace entity @s armor.{slot} with {}", text(item, ench)));
        let k = SLOTS.iter().position(|s| *s == slot).expect("盔甲格的名字");
        carries(self.g.inv.armor[k].clone(), item, ench);
    }

    /// 四格都穿上 `material` 的，附魔都是 `ench`。
    #[track_caller]
    pub fn dress(&mut self, material: &str, ench: Ench) {
        for (slot, piece) in SLOTS.iter().zip(["boots", "leggings", "chestplate", "helmet"]) {
            self.wear(slot, &format!("{material}_{piece}"), ench);
        }
    }

    /// 护甲值凑成 0：基础值减掉身上的。
    #[track_caller]
    fn no_armor(&mut self, worn: i32) {
        self.ok(&format!("attribute @s armor base set -{worn}"));
        self.ready();
        let guard = self.g.player.vitals.guard_now();
        assert_eq!((guard.armor, guard.toughness), (0.0, 0.0), "前提：护甲值是 0");
    }

    /// 清掉生物，玩家满血站回原地，等到蓄满力、受伤冷却过去。
    #[track_caller]
    pub fn ready(&mut self) {
        self.g.mobs.list.clear();
        self.home();
        for _ in 0..=FULL {
            self.tick();
        }
        assert!(self.g.hands_on.attack_strength() >= FULL, "前提：蓄满了力");
        let p = &self.g.player;
        assert!(p.on_ground && p.pos == FEET, "前提：站在原地，在 {}", p.pos);
        assert_eq!((p.vitals.health, p.vitals.cooldown, p.vitals.absorption), (20.0, 0, 0.0), "前提：满血，不在受伤冷却里，没有黄心");
    }

    /// 满血、不饿、静止地站在 [`FEET`]。
    pub fn home(&mut self) {
        let p = &mut self.g.player;
        (p.pos, p.old_pos, p.delta, p.fall_distance, p.on_ground) = (FEET, FEET, DVec3::ZERO, 0.0, true);
        (p.vitals.health, p.vitals.food, p.vitals.saturation) = (20.0, 20, 5.0);
    }

    /// 站着不动的一只，血是 [`HEALTH`]。
    pub fn mob(&mut self, kind: Kind, at: DVec3) -> u32 {
        let id = self.g.mobs.spawn(kind, at, false, false);
        let m = self.g.mobs.get_mut(id).unwrap();
        (m.health, m.vel, m.on_ground) = (HEALTH, DVec3::ZERO, true);
        assert!(m.fire <= 0 && m.effects.is_empty(), "前提：没着火，没有效果");
        id
    }

    pub fn cow(&mut self, at: DVec3) -> u32 {
        self.mob(Kind::Cow, at)
    }

    pub fn attack(&mut self, id: u32) {
        self.g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut self.w);
    }

    /// 开始往下落，下一击是暴击。
    fn falling(&mut self) {
        (self.g.player.on_ground, self.g.player.fall_distance) = (false, 0.5);
    }

    /// 生物掉了多少血。
    #[track_caller]
    pub fn lost(&self, id: u32) -> f32 {
        HEALTH - self.g.mobs.get(id).expect("生物没了").health
    }

    /// 缓慢：(等级，从 0 数；刻数)。
    #[track_caller]
    fn slowed(&self, id: u32) -> Option<(u8, i32)> {
        let m = self.g.mobs.get(id).expect("生物没了");
        m.effects.iter().find(|e| e.effect == Effect::Slowness).map(|e| (e.amplifier, e.duration))
    }

    /// 狼打玩家一下（原始伤害 `damage`），经世界的一刻结算，得到掉了几点血。
    #[track_caller]
    fn bitten(&mut self, damage: f32) -> f32 {
        self.ready();
        self.g.mobs.out.hits.push((Kind::Wolf, damage, AHEAD, PLAYER));
        self.g.world_tick(&mut self.w, false);
        assert_eq!(self.g.player.vitals.hurt_time, 10, "前提：真的挨了打");
        20.0 - self.g.player.vitals.health
    }

    /// 从 13 格高摔到石头上，得到掉了几点血。不减伤时是 13 − 3 = 10（`LivingEntity.calculateFallDamage`）。
    #[track_caller]
    pub fn fallen(&mut self) -> f32 {
        self.ready();
        let p = &mut self.g.player;
        let top = FEET + DVec3::Y * 13.0;
        (p.pos, p.old_pos, p.on_ground) = (top, top, false);
        for _ in 0..100 {
            self.tick();
            if self.g.player.on_ground {
                assert_eq!(self.g.player.pos.y, 64.0, "前提：落在石头上");
                return 20.0 - self.g.player.vitals.health;
            }
        }
        panic!("100 刻没有落地，在 {}", self.g.player.pos);
    }

    /// 身上的火烧一下（`Entity.baseTick`：剩的刻数是 20 的倍数时 1 点 `minecraft:on_fire`），得到掉了几点血。
    #[track_caller]
    pub fn burnt(&mut self) -> f32 {
        self.ready();
        // 直接写剩的刻数：火焰保护还会让 `ignite` 点得更短，那是另一个效果
        self.g.player.vitals.fire = 20;
        self.tick();
        20.0 - self.g.player.vitals.health
    }

    /// 放一只僵尸贴着玩家，护甲值凑成 0，`chest` 是它穿的胸甲（护甲值 `worn`）。时间停在半夜，免得晒着火。
    fn zombie(&mut self, chest: Slot, worn: f64) -> u32 {
        self.ready();
        self.g.time.set(18_000.0);
        self.g.time.paused = true;
        let id = self.mob(kind("zombie"), DVec3::new(0.5, 64.0, 1.7));
        let m = self.g.mobs.get_mut(id).unwrap();
        m.set_item_slot(modapi::EquipmentSlot::Chest, chest);
        m.set_attribute_base(Attribute::Armor, Some(-worn));
        assert_eq!((m.attribute_value(Attribute::Armor), m.attribute_value(Attribute::AttackDamage)), (0.0, 3.0), "前提：没有护甲，打人 3 点");
        id
    }

    /// 让僵尸自己打玩家 `n` 下。每刻两边都回满血、清掉受伤冷却、玩家站回原地，每一下单独算。
    fn mauled(&mut self, id: u32, n: usize) -> Vec<Blow> {
        let mut out = Vec::new();
        // 平常 20 刻左右一下，被推开了要走回来，给够 5 倍
        for _ in 0..n * 100 {
            if out.len() == n {
                return out;
            }
            self.home();
            self.g.player.vitals.cooldown = 0;
            self.g.inv.armor[2].as_mut().expect("胸甲没了").damage = 0;
            let m = self.g.mobs.get_mut(id).expect("僵尸没了");
            (m.health, m.invul) = (20.0, 0);
            SEEN.take();
            self.tick();
            let (player, seen) = (20.0 - self.g.player.vitals.health, SEEN.take());
            if player == 0.0 {
                assert!(seen.is_empty(), "没挨打的这一刻谁也不该受伤：{seen:?}");
                continue;
            }
            let of = |mob: bool| seen.iter().filter(|s| s.0 == mob).map(|s| (s.1, s.2)).collect::<Vec<_>>();
            assert_eq!(of(false), [("minecraft:mob_attack", 3.0)], "玩家只挨僵尸这一下，没有别的伤害");
            let wear = self.g.inv.armor[2].clone().expect("胸甲没了").damage;
            let zombie = 20.0 - self.g.mobs.get(id).expect("僵尸没了").health;
            out.push(Blow { player, zombie, wear, back: of(true) });
        }
        panic!("{} 刻里只打中 {} 下", n * 100, out.len());
    }
}

/// 僵尸打中玩家的一下。
#[derive(Debug)]
struct Blow {
    /// 玩家、僵尸各掉了多少血。
    player: f32,
    zombie: f32,
    /// 玩家的胸甲掉了多少耐久。
    wear: u16,
    /// 僵尸同一刻受的伤：(种类, 减伤之前的伤害)。
    back: Vec<(&'static str, f32)>,
}

thread_local! {
    /// [`PROBE`] 看到的伤害：(是不是生物, 种类, 原始伤害)。每个测试一个线程，互不相干。
    static SEEN: RefCell<Vec<(bool, &'static str, f32)>> = const { RefCell::new(Vec::new()) };
}

/// 记下谁受了哪种伤害。玩家的看受伤之前的事件，还在受伤冷却里的也看得到。
static PROBE: ModDef = ModDef { id: "rmc_test_thorns", deps: &[], init: probe };

fn probe(r: &mut Registrar) {
    r.on::<LivingIncomingDamage>(Prio::Normal, |ev, _| {
        if matches!(ev.entity, Living::Player(_)) {
            SEEN.with_borrow_mut(|s| s.push((false, ev.source.kind_id(), ev.original_amount)));
        }
    });
    r.on::<LivingDamagePost>(Prio::Normal, |ev, _| {
        if matches!(ev.entity, Living::Mob(_)) {
            SEEN.with_borrow_mut(|s| s.push((true, ev.source.kind_id(), ev.original_damage)));
        }
    });
}

/// 命令里的物品写法。
pub fn text(item: &str, ench: Ench) -> String {
    let list: Vec<String> = ench.iter().map(|(id, level)| format!("{id}:{level}")).collect();
    if list.is_empty() { item.to_string() } else { format!("{item}[enchantments={{{}}}]", list.join(",")) }
}

/// 这一格是 `item`，附魔正好是这些。
#[track_caller]
pub fn carries(s: Slot, item: &str, ench: Ench) {
    let s = s.unwrap_or_else(|| panic!("前提：有 {item}"));
    let want: Vec<(String, i32)> = ench.iter().map(|(id, level)| (format!("minecraft:{id}"), *level)).collect();
    assert_eq!((s.name(), read(&s, ENCHANTMENTS)), (item, want), "前提：物品和附魔");
}

#[track_caller]
pub fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-4, "是 {got}，应是 {want}");
}

// ---------------- 没有附魔 ----------------

// 装着模组、没有附魔时，数值和 `combat_numbers` 里的一样：附魔的效果不会平白起作用。这一条现在就该通过
#[test]
fn 没附魔时和没装模组一样() {
    let mut p = Play::new();
    p.hold("diamond_sword", &[]);
    let (cow, beside) = (p.cow(AHEAD), p.cow(BESIDE));
    p.attack(cow);
    assert_eq!((p.lost(cow), p.lost(beside)), (7.0, 1.0));
    let m = p.g.mobs.get(cow).unwrap();
    assert!(m.fire <= 0 && m.effects.is_empty(), "没着火，没有效果");
    assert!(m.vel.distance(DVec3::new(0.0, 0.4, 0.4)) < 1e-6, "{}", m.vel);

    p.ready();
    let cow = p.cow(AHEAD);
    p.falling();
    p.attack(cow);
    assert_eq!(p.lost(cow), 10.5, "暴击");

    // 四件铁的护甲 15：4 × (1 − (15 − 4 / 2) / 25) = 1.92
    p.dress("iron", &[]);
    near(p.bitten(4.0), 1.92);
}

// ---------------- 武器的附魔 ----------------

// enchantment-effects / 武器的附魔 / 锋利
// 锋利 V 加 1 + 4 × 0.5 = 3（jar 的 sharpness.json）：7 + 3；暴击 7 × 1.5 + 3（`Player.attack`）
#[test]
fn 锋利() {
    let mut p = Play::new();
    for (ench, plain, crit) in [(NONE, 7.0, 10.5), (&[("sharpness", 5)][..], 10.0, 13.5)] {
        p.hold("diamond_sword", ench);
        let cow = p.cow(AHEAD);
        assert_eq!(p.g.mobs.get(cow).unwrap().attribute_value(Attribute::Armor), 0.0, "前提：牛没有护甲");
        p.attack(cow);
        near(p.lost(cow), plain);

        p.ready();
        let cow = p.cow(AHEAD);
        p.falling();
        p.attack(cow);
        near(p.lost(cow), crit);
    }
}

// enchantment-effects / 武器的附魔（需求正文：附魔加的伤害乘蓄力）
// 蓄 5 刻：k = 5.5 × 1.6 / 20 = 0.44。7 × (0.2 + 0.44² × 0.8) = 2.48416，锋利 V 再加 0.44 × 3 = 1.32（`Player.attack` 的 magicBoost）
#[test]
fn 附魔加的伤害乘蓄力() {
    let mut p = Play::new();
    for (ench, want) in [(NONE, 2.48416), (&[("sharpness", 5)][..], 3.80416)] {
        p.hold("diamond_sword", ench);
        // 打一下，蓄力从头来
        let first = p.cow(AHEAD);
        p.attack(first);
        p.g.mobs.list.clear();
        for _ in 0..5 {
            p.tick();
        }
        assert_eq!(p.g.hands_on.attack_strength(), 5, "前提：蓄了 5 刻");
        let cow = p.cow(AHEAD);
        p.attack(cow);
        near(p.lost(cow), want);
    }
}

// enchantment-effects / 武器的附魔 / 只对某类生物
// 亡灵杀手 V 加 2.5 × 5 = 12.5（smite.json），7 + 12.5 = 19.5
#[test]
fn 只对某类生物() {
    let mut p = Play::new();
    // 僵尸自己有 2 点护甲：19.5 × (1 − max(2 − 19.5 / 2, 0.4) / 25) = 19.188（`CombatRules.getDamageAfterAbsorb`）；
    // 护甲去掉以后看到的就是减护甲之前的
    for (armor, want) in [(2.0, 19.188), (0.0, 19.5)] {
        p.hold("diamond_sword", &[("smite", 5)]);
        let zombie = p.mob(kind("zombie"), AHEAD);
        let m = p.g.mobs.get_mut(zombie).unwrap();
        assert_eq!(m.attribute_value(Attribute::Armor), 2.0, "前提：僵尸天生 2 点护甲");
        m.set_attribute_base(Attribute::Armor, Some(armor));
        p.attack(zombie);
        near(p.lost(zombie), want);
    }
    p.ready();
    let cow = p.cow(AHEAD);
    p.attack(cow);
    near(p.lost(cow), 7.0);

    // 没附魔的打没有护甲的僵尸是 7
    p.hold("diamond_sword", &[]);
    let zombie = p.mob(kind("zombie"), AHEAD);
    p.g.mobs.get_mut(zombie).unwrap().set_attribute_base(Attribute::Armor, Some(0.0));
    p.attack(zombie);
    near(p.lost(zombie), 7.0);
}

/// 26.3 `LivingEntity.knockback(power, xd, zd)` 对站在地上的：`toward` 是退的方向（水平的单位向量）。
fn knocked(v: DVec3, power: f64, toward: DVec3) -> DVec3 {
    DVec3::new(v.x / 2.0, (v.y / 2.0 + power).min(0.4), v.z / 2.0) + toward * power
}

// enchantment-effects / 武器的附魔 / 击退
// 先是 `LivingEntity.dealDefaultKnockback`：从玩家的位置推开 0.4；再是 `Player.causeExtraKnockback`：沿玩家的朝向
// `LivingEntity.getKnockback` = (0 + 2) / 2 = 1（knockback.json：每级 1）。没附魔时第二下是 0，不推
#[test]
fn 击退() {
    let mut p = Play::new();
    // 朝向：0 是 +z，90 是 −x。斜着站的能分清"沿朝向"和"从玩家那边推开"
    for (at, yaw, face) in [(AHEAD, 0.0, DVec3::Z), (BESIDE, 0.0, DVec3::Z), (BESIDE, 90.0, DVec3::NEG_X)] {
        let mut speeds = Vec::new();
        for ench in [NONE, &[("knockback", 2)][..]] {
            p.hold("diamond_sword", ench);
            p.g.player.y_rot = yaw;
            assert!(!p.g.player.sprinting && p.g.player.delta.with_y(0.0) == DVec3::ZERO, "前提：站着不动");
            let cow = p.cow(at);
            p.attack(cow);
            near(p.lost(cow), 7.0);
            speeds.push(p.g.mobs.get(cow).unwrap().vel);
        }
        let plain = knocked(DVec3::ZERO, 0.4, (at - FEET).normalize());
        let strong = knocked(plain, 1.0, face);
        for (got, want) in speeds.iter().zip([plain, strong]) {
            assert!(got.distance(want) < 1e-6, "牛在 {at}、朝向 {yaw}：是 {got}，应是 {want}");
        }
        assert!(speeds[1].dot(face) > speeds[0].dot(face) + 0.5, "沿朝向退得更远：{speeds:?}");
    }
}

// enchantment-effects / 武器的附魔 / 火焰附加
// 4 + 4 = 8 秒（fire_aspect.json），`Entity.igniteForSeconds` 是 160 刻
#[test]
fn 火焰附加() {
    let mut p = Play::new();
    for (ench, fire) in [(NONE, 0), (&[("fire_aspect", 2)][..], 160)] {
        p.hold("diamond_sword", ench);
        let cow = p.cow(AHEAD);
        p.attack(cow);
        near(p.lost(cow), 7.0);
        assert_eq!(p.g.mobs.get(cow).unwrap().fire.max(0), fire, "{ench:?}");
    }
}

// enchantment-effects / 武器的附魔 / 横扫之刃
// 横扫之刃 III 的比例是 (1 + 2) / (2 + 2) = 0.75（sweeping_edge.json），1 + 0.75 × 7 = 6.25（`Player.doSweepAttack`）
#[test]
fn 横扫之刃() {
    let mut p = Play::new();
    for (ench, side) in [(NONE, 1.0), (&[("sweeping_edge", 3)][..], 6.25)] {
        p.hold("diamond_sword", ench);
        let (cow, beside) = (p.cow(AHEAD), p.cow(BESIDE));
        p.attack(cow);
        near(p.lost(cow), 7.0);
        near(p.lost(beside), side);
    }
}

// enchantment-effects / 武器的附魔 / 节肢杀手的缓慢
// bane_of_arthropods.json：等级固定 3（缓慢 IV），时长在 1.5 秒到 1.5 + 0.5 × (级数 − 1) 秒之间，
// `ApplyMobEffect.apply` 取 round(秒 × 20)：I 级正好 30 刻，V 级 30 到 70 刻
#[test]
fn 节肢杀手的缓慢() {
    let mut p = Play::new();
    p.hold("diamond_sword", &[]);
    let spider = p.mob(kind("spider"), AHEAD);
    p.attack(spider);
    near(p.lost(spider), 7.0);
    assert_eq!(p.slowed(spider), None, "前提：没附魔时没有缓慢");

    p.hold("diamond_sword", &[("bane_of_arthropods", 1)]);
    let spider = p.mob(kind("spider"), AHEAD);
    p.attack(spider);
    near(p.lost(spider), 7.0 + 2.5);
    assert_eq!(p.slowed(spider), Some((3, 30)));

    p.hold("diamond_sword", &[("bane_of_arthropods", 5)]);
    let mut times = Vec::new();
    for _ in 0..60 {
        p.ready();
        let spider = p.mob(kind("spider"), AHEAD);
        p.attack(spider);
        near(p.lost(spider), 7.0 + 12.5);
        let (level, ticks) = p.slowed(spider).expect("蜘蛛应有缓慢");
        assert_eq!(level, 3, "缓慢 IV");
        times.push(ticks);
    }
    assert!(times.iter().all(|t| (30..=70).contains(t)), "{times:?}");
    // 均匀地取：60 次都不小于 45（或都不大于 55）的机会是 (25/40)^60，不到 1e-12
    assert!(times.iter().any(|t| *t < 45) && times.iter().any(|t| *t > 55), "时长是随机的：{times:?}");

    p.ready();
    let cow = p.cow(AHEAD);
    p.attack(cow);
    near(p.lost(cow), 7.0);
    assert_eq!(p.slowed(cow), None, "牛没有");
}

// enchantment-effects / 武器的附魔 / 数据包改了数值
#[test]
fn 数据包改了数值() {
    // 原来的：锋利 I 加 1
    let mut p = Play::new();
    p.hold("diamond_sword", &[("sharpness", 1)]);
    let cow = p.cow(AHEAD);
    p.attack(cow);
    near(p.lost(cow), 8.0);

    let mut c = crate::enchantments::game(Some(&jar()));
    c.write(
        "data/minecraft/enchantment/sharpness.json",
        r##"{"description":"x","supported_items":"#minecraft:enchantable/sharp_weapon","weight":7,"max_level":5,"anvil_cost":1,"slots":["mainhand"],
            "min_cost":{"base":1,"per_level_above_first":11},"max_cost":{"base":21,"per_level_above_first":11},
            "effects":{"minecraft:damage":[{"effect":{"type":"minecraft:add","value":{"type":"minecraft:linear","base":10.0,"per_level_above_first":10.0}}}]}}"##,
    );
    c.reopen();
    let mut p = Play::over(c);
    let weight = p.g.cmd.engine.enchantments().get("minecraft:sharpness").map(|e| e.weight);
    assert_eq!(weight, Some(7), "前提：用的是数据包里的锋利");
    for (level, want) in [(1, 17.0), (2, 27.0)] {
        p.hold("diamond_sword", &[("sharpness", level)]);
        let cow = p.cow(AHEAD);
        p.attack(cow);
        near(p.lost(cow), want);
    }
}

// 统一审查：数据包算出 NaN、无穷大也不许留在生物身上，存下来的世界会读不回来。
// 伤害是 NaN、无穷大时当最大的有限数（`LivingEntity.hurtServer`），速度不收（`Entity.setDeltaMovement`）
#[test]
fn 数据包算出来的不是数() {
    let mut c = crate::enchantments::game(Some(&jar()));
    let write = |c: &mut CommandGame, name: &str, effect: &str| {
        let text = r##"{"description":"x","supported_items":"#minecraft:enchantable/sharp_weapon","weight":7,"max_level":5,"anvil_cost":1,"slots":["mainhand"],
            "min_cost":{"base":1,"per_level_above_first":11},"max_cost":{"base":21,"per_level_above_first":11},"effects":{EFFECT}}"##;
        c.write(&format!("data/minecraft/enchantment/{name}.json"), &text.replace("EFFECT", effect));
    };
    write(&mut c, "sharpness", r#""minecraft:damage":[{"effect":{"type":"minecraft:exponential","base":-2.0,"exponent":0.5}}]"#);
    write(&mut c, "knockback", r#""minecraft:knockback":[{"effect":{"type":"minecraft:add","value":1e39}}]"#);
    c.reopen();
    let mut p = Play::over(c);
    for name in ["sharpness", "knockback"] {
        let works = p.g.cmd.engine.enchantments().get(&format!("minecraft:{name}")).map(|e| (e.weight, e.works.missed.len(), format!("{:?}", e.works)));
        assert!(works.is_some_and(|w| (w.0, w.1) == (7, 0) && !w.2.contains("[]")), "前提：用的是数据包里的 {name}");
    }

    p.hold("diamond_sword", &[("sharpness", 1)]);
    let cow = p.cow(AHEAD);
    p.attack(cow);
    let m = p.g.mobs.get(cow).unwrap();
    assert!(m.health.is_finite() && !m.alive(), "打死了，血是 {}", m.health);

    // 正朝南，横着的那一份是 0，乘无穷大就是 NaN
    p.hold("diamond_sword", &[("knockback", 1)]);
    let cow = p.cow(AHEAD);
    p.g.player.y_rot = 0.0;
    p.attack(cow);
    assert!(p.lost(cow) > 0.0, "前提：打中了");
    p.tick();
    let m = p.g.mobs.get(cow).unwrap();
    assert!(m.vel.is_finite() && m.pos.is_finite(), "{} {}", m.vel, m.pos);
}

// 统一审查：玩家挨的一下不是数，和上面一样。困难难度乘 1.5 在前、换成有限数在后（`Player.hurtServer`、`LivingEntity.hurtServer`），
// 所以抗性提升 V 照样全挡掉，黄心也还在
#[test]
fn 玩家挨的不是数() {
    let mut p = Play::new();
    p.ok("difficulty hard");
    for damage in [f32::NAN, f32::INFINITY] {
        p.ready();
        p.ok("effect give @s resistance 10 4");
        p.ok("effect give @s absorption 10 0");
        assert_eq!(p.g.player.vitals.absorption, 4.0, "前提：有黄心");
        p.g.mobs.out.hits.push((Kind::Wolf, damage, AHEAD, PLAYER));
        p.tick();
        assert!(p.g.mobs.out.hits.is_empty(), "前提：这一下已经结算了");
        assert_eq!((p.g.player.vitals.health, p.g.player.vitals.absorption), (20.0, 4.0), "{damage}");
        p.ok("effect clear @s");
    }
    p.ready();
    p.g.player.knocked(DVec3::new(f64::NAN, f64::INFINITY, 0.0));
    assert!(p.g.player.delta.is_finite(), "{}", p.g.player.delta);
    p.g.mobs.out.hits.push((Kind::Wolf, f32::NAN, AHEAD, PLAYER));
    p.tick();
    assert!(!p.g.player.alive() && p.g.player.vitals.health.is_finite(), "没有抗性提升就死了，血是 {}", p.g.player.vitals.health);
}

// ---------------- 盔甲的附魔 ----------------

// enchantment-effects / 盔甲的附魔 / 四件保护
// 四件皮的护甲 1 + 2 + 3 + 1 = 7，没有韧性，基础值调成 −7。4 × 4 = 16 点：10 × (1 − 16 / 25) = 3.6
#[test]
fn 四件保护() {
    let mut p = Play::new();
    p.dress("leather", &[]);
    p.no_armor(7);
    near(p.bitten(10.0), 10.0);
    p.dress("leather", &[("protection", 4)]);
    p.no_armor(7);
    near(p.bitten(10.0), 3.6);
}

// enchantment-effects / 盔甲的附魔（需求正文：加起来夹在 0 到 20）
// 5 级四件正好 20 点，10 级四件是 40 点，都是 10 × (1 − 20 / 25) = 2（`CombatRules.getDamageAfterMagicAbsorb`）
#[test]
fn 保护点数最多算二十() {
    let mut p = Play::new();
    for level in [5, 10] {
        p.dress("leather", &[("protection", level)]);
        p.no_armor(7);
        near(p.bitten(10.0), 2.0);
    }
}

// enchantment-effects / 盔甲的附魔（需求正文：玩家和生物一样算）
// 僵尸穿保护 IV 的皮胸甲（护甲 3，基础值调成 −3）：7 × (1 − 4 / 25) = 5.88
#[test]
fn 生物穿的盔甲一样算() {
    let mut p = Play::new();
    for (ench, want) in [(NONE, 7.0), (&[("protection", 4)][..], 5.88)] {
        p.wear("chest", "leather_chestplate", ench);
        let chest = p.g.inv.armor[2].take();
        p.hold("diamond_sword", &[]);
        let zombie = p.zombie(chest, 3.0);
        p.attack(zombie);
        near(p.lost(zombie), want);
    }
}

// enchantment-effects / 盔甲的附魔 / 管不着的伤害
// 火焰保护 IV 是 8 点：火烧的 1 点变成 1 × (1 − 8 / 25) = 0.68。摔落、火烧都不减护甲
#[test]
fn 管不着的伤害() {
    let mut p = Play::new();
    for (ench, fire) in [(NONE, 1.0), (&[("fire_protection", 4)][..], 0.68)] {
        p.wear("chest", "leather_chestplate", ench);
        near(p.fallen(), 10.0);
        near(p.burnt(), fire);
    }
}

// enchantment-effects / 盔甲的附魔 / 摔落缓冲
// 12 点：10 × (1 − 12 / 25) = 5.2
#[test]
fn 摔落缓冲() {
    let mut p = Play::new();
    for (ench, want) in [(NONE, 10.0), (&[("feather_falling", 4)][..], 5.2)] {
        p.wear("feet", "leather_boots", ench);
        near(p.fallen(), want);
    }
}

// enchantment-effects / 盔甲的附魔 / 荆棘
// thorns.json：III 级每下有 0.15 + 0.15 × 2 = 45% 反伤 1 到 5 点（不取整，`DamageEntity.apply`），胸甲多掉 2 点耐久。
// 不固定随机数，打很多下看每一下和总的次数。玩家穿钻石胸甲（护甲 8、韧性 2），每下掉 3 × (1 − (8 − 3 / 2.5) / 25) = 2.184
#[test]
fn 荆棘() {
    setup();
    let mut p = Play::over(CommandGame::with_mods(&[&vanilla_extra::MOD, &PROBE], Some(&jar())));

    p.wear("chest", "diamond_chestplate", &[]);
    let zombie = p.zombie(None, 0.0);
    for b in p.mauled(zombie, 20) {
        near(b.player, 2.184);
        assert!(b.zombie == 0.0 && b.back.is_empty(), "前提：没有荆棘时不反伤：{b:?}");
    }

    p.wear("chest", "diamond_chestplate", &[("thorns", 3)]);
    let worn = p.g.inv.armor[2].clone();
    // 只有玩家穿；两边都穿
    for (chest, armor) in [(None, 0.0), (worn, 8.0)] {
        let both = chest.is_some();
        let zombie = p.zombie(chest, armor);
        let blows = p.mauled(zombie, 400);
        let (back, quiet): (Vec<&Blow>, Vec<&Blow>) = blows.iter().partition(|b| !b.back.is_empty());
        // 400 次、45%：平均 180，标准差 √(400 × 0.45 × 0.55) = 9.95，上下留 5 个标准差
        assert!((130..=230).contains(&back.len()), "400 下反了 {} 下，两边都穿：{both}", back.len());
        // 平常挨一下掉的耐久（盔甲磨损归「掉耐久」），每下一样
        let usual = quiet[0].wear;
        for b in &quiet {
            assert!(b.zombie == 0.0 && b.wear == usual, "没触发的：{b:?}");
        }
        for b in &back {
            // 只反一次，玩家自己不多挨（`mauled` 里也查了玩家只受僵尸那一下）
            let [("minecraft:thorns", damage)] = b.back[..] else { panic!("应正好是一次荆棘：{b:?}") };
            assert!((1.0..=5.0).contains(&damage), "{b:?}");
            near(b.zombie, damage);
            assert_eq!(b.wear, usual + 2, "胸甲多掉 2 点耐久");
        }
        for b in &blows {
            near(b.player, 2.184);
        }
        // 均匀地取：130 次都不小于 2（或都不大于 4）的机会是 0.75^130，不到 1e-16
        assert!(back.iter().any(|b| b.zombie < 2.0) && back.iter().any(|b| b.zombie > 4.0), "反伤的大小是随机的");
    }
}

/// 0.55^40 不到 1e-10：40 下里一次也没触发的机会。
const TRIES: usize = 40;

// 审查 2.4 第 3 条：`ServerPlayer.die` 当场掉光装备，所以打死人的那一下不会被荆棘反伤；开着不掉落时照样反
#[test]
fn 打死了穿荆棘的不反伤() {
    for keep in [0, 1] {
        let mut p = Play::new();
        assert!(p.g.lv.game_rules.set(Rule::KEEP_INVENTORY, keep));
        // 白天僵尸会自燃，烧掉的血也会被计成反伤。
        p.ok("time set midnight");
        p.wear("chest", "diamond_chestplate", &[("thorns", 3)]);
        p.ready();
        let chest = p.g.inv.armor[2].clone();
        let id = p.mob(kind("zombie"), DVec3::new(0.5, 64.0, 1.7));
        let mut back = 0;
        for _ in 0..TRIES {
            let alive = |p: &mut Play| {
                let v = &mut p.g.player.vitals;
                (v.health, v.cooldown, v.dead) = (20.0, 0, None);
            };
            // 上一下打死时掉光了，再穿上
            alive(&mut p);
            p.g.inv.armor[2] = chest.clone();
            p.tick();
            alive(&mut p);
            let m = p.g.mobs.get_mut(id).unwrap();
            assert!(m.fire <= 0, "前提：僵尸没有着火");
            (m.health, m.invul) = (HEALTH, 0);
            assert!(p.g.player.vitals.worn.list.len() == 1, "前提：荆棘还穿在身上");
            p.g.mobs.out.hit(kind("zombie"), id, 1000.0, AHEAD, PLAYER, true);
            p.g.world_tick(&mut p.w, false);
            assert!(!p.g.player.alive(), "前提：打死了");
            back += (p.lost(id) > 0.0) as usize;
        }
        assert_eq!(back > 0, keep == 1, "不掉落 {keep}：反了 {back} 下");
    }
}

// 审查 2.4 第 6 条：受伤冷却里补差额的那种，荆棘不推人（`hurtServer` 的 `tookFullDamage`）；平常推
#[test]
fn 冷却里的荆棘不推人() {
    let mut p = Play::new();
    p.wear("chest", "diamond_chestplate", &[("thorns", 3)]);
    let chest = p.g.inv.armor[2].take();
    let id = p.zombie(chest, 8.0);
    for cooldown in [0, 15] {
        let mut hurt = 0;
        for _ in 0..TRIES {
            let me = &mut p.g.player;
            (me.vitals.health, me.vitals.cooldown, me.vitals.last_hurt, me.delta) = (20.0, cooldown, 0.5, DVec3::ZERO);
            let m = p.g.mobs.get_mut(id).unwrap();
            (m.health, m.invul) = (HEALTH, 0);
            p.attack(id);
            if p.g.player.vitals.health < 20.0 {
                hurt += 1;
                assert_eq!(p.g.player.delta != DVec3::ZERO, cooldown == 0, "冷却 {cooldown}");
            }
        }
        assert!(hurt > 0, "前提：荆棘触发过，冷却 {cooldown}");
    }
}

// 审查 2.4 第 5 条：装备的附魔给了最大生命，手里的东西掉耐久、换东西都不削血；脱下来才削到 20
#[test]
fn 装备加的最大生命() {
    let mut c = crate::enchantments::game(Some(&jar()));
    c.write(
        "data/minecraft/enchantment/respiration.json",
        r##"{"description":"x","supported_items":"#minecraft:enchantable/head_armor","weight":7,"max_level":3,"anvil_cost":1,"slots":["head"],
            "min_cost":{"base":1,"per_level_above_first":11},"max_cost":{"base":21,"per_level_above_first":11},
            "effects":{"minecraft:attributes":[{"id":"t:life","attribute":"minecraft:max_health","amount":20.0,"operation":"add_value"}]}}"##,
    );
    c.reopen();
    let mut p = Play::over(c);
    p.wear("head", "diamond_helmet", &[("respiration", 1)]);
    p.hold("diamond_pickaxe", &[]);
    p.g.player.vitals.health = 40.0;
    p.tick();
    assert_eq!((p.g.player.vitals.max_health(), p.g.player.vitals.health), (40.0, 40.0), "前提：上限 40");
    p.g.inv.items[0].as_mut().unwrap().damage += 1;
    p.tick();
    assert_eq!(p.g.player.vitals.health, 40.0, "掉耐久");
    p.g.inv.items[0] = sim::item::Stack::named("diamond_sword", 1);
    p.tick();
    assert_eq!(p.g.player.vitals.health, 40.0, "换手里的东西");
    p.g.inv.armor[3] = None;
    p.tick();
    assert_eq!(p.g.player.vitals.health, 20.0, "脱下来");
}

// 审查 2.4 第 9 条：火焰附加 II 点着 160 刻，身上的 burning_time 照乘（`LivingEntity.igniteForTicks`）
#[test]
fn 生物的燃烧时间() {
    let mut p = Play::new();
    p.hold("diamond_sword", &[("fire_aspect", 2)]);
    let id = p.mob(kind("zombie"), AHEAD);
    p.g.mobs.get_mut(id).unwrap().set_attribute_base(sim::attribute::BURNING_TIME, Some(0.4));
    p.attack(id);
    assert_eq!(p.g.mobs.get(id).unwrap().fire, 64);
}

// 任务 4.2：生物的装备也给属性。火焰保护 IV 的 burning_time 是 −0.15 × 4，160 刻剩 64 刻；脱下来就没有了
#[test]
fn 生物穿的火焰保护() {
    let mut p = Play::new();
    let chest = crate::enchantment_wear_jar::make(&mut p, "iron_chestplate", &[("fire_protection", 4)]);
    p.hold("diamond_sword", &[("fire_aspect", 2)]);
    let id = p.zombie(chest, 6.0);
    p.tick();
    p.attack(id);
    assert_eq!(p.g.mobs.get(id).unwrap().fire, 64);
    let m = p.g.mobs.get_mut(id).unwrap();
    m.set_item_slot(modapi::EquipmentSlot::Chest, None);
    p.tick();
    assert_eq!(p.g.mobs.get(id).unwrap().attribute_value(sim::attribute::BURNING_TIME), 1.0, "脱下来");
}

// 任务 4.2：`Mob.doHurtTarget`：平常推 0.4；手里是击退 II 时照它朝的方向再推 2 / 2，水平速度是 0.4 / 2 + 1
#[test]
fn 生物手里的击退() {
    for (ench, speed) in [(NONE, 0.4), (&[("knockback", 2)], 1.2)] {
        let mut p = Play::new();
        let sword = crate::enchantment_wear_jar::make(&mut p, "wooden_sword", ench);
        let id = p.zombie(None, 0.0);
        p.g.mobs.get_mut(id).unwrap().set_item_slot(modapi::EquipmentSlot::MainHand, sword);
        let before = p.g.player.knocks;
        for n in 0.. {
            assert!(n < 200, "僵尸没打中");
            p.home();
            p.tick();
            if p.g.player.knocks != before {
                break;
            }
        }
        let v = p.g.player.knock;
        assert!((v.z + speed).abs() < 0.01 && v.x.abs() < 0.1 && (v.y - 0.4).abs() < 1.0e-6, "{ench:?}：{v}");
    }
}
