//! 动物的种类和数值。牛猪羊鸡狼狐狸猫照原版 26.3，其余照 Better Animals Plus（ModEntities.java 和各自的 Entity 类）。

use world::climate::Climate;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
#[repr(u8)]
pub enum Kind {
    #[default]
    Cow,
    Pig,
    Sheep,
    Chicken,
    Wolf,
    Fox,
    Cat,
    Deer,
    Reindeer,
    Gazelle,
    Boar,
    BrownBear,
    BlackBear,
    FeralWolf,
    Coyote,
    Badger,
    Squirrel,
    Pheasant,
    Turkey,
    Bee,
    Rat,
    Sparrow,
    Scarecrow,
}

use Kind::*;

pub const ALL: [Kind; 23] = [Cow, Pig, Sheep, Chicken, Wolf, Fox, Cat, Deer, Reindeer, Gazelle, Boar, BrownBear, BlackBear, FeralWolf, Coyote, Badger, Squirrel, Pheasant, Turkey, Bee, Rat, Sparrow, Scarecrow];
/// 是不是枚举里最后声明的种类。故意不写通配分支：加了种类不改这里就编译不过，改的时候把 true 给新的最后一个。
const fn is_last(k: Kind) -> bool {
    match k {
        Cow | Pig | Sheep | Chicken | Wolf | Fox | Cat | Deer | Reindeer | Gazelle | Boar | BrownBear | BlackBear | FeralWolf | Coyote | Badger | Squirrel | Pheasant | Turkey | Bee | Rat | Sparrow => false,
        Scarecrow => true,
    }
}
// 生物计数按 `Kind as usize` 下标存（census），长度取 ALL.len()：ALL 要从 0 起连续、最后一个是最后的种类
const _: () = assert!(is_last(ALL[ALL.len() - 1]));
const _: () = {
    let mut i = 0;
    while i < ALL.len() {
        assert!(ALL[i] as usize == i);
        i += 1;
    }
};

/// 怕人：多远就跑、远处的速度、近处的速度。
#[derive(Clone, Copy)]
pub struct Shy {
    pub range: f64,
    pub far: f32,
    pub near: f32,
}

/// 叫声：平常、受伤、死、脚步，整体音量和音调。
#[derive(Clone, Copy)]
pub struct Voice {
    pub idle: &'static str,
    pub hurt: &'static str,
    pub death: &'static str,
    pub step: &'static str,
    pub volume: f32,
}

pub struct Spec {
    /// 存档和刷怪蛋用的名字。
    pub name: &'static str,
    /// 宽、高（格）。
    pub size: [f64; 2],
    pub hp: f32,
    /// MOVEMENT_SPEED。下面几个速度都是乘它的倍数。
    pub speed: f32,
    pub damage: f32,
    pub stroll: f32,
    /// 受惊时的速度；0 = 不逃。
    pub panic: f32,
    /// 跟着拿食物的人走的速度；0 = 不跟。
    pub tempt: f32,
    /// 喂什么会繁殖。
    pub food: &'static [&'static str],
    /// 小的跟着大的走；0 = 不跟。
    pub parent: f32,
    /// 追着打的速度；0 = 不还手。
    pub chase: f32,
    pub shy: Option<Shy>,
    /// 饿了会猎的。
    pub prey: &'static [Kind],
    /// 低头吃草。
    pub graze: bool,
    /// 鸟：慢慢飘落、不怕摔、会下蛋。
    pub egg: Option<&'static str>,
    /// 能摔多高不受伤（鸟和松鼠不怕摔）。
    pub safe_fall: f32,
    pub variants: u8,
    /// 一群几只。
    pub herd: [u8; 2],
    pub voice: Voice,
    /// 一次能迈多高。
    pub step: f64,
}

const fn voice(idle: &'static str, hurt: &'static str, death: &'static str, step: &'static str, volume: f32) -> Voice {
    Voice { idle, hurt, death, step, volume }
}

const COW_V: Voice = voice("entity.cow.ambient", "entity.cow.hurt", "entity.cow.death", "entity.cow.step", 0.4);
const PIG_V: Voice = voice("entity.pig.ambient", "entity.pig.hurt", "entity.pig.death", "entity.pig.step", 1.0);
const CHICKEN_V: Voice = voice("entity.chicken.ambient", "entity.chicken.hurt", "entity.chicken.death", "entity.chicken.step", 1.0);
const WOLF_V: Voice = voice("entity.wolf.ambient", "entity.wolf.hurt", "entity.wolf.death", "entity.wolf.step", 0.4);
const BEAR_V: Voice = voice("entity.polar_bear.ambient", "entity.polar_bear.hurt", "entity.polar_bear.death", "entity.polar_bear.step", 1.0);
/// 没有自己的叫声：只有受伤的闷响和蹄子声。
const QUIET_V: Voice = voice("", "entity.generic.hurt", "entity.generic.hurt", "entity.sheep.step", 1.0);

const BASE: Spec = Spec {
    name: "",
    size: [0.9, 1.4],
    hp: 10.0,
    speed: 0.2,
    damage: 0.0,
    stroll: 1.0,
    panic: 0.0,
    tempt: 0.0,
    food: &[],
    parent: 0.0,
    chase: 0.0,
    shy: None,
    prey: &[],
    graze: false,
    egg: None,
    safe_fall: 3.0,
    variants: 1,
    herd: [4, 4],
    voice: QUIET_V,
    step: 0.6,
};

const SEEDS: &[&str] = &["wheat_seeds", "melon_seeds", "pumpkin_seeds", "beetroot_seeds", "torchflower_seeds", "pitcher_pod"];
const ROOTS: &[&str] = &["carrot", "potato", "beetroot"];
const DEER_FOOD: &[&str] = &["apple", "golden_apple", "carrot", "golden_carrot", "wheat"];
/// #bee_food。
const FLOWERS: &[&str] = &[
    "dandelion", "open_eyeblossom", "poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "oxeye_daisy", "cornflower", "lily_of_the_valley",
    "wither_rose", "torchflower", "sunflower", "lilac", "peony", "rose_bush", "pitcher_plant", "flowering_azalea_leaves", "flowering_azalea", "mangrove_propagule", "cherry_leaves", "pink_petals",
    "wildflowers", "chorus_flower", "spore_blossom", "cactus_flower",
];
pub const MEAT: &[&str] = &[
    "beef", "cooked_beef", "porkchop", "cooked_porkchop", "mutton", "cooked_mutton", "chicken", "cooked_chicken", "rotten_flesh", "venison_raw", "venison_cooked", "pheasant_raw", "pheasant_cooked",
    "turkey_leg_raw", "turkey_leg_cooked",
];

static SPECS: [Spec; 23] = [
    Spec { name: "cow", panic: 2.0, tempt: 1.25, food: &["wheat"], parent: 1.25, voice: COW_V, ..BASE },
    Spec { name: "pig", size: [0.9, 0.9], speed: 0.25, panic: 1.25, tempt: 1.2, food: ROOTS, parent: 1.1, voice: PIG_V, ..BASE },
    Spec { name: "sheep", size: [0.9, 1.3], hp: 8.0, speed: 0.23, panic: 1.25, tempt: 1.1, food: &["wheat"], parent: 1.1, graze: true, voice: voice("entity.sheep.ambient", "entity.sheep.hurt", "entity.sheep.death", "entity.sheep.step", 1.0), ..BASE },
    Spec { name: "chicken", size: [0.4, 0.7], hp: 4.0, speed: 0.25, panic: 1.4, tempt: 1.0, food: SEEDS, parent: 1.1, egg: Some("egg"), safe_fall: f32::MAX, voice: CHICKEN_V, ..BASE },
    Spec { name: "wolf", size: [0.6, 0.85], hp: 8.0, speed: 0.3, damage: 4.0, food: MEAT, parent: 1.1, chase: 1.0, prey: &[Sheep, Fox], voice: WOLF_V, ..BASE },
    Spec {
        name: "fox", size: [0.6, 0.7], speed: 0.3, damage: 2.0, panic: 2.2, food: &["sweet_berries", "glow_berries"], parent: 1.25, chase: 1.2,
        shy: Some(Shy { range: 16.0, far: 1.6, near: 1.4 }), prey: &[Chicken, Pheasant, Sparrow], safe_fall: 5.0, variants: 2, herd: [2, 4],
        voice: voice("entity.fox.ambient", "entity.fox.hurt", "entity.fox.death", "", 1.0), ..BASE
    },
    Spec {
        name: "cat", size: [0.6, 0.7], speed: 0.3, damage: 3.0, stroll: 0.8, panic: 1.5, tempt: 0.6, food: &["cod", "salmon"], parent: 1.1, shy: Some(Shy { range: 16.0, far: 0.8, near: 1.33 }), chase: 1.5, prey: &[Rat, Sparrow],
        safe_fall: f32::MAX, variants: 11, herd: [1, 1], voice: voice("entity.cat.stray_ambient", "entity.cat.hurt", "entity.cat.death", "", 1.0), ..BASE
    },
    Spec {
        name: "deer", size: [1.2, 1.6], hp: 15.0, speed: 0.45, stroll: 0.45, panic: 0.65, tempt: 0.45, food: DEER_FOOD, parent: 0.5, shy: Some(Shy { range: 20.0, far: 0.55, near: 0.7 }), graze: true,
        variants: 4, herd: [1, 4], ..BASE
    },
    Spec {
        name: "reindeer", size: [1.396, 1.8], hp: 53.0, speed: 0.225, stroll: 0.7, panic: 1.2, food: &["golden_apple", "golden_carrot"], parent: 1.0, graze: true, safe_fall: 6.0, variants: 4, herd: [1, 4],
        voice: voice("entity.horse.ambient", "entity.horse.hurt", "entity.horse.death", "entity.horse.step", 0.8), step: 1.0, ..BASE
    },
    Spec {
        name: "gazelle", size: [1.0, 1.5], hp: 15.0, speed: 0.45, stroll: 0.45, panic: 0.65, tempt: 0.45, food: DEER_FOOD, parent: 0.5, shy: Some(Shy { range: 20.0, far: 0.55, near: 0.7 }), graze: true,
        safe_fall: 8.0, variants: 5, herd: [1, 4], ..BASE
    },
    Spec {
        name: "boar", size: [0.9, 0.9], hp: 12.0, speed: 0.38, damage: 3.5, stroll: 0.6, food: ROOTS, parent: 0.8, chase: 0.85, variants: 3, herd: [1, 4], voice: PIG_V, ..BASE
    },
    Spec {
        name: "brownbear", size: [2.0, 2.0], hp: 30.0, speed: 0.3, damage: 6.0, stroll: 0.7, parent: 1.0, chase: 1.25, food: &["salmon", "cod"],
        prey: &[Deer, Pig, Fox, Chicken, Pheasant], herd: [1, 2], voice: BEAR_V, step: 1.0, ..BASE
    },
    Spec {
        name: "blackbear", size: [2.0, 1.5], hp: 30.0, speed: 0.3, damage: 6.0, stroll: 0.7, parent: 1.0, chase: 1.25, food: &["salmon", "cod"], prey: &[Chicken, Pheasant, Fox], variants: 2,
        herd: [1, 2], voice: BEAR_V, step: 1.0, ..BASE
    },
    Spec { name: "feralwolf", size: [1.35, 1.5], speed: 0.3, damage: 5.0, food: MEAT, parent: 1.1, chase: 1.1, prey: &[Sheep, Chicken, Deer], variants: 6, herd: [1, 6], voice: WOLF_V, ..BASE },
    Spec {
        name: "coyote", size: [0.8, 0.9], speed: 0.3, damage: 5.0, food: &["chicken", "cooked_chicken", "pheasant_raw", "pheasant_cooked"], parent: 1.1, chase: 1.1, prey: &[Chicken, Pheasant],
        herd: [1, 6], voice: WOLF_V, ..BASE
    },
    Spec {
        name: "badger", size: [0.8, 0.8], hp: 12.0, speed: 0.4, damage: 2.5, stroll: 0.4, parent: 0.5, chase: 0.8, prey: &[Chicken, Pheasant], variants: 3, herd: [1, 2],
        food: &["carrot", "beetroot"], voice: voice("", "entity.generic.hurt", "entity.generic.hurt", "", 1.0), ..BASE
    },
    Spec {
        name: "squirrel", size: [0.5, 0.5], hp: 4.5, speed: 0.5, stroll: 0.4, panic: 0.72, tempt: 0.5, food: &["wheat_seeds"], parent: 0.5, shy: Some(Shy { range: 10.0, far: 0.55, near: 0.7 }),
        safe_fall: f32::MAX, variants: 3, herd: [1, 3], voice: voice("", "entity.generic.hurt", "entity.generic.hurt", "", 0.6), ..BASE
    },
    Spec {
        name: "pheasant", size: [1.0, 1.0], hp: 4.0, speed: 0.25, panic: 1.4, tempt: 1.0, food: &["pumpkin_seeds"], parent: 1.1, egg: Some("pheasant_egg"), safe_fall: f32::MAX, variants: 2, herd: [1, 3],
        voice: voice("", "entity.chicken.hurt", "entity.chicken.death", "entity.chicken.step", 1.0), ..BASE
    },
    Spec {
        name: "turkey", size: [1.0, 1.0], hp: 6.5, speed: 0.25, damage: 1.0, panic: 1.4, tempt: 1.0, food: &["pumpkin_seeds"], parent: 1.1, chase: 1.1, egg: Some("turkey_egg"), safe_fall: f32::MAX,
        variants: 4, herd: [1, 3], voice: voice("", "entity.chicken.hurt", "entity.chicken.death", "entity.chicken.step", 1.0), ..BASE
    },
    // 会飞，走路那套不用（见 bee.rs）；chase > 0 = 会还手
    Spec { name: "bee", size: [0.7, 0.6], speed: 0.3, damage: 2.0, food: FLOWERS, chase: 1.4, safe_fall: f32::MAX, voice: voice("", "entity.bee.hurt", "entity.bee.death", "", 1.0), ..BASE },
    // 农夫琐事2
    Spec { name: "rat", size: [0.55, 0.45], hp: 3.0, speed: 0.3, panic: 1.5, herd: [1, 2], voice: voice("entity.rat.ambient", "entity.rat.hurt", "entity.rat.death", "", 1.0), ..BASE },
    Spec {
        name: "sparrow", size: [0.4, 0.55], hp: 4.0, speed: 0.28, stroll: 0.8, panic: 1.4, safe_fall: f32::MAX, herd: [1, 3],
        voice: voice("entity.sparrow.ambient", "entity.sparrow.hurt", "entity.sparrow.death", "", 1.0), ..BASE
    },
    Spec { name: "scarecrow", size: [0.8, 2.35], hp: 20.0, safe_fall: f32::MAX, herd: [1, 1], voice: voice("", "", "", "", 1.0), ..BASE },
];

impl Kind {
    #[inline]
    pub fn spec(self) -> &'static Spec {
        &SPECS[self as usize]
    }

    pub fn named(name: &str) -> Option<Self> {
        ALL.into_iter().find(|k| k.spec().name == name)
    }

    /// 鸟（会扇翅膀、慢慢落下）。
    pub fn bird(self) -> bool {
        matches!(self, Chicken | Pheasant | Turkey)
    }

    pub fn bear(self) -> bool {
        matches!(self, BrownBear | BlackBear)
    }

    /// 会认主人。
    pub fn pet(self) -> bool {
        matches!(self, Wolf | Cat | FeralWolf | Coyote)
    }

    /// 认主人以后的血。
    pub fn tame_hp(self) -> f32 {
        match self {
            Wolf => 40.0,
            FeralWolf | Coyote => 30.0,
            _ => self.spec().hp,
        }
    }
}

/// 这种气候里都有谁：(种类, 权重)。真实地图只知道气候，森林和平原的动物合在一起。
pub fn locals(c: &Climate, y: i32) -> &'static [(Kind, u32)] {
    let t = c.at(y);
    if t < 0.15 {
        &[(Reindeer, 10), (Fox, 4), (FeralWolf, 4), (Sheep, 3), (BlackBear, 2)]
    } else if !c.rain {
        &[(Coyote, 5), (Gazelle, 5)]
    } else if t < 0.45 {
        &[(Sheep, 12), (Pig, 8), (Chicken, 8), (Cow, 8), (Wolf, 8), (Fox, 8), (Deer, 16), (BrownBear, 7), (BlackBear, 5), (FeralWolf, 7), (Squirrel, 8), (Badger, 7), (Pheasant, 8), (Sparrow, 6)]
    } else if t < 0.9 {
        &[
            (Sheep, 12), (Pig, 10), (Chicken, 10), (Cow, 8), (Cat, 3), (Wolf, 4), (Fox, 5), (Pheasant, 12), (Squirrel, 8), (Badger, 7), (Turkey, 11), (Deer, 16), (Boar, 9), (BlackBear, 4), (BrownBear, 4),
            (FeralWolf, 4), (Coyote, 3), (Sparrow, 12),
        ]
    } else {
        &[(Gazelle, 14), (Boar, 9), (Cow, 8), (Pig, 8), (Chicken, 8), (Sheep, 5), (Pheasant, 8), (Badger, 4), (Coyote, 4), (Cat, 2), (Sparrow, 6)]
    }
}
