//! 场景测试：药水（openspec 变更 vanilla-extra-potions，specs/vanilla-extra-potions/spec.md），加上 specs/potion-contents/spec.md
//! 里要用 `minecraft:` 的药水、药水标签和僵尸的那几条。喝、装水、倒水、浇土走 `game::Game` 收动作、走刻的那条路。
//!
//! 「存了再读」「联机」和创造模式物品栏的界面在 `crates/client/src/scenario_vanilla_extra.rs`；「画出来的颜色」看截图，
//! 这里只看登记的颜色。
//!
//! 期望值抄自 26.3 `Potions.java`、`MobEffects.java`、`PotionContents.java`、`PotionTagsProvider.java`。

use crate::vanilla_extra::{game, kind, put, scene, setup};
use game::access::EditWorld;
use game::{Action, Game, NoHost, PlayerAct};
use glam::{DVec3, IVec3};
use modapi::client::item_model::ItemModels;
use modapi::{Effect, MobEffectCategory, MobEffectInstance, Potion, PotionContents, alchemy, is_water_bottle, water_bottle};
use modtest::commandhost::{CommandGame, error_args};
use modtest::sim;
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::hooks::Cmd;
use sim::item::{Name, Stack};
use sim::item_use::{GRAY, HoverArg, HoverString, hover_text};
use sim::player::GameMode;
use std::collections::{BTreeSet, HashMap};
use world::{AIR, BlockId, STONE, reg};

/// `Potions.java` 的一行：id、名字、效果（`MobEffects` 里的名字、刻数、等级）。
type Row = (&'static str, &'static str, &'static [(&'static str, i32, u8)]);

/// 照 `Potions.java` 逐行抄，次序也一样。
pub(crate) const POTIONS: [Row; 46] = [
    ("water", "water", &[]),
    ("mundane", "mundane", &[]),
    ("thick", "thick", &[]),
    ("awkward", "awkward", &[]),
    ("night_vision", "night_vision", &[("night_vision", 3600, 0)]),
    ("long_night_vision", "night_vision", &[("night_vision", 9600, 0)]),
    ("invisibility", "invisibility", &[("invisibility", 3600, 0)]),
    ("long_invisibility", "invisibility", &[("invisibility", 9600, 0)]),
    ("leaping", "leaping", &[("jump_boost", 3600, 0)]),
    ("long_leaping", "leaping", &[("jump_boost", 9600, 0)]),
    ("strong_leaping", "leaping", &[("jump_boost", 1800, 1)]),
    ("fire_resistance", "fire_resistance", &[("fire_resistance", 3600, 0)]),
    ("long_fire_resistance", "fire_resistance", &[("fire_resistance", 9600, 0)]),
    ("swiftness", "swiftness", &[("speed", 3600, 0)]),
    ("long_swiftness", "swiftness", &[("speed", 9600, 0)]),
    ("strong_swiftness", "swiftness", &[("speed", 1800, 1)]),
    ("slowness", "slowness", &[("slowness", 1800, 0)]),
    ("long_slowness", "slowness", &[("slowness", 4800, 0)]),
    ("strong_slowness", "slowness", &[("slowness", 400, 3)]),
    ("turtle_master", "turtle_master", &[("slowness", 400, 3), ("resistance", 400, 2)]),
    ("long_turtle_master", "turtle_master", &[("slowness", 800, 3), ("resistance", 800, 2)]),
    ("strong_turtle_master", "turtle_master", &[("slowness", 400, 5), ("resistance", 400, 3)]),
    ("water_breathing", "water_breathing", &[("water_breathing", 3600, 0)]),
    ("long_water_breathing", "water_breathing", &[("water_breathing", 9600, 0)]),
    ("healing", "healing", &[("instant_health", 1, 0)]),
    ("strong_healing", "healing", &[("instant_health", 1, 1)]),
    ("harming", "harming", &[("instant_damage", 1, 0)]),
    ("strong_harming", "harming", &[("instant_damage", 1, 1)]),
    ("poison", "poison", &[("poison", 900, 0)]),
    ("long_poison", "poison", &[("poison", 1800, 0)]),
    ("strong_poison", "poison", &[("poison", 432, 1)]),
    ("regeneration", "regeneration", &[("regeneration", 900, 0)]),
    ("long_regeneration", "regeneration", &[("regeneration", 1800, 0)]),
    ("strong_regeneration", "regeneration", &[("regeneration", 450, 1)]),
    ("strength", "strength", &[("strength", 3600, 0)]),
    ("long_strength", "strength", &[("strength", 9600, 0)]),
    ("strong_strength", "strength", &[("strength", 1800, 1)]),
    ("weakness", "weakness", &[("weakness", 1800, 0)]),
    ("long_weakness", "weakness", &[("weakness", 4800, 0)]),
    ("luck", "luck", &[("luck", 6000, 0)]),
    ("slow_falling", "slow_falling", &[("slow_falling", 1800, 0)]),
    ("long_slow_falling", "slow_falling", &[("slow_falling", 4800, 0)]),
    ("wind_charged", "wind_charged", &[("wind_charged", 3600, 0)]),
    ("weaving", "weaving", &[("weaving", 3600, 0)]),
    ("oozing", "oozing", &[("oozing", 3600, 0)]),
    ("infested", "infested", &[("infested", 3600, 0)]),
];

/// `PotionTagsProvider` 的 `tradeable`。
const TRADEABLE: [&str; 41] = [
    "wind_charged",
    "oozing",
    "infested",
    "weaving",
    "night_vision",
    "long_night_vision",
    "invisibility",
    "long_invisibility",
    "fire_resistance",
    "long_fire_resistance",
    "leaping",
    "long_leaping",
    "strong_leaping",
    "slowness",
    "long_slowness",
    "strong_slowness",
    "turtle_master",
    "long_turtle_master",
    "strong_turtle_master",
    "swiftness",
    "long_swiftness",
    "strong_swiftness",
    "water_breathing",
    "long_water_breathing",
    "healing",
    "strong_healing",
    "harming",
    "strong_harming",
    "poison",
    "long_poison",
    "strong_poison",
    "regeneration",
    "long_regeneration",
    "strong_regeneration",
    "strength",
    "long_strength",
    "strong_strength",
    "weakness",
    "long_weakness",
    "slow_falling",
    "long_slow_falling",
];

/// 四种物品和最多叠几个。
const ITEMS: [(&str, u8); 4] = [("potion", 1), ("splash_potion", 1), ("lingering_potion", 1), ("tipped_arrow", 64)];

// ---------------- 辅助 ----------------

/// `minecraft:` 下的效果，引擎自带的和模组登记的都找。
pub(crate) fn effect(name: &str) -> Effect {
    setup();
    Effect::parse(name).or_else(|| Effect::parse(&format!("minecraft:{name}"))).unwrap_or_else(|| panic!("找不到效果 {name}"))
}

pub(crate) fn inst(name: &str, ticks: i32, amp: u8) -> MobEffectInstance {
    MobEffectInstance::new(effect(name), ticks, amp)
}

pub(crate) fn potion(name: &str) -> Potion {
    setup();
    Potion::parse(&format!("minecraft:{name}")).unwrap_or_else(|| panic!("找不到药水 {name}"))
}

/// 先装好模组再查物品：哪个测试先跑不一定，`modtest::stack` 自己装的那份没有这个模组，会定住整个进程的注册表。
pub(crate) fn stack(name: &str, n: u8) -> Stack {
    setup();
    modtest::stack(name, n)
}

pub(crate) fn item(name: &str) -> BlockId {
    setup();
    reg().item(name).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 装着这种药水的一个物品。
pub(crate) fn filled(item_name: &str, potion_name: &str) -> Stack {
    potion(potion_name).stack(item(item_name), 1)
}

fn contents(s: &Stack) -> &PotionContents {
    PotionContents::of(s).unwrap_or_else(|| panic!("{} 应有药水内容", s.name()))
}

/// 这一叠装的药水的 id。
fn holds(s: &Stack) -> Option<&'static str> {
    contents(s).potion.map(|p| p.get().id.as_str())
}

/// y < 64 是石头。
#[derive(Default)]
pub(crate) struct Flat(pub(crate) HashMap<[i32; 3], BlockId>);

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

/// 站在平地上、朝南平视，主手（第 0 格）拿着 `held`。不饿，不自然回血。
pub(crate) fn holding(mode: GameMode, held: Stack) -> (Game, Flat) {
    setup();
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), mode);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    (g.player.x_rot, g.player.y_rot) = (0.0, 0.0);
    g.inv = Default::default();
    g.inv.items[0] = Some(held);
    g.set_me(Me::new("甲", 1));
    g.lv.game_rules.set(Rule::SPAWN_MOBS, 0);
    g.lv.game_rules.set(Rule::NATURAL_HEALTH_REGENERATION, 0);
    assert_eq!(g.player.vitals.food, 20, "前提：不饿");
    (g, Flat::default())
}

fn ticks(g: &mut Game, w: &mut Flat, n: u32) {
    for _ in 0..n {
        g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
    }
}

fn release(g: &mut Game, w: &mut Flat) {
    g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, w);
}

/// 对空按住右键喝完：第 31 刻还没喝完，32 刻以后喝完了（多走一刻，等交出的命令做掉）。
fn drink(g: &mut Game, w: &mut Flat) {
    let before = g.inv.items[0].clone();
    g.act(Action::UseItem, w);
    ticks(g, w, 31);
    assert_eq!(g.inv.items[0], before, "还差一刻，没喝完");
    assert!(g.player.vitals.effects.is_empty(), "还没喝完就有效果了：{:?}", g.player.vitals.effects);
    ticks(g, w, 2);
}

pub(crate) fn hand(g: &Game) -> Stack {
    g.inv.items[0].clone().expect("手上应有东西")
}

/// 手上正好是一个玻璃瓶。
fn assert_empty_bottle(g: &Game) {
    let s = hand(g);
    assert_eq!((s.name(), s.count), ("glass_bottle", 1));
}

/// 身上的这个效果：(剩几刻, 等级)。
pub(crate) fn on_me(g: &Game, name: &str) -> Option<(i32, u8)> {
    let e = effect(name);
    g.player.vitals.effects.iter().find(|x| x.0 == e).map(|x| (x.1, x.2))
}

/// 身上有这个效果：等级一样，剩的刻数比给的最多少 3 刻。
pub(crate) fn assert_on_me(g: &Game, name: &str, ticks: i32, amp: u8) {
    let got = on_me(g, name).unwrap_or_else(|| panic!("身上应有 {name}：{:?}", g.player.vitals.effects));
    assert_eq!(got.1, amp, "{name} 的等级");
    assert!((ticks - 3..=ticks).contains(&got.0), "{name} 应剩 {ticks} 刻左右，是 {}", got.0);
}

/// 眼睛看着 `at`，照客户端那样右键：指着方块就点方块，没指着就用手里的。返回点中的方块。
fn right_click(g: &mut Game, w: &mut Flat, at: DVec3) -> Option<IVec3> {
    let d = at - (g.player.pos + DVec3::Y * f64::from(g.player.eye_height));
    g.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    g.player.x_rot = (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32;
    let hit = game::interact::pick(w, &g.player, 1.0, None);
    g.act(hit.map_or(Action::UseItem, |hit| Action::UseItemOn { hit }), w);
    hit.map(|h| h.pos)
}

/// 面前两格的地方。
const FRONT: IVec3 = IVec3::new(0, 64, 2);

fn front(w: &Flat) -> BlockId {
    w.block(FRONT.x, FRONT.y, FRONT.z)
}

fn set_front(w: &mut Flat, id: BlockId) {
    w.0.insert(FRONT.to_array(), id);
}

pub(crate) fn state(name: &str) -> BlockId {
    setup();
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 水位是 `level` 的炼药锅，0 是空的。
fn cauldron(level: u8) -> BlockId {
    match level {
        0 => state("cauldron"),
        n => reg().with(state("water_cauldron"), "level", &n.to_string()),
    }
}

/// 点一下面前的炼药锅。
fn click_cauldron(g: &mut Game, w: &mut Flat) {
    let hit = right_click(g, w, FRONT.as_dvec3() + DVec3::new(0.5, 0.6, 0.5));
    assert_eq!(hit, Some(FRONT), "前提：指着炼药锅");
}

/// 点面前那格朝 `normal` 的一面。
fn click_face(g: &mut Game, w: &mut Flat, normal: IVec3) {
    let point = FRONT.as_dvec3() + 0.5 + normal.as_dvec3() * 0.5;
    g.act(Action::UseItemOn { hit: BlockHit { pos: FRONT, normal, point, inside: false } }, w);
}

fn front_name(w: &Flat) -> &'static str {
    reg().block(front(w)).name
}

/// 提示文字，不翻译：要翻译的写成 `键(参数, 参数)`，不管用哪种写法登记。
fn hover(s: &Stack) -> Vec<(String, u32)> {
    fn call(key: &str, args: Vec<String>) -> String {
        if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
    }
    fn arg(a: &HoverArg) -> String {
        match a {
            HoverArg::Key { before, key, after } => format!("{before}{key}{after}"),
            HoverArg::Nested(key, a) => call(key, vec![a.clone()]),
            HoverArg::With(key, l) => call(key, l.iter().map(arg).collect()),
            HoverArg::Joined(l) => l.iter().map(arg).collect(),
        }
    }
    let line = |t: &HoverString| match t {
        HoverString::Translatable(key, args) => call(key, args.clone()),
        HoverString::Literal(t) => t.clone(),
        HoverString::With(key, args) => call(key, args.iter().map(arg).collect()),
    };
    hover_text(s, false).iter().map(|l| (line(&l.text), l.color)).collect()
}

/// `ChatFormatting` 的颜色。
const BLUE: u32 = 0xFF55_55FF;
const RED: u32 = 0xFFFF_5555;
const DARK_PURPLE: u32 = 0xFFAA_00AA;

/// 比提示文字；空行的颜色看不见，不比。
#[track_caller]
fn assert_hover(s: &Stack, want: &[(&str, u32)]) {
    let got = hover(s);
    assert_eq!(got.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), want.iter().map(|l| l.0).collect::<Vec<_>>());
    for (g, w) in got.iter().zip(want).filter(|(_, w)| !w.0.is_empty()) {
        assert_eq!(g.1, w.1, "“{}”的颜色是 {:08X}", w.0, g.1);
    }
}

/// `/give @s <item>`，得到手里那一叠。
pub(crate) fn give(what: &str) -> Stack {
    setup();
    let mut g = CommandGame::new();
    g.ok(&format!("give @s {what}"));
    g.host.items[0].clone().unwrap_or_else(|| panic!("{what}：手里应有东西"))
}

// ---------------- 药水和物品 ----------------

// vanilla-extra-potions / 药水和物品 / 46 种药水
#[test]
fn forty_six_potions() {
    let (g, _rules) = game();
    let ids = |l: Vec<&str>| l.into_iter().map(str::to_string).collect::<Vec<_>>();
    let want: Vec<String> = POTIONS.iter().map(|p| format!("minecraft:{}", p.0)).collect();
    // 这个模组登记的，和装好以后查得到的，都正好是这 46 种，次序也一样
    assert_eq!(ids(alchemy::registered(&g.lv.hooks).iter().map(|p| p.id.as_str()).collect()), want);
    assert_eq!(ids(alchemy::all().map(|p| p.get().id.as_str()).collect()), want);
    for (id, name, effects) in POTIONS {
        let p = potion(id).get();
        assert_eq!(p.name, name, "{id} 的名字");
        assert_eq!(p.effects, effects.iter().map(|&(e, t, a)| inst(e, t, a)).collect::<Vec<_>>(), "{id} 的效果");
    }
}

// vanilla-extra-potions / 药水和物品（需求正文：四种物品，各最多叠几个；没装时查不到）
#[test]
fn four_items() {
    setup();
    let bare = world::blocks::Builder::vanilla();
    for (name, most) in ITEMS {
        let id = item(name);
        assert_eq!(reg().item(&format!("minecraft:{name}")), Some(id), "{name} 在 minecraft 名下");
        assert_eq!(sim::item::max_stack(id), most, "{name} 最多叠几个");
        assert_eq!(bare.registry().item(name), None, "没装模组时没有 {name}");
    }
    assert!(alchemy::registered(&sim::hooks::Hooks::shared_empty()).is_empty(), "没装模组时没有药水");
}

// vanilla-extra-potions / 酿造材料 / 材料拿得到（合成的在 vanilla_extra_jar，配方在官方 jar 里）
#[test]
fn ingredients() {
    setup();
    // 次序照 CreativeModeTabs；末影珍珠、河豚、岩浆膏是早就有的，烈焰棒、旋风棒、龙息、发酵蛛眼、烈焰粉、恶魂之泪、海龟壳、
    // 幻翼膜是 vanilla-extra-brewing 加的
    #[rustfmt::skip]
    let names = [
        "turtle_scute", "blaze_rod", "breeze_rod", "ender_pearl", "nether_wart", "glowstone_dust", "dragon_breath", "fermented_spider_eye", "blaze_powder",
        "rabbit_foot", "glistering_melon_slice", "pufferfish", "magma_cream", "ghast_tear", "turtle_helmet", "phantom_membrane",
    ];
    // 原材料是第 8 页
    let page: Vec<&str> = reg().tabs[8].iter().map(|&k| reg().items[k as usize].name).collect();
    assert_eq!(page.iter().copied().filter(|n| names.contains(n)).collect::<Vec<_>>(), names, "各一样，次序照原版");
    for name in names {
        let max = match name {
            "ender_pearl" => 16,
            "turtle_helmet" => 1,
            _ => 64,
        };
        assert_eq!(sim::item::max_stack(item(name)), max, "{name}");
    }
}

// vanilla-extra-potions / 药水和物品 / 创造模式物品栏（界面上的在 client 的 scenario_vanilla_extra）
#[test]
fn creative_pages() {
    setup();
    // 食物与饮品是第 7 页，战斗用品是第 6 页
    for (tab, names) in [(7, &["potion", "splash_potion", "lingering_potion"][..]), (6, &["tipped_arrow"])] {
        let page: Vec<BlockId> = reg().tabs[tab].iter().map(|&k| reg().items[k as usize].id).collect();
        let ours: Vec<&str> = page.iter().map(|&id| sim::item::name(id)).filter(|n| ITEMS.iter().any(|i| i.0 == *n)).collect();
        assert_eq!(ours, names, "第 {tab} 页");
        for name in names {
            let id = item(name);
            let shown = sim::item_behavior::of(id).and_then(|b| b.creative_stacks(id)).unwrap_or_else(|| panic!("{name} 应说明摆哪几样"));
            assert!(shown.iter().all(|s| s.id == id && s.count == 1), "{name} 摆的都是它自己，各一个");
            let got: Vec<_> = shown.iter().map(|s| holds(s).expect("装着药水")).collect();
            assert_eq!(got, POTIONS.map(|p| format!("minecraft:{}", p.0)), "{name} 的 46 样和次序");
        }
    }
}

// ---------------- 底层缺的效果 ----------------

// vanilla-extra-potions / 底层缺的效果 / 类别和颜色
#[test]
fn categories_and_colours() {
    use MobEffectCategory::{Beneficial, Harmful};
    setup();
    let table = [
        ("instant_health", Beneficial, 16262179),
        ("instant_damage", Harmful, 11101546),
        ("wind_charged", Harmful, 12438015),
        ("weaving", Harmful, 7891290),
        ("oozing", Harmful, 10092451),
        ("infested", Harmful, 9214860),
    ];
    for (name, category, color) in table {
        let Some(Effect::Mod(n)) = Effect::parse(&format!("minecraft:{name}")) else { panic!("minecraft:{name} 应是模组登记的") };
        let t = sim::effect::get(n).expect("登记过");
        assert_eq!((t.id.as_str(), t.props.category, t.props.color), (format!("minecraft:{name}").as_str(), category, color));
    }
}

// vanilla-extra-potions / 底层缺的效果 / 瞬间伤害
#[test]
fn instant_damage_two() {
    let (mut g, _rules) = game();
    assert_eq!(g.player.vitals.health, 20.0, "前提：满血");
    g.apply(vec![Cmd::InstantEffect { effect: effect("instant_damage"), amplifier: 1, scale: 1.0 }]);
    assert_eq!(g.player.vitals.health, 8.0);
}

// potion-contents / 瞬时效果 / 当场作用、不留在身上（`minecraft:` 的那种）
#[test]
fn instant_health_on_a_player() {
    let (mut g, _rules) = game();
    g.player.vitals.health = 10.0;
    g.apply(vec![Cmd::InstantEffect { effect: effect("instant_health"), amplifier: 0, scale: 1.0 }]);
    assert_eq!(g.player.vitals.health, 14.0);
    assert!(g.player.vitals.effects.is_empty(), "不留在身上");
}

const MIDNIGHT: i64 = 18_000;

// potion-contents / 瞬时效果 / 亡灵反过来
#[test]
fn undead_are_inverted() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let (full, weak) = (put(&mut g, "zombie", 5.0), put(&mut g, "zombie", 9.0));
    g.mobs.get_mut(weak).unwrap().health = 10.0;
    assert_eq!(g.mobs.get(full).unwrap().health, 20.0, "前提：满血");
    g.apply(vec![
        Cmd::AddMobEffect { mob: full, effect: inst("instant_health", 1, 0) },
        Cmd::AddMobEffect { mob: weak, effect: inst("instant_damage", 1, 0) },
    ]);
    g.mob_ticks(1);
    // HealOrHarmMobEffect：反过来的瞬间治疗扣 6，魔法伤害不看护甲
    assert_eq!(g.mobs.get(full).unwrap().health, 14.0, "瞬间治疗伤它");
    assert_eq!(g.mobs.get(weak).unwrap().health, 14.0, "瞬间伤害治它");
    for id in [full, weak] {
        assert!(g.mobs.get(id).unwrap().effects.is_empty(), "不留在身上");
    }
}

// 审查意见：等级 29 起 `4 << 等级` 溢出成负的。当场作用的（`applyInstantaneousEffect`）「加」负的血，血最低是 0，死了，
// 不留一个负血还活着的；加到身上的（`applyEffectTick`）加血的量最低是 0，什么都没发生
#[test]
fn overflowing_heal() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let (cow, zombie) = (g.mobs.spawn(sim::mob::Kind::Cow, DVec3::new(5.5, 64.0, 0.5), false, false), put(&mut g, "zombie", 9.0));
    g.apply(vec![
        Cmd::InstantEffect { effect: effect("instant_health"), amplifier: 29, scale: 1.0 },
        Cmd::AddMobEffect { mob: cow, effect: inst("instant_health", 1, 29) },
        Cmd::AddMobEffect { mob: zombie, effect: inst("instant_damage", 1, 29) },
    ]);
    assert_eq!((g.player.vitals.health, g.player.alive()), (0.0, false));
    g.mob_ticks(1);
    for id in [cow, zombie] {
        let m = g.mobs.get(id).expect("还在");
        assert_eq!((m.health, m.alive(), m.effects.is_empty()), (m.max_hp(), true, true), "{}", m.kind.spec().name);
    }
}

// 审查意见：喝到一半换快捷栏格子、换手就停（`handleSetCarriedItem`、`SWAP_ITEM_WITH_OFFHAND` 里的 `stopUsingItem`），
// 不会接着喝另一种药水
#[test]
fn switching_potions_starts_over() {
    let first = filled("potion", "swiftness");
    let swap = Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO };
    // 两瓶一样时只有「换了格子」「换了手」认得出来
    let cases = [filled("potion", "strong_healing"), first.clone()].into_iter().flat_map(|s| [(Action::SetCarriedItem { slot: 1 }, false, s.clone()), (swap.clone(), true, s)]);
    for (change, offhand, second) in cases {
        let (mut g, mut w) = holding(GameMode::Survival, first.clone());
        *(if offhand { &mut g.inv.offhand } else { &mut g.inv.items[1] }) = Some(second.clone());
        g.act(Action::UseItem, &mut w);
        ticks(&mut g, &mut w, 30);
        assert!(g.hands_on.eating.is_some(), "前提：正在喝");
        g.act(change, &mut w);
        ticks(&mut g, &mut w, 5);
        assert!(g.hands_on.eating.is_none(), "停了");
        let all: Vec<_> = g.inv.items.iter().chain([&g.inv.offhand]).flatten().cloned().collect();
        assert!(all.len() == 2 && all.contains(&first) && all.contains(&second), "两瓶都还在：{all:?}");
        assert!(g.player.vitals.effects.is_empty(), "身上没有效果");
    }
    // 同一格里换成了另一种药水：只比物品种类，接着喝，到时候喝下的是手里现在这瓶（`updatingUsingItem` 的 isSameItem）
    let (mut g, mut w) = holding(GameMode::Survival, first.clone());
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 20);
    g.inv.items[0] = Some(filled("potion", "strong_healing"));
    ticks(&mut g, &mut w, 13);
    assert_eq!(hand(&g).name(), "glass_bottle", "没有从头喝");
    assert!(g.player.vitals.effects.is_empty(), "没有喝到原来那瓶");
    // 换到同一格不算换（`getSelectedSlot() != slot`）
    let (mut g, mut w) = holding(GameMode::Survival, first);
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 20);
    g.act(Action::SetCarriedItem { slot: 0 }, &mut w);
    ticks(&mut g, &mut w, 13);
    assert_on_me(&g, "speed", 3600, 0);
}

// 补充：副手里的也能喝，瓶子留在副手
#[test]
fn drink_from_the_offhand() {
    let (mut g, mut w) = holding(GameMode::Survival, filled("potion", "swiftness"));
    g.inv.offhand = g.inv.items[0].take();
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 33);
    assert_on_me(&g, "speed", 3600, 0);
    assert_eq!(g.inv.offhand.map(|s| s.name()), Some("glass_bottle"));
    assert_eq!(g.inv.items[0], None);
}

// 补充：物品栏满了，装的水掉在脚边（design.md D7）
#[test]
fn full_inventory_drops_the_water_bottle() {
    let (mut g, mut w) = holding(GameMode::Survival, Stack::new(item("glass_bottle"), 3));
    g.inv.items[1..].fill(Stack::named("dirt", 64));
    set_front(&mut w, cauldron(3));
    click_cauldron(&mut g, &mut w);
    ticks(&mut g, &mut w, 1);
    assert_eq!((hand(&g).name(), hand(&g).count), ("glass_bottle", 2));
    let on_floor: Vec<_> = g.drops.list.iter().filter_map(|d| holds(&d.stack)).collect();
    assert_eq!(on_floor, ["minecraft:water"]);
}

// 补充：亡灵反过来，走 `/effect`、等级 1（4 << 1 和 6 << 1）；不是亡灵的不反
#[test]
fn undead_are_inverted_by_command() {
    setup();
    for (name, instant, before, after) in [
        ("zombie", "instant_damage", 5.0, 13.0),
        ("zombie", "instant_health", 20.0, 8.0),
        ("spider", "instant_health", 5.0, 13.0),
        ("spider", "instant_damage", 16.0, 4.0),
    ] {
        let mut g = CommandGame::new();
        g.host.game.lv.clock = MIDNIGHT;
        let id = g.mob(kind(name), DVec3::new(6.5, 64.0, 0.5));
        g.host.game.mobs.get_mut(id).unwrap().health = before;
        g.ok(&format!("effect give @e[type=minecraft:{name}] minecraft:{instant} 1 1"));
        g.host.game.mob_ticks(1);
        let m = g.host.game.mobs.get(id).unwrap();
        assert_eq!(m.health, after, "{name} 得到 {instant}");
        assert!(m.effects.is_empty(), "不留在身上");
    }
}

// potion-contents / 瞬时效果 / 命令给瞬时效果
#[test]
fn command_gives_instant_health() {
    setup();
    let mut g = CommandGame::new();
    g.host.game.player.vitals.health = 10.0;
    g.ok("effect give @s minecraft:instant_health 1 1");
    g.host.game.live(1);
    let v = &g.host.game.player.vitals;
    assert_eq!(v.health, 18.0);
    assert!(v.effects.is_empty(), "不留在身上");
}

// ---------------- 喝药水 ----------------

// vanilla-extra-potions / 喝药水 / 喝下迅捷药水
#[test]
fn drink_swiftness() {
    let (mut g, mut w) = holding(GameMode::Survival, filled("potion", "swiftness"));
    drink(&mut g, &mut w);
    assert_on_me(&g, "speed", 3600, 0);
    assert_eq!(g.player.vitals.effects.len(), 1);
    assert_empty_bottle(&g);
}

// vanilla-extra-potions / 喝药水 / 几种效果一起
#[test]
fn drink_turtle_master() {
    let (mut g, mut w) = holding(GameMode::Survival, filled("potion", "turtle_master"));
    drink(&mut g, &mut w);
    assert_on_me(&g, "slowness", 400, 3);
    assert_on_me(&g, "resistance", 400, 2);
    assert_eq!(on_me(&g, "slowness").unwrap().0, on_me(&g, "resistance").unwrap().0, "刻数一样");
    assert_eq!(g.player.vitals.effects.len(), 2);
}

// vanilla-extra-potions / 喝药水 / 治疗药水
#[test]
fn drink_strong_healing() {
    let (mut g, mut w) = holding(GameMode::Survival, filled("potion", "strong_healing"));
    g.player.vitals.health = 5.0;
    drink(&mut g, &mut w);
    assert_eq!(g.player.vitals.health, 13.0);
    assert!(g.player.vitals.effects.is_empty(), "身上没有效果");
    assert_empty_bottle(&g);
}

// vanilla-extra-potions / 喝药水 / 中途松手
#[test]
fn let_go_halfway() {
    let held = filled("potion", "swiftness");
    let (mut g, mut w) = holding(GameMode::Survival, held.clone());
    g.act(Action::UseItem, &mut w);
    ticks(&mut g, &mut w, 20);
    assert!(g.hands_on.eating.is_some(), "前提：正在喝");
    release(&mut g, &mut w);
    ticks(&mut g, &mut w, 20);
    assert_eq!(g.inv.items[0], Some(held));
    assert!(g.player.vitals.effects.is_empty(), "身上没有效果");
}

// vanilla-extra-potions / 喝药水 / 创造模式
#[test]
fn drink_in_creative() {
    let held = filled("potion", "night_vision");
    let (mut g, mut w) = holding(GameMode::Creative, held.clone());
    drink(&mut g, &mut w);
    assert_on_me(&g, "night_vision", 3600, 0);
    assert_eq!(g.inv.items[0], Some(held), "药水不变");
}

// 补充：喝带 `custom_effects` 的，药水自己的和另加的都得到（PotionContents.applyToLivingEntity）
#[test]
fn drink_custom_effects() {
    let mut held = Stack::new(item("potion"), 1);
    PotionContents { potion: Some(potion("swiftness")), custom_effects: vec![inst("slowness", 200, 1), inst("instant_health", 1, 0)], ..Default::default() }.put(&mut held);
    let (mut g, mut w) = holding(GameMode::Survival, held);
    g.player.vitals.health = 10.0;
    drink(&mut g, &mut w);
    assert_on_me(&g, "speed", 3600, 0);
    assert_on_me(&g, "slowness", 200, 1);
    assert_eq!(g.player.vitals.effects.len(), 2, "瞬时的不留在身上");
    assert_eq!(g.player.vitals.health, 14.0);
    assert_empty_bottle(&g);
}

// ---------------- 装水和倒水 ----------------

/// 物品栏里（第 0 格以外）的水瓶有几个。
fn water_bottles(g: &Game) -> usize {
    g.inv.items[1..].iter().flatten().filter(|s| s.name() == "potion" && s.count == 1 && holds(s) == Some("minecraft:water")).count()
}

// vanilla-extra-potions / 装水和倒水 / 从水里装
#[test]
fn fill_from_water() {
    let (mut g, mut w) = holding(GameMode::Survival, Stack::new(item("glass_bottle"), 3));
    let pool = [0, 63, 2];
    w.0.insert(pool, state("water"));
    right_click(&mut g, &mut w, DVec3::new(0.5, 63.85, 2.5));
    assert_eq!((hand(&g).name(), hand(&g).count), ("glass_bottle", 2));
    assert_eq!(water_bottles(&g), 1, "多一瓶水：{:?}", g.inv.items);
    assert_eq!(g.inv.items.iter().flatten().count(), 2, "没有别的");
    assert_eq!(w.block(0, 63, 2), state("water"), "水还在");
}

// vanilla-extra-potions / 装水和倒水 / 从水里装（需求正文；BottleItem 看的是流体，含水的方块也行）
#[test]
fn fill_from_a_waterlogged_block() {
    let (mut g, mut w) = holding(GameMode::Survival, Stack::new(item("glass_bottle"), 1));
    let slab = reg().with(state("oak_slab"), "waterlogged", "true");
    assert_ne!(slab, state("oak_slab"), "前提：半砖能含水");
    w.0.insert([0, 63, 2], slab);
    let at = right_click(&mut g, &mut w, DVec3::new(0.5, 63.45, 2.8));
    assert_eq!(at, Some(IVec3::new(0, 63, 2)), "前提：指着半砖");
    assert_eq!((hand(&g).name(), holds(&hand(&g))), ("potion", Some("minecraft:water")));
    assert_eq!(w.block(0, 63, 2), slab, "方块没变");
}

// 源码对照：药水能喝，可不是食物（没有 `food` 组件），工具箱的食物格不收
#[test]
fn potions_are_not_food() {
    setup();
    assert!(modapi::food("potion").is_some(), "前提：能喝");
    assert!(!modapi::is_food("potion"));
    assert!(modapi::is_food("bread"));
    assert!(!sim::tech::toolbox::is_food(&filled("potion", "swiftness")));
}

// 源码对照：去掉玩家起的名字以后，药水还是按内容叫（铁砧拿它比「改没改名」）
#[test]
fn unnamed_potion_keeps_its_own_name() {
    let plain = filled("potion", "swiftness");
    let named = give(r#"potion[potion_contents="swiftness",custom_name="甲"]"#);
    assert!(!named.same(&plain), "前提：起过名");
    assert!(sim::components::unnamed(&named).same(&plain));
    let titled = Stack { title: Name::new("乙"), ..plain.clone() };
    assert_eq!(sim::components::unnamed(&titled), plain);
}

// vanilla-extra-potions / 底层缺的效果：史莱姆不吃渗浆（标签 `immune_to_oozing`），岩浆怪照吃
#[test]
fn slimes_are_immune_to_oozing() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    for (name, sticks) in [("slime", false), ("magma_cube", true)] {
        let id = put(&mut g, name, 8.0);
        g.apply(vec![Cmd::AddMobEffect { mob: id, effect: inst("oozing", 200, 0) }]);
        g.mob_ticks(1);
        assert_eq!(!g.mobs.get(id).unwrap().effects.is_empty(), sticks, "{name}");
    }
}

// vanilla-extra-potions / 装水和倒水 / 从炼药锅装
#[test]
fn fill_from_a_cauldron() {
    let (mut g, mut w) = holding(GameMode::Survival, Stack::new(item("glass_bottle"), 1));
    set_front(&mut w, cauldron(1));
    click_cauldron(&mut g, &mut w);
    assert_eq!((hand(&g).name(), holds(&hand(&g))), ("potion", Some("minecraft:water")));
    assert_eq!(front(&w), cauldron(0), "空了");
    // 需求正文：水位降一格
    let (mut g, mut w) = holding(GameMode::Survival, Stack::new(item("glass_bottle"), 1));
    set_front(&mut w, cauldron(3));
    click_cauldron(&mut g, &mut w);
    assert_eq!(front(&w), cauldron(2));
}

// vanilla-extra-potions / 装水和倒水 / 倒进炼药锅
#[test]
fn empty_into_cauldrons() {
    for (before, after) in [(0, 1), (2, 3)] {
        let (mut g, mut w) = holding(GameMode::Survival, filled("potion", "water"));
        set_front(&mut w, cauldron(before));
        click_cauldron(&mut g, &mut w);
        assert_eq!(front(&w), cauldron(after), "水位 {before}");
        assert_empty_bottle(&g);
    }
    let held = filled("potion", "water");
    let (mut g, mut w) = holding(GameMode::Survival, held.clone());
    set_front(&mut w, cauldron(3));
    click_cauldron(&mut g, &mut w);
    assert_eq!(front(&w), cauldron(3), "满了的没变");
    assert_eq!(g.inv.items[0], Some(held), "水瓶还在");
}

// 补充：引擎给的水瓶（`water_bottle`）就是装着水的 `potion`，倒进水位 2 的炼药锅
#[test]
fn engine_water_bottle_fills_a_cauldron() {
    setup();
    let bottle = water_bottle().expect("装着模组时应有水瓶");
    assert_eq!((bottle.name(), bottle.count, holds(&bottle)), ("potion", 1, Some("minecraft:water")));
    assert!(is_water_bottle(&bottle) && is_water_bottle(&filled("potion", "water")));
    assert!(!is_water_bottle(&filled("potion", "awkward")) && !is_water_bottle(&filled("splash_potion", "water")), "别的药水、喷溅型的不是");
    let (mut g, mut w) = holding(GameMode::Survival, bottle);
    set_front(&mut w, cauldron(2));
    click_cauldron(&mut g, &mut w);
    assert_eq!(front(&w), cauldron(3));
    assert_empty_bottle(&g);
}

// vanilla-extra-potions / 装水和倒水 / 别的药水倒不进
#[test]
fn other_potions_stay_in_the_bottle() {
    let held = filled("potion", "swiftness");
    let (mut g, mut w) = holding(GameMode::Survival, held.clone());
    set_front(&mut w, cauldron(0));
    click_cauldron(&mut g, &mut w);
    assert_eq!(front(&w), cauldron(0));
    assert_eq!(g.inv.items[0], Some(held), "药水还在");
}

// ---------------- 水瓶浇土 ----------------

// vanilla-extra-potions / 水瓶浇土 / 变成泥巴（需求正文：砂土、缠根泥土，侧面也行）
#[test]
fn water_turns_dirt_to_mud() {
    for (block, face) in [("dirt", IVec3::Y), ("coarse_dirt", IVec3::Y), ("rooted_dirt", IVec3::Y), ("dirt", IVec3::NEG_Z)] {
        let (mut g, mut w) = holding(GameMode::Survival, filled("potion", "water"));
        set_front(&mut w, state(block));
        click_face(&mut g, &mut w, face);
        assert_eq!(front_name(&w), "mud", "{block} 的 {face} 面");
        assert_empty_bottle(&g);
    }
}

// vanilla-extra-potions / 水瓶浇土（需求正文；一叠几个的只用掉一个，`ItemUtils.createFilledResult`）
#[test]
fn a_stack_of_water_bottles_loses_one() {
    let held = Stack { count: 3, ..filled("potion", "water") };
    let (mut g, mut w) = holding(GameMode::Survival, held.clone());
    set_front(&mut w, state("dirt"));
    click_face(&mut g, &mut w, IVec3::Y);
    ticks(&mut g, &mut w, 1);
    assert_eq!(front_name(&w), "mud");
    assert_eq!(g.inv.items[0], Some(Stack { count: 2, ..held }));
    let bottles: Vec<_> = g.inv.items[1..].iter().flatten().map(|s| (s.name(), s.count)).collect();
    assert_eq!(bottles, [("glass_bottle", 1)]);
}

// vanilla-extra-potions / 水瓶浇土 / 点底面、用别的药水
#[test]
fn bottom_face_or_other_potion_does_nothing() {
    for (name, face) in [("water", IVec3::NEG_Y), ("awkward", IVec3::Y)] {
        let held = filled("potion", name);
        let (mut g, mut w) = holding(GameMode::Survival, held.clone());
        set_front(&mut w, state("dirt"));
        click_face(&mut g, &mut w, face);
        assert_eq!(front_name(&w), "dirt", "{name} 点 {face} 面");
        assert_eq!(g.inv.items[0], Some(held), "药水还在");
    }
}

// ---------------- 名字、提示和颜色 ----------------

// vanilla-extra-potions / 名字、提示和颜色 / 名字
#[test]
fn names() {
    let name = |s: &Stack| sim::item_behavior::name(s);
    let of = |i, p| name(&filled(i, p));
    assert_eq!(of("potion", "long_swiftness").as_deref(), Some("item.minecraft.potion.effect.swiftness"));
    assert_eq!(of("splash_potion", "water").as_deref(), Some("item.minecraft.splash_potion.effect.water"));
    assert_eq!(of("tipped_arrow", "poison").as_deref(), Some("item.minecraft.tipped_arrow.effect.poison"));
    // 需求正文：没有药水的是 empty
    for (i, _) in ITEMS {
        assert_eq!(name(&Stack::new(item(i), 1)), Some(format!("item.minecraft.{i}.effect.empty")));
    }
}

// potion-contents / 物品按内容起名字和摆放 / 名字的先后
#[test]
fn renamed_potion_keeps_its_name() {
    let shown = |s: &Stack| sim::components::name(s, &|key, _| key.to_string()).map(|n| n.0);
    let plain = filled("potion", "swiftness");
    assert_eq!(shown(&plain).as_deref(), Some("item.minecraft.potion.effect.swiftness"));
    // 铁砧改名写的是 `Stack::title`
    assert_eq!(shown(&Stack { title: Name::new("快"), ..plain }).as_deref(), Some("快"));
}

// vanilla-extra-potions / 名字、提示和颜色 / 提示文字
#[test]
fn tooltip_of_strong_swiftness() {
    let want = [
        ("potion.withDuration(potion.withAmplifier(effect.minecraft.speed, potion.potency.1), 01:30)", BLUE),
        ("", 0),
        ("potion.whenDrank", DARK_PURPLE),
        ("attribute.modifier.plus.2(40, attribute.name.movement_speed)", BLUE),
    ];
    assert_hover(&filled("potion", "strong_swiftness"), &want);
}

// vanilla-extra-potions / 名字、提示和颜色（需求正文：没有效果的、有害的、不长于 20 刻的、几种效果的）
#[test]
fn other_tooltips() {
    for p in ["water", "mundane", "thick", "awkward"] {
        assert_hover(&filled("potion", p), &[("effect.none", GRAY)]);
    }
    assert_hover(&Stack::new(item("potion"), 1), &[("effect.none", GRAY)]);
    // 等级 0 不带等级，没有属性修饰的后面什么都没有
    assert_hover(&filled("potion", "poison"), &[("potion.withDuration(effect.minecraft.poison, 00:45)", RED)]);
    assert_hover(&filled("potion", "healing"), &[("effect.minecraft.instant_health", BLUE)]);
    assert_hover(&filled("potion", "strong_harming"), &[("potion.withAmplifier(effect.minecraft.instant_damage, potion.potency.1)", RED)]);
    // 缓慢每级 -15%，抗性提升没有属性修饰
    let turtle = [
        ("potion.withDuration(potion.withAmplifier(effect.minecraft.slowness, potion.potency.3), 00:20)", RED),
        ("potion.withDuration(potion.withAmplifier(effect.minecraft.resistance, potion.potency.2), 00:20)", BLUE),
        ("", 0),
        ("potion.whenDrank", DARK_PURPLE),
        ("attribute.modifier.take.2(60, attribute.name.movement_speed)", RED),
    ];
    assert_hover(&filled("potion", "turtle_master"), &turtle);
    // 加的是数值不是比例的（ADD_VALUE 是 0）：力量每级 +3
    let strength = [
        ("potion.withDuration(potion.withAmplifier(effect.minecraft.strength, potion.potency.1), 01:30)", BLUE),
        ("", 0),
        ("potion.whenDrank", DARK_PURPLE),
        ("attribute.modifier.plus.0(6, attribute.name.attack_damage)", BLUE),
    ];
    assert_hover(&filled("potion", "strong_strength"), &strength);
}

// vanilla-extra-potions / 名字、提示和颜色 / 时长折算
#[test]
fn scaled_durations() {
    for (i, time) in [("potion", "03:00"), ("splash_potion", "03:00"), ("lingering_potion", "00:45"), ("tipped_arrow", "00:22")] {
        let first = hover(&filled(i, "swiftness")).swap_remove(0);
        assert_eq!(first, (format!("potion.withDuration(effect.minecraft.speed, {time})"), BLUE), "{i}");
    }
}

// vanilla-extra-potions / 名字、提示和颜色 / 画出来的颜色（截图看；这里只看登记的染色：`tintindex` 0 是药水的颜色，1 不染）
#[test]
fn registered_tints() {
    // 样子按物品编号登记，编号跟着装了哪些模组变：这份事件总线要和全局注册表用同一组模组建（见 `setup`）
    setup();
    let rules = modtest::RulesDir::new();
    let g = modtest::Game::new(&[&modtest::TEST_A, &modtest::TEST_B, &vanilla_extra::MOD], rules.path()).expect("启动成功");
    let models = ItemModels::of(&g.lv.hooks).expect("登记过物品模型");
    let tints = |s: &Stack| {
        let look = models.look(s, false, None).unwrap_or_else(|| panic!("{} 登记过样子", s.name()));
        look.parts.first().expect("至少有一个模型").tints
    };
    for (i, _) in ITEMS {
        for (p, color) in [("swiftness", 0x33EBFF), ("healing", 0xF82423), ("water", 0x385DC6)] {
            let got = tints(&filled(i, p));
            assert_eq!(got, [color, 0xFF_FFFF], "{i} 装着 {p}：{got:06X?}");
        }
        let mut red = Stack::new(item(i), 1);
        PotionContents { potion: Some(potion("swiftness")), custom_color: Some(0xFF0000), ..Default::default() }.put(&mut red);
        assert_eq!(tints(&red)[0], 0xFF0000, "{i} 自定颜色");
    }
}

// potion-contents / 药水的颜色 / 一种效果、几种效果按等级加权、自定颜色、水瓶（`minecraft:` 的药水）
#[test]
fn colours() {
    let color = |p| contents(&filled("potion", p)).color();
    assert_eq!(color("swiftness"), 0x33EBFF);
    assert_eq!(color("water"), 0x385DC6);
    let mix = |a: u32, b: u32| (4 * a + 3 * b) / 7;
    assert_eq!(color("turtle_master"), mix(0x8B, 0x91) << 16 | mix(0xAF, 0x46) << 8 | mix(0xE0, 0xF0));
    assert_eq!(contents(&give(r#"potion[potion_contents={potion:"swiftness",custom_color:16711680}]"#)).color(), 0xFF0000);
}

// ---------------- 药水内容的写法 ----------------

// potion-contents / 药水内容的写法 / 三种写法叠得到一起
#[test]
fn three_forms_stack() {
    let all = [r#""swiftness""#, r#""minecraft:swiftness""#, r#"{potion:"swiftness"}"#].map(|v| give(&format!("potion[potion_contents={v}]")));
    for s in &all {
        assert_eq!(holds(s), Some("minecraft:swiftness"));
        assert_eq!(sim::components::of_stack(s), sim::components::of_stack(&all[0]), "组件完全一样");
        assert!(s.same(&all[0]), "叠得到一起");
    }
    assert!(filled("potion", "swiftness").same(&all[0]), "和模组自己造的叠得到一起");
}

// potion-contents / 药水内容的写法 / 没有这种药水
#[test]
fn unknown_potion() {
    setup();
    let mut g = CommandGame::new();
    let e = g.run(r#"give @s potion[potion_contents="nosuch"]"#).error.expect("应报错");
    assert!(error_args(&e).iter().any(|a| a.contains("minecraft:nosuch")), "报错里应有 minecraft:nosuch：{e:?}");
    assert_eq!(g.host.items[0], None, "没给东西");
}

// ---------------- 战利品函数 ----------------

/// 掷 `rolls` 次、每次一个 `item` 的表，带这个函数；得到掉在地上的。
fn roll(g: &mut CommandGame, rolls: u32, item: &str, modifier: &str) -> Vec<Stack> {
    g.ok(&format!(r#"loot spawn ~ ~ ~ loot {{pools:[{{rolls:{rolls},entries:[{{type:"minecraft:item",name:"{item}",modifier:{modifier}}}]}}]}}"#));
    g.host.drops.iter().map(|d| d.stack.clone()).collect()
}

// potion-contents / 战利品函数设药水 / 设成指定的
#[test]
fn loot_sets_a_potion() {
    setup();
    let got = roll(&mut CommandGame::new(), 1, "minecraft:potion", r#"{type:"minecraft:set_potion",id:"minecraft:long_invisibility"}"#);
    let [got] = &got[..] else { panic!("应掉一个：{got:?}") };
    assert_eq!((got.name(), holds(&got)), ("potion", Some("minecraft:long_invisibility")));
    let want = give(r#"potion[potion_contents="long_invisibility"]"#);
    assert_eq!(sim::components::of_stack(&got), sim::components::of_stack(&want), "组件和 /give 造的一样");
    assert!(got.same(&want));
}

// potion-contents / 战利品函数设药水 / 从标签里抽（标签写在数据包里，内容照 PotionTagsProvider，不读官方 jar）
#[test]
fn loot_draws_from_a_tag() {
    setup();
    let mut g = CommandGame::new();
    let want: BTreeSet<String> = TRADEABLE.iter().map(|p| format!("minecraft:{p}")).collect();
    g.write("data/minecraft/tags/potion/tradeable.json", &serde_json::json!({ "values": want }).to_string());
    g.reload();
    let got = roll(&mut g, 2000, "minecraft:tipped_arrow", r##"{type:"minecraft:set_random_potion",options:"#minecraft:tradeable"}"##);
    assert_eq!(got.iter().map(|s| s.count as u32).sum::<u32>(), 2000);
    assert!(got.iter().all(|s| s.name() == "tipped_arrow"));
    // 每次都是标签里的，标签里的每一种都抽到过
    let seen: BTreeSet<String> = got.iter().map(|s| holds(s).expect("应有药水").to_string()).collect();
    assert_eq!(seen, want);
}
