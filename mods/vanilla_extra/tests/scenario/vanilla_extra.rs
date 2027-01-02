//! 场景测试：vanilla-extra（openspec 变更 vanilla-extra-mobs，specs/vanilla-extra/spec.md），不读官方 jar 的。

use modapi::{Attribute, Cause, DVec3, Difficulty, EquipmentSlot, EntitySpawnReason as Why, IVec3};
use modtest::sim;
use modtest::{Game, RulesDir};
use sim::level::{Body, Event, View};
use sim::mob::Kind;
use vanilla_extra::creeper::CreeperData;
use vanilla_extra::zombie::SPAWN_REINFORCEMENTS_CHANCE;

/// 四种怪物。
const MOBS: [&str; 4] = ["creeper", "skeleton", "spider", "zombie"];

/// 装上 `vanilla_extra` 和会扔药水的测试生物（一个进程只装一次）。官方 jar 的路径也在这里给，有没有都行：读它的测试在 `vanilla_extra_jar`。
pub fn setup() {
    modjar::set_official(assets::find_jar(None));
    modtest::install_test_mods_with(&[&vanilla_extra::MOD, &crate::thrown_potions::THROWER]);
}

pub fn kind(name: &str) -> Kind {
    setup();
    Kind::named(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("按全名查得到 minecraft:{name}"))
}

/// 只装 `vanilla_extra` 的一局；规则目录随返回值一起活着。
pub fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let g = Game::new(&[&vanilla_extra::MOD], rules.path()).expect("vanilla_extra 启动成功");
    (g, rules)
}

// vanilla-extra / 开关 / 放模组文件（注册了什么；模组文件本身在 modload 的场景测试 mods_folder）
#[test]
fn registers_vanilla_names() {
    setup();
    let r = world::reg();
    for name in MOBS {
        let k = kind(name);
        assert_eq!(k.spec().name, format!("minecraft:{name}"), "存档名");
        let egg = format!("{name}_spawn_egg");
        let item = r.item(&format!("minecraft:{egg}")).unwrap_or_else(|| panic!("没有 {egg}"));
        assert_eq!(r.item(&egg), Some(item), "不写命名空间的就是原版的");
        assert_eq!(r.item_of(item).unwrap().name, egg, "原版物品在注册表里是短名");
        assert_eq!(Kind::of_spawn_egg(&egg), Some(k), "{egg} 放的是 {name}");
    }
    for name in ["bow", "arrow"] {
        let item = r.item(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("没有 {name}"));
        assert_eq!(r.item_ident(item).unwrap().as_str(), format!("minecraft:{name}"));
        assert!(r.tabs[6].iter().any(|&k| r.items[k as usize].name == name), "{name} 在战斗用品页");
    }
}

const MIDNIGHT: i64 = 18_000;
const NOON: i64 = 6_000;

/// 一局：露天的平地，定在 `clock` 这个时刻，普通难度，玩家打得着。
pub fn scene(clock: i64) -> (Game, RulesDir) {
    let (mut g, rules) = game();
    g.prey = true;
    g.lv.difficulty = Difficulty::Normal;
    g.lv.clock = clock;
    // 天多黑按 `day` 算（`Level::sky_darken`），client 每刻两个一起写
    g.lv.day = clock as f64;
    (g, rules)
}

/// 离玩家 `d` 格放一只，不经过 `finalizeSpawn`。
pub fn put(g: &mut Game, name: &str, d: f64) -> u32 {
    let at = g.player.pos + DVec3::new(d, 0.0, 0.0);
    g.mobs.spawn(kind(name), at, false, false)
}

/// 照自然生成的放一只。
pub fn finalized(g: &mut Game, name: &str, d: f64) -> u32 {
    let id = put(g, name, d);
    g.mobs.finalize_spawn(id, Why::Natural, &mut None);
    id
}

/// 走一刻，生物交出的命令也做掉；返回这一刻的爆炸：(威力, 看得见玩家几成)。
fn step(g: &mut Game) -> Vec<(f32, f32)> {
    g.mob_ticks(1);
    // 像 `Game::world_tick`：爆炸要知道玩家在哪
    g.lv.bodies = vec![Body { id: sim::mob::PLAYER, bbox: g.player.bbox(), eye: 1.62, living: true, shift: false, on_ground: g.player.on_ground, kind: None, free: 0 }];
    let cmds = g.take_cmds();
    g.apply(cmds);
    let mut out = Vec::new();
    g.lv.events.retain(|e| match e {
        Event::Explode { power, seen, .. } => {
            out.push((*power, seen[0]));
            false
        }
        _ => true,
    });
    out
}

// monsters / 晒太阳 / 正午露天
#[test]
fn burns_at_noon() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = put(&mut g, "zombie", 5.0);
    let mut burned = false;
    for _ in 0..600 {
        g.mob_ticks(1);
        burned |= g.mobs.get(id).is_none_or(|m| m.on_fire());
    }
    assert!(burned);
}

// monsters / 晒太阳 / 在屋檐下
#[test]
fn shade_keeps_it_safe() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    // 四面有墙的小屋：走不出去；屋顶挡着天
    let c = IVec3::new(6, 64, 0);
    for x in -2..=2i32 {
        for z in -2..=2i32 {
            g.world.set(c + IVec3::new(x, 3, z), world::STONE);
            for y in 0..3 {
                g.world.set_light(c + IVec3::new(x, y, z), [7, 0]);
                if x.abs() == 2 || z.abs() == 2 {
                    g.world.set(c + IVec3::new(x, y, z), world::STONE);
                }
            }
        }
    }
    let id = g.mobs.spawn(kind("zombie"), DVec3::new(6.5, 64.0, 0.5), false, false);
    for _ in 0..600 {
        g.mob_ticks(1);
        assert!(!g.mobs.get(id).unwrap().on_fire());
    }
}

// vanilla-extra / 盔甲 / 玩家穿一套
#[test]
fn armor_numbers() {
    setup();
    let r = world::reg();
    // 整套护甲、整套韧性、胸甲耐久（ArmorMaterials、ArmorType）
    for (name, defense, toughness, durability) in
        [("leather", 7.0, 0.0, 80), ("copper", 10.0, 0.0, 176), ("golden", 11.0, 0.0, 112), ("chainmail", 12.0, 0.0, 240), ("iron", 15.0, 0.0, 240), ("diamond", 20.0, 8.0, 528)]
    {
        let set = ["boots", "leggings", "chestplate", "helmet"].map(|p| r.item_of(r.item(&format!("{name}_{p}")).unwrap_or_else(|| panic!("没有 {name}_{p}"))).unwrap());
        let armor = set.map(|i| i.armor.expect("是护甲"));
        assert_eq!(armor.map(|a| a.slot), [0, 1, 2, 3]);
        assert_eq!((armor.iter().map(|a| a.defense).sum::<f32>(), armor.iter().map(|a| a.toughness).sum::<f32>(), set[2].durability), (defense, toughness, durability), "{name}");
    }
}

// vanilla-extra / 盔甲 / 难度越高穿得越多
#[test]
fn harder_means_more_armor() {
    let dressed = |difficulty: Difficulty, clock: i64, local: u64| {
        let (mut g, _rules) = game();
        g.lv.difficulty = difficulty;
        g.lv.clock = clock;
        g.mob_ticks(1);
        g.mobs.inhabited.insert((0, 0), local);
        let mut n = 0;
        for _ in 0..2000 {
            let id = finalized(&mut g, "zombie", 5.0);
            n += [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet].iter().any(|&s| g.mobs.get(id).unwrap().item_by_slot(s).is_some()) as u32;
            g.mobs.list.clear();
        }
        n
    };
    let hard = dressed(Difficulty::Hard, 64 * 24_000, 3_600_000);
    assert!((240..=360).contains(&hard), "15%：{hard}");
    assert_eq!(dressed(Difficulty::Easy, 0, 0), 0);
}

// vanilla-extra / 僵尸 / 追着打玩家
#[test]
fn zombie_chases_and_hits() {
    let (mut g, _rules) = scene(MIDNIGHT);
    put(&mut g, "zombie", 10.0);
    g.mob_ticks(200);
    assert!(!g.struck.is_empty());
    assert!(g.struck.iter().all(|h| h.0 == kind("zombie") && h.1 == 3.0), "{:?}", g.struck);
}

// commands-entities / 没有 AI 的生物 / NoAI 的生物不动（怪物不追、不打）
#[test]
fn zombie_without_ai_does_nothing() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "zombie", 1.0);
    g.mobs.get_mut(id).unwrap().set(sim::mob::flag::NO_AI, true);
    let at = g.mobs.get(id).unwrap().pos;
    g.mob_ticks(200);
    assert!(g.struck.is_empty(), "{:?}", g.struck);
    let m = g.mobs.get(id).unwrap();
    assert_eq!((m.pos, m.target), (at, 0));
    // 去掉以后照样打人
    g.mobs.get_mut(id).unwrap().set(sim::mob::flag::NO_AI, false);
    g.mob_ticks(200);
    assert!(!g.struck.is_empty());
}

// vanilla-extra / 僵尸 / 小僵尸
#[test]
fn some_zombies_are_babies() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let mut speeds = [Vec::new(), Vec::new()];
    for _ in 0..2000 {
        let id = finalized(&mut g, "zombie", 5.0);
        let m = g.mobs.get(id).unwrap();
        speeds[m.baby() as usize].push(m.attribute_value(Attribute::MovementSpeed));
        g.mobs.list.clear();
    }
    assert!((60..=140).contains(&speeds[1].len()), "5%：{}", speeds[1].len());
    assert!({
        let adult = kind("zombie").spec().speed as f64;
        adult as f32 == 0.23 && speeds[0].iter().all(|&s| s == adult) && speeds[1].iter().all(|&s| (s - adult * 1.5).abs() < 1e-9)
    });
}

// vanilla-extra / 僵尸：着火时空手打人会点着对方；困难难度下挨打叫增援
#[test]
fn burning_zombie_ignites_and_calls_for_help() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.lv.difficulty = Difficulty::Hard;
    let id = put(&mut g, "zombie", 1.5);
    let mut lit = false;
    for _ in 0..600 {
        let m = g.mobs.get_mut(id).unwrap();
        (m.fire, m.health) = (100, 20.0);
        // 打伤了才着：`mob_ticks` 不走玩家的刻，无敌时间在这里减，不然只有第一下算；血补满，免得没几下就死了
        let v = &mut g.player.vitals;
        (v.health, v.cooldown) = (20.0, (v.cooldown - 1).max(0));
        g.mob_ticks(1);
        lit |= g.player.vitals.fire > 0;
    }
    assert!(lit, "困难难度每下 67% 以上");

    // 地面全黑，叫得来
    let (mut g, _rules) = scene(MIDNIGHT);
    g.lv.difficulty = Difficulty::Hard;
    g.player.pos.x = -60.0;
    for x in -48..64 {
        for z in -48..48 {
            g.world.set_light(IVec3::new(x, 64, z), [0, 0]);
        }
    }
    g.mob_ticks(1);
    let id = g.mobs.spawn(kind("zombie"), DVec3::new(0.5, 64.0, 0.5), false, false);
    g.mobs.get_mut(id).unwrap().set_attribute_base(SPAWN_REINFORCEMENTS_CHANCE, Some(1.0));
    // 增援的高度也要离开 7 格以上：在 +7..+40 里只有恰好在地面的才站得住，所以上下偏 0 的那三分之一才有机会
    for _ in 0..5 {
        let m = g.mobs.get_mut(id).unwrap();
        (m.health, m.invul) = (20.0, 0);
        m.target = sim::mob::PLAYER;
        let i = g.mobs.find(id).unwrap();
        g.mobs.shoot(&g.world, i, 1.0, DVec3::ZERO);
    }
    assert!(g.mobs.list.len() > 1, "来了 {} 只", g.mobs.list.len() - 1);
    assert!(g.mobs.list.iter().filter(|m| m.id != id).all(|m| m.target == sim::mob::PLAYER));
}

// vanilla-extra / 骷髅 / 射玩家
#[test]
fn skeleton_shoots() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = finalized(&mut g, "skeleton", 10.0);
    assert_eq!(g.mobs.get(id).unwrap().item_by_slot(EquipmentSlot::MainHand).map(|s| s.name()), Some("bow"));
    let mut arrows = 0;
    for _ in 0..400 {
        g.mob_ticks(1);
        arrows = arrows.max(g.mobs.shots.iter().filter(|s| s.arrow.is_some()).count());
    }
    assert!(arrows > 0);
    assert!(g.shot.iter().any(|s| s.0 == Cause::Arrow(kind("skeleton"))), "{:?}", g.shot);
}

// vanilla-extra / 骷髅：手里没有弓时近战
#[test]
fn skeleton_without_bow_fights() {
    let (mut g, _rules) = scene(MIDNIGHT);
    put(&mut g, "skeleton", 6.0);
    g.mob_ticks(200);
    assert!(!g.struck.is_empty() && g.shot.is_empty());
}

// vanilla-extra / 苦力怕 / 靠近就炸
#[test]
fn creeper_explodes() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "creeper", 5.0);
    let booms: Vec<_> = (0..200).flat_map(|_| step(&mut g)).collect();
    assert_eq!(booms.len(), 1, "{booms:?}");
    assert!(booms[0].0 == 3.0 && booms[0].1 > 0.0, "玩家看得见爆炸：{booms:?}");
    assert!(g.mobs.get(id).is_none());
    let hole = (-8..8).flat_map(|x| (-8..8).map(move |z| IVec3::new(x, 63, z))).filter(|&p| View::block(&g.world, p) == world::AIR).count();
    assert!(hole > 0, "地上有坑");
}

// vanilla-extra / 苦力怕 / 走开就停
#[test]
fn creeper_calms_down() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "creeper", 2.0);
    let swell = |g: &Game| g.mobs.get(id).expect("没有炸").data::<CreeperData>().unwrap().swell;
    for _ in 0..100 {
        if swell(&g) == 15 {
            break;
        }
        assert!(step(&mut g).is_empty());
    }
    assert_eq!(swell(&g), 15);
    g.player.pos.x -= 10.0;
    for _ in 0..40 {
        assert!(step(&mut g).is_empty());
    }
    assert_eq!(swell(&g), 0);
}

// vanilla-extra / 苦力怕 / 规则关着不破坏方块
#[test]
fn creeper_respects_mob_griefing() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.lv.game_rules.set(sim::gamerules::Rule::MOB_GRIEFING, 0);
    put(&mut g, "creeper", 5.0);
    let booms: Vec<_> = (0..200).flat_map(|_| step(&mut g)).collect();
    assert!(booms.len() == 1 && booms[0].1 > 0.0, "{booms:?}");
    for x in -10..10 {
        for z in -10..10 {
            assert_eq!(View::block(&g.world, IVec3::new(x, 63, z)), world::STONE);
        }
    }
}

// vanilla-extra / 苦力怕 / 躲猫
#[test]
fn creeper_avoids_cats() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let id = put(&mut g, "creeper", 8.0);
    let cat = g.mobs.spawn(Kind::Cat, g.player.pos + DVec3::new(12.0, 0.0, 0.0), false, false);
    let mut far: f64 = 0.0;
    for _ in 0..100 {
        g.mob_ticks(1);
        far = far.max(g.mobs.get(id).unwrap().pos.distance(g.mobs.get(cat).unwrap().pos));
    }
    assert!(far > 6.0, "{far}");
}

// vanilla-extra / 苦力怕：打火石点得着，被雷劈过威力加倍
#[test]
fn creeper_ignites_and_powers_up() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let id = put(&mut g, "creeper", 5.0);
    let i = g.mobs.find(id).unwrap();
    g.mobs.thunder_hit(i);
    let env = g.env();
    let used = g.mobs.interact(i, Some("flint_and_steel"), &env, &|p| View::block(&g.world, p));
    assert!(matches!(used, modapi::Used::Wear));
    let booms: Vec<_> = (0..40).flat_map(|_| step(&mut g)).collect();
    assert_eq!(booms.iter().map(|b| b.0).collect::<Vec<_>>(), [6.0]);
}

// vanilla-extra / 蜘蛛 / 夜里打人，白天不打
#[test]
fn spider_fights_only_in_the_dark() {
    let hits = |clock| {
        let (mut g, _rules) = scene(clock);
        put(&mut g, "spider", 8.0);
        g.mob_ticks(300);
        g.struck.len()
    };
    assert!(hits(MIDNIGHT) > 0);
    assert_eq!(hits(NOON), 0);
}

// vanilla-extra / 蜘蛛 / 爬墙
#[test]
fn spider_climbs_walls() {
    let (mut g, _rules) = scene(MIDNIGHT);
    for z in -40..=40 {
        for y in 64..68 {
            g.world.set(IVec3::new(4, y, z), world::STONE);
        }
    }
    let id = put(&mut g, "spider", 8.0);
    // 墙挡着看不见玩家：先让它有目标
    g.mobs.get_mut(id).unwrap().target = sim::mob::PLAYER;
    let mut top: f64 = 0.0;
    for _ in 0..600 {
        g.mob_ticks(1);
        top = top.max(g.mobs.get(id).unwrap().pos.y);
    }
    assert!(top >= 68.0, "{top}");
}

// vanilla-extra / 蜘蛛：不怕毒；僵尸是亡灵，也不怕（标签 `ignores_poison_and_regen`，`LivingEntity.canBeAffected`）
#[test]
fn spider_ignores_poison() {
    let (mut g, _rules) = scene(MIDNIGHT);
    for (k, n) in [(kind("spider"), 0), (kind("zombie"), 0), (sim::mob::Kind::Cow, 1)] {
        let at = g.player.pos + DVec3::X * 5.0;
        let id = g.mobs.spawn(k, at, false, false);
        g.apply(vec![modapi::Cmd::AddMobEffect { mob: id, effect: modapi::MobEffectInstance::new(modapi::Effect::Poison, 100, 0) }]);
        g.mob_ticks(1);
        assert_eq!(g.mobs.get(id).unwrap().effects.len(), n, "{}", k.spec().name);
    }
}

// monsters / 手里的东西 / 穿着的算护甲
#[test]
fn gear_changes_attributes() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "zombie", 5.0);
    let get = |g: &Game| [Attribute::Armor, Attribute::AttackDamage].map(|a| g.mobs.get(id).unwrap().attribute_value(a));
    assert_eq!(get(&g), [2.0, 3.0]);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_item_slot(EquipmentSlot::MainHand, Some(modtest::stack("iron_sword", 1)));
    m.set_item_slot(EquipmentSlot::Chest, Some(modtest::stack("chainmail_chestplate", 1)));
    assert_eq!(get(&g), [7.0, 8.0]);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_item_slot(EquipmentSlot::MainHand, None);
    m.set_item_slot(EquipmentSlot::Chest, None);
    assert_eq!(get(&g), [2.0, 3.0]);
}
// monsters / 手里的东西 / 客户端看得见
#[test]
fn gear_reaches_the_client() {
    use sim::mob::Mob;
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "zombie", 5.0);
    let m = g.mobs.get_mut(id).unwrap();
    let gear = ["iron_sword", "minecraft:bow", "minecraft:iron_boots", "minecraft:golden_leggings", "minecraft:diamond_chestplate", "minecraft:leather_helmet"];
    for (slot, name) in EquipmentSlot::ALL.into_iter().zip(gear) {
        m.set_item_slot(slot, Some(sim::item::Stack::named(name, 1).unwrap_or_else(|| panic!("没有 {name}"))));
    }
    let items = |m: &Mob| EquipmentSlot::ALL.map(|s| m.item_by_slot(s).map(|s| s.id));
    let mut seen = Mob::replica(id, m.kind, m.pos, 0.0, 0.0, 0.0);
    seen.show(&m.shown(false));
    assert!(items(m).iter().all(Option::is_some), "前提：六格都有东西");
    assert_eq!(items(&seen), items(m));
    m.set_item_slot(EquipmentSlot::Head, None);
    seen.show(&m.shown(false));
    assert_eq!(items(&seen), items(m), "脱掉的也没有了");
}

// vanilla-extra / 存档 / 用命令摆出来
#[test]
fn commands_set_own_fields() {
    setup();
    let mut g = modtest::commandhost::CommandGame::new();
    g.ok("summon minecraft:creeper 3 64 3 {powered:1b,ExplosionRadius:5b}");
    g.ok("summon minecraft:zombie 5 64 5 {IsBaby:1b}");
    g.ok("summon minecraft:zombie 7 64 7");
    let boom = |g: &modtest::commandhost::CommandGame| g.host.game.mobs.list.iter().find_map(|m| m.data::<CreeperData>().map(|d| (d.powered, d.explosion_radius, d.max_swell))).expect("有苦力怕");
    assert_eq!(boom(&g), (true, 5, 30), "没写的是默认值");
    g.ok("data merge entity @e[type=minecraft:creeper,limit=1] {powered:0b}");
    assert_eq!(boom(&g), (false, 5, 30), "别的留着");
    let zombies: Vec<_> = g.host.game.mobs.list.iter().filter(|m| m.kind == kind("zombie")).map(|m| (m.baby(), m.attribute_value(Attribute::MovementSpeed))).collect();
    assert_eq!((zombies[0].0, zombies[1].0), (true, false));
    assert!((zombies[0].1 - zombies[1].1 * 1.5).abs() < 1e-9, "{zombies:?}");
}
