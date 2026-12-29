//! 看生物走路的连拍，`--ui-test beside:mobs`（单人，服务端在自己的线程上）和 `multiplayer:mobs`（真的专用服务器）共用。
//!
//! 几种动物背对着要去的地方放下，掉头横着走过镜头前面。掉头时隔两刻拍一张，走起来以后隔四刻拍一张，存成
//! `<--out 的文件名>-01.png`、`-02.png`……。每刻看副本里的（画面画的就是它），不对的记下来，视图以退出码 1 退出：
//!
//! - 挪着的，腿在迈（步幅不是 0）；
//! - 头离身体不超过 75 度（原版 `Mob.getMaxHeadYRot`）；站着转头时身体隔一刻才跟上，再放一刻的 10 度；
//! - 走稳了以后身体朝着走的方向，不一下跳几步。打起来的（挨了打、在追打）会被打飞、会逃，这两条往后不看它。

use crate::App;
use glam::DVec3;
use sim::mob::Kind;
use std::sync::mpsc::{Receiver, Sender, channel};

/// 放哪几种；没装模组的跳过。
const KINDS: [&str; 7] = ["cow", "sheep", "chicken", "wolf", "betteranimalsplus:deer", "betteranimalsplus:brownbear", "waddles:adelie_penguin"];
/// 动起来以后第几刻拍。
const FRAMES: [i64; 14] = [1, 3, 5, 7, 9, 11, 15, 19, 23, 27, 31, 35, 39, 43];
/// 一刻最多走多远；走得最快的也不到它的一半。
const JUMP: f64 = 0.6;
/// 头最多离身体多少度：原版 75，加上包里角度的一格（一圈分 256 格，头和身体各自取整）。
const MAX_HEAD: f32 = 75.0 + 360.0 / 256.0 + 0.1;

/// 一只，上一次看见时的样子。
struct Seen {
    id: u32,
    pos: Option<DVec3>,
    /// 连着挪了几刻。
    moving: u32,
    /// 打过架。
    fought: bool,
    /// 头离身体最多几度、步幅最大多少。
    off: f32,
    stride: f32,
}

pub(crate) struct Film {
    told: Receiver<u32>,
    herd: Vec<Seen>,
    /// 上次看的是第几刻，动起来是第几刻。
    last: i64,
    began: Option<i64>,
    /// 拍了几张；要了还没拿到。
    shots: usize,
    asked: bool,
    /// 不对的有几处。
    wrong: usize,
    /// 还在存的图。
    saving: Vec<std::thread::JoinHandle<Result<(), String>>>,
}

fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// 在服务端那边放下它们，放好一只说一只。镜头在 (0.5, y, 0.5) 朝北。
pub(crate) fn place(g: &mut ::game::Game, y: f64, tell: &Sender<u32>) {
    let herd = &mut g.mobs;
    for (i, k) in KINDS.iter().filter_map(|n| Kind::named(n)).enumerate() {
        let at = DVec3::new(-2.5 + (i % 2) as f64 * 1.5, y, -3.5 - i as f64 * 1.5);
        let id = herd.spawn(k, at, false, false);
        let m = herd.list.last_mut().expect("刚放下的");
        // 要去东边，先朝西
        (m.yaw, m.yaw_o, m.head, m.head_o) = (90.0, 90.0, 90.0, 90.0);
        (m.goal, m.pace) = (Some(at + DVec3::X * 14.0), 1.0);
        let _ = tell.send(id);
    }
}

impl Film {
    pub(crate) fn takes(&self) -> bool {
        self.asked
    }
}

impl App {
    /// 开始等动物出现，返回的那头交给 [`place`]。
    pub(crate) fn herd_start(&mut self) -> Sender<u32> {
        let (tell, told) = channel();
        // 聊天栏和手会挡住腿
        self.hide_gui = true;
        self.film = Some(Film { told, herd: Vec::new(), last: self.camera.game.ticks as i64, began: None, shots: 0, asked: false, wrong: 0, saving: Vec::new() });
        tell
    }

    /// 连拍的一张画好了。
    pub(crate) fn herd_shot(&mut self, s: gfx::Shot) {
        let (Some(f), Some(out)) = (self.film.as_mut(), &self.args.out) else { return };
        f.asked = false;
        f.shots += 1;
        let name = out.file_stem().unwrap_or_default().to_string_lossy();
        let path = out.with_file_name(format!("{name}-{:02}.png", f.shots));
        // 压一张图要几十毫秒，在这条线程上做会把后面的帧拖住，拍到的就是自己弄出来的顿
        f.saving.push(std::thread::spawn(move || crate::write_shot(&path, &s).map_err(|e| format!("连拍的 {} 没存上：{e}", path.display()))));
    }

    /// 每帧调：拍完了是真。看见不对的当场返回。
    pub(crate) fn herd_step(&mut self) -> Result<bool, String> {
        let replica = &self.camera.replica;
        // 客户端自己的刻：世界时间会被服务端的对时拨前拨后，一帧也可能补走几刻
        let now = self.camera.game.ticks as i64;
        let Some(f) = &mut self.film else { return Err("没有开始".into()) };
        f.herd.extend(f.told.try_iter().map(|id| Seen { id, pos: None, moving: 0, fought: false, off: 0.0, stride: 0.0 }));
        if f.asked || now == f.last {
            return Ok(false);
        }
        let ticks = (now - f.last).max(1) as f64;
        f.last = now;
        let mut line = format!("第 {now} 刻");
        let mut wrong = Vec::new();
        for s in &mut f.herd {
            let Some(m) = replica.entities.mob(s.id) else { continue };
            let step = s.pos.replace(m.pos).map_or(DVec3::ZERO, |old| (m.pos - old).with_y(0.0));
            let (name, off) = (m.kind.spec().name, wrap(m.head - m.yaw).abs());
            s.moving = if step.length() / ticks > 0.03 { s.moving + 1 } else { 0 };
            (s.off, s.stride) = (s.off.max(off), s.stride.max(m.stride));
            line += &format!("；{name} 走 {:.3} 步幅 {:.2} 身体 {:.0} 头偏 {off:.0}", step.length(), m.stride, wrap(m.yaw));
            if (m.hurt > 0 || m.target != 0) && !std::mem::replace(&mut s.fought, true) {
                println!("第 {now} 刻：{name} 打起来了，往后不看它的朝向和一刻走多远");
            }
            if s.moving > 0 {
                f.began.get_or_insert(now);
            }
            if s.moving > 3 && m.stride < 0.05 {
                wrong.push(format!("{name} 挪着，腿没有迈"));
            }
            if off > if s.moving > 0 { MAX_HEAD } else { MAX_HEAD + 10.0 } {
                wrong.push(format!("{name} 的头离身体 {off:.0} 度"));
            }
            if s.moving > 20 && !s.fought && wrap(m.yaw - (-step.x).atan2(step.z).to_degrees() as f32).abs() > 45.0 {
                wrong.push(format!("{name} 的身体没有朝着走的方向"));
            }
            if step.length() / ticks > JUMP && !s.fought {
                wrong.push(format!("{name} 一刻跳了 {:.2} 格", step.length() / ticks));
            }
        }
        println!("{line}");
        for w in &wrong {
            eprintln!("第 {now} 刻：{w}");
        }
        f.wrong += wrong.len();
        let Some(began) = f.began else { return Ok(false) };
        if FRAMES.get(f.shots).is_some_and(|t| now - began >= *t) {
            f.asked = true;
            if let Some(r) = self.renderer.as_mut() {
                r.want_shot();
            }
        }
        if f.shots < FRAMES.len() {
            return Ok(false);
        }
        for t in f.saving.drain(..) {
            t.join().map_err(|_| "存图的线程崩了")??;
        }
        for s in &f.herd {
            println!("{} 号：头离身体最多 {:.0} 度，步幅最大 {:.2}", s.id, s.off, s.stride);
        }
        match f.wrong {
            0 => Ok(true),
            n => Err(format!("连拍里有 {n} 处不对")),
        }
    }
}
