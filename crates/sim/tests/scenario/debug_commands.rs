//! 场景测试：调试用的 3 条命令 `debug`、`perf`、`jfr`（openspec 变更 commands-chat，specs/commands-chat/spec.md）。
//!
//! 管 3 条需求：「debug 命令」「perf 命令只在专用服务器有」「jfr 命令」。
//!
//! 用 `modtest::commandhost::CommandGame`，文字不翻译，是 `键(参数…)`。命令的反馈在 `Outcome::feedback`，每刻里说的话
//! （`perf` 停下时的两句）在 `c.host.chat`，`debug` 目录是临时的 `c.host.debug`，测完自动删。
//!
//! 期望值照 26.3 的 `DebugCommand`、`PerfCommand`、`JfrCommand`、`MinecraftServer`，跟踪文件的每一行照 `DebugCommand.Tracer`
//! 和 `commands/execution/` 推出来：
//! - 顶上的函数名不缩进，深度 n 的行缩进 n+1 级，一级 4 个空格；
//! - `[C] 命令` 后面不换行，马上有返回值就接 ` -> 返回值`，中间插了别的行，返回值就另起一行 `[R = 返回值] 命令`；
//! - `[E]`、`[M]` 比命令多缩进一级；`[E]` 写完不换行，错误又会作为反馈给执行者，所以同一行后面跟着再多缩进一级的 `[M]`；
//!   分叉过的命令（`execute as …`）的错误不给执行者，后面就直接跟着下一条命令。

use modtest::commandhost::{CommandGame, text};
use sim::hooks::command::{PLAYER_NAME, PermissionLevel};
use std::io::Read as _;

// ---------------- 辅助 ----------------

const GM: PermissionLevel = PermissionLevel::Gamemasters;
const ADMIN: PermissionLevel = PermissionLevel::Admins;
const OWNER: PermissionLevel = PermissionLevel::Owners;

/// 执行一行，要成功：没有错误，正好一个成功的结果。得到返回值和反馈的字。
fn go(c: &mut CommandGame, level: PermissionLevel, line: &str) -> (i32, Vec<String>) {
    let o = c.run_as(level, line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results.len(), 1, "{line} 的结果不是正好一个：{:?}", o.results);
    assert!(o.results[0].0, "{line} 没有成功：{:?}", o.results);
    (o.results[0].1, o.feedback.iter().map(text).collect())
}

/// 执行一行，要报错，得到语言键；不能同时有成功的结果。
fn key(c: &mut CommandGame, level: PermissionLevel, line: &str) -> String {
    let o = c.run_as(level, line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
    e.key().unwrap_or("").to_string()
}

/// 权限不够：和不认识的命令一样。
fn denied(c: &mut CommandGame, level: PermissionLevel, line: &str) {
    assert_eq!(key(c, level, line), "command.unknown.command", "{level:?} 级执行 {line}");
}

/// `键(参数1, 参数2)` 拆成参数；键不对就失败。
fn args<'a>(line: &'a str, key: &str) -> Vec<&'a str> {
    let inner = line.strip_prefix(key).and_then(|l| l.strip_prefix('(')).and_then(|l| l.strip_suffix(')'));
    inner.unwrap_or_else(|| panic!("“{line}”不是 {key}(…)")).split(", ").collect()
}

/// 是不是正好两位小数的数。
fn two_decimals(s: &str) -> bool {
    s.parse::<f64>().is_ok_and(f64::is_finite) && s.split_once('.').is_some_and(|(_, f)| f.len() == 2)
}

/// 是不是 `yyyy-MM-dd_HH.mm.ss`。
fn is_date(s: &str) -> bool {
    let shape: String = s.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    shape == "0000-00-00_00.00.00"
}

/// 写几个函数，重读，建好记分项 `o`。
fn with_functions(functions: &[(&str, &str)]) -> CommandGame {
    let mut c = CommandGame::new();
    for (id, lines) in functions {
        c.write_function(id, lines);
    }
    c.reload();
    c.ok("scoreboard objectives add o dummy");
    c
}

/// 跟踪 `name`，要没有错误、正好一条反馈，得到这条反馈和跟踪文件的内容。文件名是反馈的最后一个参数。
fn trace(c: &mut CommandGame, name: &str) -> (String, String) {
    let line = format!("debug function {name}");
    let o = c.run_as(ADMIN, &line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    let said: Vec<String> = o.feedback.iter().map(text).collect();
    // 函数里各条命令的反馈都写进文件，不给玩家
    let [one] = said.as_slice() else { panic!("{line} 的反馈不是正好一条：{said:?}") };
    let file = one.strip_suffix(')').and_then(|l| l.rsplit_once(", ")).map(|(_, f)| f).unwrap_or_else(|| panic!("反馈里没有文件名：{one}"));
    let date = file.strip_prefix("debug-trace-").and_then(|f| f.strip_suffix(".txt"));
    assert!(date.is_some_and(is_date), "文件名不是 debug-trace-<日期>.txt：{file}");
    let body = std::fs::read_to_string(c.host.debug.join(file)).expect("跟踪文件读不出来");
    // 原版用系统的换行
    (one.replace(file, "<文件>"), body.replace("\r\n", "\n"))
}

/// 聊天栏里的字，取出来清空。
fn chat(c: &mut CommandGame) -> Vec<String> {
    std::mem::take(&mut c.host.chat).into_iter().map(|m| m.0).collect()
}

/// `perf` 停下时的两句：得到（秒、刻数、每秒刻数，报告的文件名）。
fn perf_result(said: &[String]) -> (Vec<String>, String) {
    let [stopped, saved] = said else { panic!("停下时不是正好两句：{said:?}") };
    let stopped = args(stopped, "commands.perf.stopped").into_iter().map(str::to_string).collect();
    let [name] = args(saved, "commands.perf.reportSaved")[..] else { panic!("reportSaved 不是一个参数：{saved}") };
    (stopped, name.to_string())
}

// ---------------- debug 命令 ----------------

// commands-chat / debug 命令 / 开始再停
#[test]
fn debug_start_then_stop() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ADMIN, "debug start"), (0, vec!["commands.debug.started".to_string()]));
    c.tick(20);
    let (value, said) = go(&mut c, ADMIN, "debug stop");
    assert_eq!(said.len(), 1, "{said:?}");
    let a = args(&said[0], "commands.debug.stopped");
    assert_eq!(a.len(), 3, "{said:?}");
    assert_eq!(a[1], "20", "刻数");
    assert!(two_decimals(a[0]) && two_decimals(a[2]), "秒和每秒刻数要两位小数：{said:?}");
    // 返回每秒刻数取整；反馈里的是四舍五入过的，最多差 1
    let tps: f64 = a[2].parse().expect("每秒刻数");
    assert!(tps > 0.0 && (tps - value as f64).abs() <= 1.0, "返回 {value}，反馈里是 {tps}");
}

// commands-chat / debug 命令 / 重复开始
#[test]
fn debug_start_twice() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "debug start");
    assert_eq!(key(&mut c, ADMIN, "debug start"), "commands.debug.alreadyRunning");
    // 真的开始计时以后也一样
    c.tick(1);
    assert_eq!(key(&mut c, ADMIN, "debug start"), "commands.debug.alreadyRunning");
}

// commands-chat / debug 命令 / 没开始就停
#[test]
fn debug_stop_without_start() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ADMIN, "debug stop"), "commands.debug.notRunning");
    // 停过以后再停也是没在计时
    go(&mut c, ADMIN, "debug start");
    c.tick(1);
    go(&mut c, ADMIN, "debug stop");
    assert_eq!(key(&mut c, ADMIN, "debug stop"), "commands.debug.notRunning");
}

// commands-chat / debug 命令 / 跟踪一个函数
#[test]
fn debug_function_traces() {
    let mut c = with_functions(&[("t:a", "scoreboard players set #a o 5\nfunction t:b\n"), ("t:b", "say hi\n")]);
    let (said, body) = trace(&mut c, "t:a");
    assert_eq!(said, "commands.debug.function.success.single(2, t:a, <文件>)");
    assert_eq!(c.score("#a", "o"), Some(5), "函数要真的执行");
    assert_eq!(chat(&mut c), [format!("chat.type.announcement({PLAYER_NAME}, hi)")]);

    let lines: Vec<&str> = body.lines().collect();
    assert_eq!(lines.first(), Some(&"t:a"), "{body}");
    // 依次有：设分数的命令、它的返回值、调 t:b、say
    let mut from = 0;
    let mut indent = Vec::new();
    for want in ["[C] scoreboard players set #a o 5", "[R = 5] scoreboard players set #a o 5", "[F] t:b size=1", "[C] say hi -> 1"] {
        let i = lines[from..].iter().position(|l| l.trim_start() == want).unwrap_or_else(|| panic!("第 {from} 行起没有“{want}”：\n{body}"));
        from += i + 1;
        indent.push(lines[from - 1].len() - want.len());
    }
    assert_eq!(indent[3], indent[0] + 4, "t:b 里的比 t:a 里的多缩进 4 格：\n{body}");
}

// commands-chat / debug 命令 / 函数里不能再跟踪
#[test]
fn debug_function_no_recursion() {
    let mut c = with_functions(&[("t:a", "debug function t:b\n"), ("t:b", "say hi\n")]);
    // `debug` 要 3 级，默认按 2 级解析的函数里写不了
    assert_eq!(key(&mut c, ADMIN, "debug function t:a"), "arguments.function.unknown");
    c.commands.set_function_level(ADMIN);
    c.reload();
    let (said, body) = trace(&mut c, "t:a");
    assert_eq!(said, "commands.debug.function.success.single(1, t:a, <文件>)");
    assert!(body.contains("[E] commands.debug.function.noRecursion"), "{body}");
    assert!(chat(&mut c).is_empty(), "t:b 不能执行");
}

// commands-chat / debug 命令 / 没有这个函数
#[test]
fn debug_function_unknown() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ADMIN, "debug function t:nosuch"), "arguments.function.unknown");
    assert!(!c.host.debug.exists(), "没有这个函数时不建文件");
}

// commands-chat / debug 命令 / 补：要 3 级
#[test]
fn debug_needs_admin() {
    let mut c = with_functions(&[("t:a", "say hi\n")]);
    for line in ["debug start", "debug stop", "debug function t:a"] {
        denied(&mut c, GM, line);
    }
    assert!(chat(&mut c).is_empty(), "权限不够时函数不能执行");
    go(&mut c, ADMIN, "debug start");
}

// commands-chat / debug 命令 / 补：写在 return run 后面
#[test]
fn debug_function_in_return_run() {
    let mut c = with_functions(&[("t:a", "say hi\n")]);
    assert_eq!(key(&mut c, ADMIN, "return run debug function t:a"), "commands.debug.function.noReturnRun");
    assert!(chat(&mut c).is_empty(), "函数不能执行");
    assert!(!c.host.debug.exists(), "不建文件");
}

// commands-chat / debug 命令 / 补：跟踪文件逐行（`DebugCommand.Tracer`）
#[test]
fn debug_function_trace_text() {
    let a = "say hi\n\
             scoreboard players set #a o 5\n\
             function t:b\n\
             scoreboard players set #a nosuch 1\n\
             execute as @s run scoreboard players set #a nosuch 2\n\
             say end\n";
    let mut c = with_functions(&[("t:a", a), ("t:b", "say yo\n")]);
    let (said, body) = trace(&mut c, "t:a");
    assert_eq!(said, "commands.debug.function.success.single(6, t:a, <文件>)");
    // 第 4 条的错误给了执行者，[M] 接在 [E] 后面；第 5 条分叉过，错误不给执行者，[E] 后面直接是第 6 条
    let want = [
        "t:a",
        "    [F] t:a size=6",
        "        [C] say hi -> 1",
        "        [C] scoreboard players set #a o 5",
        "            [M] commands.scoreboard.players.set.success.single([o], #a, 5)",
        "        [R = 5] scoreboard players set #a o 5",
        "        [C] function t:b",
        "            [M] commands.function.scheduled.single(t:b)",
        "        [F] t:b size=1",
        "            [C] say yo -> 1",
        "        [C] scoreboard players set #a nosuch 1",
        "            [E] arguments.objective.notFound(nosuch)                [M] arguments.objective.notFound(nosuch)",
        "        [C] execute as @s run scoreboard players set #a nosuch 2",
        "            [E] arguments.objective.notFound(nosuch)        [C] say end -> 1",
        "",
    ];
    assert_eq!(body.split('\n').collect::<Vec<_>>(), want, "\n{body}");
}

// commands-chat / debug 命令 / 补：函数里调的函数，反馈也写进文件
//
// `FunctionCommand.modifySenderForExecution` 的 `withSuppressedOutput` 在执行者 `alwaysAccepts()` 时什么都不做，跟踪器的
// `alwaysAccepts()` 是真，所以里层的函数不是静默的。
#[test]
fn debug_function_trace_inner_feedback() {
    let mut c = with_functions(&[("t:a", "function t:b\n"), ("t:b", "scoreboard players set #a o 5\n")]);
    let (_, body) = trace(&mut c, "t:a");
    let want = [
        "t:a",
        "    [F] t:a size=1",
        "        [C] function t:b",
        "            [M] commands.function.scheduled.single(t:b)",
        "        [F] t:b size=1",
        "            [C] scoreboard players set #a o 5",
        "                [M] commands.scoreboard.players.set.success.single([o], #a, 5)",
        "            [R = 5] scoreboard players set #a o 5",
        "",
    ];
    assert_eq!(body.split('\n').collect::<Vec<_>>(), want, "\n{body}");
}

// commands-chat / debug 命令 / 补：函数里调的函数有返回值，`commands.function.result` 写进文件，不给玩家
#[test]
fn debug_function_trace_inner_result() {
    let mut c = with_functions(&[("t:a", "function t:b\n"), ("t:b", "return 5\n")]);
    let (said, body) = trace(&mut c, "t:a");
    assert_eq!(said, "commands.debug.function.success.single(1, t:a, <文件>)");
    // `return` 自己安排执行，没有 ` -> 返回值`
    let want = [
        "t:a",
        "    [F] t:a size=1",
        "        [C] function t:b",
        "            [M] commands.function.scheduled.single(t:b)",
        "        [F] t:b size=1",
        "            [C] return 5",
        "                [M] commands.function.result(t:b, 5)",
        "",
    ];
    assert_eq!(body.split('\n').collect::<Vec<_>>(), want, "\n{body}");
}

// commands-chat / debug 命令 / 补：函数标签里有两个函数
#[test]
fn debug_function_tag() {
    let mut c = CommandGame::new();
    c.write_function("t:a", "say 1\nsay 2\n");
    c.write_function("t:b", "say 3\n");
    c.write("data/t/tags/function/both.json", r#"{"values":["t:a","t:b"]}"#);
    c.reload();
    let (said, body) = trace(&mut c, "#t:both");
    // 行数加起来，几个函数
    assert_eq!(said, "commands.debug.function.success.multiple(3, 2, <文件>)");
    let want = [
        "t:a",
        "    [F] t:a size=2",
        "        [C] say 1 -> 1",
        "        [C] say 2 -> 1",
        "t:b",
        "    [F] t:b size=1",
        "        [C] say 3 -> 1",
        "",
    ];
    assert_eq!(body.split('\n').collect::<Vec<_>>(), want, "\n{body}");
}

// commands-chat / debug 命令 / 补：开始后一刻没走就停
#[test]
fn debug_stop_at_once() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "debug start");
    // 还没真的开始计时：`EmptyProfileResults`，0 刻除以 0 秒
    assert_eq!(go(&mut c, ADMIN, "debug stop"), (0, vec!["commands.debug.stopped(0.00, 0, NaN)".to_string()]));
}

// commands-chat / debug 命令 / 补：一刻没走就停，计时并没有取消
//
// `MinecraftServer.stopTimeProfiler` 这时不清 `debugCommandProfilerDelayStart`，下一刻照样开始计时。
#[test]
fn debug_stop_at_once_keeps_running() {
    let mut c = CommandGame::new();
    go(&mut c, ADMIN, "debug start");
    go(&mut c, ADMIN, "debug stop");
    assert_eq!(key(&mut c, ADMIN, "debug start"), "commands.debug.alreadyRunning");
    c.tick(3);
    let (_, said) = go(&mut c, ADMIN, "debug stop");
    assert_eq!(args(&said[0], "commands.debug.stopped")[1], "3", "{said:?}");
    assert_eq!(key(&mut c, ADMIN, "debug stop"), "commands.debug.notRunning");
}

// commands-chat / debug 命令 / 补：跟踪完以后，普通命令的反馈照常
#[test]
fn feedback_after_trace() {
    let mut c = with_functions(&[("t:a", "scoreboard players set #a o 5\n")]);
    let (_, before) = trace(&mut c, "t:a");
    assert_eq!(go(&mut c, GM, "scoreboard players set #a o 6"), (6, vec!["commands.scoreboard.players.set.success.single([o], #a, 6)".to_string()]));
    let o = c.run("scoreboard players set #a nosuch 1");
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), ["arguments.objective.notFound(nosuch)"]);
    // 也没有接着写进文件
    let files: Vec<_> = std::fs::read_dir(&c.host.debug).expect("debug 目录").map(|f| f.expect("文件").path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(std::fs::read_to_string(&files[0]).expect("跟踪文件").replace("\r\n", "\n"), before);
}

// ---------------- perf 命令只在专用服务器有 ----------------

// commands-chat / perf 命令只在专用服务器有 / 单人里没有
#[test]
fn perf_not_in_singleplayer() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, OWNER, "perf start"), "command.unknown.command");
    assert_eq!(key(&mut c, OWNER, "perf stop"), "command.unknown.command");
    let listed = |c: &CommandGame| {
        let suggested = c.commands.suggest("pe", OWNER).iter().any(|s| s == "perf");
        let usage = c.commands.usage(OWNER).iter().any(|l| l.trim_start_matches('/').split(' ').next() == Some("perf"));
        (suggested, usage)
    };
    assert_eq!(listed(&c), (false, false), "补全和 help 都不列");
    // 专用服务器上都有，说明上面查的地方是对的
    assert_eq!(listed(&CommandGame::dedicated()), (true, true));
}

// commands-chat / perf 命令只在专用服务器有 / 专用服务器上自动停
#[test]
fn perf_stops_by_itself() {
    let mut c = CommandGame::dedicated();
    assert_eq!(go(&mut c, OWNER, "perf start"), (0, vec!["commands.perf.started".to_string()]));
    c.tick(195);
    assert_eq!(chat(&mut c), Vec::<String>::new(), "还没到 10 秒");
    c.tick(10);
    let (stopped, name) = perf_result(&chat(&mut c));
    assert_eq!(stopped.len(), 3, "{stopped:?}");
    let ticks: usize = stopped[1].parse().expect("刻数");
    assert!((195..=205).contains(&ticks), "刻数 {ticks}");
    assert!(two_decimals(&stopped[0]) && two_decimals(&stopped[2]), "秒和每秒刻数要两位小数：{stopped:?}");

    // 文件名是 <日期>-<世界名>-26.3.zip
    let date = name.strip_suffix("-26.3.zip").and_then(|n| n.get(..19));
    assert!(date.is_some_and(is_date), "报告的名字：{name}");
    let file = std::fs::File::open(c.host.debug.join("profiling").join(&name)).expect("报告不在 debug/profiling 里");
    let mut zip = zip::ZipArchive::new(file).expect("报告打不开");
    let mut read = |entry: &str| {
        let mut s = String::new();
        zip.by_name(entry).unwrap_or_else(|e| panic!("报告里没有 {entry}：{e}")).read_to_string(&mut s).expect("读不出来");
        s
    };
    let (system, csv) = (read("system.txt"), read("server/metrics/ticking.csv"));

    assert!(system.contains("26.3"), "{system}");
    // 没有用户名和本机路径
    let mut private = vec![PLAYER_NAME.to_string(), env!("CARGO_MANIFEST_DIR").to_string(), c.host.debug.display().to_string()];
    private.extend(["USERNAME", "USER", "USERPROFILE", "HOME", "COMPUTERNAME"].iter().filter_map(|v| std::env::var(v).ok()).filter(|v| !v.is_empty()));
    for p in &private {
        assert!(!system.contains(p.as_str()), "system.txt 里有 {p}：\n{system}");
    }
    assert!(!system.contains(":\\") && !system.contains("/home/") && !system.contains("/Users/"), "system.txt 里有路径：\n{system}");
    // 表格除了表头全是数，一刻一行，不会有别的东西
    let mut rows = csv.lines();
    let head = rows.next().unwrap_or_default();
    assert!(head.starts_with("@tick,"), "表头：{head}");
    let width = head.split(',').count();
    let rows: Vec<&str> = rows.collect();
    assert_eq!(rows.len(), ticks, "一刻一行");
    for r in rows {
        assert!(r.split(',').count() == width && r.split(',').all(|v| v.parse::<f64>().is_ok()), "这一行不全是数：{r}");
    }

    // 停下以后就没在记录了
    assert_eq!(key(&mut c, OWNER, "perf stop"), "commands.perf.notRunning");
}

// commands-chat / perf 命令只在专用服务器有 / 没开始就停
#[test]
fn perf_stop_without_start() {
    let mut c = CommandGame::dedicated();
    assert_eq!(key(&mut c, OWNER, "perf stop"), "commands.perf.notRunning");
}

// commands-chat / perf 命令只在专用服务器有 / 补：要 4 级
#[test]
fn perf_needs_owner() {
    let mut c = CommandGame::dedicated();
    denied(&mut c, ADMIN, "perf start");
    denied(&mut c, ADMIN, "perf stop");
}

// commands-chat / perf 命令只在专用服务器有 / 补：已经在记录
#[test]
fn perf_start_twice() {
    let mut c = CommandGame::dedicated();
    go(&mut c, OWNER, "perf start");
    c.tick(1);
    assert_eq!(key(&mut c, OWNER, "perf start"), "commands.perf.alreadyRunning");
}

// commands-chat / perf 命令只在专用服务器有 / 补：提前停
#[test]
fn perf_stop_early() {
    let mut c = CommandGame::dedicated();
    go(&mut c, OWNER, "perf start");
    c.tick(5);
    // 停的那条命令自己没有反馈，下一刻才停下
    assert_eq!(go(&mut c, OWNER, "perf stop"), (0, Vec::new()));
    assert_eq!(chat(&mut c), Vec::<String>::new());
    c.tick(1);
    let (stopped, name) = perf_result(&chat(&mut c));
    let ticks: u32 = stopped[1].parse().expect("刻数");
    assert!((5..=6).contains(&ticks), "刻数 {ticks}");
    assert!(c.host.debug.join("profiling").join(name).is_file());
    // 停下以后可以再开始
    go(&mut c, OWNER, "perf start");
}

// commands-chat / perf 命令只在专用服务器有 / 补：开始的那一刻还不算在记录
//
// `startRecordingMetrics` 只记下要开始，下一刻开头（`createProfiler`）才换上记录器，`isRecordingMetrics` 在那之前是假。
#[test]
fn perf_not_recording_until_next_tick() {
    let mut c = CommandGame::dedicated();
    go(&mut c, OWNER, "perf start");
    assert_eq!(key(&mut c, OWNER, "perf stop"), "commands.perf.notRunning");
    assert_eq!(go(&mut c, OWNER, "perf start"), (0, vec!["commands.perf.started".to_string()]));
}

// ---------------- jfr 命令 ----------------

// commands-chat / jfr 命令 / 开始
#[test]
fn jfr_start() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, OWNER, "jfr start"), "commands.jfr.start.failed");
}

// commands-chat / jfr 命令 / 停
#[test]
fn jfr_stop() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, OWNER, "jfr stop"), "commands.jfr.dump.failed");
    // 原因照 `JfrProfiler.stop` 没在录时的异常
    let o = c.run_as(OWNER, "jfr stop");
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), ["commands.jfr.dump.failed(Not currently profiling)"]);
}

// commands-chat / jfr 命令 / 补：要 4 级
#[test]
fn jfr_needs_owner() {
    let mut c = CommandGame::new();
    denied(&mut c, ADMIN, "jfr start");
    denied(&mut c, ADMIN, "jfr stop");
}
