//! 本人的状态：血量、饥饿、模式和能力、效果、受伤、死亡、重生、被打飞（openspec 变更 player-state）。
//! 照 26.3 `ServerPlayer.doTick`、`die`、`onUpdateAbilities`，`PlayerList.respawn`。别人看见的样子不在这里。

use super::entity::{Class, wire};
use game::Game;
use protocol::game::entity::{ClientboundEntityEvent, ClientboundHurtAnimation};
use protocol::game::level::{ClientboundGameEvent, GameEventType};
use protocol::game::login::{ClientboundRespawn, CommonPlayerSpawnInfo};
use protocol::game::misc::{AttributeModifier, AttributeOperation, AttributeSnapshot, ClientboundCooldown, ClientboundSetExperience, ClientboundUpdateAttributes, MAX_ATTRIBUTE_MODIFIERS};
use protocol::game::player::*;
use protocol::game::types::GameType;
use protocol::{Component, ConnectionHandle};
use sim::attribute::{Attrs, number, player_base};
use sim::text::Text;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::level::Level;
use sim::mob::attributes::ModifierOperation;
use sim::player::{GameMode, Player};
use sim::cooldown::Cooldown;
use std::borrow::Cow;
use std::collections::BTreeMap;
use world::id::Identifier;

/// 效果剩下的刻数两边各自往下数，差到这么多才重发。
const EFFECT_DRIFT: i32 = 20;

/// `entity_event` 里 0 级的编号，后面依次是 1～4 级（`EntityEvent.PERMISSION_LEVEL_ALL`）。
const PERMISSION_EVENT: u8 = 24;

/// 几级命令权限；比 4 大的算 4。
pub fn permission(level: u8) -> PermissionLevel {
    use PermissionLevel::*;
    [All, Moderators, Gamemasters, Admins, Owners][level.min(4) as usize]
}

/// 告诉 `id` 号玩家他是几级（`PlayerList.sendPlayerPermissionLevel`）。编号和 `login` 里的一样，要在 `login` 之后发。
pub fn permission_event(id: u32, level: PermissionLevel) -> ClientboundEntityEvent {
    ClientboundEntityEvent { entity_id: id as i32, event_id: PERMISSION_EVENT + level as u8 }
}

/// [`permission_event`] 的反面；别的事件是 None。
pub fn permission_of(event_id: u8) -> Option<PermissionLevel> {
    (PERMISSION_EVENT..=PERMISSION_EVENT + 4).contains(&event_id).then(|| permission(event_id - PERMISSION_EVENT))
}

#[derive(Default)]
pub struct Seen {
    /// (血量, 饥饿值, 饱和度是不是 0)
    health: Option<(f32, i32, bool)>,
    xp: Option<ClientboundSetExperience>,
    mode: Option<GameMode>,
    abilities: Option<ClientboundPlayerAbilities>,
    body: Option<ClientboundPlayerBody>,
    effects: Vec<PlayerEffect>,
    attrs: Attrs,
    immediate_respawn: bool,
    /// None = 还没比过：一进来就是死的，不算刚死。
    dead: Option<bool>,
    hurt_time: i32,
    /// `Player::knocks` 数到几了。
    knocks: Option<u32>,
    cooldowns: BTreeMap<String, Cooldown>,
    /// `Player::pushed` 发到哪了。
    pushed: Option<glam::DVec3>,
}

pub fn game_type(m: GameMode) -> GameType {
    match m {
        GameMode::Survival => GameType::Survival,
        GameMode::Creative => GameType::Creative,
        GameMode::Spectator => GameType::Spectator,
    }
}

fn abilities(p: &Player) -> ClientboundPlayerAbilities {
    ClientboundPlayerAbilities {
        invulnerable: !p.mortal(),
        is_flying: p.flying,
        can_fly: p.may_fly(),
        instabuild: p.mode == GameMode::Creative,
        flying_speed: 0.05,
        walking_speed: 0.1,
    }
}

fn effects(p: &Player) -> Vec<PlayerEffect> {
    let one = |&(e, duration, amplifier): &(sim::vitals::Effect, i32, u8)| {
        let f = p.vitals.flags.iter().find(|f| f.0 == e).map(|f| f.1).unwrap_or_default();
        PlayerEffect { name: e.name().to_string(), duration, amplifier, visible: f.visible, show_icon: f.show_icon, ambient: f.ambient }
    };
    p.vitals.effects.iter().map(one).collect()
}

fn same_effects(a: &[PlayerEffect], b: &[PlayerEffect]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            (&a.name, a.amplifier, a.visible, a.show_icon, a.ambient) == (&b.name, b.amplifier, b.visible, b.show_icon, b.ambient) && (a.duration - b.duration).abs() < EFFECT_DRIFT
        })
}

/// `now` 和上次发的 `was` 不一样的属性。
fn attributes(now: &Attrs, was: &Attrs) -> Vec<AttributeSnapshot> {
    let one = |a| {
        let modifiers = now.modifiers(a).take(MAX_ATTRIBUTE_MODIFIERS).map(|m| AttributeModifier {
            id: m.id,
            amount: m.amount,
            operation: match m.operation {
                ModifierOperation::AddValue => AttributeOperation::AddValue,
                ModifierOperation::AddMultipliedBase => AttributeOperation::AddMultipliedBase,
                ModifierOperation::AddMultipliedTotal => AttributeOperation::AddMultipliedTotal,
            },
        });
        Some(AttributeSnapshot { attribute: number(a)?, base: now.base(a).unwrap_or(player_base(a)), modifiers: modifiers.collect() })
    };
    now.differs(was).into_iter().filter_map(one).collect()
}

/// 死亡消息。`dead` 是 `Vitals::dead`：语言键，冒号后面是谁打死的（生物种类；`@` 开头是玩家名，`=` 开头是名字本身，
/// `~` 开头是文字组件）。
pub fn death_message(dead: &str, victim: &str) -> Component {
    let (key, who) = dead.split_once(':').unwrap_or((dead, ""));
    let mut args = vec![Component::literal(victim)];
    if let Some(name) = who.strip_prefix(['@', '=']) {
        args.push(Component::literal(name));
    } else if let Some(json) = who.strip_prefix('~') {
        args.push(crate::chat::component(&serde_json::from_str::<Text>(json).unwrap_or_default()));
    } else if !who.is_empty() {
        let (ns, path) = who.split_once(':').unwrap_or(("minecraft", who));
        args.push(Component::Translatable { key: Cow::Owned(format!("entity.{ns}.{}", path.replace('/', "."))), args: Vec::new() });
    }
    Component::Translatable { key: Cow::Owned(key.to_string()), args }
}

/// `login`、`respawn` 里那几项，模式照 `p` 的。`lv` = 他在的世界。
pub fn spawn_info(p: &Player, lv: &Level) -> CommonPlayerSpawnInfo {
    spawn_info_as(p.mode, p.previous_mode, lv)
}

/// 同 [`spawn_info`]，身体还没建好时用。
pub(crate) fn spawn_info_as(mode: GameMode, previous: Option<GameMode>, lv: &Level) -> CommonPlayerSpawnInfo {
    CommonPlayerSpawnInfo {
        dimension_type: lv.kind.id,
        dimension: lv.dimension,
        seed: 0,
        game_type: game_type(mode),
        previous_game_type: previous.map(game_type),
        is_debug: false,
        is_flat: lv.flat,
        last_death_location: None,
        portal_cooldown: 0,
        sea_level: 63,
    }
}

impl Seen {
    /// 他自己开始飞、落下来了（`ServerboundPlayerAbilities`）：他那边已经是这样，不用再告诉他。
    pub fn told_flying(&mut self, flying: bool) {
        if let Some(a) = &mut self.abilities {
            a.is_flying = flying;
        }
    }

    /// 和 `me` 的身体比，不一样的发给他。他刚死时返回要在聊天栏里说给所有人的那句话。
    pub fn send(&mut self, game: &Game, me: u32, to: &ConnectionHandle, ticked: bool) -> Option<Component> {
        let p = game.body_of(me)?;
        let v = &p.vitals;
        // 发不出去的已经断了，下一刻会收到他离开的事件；下同
        let dead = !p.alive();
        if self.dead == Some(true) && !dead {
            let _ = to.send(ClientboundRespawn { common_player_spawn_info: spawn_info(p, &game.lv), data_to_keep: 0 });
            // 他那边是新的身体，全部重发；模式在重生的包里了
            *self = Seen { mode: Some(p.mode), immediate_respawn: self.immediate_respawn, ..Default::default() };
        }
        let event = |event, param| _ = to.send(ClientboundGameEvent { event, param });
        let immediate = game.lv.game_rules.on(Rule::IMMEDIATE_RESPAWN);
        if self.immediate_respawn != immediate {
            self.immediate_respawn = immediate;
            event(GameEventType::ImmediateRespawn, immediate as i32 as f32);
        }
        // 进来时的模式在 `login` 里，不另发
        if self.mode.replace(p.mode).is_some_and(|m| m != p.mode) {
            event(GameEventType::ChangeGameMode, game_type(p.mode) as i32 as f32);
        }
        let a = abilities(p);
        if self.abilities.as_ref() != Some(&a) {
            let _ = to.send(a.clone());
            self.abilities = Some(a);
        }
        let (sleep, seat) = if game.id == me { (game.sleep, game.seat) } else { game.others.iter().find(|o| o.id == me).map_or((None, None), |o| (o.sleep, o.seat)) };
        let seat = seat.map(|s| PlayerSeat { at: s.at.to_array(), yaw: s.yaw });
        let bed = sleep.map(|(head, _)| head.to_array());
        let body = ClientboundPlayerBody { absorption: v.absorption, air: v.air, frozen: v.frozen, burning: v.fire > 0, rockets: p.boost as i32, bed, seat };
        if self.body.as_ref() != Some(&body) {
            let _ = to.send(body.clone());
            self.body = Some(body);
        }
        if ticked {
            self.effects.iter_mut().filter(|e| e.duration > 0).for_each(|e| e.duration -= 1);
        }
        let list = effects(p);
        if !same_effects(&self.effects, &list) {
            let _ = to.send(ClientboundPlayerEffects { effects: list.clone() });
            self.effects = list;
        }
        // 在血量前面：上限先到
        if self.attrs != v.attrs {
            let attributes = attributes(&v.attrs, &self.attrs);
            self.attrs = v.attrs.clone();
            if !attributes.is_empty() {
                let _ = to.send(ClientboundUpdateAttributes { entity_id: wire(Class::Player, me), attributes });
            }
        }
        let health = (v.health, v.food, v.saturation == 0.0);
        if self.health != Some(health) {
            self.health = Some(health);
            let _ = to.send(ClientboundSetHealth { health: v.health, food: v.food, saturation: v.saturation });
        }
        if v.hurt_time > self.hurt_time {
            let _ = to.send(ClientboundHurtAnimation { id: wire(Class::Player, me), yaw: v.hurt_dir });
        }
        // 原版只看总数；命令能只改等级，本项目一起看
        let x = &p.xp;
        let xp = ClientboundSetExperience { experience_progress: x.progress, experience_level: x.level, total_experience: x.total };
        if self.xp.as_ref() != Some(&xp) {
            let _ = to.send(xp.clone());
            self.xp = Some(xp);
        }
        self.hurt_time = v.hurt_time;
        self.cooldowns(p, to);
        if self.knocks.is_some_and(|n| n != p.knocks) {
            let _ = to.send(ClientboundPlayerMotion { movement: p.knock.to_array() });
            self.pushed = Some(p.knock_pushed);
        }
        self.knocks = Some(p.knocks);
        if let Some(push) = self.pushed.map(|v| p.pushed - v).filter(|v| *v != glam::DVec3::ZERO) {
            let _ = to.send(ClientboundPlayerPush { movement: push.to_array() });
        }
        self.pushed = Some(p.pushed);
        let before = self.dead.replace(dead);
        let key = v.dead.as_deref().filter(|_| before != Some(true))?;
        let show = game.lv.game_rules.on(Rule::SHOW_DEATH_MESSAGES);
        let message = if show { death_message(key, game.name_of(me)) } else { Component::literal("") };
        let _ = to.send(ClientboundPlayerCombatKill { player_id: wire(Class::Player, me),message: message.clone() });
        (show && before == Some(false)).then_some(message)
    }

    /// 开始、换了、结束的冷却各发一个（`ServerItemCooldowns`）；时长照原来的，不是还剩多少。
    fn cooldowns(&mut self, p: &Player, to: &ConnectionHandle) {
        let now = p.cooldowns.groups();
        if self.cooldowns == *now {
            return;
        }
        let ended = self.cooldowns.keys().filter(|k| !now.contains_key(*k)).map(|k| (k, 0));
        let started = now.iter().filter(|(k, c)| self.cooldowns.get(*k) != Some(c)).map(|(k, c)| (k, c.end - c.start));
        for (k, duration) in ended.chain(started) {
            if let Some(cooldown_group) = Identifier::try_parse(k) {
                let _ = to.send(ClientboundCooldown { cooldown_group, duration });
            }
        }
        self.cooldowns = now.clone();
    }
}
