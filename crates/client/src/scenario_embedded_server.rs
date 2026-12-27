//! 场景测试：画面读由包更新的副本（openspec 变更 embedded-server，`specs/embedded-server/spec.md`）。
//! 都走 `Controller::frame`；发了哪些包在 `crates/server/tests/scenario/embedded_server.rs`。

use crate::camera::Controller;
use crate::testkit::Flat;
use glam::DVec3;
use sim::player::GameMode;

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new() -> Self {
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        c.game.time.set(6000.0);
        (c.game.time.speed, c.game.time.paused) = (1.0, false);
        let mut s = Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        s.tick();
        s
    }

    fn tick(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 副本的时刻和服务端的差多少，现在的和插值的取大的。
    fn drift(&self) -> f64 {
        let (r, t) = (&self.c.replica.level.clock, &self.c.game.time);
        [r.now() - t.now(), r.view(0.0) - t.view(0.0), r.view(0.5) - t.view(0.5)].into_iter().map(f64::abs).fold(0.0, f64::max)
    }

    fn known(&self) {
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }
}

// embedded-server / 时间按走速同步 / 平常不重发（副本跟得上）
// embedded-server / 时间按走速同步 / 变速和暂停
#[test]
fn 时间跟着走() {
    let mut s = Stage::new();
    for (speed, paused) in [(1.0, false), (10.0, false), (10.0, true), (0.37, false)] {
        (s.c.game.time.speed, s.c.game.time.paused) = (speed, paused);
        let t0 = s.c.game.time.now();
        for i in 0..100 {
            s.tick();
            assert!(s.drift() < 0.001, "倍速 {speed}、暂停 {paused}，第 {i} 刻差 {}", s.drift());
        }
        assert_eq!(s.c.game.time.now() == t0, paused, "前提：没暂停时时间在走");
    }
    assert_eq!(s.c.replica.level.game_time, s.c.game.lv.time as i64);
    s.known();
}

// embedded-server / 时间按走速同步 / 两边走的刻数不一样
#[test]
fn 多走了几刻补回来() {
    for speed in [1.0, 10.0] {
        let mut s = Stage::new();
        s.c.game.time.speed = speed;
        s.tick();
        // 服务器忙，少走了几刻
        (0..7).for_each(|_| s.c.replica.level.tick());
        assert!((s.drift() - 7.0 * speed).abs() < 0.001, "前提：客户端快了 7 刻，却差 {}", s.drift());
        (0..20).for_each(|_| s.tick());
        assert!(s.drift() < 0.001, "倍速 {speed}：说过世界刻数以后还差 {}", s.drift());
    }
}

// embedded-server / 时间按走速同步 / 跳到某一刻
// embedded-server / 画面读由包更新的副本 / 不晚一刻
#[test]
fn 跳到某一刻() {
    let mut s = Stage::new();
    s.c.game.command("/time set 1000", &mut s.w, &|k: &str, _: &[String]| k.to_string());
    s.tick();
    assert!((s.c.game.time.now() - 1000.0).abs() <= 1.0, "前提：时间改了，现在 {}", s.c.game.time.now());
    let r = s.c.replica.level.clock;
    assert!((r.now() - s.c.game.time.now()).abs() < 0.001, "走完这一刻副本就该是新的，却是 {}", r.now());
    for pt in [0.0, 0.5, 1.0] {
        assert!((r.view(pt) - s.c.game.time.view(pt)).abs() <= 1.0, "画面不该从原来的时刻扫过去：{}", r.view(pt));
    }
}

// embedded-server / 天气按强度同步 / 开始下雨
#[test]
fn 天气跟着变() {
    let mut s = Stage::new();
    s.c.game.lv.weather.set(2, 100_000);
    for i in 0..200 {
        s.tick();
        let (r, g) = (&s.c.replica.level.weather, &s.c.game.lv.weather);
        for pt in [0.0, 0.5, 1.0] {
            assert_eq!(r.levels(pt), g.levels(pt), "第 {i} 刻，pt = {pt}");
        }
        assert_eq!((r.is_raining(), r.is_thundering()), (g.is_raining(), g.is_thundering()), "第 {i} 刻");
        assert!((r.wet - g.wet).abs() <= 0.011, "地面湿了多少，第 {i} 刻：{} 和 {}", r.wet, g.wet);
    }
    assert_eq!(s.c.replica.level.weather.rain, 1.0, "前提：200 刻后下到最大");
    s.known();
}

// embedded-server / 天气按强度同步 / 进来时正下着大雨
#[test]
fn 进来时正下着大雨() {
    let mut s = Stage::new();
    let w = &mut s.c.game.lv.weather;
    w.set(2, 100_000);
    (w.rain, w.thunder, w.wet) = (1.0, 1.0, 1.0);
    for i in 0..3 {
        s.tick();
        let (r, g) = (&s.c.replica.level.weather, &s.c.game.lv.weather);
        assert_eq!((r.levels(0.0), r.levels(1.0), r.wet), (g.levels(0.0), g.levels(1.0), g.wet), "第 {i} 刻");
    }
}

/// 允许直接读 `Game` 的时间和天气的文件：存档、测试视图。面板和按键改的是权威的那一份（面板以后走命令）。
const ALLOWED: &[&str] = &["save.rs", "session.rs"];

/// 这一行直接读 `Game` 的时间、天气吗。
fn reads(line: &str) -> bool {
    let code = line.split("//").next().unwrap();
    ["game.time.", "lv.weather"].iter().any(|k| code.contains(k))
}

/// 渲染一侧的源码，(文件名, 第几行, 内容)。测试和测试视图要摆场景、直接改，不算；文件末尾的单元测试也不算。
pub fn sources() -> Vec<(String, usize, String)> {
    let mut out = Vec::new();
    let mut files = 0;
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            if !name.ends_with(".rs") || name.starts_with("scenario_") || name.ends_with("_play.rs") || name.ends_with("_view.rs") || name == "testkit.rs" {
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&p).unwrap();
            let text = text.split("\n#[cfg(test)]\nmod tests").next().unwrap();
            out.extend(text.lines().enumerate().map(|(i, l)| (name.clone(), i + 1, l.to_string())));
        }
    }
    assert!(files > 50, "前提：扫到了源码，只有 {files} 个文件");
    out
}

// embedded-server / 画面读由包更新的副本 / 渲染代码不直接读
#[test]
fn 渲染代码不直接读() {
    assert!(reads("let t = self.camera.game.time.view(pt);") && reads("let r = lv.weather.levels(pt);"));
    assert!(!reads("let t = self.camera.replica.level.clock.view(pt);"));
    let bad: Vec<_> = sources()
        .into_iter()
        .filter(|(name, _, l)| !ALLOWED.contains(&name.as_str()) && reads(l) && !l.contains("权威的那一份"))
        .map(|(name, i, l)| format!("{name}:{i}: {}", l.trim()))
        .collect();
    assert!(bad.is_empty(), "时间和天气要从 Controller::replica 读；确实要改权威的，行尾注明「权威的那一份」：\n{}", bad.join("\n"));
}
