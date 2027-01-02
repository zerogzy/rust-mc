//! 电脑在世界里的那一半：方块（`AbstractComputerBlockEntity`、`ComputerBlockEntity`）、口袋电脑在背包里（`PocketComputerItem.inventoryTick`），
//! 跟 `computer` 线程的往来（`ServerComputerRegistry.update`：100 刻没人叫就卸载）。

use computer::{Kind, Sound, Task};
use modapi::building::sim::item::Name;
use modapi::building::sim::place::Edits;
use modapi::components::{Patch, Tag as Nbt, apply, patch};
use modapi::dir::*;
use modapi::{AttachKey, BlockCtx, BlockEntityData, BlockId, DVec3, IVec3, Identifier, LevelTick, Player as User, Stack, Tag, overworld, reg};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::jobs;

pub const COMPUTER: &str = "cc_system_devices:system_computer";
pub const POCKET: &str = "cc_system_devices:system_pocket_computer";
/// `ServerComputer.hasTimedOut`：`ticksSincePing > 100`。
const TIMEOUT: u64 = 100;
/// 叫了开机、线程那边还没开起来，这几刻算开着，免得方块灭一下。
const BOOTING: u64 = 10;

/// 六个本地面的红石、捆绑线。
type Wires = ([u8; 6], [u16; 6]);

// ---------------------------------------------------------------- 物品

const DATA: &str = "minecraft:custom_data";
const ID: &str = "computer_id";
const ON: &str = "on";

pub fn is_pocket(s: &Stack) -> bool {
    s.name() == POCKET
}

/// 物品带的编号、开着没有（`computercraft:computer_id`、`computercraft:on`）。
pub fn item_state(s: &Stack) -> (Option<u32>, bool) {
    let p = patch(s.comps());
    let Some(c) = p.get(DATA).and_then(|t| t.as_ref()?.as_compound()) else { return (None, false) };
    let id = if let Some(Nbt::Int(i)) = c.get(ID) { Some(*i as u32) } else { None };
    (id, matches!(c.get(ON), Some(Nbt::Byte(1))))
}

pub fn set_item_state(s: &mut Stack, id: u32, on: bool) {
    let mut c = patch(s.comps()).get(DATA).and_then(|t| t.as_ref()?.as_compound()).cloned().unwrap_or_default();
    c.insert(ID.into(), Nbt::Int(id as i32));
    if on {
        c.insert(ON.into(), Nbt::Byte(1));
    } else {
        c.remove(ON);
    }
    let more: Patch = [(DATA.to_string(), Some(Nbt::Compound(c)))].into();
    apply(s, &more);
}

fn label_of(title: &Name) -> Option<String> {
    (!title.is_empty()).then(|| title.as_str().to_string())
}

// ---------------------------------------------------------------- 方块实体

/// 一台方块电脑。标签是方块实体的名字（`CUSTOM_NAME`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unit {
    pub id: Option<u32>,
    /// 开着：读档以后自己开机（`startOn`）。
    pub on: bool,
    /// 往外给的，不存档：开机以后线程那边会重报。
    pub out: Wires,
}

impl BlockEntityData for Unit {
    fn load_additional(&mut self, t: &Tag) {
        self.id = t.get("ComputerId").and_then(|v| v.as_u64()).and_then(|v| v.try_into().ok());
        self.on = t.get("On").and_then(|v| v.as_bool()).unwrap_or(false);
    }

    fn save_additional(&self, out: &mut Tag) {
        if let Some(id) = self.id {
            out.insert("ComputerId".into(), id.into());
        }
        out.insert("On".into(), self.on.into());
    }
}

pub fn is_computer(id: BlockId) -> bool {
    reg().block(id).name == COMPUTER
}

pub fn unit<'a>(e: &'a Edits, p: IVec3) -> Option<&'a Unit> {
    e.lv.entities.get(&p)?.extra.get()
}

/// 那一格是电脑时改它的数据。
pub fn unit_mut<'a>(e: &'a mut Edits, p: IVec3) -> Option<&'a mut Unit> {
    if !is_computer(e.get(p)) {
        return None;
    }
    let x = &mut e.entity(p).extra;
    if x.get::<Unit>().is_none() {
        *x = modapi::Extra::of::<Unit>();
    }
    x.get_mut()
}

/// `DirectionUtil.toLocal`：世界方向 → 电脑的面（bottom, top, back, front, right, left）。
pub fn to_local(front: usize, dir: usize) -> usize {
    if dir == front {
        3
    } else if dir == front ^ 1 {
        2
    } else if dir == UP {
        1
    } else if dir == DOWN {
        0
    } else if dir == cw(front) {
        4
    } else {
        5
    }
}

// ---------------------------------------------------------------- 服务器的全部电脑

/// 一台电脑在世界里的情况（不存档）。
pub struct Alive {
    last: u64,
    pub kind: Kind,
    /// 在哪个维度。
    pub dimension: Identifier,
    /// 方块电脑那格。
    pub block: Option<IVec3>,
    /// 口袋电脑拿在谁身上。
    pub holder: Option<String>,
    /// 现在在哪（方块中心、拿着的人）。
    pub at: DVec3,
    started: bool,
    booting: Option<u64>,
    /// 上次送过去的红石输入（None = 要重送）。
    input: Option<Wires>,
    sent_pos: Option<IVec3>,
}

pub struct Machines {
    pub host: computer::Host,
    pub alive: HashMap<u32, Alive>,
    pub dir: std::path::PathBuf,
    /// 电脑要的事、要放的声音，等它所在的世界走刻时再做。
    waiting: (Vec<Task>, Vec<Sound>),
    /// 不存档的世界：关掉时删掉临时目录。
    temp: bool,
}

impl Drop for Machines {
    fn drop(&mut self) {
        if self.temp {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

struct Look {
    on: bool,
    blink: bool,
    label: Option<String>,
    out: Wires,
}

impl Machines {
    /// 电脑的文件在 `<世界>/computercraft`。
    fn new(save: Option<&std::path::Path>) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let temp = save.is_none();
        let dir = save.map_or_else(|| std::env::temp_dir().join(format!("craft_cc_{}_{}", std::process::id(), N.fetch_add(1, Relaxed))), |d| d.join("computercraft"));
        let host = computer::Host::new();
        host.set_dir(dir.clone());
        Self { host, alive: HashMap::new(), dir, waiting: Default::default(), temp }
    }

    /// `IDAssigner.getNextId("computer")`。
    pub fn next_id(&self) -> u32 {
        computer::next_id(&self.dir)
    }

    fn ping(&mut self, id: u32, kind: Kind, dimension: Identifier, time: u64, at: DVec3) -> &mut Alive {
        let a = self.alive.entry(id).or_insert(Alive { last: time, kind, dimension, block: None, holder: None, at, started: false, booting: None, input: None, sent_pos: None });
        (a.dimension, a.last, a.at) = (dimension, time, at);
        a
    }

    /// 关掉这个世界里符合条件的电脑，同时丢掉它们还在排队的任务和声音。
    pub(crate) fn close_where(&mut self, dimension: Identifier, close: impl Fn(u32, &Alive) -> bool) {
        let gone: std::collections::HashSet<_> = self.alive.iter()
            .filter(|(id, a)| a.dimension == dimension && close(**id, a))
            .map(|(id, _)| *id).collect();
        if gone.is_empty() {
            return;
        }
        self.waiting.0.retain(|t| !gone.contains(&t.computer));
        self.waiting.1.retain(|s| !gone.contains(&s.computer));
        for id in gone {
            self.alive.remove(&id);
            self.host.remove(id);
        }
    }

    /// 拿走 `dimension` 里的电脑要的事、要放的声音，别的世界的留着。找不到电脑的交给先走的世界报错。
    fn take(&mut self, dimension: Identifier) -> (Vec<Task>, Vec<Sound>) {
        let (tasks, sounds) = self.host.take();
        self.waiting.0.extend(tasks);
        self.waiting.1.extend(sounds);
        let here = |id: u32| self.alive.get(&id).is_none_or(|a| a.dimension == dimension);
        let tasks = self.waiting.0.extract_if(.., |t| here(t.computer)).collect();
        (tasks, self.waiting.1.extract_if(.., |s| here(s.computer)).collect())
    }

    /// `ServerComputer.turnOn`。红石输入要重送：机器是这时才有的。
    fn turn_on(&mut self, id: u32, kind: Kind, label: Option<String>, time: u64) {
        self.host.turn_on(id, kind, label);
        if let Some(a) = self.alive.get_mut(&id) {
            (a.input, a.sent_pos, a.booting) = (None, None, Some(time));
        }
    }

    /// 现在的样子；线程那边还没有这一台时照 `label`、关着。
    fn look(&mut self, id: u32, time: u64, label: &Option<String>) -> Look {
        let s = self.host.state(id);
        let booting = self.alive.get_mut(&id).is_some_and(|a| {
            if a.booting.is_some_and(|t| s.as_ref().is_some_and(|s| s.0) || time.saturating_sub(t) > BOOTING) {
                a.booting = None;
            }
            a.booting.is_some()
        });
        match s {
            Some((on, blink, label, rs, bundled)) if !booting => Look { on, blink, label, out: (rs, bundled) },
            s => Look { on: booting, blink: false, label: label.clone(), out: s.map_or(Default::default(), |s| (s.3, s.4)) },
        }
    }

    /// 口袋电脑在背包里走一刻（`PocketComputerItem.inventoryTick`）。
    pub fn pocket_tick(&mut self, s: &mut Stack, who: &modapi::player::Player, dimension: Identifier, time: u64) -> u32 {
        let (id, on) = item_state(s);
        // NonNegativeId.getOrCreate
        let new = id.is_none();
        let id = id.unwrap_or_else(|| self.next_id());
        let block = who.pos.floor().as_ivec3();
        let a = self.ping(id, Kind::Pocket, dimension, time, who.pos);
        if a.holder.as_ref() != Some(&who.name) {
            a.holder = Some(who.name.clone());
        }
        let first = !std::mem::replace(&mut a.started, true);
        let moved = a.sent_pos != Some(block);
        a.sent_pos = Some(block);
        let label = label_of(s.title());
        if first && on {
            self.turn_on(id, Kind::Pocket, label.clone(), time);
        }
        if moved || first || time % 5 == 0 {
            self.host.set_pos(id, who.pos.to_array(), block.to_array());
        }
        // updateItem：标签、开没开跟着电脑
        let now = self.look(id, time, &label);
        if now.label != label {
            s.set_title(now.label.as_deref().map_or_else(Name::default, Name::new));
        }
        if new || now.on != on {
            set_item_state(s, id, now.on);
        }
        id
    }

    /// 右键口袋电脑（`PocketComputerItem.use`）：开机。返回编号。
    pub fn pocket_use(&mut self, s: &mut Stack, who: &modapi::player::Player, dimension: Identifier, time: u64) -> u32 {
        let id = self.pocket_tick(s, who, dimension, time);
        self.turn_on(id, Kind::Pocket, label_of(s.title()), time);
        id
    }

    /// 物品模型的样子：0 关着、1 开着、2 光标在闪。
    pub fn pocket_look(&self, s: &Stack) -> u8 {
        let (Some(id), on) = item_state(s) else { return 0 };
        self.host.state(id).map_or(on as u8, |(on, blink, ..)| if blink { 2 } else { on as u8 })
    }
}

/// 整个服务器的电脑（`ServerContext.registry`），挂在服务器上的附件；不存档（电脑自己的文件在存档目录里）。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Computers {
    #[serde(skip)]
    inner: Arc<Mutex<Store>>,
}

#[derive(Default)]
pub struct Store {
    /// 是服务端的世界。客户端手里那份影子不开电脑。
    live: bool,
    /// 第一次用到才开线程。
    machines: Option<Machines>,
    next_key: u64,
}

impl Store {
    pub fn machines(&mut self, e: &Edits) -> &mut Machines {
        self.machines.get_or_insert_with(|| Machines::new(e.lv.save_dir.as_deref()))
    }

    /// 开过电脑才有。
    pub fn opened(&mut self) -> Option<&mut Machines> {
        self.machines.as_mut()
    }

    /// 给一个声音起编号。
    pub fn key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }
}

impl Computers {
    pub fn lock(&self) -> MutexGuard<'_, Store> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 只在内存里用，几份事件总线共用头一次登记的那个。
pub static KEY: OnceLock<AttachKey<Computers>> = OnceLock::new();

/// 服务器的电脑；是影子世界的没有。
pub fn of(e: &mut Edits) -> Option<Computers> {
    let c = e.lv.shared.attachments.get_data(*KEY.get()?).clone();
    let live = c.lock().live;
    live.then_some(c)
}

/// `AbstractComputerBlock.useWithoutItem`：开机。返回编号；那格不是电脑、是影子世界的没有。
pub fn turn_on_block(e: &mut Edits, p: IVec3) -> Option<u32> {
    let all = of(e)?;
    let mut g = all.lock();
    let m = g.machines(e);
    let u = unit_mut(e, p)?;
    let id = *u.id.get_or_insert_with(|| m.next_id());
    let label = label_of(&e.entity(p).title);
    let time = e.lv.time;
    let a = m.ping(id, Kind::Computer, e.lv.dimension, time, p.as_dvec3() + 0.5);
    (a.block, a.started) = (Some(p), true);
    m.turn_on(id, Kind::Computer, label, time);
    Some(id)
}

/// `RedstoneUtil.getRedstoneInput`、`BundledRedstone.getOutput`：六个本地面的输入。
fn inputs(e: &Edits, p: IVec3, front: usize) -> Wires {
    let mut w = Wires::default();
    for d in 0..6 {
        let (q, l) = (p + vec(d), to_local(front, d));
        w.0[l] = e.signal_from(q, d);
        w.1[l] = e.bundled_signal(q, d ^ 1);
    }
    w
}

/// `AbstractComputerBlockEntity.serverTick`。
pub fn tick(c: &mut BlockCtx, p: IVec3, state: BlockId) {
    let e = c.edits();
    // computerID < 0 && !startOn：还没用过
    let Some((id, want_on, old)) = unit(e, p).and_then(|u| Some((u.id?, u.on, u.out))) else { return };
    let Some(all) = of(e) else { return };
    let front = facing_of(state);
    let label = label_of(&e.entity(p).title);
    let time = e.lv.time;
    let input = inputs(e, p, front);
    let now = {
        let mut g = all.lock();
        let m = g.machines(e);
        let a = m.ping(id, Kind::Computer, e.lv.dimension, time, p.as_dvec3() + 0.5);
        a.block = Some(p);
        if !std::mem::replace(&mut a.started, true) && want_on {
            m.turn_on(id, Kind::Computer, label.clone(), time);
        }
        let a = m.alive.get_mut(&id).expect("刚放进去");
        if a.sent_pos.replace(p) != Some(p) {
            m.host.set_pos(id, (p.as_dvec3() + 0.5).to_array(), p.to_array());
        }
        if a.input.replace(input) != Some(input) {
            m.host.set_input(id, input.0, input.1);
        }
        m.look(id, time, &label)
    };
    if let Some(u) = unit_mut(e, p) {
        (u.on, u.out) = (now.on, now.out);
    }
    if now.label != label {
        e.entity(p).title = now.label.as_deref().map_or_else(Name::default, Name::new);
    }
    // ComputerBlockEntity.updateBlockState
    let s = reg().with(state, "state", if !now.on { "off" } else if now.blink { "blinking" } else { "on" });
    if s != state {
        e.set(p, s);
    }
    // updateRedstoneTo：变了的那几面
    for d in 0..6 {
        let l = to_local(front, d);
        if old.0[l] != now.out.0[l] || old.1[l] != now.out.1[l] {
            e.output_changed(p, d);
        }
    }
}

/// 世界走完一刻（`ServerComputerRegistry.update`）：过时的、拆了的卸载，电脑要的雷达和定位做掉，声音放出来。
/// 只管这个世界里的电脑；电脑线程的时钟跟着主世界走。
pub fn level_tick(t: &mut LevelTick) {
    let Some(key) = KEY.get() else { return };
    let dimension = t.dimension();
    let all = t.edits.lv.shared.attachments.get_data(*key).clone();
    let mut g = all.lock();
    g.live = true;
    let Some(m) = g.opened() else { return };
    let e = &mut *t.edits;
    let time = e.lv.time;
    let stale = |id: u32, a: &Alive| {
        // 拆了的、换成别的的马上关（setRemoved）；没加载的等过时
        time.saturating_sub(a.last) > TIMEOUT || a.block.is_some_and(|p| e.loaded_at(p) && !(is_computer(e.get(p)) && unit(e, p).is_some_and(|u| u.id == Some(id))))
    };
    m.close_where(dimension, stale);
    if dimension == overworld() {
        m.host.tick(e.lv.clock, time as i64);
    }
    let (tasks, sounds) = m.take(dimension);
    for j in tasks {
        let done = match m.alive.get(&j.computer) {
            Some(a) => jobs::run(&j, a, e.lv, &*t.players, t.mobs),
            None => Err("computer is not loaded".into()),
        };
        m.host.finish(j.computer, j.id, done);
    }
    for s in sounds {
        if let Some(a) = m.alive.get(&s.computer) {
            e.lv.sound_at(a.at, s.name, s.volume, s.pitch);
        }
    }
}

/// 中键、掉落的那一个：带着编号和标签（`AbstractComputerBlock.getCloneItemStack`、`collectSafeComponents`）。
pub fn stack_of(entity: Option<&modapi::BlockEntity>) -> Option<Stack> {
    let mut s = Stack::named(COMPUTER, 1)?;
    let b = entity?;
    s.set_title(b.title.clone());
    if let Some(id) = b.extra.get::<Unit>().and_then(|u| u.id) {
        set_item_state(&mut s, id, false);
    }
    Some(s)
}

/// 放下：带着的编号和标签（`applyImplicitComponents`）。
pub fn placed(e: &mut Edits, p: IVec3, s: &Stack) {
    let id = item_state(s).0;
    if let Some(u) = unit_mut(e, p) {
        u.id = id;
        e.entity(p).title = s.title().clone();
    }
}

/// 离它多近能用：伸手够得到，再放宽 4 格（引擎的容器界面也是这样算的）。
pub fn near(p: &modapi::player::Player, at: IVec3) -> bool {
    let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
    let (min, max) = (at.as_dvec3(), at.as_dvec3() + 1.0);
    p.alive() && eye.distance(eye.clamp(min, max)) <= p.block_range() + 4.0
}

/// 不潜行才开（潜行时让手里的东西先用）。
pub fn opens(user: &User) -> bool {
    !user.crouching
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_discards_waiting_work_in_just_one_level() {
        let [a, b] = ["rmc_test:a", "rmc_test:b"].map(|n| Identifier::try_parse(n).unwrap());
        let mut m = Machines::new(None);
        for (computer, dimension) in [(1, a), (2, b), (3, a)] {
            m.ping(computer, Kind::Computer, dimension, 0, DVec3::ZERO);
            m.waiting.0.push(Task { computer, id: 1, what: "radar.position", args: Vec::new() });
            m.waiting.1.push(Sound { computer, name: "x".into(), volume: 1.0, pitch: 1.0 });
        }
        m.close_where(a, |id, _| id == 1);
        assert!(!m.alive.contains_key(&1) && m.alive.contains_key(&3));
        assert_eq!(m.waiting.0.iter().map(|t| t.computer).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(m.waiting.1.iter().map(|s| s.computer).collect::<Vec<_>>(), [2, 3]);
        m.close_where(a, |_, _| true);
        assert_eq!(m.alive.keys().copied().collect::<Vec<_>>(), [2]);
        assert_eq!(m.waiting.0.iter().map(|t| t.computer).collect::<Vec<_>>(), [2]);
        assert_eq!(m.waiting.1.iter().map(|s| s.computer).collect::<Vec<_>>(), [2]);
    }

    /// 事和声音等电脑所在的世界；带着换了世界的跟着走，卸载了的不留。
    #[test]
    fn work_waits_for_the_level_of_its_computer() {
        let [a, b] = ["rmc_test:a", "rmc_test:b"].map(|n| Identifier::try_parse(n).unwrap());
        let mut m = Machines::new(None);
        m.ping(1, Kind::Computer, a, 0, DVec3::ZERO);
        m.ping(2, Kind::Pocket, b, 0, DVec3::ZERO);
        let queue = |m: &mut Machines, computer: u32| {
            m.waiting.0.push(Task { computer, id: 1, what: "radar.position", args: Vec::new() });
            m.waiting.1.push(Sound { computer, name: "x".into(), volume: 1.0, pitch: 1.0 });
        };
        let take = |m: &mut Machines, d: Identifier| {
            let (t, s) = m.take(d);
            (t.iter().map(|t| t.computer).collect::<Vec<_>>(), s.iter().map(|s| s.computer).collect::<Vec<_>>())
        };
        queue(&mut m, 1);
        queue(&mut m, 2);
        assert_eq!(take(&mut m, a), (vec![1], vec![1]), "世界 a 只拿到 1 号的");
        assert_eq!(take(&mut m, a), (vec![], vec![]), "2 号的还不归世界 a");
        // 2 号被带到了世界 a
        m.ping(2, Kind::Pocket, a, 1, DVec3::ZERO);
        assert_eq!(take(&mut m, b), (vec![], vec![]), "2 号已经不在世界 b");
        assert_eq!(take(&mut m, a), (vec![2], vec![2]), "2 号的事跟着它到了世界 a");
        // 3 号没有加载
        queue(&mut m, 3);
        assert_eq!(take(&mut m, b), (vec![3], vec![3]), "没加载的给先走的那个世界，好回一句出错");
    }

    struct One(modapi::player::Player);

    impl modapi::combat::Players for One {
        fn each<'s>(&'s self, f: &mut dyn FnMut(u32, &'s modapi::player::Player)) {
            f(1, &self.0);
        }
        fn shoot(&mut self, _: u32, _: u32, _: &Edits, _: &mut modapi::combat::Mobs, _: DVec3, _: f32) -> bool {
            false
        }
    }

    /// 定位报的是电脑自己的维度：拿在玩家身上的口袋电脑，和不是口袋电脑的，走两条路。
    #[test]
    fn pocketloc_tells_the_dimension_of_the_computer() {
        let dimension = Identifier::try_parse("rmc_test:a").unwrap();
        let mut m = Machines::new(None);
        let who = modapi::player::Player::new(DVec3::ZERO, modapi::GameMode::Survival);
        m.ping(1, Kind::Pocket, dimension, 0, DVec3::ZERO).holder = Some(who.name.clone());
        m.ping(2, Kind::Computer, dimension, 0, DVec3::ZERO);
        let (lv, mobs, one) = (modapi::Level::new(1), modapi::combat::Mobs::new(1), One(who));
        for (id, held) in [(1, true), (2, false)] {
            let t = Task { computer: id, id: 1, what: "pocketloc.state", args: Vec::new() };
            let got = jobs::run(&t, &m.alive[&id], &lv, &one, &mobs).expect("答得出");
            let computer::Val::Table(kv) = &got[0] else { panic!("应是一张表：{got:?}") };
            let field = |k: &str| kv.iter().find(|(n, _)| *n == computer::Val::s(k)).map(|(_, v)| v.clone());
            assert_eq!(field("held"), Some(computer::Val::Bool(held)), "{id} 号拿没拿着");
            assert_eq!(field("dimension"), Some(computer::Val::s("rmc_test:a")), "{id} 号的维度");
        }
    }
}
