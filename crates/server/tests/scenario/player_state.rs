//! 场景测试：本人的状态发什么（openspec 变更 player-state，`specs/player-state/spec.md`）。
//! 客户端收下以后怎样在 `crates/client/src/scenario_player_state.rs`。

use game::Game;
use game::access::EditWorld;
use glam::DVec3;
use protocol::game::chat::ClientboundSystemChat;
use protocol::game::entity::ClientboundHurtAnimation;
use protocol::game::level::{ClientboundGameEvent, GameEventType};
use protocol::game::login::{ClientCommandAction, ClientboundRespawn, ServerboundClientCommand};
use protocol::game::misc::ClientboundUpdateAttributes;
use protocol::game::player::*;
use protocol::{ClientConnection, ClientEvent, Component, GameProfile, Received};
use server::{EmbeddedHooks, Server};
use sim::Blocks;
use sim::effect::EffectFlags;
use sim::gamerules::Rule;
use sim::player::GameMode;
use sim::vitals::Effect;
use world::{AIR, BlockId};

/// 空的世界：这里不走刻，用不着方块。
#[derive(Default)]
struct Empty;

impl Blocks for Empty {
    fn block(&self, _: i32, _: i32, _: i32) -> BlockId {
        AIR
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Empty {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

pub(crate) struct Stage {
    pub(crate) g: Game,
    s: Server,
    pub(crate) c: ClientConnection,
    w: Empty,
}

impl Stage {
    /// 头一次该发的都发过了。
    pub(crate) fn new(mode: GameMode) -> Stage {
        let mut s = Stage::fresh(mode);
        s.tick();
        s
    }

    fn fresh(mode: GameMode) -> Stage {
        let g = Game::new(DVec3::new(0.5, 64.0, 0.5), mode);
        let (s, c) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
        Stage { g, s, c, w: Default::default() }
    }

    /// 收上行、发、收下行；世界不走，状态由测试自己改。
    pub(crate) fn tick(&mut self) -> Vec<Received> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        self.s.send(&mut self.g);
        self.c.tick(&mut ());
        let mut out = Vec::new();
        self.c.process(&mut out, |out: &mut Vec<Received>, e| {
            if let ClientEvent::Packet(p) = e {
                out.push(p);
            }
        });
        out
    }

    fn die(&mut self, how: &str) -> Vec<Received> {
        self.g.player.vitals.health = 0.0;
        self.g.player.vitals.dead = Some(how.into());
        self.tick()
    }

    fn ask_respawn(&mut self) -> Vec<Received> {
        self.c.send(ServerboundClientCommand { action: ClientCommandAction::PerformRespawn }).unwrap();
        self.tick()
    }
}

pub(crate) fn all<T: Clone + 'static>(list: &[Received]) -> Vec<T> {
    list.iter().filter_map(|p| p.get::<T>().cloned()).collect()
}

fn events(list: &[Received], which: GameEventType) -> Vec<f32> {
    all::<ClientboundGameEvent>(list).into_iter().filter(|e| e.event == which).map(|e| e.param).collect()
}

/// 本人状态的包有几个。
fn own(list: &[Received]) -> usize {
    all::<ClientboundSetHealth>(list).len()
        + all::<ClientboundPlayerAbilities>(list).len()
        + all::<ClientboundPlayerBody>(list).len()
        + all::<ClientboundPlayerEffects>(list).len()
        + all::<ClientboundPlayerMotion>(list).len()
        + all::<ClientboundHurtAnimation>(list).len()
        + events(list, GameEventType::ChangeGameMode).len()
}

// player-state / 血量和饥饿发给本人 / 变了才发
#[test]
fn 血量变了才发() {
    let mut s = Stage::fresh(GameMode::Survival);
    let v = &s.g.player.vitals;
    let full = ClientboundSetHealth { health: v.health, food: v.food, saturation: v.saturation };
    assert_eq!(all::<ClientboundSetHealth>(&s.tick()), [full.clone()], "头一次要发");
    assert_eq!(own(&s.tick()), 0, "没变不发");
    s.g.player.vitals.saturation -= 0.5;
    assert_eq!(own(&s.tick()), 0, "饱和度没到 0 不发");
    s.g.player.vitals.saturation = 0.0;
    assert_eq!(all::<ClientboundSetHealth>(&s.tick()), [ClientboundSetHealth { saturation: 0.0, ..full.clone() }]);
    s.g.player.vitals.health = 7.5;
    s.g.player.vitals.hurt_time = 10;
    s.g.player.vitals.hurt_dir = 90.0;
    let got = s.tick();
    assert_eq!(all::<ClientboundSetHealth>(&got)[0].health, 7.5);
    assert_eq!(all::<ClientboundHurtAnimation>(&got)[0].yaw, 90.0);
    s.g.player.vitals.hurt_time = 9;
    assert_eq!(own(&s.tick()), 0, "红晃往下数的时候不再发");
}

// player-state / 身上的状态和效果发给本人
#[test]
fn 效果按各自往下数() {
    let mut s = Stage::new(GameMode::Survival);
    s.g.player.vitals.effects = vec![(Effect::Speed, 100, 1)];
    s.g.player.vitals.flags = vec![(Effect::Speed, EffectFlags { visible: false, show_icon: true, ambient: false })];
    let want = PlayerEffect { name: Effect::Speed.name().into(), duration: 100, amplifier: 1, visible: false, show_icon: true, ambient: false };
    assert_eq!(all::<ClientboundPlayerEffects>(&s.tick()), [ClientboundPlayerEffects { effects: vec![want] }]);
    for _ in 0..60 {
        s.g.player.vitals.effects[0].1 -= 1;
        assert_eq!(own(&s.tick()), 0, "两边一样往下数，不用发");
    }
    s.g.player.vitals.effects[0].1 = 500;
    assert_eq!(all::<ClientboundPlayerEffects>(&s.tick())[0].effects[0].duration, 500, "续上了要发");
    s.g.player.vitals.effects.clear();
    assert!(all::<ClientboundPlayerEffects>(&s.tick())[0].effects.is_empty());
    s.g.player.vitals.fire = 40;
    assert!(all::<ClientboundPlayerBody>(&s.tick())[0].burning);
}

// player-state / 游戏模式和能力 / 换模式
#[test]
fn 换模式() {
    let mut s = Stage::new(GameMode::Survival);
    s.g.player.set_mode(GameMode::Creative);
    let got = s.tick();
    assert_eq!(events(&got, GameEventType::ChangeGameMode), [1.0]);
    let a = &all::<ClientboundPlayerAbilities>(&got)[0];
    assert!(a.can_fly && a.instabuild && a.invulnerable);
}

// player-state / 游戏模式和能力 / 自己开始飞、不许飞
#[test]
fn 飞行开关() {
    let mut s = Stage::new(GameMode::Creative);
    s.c.send(ServerboundPlayerAbilities { is_flying: true }).unwrap();
    let got = s.tick();
    assert!(s.g.player.flying, "创造模式能飞");
    assert!(all::<ClientboundPlayerAbilities>(&got).is_empty(), "是他自己说的，不用再告诉他");

    let mut s = Stage::new(GameMode::Survival);
    s.c.send(ServerboundPlayerAbilities { is_flying: true }).unwrap();
    let got = s.tick();
    assert!(!s.g.player.flying, "生存模式不能飞");
    assert!(!all::<ClientboundPlayerAbilities>(&got)[0].is_flying, "要叫他落下来");
}

// player-state / 击退发给本人
#[test]
fn 击退() {
    let mut s = Stage::new(GameMode::Survival);
    s.g.player.delta = DVec3::new(0.1, 0.0, 0.0);
    assert_eq!(own(&s.tick()), 0, "自己走动不发");
    for _ in 0..2 {
        s.g.player.knocked(DVec3::new(0.4, 0.4, 0.0));
        // 自己走路的人，打飞以后这一刻里 `delta` 又被盖成走了多远
        s.g.player.delta = DVec3::new(0.0, -0.08, 0.1);
        assert_eq!(all::<ClientboundPlayerMotion>(&s.tick()), [ClientboundPlayerMotion { movement: [0.4, 0.4, 0.0] }], "两次一样的也各发一次");
    }
    assert_eq!(own(&s.tick()), 0);
}

// 审查测试（vanilla-extra-thrown-potions D9）：爆炸推的加在他自己的速度上；同一刻里先推后打，推的已经算在打飞的速度里，不再说一遍
#[test]
fn 爆炸推一把() {
    let pushes = |list: &[Received]| all::<ClientboundPlayerPush>(list).iter().map(|p| p.movement).collect::<Vec<_>>();
    let mut s = Stage::new(GameMode::Survival);
    s.g.player.push(DVec3::X * 0.5);
    s.g.player.push(DVec3::Y * 0.25);
    let got = s.tick();
    assert_eq!((pushes(&got), all::<ClientboundPlayerMotion>(&got).len()), (vec![[0.5, 0.25, 0.0]], 0), "两次加在一起，不换掉速度");
    assert_eq!(pushes(&s.tick()), Vec::<[f64; 3]>::new(), "说过的不再说");

    s.g.player.push(DVec3::X * 0.5);
    s.g.player.knocked(DVec3::new(0.75, 0.5, 0.0));
    let got = s.tick();
    assert_eq!((pushes(&got).len(), all::<ClientboundPlayerMotion>(&got).len()), (0, 1), "先推后打：只说打飞的速度");

    s.g.player.knocked(DVec3::new(0.75, 0.5, 0.0));
    s.g.player.push(DVec3::Z * 0.5);
    let got = s.tick();
    assert_eq!((pushes(&got), all::<ClientboundPlayerMotion>(&got).len()), (vec![[0.0, 0.0, 0.5]], 1), "先打后推：两样都说");
}

// player-state / 死亡 / 被生物打死、规则关着、进来时已经死了
#[test]
fn 死亡消息() {
    let mut s = Stage::new(GameMode::Survival);
    let got = s.die("death.attack.mob:zombie");
    let want = Component::Translatable {
        key: "death.attack.mob".into(),
        args: vec![Component::literal(s.g.name_of(s.g.id)), Component::Translatable { key: "entity.minecraft.zombie".into(), args: vec![] }],
    };
    assert_eq!(all::<ClientboundPlayerCombatKill>(&got)[0].message, want);
    assert_eq!(all::<ClientboundSystemChat>(&got).into_iter().map(|c| c.content).collect::<Vec<_>>(), [want], "聊天栏里说给所有人");
    let again = s.tick();
    assert!(all::<ClientboundPlayerCombatKill>(&again).is_empty() && all::<ClientboundSystemChat>(&again).is_empty(), "只说一次");

    let mut s = Stage::new(GameMode::Survival);
    s.g.lv.game_rules.set(Rule::SHOW_DEATH_MESSAGES, 0);
    let got = s.die("death.attack.drown");
    assert_eq!(all::<ClientboundPlayerCombatKill>(&got)[0].message, Component::literal(""));
    assert!(all::<ClientboundSystemChat>(&got).is_empty());

    let mut s = Stage::fresh(GameMode::Survival);
    let got = s.die("death.attack.drown");
    assert_eq!(all::<ClientboundPlayerCombatKill>(&got).len(), 1, "死着进来的也要有死亡界面");
    assert!(all::<ClientboundSystemChat>(&got).is_empty(), "不是刚死的，不再说一遍");
}

// player-state / 重生 / 点重生、活着时要重生
#[test]
fn 重生() {
    let mut s = Stage::new(GameMode::Survival);
    s.g.player.vitals.health = 5.0;
    let got = s.ask_respawn();
    assert_eq!(s.g.player.vitals.health, 5.0, "活着不理");
    assert!(all::<ClientboundRespawn>(&got).is_empty());

    s.die("death.attack.drown");
    let got = s.ask_respawn();
    assert!(s.g.player.alive());
    assert_eq!(all::<ClientboundRespawn>(&got).len(), 1);
    assert_eq!(all::<ClientboundSetHealth>(&got)[0].health, s.g.player.vitals.health, "新身体的血量");
    let (r, h) = (got.iter().position(|p| p.get::<ClientboundRespawn>().is_some()), got.iter().position(|p| p.get::<ClientboundSetHealth>().is_some()));
    assert!(r < h, "先换身体再写血量");

    // 重生的包里也说世界是不是超平坦，客户端的天空和雾要用
    assert!(!all::<ClientboundRespawn>(&got)[0].common_player_spawn_info.is_flat);
    s.g.lv.flat = true;
    s.die("death.attack.drown");
    assert!(all::<ClientboundRespawn>(&s.ask_respawn())[0].common_player_spawn_info.is_flat);
}

/// 不是主世界的一个维度。
fn cave() -> world::Identifier {
    world::Identifier::parse("rmc_test:cave").expect("合法的名字")
}

// levels / 世界知道自己的维度 / 发出去的维度
#[test]
fn 出生信息里是世界的维度() {
    let mut lv = sim::level::Level::new(1);
    lv.dimension = cave();
    let p = sim::player::Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    assert_eq!(server::sync::own::spawn_info(&p, &lv).dimension, cave(), "出生信息里的维度应是他所在世界的");
}

// levels / 世界知道自己的维度（需求正文：`respawn` 里的维度是玩家所在世界的）
#[test]
fn 重生的包里是世界的维度() {
    let mut s = Stage::new(GameMode::Survival);
    s.g.lv.dimension = cave();
    s.die("death.attack.drown");
    let got = all::<ClientboundRespawn>(&s.ask_respawn());
    assert_eq!(got.len(), 1, "前提：重生了一次");
    assert_eq!(got[0].common_player_spawn_info.dimension, cave(), "`respawn` 里的维度应是他所在世界的");
}

// player-state / 重生 / 立即重生
#[test]
fn 立即重生的规则() {
    let mut s = Stage::new(GameMode::Survival);
    s.g.lv.game_rules.set(Rule::IMMEDIATE_RESPAWN, 1);
    assert_eq!(events(&s.tick(), GameEventType::ImmediateRespawn), [1.0]);
    assert!(events(&s.tick(), GameEventType::ImmediateRespawn).is_empty());
    s.g.lv.game_rules.set(Rule::IMMEDIATE_RESPAWN, 0);
    assert_eq!(events(&s.tick(), GameEventType::ImmediateRespawn), [0.0]);
}

// player-state / 本人的属性 / 不该发的不发
#[test]
fn 不该发的属性不发() {
    use sim::attribute::GRAVITY;
    use sim::mob::types::Attribute;
    let sent = |got: &[Received]| all::<ClientboundUpdateAttributes>(got).iter().map(|u| u.attributes.len()).collect::<Vec<_>>();
    let mut s = Stage::new(GameMode::Survival);
    s.g.player.set_attribute_base(Attribute::AttackDamage, Some(9.0));
    assert_eq!(sent(&s.tick()), [0usize; 0], "只改了攻击伤害");
    s.g.player.set_attribute_base(GRAVITY, Some(0.04));
    assert_eq!(sent(&s.tick()), [1], "只发改了的那一种");
    assert_eq!(sent(&s.tick()), [0usize; 0], "没再变");
}
