//! 场景测试：几个玩家在场时的命令（openspec 变更 commands-online，`specs/commands-core/spec.md`），只用权威 crate。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。Alice（甲）是 0 号位的 `PLAYER`，Bob（乙）、Carol（丙）、Dave（丁）后进来；
//! 名字用拉丁字母：不加引号的参数只认这些字。每条命令跑完都核对换过的人换回来了（[`Crowd::run`]）。
//! 期望的语言键、参数、返回值照原版 26.3 `server/commands`；反馈、聊天栏的字写成 `键(参数, 参数)`。
//! 别处的：「没有人在场」「存盘」在 `crates/server/tests/scenario/dedicated_world.rs`，`data modify … compute` 的其余场景在
//! `crates/sim/tests/scenario/commands_data.rs`。

use game::access::EditWorld;
use game::{Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::commands::{Commands, Me, Outcome, Titled};
use sim::hooks::command::{Feedback, PermissionLevel};
use sim::item::{Slot, Stack};
use sim::mob::PLAYER;
use sim::player::{GameMode, Player};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use world::{AIR, BlockId, STONE};

// ---------------- 世界、数据包 ----------------

/// y < 64 是石头，改过的格子记在表里；离原点 64 格以外没加载。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        (-64..64).contains(&x) && (-64..64).contains(&z)
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 临时的 `datapacks` 目录，测完删。里面有两个进度：`t:done` 只能由命令给，`t:stone` 是身上有了石头。
struct Packs(PathBuf);

impl Packs {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let packs = Self(std::env::temp_dir().join(format!("rmc-test-commands-online-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))));
        let list = packs.0.join("test/data/t/advancement");
        std::fs::create_dir_all(&list).expect("建不了临时目录");
        let write = |path: PathBuf, text: &str| std::fs::write(path, text).expect("写不了文件");
        write(packs.0.join("test/pack.mcmeta"), r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#);
        write(list.join("done.json"), r#"{"criteria":{"x":{"trigger":"minecraft:impossible"}}}"#);
        let stone = r#"{"criteria":{"x":{"trigger":"minecraft:inventory_changed","conditions":{"items":[{"items":"minecraft:stone"}]}}}}"#;
        write(list.join("stone.json"), stone);
        packs
    }
}

impl Drop for Packs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------- 几个人 ----------------

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

/// 要看参数的几句话；没列的只有键。`say` 只留说的话，用来看选择器选到了谁。
const WORDS: [(&str, &str); 6] = [
    ("gameMode.changed", "gameMode.changed(%s)"),
    ("commands.message.display.incoming", "incoming(%s, %s)"),
    ("commands.message.display.outgoing", "outgoing(%s, %s)"),
    ("chat.type.team.sent", "sent(%s, %s, %s)"),
    ("chat.type.team.text", "text(%s, %s, %s)"),
    ("chat.type.announcement", "%2$s"),
];

fn plain(key: &str, args: &[String]) -> String {
    if let Some((_, said)) = WORDS.iter().find(|w| w.0 == key) {
        return game::command::fill(said.to_string(), args);
    }
    if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
}

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

struct Crowd {
    g: Game,
    w: Flat,
    _packs: Packs,
}

impl Crowd {
    /// Alice 一个人，生存模式，站在原点的地上，两手空着。
    fn new() -> Self {
        let packs = Packs::new();
        let mut g = Game::new(FEET, GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        g.inv = Default::default();
        g.cmd.engine = Commands::new(Some(packs.0.clone()), &g.lv.hooks.clone());
        g.cmd.words = Arc::new(WORDS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        g.set_me(Me::new("Alice", 1));
        assert!(g.cmd.engine.advancement_done("t:done").is_some(), "前提：数据包读进来了");
        Self { g, w: Flat::default(), _packs: packs }
    }

    /// Bob 在 Alice 东边 3 格。
    fn two() -> (Self, u32) {
        let mut c = Self::new();
        let bob = c.join("Bob", 2, FEET + DVec3::X * 3.0);
        (c, bob)
    }

    /// 再加一个 Carol，在 Alice 东边 9 格。
    fn three() -> (Self, u32, u32) {
        let (mut c, bob) = Self::two();
        let carol = c.join("Carol", 3, FEET + DVec3::X * 9.0);
        (c, bob, carol)
    }

    /// 进来一个人，生存模式，已经落了脚。
    fn join(&mut self, name: &str, uuid: u128, pos: DVec3) -> u32 {
        let mut s = Someone::new(Me::new(name, uuid), GameMode::Survival);
        s.player = Player::new(pos, GameMode::Survival);
        s.player.on_ground = true;
        s.spawned = true;
        self.g.join(s)
    }

    fn on<R>(&mut self, who: u32, f: impl FnOnce(&mut Game) -> R) -> R {
        self.g.as_player(who, f).unwrap_or_else(|| panic!("{who} 应在场"))
    }

    /// 谁换在上面，别人依次是谁：(编号, 名字)。
    fn seats(&self) -> Vec<(u32, String)> {
        let top = (self.g.id, self.g.cmd.me.name.clone());
        std::iter::once(top).chain(self.g.others.iter().map(|o| (o.id, o.me.name.clone()))).collect()
    }

    /// `who` 执行一行。跑完以后每个人都要回到原来的位置上。
    fn run(&mut self, who: u32, line: &str) -> Outcome {
        let before = self.seats();
        let w = &mut self.w;
        let o = self.g.as_player(who, |g| g.execute(line, PermissionLevel::Gamemasters, w)).unwrap_or_else(|| panic!("{who} 应在场"));
        assert_eq!(self.seats(), before, "{line} 跑完没换回来");
        o
    }

    /// 要成功：(返回值，几个执行者的加起来；反馈)。
    fn ok(&mut self, who: u32, line: &str) -> (i32, Vec<String>) {
        let o = self.run(who, line);
        assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
        assert!(!o.results.is_empty() && o.results.iter().all(|r| r.0), "{line} 没有成功：{:?}", o.results);
        let said = o.feedback.iter().map(|(Feedback::Success(t) | Feedback::Failure(t))| t.clone().named(&plain).render(&plain)).collect();
        (o.results.iter().map(|r| r.1).sum(), said)
    }

    /// 要报错：报的什么。
    fn fail(&mut self, who: u32, line: &str) -> String {
        let o = self.run(who, line);
        o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results)).message.render(&plain)
    }

    /// 取走这个人聊天栏里的话。
    fn said(&mut self, who: u32) -> Vec<String> {
        self.on(who, |g| std::mem::take(&mut g.cmd.chat)).into_iter().map(|t| t.render(&plain)).collect()
    }

    /// `who` 用这个选择器选到谁，按选到的次序，逗号隔开。
    fn pick(&mut self, who: u32, selector: &str) -> String {
        for id in self.g.ids() {
            self.said(id);
        }
        self.ok(who, &format!("say {selector}"));
        let lines = self.said(who);
        let [names] = &lines[..] else { panic!("{selector}：应只说了一句，有 {lines:?}") };
        names.clone()
    }

    fn pos(&self, who: u32) -> DVec3 {
        self.g.body_of(who).unwrap_or_else(|| panic!("{who} 应在场")).pos
    }

    fn mode(&self, who: u32) -> GameMode {
        self.g.body_of(who).unwrap_or_else(|| panic!("{who} 应在场")).mode
    }

    fn level(&self, who: u32) -> i32 {
        self.g.body_of(who).unwrap_or_else(|| panic!("{who} 应在场")).xp.level
    }

    /// 这个人的物品栏里有几个 `name`。
    fn has(&mut self, who: u32, name: &str) -> u32 {
        self.on(who, |g| g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum())
    }

    /// 物品栏第 0 格放这个。
    fn hold(&mut self, who: u32, s: Slot) {
        self.on(who, |g| g.inv.items[0] = s);
    }

    fn tags(&mut self, who: u32) -> BTreeSet<String> {
        self.on(who, |g| g.cmd.engine.tags(g.cmd.engine.myself()).cloned().unwrap_or_default())
    }

    fn done(&mut self, who: u32, id: &str) -> bool {
        self.on(who, |g| g.cmd.engine.advancement_done(id)).unwrap_or_else(|| panic!("没有进度 {id}"))
    }

    fn knows(&mut self, who: u32, recipe: &str) -> bool {
        self.on(who, |g| g.cmd.engine.knows_recipe(recipe))
    }

    /// 跟着人走的三样：有没有标签 `x`、完成了 `t:done` 没有、会不会做木棍。
    fn carries(&mut self, who: u32) -> [bool; 3] {
        [self.tags(who).contains("x"), self.done(who, "t:done"), self.knows(who, "minecraft:stick")]
    }

    fn tick(&mut self) {
        self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
    }
}

/// 一条反馈，和 [`Crowd::ok`] 的结果比。
fn one(n: i32, text: &str) -> (i32, Vec<String>) {
    (n, vec![text.to_string()])
}

// ---------------- 命令够得着每个在线的玩家 ----------------

// commands-core / 命令够得着每个在线的玩家 / 按名字找别人（大小写不同也行；也认 UUID）
#[test]
fn 按名字找别人() {
    let (mut c, bob) = Crowd::two();
    // 整数坐标落在格子中间（`Vec3Argument`）
    let want = one(1, "commands.teleport.success.location.single(Bob, 10.500000, 64.000000, 10.500000)");
    assert_eq!(c.ok(PLAYER, "tp bOB 10 64 10"), want);
    assert_eq!((c.pos(bob), c.pos(PLAYER)), (DVec3::new(10.5, 64.0, 10.5), FEET));

    c.ok(PLAYER, "tp 00000000-0000-0000-0000-000000000002 20 64 20");
    assert_eq!((c.pos(bob), c.pos(PLAYER)), (DVec3::new(20.5, 64.0, 20.5), FEET), "按 UUID");
    // 反过来，后进来的也够得着先进来的
    c.ok(bob, "tp Alice Bob");
    assert_eq!(c.pos(PLAYER), DVec3::new(20.5, 64.0, 20.5));

    assert_eq!(c.fail(PLAYER, "clear Nobody"), "argument.entity.notfound.player");
}

// commands-core / 命令够得着每个在线的玩家 / 按远近选（和需求正文：`@a` 的次序是进来的先后）
#[test]
fn 按远近选() {
    let (mut c, _, carol) = Crowd::three();
    for (selector, want) in [
        ("@a[distance=..5]", "Alice, Bob"),
        ("@a[sort=furthest,limit=1]", "Carol"),
        ("@a[sort=nearest,limit=2]", "Alice, Bob"),
        ("@p[distance=1..]", "Bob"),
    ] {
        assert_eq!(c.pick(PLAYER, selector), want, "Alice 选 {selector}");
    }
    // 远近从发命令的人那里算
    assert_eq!(c.pick(carol, "@a[sort=nearest]"), "Carol, Bob, Alice");
    assert_eq!(c.pick(carol, "@s"), "Carol");
    // 次序和谁发的没有关系
    assert_eq!(c.pick(PLAYER, "@a"), "Alice, Bob, Carol");
    assert_eq!(c.pick(carol, "@a"), "Alice, Bob, Carol");
    // 后来的排在最后，用了先来的人的编号也一样
    c.g.leave(PLAYER).expect("Alice 应在场");
    assert_eq!(c.join("Dave", 4, FEET), PLAYER, "前提：Dave 用了 Alice 的编号");
    assert_eq!(c.pick(carol, "@a"), "Bob, Carol, Dave");
    assert_eq!(c.pick(carol, "@a[limit=1]"), "Bob");
}

// commands-core / 命令够得着每个在线的玩家 / 按每人自己的样子选
#[test]
fn 按每人自己的样子选() {
    let (mut c, bob) = Crowd::two();
    for line in [
        "gamemode creative Bob",
        "experience set Bob 7 levels",
        "tag Bob add x",
        "give Bob stone",
        "advancement grant Bob only t:done",
        "scoreboard objectives add s dummy",
        "scoreboard players set Bob s 3",
        "team add red",
        "team join red Bob",
    ] {
        c.ok(PLAYER, line);
    }
    // 谁来选都一样
    for who in [PLAYER, bob] {
        for test in [
            "gamemode=creative",
            "level=7",
            "tag=x",
            r#"nbt={SelectedItem:{id:"minecraft:stone"}}"#,
            "advancements={t:done=true}",
            "scores={s=3}",
            "team=red",
        ] {
            assert_eq!(c.pick(who, &format!("@a[{test}]")), "Bob", "{who} 选 {test}");
        }
        for test in ["gamemode=!creative", "level=0", "tag=!x", r#"nbt=!{SelectedItem:{id:"minecraft:stone"}}"#, "advancements={t:done=false}", "team=!red"] {
            assert_eq!(c.pick(who, &format!("@a[{test}]")), "Alice", "{who} 选 {test}");
        }
    }
}

// ---------------- 对几个玩家做的命令逐人执行 ----------------

// commands-core / 对几个玩家做的命令逐人执行 / 给每个人东西
#[test]
fn 给每个人东西() {
    let (mut c, bob) = Crowd::two();
    assert_eq!(c.ok(PLAYER, "give @a stone 3"), one(2, "commands.give.success.multiple(3, [stone], 2)"));
    assert_eq!((c.has(PLAYER, "stone"), c.has(bob, "stone")), (3, 3));
    // 一个人时写名字
    assert_eq!(c.ok(PLAYER, "give Bob stone 2"), one(1, "commands.give.success.single(2, [stone], Bob)"));
    assert_eq!((c.has(PLAYER, "stone"), c.has(bob, "stone")), (3, 5));
}

// commands-core / 对几个玩家做的命令逐人执行（`clear`：`ClearInventoryCommands`）
#[test]
fn 清掉各人的东西() {
    let (mut c, bob, _) = Crowd::three();
    c.hold(PLAYER, st("stone", 5));
    c.hold(bob, st("stone", 3));
    assert_eq!(c.ok(PLAYER, "clear @a stone 0"), one(8, "commands.clear.test.multiple(8, 2)"), "只数，Carol 没有，不算");
    // 上限是每个人各自的
    assert_eq!(c.ok(PLAYER, "clear @a stone 2"), one(4, "commands.clear.success.multiple(4, 2)"));
    assert_eq!((c.has(PLAYER, "stone"), c.has(bob, "stone")), (3, 1));
    c.ok(PLAYER, "clear Alice");
    assert_eq!((c.has(PLAYER, "stone"), c.has(bob, "stone")), (0, 1));
    // 选到三个人，只有一个人身上有东西：写他的名字
    assert_eq!(c.ok(PLAYER, "clear @a"), one(1, "commands.clear.success.single(1, Bob)"));
    assert_eq!(c.fail(PLAYER, "clear @a"), "clear.failed.multiple(3)");
    assert_eq!(c.fail(PLAYER, "clear Bob"), "clear.failed.single(Bob)");
}

// commands-core / 对几个玩家做的命令逐人执行 / 只改别人的
#[test]
fn 只改别人的() {
    let (mut c, bob, carol) = Crowd::three();
    assert_eq!(c.ok(PLAYER, "gamemode creative Bob"), one(1, "commands.gamemode.success.other(Bob, gameMode.creative)"));
    assert_eq!((c.mode(PLAYER), c.mode(bob), c.mode(carol)), (GameMode::Survival, GameMode::Creative, GameMode::Survival));
    assert_eq!(c.said(bob), ["gameMode.changed(gameMode.creative)"]);
    assert_eq!((c.said(PLAYER), c.said(carol)), (vec![], vec![]));

    // Bob 已经是创造：不算，也不告诉他
    let (n, feedback) = c.ok(PLAYER, "gamemode creative @a");
    assert_eq!(n, 2, "只数变了的");
    assert_eq!(feedback, ["commands.gamemode.success.self(gameMode.creative)", "commands.gamemode.success.other(Carol, gameMode.creative)"]);
    assert_eq!((c.said(PLAYER), c.said(bob)), (vec![], vec![]));
    assert_eq!(c.said(carol), ["gameMode.changed(gameMode.creative)"]);
    assert_eq!(c.ok(PLAYER, "gamemode creative @a"), (0, vec![]), "一个都没变");

    // 规则关着时不告诉他
    c.ok(PLAYER, "gamerule send_command_feedback false");
    c.ok(PLAYER, "gamemode survival Bob");
    assert_eq!((c.mode(bob), c.said(bob)), (GameMode::Survival, vec![]));
}

// commands-core / 对几个玩家做的命令逐人执行 / 经验
#[test]
fn 经验() {
    let (mut c, bob) = Crowd::two();
    c.ok(PLAYER, "experience set Bob 30 levels");
    assert_eq!(c.ok(PLAYER, "experience add @a 5 levels"), one(2, "commands.experience.add.levels.success.multiple(5, 2)"));
    assert_eq!((c.level(PLAYER), c.level(bob)), (5, 35));
    assert_eq!(c.ok(PLAYER, "experience query Bob levels"), one(35, "commands.experience.query.levels(Bob, 35)"));
    assert_eq!(c.ok(PLAYER, "experience add Bob 2 levels"), one(1, "commands.experience.add.levels.success.single(2, Bob)"));

    // 5 级升一级要 17 点：Alice 设不了 20 点，Bob 设得了；有一个成就算成
    assert_eq!(c.ok(PLAYER, "experience set @a 20 points"), one(1, "commands.experience.set.points.success.single(20, Bob)"));
    assert_eq!((c.ok(PLAYER, "experience query Alice points").0, c.ok(PLAYER, "experience query Bob points").0), (0, 20));
    assert_eq!(c.fail(PLAYER, "experience set @a 1000 points"), "commands.experience.set.points.invalid");
}

// commands-core / 对几个玩家做的命令逐人执行 / 私聊
#[test]
fn 私聊() {
    let (mut c, bob, carol) = Crowd::three();
    assert_eq!(c.ok(PLAYER, "msg Bob 你好"), (1, vec![]));
    assert_eq!(c.said(PLAYER), ["outgoing(Bob, 你好)"]);
    assert_eq!(c.said(bob), ["incoming(Alice, 你好)"]);
    assert_eq!(c.said(carol), [""; 0]);

    // 发给几个人：发的人每人一行，收的人各一行；自己也在里面时两样都有（`MsgCommand.sendMessage`）
    assert_eq!(c.ok(PLAYER, "msg @a hi").0, 3);
    assert_eq!(c.said(PLAYER), ["outgoing(Alice, hi)", "incoming(Alice, hi)", "outgoing(Bob, hi)", "outgoing(Carol, hi)"]);
    for who in [bob, carol] {
        assert_eq!(c.said(who), ["incoming(Alice, hi)"]);
    }
}

// commands-core / 对几个玩家做的命令逐人执行（需求正文：`title`、`tellraw` 的话只有选到的人收到）
#[test]
fn 只有选到的人收到() {
    let (mut c, bob, carol) = Crowd::three();
    assert_eq!(c.ok(PLAYER, r#"tellraw Bob "hi""#), (1, vec![]));
    assert_eq!((c.said(PLAYER), c.said(bob), c.said(carol)), (vec![], vec!["hi".to_string()], vec![]));
    assert_eq!(c.ok(PLAYER, r#"tellraw @a[distance=1..] "far""#).0, 2);
    assert_eq!((c.said(PLAYER), c.said(bob), c.said(carol)), (vec![], vec!["far".to_string()], vec!["far".to_string()]));

    assert_eq!(c.ok(PLAYER, r#"title Bob actionbar "x""#), one(1, "commands.title.show.actionbar.single(Bob)"));
    assert_eq!(c.ok(PLAYER, "title @a[distance=1..] clear"), one(2, "commands.title.cleared.multiple(2)"));
    let titles = [PLAYER, bob, carol].map(|who| c.on(who, |g| std::mem::take(&mut g.cmd.titles)));
    assert_eq!(titles, [vec![], vec![Titled::Actionbar("x".into()), Titled::Clear], vec![Titled::Clear]]);
    assert_eq!((c.said(PLAYER), c.said(bob), c.said(carol)), (vec![], vec![], vec![]), "反馈不进聊天栏");
}

// commands-core / 对几个玩家做的命令逐人执行（分数的名字写 `*` 是收的那个人自己：`ComponentArgument.getResolvedComponent` 的
// `withEntityOverride`，`ScoreContents.resolve`）
#[test]
fn 星号是收的人自己() {
    let (mut c, bob) = Crowd::two();
    c.ok(PLAYER, "scoreboard objectives add s dummy");
    c.ok(PLAYER, "scoreboard players set Alice s 4");
    c.ok(PLAYER, "scoreboard players set Bob s 9");
    c.ok(PLAYER, r#"tellraw @a {score:{name:"*",objective:"s"}}"#);
    assert_eq!((c.said(PLAYER), c.said(bob)), (vec!["4".to_string()], vec!["9".to_string()]));
}

// commands-core / 对几个玩家做的命令逐人执行（`teammsg`：`TeamMsgCommand`）
#[test]
fn 队伍消息() {
    let (mut c, bob, carol) = Crowd::three();
    c.ok(PLAYER, "team add red");
    c.ok(PLAYER, "team join red Bob");
    assert_eq!(c.fail(PLAYER, "teammsg hi"), "commands.teammsg.failed.noteam");
    assert_eq!(c.ok(bob, "teammsg hi"), (1, vec![]), "队里只有自己");
    assert_eq!(c.said(bob), ["sent([red], Bob, hi)"]);

    c.ok(PLAYER, "team join red Alice");
    assert_eq!(c.ok(PLAYER, "teammsg hi"), (2, vec![]));
    assert_eq!(c.said(PLAYER), ["sent([red], Alice, hi)"]);
    assert_eq!(c.said(bob), ["text([red], Alice, hi)"]);
    // 换成别人说的，就是他说的
    assert_eq!(c.ok(PLAYER, "execute as Bob run teammsg yo").0, 2);
    assert_eq!(c.said(PLAYER), ["text([red], Bob, yo)"]);
    assert_eq!(c.said(bob), ["sent([red], Bob, yo)"]);
    assert_eq!(c.said(carol), [""; 0], "不同队的什么也收不到");
}

// commands-core / 对几个玩家做的命令逐人执行（`spawnpoint`：`SetSpawnCommand`）
#[test]
fn 重生点() {
    let (mut c, bob) = Crowd::two();
    let at = |c: &mut Crowd, who| c.on(who, |g| (g.spawn, g.spawn_forced));
    let place = |x| (Some((IVec3::new(x, 64, 5), 0.0)), Some(0.0));
    assert_eq!(c.ok(PLAYER, "spawnpoint Bob 5 64 5"), one(1, "commands.spawnpoint.success.single(5, 64, 5, 0.0, 0.0, minecraft:overworld, Bob)"));
    assert_eq!((at(&mut c, PLAYER), at(&mut c, bob)), ((None, None), place(5)));
    assert_eq!(c.ok(PLAYER, "spawnpoint @a 6 64 5"), one(2, "commands.spawnpoint.success.multiple(6, 64, 5, 0.0, 0.0, minecraft:overworld, 2)"));
    assert_eq!((at(&mut c, PLAYER), at(&mut c, bob)), (place(6), place(6)));
}

// commands-core / 对几个玩家做的命令逐人执行（配方、进度：各记各的，已经有了的不算在人数里）
#[test]
fn 配方和进度各记各的() {
    let (mut c, bob, carol) = Crowd::three();
    assert_eq!(c.ok(PLAYER, "recipe give Bob stick"), one(1, "commands.recipe.give.success.single(1, Bob)"));
    assert_eq!([PLAYER, bob, carol].map(|who| c.knows(who, "minecraft:stick")), [false, true, false]);
    assert_eq!(c.ok(PLAYER, "recipe give @a stick"), one(2, "commands.recipe.give.success.multiple(2, 2)"));
    assert_eq!([PLAYER, bob, carol].map(|who| c.knows(who, "minecraft:stick")), [true; 3]);
    assert_eq!(c.fail(PLAYER, "recipe give @a stick"), "commands.recipe.give.failed");

    assert_eq!(c.ok(PLAYER, "advancement grant Bob only t:done"), one(1, "commands.advancement.grant.one.to.one.success(t:done, Bob)"));
    assert_eq!([PLAYER, bob, carol].map(|who| c.done(who, "t:done")), [false, true, false]);
    assert_eq!(c.fail(PLAYER, "advancement grant Bob only t:done"), "commands.advancement.grant.one.to.one.failure(t:done, Bob)");
    assert_eq!(c.ok(PLAYER, "advancement grant @a only t:done"), one(2, "commands.advancement.grant.one.to.many.success(t:done, 2)"));
    assert_eq!(c.ok(PLAYER, "advancement revoke Alice only t:done").0, 1);
    assert_eq!([PLAYER, bob, carol].map(|who| c.done(who, "t:done")), [false, true, true]);
}

// ---------------- 换成别的玩家执行 ----------------

// commands-core / 换成别的玩家执行 / 每人对自己做
#[test]
fn 每人对自己做() {
    let (mut c, bob) = Crowd::two();
    let before = [c.pos(PLAYER), c.pos(bob)];
    assert_ne!(before[0], before[1], "前提：站在不同地方");
    let o = c.run(PLAYER, "execute as @a at @s run tp @s ~ ~1 ~");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 1), (true, 1)]);
    assert_eq!([c.pos(PLAYER), c.pos(bob)], before.map(|p| p + DVec3::Y));
}

// commands-core / 换成别的玩家执行 / 反馈给谁
#[test]
fn 反馈给谁() {
    let (mut c, bob, carol) = Crowd::three();
    for who in [PLAYER, bob, carol] {
        c.hold(who, st("stone", 4));
    }
    assert_eq!(c.ok(PLAYER, "execute as Bob run clear"), one(4, "commands.clear.success.single(4, Bob)"));
    assert_eq!([PLAYER, bob, carol].map(|who| c.has(who, "stone")), [4, 0, 4]);
    // 执行者改的是自己，所以是 `self` 那句，也不另外告诉他
    assert_eq!(c.ok(PLAYER, "execute as Bob run gamemode spectator"), one(1, "commands.gamemode.success.self(gameMode.spectator)"));
    assert_eq!([PLAYER, bob, carol].map(|who| c.mode(who)), [GameMode::Survival, GameMode::Spectator, GameMode::Survival]);
    assert_eq!([PLAYER, bob, carol].map(|who| c.said(who)), [const { Vec::<String>::new() }; 3], "谁的聊天栏里都没有多出话");
}

// commands-core / 换成别的玩家执行 / 替别人私聊（`CommandSourceStack.sendChatMessage`：执行者是玩家就直接发给他）
#[test]
fn 替别人私聊() {
    let (mut c, bob, carol) = Crowd::three();
    assert_eq!(c.ok(PLAYER, "execute as Bob run msg Carol hi"), (1, vec![]));
    assert_eq!(c.said(PLAYER), [""; 0]);
    assert_eq!(c.said(bob), ["outgoing(Carol, hi)"]);
    assert_eq!(c.said(carol), ["incoming(Bob, hi)"]);
}

// commands-core / 换成别的玩家执行（需求正文：`@s`、不写目标的命令、执行者的物品和进度都是他的；发命令的人什么也没变）
#[test]
fn 换成别人时动的都是他的() {
    let (mut c, bob, carol) = Crowd::three();
    c.hold(PLAYER, st("dirt", 1));
    for line in [
        "give @s diamond 2",
        "tag @s add x",
        "recipe give @s stick",
        "advancement grant @s only t:done",
        "experience add @s 3 levels",
        "spawnpoint",
    ] {
        assert_eq!(c.ok(PLAYER, &format!("execute as Bob run {line}")).0, 1, "{line}");
    }
    assert_eq!((c.has(bob, "diamond"), c.level(bob), c.carries(bob)), (2, 3, [true; 3]));
    // `as` 不换位置：重生点是 Alice 脚下
    assert_eq!(c.on(bob, |g| g.spawn), Some((IVec3::new(0, 64, 0), 0.0)));
    // 看的也是他的
    assert_eq!(c.ok(PLAYER, r#"execute as Bob if entity @s[tag=x,level=3,advancements={t:done=true},nbt={SelectedItem:{id:"minecraft:diamond"}}]"#).0, 1);
    assert!(c.run(PLAYER, "execute if entity @s[tag=x]").error.is_some(), "Alice 自己没有");
    // 换了再换，站到他那里去
    c.ok(PLAYER, "execute as Bob as Carol at @s run tp @s ~ ~ ~4");
    assert_eq!(c.pos(carol), FEET + DVec3::new(9.0, 0.0, 4.0));

    for who in [PLAYER, carol] {
        assert_eq!((c.has(who, "diamond"), c.level(who), c.carries(who), c.on(who, |g| g.spawn)), (0, 0, [false; 3], None), "{who} 什么也没多");
    }
    assert_eq!((c.on(PLAYER, |g| g.inv.items[0].clone()), c.pos(PLAYER)), (st("dirt", 1), FEET));
    assert_eq!(c.pos(bob), FEET + DVec3::X * 3.0);
}

// ---------------- 标签和进度跟着玩家 ----------------

// commands-core / 标签和进度跟着玩家 / 离开再进来
#[test]
fn 离开再进来() {
    // 走的是后进来的，再是 0 号位的
    for first in [false, true] {
        let (mut c, bob) = Crowd::two();
        let (who, name, stay) = if first { (PLAYER, "Alice", bob) } else { (bob, "Bob", PLAYER) };
        for line in ["tag @s add x", "advancement grant @s only t:done", "recipe give @s stick"] {
            c.ok(who, line);
        }
        assert_eq!((c.carries(who), c.carries(stay)), ([true; 3], [false; 3]), "前提：只有 {name} 有");

        let gone = c.g.leave(who).unwrap_or_else(|| panic!("{name} 应在场"));
        assert_eq!(c.carries(stay), [false; 3], "{name} 走了，没落到留下的人身上");
        let dave = c.join("Dave", 4, FEET);
        assert_eq!(dave, who, "前提：Dave 用了 {name} 的编号");
        assert_eq!(c.carries(dave), [false; 3], "Dave 是新来的");
        assert_eq!(c.pick(stay, "@a[tag=x]"), "");

        let back = c.g.join(gone);
        assert_ne!(back, who, "前提：{name} 换了编号");
        assert_eq!((c.carries(back), c.carries(dave), c.carries(stay)), ([true; 3], [false; 3], [false; 3]), "{name} 的都带回来了");
        assert_eq!(c.pick(stay, "@a[tag=x,advancements={t:done=true}]"), name);
    }
}

// commands-core / 标签和进度跟着玩家（需求正文：进度属于他自己；玩着玩着达成的也一样）
#[test]
fn 达成的进度算自己的() {
    let (mut c, bob) = Crowd::two();
    c.tick();
    assert_eq!([PLAYER, bob].map(|who| c.done(who, "t:stone")), [false; 2], "前提：都还没有石头");
    c.ok(PLAYER, "give Bob stone");
    c.tick();
    assert_eq!([PLAYER, bob].map(|who| c.done(who, "t:stone")), [false, true]);
    c.ok(bob, "give Alice stone");
    c.tick();
    assert_eq!([PLAYER, bob].map(|who| c.done(who, "t:stone")), [true, true]);
}

// ---------------- data modify 的 compute 来源 ----------------

// commands-core / data modify 的 compute 来源 / 没加载的位置（`sim` 的测试世界全是加载好的，所以在这里）
#[test]
fn 没加载的位置() {
    let mut c = Crowd::new();
    assert!(!c.w.column_loaded(1000, 0), "前提：那里没加载");
    c.ok(PLAYER, "data merge storage x:y {a:1}");
    let stored = |c: &Crowd| c.g.cmd.engine.storage("x:y").map(|t| t.to_string());
    assert_eq!(c.fail(PLAYER, "data modify storage x:y a set compute block 1000 64 0 integer +7"), "argument.pos.unloaded");
    assert_eq!(stored(&c).as_deref(), Some("{a:1}"), "存储不变");
    // 对照：加载了的位置写得进去
    c.ok(PLAYER, "data modify storage x:y a set compute block 10 64 0 integer +7");
    assert_eq!(stored(&c).as_deref(), Some("{a:7}"));
}
