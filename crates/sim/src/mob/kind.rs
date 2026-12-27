//! 动物的种类和数值。牛猪羊鸡狼狐狸猫蜜蜂照原版 26.3，老鼠、麻雀、稻草人照农夫琐事2。
// 种类名是关联常量、在模式里照旧写 `Wolf`（design.md D1）
#![allow(non_upper_case_globals)]

use super::Mob;
use super::types::Band;
use world::climate::Climate;

/// 生物种类：运行时编号（openspec 变更 mod-entities，design.md D1）。原有 11 种占 0～10，名字留成关联常量
/// （`Kind::Cow` 在表达式和模式里照旧能写）；模组注册的类型从 11 往上排（`types.rs`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub struct Kind(u16);

/// 原有种类的个数。
pub const BUILTIN: usize = 11;

#[allow(non_upper_case_globals)]
impl Kind {
    pub const Cow: Kind = Kind(0);
    pub const Pig: Kind = Kind(1);
    pub const Sheep: Kind = Kind(2);
    pub const Chicken: Kind = Kind(3);
    pub const Wolf: Kind = Kind(4);
    pub const Fox: Kind = Kind(5);
    pub const Cat: Kind = Kind(6);
    pub const Bee: Kind = Kind(7);
    pub const Rat: Kind = Kind(8);
    pub const Sparrow: Kind = Kind(9);
    pub const Scarecrow: Kind = Kind(10);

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

    /// 是不是原有的 11 种之一。
    #[inline]
    pub const fn is_builtin(self) -> bool {
        (self.0 as usize) < BUILTIN
    }

    /// 走不走引擎自带的那套动物行为（`brain.rs`）：原有的种类，和登记了 [`Wild`] 的模组类型。别的模组类型跑登记的 Goal。
    #[inline]
    pub fn wild(self) -> bool {
        self.is_builtin() || self.spec().wild
    }

    /// 生物种类一共几种：原有 11 种加装进来的模组类型。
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
    pub const Bee: Kind = Kind::Bee;
    pub const Rat: Kind = Kind::Rat;
    pub const Sparrow: Kind = Kind::Sparrow;
    pub const Scarecrow: Kind = Kind::Scarecrow;
}

use names::*;

/// 原有的 11 种，按编号。要遍历全部种类（含模组类型）用 [`Kind::all`]。
pub const ALL: [Kind; BUILTIN] = [Cow, Pig, Sheep, Chicken, Wolf, Fox, Cat, Bee, Rat, Sparrow, Scarecrow];
// 生物计数、SPECS 按编号取：ALL 要从 0 起连续
const _: () = {
    let mut i = 0;
    while i < ALL.len() {
        assert!(ALL[i].index() == i);
        i += 1;
    }
};

/// 怕人：多远就跑、远处的速度、近处的速度。
#[derive(Clone, Copy, Debug)]
pub struct Shy {
    pub range: f64,
    pub far: f32,
    pub near: f32,
}

/// 叫声：平常、受伤、死、脚步，整体音量和音调。空串 = 不出声；后面几种空着 = 和平常一样。
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub idle: &'static str,
    pub hurt: &'static str,
    pub death: &'static str,
    pub step: &'static str,
    pub volume: f32,
    /// 幼体的平常叫声（mod-entities design.md D12）。
    pub baby_idle: &'static str,
    /// 有仇人时。
    pub angry: &'static str,
    /// 认了主人、血少于 20 时。
    pub whine: &'static str,
    /// 认了主人时。
    pub tame: &'static str,
}

/// 会认主人的。
#[derive(Clone, Copy, Debug)]
pub struct Tame {
    /// 认主人以后的血。
    pub hp: f32,
    /// 拿什么驯；空着 = 它吃的（`Spec::food`）。
    pub bait: &'static [&'static str],
    /// 喂一次多大机会。
    pub chance: f32,
    /// 晚上不理人。
    pub by_day: bool,
}

/// 不用招惹就打人。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hostile {
    Never,
    /// 离它 12 格以内就打。
    Near,
    /// 只在晚上。
    Night,
    /// 人离它 10 格以内，又在它的幼崽 8 格以内。
    Cubs,
}

/// 马那样喂的：(物品, 回多少血, 小的长大多少刻)。
pub type Fodder = (&'static str, f32, i32);

#[derive(Clone, Copy, Debug)]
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
    /// 鸟：慢慢飘落、不怕摔、会下蛋；扔出这种蛋孵得出它。
    pub egg: Option<&'static str>,
    /// 能摔多高不受伤（鸟和松鼠不怕摔）。
    pub safe_fall: f32,
    /// 摔伤乘多少。
    pub fall: f32,
    pub variants: u8,
    /// 自己挑花色：(在雪地里, 0..n 的随机数)；不写就从 `variants` 里随便挑。
    pub coat: Option<fn(bool, &mut dyn FnMut(u32) -> u32) -> u8>,
    /// 一群几只。
    pub herd: [u8; 2],
    /// 自然生成的一群是同一个花色。
    pub alike: bool,
    pub voice: Voice,
    /// 一次能迈多高。
    pub step: f64,
    pub tame: Option<Tame>,
    pub hostile: Hostile,
    /// 打一只，附近的同类一起还手。
    pub pack: bool,
    /// 打架时会扑过去。
    pub leaps: bool,
    /// 隔着几格刨土打人。
    pub digs: bool,
    /// 打架前立起来吼（熊）。
    pub rears: bool,
    /// 啄人一下，一半机会就不打了。
    pub fickle: bool,
    /// 会爬树干。
    pub climbs: bool,
    /// 打别的动物时的击退。
    pub knock: f64,
    /// 不用鞍就能骑。
    pub ride: bool,
    pub fodder: &'static [Fodder],
    /// 能和它生小的的另一种。
    pub kin: Option<Kind>,
    /// 走引擎自带的动物行为；模组类型登记了 [`Wild`] 时引擎自己打开，不用填。
    pub wild: bool,
}

impl Spec {
    /// 给 [`Wild`] 填剩下的那几项用的默认值。
    pub const WILD: Spec = BASE;
}

/// 模组类型用引擎自带的那套动物行为（狼、狐狸、猫用的，`brain.rs`），不登记 Goal。
/// `spec` 里的名字、尺寸、血、速度、食物、猎物、叫声以类型自己登记的为准，写了也不用。
#[derive(Clone, Copy, Debug)]
pub struct Wild {
    pub spec: Spec,
    /// 饿了会猎的，写实体类型的全名；没有注册的跳过。
    pub prey: &'static [&'static str],
    /// 掉落用哪张表（`getDefaultLootTable`）：路径，接在 `<模组 id>:entities/` 后面；不写就是类型自己的名字。
    pub loot: Option<fn(&Mob) -> &'static str>,
}

const fn voice(idle: &'static str, hurt: &'static str, death: &'static str, step: &'static str, volume: f32) -> Voice {
    Voice { idle, hurt, death, step, volume, baby_idle: "", angry: "", whine: "", tame: "" }
}

const COW_V: Voice = voice("entity.cow.ambient", "entity.cow.hurt", "entity.cow.death", "entity.cow.step", 0.4);
const PIG_V: Voice = voice("entity.pig.ambient", "entity.pig.hurt", "entity.pig.death", "entity.pig.step", 1.0);
const CHICKEN_V: Voice = voice("entity.chicken.ambient", "entity.chicken.hurt", "entity.chicken.death", "entity.chicken.step", 1.0);
const WOLF_V: Voice =
    Voice { angry: "entity.wolf.growl", whine: "entity.wolf.whine", tame: "entity.wolf.pant", ..voice("entity.wolf.ambient", "entity.wolf.hurt", "entity.wolf.death", "entity.wolf.step", 0.4) };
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
    fall: 1.0,
    variants: 1,
    coat: None,
    herd: [4, 4],
    alike: false,
    voice: QUIET_V,
    step: 0.6,
    tame: None,
    hostile: Hostile::Never,
    pack: false,
    leaps: false,
    digs: false,
    rears: false,
    fickle: false,
    climbs: false,
    knock: 0.4,
    ride: false,
    fodder: &[],
    kin: None,
    wild: false,
};

const SEEDS: &[&str] = &["wheat_seeds", "melon_seeds", "pumpkin_seeds", "beetroot_seeds", "torchflower_seeds", "pitcher_pod"];
const ROOTS: &[&str] = &["carrot", "potato", "beetroot"];
/// #bee_food。
const FLOWERS: &[&str] = &[
    "dandelion", "open_eyeblossom", "poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "oxeye_daisy", "cornflower", "lily_of_the_valley",
    "wither_rose", "torchflower", "sunflower", "lilac", "peony", "rose_bush", "pitcher_plant", "flowering_azalea_leaves", "flowering_azalea", "mangrove_propagule", "cherry_leaves", "pink_petals",
    "wildflowers", "chorus_flower", "spore_blossom", "cactus_flower",
];
const MEAT: &[&str] = &["beef", "cooked_beef", "porkchop", "cooked_porkchop", "mutton", "cooked_mutton", "chicken", "cooked_chicken", "rotten_flesh"];

static SPECS: [Spec; BUILTIN] = [
    Spec { name: "cow", panic: 2.0, tempt: 1.25, food: &["wheat"], parent: 1.25, voice: COW_V, ..BASE },
    Spec { name: "pig", size: [0.9, 0.9], speed: 0.25, panic: 1.25, tempt: 1.2, food: ROOTS, parent: 1.1, voice: PIG_V, ..BASE },
    Spec { name: "sheep", size: [0.9, 1.3], hp: 8.0, speed: 0.23, panic: 1.25, tempt: 1.1, food: &["wheat"], parent: 1.1, graze: true, voice: voice("entity.sheep.ambient", "entity.sheep.hurt", "entity.sheep.death", "entity.sheep.step", 1.0), ..BASE },
    Spec { name: "chicken", size: [0.4, 0.7], hp: 4.0, speed: 0.25, panic: 1.4, tempt: 1.0, food: SEEDS, parent: 1.1, egg: Some("egg"), safe_fall: f32::MAX, voice: CHICKEN_V, ..BASE },
    Spec {
        name: "wolf", size: [0.6, 0.85], hp: 8.0, speed: 0.3, damage: 4.0, food: MEAT, parent: 1.1, chase: 1.0, prey: &[Sheep, Fox], voice: WOLF_V,
        tame: Some(Tame { hp: 40.0, bait: &["bone"], chance: 1.0 / 3.0, by_day: false }), pack: true, leaps: true, ..BASE
    },
    Spec {
        name: "fox", size: [0.6, 0.7], speed: 0.3, damage: 2.0, panic: 2.2, food: &["sweet_berries", "glow_berries"], parent: 1.25, chase: 1.2,
        shy: Some(Shy { range: 16.0, far: 1.6, near: 1.4 }), prey: &[Chicken, Sparrow], safe_fall: 5.0, variants: 2, coat: Some(|cold, _| cold as u8), herd: [2, 4],
        voice: voice("entity.fox.ambient", "entity.fox.hurt", "entity.fox.death", "", 1.0), leaps: true, ..BASE
    },
    Spec {
        name: "cat", size: [0.6, 0.7], speed: 0.3, damage: 3.0, stroll: 0.8, panic: 1.5, tempt: 0.6, food: &["cod", "salmon"], parent: 1.1, shy: Some(Shy { range: 16.0, far: 0.8, near: 1.33 }), chase: 1.5, prey: &[Rat, Sparrow],
        safe_fall: f32::MAX, variants: 11, herd: [1, 1], voice: Voice { tame: "entity.cat.ambient", ..voice("entity.cat.stray_ambient", "entity.cat.hurt", "entity.cat.death", "", 1.0) },
        tame: Some(Tame { hp: 10.0, bait: &[], chance: 1.0 / 3.0, by_day: false }), leaps: true, ..BASE
    },
    // 会飞，走路那套不用（见 bee.rs）；chase > 0 = 会还手
    Spec { name: "bee", size: [0.7, 0.6], speed: 0.3, damage: 2.0, food: FLOWERS, chase: 1.4, safe_fall: f32::MAX, voice: voice("", "entity.bee.hurt", "entity.bee.death", "", 1.0), pack: true, ..BASE },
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

    /// 这一种在不在游戏里：还写在引擎里的农夫琐事2没装时（`world::old`），它的种类不生成、按名字查不到。
    pub fn installed(self) -> bool {
        match self {
            Rat | Sparrow | Scarecrow => world::old::on("farmers_dislikes"),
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

    /// 会认主人。
    pub fn pet(self) -> bool {
        self.spec().tame.is_some()
    }

    /// 认主人以后的血。
    pub fn tame_hp(self) -> f32 {
        let s = self.spec();
        s.tame.map_or(s.hp, |t| t.hp)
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
        Band::Cold => &[(Fox, 4), (Sheep, 3)],
        Band::Dry => &[],
        Band::Cool => &[(Sheep, 12), (Pig, 8), (Chicken, 8), (Cow, 8), (Wolf, 8), (Fox, 8), (Sparrow, 6)],
        Band::Temperate => &[(Sheep, 12), (Pig, 10), (Chicken, 10), (Cow, 8), (Cat, 3), (Wolf, 4), (Fox, 5), (Sparrow, 12)],
        Band::Hot => &[(Cow, 8), (Pig, 8), (Chicken, 8), (Sheep, 5), (Cat, 2), (Sparrow, 6)],
    }
}
