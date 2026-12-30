//! 联机总验收的客户端这一半（openspec 变更 net-acceptance）：`--ui-test accept:<名字>` 停在标题画面，用这个名字联机；
//! `--ui-test accept:solo` 直接进单人的平地世界。总控是 `crates/server/src/bin/net_acceptance.rs`。
//!
//! 从标准输入一行读一条，做完回一行 `@@{…}`：
//!
//! - `join <地址>`：从标题或者服务器列表点进「直接连接」，填地址，点加入。点完就回，连没连上看 `state`。
//! - `leave`：点断开页、「已连上」页上的按钮。
//! - `pause`、`resume`：打开暂停菜单，点「回到游戏」。`exit`：暂停菜单里点退回标题。
//! - `chat <话>`、`command <命令>`：打开聊天栏逐个字打进去，回车。
//! - `look <x> <y> <z>`：看向那一点。
//! - `slot <0..8>`、`attack`、`use`：换手里的，按一下左键、右键。
//! - `press <键> <刻数>`：按住几刻再松开。键是 `forward`、`back`、`left`、`right`、`sprint`、`jump`、`attack`、`reload`、`sneak`，同时按几个用 `+` 连着写。
//! - `tap <键>`：按下马上松开，不管这一帧走了几刻都只算一下。`use` 要按住两刻，卡住的那一帧会连着右键几次。
//! - `store <0..8>`：开着容器时按住 Shift 点快捷栏那一格。
//! - `close`：关掉容器。
//! - `mouse <left|right> <x> <y>`、`wheel <格数> <x> <y>`：鼠标移到界面上的那一点（界面像素），点一下、滚几格。
//! - `view`：按一下换视角的键（第一人称、背面、正面轮着来）。
//! - `state <x> <y> <z>`：现在怎样，带上那一格是什么方块。
//! - `inventory`：打开物品栏。
//! - `frames <文件开头> <张数> <隔几刻> [键]`：拍的时候一直按着这些键；连着截图存成 `<文件开头>-01.png`、`-02.png`……，看动作用；全存好了才回，带上每一张那一刻
//!   画面里的生物（位置、朝向、步幅、身上的东西）、别的玩家和飞着的箭。不在世界里时只能拍一张。
//! - `quit`：退出。
//!
//! 回 `{"error": …}` 是没做成。除了 `look` 直接定朝向，都走玩家的输入那条路。

use std::io::BufRead;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use sim::player::GameMode;
use crate::front::Quit;
use winit::event::{Ime, WindowEvent};

use crate::App;
use crate::gui::menu::{Do, Field, Page};
use crate::multiplayer::Link;
use crate::options::Act;
use ::game::menu::SlotRef;

const PREFIX: &str = "accept:";
const SOLO: &str = "accept:solo";
/// 菜单里两步之间等几帧。
const WAIT: u32 = 5;
/// 左右键按住几刻。
const HOLD: u64 = 2;

pub(crate) struct AcceptPlay {
    lines: Receiver<String>,
    doing: Option<(Vec<Step>, usize)>,
    wait: u32,
    /// 按着的键，到第几刻松开。
    held: Option<(Vec<Act>, u64)>,
    frames: Option<Frames>,
}

/// 正在连着截的图。
struct Frames {
    prefix: String,
    count: usize,
    every: u64,
    /// 到第几刻截下一张。
    next: u64,
    /// 要了还没拿到的。
    asked: bool,
    /// 每一张那一刻看见了什么。
    seen: Vec<Value>,
    /// 拍的时候按着的键。
    held: Vec<Act>,
}

/// 一条指令拆成的几步，一帧一步。
enum Step {
    Open(Page),
    Address(String),
    Click(Do),
    Pause,
}

/// 在标题画面开始的。
pub(crate) fn is_menu_view(what: Option<&str>) -> bool {
    what.is_some_and(|m| m.starts_with(PREFIX) && m != SOLO)
}

fn point<T: std::str::FromStr>(s: &str) -> Result<[T; 3], String> {
    let v: Vec<T> = s.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    v.try_into().map_err(|_| format!("要三个数，给的是「{s}」"))
}

fn key(name: &str) -> Result<Act, String> {
    Ok(match name {
        "forward" => Act::Forward,
        "back" => Act::Back,
        "left" => Act::Left,
        "right" => Act::Right,
        "sprint" => Act::Sprint,
        "jump" => Act::Jump,
        "attack" => Act::Attack,
        "use" => Act::Use,
        "sneak" => Act::Sneak,
        _ => return Err(format!("不认得键 {name}")),
    })
}

impl App {
    pub(crate) fn accept_play_start(&mut self) {
        if !self.args.ui_test.as_deref().is_some_and(|m| m.starts_with(PREFIX)) {
            return;
        }
        let (tx, lines) = channel();
        // 一直停在读输入上，进程退出时跟着结束
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        self.accept_play = Some(AcceptPlay { lines, doing: None, wait: 0, held: None, frames: None });
    }

    /// 每帧调。
    pub(crate) fn accept_play(&mut self, el: &Quit) {
        let ready = self.renderer.is_some() && self.gui.is_some() && (self.menu.is_some() || self.in_world && self.load_done.is_some());
        let Some(mut p) = self.accept_play.take_if(|_| ready) else { return };
        if let Some(mp) = self.gui.as_mut().and_then(|g| g.multiplayer.as_mut())
            && mp.name.is_none()
        {
            mp.name = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix(PREFIX)).map(str::to_string);
        }
        if let Some(f) = &mut p.frames {
            if !f.asked && self.camera.game.ticks >= f.next {
                (f.asked, f.next) = (true, self.camera.game.ticks + f.every);
                f.seen.push(self.accept_look());
                self.renderer.as_mut().expect("上面看过").want_shot();
            }
        } else if let Some((acts, until)) = &p.held {
            if self.camera.game.ticks >= *until {
                for a in acts {
                    self.camera.act(*a, false);
                }
                p.held = None;
                reply(Ok(json!({})));
            }
        } else if p.wait > 0 {
            p.wait -= 1;
        } else if let Some((steps, at)) = &mut p.doing {
            let r = self.accept_step(el, &steps[*at]);
            *at += 1;
            if r.is_err() || *at == steps.len() {
                p.doing = None;
                reply(r.map(|()| json!({})));
            }
            p.wait = WAIT;
        } else {
            match p.lines.try_recv() {
                Ok(line) => match self.accept_line(el, &mut p, line.trim()) {
                    Ok(None) => {}
                    Ok(Some(v)) => reply(Ok(v)),
                    Err(e) => reply(Err(e)),
                },
                Err(TryRecvError::Empty) => {}
                // 总控没了
                Err(TryRecvError::Disconnected) => el.exit(),
            }
        }
        self.accept_play = Some(p);
    }

    /// 返回 None = 还要几帧，做完再回。
    fn accept_line(&mut self, el: &Quit, p: &mut AcceptPlay, line: &str) -> Result<Option<Value>, String> {
        let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
        let done = Ok(Some(json!({})));
        match what {
            "join" => {
                let mut steps = vec![Step::Open(Page::Direct), Step::Address(rest.into()), Step::Click(Do::DirectJoin)];
                if self.ui.current() == Some(Page::Title.id()) {
                    steps.insert(0, Step::Open(Page::Servers));
                }
                p.doing = Some((steps, 0));
                return Ok(None);
            }
            "leave" => {
                p.doing = Some((vec![Step::Click(Do::LeaveServer)], 0));
                return Ok(None);
            }
            "state" => return Ok(Some(self.accept_state(point(rest)?.into()))),
            "quit" => {
                el.exit();
                return done;
            }
            // 菜单页（连不上的页）只拍得了一张：不在世界里不走刻，等不到下一张
            "frames" if !self.in_world && rest.split_whitespace().nth(1) == Some("1") => {}
            _ if !self.in_world => return Err("没在世界里".into()),
            _ => {}
        }
        match what {
            "pause" | "resume" | "exit" => {
                let steps = match what {
                    "pause" => vec![Step::Pause],
                    "resume" => vec![Step::Click(Do::Resume)],
                    _ => vec![Step::Pause, Step::Click(Do::QuitToTitle)],
                };
                p.doing = Some((steps, 0));
                return Ok(None);
            }
            "chat" => self.type_chat(rest),
            "command" => self.type_command(rest, true),
            "look" => {
                let pl = &mut self.camera.game.player;
                let d = DVec3::from(point::<f64>(rest)?) - (pl.pos + DVec3::Y * pl.eye_height_target() as f64);
                pl.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
                pl.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
            }
            "slot" => {
                use Act::*;
                let keys = [Hotbar1, Hotbar2, Hotbar3, Hotbar4, Hotbar5, Hotbar6, Hotbar7, Hotbar8, Hotbar9];
                self.do_act(*rest.parse().ok().and_then(|k: usize| keys.get(k)).ok_or("快捷栏只有 0 到 8")?);
            }
            "attack" | "use" | "press" => {
                let (keys, ticks) = match what {
                    "press" => {
                        let (keys, n) = rest.split_once(' ').ok_or("要键和刻数")?;
                        (keys, n.parse().map_err(|_| "刻数要是整数")?)
                    }
                    _ => (what, HOLD),
                };
                let acts = keys.split('+').map(key).collect::<Result<Vec<_>, _>>()?;
                for a in &acts {
                    self.camera.act(*a, true);
                }
                p.held = Some((acts, self.camera.game.ticks + ticks));
                return Ok(None);
            }
            // 玩家的键点一下；不认得的当模组登记的按键，写名字
            "tap" => {
                if let Ok(a) = key(rest) {
                    self.camera.act(a, true);
                    self.camera.act(a, false);
                    // 点的这一下下一刻才处理
                    p.held = Some((Vec::new(), self.camera.game.ticks + HOLD));
                    return Ok(None);
                }
                let hooks = self.camera.game.lv.hooks.clone();
                let k = modapi::client::ClientContent::of(&hooks).keys().iter().find(|k| k.name() == rest).ok_or_else(|| format!("没有按键 {rest}"))?;
                k.press();
                return done;
            }
            "store" => {
                let k = rest.parse().map_err(|_| "要格子的编号")?;
                let g = self.gui.as_ref().ok_or("没有界面")?;
                let at = g.screen.as_ref().ok_or("没开着容器")?.center_of(SlotRef::Inv(k)).ok_or("界面上没有这一格")?;
                self.shift = true;
                self.click_at(el, at.0, at.1);
                self.shift = false;
            }
            "frames" => {
                let words: Vec<_> = rest.split_whitespace().collect();
                let ([prefix, count, every] | [prefix, count, every, _]) = words[..] else { return Err("要文件开头、张数、隔几刻".into()) };
                let held = words.get(3).map_or(Ok(Vec::new()), |k| k.split('+').map(key).collect::<Result<Vec<_>, _>>())?;
                let n = |s: &str| s.parse::<u64>().ok().filter(|n| *n > 0).ok_or("张数和刻数要是正整数");
                p.frames = Some(Frames { prefix: prefix.into(), count: n(count)? as usize, every: n(every)?, next: self.camera.game.ticks, asked: false, seen: Vec::new(), held: held.clone() });
                for a in held {
                    self.camera.act(a, true);
                }
                return Ok(None);
            }
            "mouse" | "wheel" => {
                let (how, at) = rest.split_once(' ').ok_or("要按哪个键（或者滚几格）和位置")?;
                let at: Vec<f32> = at.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                let [x, y] = at[..] else { return Err("位置要两个数".into()) };
                match (what, how) {
                    ("wheel", n) => self.wheel_at(el, n.parse().map_err(|_| "滚几格要是数")?, x, y),
                    (_, "left") => self.click_at(el, x, y),
                    (_, "right") => self.click_with(el, winit::event::MouseButton::Right, x, y),
                    _ => return Err(format!("不认得鼠标键 {how}")),
                }
            }
            "close" => self.close_screen(),
            "view" => self.do_act(Act::Perspective),
            "inventory" => self.do_act(Act::Inventory),
            _ => return Err(format!("不认得 {line}")),
        }
        done
    }

    fn accept_step(&mut self, el: &Quit, s: &Step) -> Result<(), String> {
        match s {
            Step::Open(page) => {
                // 直连页会填好上次的地址，这里每次重新填
                self.options.last_mp_ip.clear();
                self.click_do(el, Do::Open(*page))
            }
            Step::Address(a) => {
                self.click_do(el, Do::Field(Field::ServerIp))?;
                self.window_event(el,WindowEvent::Ime(Ime::Commit(a.clone())));
                Ok(())
            }
            Step::Click(id) => self.click_do(el, *id),
            Step::Pause => {
                self.pause();
                Ok(())
            }
        }
    }

    fn accept_state(&self, at: IVec3) -> Value {
        let tr = |k: &str| self.gui.as_ref().map_or_else(|| k.to_string(), |g| g.tr(k));
        let link = self.gui.as_ref().and_then(|g| g.multiplayer.as_ref()).map(|mp| &mp.link);
        let (link, reason) = match link {
            // 世界画出来了才算进来
            _ if self.in_world && self.camera.remote() => (if self.load_done.is_some() { "joined" } else { "loading" }, None),
            None | Some(Link::None) => ("none", None),
            Some(Link::Connecting(..)) => ("connecting", None),
            Some(Link::Joined(_)) => ("loading", None),
            Some(Link::Failed(f)) => ("failed", Some((crate::multiplayer::text(&f.reason, &tr), format!("{:?}", f.reason)))),
        };
        let (reason, key) = reason.unzip();
        // 翻译键不随语言变，核对用
        let mut v = json!({ "page": self.ui.current(), "link": link, "reason": reason, "reason_key": key, "in_world": self.in_world });
        if !self.in_world {
            return v;
        }
        let g = &self.camera.game;
        let screen = self.gui.as_ref().and_then(|g| g.screen.as_ref());
        let block = sim::Blocks::block(&crate::WorldView(&self.streamer), at.x, at.y, at.z);
        let world = json!({
            "said": self.gui.iter().flat_map(|g| g.chat.said().take(50)).collect::<Vec<_>>(),
            "pos": g.player.pos.to_array(),
            "health": g.player.vitals.health,
            "mode": match g.player.mode { GameMode::Survival => "survival", GameMode::Creative => "creative", GameMode::Spectator => "spectator" },
            "held": g.inv.selected_stack().map(|s| s.name()),
            "block": world::blocks::reg().block(block).name,
            // 门、活板门开着没有，别的是 null
            "open": world::blocks::reg().get(block, "open"),
            // 开着的方块容器里的东西
            "box": screen.filter(|s| s.menu.is_some()).map(|s| s.c.bag.iter().flatten().map(|s| s.name()).collect::<Vec<_>>()),
            // 手里的东西带的组件
            "components": g.inv.selected_stack().map(|s| sim::components::save(s.comps())),
            // 服务器挪过人（传送、拉回）就变
            "teleport": self.camera.replica.position.last_teleport(),
            // 画面里活着的牛在哪
            "cows": self.camera.replica.entities.mobs().iter().filter(|m| m.kind == sim::mob::Kind::Cow && m.alive()).map(|m| m.pos.to_array()).collect::<Vec<_>>(),
            // 画面里活着的、不用鞍就能骑的（驯鹿）：编号、在哪。编号是服务器的，两个客户端里一样
            "deer": self.camera.replica.entities.mobs().iter().filter(|m| m.kind.spec().ride && m.alive()).map(|m| json!({ "id": m.id, "pos": m.pos.to_array() })).collect::<Vec<_>>(),
            // 自己骑着哪只；坐骑被服务器拉回过几次
            "ride": g.ride,
            "pulls": self.camera.replica.entities.mounts.pulls(),
            // 画面里活着的动物、地上的东西各在哪
            "mobs": self.camera.replica.entities.mobs().iter().filter(|m| m.alive()).map(|m| m.pos.to_array()).collect::<Vec<_>>(),
            "drops": self.camera.replica.entities.drops().iter().map(|d| d.pos.to_array()).collect::<Vec<_>>(),
            // 手里有几列区块，有没有 `at` 那一列
            "columns": self.camera.replica.chunk.columns().count(),
            "here": self.camera.replica.chunk.columns().any(|c| c == (at.x >> 4, at.z >> 4)),
            // 快捷栏和背包：第几格、什么、几个
            "inv": g.inv.items.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| json!([i, s.name(), s.count]))).collect::<Vec<_>>(),
            // 看得到的展示框在哪一格
            "hung": g.lv.frames.iter().map(|f| f.pos.to_array()).collect::<Vec<_>>(),
            "others": self.accept_others(),
            // 画面里别人挖的裂纹：哪一格、第几阶段
            "cracks": self.camera.replica.cracks.list(None, g.player.pos, gfx::terrain::MAX_CRACKS).into_iter().map(|(p, stage)| (p.to_array(), stage)).collect::<Vec<_>>(),
            // 收到过的地图：画面的指纹、画了几个像素、有几个展示框的标记
            "maps": self.camera.replica.maps.all().map(|m| {
                let mut h = std::hash::DefaultHasher::new();
                std::hash::Hash::hash(&m.pixels, &mut h);
                let print = format!("{:016x}", std::hash::Hasher::finish(&h));
                json!({ "print": print, "painted": m.pixels.iter().filter(|p| **p != 0).count(), "frames": m.marks.iter().filter(|d| d.ty == crate::things::FRAME).count() })
            }).collect::<Vec<_>>(),
            // 对局域网开放着的端口
            "port": g.lan.port(),
        });
        v.as_object_mut().expect("上面写的").extend(world.as_object().expect("上面写的").clone());
        v
    }

    /// 画面拿到一张图：`frames` 要的就存下，最后一张存好才回话。返回 false = 不是它要的。
    pub(crate) fn accept_shot(&mut self, shot: &gfx::Shot) -> bool {
        let Some(p) = self.accept_play.as_mut() else { return false };
        let Some(f) = p.frames.as_mut().filter(|f| f.asked) else { return false };
        f.asked = false;
        let held = if f.seen.len() == f.count { std::mem::take(&mut f.held) } else { Vec::new() };
        for a in held {
            self.camera.act(a, false);
        }
        let path = format!("{}-{:02}.png", f.prefix, f.seen.len());
        if let Err(e) = crate::write_shot(std::path::Path::new(&path), shot) {
            p.frames = None;
            reply(Err(format!("{path} 没存上：{e}")));
        } else if f.seen.len() == f.count {
            let seen = p.frames.take().expect("上面看过").seen;
            reply(Ok(json!({ "frames": seen })));
        }
        true
    }

    /// 这一刻画面里的生物和箭。
    fn accept_look(&self) -> Value {
        let e = &self.camera.replica.entities;
        let mobs = e.mobs().iter().map(|m| {
            let gear = m.gear().map(|s| s.map(|s| s.name()));
            json!({ "id": m.id, "kind": m.kind.spec().name, "pos": m.pos.to_array(), "yaw": m.yaw, "head": m.head, "stride": m.stride, "health": m.health, "hurt": m.hurt, "death": m.death, "baby": m.baby(), "fire": m.on_fire(), "gear": gear, "angry": m.target != 0 })
        });
        let shots = e.shots().iter().map(|s| json!({ "id": s.id, "pos": s.pos.to_array(), "stuck": s.arrow.clone().map(|a| a.in_ground) }));
        json!({ "tick": self.camera.game.ticks, "health": self.camera.game.player.vitals.health, "mobs": mobs.collect::<Vec<_>>(), "others": self.accept_others(), "shots": shots.collect::<Vec<_>>() })
    }

    /// 画面里别的玩家：名字、位置、骑着哪只。
    fn accept_others(&self) -> Vec<Value> {
        let r = &self.camera.replica;
        let name = |id| r.chat.players.iter().find(|o| o.0 == id).map(|o| o.1.as_str());
        r.entities.people.list().iter().map(|p| json!({ "name": name(p.uuid), "pos": p.player.pos.to_array(), "ride": r.entities.mounts.of(p.id) })).collect()
    }
}

fn reply(r: Result<Value, String>) {
    println!("@@{}", r.unwrap_or_else(|e| json!({ "error": e })));
}
