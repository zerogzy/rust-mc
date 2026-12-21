//! CC 电脑（cc_sable_control 的系统高级电脑、系统口袋电脑）在世界里的那一半：
//! 方块（AbstractComputerBlock / AbstractComputerBlockEntity / ComputerBlock）、口袋电脑在背包里（PocketComputerItem.inventoryTick），
//! 跟 computer 线程的往来（ServerComputerRegistry.update：keepAlive 100 刻没叫就卸载）。Lua 本身在 computer crate。
//!
//! 方块：tech.v[0] = 编号 + 1（0 = 还没分），v[1] = 开着（读档后自己开机，AbstractComputerBlockEntity.startOn）。
//! 标签 = 方块实体的 title（CUSTOM_NAME）。

use super::{ItemData, Tk, data_tag, item_data, tk};
use crate::item::{Stack, title_id, title_text};
use crate::level::Level;
use crate::place::Edits;
use crate::place::{DOWN, E, N, S, UP, W, facing_of, vec, with};
use glam::{DVec3, IVec3};
use std::collections::HashMap;
use world::BlockId;
use world::blocks::opposite;

/// ServerComputer.hasTimedOut：ticksSincePing > 100。
const TIMEOUT: u64 = 100;

/// 一台电脑在世界里的情况（不存档）。
pub struct Alive {
    pub last: u64,
    pub kind: computer::Kind,
    /// 方块电脑那格（口袋电脑 None）。
    pub block: Option<IVec3>,
    /// 现在在哪（方块中心 / 拿着的玩家）。
    pub at: DVec3,
    started: bool,
    /// 刚叫它开机的那刻（线程那边还没开起来时当它开着，免得方块闪一下灭）。
    booting: Option<u64>,
    /// 上次送过去的红石输入（None = 要重送）。
    input: Option<([u8; 6], [u16; 6])>,
    sent_pos: Option<IVec3>,
}

/// 要主线程做的事（雷达、口袋定位），带着电脑在哪。客户端拿去做完调 Host::finish。
pub struct Job {
    pub task: computer::Task,
    pub at: DVec3,
    pub pocket: bool,
}

pub struct Cc {
    pub host: computer::Host,
    pub alive: HashMap<u32, Alive>,
    /// 方块电脑往外给的红石（六个本地面）和捆绑线。
    pub out: HashMap<IVec3, ([u8; 6], [u16; 6])>,
    pub jobs: Vec<Job>,
    dir: std::path::PathBuf,
    /// 没给存档目录（自测）：关掉时删掉临时目录。
    temp: bool,
}

impl Drop for Cc {
    fn drop(&mut self) {
        if self.temp {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

impl Cc {
    fn new(dir: std::path::PathBuf, temp: bool) -> Self {
        let host = computer::Host::new();
        host.set_dir(dir.clone());
        Self { host, alive: HashMap::new(), out: HashMap::new(), jobs: Vec::new(), dir, temp }
    }

    /// 存电脑文件的目录。
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// IDAssigner.getNextId("computer")。
    pub fn next_id(&self) -> u32 {
        computer::next_id(&self.dir)
    }

    fn alive(&mut self, id: u32, kind: computer::Kind, time: u64, at: DVec3) -> &mut Alive {
        let a = self.alive.entry(id).or_insert(Alive { last: time, kind, block: None, at, started: false, booting: None, input: None, sent_pos: None });
        a.last = time;
        a.at = at;
        a
    }

    /// ServerComputer.turnOn：开机后红石输入要重送（机器是这时才有的）。
    fn turn_on(&mut self, id: u32, kind: computer::Kind, label: Option<String>, time: u64) {
        self.host.turn_on(id, kind, label);
        if let Some(a) = self.alive.get_mut(&id) {
            a.input = None;
            a.sent_pos = None;
            a.booting = Some(time);
        }
    }

    /// 开没开、光标闪不闪、标签、红石输出；第二个 = 刚叫开机、线程那边还没开起来（这几刻算开着）。
    fn state(&mut self, id: u32, time: u64) -> (Option<(bool, bool, Option<String>, [u8; 6], [u16; 6])>, bool) {
        let s = self.host.state(id);
        let Some(a) = self.alive.get_mut(&id) else { return (s, false) };
        let Some(t) = a.booting else { return (s, false) };
        if s.as_ref().is_some_and(|s| s.0) || time.saturating_sub(t) > 10 {
            a.booting = None;
            return (s, false);
        }
        (s, true)
    }
}

/// 电脑方块、口袋电脑的物品数据（COMPUTER_ID + ON）。
pub fn is_computer_item(name: &str) -> bool {
    matches!(name, "system_computer" | "system_pocket_computer")
}

fn label_of(title: u32) -> Option<String> {
    (title != 0).then(|| title_text(title).to_string())
}

/// 物品带的编号、开着没有。
pub fn item_state(s: &Stack) -> (Option<u32>, bool) {
    match item_data(s.tag) {
        Some(ItemData::Computer { id, on }) => (Some(*id), *on),
        _ => (None, false),
    }
}

/// DirectionUtil.toLocal：世界方向 → 电脑的面（bottom, top, back, front, right, left）。
pub fn to_local(front: usize, dir: usize) -> usize {
    let front = if front == UP || front == DOWN { N } else { front };
    let cw = |d: usize| match d {
        N => E,
        E => S,
        S => W,
        _ => N,
    };
    if dir == front {
        3
    } else if dir == opposite(front) {
        2
    } else if dir == cw(cw(cw(front))) {
        5
    } else if dir == cw(front) {
        4
    } else if dir == UP {
        1
    } else {
        0
    }
}

impl Level {
    /// 第一次用到时开 cc 线程（存档目录 <世界>/computercraft，客户端开世界时填 cc_dir）。
    pub fn cc(&mut self) -> &mut Cc {
        let temp = self.cc_dir.is_none();
        let dir = self.cc_dir.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("craft_cc_{}", std::process::id())));
        self.cc.get_or_insert_with(|| Box::new(Cc::new(dir, temp)))
    }

    /// 屏幕上画的东西（拷一份）。
    pub fn cc_out(&self, id: u32) -> Option<computer::Out> {
        self.cc.as_ref()?.host.get(id)
    }

    /// 口袋电脑在背包里（PocketComputerItem.inventoryTick → getOrCreateBrain + keepAlive + updateItem）。
    /// `at` = 拿着的玩家的位置。返回改没改物品。
    pub fn cc_pocket(&mut self, s: &mut Stack, at: DVec3) -> bool {
        let (id, on) = item_state(s);
        let time = self.time;
        let cc = self.cc();
        let mut changed = false;
        // NonNegativeId.getOrCreate
        let id = id.unwrap_or_else(|| {
            changed = true;
            cc.next_id()
        });
        let a = cc.alive(id, computer::Kind::Pocket, time, at);
        let first = !a.started;
        a.started = true;
        let block = at.floor().as_ivec3();
        let moved = a.sent_pos != Some(block) || first;
        a.sent_pos = Some(block);
        if first && on {
            cc.turn_on(id, computer::Kind::Pocket, label_of(s.title), time);
        }
        if moved || time % 5 == 0 {
            cc.host.set_pos(id, at.to_array(), block.to_array());
        }
        // updateItem：标签、开没开跟着电脑
        let (now_on, label) = match cc.state(id, time) {
            (_, true) => (true, label_of(s.title)),
            (Some((o, _, l, _, _)), _) => (o, l),
            (None, _) => (false, label_of(s.title)),
        };
        let title = label.as_deref().map_or(0, title_id);
        if title != s.title {
            s.title = title;
            changed = true;
        }
        if changed || now_on != on {
            s.tag = data_tag(&ItemData::Computer { id, on: now_on });
            changed = true;
        }
        changed
    }

    /// 右键口袋电脑（PocketComputerItem.use）：开机，返回编号给客户端开界面。
    /// AbstractComputerBlock.getCloneItemStack：电脑方块拿出来的东西带着编号、标签。不是电脑 None。
    pub fn cc_clone(&self, p: IVec3, id: world::BlockId) -> Option<Stack> {
        if super::tk(id) != super::Tk::Computer {
            return None;
        }
        let s = Stack::named(world::blocks::reg().block(id).name, 1)?;
        let b = self.entities.get(&p);
        let cid = b.and_then(|b| b.tech.as_ref()).and_then(|t| (t.v[0] > 0).then(|| (t.v[0] - 1) as u32));
        let tag = cid.map_or(0, |c| data_tag(&ItemData::Computer { id: c, on: false }));
        Some(Stack { tag, title: b.map_or(0, |b| b.title), ..s })
    }

    pub fn cc_pocket_use(&mut self, s: &mut Stack, at: DVec3) -> u32 {
        self.cc_pocket(s, at);
        let (id, _) = item_state(s);
        let id = id.unwrap_or(0);
        let label = label_of(s.title);
        let time = self.time;
        self.cc().turn_on(id, computer::Kind::Pocket, label, time);
        id
    }

    /// 口袋电脑现在亮不亮（物品模型 on / blinking / off）。
    pub fn cc_pocket_state(&self, s: &Stack) -> (bool, bool) {
        let (Some(id), on) = item_state(s) else { return (false, false) };
        match self.cc.as_ref().and_then(|c| c.host.state(id)) {
            Some((o, b, ..)) => (o, b),
            None => (on, false),
        }
    }
}

impl Edits<'_> {
    fn cc_id(&self, p: IVec3) -> Option<u32> {
        self.tech_ref(p).and_then(|t| (t.v[0] > 0).then(|| (t.v[0] - 1) as u32))
    }

    fn cc_label(&self, p: IVec3) -> Option<String> {
        self.lv.entities.get(&p).and_then(|b| label_of(b.title))
    }

    /// RedstoneUtil.getRedstoneInput + BundledRedstone.getOutput：六个本地面的输入。
    fn cc_inputs(&self, p: IVec3, id: BlockId) -> ([u8; 6], [u16; 6]) {
        let f = facing_of(id);
        let (mut rs, mut b) = ([0u8; 6], [0u16; 6]);
        for d in 0..6 {
            let q = p + vec(d);
            let qid = self.get(q);
            let mut v = self.emitted(q, d);
            if v < 15 && crate::level::kind(qid) == crate::level::Kind::Wire {
                v = v.max(crate::place::num(qid, "power") as u8);
            }
            let l = to_local(f, d);
            rs[l] = v;
            b[l] = self.cc_bundled_from(q, opposite(d));
        }
        (rs, b)
    }

    /// 那一格往 `side` 那面给的捆绑信号（DefaultBundledRedstoneProvider + 沉浸工程的捆绑接线器）。
    pub(crate) fn cc_bundled_from(&self, q: IVec3, side: usize) -> u16 {
        let qid = self.get(q);
        match tk(qid) {
            Tk::Computer => self.lv.cc.as_ref().and_then(|c| c.out.get(&q)).map_or(0, |o| o.1[to_local(facing_of(qid), side)]),
            // ComputerCraftCompatModule：网上各频道有信号的位
            Tk::Rs(super::Rs::Bundled) => self.tech_ref(q).map_or(0, |t| t.v[6] as u16),
            _ => 0,
        }
    }

    /// ComputerBlock 的 getDirectSignal / getSignal（两个一样）：`d` = 从问的那格指向电脑。
    pub(crate) fn cc_signal(&self, p: IVec3, id: BlockId, d: usize) -> u8 {
        self.lv.cc.as_ref().and_then(|c| c.out.get(&p)).map_or(0, |o| o.0[to_local(facing_of(id), opposite(d))])
    }

    /// 捆绑接线器贴着电脑：电脑那面的捆绑输出拆成 16 路（EXTRA_SOURCES）。
    pub(crate) fn cc_bundle_source(&self, q: IVec3, side: usize) -> Option<[u8; 16]> {
        let bits = self.cc_bundled_from(q, side);
        (tk(self.get(q)) == Tk::Computer && bits != 0).then(|| std::array::from_fn(|c| 15 * (bits >> c & 1) as u8))
    }

    /// 放下：带着的编号、标签（applyImplicitComponents）。
    pub(crate) fn cc_placed(&mut self, p: IVec3, item: Stack) {
        if let (Some(id), _) = item_state(&item) {
            self.tech(p).v[0] = id as i32 + 1;
        }
        if item.title != 0 {
            self.entity(p).title = item.title;
        }
    }

    /// 掉落：编号、标签跟着走（collectSafeComponents）。
    pub(crate) fn cc_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let s = Stack::named(world::blocks::reg().block(id).name, 1)?;
        let tag = self.cc_id(p).map_or(0, |cid| data_tag(&ItemData::Computer { id: cid, on: false }));
        let title = self.lv.entities.get(&p).map_or(0, |b| b.title);
        Some(vec![Stack { tag, title, ..s }])
    }

    /// AbstractComputerBlock.useWithoutItem（不潜行）：开机、开界面。返回编号。
    pub fn cc_use(&mut self, p: IVec3) -> u32 {
        let cid = match self.cc_id(p) {
            Some(c) => c,
            None => {
                let c = self.lv.cc().next_id();
                self.tech(p).v[0] = c as i32 + 1;
                c
            }
        };
        let label = self.cc_label(p);
        let time = self.lv.time;
        let cc = self.lv.cc();
        let a = cc.alive(cid, computer::Kind::Computer, time, p.as_dvec3() + 0.5);
        a.block = Some(p);
        a.started = true;
        cc.turn_on(cid, computer::Kind::Computer, label, time);
        cid
    }

    /// AbstractComputerBlockEntity.serverTick。
    pub(crate) fn cc_tick(&mut self, p: IVec3, id: BlockId) {
        // computerID < 0 && !startOn：不用电脑
        let Some(cid) = self.cc_id(p) else { return };
        let want_on = self.tech_ref(p).is_some_and(|t| t.v[1] != 0);
        let label = self.cc_label(p);
        let time = self.lv.time;
        let inputs = self.cc_inputs(p, id);
        let cc = self.lv.cc();
        let a = cc.alive(cid, computer::Kind::Computer, time, p.as_dvec3() + 0.5);
        a.block = Some(p);
        let first = !a.started;
        a.started = true;
        let send_pos = a.sent_pos != Some(p);
        a.sent_pos = Some(p);
        let send_input = a.input != Some(inputs);
        a.input = Some(inputs);
        if first && want_on {
            cc.turn_on(cid, computer::Kind::Computer, label.clone(), time);
            let a = cc.alive.get_mut(&cid).unwrap();
            a.input = Some(inputs);
            a.sent_pos = Some(p);
            cc.host.set_pos(cid, (p.as_dvec3() + 0.5).to_array(), p.to_array());
            cc.host.set_input(cid, inputs.0, inputs.1);
        } else {
            if send_pos {
                cc.host.set_pos(cid, (p.as_dvec3() + 0.5).to_array(), p.to_array());
            }
            if send_input {
                cc.host.set_input(cid, inputs.0, inputs.1);
            }
        }
        let (on, blink, new_label, rs, bundled) = match cc.state(cid, time) {
            (Some(s), false) => s,
            (s, booting) => (booting, false, label.clone(), s.as_ref().map_or([0; 6], |s| s.3), s.as_ref().map_or([0; 6], |s| s.4)),
        };
        let old = cc.out.get(&p).copied().unwrap_or(([0; 6], [0; 6]));
        let changed: Vec<usize> = (0..6).filter(|&l| old.0[l] != rs[l] || old.1[l] != bundled[l]).collect();
        if !changed.is_empty() {
            cc.out.insert(p, (rs, bundled));
        }
        let t = self.tech(p);
        t.v[1] = on as i32;
        if new_label != label {
            self.entity(p).title = new_label.as_deref().map_or(0, title_id);
        }
        // ComputerBlockEntity.updateBlockState
        let st = if !on { "off" } else if blink { "blinking" } else { "on" };
        let s = with(id, "state", st);
        if s != id {
            self.set(p, s);
        }
        // updateRedstoneTo：变了的面那格和它四周
        let f = facing_of(id);
        for d in 0..6 {
            if changed.contains(&to_local(f, d)) {
                let q = p + vec(d);
                self.lv.mark(q);
                for k in 0..6 {
                    self.lv.mark(q + vec(k));
                }
                if tk(self.get(q)) == Tk::Rs(super::Rs::Bundled) {
                    self.rs_refresh(q);
                }
            }
        }
    }

    /// ServerComputerRegistry.update：走一刻；过时的卸载；拆了的电脑关掉（setRemoved → unload）；
    /// 任务交给客户端，声音放出来。
    pub(crate) fn cc_world_tick(&mut self) {
        if self.lv.cc.is_none() {
            return;
        }
        let time = self.lv.time;
        let gone: Vec<u32> = {
            let cc = self.lv.cc.as_ref().unwrap();
            cc.alive
                .iter()
                .filter(|&(&cid, a)| {
                    time.saturating_sub(a.last) > TIMEOUT
                        || a.block.is_some_and(|p| self.loaded_at(p) && (tk(self.get(p)) != Tk::Computer || self.cc_id(p) != Some(cid)))
                })
                .map(|(&c, _)| c)
                .collect()
        };
        let clock = self.lv.clock;
        let cc = self.lv.cc.as_mut().unwrap();
        for cid in gone {
            if let Some(a) = cc.alive.remove(&cid)
                && let Some(p) = a.block
            {
                cc.out.remove(&p);
            }
            cc.host.remove(cid);
        }
        cc.host.tick(clock, time as i64);
        let (tasks, sounds) = cc.host.take();
        for t in tasks {
            match cc.alive.get(&t.computer) {
                Some(a) => {
                    let pocket = a.kind == computer::Kind::Pocket;
                    cc.jobs.push(Job { at: a.at, pocket, task: t });
                }
                None => cc.host.finish(t.computer, t.id, Err("computer is not loaded".into())),
            }
        }
        let mut play = Vec::new();
        for s in sounds {
            if let Some(a) = cc.alive.get(&s.computer) {
                play.push((a.at, s));
            }
        }
        for (at, s) in play {
            self.lv.sound_at(at, s.name, s.volume, s.pitch);
        }
    }
}
