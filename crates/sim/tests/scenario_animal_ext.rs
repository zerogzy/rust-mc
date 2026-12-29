//! 场景测试：给引擎自带行为的动物加行为（openspec 变更 farmers-dislikes-mod，specs/mod-entity-ai/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_x`。
//! 玩家在 (0.5, 64, 0.5)，平地 y < 64 是石头，不会自己放动物。

use glam::{DVec3, IVec3};
use modtest::{Flat, RulesDir};
use sim::attach::{AttachmentSyncHandler, AttachmentType, SyncHolder, SyncPlayer};
use sim::hooks::{AttachKey, Hooks, ModDef, Registrar, build};
use sim::mob::animal::{AnimalExt, Herd, Moment};
use sim::mob::kind::Wild;
use sim::mob::types::{Attribute, AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};
use sim::mob::{Env, Kind, Mob, Mobs, PLAYER, Used};
use sim::player::{GameMode, Player};
use std::cell::Cell;
use std::sync::Arc;

thread_local! {
    /// 最近一份 [`Ext`] 数到第几刻。
    static TICKS: Cell<u32> = const { Cell::new(0) };
}

/// 羊闲下来就说在忙；牛躲 6 格以内打得着的人；对着牛右键用掉一个。
#[derive(Default)]
struct Ext {
    ticks: u32,
}

impl AnimalExt for Ext {
    fn level_tick(&mut self, _: &mut Herd) {
        self.ticks += 1;
        TICKS.set(self.ticks);
    }
    fn think(&mut self, at: Moment, _: &mut Herd, _: &Env, m: &mut Mob, _: u16) -> bool {
        at == Moment::Idle && m.kind == Kind::Sheep
    }
    fn wary(&mut self, env: &Env, m: &Mob) -> Option<f64> {
        (m.kind == Kind::Cow && env.prey).then_some(6.0)
    }
    fn interact(&mut self, h: &mut Herd, i: usize, _: Option<&'static str>, _: &Env) -> Option<Used> {
        (h.list()[i].kind == Kind::Cow).then_some(Used::Spend)
    }
}

fn east(h: &mut Herd, _: &Env, m: &mut Mob, _: u16) {
    let p = m.pos + DVec3::X * 4.0;
    h.go(m, p, 1.0, false);
}

/// 不给旁观的人看。
struct Shy;

impl AttachmentSyncHandler<u8> for Shy {
    fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool {
        assert!(matches!(holder, SyncHolder::Mob(m) if m.kind == Kind::Cow), "持有者应是那头牛");
        to.player.mode != GameMode::Spectator
    }
    fn write(&self, value: &u8, initial_sync: bool, out: &mut Vec<u8>) {
        assert!(initial_sync, "生物身上的每次都是全部");
        out.push(*value);
    }
    fn read(&self, data: &[u8], _: Option<&u8>) -> Option<u8> {
        data.first().copied()
    }
}

fn init(r: &mut Registrar) {
    r.animal_ext(|| Box::new(Ext::default()));
    r.attachment("mood", AttachmentType::builder(|| 7u8).sync(|v, out| out.push(*v), |b| b.first().copied()).build());
    r.attachment("shy", AttachmentType::builder(|| 0u8).sync_with(Shy).build());
    r.attachment("secret", AttachmentType::builder(|| 1u8).build());
    let class = EntityClass::animal().should_drop_loot(false).wild(Wild { brain: Some(east), ..Wild::DEFAULT });
    let key = r.entity_type("walker", EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.9, 0.9));
    r.entity_attributes(key, AttributeSupplier::animal().add(Attribute::MaxHealth, 20.0).add(Attribute::MovementSpeed, 0.2));
}

static TEST_X: ModDef = ModDef { id: "rmc_test_x", deps: &[], init };

fn hooks() -> Arc<Hooks> {
    modtest::install_test_mods_with(&[&TEST_X]);
    let rules = RulesDir::new();
    Arc::new(build(&[&TEST_X], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).expect("应通过启动检查"))
}

fn mobs(hooks: &Arc<Hooks>) -> Mobs {
    let mut m = Mobs::new(1);
    m.set_hooks(hooks.clone());
    m
}

/// 站在 (0.5, 64, 0.5) 的生存模式玩家。
fn player() -> Env {
    let pos = DVec3::new(0.5, 64.0, 0.5);
    Env {
        who: PLAYER,
        pos,
        eye: pos + DVec3::new(0.0, 1.62, 0.0),
        bbox: sim::Aabb::at_feet(pos, 0.6, 1.8),
        seen: true,
        prey: true,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        look: DVec3::Z,
        aim: None,
        day: 6000.0,
        radius: 4,
        rain: false,
        thunder: false,
        clock: 6000,
        time: 0,
    }
}

fn at(m: &Mobs, id: u32) -> DVec3 {
    m.get(id).expect("动物应还在").pos
}

#[test]
fn 在忙就不做后面的() {
    let (mut m, w, env) = (mobs(&hooks()), Flat::default(), player());
    let (a, b) = (DVec3::new(8.5, 64.0, 8.5), DVec3::new(-8.5, 64.0, -8.5));
    let (sheep, pig) = (m.spawn(Kind::Sheep, a, false, false), m.spawn(Kind::Pig, b, false, false));
    for _ in 0..1000 {
        m.tick(&w, &env);
    }
    assert!(at(&m, sheep).distance(a) < 0.01, "羊在忙，不该挪地方，实际在 {}", at(&m, sheep));
    assert!(at(&m, pig).distance(b) > 1.0, "猪不忙，应走动过，实际在 {}", at(&m, pig));
}

#[test]
fn 躲多远() {
    let hooks = hooks();
    let run = |mut m: Mobs| {
        let (w, env) = (Flat::default(), player());
        let cow = m.spawn(Kind::Cow, env.pos + DVec3::X * 4.0, false, false);
        let mut fled = false;
        for _ in 0..100 {
            m.tick(&w, &env);
            fled |= m.get(cow).unwrap().doing() == sim::mob::Act::Flee;
        }
        (fled, at(&m, cow).distance(env.pos))
    };
    let (fled, far) = run(mobs(&hooks));
    assert!(fled && far > 6.0, "牛应跑到 6 格以外，实际 {far}，逃过：{fled}");
    let (fled, _) = run(Mobs::new(1));
    assert!(!fled, "没有登记时牛不怕人");
}

#[test]
fn 右键接过去() {
    let (mut m, w, env) = (mobs(&hooks()), Flat::default(), player());
    let get = |p: IVec3| sim::level::View::block(&w, p);
    let cow = m.spawn(Kind::Cow, DVec3::new(2.5, 64.0, 0.5), false, false);
    let pig = m.spawn(Kind::Pig, DVec3::new(-2.5, 64.0, 0.5), false, false);
    let click = |m: &mut Mobs, id, held| m.interact(m.find(id).unwrap(), Some(held), &env, &get);
    assert_eq!(click(&mut m, cow, "wheat"), Used::Spend);
    assert_eq!(m.get(cow).unwrap().love, 0, "牛归模组管，没有求偶");
    assert_eq!(click(&mut m, pig, "carrot"), Used::Spend);
    assert!(m.get(pig).unwrap().love > 0, "猪照引擎的来，喂了就求偶");
}

#[test]
fn 每局世界一份() {
    let (hooks, w, env) = (hooks(), Flat::default(), player());
    for n in [10, 3] {
        let mut m = mobs(&hooks);
        (0..n).for_each(|_| m.tick(&w, &env));
        assert_eq!(TICKS.get(), n, "每个世界从头数");
    }
}

#[test]
fn 只听模组的() {
    let (mut m, w, env) = (mobs(&hooks()), Flat::default(), player());
    let kind = sim::mob::kind_of(world::Identifier::parse("rmc_test_x:walker").unwrap()).expect("应注册过");
    // 错开一排：正对着玩家走会被挤回去
    let id = m.spawn(kind, env.pos + DVec3::new(-3.0, 0.0, 1.5), false, false);
    m.tick(&w, &env);
    let i = m.find(id).unwrap();
    m.hurt(&w, i, 1.0, PLAYER, None, 0.0);
    let mut x = at(&m, id).x;
    for t in 0..100 {
        m.tick(&w, &env);
        let me = m.get(id).unwrap();
        assert!(me.pos.x >= x - 1e-6, "第 {t} 刻往回走了");
        assert_ne!(me.doing(), sim::mob::Act::Flee, "引擎的逃跑不该跑");
        x = me.pos.x;
    }
    assert!(x > env.pos.x + 1.0, "应一直往东走，从玩家身边过去，实际 x = {x}");
}

#[test]
fn 附件发给客户端() {
    let hooks = hooks();
    let key = |n: &str| -> AttachKey<u8> { hooks.attachment(n).expect("应注册过") };
    let (mood, secret) = (key("rmc_test_x:mood"), key("rmc_test_x:secret"));
    let mut m = mobs(&hooks);
    let id = m.spawn(Kind::Cow, DVec3::ZERO, false, false);
    let i = m.find(id).unwrap();
    let mut wire = Vec::new();
    let body = Player::new(DVec3::ZERO, GameMode::Survival);
    let to = SyncPlayer { id: PLAYER, player: &body, tick_count: 1 };
    m.list[i].mod_data(&to, &mut wire);
    assert_eq!(wire, [0u8; 0], "什么都没设过，不发");
    m.list[i].set_data(mood, 3);
    m.list[i].set_data(secret, 9);
    m.list[i].mod_data(&to, &mut wire);
    let mut seen = Mob::replica(id, Kind::Cow, DVec3::ZERO, 0.0, 0.0, 0.0);
    seen.read_mod_data(&wire);
    assert_eq!((seen.get_data(mood), seen.get_data(secret)), (3, 1), "要同步的读得到，没登记同步的是默认值");
    seen.read_mod_data(&[]);
    assert_eq!(seen.get_data(mood), 7, "服务端那边没有了，回到默认值");
}

// mod-attachments / 发不发给某个人 / 生物身上的不发给某个人
#[test]
fn 生物身上的不发给某个人() {
    let hooks = hooks();
    let shy: AttachKey<u8> = hooks.attachment("rmc_test_x:shy").expect("应注册过");
    let mut m = mobs(&hooks);
    let id = m.spawn(Kind::Cow, DVec3::ZERO, false, false);
    let i = m.find(id).unwrap();
    m.list[i].set_data(shy, 3);
    let read = |mode| {
        let body = Player::new(DVec3::ZERO, mode);
        let mut wire = Vec::new();
        m.list[i].mod_data(&SyncPlayer { id: PLAYER, player: &body, tick_count: 1 }, &mut wire);
        let mut seen = Mob::replica(id, Kind::Cow, DVec3::ZERO, 0.0, 0.0, 0.0);
        seen.read_mod_data(&wire);
        seen.get_data(shy)
    };
    assert_eq!((read(GameMode::Survival), read(GameMode::Spectator)), (3, 0));
}

#[test]
fn 没装时照旧() {
    let _ = hooks();
    let (mut m, w, env) = (Mobs::new(1), Flat::default(), player());
    let sheep = m.spawn(Kind::Sheep, DVec3::new(8.5, 64.0, 8.5), false, false);
    for _ in 0..1000 {
        m.tick(&w, &env);
    }
    assert!(at(&m, sheep).distance(DVec3::new(8.5, 64.0, 8.5)) > 1.0, "没有登记时羊照样走动");
}
