//! 规则（InControl）：`rules/` 目录里的 spawn.json、loot.json、breakevents.json、placeevents.json、
//! leftclicks.json、rightclicks.json、effects.json，写法和 InControl 一样（一个规则数组，条件 + 动作）。
//!
//! 只认咱游戏里有的东西：动物、方块、物品、时间天气、光照、高度、距离、手上身上的东西。
//! 原版有、这里没有的条件（生物群系、结构、维度、难度、季节、阶段……）写了就整条规则不生效，启动时打印出来。
//! 没写规则时什么也不做：每个钩子先看列表是不是空的。

use modapi::{DVec3, IVec3, Stack};
use serde_json::Value;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use modapi::world::{self, BlockId};
use modapi::world::blocks::reg;

/// 结果：允许、不许、照常。
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Verdict {
    Allow,
    Deny,
    #[default]
    Default,
}

/// InControl 的数字表达式（Tools.parseExpression），也认一个光数字（= 等于）。
#[derive(Clone, Copy, Debug)]
enum Expr {
    Gt(i64),
    Ge(i64),
    Lt(i64),
    Le(i64),
    Eq(i64),
    Ne(i64),
    In(i64, i64),
    Out(i64, i64),
    Repeat(i64, i64, i64),
}

impl Expr {
    fn parse(v: &Value) -> Option<Self> {
        if let Some(n) = v.as_i64() {
            return Some(Expr::Eq(n));
        }
        let s = v.as_str()?.to_lowercase();
        let (name, rest) = s.split_once('(')?;
        let n: Vec<i64> = rest.trim_end_matches(')').split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>().ok()?;
        Some(match (name.trim(), n.as_slice()) {
            ("greater" | "gt", [a]) => Expr::Gt(*a),
            ("greaterorequal" | "ge", [a]) => Expr::Ge(*a),
            ("smaller" | "lt", [a]) => Expr::Lt(*a),
            ("smallerorequal" | "le", [a]) => Expr::Le(*a),
            ("equal" | "eq", [a]) => Expr::Eq(*a),
            ("notequal" | "ne", [a]) => Expr::Ne(*a),
            ("range", [a, b]) => Expr::In(*a, *b),
            ("outsiderange", [a, b]) => Expr::Out(*a, *b),
            ("repeat", [c, a, b]) if *c > 0 => Expr::Repeat(*c, *a, *b),
            _ => return None,
        })
    }

    fn test(self, v: i64) -> bool {
        match self {
            Expr::Gt(a) => v > a,
            Expr::Ge(a) => v >= a,
            Expr::Lt(a) => v < a,
            Expr::Le(a) => v <= a,
            Expr::Eq(a) => v == a,
            Expr::Ne(a) => v != a,
            Expr::In(a, b) => v >= a && v <= b,
            Expr::Out(a, b) => v < a || v > b,
            Expr::Repeat(c, a, b) => (a..=b).contains(&v.rem_euclid(c)),
        }
    }
}

/// 物品、方块、动物的名字列表（去掉 minecraft: 前缀；#开头是标签）。
#[derive(Clone, Debug, Default)]
pub struct Names(Vec<String>);

impl Names {
    fn parse(v: &Value) -> Option<Self> {
        let one = |v: &Value| -> Option<String> {
            // InControl 也认 {"block": "..."} / {"item": "..."} 的写法
            let s = v.as_str().or_else(|| v.get("block").or(v.get("item")).or(v.get("tag")).and_then(Value::as_str))?;
            let tag = v.get("tag").is_some() || s.starts_with('#');
            let s = s.trim_start_matches('#');
            let s = s.strip_prefix("minecraft:").unwrap_or(s);
            Some(if tag { format!("#{s}") } else { s.to_string() })
        };
        Some(Names(match v {
            Value::Array(a) => a.iter().map(one).collect::<Option<_>>()?,
            _ => vec![one(v)?],
        }))
    }

    pub fn item(&self, name: Option<&str>) -> bool {
        let Some(n) = name else { return false };
        self.0.iter().any(|s| match s.strip_prefix('#') {
            Some(t) => world::id_of(n).is_some_and(|id| reg().tag(id, t)),
            None => s == n,
        })
    }

    fn block(&self, id: BlockId) -> bool {
        let r = reg();
        let n = r.block(id).name;
        self.0.iter().any(|s| match s.strip_prefix('#') {
            Some(t) => r.tag(id, t),
            None => s == n,
        })
    }
}

#[derive(Clone, Debug)]
enum Check {
    Mob(Vec<String>),
    Passive(bool),
    Hostile(bool),
    Baby(bool),
    Random(f32),
    SeeSky(bool),
    Rain,
    Thunder,
    Time(Expr),
    MinTime(i64),
    MaxTime(i64),
    Light(Expr),
    MinLight(i64),
    MaxLight(i64),
    MinSky(i64),
    MaxSky(i64),
    MinFull(i64),
    MaxFull(i64),
    Height(Expr),
    MinHeight(i64),
    MaxHeight(i64),
    MinDist(f64),
    MaxDist(f64),
    Block(Names, IVec3),
    Held(Names, bool),
    Off(Names, bool),
    Both(Names),
    /// 0 脚 1 腿 2 胸 3 头。
    Armor(usize, Names, bool),
    Player(bool),
    DayCount(Expr),
    DayEvery(i64),
    MinDays(i64),
    MaxDays(i64),
    /// (动物, 数量)：附近这种动物少于 / 至少多少。
    MaxCount(Option<String>, usize),
    MinCount(Option<String>, usize),
}

/// 要做的事。
#[derive(Clone, Debug, Default)]
pub struct Acts {
    pub message: Option<String>,
    /// 给玩家（物品, 数量）。
    pub give: Vec<(String, u8)>,
    /// 掉在那个位置。
    pub drop: Vec<(String, u8)>,
    /// 打玩家几点。
    pub damage: f32,
    /// 着火几秒。
    pub fire: i32,
    /// (效果, 秒, 等级)
    pub potion: Vec<(String, i32, u8)>,
    pub set_block: Option<BlockId>,
    /// 动物：血量 =、×、+，不会消失。
    pub health: [Option<f32>; 3],
    pub keep: bool,
    /// 战利品：加（物品, 最少, 最多）、去掉哪些、全去掉。
    pub add: Vec<(String, u8, u8)>,
    pub remove: Names,
    pub remove_all: bool,
}

#[derive(Clone, Debug)]
pub struct Rule {
    checks: Vec<Check>,
    pub result: Verdict,
    pub cont: bool,
    /// effects.json：每隔几刻看一次。
    pub timeout: u32,
    pub acts: Acts,
}

/// 发生事的地方：查条件要用的东西都在这。
pub struct Ask<'a> {
    pub pos: IVec3,
    /// 查 block 条件的那格（生成、掉落时是脚下那格）。
    pub spot: IVec3,
    /// 动物（名字, 小的）。
    pub mob: Option<(&'static str, bool)>,
    /// 玩家：位置、主手、副手、盔甲。
    pub player: Option<(DVec3, Option<&'a str>, Option<&'a str>, [Option<&'a str>; 4])>,
    /// (天空, 方块) 光。
    pub light: [u8; 2],
    pub sky: bool,
    pub block: &'a dyn Fn(IVec3) -> BlockId,
    /// 附近某种动物有几只（None = 全部）。
    pub count: &'a dyn Fn(Option<&str>) -> usize,
    pub random: &'a mut dyn FnMut() -> f32,
}

impl Rule {
    pub fn matches(&self, a: &mut Ask) -> bool {
        let now = CLOCK.load(Ordering::Relaxed);
        let (time, days) = ((now % 24000) as i64, (now / 24000) as i64);
        let weather = WEATHER.load(Ordering::Relaxed);
        let held = |i: usize| a.player.as_ref().and_then(|p| [p.1, p.2][i]);
        self.checks.iter().all(|c| match c {
            Check::Mob(l) => a.mob.is_some_and(|m| l.iter().any(|n| n == m.0)),
            // 咱的动物都不主动打人
            Check::Passive(b) => a.mob.is_some() == *b,
            Check::Hostile(b) => !*b,
            Check::Baby(b) => a.mob.is_some_and(|m| m.1 == *b),
            Check::Random(r) => (a.random)() < *r,
            Check::SeeSky(b) => a.sky == *b,
            Check::Rain => weather & 1 != 0,
            Check::Thunder => weather & 2 != 0,
            Check::Time(e) => e.test(time),
            Check::MinTime(t) => time >= *t,
            Check::MaxTime(t) => time <= *t,
            Check::Light(e) => e.test(a.light[1] as i64),
            Check::MinLight(l) => a.light[1] as i64 >= *l,
            Check::MaxLight(l) => a.light[1] as i64 <= *l,
            Check::MinSky(l) => a.light[0] as i64 >= *l,
            Check::MaxSky(l) => a.light[0] as i64 <= *l,
            Check::MinFull(l) => a.light[0].max(a.light[1]) as i64 >= *l,
            Check::MaxFull(l) => a.light[0].max(a.light[1]) as i64 <= *l,
            Check::Height(e) => e.test(a.pos.y as i64),
            Check::MinHeight(h) => a.pos.y as i64 >= *h,
            Check::MaxHeight(h) => a.pos.y as i64 <= *h,
            Check::MinDist(d) => a.player.as_ref().is_none_or(|p| p.0.floor().as_ivec3().distance_squared(a.pos) as f64 >= d * d),
            Check::MaxDist(d) => a.player.as_ref().is_some_and(|p| p.0.floor().as_ivec3().distance_squared(a.pos) as f64 <= d * d),
            Check::Block(l, off) => l.block((a.block)(a.spot + *off)),
            Check::Held(l, lack) => l.item(held(0)) != *lack,
            Check::Off(l, lack) => l.item(held(1)) != *lack,
            Check::Both(l) => l.item(held(0)) || l.item(held(1)),
            Check::Armor(k, l, lack) => l.item(a.player.as_ref().and_then(|p| p.3[*k])) != *lack,
            Check::Player(b) => a.player.is_some() == *b,
            Check::DayCount(e) => e.test(days),
            Check::DayEvery(n) => *n > 0 && days % n == 0,
            Check::MinDays(n) => days >= *n,
            Check::MaxDays(n) => days < *n,
            Check::MaxCount(m, n) => (a.count)(m.as_deref()) < *n,
            Check::MinCount(m, n) => (a.count)(m.as_deref()) >= *n,
        })
    }
}

/// 一种事件的规则。
pub type List = Vec<Rule>;

#[derive(Default, Debug)]
pub struct Rules {
    pub spawn: List,
    pub loot: List,
    pub breaks: List,
    pub places: List,
    pub left: List,
    pub right: List,
    pub effects: List,
}

static RULES: OnceLock<Rules> = OnceLock::new();
/// 世界时间（刻）和天气（1 下雨 2 打雷），每刻由游戏写进来。
static CLOCK: AtomicU64 = AtomicU64::new(0);
static WEATHER: AtomicU64 = AtomicU64::new(0);

pub fn rules() -> &'static Rules {
    RULES.get_or_init(Rules::default)
}

static SEED: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

/// 规则里的 random 用的骰子（0..1）。
pub fn roll() -> f32 {
    let mut x = SEED.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 40) as f32 / (1u64 << 24) as f32
}

pub fn set_world(ticks: u64, rain: bool, thunder: bool) {
    CLOCK.store(ticks, Ordering::Relaxed);
    WEATHER.store(rain as u64 | (thunder as u64) << 1, Ordering::Relaxed);
}

const FILES: [&str; 7] = ["spawn", "loot", "breakevents", "placeevents", "leftclicks", "rightclicks", "effects"];

/// 读 `dir` 里的规则（只在启动时读一次）。没有目录就建好空文件，和 InControl 一样。
pub fn load(dir: &Path) {
    if !dir.exists() {
        let _ = std::fs::create_dir_all(dir);
        for f in FILES {
            let _ = std::fs::write(dir.join(format!("{f}.json")), "[]\n");
        }
    }
    let mut out = Rules::default();
    for f in FILES {
        let path = dir.join(format!("{f}.json"));
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let list = match serde_json::from_str::<Value>(&text) {
            Ok(Value::Array(a)) => a,
            Ok(_) => {
                eprintln!("规则 {f}.json：最外层要是数组");
                continue;
            }
            Err(e) => {
                eprintln!("规则 {f}.json 写错了：{e}");
                continue;
            }
        };
        let to = match f {
            "spawn" => &mut out.spawn,
            "loot" => &mut out.loot,
            "breakevents" => &mut out.breaks,
            "placeevents" => &mut out.places,
            "leftclicks" => &mut out.left,
            "rightclicks" => &mut out.right,
            _ => &mut out.effects,
        };
        for (i, v) in list.iter().enumerate() {
            match parse(v) {
                Ok(r) => to.push(r),
                Err(e) => eprintln!("规则 {f}.json 第 {} 条不生效：{e}", i + 1),
            }
        }
    }
    let _ = RULES.set(out);
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn int(v: &Value) -> Result<i64, String> {
    num(v).map(|f| f as i64).ok_or_else(|| format!("{v} 不是数字"))
}

fn flag(v: &Value) -> Result<bool, String> {
    v.as_bool().or_else(|| v.as_str().map(|s| s == "true")).ok_or_else(|| format!("{v} 不是 true/false"))
}

fn names(v: &Value) -> Result<Names, String> {
    Names::parse(v).ok_or_else(|| format!("{v} 认不出"))
}

fn expr(v: &Value) -> Result<Expr, String> {
    Expr::parse(v).ok_or_else(|| format!("{v} 不是表达式"))
}

/// "minecraft:diamond" / "3 minecraft:diamond" / {"item": ..., "count": n}
fn stack(v: &Value) -> Result<(String, u8), String> {
    let (n, k) = match v {
        Value::Object(o) => (o.get("item").and_then(Value::as_str).unwrap_or("").to_string(), o.get("count").and_then(num).unwrap_or(1.0) as u8),
        _ => {
            let s = v.as_str().ok_or_else(|| format!("{v} 不是物品"))?.trim();
            match s.split_once(' ') {
                Some((k, n)) if k.parse::<u8>().is_ok() => (n.to_string(), k.parse().unwrap()),
                _ => (s.to_string(), 1),
            }
        }
    };
    let n = n.strip_prefix("minecraft:").unwrap_or(&n).to_string();
    if Stack::named(&n, 1).is_none() {
        return Err(format!("没有物品 {n}"));
    }
    Ok((n, k.max(1)))
}

fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        _ => vec![v],
    }
}

/// 数量："count" 或 {"mob": ..., "amount": n}（CountInfo 的常用写法）。
fn count(v: &Value) -> Result<(Option<String>, usize), String> {
    if let Some(n) = num(v) {
        return Ok((None, n as usize));
    }
    let o = v.as_object().ok_or_else(|| format!("{v} 不是数量"))?;
    let n = o.get("amount").and_then(num).ok_or("缺 amount")? as usize;
    let mob = o.get("mob").and_then(Value::as_str).map(|m| m.strip_prefix("minecraft:").unwrap_or(m).to_string());
    if o.keys().any(|k| !matches!(k.as_str(), "amount" | "mob" | "hostile" | "passive" | "all")) {
        return Err("数量里只认 mob/amount".into());
    }
    Ok((mob, n))
}

fn parse(v: &Value) -> Result<Rule, String> {
    let o = v.as_object().ok_or("不是 {…}")?;
    let mut r = Rule { checks: Vec::new(), result: Verdict::Default, cont: false, timeout: 20, acts: Acts::default() };
    let off = match o.get("blockoffset") {
        Some(b) => IVec3::new(b.get("x").and_then(num).unwrap_or(0.0) as i32, b.get("y").and_then(num).unwrap_or(0.0) as i32, b.get("z").and_then(num).unwrap_or(0.0) as i32),
        None => IVec3::ZERO,
    };
    let a = &mut r.acts;
    for (k, v) in o {
        let c = &mut r.checks;
        match k.as_str() {
            "blockoffset" | "onjoin" | "when" => {}
            "mob" => c.push(Check::Mob(list(v).iter().map(|m| m.as_str().map(|s| s.strip_prefix("minecraft:").unwrap_or(s).to_string())).collect::<Option<_>>().ok_or("mob 认不出")?)),
            "passive" => c.push(Check::Passive(flag(v)?)),
            "hostile" => c.push(Check::Hostile(flag(v)?)),
            "baby" => c.push(Check::Baby(flag(v)?)),
            "random" => c.push(Check::Random(num(v).ok_or("random 不是数字")? as f32)),
            "seesky" => c.push(Check::SeeSky(flag(v)?)),
            "weather" => match v.as_str().unwrap_or("").to_lowercase() {
                w if w.starts_with("rain") => c.push(Check::Rain),
                w if w.starts_with("thunder") => c.push(Check::Thunder),
                _ => return Err("weather 只认 rain / thunder".into()),
            },
            "time" => c.push(Check::Time(expr(v)?)),
            "mintime" => c.push(Check::MinTime(int(v)?)),
            "maxtime" => c.push(Check::MaxTime(int(v)?)),
            "light" => c.push(Check::Light(expr(v)?)),
            "minlight" => c.push(Check::MinLight(int(v)?)),
            "maxlight" => c.push(Check::MaxLight(int(v)?)),
            "minlight_sky" => c.push(Check::MinSky(int(v)?)),
            "maxlight_sky" => c.push(Check::MaxSky(int(v)?)),
            "minlight_full" => c.push(Check::MinFull(int(v)?)),
            "maxlight_full" => c.push(Check::MaxFull(int(v)?)),
            "height" => c.push(Check::Height(expr(v)?)),
            "minheight" => c.push(Check::MinHeight(int(v)?)),
            "maxheight" => c.push(Check::MaxHeight(int(v)?)),
            "mindist" => c.push(Check::MinDist(num(v).ok_or("mindist 不是数字")?)),
            "maxdist" => c.push(Check::MaxDist(num(v).ok_or("maxdist 不是数字")?)),
            "block" => c.push(Check::Block(names(v)?, off)),
            "helditem" | "playerhelditem" => c.push(Check::Held(names(v)?, false)),
            "lackhelditem" => c.push(Check::Held(names(v)?, true)),
            "offhanditem" => c.push(Check::Off(names(v)?, false)),
            "lackoffhanditem" => c.push(Check::Off(names(v)?, true)),
            "bothhandsitem" => c.push(Check::Both(names(v)?)),
            "boots" | "leggings" | "chestplate" | "helmet" | "lackboots" | "lackleggings" | "lackchestplate" | "lackhelmet" => {
                let lack = k.starts_with("lack");
                let slot = ["boots", "leggings", "chestplate", "helmet"].iter().position(|s| k.ends_with(s)).unwrap();
                c.push(Check::Armor(slot, names(v)?, lack));
            }
            "player" | "realplayer" => c.push(Check::Player(flag(v)?)),
            "fakeplayer" => c.push(Check::Player(!flag(v)?)),
            "daycount" => c.push(if v.is_number() { Check::DayEvery(int(v)?) } else { Check::DayCount(expr(v)?) }),
            "mindaycount" => c.push(Check::MinDays(int(v)?)),
            "maxdaycount" => c.push(Check::MaxDays(int(v)?)),
            "maxcount" => {
                let (m, n) = count(v)?;
                c.push(Check::MaxCount(m, n));
            }
            "mincount" => {
                let (m, n) = count(v)?;
                c.push(Check::MinCount(m, n));
            }
            "result" => {
                r.result = match v.as_str().unwrap_or("").to_lowercase().as_str() {
                    "allow" => Verdict::Allow,
                    "deny" => Verdict::Deny,
                    "default" => Verdict::Default,
                    s => return Err(format!("result 不认 {s}")),
                }
            }
            "continue" => r.cont = flag(v)?,
            "timeout" => r.timeout = int(v)?.max(1) as u32,
            "message" => a.message = Some(v.as_str().ok_or("message 要是字")?.to_string()),
            "give" => a.give = list(v).into_iter().map(stack).collect::<Result<_, _>>()?,
            "drop" => a.drop = list(v).into_iter().map(stack).collect::<Result<_, _>>()?,
            "damage" => a.damage = v.as_str().and_then(|s| s.split('=').next_back()).and_then(|s| s.trim().parse().ok()).or_else(|| num(v).map(|f| f as f32)).ok_or("damage 认不出")?,
            "fire" => a.fire = int(v)? as i32,
            "potion" | "potionnoparticles" => {
                for p in list(v) {
                    let s = p.as_str().ok_or("potion 要是字")?;
                    // 效果,时长(刻),等级
                    let f: Vec<&str> = s.split(',').collect();
                    let name = f[0].strip_prefix("minecraft:").unwrap_or(f[0]).to_string();
                    a.potion.push((name, f.get(1).and_then(|t| t.trim().parse().ok()).unwrap_or(20), f.get(2).and_then(|t| t.trim().parse().ok()).unwrap_or(0)));
                }
            }
            "setblock" => {
                let s = v.as_str().or_else(|| v.get("block").and_then(Value::as_str)).ok_or("setblock 认不出")?;
                a.set_block = Some(world::id_of(s.strip_prefix("minecraft:").unwrap_or(s)).ok_or_else(|| format!("没有方块 {s}"))?);
            }
            "healthset" => a.health[0] = Some(num(v).ok_or("healthset")? as f32),
            "healthmultiply" => a.health[1] = Some(num(v).ok_or("healthmultiply")? as f32),
            "healthadd" => a.health[2] = Some(num(v).ok_or("healthadd")? as f32),
            "nodespawn" => a.keep = flag(v)?,
            "item" => {
                let span = o.get("itemcount").and_then(Value::as_str).and_then(|s| s.split('/').next()).map(|s| {
                    let mut p = s.split('-').map(|x| x.trim().parse::<u8>().unwrap_or(1));
                    let a = p.next().unwrap_or(1);
                    (a, p.next().unwrap_or(a))
                });
                let (lo, hi) = span.unwrap_or((1, 1));
                for s in list(v) {
                    let (n, _) = stack(s)?;
                    a.add.push((n, lo, hi.max(lo)));
                }
            }
            "itemcount" => {}
            "remove" => a.remove = names(v)?,
            "removeall" => a.remove_all = flag(v)?,
            other => return Err(format!("咱这里没有 “{other}”")),
        }
    }
    Ok(r)
}

/// 照顺序找第一条对上的规则（InControl 的 match → return）。
pub fn first<'a>(list: &'a List, a: &mut Ask) -> Option<&'a Rule> {
    list.iter().find(|r| r.matches(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask<'a>(pos: IVec3, held: Option<&'a str>, block: &'a dyn Fn(IVec3) -> BlockId, count: &'a dyn Fn(Option<&str>) -> usize, random: &'a mut dyn FnMut() -> f32) -> Ask<'a> {
        Ask { pos, spot: pos, mob: Some(("cow", false)), player: Some((DVec3::ZERO, held, None, [None; 4])), light: [15, 0], sky: true, block, count, random }
    }

    #[test]
    fn parse_and_match() {
        let v: Value = serde_json::from_str(
            r##"[
            {"mob": "minecraft:cow", "maxcount": {"mob": "cow", "amount": 3}, "result": "deny"},
            {"block": "#minecraft:logs", "blockoffset": {"y": -1}, "helditem": "minecraft:diamond_axe", "result": "deny", "message": "不许砍"},
            {"height": "range(60,70)", "time": "lt(13000)", "result": "allow"},
            {"biome": "minecraft:plains", "result": "deny"}
        ]"##,
        )
        .unwrap();
        let rules: Vec<Result<Rule, String>> = v.as_array().unwrap().iter().map(parse).collect();
        assert!(rules[3].is_err());
        let rules: Vec<Rule> = rules.into_iter().take(3).map(Result::unwrap).collect();
        set_world(24000 * 5 + 6000, false, false);
        let log = reg().default_of("oak_log").unwrap();
        let block = move |p: IVec3| if p.y == 63 { log } else { world::AIR };
        let mut rnd = || 0.5;
        let many = |_: Option<&str>| 5;
        let few = |m: Option<&str>| if m == Some("cow") { 1 } else { 9 };
        // maxcount：少于 3 只才对上
        assert!(!rules[0].matches(&mut ask(IVec3::new(0, 64, 0), None, &block, &many, &mut rnd)));
        assert!(rules[0].matches(&mut ask(IVec3::new(0, 64, 0), None, &block, &few, &mut rnd)));
        assert!(rules[1].matches(&mut ask(IVec3::new(0, 64, 0), Some("diamond_axe"), &block, &few, &mut rnd)));
        assert!(!rules[1].matches(&mut ask(IVec3::new(0, 64, 0), Some("iron_axe"), &block, &few, &mut rnd)));
        assert_eq!(rules[1].acts.message.as_deref(), Some("不许砍"));
        assert!(rules[2].matches(&mut ask(IVec3::new(0, 64, 0), None, &block, &few, &mut rnd)));
        set_world(13500, false, false);
        assert!(!rules[2].matches(&mut ask(IVec3::new(0, 64, 0), None, &block, &few, &mut rnd)));
    }
}
