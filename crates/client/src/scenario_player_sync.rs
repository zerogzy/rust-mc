//! 场景测试：看得见别的玩家（openspec 变更 player-sync，`specs/player-sync/spec.md`）。
//! 一个 `Game` 里几个人，看的是 0 号位的甲：每刻把真的和他那份副本比。不发多余的包在 `crates/server/tests/scenario/player_sync.rs`。

use crate::people::names;
use crate::replica::player::Person;
use crate::replica::{Replica, deliver};
use crate::testkit::Flat;
use game::interact::Event;
use game::{Action, Game, NoHost, Someone};
use glam::DVec3;
use protocol::{ClientConnection, GameProfile, Uuid};
use server::{EmbeddedHooks, Server};
use sim::commands::Me;
use sim::item::{Slot, Stack};
use sim::mob::{Kind, PLAYER, flag};
use sim::player::{GameMode, Keys, Player, Pose};
use sim::vitals::Cause;

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

pub(crate) struct Stage {
    pub(crate) g: Game,
    pub(crate) w: Flat,
    s: Server,
    c: ClientConnection,
    pub(crate) r: Replica,
}

// player-sync / 远端玩家的姿势 / 看向潜行玩家的眼睛取当前姿势
#[test]
fn 看向潜行玩家的眼睛() {
    let mut s = Stage::new();
    let other = s.join("Bob", FEET + DVec3::Z);
    s.g.walks = Some(Default::default());
    s.press(other, Keys { shift: true, ..Default::default() });
    for _ in 0..4 {
        s.tick();
    }
    assert_eq!(s.copy(other).unwrap().player.pose, Pose::Crouching);
    let out = s.g.execute("rotate @s facing entity Bob eyes", sim::hooks::command::PermissionLevel::Gamemasters, &mut s.w);
    assert!(out.error.is_none(), "{:?}", out.error);
    s.s.send_positions(&mut s.g);
    deliver(&mut s.c, &mut s.r);
    let mut me = Player::new(FEET, GameMode::Survival);
    s.r.position.place(&mut me);
    assert_eq!(me.x_rot, -(1.27_f32 as f64).atan().to_degrees() as f32);
}

// player-movement / 服务端转头 / 看自己时用收到包时的位置
#[test]
fn 看自己时用收到包时的位置() {
    let mut s = Stage::new();
    s.g.walks = Some(Default::default());
    s.tick();
    s.s.send_positions(&mut s.g);
    deliver(&mut s.c, &mut s.r);
    let mut me = Player::new(FEET, GameMode::Survival);
    assert_eq!(s.r.position.place(&mut me).len(), 1);
    let out = s.g.execute("rotate @s facing entity @s eyes", sim::hooks::command::PermissionLevel::Gamemasters, &mut s.w);
    assert!(out.error.is_none(), "{:?}", out.error);
    s.s.send_positions(&mut s.g);
    deliver(&mut s.c, &mut s.r);
    me.pos += DVec3::X;
    assert!(s.r.position.place(&mut me).is_empty());
    assert_eq!(me.x_rot, -90.0);

    for cmd in ["tp @s 8.5 64 0.5 0 0", "rotate @s facing entity @s eyes"] {
        let out = s.g.execute(cmd, sim::hooks::command::PermissionLevel::Gamemasters, &mut s.w);
        assert!(out.error.is_none(), "{cmd}：{:?}", out.error);
    }
    s.s.send_positions(&mut s.g);
    deliver(&mut s.c, &mut s.r);
    let accepts = s.r.position.place(&mut me);
    assert_eq!(accepts.len(), 1);
    assert_eq!(accepts[0].x_rot, 0.0);
    assert_eq!(me.pos, FEET + DVec3::X * 8.0);
    assert_eq!(me.x_rot, -90.0);
}

fn st(name: &str) -> Slot {
    let s = Stack::named(name, 1);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

fn uuid(name: &str) -> Uuid {
    Uuid::offline_player(name)
}

impl Stage {
    /// 甲站在原点。
    pub(crate) fn new() -> Stage {
        let mut g = Game::new(FEET, GameMode::Survival);
        (g.player.on_ground, g.spawned) = (true, true);
        g.set_me(Me::new("甲", uuid("甲").0));
        // 连接的名字只能用英文
        let (s, c) = Server::embedded(GameProfile::offline("Viewer")).expect("内嵌的服务端应建得起来");
        Stage { g, w: Flat::default(), s, c, r: Replica::default() }
    }

    pub(crate) fn join(&mut self, name: &str, pos: DVec3) -> u32 {
        let mut s = Someone::new(Me::new(name, uuid(name).0), GameMode::Survival);
        s.player = Player::new(pos, GameMode::Survival);
        (s.player.on_ground, s.spawned) = (true, true);
        let id = self.g.join(s);
        self.r.chat.players.push((uuid(name), name.into()));
        id
    }

    /// 所有人走一刻，发给甲，收进副本。
    pub(crate) fn tick(&mut self) {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        self.s.send(&mut self.g);
        self.r.tick();
        deliver(&mut self.c, &mut self.r);
        self.r.entities.settle(true);
        assert!(self.r.unknown.is_empty(), "有没人认的包：{:?}", self.r.unknown);
    }

    pub(crate) fn on<R>(&mut self, id: u32, f: impl FnOnce(&mut Game, &mut Flat) -> R) -> R {
        let w = &mut self.w;
        self.g.as_player(id, |g| f(g, w)).unwrap_or_else(|| panic!("{id} 应在场"))
    }

    pub(crate) fn press(&mut self, id: u32, keys: Keys) {
        self.on(id, |g, w| g.act(Action::PlayerInput { keys, aim: None, shift: keys.shift, look: None }, w));
    }

    pub(crate) fn copy(&self, id: u32) -> Option<&Person> {
        self.r.entities.people.list().iter().find(|p| p.id == id)
    }

    /// 副本里正好是这几个人。
    fn sees(&self, ids: &[u32], when: &str) {
        assert_eq!(self.r.entities.people.list().iter().map(|p| p.id).collect::<Vec<_>>(), ids, "{when}：副本里的人");
    }

    /// 这个人两边相同：位置、朝向、姿势、状态、步幅、身体转向、披风。
    fn same(&self, id: u32, when: &str) {
        let a = self.g.body_of(id).expect("前提：在场");
        let b = &self.copy(id).unwrap_or_else(|| panic!("{when}：副本里应有 {id}")).player;
        assert!(a.pos.distance(b.pos) < 1e-6, "{when}：位置 {} 和 {}", a.pos, b.pos);
        assert_eq!((a.y_rot, a.x_rot, a.y_head_rot, a.pose, a.on_ground), (b.y_rot, b.x_rot, b.y_head_rot, b.pose, b.on_ground), "{when}：朝向、姿势、着地");
        assert_eq!(a.shown(), b.shown(), "{when}：状态");
        // `bob`（披风飘多高）在副本里是近似的，只在平地上走的时候比
        let limbs = |p: &Player| [p.walk.speed, p.walk.position, p.y_body_rot, p.y_body_rot_o, p.swim_amount, p.swim_amount_o, p.walk_dist];
        assert!(limbs(a).iter().zip(limbs(b)).all(|(x, y)| (x - y).abs() < 1e-3), "{when}：动作 {:?} 和 {:?}", limbs(a), limbs(b));
        assert!(a.cloak.distance(b.cloak) < 1e-3, "{when}：披风 {} 和 {}", a.cloak, b.cloak);
    }
}

// player-sync / 别的玩家由包更新 / 进来和离开
#[test]
fn 进来和离开() {
    let mut s = Stage::new();
    s.tick();
    s.sees(&[], "只有甲自己");
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    s.on(yi, |g, _| (g.player.y_rot, g.player.x_rot) = (35.0, -20.0));
    s.tick();
    s.sees(&[yi], "乙进来");
    let (a, b) = (s.g.body_of(yi).unwrap(), s.copy(yi).unwrap());
    assert_eq!((a.pos, a.y_rot, a.x_rot), (b.player.pos, b.player.y_rot, b.player.x_rot), "位置和朝向");
    assert_eq!(b.uuid, uuid("乙"));
    s.g.leave(yi);
    s.tick();
    s.sees(&[], "乙离开");
}

// player-sync / 别的玩家由包更新 / 一走一来用同一个编号
#[test]
fn 同一个编号换了人() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    s.on(yi, |g, _| g.inv.armor[3] = st("carved_pumpkin"));
    s.tick();
    assert!(s.copy(yi).unwrap().inv.armor[3].is_some(), "前提：乙戴着头盔");
    s.g.leave(yi);
    let bing = s.join("丙", DVec3::new(9.5, 64.0, 2.5));
    assert_eq!(bing, yi, "前提：丙用了乙的编号");
    s.tick();
    s.sees(&[bing], "换成丙");
    let c = s.copy(bing).unwrap();
    assert_eq!((c.uuid, c.player.pos, c.inv.armor[3].clone()), (uuid("丙"), DVec3::new(9.5, 64.0, 2.5), None));
    assert_eq!(names(&s.r, FEET, 1.0).iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["丙"]);
}

// player-sync / 别的玩家由包更新 / 走动和姿势
#[test]
fn 走动和姿势() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    // 真的那个披风是从原点追过来的，先等它追上
    for _ in 0..80 {
        s.tick();
    }
    let ahead = Keys { forward: true, ..Default::default() };
    let parts = [
        ("走", ahead, 30, Pose::Standing),
        ("横着走", Keys { left: true, ..Default::default() }, 20, Pose::Standing),
        ("疾跑", Keys { sprint: true, ..ahead }, 30, Pose::Standing),
        ("边跑边跳", Keys { sprint: true, jump: true, ..ahead }, 30, Pose::Standing),
        ("潜行", Keys { shift: true, ..ahead }, 30, Pose::Crouching),
        ("站住", Keys::default(), 20, Pose::Standing),
    ];
    let mut sprinted = false;
    for (what, keys, n, pose) in parts {
        s.press(yi, keys);
        for t in 0..n {
            s.on(yi, |g, _| g.player.y_rot += 3.0);
            s.tick();
            s.same(yi, &format!("{what}第 {t} 刻"));
            if what.ends_with('走') {
                let (a, b) = (s.g.body_of(yi).unwrap().bob, s.copy(yi).unwrap().player.bob);
                assert!((a - b).abs() < 1e-3, "{what}第 {t} 刻：披风飘多高 {a} 和 {b}");
            }
            sprinted |= s.copy(yi).unwrap().player.sprinting;
        }
        assert_eq!(s.copy(yi).unwrap().player.pose, pose, "前提：{what}的姿势");
    }
    assert!(sprinted, "前提：跑起来了");

    // 头顶压一层石头，只剩一格高
    let p = s.g.body_of(yi).unwrap().pos.floor().as_ivec3();
    for x in -2..=2 {
        for z in -2..=2 {
            s.w.0.insert([p.x + x, 65, p.z + z], world::STONE);
        }
    }
    for t in 0..20 {
        s.tick();
        s.same(yi, &format!("趴下第 {t} 刻"));
    }
    assert_eq!(s.copy(yi).unwrap().player.pose, Pose::Crawling, "前提：趴下了");

    // 高处张开鞘翅
    s.on(yi, |g, _| {
        g.inv.armor[2] = st("elytra");
        let p = &mut g.player;
        (p.pos, p.delta, p.on_ground) = (DVec3::new(0.5, 200.0, 0.5), DVec3::new(0.0, -0.3, 0.8), false);
        p.old_pos = p.pos;
    });
    // 刚离地的几刻还算在地上（跑酷的规则），张不开
    for _ in 0..10 {
        s.tick();
    }
    s.on(yi, |g, _| g.player.gliding = 1);
    for t in 0..40 {
        s.tick();
        let (a, b) = (s.g.body_of(yi).unwrap(), &s.copy(yi).unwrap().player);
        assert!(a.pos.distance(b.pos) < 1e-6 && a.shown() == b.shown(), "飞的第 {t} 刻：{:?} 和 {:?}", (a.pos, a.shown()), (b.pos, b.shown()));
    }
    assert_eq!(s.copy(yi).unwrap().player.pose, Pose::Gliding, "前提：在飞");
}

// player-sync / 别的玩家由包更新 / 受伤和死亡
#[test]
fn 受伤和死亡() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    for _ in 0..80 {
        s.tick();
    }
    s.on(yi, |g, _| assert!(g.player.hurt(Cause::Generic, 2.0), "前提：打得着"));
    s.tick();
    assert!(s.copy(yi).unwrap().player.vitals.hurt_time > 0, "副本里在闪红");
    for t in 0..25 {
        s.tick();
        s.same(yi, &format!("受伤后第 {t} 刻"));
    }
    assert_eq!(s.copy(yi).unwrap().player.vitals.hurt_time, 0);
    s.on(yi, |g, _| g.player.hurt(Cause::Generic, 100.0));
    for t in 0..30 {
        s.tick();
        let (a, b) = (&s.g.body_of(yi).unwrap().vitals, &s.copy(yi).unwrap().player.vitals);
        assert_eq!((a.dead.is_some(), a.death_time), (b.dead.is_some(), b.death_time), "死后第 {t} 刻");
    }
    assert!(s.copy(yi).unwrap().player.vitals.death_time > 10, "前提：在倒下");
}

// player-sync / 别的玩家由包更新 / 换手里的东西和护甲
#[test]
fn 换手里的东西和护甲() {
    let mut s = Stage::new();
    // 装着饰品栏
    s.g.lv.set_hooks(crate::testkit::curios());
    s.r.entities.people.slots = crate::testkit::curios_inv().extra.table().clone();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    s.on(yi, |g, _| {
        g.inv = crate::testkit::curios_inv();
        g.inv.items[0] = st("iron_sword");
        g.inv.items[3] = st("poppy");
        g.inv.extra.slots[0] = st("elytra");
    });
    s.tick();
    let p = s.copy(yi).unwrap();
    assert_eq!((p.inv.selected_stack(), p.inv.extra.slots[0].clone()), (st("iron_sword"), st("elytra")));
    s.on(yi, |g, _| {
        g.inv.selected = 3;
        g.inv.offhand = st("torch");
        g.inv.armor = [st("hazmat_boots"), None, st("elytra"), None];
        g.inv.extra.hidden[0] = true;
    });
    s.tick();
    let p = s.copy(yi).unwrap();
    assert_eq!((p.inv.selected_stack(), p.inv.offhand.clone()), (st("poppy"), st("torch")));
    assert_eq!(p.inv.armor, [st("hazmat_boots"), None, st("elytra"), None]);
    assert_eq!(p.inv.extra.slots[0], None, "藏起来的看不见");
}

// player-sync / 别的玩家由包更新 / 骑乘
#[test]
fn 骑乘() {
    let mut s = Stage::new();
    s.g.mobs.freeze = true;
    let at = DVec3::new(4.5, 64.0, 2.5);
    let yi = s.join("乙", at);
    let pig = s.g.mobs.spawn(Kind::Pig, at, false, false);
    let i = s.g.mobs.find(pig).unwrap();
    s.g.mobs.list[i].set(flag::SADDLE, true);
    s.on(yi, |g, _| g.ride = Some(pig));
    for t in 0..5 {
        s.tick();
        assert_eq!(s.copy(yi).unwrap().player.pos, s.g.body_of(yi).unwrap().pos, "骑着第 {t} 刻");
    }
    assert!(s.copy(yi).unwrap().player.riding, "坐着");
    s.on(yi, |g, _| g.ride = None);
    s.tick();
    s.tick();
    assert!(!s.copy(yi).unwrap().player.riding, "下来了");
}

// player-sync / 别的玩家由包更新 / 挥手
#[test]
fn 挥手() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    s.tick();
    s.tick();
    assert!(!s.copy(yi).unwrap().swing.active);
    s.on(yi, |g, _| g.hands_on.events.push(Event::Swing));
    s.tick();
    let mut moving = 0;
    for _ in 0..20 {
        moving += (s.copy(yi).unwrap().swing.animation > 0.0) as u32;
        s.tick();
    }
    assert_eq!(moving, 6, "一次挥 6 刻");
    assert!(!s.copy(yi).unwrap().swing.active, "只挥一次");
}

// player-sync / 旁观的玩家只有旁观者看得见 / 切成旁观
#[test]
fn 切成旁观() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    s.tick();
    s.sees(&[yi], "都是生存");
    s.on(yi, |g, _| g.player.set_mode(GameMode::Spectator));
    s.tick();
    s.sees(&[], "乙旁观");
    s.on(yi, |g, _| g.player.set_mode(GameMode::Survival));
    s.tick();
    s.sees(&[yi], "乙回到生存");
}

// player-sync / 旁观的玩家只有旁观者看得见 / 旁观者看旁观者
#[test]
fn 旁观者看旁观者() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 2.5));
    for id in [PLAYER, yi] {
        s.on(id, |g, _| g.player.set_mode(GameMode::Spectator));
    }
    s.tick();
    s.sees(&[yi], "两个都旁观");
    assert_eq!(s.copy(yi).unwrap().player.mode, GameMode::Spectator);
}

/// 乙站在 `far` 格外时，甲看见的名字。
fn shown_at(s: &mut Stage, yi: u32, far: f64) -> Vec<String> {
    s.on(yi, |g, _| {
        g.player.pos = FEET + DVec3::X * far;
        g.player.old_pos = g.player.pos;
    });
    s.tick();
    names(&s.r, FEET, 1.0).into_iter().map(|n| n.0).collect()
}

// player-sync / 头顶的名字 / 距离
#[test]
fn 名字的距离() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 0.5));
    assert_eq!(shown_at(&mut s, yi, 63.0), ["乙"]);
    assert!(shown_at(&mut s, yi, 65.0).is_empty(), "65 格外没有名字");
}

// player-sync / 头顶的名字 / 看得清
#[test]
fn 名字盖在画面上() {
    use crate::gui::{Gui, canvas::Canvas};
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 0.5));
    let mut gui = Gui::new(None, None, "en_us");
    // 站在 FEET、朝 +x 看，视野竖直 90°
    let view = glam::Mat4::look_to_rh(glam::Vec3::ZERO, glam::Vec3::X, glam::Vec3::Y);
    let look = glam::Mat4::perspective_infinite_reverse_rh(90f32.to_radians(), 2.0, 0.05) * view;
    let mut draw = |s: &Stage, m: glam::Mat4| {
        let mut cv = Canvas::new(3.0, gui.atlas.white);
        crate::people::overlay_names(&mut cv, &mut gui, &s.r, (FEET, m), glam::Vec2::new(800.0, 400.0), 1.0);
        assert_eq!((cv.scale, cv.xf), (3.0, None), "画完还原");
        cv.verts
    };
    let mut plate = |s: &mut Stage, far: f64| {
        shown_at(s, yi, far);
        let v = draw(s, look);
        // 先是底板（四分之一黑），后面是字（一半透明的白）
        assert!(v.len() > 6, "有底板也有字");
        assert_eq!(v[0].color, [0.0, 0.0, 0.0, 63.0 / 255.0]);
        assert!(v[6..].iter().all(|v| v.color == [1.0, 1.0, 1.0, 128.0 / 255.0]), "不受光的白字");
        let (lo, hi) = v[..6].iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(a, b), v| (std::array::from_fn(|i| a[i].min(v.pos[i])), std::array::from_fn(|i| b[i].max(v.pos[i]))));
        (lo, hi)
    };
    let (lo, hi) = plate(&mut s, 5.0);
    // 1 格在 5 格外是 200 / 5 = 40 像素；底板高 10 个字像素 = 0.25 格
    assert!((hi[1] - lo[1] - 10.0).abs() < 0.01, "高 {}", hi[1] - lo[1]);
    // 底板的下沿在脚上面 1.8 + 0.5 - 0.225 格
    assert!((hi[1] - (200.0 - 2.075 * 40.0)).abs() < 0.01, "下沿 {}", hi[1]);
    assert!((lo[0] + hi[0]) / 2.0 > 398.0 && (lo[0] + hi[0]) / 2.0 < 402.0, "左右居中：{lo:?} {hi:?}");
    let (lo, hi) = plate(&mut s, 10.0);
    assert!((hi[1] - lo[1] - 5.0).abs() < 0.01, "远一倍小一半");
    // 背后的不画
    assert!(draw(&s, glam::Mat4::perspective_infinite_reverse_rh(90f32.to_radians(), 2.0, 0.05) * glam::Mat4::look_to_rh(glam::Vec3::ZERO, -glam::Vec3::X, glam::Vec3::Y)).is_empty());
    // 潜行的只有世界里的那一份
    s.press(yi, Keys { shift: true, ..Default::default() });
    s.tick();
    assert_eq!(shown_at(&mut s, yi, 5.0), ["乙"], "前提：看得见潜行的名字");
    assert!(draw(&s, look).is_empty());
}

// player-sync / 头顶的名字 / 潜行
#[test]
fn 潜行的名字() {
    let mut s = Stage::new();
    let yi = s.join("乙", DVec3::new(4.5, 64.0, 0.5));
    assert_eq!(shown_at(&mut s, yi, 40.0), ["乙"], "前提：站着时 40 格外看得见");
    s.press(yi, Keys { shift: true, ..Default::default() });
    s.tick();
    assert!(shown_at(&mut s, yi, 40.0).is_empty(), "潜行的 40 格外看不见");
    assert_eq!(shown_at(&mut s, yi, 30.0), ["乙"]);
}

// player-sync / 玩家照自己眼睛那里的光 / 镜头在暗处、着火
#[test]
fn 照自己眼睛那里的光() {
    use crate::camera::{CameraType, Controller};
    // 只有眼睛那一格亮，镜头那里全黑（贴着墙时镜头的那一格在墙边，光照还没算好也是黑的）
    let light = |x: i32, y: i32, z: i32| if (x, y, z) == (0, 65, 0) { (15, 3) } else { (0, 0) };
    let cam = FEET + DVec3::new(0.0, 2.0, 4.0);
    let lit = |v: &crate::blockitem::Verts| {
        assert!(!v.solid.is_empty(), "前提：画了东西");
        v.solid.iter().map(|v| v.light.map(|l| (l * 15.0).round() as u8)).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>()
    };
    let mut c = Controller::new(FEET, GameMode::Survival);
    for camera in [CameraType::ThirdBack, CameraType::ThirdFront, CameraType::FirstPerson] {
        for (fire, want) in [(0, [15, 3]), (100, [15, 15])] {
            c.camera_type = camera;
            c.game.player.vitals.fire = fire;
            let mut v = crate::blockitem::Verts::default();
            c.entity_vertices(cam, &mut v, light, None, &mut crate::things::Maps::default());
            assert_eq!(lit(&v), [want], "自己，{camera:?}，火 {fire}");
        }
    }
    // 别人的也一样
    let mut s = Stage::new();
    let yi = s.join("乙", FEET);
    for (fire, want) in [(0, [15, 3]), (100, [15, 15])] {
        s.on(yi, |g, _| g.player.vitals.fire = fire);
        s.tick();
        assert_eq!(s.copy(yi).unwrap().player.vitals.fire > 0, fire > 0, "前提：副本里着没着火");
        let mut v = crate::blockitem::Verts::default();
        let eye = crate::people::Eye { pos: cam, turn: glam::Quat::IDENTITY, yaw: 0.0, pt: 1.0 };
        crate::people::emit(&mut v, &s.r, None, &s.g, &Default::default(), eye, light);
        assert_eq!(lit(&v), [want], "别人，火 {fire}");
    }
}
