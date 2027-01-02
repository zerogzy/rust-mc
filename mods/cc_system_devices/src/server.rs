//! 权威一侧：每个人开着哪台、手上拿着哪台，看得到什么屏幕、听得到什么声音。电脑本身在服务器上的附件 [`Computers`] 里。

use modapi::client::actions::StreamAt;
use modapi::payload::{HandlerThread, RegisterPayloads, of as codec};
use modapi::{AttachKey, AttachmentType, Cmd, DVec3, EditCx, GameMode, Holder, IVec3, Identifier, Payload, PlayerTick, Prio, Registrar};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::host::{self, Computers, Machines, Store};
use crate::net::{self, Ask, ScreenDown, Tell};
use computer::Out;

/// 物品栏里的副手。
const OFFHAND: usize = 36;
/// mp3 一块多少字节：别的消息能插在中间走。
const PART: usize = 32 * 1024;
/// 扬声器比听得见的再远多少就不发样本。
const EAR_SLACK: f64 = 8.0;

/// 一个玩家的，不存档。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Session {
    #[serde(skip)]
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    open: Option<Open>,
    /// 发过的屏幕：哪台，第几版，开没开。
    seen: BTreeMap<u32, (u64, bool)>,
    looks: Vec<(u32, u8)>,
    /// 在放的 mp3：(哪台, 播放编号) → 声音编号、上次说的位置。
    mp3: HashMap<(u32, String), (u64, StreamAt)>,
    speakers: HashMap<u32, Speaker>,
    beat: u32,
}

struct Open {
    id: u32,
    /// 口袋电脑没有。
    block: Option<IVec3>,
}

/// 听到一台电脑的扬声器放到哪了。
struct Speaker {
    key: u64,
    /// 第几段、停过几次。
    seq: u64,
    stops: u64,
    at: Option<StreamAt>,
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 模组各处共用的句柄。
#[derive(Clone)]
pub struct Host {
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

    fn opened(&self, id: u32, block: Option<IVec3>, cx: &mut EditCx) {
        let s = self.session(cx);
        let mut me = s.lock();
        me.open = Some(Open { id, block });
        // 界面刚开，屏幕重发一遍
        me.seen.remove(&id);
        self.tell.reply(Tell::Open { id, pocket: block.is_none() });
    }

    /// 右键电脑：开机、开界面。
    pub fn open_block(&self, p: IVec3, cx: &mut EditCx) {
        if let Some(id) = host::turn_on_block(cx.edits, p) {
            self.opened(id, Some(p), cx);
        }
    }

    /// 使用口袋电脑。
    pub fn open_pocket(&self, off: bool, cx: &mut EditCx) {
        let Some(all) = host::of(cx.edits) else { return };
        let i = if off { OFFHAND } else { cx.items.selected };
        let Some(s) = cx.items.slots[i].as_mut().filter(|s| host::is_pocket(s)) else { return };
        let (dimension, time) = (cx.edits.lv.dimension, cx.edits.lv.time);
        let id = all.lock().machines(cx.edits).pocket_use(s, cx.player, dimension, time);
        self.opened(id, None, cx);
    }

    /// 一个人的一刻：身上的口袋电脑走一刻，变了的屏幕、样子、声音发给他。
    fn tick(&self, cx: &mut EditCx) {
        let Some(all) = host::of(cx.edits) else { return };
        let mut g = all.lock();
        let (dimension, time) = (cx.edits.lv.dimension, cx.edits.lv.time);
        let mut looks = Vec::new();
        let mut held = Vec::new();
        for i in 0..cx.items.slots.len() {
            let Some(mut s) = cx.items.slots[i].clone().filter(host::is_pocket) else { continue };
            let m = g.machines(cx.edits);
            let id = m.pocket_tick(&mut s, cx.player, dimension, time);
            looks.push((id, m.pocket_look(&s)));
            if cx.items.slots[i] != Some(s.clone()) {
                cx.items.slots[i] = Some(s);
            }
            if i == cx.items.selected || i == OFFHAND {
                held.push(id);
            }
        }
        if g.opened().is_none() {
            return;
        }
        let session = self.session(cx);
        let me = &mut *session.lock();
        if looks != me.looks {
            me.looks.clone_from(&looks);
            self.tell.reply(Tell::Looks(looks));
        }
        let valid = |o: &Open| {
            cx.player.alive()
                && match o.block {
                    // PocketHolder.isValid：还拿在手上
                    None => held.contains(&o.id),
                    Some(p) => host::near(cx.player, p) && host::is_computer(cx.edits.get(p)) && host::unit(cx.edits, p).is_some_and(|u| u.id == Some(o.id)),
                }
        };
        if me.open.as_ref().is_some_and(|o| !valid(o)) {
            me.open = None;
            self.tell.reply(Tell::Close);
        }
        let shown: Vec<u32> = me.open.iter().map(|o| o.id).chain(held).collect();
        self.screens(me, &shown, g.opened().expect("上面看过"));
        self.sounds(me, dimension, cx.player.pos + DVec3::Y * cx.player.eye_height_target() as f64, &mut g);
    }

    /// 开着的、手上拿着的，屏幕变了就发。
    fn screens(&self, me: &mut Inner, shown: &[u32], m: &mut Machines) {
        me.seen.retain(|id, _| shown.contains(id));
        let all = m.host.shared.lock().unwrap_or_else(PoisonError::into_inner);
        for id in shown {
            let Some(o) = all.computers.get(id) else { continue };
            let now = (o.version, o.on);
            if me.seen.insert(*id, now) == Some(now) {
                continue;
            }
            // 声音、红石不发，不拷
            let out = Out { term: o.term.clone(), glyphs: o.glyphs.clone(), audio: Vec::new(), pcm: Vec::new(), label: None, ..*o };
            self.tell.reply(Tell::Screen(ScreenDown { id: *id, out }));
        }
    }

    /// 附近的电脑放的声音。
    /// - `audio.play` 的 mp3（`ChipAudioClient`）：在 `audio.setRange` 的范围里就放，出了范围停，再进来从头放；
    /// - `speaker.playAudio` 的样本（`DfpwmStream`、`SpeakerSound`）：“唱片机”那一类，16 格乘音量那么远。
    ///
    /// 位置每 5 刻看一次。音符和 `playSound` 是普通的声音，见 [`host::level_tick`]。
    fn sounds(&self, me: &mut Inner, dimension: Identifier, ear: DVec3, g: &mut Store) {
        me.beat = me.beat.wrapping_add(1);
        let update = me.beat % 5 == 0;
        // 先记下来有哪些新的，编号要另外借
        let mut keys = 0..0;
        let base = g.key();
        let Some(m) = g.opened() else { return };
        let mut next = || {
            keys.end += 1;
            base << 32 | keys.end
        };
        let shared = m.host.shared.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut live, mut on) = (Vec::new(), Vec::new());
        for (id, a) in m.alive.iter().filter(|(_, a)| a.dimension == dimension) {
            let Some(o) = shared.computers.get(id).filter(|o| o.on) else { continue };
            // AudioApi.worldPosition：所在方块的中心
            let pos = a.at.floor() + 0.5;
            let far = ear.distance(pos);
            let (volume, range) = (o.audio_volume, o.audio_range);
            // validStart：范围 1..512、音量 0..1，不然客户端不放
            let valid = (0.0..=1.0).contains(&volume) && (1.0..=512.0).contains(&range) && far <= range as f64;
            let at = StreamAt { pos: Some(pos), volume, attenuation: range };
            for p in o.audio.iter().filter(|_| valid) {
                let k = (*id, p.id.clone());
                match me.mp3.get_mut(&k) {
                    None => {
                        let key = next();
                        let n = p.bytes.chunks(PART).count();
                        for (i, b) in p.bytes.chunks(PART).enumerate() {
                            self.tell.reply(Tell::Mp3 { key, looping: p.looping, last: i + 1 == n, at, bytes: b.to_vec() });
                        }
                        me.mp3.insert(k.clone(), (key, at));
                    }
                    Some((key, was)) if update && *was != at => {
                        *was = at;
                        self.tell.reply(Tell::Move { key: *key, at });
                    }
                    Some(_) => {}
                }
                live.push(k);
            }
            on.push(*id);
            if o.pcm.is_empty() && !me.speakers.contains_key(id) {
                continue;
            }
            // 第一次听到这台：只放最新那段
            let s = me.speakers.entry(*id).or_insert_with(|| Speaker { key: next(), seq: o.pcm.iter().map(|p| p.0).max().unwrap_or(0).saturating_sub(1), stops: o.pcm_stops, at: None });
            if std::mem::replace(&mut s.stops, o.pcm_stops) != o.pcm_stops && s.at.take().is_some() {
                self.tell.reply(Tell::Stop { key: s.key });
            }
            let at = |v: f32| StreamAt { pos: Some(pos), volume: v.clamp(0.0, 1.0), attenuation: 16.0 * v.max(1.0) };
            let mut fresh: Vec<_> = o.pcm.iter().filter(|p| p.0 > s.seq).collect();
            fresh.sort_by_key(|p| p.0);
            for (seq, samples, v) in fresh {
                s.seq = *seq;
                let at = at(*v);
                if far <= at.attenuation as f64 + EAR_SLACK {
                    s.at = Some(at);
                    self.tell.reply(Tell::Pcm { key: s.key, at, samples: samples.clone() });
                }
            }
            if let Some(was) = s.at.filter(|w| update && w.pos != Some(pos)) {
                let at = StreamAt { pos: Some(pos), ..was };
                s.at = Some(at);
                self.tell.reply(Tell::Move { key: s.key, at });
            }
        }
        // 停了的、出了范围的、电脑关了拿走了的
        me.mp3.retain(|k, (key, _)| {
            let keep = live.contains(k);
            if !keep {
                self.tell.reply(Tell::Stop { key: *key });
            }
            keep
        });
        me.speakers.retain(|id, s| {
            let keep = on.contains(id);
            if !keep && s.at.is_some() {
                self.tell.reply(Tell::Stop { key: s.key });
            }
            keep
        });
    }

    fn ask(&self, a: &Ask, cx: &mut EditCx) {
        match a {
            Ask::Test(what) => crate::views::stage(self, what, cx),
            Ask::Close => self.session(cx).lock().open = None,
            Ask::Input { id, input } => {
                // 只能动自己开着的那台
                if !cx.player.alive() || cx.player.mode == GameMode::Spectator || self.session(cx).lock().open.as_ref().is_none_or(|o| o.id != *id) {
                    return;
                }
                let Some(all) = host::of(cx.edits) else { return };
                let mut g = all.lock();
                if let Some(m) = g.opened()
                    && let Some(a) = m.alive.get(id)
                {
                    input.clone().run(&m.host, *id, a.kind);
                }
            }
        }
    }
}

/// 登记附件、消息和每刻的活；`on_tell` 在客户端收。
pub fn register(r: &mut Registrar, on_tell: impl Fn(Tell) + Send + Sync + 'static) -> (Host, Payload<Ask>) {
    let computers = r.attachment("computers", AttachmentType::builder(Computers::default).build());
    let _ = host::KEY.set(computers);
    let session = r.attachment("session", AttachmentType::builder(Session::default).build());
    let mut p = r.payloads("1").executes_on(HandlerThread::Main);
    let tell = p.play_to_client("tell", codec(net::write_tell, net::read_tell), on_tell);
    let host = Host { session, tell };
    let h = host.clone();
    let ask = p.play_to_server("ask", codec(net::write_ask, net::read_ask), move |a: Ask, _, ctx| {
        let h = h.clone();
        ctx.cmd(Cmd::edit(move |cx| h.ask(&a, cx)));
    });
    r.on_level_tick(host::level_tick);
    r.on::<modapi::LevelUnload>(Prio::Normal, move |ev, _| {
        if let Some(all) = ev.level.shared.attachments.get(computers)
            && let Some(m) = all.lock().opened()
        {
            m.close_where(ev.level.dimension, |_, _| true);
        }
    });
    let h = host.clone();
    r.on::<PlayerTick>(Prio::Normal, move |_, ctx| {
        if ctx.has_data(Holder::Server, computers) {
            let h = h.clone();
            ctx.cmd(Cmd::edit(move |cx| h.tick(cx)));
        }
    });
    (host, ask)
}
