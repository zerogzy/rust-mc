//! 场景测试：`/bossbar`、`execute store … bossbar`、`/stopwatch`、`execute if|unless stopwatch`（openspec 变更 commands-display，
//! `specs/commands-display/spec.md` 的「血条命令」「秒表命令」「状态随存档」）。
//!
//! 命令都从 `Game::command` 发，外面套一层 `execute store`，成没成、返回几从记分板读；反馈用假翻译，得到 `键(参数, 参数)`。
//! 期望值照原版 26.3 的 `BossBarCommands`、`CustomBossEvent`、`StopwatchCommand`、`Stopwatch`、`ExecuteCommand`。
//! 秒表按真实时间走，这里不等：已经走了多久写进存档的 json 再读回来，断言的上限加上测试自己花掉的时间。

use game::Game;
use game::access::EditWorld;
use game::command::{RED, WHITE};
use glam::DVec3;
use serde_json::{Value, json};
use sim::Blocks;
use sim::commands::Commands;
use sim::commands::display::{BAR_COLORS, BAR_STYLES, BossBar};
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;
use std::collections::HashMap;
use std::time::Instant;
use world::{AIR, BlockId, STONE};

// ---------------- 游戏和命令 ----------------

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

/// 生存玩家站在 (0.5, 64, 0.5)，允许命令。
fn start() -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.flying = false;
    g.player.on_ground = true;
    g.spawned = true;
    g.allow_commands = true;
    g.cmd.engine = Commands::new(None, &g.lv.hooks);
    let mut w = Flat::default();
    plain(&mut g, &mut w, "scoreboard objectives add t dummy");
    (g, w)
}

/// 假翻译：`键(参数, 参数)`，没有参数时只有键。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
}

/// 发一行准备用的命令，要成功。
fn plain(g: &mut Game, w: &mut Flat, line: &str) {
    let lines = g.command(&format!("/{line}"), w, &tr);
    assert!(!lines.is_empty() && lines.iter().all(|l| l.1 == WHITE), "{line}：{lines:?}");
}

/// 命令没跑到时记分板上留着的数。
const UNSET: i32 = -777;

/// 发一行命令：(成没成，没跑起来是 None；返回几；反馈)。
fn run(g: &mut Game, w: &mut Flat, line: &str) -> (Option<bool>, i32, Vec<(String, u32)>) {
    for holder in ["ok", "value"] {
        plain(g, w, &format!("scoreboard players set {holder} t {UNSET}"));
    }
    let lines = g.command(&format!("/execute store success score ok t store result score value t run {line}"), w, &tr);
    let score = |holder: &str| g.cmd.engine.scoreboard.get(holder, "t").expect("前面设过分数");
    let done = match score("ok") {
        UNSET => None,
        v => Some(v != 0),
    };
    (done, score("value"), lines)
}

/// 要成功、只有一行反馈：(返回几, 反馈)。
fn ok(g: &mut Game, w: &mut Flat, line: &str) -> (i32, String) {
    let (done, value, lines) = run(g, w, line);
    assert_eq!(done, Some(true), "{line} 应成功：{lines:?}");
    let [(text, WHITE)] = &lines[..] else { panic!("{line} 应只有一行白字：{lines:?}") };
    (value, text.clone())
}

/// 要执行时报错、只有一行反馈：报的什么。
fn fail(g: &mut Game, w: &mut Flat, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (Some(false), 0), "{line} 应报错：{lines:?}");
    let [(text, RED)] = &lines[..] else { panic!("{line} 应只有一行红字：{lines:?}") };
    text.clone()
}

/// 要解析就不过：报的什么（不带参数）。
fn bad(g: &mut Game, w: &mut Flat, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (None, UNSET), "{line} 应解析不过：{lines:?}");
    assert_eq!(lines[0].1, RED);
    lines[0].0.split('(').next().unwrap().to_string()
}

/// `(返回几, 反馈)`，和 [`ok`] 的结果比。
fn said(n: i32, text: &str) -> (i32, String) {
    (n, text.to_string())
}

/// 这几条命令 0 级、1 级都用不了，不允许作弊的世界里也用不了，2 级能用。
fn needs_gamemaster(lines: &[&str]) {
    let (mut g, mut w) = start();
    for line in lines {
        for level in [PermissionLevel::All, PermissionLevel::Moderators] {
            let e = g.execute(line, level, &mut w).error.unwrap_or_else(|| panic!("{line} 权限不够不该能用"));
            assert_eq!(e.key(), Some("command.unknown.command"), "{line}");
        }
        g.allow_commands = false;
        let lines = g.command(&format!("/{line}"), &mut w, &tr);
        assert_eq!(lines[0], ("command.unknown.command".to_string(), RED), "{line}");
        g.allow_commands = true;
        let e = g.execute(line, PermissionLevel::Gamemasters, &mut w).error;
        assert!(e.is_none(), "{line} 2 级权限应能用：{e:?}");
    }
}

// ---------------- 存档 ----------------

fn save(g: &Game) -> Value {
    g.cmd.engine.save(&[], &[], g.lv.time)
}

/// 换一个新引擎，读这份存档；中间过一遍文字，和写进文件一样。
fn load(g: &mut Game, saved: &Value) {
    let saved: Value = serde_json::from_str(&saved.to_string()).expect("存档应是合法的 json");
    g.cmd.engine = Commands::new(None, &g.lv.hooks);
    g.cmd.engine.restore(&saved, &[], &[], g.lv.time);
}

/// 让秒表 `id` 已经走了这么多毫秒，返回从什么时候算起。
fn elapse(g: &mut Game, id: &str, ms: i64) -> Instant {
    let mut saved = save(g);
    let old = &mut saved["display"]["stopwatches"][id];
    assert!(old.is_i64(), "前提：存档里有秒表 {id}，记的是毫秒数：{old}");
    *old = json!(ms);
    let from = Instant::now();
    load(g, &saved);
    from
}

/// 秒表走了多少毫秒：从 `base` 起，再加上 `from` 以来真实过去的时间。
fn assert_elapsed(got: i64, base: i64, from: Instant) {
    let spent = from.elapsed().as_millis() as i64;
    // 秒数乘 1000 再取整，浮点误差最多少 1；开头和结尾各取整一次，最多多 1
    assert!((base - 1..=base + spent + 1).contains(&got), "秒表走了 {got} 毫秒，应在 {base} 和 {} 之间", base + spent);
}

fn millis(g: &mut Game, w: &mut Flat, id: &str) -> i64 {
    ok(g, w, &format!("stopwatch query {id} 1000")).0 as i64
}

// ---------------- 血条 ----------------

/// 建一条给玩家看的血条 `rmc:a`，名字是「甲」。
fn with_bar() -> (Game, Flat) {
    let (mut g, mut w) = start();
    plain(&mut g, &mut w, "bossbar add rmc:a \"甲\"");
    plain(&mut g, &mut w, "bossbar set rmc:a players @s");
    (g, w)
}

/// 各段字和颜色。
fn colored(t: &sim::text::Text) -> Vec<(String, Option<u32>)> {
    t.runs(&|key, _| key.to_string()).into_iter().map(|(s, style)| (s, style.color)).collect()
}

/// 玩家看得见的那一条。
fn seen(g: &Game) -> BossBar {
    let bars: Vec<&BossBar> = g.cmd.engine.boss_bars().collect();
    let [one] = bars[..] else { panic!("应正好看得见一条血条：{bars:?}") };
    one.clone()
}

fn visible_bars(g: &Game) -> usize {
    g.cmd.engine.boss_bars().count()
}

/// 血条 `id` 的这一项是几。
fn get(g: &mut Game, w: &mut Flat, id: &str, what: &str) -> i32 {
    ok(g, w, &format!("bossbar get {id} {what}")).0
}

// commands-display / 血条命令 / 权限（2 级）
#[test]
fn bossbar_needs_gamemaster_level() {
    needs_gamemaster(&["bossbar list", "bossbar add rmc:a \"甲\"", "bossbar set rmc:a value 5", "bossbar get rmc:a value", "bossbar remove rmc:a"]);
}

// commands-display / 血条命令 / 新建
#[test]
fn bossbar_add_has_vanilla_defaults() {
    let (mut g, mut w) = start();
    assert_eq!(ok(&mut g, &mut w, "bossbar list"), said(0, "commands.bossbar.list.bars.none"));
    assert_eq!(ok(&mut g, &mut w, "bossbar add rmc:a \"名字\""), said(1, "commands.bossbar.create.success([名字])"));
    assert_eq!(ok(&mut g, &mut w, "bossbar list"), said(1, "commands.bossbar.list.bars.some(1, [名字])"));
    assert_eq!(ok(&mut g, &mut w, "bossbar get rmc:a max"), said(100, "commands.bossbar.get.max([名字], 100)"));
    assert_eq!(ok(&mut g, &mut w, "bossbar get rmc:a value"), said(0, "commands.bossbar.get.value([名字], 0)"));
    assert_eq!(ok(&mut g, &mut w, "bossbar get rmc:a visible"), said(1, "commands.bossbar.get.visible.visible([名字])"));
    assert_eq!(ok(&mut g, &mut w, "bossbar get rmc:a players"), said(0, "commands.bossbar.get.players.none([名字])"));
    assert_eq!(visible_bars(&g), 0, "还没给谁看");
    plain(&mut g, &mut w, "bossbar set rmc:a players @s");
    let b = seen(&g);
    assert_eq!((b.id.as_str(), BAR_COLORS[b.color].0, BAR_STYLES[b.style], b.progress()), ("rmc:a", "white", "progress", 0.0));
}

// commands-display / 血条命令 / 新建（返回现在一共几条；没写命名空间的是 minecraft；名字是解析好的文字组件）
#[test]
fn bossbar_add_counts_and_resolves() {
    let (mut g, mut w) = with_bar();
    plain(&mut g, &mut w, "scoreboard players set seven t 7");
    let line = r#"bossbar add b [{"text":"第","color":"red"},{"score":{"name":"seven","objective":"t"}}]"#;
    assert_eq!(ok(&mut g, &mut w, line), said(2, "commands.bossbar.create.success([第7])"));
    assert_eq!(ok(&mut g, &mut w, "bossbar get minecraft:b max").0, 100);
    // 原版是 HashMap，次序不定
    let (n, shown) = ok(&mut g, &mut w, "bossbar list");
    assert_eq!(n, 2);
    let either = ["[甲], [第7]", "[第7], [甲]"].map(|l| format!("commands.bossbar.list.bars.some(2, {l})"));
    assert!(either.contains(&shown), "{shown}");
    // 分数以后再变，名字不变
    plain(&mut g, &mut w, "scoreboard players set seven t 8");
    assert_eq!(ok(&mut g, &mut w, "bossbar get b value").1, "commands.bossbar.get.value([第7], 0)");
}

// commands-display / 血条命令 / 重名
#[test]
fn bossbar_add_rejects_duplicates() {
    let (mut g, mut w) = with_bar();
    plain(&mut g, &mut w, "bossbar set rmc:a value 30");
    let before = seen(&g);
    assert_eq!(fail(&mut g, &mut w, "bossbar add rmc:a \"别的\""), "commands.bossbar.create.failed(rmc:a)");
    assert_eq!(seen(&g), before, "原来那条不该变");
    assert_eq!(ok(&mut g, &mut w, "bossbar list").0, 1);
}

// commands-display / 血条命令 / 没有这条
#[test]
fn bossbar_unknown_id() {
    let (mut g, mut w) = with_bar();
    for tail in [
        "set rmc:none name \"乙\"",
        "set rmc:none color red",
        "set rmc:none style notched_6",
        "set rmc:none value 5",
        "set rmc:none max 5",
        "set rmc:none visible false",
        "set rmc:none players @s",
        "set rmc:none players",
        "get rmc:none value",
        "get rmc:none max",
        "get rmc:none visible",
        "get rmc:none players",
        "remove rmc:none",
    ] {
        assert_eq!(fail(&mut g, &mut w, &format!("bossbar {tail}")), "commands.bossbar.unknown(rmc:none)", "{tail}");
    }
    assert_eq!(ok(&mut g, &mut w, "bossbar list").0, 1);
}

// commands-display / 血条命令 / 改值和上限
#[test]
fn bossbar_set_value_and_max() {
    let (mut g, mut w) = with_bar();
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a max 20"), said(20, "commands.bossbar.set.max.success([甲], 20)"));
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a value 5"), said(5, "commands.bossbar.set.value.success([甲], 5)"));
    assert_eq!(seen(&g).progress(), 0.25);
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a value 5"), "commands.bossbar.set.value.unchanged");
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a max 20"), "commands.bossbar.set.max.unchanged");
    assert_eq!((get(&mut g, &mut w, "rmc:a", "value"), get(&mut g, &mut w, "rmc:a", "max")), (5, 20));
}

// commands-display / 血条命令 / 改值和上限（值能超过上限：值照留着，画满；`CustomBossEvent.setValue`、`setMax`）
#[test]
fn bossbar_value_may_exceed_max() {
    let (mut g, mut w) = with_bar();
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a value 500").0, 500);
    assert_eq!((get(&mut g, &mut w, "rmc:a", "value"), seen(&g).progress()), (500, 1.0));
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a max 1000").0, 1000);
    assert_eq!((get(&mut g, &mut w, "rmc:a", "value"), seen(&g).progress()), (500, 0.5));
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a max 1").0, 1);
    assert_eq!((get(&mut g, &mut w, "rmc:a", "value"), seen(&g).progress()), (500, 1.0));
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a value 0").0, 0);
    assert_eq!(seen(&g).progress(), 0.0);
}

// commands-display / 血条命令 / 参数不对（越界、不认识的词、不是玩家）
#[test]
fn bossbar_rejects_bad_arguments() {
    let (mut g, mut w) = with_bar();
    let before = seen(&g);
    for (tail, key) in [
        ("set rmc:a value -1", "argument.integer.low"),
        ("set rmc:a max 0", "argument.integer.low"),
        ("set rmc:a value 2147483648", "parsing.int.invalid"),
        ("set rmc:a value 1.5", "parsing.int.invalid"),
        ("set rmc:a visible maybe", "parsing.bool.invalid"),
        ("set rmc:a color orange", "command.unknown.argument"),
        ("set rmc:a style notched_7", "command.unknown.argument"),
        ("set rmc:a players @e", "argument.player.entities"),
        ("add rmc:b", "command.unknown.command"),
        ("add rmc:b:c \"乙\"", "argument.id.invalid"),
    ] {
        assert_eq!(bad(&mut g, &mut w, &format!("bossbar {tail}")), key, "{tail}");
    }
    assert_eq!(seen(&g), before);
    assert_eq!(ok(&mut g, &mut w, "bossbar list").0, 1);
}

// commands-display / 血条命令 / 改样子（颜色）
#[test]
fn bossbar_set_color() {
    let (mut g, mut w) = with_bar();
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a color white"), "commands.bossbar.set.color.unchanged", "新建的是白色");
    for color in ["pink", "blue", "red", "green", "yellow", "purple", "white"] {
        let line = format!("bossbar set rmc:a color {color}");
        assert_eq!(ok(&mut g, &mut w, &line), said(0, "commands.bossbar.set.color.success([甲])"), "{color}");
        assert_eq!(BAR_COLORS[seen(&g).color].0, color);
        assert_eq!(fail(&mut g, &mut w, &line), "commands.bossbar.set.color.unchanged", "{color}");
    }
}

// commands-display / 血条命令 / 改样子（分几段）
#[test]
fn bossbar_set_style() {
    let (mut g, mut w) = with_bar();
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a style progress"), "commands.bossbar.set.style.unchanged", "新建的不分段");
    for style in ["notched_6", "notched_10", "notched_12", "notched_20", "progress"] {
        let line = format!("bossbar set rmc:a style {style}");
        assert_eq!(ok(&mut g, &mut w, &line), said(0, "commands.bossbar.set.style.success([甲])"), "{style}");
        assert_eq!(BAR_STYLES[seen(&g).style], style);
        assert_eq!(fail(&mut g, &mut w, &line), "commands.bossbar.set.style.unchanged", "{style}");
    }
}

// commands-display / 血条命令 / 改样子（名字；只有颜色不同也算变了）
#[test]
fn bossbar_set_name() {
    let (mut g, mut w) = with_bar();
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a name \"甲\""), "commands.bossbar.set.name.unchanged");
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a name \"乙\""), said(0, "commands.bossbar.set.name.success([乙])"));
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a name \"乙\""), "commands.bossbar.set.name.unchanged");
    let red = r#"bossbar set rmc:a name {"text":"乙","color":"red"}"#;
    assert_eq!(ok(&mut g, &mut w, red), said(0, "commands.bossbar.set.name.success([乙])"));
    assert_eq!(colored(&seen(&g).name), [("乙".to_string(), Some(0xFF_5555))]);
    assert_eq!(fail(&mut g, &mut w, red), "commands.bossbar.set.name.unchanged");
}

// commands-display / 血条命令 / 改样子（可见）；画血条 / 藏起来
#[test]
fn bossbar_set_visible() {
    let (mut g, mut w) = with_bar();
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a visible true"), "commands.bossbar.set.visibility.unchanged.visible");
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a visible false"), said(0, "commands.bossbar.set.visible.success.hidden([甲])"));
    assert_eq!(visible_bars(&g), 0, "藏起来了");
    assert_eq!(ok(&mut g, &mut w, "bossbar get rmc:a visible"), said(0, "commands.bossbar.get.visible.hidden([甲])"));
    assert_eq!(get(&mut g, &mut w, "rmc:a", "players"), 1, "名单还在");
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a visible false"), "commands.bossbar.set.visibility.unchanged.hidden");
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a visible true"), said(0, "commands.bossbar.set.visible.success.visible([甲])"));
    assert_eq!(visible_bars(&g), 1);
}

// commands-display / 血条命令 / 给谁看
#[test]
fn bossbar_set_players() {
    let (mut g, mut w) = start();
    plain(&mut g, &mut w, "bossbar add rmc:a \"甲\"");
    let (none, same) = ("commands.bossbar.set.players.success.none([甲])", "commands.bossbar.set.players.unchanged");
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a players"), same, "本来就没有人");
    let some = said(1, "commands.bossbar.set.players.success.some([甲], 1, Player)");
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a players @s"), some);
    assert_eq!(visible_bars(&g), 1);
    assert_eq!(ok(&mut g, &mut w, "bossbar get rmc:a players"), said(1, "commands.bossbar.get.players.some([甲], 1, Player)"));
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a players @a"), same);
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a players"), said(0, none));
    assert_eq!(visible_bars(&g), 0);
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a players"), same);
    // 一个也没选到不是错，等于谁也不给（`getOptionalPlayers`）
    plain(&mut g, &mut w, "bossbar set rmc:a players @s");
    assert_eq!(ok(&mut g, &mut w, "bossbar set rmc:a players @a[tag=none]"), said(0, none));
    assert_eq!(fail(&mut g, &mut w, "bossbar set rmc:a players @a[tag=none]"), same);
}

// commands-display / 血条命令 / 删掉
#[test]
fn bossbar_remove() {
    let (mut g, mut w) = with_bar();
    plain(&mut g, &mut w, "bossbar add rmc:b \"乙\"");
    assert_eq!(ok(&mut g, &mut w, "bossbar remove rmc:a"), said(1, "commands.bossbar.remove.success([甲])"));
    assert_eq!(visible_bars(&g), 0, "删掉的不再显示");
    assert_eq!(ok(&mut g, &mut w, "bossbar list"), said(1, "commands.bossbar.list.bars.some(1, [乙])"));
    assert_eq!(fail(&mut g, &mut w, "bossbar remove rmc:a"), "commands.bossbar.unknown(rmc:a)");
    assert_eq!(ok(&mut g, &mut w, "bossbar remove rmc:b"), said(0, "commands.bossbar.remove.success([乙])"));
}

// commands-display / 血条命令 / 存进血条
#[test]
fn store_into_bossbar() {
    let (mut g, mut w) = with_bar();
    plain(&mut g, &mut w, "scoreboard players set seven t 7");
    let get_seven = "scoreboard players get seven t";
    plain(&mut g, &mut w, &format!("execute store result bossbar rmc:a value run {get_seven}"));
    assert_eq!((get(&mut g, &mut w, "rmc:a", "value"), get(&mut g, &mut w, "rmc:a", "max")), (7, 100));
    plain(&mut g, &mut w, &format!("execute store result bossbar rmc:a max run {get_seven}"));
    assert_eq!((get(&mut g, &mut w, "rmc:a", "value"), get(&mut g, &mut w, "rmc:a", "max")), (7, 7));
    // 和现在一样也照存，不报 unchanged
    plain(&mut g, &mut w, &format!("execute store result bossbar rmc:a value run {get_seven}"));
    assert_eq!(get(&mut g, &mut w, "rmc:a", "value"), 7);
    // `store success` 存成没成
    plain(&mut g, &mut w, &format!("execute store success bossbar rmc:a value run {get_seven}"));
    assert_eq!(get(&mut g, &mut w, "rmc:a", "value"), 1);
    // 里面的命令报错时存 0
    for what in ["success", "result"] {
        plain(&mut g, &mut w, "bossbar set rmc:a value 5");
        let o = g.execute(&format!("execute store {what} bossbar rmc:a value run bossbar get rmc:none value"), PermissionLevel::Owners, &mut w);
        assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some("commands.bossbar.unknown"));
        assert_eq!(get(&mut g, &mut w, "rmc:a", "value"), 0, "store {what}");
    }
}

// commands-display / 血条命令 / 存进血条（没有这条血条：里面的命令不执行）
#[test]
fn store_into_unknown_bossbar() {
    let (mut g, mut w) = start();
    for slot in ["value", "max"] {
        let o = g.execute(&format!("execute store result bossbar rmc:none {slot} run scoreboard players set x t 1"), PermissionLevel::Owners, &mut w);
        let e = o.error.expect("没有这条血条应报错");
        assert_eq!((e.key(), e.args()), (Some("commands.bossbar.unknown"), &["rmc:none".to_string()][..]), "{slot}");
        assert_eq!(g.cmd.engine.scoreboard.get("x", "t"), None, "{slot}：里面的命令不该执行");
    }
}

// ---------------- 秒表 ----------------

fn with_watch() -> (Game, Flat) {
    let (mut g, mut w) = start();
    plain(&mut g, &mut w, "stopwatch create rmc:t");
    (g, w)
}

// commands-display / 秒表命令 / 权限（2 级）
#[test]
fn stopwatch_needs_gamemaster_level() {
    needs_gamemaster(&["stopwatch create rmc:t", "stopwatch query rmc:t", "stopwatch restart rmc:t", "stopwatch remove rmc:t"]);
}

// commands-display / 秒表命令 / 查询
#[test]
fn stopwatch_query() {
    let (mut g, mut w) = with_watch();
    let from = elapse(&mut g, "rmc:t", 2500);
    let (n, shown) = ok(&mut g, &mut w, "stopwatch query rmc:t");
    // 反馈里是没乘倍数的秒数
    let args = shown.strip_prefix("commands.stopwatch.query(rmc:t, ").and_then(|s| s.strip_suffix(')'));
    let seconds: f64 = args.and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("反馈里应有秒数：{shown}"));
    assert_eq!(n, seconds as i32, "返回的是秒数去掉小数：{shown}");
    assert_elapsed((seconds * 1000.0).round() as i64, 2500, from);
    assert_elapsed(millis(&mut g, &mut w, "rmc:t"), 2500, from);
}

// commands-display / 秒表命令 / 查询（倍数可以是小数、0；取整朝 0）
#[test]
fn stopwatch_query_scale() {
    let (mut g, mut w) = with_watch();
    // 走了 1000 秒，下面几个数都离进位还有几百秒
    elapse(&mut g, "rmc:t", 1_000_000);
    for (scale, want) in [("0.0015", 1), ("0", 0), ("-0.0015", -1)] {
        assert_eq!(ok(&mut g, &mut w, &format!("stopwatch query rmc:t {scale}")).0, want, "倍数 {scale}");
    }
    assert_eq!(bad(&mut g, &mut w, "stopwatch query rmc:t fast"), "parsing.double.expected");
}

// commands-display / 秒表命令 / 不受游戏刻和 `/tick` 影响（需求正文）
#[test]
fn stopwatch_ignores_game_ticks() {
    let (mut g, mut w) = with_watch();
    let from = elapse(&mut g, "rmc:t", 3000);
    for _ in 0..200 {
        g.tick(&mut w, &mut game::NoHost::default());
    }
    // 200 刻是 10 秒，秒表只多了真实过去的那一点
    assert_elapsed(millis(&mut g, &mut w, "rmc:t"), 3000, from);
    plain(&mut g, &mut w, "tick freeze");
    assert_elapsed(millis(&mut g, &mut w, "rmc:t"), 3000, from);
}

// commands-display / 秒表命令 / 重来
#[test]
fn stopwatch_restart() {
    let (mut g, mut w) = with_watch();
    elapse(&mut g, "rmc:t", 3_000_000);
    let from = Instant::now();
    assert_eq!(ok(&mut g, &mut w, "stopwatch restart rmc:t"), said(1, "commands.stopwatch.restart.success(rmc:t)"));
    assert_elapsed(millis(&mut g, &mut w, "rmc:t"), 0, from);
}

// commands-display / 秒表命令 / 重名和没有
#[test]
fn stopwatch_duplicate_and_missing() {
    let (mut g, mut w) = start();
    let from = Instant::now();
    assert_eq!(ok(&mut g, &mut w, "stopwatch create rmc:t"), said(1, "commands.stopwatch.create.success(rmc:t)"));
    assert_elapsed(millis(&mut g, &mut w, "rmc:t"), 0, from);
    let from = elapse(&mut g, "rmc:t", 50_000);
    assert_eq!(fail(&mut g, &mut w, "stopwatch create rmc:t"), "commands.stopwatch.already_exists(rmc:t)");
    assert_elapsed(millis(&mut g, &mut w, "rmc:t"), 50_000, from);
    for tail in ["query rmc:none", "query rmc:none 1000", "restart rmc:none", "remove rmc:none"] {
        assert_eq!(fail(&mut g, &mut w, &format!("stopwatch {tail}")), "commands.stopwatch.does_not_exist(rmc:none)", "{tail}");
    }
    assert_eq!(ok(&mut g, &mut w, "stopwatch remove rmc:t"), said(1, "commands.stopwatch.remove.success(rmc:t)"));
    assert_eq!(fail(&mut g, &mut w, "stopwatch query rmc:t"), "commands.stopwatch.does_not_exist(rmc:t)");
    // 没写命名空间的是 minecraft
    assert_eq!(ok(&mut g, &mut w, "stopwatch create t").1, "commands.stopwatch.create.success(minecraft:t)");
}

// commands-display / 秒表命令 / 判断
#[test]
fn execute_if_stopwatch() {
    let (mut g, mut w) = with_watch();
    // 走了 3000 秒，区间的边离得远，测试慢一点也不会跨过去
    elapse(&mut g, "rmc:t", 3_000_000);
    for (range, holds) in [("2000..4000", true), ("..1000", false), ("2999.5..", true), ("4000..", false), ("..4000.5", true), ("3", false)] {
        for (word, want) in [("if", holds), ("unless", !holds)] {
            let line = format!("execute {word} stopwatch rmc:t {range}");
            if want {
                assert_eq!(ok(&mut g, &mut w, &line), said(1, "commands.execute.conditional.pass"), "{line}");
            } else {
                assert_eq!(fail(&mut g, &mut w, &line), "commands.execute.conditional.fail", "{line}");
            }
            // 后面接着命令的：成立才执行
            plain(&mut g, &mut w, "scoreboard players set ran t 0");
            g.execute(&format!("{line} run scoreboard players set ran t 1"), PermissionLevel::Owners, &mut w);
            assert_eq!(g.cmd.engine.scoreboard.get("ran", "t"), Some(want as i32), "{line} run …");
        }
    }
}

// commands-display / 秒表命令 / 判断（规格里的数：走了 3 秒）
#[test]
fn execute_if_stopwatch_three_seconds() {
    let (mut g, mut w) = with_watch();
    elapse(&mut g, "rmc:t", 3000);
    assert_eq!(ok(&mut g, &mut w, "execute if stopwatch rmc:t 2..4").0, 1);
    assert_eq!(fail(&mut g, &mut w, "execute if stopwatch rmc:t ..1"), "commands.execute.conditional.fail");
}

// commands-display / 秒表命令 / 判断（没有这个秒表、区间写错）
#[test]
fn execute_if_stopwatch_errors() {
    let (mut g, mut w) = with_watch();
    for word in ["if", "unless"] {
        let line = format!("execute {word} stopwatch rmc:none 2..4");
        assert_eq!(fail(&mut g, &mut w, &line), "commands.stopwatch.does_not_exist(rmc:none)", "{word}");
    }
    assert_eq!(bad(&mut g, &mut w, "execute if stopwatch rmc:t 4..2"), "argument.range.swapped");
    assert_eq!(bad(&mut g, &mut w, "execute if stopwatch rmc:t x"), "argument.range.empty");
}

// ---------------- 存档 ----------------

// commands-display / 状态随存档 / 没有时不多写东西（需求正文）
#[test]
fn save_writes_nothing_when_empty() {
    let (mut g, mut w) = start();
    assert_eq!(save(&g).get("display"), None);
    plain(&mut g, &mut w, "bossbar add rmc:a \"甲\"");
    plain(&mut g, &mut w, "stopwatch create rmc:t");
    assert!(save(&g).get("display").is_some(), "前提：有东西时写在 display 里");
    plain(&mut g, &mut w, "bossbar remove rmc:a");
    plain(&mut g, &mut w, "stopwatch remove rmc:t");
    assert_eq!(save(&g).get("display"), None, "删光了也不写");
    // 没有 display 的存档读得了
    let saved = save(&g);
    load(&mut g, &saved);
    assert_eq!(ok(&mut g, &mut w, "bossbar list").0, 0);
}

// commands-display / 状态随存档 / 存了再读（血条）
#[test]
fn bossbar_survives_save() {
    let (mut g, mut w) = with_bar();
    for line in [
        r#"bossbar set rmc:a name ["甲",{"text":"乙","color":"red"}]"#,
        "bossbar set rmc:a color purple",
        "bossbar set rmc:a style notched_12",
        "bossbar set rmc:a max 40",
        "bossbar set rmc:a value 10",
        // 第二条：藏着、没有人看
        "bossbar add rmc:b \"丙\"",
        "bossbar set rmc:b visible false",
        "bossbar set rmc:b value 3",
    ] {
        plain(&mut g, &mut w, line);
    }
    let before = seen(&g);
    assert_eq!((BAR_COLORS[before.color].0, BAR_STYLES[before.style], before.max, before.value), ("purple", "notched_12", 40, 10), "前提");
    assert_eq!(colored(&before.name), [("甲".to_string(), None), ("乙".to_string(), Some(0xFF_5555))], "前提");
    let saved = save(&g);
    let (mut g, mut w) = start();
    load(&mut g, &saved);
    assert_eq!(seen(&g), before);
    assert_eq!(ok(&mut g, &mut w, "bossbar list").0, 2);
    assert_eq!(["value", "max", "visible", "players"].map(|k| get(&mut g, &mut w, "rmc:a", k)), [10, 40, 1, 1]);
    assert_eq!(["value", "max", "visible", "players"].map(|k| get(&mut g, &mut w, "rmc:b", k)), [3, 100, 0, 0]);
}

// commands-display / 状态随存档 / 存了再读（秒表）；秒表不算关着的时间
#[test]
fn stopwatch_survives_save() {
    let (mut g, mut w) = with_watch();
    plain(&mut g, &mut w, "stopwatch create rmc:u");
    let from = elapse(&mut g, "rmc:t", 5000);
    let saved = save(&g);
    // 存的是走了多久，不是什么时候开始的，关着的时间算不进去
    let stored = saved["display"]["stopwatches"]["rmc:t"].as_i64().expect("存的应是毫秒数");
    assert_elapsed(stored, 5000, from);
    // 读回来从存的那个数接着走，不从存档那时候算
    for _ in 0..2 {
        let (mut g, mut w) = start();
        let from = Instant::now();
        load(&mut g, &saved);
        assert_elapsed(millis(&mut g, &mut w, "rmc:t"), stored, from);
        assert_eq!(fail(&mut g, &mut w, "stopwatch create rmc:u"), "commands.stopwatch.already_exists(rmc:u)");
    }
}
