//! 场景测试：权威状态和本地状态分开（openspec 变更 authority-split，`specs/game-authority/spec.md`）。
//! 「旧存档」和「存档里的掉落物」两个场景在 `scenario_game_authority_save.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 走刻用游戏每帧的入口 `Controller::frame`，不开声卡；只测权威一侧的直接用 `Game`，不建 `Controller` 和 `Fx`；
//! - "每一刻里看到的时刻"看 `lv.clock`、`lv.day`：世界每刻从世界时间抄过去的那份；
//! - "画面用的时刻"是 `c.game.time.view(c.pt())`；
//! - 按秒推进时最后多给 1 微秒，免得浮点误差让最后一刻差一点点没走。

use crate::camera::Controller;
use crate::game::{Game, Out, Particle, Show, Source};
use crate::interact::{EditWorld, Sight};
use crate::options::Act;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::Stack;
use sim::level::Event;
use sim::player::{GameMode, Keys, Options, Player};
use sim::vitals::Cause;
use world::BlockId;
use world::blocks::reg;

// ---------------- 辅助 ----------------

/// 玩家站的地方。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 床头那一格；床尾在 (0, 64, 1)。
const BED: IVec3 = IVec3::new(0, 64, 0);
/// 床边。
const BESIDE: DVec3 = DVec3::new(2.5, 64.0, 0.5);

fn fx() -> crate::fx::Fx {
    crate::fx::Fx::new(crate::sound::Sounds::without_device(None))
}

/// 平地上放着一张红床。
fn bed_world() -> Flat {
    let r = reg();
    let head = r.with(r.with(r.default_of("red_bed").expect("应有红床"), "facing", "north"), "part", "head");
    let foot = r.with(head, "part", "foot");
    let mut w = Flat::default();
    w.apply(&[(BED.to_array(), head), ([0, 64, 1], foot)]);
    w
}

/// 按物品名字造一叠。
fn stack(name: &str, count: u8) -> Stack {
    Stack::named(name, count).unwrap_or_else(|| panic!("应有物品 {name}"))
}

/// 一局游戏：生存玩家，倍速 1。
struct Play<W> {
    c: Controller,
    w: W,
    fx: crate::fx::Fx,
}

impl<W: EditWorld> Play<W> {
    fn new(w: W, pos: DVec3, time: f64) -> Self {
        let mut c = Controller::new(pos, GameMode::Survival);
        c.game.place(pos, 0.0, 0.0);
        c.game.time.set(time);
        c.game.time.speed = 1.0;
        c.game.time.paused = false;
        Self { c, w, fx: fx() }
    }

    fn frame(&mut self, dt: f64) {
        self.c.frame(dt, &mut self.w, &mut self.fx);
    }

    /// 走一刻。
    fn tick(&mut self) {
        let n = self.c.game.ticks;
        self.frame(0.05);
        assert_eq!(self.c.game.ticks, n + 1, "前提：一次正好走一刻");
    }

    /// 每帧 `dt` 秒，一共 `secs` 秒；零头单独一帧。每帧之后调一次 `each`。
    fn run(&mut self, secs: f64, dt: f64, mut each: impl FnMut(&mut Self)) {
        let n = (secs / dt).floor() as u32;
        for _ in 0..n {
            self.frame(dt);
            each(self);
        }
        self.frame(secs - n as f64 * dt + 1e-6);
        each(self);
    }

    fn now(&self) -> f64 {
        self.c.game.time.now()
    }

    /// 画面用的时刻。
    fn seen(&self) -> f64 {
        self.c.game.time.view(self.c.pt())
    }
}

/// 只有权威状态：生存玩家满血站在 [`FEET`]，没有护甲，不在飞。
fn game() -> Game {
    let mut g = Game::new(FEET, GameMode::Survival);
    g.player.flying = false;
    assert_eq!(g.player.vitals.health, 20.0, "前提：满血");
    assert!(g.inv.armor.iter().all(Option::is_none), "前提：没有护甲");
    assert_eq!((g.player.pos, g.player.delta), (FEET, DVec3::ZERO), "前提：站着不动");
    assert!(g.lv.events.is_empty() && g.drops.list.is_empty(), "前提：什么都还没发生");
    g
}

/// 只结算这些事，返回事件表。
fn settle(g: &mut Game, events: Vec<Event>) -> Vec<Show> {
    g.lv.events = events;
    let shows = g.settle(&Sight(&Flat::default()));
    assert!(g.lv.events.is_empty(), "结算完事件应都处理掉了");
    shows
}

/// 结算会改的玩家数据：位置、速度、血量、火、受伤的红光。
fn body(p: &Player) -> (DVec3, DVec3, f32, i32, i32) {
    (p.pos, p.delta, p.vitals.health, p.vitals.fire, p.vitals.hurt_time)
}

/// 玩家自己的受伤声。
fn is_hurt_sound(s: &Show) -> bool {
    matches!(s, Show::Sound { sound, source: Source::Players, .. } if sound.starts_with("entity.player.hurt"))
}

// ---------------- 权威状态单独成一个结构 ----------------

mod source {
    use std::path::{Path, PathBuf};

    /// 权威代码里不许出现的外部 crate。
    pub const CRATES: [&str; 3] = ["gfx", "winit", "egui"];
    /// 权威代码里不许引用的本 crate 模块。
    pub const MODULES: [&str; 8] = ["gui", "sound", "fx", "entities", "hand", "camera", "particles", "blockitem"];

    fn is_word(c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }

    /// 去掉注释，字符串只留一对引号。
    pub fn strip(src: &str) -> String {
        let s: Vec<char> = src.chars().collect();
        let at = |i: usize| s.get(i).copied().unwrap_or('\0');
        let mut out = String::with_capacity(src.len());
        let mut i = 0;
        while i < s.len() {
            let c = s[i];
            if c == '/' && at(i + 1) == '/' {
                while i < s.len() && s[i] != '\n' {
                    i += 1;
                }
            } else if c == '/' && at(i + 1) == '*' {
                let mut depth = 1;
                i += 2;
                while i < s.len() && depth > 0 {
                    match (s[i], at(i + 1)) {
                        ('/', '*') => (depth, i) = (depth + 1, i + 2),
                        ('*', '/') => (depth, i) = (depth - 1, i + 2),
                        _ => i += 1,
                    }
                }
                out.push(' ');
            } else if c == 'r' && matches!(at(i + 1), '"' | '#') && !out.ends_with(|c: char| is_word(c) && c != 'b') {
                // 原始字符串 r"…"、r#"…"#；r#名字 不是
                let hashes = s[i + 1..].iter().take_while(|&&c| c == '#').count();
                if at(i + 1 + hashes) != '"' {
                    out.push(c);
                    i += 1;
                    continue;
                }
                i += hashes + 2;
                while i < s.len() && !(s[i] == '"' && (1..=hashes).all(|k| at(i + k) == '#')) {
                    i += 1;
                }
                i += hashes + 1;
                out.push_str("\"\"");
            } else if c == '"' {
                i += 1;
                while i < s.len() && s[i] != '"' {
                    i += if s[i] == '\\' { 2 } else { 1 };
                }
                i += 1;
                out.push_str("\"\"");
            } else if c == '\'' && at(i + 1) == '\\' {
                // 转义的字符：'\''、'\\'、'\u{..}'
                i += 3;
                while i < s.len() && s[i] != '\'' {
                    i += 1;
                }
                i += 1;
                out.push(' ');
            } else if c == '\'' && at(i + 2) == '\'' {
                i += 3;
                out.push(' ');
            } else {
                out.push(c);
                i += 1;
            }
        }
        out
    }

    /// 开头的一个名字。
    fn head(s: &str) -> &str {
        let s = s.trim_start();
        &s[..s.find(|c: char| !is_word(c)).unwrap_or(s.len())]
    }

    /// 花括号里最外一层的各项。`s` 从 `{` 后面开始。
    fn items(s: &str) -> Vec<&str> {
        let (mut depth, mut from, mut v) = (0, 0, Vec::new());
        for (i, c) in s.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                ',' | '}' if depth == 0 => {
                    v.push(&s[from..i]);
                    from = i + 1;
                    if c == '}' {
                        break;
                    }
                }
                _ => {}
            }
        }
        v
    }

    /// 源码里不该有的引用。
    pub fn banned(src: &str) -> Vec<String> {
        let s = strip(src);
        let mut bad: Vec<String> = s.split(|c: char| !is_word(c)).filter(|w| CRATES.contains(w)).map(str::to_string).collect();
        // game.rs 里的 super 就是 crate 根，一样查
        for root in ["crate", "super"] {
            for (i, _) in s.match_indices(root) {
                if s[..i].ends_with(is_word) {
                    continue;
                }
                let Some(rest) = s[i + root.len()..].trim_start().strip_prefix("::") else { continue };
                let rest = rest.trim_start();
                let list = rest.strip_prefix('{').map_or_else(|| vec![rest], items);
                for it in list {
                    let it = it.trim_start();
                    if MODULES.contains(&head(it)) {
                        bad.push(format!("{root}::{}", head(it)));
                    }
                    // 整个引进来就看不出用了哪些
                    if root == "crate" && it.starts_with('*') {
                        bad.push("crate::*".into());
                    }
                }
            }
        }
        bad
    }

    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("读不了 {}：{e}", dir.display())) {
            let p = e.expect("读目录").path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// `crates/game/src` 下全部源码：(路径, 内容)。
    pub fn read() -> Vec<(PathBuf, String)> {
        let mut files = Vec::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../game/src"), &mut files);
        files
            .into_iter()
            .map(|p| {
                let s = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("读不了 {}：{e}", p.display()));
                (p, s)
            })
            .collect()
    }
}

// game-authority / 权威状态单独成一个结构 / 权威代码不碰表现
#[test]
fn 权威代码不引用表现的模块() {
    let files = source::read();
    assert!(!files.is_empty(), "前提：读到了源码");
    for (path, src) in &files {
        assert!(!src.trim().is_empty(), "前提：{} 不是空的", path.display());
        let bad = source::banned(src);
        assert!(bad.is_empty(), "{} 不应引用 {bad:?}", path.display());
    }
}

/// 上面那个测试靠的检查本身：各种写法都认得出，注释、字符串和别的名字不误报。
#[test]
fn 引用检查认得出各种写法() {
    for src in [
        "use crate::gui;",
        "use crate::gui::chat::Chat;",
        "fn f() { crate::sound::play() }",
        "use crate::{gui, interact};",
        "use crate::{\n    interact::{Sight, EditWorld},\n    hand::Hands,\n};",
        "use super::camera::Controller;",
        "use super::super::fx;",
        "use crate::*;",
        "use gfx::Camera;",
        "let c = '\"'; use crate::fx; let d = '\"';",
        "let u = \"http://a\"; use crate::particles::P;",
        "let r = r#\"a\"b\"#; use crate::blockitem;",
        "fn f<'a>(x: &'a str) {} use winit::event;",
    ] {
        assert!(!source::banned(src).is_empty(), "应查出来：{src}");
    }
    for src in [
        "// crate::gui\nuse crate::interact;",
        "/* use crate::fx; /* gfx */ winit */ use crate::hooks;",
        "/// 见 [`crate::camera`]\nfn f() {}",
        "let s = \"crate::gui gfx\";",
        "use crate::{interact::{edit, hand}, hooks};",
        "use crate::fx_cmds; let gfx2 = p.sounds;",
        "use super::*;",
    ] {
        assert!(source::banned(src).is_empty(), "不应报：{src}，却报了 {:?}", source::banned(src));
    }
}

// game-authority / 权威状态单独成一个结构 / 提示由本地一侧显示
#[test]
fn 白天点床当场设重生点_提示给本地() {
    // 只有权威状态：重生点改了，提示放在 out 里
    let w = bed_world();
    let mut g = Game::new(BESIDE, GameMode::Survival);
    g.lv.day = 6000.0;
    assert!(!g.lv.is_night() && g.spawn.is_none(), "前提：白天，还没有重生点");
    g.lie_down(BED, &w);
    assert_eq!(g.spawn.map(|s| s.0), Some(BED), "重生点应当场改好");
    assert!(g.sleep.is_none(), "白天睡不着");
    // 照 26.3 `ServerPlayer.startSleepInBed`：两句话，重生点那句在聊天栏里，睡不了的原因在快捷栏上方
    assert_eq!(g.cmd.chat, [sim::text::Text::key("block.minecraft.set_spawn")], "聊天栏里应是「重生点已设置」");
    assert_eq!(g.out.len(), 1, "快捷栏上方应正好有一条提示");
    assert!(matches!(g.out[0], Out::Say("block.minecraft.bed.no_sleep", _)), "应是「你只能在夜间或雷暴中入眠」");

    // 从真的右键走一遍：提示到了本地一侧
    let mut p = Play::new(bed_world(), BESIDE, 6000.0);
    p.tick();
    assert!(p.c.game.spawn.is_none() && p.c.say.is_none(), "前提：还没点床");
    let d = DVec3::new(0.5, 64.3, 0.5) - (p.c.game.player.pos + DVec3::Y * p.c.game.player.eye_height_target() as f64);
    p.c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
    p.c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
    assert!(p.c.act(Act::Use, true), "前提：使用键归 Controller 管");
    p.tick();
    p.c.act(Act::Use, false);
    assert_eq!(p.c.game.spawn.map(|s| s.0), Some(BED), "点了床，重生点应改在权威状态里");
    assert_eq!(p.c.say, Some("block.minecraft.bed.no_sleep"), "本地一侧应收到睡不了的原因");
    assert!(p.c.game.out.is_empty(), "提示应已被本地一侧取走");
    // 聊天栏的话由服务端发过来，下一刻收到
    p.tick();
    let lines: Vec<String> = p.c.replica.chat.lines.iter().map(|l| l.to_string()).collect();
    assert_eq!(lines.len(), 1, "聊天栏里应正好收到一条：{lines:?}");
    assert!(lines[0].contains("block.minecraft.set_spawn"), "应是「重生点已设置」：{lines:?}");
}

// ---------------- 世界时间按刻推进 ----------------

// game-authority / 世界时间按刻推进 / 和帧长无关
#[test]
fn 世界时间和帧长无关() {
    for dt in [0.005, 0.016, 0.05] {
        let mut p = Play::new(Flat::default(), FEET, 1000.0);
        let (mut ticks, mut clocks) = (p.c.game.ticks, Vec::new());
        p.run(5.0, dt, |p| {
            let n = p.c.game.ticks;
            assert!(n <= ticks + 1, "前提：一帧最多走一刻");
            if n > ticks {
                clocks.push(p.c.game.lv.clock);
            }
            ticks = n;
        });
        assert_eq!(clocks.len(), 100, "每帧 {dt} 秒：5 秒应是 100 刻");
        assert!((p.now() - 1100.0).abs() < 1e-6, "每帧 {dt} 秒：世界时间应前进 100 刻，实际到了 {}", p.now());
        assert!(clocks.windows(2).all(|w| w[1] == w[0] + 1), "每帧 {dt} 秒：每一刻看到的时刻都应比上一刻大 1：{clocks:?}");

        // 一帧里补跑 5 刻也一样，各走各的
        let (n, last) = (p.c.game.ticks, p.c.game.lv.clock);
        p.frame(0.25);
        assert_eq!(p.c.game.ticks, n + 5, "前提：一帧补跑了 5 刻");
        assert_eq!(p.c.game.lv.clock, last + 5, "补跑的每一刻看到的时刻也都应大 1");
        assert!((p.now() - 1105.0).abs() < 1e-6, "补跑 5 刻，世界时间应前进 5，实际到了 {}", p.now());
    }
}

// game-authority / 世界时间按刻推进 / 画面平滑
#[test]
fn 画面用的时刻每帧都前进() {
    let mut p = Play::new(Flat::default(), FEET, 1000.0);
    // 先走一刻：时刻刚定下来时没有上一刻，插值还没开始
    p.tick();
    let mut list = vec![p.seen()];
    for _ in 0..400 {
        p.frame(0.005);
        list.push(p.seen());
    }
    assert!(p.c.game.ticks >= 40, "前提：跨过了几十刻");
    for w in list.windows(2) {
        let d = w[1] - w[0];
        assert!(d > 0.0, "每帧都应前进：{} 之后是 {}", w[0], w[1]);
        assert!(d <= 1.0 + 1e-6, "相邻两帧不应差过一刻：{} 之后是 {}", w[0], w[1]);
    }
}

// game-authority / 世界时间按刻推进 / 昼夜速度和倍速
//
// 从正午到午夜每刻都走要几千刻，这里走三段：正午、天黑前后、午夜前后。
#[test]
fn 昼夜速度和倍速都算上() {
    /// 12500 以后慢一半。
    struct SlowNight;
    impl sim::hooks::TimeService for SlowNight {
        fn rate(&self, cx: &sim::hooks::TimeCtx) -> f64 {
            if cx.now >= 12500.0 { 0.5 } else { 1.0 }
        }
    }
    static SLOW: sim::hooks::ModDef = sim::hooks::ModDef { id: "slow_night", deps: &[], init: |r| r.time_service(SlowNight) };
    let mut p = Play::new(Flat::default(), FEET, 6000.0);
    p.c.game.lv.hooks = std::sync::Arc::new(sim::hooks::build(&[&SLOW], &sim::hooks::Env::default()).expect("应能装上"));
    p.c.game.time.speed = 2.0;
    let night = |t: f64| t >= 12500.0;
    let mut count = [0, 0];
    for (from, ticks) in [(6000.0, 20), (12480.0, 40), (17990.0, 40)] {
        p.c.game.time.set(from);
        for _ in 0..ticks {
            let before = p.now();
            p.tick();
            let want = if night(before) { 1.0 } else { 2.0 };
            let d = p.now() - before;
            assert!((d - want).abs() < 1e-9, "时刻 {before} 的这一刻应走 {want}，实际走了 {d}");
            count[night(before) as usize] += 1;
        }
    }
    assert!(p.now() > 18000.0, "前提：走过了午夜");
    assert!(count[0] >= 30 && count[1] >= 50, "前提：白天黑夜都走到了：{count:?}");
}

// game-authority / 世界时间按刻推进 / 停着
#[test]
fn 停着时时刻不变_刻数照常() {
    let mut p = Play::new(Flat::default(), FEET, 1000.0);
    p.tick();
    p.c.game.time.paused = true;
    // 再走一刻，停下之前那一刻的插值走完
    p.tick();
    let (now, seen, ticks) = (p.now(), p.seen(), p.c.game.ticks);
    for _ in 0..20 {
        p.tick();
        assert_eq!(p.now(), now, "停着时时刻不应变");
        assert_eq!(p.seen(), seen, "停着时画面用的时刻不应变");
    }
    assert_eq!(p.c.game.ticks, ticks + 20, "刻数应照常增加");
}

// game-authority / 世界时间按刻推进 / 睡到早上
#[test]
fn 睡到早上() {
    // 第三天晚上，第二天开头那一刻是 72000
    const NIGHT: f64 = 63000.0;
    const DAWN: f64 = 72000.0;
    for paused in [false, true] {
        let mut p = Play::new(bed_world(), BESIDE, NIGHT);
        p.c.game.time.paused = paused;
        p.tick();
        assert!(p.c.game.lv.is_night(), "前提：天黑了");
        // 下雨，剩的时间长到睡一觉也下不完
        p.c.game.lv.weather.set(1, 100_000);
        p.c.lie_down(BED, &p.w);
        assert!(p.c.game.sleep.is_some(), "前提：躺下了");

        let (mut n, mut list) = (0, Vec::new());
        while p.c.game.sleep.is_some() {
            assert!(n < 300, "停着 = {paused}：300 刻了还没醒，时刻 {}", p.now());
            assert!(p.c.game.lv.weather.raining, "前提：睡着时还在下雨");
            p.tick();
            list.push(p.now());
            n += 1;
        }
        assert!((100..=102).contains(&n), "停着 = {paused}：应睡够 100 刻，实际 {n}");
        assert!(list[..98].iter().all(|&t| t < NIGHT + 101.0), "停着 = {paused}：睡够之前时间应照常走：{list:?}");
        assert!(list.contains(&DAWN), "停着 = {paused}：时间应到 {DAWN}：{list:?}");
        // 醒来的那一刻可能已经接着走了 1
        let most = if paused { DAWN } else { DAWN + 1.0 };
        assert!(list.iter().all(|&t| t <= most), "停着 = {paused}：时间不应冲过第二天开头：{list:?}");
        assert!((DAWN..=most).contains(&p.now()), "停着 = {paused}：醒来时应是第二天开头，实际是 {}", p.now());
        assert!(!p.c.game.lv.weather.raining && !p.c.game.lv.weather.thundering, "停着 = {paused}：天气应重置");
    }
}

// game-authority / 世界时间按刻推进 / 命令改时刻
#[test]
fn 聊天栏命令改时刻() {
    let mut p = Play::new(Flat::default(), FEET, 1000.0);
    p.c.game.allow_commands = true;
    p.tick();
    p.frame(0.025);
    assert!((p.c.pt() - 0.5).abs() < 1e-3, "前提：画面在两刻中间");
    assert!(p.seen() < 1010.0, "前提：原来的时刻在 1000 附近");

    let tr = |key: &str, _: &[String]| key.to_string();
    let out = crate::commands::say("/time set 6000", &mut p.c, &mut p.w, &tr);
    let ok = matches!(&out, crate::commands::Reply::Lines(l) if l.len() == 1 && l[0].0 == "commands.time.set.absolute");
    assert!(ok, "前提：命令成功了：{out:?}");
    assert_eq!(p.now(), 6000.0);
    for pt in [0.0, 0.5, 1.0] {
        assert_eq!(p.c.game.time.view(pt), 6000.0, "画面应直接到 6000（pt = {pt}）");
    }

    let ticks = p.c.game.ticks;
    let mut clock = None;
    for _ in 0..30 {
        p.frame(0.005);
        let t = p.seen();
        assert!((6000.0..6005.0).contains(&t), "画面不应从原来的时刻扫过去，却看到 {t}");
        if clock.is_none() && p.c.game.ticks > ticks {
            clock = Some(p.c.game.lv.clock);
        }
    }
    assert_eq!(clock, Some(6000), "下一刻看到的应是 6000");
}

// game-authority / 世界时间按刻推进 / 命令改时刻
//
// 一刻中间执行的命令（数据包的函数，在世界更新之前跑）：这一刻余下的步骤就看到新的时刻。
#[test]
fn 一刻中间的命令改时刻() {
    let mut p = Play::new(Flat::default(), FEET, 1000.0);
    let root = crate::save::testkit::temp_root("authority-time");
    for (path, text) in [
        ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#),
        ("data/minecraft/tags/function/load.json", r#"{"values":["t:noon"]}"#),
        ("data/t/function/noon.mcfunction", "time set 6000\n"),
    ] {
        let f = root.join("rmc-test-pack").join(path);
        std::fs::create_dir_all(f.parent().expect("应有上级目录")).expect("建数据包目录");
        std::fs::write(f, text).expect("写数据包文件");
    }
    let engine = sim::commands::Commands::new(Some(root.clone()), &p.c.game.lv.hooks);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(engine.functions(), ["t:noon"], "前提：数据包的函数载入了");
    p.c.game.cmd.engine = engine;
    assert_eq!(p.now(), 1000.0, "前提：原来是 1000");

    // 载入的函数在头一刻里跑一次
    p.tick();
    assert_eq!(p.c.game.lv.clock, 6000, "这一刻余下的步骤应看到 6000");
    assert_eq!(p.c.game.lv.day, 6000.0, "这一刻余下的步骤应看到 6000");
    assert_eq!(p.now(), 6001.0, "这一刻的最后照常推进一次");
    for pt in [0.0, 0.5, 1.0] {
        let t = p.c.game.time.view(pt);
        assert!((6000.0..=6001.0).contains(&t), "画面不应从 1000 扫过来，却看到 {t}（pt = {pt}）");
    }
}

/// 哪一列都没加载的世界。
struct Unloaded;

impl Blocks for Unloaded {
    fn block(&self, _: i32, _: i32, _: i32) -> BlockId {
        world::AIR
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        false
    }
}

impl EditWorld for Unloaded {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

// game-authority / 世界时间按刻推进 / 等地形时时间照走
#[test]
fn 等地形时时间照走() {
    // 悬空：真的跑了物理就会掉下去
    let at = DVec3::new(0.5, 100.0, 0.5);
    assert!(!Unloaded.open(at), "前提：玩家脚下没加载");
    for dt in [0.005, 0.016, 0.05] {
        // placed = 读档，位置定好了；否则是还在找落脚的地方
        for placed in [true, false] {
            let mut p = Play::new(Unloaded, at, 1000.0);
            if !placed {
                p.c = Controller::new(at, GameMode::Survival);
                p.c.game.time.set(1000.0);
            }
            p.run(2.0, dt, |_| {});
            assert!((p.now() - 1040.0).abs() < 1e-6, "每帧 {dt} 秒、放好了 = {placed}：时间应前进 40 刻，实际到了 {}", p.now());
            assert_eq!(p.c.game.player.pos, at, "每帧 {dt} 秒、放好了 = {placed}：玩家不应动");
        }
    }
}

// ---------------- 掉落物归权威一侧 ----------------

// game-authority / 掉落物归权威一侧 / 没有表现也能掉落和拾取
#[test]
fn 只推进权威状态也能掉落和拾取() {
    let pos = IVec3::new(6, 64, 0);
    let dirt = reg().default_of("dirt").expect("应有泥土");
    let mut w = Flat::default();
    w.apply(&[(pos.to_array(), dirt)]);
    let mut g = game();

    crate::interact::edit(&mut w, &mut g.lv, |e| e.destroy(pos, dirt, None, true));
    assert_eq!(w.block(pos.x, pos.y, pos.z), world::AIR, "前提：方块碎了");
    g.settle(&Sight(&w));
    assert_eq!(g.drops.list.len(), 1, "地上应有一样掉落物");
    assert_eq!((g.drops.list[0].stack.name(), g.drops.list[0].stack.count), ("dirt", 1));

    // 离得远捡不到（拾取冷却也在这期间过完）
    let count = |g: &Game| g.inv.items.iter().flatten().filter(|s| s.name() == "dirt").map(|s| s.count as u32).sum::<u32>();
    for _ in 0..15 {
        let picked = g.drops.tick(&w, &g.player, true, &mut g.inv, &mut g.lv, false);
        assert!(picked.is_empty(), "离得远不应捡到");
    }
    assert_eq!((g.drops.list.len(), count(&g)), (1, 0), "前提：还在地上，背包里没有");

    // 朝 +X 走过去
    g.player.y_rot = -90.0;
    let mut picked = 0;
    for _ in 0..80 {
        g.player.tick(&w, Keys { forward: true, ..Keys::default() }, &Options::default());
        picked += g.drops.tick(&w, &g.player, true, &mut g.inv, &mut g.lv, false).len();
        if picked > 0 {
            break;
        }
    }
    assert!(g.player.pos.x > FEET.x + 2.0, "前提：玩家走过去了，在 {}", g.player.pos);
    assert_eq!((picked, count(&g)), (1, 1), "物品应进了背包");
    // 飞向玩家的 3 刻走完
    for _ in 0..5 {
        g.drops.tick(&w, &g.player, true, &mut g.inv, &mut g.lv, false);
    }
    assert!(g.drops.list.is_empty(), "地上应没有了");
    assert_eq!(count(&g), 1, "不应多捡");
}

// ---------------- 先结算再表现 ----------------

// game-authority / 先结算再表现 / 爆炸
#[test]
fn 爆炸扣血推开_表里一条() {
    /// 照 ServerExplosion.hurtEntities 算：(伤害, 推多少)。
    fn want(center: DVec3, power: f64, seen: f64) -> (f64, DVec3) {
        let d = (FEET - center).length() / (power * 2.0);
        assert!(d < 1.0, "前提：在爆炸范围里");
        let k = (1.0 - d) * seen;
        let eye = FEET + DVec3::Y * 1.62;
        ((k * k + k) / 2.0 * 7.0 * power * 2.0 + 1.0, (eye - center).normalize() * k)
    }

    for (center, power, seen, loud, flying) in [
        (DVec3::new(3.5, 64.0, 0.5), 2.0f32, 1.0f32, 4.0f32, false),
        (DVec3::new(0.5, 65.0, -3.0), 3.0, 0.4, 1.0, false),
        (DVec3::new(3.5, 64.0, 0.5), 2.0, 1.0, 4.0, true),
    ] {
        let mut g = game();
        g.player.flying = flying;
        let (damage, push) = want(center, power as f64, seen as f64);
        assert!(damage > 1.0 && damage < 19.0, "前提：不致死：{damage}");
        let shows = settle(&mut g, vec![Event::Explode { pos: center, power, seen: vec![seen], loud, by: 0, own: true }]);

        let lost = 20.0 - g.player.vitals.health as f64;
        assert!((lost - damage).abs() < 1e-4, "应扣 {damage}，实际扣了 {lost}");
        let push = if flying { DVec3::ZERO } else { push };
        assert!((g.player.delta - push).length() < 1e-6, "飞着 = {flying}：应被推 {push}，实际 {}", g.player.delta);
        assert_eq!(g.player.pos, FEET, "爆炸只改速度");

        let list: Vec<_> = shows.iter().filter(|s| matches!(s, Show::Explode { .. })).collect();
        assert_eq!(list.len(), 1, "表里应正好有一条爆炸：{shows:?}");
        let Show::Explode { center: c, radius, volume } = list[0] else { unreachable!() };
        assert_eq!((*c, *radius, *volume), (center, power, loud), "应带着中心、威力和音量");
        assert!(shows.iter().all(|s| matches!(s, Show::Explode { .. }) || is_hurt_sound(s)), "除了爆炸和受伤声不应有别的：{shows:?}");
    }

    // 够不着：不受伤、不动，表里照样有
    let mut g = game();
    let before = body(&g.player);
    let shows = settle(&mut g, vec![Event::Explode { pos: DVec3::new(20.5, 64.0, 0.5), power: 2.0, seen: vec![1.0], loud: 4.0, by: 0, own: true }]);
    assert_eq!(body(&g.player), before, "离得远不应受影响");
    assert!(matches!(shows[..], [Show::Explode { .. }]), "表里应只有一条爆炸：{shows:?}");
}

// game-authority / 先结算再表现 / 只有结算的事
#[test]
fn 压伤电击伤害只扣血() {
    for (name, e, damage) in [
        ("铁砧压伤", Event::Squash { body: 0, damage: 4.0 }, 4.0),
        ("树压伤", Event::Crush { body: 0, damage: 3.0 }, 3.0),
        // Entity.thunderHit：5 点
        ("电击", Event::Zap { body: 0 }, 5.0),
        ("伤害", Event::Harm { body: 0, cause: Cause::Fusion, damage: 6.0 }, 6.0),
    ] {
        let mut g = game();
        let shows = settle(&mut g, vec![e]);
        assert_eq!(g.player.vitals.health, 20.0 - damage, "{name}：应扣 {damage}");
        assert!(g.drops.list.is_empty(), "{name}：不应有掉落物");
        assert_eq!(shows.len(), 1, "{name}：表里应只有受伤声：{shows:?}");
        assert!(is_hurt_sound(&shows[0]), "{name}：表里应只有受伤声：{shows:?}");
    }
}

// game-authority / 先结算再表现 / 只有表现的事
#[test]
fn 只有表现的事按次序写进表里() {
    let mut g = game();
    // 地上先有一样东西，看它动没动
    let at = DVec3::new(3.25, 64.0, 3.5);
    g.drops.spawn_item(at, DVec3::ZERO, stack("diamond", 2), 10);
    let before = body(&g.player);

    let (broke, chest) = (IVec3::new(2, 65, -3), IVec3::new(4, 64, 4));
    let (puff, spread) = (DVec3::new(1.5, 66.0, 2.5), DVec3::new(0.1, 0.2, 0.3));
    let noise = DVec3::new(-2.5, 64.5, 7.5);
    let shows = settle(
        &mut g,
        vec![
            Event::Broke { pos: broke, id: world::STONE },
            Event::Puff { kind: "poof", pos: puff, spread, count: 7 },
            Event::Lid { pos: chest, open: true },
            Event::Sound { pos: noise, name: "block.anvil.land".into(), volume: 0.3, pitch: 1.25 },
        ],
    );

    assert_eq!(body(&g.player), before, "玩家不应有变化");
    assert_eq!(g.drops.list.len(), 1, "掉落物不应多也不应少");
    let d = &g.drops.list[0];
    assert_eq!((d.pos, d.delta, d.stack.name(), d.stack.count, d.age, d.pickup_delay), (at, DVec3::ZERO, "diamond", 2, 0, 10), "掉落物不应有变化");

    let [
        Show::LevelEvent { event, pos: p0, data },
        Show::LevelParticles { particle: Particle::Named(kind), pos: p1, dist, count },
        Show::Lid { pos: p2, open },
        Show::Sound { sound, source: Source::Blocks, pos: p3, volume, pitch, spread: jitter },
    ] = &shows[..]
    else {
        panic!("表里应按次序是方块碎了、粒子、开盖、声音各一条：{shows:?}")
    };
    // 2001 = 方块碎了；位置在这一格里就行，角上、中心都算
    assert_eq!((*event, p0.floor().as_ivec3(), *data), (2001, broke, world::STONE));
    assert_eq!((*kind, *p1, *dist, *count), ("poof", puff, spread, 7));
    assert_eq!((*p2, *open), (chest, true));
    assert_eq!((sound.as_str(), *p3, *volume, *pitch, *jitter), ("block.anvil.land", noise, 0.3, 1.25, 0.0));
}

// game-authority / 先结算再表现 / 掉落
#[test]
fn 掉落扔出撒落只进权威状态() {
    let mut g = game();
    let before = body(&g.player);
    let cell = IVec3::new(5, 64, 5);
    let (from, vel) = (DVec3::new(2.5, 65.25, 2.5), DVec3::new(0.1, 0.3, -0.2));
    let dead = DVec3::new(-3.5, 65.3, -3.5);
    let shows = settle(
        &mut g,
        vec![
            Event::Pop { pos: cell, stack: stack("dirt", 1) },
            Event::Throw { pos: from, vel, stack: stack("diamond", 3) },
            Event::Scatter { pos: dead, stack: stack("stone", 20) },
        ],
    );
    assert!(shows.is_empty(), "表里不应有它们：{shows:?}");
    assert_eq!(body(&g.player), before, "玩家不应有变化");

    let list: Vec<_> = g.drops.list.iter().map(|d| (d.stack.name(), d.stack.count, d.pickup_delay)).collect();
    assert_eq!(list, [("dirt", 1, 10), ("diamond", 3, 10), ("stone", 20, 40)], "三样都应在权威状态里");
    let [pop, throw, scatter] = &g.drops.list[..] else { unreachable!() };
    assert_eq!(pop.pos.floor().as_ivec3(), cell, "掉落应在那一格里，实际在 {}", pop.pos);
    assert_eq!((throw.pos, throw.delta), (from, vel), "扔出的位置和速度应照给的");
    // Player.drop(stack, true, false)：水平 0～0.5，竖直 0.2
    assert_eq!(scatter.pos, dead, "撒落的位置应照给的");
    assert!((scatter.delta.y - 0.2).abs() < 1e-9 && scatter.delta.with_y(0.0).length() <= 0.5 + 1e-9, "撒落的速度不对：{}", scatter.delta);
}

// game-authority / 先结算再表现 / 别的身体的事
#[test]
fn 伤害动物不影响玩家() {
    let events = |body: usize| {
        vec![
            Event::Harm { body, cause: Cause::Fusion, damage: 6.0 },
            Event::Zap { body },
            Event::Crush { body, damage: 3.0 },
            Event::Burst { body, damage: 3.0, at: DVec3::ZERO },
            Event::Flare { body, damage: 3.0 },
            Event::Push { body, delta: DVec3::new(0.5, 0.0, 0.0), launch: None },
        ]
    };
    // 0 是玩家，1 是第一只动物
    for (mine, other) in events(0).into_iter().zip(events(1)) {
        let mut g = game();
        g.mobs.spawn(sim::mob::Kind::Cow, DVec3::new(4.5, 64.0, 0.5), false, false);
        assert_eq!(g.mobs.list.len(), 1, "前提：有一只动物");
        let before = body(&g.player);
        let text = format!("{other:?}");
        let shows = settle(&mut g, vec![other]);
        assert_eq!(body(&g.player), before, "{text}：玩家不应受影响");
        assert!(!shows.iter().any(is_hurt_sound), "{text}：不应有玩家的受伤声：{shows:?}");

        let text = format!("{mine:?}");
        settle(&mut g, vec![mine]);
        assert_ne!(body(&g.player), before, "前提：{text} 落在玩家身上是有影响的");
    }
}
