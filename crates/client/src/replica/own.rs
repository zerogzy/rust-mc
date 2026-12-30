//! 本人的状态（openspec 变更 player-state）。照 26.3 `ClientPacketListener` 的 `handleSetHealth`、`handlePlayerAbilities`、
//! `handlePlayerCombatKill`、`handleRespawn`、`handleGameEvent`，和 `LocalPlayer.hurtTo`。
//!
//! 单人的 `Game::player` 就是权威的那一个，这里只取死亡、重生这些事件；连着别人的服务器时 `Game` 是影子，
//! 收到的由 [`Own::apply`] 写进影子的 `player`，界面照旧读它。

use game::body::Seat;
use glam::{DVec3, IVec3};
use protocol::game::entity::{ClientboundEntityEvent, ClientboundHurtAnimation, ClientboundSyncAttachments};
use protocol::game::level::{ClientboundGameEvent, GameEventType};
use protocol::game::login::{ClientboundLogin, ClientboundRespawn};
use protocol::game::misc::{AttributeOperation, ClientboundCooldown, ClientboundSetExperience, ClientboundUpdateAttributes};
use protocol::game::player::*;
use protocol::{Component, Received};
use server::sync::entity::{Class, wire};
use server::sync::own::permission_of;
use sim::attribute::{Attrs, numbered};
use sim::effect::EffectFlags;
use sim::hooks::Hooks;
use sim::hooks::command::PermissionLevel;
use sim::mob::attributes::{AttributeModifier, ModifierOperation};
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use std::collections::HashMap;
use world::id::Identifier;

/// 服务器乱说也不多算；再多的早就到顶速了。
const MAX_ROCKETS: i32 = 64;

pub struct Own {
    /// 自己在服务端的 `Game` 里是几号；单人是 0 号位。
    me: u32,
    /// 规则 `immediate_respawn` 开着：死了不出死亡界面。
    pub immediate_respawn: bool,
    /// 刚死，死亡界面上写的话；等界面取走。
    pub died: Option<Component>,
    /// 刚重生；等本地一侧取走。
    pub respawned: bool,
    /// 服务器说自己有几级命令权限；没说过就是没有（`LocalPlayer.permissions`）。
    pub level: PermissionLevel,

    // 影子一直照着的
    health: Option<ClientboundSetHealth>,
    xp: Option<ClientboundSetExperience>,
    body: Option<ClientboundPlayerBody>,
    effects: Option<Vec<(Effect, i32, u8, EffectFlags)>>,
    attrs: Attrs,
    can_fly: bool,
    invulnerable: bool,
    // 到了才写一次的
    new_body: bool,
    mode: Option<GameMode>,
    flying: Option<bool>,
    hurt: Option<f32>,
    motion: Option<[f64; 3]>,
    /// 还没加到身上的推力。
    push: glam::DVec3,
    attachments: Vec<ClientboundSyncAttachments>,
    /// 还没写进影子的冷却：哪一组 → 多久，后到的算数。
    cooldowns: HashMap<Identifier, i32>,
    /// 服务端知道的在不在飞。
    told_flying: bool,
}

impl Default for Own {
    fn default() -> Own {
        Own {
            me: sim::mob::PLAYER,
            immediate_respawn: false,
            died: None,
            respawned: false,
            level: PermissionLevel::All,
            health: None,
            xp: None,
            body: None,
            effects: None,
            attrs: Attrs::default(),
            can_fly: false,
            invulnerable: false,
            new_body: false,
            mode: None,
            flying: None,
            hurt: None,
            motion: None,
            push: glam::DVec3::ZERO,
            attachments: Vec::new(),
            cooldowns: HashMap::new(),
            told_flying: false,
        }
    }
}

fn mode(param: f32) -> GameMode {
    match param as i32 {
        1 => GameMode::Creative,
        3 => GameMode::Spectator,
        _ => GameMode::Survival,
    }
}

impl Own {
    /// 认不认这个包。
    /// 自己在服务端是几号。
    pub fn id(&self) -> u32 {
        self.me
    }

    /// 躺在哪张床上。
    pub fn bed(&self) -> Option<IVec3> {
        self.body.as_ref()?.bed.map(IVec3::from_array)
    }

    /// 坐在哪把椅子上。椅子还在不在、什么时候起来都由服务端看，这边只照着坐：哪一格、是不是实体用不着知道。
    pub fn seat(&self) -> Option<Seat> {
        let s = self.body.as_ref()?.seat.as_ref()?;
        let at = DVec3::from_array(s.at);
        Some(Seat { pos: at.floor().as_ivec3(), at, yaw: s.yaw, entity: None })
    }

    /// 滑翔时有几枚烟花推着。
    pub fn rockets(&self) -> usize {
        self.body.as_ref().map_or(0, |b| b.rockets.clamp(0, MAX_ROCKETS) as usize)
    }

    pub fn packet(&mut self, p: &Received) -> bool {
        if let Some(h) = p.get::<ClientboundSetHealth>() {
            self.health = Some(h.clone());
        } else if let Some(b) = p.get::<ClientboundPlayerBody>() {
            self.body = Some(b.clone());
        } else if let Some(e) = p.get::<ClientboundPlayerEffects>() {
            // 这边没有的效果（少装了模组）跳过
            let one = |e: &PlayerEffect| Some((Effect::parse(&e.name)?, e.duration, e.amplifier, EffectFlags { visible: e.visible, show_icon: e.show_icon, ambient: e.ambient }));
            self.effects = Some(e.effects.iter().filter_map(one).collect());
        } else if let Some(u) = p.get::<ClientboundUpdateAttributes>() {
            if u.entity_id != wire(Class::Player, self.me) {
                return false;
            }
            for s in &u.attributes {
                let Some(a) = numbered(s.attribute) else { continue };
                let modifiers = s.modifiers.iter().map(|m| AttributeModifier {
                    id: m.id,
                    amount: m.amount,
                    operation: match m.operation {
                        AttributeOperation::AddValue => ModifierOperation::AddValue,
                        AttributeOperation::AddMultipliedBase => ModifierOperation::AddMultipliedBase,
                        AttributeOperation::AddMultipliedTotal => ModifierOperation::AddMultipliedTotal,
                    },
                });
                self.attrs.replace(a, s.base, modifiers);
            }
        } else if let Some(a) = p.get::<ClientboundPlayerAbilities>() {
            (self.can_fly, self.invulnerable, self.flying) = (a.can_fly, a.invulnerable, Some(a.is_flying));
            self.told_flying = a.is_flying;
        } else if let Some(m) = p.get::<ClientboundPlayerMotion>() {
            // 先推的已经算在换掉的速度里了
            (self.motion, self.push) = (Some(m.movement), glam::DVec3::ZERO);
        } else if let Some(m) = p.get::<ClientboundPlayerPush>() {
            self.push += glam::DVec3::from(m.movement);
        } else if let Some(x) = p.get::<ClientboundSetExperience>() {
            self.xp = Some(x.clone());
        } else if let Some(h) = p.get::<ClientboundHurtAnimation>() {
            // 别人受伤也是这个包
            if h.id != wire(Class::Player, self.me) {
                return false;
            }
            self.hurt = Some(h.yaw);
        } else if let Some(a) = p.get::<ClientboundSyncAttachments>() {
            if a.entity_id != wire(Class::Player, self.me) {
                return false;
            }
            self.attachments.push(a.clone());
        } else if let Some(c) = p.get::<ClientboundCooldown>() {
            self.cooldowns.insert(c.cooldown_group.clone(), c.duration);
        } else if let Some(k) = p.get::<ClientboundPlayerCombatKill>() {
            self.died = Some(k.message.clone());
        } else if let Some(r) = p.get::<ClientboundRespawn>() {
            // 旧身体的都不算了，新的跟在后面
            *self = Own { me: self.me, immediate_respawn: self.immediate_respawn, level: self.level, respawned: true, new_body: true, mode: Some(mode(r.common_player_spawn_info.game_type as i32 as f32)), ..Default::default() };
        } else if let Some(l) = p.get::<ClientboundLogin>() {
            // 只看自己的编号和进来时的模式，其余的归别人
            self.me = l.player_id as u32;
            self.mode = Some(mode(l.common_player_spawn_info.game_type as i32 as f32));
            return false;
        } else if let Some(e) = p.get::<ClientboundEntityEvent>() {
            // 只认说自己权限的（`LocalPlayer.handleEntityEvent`）。受伤、死亡、爱心、吃草这些走实体状态和粒子的包，
            // 服务端不发它们的事件；别的编号照原版不理
            if let Some(level) = permission_of(e.event_id).filter(|_| e.entity_id == self.me as i32) {
                self.level = level;
            }
        } else if let Some(e) = p.get::<ClientboundGameEvent>() {
            match e.event {
                GameEventType::ChangeGameMode => self.mode = Some(mode(e.param)),
                GameEventType::ImmediateRespawn => self.immediate_respawn = e.param != 0.0,
                _ => return false,
            }
        } else {
            return false;
        }
        true
    }

    /// 影子走完一刻、收完包以后调一次：把服务端说的写进影子的玩家。位置和朝向不归这里。
    /// `hooks` 是这边自己的，附件照它认。
    pub fn apply(&mut self, p: &mut Player, hooks: &Hooks) {
        if std::mem::take(&mut self.new_body) {
            let mut new = Player::new(p.pos, p.mode);
            (new.y_rot, new.x_rot, new.previous_mode, new.left_handed) = (p.y_rot, p.x_rot, p.previous_mode, p.left_handed);
            *p = new;
        }
        self.attachments.drain(..).for_each(|a| super::player::attach(p, &a, hooks));
        std::mem::take(&mut self.cooldowns).into_iter().for_each(|(k, n)| p.cooldowns.add_group(k.to_string(), n));
        if let Some(m) = self.mode.take() {
            p.set_mode(m);
        }
        let survival = p.mode == GameMode::Survival;
        (p.wings, p.god) = (survival && self.can_fly, survival && self.invulnerable);
        if let Some(on) = self.flying.take() {
            p.flying = on;
        }
        if let Some(b) = &self.body {
            let v = &mut p.vitals;
            (v.absorption, v.air, v.frozen) = (b.absorption, b.air, b.frozen);
            // 只知道着没着火，还要烧多久是服务端的事
            v.fire = if b.burning { v.fire.max(20) } else { v.fire.min(0) };
        }
        if let Some(list) = &mut self.effects {
            p.vitals.effects = list.iter().map(|e| (e.0, e.1, e.2)).collect();
            p.vitals.flags = list.iter().filter(|e| e.3 != EffectFlags::default()).map(|e| (e.0, e.3)).collect();
            list.iter_mut().filter(|e| e.1 > 0).for_each(|e| e.1 -= 1);
        }
        if p.vitals.attrs != self.attrs {
            p.vitals.attrs = self.attrs.clone();
        }
        if let Some(h) = &self.health {
            let v = &mut p.vitals;
            (v.health, v.food, v.saturation) = (h.health, h.food, h.saturation);
            // 死了没有只看血量；死因在界面上，影子不用知道
            if h.health > 0.0 {
                v.dead = None;
            } else if v.dead.is_none() {
                v.dead = Some(String::new());
                (p.flying, p.sprinting) = (false, false);
                p.stop_using();
            }
        }
        if let Some(x) = &self.xp {
            (p.xp.progress, p.xp.level, p.xp.total) = (x.experience_progress, x.experience_level, x.total_experience);
        }
        if let Some(yaw) = self.hurt.take() {
            let v = &mut p.vitals;
            (v.hurt_time, v.hurt_len, v.hurt_dir) = (10, 0, yaw);
        }
        if let Some(m) = self.motion.take() {
            p.delta = m.into();
        }
        p.delta += std::mem::take(&mut self.push);
    }

    /// 影子自己开始飞、落下来了，要告诉服务端（`LocalPlayer.onUpdateAbilities`）。在 [`Self::apply`] 之后问。
    pub fn report(&mut self, p: &Player) -> Option<ServerboundPlayerAbilities> {
        let changed = p.alive() && self.told_flying != p.flying;
        self.told_flying = p.flying;
        changed.then_some(ServerboundPlayerAbilities { is_flying: p.flying })
    }
}
