//! 搬起、放下、摞、掉在旁边（openspec 变更 carryon-logic，design.md D6）。
//!
//! 照 Carry On 2.12.4 `tschipp/carryon/common/carry/PickupHandler`（`tryPickUpBlock`、`tryPickupEntity`）、`PlacementHandler`
//! （`tryPlaceBlock`、`tryPlaceEntity`、`tryStackEntity`、`placeCarried`）、`tschipp/carryon/events/CommonEvents`。
//! 改动：离多远按玩家脚底量；自定义条件、黑白名单、脚本没有移植；放下时动物叫一声、放不下时"噗"一声。

use crate::config::Common;
use crate::data::{Carry, Data};
use crate::rules::{Rules, light_enough, movable, placed_state, slowness};
use modapi::player::{GameMode, collide::Aabb, flag};
use modapi::{Actor, BlockSnapshot, Cmd, Ctx, DVec3, EntityInteract, Hit, Holder, IVec3, Identifier, Mob, MobSnap, PlayerTick, Prio, Registrar, UseItemOn, mob_flag, reg};
use std::sync::Arc;

pub fn register(r: &mut Registrar, d: Data, cfg: Arc<Common>) {
    // `CommonEvents`：`onBlockRightClick`、`onEntityRightClick` 都是最先的
    let c = cfg.clone();
    r.on::<UseItemOn>(Prio::First, move |e, ctx| click_block(e, ctx, d, &c.rules()));
    let c = cfg.clone();
    r.on::<EntityInteract>(Prio::First, move |e, ctx| click_entity(e, ctx, d, &c.rules()));
    let c = cfg.clone();
    r.on::<PlayerTick>(Prio::Normal, move |e, ctx| tick(e.actor, ctx, d, &c.rules()));
    r.hands_busy(move |p| d.hands(p, *cfg.hit_while_carrying.get()));
}

/// `PickupHandler#canCarryGeneral`：两手空着、按着搬运键、不是旁观。
fn can_carry(who: &Actor, ctx: &Ctx, d: Data) -> bool {
    who.held.is_none() && who.offhand.is_none() && who.player.mode != GameMode::Spectator && !who.player.riding && ctx.data(Holder::Player, d.state).key_pressed
}

fn click_block(e: &mut UseItemOn, ctx: &mut Ctx, d: Data, r: &Rules) {
    let who = e.actor;
    let hit = e.hit();
    match ctx.data(Holder::Player, d.carry) {
        Carry::None => {
            if can_carry(who, ctx, d) && who.player.pos.distance(e.pos.as_dvec3() + 0.5) <= r.max_distance && movable(e.state, who.creative(), r) {
                let b = ctx.snapshot(e.pos);
                ctx.cmd(Cmd::RemoveBlock(e.pos));
                sound(ctx, reg().block(b.state).sounds[3], e.pos.as_dvec3() + 0.5, 1.0, 0.5);
                ctx.cmd(d.set_carry(Carry::Block(b)));
                swing(ctx);
                e.cancel = true;
            }
        }
        Carry::Block(b) => {
            e.cancel = true;
            place_block(who, ctx, d, b, &hit);
        }
        Carry::Entity(m) => {
            e.cancel = true;
            let replaceable = reg().state(e.state).flag(flag::REPLACEABLE);
            let to = (if replaceable { e.pos } else { e.pos + e.face }).as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            let room = Aabb::at_feet(to, m.0.width(), m.0.height());
            if ctx.no_collision(&room) && !room.intersects(&who.player.bbox()) {
                put_entity(ctx, &m.0, to, 0);
                ctx.cmd(d.set_carry(Carry::None));
                swing(ctx);
            } else {
                refuse(who, ctx);
            }
        }
    }
}

fn click_entity(e: &mut EntityInteract, ctx: &mut Ctx, d: Data, r: &Rules) {
    let (who, m) = (e.actor, e.target);
    match ctx.data(Holder::Player, d.carry) {
        Carry::None => {
            if can_carry(who, ctx, d) && m.alive() && m.invul == 0 && who.player.pos.distance(m.pos) < r.max_distance && light_enough(m, who.creative(), r) {
                let mut taken = m.clone();
                taken.leash = None;
                taken.set_down();
                ctx.cmd(Cmd::RemoveMob(m.id));
                sound(ctx, "item.armor.equip_generic", m.pos.floor() + 0.5, 1.0, 0.5);
                ctx.cmd(d.set_carry(Carry::Entity(MobSnap(Arc::new(taken)))));
                swing(ctx);
                e.cancel = true;
            }
        }
        Carry::Block(_) => {
            e.cancel = true;
            refuse(who, ctx);
        }
        Carry::Entity(c) => {
            e.cancel = true;
            let Some(top) = top_of_stack(ctx, &c.0, m, r) else { return refuse(who, ctx) };
            put_entity(ctx, &c.0, top.pos + DVec3::Y * top.height(), top.id);
            ctx.cmd(d.set_carry(Carry::None));
            sound(ctx, "entity.horse.saddle", m.pos.floor() + 0.5, 0.5, 1.5);
            swing(ctx);
        }
    }
}

/// `PlacementHandler#tryStackEntity`：`m` 能不能摞到 `on` 那一摞的最上面，能就返回最上面那只。
fn top_of_stack<'a>(ctx: &Ctx<'a>, m: &Mob, on: &Mob, r: &Rules) -> Option<&'a Mob> {
    if !r.stackable_entities {
        return None;
    }
    let mut n = 1;
    let mut below = on.on;
    while let Some(b) = ctx.entity(below).filter(|_| below != 0 && n < r.max_entity_stack_limit) {
        (below, n) = (b.on, n + 1);
    }
    let mut top = ctx.entity(on.id)?;
    while let Some(t) = ctx.first_passenger(top.id).filter(|_| n < r.max_entity_stack_limit) {
        (top, n) = (t, n + 1);
    }
    let bigger = m.width() * m.height() > top.width() * top.height();
    (n < r.max_entity_stack_limit && !(r.entity_size_matters_stacking && bigger) && top.alive()).then_some(top)
}

/// `PlacementHandler#tryPlaceBlock`：能放就发放置事件，事件取消了东西还在手上。
fn place_block(who: &Actor, ctx: &mut Ctx, d: Data, b: BlockSnapshot, hit: &Hit) {
    let sneaking = who.player.keys.shift;
    let Some((pos, fresh)) = reg().item_id(b.state).and_then(|i| ctx.placement(i, hit, who, sneaking)) else { return refuse(who, ctx) };
    let state = placed_state(b.state, fresh);
    let then = vec![d.set_carry(Carry::None), sound_cmd(reg().block(state).sounds[2], pos.as_dvec3() + 0.5, 1.0, 0.5), Cmd::Swing { offhand: false }];
    ctx.cmd(Cmd::PlaceBlock { pos, state, entity: b.entity, hit: *hit, sneaking, then, or_else: vec![refusal(who)] });
}

/// 把生物放回世界；`on` 是骑着谁（0 是没有）。
fn put_entity(ctx: &mut Ctx, m: &Mob, at: DVec3, on: u32) {
    let mut m = m.clone();
    (m.on, m.peck, m.head) = (on, m.peck.max(1), m.yaw);
    m.set(mob_flag::KEEP, true);
    let voice = &m.kind.spec().voice;
    if !voice.idle.is_empty() {
        let pitch = (ctx.random() - ctx.random()) * 0.2 + if m.baby() { 1.5 } else { 1.0 };
        sound(ctx, voice.idle, at, voice.volume, pitch);
    }
    ctx.cmd(Cmd::AddMob { mob: MobSnap(Arc::new(m)), pos: at });
}

/// `CommonEvents#onServerTick`、死的时候：该放下的放在旁边；减速跟着搬着的东西走。只在服务端做。
fn tick(who: &Actor, ctx: &mut Ctx, d: Data, r: &Rules) {
    if ctx.is_client_side() {
        return;
    }
    let old = ctx.data(Holder::Player, d.state);
    let mut now = old;
    let mut carry = ctx.data(Holder::Player, d.carry);
    if std::mem::take(&mut now.place) | !who.player.alive() && !carry.is_none() {
        place_carried(who, ctx, std::mem::take(&mut carry));
        ctx.cmd(d.set_carry(Carry::None));
    }
    now.slowness = slowness(&carry, r, who.creative());
    if now.slowness != old.slowness {
        let id = Identifier::of("carryon", "carry_slowness").expect("名字合法");
        ctx.cmd(Cmd::SetSpeedModifier { id, amount: (now.slowness != 0.0).then_some(now.slowness) });
    }
    if now != old {
        ctx.cmd(d.set_state(now));
    }
}

/// `PlacementHandler#placeCarried`、`getDeathPlacementPos`、`dropAsItem`：放在 3 格以内最近的空地上（站得住，也不和玩家、
/// 生物重叠），没有空地就掉成物品：方块一个，里面的东西各自掉出来。动物放在玩家脚下。
fn place_carried(who: &Actor, ctx: &mut Ctx, carry: Carry) {
    let b = match carry {
        Carry::None => return,
        Carry::Entity(m) => return put_entity(ctx, &m.0, who.player.pos, 0),
        Carry::Block(b) => b,
    };
    let c = who.player.pos.floor().as_ivec3();
    let mut near: Vec<IVec3> = (-3..=3).flat_map(|x| (-3..=3).flat_map(move |y| (-3..=3).map(move |z| IVec3::new(x, y, z)))).collect();
    near.sort_by_key(|d| d.length_squared());
    let around = Aabb { min: (c - 4).as_dvec3(), max: (c + 5).as_dvec3() };
    let bodies: Vec<Aabb> = ctx.entities(around).map(|m| m.bbox()).chain([who.player.bbox()]).collect();
    let spot = near.into_iter().map(|d| c + d).find(|&q| {
        let old = reg().state(ctx.block(q));
        let free = (ctx.block(q) == modapi::AIR || old.flag(flag::REPLACEABLE)) && old.fluid == 0;
        let clear = || {
            modapi::player::collide::solid_boxes(b.state).iter().all(|p| {
                let at = |i: usize| q.as_dvec3() + DVec3::new(p[i] as f64, p[i + 1] as f64, p[i + 2] as f64);
                let part = Aabb { min: at(0), max: at(3) };
                !bodies.iter().any(|a| a.intersects(&part))
            })
        };
        free && clear() && ctx.survives(b.state, q)
    });
    if let Some(pos) = spot {
        ctx.cmd(Cmd::SetBlockEntity { pos, state: b.state, entity: b.entity });
        return;
    }
    let block = reg().item_id(b.state).map(|i| modapi::Stack::new(i, 1));
    let inside = b.entity.iter().flat_map(|e| &e.items).flatten().copied();
    for s in block.into_iter().chain(inside) {
        ctx.cmd(Cmd::Drop(c, s));
    }
}

fn swing(ctx: &mut Ctx) {
    ctx.cmd(Cmd::Swing { offhand: false });
}

/// 放不下："噗"一声，东西还在手上。
fn refuse(who: &Actor, ctx: &mut Ctx) {
    ctx.cmd(refusal(who));
}

fn refusal(who: &Actor) -> Cmd {
    sound_cmd("block.lava.pop", who.player.pos.floor() + 0.5, 0.5, 0.5)
}

fn sound(ctx: &mut Ctx, name: &str, pos: DVec3, volume: f32, pitch: f32) {
    ctx.cmd(sound_cmd(name, pos, volume, pitch));
}

fn sound_cmd(name: &str, pos: DVec3, volume: f32, pitch: f32) -> Cmd {
    Cmd::PlaySound { name: Identifier::parse(name).expect("声音名合法"), pos, volume, pitch }
}
