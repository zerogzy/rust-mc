//! 场景测试：旗帜（openspec 变更 vanilla-extra-banners，specs/vanilla-extra-banners/spec.md），不读官方 jar 的。
//! 放、挖、中键、右键都走 `game::Game` 收动作、走刻的那条路，和玩家平常一样。

use crate::vanilla_extra::setup;
use game::access::EditWorld;
use game::{Action, Game, NoHost, PlayerAct};
use glam::{DVec3, IVec3};
use modtest::commandhost::CommandGame;
use modtest::sim;
use server::world::save::{self, LevelData, testkit};
use sim::Blocks;
use sim::block_entity::clone_item;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components;
use sim::gamerules::Rule;
use sim::item::{Name, Slot, Stack};
use sim::item_use::{GRAY, HoverLine, HoverString, hover_text};
use sim::level::{BlockEntity, Level};
use sim::player::GameMode;
use sim::rules::rules;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use vanilla_extra::banner::{Banner, COLORS, Layer, Pattern, layers, ominous_banner, set_layers};
use world::blocks::flag;
use world::{AIR, BlockId, STONE, reg};

const PATTERNS: &str = "minecraft:banner_patterns";

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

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
    /// 画地图从这里往下看；不给的话从世界顶上一格一格找，很慢。
    fn roof(&self, x: i32, z: i32) -> i32 {
        let blocks = self.0.iter().filter(|(p, id)| p[0] == x && p[2] == z && reg().state(**id).flag(flag::BLOCKS_MOTION));
        blocks.map(|(p, _)| p[1] + 1).max().unwrap_or(64).max(64)
    }
}

/// 站在石头地上，物品栏是空的，不生成生物。
pub fn game(mode: GameMode) -> (Game, Flat) {
    setup();
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), mode);
    (g.player.on_ground, g.player.flying, g.spawned) = (true, false, true);
    g.inv = Default::default();
    g.set_me(Me::new("甲", 1));
    g.lv.game_rules.set(Rule::SPAWN_MOBS, 0);
    (g, Flat::default())
}

pub fn tick(g: &mut Game, w: &mut Flat) {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
}

pub fn at(w: &Flat, p: IVec3) -> BlockId {
    w.block(p.x, p.y, p.z)
}

fn block(name: &str) -> BlockId {
    setup();
    reg().parse(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 对着 `pos` 朝 `normal` 的那一面的正中右键。
pub fn use_on(g: &mut Game, w: &mut Flat, pos: IVec3, normal: IVec3) {
    let point = pos.as_dvec3() + 0.5 + normal.as_dvec3() * 0.5;
    g.act(Action::UseItemOn { hit: BlockHit { pos, normal, point, inside: false } }, w);
}

pub fn stack(name: &str, n: u8) -> Stack {
    setup();
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

fn layer(pattern: &str, color: &str) -> Layer {
    Layer::new(pattern, color).unwrap_or_else(|| panic!("造不出 {color} 的 {pattern}"))
}

/// 前 `n` 层，每层都不一样。
fn some_layers(n: usize) -> Vec<Layer> {
    let all = [
        ("minecraft:creeper", "red"),
        ("minecraft:border", "black"),
        ("minecraft:stripe_top", "lime"),
        ("minecraft:cross", "blue"),
        ("minecraft:circle", "yellow"),
        ("minecraft:skull", "pink"),
        ("minecraft:gradient", "cyan"),
        ("minecraft:rhombus", "orange"),
    ];
    all[..n].iter().map(|(p, c)| layer(p, c)).collect()
}

/// `count` 面 `color` 色的旗，带前 `n` 层图案。
fn banner(color: &str, n: usize, count: u8) -> Stack {
    let mut s = stack(&format!("{color}_banner"), count);
    if n > 0 {
        set_layers(&mut s, &some_layers(n));
        assert_eq!(layers(&s).len(), n, "前提：带着 {n} 层");
    }
    s
}

/// 叫"家"的白旗，两层：红色苦力怕、黑色边框。
fn home() -> Stack {
    Stack { title: Name::new("家"), ..banner("white", 2, 1) }
}

/// 名字和两层都和 [`home`] 一样，组件照原版的写法比。
#[track_caller]
fn assert_home(s: &Stack) {
    assert_eq!((s.name(), s.count), ("white_banner", 1));
    let want = snbt::parse(r#"[{pattern:"minecraft:creeper",color:"red"},{pattern:"minecraft:border",color:"black"}]"#).expect("写法是对的");
    let got = components::get(s, PATTERNS).expect("应有 banner_patterns");
    assert!(components::equal(&got, &want), "{got}");
    assert_eq!(components::get(s, "minecraft:custom_name"), Some(Tag::String("家".into())));
}

/// 方块实体里的图案。
#[track_caller]
fn placed(be: Option<&BlockEntity>) -> &[Layer] {
    &be.expect("应有方块实体").extra.get::<Banner>().expect("应存着旗帜的数据").layers
}

/// 旗放在这一格；下面的地面、后面的墙都够得着，掉出来的东西离人两格多，捡不到。
pub const SPOT: IVec3 = IVec3::new(0, 64, 3);

/// 把 [`home`] 放在 [`SPOT`] 的地上。
fn put_home(mode: GameMode) -> (Game, Flat) {
    let (mut g, mut w) = game(mode);
    g.inv.items[0] = Some(home());
    use_on(&mut g, &mut w, SPOT - IVec3::Y, IVec3::Y);
    assert_eq!(reg().block(at(&w, SPOT)).name, "white_banner", "应放下了");
    assert!(placed(g.lv.entities.get(&SPOT)) == some_layers(2), "放下以后方块实体里应是这两层");
    (g, w)
}

// vanilla-extra-banners / 旗帜存着图案 / 放下再挖掉
#[test]
fn mined_banner_keeps_patterns_and_name() {
    let (mut g, mut w) = put_home(GameMode::Survival);
    assert_eq!(g.inv.items[0], None, "手里的放下去了");
    assert_home(&dig(&mut g, &mut w));
    assert!(!g.lv.entities.contains_key(&SPOT), "方块实体跟着没了");
}

/// 把 [`SPOT`] 那一格挖掉，要正好掉一件。拿着斧头挖：空手要多走二十几刻，掉的一样。
#[track_caller]
fn dig(g: &mut Game, w: &mut Flat) -> Stack {
    g.inv.items[0] = Some(stack("diamond_axe", 1));
    g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: SPOT, direction: IVec3::Y }, w);
    let mut n = 0;
    while at(w, SPOT) != AIR {
        tick(g, w);
        n += 1;
        assert!(n < 200, "挖了 200 刻还没挖掉");
    }
    // 掉落物最迟下一刻出现
    tick(g, w);
    let [drop] = &g.drops.list[..] else { panic!("应正好掉一件，有 {} 件", g.drops.list.len()) };
    drop.stack.clone()
}

/// 生存模式，把 `held` 贴在 [`SPOT`] 后面的墙上，变成 `placed`，再挖掉，得到掉的那件。
#[track_caller]
fn dig_off_wall(held: Stack, placed: &str) -> Stack {
    let (mut g, mut w) = game(GameMode::Survival);
    let wall = SPOT + IVec3::Z;
    w.0.insert(wall.to_array(), STONE);
    g.inv.items[0] = Some(held);
    use_on(&mut g, &mut w, wall, -IVec3::Z);
    assert_eq!(reg().block(at(&w, SPOT)).name, placed, "前提：贴在墙上");
    assert_eq!(g.inv.items[0], None, "手里的放上去了");
    dig(&mut g, &mut w)
}

// vanilla-extra-banners / 旗帜存着图案 / 贴墙的挖掉
#[test]
fn mined_wall_banner_drops_itself() {
    setup();
    assert_home(&dig_off_wall(home(), "white_wall_banner"));
}

// vanilla-extra-banners / 旗帜存着图案 / 贴墙的挖掉（贴墙的火把）
#[test]
fn mined_wall_torch_drops_itself() {
    assert_eq!(dig_off_wall(stack("torch", 1), "wall_torch"), stack("torch", 1));
}

// vanilla-extra-banners / 旗帜存着图案 / 贴墙的挖掉（贴墙的告示牌）
#[test]
fn mined_wall_sign_drops_itself() {
    assert_eq!(dig_off_wall(stack("oak_sign", 1), "oak_wall_sign"), stack("oak_sign", 1));
}

const LORE: &str = "minecraft:lore";

/// [`home`] 再带一行 `minecraft:lore`，立在 [`SPOT`]。
fn put_lore(mode: GameMode) -> (Game, Flat) {
    let (mut g, mut w) = game(mode);
    let mut s = home();
    let lore = snbt::parse(r#"["旧"]"#).expect("写法是对的");
    components::apply(&mut s, &[(LORE.to_string(), Some(lore))].into());
    assert_home(&s);
    assert_lore(&s);
    g.inv.items[0] = Some(s);
    use_on(&mut g, &mut w, SPOT - IVec3::Y, IVec3::Y);
    assert_eq!(reg().block(at(&w, SPOT)).name, "white_banner", "应放下了");
    (g, w)
}

#[track_caller]
fn assert_lore(s: &Stack) {
    let (got, want) = (components::get(s, LORE).expect("应有 lore"), snbt::parse(r#"["旧"]"#).expect("写法是对的"));
    assert!(components::equal(&got, &want), "{got}");
}

// vanilla-extra-banners / 旗帜存着图案 / 挖掉时只留战利品表列的组件
#[test]
fn mined_banner_loses_its_lore() {
    let (mut g, mut w) = put_lore(GameMode::Survival);
    let s = dig(&mut g, &mut w);
    assert_home(&s);
    // 组件全在这里：掉的和没带过 lore 的那面一样
    assert_eq!(components::of_stack(&s), components::of_stack(&home()));
}

// vanilla-extra-banners / 旗帜存着图案 / 挖掉时只留战利品表列的组件（创造模式中键）
#[test]
fn picked_banner_keeps_its_lore() {
    let (mut g, mut w) = put_lore(GameMode::Creative);
    g.inv = Default::default();
    g.act(Action::PickItemFromBlock { pos: SPOT }, &mut w);
    let got: Vec<Stack> = g.inv.items.iter().flatten().cloned().collect();
    let [s] = &got[..] else { panic!("应正好取到一叠：{got:?}") };
    assert_home(&s);
    assert_lore(&s);
}

// vanilla-extra-banners / 旗帜存着图案 / 创造模式中键选取
#[test]
fn picking_does_not_settle_for_a_blank_banner() {
    let blank = banner("white", 0, 1);
    // 空白的在手里、在快捷栏别的格、在背包里
    for slot in [0, 3, 12] {
        let (mut g, mut w) = put_home(GameMode::Creative);
        g.inv = Default::default();
        g.inv.items[slot] = Some(blank.clone());
        g.act(Action::PickItemFromBlock { pos: SPOT }, &mut w);
        assert_home(&g.inv.items[g.inv.selected].clone().expect("手里应有东西"));
        assert_eq!(g.inv.items[slot], Some(blank.clone()), "空白的还在第 {slot} 格");
        assert_eq!(g.inv.items.iter().flatten().count(), 2, "只多了一面");
    }
}

// vanilla-extra-banners / 旗帜存着图案 / 命令
#[test]
fn commands_read_and_write_patterns() {
    const CREEPER: &str = r#"[{pattern:"minecraft:creeper",color:"red"}]"#;
    setup();
    let mut c = CommandGame::new();
    // 玩家站在这一格
    let here = IVec3::new(0, 64, 0);
    c.ok(&format!("setblock ~ ~ ~ white_banner{{patterns:{CREEPER}}}"));
    assert!(c.is(0, 64, 0, "white_banner"));
    assert!(placed(c.host.game.lv.entities.get(&here)) == some_layers(1), "方块实体里有这一层");

    assert_eq!(c.feedback("data get block ~ ~ ~ id"), [r#"commands.data.block.query(0, 64, 0, "minecraft:banner")"#]);
    assert_eq!(c.ok("data get block ~ ~ ~ patterns"), 1, "正好一层");
    // 抄进存储里再比，不管各项的次序
    c.ok("data modify storage t:t p set from block ~ ~ ~ patterns");
    let got = snbt::parse(&c.storage("t:t").expect("应抄进去了")).expect("应是 SNBT");
    let want = snbt::parse(&format!("{{p:{CREEPER}}}")).expect("写法是对的");
    assert!(components::equal(&got, &want), "{got}");

    assert_eq!(c.ok(&format!("execute if block ~ ~ ~ white_banner{{patterns:{CREEPER}}}")), 1);
    let blue = CREEPER.replace("red", "blue");
    assert_eq!(c.fail(&format!("execute if block ~ ~ ~ white_banner{{patterns:{blue}}}")), "commands.execute.conditional.fail", "图案不一样时不成立");

    c.ok("setblock ~ ~ ~ red_banner strict");
    assert!(c.is(0, 64, 0, "red_banner"));
    assert!(placed(c.host.game.lv.entities.get(&here)).is_empty(), "换成红旗以后图案是空的");
}

// vanilla-extra-banners / 旗帜存着图案 / 贴墙的也带
#[test]
fn wall_banner_is_picked_with_patterns() {
    let (mut g, mut w) = game(GameMode::Creative);
    let wall = SPOT + IVec3::Z;
    w.0.insert(wall.to_array(), STONE);
    g.inv.items[0] = Some(home());
    use_on(&mut g, &mut w, wall, -IVec3::Z);
    assert_eq!(reg().block(at(&w, SPOT)).name, "white_wall_banner");
    // 清空了再取，拿到的只能是方块给的
    g.inv = Default::default();
    g.act(Action::PickItemFromBlock { pos: SPOT }, &mut w);
    let got: Vec<Stack> = g.inv.items.iter().flatten().cloned().collect();
    let [s] = &got[..] else { panic!("应正好取到一叠：{got:?}") };
    assert_home(&s);
}

/// 测试存档的目录，用完删。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Edits = HashMap<(i32, i32), std::sync::Arc<world::chunks::ColumnEdits>>;

/// 写进存档文件，再打开，读到一个新的 `Level` 里。返回它和读回来的方块。
fn save_and_open(level: LevelData, blocks: &HashMap<[i32; 3], BlockId>) -> (Level, Edits) {
    save_edit_open(level, blocks, |_| ())
}

/// 同 [`save_and_open`]，打开之前先用 `edit` 改世界的目录。
pub fn save_edit_open(level: LevelData, blocks: &HashMap<[i32; 3], BlockId>, edit: impl FnOnce(&Path)) -> (Level, Edits) {
    let root = Root(testkit::temp_root("banners"));
    let mut edits = Edits::new();
    for (&p, &id) in blocks {
        testkit::put(&mut edits, p.into(), id);
    }
    testkit::write(&root.0, "w", &edits, testkit::world(&Default::default(), level)).expect("写得成");
    edit(&root.0.join("w"));
    let l = save::open(&root.0, "w").expect("打得开");
    let mut lv = Level::new(1);
    l.world.as_ref().expect("应有 world.json").overworld.level.restore(&mut lv, &l.edits);
    (lv, l.edits.clone())
}

// vanilla-extra-banners / 旗帜存着图案 / 存档
#[test]
fn patterns_survive_saving() {
    let (g, w) = put_home(GameMode::Survival);
    let (lv, edits) = save_and_open(LevelData::capture(&g.lv, None), &w.0);
    let state = testkit::block_at(&edits, SPOT).expect("方块应存着");
    assert_eq!(state, at(&w, SPOT));
    let be = lv.entities.get(&SPOT);
    assert!(placed(be) == some_layers(2), "两层和存之前一样");
    assert_home(&clone_item(state, be).expect("取得到"));
}

// vanilla-extra-banners / 旗帜存着图案 / 存档：图案以外的组件（不祥旗帜的名字、稀有度、不显示图案的提示）也在
#[test]
fn other_components_survive_saving() {
    let (mut g, mut w) = game(GameMode::Survival);
    let held = ominous_banner().expect("取得到");
    g.inv.items[0] = Some(held.clone());
    use_on(&mut g, &mut w, SPOT - IVec3::Y, IVec3::Y);
    let (lv, edits) = save_and_open(LevelData::capture(&g.lv, None), &w.0);
    let state = testkit::block_at(&edits, SPOT).expect("方块应存着");
    let got = clone_item(state, lv.entities.get(&SPOT)).expect("取得到");
    assert_eq!(components::get(&got, "minecraft:rarity"), Some(Tag::String("uncommon".into())));
    assert_eq!(components::of_stack(&got), components::of_stack(&held));
}

// vanilla-extra-banners / 旗帜存着图案 / 旧存档里的旗帜
#[test]
fn old_saves_get_blank_banners() {
    let mut blocks = HashMap::new();
    for (i, c) in COLORS.iter().enumerate() {
        let x = i as i32 * 2;
        let facing = ["north", "south", "west", "east"][i % 4];
        blocks.insert([x, 64, 0], block(&format!("{c}_banner[rotation={i}]")));
        blocks.insert([x, 64, 5], block(&format!("{c}_wall_banner[facing={facing}]")));
    }
    assert_eq!(blocks.len(), 32);
    // 旧存档：方块在，一个方块实体也没记
    let (lv, edits) = save_and_open(LevelData::default(), &blocks);
    for (&p, &id) in &blocks {
        let name = world::name_of(id);
        let p = IVec3::from(p);
        assert_eq!(testkit::block_at(&edits, p), Some(id), "{name} 的状态不变");
        let be = lv.entities.get(&p);
        assert!(be.is_some(), "{name} 应有方块实体");
        assert!(placed(be).is_empty(), "{name} 的图案应是空的");
    }
}

/// 原版导出的组件表里 `item` 的 `key`；没单独写的是各物品共同的默认值。
fn exported(item: &str, key: &str) -> Option<String> {
    let mut common = None;
    for line in include_str!("../../../../crates/sim/data/vanilla_components.txt").lines() {
        let words: Vec<&str> = line.split('\t').collect();
        match words[..] {
            ["common", k, v, ..] if k == key => common = Some(v),
            ["item", k, v, ref items @ ..] if k == key && items.contains(&item) => return Some(v.trim_matches('"').into()),
            _ => {}
        }
    }
    common.map(|v| v.trim_matches('"').into())
}

// vanilla-extra-banners / 图案物品 / 名字和稀有度
#[test]
fn pattern_items() {
    let mut rarities = BTreeMap::new();
    for name in ["creeper", "skull", "flower", "mojang", "globe", "piglin", "flow", "guster", "field_masoned", "bordure_indented"] {
        let item = format!("{name}_banner_pattern");
        let s = stack(&item, 1);
        assert_eq!(reg().item(&format!("minecraft:{item}")), Some(s.id), "按全名也查得到 {item}");
        assert_eq!(s.max(), 1, "{item} 最多叠几个");
        for key in ["rarity", "provides_banner_patterns"] {
            let want = exported(&item, key).unwrap_or_else(|| panic!("导出数据里应有 {item} 的 {key}"));
            assert_eq!(components::get(&s, &format!("minecraft:{key}")), Some(Tag::String(want.clone())), "{item} 的 {key}");
            if key == "rarity" {
                *rarities.entry(want).or_insert(0) += 1;
            }
        }
    }
    assert!(rarities.len() > 1, "前提：导出数据里这些物品的稀有度不全一样，{rarities:?}");
}

/// 这一行的翻译键（不带参数的）和颜色。
#[track_caller]
pub fn line(l: &HoverLine) -> (&str, u32) {
    match &l.text {
        HoverString::Translatable(k, a) if a.is_empty() => (k, l.color),
        HoverString::With(k, a) if a.is_empty() => (k, l.color),
        t => panic!("应是不带参数的翻译键：{t:?}"),
    }
}

// vanilla-extra-banners / 提示框 / 八层只列六行
// 图案直接写在物品上，翻译键不用到官方 jar 里查；登记过的图案在 `banners_jar`
#[test]
fn tooltip_lists_six_layers() {
    let direct = |i: usize| Pattern::Direct { asset_id: "minecraft:creeper".into(), translation_key: format!("test.pattern.{i}") };
    let all: Vec<Layer> = (0..8).map(|i| Layer { pattern: direct(i), color: i as u8 }).collect();
    let mut s = stack("white_banner", 1);
    set_layers(&mut s, &all);
    assert_eq!(layers(&s).len(), 8, "前提：八层都在");
    let lines = hover_text(&s, false);
    let want: Vec<String> = (0..6).map(|i| format!("test.pattern.{i}.{}", COLORS[i])).collect();
    assert_eq!(lines.iter().map(line).collect::<Vec<_>>(), want.iter().map(|k| (k.as_str(), GRAY)).collect::<Vec<_>>());
}

/// 三乘三的合成格，两面旗放在不相邻的两格。
fn grid(a: Stack, b: Stack) -> [Slot; 9] {
    let mut g = [const { None }; 9];
    (g[1], g[6]) = (Some(a), Some(b));
    g
}

// vanilla-extra-banners / 复制旗帜 / 复制
#[test]
fn copying_keeps_the_original() {
    setup();
    // 场景里是 3 层；1 层、6 层是需求里写的两头
    for n in [3, 1, 6] {
        let (full, blank) = (banner("white", n, 1), banner("white", 0, 1));
        for mut g in [grid(full.clone(), blank.clone()), grid(blank, full.clone())] {
            let kept = g.clone().map(|s| s.filter(|s| *s == full));
            let out = rules().craft(&g, 3).unwrap_or_else(|| panic!("{n} 层的应合得出来"));
            assert_eq!((out.name(), out.count), ("white_banner", 1));
            assert!(layers(&out) == some_layers(n), "产物应是同样的 {n} 层");
            let spill = rules().consume(&mut g);
            assert_eq!((g, spill), (kept, vec![]), "只剩有图案的那面，还在原来那格");
        }
    }
}

// vanilla-extra-banners / 复制旗帜 / 用合成器复制
#[test]
fn crafter_ejects_both_banners() {
    let (mut g, mut w) = game(GameMode::Survival);
    // 口朝南，背对玩家
    w.0.insert(SPOT.to_array(), block("crafter[orientation=south_up]"));
    let items = grid(banner("white", 3, 1), banner("white", 0, 1)).to_vec();
    g.lv.entities.insert(SPOT, BlockEntity { items, ..Default::default() });
    // 旁边放一块红石块：通电一次，一直亮着
    g.inv.items[0] = Some(stack("redstone_block", 1));
    use_on(&mut g, &mut w, SPOT + IVec3::X - IVec3::Y, IVec3::Y);
    assert_eq!(at(&w, SPOT + IVec3::X), block("redstone_block"), "前提：红石块放下了");

    let left = |g: &Game| g.lv.entities[&SPOT].items.iter().flatten().count();
    let mut n = 0;
    while left(&g) > 0 {
        tick(&mut g, &mut w);
        n += 1;
        assert!(n < 40, "通电 40 刻了，合成器里还有 {} 格东西", left(&g));
    }
    // 再走一会儿，看还吐不吐
    for _ in 0..20 {
        tick(&mut g, &mut w);
    }
    // 地上的、被捡走的都算
    let out: Vec<Stack> = g.drops.list.iter().map(|d| d.stack.clone()).chain(g.inv.items.iter().flatten().cloned()).collect();
    for s in &out {
        assert_eq!(s.name(), "white_banner", "{out:?}");
        assert!(layers(s) == some_layers(3), "吐出来的都是同样的 3 层");
    }
    assert_eq!(out.iter().map(|s| s.count as u32).sum::<u32>(), 2, "一共 2 面");
    assert_eq!(left(&g), 0, "合成器里空了");
}

// vanilla-extra-banners / 复制旗帜 / 合不出来
#[test]
fn copying_needs_one_blank_of_the_same_color() {
    setup();
    let b = |color, n| banner(color, n, 1);
    let cases = [
        ("颜色不同", b("white", 3), b("red", 0)),
        ("两面都有图案，一样的", b("white", 3), b("white", 3)),
        ("两面都有图案，不一样的", b("white", 3), b("white", 1)),
        ("两面都空白", b("white", 0), b("white", 0)),
        ("有图案的是 7 层", b("white", 7), b("white", 0)),
    ];
    for (why, x, y) in cases {
        for g in [grid(x.clone(), y.clone()), grid(y, x)] {
            assert_eq!(rules().craft(&g, 3), None, "{why}");
        }
    }
}

/// 炼药锅在这一格。
const POT: IVec3 = IVec3::new(0, 64, 2);

/// 生存模式，手里是 `held`，对着 3 级水锅的顶面右键一次，再走一刻：物品的行为给玩家的东西是命令，下一刻才进物品栏。
fn wash(held: Stack) -> (Game, Flat) {
    let (mut g, mut w) = game(GameMode::Survival);
    w.0.insert(POT.to_array(), block("water_cauldron[level=3]"));
    g.inv.items[0] = Some(held);
    use_on(&mut g, &mut w, POT, IVec3::Y);
    tick(&mut g, &mut w);
    (g, w)
}

// vanilla-extra-banners / 在炼药锅里洗 / 洗掉一层
#[test]
fn washing_removes_the_top_layer() {
    let two = banner("white", 3, 2);
    let (g, w) = wash(two.clone());
    assert_eq!(at(&w, POT), block("water_cauldron[level=2]"));
    assert_eq!(at(&w, POT + IVec3::Y), AIR, "旗没有放下去");
    assert_eq!(g.inv.items[0], two.with(1), "手里剩 1 面 3 层的");
    let rest: Vec<Stack> = g.inv.items[1..].iter().flatten().cloned().collect();
    let [clean] = &rest[..] else { panic!("物品栏里应多一叠：{rest:?}") };
    assert_eq!((clean.name(), clean.count), ("white_banner", 1));
    assert!(layers(&clean) == some_layers(2), "留着最先的两层");
}

// vanilla-extra-banners / 在炼药锅里洗 / 没有图案
#[test]
fn blank_banner_is_not_washed() {
    let two = banner("white", 0, 2);
    let (g, w) = wash(two.clone());
    assert_eq!(at(&w, POT), block("water_cauldron[level=3]"));
    // `BannerBlock.canSurvive` 看下面那格 `isSolid`。锅没有另外指定，按碰撞箱算（`calculateSolid`），高一整格就是，所以立得住
    assert_eq!(reg().block(at(&w, POT + IVec3::Y)).name, "white_banner");
    assert_eq!(g.inv.items[0], two.with(1), "放下去一面");
    assert!(g.inv.items[1..].iter().all(Option::is_none), "没有别的旗帜进物品栏");
}

// vanilla-extra-banners / 头上的旗帜 / 不祥旗帜
#[test]
fn ominous_banner_looks() {
    setup();
    let s = ominous_banner().expect("取得到");
    assert_eq!(s.name(), "white_banner");
    let want = [
        ("rhombus", "cyan"),
        ("stripe_bottom", "light_gray"),
        ("stripe_center", "gray"),
        ("border", "light_gray"),
        ("stripe_middle", "black"),
        ("half_horizontal", "light_gray"),
        ("circle", "light_gray"),
        ("border", "black"),
    ];
    assert!(layers(&s) == want.map(|(p, c)| layer(&format!("minecraft:{p}"), c)), "{:?}", components::get(&s, PATTERNS));
    assert_eq!(components::get(&s, "minecraft:rarity"), Some(Tag::String("uncommon".into())));
    assert_eq!(hover_text(&s, false), [], "提示框里不列图案");
}
