//! 场景测试：commands-functions（openspec 变更 vanilla-commands，specs/commands-functions/spec.md）。
//!
//! 用 `modtest::commandhost::CommandGame`：数据包写进它的临时 `datapacks/` 目录，命令由玩家以 2 级权限执行。文字不翻译，反馈是 `键(参数…)`。
//! 每个场景一个测试。不在本文件的两个：「游戏里每刻跑」（要客户端）、「Factory Mechanics」（要读本机的 jar）。

use modtest::commandhost::{CommandGame, text};
use sim::commands::{Commands, Outcome};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

// ---------------- 辅助 ----------------

/// 有记分项 `t`、假人 `n` 是 0 的一局，装着这些函数。
fn game(functions: &[(&str, &str)]) -> CommandGame {
    let mut g = CommandGame::new();
    for (id, lines) in functions {
        g.write_function(id, lines);
    }
    g.reload();
    for (id, _) in functions {
        assert!(g.commands.functions().iter().any(|f| f == id), "{id} 没有载入：{:?}", g.commands.failed());
    }
    g.ok("scoreboard objectives add t dummy");
    g.ok("scoreboard players set n t 0");
    g
}

/// 执行一行，不许报错。没有 `return` 的函数没有结果，不能用 `CommandGame::ok`。
fn call(g: &mut CommandGame, line: &str) -> Outcome {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    o
}

fn n(g: &CommandGame) -> Option<i32> {
    g.score("n", "t")
}

/// 命名空间 `t` 里载入了的函数，按名字排。
fn loaded(g: &CommandGame) -> Vec<String> {
    let mut v: Vec<String> = g.commands.functions().into_iter().filter(|f| f.starts_with("t:")).collect();
    v.sort();
    v
}

fn chat(g: &CommandGame) -> Vec<&str> {
    g.host.chat.iter().map(|c| c.0.as_str()).collect()
}

/// 临时的 `datapacks` 目录，用完删掉（断言失败时也删）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!("rmc-test-functions-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }

    fn write(&self, path: &str, content: &str) {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().expect("有上级目录")).expect("建目录");
        std::fs::write(p, content).expect("写文件");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_zip(path: &Path, entries: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).expect("建 zip"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, content) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(content.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

const MCMETA: &str = r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#;

// ---------------- 从哪里读 ----------------

// 能力 commands-functions / 从哪里读 / 目录和 zip
#[test]
fn directories_and_zips() {
    let dir = TempDir::new();
    dir.write("a/pack.mcmeta", MCMETA);
    dir.write("a/data/t/function/f.mcfunction", "setblock 0 70 0 dirt");
    dir.write("a/data/t/function/sub/g.mcfunction", "setblock 0 71 0 gold_block");
    write_zip(&dir.0.join("b.zip"), &[("pack.mcmeta", MCMETA), ("data/t/function/f.mcfunction", "setblock 0 70 0 stone")]);
    // 名字排在 b.zip 后面：要是没跳过，会盖掉 t:f
    dir.write("c/data/t/function/f.mcfunction", "setblock 0 70 0 glass");
    dir.write("c/data/t/function/h.mcfunction", "setblock 0 72 0 glass");

    let mut g = CommandGame::new();
    g.commands = Commands::new(Some(dir.0.clone()), &g.host.game.hooks);

    assert_eq!(loaded(&g), ["t:f", "t:sub/g"]);
    call(&mut g, "function t:f");
    assert!(g.is(0, 70, 0, "stone"), "t:f 应当是 b.zip 里的");
    call(&mut g, "function t:sub/g");
    assert!(g.is(0, 71, 0, "gold_block"));
}

// 能力 commands-functions / 从哪里读 / 标签合并
#[test]
fn tags_merge_and_replace() {
    let mut g = CommandGame::new();
    g.write_pack("a", "data/t/function/one.mcfunction", "data modify storage x:y l append value 1");
    g.write_pack("a", "data/t/tags/function/x.json", r#"{"values":["t:one"]}"#);
    g.write_pack("b", "data/t/function/two.mcfunction", "data modify storage x:y l append value 2");
    g.write_pack("b", "data/t/tags/function/x.json", r#"{"values":["t:two"]}"#);
    g.ok("reload");
    call(&mut g, "function #t:x");
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[1,2]}"));

    g.write_pack("b", "data/t/tags/function/x.json", r#"{"replace":true,"values":["t:two"]}"#);
    g.ok("reload");
    call(&mut g, "function #t:x");
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[1,2,2]}"), "第二次应当只跑 t:two");
}

// 能力 commands-functions / 从哪里读（`TagLoader.load`：先记下有这个标签再解析格式，写得不对的文件只丢里面的）
#[test]
fn malformed_tag_still_exists() {
    let mut g = CommandGame::new();
    g.write("data/t/function/one.mcfunction", "data modify storage x:y l append value 1");
    // x 必需 bad：bad 在就照样加载；gone 根本不是 JSON，等于没有，必需它的 y 不加载
    g.write("data/t/tags/function/bad.json", r#"{"values":"t:one"}"#);
    g.write("data/t/tags/function/gone.json", "{");
    g.write("data/t/tags/function/x.json", r##"{"values":["#t:bad","t:one"]}"##);
    g.write("data/t/tags/function/y.json", r##"{"values":["#t:gone","t:one"]}"##);
    g.ok("reload");
    call(&mut g, "function #t:x");
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[1]}"));
    assert_eq!(g.fail("function #t:y"), "commands.function.scheduled.no_functions", "y 没有加载");
}

// 能力 commands-functions / 从哪里读 / 重新读
#[test]
fn reload_reads_changed_file() {
    let mut g = game(&[("t:f", "setblock 0 70 0 dirt")]);
    call(&mut g, "function t:f");
    assert!(g.is(0, 70, 0, "dirt"));

    g.write_function("t:f", "setblock 0 70 0 stone");
    g.ok("reload");
    call(&mut g, "function t:f");
    assert!(g.is(0, 70, 0, "stone"), "跑的应当是改过的");
}

// ---------------- 函数文件的写法 ----------------

// 能力 commands-functions / 函数文件的写法 / 注释和续行
#[test]
fn comments_and_continuation() {
    let mut g = game(&[("t:f", "# c\n\n  setblock 0 70 0 \\\n  stone\n")]);
    assert!(g.is(0, 70, 0, "air"));
    call(&mut g, "function t:f");
    assert!(g.is(0, 70, 0, "stone"));
}

// 能力 commands-functions / 函数文件的写法 / 有一行写错
#[test]
fn one_bad_line_drops_the_function() {
    let mut g = CommandGame::new();
    g.write_function("t:bad", "setblock 0 70 0 stone\nsetblok 0 0 0 stone\n");
    g.write_function("t:good", "setblock 0 71 0 stone\n");
    g.reload();

    assert_eq!(loaded(&g), ["t:good"]);
    let failed: Vec<_> = g.commands.failed().iter().filter(|f| f.0.starts_with("t:")).collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].0, "t:bad");
    let reason = &failed[0].1;
    assert!(reason.split(|c: char| !c.is_ascii_digit()).any(|w| w == "2"), "原因里没有行号 2：{reason}");

    assert_eq!(g.fail("function t:bad"), "arguments.function.unknown");
    assert!(g.is(0, 70, 0, "air"), "写对的第 1 行也不能跑");
    call(&mut g, "function t:good");
    assert!(g.is(0, 71, 0, "stone"));
}

// ---------------- 执行函数 ----------------

// 能力 commands-functions / 执行函数 / 次序
#[test]
fn nested_function_runs_in_order() {
    let mut g = game(&[
        ("t:a", "data modify storage x:y l append value 1\nfunction t:b\ndata modify storage x:y l append value 3"),
        ("t:b", "data modify storage x:y l append value 2"),
    ]);
    let o = call(&mut g, "function t:a");
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[1,2,3]}"));
    // 函数里的反馈不显示，只有聊天栏那一条的
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), ["commands.function.scheduled.single(t:a)"]);
}

// 能力 commands-functions / 执行函数 / 中间一行失败
#[test]
fn failing_line_does_not_stop_the_rest() {
    let mut g = game(&[("t:f", "setblock 0 70 0 stone\nkill @e[type=cow]\nsetblock 0 71 0 stone")]);
    // 前提：单独执行第二行确实会失败
    assert_eq!(g.fail("kill @e[type=cow]"), "argument.entity.notfound.entity");

    let o = call(&mut g, "function t:f");
    assert!(g.is(0, 70, 0, "stone"));
    assert!(g.is(0, 71, 0, "stone"));
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), ["commands.function.scheduled.single(t:f)"]);
    assert_eq!(chat(&g), [""; 0]);
}

// 能力 commands-functions / 执行函数 / 死循环
#[test]
fn endless_recursion_stops() {
    let mut g = game(&[("t:r", "scoreboard players add n t 1\nfunction t:r")]);
    g.run("function t:r");
    let n = n(&g).expect("n 有分数");
    assert!(n > 1000 && n <= 65536, "n = {n}");
}

// 能力 commands-functions / 执行函数 / 没有这个函数
#[test]
fn unknown_function_and_tag() {
    let mut g = game(&[]);
    assert_eq!(g.fail("function t:nope"), "arguments.function.unknown");
    assert_eq!(g.fail("function #t:nope"), "commands.function.scheduled.no_functions");
}

// ---------------- return ----------------

// 能力 commands-functions / return / 提前结束
#[test]
fn return_value_ends_the_function() {
    let mut g = game(&[("t:f", "return 7\nsetblock 0 70 0 stone")]);
    call(&mut g, "execute store result score n t run function t:f");
    assert_eq!(n(&g), Some(7));
    assert!(g.is(0, 70, 0, "air"));
}

// 能力 commands-functions / return / return run
#[test]
fn return_run_uses_the_command_result() {
    let mut g = game(&[("t:f", "return run scoreboard players get a t\nsetblock 0 70 0 stone")]);
    g.ok("scoreboard players set a t 9");
    assert_eq!(g.ok("function t:f"), 9);
    assert!(g.is(0, 70, 0, "air"));
}

// 能力 commands-functions / return / 条件里的函数
#[test]
fn functions_as_conditions() {
    let mut g = game(&[("t:yes", "return 1"), ("t:no", "return fail")]);
    call(&mut g, "execute if function t:yes run say y");
    call(&mut g, "execute if function t:no run say n");
    call(&mut g, "execute unless function t:no run say u");
    // 测试宿主不翻译：中文、英文都是 `[%s] %s`
    assert_eq!(chat(&g), ["chat.type.announcement(Player, y)", "chat.type.announcement(Player, u)"]);
}

// ---------------- 宏 ----------------

// 能力 commands-functions / 宏 / 代入
#[test]
fn macro_substitution() {
    let mut g = game(&[("t:m", "$setblock $(x) 70 0 $(b)")]);
    call(&mut g, r#"function t:m {x:3,b:"stone"}"#);
    assert!(g.is(3, 70, 0, "stone"));
    assert!(g.is(4, 70, 0, "air"));

    g.ok(r#"data merge storage x:y {p:{x:4.0d,b:"dirt"}}"#);
    call(&mut g, "function t:m with storage x:y p");
    assert!(g.is(4, 70, 0, "dirt"));
    assert!(g.is(3, 70, 0, "stone"));
}

// 能力 commands-functions / 宏 / 缺参数
#[test]
fn macro_missing_arguments() {
    // 第一行不是宏：代入失败时它也不能跑
    let mut g = game(&[("t:m", "setblock 0 71 0 stone\n$setblock $(x) 70 0 $(b)")]);
    for line in ["function t:m {x:3}", "function t:m"] {
        assert_eq!(g.fail(line), "commands.function.instantiationFailure", "{line}");
        assert!(g.is(0, 71, 0, "air"), "{line} 跑了第一行");
        assert!(g.is(3, 70, 0, "air"), "{line} 跑了宏行");
    }
}

// ---------------- 载入和每刻 ----------------

// 能力 commands-functions / 载入和每刻 / 每刻跑
#[test]
fn load_and_tick_tags() {
    let mut g = CommandGame::new();
    g.write_function("t:init", "scoreboard objectives add t dummy\nscoreboard players set n t 0");
    g.write_function("t:tick", "scoreboard players add n t 1");
    g.write("data/minecraft/tags/function/load.json", r#"{"values":["t:init"]}"#);
    g.write("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#);
    g.reload();
    g.tick(5);
    assert_eq!(n(&g), Some(5));

    g.ok("reload");
    g.tick(2);
    assert_eq!(n(&g), Some(2));
}

// ---------------- schedule ----------------

// 能力 commands-functions / schedule / 到点执行
#[test]
fn schedule_runs_on_time() {
    let mut g = game(&[("t:f", "scoreboard players add n t 1")]);
    g.ok("schedule function t:f 1s");
    g.tick(19);
    assert_eq!(n(&g), Some(0));
    g.tick(1);
    assert_eq!(n(&g), Some(1));
    g.tick(40);
    assert_eq!(n(&g), Some(1), "只跑一次");
}

// 能力 commands-functions / schedule / 替换和追加
#[test]
fn schedule_replace_and_append() {
    let mut g = game(&[("t:f", "scoreboard players add n t 1")]);
    // 两次隔一刻：同一刻排两次时到点的时刻相同，本来就只算一个（TimerQueue.schedule），分不出有没有替换
    g.ok("schedule function t:f 10t");
    g.tick(1);
    g.ok("schedule function t:f 10t");
    g.tick(9);
    assert_eq!(n(&g), Some(0), "第一次排的应当被替换掉");
    g.tick(1);
    assert_eq!(n(&g), Some(1));

    g.ok("schedule function t:f 10t append");
    g.tick(1);
    g.ok("schedule function t:f 10t append");
    g.tick(10);
    assert_eq!(n(&g), Some(3));
}

/// 沙子放下 2 刻以后才掉，排期也是 2 刻：排期先跑，看到的还是沙子。
const IN_TICK: [(&str, &str); 2] = [
    ("t:tick", "execute store result score a t run time query gametime"),
    ("t:f", "execute store result score b t run time query gametime\nexecute store success score s t if block 0 70 0 sand"),
];

// 能力 commands-functions / schedule / 在一刻里的位置
#[test]
fn schedule_place_in_tick() {
    let mut g = CommandGame::new();
    g.write("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#);
    for (id, lines) in IN_TICK {
        g.write_function(id, lines);
    }
    g.reload();
    g.ok("scoreboard objectives add t dummy");
    let t0 = g.ok("time query gametime");
    g.ok("setblock 0 70 0 sand");
    g.ok("schedule function t:f 2t");
    g.tick(1);
    assert!(g.is(0, 70, 0, "sand"), "前提：第一刻沙子还没动");
    g.tick(1);
    let v = |k| g.score(k, "t");
    assert_eq!((v("a"), v("b")), (Some(t0 + 1), Some(t0 + 2)), "函数标签在时间推进之前，排期在之后");
    assert_eq!(v("s"), Some(1), "排期跑的时候沙子还在");
    assert!(g.is(0, 70, 0, "air"), "同一刻里沙子随后掉下去");
}

// 能力 commands-functions / schedule / 在一刻里的位置（冻结着不跑，接着走时才跑）
#[test]
fn schedule_waits_while_frozen() {
    let mut g = game(&[("t:f", "scoreboard players add n t 1")]);
    g.ok("schedule function t:f 1t");
    g.host.game.lv.tick.set_frozen(true);
    g.tick(5);
    assert_eq!(n(&g), Some(0));
    g.host.game.lv.tick.set_frozen(false);
    g.tick(1);
    assert_eq!(n(&g), Some(1));
}

// 能力 commands-functions / schedule / 清掉
#[test]
fn schedule_clear() {
    let mut g = game(&[("t:f", "scoreboard players add n t 1")]);
    g.ok("schedule function t:f 10t");
    assert_eq!(g.commands.scheduled().len(), 1);
    assert_eq!(g.ok("schedule clear t:f"), 1);
    assert_eq!(g.fail("schedule clear t:f"), "commands.schedule.cleared.failure");
    g.tick(20);
    assert_eq!(n(&g), Some(0), "清掉的不会跑");
}

// ---------------- 缺口清单 ----------------

// 能力 commands-functions / 缺口清单 / 列出缺的
#[test]
fn gaps_are_listed_per_function() {
    let g = game(&[("t:f", "summon zombie ~ ~ ~\nsetblock 0 70 0 grindstone"), ("t:g", "setblock 0 70 0 stone")]);
    let gaps = g.commands.gaps();
    let f = gaps.get("t:f").expect("清单里要有 t:f");
    assert_eq!(f.len(), 2, "{f:?}");
    assert!(f.iter().any(|x| x.contains("zombie")), "{f:?}");
    assert!(f.iter().any(|x| x.contains("grindstone")), "{f:?}");
    assert!(!gaps.contains_key("t:g"), "{:?}", gaps.get("t:g"));
}
