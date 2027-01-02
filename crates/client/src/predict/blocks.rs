//! 联机时玩家的手：挖、放先在自己的方块副本上做，要发的包放在 [`Predictor::out`]。照 `MultiPlayerGameMode`。
//!
//! 规则就是单人用的那一套（`game::interact`），对着副本跑一遍，只留下方块的改动；掉落物、声音、方块实体这些在一个
//! 空的 `Level` 里，做完就扔，等服务端的。

use crate::interact::{Beasts, EditWorld, Event, Hands, Interact, Takes};
use crate::inventory::Inventory;
use crate::replica::chunk::Chunks;
use ::game::interact::Dig;
use ::game::{Action, Outcome, PlayerAct, Pointed};
use glam::{DVec3, IVec3};
use protocol::AnyPacket;
use protocol::game::player::*;
use protocol::game::types::{BlockHitResult, InteractionHand};
use server::play::direction;
use server::sync::entity::{Class, wire};
use sim::Blocks;
use sim::item::Slot;
use sim::level::Level;
use sim::mob::{Tie, flag, leash};
use sim::player::Player;
use std::sync::Arc;
use world::chunks::Columns;
use world::climate::Climate;
use world::{BlockId, Column, LevelHeight};

/// 方块副本当世界看；只有在预测当中才改得动。
impl Blocks for Chunks {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        Chunks::block(self, [x, y, z])
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        Columns::column(self, x >> 4, z >> 4).is_some()
    }
    fn height(&self) -> LevelHeight {
        Chunks::height(self).unwrap_or(LevelHeight::TALL)
    }
}

/// 服务器那边的方块：自己先改了、还没确认的格子照服务器说的。
pub struct Confirmed<'a>(pub &'a Chunks);

impl Blocks for Confirmed<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.pending.known([x, y, z]).unwrap_or_else(|| Chunks::block(self.0, [x, y, z]))
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.column_loaded(x, z)
    }
    fn height(&self) -> LevelHeight {
        Blocks::height(self.0)
    }
}

impl EditWorld for Chunks {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        list.iter().fold(false, |any, &(p, id)| self.predict(p, id) | any)
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        Chunks::climate(self, x >> 4, z >> 4).unwrap_or(Climate::PLAINS)
    }
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        Columns::column(self, cx, cz)
    }
}

/// 用掉了手里的东西，服务端还没说：第几次、哪只手、快捷栏第几格、用之前、用之后。
struct Spent {
    sequence: i32,
    off: bool,
    slot: usize,
    before: Slot,
    after: Slot,
}

pub struct Predictor {
    hands: Hands,
    /// 跑规则用的空世界。
    scratch: Level,
    /// 还没确认的用掉了什么。
    spent: Vec<Spent>,
    /// 这一刻算不算潜行。
    shift: bool,
    /// 准星选生物时它们在服务器的第几刻，每刻调 [`Self::tick`] 之前填；0 = 不知道，不说。
    /// 准星在一刻里照没插值的位置选，所以是 `Entities::shown(1.0)`。
    pub seen: f64,
    /// 要发给服务端的，按先后。
    pub out: Vec<AnyPacket>,
    /// 手的事件（敲、挥手、放下），画面用；要服务端说了才算的（打开界面、上床、骑）不在里面。
    pub events: Vec<Event>,
    /// 预测时建出来的方块实体，画面要用的由调用方拿去（`BlockEntities::foresee`）。
    pub placed: Vec<(IVec3, sim::level::BlockEntity)>,
}

/// 跑规则用的空世界，是客户端这边的。
fn scratch() -> Level {
    let mut lv = Level::new(0);
    lv.client_side = true;
    lv
}

impl Default for Predictor {
    fn default() -> Self {
        let mut hands = Hands::default();
        hands.record_digs();
        Self { hands, scratch: scratch(),spent: Vec::new(), shift: false, seen: 0.0, out: Vec::new(), events: Vec::new(), placed: Vec::new() }
    }
}

impl Predictor {
    /// 一刻，在玩家走动之前：准星、点击、接着挖。`lv` 给准星和世界边界看，`b` 是画面上有的生物。
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, it: &mut Interact, p: &mut Player, shift: bool, inv: &mut Inventory, w: &mut Chunks, lv: &mut Level, b: &mut Beasts) {
        let _side = jvmbridge::predicting();
        self.settle(p, w);
        self.shift = shift;
        self.scratch.hooks = lv.hooks.clone();
        self.scratch.border = lv.border.clone();
        self.scratch.time = lv.time;
        it.input(self, p, shift, inv, w, lv, b);
        let busy = self.begin(p, inv, w, b);
        it.clicks(busy, self, p, inv, w, lv, b);
        if !busy {
            self.end(p, inv, w);
        }
    }

    /// 影子攒下的动作要发出去了。换手时服务端停下正在用的（`stopUsingItem`），两只手拿的一样时从物品栏看不出换过，所以这边也停。
    pub fn sending(&mut self, actions: &[Action], p: &mut Player) {
        if actions.iter().any(|a| matches!(a, Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, .. })) {
            self.hands.stop_eating(p);
        }
    }

    /// 裂纹画在哪、第几阶段。
    pub fn crack(&self) -> Option<(IVec3, u32)> {
        self.hands.crack()
    }

    pub fn hands(&self) -> &Hands {
        &self.hands
    }

    /// 没确认的都用掉以后，手里还剩什么：放得快时按它算，不等服务端。
    pub fn overlay(&self, inv: &Inventory) -> Inventory {
        let mut inv = inv.clone();
        for s in &self.spent {
            let slot = if s.off { &mut inv.offhand } else { &mut inv.items[s.slot] };
            // 服务端已经改过了的不再减
            if *slot == s.before {
                *slot = s.after.clone();
            }
        }
        inv
    }

    /// 确认以后换回来的方块卡住了人，退回预测时的位置（`ClientLevel.syncBlockState`）。
    fn settle(&mut self, p: &mut Player, w: &mut Chunks) {
        self.spent.retain(|s| s.sequence > w.pending.confirmed());
        for (at, id, from) in std::mem::take(&mut w.pending.corrected) {
            let base = IVec3::from(at).as_dvec3();
            let hit = sim::collide::solid_boxes(id).iter().any(|b| {
                let corner = |i: usize| DVec3::new(b[i] as f64, b[i + 1] as f64, b[i + 2] as f64) + base;
                sim::Aabb { min: corner(0), max: corner(3) }.intersects(&p.bbox())
            });
            if hit {
                p.pos = from;
                p.delta = DVec3::ZERO;
            }
        }
    }

    /// 接着吃手里的：吃完加多少由服务端说，这里只要"正用着"。
    fn begin(&mut self, p: &mut Player, inv: &Inventory, w: &mut Chunks, b: &mut Beasts) -> bool {
        let (mut me, mut inv) = (p.clone(), self.overlay(inv));
        let busy = self.hands.begin(&mut me, &mut inv, w, &mut self.scratch, b);
        (p.scoping, p.holding, p.held_for, p.guarding, p.drawing_bow) = (me.scoping, me.holding, me.held_for, me.guarding, me.drawing_bow);
        p.vitals.using = self.hands.eating.is_some() || self.hands.scoping.is_some();
        self.discard();
        busy
    }

    fn end(&mut self, p: &Player, inv: &Inventory, w: &mut Chunks) {
        self.predict(p, inv, w, |hands, p, inv, w, lv| hands.keep_digging(p, inv, w, lv));
        self.discard();
    }

    /// 在一次预测里跑 `f`。改了方块的那一步一定有带这个序号的包，所以一定等得到确认。
    fn predict<R>(&mut self, p: &Player, inv: &Inventory, w: &mut Chunks, f: impl FnOnce(&mut Hands, &mut Player, &mut Inventory, &mut Chunks, &mut Level) -> R) -> (R, i32) {
        let (mut me, before) = (p.clone(), self.overlay(inv));
        let mut after = before.clone();
        let sequence = w.pending.start(p.pos);
        let r = f(&mut self.hands, &mut me, &mut after, w, &mut self.scratch);
        w.pending.stop();
        for (act, pos, face) in self.hands.take_digs() {
            self.out.push(Arc::new(ServerboundPlayerAction {
                action: match act {
                    Dig::Start => PlayerActionAction::StartDestroyBlock,
                    Dig::Turn => PlayerActionAction::ChangeDestroyDirection,
                    Dig::Abort => PlayerActionAction::AbortDestroyBlock,
                    Dig::Stop => PlayerActionAction::StopDestroyBlock,
                },
                pos: pos.to_array(),
                direction: direction(face),
                sequence: if matches!(act, Dig::Start | Dig::Stop) { sequence } else { 0 },
            }));
        }
        let slot = before.selected;
        for (off, before, after) in [(false, before.items[slot].clone(), after.items[slot].clone()), (true, before.offhand, after.offhand)] {
            if before != after {
                self.spent.push(Spent { sequence, off, slot, before, after });
            }
        }
        (r, sequence)
    }

    /// 对着生物右键：它不理时服务端接着用手里的东西（`Minecraft.startUseItem`）。这里拿副本跑一遍，只留下正用着什么和手的事件，
    /// 东西少没少、世界改没改等服务端。返回 false = 猜不出它理不理：不是生物，或者驯服了（主人是谁不在副本里）。
    fn touch(&mut self, entity: Pointed, location: DVec3, p: &Player, inv: &Inventory, b: &mut Beasts) -> bool {
        let Pointed::Mob(id) = entity else { return false };
        if b.mobs.find(id).is_none_or(|i| b.mobs.list[i].has(flag::TAME)) {
            return false;
        }
        let (mut me, mut inv) = (p.clone(), self.overlay(inv));
        let (list, out) = (b.mobs.list.clone(), std::mem::take(&mut b.mobs.out));
        self.hands.act(Action::Interact { entity, location }, &mut me, &mut inv, &mut Chunks::default(), &mut self.scratch, b);
        (b.mobs.list, b.mobs.out) = (list, out);
        self.discard();
        true
    }

    /// 规则在空世界里留下的都不要；手的事件留下画面自己能做的，包括只看手上那件物品的界面（工程师手册、勘测结果、投影仪）。
    fn discard(&mut self) {
        let (hooks, border, time) = (self.scratch.hooks.clone(), self.scratch.border.clone(), self.scratch.time);
        self.placed.extend(self.scratch.entities.drain());
        if !self.scratch.events.is_empty() || !self.placed.is_empty() {
            self.scratch = scratch();
            (self.scratch.hooks, self.scratch.border, self.scratch.time) = (hooks, border, time);
        }
        self.events.extend(self.hands.events.drain(..).filter(|e| {
            let pages = matches!(e, Event::Manual | Event::Survey(_) | Event::Projector(_));
            pages || matches!(e, Event::Placed { .. } | Event::Hit { .. } | Event::Swing | Event::SwingOff | Event::ItemUsed | Event::ItemUsedOff | Event::ResetSwap | Event::Crumbs { .. })
        }));
    }
}

/// 线上的编号。
fn number(entity: Pointed, lv: &Level, b: &Beasts) -> Option<i32> {
    let object = |key: u32| (key != 0).then(|| wire(Class::Object, key));
    match entity {
        Pointed::Mob(id) => Some(wire(Class::Mob, id)),
        Pointed::Player(id) => Some(wire(Class::Player, id)),
        Pointed::Frame(i) => object(lv.frame_key(lv.frames.get(i)?)),
        Pointed::Stand(i) => object(lv.stands.get(i)?.key),
        // 绳结自己没有编号，说是谁拴在上面
        Pointed::Knot(p) => b.mobs.list.iter().find(|m| m.leash == Some(Tie::Post(p))).map(|m| wire(Class::Knot, m.id)),
    }
}

/// 副本里它在哪。
fn place(entity: Pointed, lv: &Level, b: &Beasts) -> Option<DVec3> {
    match entity {
        Pointed::Mob(id) => b.mobs.find(id).map(|i| b.mobs.list[i].pos),
        Pointed::Frame(i) => lv.frames.get(i).map(|f| f.pos.as_dvec3()),
        Pointed::Stand(i) => lv.stands.get(i).map(|s| s.pos),
        Pointed::Knot(p) => Some(leash::knot(p)),
        _ => None,
    }
}

impl Takes<Chunks> for Predictor {
    fn act(&mut self, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut Chunks, seen: &mut Level, b: &mut Beasts) -> Outcome {
        match a {
            // 打没打中、换到哪一格都等服务端，本地只动手
            Action::Attack { entity } => {
                if let Some(entity_id) = number(entity, seen, b) {
                    self.hands.predict_attack();
                    if matches!(entity, Pointed::Mob(_)) && self.seen > 0.0 {
                        self.out.push(Arc::new(ServerboundAttackTime { tick: self.seen as u32, partial: (self.seen.fract() * 256.0) as u8 }));
                    }
                    self.out.push(Arc::new(ServerboundAttack { entity_id }));
                }
                self.events.extend([Event::ResetSwap, Event::Swing]);
                return Outcome { instant: true, ..Outcome::default() };
            }
            // 对着玩家右键没有事可做，接着用手里的东西
            Action::Interact { entity: Pointed::Player(_), .. } => return self.act(Action::UseItem, p, inv, w, seen, b),
            Action::Interact { entity, location } => {
                if let (Some(entity_id), Some(at)) = (number(entity, seen, b), place(entity, seen, b)) {
                    self.out.push(Arc::new(ServerboundInteract { entity_id, hand: InteractionHand::MainHand, location: (location - at).to_array(), using_secondary_action: self.shift }));
                }
                if !self.touch(entity, location, p, inv, b) {
                    self.events.push(Event::Swing);
                }
                return Outcome { delay: Some(4), ..Outcome::default() };
            }
            Action::PickItemFromBlock { pos } => {
                self.out.push(Arc::new(ServerboundPickItemFromBlock { pos: pos.to_array(), include_data: false }));
                return Outcome::default();
            }
            Action::PickItemFromEntity { entity } => {
                if let Some(id) = number(entity, seen, b) {
                    self.out.push(Arc::new(ServerboundPickItemFromEntity { id, include_data: false }));
                }
                return Outcome::default();
            }
            _ => {}
        }
        let (out, sequence) = self.predict(p, inv, w, |hands, p, inv, w, lv| hands.act(a.clone(), p, inv, w, lv, b));
        match a {
            // 正挖着时不理右键，也不发
            Action::UseItemOn { hit } if out.delay.is_some() => {
                self.out.push(Arc::new(ServerboundLook { y_rot: p.y_rot, x_rot: p.x_rot }));
                let hit_result = BlockHitResult { block_pos: hit.pos.to_array(), direction: direction(hit.normal), location: hit.point.to_array(), inside: hit.inside, world_border_hit: false };
                self.out.push(Arc::new(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence }));
            }
            Action::UseItem if out.delay.is_some() => {
                self.out.push(Arc::new(ServerboundUseItem { hand: InteractionHand::MainHand, sequence, y_rot: p.y_rot, x_rot: p.x_rot }));
            }
            Action::Punch => self.out.push(Arc::new(ServerboundPunch {})),
            Action::PlayerAction { action: PlayerAct::ReleaseUseItem, .. } => {
                self.out.push(Arc::new(ServerboundPlayerAction { action: PlayerActionAction::ReleaseUseItem, pos: [0; 3], direction: direction(IVec3::NEG_Y), sequence: 0 }));
            }
            _ => {}
        }
        self.discard();
        out
    }
}
