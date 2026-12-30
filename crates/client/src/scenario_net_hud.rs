//! 场景测试：记分板、血条、进度提示、世界边界的副本（openspec 变更 net-scoreboard，`specs/net-hud/spec.md`）。
//! 单人也走同进程的服务端，所以用一个 `Controller`：`game` 是服务端那份，`replica` 是客户端收到的。

use crate::camera::Controller;
use crate::testkit::Flat;
use glam::DVec3;
use sim::border::Border;
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;

struct Play {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Play {
    fn new(engine: Option<sim::commands::Commands>) -> Play {
        let feet = DVec3::new(0.5, 64.0, 0.5);
        let mut c = Controller::new(feet, GameMode::Creative);
        c.game.place(feet, 0.0, 0.0);
        if let Some(e) = engine {
            c.game.cmd.engine = e;
            let me = c.game.cmd.me.clone();
            c.game.set_me(me);
        }
        let mut p = Play { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        p.tick();
        p
    }

    fn tick(&mut self) {
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }

    /// 执行一行，走一刻。
    fn run(&mut self, line: &str) {
        let out = crate::vanilla_commands::execute(line, PermissionLevel::Owners, &mut self.c, &mut self.w);
        assert!(out.error.is_none(), "`{line}` 报错：{:?}", out.error);
        self.tick();
    }
}

// net-hud / 记分板发给客户端 / 侧边栏一样
#[test]
fn 侧边栏一样() {
    let mut p = Play::new(None);
    let me = p.c.game.cmd.me.name.clone();
    // 每一步以后侧边栏有几行，None 是没有侧边栏
    let steps: [(&str, Option<usize>); 24] = [
        ("scoreboard objectives add a dummy {text:\"标题\",color:gold}", None),
        ("scoreboard players set x a 3", None),
        ("scoreboard objectives setdisplay sidebar a", Some(1)),
        ("scoreboard players set y a 7", Some(2)),
        ("scoreboard players add x a 9", Some(2)),
        ("scoreboard players display name x a {text:\"小明\",color:aqua}", Some(2)),
        ("scoreboard players display numberformat x a styled {color:green}", Some(2)),
        ("scoreboard players display numberformat y a fixed \"很多\"", Some(2)),
        ("scoreboard objectives modify a numberformat blank", Some(2)),
        ("scoreboard players set z a 1", Some(3)),
        ("scoreboard objectives modify a displayname \"新标题\"", Some(3)),
        ("team add t", Some(3)),
        ("team modify t color red", Some(3)),
        ("team modify t prefix {text:\"[红]\",color:yellow}", Some(3)),
        ("team join t y", Some(3)),
        ("scoreboard objectives add b dummy", Some(3)),
        ("scoreboard objectives setdisplay sidebar.team.red b", Some(3)),
        // 自己进了红队，看红队的那一个
        ("team join t @s", Some(0)),
        ("scoreboard players set q b 5", Some(1)),
        ("team leave @s", Some(3)),
        ("scoreboard players reset y a", Some(2)),
        ("team remove t", Some(2)),
        ("scoreboard objectives setdisplay sidebar b", Some(1)),
        ("scoreboard objectives remove b", None),
    ];
    for (line, rows) in steps {
        p.run(line);
        let (mine, theirs) = (p.c.replica.hud.board.sidebar(&me), p.c.game.cmd.engine.sidebar());
        assert_eq!(theirs.as_ref().map(|s| s.lines.len()), rows, "前提：`{line}` 以后几行");
        assert_eq!(mine, theirs, "`{line}` 以后");
    }
}

// net-hud / 血条发给客户端 / 血条跟着变
#[test]
fn 血条跟着变() {
    let mut p = Play::new(None);
    let steps = [
        ("bossbar add t:a {text:\"末影龙\",color:light_purple}", 0),
        ("bossbar set t:a players @s", 1),
        ("bossbar add t:b \"第二条\"", 1),
        ("bossbar set t:b players @s", 2),
        ("bossbar set t:a value 60", 2),
        ("bossbar set t:a color purple", 2),
        ("bossbar set t:a style notched_10", 2),
        ("bossbar set t:a name \"改了\"", 2),
        ("bossbar set t:b visible false", 1),
        ("bossbar remove t:a", 0),
    ];
    for (line, n) in steps {
        p.run(line);
        let look = |b: &sim::commands::display::BossBar| (b.name.clone(), b.color, b.style, (b.progress() * 1000.0).round());
        let theirs: Vec<(sim::text::Text, usize, usize, f32)> = p.c.game.cmd.engine.boss_bars().map(look).collect();
        let mine: Vec<_> = p.c.replica.hud.bars.iter().map(look).collect();
        assert_eq!(theirs.len(), n, "前提：`{line}` 以后几条");
        assert_eq!(mine, theirs, "`{line}` 以后");
    }
}

// net-hud / 进度提示发给客户端 / 完成了弹一次
#[test]
fn 进度提示弹一次() {
    let hooks = sim::hooks::build(&[], &sim::hooks::Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let root = crate::save::testkit::temp_root("net-hud-pack");
    let advancement = r#"{"display":{"icon":{"id":"minecraft:diamond"},"title":"头一个","description":"x","background":"minecraft:gui/x","frame":"goal"},"criteria":{"x":{"trigger":"minecraft:impossible"}}}"#;
    for (path, text) in [("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#), ("data/t/advancement/a.json", advancement)] {
        let f = root.join("rmc-test-pack").join(path);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    let engine = sim::commands::Commands::new(Some(root.clone()), &hooks);
    std::fs::remove_dir_all(&root).unwrap();

    let mut p = Play::new(Some(engine));
    p.run("advancement grant @s only t:a");
    p.tick();
    let toasts = std::mem::take(&mut p.c.replica.hud.toasts);
    let titles: Vec<String> = toasts.iter().map(|t| t.title.render(&|key, _| key.to_string())).collect();
    let seen: Vec<_> = toasts.iter().zip(&titles).map(|(t, title)| (t.id.as_str(), t.icon.clone().map(|s| s.name()), title.as_str(), t.frame)).collect();
    assert_eq!(seen, [("t:a", Some("diamond"), "头一个", sim::commands::Frame::Goal)]);
    (0..5).for_each(|_| p.tick());
    assert_eq!(p.c.replica.hud.toasts, [], "只弹一次");
}

// net-hud / 世界边界发给客户端 / 边界跟着变
#[test]
fn 边界跟着变() {
    let mut p = Play::new(None);
    let same = |p: &Play, what: &str| {
        let key = |b: &Border| (b.center(), b.lerp_target(), b.lerp_time(), b.warning_blocks, b.warning_time);
        let (mine, theirs) = (&p.c.replica.level.border, &p.c.game.lv.border);
        assert_eq!(key(mine), key(theirs), "{what}");
        assert!((mine.size() - theirs.size()).abs() < 0.01, "{what}：{} 和 {}", mine.size(), theirs.size());
    };
    for line in ["worldborder set 200", "worldborder center 10 -20.5", "worldborder warning distance 9", "worldborder warning time 4"] {
        p.run(line);
        same(&p, line);
    }
    assert_eq!(p.c.replica.level.border.size(), 200.0, "前提：改到了");
    p.run("worldborder set 50 3");
    assert!(p.c.replica.level.border.lerp_time() > 0, "前提：在慢慢变");
    for t in 0..70 {
        same(&p, &format!("第 {t} 刻"));
        p.tick();
    }
    assert_eq!(p.c.replica.level.border.size(), 50.0);
}
