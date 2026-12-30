//! 场景测试：生物、掉落物、飞着的东西由包更新（openspec 变更 entity-sync，`specs/embedded-server/spec.md`）。
//! 都走 `Controller::frame`，每刻把 `Game` 里真的和副本比；发了哪些包在 `crates/server/tests/scenario/entity_sync.rs`。

use crate::camera::Controller;
use crate::game::drops::ItemEntity;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::Stack;
use sim::mob::shown::item;
use sim::mob::{Kind, Mob, PLAYER, Tie, kind::ALL};
use sim::player::GameMode;

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new() -> Self {
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        c.game.time.set(6000.0);
        (c.game.time.speed, c.game.time.paused) = (1.0, false);
        Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) }
    }

    fn tick(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }

    fn spawn(&mut self, kind: Kind, at: DVec3) -> u32 {
        self.c.game.mobs.spawn(kind, at, false, false)
    }

    fn real(&mut self, id: u32) -> &mut Mob {
        let i = self.c.game.mobs.find(id).expect("前提：这只还在");
        &mut self.c.game.mobs.list[i]
    }

    fn copy(&self, id: u32) -> &Mob {
        self.c.replica.entities.mob(id).expect("副本里应有这只")
    }

    fn hurt(&mut self, id: u32, damage: f32) {
        let i = self.c.game.mobs.find(id).expect("前提：这只还在");
        let w = &self.w;
        self.c.game.mobs.hurt(&|p: IVec3| w.block(p.x, p.y, p.z), i, damage, PLAYER, Some(DVec3::ZERO), 0.4);
    }

    fn drop_item(&mut self, name: &str, n: u8, at: DVec3) {
        self.c.game.drops.spawn_item(at, DVec3::ZERO, Stack::named(name, n).expect("应有这个物品"), 10);
    }

    /// 掉落物和飞着的东西两边相同。
    fn same_items(&self, when: &str) {
        let r = &self.c.replica.entities;
        let drops = |l: &[ItemEntity]| l.iter().map(|d| (d.id, d.stack.clone(), d.age, d.on_ground, d.picked)).collect::<Vec<_>>();
        assert_eq!(drops(r.drops()), drops(&self.c.game.drops.list), "{when}：掉落物");
        assert!(r.drops().iter().zip(&self.c.game.drops.list).all(|(a, b)| a.pos.distance(b.pos) < 1e-6), "{when}：掉落物的位置");
        let shots = &self.c.game.mobs.shots;
        assert_eq!(r.shots().iter().map(|s| (s.id, s.item)).collect::<Vec<_>>(), shots.iter().map(|s| (s.id, s.item)).collect::<Vec<_>>(), "{when}：飞着的东西");
        assert!(r.shots().iter().zip(shots).all(|(a, b)| a.pos.distance(b.pos) < 1e-6), "{when}：飞着的东西的位置");
    }

    /// 两边是同样的几只，每只的样子相同。
    fn same(&self, when: &str) {
        let (real, copy) = (&self.c.game.mobs.list, self.c.replica.entities.mobs());
        assert_eq!(copy.iter().map(|m| (m.id, m.kind)).collect::<Vec<_>>(), real.iter().map(|m| (m.id, m.kind)).collect::<Vec<_>>(), "{when}：两边的生物不是同样的几只");
        for (a, b) in real.iter().zip(copy) {
            let who = format!("{when}：{} 号 {}", a.id, a.kind.spec().name);
            assert!(a.pos.distance(b.pos) < 1e-6, "{who} 位置 {} 和 {}", a.pos, b.pos);
            assert_eq!((a.yaw, a.head, a.pitch, a.on_ground, a.leash), (b.yaw, b.head, b.pitch, b.on_ground, b.leash), "{who} 朝向、着地、拴绳");
            let (mut x, mut y) = (a.shown(false), b.shown(false));
            (x[item::STILL], y[item::STILL]) = (x[item::FLAGS].clone(), y[item::FLAGS].clone());
            assert_eq!(x, y, "{who} 的状态");
            let limbs = |m: &Mob| [m.walk, m.stride, m.stride_o, m.stand, m.stand_o, m.flap, m.flap_o, m.spread, m.spread_o];
            assert!(limbs(a).iter().zip(limbs(b)).all(|(x, y)| (x - y).abs() < 1e-3), "{who} 的动作 {:?} 和 {:?}", limbs(a), limbs(b));
        }
    }
}

// embedded-server / 生物由包更新 / 出现和消失
#[test]
fn 出现和消失() {
    let mut s = Stage::new();
    let id = s.c.game.mobs.spawn(Kind::Sheep, DVec3::new(4.5, 64.0, 4.5), true, false);
    s.real(id).color = 14;
    s.tick();
    s.same("放出来以后");
    let m = s.copy(id);
    assert_eq!((m.kind, m.color, m.baby()), (Kind::Sheep, 14, true));
    s.c.game.mobs.list.clear();
    s.tick();
    assert!(s.c.replica.entities.mobs().is_empty(), "去掉以后副本里不该还有");
}

// embedded-server / 生物由包更新 / 走着的生物
#[test]
fn 走着的生物() {
    let mut s = Stage::new();
    for (i, k) in ALL.into_iter().enumerate() {
        let a = i as f64 / ALL.len() as f64 * std::f64::consts::TAU;
        s.spawn(k, DVec3::new(a.cos() * 9.0, 64.0, a.sin() * 9.0));
    }
    let mut walked = 0;
    for t in 0..200 {
        s.tick();
        s.same(&format!("第 {t} 刻"));
        walked += s.c.replica.entities.mobs().iter().filter(|m| m.pos.distance(m.old) > 0.05).count();
    }
    assert!(walked > 100, "前提：有生物在走，只走了 {walked} 只次");
}

// embedded-server / 生物由包更新 / 挨打和死亡
#[test]
fn 挨打和死亡() {
    let mut s = Stage::new();
    let id = s.spawn(Kind::Sheep, DVec3::new(3.5, 64.0, 3.5));
    s.tick();
    s.hurt(id, 1.0);
    s.tick();
    assert!(s.copy(id).hurt > 0, "挨打以后副本里在闪红");
    for t in 0..15 {
        s.tick();
        s.same(&format!("挨打后第 {t} 刻"));
    }
    s.hurt(id, 100.0);
    let mut dying = 0;
    while s.c.game.mobs.find(id).is_some() {
        s.tick();
        s.same(&format!("倒下第 {dying} 刻"));
        dying += 1;
        assert!(dying < 40, "前提：倒下以后会消失");
    }
    assert!(dying > 10, "前提：倒下的动作有好多刻，只有 {dying}");
    assert!(s.c.replica.entities.mob(id).is_none());
}

// embedded-server / 生物由包更新 / 拴着的生物
#[test]
fn 拴着的生物() {
    let mut s = Stage::new();
    let id = s.spawn(Kind::Sheep, DVec3::new(2.5, 64.0, 2.5));
    let post = IVec3::new(3, 64, 3);
    s.w.0.insert(post.to_array(), world::blocks::reg().default_of("oak_fence").expect("应有橡木栅栏"));
    for tie in [Some(Tie::Hand(PLAYER)), Some(Tie::Post(post)), None] {
        s.real(id).leash = tie;
        s.tick();
        assert_eq!(s.real(id).leash, tie, "前提：绳子没断");
        assert_eq!(s.copy(id).leash, tie);
    }
}

// embedded-server / 生物由包更新 / 走着的生物（按住的、世界停着的，姿势不变）
#[test]
fn 按住的生物姿势不变() {
    let mut s = Stage::new();
    s.c.game.mobs.freeze = true;
    let id = s.spawn(Kind::Chicken, DVec3::new(4.5, 64.0, 4.5));
    let m = s.real(id);
    (m.stride, m.stride_o, m.walk, m.flap, m.flap_o, m.stand, m.stand_o, m.hurt) = (0.8, 0.8, 3.0, 1.0, 1.0, 1.0, 1.0, 5);
    for t in 0..10 {
        s.tick();
        s.same(&format!("按住第 {t} 刻"));
    }
    s.c.game.mobs.freeze = false;
    s.tick();
    s.same("放开以后");
    assert!(s.copy(id).stride < 0.8, "放开以后接着走动作");
}

// embedded-server / 生物由包更新 / 走着的生物（`tick freeze`：停在最后的位置，不来回插值）
#[test]
fn 世界停住时生物不动() {
    let mut s = Stage::new();
    for i in 0..12 {
        s.spawn(Kind::Chicken, DVec3::new(i as f64 - 6.0, 64.0, 7.0));
    }
    let moving = |s: &Stage| s.c.replica.entities.mobs().iter().filter(|m| m.pos != m.old && m.stride > 0.1).count();
    for _ in 0..200 {
        s.tick();
        if moving(&s) > 2 {
            break;
        }
    }
    assert!(moving(&s) > 2, "前提：停住之前有走着的");
    s.c.game.lv.tick.set_frozen(true);
    let still: Vec<_> = s.c.replica.entities.mobs().iter().map(|m| (m.id, m.pos, m.walk)).collect();
    for t in 0..5 {
        s.tick();
        for (m, (id, pos, walk)) in s.c.replica.entities.mobs().iter().zip(&still) {
            assert_eq!((m.id, m.pos, m.old, m.walk), (*id, *pos, *pos, *walk), "停住第 {t} 刻");
        }
    }
    s.c.game.lv.tick.set_frozen(false);
    for t in 0..20 {
        s.tick();
        if t > 0 {
            s.same(&format!("接着走第 {t} 刻"));
        }
    }
}

// embedded-server / 生物由包更新 / 模组的生物
#[test]
fn 模组的字段() {
    crate::testkit::with_mods(concat!(module_path!(), "::模组的字段"), &[&modtest::testai::MOD], || {
        let mut s = Stage::new();
        s.c.game.mobs.set_hooks(crate::hooks::shared());
        let kind = Kind::named(modtest::testai::TINKER).expect("应有测试模组的生物");
        let id = s.spawn(kind, DVec3::new(4.5, 64.0, 4.5));
        for charge in [3, 20] {
            s.real(id).data_mut::<modtest::testai::TinkerData>().expect("应有字段").charge = charge;
            s.tick();
            let real = s.real(id).data::<modtest::testai::TinkerData>().expect("应有字段").charge;
            assert!((charge..=charge + 1).contains(&real), "前提：改掉的还在，它自己走到了会加一，现在是 {real}");
            assert_eq!(s.copy(id).data::<modtest::testai::TinkerData>().expect("副本应有字段").charge, real);
        }
    });
}

// embedded-server / 实体在线上有不重复的编号 / 不撞号
#[test]
fn 不撞号() {
    let mut s = Stage::new();
    let id = s.spawn(Kind::Sheep, DVec3::new(6.5, 64.0, 6.5));
    s.drop_item("dirt", 1, DVec3::new(-6.5, 65.0, 0.5));
    s.c.game.mobs.throw_egg("egg", DVec3::new(0.5, 70.0, 0.5), DVec3::Y);
    assert_eq!((id, s.c.game.drops.list[0].id, s.c.game.mobs.shots[0].id), (1, 1, 1), "前提：各自的编号都是 1");
    s.tick();
    s.same("放出来以后");
    s.same_items("放出来以后");
    let r = &s.c.replica.entities;
    assert_eq!((r.mobs().len(), r.drops().len(), r.shots().len()), (1, 1, 1));
}

// embedded-server / 掉落物和飞着的东西由包更新 / 掉落物合并
#[test]
fn 掉落物合并() {
    let mut s = Stage::new();
    for x in [0.0, 0.2] {
        s.drop_item("dirt", 3, DVec3::new(6.5 + x, 65.0, 6.5));
    }
    let mut merged = false;
    for t in 0..100 {
        s.tick();
        s.same_items(&format!("第 {t} 刻"));
        merged |= s.c.replica.entities.drops().len() == 1;
    }
    assert!(merged, "前提：合成了一叠");
    assert_eq!(s.c.replica.entities.drops()[0].stack.count, 6);
}

// embedded-server / 掉落物和飞着的东西由包更新 / 捡起
#[test]
fn 捡起掉落物() {
    let mut s = Stage::new();
    s.drop_item("dirt", 3, DVec3::new(0.5, 64.5, 0.5));
    let mut flying = 0;
    for t in 0..60 {
        s.tick();
        s.same_items(&format!("第 {t} 刻"));
        flying += s.c.replica.entities.drops().iter().filter(|d| d.picked.is_some()).count();
    }
    assert_eq!(flying, 3, "飞向玩家的动画放 3 刻");
    assert!(s.c.replica.entities.drops().is_empty(), "放完就没有了");
}

// embedded-server / 掉落物和飞着的东西由包更新 / 捡起（真的那个当场没了，动画照样由客户端放完）
#[test]
fn 捡起当场就删() {
    let mut s = Stage::new();
    s.drop_item("dirt", 3, DVec3::new(0.5, 64.5, 0.5));
    let mut waited = 0;
    while !s.c.replica.entities.drops().iter().any(|d| d.picked.is_some()) {
        s.tick();
        waited += 1;
        assert!(waited < 60, "前提：会被捡起");
    }
    s.c.game.drops.list.clear();
    for t in 1..3 {
        s.tick();
        assert_eq!(s.c.replica.entities.drops().iter().map(|d| d.picked).collect::<Vec<_>>(), [Some(t)], "还在飞向玩家");
    }
    s.tick();
    assert!(s.c.replica.entities.drops().is_empty(), "放完就没有了");
}

// embedded-server / 掉落物和飞着的东西由包更新 / 丢蛋
#[test]
fn 丢蛋() {
    let mut s = Stage::new();
    s.c.game.mobs.throw_egg("egg", DVec3::new(0.5, 65.6, 0.5), DVec3::new(0.3, 0.4, 1.0).normalize());
    let mut flew = 0;
    while !s.c.game.mobs.shots.is_empty() {
        s.tick();
        s.same_items(&format!("飞了 {flew} 刻"));
        flew += 1;
        assert!(flew < 400, "前提：蛋会落地");
    }
    assert!(flew > 5, "前提：飞了好多刻，只有 {flew}");
    assert!(s.c.replica.entities.shots().is_empty(), "砸碎以后没有了");
}

// embedded-server / 掉落物和飞着的东西由包更新 / 掉落物合并（`tick freeze`：停着，不接着转）
#[test]
fn 世界停住时掉落物不动() {
    let mut s = Stage::new();
    s.drop_item("dirt", 3, DVec3::new(6.5, 70.0, 6.5));
    for _ in 0..5 {
        s.tick();
    }
    s.c.game.lv.tick.set_frozen(true);
    for t in 0..5 {
        s.tick();
        s.same_items(&format!("停住第 {t} 刻"));
        let d = &s.c.replica.entities.drops()[0];
        assert_eq!(d.old, d.pos, "停住时画在最后的位置");
    }
    s.c.game.lv.tick.set_frozen(false);
    for t in 0..5 {
        s.tick();
        s.same_items(&format!("接着走第 {t} 刻"));
    }
}

// embedded-server / 生物由包更新 / 出现和消失（整群换掉、编号从头数，按住以后又摆了姿势：测试视图都这么摆场景）
#[test]
fn 整群换掉() {
    let mut s = Stage::new();
    s.spawn(Kind::Chicken, DVec3::new(4.5, 64.0, 4.5));
    for _ in 0..30 {
        s.tick();
    }
    s.c.game.mobs = sim::mob::Mobs::new(5);
    s.c.game.mobs.freeze = true;
    let id = s.spawn(Kind::Chicken, DVec3::new(-4.5, 64.0, 4.5));
    assert_eq!(id, 1, "前提：编号和原来那只一样");
    s.real(id).walk = 3.0;
    s.tick();
    s.same("换掉以后");
    let m = s.real(id);
    (m.stride, m.stride_o, m.flap, m.flap_o) = (0.8, 0.8, 1.0, 1.0);
    s.tick();
    s.same("又摆了姿势");
}

/// 一刻里比、发、收、还原一共花多久（design.md D7，不超过 0.3 毫秒）。这里只打印，数字用 release 编了看；断言只管量的是那么多。
#[test]
fn 同步花多久() {
    let mut s = Stage::new();
    for i in 0..200 {
        let at = DVec3::new((i % 20) as f64 * 3.0 - 30.0, 64.0, (i / 20) as f64 * 3.0 + 6.0);
        s.spawn(ALL[i % ALL.len()], at);
        s.drop_item("dirt", 1, at + DVec3::new(1.5, 1.0, 1.5));
    }
    let (mut local, mut replica) = (crate::replica::Local::new(protocol::GameProfile::offline("Bench")).expect("应建得起来"), crate::replica::Replica::default());
    let mut spent = Vec::new();
    for t in 0..200 {
        s.tick();
        let start = std::time::Instant::now();
        local.ticked(&mut s.c.game, &mut Default::default(), &s.w, &mut replica);
        // 第一刻是全部出现，不算
        if t > 0 {
            spent.push(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    let (mobs, drops) = (replica.entities.mobs().len(), replica.entities.drops().len());
    assert!(mobs > 150 && drops > 150, "前提：没少太多，还有 {mobs} 只、{drops} 个");
    spent.sort_by(f64::total_cmp);
    println!("同步 {mobs} 只生物、{drops} 个掉落物：中位 {:.0} 微秒，99% {:.0} 微秒", spent[spent.len() / 2], spent[spent.len() * 99 / 100]);
}

/// 单人的服务端在自己的线程上时那样来往：世界在 `real` 里走，客户端每帧收一次包，自己的刻另外走。
struct Apart {
    real: crate::game::Game,
    shadow: crate::game::Game,
    local: crate::replica::Local,
    replica: crate::replica::Replica,
    w: Flat,
    cow: u32,
}

impl Apart {
    fn new() -> Self {
        let game = || crate::game::Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        let (mut real, shadow) = (game(), game());
        let cow = real.mobs.spawn(Kind::Cow, DVec3::new(4.5, 64.0, 4.5), false, false);
        let mut local = crate::replica::Local::new(protocol::GameProfile::offline("Alice")).expect("应建得起来");
        local.remote = true;
        let mut s = Self { real, shadow, local, replica: Default::default(), w: Flat::default(), cow };
        s.server_tick(DVec3::ZERO);
        s.frame();
        s.client_tick();
        s
    }

    /// 服务端走一刻：牛挪 `by`，动作照 `Mobs::tick_one` 算，发出去。
    fn server_tick(&mut self, by: DVec3) {
        let i = self.real.mobs.find(self.cow).expect("前提：牛还在");
        let m = &mut self.real.mobs.list[i];
        let to = m.pos + by;
        m.limbs(to, true);
        self.local.server.receive(&mut self.real, &mut server::EmbeddedHooks);
        self.local.server.send(&mut self.real);
    }

    /// 两刻之间的一帧（`Controller::news`）。
    fn frame(&mut self) {
        self.local.sync(&mut self.shadow, &mut self.replica);
    }

    fn client_tick(&mut self) {
        self.local.ticked(&mut self.shadow, &mut Default::default(), &self.w, &mut self.replica);
    }

    fn real(&self) -> &Mob {
        &self.real.mobs.list[self.real.mobs.find(self.cow).unwrap()]
    }

    fn copy(&self) -> &Mob {
        self.replica.entities.mob(self.cow).expect("副本里应有这头牛")
    }
}

/// 一刻走多远。
const STEP: DVec3 = DVec3::new(0.1, 0.0, 0.0);

// embedded-server / 生物由包更新 / 走着的生物（服务端在自己的线程上：包在两刻之间到，腿照样迈）
#[test]
fn 两刻之间到的位置照样迈腿() {
    let mut s = Apart::new();
    for t in 0..40 {
        s.server_tick(STEP);
        s.frame();
        s.frame();
        s.client_tick();
        let (a, b) = (s.real(), s.copy());
        assert!((b.pos - b.old).distance(STEP) < 1e-6, "第 {t} 刻副本这一刻走了 {}", b.pos - b.old);
        assert!((a.stride - b.stride).abs() < 1e-4 && (a.walk - b.walk).abs() < 1e-3, "第 {t} 刻的步幅、走了多少：真的 {} {}，副本 {} {}", a.stride, a.walk, b.stride, b.walk);
    }
    assert!(s.copy().stride > 0.39, "走稳了步幅是 0.4，实际 {}", s.copy().stride);
}

// embedded-server / 生物由包更新 / 走着的生物（两边的刻对不齐：一刻没到、下一刻到两份，不停顿也不一下跳两步）
#[test]
fn 两边的刻对不齐也走得匀() {
    let mut s = Apart::new();
    for t in 0..60 {
        for _ in 0..[1, 0, 2][t % 3] {
            s.server_tick(STEP);
            s.frame();
        }
        s.client_tick();
        // 头几刻还没攒下一步
        if t >= 6 {
            let m = s.copy();
            assert!((m.pos - m.old).distance(STEP) < 1e-6, "第 {t} 刻副本走了 {}，应是一步 {STEP}", m.pos - m.old);
            assert!(m.stride > 0.3, "第 {t} 刻腿停了：{}", m.stride);
        }
    }
    let behind = s.real().pos.distance(s.copy().pos);
    assert!(behind < STEP.x * 2.5, "副本落后了 {behind} 格");
}

// embedded-server / 生物由包更新 / 走着的生物（服务端晚了两刻，三份一起到：一刻还是走一步；攒下的垫着，再晚一次不停）
#[test]
fn 服务端晚了两刻也不一下跳几步() {
    let mut s = Apart::new();
    let mut stood = Vec::new();
    for t in 0..60 {
        // 第 10、30 刻起各晚两刻
        for _ in 0..[1, 0, 0, 3][(t % 20usize).saturating_sub(9).min(3) * usize::from(t % 20 < 13 && t < 40)] {
            s.server_tick(STEP);
            s.frame();
        }
        s.client_tick();
        let m = s.copy();
        let step = m.pos.distance(m.old);
        assert!(step < STEP.x + 1e-6, "第 {t} 刻副本一下走了 {step}，最多一步 {}", STEP.x);
        if step < 1e-6 {
            stood.push(t);
        }
    }
    assert_eq!(stood, [10, 11], "只有头一次晚的两刻没有路可走");
    let behind = s.real().pos.distance(s.copy().pos);
    assert!(behind < STEP.x * 3.5, "副本落后了 {behind} 格");
}

/// 整个文件可以直接读生物、掉落物的：存档、进出世界、命令、测试视图。
const ALLOWED: &[&str] = &["save.rs", "session.rs", "vanilla_commands.rs", "play_ai.rs", "play_effects.rs"];

/// 这一行直接读 `Game` 的生物、掉落物吗。`main.rs` 里还有摆场景的测试视图，只查画面会用的那几种读法。
fn reads(file: &str, line: &str) -> bool {
    let code = line.split("//").next().unwrap();
    let main = ["&self.camera.game.mobs", "self.camera.game.mobs.list.iter().chain", "in self.camera.game.mobs.list", "&self.camera.game.drops"];
    if file == "main.rs" { main.iter().any(|k| code.contains(k)) } else { ["game.mobs.", "game.drops.", "&self.game.mobs", "&self.game.drops"].iter().any(|k| code.contains(k)) }
}

// embedded-server / 画实体不读权威世界 / 渲染代码不直接读生物
#[test]
fn 渲染代码不直接读生物() {
    assert!(reads("main.rs", "h.frame(self.camera.game.mobs.list.iter().chain(&hens)") && reads("things.rs", "for m in &self.game.mobs.list {"));
    assert!(!reads("main.rs", "h.frame(self.camera.replica.entities.mobs().iter().chain(&hens)"));
    let bad: Vec<_> = crate::scenario_embedded_server::sources()
        .into_iter()
        .filter(|(name, _, l)| !ALLOWED.contains(&name.as_str()) && reads(name, l) && !l.contains("权威的那一份"))
        .map(|(name, i, l)| format!("{name}:{i}: {}", l.trim()))
        .collect();
    assert!(bad.is_empty(), "画面和声音要从 Controller::replica.entities 读；确实要权威的，行尾注明「权威的那一份」：\n{}", bad.join("\n"));
}
