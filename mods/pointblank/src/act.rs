//! 枪的动作怎么结算：本地走状态机，到了该打、该装的时候发一个 [`Ask`] 过来，
//! 这里查合不合理，改弹药、背包、动物和方块。

use modapi::building::sim::level::Event;
use modapi::player::{GameMode, Player};
use modapi::{AttachKey, AttachmentType, BlockId, Cmd, DVec3, Registrar, Slot, Stack};
use modapi::payload::{HandlerThread, RegisterPayloads, of};
use modapi::{EditCx, Holder, MobsCx, Payload, PlayerItems, PlayerTick, Prio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::bench;
use super::data::{When, gun_of, named};
use super::net::{self, Ask, Tell};
use super::shoot::{self, Field, Missile};
use super::stack::{self, Build};

pub const BACK: &str = "curios:back";
pub const BELT: &str = "curios:belt";

/// 枪在这个世界里记的东西，不存盘。
#[derive(Default)]
struct Inner {
    /// 飞着的榴弹、火箭、手雷。
    missiles: Vec<Missile>,
    /// 每只动物上次响中弹声是第几刻。
    heard: Vec<(u32, u64)>,
    /// 下一个飞行物的编号。
    next: u32,
    /// 上一刻有飞着的：没了也要说一声。
    flying: bool,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Arms {
    #[serde(skip)]
    inner: Arc<Mutex<Inner>>,
}

impl Arms {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 飞着几个。
    pub fn flying(&self) -> usize {
        self.lock().missiles.len()
    }
}

/// 服务端办事要的几样。
#[derive(Clone)]
pub struct Host {
    pub arms: AttachKey<Arms>,
    /// 每个玩家开着哪台打印机，不存盘。
    pub open: AttachKey<Option<[i32; 3]>>,
    pub tell: Payload<Tell>,
}

/// 眼睛、枪口离玩家最远多少格。
const REACH: f64 = 4.0;
/// 一次最多几发：再多的不看。
const MOST: usize = 64;
/// 界面开着时离方块最远多少格（`AbstractContainerMenu.stillValid`）。
const MENU_REACH: f64 = 8.0;

/// 能放进副手吗（不能双持的枪不行）。
pub fn off_ok(s: Slot) -> bool {
    s.and_then(|s| gun_of(s.id)).is_none_or(|g| g.dual)
}

pub fn is_gun(id: BlockId) -> bool {
    gun_of(id).is_some()
}

/// 能不能放腰带。
pub fn small_gun(id: BlockId) -> bool {
    gun_of(id).is_some_and(|g| g.dual || g.pistol)
}

fn rounds(b: &Build) -> Vec<BlockId> {
    b.rounds().into_iter().filter_map(|n| named(n).map(|d| d.id)).collect()
}

/// 身上还有多少能装的。
pub fn spare(b: &Build, items: &PlayerItems, infinite: bool) -> u32 {
    if infinite {
        return u32::MAX;
    }
    let ids = rounds(b);
    items.slots.iter().flatten().filter(|s| ids.contains(&s.id)).map(|s| s.count as u32).sum()
}

fn spend(b: &Build, items: &mut PlayerItems, mut n: u32) {
    let ids = rounds(b);
    for s in &mut items.slots {
        while n > 0 && s.clone().is_some_and(|s| ids.contains(&s.id)) {
            n -= take(s, n.min(255) as u8).map_or(n, |s| s.count as u32);
        }
    }
}

/// 从一格里拿 `n` 个走。
pub fn take(slot: &mut Slot, n: u8) -> Slot {
    let s = slot.clone()?;
    let k = n.min(s.count);
    *slot = s.with(s.count - k);
    s.with(k)
}

/// 照 `Inventory.add`：先补有空的同样东西（手里的、副手的先来），再找空格。返回放不下的几个。
pub fn add(items: &mut PlayerItems, mut s: Stack) -> u8 {
    while s.count > 0 {
        let room = |t: &Slot| t.clone().is_some_and(|t| t.same(&s) && t.count < t.max());
        let order = [items.selected, PlayerItems::OFFHAND].into_iter().chain(0..PlayerItems::OFFHAND);
        let Some(i) = order.into_iter().find(|&i| room(&items.slots[i])).or_else(|| (0..PlayerItems::OFFHAND).find(|&i| items.slots[i].is_none() && !(i == items.selected && items.hands_busy))) else { break };
        let have = items.slots[i].clone().map_or(0, |t| t.count);
        let n = s.max().saturating_sub(have).min(s.count);
        if n == 0 {
            break;
        }
        items.slots[i] = s.with(have + n);
        s.count -= n;
    }
    s.count
}

fn unit(d: DVec3) -> bool {
    d.is_finite() && (d.length() - 1.0).abs() < 1e-3
}

/// 这只手里的枪。
fn gun_in(items: &mut PlayerItems, off: bool) -> Option<&mut Stack> {
    let i = if off { PlayerItems::OFFHAND } else { items.selected };
    items.slots[i].as_mut().filter(|s| is_gun(s.id))
}

/// 报上来的眼睛在不在玩家身边：画面在上一刻和这一刻之间插值，离哪一头近按哪一头算。
fn eye_ok(p: &Player, eye: DVec3) -> bool {
    let up = DVec3::Y * p.eye_height_target() as f64;
    eye.is_finite() && eye.distance(p.pos + up).min(eye.distance(p.old_pos + up)) <= REACH
}

/// 手里的能不能和这种格子里的枪对调：那格有枪，或者空着而手里的放得进去（背上是别的就不行）。
pub fn can_draw(items: &PlayerItems, slot: &str) -> bool {
    let Some(k) = items.extra.table().index(slot) else { return false };
    match items.extra.slots[k].clone() {
        Some(s) => is_gun(s.id),
        None => items.selected_stack().is_some_and(|s| is_gun(s.id) && items.extra.table().fits(k, s.id)),
    }
}

/// 手里的和这格的枪对调：拔出来、收回去。手里是别的东西就先找个空的快捷格，没有就把它塞回背包。
/// 返回 false = 没地方放。
pub fn draw(items: &mut PlayerItems, slot: &str) -> bool {
    let Some(k) = items.extra.table().index(slot) else { return true };
    let held = items.selected_stack();
    let armed = held.clone().is_some_and(|s| is_gun(s.id) && items.extra.table().fits(k, s.id));
    if armed || held.is_none() {
        std::mem::swap(&mut items.slots[items.selected], &mut items.extra.slots[k]);
        return true;
    }
    if items.extra.slots[k].is_none() {
        return true;
    }
    if let Some(n) = (0..9).map(|i| (items.selected + i) % 9).find(|&i| items.slots[i].is_none()) {
        items.selected = n;
    } else if let Some(n) = (9..36).find(|&i| items.slots[i].is_none()) {
        items.slots.swap(items.selected, n);
    } else {
        return false;
    }
    items.slots[items.selected] = items.extra.slots[k].take();
    true
}

/// 长枪放不进副手：退回背包，背包满了才留着。
fn long_gun(items: &mut PlayerItems) {
    let off = items.slots[PlayerItems::OFFHAND].clone();
    if off_ok(off.clone()) {
        return;
    }
    items.slots[PlayerItems::OFFHAND] = None;
    if let Some(s) = &off
        && add(items, s.clone()) > 0
    {
        items.slots[PlayerItems::OFFHAND] = off;
    }
}

/// 朝看的方向扔出去（`Player.drop`）。
fn throw(s: Stack, cx: &mut EditCx) {
    let p = cx.player;
    let (yaw, pitch) = ((p.y_rot as f64).to_radians(), (p.x_rot as f64).to_radians());
    let pos = p.pos + DVec3::new(0.0, p.eye_height_target() as f64 - 0.3, 0.0);
    let vel = DVec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()) * 0.3 + DVec3::Y * 0.1;
    cx.edits.lv.events.push(Event::Throw { pos, vel, stack: s });
}

fn can_act(p: &Player) -> bool {
    p.alive() && p.mode != GameMode::Spectator
}

/// 登记附件、消息和事件；`on_tell` 在客户端收。
pub fn register(r: &mut Registrar, on_tell: impl Fn(Tell) + Send + Sync + 'static) -> (Host, Payload<Ask>) {
    let arms = r.attachment("arms", AttachmentType::builder(Arms::default).build());
    let open = r.attachment("open", AttachmentType::builder(|| None).build());
    // 开枪的那一帧就要看到结果
    let mut p = r.payloads("1").executes_on(HandlerThread::Network);
    let tell = p.play_to_client("tell", of(net::write, net::read), on_tell);
    let host = Host { arms, open, tell };
    let to = host.clone();
    let ask = p.play_to_server("ask", of(net::write, net::read), move |a: Ask, _, ctx| {
        let host = to.clone();
        ctx.cmd(match a {
            Ask::Fire { .. } | Ask::Throw { .. } => Cmd::edit_mobs(move |cx| host.shoot(&a, cx)),
            a => Cmd::edit(move |cx| host.ask(&a, cx)),
        });
    });
    let to = host.clone();
    r.on_level_tick(move |ev| {
        let host = &to;
        let arms = ev.edits.lv.attachments.get_data(host.arms).clone();
        let mut a = arms.lock();
        if a.missiles.is_empty() && !a.flying {
            return;
        }
        let mut flying = std::mem::take(&mut a.missiles);
        let mut out = Vec::new();
        let mut f = Field { w: &mut *ev.edits, mobs: &mut *ev.mobs, ride: None, me: 0, players: &mut *ev.players, out: &mut out, cmds: &mut ev.cmds };
        flying.retain_mut(|m| m.tick(&mut f));
        a.flying = !flying.is_empty();
        a.missiles = flying;
        out.push(Tell::Flying(a.missiles.iter().map(Missile::flying).collect()));
        host.say(out);
    });
    r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| {
        if !off_ok(ev.actor.offhand.clone()) {
            ctx.cmd(Cmd::edit(|cx| long_gun(cx.items)));
        }
    });
    (host, ask)
}

impl Host {
    fn say(&self, list: Vec<Tell>) {
        for t in list {
            self.tell.send_to_all_players(t);
        }
    }

    /// 不动生物的。
    fn ask(&self, a: &Ask, cx: &mut EditCx) {
        if let Ask::Closed = a {
            cx.cmds.push(Cmd::set_data(Holder::Player, self.open, None));
            return self.put_back(cx);
        }
        if let Ask::Test(what) = a {
            return super::views::stage(what, cx);
        }
        if !can_act(cx.player) {
            return;
        }
        let creative = cx.player.mode == GameMode::Creative;
        match a {
            Ask::Load { off, count } => {
                let Some(b) = gun_in(cx.items, *off).map(|s| stack::build(s)).filter(|b| !b.endless()) else { return };
                let n = (*count).min(b.capacity().saturating_sub(b.loaded())).min(spare(&b, cx.items, creative));
                if n == 0 {
                    return;
                }
                if !creative {
                    spend(&b, cx.items, n);
                }
                if let Some(s) = gun_in(cx.items, *off) {
                    stack::change(s, |b| b.load(b.loaded() + n));
                }
            }
            Ask::NextMode => {
                if let Some(s) = gun_in(cx.items, false) {
                    stack::change(s, |b| _ = b.next_mode());
                }
            }
            Ask::NextScope => {
                if let Some(s) = gun_in(cx.items, false) {
                    stack::change(s, |b| b.next_scope());
                }
            }
            Ask::Holster { back } => {
                let slot = if *back { BACK } else { BELT };
                if !cx.items.hands_busy && can_draw(cx.items, slot) && !draw(cx.items, slot) {
                    self.tell.reply(Tell::Full);
                }
            }
            Ask::Part { path, at, shift } => bench::part(cx.items, path, at.as_deref(), *shift),
            Ask::PartQuick { from, path } => bench::part_quick(cx.items, *from as usize, path),
            Ask::Click { slot, right, swap } => bench::click(cx.items, *slot as usize, *right, swap.map(usize::from)),
            Ask::Print { pos, recipe } => {
                let open = cx.player.attachments.get(self.open).is_some_and(|o| *o == Some(*pos));
                let pos = net::cell(*pos);
                if open && (pos.as_dvec3() + 0.5).distance(cx.player.pos) <= MENU_REACH {
                    bench::print(cx, pos, *recipe as usize);
                }
            }
            Ask::Fire { .. } | Ask::Throw { .. } | Ask::Closed | Ask::Test(_) => {}
        }
    }

    /// 界面关了，手上拿着的放回去，放不下的扔出去。
    fn put_back(&self, cx: &mut EditCx) {
        let Some(s) = cx.items.carried.take() else { return };
        let left = if cx.player.alive() { add(cx.items, s.clone()) } else { s.count };
        if let Some(s) = s.with(left) {
            throw(s, cx);
        }
    }

    fn shoot(&self, a: &Ask, cx: &mut MobsCx) {
        if !can_act(cx.player) {
            return;
        }
        let arms = cx.edits.lv.attachments.get_data(self.arms).clone();
        let mut out = Vec::new();
        match a {
            Ask::Throw { eye, dir } => {
                let Some((d, shot)) = named("grenade").and_then(|d| Some((d, d.shot.as_ref()?))) else { return };
                let (eye, dir) = (DVec3::from(*eye), DVec3::from(*dir));
                if cx.items.selected_stack().is_none_or(|s| s.id != d.id) || !eye_ok(cx.player, eye) || !unit(dir) {
                    return;
                }
                let by = (cx.id, cx.vehicle);
                launch(&mut arms.lock(), &mut out, |id| Missile::new(id, &d.name, shot, eye - DVec3::Y * 0.1, dir, eye + dir, None, by));
                if cx.player.mode != GameMode::Creative {
                    take(&mut cx.items.slots[cx.items.selected], 1);
                }
            }
            Ask::Fire { off, aiming, eye, muzzle, dirs, target, seen } => {
                let dirs: Vec<DVec3> = dirs.iter().take(MOST + 1).map(|&d| d.into()).collect();
                fire(cx, &mut arms.lock(), &mut out, *off, *aiming, [(*eye).into(), (*muzzle).into()], &dirs, *target, *seen);
            }
            _ => {}
        }
        self.say(out);
    }
}

fn launch(arms: &mut Inner, out: &mut Vec<Tell>, make: impl FnOnce(u32) -> Missile) {
    let m = make(arms.next);
    arms.next = arms.next.wrapping_add(1);
    out.push(Tell::Launch(m.flying()));
    arms.missiles.push(m);
}

#[allow(clippy::too_many_arguments)]
fn fire(cx: &mut MobsCx, arms: &mut Inner, out: &mut Vec<Tell>, off: bool, aiming: bool, [eye, muzzle]: [DVec3; 2], dirs: &[DVec3], target: Option<u32>, seen: f64) {
    let Some(b) = gun_in(cx.items, off).map(|s| stack::build(s)) else { return };
    let (g, loaded) = (b.gun(), b.loaded());
    let Some(mode) = b.mode() else { return };
    let sane = !dirs.is_empty()
        && dirs.len() <= (mode.pellets.max(1) as usize).min(MOST)
        && dirs.iter().all(|&d| unit(d))
        && eye_ok(cx.player, eye)
        && muzzle.distance(eye) <= REACH;
    if !sane || !b.endless() && loaded == 0 {
        return;
    }
    if !b.endless()
        && let Some(s) = gun_in(cx.items, off)
    {
        stack::change(s, |b| b.load(loaded - 1));
    }
    if let Some((s, volume)) = b.fire_sound() {
        out.push(Tell::Sound { name: super::data::full(s), pos: eye.into(), volume });
    }
    if let Some((item, shot)) = b.shot() {
        let locks = g.lock_ms > 0.0;
        let target = target.filter(|_| locks);
        let aim = match target.and_then(|t| shoot::place(cx.mobs, &*cx.others, t)) {
            Some(at) => at,
            None if locks => return,
            None => shoot::trace(&*cx.edits, &shoot::in_sight(cx.mobs, cx.vehicle, &*cx.others, cx.id, eye, 150.0), eye, dirs[0], 150.0, false).at,
        };
        let go = if target.is_some() { dirs[0] } else { (aim - muzzle).normalize_or(dirs[0]) };
        let by = (cx.id, cx.vehicle);
        launch(arms, out, |id| Missile::new(id, item, shot, muzzle, go, aim, target, by));
        return;
    }
    let range = mode.range.min(cx.view_distance as f64 * 16.0).min(if aiming { f64::MAX } else { 100.0 });
    let mut bodies = shoot::in_sight(cx.mobs, cx.vehicle, &*cx.others, cx.id, eye, range);
    // 只倒回动物，打玩家按现在的算
    for b in &mut bodies {
        b.bbox = cx.bbox_seen(b.id, seen).unwrap_or(b.bbox);
    }
    let effects: Vec<String> = b.effects(When::Hit).into_iter().map(Into::into).collect();
    let now = cx.mobs.tick_count();
    for &dir in dirs {
        let hit = shoot::trace(&*cx.edits, &bodies, eye, dir, range, true);
        if !effects.is_empty() {
            out.push(Tell::Hit { off, muzzle: muzzle.into(), at: hit.at.into(), effects: effects.clone() });
        }
        let mut f = Field { w: &mut *cx.edits, mobs: &mut *cx.mobs, ride: cx.vehicle, me: cx.id, players: &mut *cx.others, out, cmds: &mut cx.cmds };
        shoot::strike(&mut f, &bodies, &hit, mode.damage, eye, now, &mut arms.heard);
        if hit.mob.is_some() {
            // 前一发打死的，后一发穿过去
            bodies.retain(|b| f.alive(b.id));
        }
    }
}
