//! 串串（SkewerRecipes、SkeweringHandler、MultiBiteSkewerItem 的节奏）。

use crate::rec::{Rec, put, rec};
use crate::table::{NS, full};
use modapi::{Stack, item_tag, rules};
use std::sync::LazyLock;

/// 一格收什么：一样东西，或者一个标签。
#[derive(Clone)]
pub enum Sel {
    Item(String),
    Tag(String),
}

impl Sel {
    pub fn hit(&self, name: &str) -> bool {
        match self {
            Sel::Item(i) => i == name,
            Sel::Tag(t) => Stack::named(name, 1).is_some_and(|s| item_tag(&s, t)),
        }
    }

    /// 告诉人缺什么时显示哪样（标签用里面头一样）。
    pub fn show(&self) -> Option<Stack> {
        match self {
            Sel::Item(i) => Stack::named(i, 1),
            Sel::Tag(t) => rules().tag(t).first().map(|&id| Stack { id, ..Stack::named("stick", 1).expect("原版物品") }),
        }
    }
}

struct Skewer {
    raw: String,
    cooked: String,
    slots: Vec<Vec<Sel>>,
}

/// `grilling/skewers.json` 里有原料的那些：[生, 熟, [[物品 或 #标签]…]]。
static SKEWERS: LazyLock<Vec<Skewer>> = LazyLock::new(|| {
    let j: Vec<(String, String, Vec<Vec<String>>)> = serde_json::from_slice(include_bytes!("../tables/skewers.json")).expect("tables/skewers.json 是自己导出的");
    let sel = |x: String| match x.strip_prefix('#') {
        Some(t) => Sel::Tag(t.to_string()),
        None => Sel::Item(x.trim_start_matches("minecraft:").to_string()),
    };
    j.into_iter().map(|(raw, cooked, slots)| Skewer { raw: full(&raw), cooked: full(&cooked), slots: slots.into_iter().map(|s| s.into_iter().map(sel).collect()).collect() }).collect()
});

fn prefix(k: &Skewer, ins: &[String]) -> bool {
    ins.len() <= k.slots.len() && ins.iter().zip(&k.slots).all(|(n, s)| s.iter().any(|x| x.hit(n)))
}

/// canAppend：照某个配方穿下一块正好对得上。
fn can_append(ins: &[String], next: &str) -> bool {
    SKEWERS.iter().any(|k| ins.len() < k.slots.len() && prefix(k, ins) && k.slots[ins.len()].iter().any(|x| x.hit(next)))
}

/// isConfiguredIngredient：哪个配方里都用得上。
fn configured(name: &str) -> bool {
    SKEWERS.iter().any(|k| k.slots.iter().any(|s| s.iter().any(|x| x.hit(name))))
}

/// completedResult：穿够了，正好是某种串。
fn completed(ins: &[String]) -> Option<&'static str> {
    SKEWERS.iter().find(|k| k.slots.len() == ins.len() && prefix(k, ins)).map(|k| k.raw.as_str())
}

/// expectedSize：照现在穿的这几块看，一共要穿几块。
pub fn expected(ins: &[String]) -> usize {
    SKEWERS.iter().filter(|k| prefix(k, ins)).map(|k| k.slots.len()).max().unwrap_or(3)
}

/// isRawSkewer：能上烤架的生串。
pub fn is_raw(s: &Stack) -> bool {
    SKEWERS.iter().any(|k| k.raw == s.name())
}

/// 生串烤好变成什么（cookedResult）。
pub fn cooked_of(name: &str) -> Option<&'static str> {
    SKEWERS.iter().find(|k| k.raw == name).map(|k| k.cooked.as_str())
}

/// 照串谱穿一串 `s` 要哪几样；没有配方的（平平无奇）是 None。
pub fn wants(s: &Stack) -> Option<Vec<Vec<Sel>>> {
    if own(s) == "secret_skewer" {
        let r = rec(s);
        return (r.ings.len() == 3).then(|| r.ings.into_iter().map(|n| vec![Sel::Item(n)]).collect());
    }
    SKEWERS.iter().find(|k| k.raw == s.name()).map(|k| k.slots.clone())
}

/// 自己的物品去掉前缀的名字，别人的是空串。
pub fn own(s: &Stack) -> &'static str {
    s.name().strip_prefix(NS).unwrap_or("")
}

pub fn make(path: &str, n: u8) -> Stack {
    Stack::named(&full(path), n).unwrap_or_else(|| panic!("没有物品 {path}"))
}

/// SkeweringHandler.onRightClickItem：副手是木棍 / 没穿完的串 / 生的秘制串，主手拿着能穿的东西，右键穿一块上去。
/// `roll` = 这块的样子（4..9），`maker` 是谁。返回新的副手东西。
pub fn thread(off: &Stack, food: &Stack, roll: u8, maker: &str) -> Option<Stack> {
    let stick = off.name() == "stick";
    let r = if stick { Rec::default() } else { rec(off) };
    let ok = stick || own(off) == "unfinished_skewer" || own(off) == "secret_skewer" && !r.cooked;
    let name = food.name();
    if !ok || r.ings.len() >= 3 || !(can_append(&r.ings, name) || configured(name)) {
        return None;
    }
    let (mut ings, mut var) = (r.ings, r.var);
    ings.push(name.to_string());
    var.push(roll);
    Some(match completed(&ings) {
        Some(raw) => put(Stack::named(raw, 1)?, &Rec { ings, var, ..Rec::default() }),
        None if ings.len() >= 3 => secret(ings, var, maker),
        None => put(make("unfinished_skewer", 1), &Rec { ings, var, ..Rec::default() }),
    })
}

fn secret(ings: Vec<String>, var: Vec<u8>, maker: &str) -> Stack {
    put(make("secret_skewer", 1), &Rec { ings, var, maker: maker.to_string(), ..Rec::default() })
}

/// canDisassemble：没穿完的、生串、生的秘制串。
pub fn can_split(s: &Stack) -> bool {
    match own(s) {
        "unfinished_skewer" => true,
        "secret_skewer" => !rec(s).cooked,
        _ => is_raw(s),
    }
}

/// disassemble：拆下来的东西（穿上去的 + 一根木棍）；没记着穿了什么的拆不了。
pub fn split(s: &Stack) -> Option<Vec<Stack>> {
    let r = rec(s);
    if r.ings.is_empty() {
        return None;
    }
    let mut v: Vec<Stack> = r.ings.iter().filter_map(|n| Stack::named(n, 1)).collect();
    v.extend(Stack::named("stick", 1));
    Some(v)
}

/// UnfinishedSkewerItem.use（finishAsSecret）：穿了 3 块但不是哪种串的，变成秘制串。
pub fn finish_secret(s: &Stack, maker: &str) -> Option<Stack> {
    let r = rec(s);
    (r.ings.len() == 3).then(|| secret(r.ings, r.var, maker))
}

/// 盘子里能摆的（SkewerPlateItem.isSkewer）。
pub fn is_skewer(s: &Stack) -> bool {
    matches!(own(s), "secret_skewer" | "mysterious_skewer" | "dark_grilling" | "ordinary_skewer" | "grilled_golden_skewer")
        || is_raw(s)
        || SKEWERS.iter().any(|k| k.cooked == s.name())
        || item_tag(s, "kaleidoscope_grilling:grilled_skewers")
}

/// 秘制串穿满了的，或者一种生串：能上烤架。
pub fn grillable(s: &Stack) -> bool {
    is_raw(s) || own(s) == "secret_skewer" && { let r = rec(s); !r.cooked && r.ings.len() == 3 }
}

/// 一种吃法（MultiBiteSkewerItem.AnimationProfile）：一共几刻、第几秒咬一口、响哪一段。
pub struct Profile {
    pub ticks: u32,
    pub bites: &'static [f32],
    pub sound: &'static str,
}

const ONE: Profile = Profile { ticks: 90, bites: &[1.16667, 3.08333], sound: "kaleidoscope_grilling:one_skewer_eat" };
const TWO: Profile = Profile { ticks: 90, bites: &[0.95833, 4.0], sound: "kaleidoscope_grilling:two_skewer_eat" };
const THREE: Profile = Profile { ticks: 100, bites: &[0.95833, 2.33333, 3.54167], sound: "kaleidoscope_grilling:three_skewer_eat" };
const THREE_ALT: Profile = Profile { ticks: 90, bites: &[0.95833, 2.16667, 3.5], sound: "kaleidoscope_grilling:three_skewer_eat" };
const FOUR: Profile = Profile { ticks: 90, bites: &[0.95833, 2.33333, 3.45833, 4.08333], sound: "kaleidoscope_grilling:four_skewer_eat" };

/// 这种串怎么吃；`alt` 是掷到了三口的另一种。
pub fn profile(name: &str, alt: bool) -> &'static Profile {
    let n = name.trim_start_matches(NS).trim_start_matches("raw_").trim_start_matches("grilled_");
    match n {
        "fish_skewer" | "caterpillar_skewer" => &ONE,
        "bun_slice_skewer" | "fried_egg_skewer" | "slime_skewer" | "sweet_potato_sheet_skewer" => &TWO,
        "beef_skewer" | "chicken_skin_skewer" | "pork_belly_skewer" => &FOUR,
        "ender_pearl_skewer" => &THREE,
        _ if alt => &THREE_ALT,
        _ => &THREE,
    }
}

impl Profile {
    /// 吃了 `used` 刻，咬了几口。
    pub fn bitten(&self, used: u32) -> usize {
        self.bites.iter().filter(|&&b| used as f32 / 20.0 >= b).count()
    }
}

/// 至少吃这么多刻才算数（MINIMUM_EAT_TICKS）。
pub const SETTLE: u32 = 25;
