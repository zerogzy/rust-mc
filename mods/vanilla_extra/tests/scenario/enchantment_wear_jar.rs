//! 场景测试：enchantment-effects 的「掉耐久」「诅咒」（openspec 变更 enchantment-effects，任务 3.1）。附魔从官方 26.3 jar 里读，
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 走 `game::Game` 的真路径：打人、挖方块、点格子、右键都是 `Game::act` 的动作，挨打、饿、死都走整刻。
//! 盔甲掉的耐久一律走完整刻再看，不管实现是当场扣还是攒到这一刻的后面扣。

use crate::enchantment_effects_jar::{AHEAD, Ench, NONE, Play, carries, near, text};
use game::access::EditWorld;
use game::menu::{ContainerInput, SlotRef, UiAct};
use game::{Action, PlayerAct};
use glam::IVec3;
use modtest::sim;
use sim::Blocks;
use sim::attribute::WATER_MOVEMENT_EFFICIENCY;
use sim::enchantment::{ENCHANTMENTS, read};
use sim::gamerules::Rule;
use sim::item::{Slot, Stack};
use sim::mob::{Kind, PLAYER};
use sim::player::GameMode;
use sim::vitals::Effect;
use world::{AIR, STONE};

// ---------------- 辅助 ----------------

const UNBREAKING: Ench<'static> = &[("unbreaking", 3)];
const BINDING: Ench<'static> = &[("binding_curse", 1)];
const VANISHING: Ench<'static> = &[("vanishing_curse", 1)];
/// 盔甲格里头盔、胸甲是第几格。
const HEAD: usize = 3;
const CHEST: usize = 2;
/// 挖的石头放在这一格，玩家够得着、不挡着站的地方。
const ROCK: IVec3 = IVec3::new(0, 65, 2);

/// 减过护甲还剩多少，韧性是 0（`CombatRules.getDamageAfterAbsorb`）。
fn after_armor(damage: f32, armor: f32) -> f32 {
    damage * (1.0 - (armor - damage / 2.0).clamp(armor * 0.2, 20.0) / 25.0)
}

/// 狼打玩家一下（原始伤害 `damage`），走完整的一刻，得到掉了几点血。不清受伤冷却，也不回血。
fn struck(p: &mut Play, damage: f32) -> f32 {
    let before = p.g.player.vitals.health;
    p.g.mobs.out.hits.push((Kind::Wolf, damage, AHEAD, PLAYER));
    p.tick();
    assert!(p.g.mobs.out.hits.is_empty(), "前提：这一下已经结算了");
    before - p.g.player.vitals.health
}

/// 满血、不在受伤冷却里、站在原地挨一下。
fn bite(p: &mut Play, damage: f32) -> f32 {
    p.home();
    p.g.player.vitals.cooldown = 0;
    struck(p, damage)
}

/// 四格盔甲各掉了多少耐久（脚、腿、胸、头），空的是 None。
fn worn(p: &Play) -> [Option<u16>; 4] {
    p.g.inv.armor.clone().map(|s| s.map(|s| s.damage))
}

/// 手里的掉了多少耐久。
#[track_caller]
fn tool(p: &Play) -> u16 {
    p.g.inv.items[0].clone().expect("手里的没了").damage
}

fn rock(p: &mut Play) {
    p.w.apply(&[(ROCK.to_array(), STONE)]);
}

fn gone(p: &Play) -> bool {
    p.w.block(ROCK.x, ROCK.y, ROCK.z) == AIR
}

fn dig(p: &mut Play, action: PlayerAct) {
    p.g.act(Action::PlayerAction { action, pos: ROCK, direction: IVec3::NEG_Z }, &mut p.w);
}

/// 放一块石头，按住左键一刻一刻地挖掉。
#[track_caller]
fn mine(p: &mut Play) {
    rock(p);
    dig(p, PlayerAct::StartDestroyBlock);
    for _ in 0..100 {
        if gone(p) {
            dig(p, PlayerAct::AbortDestroyBlock);
            return;
        }
        p.tick();
    }
    panic!("前提：100 刻挖得掉一块石头");
}

/// 急迫高到一下就挖掉一块：钻石镐 8 × (1 + 0.2 × 31) / 1.5 / 30 = 1.28，过了 1（`Player.getDestroySpeed`）。
/// 之后不走刻，效果一直在。
fn haste(p: &mut Play) {
    p.g.player.affect(Effect::Haste, 100, 30);
}

/// 有 [`haste`] 时一下挖掉一块。掉出来的东西不要。
#[track_caller]
fn smash(p: &mut Play) {
    rock(p);
    dig(p, PlayerAct::StartDestroyBlock);
    assert!(gone(p), "前提：一下就挖掉了");
    p.g.lv.events.clear();
}

/// 打一头新的牛，要打中。
#[track_caller]
fn hit_cow(p: &mut Play) {
    p.g.mobs.list.clear();
    let cow = p.cow(AHEAD);
    p.attack(cow);
    assert!(p.lost(cow) > 0.0, "前提：打中了");
    p.g.lv.events.clear();
}

/// 用命令造一件，再从手里拿出来。
#[track_caller]
pub fn make(p: &mut Play, item: &str, ench: Ench) -> Slot {
    p.ok(&format!("item replace entity @s weapon.mainhand with {}", text(item, ench)));
    let s = p.g.inv.items[0].take();
    carries(s.clone(), item, ench);
    s
}

// ---------------- 合成格修理 ----------------

// `RepairItemRecipe`：一把新的，只留诅咒（等级取高的），别的附魔、名字、说明都没有；最大耐久取大的 300，
// 剩下的 (300 − 200) + (250 − 230) 再加 300 的 5%，是 135，掉了 165
#[test]
fn 合成格修理只留诅咒() {
    let mut p = Play::new();
    // 世界走过一刻，附魔才抄进来
    p.ready();
    let mut make = |own: &str| {
        p.ok(&format!("item replace entity @s weapon.mainhand with iron_sword[{own}]"));
        p.g.inv.items[0].take().expect("前提：有铁剑")
    };
    let a = make("enchantments={sharpness:3,vanishing_curse:1},max_damage=300,damage=200,custom_name=\"甲\",lore=[\"乙\"]");
    let b = make("enchantments={sharpness:5,vanishing_curse:2,unbreaking:1},damage=230");
    assert_eq!((a.durability(), a.damage, b.durability(), b.damage), (300, 200, 250, 230), "前提：两把的耐久");
    for (a, b) in [(a.clone(), b.clone()), (b, a)] {
        p.g.open_own();
        (p.g.inv.craft[0], p.g.inv.craft[1]) = (Some(a), Some(b));
        p.tick();
        p.g.menu.calc(&p.g.inv);
        let s = p.g.menu.result.as_ref().expect("修得出来");
        assert_eq!((s.name(), s.count, s.durability(), s.damage), ("iron_sword", 1, 300, 165));
        assert_eq!(read(s, ENCHANTMENTS), [("minecraft:vanishing_curse".to_string(), 2)]);
        assert_eq!((s.title(), sim::components::get(s, "minecraft:lore")), (&sim::item::Name::default(), sim::components::get(&Stack::named("iron_sword", 1).unwrap(), "minecraft:lore")), "名字、说明不留");
        p.g.inv.craft = Default::default();
    }
}

// ---------------- 物品自己写的修饰符 ----------------

// 写了 `attribute_modifiers` 组件，铁胸甲默认的 6 点护甲就没有了，只有写的（`ItemStack.forEachModifier`）；玩家和生物一样
#[test]
fn 写了修饰符的护甲没有默认的护甲值() {
    use sim::attribute::Attribute;
    let own = "iron_chestplate[attribute_modifiers=[{id:\"t:a\",type:\"armor\",amount:2,operation:\"add_value\",slot:\"chest\"}]]";
    let mut p = Play::new();
    for (item, armor) in [("iron_chestplate", 6.0), (own, 2.0), ("iron_chestplate[attribute_modifiers=[]]", 0.0)] {
        p.ready();
        p.ok(&format!("item replace entity @s armor.chest with {item}"));
        let chest = p.g.inv.armor[CHEST].clone();
        assert!(chest.is_some(), "前提：穿着 {item}");
        let cow = p.cow(AHEAD);
        p.g.mobs.get_mut(cow).unwrap().set_item_slot(modapi::EquipmentSlot::Chest, chest);
        p.tick();
        let guard = p.g.player.vitals.guard_now().armor as f64;
        assert_eq!((guard, p.g.mobs.get(cow).unwrap().attribute_value(Attribute::Armor)), (armor, armor), "{item}");
    }
}

// 生物手里的：铁剑默认 +5；写了 +9 的只有 9；放下就没有了
#[test]
fn 生物手里的剑写的攻击伤害() {
    use sim::attribute::Attribute;
    let mut p = Play::new();
    p.ready();
    let own = "iron_sword[attribute_modifiers=[{id:\"t:a\",type:\"attack_damage\",amount:9,operation:\"add_value\",slot:\"mainhand\"}]]";
    let id = p.mob(crate::vanilla_extra::kind("zombie"), glam::DVec3::new(0.5, 64.0, 12.5));
    let base = p.g.mobs.get(id).unwrap().attribute_value(Attribute::AttackDamage);
    for (item, add) in [("iron_sword", 5.0), (own, 9.0), ("air", 0.0)] {
        p.ok(&format!("item replace entity @s weapon.mainhand with {item}"));
        let s = p.g.inv.items[0].take();
        p.g.mobs.get_mut(id).unwrap().set_item_slot(modapi::EquipmentSlot::MainHand, s);
        p.tick();
        assert_eq!(p.g.mobs.get(id).unwrap().attribute_value(Attribute::AttackDamage), base + add, "{item}");
    }
}

// 头盔掉一点耐久也算换了一件：写的最大生命去掉再加上，血量不能跟着压下来（`refreshDirtyAttributes` 在全换完以后）；
// 真的摘了才压到原来的最大生命；换的东西不动最大生命时，比最大生命多的血（InControl 的 healthmultiply 给的）留着
#[test]
fn 生物的头盔掉耐久不掉血() {
    use sim::attribute::Attribute;
    let mut p = Play::new();
    p.ready();
    // 夜里：不被太阳点着
    p.g.time.set(18_000.0);
    p.g.time.paused = true;
    p.ok("item replace entity @s weapon.mainhand with iron_helmet[attribute_modifiers=[{id:\"t:a\",type:\"max_health\",amount:20,operation:\"add_value\",slot:\"head\"}]]");
    let s = p.g.inv.items[0].take().expect("前提：给了头盔");
    let id = p.mob(crate::vanilla_extra::kind("zombie"), glam::DVec3::new(0.5, 64.0, 12.5));
    let mut wear = |s: sim::item::Slot, health: f32| {
        let m = p.g.mobs.get_mut(id).unwrap();
        m.set_item_slot(modapi::EquipmentSlot::Head, s);
        m.health = health;
        p.tick();
        let m = p.g.mobs.get(id).unwrap();
        (m.attribute_value(Attribute::MaxHealth), m.health)
    };
    assert_eq!(wear(Some(s.clone()), 20.0), (40.0, 20.0), "戴上");
    assert_eq!(wear(Some(sim::item::Stack { damage: 1, ..s }), 40.0), (40.0, 40.0), "掉了一点耐久");
    assert_eq!(wear(None, 40.0), (20.0, 20.0), "摘了");
    assert_eq!(wear(sim::item::Stack::named("iron_helmet", 1), 60.0), (20.0, 60.0), "普通的头盔");
}

// 挨打打坏了，它写的护甲值跟着没有
#[test]
fn 打坏的护甲写的修饰符没了() {
    let mut p = Play::new();
    p.ready();
    p.ok("item replace entity @s armor.head with iron_helmet[damage=164,attribute_modifiers=[{id:\"t:a\",type:\"armor\",amount:5,operation:\"add_value\",slot:\"head\"}]]");
    p.tick();
    assert_eq!(p.g.player.vitals.guard_now().armor, 5.0, "前提：写的算进去了");
    assert!(bite(&mut p, 8.0) > 0.0, "前提：挨了打");
    p.tick();
    assert_eq!((p.g.inv.armor[HEAD].as_ref(), p.g.player.vitals.guard_now().armor), (None, 0.0));
}

// ---------------- 掉耐久 ----------------

// enchantment-effects / 掉耐久 / 盔甲磨损
// `LivingEntity.doHurtEquipment`：(int)max(1, 伤害 / 4)，`getDamageAfterArmorAbsorb` 在减护甲之前调它。
// 8 点减过护甲是 4.48，拿它算就只掉 1 点，和掉 2 点分得开
#[test]
fn 盔甲磨损() {
    let mut p = Play::new();
    p.dress("iron", NONE);
    p.ready();
    assert_eq!(p.g.player.vitals.guard_now().armor, 15.0, "前提：四件铁甲的护甲值");
    for (damage, each) in [(10.0, 2), (3.0, 1), (0.5, 1), (4.0, 1), (7.9, 1), (8.0, 2), (12.0, 3)] {
        for s in p.g.inv.armor.iter_mut().flatten() {
            s.damage = 0;
        }
        near(bite(&mut p, damage), after_armor(damage, 15.0));
        assert_eq!(worn(&p), [Some(each); 4], "受 {damage} 点");
    }

    // 挨饿：`FoodData.tick` 每 80 刻 1 点 `minecraft:starve`
    p.ready();
    let before = worn(&p);
    let v = &mut p.g.player.vitals;
    (v.food, v.saturation) = (0, 0.0);
    for _ in 0..100 {
        p.tick();
        if p.g.player.vitals.health < 20.0 {
            break;
        }
    }
    assert_eq!(p.g.player.vitals.health, 19.0, "前提：挨饿掉了 1 点血");
    p.tick();
    assert_eq!(worn(&p), before, "挨饿不掉耐久");
}

// enchantment-effects / 掉耐久（需求正文：不减护甲的伤害不掉）
// 都在 jar 的 `tags/damage_type/bypasses_armor.json` 里；仙人掌不在，拿来对照：8 点每件掉 2
#[test]
fn 不减护甲的伤害不掉耐久() {
    let mut p = Play::new();
    p.dress("iron", NONE);
    near(p.fallen(), 10.0);
    p.tick();
    assert_eq!(worn(&p), [Some(0); 4], "摔落");
    near(p.burnt(), 1.0);
    p.tick();
    assert_eq!(worn(&p), [Some(0); 4], "身上着火");
    for (ty, lost, each) in [("generic", 8.0, 0), ("magic", 8.0, 0), ("in_wall", 8.0, 0), ("cactus", after_armor(8.0, 15.0), 2)] {
        p.ready();
        p.ok(&format!("damage @s 8 minecraft:{ty}"));
        p.tick();
        near(20.0 - p.g.player.vitals.health, lost);
        assert_eq!(worn(&p), [Some(each); 4], "{ty}");
    }
}

// enchantment-effects / 掉耐久（需求正文：伤害用减护甲之前的）
// 还在受伤冷却里时只补比上一下多出来的（`LivingEntity.hurtServer` 传给 `actuallyHurt` 的是 `damage - lastHurt`），
// 耐久也按这一截算：4 点掉 1，接着 10 点只算 6 点、再掉 1（整 10 点是 2），再来 5 点不算
#[test]
fn 受伤冷却里只按多出来的算() {
    let mut p = Play::new();
    p.dress("iron", NONE);
    p.ready();
    near(struck(&mut p, 4.0), after_armor(4.0, 15.0));
    assert_eq!(worn(&p), [Some(1); 4]);
    near(struck(&mut p, 10.0), after_armor(6.0, 15.0));
    assert_eq!(worn(&p), [Some(2); 4]);
    assert_eq!(struck(&mut p, 5.0), 0.0, "前提：没过上一下的不算受伤");
    assert_eq!(worn(&p), [Some(2); 4]);
}

// enchantment-effects / 掉耐久 / 穿坏了
// 铁头盔的耐久 11 × 15 = 165，掉到 165 就没了（`ItemStack.isBroken`）。
// 先掉耐久、再算护甲，而 `LivingEntity.onEquippedItemBroken` 当场就去掉它的属性，所以打坏它的这一下只剩 13 点护甲
#[test]
fn 穿坏了() {
    let mut p = Play::new();
    // 差 2 点的时候挨一下还在，差 1 点的时候就坏
    for (damage, breaks) in [(163, false), (164, true)] {
        p.dress("iron", NONE);
        let helmet = p.g.inv.armor[HEAD].as_mut().unwrap();
        assert_eq!(helmet.durability(), 165, "前提：铁头盔的耐久");
        helmet.damage = damage;
        p.ready();
        assert_eq!(p.g.player.vitals.guard_now().armor, 15.0, "前提：护甲值算着头盔");
        let lost = bite(&mut p, 3.0);
        assert_eq!(worn(&p), [Some(1), Some(1), Some(1), (!breaks).then_some(164)]);
        let snapped = p.heard.iter().filter(|s| *s == "entity.item.break").count();
        assert_eq!(snapped, breaks as usize, "坏了响一声：{:?}", p.heard);
        near(lost, after_armor(3.0, if breaks { 13.0 } else { 15.0 }));
        p.tick();
        assert_eq!(p.g.player.vitals.guard_now().armor, if breaks { 13.0 } else { 15.0 }, "护甲值跟着少");
    }
}

// enchantment-effects / 掉耐久（需求正文：穿坏了的，附魔给的属性也一起没了）
// 深海探索者 III 给 3 × 0.33333334 = 1 的 water_movement_efficiency；`LivingEntity.onEquippedItemBroken` 当场去掉
#[test]
fn 穿坏了的不留属性() {
    let mut p = Play::new();
    let swims = |p: &Play| p.g.player.vitals.attribute(WATER_MOVEMENT_EFFICIENCY, 0.0, 1.0).unwrap_or(0.0);
    p.wear("feet", "iron_boots", &[("depth_strider", 3)]);
    let boots = p.g.inv.armor[0].as_mut().unwrap();
    boots.damage = boots.durability() - 1;
    p.ready();
    assert!(swims(&p) > 0.9, "前提：穿着的时候有，{}", swims(&p));
    bite(&mut p, 3.0);
    assert_eq!(p.g.inv.armor[0], None, "前提：靴子坏了");
    p.tick();
    assert_eq!(swims(&p), 0.0);
}

// enchantment-effects / 掉耐久（需求正文：工具用坏了也空着）。底层没有附魔时就是这样，这一条现在就该通过
#[test]
fn 工具用坏了() {
    let mut p = Play::new();
    for (item, attack) in [("diamond_sword", true), ("diamond_pickaxe", false)] {
        p.hold(item, NONE);
        haste(&mut p);
        let s = p.g.inv.items[0].as_mut().unwrap();
        assert_eq!(s.durability(), 1561, "前提：{item} 的耐久");
        s.damage = 1559;
        let mut once = || if attack { hit_cow(&mut p) } else { smash(&mut p) };
        once();
        once();
        assert_eq!(p.g.inv.items[0], None, "{item} 用坏了");
    }
}

// enchantment-effects / 掉耐久（需求正文：创造模式不掉）
// 工具：`ItemStack.processDurabilityChange` 看 `hasInfiniteMaterials`；挨打：创造模式根本不受伤
#[test]
fn 创造模式不掉() {
    let mut p = Play::new();
    p.dress("iron", NONE);
    for (mode, each) in [(GameMode::Survival, 1), (GameMode::Creative, 0)] {
        for s in p.g.inv.armor.iter_mut().flatten() {
            s.damage = 0;
        }
        p.g.player.mode = GameMode::Survival;
        p.hold("diamond_pickaxe", NONE);
        p.g.player.mode = mode;
        mine(&mut p);
        assert_eq!(tool(&p), each, "{mode:?} 挖一块石头");

        p.g.player.mode = GameMode::Survival;
        p.hold("diamond_sword", NONE);
        p.g.player.mode = mode;
        hit_cow(&mut p);
        assert_eq!(tool(&p), each, "{mode:?} 打一下");

        p.g.mobs.list.clear();
        let lost = bite(&mut p, 10.0);
        near(lost, if each == 1 { 6.0 } else { 0.0 });
        assert_eq!(worn(&p), [Some(2 * each); 4], "{mode:?} 挨一下");
    }
}

// enchantment-effects / 掉耐久 / 耐久附魔（镐）
// unbreaking.json 不是盔甲的那一条：每点有 (1 + 2) / (2 + 2) = 3/4 的机会不掉（`RemoveBinomial.process`）
#[test]
fn 耐久附魔_镐挖石头() {
    let mut p = Play::new();
    for (ench, range) in [(NONE, 1000..=1000), (UNBREAKING, 182..=318)] {
        // 一刻一刻地挖也走一遍：没附魔的 5 块掉 5 点，有附魔的不会更多
        p.g.player.remove_effect(Effect::Haste);
        p.hold("diamond_pickaxe", ench);
        for _ in 0..5 {
            mine(&mut p);
        }
        assert!(tool(&p) <= 5 && (tool(&p) == 5 || !ench.is_empty()), "挖 5 块掉了 {}", tool(&p));

        p.hold("diamond_pickaxe", ench);
        haste(&mut p);
        for _ in 0..1000 {
            smash(&mut p);
        }
        // 1000 次、每次 1/4：平均 250，标准差 √(1000 × 0.25 × 0.75) = 13.7，上下留 5 个标准差
        assert!(range.contains(&tool(&p)), "{ench:?} 挖 1000 块掉了 {}，应在 {range:?}", tool(&p));
    }
}

// enchantment-effects / 掉耐久 / 耐久附魔（打人的武器，和镐同一条公式）
#[test]
fn 耐久附魔_剑打人() {
    let mut p = Play::new();
    for (ench, range) in [(NONE, 1000..=1000), (UNBREAKING, 182..=318)] {
        p.hold("diamond_sword", ench);
        for _ in 0..1000 {
            hit_cow(&mut p);
        }
        assert!(range.contains(&tool(&p)), "{ench:?} 打 1000 下掉了 {}，应在 {range:?}", tool(&p));
    }
}

// enchantment-effects / 掉耐久 / 耐久附魔（胸甲）
// unbreaking.json 盔甲的那一条：每点有 (2 + 2 × 2) / (10 + 5 × 2) = 0.3 的机会不掉。每下 10 点伤害，该掉 2 点，逐点决定
#[test]
fn 耐久附魔_胸甲挨打() {
    let mut p = Play::new();
    let mut maul = |ench: Ench, n: usize| -> Vec<u16> {
        p.wear("chest", "iron_chestplate", ench);
        p.ready();
        let once = |_| {
            p.g.inv.armor[CHEST].as_mut().expect("胸甲没了").damage = 0;
            // 铁胸甲的护甲是 6
            near(bite(&mut p, 10.0), after_armor(10.0, 6.0));
            worn(&p)[CHEST].expect("胸甲没了")
        };
        (0..n).map(once).collect()
    };
    assert_eq!(maul(NONE, 20), [2u16; 20],"没附魔时每下掉 2 点");

    let got = maul(UNBREAKING, 1000);
    let sum: u32 = got.iter().map(|&n| n as u32).sum();
    // 2000 点、每点 0.7：平均 1400，标准差 √(2000 × 0.7 × 0.3) = 20.5，上下留 5 个标准差
    assert!((1298..=1502).contains(&sum), "1000 下掉了 {sum} 点");
    // 只掉 1 点的：每下 2 × 0.7 × 0.3 = 0.42，平均 420，标准差 √(1000 × 0.42 × 0.58) = 15.6。整下一起决定的话一次都没有
    let ones = got.iter().filter(|n| **n == 1).count();
    assert!((342..=498).contains(&ones), "1000 下里 {ones} 下只掉 1 点");
    assert!(got.iter().all(|n| *n <= 2), "不会多掉");
}

// ---------------- 诅咒 ----------------

/// 想把头盔弄下来的一种办法。
struct Way {
    name: &'static str,
    /// 另一顶头盔放在哪：鼠标上、快捷栏第 0 格、副手。
    carried: bool,
    held: bool,
    off: bool,
    /// 在头盔那格怎么点；None = 右键手里的另一顶。
    click: Option<(ContainerInput, u8)>,
}

const fn way(name: &'static str, [carried, held, off]: [bool; 3], click: Option<(ContainerInput, u8)>) -> Way {
    Way { name, carried, held, off, click }
}

const EMPTY: [bool; 3] = [false; 3];
const WAYS: [Way; 12] = [
    way("空着手左键点", EMPTY, Some((ContainerInput::Pickup, 0))),
    way("空着手右键点", EMPTY, Some((ContainerInput::Pickup, 1))),
    way("拿着另一顶点", [true, false, false], Some((ContainerInput::Pickup, 0))),
    way("按 Shift 点", EMPTY, Some((ContainerInput::QuickMove, 0))),
    way("数字键换到空格", EMPTY, Some((ContainerInput::Swap, 0))),
    way("数字键换另一顶", [false, true, false], Some((ContainerInput::Swap, 0))),
    way("副手键换到空格", EMPTY, Some((ContainerInput::Swap, 40))),
    way("副手键换另一顶", [false, false, true], Some((ContainerInput::Swap, 40))),
    way("丢弃键", EMPTY, Some((ContainerInput::Throw, 0))),
    way("Ctrl 加丢弃键", EMPTY, Some((ContainerInput::Throw, 1))),
    way("右键另一顶", [false, true, false], None),
    way("右键副手的另一顶", [false, false, true], None),
];

/// 这一格在自己的物品栏里的编号。
fn num(p: &Play, r: SlotRef) -> i16 {
    p.g.menu.slots.iter().position(|&s| s == r).expect("物品栏里有这一格") as i16
}

fn click(p: &mut Play, r: SlotRef, input: ContainerInput, button_num: u8) {
    let (container_id, slot_num) = (p.g.menu.id, num(p, r));
    p.g.act(Action::ContainerClick { container_id, slot_num, button_num, input }, &mut p.w);
}

/// 只戴着 `helmet`、别处全空的玩家，模式是 `mode`，打开自己的物品栏。
fn lay(p: &mut Play, mode: GameMode, helmet: Slot) {
    p.g.player.mode = mode;
    let inv = &mut p.g.inv;
    (inv.items, inv.armor, inv.offhand, inv.carried) = ([const { None }; 36], [None, None, None, helmet.clone()], None, None);
    p.g.drops.list.clear();
    // 走一刻，身上的附魔算进去
    p.tick();
    p.g.open_own();
    assert_eq!(p.g.inv.armor[HEAD], helmet, "前提：戴着头盔");
}

// enchantment-effects / 诅咒 / 脱不下来
// `ArmorSlot.mayPickup` 管点格子的几种，`Equippable.swapWithEquipmentSlot` 管右键穿上的；创造模式两处都放行
#[test]
fn 脱不下来() {
    let mut p = Play::new();
    let cursed = make(&mut p, "iron_helmet", BINDING);
    let plain = make(&mut p, "iron_helmet", NONE);
    let other = make(&mut p, "diamond_helmet", NONE);
    // 没有诅咒的、创造模式的都拿得下来：这些办法本身有用
    for (mode, helmet, stays) in [(GameMode::Survival, plain, false), (GameMode::Survival, cursed.clone(), true), (GameMode::Creative, cursed.clone(), false)] {
        for Way { name, carried, held, off, click: how } in WAYS {
            let what = format!("{name}，{mode:?}，有诅咒：{}", helmet == cursed);
            lay(&mut p, mode, helmet.clone());
            let inv = &mut p.g.inv;
            (inv.carried, inv.items[0], inv.offhand) = (other.clone().filter(|_| carried), other.clone().filter(|_| held), other.clone().filter(|_| off));
            let before = (p.g.inv.armor.clone(), p.g.inv.items.clone(), p.g.inv.offhand.clone(), p.g.inv.carried.clone());
            match how {
                Some((input, button)) => click(&mut p, SlotRef::Armor(HEAD), input, button),
                None => {
                    p.g.act(Action::UseItem, &mut p.w);
                }
            }
            let inv = &p.g.inv;
            if stays {
                assert_eq!((inv.armor.clone(), inv.items.clone(), inv.offhand.clone(), inv.carried.clone()), before, "什么都不变：{what}");
                assert!(p.g.drops.list.is_empty(), "没有丢出去：{what}");
                continue;
            }
            // 换上了另一顶，或者空着；原来那顶还在，没丢也没变多
            assert_eq!(inv.armor[HEAD], if carried || held || off { other.clone() } else { None }, "{what}");
            let kept = inv.items.iter().chain([&inv.offhand, &inv.carried]).filter(|s| **s == helmet).count();
            let thrown = p.g.drops.list.iter().filter(|d| Some(d.stack.clone()) == helmet).count();
            assert_eq!((kept, thrown), if name.contains("丢弃") { (0, 1) } else { (1, 0) }, "{what}");
        }
    }

    // 创造模式的界面直接改格子（`handleSetCreativeModeSlot`），不看诅咒；生存模式发来的不理
    for (mode, left) in [(GameMode::Creative, None), (GameMode::Survival, cursed.clone())] {
        lay(&mut p, mode, cursed.clone());
        let slot_num = num(&p, SlotRef::Armor(HEAD));
        p.g.act(Action::SetCreativeModeSlot { slot_num, item: None }, &mut p.w);
        assert_eq!(p.g.inv.armor[HEAD], left, "{mode:?} 直接改格子");
    }

    // 只管盔甲格：放在快捷栏里的拿得起来，也能右键戴上
    lay(&mut p, GameMode::Survival, None);
    p.g.inv.items[0] = cursed.clone();
    click(&mut p, SlotRef::Inv(0), ContainerInput::Pickup, 0);
    assert_eq!((p.g.inv.carried.as_ref(), p.g.inv.items[0].as_ref()), (cursed.as_ref(), None));
    (p.g.inv.carried, p.g.inv.items[0]) = (None, cursed.clone());
    p.g.act(Action::UseItem, &mut p.w);
    assert_eq!((p.g.inv.armor[HEAD].clone(), p.g.inv.items[0].clone()), (cursed, None));
}

/// 一件东西的名字和附魔。
fn label(s: &Stack) -> (&'static str, Vec<(String, i32)>) {
    (s.name(), read(s, ENCHANTMENTS))
}

// enchantment-effects / 诅咒 / 死了就没有
// `Player.dropEquipment`：规则 `keep_inventory` 关着时先 `destroyVanishingCursedItems`（主栏、盔甲、副手都看），再 `Inventory.dropAll`
#[test]
fn 死了就没有() {
    for keep in [false, true] {
        let mut p = Play::new();
        assert!(p.g.lv.game_rules.set(Rule::KEEP_INVENTORY, keep as i32));
        let cursed = make(&mut p, "diamond_sword", VANISHING);
        let plain = make(&mut p, "diamond_sword", NONE);
        let pickaxe = make(&mut p, "diamond_pickaxe", VANISHING);
        let (helmet, chest) = (make(&mut p, "iron_helmet", VANISHING), make(&mut p, "iron_chestplate", NONE));
        let off = make(&mut p, "iron_sword", VANISHING);
        let inv = &mut p.g.inv;
        (inv.items[0], inv.items[1], inv.items[20], inv.offhand) = (cursed.clone(), plain.clone(), pickaxe.clone(), off.clone());
        (inv.armor[HEAD], inv.armor[CHEST]) = (helmet, chest);
        p.ready();

        // 100 点伤害减过 8 点护甲还有 93.6
        bite(&mut p, 100.0);
        assert!(!p.g.player.alive(), "前提：真的被打死了");
        // 掉出来的下一刻才落到地上
        for _ in 0..3 {
            p.tick();
        }
        let mut drops: Vec<_> = p.g.drops.list.iter().map(|d| (label(&d.stack), d.stack.count)).collect();
        drops.sort();
        let inv = &p.g.inv;
        let left = inv.items.iter().chain(&inv.armor).chain([&inv.offhand, &inv.carried]).flatten().count();
        if !keep {
            assert_eq!(drops, [(("diamond_sword", vec![]), 1), (("iron_chestplate", vec![]), 1)], "只掉没有诅咒的");
            assert_eq!(left, 0, "身上什么都不剩");
            continue;
        }
        assert_eq!((drops, left), (vec![], 6), "开着死亡不掉落：不掉，也不消失");
        p.g.respawn();
        let inv = &p.g.inv;
        assert_eq!((inv.items[0].clone(), inv.items[1].clone(), inv.items[20].clone(), inv.offhand.clone()), (cursed, plain, pickaxe, off), "重生以后都在");
        // 挨打会掉耐久，只比名字和附魔
        carries(inv.armor[HEAD].clone(), "iron_helmet", VANISHING);
        carries(inv.armor[CHEST].clone(), "iron_chestplate", NONE);
    }
}

// 审查 4.3（以前就有）：`Mob.dropCustomDeathLoot`：消失诅咒的不掉
#[test]
fn 生物的消失诅咒() {
    for (ench, drops) in [(NONE, 1), (&[("vanishing_curse", 1)][..], 0)] {
        let mut p = Play::new();
        let sword = make(&mut p, "golden_sword", ench);
        p.hold("diamond_sword", NONE);
        let id = p.mob(crate::vanilla_extra::kind("zombie"), AHEAD);
        let m = p.g.mobs.get_mut(id).unwrap();
        m.set_item_slot(modapi::EquipmentSlot::MainHand, sword);
        m.set_drop_chance(modapi::EquipmentSlot::MainHand, 2.0);
        m.health = 1.0;
        p.attack(id);
        for _ in 0..3 {
            p.tick();
        }
        assert!(p.g.mobs.get(id).is_none_or(|m| !m.alive()), "前提：打死了");
        let n = p.g.drops.list.iter().filter(|d| d.stack.name() == "golden_sword").count();
        assert_eq!(n, drops, "{ench:?}");
    }
}

// 审查 4.3：双击收集也看 `Slot.mayPickup`。头盔只叠 1 个、本来就收不动，用能叠的雕刻南瓜
#[test]
fn 双击收不走绑定的() {
    let mut p = Play::new();
    for (ench, left) in [(NONE, 0), (BINDING, 1)] {
        let pumpkin = make(&mut p, "carved_pumpkin", ench);
        lay(&mut p, GameMode::Survival, pumpkin.clone());
        p.g.inv.carried = pumpkin;
        click(&mut p, SlotRef::Inv(0), ContainerInput::PickupAll, 0);
        let n = |s: Slot| s.map_or(0, |s| s.count);
        assert_eq!((n(p.g.inv.armor[HEAD].clone()), n(p.g.inv.carried.clone())), (left, 2 - left), "{ench:?}");
    }
}

// 统一审查 F1：看玩家是不是创造模式（`ArmorSlot.mayPickup`），不看画面开着哪一种物品栏
#[test]
fn 画面和模式不一样时脱不脱得下来() {
    let mut p = Play::new();
    let cursed = make(&mut p, "iron_helmet", BINDING);
    for (mode, shown) in [(GameMode::Creative, false), (GameMode::Survival, true)] {
        lay(&mut p, GameMode::Creative, cursed.clone());
        p.g.act(Action::Ui(UiAct::View { creative: shown, worn: false }), &mut p.w);
        p.g.player.mode = mode;
        click(&mut p, SlotRef::Armor(HEAD), ContainerInput::Pickup, 0);
        let left = if mode == GameMode::Creative { None } else { cursed.clone() };
        assert_eq!(p.g.inv.armor[HEAD], left, "{mode:?}，画面说创造：{shown}");
    }
}

// 统一审查 F2：刻速快时多出来的世界刻里被打死，掉出来的盔甲也算上最后那一下：(int)max(1, 100 / 4) = 25
#[test]
fn 世界刻里打死的也磨盔甲() {
    let mut p = Play::new();
    p.wear("chest", "iron_chestplate", NONE);
    p.ready();
    p.home();
    p.g.mobs.out.hits.push((Kind::Wolf, 100.0, AHEAD, PLAYER));
    p.g.world_only_tick(&mut p.w);
    assert!(!p.g.player.alive(), "前提：这一刻打死了");
    p.tick();
    let worn: Vec<_> = p.g.drops.list.iter().filter(|d| d.stack.name() == "iron_chestplate").map(|d| d.stack.damage).collect();
    assert_eq!(worn, [25]);
}
