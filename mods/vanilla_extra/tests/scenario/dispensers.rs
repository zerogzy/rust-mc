//! 场景测试：发射器给站在前面的玩家、生物、盔甲架穿装备。
//!
//! 期望值照 26.3 `DispenserBlock.getDefaultDispenseMethod`、`EquipmentDispenseItemBehavior`、`LivingEntity.canEquipWithDispenser`，
//! 和 `DispenseItemBehavior` 里凋灵骷髅头颅、雕刻南瓜那两段。发射器真的通电，走 `game::Game` 的一刻。

use crate::banners::{Flat, game, stack};
use crate::shields::shield;
use crate::vanilla_extra::kind;
use game::access::{Sight, edit};
use game::{Game, NoHost, Show, Someone};
use glam::{DVec3, IVec3};
use modapi::EquipmentSlot;
use modtest::sim;
use sim::attribute::Attribute;
use sim::blocking::Hit;
use sim::commands::Me;
use sim::components;
use sim::item::{Slot, Stack};
use sim::level::Event;
use sim::mob::{Kind, PLAYER, flag};
use sim::player::{GameMode, Player};
use sim::vitals::Cause;
use vanilla_extra::skeleton::SkeletonData;
use vanilla_extra::zombie::ZombieData;
use world::{AIR, BlockId, reg};

/// 发射器前面那一格，朝南的发射器在它北边。
const FRONT: IVec3 = IVec3::new(0, 64, 0);
/// 站在那一格正中间。
const THERE: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 离得远，够不着。
const ASIDE: DVec3 = DVec3::new(8.5, 64.0, 0.5);

const FEET: usize = 0;
const LEGS: usize = 1;
const CHEST: usize = 2;
const HEAD: usize = 3;

const DISPENSE: &str = "block.dispenser.dispense";
const FAIL: &str = "block.dispenser.fail";

// ---------------- 辅助 ----------------

/// 甲站在 `at`，身上什么也没有，半夜。进世界已经 25 刻：刚进来的 20 刻里换装备不响。
fn arena(at: DVec3) -> (Game, Flat) {
    let (mut g, mut w) = game(GameMode::Survival);
    g.player = Player::new(at, GameMode::Survival);
    g.player.on_ground = true;
    g.time.set(18_000.0);
    (0..25).for_each(|_| drop(tick(&mut g, &mut w)));
    assert_eq!((g.player.pos, worn(&g)), (at, [const { None }; 5]), "前提：站着没动，什么也没穿");
    (g, w)
}

/// 走一刻，返回响了哪些声音。
fn tick(g: &mut Game, w: &mut Flat) -> Vec<String> {
    let shows = g.tick_all(w, &mut [] as &mut [(u32, NoHost)]).shows;
    shows.iter().filter_map(|s| if let Show::Sound { sound, .. } = s { Some(sound.trim_start_matches("minecraft:").to_string()) } else { None }).collect()
}

/// 脚、腿、胸、头、副手。
fn worn(g: &Game) -> [Slot; 5] {
    let [a, b, c, d] = g.inv.armor.clone();
    [a, b, c, d, g.inv.offhand.clone()]
}

fn state(name: &str, props: &[(&str, &str)]) -> BlockId {
    props.iter().fold(reg().default_of(name).expect("应有这种方块"), |id, (k, v)| reg().with(id, k, v))
}

/// 在 `FRONT` 的北边摆一个朝南的，装上 `s`，通一次电，走到发射完。返回这段时间响的声音。
fn fire(g: &mut Game, w: &mut Flat, block: &str, s: Stack) -> Vec<String> {
    let p = FRONT - IVec3::Z;
    edit(w, &mut g.lv, |e| {
        e.set(p, state(block, &[("facing", "south"), ("triggered", "false")]));
        e.entity(p).items[4] = Some(s);
    });
    again(g, w)
}

/// 摆好的那个再通一次电。
fn again(g: &mut Game, w: &mut Flat) -> Vec<String> {
    let power = FRONT - IVec3::Z * 2;
    edit(w, &mut g.lv, |e| e.set(power, reg().default_of("redstone_block").expect("应有红石块")));
    let heard = (0..7).flat_map(|_| tick(g, w)).collect();
    edit(w, &mut g.lv, |e| e.set(power, AIR));
    heard
}

/// 发射器里剩下的。
fn left(g: &mut Game, w: &mut Flat) -> Slot {
    edit(w, &mut g.lv, |e| e.entity(FRONT - IVec3::Z).items.iter().flatten().next().cloned())
}

/// 地上的东西。
fn ground(g: &Game) -> Vec<&Stack> {
    g.drops.list.iter().map(|d| &d.stack).collect()
}

fn times(heard: &[String], name: &str) -> usize {
    heard.iter().filter(|s| *s == name).count()
}

/// 没穿上，照平常扔出来：发射器空了，那一件在地上。
#[track_caller]
fn spat(g: &mut Game, w: &mut Flat, s: &Stack, why: &str) {
    assert_eq!((left(g, w), ground(g)), (None, vec![s]), "{why}：应扔在地上");
    g.drops.list.clear();
}

fn with(name: &str, equippable: &str) -> Stack {
    let mut s = stack(name, 1);
    s.set_comps(components::load(&format!(r#"{{"minecraft:equippable":{equippable}}}"#)));
    assert!(!s.comps().is_empty(), "前提：组件写上了：{equippable}");
    s
}

/// 甲当场死掉，身体还在。
fn die(g: &mut Game) {
    g.player.hurt_by(&|_: IVec3| AIR, Hit::new(Cause::Void, 1000.0));
    assert!(!g.player.alive(), "前提：死了");
}

/// 站在 `at`、走不动的一只。
fn still(g: &mut Game, k: Kind, at: DVec3, baby: bool) -> u32 {
    let id = g.mobs.spawn(k, at, baby, false);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_attribute_base(Attribute::MovementSpeed, Some(0.0));
    m.on_ground = true;
    id
}

/// 乙站在 `at`。
fn join(g: &mut Game, at: DVec3, mode: GameMode) -> u32 {
    let mut s = Someone::new(Me::new("乙", 2), mode);
    s.player = Player::new(at, mode);
    (s.player.on_ground, s.spawned) = (true, true);
    g.join(s)
}

// ---------------- 玩家 ----------------

#[test]
fn 空着的格子就穿上() {
    let cases = [
        ("iron_boots", FEET, "item.armor.equip_iron"),
        ("diamond_leggings", LEGS, "item.armor.equip_diamond"),
        ("golden_chestplate", CHEST, "item.armor.equip_gold"),
        ("leather_helmet", HEAD, "item.armor.equip_leather"),
        ("elytra", CHEST, "item.armor.equip_elytra"),
        ("zombie_head", HEAD, "item.armor.equip_generic"),
        ("carved_pumpkin", HEAD, "item.armor.equip_generic"),
        ("shield", 4, "item.armor.equip_generic"),
    ];
    for (name, slot, sound) in cases {
        let (mut g, mut w) = arena(THERE);
        let s = if name == "shield" { shield() } else { stack(name, 1) };
        let heard = fire(&mut g, &mut w, "dispenser", s.clone());
        let mut want = [const { None }; 5];
        want[slot] = Some(s);
        assert_eq!(worn(&g), want, "{name}");
        assert_eq!((left(&mut g, &mut w), ground(&g)), (None, vec![]), "{name}：只有这一件");
        assert_eq!((times(&heard, sound), times(&heard, DISPENSE), times(&heard, FAIL)), (1, 1, 0), "{name}：{heard:?}");
    }
}

#[test]
fn 占着的格子不换() {
    for (s, slot) in [(stack("iron_helmet", 1), HEAD), (shield(), 4)] {
        let (mut g, mut w) = arena(THERE);
        let was = Some(stack("golden_helmet", 1));
        *if slot == 4 { &mut g.inv.offhand } else { &mut g.inv.armor[slot] } = was;
        let before = worn(&g);
        fire(&mut g, &mut w, "dispenser", s.clone());
        assert_eq!(worn(&g), before);
        spat(&mut g, &mut w, &s, "占着");
        // 南瓜戴不上就留在发射器里，不是先发出去再掉在地上
        if slot == HEAD {
            fire(&mut g, &mut w, "dispenser", stack("carved_pumpkin", 1));
            assert_eq!((worn(&g), left(&mut g, &mut w), ground(&g)), (before, Some(stack("carved_pumpkin", 1)), vec![]));
        }
    }
}

#[test]
fn 组件说了算() {
    let off = [
        r#"{slot:"head",dispensable:0b}"#,
        r#"{slot:"head",allowed_entities:"minecraft:zombie"}"#,
        r#"{slot:"head",allowed_entities:["minecraft:zombie","minecraft:pig"]}"#,
        r##"{slot:"head",allowed_entities:"#minecraft:can_equip_saddle"}"##,
        // 引擎的玩家没有身体这一格（原版有 41 号，自己写组件才用得到）
        r#"{slot:"body"}"#,
    ];
    let on = [r#"{slot:"head"}"#, r#"{slot:"head",dispensable:1b}"#, r#"{slot:"head",allowed_entities:"minecraft:player"}"#, r#"{slot:"head",allowed_entities:["minecraft:pig","minecraft:player"]}"#];
    for (list, fits) in [(&off[..], false), (&on[..], true)] {
        for text in list {
            let (mut g, mut w) = arena(THERE);
            let s = with("stick", text);
            fire(&mut g, &mut w, "dispenser", s.clone());
            assert_eq!(g.inv.armor[HEAD].as_ref(), fits.then_some(&s), "{text}");
            if !fits {
                spat(&mut g, &mut w, &s, text);
            }
        }
    }
    // 去掉了组件的头盔不能穿
    let (mut g, mut w) = arena(THERE);
    let mut bare = stack("iron_helmet", 1);
    components::apply(&mut bare, &[("minecraft:equippable".to_string(), None)].into());
    assert!(components::get(&bare, "minecraft:equippable").is_none(), "前提：去掉了");
    fire(&mut g, &mut w, "dispenser", bare.clone());
    assert_eq!(worn(&g), [const { None }; 5]);
    spat(&mut g, &mut w, &bare, "去掉了组件");
}

// 数据包里的实体标签也认
#[test]
fn 数据包的实体标签() {
    let (mut g, mut w) = arena(THERE);
    let dir = std::env::temp_dir().join(format!("rmc-test-dispenser-tag-{}", std::process::id()));
    let write = |path: &str, text: &str| {
        let file = dir.join("test").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).expect("建不了目录");
        std::fs::write(file, text).expect("写不了文件");
    };
    write("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#);
    write("data/t/tags/entity_type/people.json", r#"{"values":["minecraft:player"]}"#);
    write("data/t/tags/entity_type/cattle.json", r#"{"values":["minecraft:cow"]}"#);
    let engine = sim::commands::Commands::new(Some(dir.clone()), &g.lv.hooks);
    let _ = std::fs::remove_dir_all(&dir);
    g.cmd.engine = engine;
    let s = with("stick", r##"{slot:"head",allowed_entities:"#t:cattle"}"##);
    fire(&mut g, &mut w, "dispenser", s.clone());
    spat(&mut g, &mut w, &s, "只给牛");
    let s = with("stick", r##"{slot:"head",allowed_entities:"#t:people"}"##);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert_eq!(g.inv.armor[HEAD], Some(s), "给人");
}

#[test]
fn 不在前面和旁观的不穿() {
    let s = stack("iron_helmet", 1);
    // 身子宽 0.6：中心离那一格 0.29 还碰得着，0.31 碰不着
    for (x, fits) in [(1.29, true), (1.31, false)] {
        let (mut g, mut w) = arena(DVec3::new(x, 64.0, 0.5));
        fire(&mut g, &mut w, "dispenser", s.clone());
        assert_eq!(g.inv.armor[HEAD].as_ref(), fits.then_some(&s), "站在 x = {x}");
        if !fits {
            spat(&mut g, &mut w, &s, "够不着");
        }
    }
    let (mut g, mut w) = arena(ASIDE);
    let yi = join(&mut g, THERE, GameMode::Spectator);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert_eq!(g.as_player(yi, |g| worn(g)), Some([const { None }; 5]), "旁观的");
    spat(&mut g, &mut w, &s, "旁观的");
    // 倒在地上的（`isAlive`）；身体 20 刻以后才拿走
    let (mut g, mut w) = arena(THERE);
    die(&mut g);
    let s = stack("carved_pumpkin", 1);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert!(!g.player.alive() && g.player.vitals.death_time < 20, "前提：身体还在");
    assert_eq!((g.inv.armor[HEAD].clone(), left(&mut g, &mut w)), (None, Some(s)), "死了的不戴，留在发射器里");
}

#[test]
fn 一次只给一个人() {
    let (mut g, mut w) = arena(THERE);
    let yi = join(&mut g, THERE + DVec3::X * 0.2, GameMode::Survival);
    let two = stack("carved_pumpkin", 2);
    let one = Some(stack("carved_pumpkin", 1));
    fire(&mut g, &mut w, "dispenser", two);
    let heads = |g: &mut Game| (g.inv.armor[HEAD].clone(), g.as_player(yi, |g| g.inv.armor[HEAD].clone()).unwrap());
    let first = heads(&mut g);
    assert!(first == (one.clone(), None) || first == (None, one.clone()), "只有一个人戴上：{first:?}");
    assert_eq!(left(&mut g, &mut w), one, "发射器里还剩一个");
    again(&mut g, &mut w);
    assert_eq!(heads(&mut g), (one.clone(), one), "第二次给另一个人");
    assert_eq!((left(&mut g, &mut w), ground(&g)), (None, vec![]));
}

// 两个发射器同一刻对着同一个人：后一个看到的已经是占着的格子
#[test]
fn 同一刻两个发射器() {
    for (name, thrown) in [("iron_helmet", 1), ("carved_pumpkin", 0)] {
        let (mut g, mut w) = arena(THERE);
        let s = stack(name, 1);
        let (north, south) = (FRONT - IVec3::Z, FRONT + IVec3::Z);
        edit(&mut w, &mut g.lv, |e| {
            for (p, facing) in [(north, "south"), (south, "north")] {
                e.set(p, state("dispenser", &[("facing", facing), ("triggered", "false")]));
                e.entity(p).items[0] = Some(s.clone());
            }
            let on = reg().default_of("redstone_block").unwrap();
            e.set(north - IVec3::Z, on);
            e.set(south + IVec3::Z, on);
        });
        (0..7).for_each(|_| drop(tick(&mut g, &mut w)));
        assert_eq!(g.inv.armor[HEAD], Some(s), "戴上一个");
        let kept = edit(&mut w, &mut g.lv, |e| [north, south].iter().filter(|p| e.entity(**p).items[0].is_some()).count());
        assert_eq!((ground(&g).len(), kept), (thrown, 1 - thrown), "{name}：头盔扔出来，南瓜留在里面");
    }
}

// 引擎自己的情形：发射以后、穿上以前，那一格被同一刻的别的事占了，东西不能没了
#[test]
fn 来不及穿的掉在地上() {
    let s = stack("iron_helmet", 1);
    for (who, wears) in [(PLAYER, Some(stack("golden_helmet", 1))), (PLAYER, None), (12_345, None)] {
        let (mut g, mut w) = arena(THERE);
        g.inv.armor[HEAD] = wears.clone();
        g.lv.events.push(Event::Equip { who, slot: HEAD + 2, stack: s.clone(), at: FRONT });
        tick(&mut g, &mut w);
        let fits = who == PLAYER && wears.is_none();
        assert_eq!(g.inv.armor[HEAD].as_ref(), if fits { Some(&s) } else { wears.as_ref() }, "{who} {wears:?}");
        assert_eq!(ground(&g), if fits { vec![] } else { vec![&s] }, "{who} {wears:?}");
    }
    // 刚死的人、刚死的僵尸
    let (mut g, mut w) = arena(THERE);
    let id = still(&mut g, kind("zombie"), ASIDE, false);
    set_picks(&mut g, id, true);
    die(&mut g);
    let i = g.mobs.find(id).expect("还在");
    g.mobs.hurt_from(&Sight(&w), i, 1000.0, Cause::Magic, 0, None, 0.0);
    assert!(!g.mobs.get(id).unwrap().alive(), "前提：僵尸也死了");
    g.lv.events.extend([PLAYER, id].map(|who| Event::Equip { who, slot: HEAD + 2, stack: s.clone(), at: FRONT }));
    tick(&mut g, &mut w);
    assert_eq!((g.inv.armor[HEAD].as_ref(), ground(&g).iter().filter(|d| **d == &s).count()), (None, 2));
}

// ---------------- 不扔出来的 ----------------

// 凋灵骷髅头颅也这样，引擎里没有这种物品，测不到
#[test]
fn 南瓜没人戴就留着() {
    for name in ["carved_pumpkin", "zombie_head"] {
        let (mut g, mut w) = arena(ASIDE);
        let s = stack(name, 1);
        let heard = fire(&mut g, &mut w, "dispenser", s.clone());
        if name == "zombie_head" {
            assert_eq!((times(&heard, DISPENSE), times(&heard, FAIL)), (1, 0), "{name}：{heard:?}");
            spat(&mut g, &mut w, &s, name);
        } else {
            assert_eq!((left(&mut g, &mut w), ground(&g)), (Some(s), vec![]), "{name}：留在发射器里");
            assert_eq!((times(&heard, DISPENSE), times(&heard, FAIL)), (0, 1), "{name}：{heard:?}");
        }
    }
}

#[test]
fn 投掷器不给人穿() {
    for name in ["iron_helmet", "carved_pumpkin"] {
        let (mut g, mut w) = arena(THERE);
        let s = stack(name, 1);
        fire(&mut g, &mut w, "dropper", s.clone());
        assert_eq!(worn(&g), [const { None }; 5], "{name}");
        spat(&mut g, &mut w, &s, name);
    }
}

// ---------------- 生物 ----------------

/// 说好肯不肯捡东西。
fn set_picks(g: &mut Game, id: u32, yes: bool) {
    let m = g.mobs.get_mut(id).unwrap();
    if let Some(d) = m.data_mut::<ZombieData>() {
        d.can_pick_up_loot = yes;
    } else {
        m.data_mut::<SkeletonData>().expect("是骷髅").can_pick_up_loot = yes;
    }
}

// `Mob.canDispenserEquipIntoSlot`：肯捡东西的才穿；穿上的一定掉，也不再消失
#[test]
fn 肯捡东西的生物才穿() {
    let s = Stack { damage: 7, ..stack("iron_chestplate", 1) };
    for name in ["zombie", "husk", "zombie_villager", "skeleton", "stray"] {
        for yes in [true, false] {
            let (mut g, mut w) = arena(ASIDE);
            let id = still(&mut g, kind(name), THERE, false);
            set_picks(&mut g, id, yes);
            let m = g.mobs.get(id).unwrap();
            assert!(m.item_by_slot(EquipmentSlot::Chest).is_none() && !m.has(flag::KEEP), "前提：{name} 没穿，会消失");
            let heard = fire(&mut g, &mut w, "dispenser", s.clone());
            let m = g.mobs.get(id).expect("还在");
            assert_eq!(m.item_by_slot(EquipmentSlot::Chest).as_ref(), yes.then_some(&s), "{name} {yes}");
            assert_eq!((m.has(flag::KEEP), m.drop_chances().0[EquipmentSlot::Chest as usize]), if yes { (true, 2.0) } else { (false, 0.085) }, "{name} {yes}");
            assert_eq!(times(&heard, "item.armor.equip_iron"), yes as usize, "{name} {yes}：{heard:?}");
            if !yes {
                spat(&mut g, &mut w, &s, name);
            }
        }
    }
}

#[test]
fn 生物占着的格子不换() {
    let (mut g, mut w) = arena(ASIDE);
    let id = still(&mut g, kind("zombie"), THERE, false);
    set_picks(&mut g, id, true);
    let was = Some(stack("golden_helmet", 1));
    g.mobs.get_mut(id).unwrap().set_item_slot(EquipmentSlot::Head, was.clone());
    let s = stack("iron_helmet", 1);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert_eq!(g.mobs.get(id).unwrap().item_by_slot(EquipmentSlot::Head), was);
    spat(&mut g, &mut w, &s, "占着");
    let s = stack("carved_pumpkin", 1);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert_eq!((left(&mut g, &mut w), ground(&g)), (Some(s), vec![]), "南瓜留在发射器里");
}

// `Mob.dropCustomDeathLoot`：一定掉的不管谁打死都掉，也不磨；平常的只有玩家打死才可能掉
#[test]
fn 发射器给的怎么死都原样掉() {
    let s = Stack { damage: 7, ..stack("iron_chestplate", 1) };
    let (mut g, mut w) = arena(ASIDE);
    let id = still(&mut g, kind("zombie"), THERE, false);
    set_picks(&mut g, id, true);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_item_slot(EquipmentSlot::Head, Some(stack("golden_helmet", 1)));
    m.set_drop_chance(EquipmentSlot::Head, 1.0);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert_eq!(g.mobs.get(id).unwrap().item_by_slot(EquipmentSlot::Chest).as_ref(), Some(&s), "前提：穿上了");
    let i = g.mobs.find(id).expect("还在");
    g.mobs.hurt_from(&Sight(&w), i, 1000.0, Cause::Magic, 0, None, 0.0);
    assert!(!g.mobs.get(id).unwrap().alive(), "前提：打死了，不是玩家打的");
    (0..3).for_each(|_| drop(tick(&mut g, &mut w)));
    let gear: Vec<&Stack> = ground(&g).into_iter().filter(|s| s.durability() > 0).collect();
    assert_eq!(gear, [&s], "胸甲原样掉，头盔不掉");
}

// `Pig.canUseSlot`、`canDispenserEquipIntoSlot`：鞍只给大猪，标签 `can_equip_saddle` 里没有牛
#[test]
fn 给猪装鞍() {
    let s = stack("saddle", 1);
    for (k, baby, fits) in [(Kind::Pig, false, true), (Kind::Pig, true, false), (Kind::Cow, false, false)] {
        let (mut g, mut w) = arena(ASIDE);
        let id = still(&mut g, k, THERE, baby);
        let heard = fire(&mut g, &mut w, "dispenser", s.clone());
        let m = g.mobs.get(id).expect("还在");
        assert_eq!((m.has(flag::SADDLE), m.has(flag::KEEP)), (fits, fits), "{k:?} {baby}");
        assert_eq!(times(&heard, "entity.pig.saddle"), fits as usize, "{k:?} {baby}：{heard:?}");
        if fits {
            fire(&mut g, &mut w, "dispenser", s.clone());
            spat(&mut g, &mut w, &s, "已经有鞍");
        } else {
            spat(&mut g, &mut w, &s, "装不上");
        }
    }
}

// ---------------- 盔甲架 ----------------

#[test]
fn 盔甲架也穿() {
    let (mut g, mut w) = arena(ASIDE);
    assert!(edit(&mut w, &mut g.lv, |e| e.put_stand(FRONT, 0.0)), "前提：放上了盔甲架");
    let gear = |g: &Game| g.lv.stands[0].gear.iter().flatten().map(|s| s.name()).collect::<Vec<_>>();
    assert!(gear(&g).is_empty(), "前提：是空的");
    let heard = fire(&mut g, &mut w, "dispenser", stack("iron_helmet", 1));
    assert_eq!((gear(&g), ground(&g)), (vec!["iron_helmet"], vec![]));
    assert_eq!((times(&heard, "item.armor.equip_iron"), times(&heard, DISPENSE)), (1, 1), "{heard:?}");
    // 占着的、没有胳膊拿不了的、不让它穿的，扔出来
    let (zombies, stands) = (r#"{slot:"legs",allowed_entities:"minecraft:zombie"}"#, r#"{slot:"legs",allowed_entities:"minecraft:armor_stand"}"#);
    for s in [stack("golden_helmet", 1), shield(), with("stick", zombies)] {
        fire(&mut g, &mut w, "dispenser", s.clone());
        assert_eq!(gear(&g), ["iron_helmet"], "{}", s.name());
        spat(&mut g, &mut w, &s, s.name());
    }
    fire(&mut g, &mut w, "dispenser", with("stick", stands));
    fire(&mut g, &mut w, "dispenser", stack("iron_chestplate", 1));
    assert_eq!(gear(&g), ["iron_chestplate", "iron_helmet", "stick"], "胸、头、腿");
    assert!(ground(&g).is_empty());
    // 隔着一格的够不着
    let (mut g, mut w) = arena(ASIDE);
    assert!(edit(&mut w, &mut g.lv, |e| e.put_stand(FRONT + IVec3::Z, 0.0)), "前提：放上了盔甲架");
    let s = stack("iron_helmet", 1);
    fire(&mut g, &mut w, "dispenser", s.clone());
    assert!(gear(&g).is_empty());
    spat(&mut g, &mut w, &s, "隔着一格");
}
