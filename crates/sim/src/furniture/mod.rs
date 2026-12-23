//! 重制版家具模组：方块里存的东西，以及右键每种家具有什么反应。
//!
//! 摆放和连接在 shape.rs，供电在 power.rs，厨房在 kitchen.rs，水槽马桶在 water.rs，工作台和邮箱在 bench.rs。
//! 和原模组的做法不一样的地方（结果一样）：
//! - 电网不再每刻从每台发电机搜一遍，只有连线、开关、发电机状态变了才重算；
//! - 没加载的地方也算在电网里，等走近了再把亮灭补上。

pub mod bench;
pub mod kitchen;
pub mod power;
pub mod shape;
pub mod water;

use crate::item::Stack;
use crate::level::{BlockEntity, Event, Kind, kind};
use crate::place::*;
use crate::uses::{Did, Hand, Menu};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use world::BlockId;
use world::blocks::opposite;

fn zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 炉子、烤架、烤箱里的一个位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cook {
    pub time: u16,
    pub total: u16,
    /// 翻过面了。
    pub flipped: bool,
    /// 放上去时玩家朝哪（0 南 1 西 2 北 3 东）。
    pub rot: u8,
}

/// 家具里除了物品以外存的东西。大多数家具只用其中几项。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// 0 不通电，1 用电的，2 发电机，3 灯的开关。
    #[serde(skip_serializing_if = "zero")]
    pub node: u8,
    /// 电线连着谁（两头都记）。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<[i32; 3]>,
    #[serde(skip_serializing_if = "zero")]
    pub powered: bool,
    /// 开关开着。
    #[serde(skip_serializing_if = "zero")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "zero")]
    pub overloaded: bool,
    /// 发电机：剩的电、这份燃料总共多少、带着几个电器。
    #[serde(skip_serializing_if = "zero")]
    pub energy: u32,
    #[serde(skip_serializing_if = "zero")]
    pub total: u32,
    #[serde(skip_serializing_if = "zero")]
    pub nodes: u16,
    /// 水槽里：1 水 2 岩浆，多少（一桶 1000）。
    #[serde(skip_serializing_if = "zero")]
    pub fluid: u8,
    #[serde(skip_serializing_if = "zero")]
    pub amount: u16,
    /// 门垫的画：14 × 10，每格一个调色板编号。空 = 还没画。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub image: Vec<u8>,
    /// 电视：频道、换台前的频道、雷雨前的频道 + 1、还有几刻换好、雷雨计时、锁住。
    #[serde(skip_serializing_if = "zero")]
    pub channel: u8,
    #[serde(skip_serializing_if = "zero")]
    pub before: u8,
    #[serde(skip_serializing_if = "zero")]
    pub calm: u8,
    #[serde(skip_serializing_if = "zero")]
    pub flick: u8,
    #[serde(skip_serializing_if = "zero")]
    pub timer: u16,
    #[serde(skip_serializing_if = "zero")]
    pub lock: bool,
    /// 正在做的那一份：几刻了、一共几刻；这一刻在不在干活。
    #[serde(skip_serializing_if = "zero")]
    pub time: u16,
    #[serde(skip_serializing_if = "zero")]
    pub need: u16,
    #[serde(skip_serializing_if = "zero")]
    pub working: bool,
    #[serde(skip_serializing_if = "zero")]
    pub cook: [Cook; 4],
    /// 盘子、锅里的东西朝哪；锅：翻过面了、该翻面了。
    #[serde(skip_serializing_if = "zero")]
    pub rot: u8,
    #[serde(skip_serializing_if = "zero")]
    pub flipped: bool,
    #[serde(skip_serializing_if = "zero")]
    pub turn: bool,
    /// 工作台选中的配方 + 1；只用自己的材料（不翻旁边的箱子）。
    #[serde(skip_serializing_if = "zero")]
    pub recipe: u16,
    #[serde(skip_serializing_if = "zero")]
    pub alone: bool,
    /// 是邮箱；邮箱、门铃的名字。
    #[serde(skip_serializing_if = "zero")]
    pub letters: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// 食物模组：炉灶每格烤了几刻、要几刻；厨锅这锅饭要装在什么里；砧板上插着的是刻木头的工具。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cooks: Vec<[u16; 2]>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub vessel: String,
    #[serde(skip_serializing_if = "zero")]
    pub carved: bool,
    /// 还没塞进邮箱的包裹（存档另外写）。
    #[serde(skip)]
    pub queue: Vec<Stack>,
}

impl Home {
    /// 有没有要存的。
    pub fn worth(&self) -> bool {
        !self.queue.is_empty() || *self != Home { node: self.node, letters: self.letters, ..Default::default() }
    }
}

/// 有几格。
pub(crate) fn slots(k: Kind) -> usize {
    match k {
        Kind::Drawer | Kind::MailBox => 9,
        Kind::Cupboard => 27,
        Kind::Jar => 18,
        Kind::Grill => 13,
        Kind::Workbench => 12,
        Kind::Stove | Kind::PostBox => 6,
        Kind::Board => 5,
        Kind::Recycle => 3,
        Kind::Freezer | Kind::Microwave | Kind::Toaster => 2,
        Kind::Dish | Kind::Pan | Kind::Generator => 1,
        _ => crate::food::slots(k),
    }
}

pub(crate) fn has_entity(k: Kind) -> bool {
    slots(k) > 0 || node(k) > 0 || matches!(k, Kind::Tank | Kind::Toilet | Kind::Mat)
}

pub(crate) fn ticks(k: Kind) -> bool {
    matches!(
        k,
        Kind::Generator | Kind::Stove | Kind::Freezer | Kind::Microwave | Kind::Toaster | Kind::Grill | Kind::Recycle | Kind::MailBox | Kind::Tv | Kind::Fan
    )
}

pub const SOURCE: u8 = 2;
pub const SWITCH: u8 = 3;

/// 电线接不接得上（Home::node）。
pub fn node(k: Kind) -> u8 {
    match k {
        Kind::Generator => SOURCE,
        Kind::Switch => SWITCH,
        Kind::Light
        | Kind::Fan
        | Kind::Doorbell
        | Kind::Stove
        | Kind::Freezer
        | Kind::Microwave
        | Kind::Toaster
        | Kind::Recycle
        | Kind::Tv
        | Kind::Computer
        | Kind::Workbench => 1,
        _ => 0,
    }
}

/// 新放下的家具。
pub(crate) fn fresh(k: Kind) -> Option<Box<Home>> {
    has_entity(k).then(|| Box::new(Home { node: node(k), letters: k == Kind::MailBox, ..Default::default() }))
}

/// 这件家具的正面朝哪（facing 的反面）。
pub fn front(id: BlockId) -> usize {
    opposite(facing_of(id))
}

/// 朝着这个方向的 yaw。
pub fn yaw(d: usize) -> f32 {
    match d {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    }
}

/// Direction.get2DDataValue。
fn turn(yaw: f32) -> u8 {
    ((yaw / 90.0 + 0.5).floor() as i32 & 3) as u8
}

/// 电视频道：(名字, 声音, 换台时的权重)。
pub const CHANNELS: [(&str, &str, i32); 12] = [
    ("white_noise", "white_noise", 0),
    ("black_noise", "white_noise", 0),
    ("herobrine", "colour_test", 0),
    ("heart_screensaver", "", 10),
    ("colour_test", "colour_test", 1),
    ("dance_music", "dance_music", 10),
    ("villager_news", "villager_news", 10),
    ("rip_blizzard", "chirp_song", 5),
    ("ocean_sunset", "ocean_sunset", 10),
    ("block_game", "blocky_game", 10),
    ("pong", "retro_song", 10),
    ("silly_face", "", 10),
];
const NOISE: u8 = 0;
const BLACK: u8 = 1;
const WATCHER: u8 = 2;
const TEST_CARD: u8 = 4;
pub const SUNSET: u8 = 8;

/// 吊扇的叶片打得到的范围（相对方块）。
pub fn blades(f: usize) -> [[f64; 3]; 2] {
    match f {
        UP => [[-0.625, 0.5, -0.625], [1.625, 0.625, 1.625]],
        DOWN => [[-0.625, 0.375, -0.625], [1.625, 0.5, 1.625]],
        N => [[-0.625, -0.625, 0.375], [1.625, 1.625, 0.5]],
        S => [[-0.625, -0.625, 0.5], [1.625, 1.625, 0.625]],
        E => [[0.5, -0.625, -0.625], [0.625, 1.625, 1.625]],
        _ => [[0.375, -0.625, -0.625], [0.5, 1.625, 1.625]],
    }
}

impl BlockEntity {
    pub fn home(&mut self) -> &mut Home {
        self.home.get_or_insert_with(Default::default)
    }
}

pub(crate) const CENTER: DVec3 = DVec3::splat(0.5);

impl crate::level::Level {
    /// 这一格家具存的东西（没有就是空的）。
    pub fn home_at(&self, p: IVec3) -> &Home {
        static NONE: std::sync::LazyLock<Home> = std::sync::LazyLock::new(Home::default);
        self.entities.get(&p).and_then(|b| b.home.as_deref()).unwrap_or(&NONE)
    }
}

impl Edits<'_> {
    pub(crate) fn home(&mut self, p: IVec3) -> &mut Home {
        self.entity(p).home()
    }

    /// 家具模组的声音。
    pub(crate) fn play(&mut self, at: DVec3, name: &str, volume: f32, pitch: f32) {
        self.lv.events.push(Event::Sound { pos: at, name: format!("furniture.{name}"), volume, pitch });
    }

    /// 往上一弹掉出来。
    pub(crate) fn toss(&mut self, pos: DVec3, up: f64, stack: Stack) {
        self.lv.events.push(Event::Throw { pos, vel: DVec3::new(0.0, up, 0.0), stack });
    }

    pub(crate) fn soft(&mut self) -> f32 {
        0.9 + 0.1 * self.float()
    }

    /// 右键家具。
    pub(crate) fn use_home(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let k = kind(id);
        let sit = |y: f64, yaw: Option<f32>| Did::Sit { pos: p, at: p.as_dvec3() + DVec3::new(0.5, y / 16.0, 0.5), yaw };
        match k {
            Kind::Stool => sit(8.0, None),
            Kind::Sofa => sit(10.0, Some(yaw(front(id)))),
            Kind::Chair => {
                let tucked = on(id, "tucked");
                if u.shift && tag(self.get(p + vec(front(id))), "refurbished_furniture:tuckable") {
                    self.set(p, withb(id, "tucked", !tucked));
                    let pitch = self.soft();
                    self.play(p.as_dvec3() + CENTER, "block.chair.slide", 1.0, pitch);
                    return Did::Done;
                }
                if tucked { Did::Done } else { sit(10.0, Some(yaw(front(id)))) }
            }
            Kind::Toilet => match self.use_tank(p, id, u, h) {
                Did::Pass if u.point.y - p.y as f64 <= 0.6251 => sit(10.0, Some(yaw(front(id)))),
                Did::Pass => Did::Done,
                d => d,
            },
            Kind::Tank => match self.use_tank(p, id, u, h) {
                Did::Pass => Did::Done,
                d => d,
            },
            Kind::Drawer | Kind::Cupboard => {
                let any = is(id, "CrateBlock") || is(id, "CoolerBlock");
                if any || u.face == front(id) { Did::Open(Menu::Chest(p, None)) } else { Did::Pass }
            }
            Kind::MailBox => {
                if on(id, "enabled") {
                    self.set(p, withb(id, "enabled", false));
                }
                Did::Open(Menu::Chest(p, None))
            }
            Kind::Workbench | Kind::Generator | Kind::Recycle | Kind::PostBox => Did::Open(Menu::Device(p)),
            Kind::Stove | Kind::Freezer | Kind::Microwave => {
                if u.face == front(id) { Did::Open(Menu::Device(p)) } else { Did::Pass }
            }
            Kind::Computer => {
                if u.face != front(id) {
                    Did::Pass
                } else if on(id, "powered") {
                    Did::Open(Menu::Computer(p))
                } else {
                    Did::Done
                }
            }
            Kind::Dish => self.use_dish(p, u, h),
            Kind::Jar => self.use_jar(p, h),
            Kind::Pan => self.use_pan(p, u, h),
            Kind::Grill => self.use_grill(p, u, h),
            Kind::Toaster => self.use_toaster(p, id, u, h),
            Kind::Board => self.use_board(p, h),
            Kind::Fan => {
                self.set(p, withb(id, "lit", !on(id, "lit")));
                Did::Done
            }
            Kind::Switch => {
                self.flip(p, !self.lv.wired(p).is_some_and(|h| h.enabled));
                Did::Done
            }
            Kind::Doorbell => {
                if on(id, "enabled") || !self.home(p).powered {
                    return Did::Done;
                }
                self.set(p, withb(id, "enabled", true));
                self.lv.schedule(p, 20, 0, false);
                self.play(p.as_dvec3() + CENTER, "block.doorbell.chime", 1.0, 1.0);
                Did::Done
            }
            Kind::Tv => {
                if self.change_channel(p, id) { Did::Done } else { Did::Pass }
            }
            _ => Did::Pass,
        }
    }

    /// 灯的开关，或者电器的总开关。
    pub fn flip(&mut self, p: IVec3, to: bool) {
        let id = self.get(p);
        self.home(p).enabled = to;
        self.lv.power = true;
        if kind(id) != Kind::Switch {
            return;
        }
        self.set(p, withb(id, "enabled", to));
        let back = match world::blocks::reg().get(id, "face") {
            Some("floor") => vec(DOWN),
            Some("ceiling") => vec(UP),
            _ => vec(opposite(facing_of(id))),
        };
        self.play(p.as_dvec3() + CENTER + back.as_dvec3() * 0.5, "block.lightswitch.flick", 0.7, if to { 1.0 } else { 0.8 });
    }

    fn use_dish(&mut self, p: IVec3, u: &Use, h: &mut Hand) -> Did {
        let have = self.entity(p).items[0];
        if let Some(food) = have
            && h.seated
            && (h.hungry || crate::vitals::food(food.name()).is_some_and(|f| f.always))
            && crate::vitals::food(food.name()).is_some()
        {
            h.meal = Some(food);
            if !h.creative {
                self.entity(p).items[0] = food.with(food.count - 1);
            }
            return Did::Done;
        }
        match (have, *h.held) {
            (None, Some(s)) => {
                let be = self.entity(p);
                be.items[0] = Some(Stack { count: 1, ..s });
                be.home().rot = turn(u.yaw);
                h.spend();
                Did::Done
            }
            (Some(s), _) => {
                self.entity(p).items[0] = None;
                self.toss(p.as_dvec3() + DVec3::new(0.5, 0.1, 0.5), 0.2, s);
                Did::Done
            }
            _ => Did::Pass,
        }
    }

    fn use_jar(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let Some(s) = *h.held else { return Did::Pass };
        let be = self.entity(p);
        if be.items[0].is_some_and(|f| !f.same(&s)) {
            return Did::Done;
        }
        let Some(i) = be.items.iter().position(|x| x.is_none()) else { return Did::Done };
        be.items[i] = Some(Stack { count: 1, ..s });
        h.spend();
        self.play(p.as_dvec3() + CENTER, "block.storage_jar.insert_item", 1.0, 0.9 + 0.3 * (i + 1) as f32 / 18.0);
        self.analog_changed(p);
        Did::Done
    }

    /// 打开、关上家具的门：声音、样子。
    pub(crate) fn home_door(&mut self, q: IVec3, id: BlockId, open: bool) {
        let word = if open { "open" } else { "close" };
        let pitch = self.soft();
        let at = q.as_dvec3() + CENTER + vec(front(id)).as_dvec3() * 0.5;
        if is(id, "CrateBlock") {
            let pitch = 0.7 + 0.1 * self.float();
            self.lv.sound(q, format!("block.barrel.{word}"), 0.5, pitch);
        } else if let Some(n) = [("KitchenDrawerBlock", "kitchen_drawer"), ("DrawerBlock", "drawer"), ("CoolerBlock", "cooler"), ("FreezerBlock", "freezer"), ("FridgeBlock", "fridge"), ("StorageCabinetBlock", "cabinet"), ("MicrowaveBlock", "microwave"), ("StoveBlock", "stove")]
            .into_iter()
            .find(|c| is(id, c.0))
        {
            self.play(at, &format!("block.{}.{word}", n.1), 1.0, pitch);
        }
        self.set(q, withb(id, "open", open));
    }

    /// 换台：先是一阵雪花，再跳到别的频道。
    pub fn change_channel(&mut self, p: IVec3, id: BlockId) -> bool {
        if !on(id, "powered") {
            return false;
        }
        let wait = 5 + (self.float() * 15.0) as u8;
        let h = self.home(p);
        if h.flick == 0 && !h.lock {
            (h.before, h.channel, h.flick) = (h.channel, NOISE, wait);
        }
        true
    }

    /// 电视：换台落定；雷雨天没信号，等上一分钟会有别的东西冒出来。
    pub(crate) fn tick_tv(&mut self, p: IVec3, id: BlockId) {
        let storm = self.lv.weather.thundering && self.lv.weather.raining;
        let r = self.float();
        let h = self.home(p);
        if h.flick > 0 {
            h.flick -= 1;
            if h.flick == 0 {
                let all = || (0..CHANNELS.len() as u8).filter(|&c| CHANNELS[c as usize].2 > 0 && c != h.before);
                let mut pick = (r * (all().map(|c| CHANNELS[c as usize].2).sum::<i32>() + 1) as f32) as i32;
                h.channel = if storm {
                    TEST_CARD
                } else {
                    all()
                        .find(|&c| {
                            pick -= CHANNELS[c as usize].2;
                            pick < 0
                        })
                        .or(all().last())
                        .unwrap()
                };
            }
        }
        if !on(id, "powered") {
            h.timer = 0;
            return;
        }
        if storm {
            if h.calm == 0 {
                if h.channel != NOISE {
                    (h.calm, h.channel) = (h.channel + 1, TEST_CARD);
                }
                return;
            }
            match h.channel {
                TEST_CARD => {
                    h.timer += 1;
                    if h.timer >= 1200 {
                        (h.channel, h.timer) = (WATCHER, 0);
                    }
                }
                WATCHER => {
                    h.timer += 1;
                    if h.timer >= 100 {
                        (h.channel, h.timer, h.lock) = (BLACK, 0, true);
                    }
                }
                _ => {}
            }
        } else if h.calm > 0 {
            h.channel = h.calm - 1;
            (h.calm, h.lock, h.timer) = (0, false, 0);
        }
    }

    /// 门垫画好了。
    pub fn paint_mat(&mut self, p: IVec3, image: &[u8]) {
        if kind(self.get(p)) == Kind::Mat && image.len() == MAT_W * MAT_H {
            let h = self.home(p);
            if h.image.is_empty() {
                h.image = image.to_vec();
            }
        }
    }

    /// 电视遥控器：16 格以内对着屏幕按。
    pub fn remote(&mut self, eye: DVec3, look: DVec3) -> bool {
        let Some(hit) = crate::collide::pick_block(self, eye, look, 16.0) else { return false };
        let id = self.get(hit.pos);
        kind(id) == Kind::Tv && dir_of(hit.normal) == front(id) && self.change_channel(hit.pos, id)
    }

    /// 画过的门垫拿在手里时带着画。
    pub(crate) fn mat_tag(&self, p: IVec3) -> u32 {
        match self.lv.entities.get(&p).and_then(|b| b.home.as_ref()) {
            Some(h) if !h.image.is_empty() => mat_id(&h.image),
            _ => 0,
        }
    }

    /// 放下一件家具之后：门垫带着画。
    pub fn home_placed(&mut self, p: IVec3, s: Stack) {
        if kind(self.get(p)) == Kind::Mat && s.tag != 0 {
            self.home(p).image = mat_image(s.tag);
        }
    }

    pub(crate) fn tick_fan(&mut self, p: IVec3, id: BlockId) {
        if !on(id, "powered") {
            return;
        }
        let [a, b] = blades(facing_of(id));
        let (a, b) = (p.as_dvec3() + DVec3::from(a), p.as_dvec3() + DVec3::from(b));
        let bb = crate::collide::Aabb { min: a, max: b };
        for i in 0..self.lv.bodies.len() {
            if self.lv.bodies[i].living && self.lv.bodies[i].bbox.intersects(&bb) {
                self.lv.events.push(Event::Slice { body: i, damage: 0.5 });
            }
        }
    }
}

pub const MAT_W: usize = 14;
pub const MAT_H: usize = 10;
/// 门垫能用的颜色（0 = 透明）。
pub const MAT_COLORS: [u32; 16] = [
    0, 0x100A0A, 0x585E53, 0xA5A589, 0xEAE5D1, 0xDEC666, 0x97AB50, 0x516B38, 0x25150F, 0x522732, 0x9C323C, 0xC4663D, 0xE48D80, 0x6392AF, 0x2C3C6A, 0x2C1D34,
];
static MATS: std::sync::RwLock<Vec<&'static [u8]>> = std::sync::RwLock::new(Vec::new());

/// 门垫的画 → 编号（Stack::tag）；一样的只存一份。
pub fn mat_id(image: &[u8]) -> u32 {
    if image.len() != MAT_W * MAT_H {
        return 0;
    }
    let mut t = MATS.write().unwrap();
    let i = t.iter().position(|x| *x == image).unwrap_or_else(|| {
        t.push(Box::leak(image.to_vec().into_boxed_slice()));
        t.len() - 1
    });
    i as u32 + 1
}

pub fn mat_image(id: u32) -> Vec<u8> {
    (id as usize).checked_sub(1).and_then(|i| MATS.read().unwrap().get(i).map(|v| v.to_vec())).unwrap_or_default()
}

/// 蹦床：这一块有多弹（四面八方都连着最弹）。
pub fn springiness(id: BlockId) -> f64 {
    let s = world::blocks::reg().get(id, "shape").unwrap_or("default");
    let (sides, legs) = s.split_once("_with_leg_").map_or((s, 0), |(a, b)| (a, b.split('_').count()));
    let n = if sides == "default" { 0 } else { sides.split('_').count() };
    let straight = matches!(sides, "north_south" | "east_west");
    match (n, legs) {
        (4, 0) => 1.0,
        (4, 1..=3) | (3, 0..=1) => 0.8,
        (2, 0) if !straight => 0.8,
        _ => 0.4,
    }
}

/// 蹦床最高能把人弹多高。
pub const BOUNCE: f64 = 8.0;

/// 站在这块蹦床上起跳时跳跃力乘几（TrampolineBlock.getBlockJumpFactor）。
pub fn spring_jump(id: BlockId) -> f64 {
    (0.22 * BOUNCE * springiness(id)).sqrt() * 2.3
}

/// 从 `fall` 格高落到蹦床上以后往上弹多快。
pub fn spring_bounce(id: BlockId, fall: f64) -> f64 {
    let h = (fall * 2.0).min(BOUNCE * springiness(id) * 0.75 - 0.25).max(0.0);
    (0.22 * (h + 0.25)).sqrt()
}

/// 从座位上下来站哪：前、右、左、后，哪边有地方站就去哪。
pub fn stand_up(get: &dyn Fn(IVec3) -> BlockId, seat: IVec3, f: usize, fits: &dyn Fn(DVec3) -> bool) -> Option<DVec3> {
    for d in [f, cw(f), ccw(f), opposite(f)] {
        let q = seat + vec(d);
        let floor = world::blocks::reg().collision(get(q)).iter().map(|b| b[4]).fold(0.0f32, f32::max) as f64;
        let v = q.as_dvec3() + DVec3::new(0.5, floor, 0.5);
        if floor < 1.0 && fits(v) {
            return Some(v + DVec3::Y * 0.01);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Slot;
    use crate::level::Level;
    use std::collections::HashMap;

    struct Room(HashMap<IVec3, BlockId>, Level);

    impl Room {
        fn new() -> Self {
            let mut m = HashMap::new();
            for x in -8..40 {
                for z in -8..8 {
                    m.insert(IVec3::new(x, 4, z), base("stone"));
                }
            }
            Self(m, Level::new(1))
        }

        fn edit<T>(&mut self, f: impl FnOnce(&mut Edits) -> T) -> T {
            let m = &self.0;
            let view = |p: IVec3| m.get(&p).copied().unwrap_or(world::AIR);
            let mut e = Edits::new(&view, &mut self.1);
            let out = f(&mut e);
            e.flush();
            let done = e.finish();
            self.0.extend(done.into_iter().map(|(p, id)| (IVec3::from(p), id)));
            out
        }

        fn put(&mut self, name: &str, at: [i32; 3]) -> IVec3 {
            let p = IVec3::from(at);
            self.edit(|e| e.set(p, base(name)));
            p
        }

        fn run(&mut self, n: usize) {
            for _ in 0..n {
                let m = &self.0;
                let view = |p: IVec3| m.get(&p).copied().unwrap_or(world::AIR);
                let done = self.1.tick(&view, IVec3::ZERO, 0);
                self.0.extend(done.into_iter().map(|(p, id)| (IVec3::from(p), id)));
            }
        }

        fn lit(&self, p: IVec3) -> bool {
            on(self.0[&p], "powered")
        }

        fn click(&mut self, p: IVec3, face: usize, point: [f64; 3], held: &mut Slot) -> Did {
            self.click_as(p, face, point, held, false)
        }

        fn click_as(&mut self, p: IVec3, face: usize, point: [f64; 3], held: &mut Slot, shift: bool) -> Did {
            let u = Use { pos: p, face, point: p.as_dvec3() + DVec3::from(point), inside: false, yaw: 0.0, pitch: 0.0, shift };
            self.edit(|e| {
                let mut h = Hand { held, creative: false, hungry: true, ate: None, eye: DVec3::ZERO, give: Vec::new(), hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (crate::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() };
                e.use_block(&u, &mut h)
            })
        }

        fn wire(&mut self, a: IVec3, b: IVec3) -> bool {
            self.edit(|e| e.wire_up(Some(a), b, false)) == power::Wired::Linked
        }
    }

    #[test]
    fn electricity() {
        let mut r = Room::new();
        let source = r.put("light_electricity_generator", [0, 5, 0]);
        let switch = r.put("light_lightswitch", [3, 5, 0]);
        let lamp = r.put("white_lamp", [6, 5, 0]);
        let other = r.put("white_lamp", [0, 5, 4]);
        assert!(r.wire(source, switch) && r.wire(switch, lamp) && r.wire(source, other));
        assert!(!r.wire(source, other), "同一根线接了两次");
        r.1.entities.get_mut(&source).unwrap().items[0] = Stack::named("charcoal", 1);
        r.edit(|e| e.toggle_power(source));
        r.run(3);
        assert!(r.lit(source) && r.lit(switch) && r.lit(other) && !r.lit(lamp), "开关关着，后面的灯不该亮");
        r.click(switch, UP, [0.5, 0.5, 0.5], &mut None);
        r.run(2);
        assert!(r.lit(lamp));
        // 拆掉开关：后面的灯灭，线也没了
        r.edit(|e| e.set(switch, world::AIR));
        r.run(2);
        assert!(!r.lit(lamp) && r.lit(other));
        assert_eq!(r.1.wired(source).unwrap().links.len(), 1);
        // 木炭 1600 刻 × 16
        r.run(1600 * 16);
        assert!(!r.lit(source) && !r.lit(other));
    }

    #[test]
    fn overload() {
        let mut r = Room::new();
        let source = r.put("light_electricity_generator", [0, 5, 0]);
        r.1.entities.get_mut(&source).unwrap().items[0] = Stack::named("coal_block", 8);
        let mut last = source;
        for i in 0..66 {
            let p = r.put("white_lamp", [i % 33, 6 + i / 33, 3]);
            assert!(r.wire(last, p));
            last = p;
        }
        r.edit(|e| e.toggle_power(source));
        r.run(3);
        let h = r.1.wired(source).unwrap();
        assert!(h.overloaded && !h.enabled && h.nodes == 66);
        assert!(!r.lit(last));
    }

    #[test]
    fn cooking() {
        let mut r = Room::new();
        let source = r.put("light_electricity_generator", [0, 5, 0]);
        let (stove, cold, toaster) = (r.put("light_stove", [2, 5, 0]), r.put("light_freezer", [4, 5, 0]), r.put("light_toaster", [6, 5, 0]));
        let pan = r.put("frying_pan", [2, 6, 0]);
        for p in [stove, cold, toaster] {
            assert!(r.wire(source, p));
        }
        r.1.entities.get_mut(&source).unwrap().items[0] = Stack::named("coal_block", 8);
        for p in [source, stove, cold] {
            r.edit(|e| e.toggle_power(p));
        }
        r.1.entities.get_mut(&stove).unwrap().items[1] = Stack::named("potato", 2);
        r.1.entities.get_mut(&cold).unwrap().items[0] = Stack::named("water_bucket", 1);
        r.run(3);
        let mut hand = Stack::named("beef", 1);
        r.click(pan, UP, [0.5, 0.1, 0.5], &mut hand);
        assert!(hand.is_none());
        let mut bread = Stack::named("bread_slice", 2);
        r.click(toaster, UP, [0.5, 0.5, 0.5], &mut bread);
        r.click(toaster, UP, [0.5, 0.5, 0.5], &mut bread);
        assert!(bread.is_none());
        r.click_as(toaster, UP, [0.5, 0.5, 0.5], &mut None, true);
        assert!(r.lit(toaster));
        r.run(310);
        assert!(r.1.home_at(pan).turn, "该翻面了");
        assert!(!r.lit(toaster) && r.1.entities[&toaster].items[0].is_none(), "烤好了要弹出来");
        let mut spatula = Stack::named("spatula", 1);
        r.click(pan, UP, [0.5, 0.1, 0.5], &mut spatula);
        r.run(310);
        assert_eq!(r.1.entities[&pan].items[0].unwrap().name(), "cooked_beef");
        let oven = &r.1.entities[&stove].items;
        assert_eq!((oven[4].unwrap().name(), oven[4].unwrap().count), ("baked_potato", 2));
        let ice = &r.1.entities[&cold].items;
        assert_eq!((ice[0].unwrap().name(), ice[1].unwrap().name()), ("bucket", "ice"));
    }

    #[test]
    fn board_and_grill() {
        let mut r = Room::new();
        let board = r.put("oak_cutting_board", [0, 5, 0]);
        let mut bread = Stack::named("bread", 1);
        r.click(board, UP, [0.5, 0.05, 0.5], &mut bread);
        r.click(board, UP, [0.5, 0.05, 0.5], &mut Stack::named("knife", 1));
        assert!(r.1.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "bread_slice" && stack.count == 6)));
        for n in ["bread_slice", "cheese", "bread_slice"] {
            r.click(board, UP, [0.5, 0.05, 0.5], &mut Stack::named(n, 1));
        }
        assert!(r.1.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "cheese_sandwich")));

        let grill = r.put("white_grill", [4, 5, 0]);
        r.click(grill, UP, [0.2, 1.0, 0.2], &mut Stack::named("charcoal", 1));
        r.click(grill, UP, [0.8, 1.0, 0.2], &mut Stack::named("beef", 1));
        r.run(310);
        r.click(grill, UP, [0.8, 1.0, 0.2], &mut Stack::named("spatula", 1));
        r.run(310);
        assert_eq!(r.1.entities[&grill].items[kitchen::COALS + 1].unwrap().name(), "cooked_beef");
    }

    #[test]
    fn water_and_halves() {
        let mut r = Room::new();
        let at = IVec3::new(0, 5, 0);
        let u = Use { pos: at + vec(DOWN), face: UP, point: DVec3::new(0.5, 5.0, 0.5), inside: false, yaw: 0.0, pitch: 60.0, shift: false };
        let far = crate::collide::Aabb::at_feet(DVec3::new(0.5, 5.0, -3.0), 0.6, 1.8);
        r.edit(|e| e.place(base("white_bath"), u, &far)).unwrap();
        let head = at + vec(S);
        assert!(world::blocks::reg().is(r.0[&head], "type", "head"));
        r.click(at, UP, [0.5, 0.5, 0.5], &mut None);
        assert_eq!(r.1.home_at(head).amount, 1000);
        let mut bucket = Stack::named("bucket", 1);
        r.click(head, UP, [0.5, 0.5, 0.5], &mut bucket);
        assert_eq!(bucket.unwrap().name(), "water_bucket");
        r.1.events.clear();
        r.edit(|e| e.dig_quiet(head, None, false));
        assert_eq!(r.0[&at], world::AIR);
        let drops = |r: &Room| r.1.events.iter().filter(|e| matches!(e, Event::Pop { .. })).count();
        assert_eq!(drops(&r), 1);
        // 冰箱：放上下两截，拆哪半都只掉一个，创造不掉
        for (creative, half) in [(false, at), (false, at + vec(UP)), (true, at + vec(UP)), (true, at)] {
            r.edit(|e| e.place(base("light_freezer"), u, &far)).unwrap();
            assert!(is(r.0[&(at + vec(UP))], "FridgeBlock"));
            r.1.events.clear();
            r.edit(|e| e.dig_quiet(half, Stack::named("iron_pickaxe", 1), creative));
            assert!(r.0[&at] == world::AIR && r.0[&(at + vec(UP))] == world::AIR);
            assert_eq!(drops(&r), !creative as usize, "{creative} {half}");
        }
    }

    #[test]
    fn mail_and_bench() {
        let mut r = Room::new();
        let (from, to) = (r.put("post_box", [0, 5, 0]), r.put("oak_mail_box", [9, 5, 0]));
        r.1.entities.get_mut(&from).unwrap().items[2] = Stack::named("diamond", 3);
        r.edit(|e| e.send_mail(from, to, "甲", " 收好 ")).unwrap();
        r.run(2);
        let s = r.1.entities[&to].items[0].unwrap();
        assert!(on(r.0[&to], "enabled"));
        assert_eq!(bench::package_note(&s), ("甲", "收好"));
        r.1.events.clear();
        r.edit(|e| e.open_package(DVec3::ZERO, s));
        assert!(r.1.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "diamond" && stack.count == 3)));

        let b = r.put("workbench", [0, 5, 5]);
        r.put("chest", [1, 5, 5]);
        r.1.entities.get_mut(&IVec3::new(1, 5, 5)).unwrap().items[0] = Stack::named("oak_planks", 3);
        let i = crate::rules::rules().workbench.iter().position(|w| w.out.name() == "oak_chair").unwrap();
        let h = r.1.entities.get_mut(&b).unwrap().home();
        (h.recipe, h.powered) = (i as u16 + 1, true);
        let mut inv = vec![None, Stack::named("oak_planks", 2)];
        assert!(r.edit(|e| e.bench_result(b, &[])).is_none());
        assert_eq!(r.edit(|e| e.bench_make(b, &mut inv)).unwrap().name(), "oak_chair");
        assert_eq!(inv[1].unwrap().count, 1);
    }
}
