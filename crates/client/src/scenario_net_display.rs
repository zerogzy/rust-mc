//! 场景测试：展示实体、后处理效果、闪电照亮天空的副本（openspec 变更 net-display，`specs/net-display/spec.md`）。
//! 单人也走同进程的服务端，所以多数用一个 `Controller`：`game` 是服务端那份，`replica` 是客户端收到的。

use crate::camera::Controller;
use crate::scenario_remote_world::{Remote, TempDir};
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use net::Scheme;
use sim::commands::entities::{Thing, ThingKind};
use sim::commands::nbt::Tag;
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;

struct Play {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Play {
    fn new() -> Play {
        let feet = DVec3::new(0.5, 64.0, 0.5);
        let mut c = Controller::new(feet, GameMode::Creative);
        c.game.place(feet, 0.0, 0.0);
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

    /// 副本里的和服务端的一样，`marker` 除外。返回有几个。
    #[track_caller]
    fn same(&self, when: &str) -> usize {
        let real: Vec<&Thing> = self.c.game.cmd.engine.things().iter().filter(|t| t.kind != ThingKind::Marker).collect();
        let copy: Vec<&Thing> = self.c.replica.display.things().collect();
        let see = |l: &[&Thing]| l.iter().map(|t| (t.id, t.kind, t.yaw, t.pitch, t.data.clone())).collect::<Vec<_>>();
        assert_eq!(see(&copy), see(&real), "{when}");
        for (a, b) in copy.iter().zip(&real) {
            assert!(a.pos.distance(b.pos) < 1e-9 && a.slide.distance(b.slide) < 1e-9, "{when}：在 {}、滑了 {}，应是 {}、{}", a.pos, a.slide, b.pos, b.slide);
        }
        real.len()
    }
}

fn text(t: &Thing) -> Option<&Tag> {
    t.data.get("text")
}

// net-display / 展示实体同步 / 召唤和改
#[test]
fn 召唤和改() {
    let mut p = Play::new();
    p.run("summon text_display ~ ~ ~ {text:\"hi\"}");
    assert_eq!(p.same("召唤以后"), 1);
    assert_eq!(p.c.replica.display.things().next().and_then(text), Some(&Tag::String("hi".into())));

    p.run("data merge entity @e[type=text_display,limit=1] {text:\"yo\"}");
    assert_eq!(p.same("改了字以后"), 1);
    assert_eq!(p.c.replica.display.things().next().and_then(text), Some(&Tag::String("yo".into())));

    // 别的种类，和转过、缩放过的
    p.run("summon block_display 3.25 66 -2 {block_state:\"minecraft:stone\",transformation:{translation:[0f,1f,0f],scale:[2f,2f,2f],left_rotation:[0f,0f,0f,1f],right_rotation:[0f,0f,0f,1f]}}");
    p.run("summon item_display 1 65 1 {item:{id:\"minecraft:diamond\",count:1},Rotation:[90f,-15f]}");
    p.run("summon interaction 2 64 2 {width:2f,height:3f}");
    assert_eq!(p.same("四种都有"), 4);
}

// net-display / 展示实体同步 / 删掉
#[test]
fn 删掉() {
    let mut p = Play::new();
    p.run("summon text_display ~ ~ ~ {text:\"hi\"}");
    p.run("summon item_display ~ ~ ~");
    assert_eq!(p.same("前提：两个都收到了"), 2);
    p.run("kill @e[type=text_display]");
    assert_eq!(p.same("删了一个"), 1);
    p.run("kill @e[type=item_display]");
    assert_eq!(p.same("都删了"), 0);
}

// net-display / 展示实体同步 / 标记不发
#[test]
fn 标记不发() {
    let mut p = Play::new();
    p.run("summon marker");
    assert_eq!(p.c.game.cmd.engine.things().len(), 1, "前提：服务端有这个标记");
    assert_eq!(p.c.replica.display.things().count(), 0);
}

// net-display / 展示实体同步 / 骑着走
#[test]
fn 骑着走() {
    let mut p = Play::new();
    p.run("summon minecraft:pig 4 64 4");
    p.run("summon text_display 4 64 4 {text:\"hi\"}");
    p.run("ride @e[type=text_display,limit=1] mount @e[type=pig,limit=1]");
    p.same("骑上去");
    p.run("data merge entity @e[type=pig,limit=1] {Motion:[0.4d,0.3d,0.0d]}");
    let mut slid = 0;
    for n in 0..60 {
        p.same(&format!("第 {n} 刻"));
        slid += p.c.replica.display.things().any(|t| t.slide != DVec3::ZERO) as u32;
        p.tick();
    }
    assert!(slid > 3, "前提：猪动过，展示实体跟着滑了 {slid} 刻");

    p.run("ride @e[type=text_display,limit=1] dismount");
    p.run("tp @e[type=text_display,limit=1] 10.25 70.0 -3.5");
    p.same("传走");
    let t = p.c.replica.display.things().next().expect("还在");
    assert_eq!((t.pos, t.slide), (DVec3::new(10.25, 70.0, -3.5), DVec3::ZERO), "当场到，不滑过去");
}

// net-display / 展示实体同步 / 召唤和改；后处理效果同步 / 加上和清掉（真连着专用服务器，画面读的影子里也要有）
#[test]
fn 连着服务器也看得到() {
    let (dir, home) = (TempDir::server(""), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let shown = |r: &Remote| r.c.game.cmd.engine.things().iter().filter_map(text).cloned().collect::<Vec<_>>();
    server.execute_console("execute at Alice run summon text_display ~ ~ ~ {text:\"hi\"}");
    alice.wait(&mut server, "看到 hi", |_, r| shown(r) == [Tag::String("hi".into())]);
    server.execute_console("data merge entity @e[type=text_display,limit=1] {text:\"yo\"}");
    alice.wait(&mut server, "看到 yo", |_, r| shown(r) == [Tag::String("yo".into())]);
    // 网络上的位置包和单人的编法不同
    for to in [DVec3::new(3.25, 70.0, 3.5), DVec3::new(3.75, 70.5, 3.5)] {
        server.execute_console(&format!("tp @e[type=text_display,limit=1] {:?} {:?} {:?}", to.x, to.y, to.z));
        alice.wait(&mut server, "挪到新的位置", |_, r| r.c.game.cmd.engine.things().iter().any(|t| t.pos.distance(to) < 0.01));
    }
    server.execute_console("posteffect add Alice minecraft:invert");
    alice.wait(&mut server, "收到后处理效果", |_, r| r.c.replica.display.effects == ["minecraft:invert"]);
    server.execute_console("kill @e[type=text_display]");
    alice.wait(&mut server, "展示实体没了", |_, r| r.c.game.cmd.engine.things().is_empty());
}

// net-display / 后处理效果同步 / 加上和清掉
#[test]
fn 加上和清掉() {
    let mut p = Play::new();
    let seen = |p: &Play| p.c.replica.display.effects.clone();
    assert!(seen(&p).is_empty());
    p.run("posteffect add @s minecraft:invert");
    assert_eq!(seen(&p), ["minecraft:invert"]);
    p.run("posteffect add @s minecraft:creeper");
    assert_eq!(seen(&p), p.c.game.cmd.engine.post_effects(), "次序也一样");
    assert_eq!(seen(&p).len(), 2);
    p.run("posteffect clear @s");
    assert!(seen(&p).is_empty());
}

// net-display / 闪电照亮天空 / 亮一下
#[test]
fn 亮一下() {
    let mut p = Play::new();
    p.c.game.lv.strike_as(IVec3::new(8, 64, 8), true);
    let (mut lit, mut after) = (0, 0);
    for n in 0..200 {
        p.tick();
        let (copy, real) = (p.c.replica.level.weather.flash, p.c.game.lv.weather.flash);
        assert_eq!(copy, real, "第 {n} 刻");
        lit += (copy == 2) as u32;
        after = if p.c.game.lv.bolts.is_empty() { after + 1 } else { 0 };
        assert!(after < 2 || copy == 0, "闪电没了 {after} 刻，还亮着");
    }
    assert!(lit >= 2, "前提：亮过");
    assert!(after > 2, "前提：闪电已经没了");
}
