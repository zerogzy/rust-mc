//! 权威一侧：每刻的活、打开背包、收客户端的请求。背包都在服务器上的附件 [`Store`] 里，改它的地方全走 [`Cmd::edit`]。

use crate::menu::{Fx, PackMenu, prepare};
use crate::net::{self, Ask, Tell, View};
use crate::packs::{self as bp, Look, Packs, Saved, Store, StoreKey};
use crate::work::{self, Where};
use modapi::building::sim::level::Event;
use modapi::payload::{RegisterPayloads, of};
use modapi::{
    AttachKey, AttachmentType, AttackEntity, BlockId, Cmd, DVec3, EditCx, GameMode, Holder, IVec3, ItemEntityPickupPre, LeftClickBlock, NearbyItems, Payload, PlayerTick, Prio, Registrar, Slot, TriState,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// 离地上的背包多远就关界面（`Container.stillValidBlockEntity`：8 格）。
const REACH: f64 = 8.0;
/// 身上没有开过的背包、也没开着界面时，隔几刻看一眼。
const IDLE: u64 = 10;

/// 一个玩家的：开着的界面，身上的背包。不存档，死后没有。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Session {
    #[serde(skip)]
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    open: Option<Opened>,
    /// 身上开过的背包，按升级起作用的先后。捡东西、吸东西的事件里拿不到整个物品栏，用它。
    worn: Vec<u32>,
    /// 上次挖的方块（lastMinedBlock），工具切换看它。
    last: BlockId,
    /// 所有背包的样子发给他了。
    greeted: bool,
}

struct Opened {
    revision: u32,
    menu: PackMenu,
    sent: Option<Box<View>>,
    /// 办到了客户端的第几件事、上次告诉他的是第几件。
    seq: u32,
    told: u32,
}

impl Opened {
    fn refresh_recipes(&mut self, recipes: &modapi::WorldRules, lv: &mut Packs) {
        if !self.menu.recipes.same(recipes) {
            self.revision = self.revision.wrapping_add(1);
            self.menu.set_recipes(recipes, lv);
        }
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 模组各处共用的句柄。
#[derive(Clone)]
pub struct Host {
    pub store: StoreKey,
    session: AttachKey<Session>,
    tell: Payload<Tell>,
}

impl Host {
    fn session(&self, cx: &mut EditCx) -> Session {
        if let Some(s) = cx.player.attachments.get(self.session) {
            return s.clone();
        }
        let s = Session::default();
        cx.cmds.push(Cmd::set_data(Holder::Player, self.session, s.clone()));
        s
    }

    pub fn store_of(&self, cx: &mut EditCx) -> Store {
        cx.level().server_data(self.store).clone()
    }

    /// 变了的样子发给所有人。
    fn publish(&self, lv: &mut Packs) {
        let mut ids = std::mem::take(&mut lv.changed);
        if ids.is_empty() {
            return;
        }
        ids.sort_unstable();
        ids.dedup();
        let looks: Vec<(u32, Look)> = ids.into_iter().map(|i| (i, lv.looks[i as usize].clone())).collect();
        self.tell.send_to_all_players(Tell::Looks { reset: false, looks });
    }

    /// 打开背包（BackpackItem.use、BackpackBlock.useWithoutItem）。
    pub fn open(&self, at: Where, cx: &mut EditCx) {
        let Some(mut s) = stack_at(at, cx).filter(|s| bp::is_backpack(s.id)) else { return };
        let (store, session) = (self.store_of(cx), self.session(cx));
        let mut lv = store.lock();
        let Some(pack) = lv.pack_of(&mut s) else { return };
        match at {
            Where::Block(p) => {
                cx.level().set_item(p, 0, Some(s.clone()));
            }
            w => {
                if let Some(slot) = w.slot(cx.items) {
                    *slot = Some(s.clone());
                }
            }
        }
        prepare(&mut lv, pack);
        let mut menu = PackMenu::new(at, pack);
        menu.set_recipes(&cx.edits.lv.recipes, &mut lv);
        lv.refresh_look(pack);
        let mut view = Box::new(View::new(at, pack, Saved(s), &lv, cx.items, creative(cx)));
        view.generation = menu.recipes.generation;
        session.lock().open = Some(Opened { revision: 0, menu, sent: Some(view.clone()), seq: 0, told: 0 });
        self.tell.reply(Tell::Open(view));
        self.publish(&mut lv);
    }

    /// 一个人的一刻。
    fn tick(&self, now: u64, cx: &mut EditCx) {
        let (store, session) = (self.store_of(cx), self.session(cx));
        let mut lv = store.lock();
        work::tick(now, cx.player, cx.items, &mut lv, &cx.edits.lv.recipes, &mut cx.cmds);
        let mut me = session.lock();
        self.show(&mut me, &mut lv, cx);
        me.worn = work::worn_packs(cx.items, &lv);
        self.publish(&mut lv);
    }

    /// 开着的界面：新装上的卡补上设置，变了就发；背包不在原处了关掉。
    fn show(&self, me: &mut Inner, lv: &mut Packs, cx: &mut EditCx) {
        let Some(o) = &mut me.open else { return };
        let (at, pack) = (o.menu.at, o.menu.pack);
        let near = if let Where::Block(p) = at { cx.player.pos.distance_squared(p.as_dvec3() + 0.5) <= REACH * REACH } else { true };
        let item = stack_at(at, cx);
        if !near || !cx.player.alive() || !o.menu.still_there(cx.items, item.clone()) {
            if cx.player.alive() {
                o.menu.act(crate::menu::PackAct::Close, creative(cx), cx.items, lv);
                self.effects(o, cx);
            }
            me.open = None;
            self.tell.reply(Tell::Close);
            return;
        }
        prepare(lv, pack);
        lv.refresh_look(pack);
        let Some(item) = item else { return };
        o.refresh_recipes(&cx.edits.lv.recipes, lv);
        let mut view = Box::new(View::new(at, pack, Saved(item), lv, cx.items, creative(cx)));
        view.revision = o.revision;
        view.generation = o.menu.recipes.generation;
        if o.seq != o.told || o.sent.as_ref() != Some(&view) {
            o.told = o.seq;
            o.sent = Some(view.clone());
            self.tell.reply(Tell::View { seq: o.seq, view });
        }
    }

    fn effects(&self, o: &mut Opened, cx: &mut EditCx) {
        for f in std::mem::take(&mut o.menu.fx) {
            match f {
                Fx::Throw(s) => throw(s, cx),
                Fx::Upgrade(r) => self.tell.reply(Tell::Upgrade(r)),
                Fx::Sound(name) => {
                    let pos = cx.player.pos;
                    cx.level().sound_at(pos, name, 1.0, 1.0);
                }
            }
        }
    }

    fn ask(&self, a: &Ask, cx: &mut EditCx) {
        if !cx.player.alive() || cx.player.mode == GameMode::Spectator {
            return;
        }
        let reach = |p: IVec3| (p.as_dvec3() + 0.5).distance_squared(cx.player.pos) <= REACH * REACH;
        match *a {
            Ask::Open => {
                if let Some(w) = work::first(cx.items) {
                    self.open(w, cx);
                }
            }
            Ask::Act { seq, revision, ref act } => {
                let (store, session) = (self.store_of(cx), self.session(cx));
                let mut me = session.lock();
                let Some(o) = &mut me.open else { return };
                let mut lv = store.lock();
                // 上一刻以后背包可能被拿走了
                let at = stack_at(o.menu.at, cx);
                if !o.menu.still_there(cx.items, at) {
                    return;
                }
                o.menu.enchantments = cx.edits.lv.enchantments.clone();
                o.refresh_recipes(&cx.edits.lv.recipes, &mut lv);
                if revision == o.revision || matches!(act, crate::menu::PackAct::Close | crate::menu::PackAct::Tab(_)) {
                    o.menu.act(act.clone(), creative(cx), cx.items, &mut lv);
                } else {
                    o.sent = None;
                }
                o.seq = seq;
                self.effects(o, cx);
                if *act == crate::menu::PackAct::Close {
                    me.open = None;
                }
                self.publish(&mut lv);
            }
            Ask::Interact { pos, face } if face < 6 && reach(net::cell(pos)) => {
                let store = self.store_of(cx);
                let mut lv = store.lock();
                let mut any = false;
                for at in work::worn(cx.items) {
                    let Some(mut s) = at.get(cx.items) else { continue };
                    if let Some((key, n)) = lv.interact(cx.edits, net::cell(pos), face as usize, &mut s) {
                        any = true;
                        self.say(key, if n > 0 { vec![n.to_string()] } else { vec![] });
                    }
                    if let Some(slot) = at.slot(cx.items) {
                        *slot = Some(s);
                    }
                }
                if any {
                    cx.cmds.push(Cmd::Swing { offhand: false });
                }
                self.publish(&mut lv);
            }
            Ask::Swap { pos } if reach(net::cell(pos)) => {
                let id = cx.level().get(net::cell(pos));
                let store = self.store_of(cx);
                if work::swap_key(cx.items, &mut store.lock(), id) {
                    cx.cmds.push(Cmd::Swing { offhand: false });
                }
            }
            Ask::Test(ref what) => crate::views::show(self, what, cx),
            Ask::Toggle(k) => {
                let store = self.store_of(cx);
                let mut lv = store.lock();
                if let Some((key, s)) = work::toggle(cx.items, &mut lv, k as usize) {
                    self.say(key, vec![format!("@item.sophisticatedbackpacks.{}", crate::defs::short(s.id))]);
                }
                self.publish(&mut lv);
            }
            _ => {}
        }
    }

    pub fn say(&self, key: &str, args: Vec<String>) {
        self.tell.reply(Tell::Say(key.to_string(), args));
    }
}

fn creative(cx: &EditCx) -> bool {
    cx.player.mode == GameMode::Creative
}

fn stack_at(at: Where, cx: &mut EditCx) -> Slot {
    match at {
        Where::Block(p) => cx.level().items(p).first().cloned().flatten(),
        w => w.get(cx.items),
    }
}

/// 朝看的方向扔出去（Player.drop）。
fn throw(s: modapi::Stack, cx: &mut EditCx) {
    let p = cx.player;
    let (yaw, pitch) = ((p.y_rot as f64).to_radians(), (p.x_rot as f64).to_radians());
    let pos = p.pos + DVec3::new(0.0, p.eye_height_target() as f64 - 0.3, 0.0);
    let vel = DVec3::new(-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()) * 0.3 + DVec3::Y * 0.1;
    cx.edits.lv.events.push(Event::Throw { pos, vel, stack: s });
}

/// 登记附件、消息和事件；`on_tell` 在客户端收。
pub fn register(r: &mut Registrar, on_tell: impl Fn(Tell) + Send + Sync + 'static) -> (Host, Payload<Ask>) {
    let store = r.attachment("backpacks", AttachmentType::builder(Store::default).serialize().build());
    let session = r.attachment("session", AttachmentType::builder(Session::default).build());
    let mut p = r.payloads("1");
    let tell = p.play_to_client("tell", of(net::write, net::read), on_tell);
    let host = Host { store, session, tell };
    let h = host.clone();
    let ask = p.play_to_server("ask", of(net::write, net::read), move |a: Ask, _, ctx| {
        let h = h.clone();
        ctx.cmd(Cmd::edit(move |cx| h.ask(&a, cx)));
    });

    let h = host.clone();
    r.on::<PlayerTick>(Prio::Normal, move |ev, ctx| {
        let mine = ev.actor.player.attachments.get(h.session);
        if mine.is_none_or(|s| !s.lock().greeted) {
            let h = h.clone();
            ctx.cmd(Cmd::edit(move |cx| h.greet(cx)));
        }
        let busy = mine.is_some_and(|s| {
            let s = s.lock();
            s.open.is_some() || !s.worn.is_empty()
        });
        if mine.is_some() && (busy || ev.tick % IDLE == 0) && ctx.has_data(Holder::Server, h.store) {
            let (h, now) = (h.clone(), ev.tick);
            ctx.cmd(Cmd::edit(move |cx| h.tick(now, cx)));
        }
    });

    // 磁铁、拾取升级
    let h = host.clone();
    r.on::<NearbyItems>(Prio::Normal, move |ev, ctx| {
        let Some(s) = ev.actor.player.attachments.get(h.session).filter(|s| !s.lock().worn.is_empty() && !ev.items.is_empty()) else { return };
        let (store, worn) = (ctx.data(Holder::Server, h.store), s.lock().worn.clone());
        let mut cmds = Vec::new();
        work::magnets(&worn, ev.actor.player.pos, &mut store.lock(), &mut ev.items, &mut || ctx.random(), &mut cmds);
        cmds.into_iter().for_each(|c| ctx.cmd(c));
    });
    let h = host.clone();
    r.on::<ItemEntityPickupPre>(Prio::Late, move |ev, ctx| {
        if ev.pickup_delay > 0 && ev.can_pickup != TriState::True || ev.can_pickup == TriState::False {
            return;
        }
        let Some(s) = ev.actor.player.attachments.get(h.session).filter(|s| !s.lock().worn.is_empty()) else { return };
        let store = ctx.data(Holder::Server, h.store);
        let left = work::pickup(&s.lock().worn, &mut store.lock(), ev.stack.clone());
        ev.stack.count = left;
    });

    // 工具切换：开始挖、打生物之前换好（引擎当场执行这两个事件交出的 `Cmd::Edit`）
    let h = host.clone();
    r.on::<LeftClickBlock>(Prio::Late, move |ev, ctx| {
        if ev.cancel || ev.actor.held.is_none() || !h.wears(ev.actor.player) {
            return;
        }
        let (h, id) = (h.clone(), ev.state);
        ctx.cmd(Cmd::edit(move |cx| {
            let (store, session) = (h.store_of(cx), h.session(cx));
            work::swap_for_block(cx.player, cx.items, &mut store.lock(), id, &mut session.lock().last);
        }));
    });
    let h = host.clone();
    r.on::<AttackEntity>(Prio::Late, move |ev, ctx| {
        if ev.cancel || ev.actor.held.is_none() || !h.wears(ev.actor.player) {
            return;
        }
        let h = h.clone();
        ctx.cmd(Cmd::edit(move |cx| {
            let store = h.store_of(cx);
            work::swap_for_mob(cx.items, &mut store.lock());
        }));
    });
    (host, ask)
}

impl Host {
    fn wears(&self, p: &modapi::player::Player) -> bool {
        p.attachments.get(self.session).is_some_and(|s| !s.lock().worn.is_empty())
    }

    /// 刚进世界（或者刚重生）：所有背包的样子发给他。
    fn greet(&self, cx: &mut EditCx) {
        let session = self.session(cx);
        session.lock().greeted = true;
        let store = self.store_of(cx);
        let mut lv = store.lock();
        self.publish(&mut lv);
        let looks: Vec<(u32, Look)> = lv.looks.iter().enumerate().filter(|(_, l)| **l != Look::default()).map(|(i, l)| (i as u32, l.clone())).collect();
        self.tell.reply(Tell::Looks { reset: true, looks });
    }
}
