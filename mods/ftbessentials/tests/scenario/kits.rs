//! 场景测试：能力 ftb-essentials 的「套件」（openspec 变更 ftb-essentials-mod，`specs/ftb-essentials/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；「补充」是规格场景以外、照 FTB Essentials 2101.1.10 的
//! `KitCommand`、`KitManager`、`InventoryUtil` 写的。指令走 `game::Game::command`，登录走 `Game::tick`。

use game::access::EditWorld;
use game::command::{Lines, RED};
use game::{Game, NoHost};
use glam::{DVec3, IVec3};
use modtest::RulesDir;
use sim::Blocks;
use sim::hooks::{Attachments, Env, build};
use sim::item::{Slot, Stack};
use sim::level::{BlockEntity, kind, slot_count};
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

/// `ChatFormatting.AQUA`、`YELLOW`、`GREEN`，聊天栏的写法。
const AQUA: u32 = 0xFF55_FFFF;
const YELLOW: u32 = 0xFFFF_FF55;
const GREEN: u32 = 0xFF55_FF55;

/// 单人玩家 `Player` 的离线 UUID：`OfflinePlayer:Player` 的 MD5 换上版本 3 的几位（另外用 md5sum 算的）。
const MY_ID: &str = "a01e3843-e521-3998-958a-f459800e4d11";

/// y < 64 是石头，其余是空气。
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
/// 两个不相邻的箱子的位置，都够得着。
const CHEST_A: IVec3 = IVec3::new(0, 64, 2);
const CHEST_B: IVec3 = IVec3::new(2, 64, 2);

/// 装着 ftbessentials 的一局：生存模式，允许作弊，物品栏是空的。
fn game() -> (Game, Flat) {
    modtest::install_test_mods_with(&[&ftbessentials::MOD]);
    let rules = RulesDir::new();
    let hooks = Arc::new(build(&[&ftbessentials::MOD], &Env { rules_dir: rules.path().to_path_buf() }).expect("建事件总线"));
    let mut g = Game::new(FEET, GameMode::Survival);
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks);
    g.player.flying = false;
    g.allow_commands = true;
    (g, Flat::default())
}

/// 存档再打开：只有随存档的附件和物品栏过得来，别的都是新的一局。
fn reopen(old: Game) -> Game {
    let (mut g, _) = game();
    let hooks = g.lv.hooks.clone();
    let back = |a: &Attachments| a.save().map_or_else(Attachments::default, |m| Attachments::load(&m, &hooks));
    g.lv.attachments = back(&old.lv.attachments);
    g.lv.shared.attachments = back(&old.lv.shared.attachments);
    g.player.attachments = back(&old.player.attachments);
    g.inv = old.inv;
    g
}

fn tick(g: &mut Game, w: &mut Flat) {
    g.tick(w, &mut NoHost::default());
}

/// 假翻译：键和参数用 `|` 接起来。
fn tr(key: &str, args: &[String]) -> String {
    std::iter::once(key).chain(args.iter().map(String::as_str)).collect::<Vec<_>>().join("|")
}

fn run(g: &mut Game, w: &mut Flat, line: &str) -> Lines {
    g.command(line, w, &tr)
}

/// 发一行指令，反馈应正好是这一行。
#[track_caller]
fn expect(g: &mut Game, w: &mut Flat, line: &str, text: &str, color: u32) {
    assert_eq!(run(g, w, line), [(text.to_string(), color)], "{line}");
}

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

/// 物品栏 36 格里一共有几个 `name`。
fn count(g: &Game, name: &str) -> u32 {
    g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| u32::from(s.count)).sum()
}

/// 清空物品栏。
fn clear(g: &mut Game) {
    g.inv = Default::default();
}

/// 用 3 个石头建套件，然后清空物品栏。`cooldown` 是名字后面的部分，可以是空的。
#[track_caller]
fn stone_kit(g: &mut Game, w: &mut Flat, name: &str, cooldown: &str) {
    clear(g);
    g.inv.items[0] = st("stone", 3);
    expect(g, w, format!("/kit create_from_player_inv {name} {cooldown}").trim_end(), &format!("ftbessentials.kit.created|{name}"), YELLOW);
    clear(g);
}

/// 放一个箱子，前几格是 `items`。
fn chest(g: &mut Game, w: &mut Flat, at: IVec3, items: &[Slot]) {
    let id = world::id_of("chest").expect("应有箱子");
    w.apply(&[(at.to_array(), id)]);
    let mut all = vec![None; slot_count(id)];
    assert_eq!(all.len(), 27, "前提：单个箱子 27 格");
    all[..items.len()].clone_from_slice(items);
    g.lv.restore(at, kind(id), BlockEntity { items: all, ..Default::default() });
}

/// 箱子里有东西的格子。
fn inside(g: &Game, at: IVec3) -> Vec<Stack> {
    g.lv.entities[&at].items.iter().flatten().cloned().collect()
}

/// 看着箱子的中间。
fn look_at(g: &mut Game, at: IVec3) {
    let eye = g.player.pos + DVec3::Y * f64::from(g.player.eye_height);
    let d = at.as_dvec3() + DVec3::new(0.5, 0.45, 0.5) - eye;
    g.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    g.player.x_rot = (-d.y).atan2(d.x.hypot(d.z)).to_degrees() as f32;
}

// ftb-essentials / 套件 / 建了再领
#[test]
fn 建了再领() {
    let (mut g, mut w) = game();
    // 不在快捷栏里：create_from_player_inv 看全部 36 格
    g.inv.items[20] = st("stone", 3);
    expect(&mut g, &mut w, "/kit create_from_player_inv a 5m", "ftbessentials.kit.created|a", YELLOW);
    assert_eq!(count(&g, "stone"), 3, "建套件不拿走东西");
    clear(&mut g);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    assert_eq!(count(&g, "stone"), 3);
    let again = run(&mut g, &mut w, "/give_me_kit a");
    assert_eq!(again.len(), 1, "{again:?}");
    // 剩余时间跟着墙上时钟走，只看键和名字
    assert!(again[0].0.starts_with("ftbessentials.kit.on_cooldown|a|"), "{again:?}");
    assert_eq!(again[0].1, RED);
    assert_eq!(count(&g, "stone"), 3, "第二次没有领到");
}

// ftb-essentials / 套件 / 没有权限领
#[test]
fn 没有权限领() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "");
    g.inv.items[4] = st("dirt", 7);
    let before = g.inv.items.clone();
    g.allow_commands = false;
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.no_permission|a", RED);
    assert_eq!(g.inv.items, before, "物品栏不变");
}

// ftb-essentials / 套件 / 物品栏满了
#[test]
fn 物品栏满了() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "");
    g.inv.items = std::array::from_fn::<_, 36, _>(|_| st("dirt", 64));
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    // 掉落物在这一刻结算时出现
    tick(&mut g, &mut w);
    assert_eq!(g.inv.items, std::array::from_fn::<_, 36, _>(|_| st("dirt", 64)), "物品栏不变");
    let dropped: Vec<_> = g.drops.list.iter().filter(|i| i.stack.name() == "stone").collect();
    assert_eq!(dropped.iter().map(|i| u32::from(i.stack.count)).sum::<u32>(), 3, "3 个石头都掉出来");
    for i in dropped {
        assert!(i.pos.distance(g.player.pos) < 2.0, "应掉在玩家旁边，实际 {:?}", i.pos);
    }
}

// ftb-essentials / 套件 / 从箱子建、放进箱子
#[test]
fn 从箱子建放进箱子() {
    let (mut g, mut w) = game();
    chest(&mut g, &mut w, CHEST_A, &[None, st("stone", 5)]);
    chest(&mut g, &mut w, CHEST_B, &[]);
    look_at(&mut g, CHEST_A);
    expect(&mut g, &mut w, "/kit create_from_block_inv b", "ftbessentials.kit.created|b", YELLOW);
    look_at(&mut g, CHEST_B);
    expect(&mut g, &mut w, "/kit put_in_block_inv b", "ftbessentials.kit.added_items|b", YELLOW);
    assert_eq!(inside(&g, CHEST_B), [st("stone", 5).unwrap()]);
    assert_eq!(inside(&g, CHEST_A), [st("stone", 5).unwrap()], "建套件不动原来的箱子");
}

// ftb-essentials / 套件 / 放不下
#[test]
fn 放不下() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "b", "");
    let full = std::array::from_fn::<_, 27, _>(|_| st("dirt", 64));
    chest(&mut g, &mut w, CHEST_A, &full);
    look_at(&mut g, CHEST_A);
    expect(&mut g, &mut w, "/kit put_in_block_inv b", "ftbessentials.kit.not_enough_space", RED);
    assert_eq!(g.lv.entities[&CHEST_A].items, full, "箱子不变");
}

// 补充（ftb-essentials / 套件 / 放不下）：第二叠放不下时，已经放进去的第一叠留在箱子里（`InventoryUtil.putItemsInInventory`）
#[test]
fn 放不下时放进去的留着() {
    let (mut g, mut w) = game();
    g.inv.items[0] = st("stone", 5);
    g.inv.items[1] = st("sand", 3);
    expect(&mut g, &mut w, "/kit create_from_player_inv b", "ftbessentials.kit.created|b", YELLOW);
    // 只空最后一格
    chest(&mut g, &mut w, CHEST_A, &std::array::from_fn::<_, 26, _>(|_| st("dirt", 64)));
    look_at(&mut g, CHEST_A);
    expect(&mut g, &mut w, "/kit put_in_block_inv b", "ftbessentials.kit.not_enough_space", RED);
    let items = &g.lv.entities[&CHEST_A].items;
    assert_eq!(items[..26], std::array::from_fn::<_, 26, _>(|_| st("dirt", 64)));
    assert_eq!(items[26], st("stone", 5), "石头已经放进去了");
}

// ftb-essentials / 套件 / 清冷却
#[test]
fn 清冷却() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "*");
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.one_time_only|a|Player", RED);
    assert_eq!(count(&g, "stone"), 3);
    expect(&mut g, &mut w, "/kit reset_cooldown a", "ftbessentials.kit.cooldown_reset_all|a", YELLOW);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    assert_eq!(count(&g, "stone"), 6, "又领到一份");
}

// 补充（ftb-essentials / 套件 / 清冷却）：按 UUID 清，自己的成功，不认识的报错、不清
#[test]
fn 按_uuid_清冷却() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "*");
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    let other = "00000000-0000-0000-0000-000000000001";
    expect(&mut g, &mut w, &format!("/kit reset_cooldown a {other}"), &format!("ftbessentials.unknown_player_id|{other}"), RED);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.one_time_only|a|Player", RED);
    expect(&mut g, &mut w, &format!("/kit reset_cooldown a {MY_ID}"), &format!("ftbessentials.kit.cooldown_reset|a|{MY_ID}"), YELLOW);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    assert_eq!(count(&g, "stone"), 6);
}

// ftb-essentials / 套件 / 时长写错
#[test]
fn 时长写错() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "5m");
    let before = run(&mut g, &mut w, "/kit show a");
    assert!(before.contains(&("  ftbessentials.kit.cooldown|5 minutes".to_string(), AQUA)), "前提：冷却是 5 分钟，实际 {before:?}");
    expect(&mut g, &mut w, "/kit cooldown a 5x", "ftbessentials.duration.expected_format", RED);
    assert_eq!(run(&mut g, &mut w, "/kit show a"), before, "冷却不变");
    // 建的时候写错：不建
    g.inv.items[0] = st("stone", 1);
    expect(&mut g, &mut w, "/kit create_from_player_inv c 5x", "ftbessentials.duration.expected_format", RED);
    expect(&mut g, &mut w, "/kit show c", "ftbessentials.kit.no_such_kit|c", RED);
}

// 补充（ftb-essentials / 套件）：时长的五种单位、小数、`*`
#[test]
fn 时长的写法() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "");
    let want = [
        ("30s", "30 seconds"),
        ("5m", "5 minutes"),
        ("1.5h", "1 hour and 30 minutes"),
        ("2d", "2 days"),
        ("1w", "7 days"),
        ("*", "ftbessentials.kit.one_time"),
        ("* (once only)", "ftbessentials.kit.one_time"),
    ];
    for (time, shown) in want {
        expect(&mut g, &mut w, &format!("/kit cooldown a {time}"), &format!("ftbessentials.kit.cooldown_modified|a|{shown}"), YELLOW);
    }
}

// ftb-essentials / 套件 / 登录时自动发
#[test]
fn 登录时自动发() {
    let (mut g, mut w) = game();
    // 这一局的登录先过去，免得和后面混在一起
    tick(&mut g, &mut w);
    stone_kit(&mut g, &mut w, "a", "*");
    expect(&mut g, &mut w, "/kit set_autogrant a true", "ftbessentials.kit.autogrant_modified|a|true", YELLOW);
    tick(&mut g, &mut w);
    assert_eq!(count(&g, "stone"), 0, "前提：还没重新打开，没有发");
    for nth in ["第一次", "第二次"] {
        g = reopen(g);
        for _ in 0..3 {
            tick(&mut g, &mut w);
        }
        assert_eq!(count(&g, "stone"), 3, "{nth}打开以后");
        assert!(g.cmd.chat.is_empty() && g.hands_on.note.is_none(), "{nth}打开不应有报错：{:?} {:?}", g.cmd.chat, g.hands_on.note);
    }
    assert!(g.drops.list.is_empty(), "也没有掉在地上");
}

// 补充（ftb-essentials / 套件）：套件和领取时间随存档
#[test]
fn 套件和领取时间随存档() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "*");
    stone_kit(&mut g, &mut w, "b", "1h");
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    let shown = ["/kit list", "/kit show a", "/kit show b"].map(|c| run(&mut g, &mut w, c));
    let mut g = reopen(g);
    assert_eq!(["/kit list", "/kit show a", "/kit show b"].map(|c| run(&mut g, &mut w, c)), shown);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.one_time_only|a|Player", RED);
    expect(&mut g, &mut w, "/give_me_kit b", "ftbessentials.kit.gave_to_players|b|1", YELLOW);
    assert_eq!(count(&g, "stone"), 6);
}

// 补充（ftb-essentials / 套件）：删套件清掉领取时间，同名重建能再领
#[test]
fn 删了重建能再领() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "*");
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    expect(&mut g, &mut w, "/kit delete a", "ftbessentials.kit.deleted|a", YELLOW);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.no_such_kit|a", RED);
    expect(&mut g, &mut w, "/kit delete a", "ftbessentials.kit.no_such_kit|a", RED);
    stone_kit(&mut g, &mut w, "a", "*");
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    assert_eq!(count(&g, "stone"), 3);
}

// 补充（ftb-essentials / 套件）：`/kit show` 的各行（`KitCommand.showKit`）
#[test]
fn 看套件() {
    let (mut g, mut w) = game();
    g.inv.items[0] = st("stone", 3);
    g.inv.items[30] = st("dirt", 64);
    expect(&mut g, &mut w, "/kit create_from_player_inv a", "ftbessentials.kit.created|a", YELLOW);
    // 冷却那一行、有没有自动发那一行会变，别的不变
    let want = |cooldown: &str, auto: bool| {
        let mut v = vec![("-".repeat(40), GREEN), ("ftbessentials.kit_name|a".to_string(), AQUA), (format!("  {cooldown}"), AQUA)];
        if auto {
            v.push(("  ftbessentials.kit.autogranted".to_string(), AQUA));
        }
        v.push(("  ftbessentials.kit.items".to_string(), AQUA));
        v.push(("  • 3 x [stone]".to_string(), YELLOW));
        v.push(("  • 64 x [dirt]".to_string(), YELLOW));
        v
    };
    assert_eq!(run(&mut g, &mut w, "/kit show a"), want("ftbessentials.kit.cooldown.none", false));
    run(&mut g, &mut w, "/kit cooldown a 90m");
    run(&mut g, &mut w, "/kit set_autogrant a true");
    assert_eq!(run(&mut g, &mut w, "/kit show a"), want("ftbessentials.kit.cooldown|1 hour and 30 minutes", true));
    run(&mut g, &mut w, "/kit cooldown a *");
    run(&mut g, &mut w, "/kit set_autogrant a false");
    assert_eq!(run(&mut g, &mut w, "/kit show a"), want("ftbessentials.kit.one_time", false));
}

// 补充（ftb-essentials / 套件）：`/kit list` 先说几个，再按名字排
#[test]
fn 列套件按名字排() {
    let (mut g, mut w) = game();
    expect(&mut g, &mut w, "/kit list", "ftbessentials.kit.count|0", AQUA);
    for name in ["zeta", "alpha", "mid"] {
        stone_kit(&mut g, &mut w, name, "");
    }
    let want = [("ftbessentials.kit.count|3", AQUA), ("• alpha", YELLOW), ("• mid", YELLOW), ("• zeta", YELLOW)];
    assert_eq!(run(&mut g, &mut w, "/kit list"), want.map(|(s, c)| (s.to_string(), c)));
}

// 补充（ftb-essentials / 套件）：`create_from_player_hotbar` 只取前 9 格
#[test]
fn 快捷栏只取九格() {
    let (mut g, mut w) = game();
    g.inv.items[9] = st("dirt", 2);
    g.inv.items[35] = st("sand", 4);
    expect(&mut g, &mut w, "/kit create_from_player_hotbar a", "ftbessentials.kit.no_items", RED);
    g.inv.items[0] = st("stone", 1);
    g.inv.items[8] = st("stone", 3);
    expect(&mut g, &mut w, "/kit create_from_player_hotbar a", "ftbessentials.kit.created|a", YELLOW);
    clear(&mut g);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    assert_eq!(["stone", "dirt", "sand"].map(|n| count(&g, n)), [4, 0, 0]);
}

// 补充（ftb-essentials / 套件）：空的报 no_items（盔甲、副手不算在 36 格里），没建出来
#[test]
fn 空的不能建() {
    let (mut g, mut w) = game();
    g.inv.offhand = st("stone", 1);
    expect(&mut g, &mut w, "/kit create_from_player_inv a", "ftbessentials.kit.no_items", RED);
    chest(&mut g, &mut w, CHEST_A, &[]);
    look_at(&mut g, CHEST_A);
    expect(&mut g, &mut w, "/kit create_from_block_inv a", "ftbessentials.kit.no_items", RED);
    expect(&mut g, &mut w, "/kit list", "ftbessentials.kit.count|0", AQUA);
}

// 补充（ftb-essentials / 套件）：重名报 already_exists，原来的不变
#[test]
fn 重名不能建() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "5m");
    let before = run(&mut g, &mut w, "/kit show a");
    g.inv.items[0] = st("dirt", 9);
    chest(&mut g, &mut w, CHEST_A, &[st("sand", 9)]);
    look_at(&mut g, CHEST_A);
    for how in ["create_from_player_inv", "create_from_player_hotbar", "create_from_block_inv"] {
        expect(&mut g, &mut w, &format!("/kit {how} a"), "ftbessentials.kit.already_exists|a", RED);
    }
    assert_eq!(run(&mut g, &mut w, "/kit show a"), before);
}

// 补充（ftb-essentials / 套件）：没看着方块；最远 5.5 格（`BlockUtil.getFocusedBlock(player, 5.5)`）
#[test]
fn 没看着方块() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "");
    let miss = |g: &mut Game, w: &mut Flat| {
        for cmd in ["/kit create_from_block_inv b", "/kit put_in_block_inv a"] {
            expect(g, w, cmd, "ftbessentials.kit.not_looking_at_block", RED);
        }
    };
    g.player.x_rot = -90.0;
    miss(&mut g, &mut w);
    // 平着往 +z 看：眼睛在 z = 0.5，箱子朝这边的面比格子边缩进 1/16
    (g.player.y_rot, g.player.x_rot) = (0.0, 0.0);
    chest(&mut g, &mut w, IVec3::new(0, 65, 6), &[]);
    miss(&mut g, &mut w);
    chest(&mut g, &mut w, IVec3::new(0, 65, 5), &[]);
    expect(&mut g, &mut w, "/kit put_in_block_inv a", "ftbessentials.kit.added_items|a", YELLOW);
}

// 补充（ftb-essentials / 套件）：看着没有格子的方块，建是空的，放是 command.failed（原件抛异常）
#[test]
fn 看着没有格子的方块() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "");
    // 脚下的石头
    g.player.x_rot = 90.0;
    expect(&mut g, &mut w, "/kit create_from_block_inv b", "ftbessentials.kit.no_items", RED);
    expect(&mut g, &mut w, "/kit put_in_block_inv a", "command.failed", RED);
}

// 补充（ftb-essentials / 套件）：`/kit give` 给选到的玩家，和 `/give_me_kit` 用同一份领取时间
#[test]
fn 给玩家() {
    let (mut g, mut w) = game();
    stone_kit(&mut g, &mut w, "a", "*");
    expect(&mut g, &mut w, "/kit give @s a", "ftbessentials.kit.gave_to_players|a|1", YELLOW);
    assert_eq!(count(&g, "stone"), 3);
    expect(&mut g, &mut w, "/give_me_kit a", "ftbessentials.kit.one_time_only|a|Player", RED);
    assert_eq!(count(&g, "stone"), 3);
}
