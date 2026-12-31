//! 乱点整个背包界面：同一串按键每一步的结果相同（原来在 `crates/client/src/scenario_menu_actions_trace.rs`，
//! game-authority「界面代码不直接改背包和世界」）。现在点一下要走一遍消息：界面自己先算，服务端算了再告诉它。
//!
//! 点哪、哪个键、按没按 Shift 都由种子定。双击看真实时间（250 毫秒内），机器卡住正好落在两下中间时会不一样，重跑一次。

use super::app::Port;
use super::screen::Screen;
use super::ui::{In, Out, Pen};
use crate::defs::{NS, UPGRADES};
use crate::menu::PackAct;
use crate::net::{Ask, Tell};
use crate::packs::upgrade_info;
use crate::testkit::{Rig, own, st};
use modapi::client::key::KeyInput;
use modapi::client::screen::InventoryKey;
use modapi::{BlockId, Stack, reg};
use modtest::client::Recorded;
use sim::item::max_stack;
use sim::player::GameMode;

const GUI: (i32, i32) = (427, 240);

/// 脚本自己的随机数（xorshift），和游戏的分开。
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % n as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn button(&mut self) -> u16 {
        [0, 0, 0, 1, 1, 2][self.below(6)]
    }
}

/// 界面上各种事发生了几次。
#[derive(Default, Debug)]
struct Seen {
    moved: u32,
    thrown: u32,
    refused: u32,
    /// 界面自己算的和服务端的不一样（每刻的升级会改东西，允许有）。
    corrected: u32,
}

struct Table {
    r: Rig,
    port: Port,
    scr: Screen,
    paper: Recorded,
    out: Vec<String>,
    seen: Seen,
}

impl Table {
    /// 往物品栏的空格里塞点东西，不然点不了几下就没东西可点。
    fn feed(&mut self, d: &mut Dice, pool: &[BlockId]) {
        for _ in 0..3 {
            let i = d.below(36);
            if self.r.g.inv.items[i].is_none() {
                let id = pool[d.below(pool.len())];
                self.r.g.inv.items[i] = Some(Stack::new(id, 1 + d.below(max_stack(id) as usize) as u8));
            }
        }
        // 客户端看得见以后再点
        self.tick();
    }

    fn send(&mut self, at: (f32, f32), shift: bool, e: In) {
        let pen = Pen::new(&mut self.paper);
        let (mut gui, _) = pen.split(at, shift, false);
        let mut out = Vec::new();
        self.scr.input(&mut gui, &mut self.port, e, &mut out);
        assert!(!out.iter().any(|o| matches!(o, Out::Close)), "没按关界面的键");
    }

    fn tick(&mut self) {
        for t in self.r.tick() {
            match t {
                Tell::View { seq, view } if seq >= self.port.sent => {
                    let was = (self.port.inv.slots.clone(), self.port.inv.carried.clone());
                    assert!(self.port.show(&view), "服务端发的都解得开");
                    self.seen.corrected += (was != (self.port.inv.slots.clone(), self.port.inv.carried.clone())) as u32;
                }
                Tell::Upgrade(r) => {
                    self.seen.refused += r.is_err() as u32;
                    self.scr.upgraded(r);
                }
                Tell::Close => panic!("背包还在原处，界面不该关"),
                _ => {}
            }
        }
    }

    /// 记一行，丢出去的从地上清掉。
    fn log(&mut self, what: &str) {
        let i = &self.r.g.inv;
        let mut s = format!("{what}\n 手上 {:?} 物品栏 {:?} 盔甲 {:?} 副手 {:?}", i.carried, i.items, i.armor, i.offhand);
        let drops: Vec<Stack> = self.r.g.drops.list.drain(..).map(|e| e.stack).collect();
        self.seen.thrown += drops.len() as u32;
        let store = self.r.store();
        let lv = store.lock();
        s += &format!("\n 丢 {drops:?} 背包 {:?} 升级 {:?}", lv.backpacks, lv.upgrades);
        if self.out.last().is_some_and(|l| l.split_once('\n').map(|x| x.1) != s.split_once('\n').map(|x| x.1)) {
            self.seen.moved += 1;
        }
        self.out.push(s);
    }
}

/// 塞满升级，乱点整个界面。
fn packs() -> (Vec<String>, Seen) {
    let mut d = Dice(7004);
    let cards: Vec<&str> = UPGRADES.iter().map(|u| u.0).filter(|n| upgrade_info(own(n).unwrap().id).is_some()).collect();
    assert!(cards.len() > 10, "前提：应有升级卡");
    let mut pool: Vec<BlockId> = reg().items.iter().filter(|i| !i.name.contains(':')).map(|i| i.id).step_by(17).collect();
    pool.extend(cards.iter().map(|n| own(n).unwrap().id));
    pool.extend(["stone", "oak_log", "coal", "bucket", "iron_ingot"].map(|n| st(n, 1).unwrap().id));
    let (mut out, mut seen) = (Vec::new(), Seen::default());
    for round in 0..14 {
        let name = ["backpack", "iron_backpack", "diamond_backpack", "copper_backpack"][round % 4];
        let slots = [1, 2, 5, 1][round % 4];
        let mut r = Rig::new(GameMode::Survival);
        let fill: Vec<&str> = (0..slots).map(|_| cards[d.below(cards.len())]).collect();
        let pack = r.put(name, &fill);
        r.store().lock().backpacks[pack].tab = (round % (slots + 1)) as u8;
        let t = r.send(Ask::Open);
        let view = t.iter().find_map(|t| if let Tell::Open(v) = t { Some(v) } else { None }).expect("应打开背包");
        let port = Port::new(view, r.ask.clone()).expect("解得开");
        let scr = Screen::new(port.menu.at, pack, "包".into(), false, &port.lv);
        let mut t = Table { r, port, scr, paper: Recorded::new(GUI.0, GUI.1), out: std::mem::take(&mut out), seen: std::mem::take(&mut seen) };
        t.send((0.0, 0.0), false, In::Move);
        for n in 0..260 {
            if n % 6 == 0 {
                t.feed(&mut d, &pool);
            }
            t.scr.frame();
            let (b, shift) = (d.button(), d.chance(30));
            let s = &t.scr;
            let to = |d: &mut Dice| {
                // 九成点在界面附近
                let (l, u, w, h) = if d.chance(4) { (0.0, 0.0, GUI.0 as f32, GUI.1 as f32) } else { (s.left - 24.0, s.top, s.w + 110.0, s.h) };
                (l + d.below(w as usize) as f32, u + d.below(h as usize) as f32)
            };
            let from = to(&mut d);
            let way: Vec<_> = (0..1 + d.below(5)).map(|_| to(&mut d)).collect();
            let what = d.below(100);
            match what {
                0..=54 => {
                    t.send(from, shift, In::Down(b, shift));
                    t.send(from, shift, In::Up(b));
                }
                55..=69 => {
                    t.send(from, shift, In::Down(b, shift));
                    for &p in &way {
                        t.send(p, shift, In::Move);
                    }
                    t.send(way[way.len() - 1], shift, In::Up(b));
                }
                70..=77 => {
                    for _ in 0..2 {
                        t.send(from, shift, In::Down(0, shift));
                        t.send(from, shift, In::Up(0));
                    }
                }
                78..=84 => t.send(from, shift, In::Wheel(if shift { 1.0 } else { -1.0 })),
                85..=87 => t.send(from, shift, In::Text("石".into())),
                _ => {
                    let key = match d.below(12) {
                        k @ 0..=8 => InventoryKey::Hotbar(k),
                        9 => InventoryKey::SwapOffhand,
                        _ => InventoryKey::Drop,
                    };
                    // 正在打字时这些键是打进框里的，先停下（Esc）
                    t.scr.back();
                    t.send(from, shift, In::Key(KeyInput::default(), None, Some(key)));
                }
            }
            t.tick();
            t.log(&format!("{name} {round} {n} {what} {from:?} {b} {shift}"));
        }
        let mut last = Vec::new();
        t.scr.close(&mut t.port, &mut last);
        t.r.tick();
        t.log("关");
        assert_eq!(t.r.g.inv.carried, None, "手上的放回去了");
        // 画一遍，别崩
        let pen = Pen::new(&mut t.paper);
        let (mut gui, mut cv) = pen.split((200.0, 120.0), false, false);
        t.scr.draw(&mut gui, &mut cv, &t.port);
        assert!(!t.paper.calls.is_empty() && t.paper.calls.iter().any(|c| c.name.starts_with(NS)), "画了自己的贴图");
        (out, seen) = (t.out, t.seen);
    }
    (out, seen)
}

#[test]
fn 乱点精妙背包每步结果相同() {
    let (a, seen) = packs();
    let (b, _) = packs();
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        assert!(x == y, "第 {i} 步不一样：\n{x}\n---\n{y}");
    }
    println!("{seen:?}");
    assert!(seen.moved > 1000 && seen.thrown > 5, "前提：乱点应有各种结果 {seen:?}");
}

/// 界面自己算的和服务端的一样：没有每刻干活的卡时，服务端的结果到了界面上什么也不变。
#[test]
fn 界面先算的和服务端一样() {
    let mut r = Rig::new(GameMode::Survival);
    let pack = r.put("iron_backpack", &["stack_upgrade_tier_1"]);
    r.g.inv.items[1] = st("stone", 64);
    r.g.inv.items[2] = st("dirt", 9);
    let t = r.send(Ask::Open);
    let Some(Tell::Open(v)) = t.iter().find(|t| matches!(t, Tell::Open(_))) else { panic!("{t:?}") };
    let mut port = Port::new(v, r.ask.clone()).unwrap();
    use crate::menu::Cell::{Inv, Pack};
    for (n, a) in [PackAct::Click(Inv(1), false), PackAct::Click(Pack(0), false), PackAct::Quick(Inv(2)), PackAct::Click(Pack(0), true), PackAct::Spread(0, vec![Pack(5), Pack(6), Inv(9)]), PackAct::Sort(vec![])]
        .into_iter()
        .enumerate()
    {
        port.act(a.clone());
        let mine = (port.inv.slots.clone(), port.inv.carried.clone(), port.lv.backpacks[pack].clone());
        let t = r.tick();
        let Some(Tell::View { seq, view }) = t.iter().find(|t| matches!(t, Tell::View { .. })) else { panic!("{a:?} 应有回音：{t:?}") };
        assert_eq!(*seq, n as u32 + 1);
        assert!(port.show(view));
        let theirs = (port.inv.slots.clone(), port.inv.carried.clone(), port.lv.backpacks[pack].clone());
        assert_eq!(mine, theirs, "{a:?}");
    }
}
