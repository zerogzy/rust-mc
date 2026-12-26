//! 场景测试：数据包的名单和 `datapack` 命令（openspec 变更 commands-chat，specs/commands-chat/spec.md）。
//!
//! 管 2 条需求：「数据包的启用和停用」（「停用的包里的结构」在客户端测）、「datapack 命令」。
//!
//! 用 `modtest::commandhost::CommandGame`：文字不翻译，是 `键(参数…)`；`datapacks` 是临时目录（`rmc-test-` 开头），测完自动删。
//! 期望值照规格和 26.3 的 `DataPackCommand`、`ReloadCommand`、`PackRepository`、`MinecraftServer.configurePackRepository`、
//! `PackSource`、`FileUtil`，`mod_data` 照 NeoForge 26.3 的 `ResourcePackLoader`。

use modtest::commandhost::{CommandGame, text};
use sim::commands::Commands;
use sim::commands::packs::Packs;
use sim::hooks::command::{CommandError, Feedback, PermissionLevel};
use std::path::PathBuf;

// ---------------- 辅助 ----------------

const ALL: PermissionLevel = PermissionLevel::All;
const GM: PermissionLevel = PermissionLevel::Gamemasters;
const OWNER: PermissionLevel = PermissionLevel::Owners;

/// 执行一行，要成功：没有错误，正好一个成功的结果。得到返回值和反馈的字。
fn go(c: &mut CommandGame, level: PermissionLevel, line: &str) -> (i32, Vec<String>) {
    let o = c.run_as(level, line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results.len(), 1, "{line} 的结果不是正好一个：{:?}", o.results);
    assert!(o.results[0].0, "{line} 没有成功：{:?}", o.results);
    (o.results[0].1, o.feedback.iter().map(text).collect())
}

/// 执行一行，要报错，得到那个错误；不能有成功的结果和成功的反馈，启用的包不能变。
fn bad(c: &mut CommandGame, level: PermissionLevel, line: &str) -> CommandError {
    let before = enabled(c);
    let o = c.run_as(level, line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
    // 错误自己的字是 `Failure`（`sendFailure`），不能有成功的
    assert!(o.feedback.iter().all(|f| matches!(f, Feedback::Failure(_))), "{line} 报了错还有成功的反馈：{:?}", o.feedback);
    assert_eq!(enabled(c), before, "{line} 报了错，启用的包变了");
    e
}

/// 执行一行，要报这个键、这些参数的错。
fn fails(c: &mut CommandGame, level: PermissionLevel, line: &str, key: &str, args: &[&str]) {
    let e = bad(c, level, line);
    assert_eq!((e.key(), e.args().iter().map(String::as_str).collect::<Vec<_>>()), (Some(key), args.to_vec()), "{line}");
}

/// 启用的包，后面的盖掉前面的。
fn enabled(c: &CommandGame) -> Vec<String> {
    c.commands.packs().enabled().to_vec()
}

/// 世界的 `datapacks` 目录。
fn dir(c: &CommandGame) -> PathBuf {
    c.commands.packs().dir().expect("测试世界有 datapacks 目录").to_path_buf()
}

/// `datapacks` 目录里的名字。
fn entries(c: &CommandGame) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir(c)).expect("读不了 datapacks").map(|e| e.expect("目录项").file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// 在包 `pack` 里写一个返回 `n` 的函数。
fn write_return(c: &CommandGame, pack: &str, id: &str, n: i32) {
    let (ns, path) = id.split_once(':').expect("要写命名空间");
    c.write_pack(pack, &format!("data/{ns}/function/{path}.mcfunction"), &format!("return {n}"));
}

/// 一局有 `file/a`、`file/b` 的游戏，都启用了：各有自己的函数 `a:f`、`b:f`，还有同名的 `s:f`（返回 1 和 2）。
fn two_packs() -> CommandGame {
    let mut c = CommandGame::new();
    for (pack, n) in [("a", 1), ("b", 2)] {
        write_return(&c, pack, &format!("{pack}:f"), n);
        write_return(&c, pack, "s:f", n);
    }
    c.reload();
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/a", "file/b"]);
    c
}

/// 同 [`two_packs`]，`file/b` 停用了。
fn b_disabled() -> CommandGame {
    let mut c = two_packs();
    go(&mut c, GM, r#"datapack disable "file/b""#);
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/a"]);
    c
}

/// `Pack.getChatLink`：`datapacks` 目录里的包。
fn world_link(id: &str) -> String {
    format!("[pack.nameAndSource({id}, pack.source.world)]")
}

fn unknown_function(c: &mut CommandGame, id: &str) {
    fails(c, GM, &format!("function {id}"), "arguments.function.unknown", &[id]);
}

// ---------------- 数据包的启用和停用 ----------------

// commands-chat / 数据包的启用和停用 / 停用后函数没了
#[test]
fn disabled_pack_has_no_functions() {
    let mut c = two_packs();
    assert_eq!(go(&mut c, GM, "function a:f").0, 1);
    go(&mut c, GM, r#"datapack disable "file/a""#);
    unknown_function(&mut c, "a:f");
    // 别的包不受影响
    assert_eq!(go(&mut c, GM, "function b:f").0, 2);
    // 再启用又有了
    go(&mut c, GM, r#"datapack enable "file/a""#);
    assert_eq!(go(&mut c, GM, "function a:f").0, 1);
}

// commands-chat / 数据包的启用和停用 / 边界：停用的包里的标签、数值提供器也不读
#[test]
fn disabled_pack_has_no_tags_or_providers() {
    let mut c = CommandGame::new();
    for pack in ["a", "b"] {
        c.write_pack(pack, &format!("data/{pack}/function/f.mcfunction"), &format!("scoreboard players add {pack} n 1"));
        c.write_pack(pack, "data/t/tags/function/all.json", &format!(r#"{{"values":["{pack}:f"]}}"#));
    }
    c.write_pack("a", "data/t/context_int_provider/n.json", r#"{"type":"minecraft:constant","value":7}"#);
    c.reload();
    c.ok("scoreboard objectives add n dummy");
    c.run("function #t:all");
    assert_eq!((c.score("a", "n"), c.score("b", "n")), (Some(1), Some(1)));
    assert_eq!(go(&mut c, GM, "compute default integer t:n").0, 7);

    go(&mut c, GM, r#"datapack disable "file/a""#);
    c.run("function #t:all");
    assert_eq!((c.score("a", "n"), c.score("b", "n")), (Some(1), Some(2)), "标签里只剩 file/b 的");
    assert_eq!(bad(&mut c, GM, "compute default integer t:n").key(), Some("argument.resource_or_id.no_such_element"));
}

// commands-chat / 数据包的启用和停用 / 名单随存档
#[test]
fn list_is_saved() {
    let mut c = two_packs();
    go(&mut c, GM, r#"datapack disable "file/a""#);
    c.save_and_load();
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/b"]);
    unknown_function(&mut c, "a:f");
    assert_eq!(go(&mut c, GM, "function b:f").0, 2);
}

// commands-chat / 数据包的启用和停用 / 边界：次序也随存档
#[test]
fn order_is_saved() {
    let mut c = b_disabled();
    go(&mut c, GM, r#"datapack enable "file/b" first"#);
    c.save_and_load();
    assert_eq!(enabled(&c), ["file/b", "vanilla", "mod_data", "file/a"]);
    assert_eq!(go(&mut c, GM, "function s:f").0, 1, "上面的 file/a 盖掉 file/b");
}

// commands-chat / 数据包的启用和停用 / 新放进来的包
#[test]
fn new_pack_is_enabled_on_reload() {
    let mut c = CommandGame::new();
    write_return(&c, "m", "s:f", 1);
    c.reload();
    // 名字排在前面，新来的还是放在最上面
    write_return(&c, "c", "s:f", 2);
    assert_eq!(go(&mut c, GM, "function s:f").0, 1, "没有 reload 时还没读");
    assert_eq!(go(&mut c, GM, "reload"), (0, vec!["commands.reload.success".to_string()]));
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/m", "file/c"]);
    assert_eq!(go(&mut c, GM, "function s:f").0, 2);
}

// commands-chat / 数据包的启用和停用 / 边界：世界关着时放进来的包，打开时启用
#[test]
fn new_pack_is_enabled_on_open() {
    let mut c = b_disabled();
    write_return(&c, "0new", "n:f", 3);
    c.save_and_load();
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/a", "file/0new"]);
    assert_eq!(go(&mut c, GM, "function n:f").0, 3);
    unknown_function(&mut c, "b:f");
}

// commands-chat / 数据包的启用和停用 / 停用的包重读时不会自己启用
#[test]
fn disabled_pack_stays_disabled_on_reload() {
    let mut c = two_packs();
    go(&mut c, GM, r#"datapack disable "file/a""#);
    go(&mut c, GM, "reload");
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/b"]);
    unknown_function(&mut c, "a:f");
}

// commands-chat / 数据包的启用和停用 / 边界：文件不在了的从启用的里去掉
#[test]
fn missing_pack_is_dropped() {
    // 重读时
    let mut c = two_packs();
    std::fs::remove_dir_all(dir(&c).join("a")).expect("删不了包");
    go(&mut c, GM, "reload");
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/b"]);
    unknown_function(&mut c, "a:f");
    fails(&mut c, GM, r#"datapack enable "file/a""#, "commands.datapack.unknown", &["file/a"]);

    // 打开世界时
    std::fs::remove_dir_all(dir(&c).join("b")).expect("删不了包");
    c.save_and_load();
    assert_eq!(enabled(&c), ["vanilla", "mod_data"]);
}

// commands-chat / 数据包的启用和停用 / 边界：没有名单的旧存档当作全部启用
#[test]
fn old_save_enables_all() {
    let mut c = two_packs();
    go(&mut c, GM, r#"datapack disable "file/a""#);
    c.commands = Commands::with_packs(Packs::open(Some(dir(&c)), None), &c.host.game.hooks);
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/a", "file/b"]);
    assert_eq!(go(&mut c, GM, "function a:f").0, 1);
}

// commands-chat / 数据包的启用和停用 / 边界：没有 pack.mcmeta 的目录不是数据包
#[test]
fn directory_without_mcmeta_is_not_a_pack() {
    let mut c = CommandGame::new();
    std::fs::create_dir_all(dir(&c).join("junk").join("data")).expect("建不了目录");
    go(&mut c, GM, "reload");
    assert_eq!(enabled(&c), ["vanilla", "mod_data"]);
    fails(&mut c, GM, r#"datapack enable "file/junk""#, "commands.datapack.unknown", &["file/junk"]);
}

// commands-chat / 数据包的启用和停用 / 边界：mod_data 必须启用，停用后又补在最上面
#[test]
fn mod_data_is_required() {
    let mut c = two_packs();
    go(&mut c, GM, "datapack disable mod_data");
    assert_eq!(enabled(&c), ["vanilla", "file/a", "file/b", "mod_data"]);
}

// ---------------- datapack 命令 ----------------

// commands-chat / datapack 命令 / 列出来
#[test]
fn list_both() {
    let mut c = b_disabled();
    let on = format!("commands.datapack.list.enabled.success(3, [pack.nameAndSource(vanilla, pack.source.builtin)], [mod_data], {})", world_link("file/a"));
    let off = format!("commands.datapack.list.available.success(1, {})", world_link("file/b"));
    // `listPacks` 先列启用的；返回两边的和
    assert_eq!(go(&mut c, GM, "datapack list"), (4, vec![on.clone(), off.clone()]));
    assert_eq!(go(&mut c, GM, "datapack list enabled"), (3, vec![on]));
    assert_eq!(go(&mut c, GM, "datapack list available"), (1, vec![off]));
}

// commands-chat / datapack 命令 / 边界：没有能启用的；要特性的内置包不列
#[test]
fn list_available_none() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "datapack list available"), (0, vec!["commands.datapack.list.available.none".to_string()]));
}

// commands-chat / datapack 命令 / 边界：list 会重新看目录，新包列在能启用的里，不自动启用
#[test]
fn list_rescans() {
    let mut c = CommandGame::new();
    write_return(&c, "a", "a:f", 1);
    // `getPack` 不看目录
    fails(&mut c, GM, r#"datapack enable "file/a""#, "commands.datapack.unknown", &["file/a"]);
    assert_eq!(go(&mut c, GM, "datapack list available"), (1, vec![format!("commands.datapack.list.available.success(1, {})", world_link("file/a"))]));
    assert_eq!(enabled(&c), ["vanilla", "mod_data"]);
    assert_eq!(go(&mut c, GM, r#"datapack enable "file/a""#).0, 3);
    assert_eq!(go(&mut c, GM, "function a:f").0, 1);
}

// commands-chat / datapack 命令 / 失败：list 后面多写了字
#[test]
fn list_unknown_argument() {
    let mut c = CommandGame::new();
    assert_eq!(bad(&mut c, GM, "datapack list foo").key(), Some("command.unknown.argument"));
}

// commands-chat / datapack 命令 / 指定次序
#[test]
fn enable_before() {
    let mut c = b_disabled();
    let done = format!("commands.datapack.modify.enable({})", world_link("file/b"));
    assert_eq!(go(&mut c, GM, r#"datapack enable "file/b" before "file/a""#), (4, vec![done]));
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/b", "file/a"]);
    assert_eq!(go(&mut c, GM, "function s:f").0, 1, "同名的函数用 file/a 的");
}

// commands-chat / datapack 命令 / 边界：别的几种次序；不写是放在最上面
#[test]
fn enable_positions() {
    for (place, want, winner) in [
        ("", ["vanilla", "mod_data", "file/a", "file/b"], 2),
        (" last", ["vanilla", "mod_data", "file/a", "file/b"], 2),
        (" first", ["file/b", "vanilla", "mod_data", "file/a"], 1),
        (r#" after "file/a""#, ["vanilla", "mod_data", "file/a", "file/b"], 2),
        (" after vanilla", ["vanilla", "file/b", "mod_data", "file/a"], 1),
    ] {
        let mut c = b_disabled();
        assert_eq!(go(&mut c, GM, &format!(r#"datapack enable "file/b"{place}"#)).0, 4, "{place}");
        assert_eq!(enabled(&c), want, "{place}");
        assert_eq!(go(&mut c, GM, "function s:f").0, winner, "{place}");
    }
}

// commands-chat / datapack 命令 / 失败：before、after 后面的包没有启用、不存在
#[test]
fn enable_beside_bad_pack() {
    let mut c = b_disabled();
    for place in ["before", "after"] {
        fails(&mut c, GM, &format!(r#"datapack enable "file/b" {place} "file/b""#), "commands.datapack.disable.failed", &["file/b"]);
        fails(&mut c, GM, &format!(r#"datapack enable "file/b" {place} "file/nosuch""#), "commands.datapack.unknown", &["file/nosuch"]);
    }
}

// commands-chat / datapack 命令 / 已经启用
#[test]
fn enable_already_enabled() {
    let mut c = b_disabled();
    for id in ["file/a", "vanilla"] {
        fails(&mut c, GM, &format!(r#"datapack enable "{id}""#), "commands.datapack.enable.failed", &[id]);
    }
}

// commands-chat / datapack 命令 / 没有这个包
#[test]
fn unknown_pack() {
    let mut c = b_disabled();
    for sub in ["enable", "disable"] {
        fails(&mut c, GM, &format!(r#"datapack {sub} "file/nosuch""#), "commands.datapack.unknown", &["file/nosuch"]);
    }
}

// commands-chat / datapack 命令 / 要特性的内置包
#[test]
fn enable_feature_pack() {
    let mut c = CommandGame::new();
    for id in ["minecart_improvements", "redstone_experiments", "trade_rebalance"] {
        fails(&mut c, GM, &format!("datapack enable {id}"), "commands.datapack.enable.failed.no_flags", &[id, &format!("minecraft:{id}")]);
    }
}

// commands-chat / datapack 命令 / 边界：disable 的反馈和返回值；没有启用的再停报错
#[test]
fn disable_result_and_failure() {
    let mut c = two_packs();
    let done = format!("commands.datapack.modify.disable({})", world_link("file/b"));
    assert_eq!(go(&mut c, GM, r#"datapack disable "file/b""#), (3, vec![done]));
    fails(&mut c, GM, r#"datapack disable "file/b""#, "commands.datapack.disable.failed", &["file/b"]);
}

// commands-chat / datapack 命令 / 建一个包
#[test]
fn create_pack() {
    let mut c = CommandGame::new();
    let line = r#"datapack create mypack "我的包""#;
    assert_eq!(go(&mut c, OWNER, line), (1, vec!["commands.datapack.create.success(mypack)".to_string()]));

    let root = dir(&c).join("mypack");
    assert!(root.join("data").is_dir());
    assert_eq!(std::fs::read_dir(root.join("data")).expect("data 目录").count(), 0, "是空的包");
    let meta = std::fs::read_to_string(root.join("pack.mcmeta")).expect("pack.mcmeta");
    let json: serde_json::Value = serde_json::from_str(&meta).expect("pack.mcmeta 是 json");
    // `SharedConstants.DATA_PACK_FORMAT_MAJOR` 是 121；`minorRange()` 两头写出来都只有主版本
    assert_eq!(json, serde_json::json!({ "pack": { "description": "我的包", "min_format": 121, "max_format": 121 } }));

    // 再建一次报错，原来的不动
    std::fs::write(root.join("data").join("keep.txt"), "x").expect("写不了文件");
    fails(&mut c, OWNER, line, "commands.datapack.create.already_exists", &["mypack"]);
    fails(&mut c, OWNER, r#"datapack create mypack "别的""#, "commands.datapack.create.already_exists", &["mypack"]);
    assert_eq!(std::fs::read_to_string(root.join("pack.mcmeta")).expect("pack.mcmeta"), meta);
    assert!(root.join("data").join("keep.txt").is_file());
}

// commands-chat / datapack 命令 / 边界：说明是文字组件。只有字的写成字符串，有样式的写成对象
#[test]
fn create_with_component() {
    let mut c = CommandGame::new();
    for (id, text, want) in [("a", r#"{text:"x"}"#, serde_json::json!("x")), ("b", r#"{text:"x",color:"red"}"#, serde_json::json!({ "text": "x", "color": "red" }))] {
        assert_eq!(go(&mut c, OWNER, &format!("datapack create {id} {text}")).0, 1);
        let meta = std::fs::read_to_string(dir(&c).join(id).join("pack.mcmeta")).expect("pack.mcmeta");
        let json: serde_json::Value = serde_json::from_str(&meta).expect("pack.mcmeta 是 json");
        assert_eq!(json["pack"]["description"], want);
    }
}

// commands-chat / datapack 命令 / 边界：建出来的包不自动启用，是能用的包
#[test]
fn created_pack_is_not_enabled() {
    let mut c = CommandGame::new();
    go(&mut c, OWNER, r#"datapack create mypack "我的包""#);
    assert_eq!(enabled(&c), ["vanilla", "mod_data"]);
    assert_eq!(go(&mut c, GM, "datapack list available"), (1, vec![format!("commands.datapack.list.available.success(1, {})", world_link("file/mypack"))]));
    assert_eq!(go(&mut c, GM, r#"datapack enable "file/mypack""#).0, 3);
    assert_eq!(enabled(&c), ["vanilla", "mod_data", "file/mypack"]);
}

// commands-chat / datapack 命令 / 边界：同名的是文件，也算已经有了
#[test]
fn create_over_a_file() {
    let mut c = CommandGame::new();
    let file = dir(&c).join("taken");
    std::fs::write(&file, "x").expect("写不了文件");
    fails(&mut c, OWNER, r#"datapack create taken "x""#, "commands.datapack.create.already_exists", &["taken"]);
    assert_eq!(std::fs::read_to_string(&file).expect("原来的文件"), "x");
}

// commands-chat / datapack 命令 / 名字不合格
#[test]
fn create_invalid_name() {
    let mut c = CommandGame::new();
    let outside = dir(&c).parent().expect("上一级目录").join("x");
    let before = outside.exists();
    // `FileUtil.isValidPathSegment`：只能是小写字母、数字、`-._`，不能是空的、`.`、`..`
    for id in ["../x", "..", ".", "", "a/b", "MyPack", "我的包"] {
        fails(&mut c, OWNER, &format!(r#"datapack create "{id}" "坏名字""#), "commands.datapack.create.invalid_name", &[id]);
    }
    // `FileUtil.isPathPartPortable`：Windows 保留的名字、以点结尾的
    for id in ["con", "nul.txt", "com1", "lpt9.a", "a."] {
        fails(&mut c, OWNER, &format!(r#"datapack create "{id}" "坏名字""#), "commands.datapack.create.invalid_full_name", &[id]);
    }
    assert_eq!(entries(&c), Vec::<String>::new(), "没有建任何目录");
    assert_eq!(outside.exists(), before, "没有建到外面去");
}

// commands-chat / datapack 命令 / 失败：权限不够
#[test]
fn permissions() {
    let mut c = two_packs();
    for line in ["datapack list", r#"datapack enable "file/a""#, r#"datapack disable "file/a""#, r#"datapack create p "x""#] {
        assert_eq!(bad(&mut c, ALL, line).key(), Some("command.unknown.command"), "{line}");
    }
    // `create` 单独要 4 级：`datapack` 读得过去，后面的不认识
    for level in [GM, PermissionLevel::Admins] {
        assert_eq!(bad(&mut c, level, r#"datapack create p "x""#).key(), Some("command.unknown.argument"));
    }
    assert_eq!(entries(&c), ["a", "b"]);
}

// commands-chat / datapack 命令 / 边界：补全，enable 列没启用的、disable 列启用的，要加引号的加上
#[test]
fn suggestions() {
    let c = b_disabled();
    assert_eq!(c.commands.suggest("datapack enable ", GM), [r#""file/b""#]);
    let mut on = c.commands.suggest("datapack disable ", GM);
    on.sort();
    assert_eq!(on, [r#""file/a""#, "mod_data", "vanilla"]);
}
