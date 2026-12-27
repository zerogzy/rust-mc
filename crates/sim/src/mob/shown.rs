//! 一只生物在客户端看得见的样子（openspec 变更 entity-sync D3、D4）：服务端拿它和上次发的比，客户端照它还原出副本。
//! 画面、声音只许读这里发过去的，和 [`Mob::limbs`] 算出来的。

use super::{Kind, Mob, Tie};
use glam::{DVec3, IVec3};

/// 一项状态的值。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Datum {
    Int(i32),
    Float(f32),
    Cell(Option<IVec3>),
}

/// 每项的编号，也是线上的编号。
pub mod item {
    pub const FLAGS: usize = 0;
    pub const VARIANT: usize = 1;
    pub const COLOR: usize = 2;
    pub const HEALTH: usize = 3;
    pub const MAX_HEALTH: usize = 4;
    pub const HURT: usize = 5;
    pub const DEATH: usize = 6;
    pub const BABY: usize = 7;
    pub const LOVE: usize = 8;
    pub const EAT: usize = 9;
    pub const PECK: usize = 10;
    /// 在打谁：画法只看有没有。
    pub const ANGRY: usize = 11;
    pub const GLOW: usize = 12;
    pub const COOLDOWN: usize = 13;
    pub const FOOD: usize = 14;
    pub const BODY: usize = 15;
    pub const MILK: usize = 16;
    pub const TAKEN: usize = 17;
    pub const CHEW: usize = 18;
    pub const MILL: usize = 19;
    pub const MILL_ROT: usize = 20;
    /// 摞在谁头上（生物自己的编号）。
    pub const ON: usize = 21;
    pub const POST: usize = 22;
    pub const WET: usize = 23;
    /// 腾空时往上的速度（扑起来的姿势）。
    pub const RISE: usize = 24;
    /// 服务端这一刻没让它走。
    pub const STILL: usize = 25;
    /// 猪听着胡萝卜钓竿快跑，一共跑几刻；跑了几刻由骑手的客户端自己数。
    pub const SPUR: usize = 26;
    pub const COUNT: usize = 27;
}

pub type Items = [Datum; item::COUNT];

/// 什么都没有的一只：第一次只发和它不同的。
pub fn blank() -> Items {
    let mut i = [Datum::Int(0); item::COUNT];
    for k in [item::HEALTH, item::MAX_HEALTH, item::MILL_ROT, item::RISE] {
        i[k] = Datum::Float(0.0);
    }
    for k in [item::MILL, item::POST] {
        i[k] = Datum::Cell(None);
    }
    i
}

/// 两边自己往前走一刻：倒计时。和真的对不上的那一刻服务端会重发。
pub fn coast(kind: Kind, items: &mut Items) {
    if items[item::STILL] != Datum::Int(0) {
        return;
    }
    let alive = items[item::DEATH] == Datum::Int(0);
    let mut down = |k: usize| {
        if let Datum::Int(n) = &mut items[k] {
            *n = (*n - 1).max(0);
        }
    };
    [item::HURT, item::COOLDOWN, item::CHEW].into_iter().for_each(&mut down);
    if alive {
        down(item::EAT);
        if kind == Kind::Sparrow || kind.spec().egg.is_some() {
            down(item::PECK);
        }
    }
    if !alive && let Datum::Int(n) = &mut items[item::DEATH] {
        *n += 1;
    }
}

/// 动作的起点：刚出现时就不是默认值的（测试视图、读档），照这几个数开始算。
pub type Start = [f32; 10];

impl Mob {
    /// 现在要让客户端看见的。`frozen` = 整群按住了。
    pub fn shown(&self, frozen: bool) -> Items {
        // 不写 `..`：加了新字段先在这里归类，不归类编译不过。
        #[rustfmt::skip]
        let Mob {
            // 要发的
            flags, variant, color, health, hurt, death, age, love, eat, peck, target, glow, cooldown, care, mill, mill_rot, on, leash, wet, still, spur,
            // 走移动的包
            id: _, kind: _, pos: _, yaw: _, head: _, pitch: _, on_ground, vel,
            // 客户端自己算（[`Mob::limbs`]），刚出现时发一次起点（[`Mob::start`]）
            old: _, yaw_o: _, head_o: _, pitch_o: _, walk: _, stride: _, stride_o: _, stand: _, stand_o: _, flap: _, flap_o: _, spread: _, spread_o: _, beat: _,
            // 模组的字段单独一项（[`Mob::mod_data`]）
            ext: _,
            // 不发：画面和声音用不到（驯服了没有看 `flags`）
            owner: _, slow: _, invul: _, fall: _, act: _, goal: _, pace: _, path: _, stuck: _, grudge: _, attacker: _, attacked: _, scare: _, egg: _, full: _, gaze: _, look: _, look_left: _,
            moved: _, next_step: _, ride: _, led: _, mating: _, bee: _, order: _, menace: _, struck: _, effects: _,
            // 只有副本有
            seen_max: _,
        } = self;
        use Datum::*;
        let mut i = blank();
        i[item::FLAGS] = Int(*flags as i32);
        i[item::VARIANT] = Int(*variant as i32);
        i[item::COLOR] = Int(*color as i32);
        i[item::HEALTH] = Float(*health);
        i[item::MAX_HEALTH] = Float(self.max_hp());
        i[item::HURT] = Int(*hurt as i32);
        i[item::DEATH] = Int(*death as i32);
        i[item::BABY] = Int((*age < 0) as i32);
        i[item::LOVE] = Int((*love > 0) as i32);
        i[item::EAT] = Int(*eat as i32);
        i[item::PECK] = Int(*peck as i32);
        i[item::ANGRY] = Int((*target != 0) as i32);
        i[item::GLOW] = Int((*glow > 0) as i32);
        i[item::COOLDOWN] = Int(*cooldown as i32);
        i[item::FOOD] = Int(care.food as i32);
        i[item::BODY] = Int(care.body as i32);
        i[item::MILK] = Int((care.milk > 0) as i32);
        i[item::TAKEN] = Int(care.taken as i32);
        i[item::CHEW] = Int(care.anim as i32);
        i[item::MILL] = Cell(*mill);
        i[item::MILL_ROT] = Float(*mill_rot);
        i[item::ON] = Int(*on as i32);
        i[item::POST] = Cell(match leash {
            Some(Tie::Post(p)) => Some(*p),
            _ => None,
        });
        i[item::WET] = Int(*wet as i32);
        i[item::RISE] = Float(if *on_ground { 0.0 } else { vel.y as f32 });
        i[item::STILL] = Int((frozen || *still) as i32);
        i[item::SPUR] = Int(spur.1 as i32);
        i
    }

    /// 建一只副本。
    pub fn replica(id: u32, kind: Kind, pos: DVec3, yaw: f32, head: f32, pitch: f32) -> Mob {
        let mut m = Mob { id, kind, pos, old: pos, yaw, yaw_o: yaw, head, head_o: head, pitch, pitch_o: pitch, ..Mob::default() };
        m.enter_world();
        m
    }

    /// [`Mob::shown`] 的反面：把状态放进副本。拴在谁手上、哪只生物上走 `set_entity_link`，这里只管拴在柱子上的。
    pub fn show(&mut self, i: &Items) {
        let int = |k: usize| if let Datum::Int(n) = i[k] { n } else { 0 };
        let float = |k: usize| if let Datum::Float(f) = i[k] { f } else { 0.0 };
        let cell = |k: usize| if let Datum::Cell(c) = i[k] { c } else { None };
        self.flags = int(item::FLAGS) as u32;
        self.variant = int(item::VARIANT) as u8;
        self.color = int(item::COLOR) as u8;
        self.health = float(item::HEALTH);
        self.seen_max = Some(float(item::MAX_HEALTH));
        self.hurt = int(item::HURT) as u8;
        self.death = int(item::DEATH) as u8;
        self.age = -int(item::BABY);
        self.love = int(item::LOVE) as u16;
        self.eat = int(item::EAT) as u8;
        self.peck = int(item::PECK) as u16;
        self.target = int(item::ANGRY) as u32;
        self.glow = int(item::GLOW) as u16;
        self.cooldown = int(item::COOLDOWN) as u8;
        self.care.food = int(item::FOOD) as u8;
        self.care.body = int(item::BODY) as i8;
        self.care.milk = int(item::MILK) as u16;
        self.care.taken = int(item::TAKEN) as u8;
        self.care.anim = int(item::CHEW) as u8;
        self.mill = cell(item::MILL);
        self.mill_rot = float(item::MILL_ROT);
        self.on = int(item::ON) as u32;
        match cell(item::POST) {
            Some(p) => self.leash = Some(Tie::Post(p)),
            None if matches!(self.leash, Some(Tie::Post(_))) => self.leash = None,
            None => {}
        }
        self.wet = int(item::WET) != 0;
        self.vel = DVec3::Y * float(item::RISE) as f64;
        self.still = int(item::STILL) != 0;
        self.spur = (0, int(item::SPUR) as u16);
    }

    /// 动作现在到哪了。
    pub fn start(&self) -> Start {
        [self.walk, self.stride, self.stride_o, self.stand, self.stand_o, self.flap, self.flap_o, self.spread, self.spread_o, self.beat]
    }

    pub fn set_start(&mut self, s: Start) {
        [self.walk, self.stride, self.stride_o, self.stand, self.stand_o, self.flap, self.flap_o, self.spread, self.spread_o, self.beat] = s;
    }
}
