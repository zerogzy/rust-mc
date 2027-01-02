//! 场景测试：治好僵尸村民、村民被打成僵尸村民（openspec 变更 vanilla-extra-curing，specs/vanilla-extra-zombie-villager/spec.md），
//! 不读官方 jar 的。衣服和职业、打人在 `zombie_villager`。
//!
//! 用村民测试的 [`Town`]（和平常玩一样走刻，玩家有名字和 UUID，治好以后算得到名声）；只有按难度数个数的用 `modtest::Game`。
//! 治的时候都由玩家真的喂一个金苹果开头，再把剩的刻数改小，不等上几千刻。

use crate::vanilla_extra::{kind, put, scene};
use crate::villager::{Flat, ME, MORNING, Town, at, st, town, wheat_offer};
use game::access::{EditWorld, Sight};
use game::{Action, NoHost, Pointed, Show, Someone};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::commands::Me;
use sim::effect::MobEffectInstance;
use sim::gamerules::Difficulty;
use sim::hooks::command::PermissionLevel;
use sim::level::Event;
use sim::mob::types::EquipmentSlot;
use sim::mob::{Mob, flag};
use sim::player::{GameMode, Player};
use sim::trading::MerchantOffers;
use sim::vitals::Effect;
use std::collections::BTreeSet;
use vanilla_extra::curing::Carried;
use vanilla_extra::villager::FARMER;
use vanilla_extra::villager::gossip::{GossipType, Gossips};
use vanilla_extra::zombie::ZombieData;
use vanilla_extra::zombie_villager::{TYPES, VillagerData};

const MIDNIGHT: i64 = 18_000;
/// 玩家以外的一个人。
const OTHER: [i32; 4] = [5, 6, 7, 8];

// ---------------- 辅助 ----------------

/// 早上，晒不到太阳（不然露天的僵尸村民会烧死）。
fn shaded() -> Town {
    let mut t = town(Flat::default(), MORNING);
    t.w.shade = true;
    t
}

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// 放一只站着不动的僵尸村民（`NoAI` 的照样治得好，见 `ZombieVillager.tick`），走过一刻。
fn still(t: &mut Town, p: IVec3) -> u32 {
    let id = t.g.mobs.spawn(kind("zombie_villager"), center(p), false, false);
    t.g.mobs.get_mut(id).expect("刚放的").set(flag::NO_AI, true);
    t.tick();
    id
}

fn z(t: &Town, id: u32) -> &ZombieData {
    t.mob(id).data::<ZombieData>().expect("僵尸的字段")
}

fn edit_z(t: &mut Town, id: u32, f: impl FnOnce(&mut ZombieData)) {
    f(t.g.mobs.get_mut(id).and_then(|m| m.data_mut::<ZombieData>()).expect("僵尸的字段"));
}

fn conversion_time(t: &Town, id: u32) -> Option<i32> {
    z(t, id).carried.as_ref().and_then(|c| c.conversion_time)
}

fn set_conversion_time(t: &mut Town, id: u32, ticks: i32) {
    edit_z(t, id, |d| {
        let c = d.carried.as_mut().expect("前提：在变");
        assert!(c.conversion_time.is_some(), "前提：在变");
        c.conversion_time = Some(ticks);
    });
}

fn effect(m: &Mob, e: Effect) -> Option<MobEffectInstance> {
    m.effects.iter().find(|x| x.effect == e).copied()
}

fn weaken(t: &mut Town, id: u32) {
    t.g.mobs.get_mut(id).expect("还在").effects.push(MobEffectInstance::new(Effect::Weakness, 1000, 0));
}

/// 手里拿一个金苹果，走到跟前右键。
fn offer_apple(t: &mut Town, id: u32) {
    t.g.inv.items[0] = Some(st("golden_apple", 1));
    assert_eq!(t.g.inv.selected_stack(), Some(st("golden_apple", 1)), "前提：拿在手里");
    t.click(id);
}

/// 加上虚弱，喂一个，开始变。
fn feed(t: &mut Town, id: u32) {
    weaken(t, id);
    offer_apple(t, id);
    assert!(conversion_time(t, id).is_some(), "前提：喂了虚弱的就开始变");
}

/// 走一刻，治疗的声音响了几次。
fn cures_heard(t: &mut Town) -> usize {
    let r = t.g.tick_all(&mut t.w, &mut [] as &mut [(u32, NoHost)]);
    r.shows.iter().filter(|s| matches!(s, Show::Sound { sound, .. } if sound.contains("entity.zombie_villager.cure"))).count()
}

/// 站到 200 格外：超过怪物立刻消失的 128 格。
fn walk_away(t: &mut Town) {
    let far = DVec3::new(200.5, 64.0, 0.5);
    (t.g.player.pos, t.g.player.old_pos) = (far, far);
}

/// 活着的僵尸村民。
fn zombie_villagers(t: &Town) -> Vec<u32> {
    let k = kind("zombie_villager");
    t.g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).map(|m| m.id).collect()
}

/// 走到 `id` 变完为止，返回 (用了几刻, 变成的村民)。
fn until_cured(t: &mut Town, id: u32, limit: u32) -> (u32, u32) {
    let before = t.villagers();
    for n in 1..=limit {
        t.tick();
        if t.g.mobs.get(id).is_none_or(|m| !m.alive()) {
            let new: Vec<u32> = t.villagers().into_iter().filter(|v| !before.contains(v)).collect();
            let [new] = new[..] else { panic!("应正好变出一只村民：{new:?}") };
            return (n, new);
        }
    }
    panic!("{limit} 刻里应变完，还剩 {:?} 刻", conversion_time(t, id));
}

fn desert() -> u8 {
    TYPES.iter().position(|ty| ty.0 == "desert").expect("有沙漠的衣服") as u8
}

/// 卖掉过 7 次、涨过价的一笔。
fn used_offers() -> MerchantOffers {
    let mut o = wheat_offer();
    (o.uses, o.demand) = (7, 3);
    MerchantOffers(vec![o])
}

/// 别人惹过它的闲话。
fn old_gossips() -> Gossips {
    let mut g = Gossips::default();
    g.add(OTHER, GossipType::MinorNegative, 25);
    g
}

/// 3 级的沙漠农民变来的样子：有交易、闲话和 80 点经验。
fn farmer_inside(t: &mut Town, id: u32) {
    let mut c = Carried::default();
    (c.offers, c.gossips, c.xp) = (Some(used_offers()), Some(old_gossips()), 80);
    edit_z(t, id, |d| (d.villager, d.carried) = (VillagerData::of(desert(), FARMER, 3), Some(Box::new(c))));
}

/// 治好的事传给村民的两条闲话（`ZOMBIE_VILLAGER_CURED`：MAJOR_POSITIVE 20 × 5，MINOR_POSITIVE 25 × 1）。
fn assert_grateful(t: &Town, villager: u32) {
    let g = &t.v(villager).gossips;
    assert_eq!((g.value(ME, GossipType::MajorPositive), g.value(ME, GossipType::MinorPositive)), (20, 25), "名声加 100 加 25");
}

// ---------------- 治好 ----------------

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「喂金苹果」
#[test]
fn 喂金苹果() {
    let mut t = shaded();
    let (weak, plain) = (still(&mut t, at(0, 0)), still(&mut t, at(6, 0)));

    // 没有虚弱的
    let before = z(&t, plain).clone();
    assert!(t.mob(plain).effects.is_empty() && conversion_time(&t, plain).is_none(), "前提：没有虚弱、没在变");
    offer_apple(&mut t, plain);
    assert_eq!(*z(&t, plain), before, "什么都没变");
    assert_eq!(cures_heard(&mut t), 0, "不出声");
    assert_eq!(t.g.inv.items[0], Some(st("golden_apple", 1)), "金苹果还在");
    assert!(conversion_time(&t, plain).is_none() && t.mob(plain).effects.is_empty() && !t.mob(plain).has(flag::CONVERTING), "没开始变");

    // 虚弱的
    weaken(&mut t, weak);
    assert!(effect(t.mob(weak), Effect::Weakness).is_some() && !t.mob(weak).has(flag::CONVERTING), "前提：虚弱、没在变");
    offer_apple(&mut t, weak);
    assert_eq!(t.g.inv.items[0], None, "少一个金苹果");
    let total = conversion_time(&t, weak).expect("开始变");
    assert!((3600..=6000).contains(&total), "要 {total} 刻");
    assert_eq!(z(&t, weak).carried.as_ref().and_then(|c| c.conversion_player), Some(ME), "记着是谁治的");
    assert_eq!(cures_heard(&mut t) + cures_heard(&mut t), 1, "出一次治疗的声音");
    let m = t.mob(weak);
    assert!(m.has(flag::CONVERTING), "在发抖");
    assert_eq!(effect(m, Effect::Weakness), None, "虚弱没了");
    let strength = effect(m, Effect::Strength).expect("有力量");
    // 和变完用的时间一样长；走了两刻，力量是第一刻里加的
    assert!(strength.amplifier == 0 && (total - 3..=total).contains(&strength.duration), "力量一直到变完：{strength:?}，一共 {total}");

    // 在变的不因为离得远消失，没在变的当刻就没了
    walk_away(&mut t);
    t.tick();
    t.tick();
    assert!(t.g.mobs.get(plain).is_none(), "对照：没在变的消失了");
    assert!(t.mob(weak).alive(), "在变的还在");
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「喂金苹果」：3600～6000 刻是随机的，多喂几只
#[test]
fn 要多少刻是随机的() {
    let mut t = shaded();
    let mut seen = BTreeSet::new();
    for n in 0..40 {
        let id = still(&mut t, at(n % 8 * 2, n / 8 * 2));
        feed(&mut t, id);
        seen.insert(conversion_time(&t, id).expect("在变"));
    }
    assert!(seen.iter().all(|n| (3600..=6000).contains(n)), "都在 3600～6000：{seen:?}");
    // 2401 种里抽 40 次：都落在同一半（宽 1200 以内）的机会是 1e-10 的量级
    let (low, high) = (seen.first().expect("有"), seen.last().expect("有"));
    assert!(high - low > 1200, "有长有短：{seen:?}");
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「变回来」
#[test]
fn 变回来() {
    let mut t = shaded();
    // 有自己的主意的一只
    let id = t.g.mobs.spawn(kind("zombie_villager"), center(at(0, 0)), false, false);
    t.tick();
    farmer_inside(&mut t, id);
    // 铁剑照平常的机会掉；头盔是捡来的，机会大于 1（`dropPreservedEquipment`，design.md D2）
    let (sword, helmet) = (st("iron_sword", 1), st("minecraft:iron_helmet", 1));
    let m = t.g.mobs.get_mut(id).expect("还在");
    m.set_item_slot(EquipmentSlot::MainHand, Some(sword));
    m.set_item_slot(EquipmentSlot::Head, Some(helmet.clone()));
    m.set_drop_chance(EquipmentSlot::Head, 2.0);
    feed(&mut t, id);
    set_conversion_time(&mut t, id, 3);
    let from = t.mob(id).pos;

    let (_, v) = until_cured(&mut t, id, 5);
    assert_eq!(zombie_villagers(&t), [0; 0], "僵尸村民没了");
    let m = t.mob(v);
    // 几刻里最多走开一点
    assert!(m.pos.distance(from) < 1.5, "在原地：原来在 {from}，村民在 {}", m.pos);
    assert!(m.gear().iter().all(Option::is_none), "不带原来手上的东西：{:?}", m.gear());
    let nausea = effect(m, Effect::Nausea).expect("有反胃");
    // 加上的这一刻可能已经走掉 1 刻
    assert!(nausea.amplifier == 0 && (199..=200).contains(&nausea.duration), "反胃 200 刻：{nausea:?}");
    let d = t.v(v);
    assert_eq!((d.ty, d.profession, d.level, d.finalized), (desert(), FARMER, 3, true), "3 级的沙漠农民");
    assert_eq!((d.offers.as_ref(), d.xp), (Some(&used_offers()), 80), "交易和经验和原来的一样");
    assert_eq!(d.gossips.value(OTHER, GossipType::MinorNegative), 25, "原来的闲话还在");
    assert_grateful(&t, v);
    assert_eq!(d.gossips.reputation(ME), 125);

    t.tick();
    let ground: Vec<_> = t.g.drops.list.iter().map(|i| i.stack.id).collect();
    assert_eq!(ground, [helmet.id], "捡来的头盔掉在地上，铁剑没了");

    // 打开交易时照名声打折（`Villager.updateSpecialPrices`）
    let price = |t: &Town| t.v(v).offers.as_ref().expect("有交易").0[0].cost_a_count();
    let full = price(&t);
    t.click(v);
    assert!(t.v(v).trading.is_some(), "前提：在和玩家交易");
    // floor(125 × 0.05)
    assert_eq!(price(&t), full - 6, "便宜了，原来 {full}");
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「床和铁栏杆」：床一样算
#[test]
fn 床和铁栏杆() {
    const TICKS: i32 = 2000;
    let mut t = shaded();
    // 隔 16 格，互相看不到对方周围的
    let (plain, barred, beds) = (at(4, 4), at(20, 4), at(36, 4));
    for (p, name) in [(barred, "iron_bars"), (beds, "white_bed")] {
        let around: Vec<_> = (-3..=3).flat_map(|x| [-3, -2].map(|z| ((p + IVec3::new(x, 0, z)).to_array(), crate::villager::block(name)))).collect();
        assert_eq!(around.len(), 14);
        t.w.apply(&around);
    }
    let ids = [plain, barred, beds].map(|p| still(&mut t, p));
    for id in ids {
        feed(&mut t, id);
    }
    for id in ids {
        set_conversion_time(&mut t, id, TICKS);
    }
    let mut done = [None; 3];
    for n in 1..=TICKS {
        t.tick();
        for (d, id) in done.iter_mut().zip(ids) {
            if d.is_none() && t.g.mobs.get(id).is_none_or(|m| !m.alive()) {
                *d = Some(n);
            }
        }
    }
    let [Some(plain), Some(barred), Some(beds)] = done else { panic!("{TICKS} 刻里都应变完：{done:?}") };
    assert_eq!(plain, TICKS, "周围什么都没有的，一刻走一刻");
    // 一刻都没快的机会是 (1 − 0.01 × (1 − 0.7^14))^2000，约 2e-9；平均快 80 刻上下
    assert!(barred < plain, "有铁栏杆的先变完：{barred}");
    assert!(beds < plain, "有床的先变完：{beds}");
}

// ---------------- 被僵尸打死的村民 ----------------

/// 这种难度下 `killer` 一只一只打死 `n` 只村民，几只变成了僵尸村民。
fn turned(difficulty: Difficulty, killer: &str, n: u32) -> u32 {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    g.lv.difficulty = difficulty;
    let killer = put(&mut g, killer, 3.0);
    g.mobs.get_mut(killer).expect("刚放的").set(flag::NO_AI, true);
    // 走一刻，难度才抄给生物
    g.mob_ticks(1);
    let zombie_villager = kind("zombie_villager");
    let mut turned = 0;
    for _ in 0..n {
        let victim = put(&mut g, "villager", 5.0);
        let i = g.mobs.find(victim).expect("刚放的");
        assert!(g.mobs.hurt(&g.world, i, 1000.0, killer, None, 0.0), "前提：打中了");
        assert!(g.mobs.get(victim).is_none_or(|m| !m.alive()), "前提：打死了");
        let new: Vec<&Mob> = g.mobs.list.iter().filter(|m| ![killer, victim].contains(&m.id)).collect();
        assert!(new.len() <= 1 && new.iter().all(|m| m.kind == zombie_villager && m.alive()), "只会变出一只僵尸村民");
        turned += new.len() as u32;
        g.mobs.list.retain(|m| m.id == killer);
    }
    assert!(!g.mobs.out.events.iter().any(|e| matches!(e, Event::Throw { .. } | Event::Pop { .. })), "不掉东西");
    turned
}

/// 能力 vanilla-extra-zombie-villager / 需求「被僵尸打死的村民」 / 场景「按难度」
#[test]
fn 按难度() {
    for killer in ["zombie", "husk", "zombie_villager"] {
        assert_eq!(turned(Difficulty::Hard, killer, 60), 60, "困难，{killer}：都变了");
        assert_eq!(turned(Difficulty::Easy, killer, 60), 0, "简单，{killer}：一只没变");
    }
    // 各一半：标准差 10，出这个范围的机会 4e-7
    let half = turned(Difficulty::Normal, "zombie", 400);
    assert!((150..=250).contains(&half), "普通：400 只里变了 {half} 只");
}

/// 能力 vanilla-extra-zombie-villager / 需求「被僵尸打死的村民」 / 场景「变过去再治好」
#[test]
fn 变过去再治好() {
    let mut t = shaded();
    t.g.lv.difficulty = Difficulty::Hard;
    let farmer = t.villager(at(0, 0));
    t.edit(farmer, |v| {
        (v.ty, v.profession, v.level, v.xp, v.offers) = (desert(), FARMER, 2, 30, Some(used_offers()));
        v.gossips = old_gossips();
        v.gossips.add(ME, GossipType::Trading, 20);
    });
    // 走一刻，难度才抄给生物
    t.tick();
    let old = t.v(farmer).clone();
    assert_eq!((old.profession, old.offers.as_ref()), (FARMER, Some(&used_offers())), "前提：做过买卖的农民");

    let zombie = t.g.mobs.spawn(kind("zombie"), center(at(2, 0)), false, false);
    let i = t.g.mobs.find(farmer).expect("还在");
    assert!(t.g.mobs.hurt(&Sight(&t.w), i, 1000.0, zombie, None, 0.0), "前提：打中了");
    // 免得它接着打治好的那只
    t.g.mobs.list.retain(|m| m.id != zombie);
    assert_eq!(t.villagers(), [0; 0], "村民死了");
    let [id] = zombie_villagers(&t)[..] else { panic!("应正好变成一只僵尸村民：{:?}", zombie_villagers(&t)) };
    let d = z(&t, id);
    assert_eq!((d.villager.ty, d.villager.profession, d.villager.level, d.villager.finalized), (old.ty, Some(FARMER), 2, true), "衣服、职业、等级");
    let c = d.carried.as_ref().expect("带着村民的东西");
    assert_eq!((&c.offers, &c.gossips, c.xp), (&old.offers, &Some(old.gossips.clone()), 30), "交易、闲话、经验");
    assert_eq!(c.conversion_time, None, "还没人治");

    feed(&mut t, id);
    set_conversion_time(&mut t, id, 3);
    let (_, v) = until_cured(&mut t, id, 5);
    let new = t.v(v);
    assert_eq!((new.ty, new.profession, new.level, new.finalized), (old.ty, FARMER, 2, true), "衣服、职业、等级");
    assert_eq!(new.offers, old.offers, "卖掉的次数还在");
    assert_eq!(new.xp, 30, "经验还在");
    assert_eq!((new.gossips.value(OTHER, GossipType::MinorNegative), new.gossips.value(ME, GossipType::Trading)), (25, 20), "闲话还在");
    assert_grateful(&t, v);
}

// ---------------- 带着的东西存盘 ----------------

/// 能力 vanilla-extra-zombie-villager / 需求「带着的东西存盘」 / 场景「变到一半存盘」
#[test]
fn 变到一半存盘() {
    let mut a = shaded();
    let id = still(&mut a, at(0, 0));
    farmer_inside(&mut a, id);
    feed(&mut a, id);
    set_conversion_time(&mut a, id, 50);
    for _ in 0..10 {
        a.tick();
    }
    let old = a.mob(id);
    assert!(old.has(flag::CONVERTING), "前提：在发抖");
    assert_eq!(conversion_time(&a, id), Some(40), "前提：变到一半");
    let saved = old.save_ext();
    let data = saved.mod_data.as_ref().expect("有自己的字段");
    // 26.3 `ZombieVillager.addAdditionalSaveData`
    assert_eq!((data["ConversionTime"].as_i64(), data["Xp"].as_i64()), (Some(40), Some(80)));
    assert_eq!(data["ConversionPlayer"], serde_json::json!(ME));
    assert_eq!(data["Offers"]["Recipes"].as_array().map(Vec::len), Some(1), "{}", data["Offers"]);
    assert_eq!(data["Gossips"].as_array().map(Vec::len), Some(1), "{}", data["Gossips"]);

    // 和 `server::world` 读档一样：新的一只抄上存着的，放进另一个世界
    let mut m = Mob::default();
    (m.kind, m.pos, m.yaw, m.health, m.flags) = (old.kind, old.pos, old.yaw, old.health, old.flags);
    m.effects.clone_from(&old.effects);
    let mut b = shaded();
    m.load_ext(&saved, &b.hooks);
    b.g.mobs.restore(vec![m]);
    let [id] = zombie_villagers(&b)[..] else { panic!("读出来应还是一只") };
    let d = z(&b, id);
    assert_eq!((d.villager.ty, d.villager.profession, d.villager.level), (desert(), Some(FARMER), 3), "衣服、职业、等级");
    let c = d.carried.as_ref().expect("带着的东西读回来了");
    assert_eq!((c.conversion_time, c.conversion_player), (Some(40), Some(ME)), "剩的刻数、治的人");
    assert_eq!((&c.offers, &c.gossips, c.xp), (&Some(used_offers()), &Some(old_gossips()), 80), "交易、闲话、经验");
    b.tick();
    assert!(b.mob(id).has(flag::CONVERTING), "还在发抖");

    // 照样变完：上面走了一刻
    let (n, v) = until_cured(&mut b, id, 60);
    assert_eq!(n + 1, 40, "接着数");
    assert_eq!((b.v(v).profession, b.v(v).level, b.v(v).xp, b.v(v).offers.as_ref()), (FARMER, 3, 80, Some(&used_offers())));
    assert_grateful(&b, v);
}

/// 能力 vanilla-extra-zombie-villager / 需求「带着的东西存盘」 / 场景「变到一半存盘」：照 26.3 的字段名写的一只（命令放的）也接着变
#[test]
fn 照原版字段名读() {
    let mut t = shaded();
    let nbt = r#"{NoAI:1b,ConversionTime:20,ConversionPlayer:[I;0,0,0,1],Xp:80,VillagerData:{type:"minecraft:desert",profession:"minecraft:farmer",level:3},Offers:{Recipes:[{buy:{id:"minecraft:wheat",count:20},sell:{id:"minecraft:emerald",count:1},uses:7,maxUses:16}]},Gossips:[{Target:[I;5,6,7,8],Type:"minor_negative",Value:25}]}"#;
    let out = t.g.execute(&format!("summon minecraft:zombie_villager 0.5 64 0.5 {nbt}"), PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：summon 报错：{:?}", out.error);
    let [id] = zombie_villagers(&t)[..] else { panic!("前提：应正好放出一只") };
    let c = z(&t, id).carried.as_ref().expect("读到了带着的东西");
    assert_eq!((c.conversion_time, c.conversion_player, c.xp), (Some(20), Some(ME), 80));
    let offers: Vec<_> = c.offers.iter().flat_map(|o| &o.0).map(|o| (o.base_cost_a.count(), o.uses)).collect();
    assert_eq!(offers, [(20, 7)], "交易");
    assert_eq!(c.gossips, Some(old_gossips()), "闲话");
    t.tick();
    assert!(t.mob(id).has(flag::CONVERTING), "在发抖");
    let (_, v) = until_cured(&mut t, id, 30);
    assert_eq!((t.v(v).profession, t.v(v).level, t.v(v).xp), (FARMER, 3, 80));
    assert_grateful(&t, v);
}

/// 能力 vanilla-extra-zombie-villager / 需求「带着的东西存盘」正文「有经验的不会因为离得远消失」（没有单独的场景）
#[test]
fn 有经验的不消失() {
    let mut t = shaded();
    let (skilled, plain) = (still(&mut t, at(0, 0)), still(&mut t, at(4, 0)));
    farmer_inside(&mut t, skilled);
    assert_eq!(conversion_time(&t, skilled), None, "前提：没在变");
    walk_away(&mut t);
    t.tick();
    assert!(t.g.mobs.get(plain).is_none(), "对照：没有经验的消失了");
    assert!(t.mob(skilled).alive(), "有经验的还在");
}

/// 命令放的、玩家打过的村民引擎都标着留下；被打成僵尸村民以后，没有经验的照样走远就消失（`removeWhenFarAway`）。
#[test]
fn 放出来的变过去照样消失() {
    let mut t = shaded();
    t.g.lv.difficulty = Difficulty::Hard;
    run(&mut t, "summon minecraft:villager 0.5 64 0.5 {NoAI:1b}");
    t.tick();
    let [villager] = t.villagers()[..] else { panic!("前提：放了一只") };
    assert!(t.mob(villager).has(flag::KEEP), "前提：放出来的标着留下");
    let zombie = t.g.mobs.spawn(kind("zombie"), center(at(2, 0)), false, false);
    let i = t.g.mobs.find(villager).expect("还在");
    assert!(t.g.mobs.hurt(&Sight(&t.w), i, 1000.0, zombie, None, 0.0), "前提：打中了");
    let [id] = zombie_villagers(&t)[..] else { panic!("前提：变成了一只") };
    walk_away(&mut t);
    t.tick();
    assert!(t.g.mobs.get(id).is_none(), "走远就消失");
}

/// 会自己消失的种类标着留下的，变了也留着（`isPersistenceRequired`）。
#[test]
fn 标着留下的变了也留着() {
    let mut t = shaded();
    // 头不在水里就不变了，泡着
    let deep: Vec<_> = [0, 4].into_iter().flat_map(|x| (0..3).map(move |y| ((at(x, 0) + IVec3::Y * y).to_array(), crate::villager::block("water")))).collect();
    t.w.apply(&deep);
    for (x, keep) in [(0, 1), (4, 0)] {
        run(&mut t, &format!("summon minecraft:husk {x}.5 64 0.5 {{NoAI:1b,PersistenceRequired:{keep}b,DrownedConversionTime:3}}"));
    }
    for _ in 0..10 {
        t.tick();
    }
    let zombies: Vec<_> = t.g.mobs.list.iter().filter(|m| m.kind == kind("zombie") && m.alive()).map(|m| (m.pos.x.floor(), m.has(flag::KEEP))).collect();
    assert_eq!(zombies, [(0.0, true), (4.0, false)], "尸壳变成的僵尸");
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」正文「治的玩家」：治的是第二个人，名声、进度只算他的；变完时不在就没有；
/// 回来换了编号照样认得。
#[test]
fn 治的是谁() {
    const YI: [i32; 4] = [0, 0, 0, 2];
    let enter = |t: &mut Town, name: &str, n: u128| {
        let mut s = Someone::new(Me::new(name, n), GameMode::Survival);
        s.player = Player::new(center(at(1, 1)), GameMode::Survival);
        (s.player.on_ground, s.spawned) = (true, true);
        t.g.join(s)
    };
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Then {
        Stays,
        Leaves,
        ComesBack,
    }
    for then in [Then::Stays, Then::Leaves, Then::ComesBack] {
        let mut t = shaded();
        t._pack.write("data/t/advancement/cured.json", r#"{"criteria": {"x": {"trigger": "minecraft:cured_zombie_villager"}}}"#);
        run(&mut t, "reload");
        let done = |t: &mut Town, who: u32| t.g.as_player(who, |g| g.cmd.engine.advancement_done("t:cured")).flatten().expect("有这个进度");
        let me = t.g.id;
        let mut yi = enter(&mut t, "乙", 2);
        let id = still(&mut t, at(0, 0));
        weaken(&mut t, id);
        t.g.as_player(yi, |g| {
            g.inv.items[0] = Some(st("golden_apple", 1));
            g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::Y }, &mut t.w);
        });
        assert_eq!(z(&t, id).carried.as_ref().and_then(|c| c.conversion_player), Some(YI), "前提：乙喂的");
        if then != Then::Stays {
            t.g.leave(yi);
        }
        if then == Then::ComesBack {
            let bing = enter(&mut t, "丙", 3);
            assert_eq!(bing, yi, "前提：编号给了丙");
            yi = enter(&mut t, "乙", 2);
            assert_ne!(yi, bing, "前提：换了编号");
            assert!(!done(&mut t, bing));
        }
        set_conversion_time(&mut t, id, 3);
        let (_, v) = until_cured(&mut t, id, 10);
        let g = &t.v(v).gossips;
        let thanks = if then == Then::Leaves { 0 } else { 125 };
        assert_eq!((g.reputation(YI), g.reputation(ME)), (thanks, 0), "{then:?}：名声只算乙的");
        assert!(!done(&mut t, me), "{then:?}：甲没有治");
        if then != Then::Leaves {
            assert!(done(&mut t, yi), "{then:?}：乙的进度完成了");
        }
    }
}

fn run(t: &mut Town, command: &str) {
    let out = t.g.execute(command, PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "{command} 报错：{:?}", out.error);
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「烧着时变好」
#[test]
fn 烧着时变好() {
    let mut t = shaded();
    let id = still(&mut t, at(0, 0));
    feed(&mut t, id);
    set_conversion_time(&mut t, id, 3);
    t.g.mobs.get_mut(id).expect("还在").fire = 400;
    let (_, new) = until_cured(&mut t, id, 10);
    assert_eq!(t.mob(new).fire, 0, "变好就不烧了");
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「读进来就在变」
#[test]
fn 读进来就在变() {
    let mut t = shaded();
    run(&mut t, "summon minecraft:zombie_villager 0.5 64 0.5 {NoAI:1b,ConversionTime:200}");
    let [id] = zombie_villagers(&t)[..] else { panic!("前提：放了一只") };
    weaken(&mut t, id);
    t.tick();
    t.tick();
    let m = t.mob(id);
    assert!(effect(m, Effect::Strength).is_some(), "有力量");
    assert!(effect(m, Effect::Weakness).is_none(), "虚弱没了");
    // 上面走过 2 刻；周围没有床和铁栏杆，一刻走一刻
    let (n, _) = until_cured(&mut t, id, 200);
    assert_eq!(n, 198, "200 刻以后变好");
}

/// 能力 vanilla-extra-zombie-villager / 需求「治好」 / 场景「队伍跟着」
#[test]
fn 队伍跟着() {
    let mut t = shaded();
    let id = still(&mut t, at(0, 0));
    run(&mut t, "team add red");
    run(&mut t, "team join red @e[type=minecraft:zombie_villager]");
    run(&mut t, "data merge entity @e[type=minecraft:zombie_villager,limit=1] {Invulnerable:1b}");
    feed(&mut t, id);
    set_conversion_time(&mut t, id, 3);
    until_cured(&mut t, id, 10);
    run(&mut t, "execute if entity @e[type=minecraft:villager,team=red]");
    run(&mut t, "execute if entity @e[type=minecraft:villager,nbt={Invulnerable:1b}]");
}
