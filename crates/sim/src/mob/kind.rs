//! 动物的种类和数值。牛猪羊鸡狼狐狸猫照原版 26.3，其余照 Better Animals Plus（ModEntities.java 和各自的 Entity 类）。
// 种类名是关联常量、在模式里照旧写 `Wolf`（design.md D1）
#![allow(non_upper_case_globals)]

use super::types::Band;
use world::climate::Climate;

/// 生物种类：运行时编号（openspec 变更 mod-entities，design.md D1）。原有 23 种占 0～22，名字留成关联常量
/// （`Kind::Cow` 在表达式和模式里照旧能写）；模组注册的类型从 23 往上排（`types.rs`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub struct Kind(u16);

/// 原有种类的个数。
pub const BUILTIN: usize = 23;

#[allow(non_upper_case_globals)]
impl Kind {
    pub const Cow: Kind = Kind(0);
    pub const Pig: Kind = Kind(1);
    pub const Sheep: Kind = Kind(2);
    pub const Chicken: Kind = Kind(3);
    pub const Wolf: Kind = Kind(4);
    pub const Fox: Kind = Kind(5);
    pub const Cat: Kind = Kind(6);
    pub const Deer: Kind = Kind(7);
    pub const Reindeer: Kind = Kind(8);
    pub const Gazelle: Kind = Kind(9);
    pub const Boar: Kind = Kind(10);
    pub const BrownBear: Kind = Kind(11);
    pub const BlackBear: Kind = Kind(12);
    pub const FeralWolf: Kind = Kind(13);
    pub const Coyote: Kind = Kind(14);
    pub const Badger: Kind = Kind(15);
    pub const Squirrel: Kind = Kind(16);
    pub const Pheasant: Kind = Kind(17);
    pub const Turkey: Kind = Kind(18);
    pub const Bee: Kind = Kind(19);
    pub const Rat: Kind = Kind(20);
    pub const Sparrow: Kind = Kind(21);
    pub const Scarecrow: Kind = Kind(22);

    /// 编号（计数表、类型表的下标）。
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// 编号对应的种类；只给类型表和测试用，不检查范围。
    #[inline]
    pub const fn from_index(i: usize) -> Kind {
        Kind(i as u16)
    }

    /// 是不是原有的 23 种之一。
    #[inline]
    pub const fn is_builtin(self) -> bool {
        (self.0 as usize) < BUILTIN
    }

    /// 生物种类一共几种：原有 23 种加装进来的模组类型。
    pub fn count() -> usize {
        BUILTIN + super::types::installed_count()
    }

    /// 按编号的全部种类（原有的在前）。
    pub fn all() -> impl Iterator<Item = Kind> {
        (0..Self::count()).map(Kind::from_index)
    }
}

/// 和关联常量同名的模块级常量，给 `use …::names::*` 用（关联常量不能整体导入，design.md D1）。
#[allow(non_upper_case_globals)]
pub mod names {
    use super::Kind;
    pub const Cow: Kind = Kind::Cow;
    pub const Pig: Kind = Kind::Pig;
    pub const Sheep: Kind = Kind::Sheep;
    pub const Chicken: Kind = Kind::Chicken;
    pub const Wolf: Kind = Kind::Wolf;
    pub const Fox: Kind = Kind::Fox;
    pub const Cat: Kind = Kind::Cat;
    pub const Deer: Kind = Kind::Deer;
    pub const Reindeer: Kind = Kind::Reindeer;
    pub const Gazelle: Kind = Kind::Gazelle;
    pub const Boar: Kind = Kind::Boar;
    pub const BrownBear: Kind = Kind::BrownBear;
    pub const BlackBear: Kind = Kind::BlackBear;
    pub const FeralWolf: Kind = Kind::FeralWolf;
    pub const Coyote: Kind = Kind::Coyote;
    pub const Badger: Kind = Kind::Badger;
    pub const Squirrel: Kind = Kind::Squirrel;
    pub const Pheasant: Kind = Kind::Pheasant;
    pub const Turkey: Kind = Kind::Turkey;
    pub const Bee: Kind = Kind::Bee;
    pub const Rat: Kind = Kind::Rat;
    pub const Sparrow: Kind = Kind::Sparrow;
    pub const Scarecrow: Kind = Kind::Scarecrow;
}

use names::*;

/// 原有的 23 种，按编号。要遍历全部种类（含模组类型）用 [`Kind::all`]。
pub const ALL: [Kind; BUILTIN] = [Cow, Pig, Sheep, Chicken, Wolf, Fox, Cat, Deer, Reindeer, Gazelle, Boar, BrownBear, BlackBear, FeralWolf, Coyote, Badger, Squirrel, Pheasant, Turkey, Bee, Rat, Sparrow, Scarecrow];
// 生物计数、SPECS 按编号取：ALL 要从 0 起连续
const _: () = {
    let mut i = 0;
    while i < ALL.len() {
        assert!(ALL[i].index() == i);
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
    /// 幼体的平常叫声；空串 = 和成体一样（模组类型用，mod-entities design.md D12）。
    pub baby_idle: &'static str,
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
    /// 求偶时走向配偶的速度（`BreedGoal` 的速度，原有种类都是 1.0；mod-entities design.md D4）。
    pub mate: f32,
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
    Voice { idle, hurt, death, step, volume, baby_idle: "" }
}

const COW_V: Voice = voice("entity.cow.ambient", "entity.cow.hurt", "entity.cow.death", "entity.cow.step", 0.4);
const PIG_V: Voice = voice("entity.pig.ambient", "entity.pig.hurt", "entity.pig.death", "entity.pig.step", 1.0);
const CHICKEN_V: Voice = voice("entity.chicken.ambient", "entity.chicken.hurt", "entity.chicken.death", "entity.chicken.step", 1.0);
const WOLF_V: Voice = voice("entity.wolf.ambient", "entity.wolf.hurt", "entity.wolf.death", "entity.wolf.step", 0.4);
const BEAR_V: Voice = voice("entity.polar_bear.ambient", "entity.polar_bear.hurt", "entity.polar_bear.death", "entity.polar_bear.step", 1.0);
/// 没有自己的叫声：只有受伤的闷响和蹄子声。
const QUIET_V: Voice = voice("", "entity.generic.hurt", "entity.generic.hurt", "entity.sheep.step", 1.0);

/// 编号对不上任何种类时给的空表（名字是空串，查不到、生不出）。
static UNKNOWN: Spec = Spec { herd: [1, 1], ..BASE };

pub(crate) const BASE: Spec = Spec {
    name: "",
    size: [0.9, 1.4],
    hp: 10.0,
    speed: 0.2,
    damage: 0.0,
    stroll: 1.0,
    panic: 0.0,
    tempt: 0.0,
    mate: 1.0,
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

static SPECS: [Spec; BUILTIN] = [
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
        match SPECS.get(self.index()) {
            Some(s) => s,
            // 模组类型（design.md D2）；类型表没装、编号越界（`build` 给的临时编号、`EntityKey::NONE`）时给一份不能用的空表，不崩
            None => super::types::get(self).map_or(&UNKNOWN, |t| t.spec),
        }
    }

    /// 这一种在不在游戏里：还写在引擎里的两个动物模组没装时（`world::old`），它们的种类不生成、按名字查不到。
    pub fn installed(self) -> bool {
        match self.index() {
            7..=18 => world::old::on("betteranimalsplus"),
            20..=22 => world::old::on("farmers_dislikes"),
            _ => true,
        }
    }

    /// 按存档名找：原有的是短名（`cow`），模组类型是全名（`waddles:adelie_penguin`）。
    pub fn named(name: &str) -> Option<Self> {
        ALL.into_iter().find(|k| k.spec().name == name && k.installed()).or_else(|| super::types::all().iter().find(|t| t.spec.name == name).map(|t| t.kind))
    }

    /// 刷怪蛋物品（名字）对应的种类：先查模组注册的蛋，再照原来去掉 `_spawn_egg` 按名字找（design.md D6）。
    pub fn of_spawn_egg(item: &str) -> Option<Self> {
        super::types::of_egg(item).or_else(|| item.strip_suffix("_spawn_egg").and_then(Self::named))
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
/// 模组的群系修改器加了生成项时，是装上的名单（[`super::types::spawns`]）。
pub fn locals(c: &Climate, y: i32) -> &'static [(Kind, u32)] {
    let b = Band::of(c, y);
    match super::types::spawns() {
        Some(t) => t.list(b),
        None => builtin_locals(b),
    }
}

/// 原有的名单（不算模组加的）；没装的种类（[`Kind::installed`]）去掉，沙漠那一带就空了。
pub fn builtin_locals(b: Band) -> &'static [(Kind, u32)] {
    static KEPT: std::sync::OnceLock<Vec<Vec<(Kind, u32)>>> = std::sync::OnceLock::new();
    let kept = KEPT.get_or_init(|| super::types::Band::ALL.map(|b| every_local(b).iter().copied().filter(|l| l.0.installed()).collect()).to_vec());
    &kept[b as usize]
}

fn every_local(b: Band) -> &'static [(Kind, u32)] {
    match b {
        Band::Cold => &[(Reindeer, 10), (Fox, 4), (FeralWolf, 4), (Sheep, 3), (BlackBear, 2)],
        Band::Dry => &[(Coyote, 5), (Gazelle, 5)],
        Band::Cool => &[(Sheep, 12), (Pig, 8), (Chicken, 8), (Cow, 8), (Wolf, 8), (Fox, 8), (Deer, 16), (BrownBear, 7), (BlackBear, 5), (FeralWolf, 7), (Squirrel, 8), (Badger, 7), (Pheasant, 8), (Sparrow, 6)],
        Band::Temperate => &[
            (Sheep, 12), (Pig, 10), (Chicken, 10), (Cow, 8), (Cat, 3), (Wolf, 4), (Fox, 5), (Pheasant, 12), (Squirrel, 8), (Badger, 7), (Turkey, 11), (Deer, 16), (Boar, 9), (BlackBear, 4), (BrownBear, 4),
            (FeralWolf, 4), (Coyote, 3), (Sparrow, 12),
        ],
        Band::Hot => &[(Gazelle, 14), (Boar, 9), (Cow, 8), (Pig, 8), (Chicken, 8), (Sheep, 5), (Pheasant, 8), (Badger, 4), (Coyote, 4), (Cat, 2), (Sparrow, 6)],
    }
}
