//! 玩家动手的上行包：挖、放、用、挥空、选取。翻译成 [`Action`]，和聊天、命令排同一条队（openspec 变更 prediction-blocks）。
//! 照 `ServerGamePacketListenerImpl.handlePlayerAction`、`handleUseItemOn`、`handleUseItem`。

use crate::chat::Request;
use game::interact::Dig;
use crate::sync::entity::{Class, unwire};
use game::{Action, PlayerAct, Pointed};
use glam::{DVec3, IVec3};
use protocol::game::block::ClientboundBlockChangedAck;
use protocol::game::login::{ClientboundLogin, CommonPlayerSpawnInfo};
use protocol::game::player::*;
use protocol::game::types::{Direction, GameType, InteractionHand};
use protocol::{Component, ConnectionHandle, Received};
use sim::collide::{BlockHit, cast};
use sim::{Aabb, Blocks};
use sim::mob::{Tie, leash};
use sim::player::{GameMode, Player};
use world::id::Identifier;

/// 方块够得着的距离放宽多少（`isWithinBlockInteractionRange(pos, 1.0)`）。
const SLACK: f64 = 1.0;
/// 实体的放宽多少（`isWithinEntityInteractionRange(bounds, 3.0)`）。
const ENTITY_SLACK: f64 = 3.0;
/// 点中的那一点离方块中心最多多远。
const LIMIT: f64 = 1.000_000_1;

/// 进世界时的 `login`（`PlayerList.placeNewPlayer`）。
pub(crate) fn login(id: u32, mode: GameMode, hardcore: bool, max_players: i32, chunk_radius: i32, simulation_distance: i32, online_mode: bool) -> ClientboundLogin {
    let overworld = Identifier::parse("minecraft:overworld").expect("写死的名字");
    ClientboundLogin {
        player_id: id as i32,
        hardcore,
        levels: vec![overworld],
        max_players,
        chunk_radius,
        simulation_distance,
        reduced_debug_info: false,
        show_death_screen: true,
        do_limited_crafting: false,
        common_player_spawn_info: CommonPlayerSpawnInfo {
            dimension_type: overworld,
            dimension: overworld,
            seed: 0,
            game_type: match mode {
                GameMode::Survival => GameType::Survival,
                GameMode::Creative => GameType::Creative,
                GameMode::Spectator => GameType::Spectator,
            },
            previous_game_type: None,
            is_debug: false,
            is_flat: false,
            last_death_location: None,
            portal_cooldown: 0,
            sea_level: 63,
        },
        online_mode,
        enforces_secure_chat: false,
    }
}

pub fn normal(d: Direction) -> IVec3 {
    match d {
        Direction::Down => IVec3::NEG_Y,
        Direction::Up => IVec3::Y,
        Direction::North => IVec3::NEG_Z,
        Direction::South => IVec3::Z,
        Direction::West => IVec3::NEG_X,
        Direction::East => IVec3::X,
    }
}

/// [`normal`] 的反面。
pub fn direction(n: IVec3) -> Direction {
    match n.signum().to_array() {
        [0, 1, 0] => Direction::Up,
        [0, 0, -1] => Direction::North,
        [0, 0, 1] => Direction::South,
        [-1, 0, 0] => Direction::West,
        [1, 0, 0] => Direction::East,
        _ => Direction::Down,
    }
}

/// 不是这一类的返回 None；序号、数字不对的是断开的原因。
pub fn read(packet: &Received) -> Option<Result<Vec<Request>, Component>> {
    let act = |action| Request::Action { action, sequence: None };
    let (list, sequence) = if let Some(p) = packet.get::<ServerboundPlayerAction>() {
        let dig = match p.action {
            PlayerActionAction::StartDestroyBlock => Dig::Start,
            PlayerActionAction::ChangeDestroyDirection => Dig::Turn,
            PlayerActionAction::AbortDestroyBlock => Dig::Abort,
            PlayerActionAction::StopDestroyBlock => Dig::Stop,
            PlayerActionAction::ReleaseUseItem => {
                return Some(Ok(vec![act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO })]));
            }
            _ => return None,
        };
        let sequence = (dig != Dig::Turn).then_some(p.sequence);
        (vec![Request::Action { action: Action::Dig { act: dig, pos: p.pos.into(), face: normal(p.direction) }, sequence }], p.sequence)
    } else if let Some(p) = packet.get::<ServerboundUseItemOn>() {
        let h = &p.hit_result;
        let (pos, point) = (IVec3::from(h.block_pos), DVec3::from(h.location));
        // 不是有限数的在这里也过不去
        let near = (point - (pos.as_dvec3() + 0.5)).abs().max_element() < LIMIT;
        // 两只手在引擎里一次做完，所以副手的只确认
        if p.hand == InteractionHand::OffHand || !near || !point.is_finite() {
            (vec![Request::Ack(p.sequence)], p.sequence)
        } else {
            let hit = BlockHit { pos, normal: normal(h.direction), point, inside: h.inside };
            (vec![Request::Action { action: Action::UseItemOn { hit }, sequence: Some(p.sequence) }], p.sequence)
        }
    } else if let Some(p) = packet.get::<ServerboundUseItem>() {
        if p.hand == InteractionHand::OffHand {
            (vec![Request::Ack(p.sequence)], p.sequence)
        } else {
            (vec![Request::Look { y_rot: p.y_rot, x_rot: p.x_rot }, Request::Action { action: Action::UseItem, sequence: Some(p.sequence) }], p.sequence)
        }
    } else if let Some(p) = packet.get::<ServerboundLook>() {
        (vec![Request::Look { y_rot: p.y_rot, x_rot: p.x_rot }], 0)
    } else if packet.get::<ServerboundPunch>().is_some() {
        (vec![act(Action::Punch)], 0)
    } else if let Some(p) = packet.get::<ServerboundAttackTime>() {
        (vec![Request::Aimed(p.tick as f64 + p.partial as f64 / 256.0)], 0)
    } else if let Some(p) = packet.get::<ServerboundAttack>() {
        (pointed(p.entity_id).map(|entity| act(Action::Attack { entity })).into_iter().collect(), 0)
    } else if let Some(p) = packet.get::<ServerboundInteract>() {
        let location = DVec3::from(p.location);
        let entity = pointed(p.entity_id).filter(|_| p.hand == InteractionHand::MainHand && location.is_finite());
        (entity.map(|entity| act(Action::Interact { entity, location })).into_iter().collect(), 0)
    } else if let Some(p) = packet.get::<ServerboundPickItemFromEntity>() {
        (pointed(p.id).map(|entity| act(Action::PickItemFromEntity { entity })).into_iter().collect(), 0)
    } else {
        let p = packet.get::<ServerboundPickItemFromBlock>()?;
        (vec![act(Action::PickItemFromBlock { pos: p.pos.into() })], 0)
    };
    if sequence < 0 || list.iter().any(|r| matches!(r, Request::Look { y_rot, x_rot } if !(y_rot.is_finite() && x_rot.is_finite()))) {
        return Some(Err(Component::translatable("multiplayer.disconnect.invalid_packet")));
    }
    Some(Ok(list))
}

/// 线上的编号指着谁；掉落物点不着，`interaction` 由准星判断（`game::click_thing`）。物件、奶桶、绳结里先放编号，
/// 到 [`thing`] 里才看得到是哪一个。
fn pointed(id: i32) -> Option<Pointed> {
    match unwire(id) {
        (Class::Mob, id) => Some(Pointed::Mob(id)),
        (Class::Player, id) => Some(Pointed::Player(id)),
        (Class::Object, key) => Some(Pointed::Frame(key as usize)),
        (Class::Shot, id) => Some(Pointed::Pail(id as usize)),
        (Class::Knot, mob) => Some(Pointed::Knot(IVec3::new(mob as i32, 0, 0))),
        (Class::Drop | Class::Display, _) => None,
    }
}

/// [`pointed`] 里的编号换成第几个展示框、盔甲架、奶桶，哪根柱子上的绳结。飞着的东西也在奶桶那一类里，点不着。
fn thing(g: &game::Game, entity: Pointed) -> Option<Pointed> {
    match entity {
        Pointed::Frame(0) | Pointed::Pail(0) => None,
        Pointed::Frame(key) => {
            let key = key as u32;
            let frame = g.lv.frames.iter().position(|f| g.lv.frame_key(f) == key).map(Pointed::Frame);
            frame.or_else(|| g.lv.stands.iter().position(|s| s.key == key).map(Pointed::Stand))
        }
        Pointed::Pail(id) => g.mobs.pails.iter().position(|p| p.id == id as u32).map(Pointed::Pail),
        Pointed::Knot(mob) => match g.mobs.list[g.mobs.find(mob.x as u32)?].leash {
            Some(Tie::Post(p)) => Some(Pointed::Knot(p)),
            _ => None,
        },
        _ => Some(entity),
    }
}

/// 照 `ServerPlayer.absSnapRotationTo`。
pub fn look(p: &mut Player, y_rot: f32, x_rot: f32) {
    // 和现在的差一圈以内：画面和别处按差值算，不能突然多转几圈
    p.y_rot += (y_rot - p.y_rot + 180.0).rem_euclid(360.0) - 180.0;
    p.x_rot = x_rot.clamp(-90.0, 90.0);
}

/// 这个动作做不做：活着、醒着、够得着。指着实体的那一点在包里是相对它的，这里换成世界里的。
///
/// `seen` = 画面上的生物在第几刻，0 = 没说。打生物照那一刻的位置查，另外查视线（原版只在客户端查；
/// openspec 变更 lag-compensation）。
pub fn accept(g: &game::Game, mut a: Action, seen: f64, w: &impl Blocks) -> Option<Action> {
    let p = &g.player;
    if !p.alive() || g.sleep.is_some() {
        return None;
    }
    if let Action::Attack { entity } | Action::PickItemFromEntity { entity } | Action::Interact { entity, .. } = &mut a {
        *entity = thing(g, *entity)?;
    }
    let near = match &mut a {
        Action::Dig { act: Dig::Abort, .. } => true,
        Action::Dig { pos, .. } | Action::PickItemFromBlock { pos } => in_reach(p, *pos),
        Action::UseItemOn { hit } => in_reach(p, hit.pos),
        Action::Attack { entity: Pointed::Mob(id) } => body(g, Pointed::Mob(*id)).is_some_and(|(_, now)| {
            let b = g.past.seen_by(g.id, seen).and_then(|then| then.of(*id)).unwrap_or(now);
            touches(p, &b) && sees(p, &b, w)
        }),
        Action::Attack { entity } | Action::PickItemFromEntity { entity } => body(g, *entity).is_some_and(|(_, b)| touches(p, &b)),
        Action::Interact { entity, location } => body(g, *entity).is_some_and(|(at, b)| {
            *location += at;
            touches(p, &b)
        }),
        _ => true,
    };
    near.then_some(a)
}

/// 一个实体在哪、多大。
fn body(g: &game::Game, entity: Pointed) -> Option<(DVec3, Aabb)> {
    match entity {
        Pointed::Mob(id) => g.mobs.find(id).map(|i| (g.mobs.list[i].pos, g.mobs.list[i].bbox())),
        Pointed::Player(id) => g.body_of(id).map(|p| (p.pos, p.bbox())),
        Pointed::Frame(i) => g.lv.frames.get(i).map(|f| (f.pos.as_dvec3(), f.bbox())),
        Pointed::Stand(i) => g.lv.stands.get(i).map(|s| (s.pos, s.bbox())),
        Pointed::Pail(i) => g.mobs.pails.get(i).map(|p| (p.pos, p.bbox())),
        Pointed::Knot(p) => Some((leash::knot(p), leash::knot_box(p))),
        _ => None,
    }
}

/// 照 `Player.isWithinEntityInteractionRange`。
fn touches(p: &Player, b: &Aabb) -> bool {
    let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
    eye.distance_squared(eye.clamp(b.min, b.max)) < (p.entity_range() + ENTITY_SLACK).powi(2)
}

/// 眼睛看不看得到它的一部分：最近的一点、中心、八个角（往里收一点）有一处没被挡住就算。
fn sees(p: &Player, b: &Aabb, w: &impl Blocks) -> bool {
    let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
    let (mid, half) = (b.center(), (b.max - b.min) * 0.45);
    let corners = (0..8).map(|i| mid + half * DVec3::new((i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2) as f64).map(|k| k * 2.0 - 1.0));
    [eye.clamp(b.min, b.max), mid].into_iter().chain(corners).any(|to| cast(w, eye, to, |_, _| false).is_none())
}

/// 照 `Player.isWithinBlockInteractionRange`：眼睛到这一格最近的地方。
fn in_reach(p: &Player, pos: IVec3) -> bool {
    let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
    // 先换成小数再加减：离谱的坐标会溢出
    let min = pos.as_dvec3();
    let nearest = eye.clamp(min, min + 1.0);
    eye.distance_squared(nearest) < (p.block_range() + SLACK).powi(2)
}

/// 处理过的序号，等这一刻的方块改动发完再确认（`ackBlockChangesUpTo`）。
#[derive(Default)]
pub struct Acks(Option<i32>);

impl Acks {
    pub fn up_to(&mut self, sequence: i32) {
        self.0 = self.0.max(Some(sequence));
    }

    pub fn send(&mut self, to: &ConnectionHandle) {
        if let Some(sequence) = self.0.take() {
            // 发不出去的已经断了
            let _ = to.send(ClientboundBlockChangedAck { sequence });
        }
    }
}
