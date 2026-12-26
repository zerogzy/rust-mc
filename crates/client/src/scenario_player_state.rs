//! 场景测试：本人的状态收下以后怎样（openspec 变更 player-state，`specs/player-state/spec.md`）。
//! 发什么在 `crates/server/tests/scenario/player_state.rs`。

use crate::camera::Controller;
use crate::game::Game;
use crate::replica::{Local, Replica};
use crate::testkit::Flat;
use glam::DVec3;
use protocol::game::entity::ClientboundHurtAnimation;
use protocol::game::login::ClientboundLogin;
use protocol::{Component, GameProfile};
use server::sync::entity::{Class, wire};
use sim::effect::EffectFlags;
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use world::id::Identifier;

/// 服务端的 `Game`，和一份只由包更新的影子。
struct Remote {
    game: Game,
    shadow: Game,
    local: Local,
    replica: Replica,
    w: Flat,
}

impl Remote {
    fn new() -> Remote {
        let game = || Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let mut r = Remote { game: game(), shadow: game(), local: Local::new(GameProfile::offline("Player")).unwrap(), replica: Replica::default(), w: Flat::default() };
        r.tick();
        r
    }

    fn tick(&mut self) {
        self.local.receive(&mut self.game, &mut self.w);
        // 世界不走，效果照 `Vitals` 每刻往下数一
        self.game.player.vitals.effects.iter_mut().for_each(|e| e.1 -= 1);
        self.local.ticked(&mut self.game, &mut Default::default(), &self.w, &mut self.replica);
        self.local.shadow(&mut self.shadow, &mut self.replica);
        assert!(self.replica.unknown.is_empty(), "有没人认的包：{:?}", self.replica.unknown);
    }

    fn same(&self) {
        let (a, b) = (&self.game.player, &self.shadow.player);
        assert_eq!((a.vitals.health, a.vitals.food, a.vitals.absorption, a.vitals.air, a.vitals.frozen), (b.vitals.health, b.vitals.food, b.vitals.absorption, b.vitals.air, b.vitals.frozen));
        assert_eq!((a.mode, a.flying, a.may_fly(), a.mortal(), a.alive()), (b.mode, b.flying, b.may_fly(), b.mortal(), b.alive()));
        assert_eq!((a.xp.level, a.xp.progress, a.xp.total), (b.xp.level, b.xp.progress, b.xp.total));
        assert_eq!((&a.vitals.effects,&a.vitals.flags), (&b.vitals.effects, &b.vitals.flags));
    }
}

// player-state / 影子玩家照收到的状态 / 和服务端一样
#[test]
fn 影子和服务端一样() {
    let mut r = Remote::new();
    r.same();
    let p = &mut r.game.player;
    (p.vitals.health, p.vitals.food, p.vitals.absorption, p.vitals.air, p.vitals.frozen) = (6.5, 11, 4.0, 120, 30);
    (p.vitals.hurt_time, p.vitals.hurt_dir) = (10, 45.0);
    p.vitals.effects = vec![(Effect::Speed, 100, 1)];
    p.vitals.flags = vec![(Effect::Speed, EffectFlags { visible: false, show_icon: true })];
    p.knocked(DVec3::new(0.4, 0.4, -0.2));
    p.give_xp(30);
    r.tick();
    r.same();
    let s = &r.shadow.player;
    assert_eq!((s.delta, s.vitals.hurt_time, s.vitals.hurt_dir), (DVec3::new(0.4, 0.4, -0.2), 10, 45.0));
    assert!(s.xp.level > 0, "前提：升了级");

    // 别人受伤不关自己的事
    r.shadow.player.vitals.hurt_time = 0;
    let other = ClientboundHurtAnimation { id: wire(Class::Player, sim::mob::PLAYER - 1), yaw: 10.0 };
    r.local.server.players[0].connection.send(other).unwrap();
    crate::replica::deliver(&mut r.local.connection, &mut r.replica);
    r.replica.unknown.clear();
    r.tick();
    assert_eq!(r.shadow.player.vitals.hurt_time, 0);

    // 影子自己跑偏了
    r.shadow.player.vitals.health = 20.0;
    r.shadow.player.vitals.food = 3;
    r.tick();
    assert_eq!((r.shadow.player.vitals.health, r.shadow.player.vitals.food), (6.5, 11));

    r.game.player.set_mode(GameMode::Creative);
    r.game.player.flying = true;
    r.tick();
    r.same();
}

// player-state / 游戏模式和能力 / 自己开始飞、不许飞
#[test]
fn 影子开始飞() {
    let mut r = Remote::new();
    r.game.player.set_mode(GameMode::Creative);
    r.tick();
    r.shadow.player.flying = true;
    r.tick();
    r.tick();
    assert!(r.game.player.flying && r.shadow.player.flying, "报上去了，也没被打回来");

    let mut r = Remote::new();
    r.shadow.player.flying = true;
    r.tick();
    r.tick();
    assert!(!r.game.player.flying && !r.shadow.player.flying, "生存模式被打回来");
}

// player-state / 游戏模式和能力 / 进来时的模式
#[test]
fn 进来时的模式() {
    let mut r = Remote::new();
    let overworld = Identifier::parse("minecraft:overworld").unwrap();
    let login = ClientboundLogin {
        player_id: 0,
        hardcore: false,
        levels: vec![overworld],
        max_players: 20,
        chunk_radius: 10,
        simulation_distance: 10,
        reduced_debug_info: false,
        show_death_screen: true,
        do_limited_crafting: false,
        common_player_spawn_info: server::sync::own::spawn_info(&Player::new(DVec3::ZERO, GameMode::Spectator)),
        online_mode: false,
        enforces_secure_chat: false,
    };
    r.local.server.players[0].connection.send(login).unwrap();
    crate::replica::deliver(&mut r.local.connection, &mut r.replica);
    r.local.shadow(&mut r.shadow, &mut r.replica);
    assert_eq!(r.shadow.player.mode, GameMode::Spectator);
}

// player-state / 影子玩家照收到的状态 / 影子重生
#[test]
fn 影子重生() {
    let mut r = Remote::new();
    r.shadow.player.pos = DVec3::new(9.0, 70.0, 9.0);
    r.game.player.vitals.health = 0.0;
    r.game.player.vitals.dead = Some("death.attack.drown".into());
    r.tick();
    assert!(!r.shadow.player.alive());
    assert!(r.replica.own.died.take().is_some());
    r.local.ask_respawn();
    r.tick();
    assert!(r.shadow.player.alive() && std::mem::take(&mut r.replica.own.respawned));
    assert_eq!(r.shadow.player.pos, DVec3::new(9.0, 70.0, 9.0));
    r.same();
}

// player-state / 死亡 / 被僵尸打死；重生 / 点重生（单人，走 `Controller::frame`）
#[test]
fn 单人死了再重生() {
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let (mut w, mut fx) = (Flat::default(), crate::fx::Fx::new(crate::sound::Sounds::without_device(None)));
    c.frame(0.05, &mut w, &mut fx);
    c.game.player.vitals.health = 0.0;
    c.game.player.vitals.dead = Some("death.attack.mob:zombie".into());
    c.frame(0.05, &mut w, &mut fx);
    let message = c.replica.own.died.take().expect("死亡界面由包打开");
    let tr = |key: &str, args: &[String]| match key {
        "death.attack.mob" => format!("{}被{}杀死了", args[0], args[1]),
        "entity.minecraft.zombie" => "僵尸".into(),
        _ => key.into(),
    };
    let want = format!("{}被僵尸杀死了", c.game.name_of(c.game.id));
    assert_eq!(crate::component::text(&message, &tr), want);
    assert!(c.take_lines(&tr).iter().any(|l| l.0 == want), "聊天栏里也有");
    c.local.ask_respawn();
    c.frame(0.05, &mut w, &mut fx);
    assert!(c.game.player.alive() && c.replica.own.respawned);
}

// player-state / 死亡 / 被僵尸打死：没有自己名字的生物用刷怪蛋的
#[test]
fn 生物的名字() {
    let who = Component::Translatable { key: "entity.minecraft.waddle".into(), args: vec![] };
    let tr = |key: &str, _: &[String]| if key == "item.minecraft.waddle_spawn_egg" { "摇摆企鹅刷怪蛋".into() } else { key.to_string() };
    assert_eq!(crate::component::text(&who, &tr), "摇摆企鹅");
}
