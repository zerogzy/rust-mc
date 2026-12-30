//! 规则（InControl）：`rules/` 目录里的 spawn.json、loot.json、breakevents.json、placeevents.json、
//! leftclicks.json、rightclicks.json、effects.json，写法和 InControl 一样（一个规则数组，条件 + 动作）。
//!
//! 只认咱游戏里有的东西：动物、方块、物品、时间天气、光照、高度、距离、手上身上的东西。
//! 原版有、这里没有的条件（生物群系、结构、维度、难度、季节、阶段……）写了就整条规则不生效，启动时打印出来。
//! 没写规则时什么也不做：每个处理器先看列表是不是空的。
//!
//! 时间、天气、方块、光照、生物数量和随机数都从事件上下文 [`Ctx`] 拿（design.md D9、D12）。

use modapi::{BlockId, id_of, reg};
use modapi::{Ctx, DVec3, IVec3, Kind, Stack};
use serde_json::Value;
use std::path::Path;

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

/// 物品、方块的名字列表（照写的完整 id 或短名，按注册表解析后比较；#开头是标签）。
#[derive(Clone, Debug, Default)]
pub struct Names(Vec<String>);

impl Names {
    fn parse(v: &Value) -> Option<Self> {
        let one = |v: &Value| -> Option<String> {
            // InControl 也认 {"block": "..."} / {"item": "..."} 的写法
            let s = v.as_str().or_else(|| v.get("block").or(v.get("item")).or(v.get("tag")).and_then(Value::as_str))?;
            let tag = v.get("tag").is_some() || s.starts_with('#');
            let s = s.trim_start_matches('#');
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
            Some(t) => id_of(n).is_some_and(|id| reg().tag(id, t)),
            None => {
                let r = reg();
                r.item(s).is_some_and(|i| r.item(n) == Some(i))
            }
        })
    }

    fn block(&self, id: BlockId) -> bool {
        let r = reg();
        let base = r.block(id).base;
        self.0.iter().any(|s| match s.strip_prefix('#') {
            Some(t) => r.tag(id, t),
            None => r.default_of(s) == Some(base),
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
    /// (动物, 数量)：世界里这种动物少于 / 至少多少。
    MaxCount(Herd, usize),
    MinCount(Herd, usize),
}

/// 数量条件数哪些生物（解析时就把名字换成种类）。
#[derive(Clone, Copy, Debug)]
enum Herd {
    All,
    One(Kind),
    /// 名字咱这里没有：永远是 0 只。
    None,
}

/// `give`、`drop` 里的一项（`Tools.parseStackWithFactor` 读出来的 `Pair<Float, ItemStack>`）：物品、数量、权重、是不是空的。
/// 空的（`{"empty": ...}`）时 `item` 是空串。
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub item: String,
    pub count: i32,
    pub weight: f32,
    pub empty: bool,
}

/// 要做的事。
#[derive(Clone, Debug, Default)]
pub struct Acts {
    pub message: Option<String>,
    /// 给玩家：几项里挑一项（design.md D6）。
    pub give: Vec<Pick>,
    /// 掉在那个位置：几项里挑一项。
    pub drop: Vec<Pick>,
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

/// 玩家：位置、主手、副手、盔甲（0 脚 1 腿 2 胸 3 头）。
pub type Someone = (DVec3, Option<&'static str>, Option<&'static str>, [Option<&'static str>; 4]);

/// 发生事的地方：查条件要用的东西都在这；世界的情况从事件上下文拿。
pub struct Ask<'a, 'w> {
    pub pos: IVec3,
    /// 查 block 条件的那格（生成、掉落时是脚下那格）。
    pub spot: IVec3,
    /// 动物（名字, 小的）。
    pub mob: Option<(&'static str, bool)>,
    pub player: Option<Someone>,
    /// 放置规则：这一格当作已经是要放的方块。
    pub placing: Option<(IVec3, BlockId)>,
    pub ctx: &'a mut Ctx<'w>,
}

impl Ask<'_, '_> {
    fn block(&self, p: IVec3) -> BlockId {
        match self.placing {
            Some((q, id)) if q == p => id,
            _ => self.ctx.block(p),
        }
    }

    fn count(&self, h: Herd) -> usize {
        match h {
            Herd::All => self.ctx.count(None),
            Herd::One(k) => self.ctx.count(Some(k)),
            Herd::None => 0,
        }
    }
}

impl Rule {
    pub fn matches(&self, a: &mut Ask) -> bool {
        let (time, days) = (a.ctx.time(), a.ctx.days());
        // 光照只在规则里有光照条件时才查
        let light = if self.checks.iter().any(|c| matches!(c, Check::Light(_) | Check::MinLight(_) | Check::MaxLight(_) | Check::MinSky(_) | Check::MaxSky(_) | Check::MinFull(_) | Check::MaxFull(_))) { a.ctx.light(a.pos) } else { [0, 0] };
        let held = |a: &Ask, i: usize| a.player.as_ref().and_then(|p| [p.1, p.2][i]);
        self.checks.iter().all(|c| match c {
            Check::Mob(l) => a.mob.is_some_and(|m| l.iter().any(|n| n == m.0)),
            // 咱的动物都不主动打人
            Check::Passive(b) => a.mob.is_some() == *b,
            Check::Hostile(b) => !*b,
            Check::Baby(b) => a.mob.is_some_and(|m| m.1 == *b),
            Check::Random(r) => a.ctx.random() < *r,
            Check::SeeSky(b) => a.ctx.sees_sky(a.pos) == *b,
            Check::Rain => a.ctx.raining(),
            Check::Thunder => a.ctx.thundering(),
            Check::Time(e) => e.test(time),
            Check::MinTime(t) => time >= *t,
            Check::MaxTime(t) => time <= *t,
            Check::Light(e) => e.test(light[1] as i64),
            Check::MinLight(l) => light[1] as i64 >= *l,
            Check::MaxLight(l) => light[1] as i64 <= *l,
            Check::MinSky(l) => light[0] as i64 >= *l,
            Check::MaxSky(l) => light[0] as i64 <= *l,
            Check::MinFull(l) => light[0].max(light[1]) as i64 >= *l,
            Check::MaxFull(l) => light[0].max(light[1]) as i64 <= *l,
            Check::Height(e) => e.test(a.pos.y as i64),
            Check::MinHeight(h) => a.pos.y as i64 >= *h,
            Check::MaxHeight(h) => a.pos.y as i64 <= *h,
            Check::MinDist(d) => a.player.as_ref().is_none_or(|p| p.0.floor().distance_squared(a.pos.as_dvec3()) >= d * d),
            Check::MaxDist(d) => a.player.as_ref().is_some_and(|p| p.0.floor().distance_squared(a.pos.as_dvec3()) <= d * d),
            Check::Block(l, off) => l.block(a.block(a.spot + *off)),
            Check::Held(l, lack) => l.item(held(a, 0)) != *lack,
            Check::Off(l, lack) => l.item(held(a, 1)) != *lack,
            Check::Both(l) => l.item(held(a, 0)) || l.item(held(a, 1)),
            Check::Armor(k, l, lack) => l.item(a.player.as_ref().and_then(|p| p.3[*k])) != *lack,
            Check::Player(b) => a.player.is_some() == *b,
            Check::DayCount(e) => e.test(days),
            Check::DayEvery(n) => *n > 0 && days % n == 0,
            Check::MinDays(n) => days >= *n,
            Check::MaxDays(n) => days < *n,
            Check::MaxCount(m, n) => a.count(*m) < *n,
            Check::MinCount(m, n) => a.count(*m) >= *n,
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

const FILES: [&str; 7] = ["spawn", "loot", "breakevents", "placeevents", "leftclicks", "rightclicks", "effects"];

/// 读 `dir` 里的 7 个规则文件。没有目录就建好目录和 7 个内容为 `[]` 的文件，和 InControl 一样。
/// 返回读到的规则和要打印的信息（写坏的文件、不生效的规则，每条含文件名；规则还写明第几条，从 1 数）。
pub fn load(dir: &Path) -> (Rules, Vec<String>) {
    let mut said = Vec::new();
    // 没给规则目录（`Env::default()` 的空路径）：没有规则，也不在当前目录建文件
    if dir.as_os_str().is_empty() {
        return (Rules::default(), said);
    }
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
                said.push(format!("规则 {f}.json：最外层要是数组"));
                continue;
            }
            Err(e) => {
                said.push(format!("规则 {f}.json 写错了：{e}"));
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
                Err(e) => said.push(format!("规则 {f}.json 第 {} 条不生效：{e}", i + 1)),
            }
        }
    }
    (out, said)
}

/// `drop` 最多拆成几条 `Drop`（每条最多 255 个）：规则里写了离谱的数量时不卡死（design.md D6）。
pub const DROP_SPLIT_MAX: i32 = 64;

/// `give`、`drop` 挑一项：没有项不挑；只有一项用它，不抽随机数；几项照 `getRandomItem` 抽（[`choose`]）。
/// 挑中的是空的、或者数量小于等于 0 时返回 None（原模组 `Inventory.add` 返回 false、`spawnAtLocation` 返回 null，什么也不发生）。
fn pick(list: &[Pick], ctx: &mut Ctx) -> Option<(Stack, i32)> {
    let p = match list {
        [] => return None,
        [one] => one,
        _ => {
            let total: f32 = list.iter().map(|p| p.weight).sum();
            choose(list, ctx.random() * total)?
        }
    };
    if p.empty || p.count <= 0 {
        return None;
    }
    Some((Stack::named(&p.item, 1)?, p.count))
}

/// `RuleBase.getRandomItem`：`r` 已经是随机数乘权重总和；按书写顺序 `r <= 权重` 就挑它，否则减掉看下一项，都没挑中是 None。
pub fn choose(list: &[Pick], mut r: f32) -> Option<&Pick> {
    for p in list {
        if r <= p.weight {
            return Some(p);
        }
        r -= p.weight;
    }
    None
}

/// 玩家操作类规则的动作换成命令（design.md D10），`at` 是发生事的那一格。
/// 顺序照原模组 `RuleBase.addActions` 登记动作的顺序：效果、着火、扣血、提示、给东西、掉东西、换方块
/// （扣血能打死玩家时先死后给，给的东西进了掉空的物品栏）。
pub fn commands(acts: &Acts, at: IVec3, ctx: &mut Ctx) {
    use modapi::Cmd;
    for (n, t, amp) in &acts.potion {
        if let Some(e) = modapi::Effect::parse(n) {
            ctx.cmd(Cmd::Potion(e, *t, *amp));
        }
    }
    if acts.fire > 0 {
        ctx.cmd(Cmd::Fire(acts.fire));
    }
    if acts.damage > 0.0 {
        ctx.cmd(Cmd::Damage(acts.damage));
    }
    if let Some(m) = &acts.message {
        ctx.cmd(Cmd::Message(m.clone()));
    }
    // addGiveAction：`Inventory.add` 不成功就在玩家身上 `spawnAtLocation` 一整份（原模组这样，放进去一部分也再掉一整份）
    if let Some((s, count)) = pick(&acts.give, ctx) {
        ctx.cmd(Cmd::InventoryAdd { item: s.clone(), count, or_else: vec![Cmd::SpawnAtPlayer { item: s, count, dy: 1.05 }] });
    }
    // addDropAction：一个掉落物装下全部；我们一个最多 255 个，拆成几条，最多 DROP_SPLIT_MAX 条
    if let Some((s, count)) = pick(&acts.drop, ctx) {
        let mut left = count;
        for _ in 0..DROP_SPLIT_MAX {
            if left <= 0 {
                break;
            }
            let n = left.min(255);
            ctx.cmd(Cmd::Drop(at, Stack { count: n as u8, ..s.clone() }));
            left -= n;
        }
        if left > 0 {
            // 和规则写错的提示一样打印（modapi 没有日志接口）
            eprintln!("InControl：drop {count} 个 {} 超过上限 {}，多出的 {left} 个丢掉", s.name(), DROP_SPLIT_MAX * 255);
        }
    }
    if let Some(id) = acts.set_block {
        ctx.cmd(Cmd::SetBlock(at, id));
    }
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

/// `give`、`drop` 的一项（design.md D6）。
/// 字符串照 `Tools.parseStackWithFactor(String)`："0.5=minecraft:diamond" 前面是权重（解析不了取 1.0），否则整串是物品 id，数量 1。
/// 对象照 `parseStackWithFactor(JsonObject)`、`parseStack(JsonObject)`：有 `empty` 就是空的；`item` 是 id；`count` 照 gson
/// `getAsInt`，不写是 1；`factor` 是权重，不写是 1.0。认不出的 id、带 `{` 的组件写法、超出 32 位的数量报错。
fn stack(v: &Value) -> Result<Pick, String> {
    let known = |n: &str| if Stack::named(n, 1).is_some() { Ok(n.to_string()) } else { Err(format!("没有物品 {n}")) };
    match v {
        Value::Object(o) => {
            let weight = match o.get("factor") {
                None => 1.0,
                Some(f) => num(f).ok_or_else(|| format!("factor {f} 不是数字"))? as f32,
            };
            if o.contains_key("empty") {
                return Ok(Pick { item: String::new(), count: 1, weight, empty: true });
            }
            let item = match o.get("item") {
                Some(Value::String(s)) => known(s)?,
                Some(Value::Number(n)) => known(&n.to_string())?,
                Some(x) => return Err(format!("item {x} 不是物品")),
                None => return Err(format!("{v} 没写 item")),
            };
            let count = match o.get("count") {
                None => 1,
                Some(c) => gson_int(c).ok_or_else(|| format!("count {c} 不是 32 位整数"))?,
            };
            Ok(Pick { item, count, weight, empty: false })
        }
        Value::String(s) => {
            let i = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
            let (weight, id) = match s[i..].strip_prefix('=') {
                Some(rest) => (s[..i].parse::<f32>().unwrap_or(1.0), rest),
                None => (1.0, s.as_str()),
            };
            Ok(Pick { item: known(id)?, count: 1, weight, empty: false })
        }
        _ => Err(format!("{v} 不是物品")),
    }
}

/// loot.json 的 `item`：物品名。写法和检查照改写 give 之前的（"名字"、"3 名字"、`{"item": ..., "count": n}`，
/// 数量要是 1 到 64，但不用），这次不动（原模组 `LootRule.getItems` 用 `Tools.parseStack`，等迁移掉落规则时再对照）。
fn loot_item(v: &Value) -> Result<String, String> {
    let n = match v {
        Value::Object(o) => {
            if let Some(c) = o.get("count") {
                num(c).filter(|f| (1.0..=64.0).contains(f)).ok_or_else(|| format!("count {c} 要是 1 到 64"))?;
            }
            o.get("item").and_then(Value::as_str).unwrap_or("").to_string()
        }
        _ => {
            let s = v.as_str().ok_or_else(|| format!("{v} 不是物品"))?.trim();
            match s.split_once(' ') {
                Some((k, n)) if k.parse::<u32>().is_ok() => {
                    if !(1..=64).contains(&k.parse::<u32>().unwrap()) {
                        return Err(format!("{s} 的数量要是 1 到 64"));
                    }
                    n.trim().to_string()
                }
                _ => s.to_string(),
            }
        }
    };
    if Stack::named(&n, 1).is_none() {
        return Err(format!("没有物品 {n}"));
    }
    Ok(n)
}

/// gson `JsonPrimitive.getAsInt`：数字截掉小数部分，能解析成整数的字符串也行；超出 32 位、别的写法返回 None（design.md D6）。
fn gson_int(v: &Value) -> Option<i32> {
    match v {
        Value::Number(n) => {
            let f = n.as_i64().map(|i| i as f64).or_else(|| n.as_f64())?;
            let t = f.trunc();
            (t >= i32::MIN as f64 && t <= i32::MAX as f64).then_some(t as i32)
        }
        Value::String(s) => s.parse::<i32>().ok(),
        _ => None,
    }
}

fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        _ => vec![v],
    }
}

/// 数量："count" 或 {"mob": ..., "amount": n}（CountInfo 的常用写法）。
fn count(v: &Value) -> Result<(Herd, usize), String> {
    if let Some(n) = num(v) {
        return Ok((Herd::All, n as usize));
    }
    let o = v.as_object().ok_or_else(|| format!("{v} 不是数量"))?;
    let n = o.get("amount").and_then(num).ok_or("缺 amount")? as usize;
    let mob = o.get("mob").and_then(Value::as_str).map(|m| m.strip_prefix("minecraft:").unwrap_or(m).to_string());
    if o.keys().any(|k| !matches!(k.as_str(), "amount" | "mob" | "hostile" | "passive" | "all")) {
        return Err("数量里只认 mob/amount".into());
    }
    let herd = match mob {
        None => Herd::All,
        Some(m) => Kind::named(&m).map_or(Herd::None, Herd::One),
    };
    Ok((herd, n))
}

fn parse(v: &Value) -> Result<Rule, String> {
    let o = v.as_object().ok_or("不是 {…}")?;
    let mut r = Rule { checks: Vec::new(), result: Verdict::Default, cont: false, timeout: 20, acts: Acts::default() };
    let off = match o.get("blockoffset") {
        Some(b) => {
            // 不写的轴是 0；写了就要是 -64..=64 的数（再远的格子本来也不在附近）
            let axis = |k: &str| -> Result<i32, String> {
                match b.get(k) {
                    None => Ok(0),
                    Some(v) => num(v).filter(|f| (-64.0..=64.0).contains(f)).map(|f| f as i32).ok_or_else(|| format!("blockoffset.{k} 要是 -64 到 64 的数")),
                }
            };
            IVec3::new(axis("x")?, axis("y")?, axis("z")?)
        }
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
            "timeout" => r.timeout = int(v)?.clamp(1, u32::MAX as i64) as u32,
            "message" => a.message = Some(v.as_str().ok_or("message 要是字")?.to_string()),
            "give" => a.give = list(v).into_iter().map(stack).collect::<Result<_, _>>()?,
            "drop" => a.drop = list(v).into_iter().map(stack).collect::<Result<_, _>>()?,
            "damage" => a.damage = v.as_str().and_then(|s| s.split('=').next_back()).and_then(|s| s.trim().parse().ok()).or_else(|| num(v).map(|f| f as f32)).filter(|d: &f32| d.is_finite()).ok_or("damage 认不出")?,
            "fire" => a.fire = int(v)? as i32,
            "potion" | "potionnoparticles" => {
                for p in list(v) {
                    let s = p.as_str().ok_or("potion 要是字")?;
                    // 效果,时长(刻),等级；时长不写是 20，等级不写是 0；写了就要是数
                    let f: Vec<&str> = s.split(',').collect();
                    let name = f[0].trim().strip_prefix("minecraft:").unwrap_or(f[0].trim()).to_string();
                    if modapi::Effect::parse(&name).is_none() {
                        return Err(format!("没有效果 {name}"));
                    }
                    let ticks = match f.get(1) {
                        None => 20,
                        Some(t) => t.trim().parse::<i32>().ok().filter(|&t| t > 0).ok_or_else(|| format!("potion 时长 {t} 要是正整数"))?,
                    };
                    let amp = match f.get(2) {
                        None => 0,
                        Some(t) => t.trim().parse::<u8>().ok().filter(|&a| a <= 127).ok_or_else(|| format!("potion 等级 {t} 要是 0 到 127"))?,
                    };
                    a.potion.push((name, ticks, amp));
                }
            }
            "setblock" => {
                let s = v.as_str().or_else(|| v.get("block").and_then(Value::as_str)).ok_or("setblock 认不出")?;
                a.set_block = Some(id_of(s).ok_or_else(|| format!("没有方块 {s}"))?);
            }
            "healthset" => a.health[0] = Some(num(v).map(|f| f as f32).filter(|f| f.is_finite()).ok_or("healthset 要是数")?),
            "healthmultiply" => a.health[1] = Some(num(v).map(|f| f as f32).filter(|f| f.is_finite()).ok_or("healthmultiply 要是数")?),
            "healthadd" => a.health[2] = Some(num(v).map(|f| f as f32).filter(|f| f.is_finite()).ok_or("healthadd 要是数")?),
            "nodespawn" => a.keep = flag(v)?,
            "item" => {
                // itemcount："2-5"（2 到 5 个）或 "3"；按抢夺分档的 "/" 后面几档不认，只取第一档
                let (lo, hi) = match o.get("itemcount") {
                    None => (1, 1),
                    Some(c) => {
                        let s = c.as_str().ok_or("itemcount 要是字，比如 \"2-5\"")?;
                        let first = s.split('/').next().unwrap_or("");
                        let n: Vec<u8> = first.split('-').map(|x| x.trim().parse::<u8>()).collect::<Result<_, _>>().map_err(|_| format!("itemcount {s} 认不出"))?;
                        if n.iter().any(|&k| k > 64) {
                            return Err(format!("itemcount {s} 的数要在 0 到 64 之间"));
                        }
                        match n.as_slice() {
                            [a] => (*a, *a),
                            [a, b] => (*a, *b),
                            _ => return Err(format!("itemcount {s} 认不出")),
                        }
                    }
                };
                for s in list(v) {
                    let n = loot_item(s)?;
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
    use modapi::World;

    /// 牛 `cows` 只，别的每种 `others` 只。
    fn census(cows: u32, others: u32) -> Vec<u32> {
        let mut c = vec![others; Kind::count()];
        c[Kind::Cow.index()] = cows;
        c
    }

    fn ask<'a, 'w>(pos: IVec3, held: Option<&'static str>, ctx: &'a mut Ctx<'w>) -> Ask<'a, 'w> {
        Ask { pos, spot: pos, mob: Some(("cow", false)), player: Some((DVec3::ZERO, held, None, [None; 4])), placing: None, ctx }
    }

    #[test]
    fn empty_dir_creates_nothing() {
        let (r, said) = load(Path::new(""));
        assert!(r.breaks.is_empty() && said.is_empty());
        assert!(!Path::new("breakevents.json").exists());
    }

    /// 写坏的值：这一条报错（跳过），不崩，也不悄悄换成默认值。
    #[test]
    fn bad_values_rejected() {
        let one = |j: &str| parse(&serde_json::from_str::<Value>(j).unwrap());
        // timeout 截成 u32 以后不能变成 0（每刻 tick % 0 会崩）
        assert!(one(r#"{"timeout": 4294967296, "give": "minecraft:diamond"}"#).unwrap().timeout > 0);
        assert_eq!(one(r#"{"timeout": -5}"#).unwrap().timeout, 1);
        for bad in [
            r#"{"potion": "minecraft:absorption,100,255"}"#,
            r#"{"potion": "minecraft:speed,abc,0"}"#,
            r#"{"potion": "minecraft:no_such_effect,100,0"}"#,
            r#"{"item": "minecraft:diamond", "itemcount": "a-b"}"#,
            r#"{"item": "minecraft:diamond", "itemcount": 3}"#,
            r#"{"give": {"item": "minecraft:diamond", "count": "x"}}"#,
            // 前面带数量的旧写法：整串当物品 id，认不出（design.md D6）
            r#"{"give": "100 minecraft:diamond"}"#,
            r#"{"give": "0 minecraft:diamond"}"#,
            r#"{"item": "minecraft:diamond", "itemcount": "2-200"}"#,
            r#"{"healthset": "NaN"}"#,
            r#"{"healthadd": 1e40}"#,
            r#"{"damage": "inf"}"#,
            r#"{"block": "minecraft:dirt", "blockoffset": {"y": 10000000000}}"#,
            r#"{"block": "minecraft:dirt", "blockoffset": {"y": "abc"}}"#,
        ] {
            assert!(one(bad).is_err(), "应报错：{bad}");
        }
        let ok = one(r#"{"potion": "minecraft:speed,100,1", "item": "minecraft:diamond", "itemcount": "2-5"}"#).unwrap();
        assert_eq!(ok.acts.potion, [("speed".to_string(), 100, 1)]);
        assert_eq!(ok.acts.add, [("minecraft:diamond".to_string(), 2, 5)]);
        // 物品名照写的存（不去掉 minecraft:，design.md D5），查的时候按注册表解析
        // itemcount 下限 0 保留（可能不掉），上限 64 能过
        let ok = one(r#"{"item": "minecraft:diamond", "itemcount": "0-64"}"#).unwrap();
        assert_eq!(ok.acts.add, [("minecraft:diamond".to_string(), 0, 64)]);
        // 数量没有上下限（照 gson getAsInt 读成 i32，design.md D6）；字符串写法数量是 1
        let ok = one(r#"{"give": [{"item": "minecraft:diamond", "count": 65}, {"item": "minecraft:diamond", "count": 0}, "minecraft:diamond"]}"#).unwrap();
        assert_eq!(ok.acts.give.iter().map(|p| p.count).collect::<Vec<_>>(), [65, 0, 1]);
    }

    fn give_of(j: &str) -> Result<Vec<Pick>, String> {
        parse(&serde_json::from_str::<Value>(j).unwrap()).map(|r| r.acts.give)
    }

    fn diamond(count: i32, weight: f32) -> Pick {
        Pick { item: "minecraft:diamond".into(), count, weight, empty: false }
    }

    /// 字符串写法照 `parseStackWithFactor(String)`：`数字和点=` 前面是权重，解析不了取 1.0；否则整串是 id。
    #[test]
    fn stack_string_factor() {
        assert_eq!(give_of(r#"{"give": "0.5=minecraft:diamond"}"#).unwrap(), [diamond(1, 0.5)]);
        assert_eq!(give_of(r#"{"give": "3=minecraft:diamond"}"#).unwrap(), [diamond(1, 3.0)]);
        assert_eq!(give_of(r#"{"give": "1.2.3=minecraft:diamond"}"#).unwrap(), [diamond(1, 1.0)], "解析不了的权重取 1.0");
        assert_eq!(give_of(r#"{"give": "=minecraft:diamond"}"#).unwrap(), [diamond(1, 1.0)]);
        assert_eq!(give_of(r#"{"give": "minecraft:diamond"}"#).unwrap(), [diamond(1, 1.0)]);
        // 前面不全是数字和点：整串当 id，认不出
        assert!(give_of(r#"{"give": "x=minecraft:diamond"}"#).is_err());
        // 组件写法：认不出物品
        assert!(give_of(r#"{"give": "minecraft:diamond{a:1}"}"#).is_err());
    }

    /// 对象写法照 `parseStackWithFactor(JsonObject)`、`parseStack(JsonObject)`，`count` 照 gson `getAsInt`。
    #[test]
    fn stack_object() {
        assert_eq!(give_of(r#"{"give": {"item": "minecraft:diamond", "count": 3.7}}"#).unwrap(), [diamond(3, 1.0)]);
        assert_eq!(give_of(r#"{"give": {"item": "minecraft:diamond", "count": -3.7}}"#).unwrap(), [diamond(-3, 1.0)]);
        assert_eq!(give_of(r#"{"give": {"item": "minecraft:diamond", "count": "5"}}"#).unwrap(), [diamond(5, 1.0)]);
        assert_eq!(give_of(r#"{"give": {"item": "minecraft:diamond", "factor": 2.5}}"#).unwrap(), [diamond(1, 2.5)]);
        assert_eq!(give_of(r#"{"give": {"item": "minecraft:diamond", "count": 2147483647}}"#).unwrap(), [diamond(i32::MAX, 1.0)]);
        for bad in [
            r#"{"give": {"item": "minecraft:diamond", "count": "x"}}"#,
            r#"{"give": {"item": "minecraft:diamond", "count": "3.7"}}"#,
            r#"{"give": {"item": "minecraft:diamond", "count": 2147483648}}"#,
            r#"{"give": {"item": "minecraft:diamond", "count": -1e10}}"#,
            r#"{"give": {"item": "minecraft:diamond", "count": true}}"#,
            r#"{"give": {"item": "minecraft:no_such_item"}}"#,
            r#"{"give": {"count": 3}}"#,
            r#"{"give": {"item": "minecraft:diamond", "factor": "x"}}"#,
        ] {
            assert!(give_of(bad).is_err(), "应报错：{bad}");
        }
        // 有 empty 就是空的，别的键不看
        let e = give_of(r#"{"give": [{"empty": true, "factor": 3}, {"empty": false, "item": "x"}]}"#).unwrap();
        assert!(e.iter().all(|p| p.empty) && e[0].weight == 3.0);
    }

    /// 坏数据：give、drop 写成数字、null、嵌套数组时报错，不崩。
    #[test]
    fn stack_bad_shapes() {
        for bad in [r#"{"give": 5}"#, r#"{"give": null}"#, r#"{"give": [["minecraft:diamond"]]}"#, r#"{"drop": [1, 2]}"#, r#"{"drop": null}"#] {
            assert!(parse(&serde_json::from_str::<Value>(bad).unwrap()).is_err(), "应报错：{bad}");
        }
    }

    /// `getRandomItem`：`r <= 权重` 就挑它，否则减掉看下一项；都没挑中是 None。
    #[test]
    fn choose_weighted() {
        let list = [diamond(1, 1.0), diamond(2, 1.0)];
        assert_eq!(choose(&list, 0.0).unwrap().count, 1);
        assert_eq!(choose(&list, 1.0).unwrap().count, 1, "等于权重算挑中");
        assert_eq!(choose(&list, 1.5).unwrap().count, 2);
        assert_eq!(choose(&list, 2.0).unwrap().count, 2);
        assert!(choose(&list, 2.5).is_none());
        let zero = [diamond(1, 0.0), diamond(2, 0.0)];
        assert_eq!(choose(&zero, 0.0).unwrap().count, 1, "权重全是 0 时 r 是 0，挑第一项");
    }

    /// 跑一遍 `commands`，返回（随机数的新状态，交出的命令）。
    fn run(json: &str) -> (u64, Vec<modapi::Cmd>) {
        let acts = parse(&serde_json::from_str::<Value>(json).unwrap()).unwrap().acts;
        let w = modtest::Flat::default();
        let c = census(0, 0);
        let mut ctx = Ctx::new(&w, World { clock: 6000, rain: false, thunder: false, time: 0, ..Default::default() }, &c, 7, 1);
        commands(&acts, IVec3::new(1, 2, 3), &mut ctx);
        ctx.finish()
    }

    /// give 交出 `InventoryAdd`，放不全时 `SpawnAtPlayer` 一整份（`addGiveAction`）；只有一项时不抽随机数。
    #[test]
    fn give_commands() {
        use modapi::Cmd;
        let (rng, cmds) = run(r#"{"give": {"item": "minecraft:diamond", "count": 100}}"#);
        assert_eq!(rng, 7, "只有一项不抽随机数");
        let s = Stack::named("diamond", 1).unwrap();
        assert_eq!(cmds, [Cmd::InventoryAdd { item: s.clone(), count: 100, or_else: vec![Cmd::SpawnAtPlayer { item: s, count: 100, dy: 1.05 }] }]);
        // 几项时抽一次随机数，只交一条
        let (rng, cmds) = run(r#"{"give": ["minecraft:diamond", "minecraft:emerald"]}"#);
        assert_ne!(rng, 7);
        assert_eq!(cmds.len(), 1);
        // 挑中的是空的、数量是 0 或负数：不交命令
        for j in [r#"{"give": {"empty": true}}"#, r#"{"give": [{"empty": 1}, {"empty": 2}]}"#, r#"{"give": {"item": "minecraft:diamond", "count": 0}}"#, r#"{"drop": {"item": "minecraft:diamond", "count": -2147483648}}"#] {
            assert!(run(j).1.is_empty(), "不应交命令：{j}");
        }
    }

    /// 动作的顺序照 `RuleBase.addActions`：效果、着火、扣血、提示、给东西、掉东西、换方块。
    #[test]
    fn commands_order() {
        use modapi::Cmd;
        let (_, cmds) = run(r#"{"potion": "minecraft:speed,100,1", "fire": 3, "damage": 2, "message": "m", "give": "minecraft:diamond", "drop": "minecraft:dirt", "setblock": "minecraft:stone"}"#);
        let order: Vec<&str> = cmds
            .iter()
            .map(|c| match c {
                Cmd::Potion(..) => "potion",
                Cmd::Fire(_) => "fire",
                Cmd::Damage(_) => "damage",
                Cmd::Message(_) => "message",
                Cmd::InventoryAdd { .. } => "give",
                Cmd::Drop(..) => "drop",
                Cmd::SetBlock(..) => "setblock",
                _ => "?",
            })
            .collect();
        assert_eq!(order, ["potion", "fire", "damage", "message", "give", "drop", "setblock"]);
    }

    /// drop 超过 255 个拆成几条，最多 64 条；`i32::MAX` 不卡（design.md D6）。
    #[test]
    fn drop_commands() {
        use modapi::Cmd;
        let counts = |cmds: &[Cmd]| cmds.iter().map(|c| if let Cmd::Drop(p, s) = c { assert_eq!(*p, IVec3::new(1, 2, 3)); s.count as i32 } else { panic!("{c:?}") }).collect::<Vec<_>>();
        assert_eq!(counts(&run(r#"{"drop": {"item": "minecraft:diamond", "count": 300}}"#).1), [255, 45]);
        let big = counts(&run(r#"{"drop": {"item": "minecraft:diamond", "count": 2147483647}}"#).1);
        assert_eq!(big.len(), DROP_SPLIT_MAX as usize);
        assert!(big.iter().all(|&n| n == 255));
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
        let w = modtest::Flat::default();
        w.set(IVec3::new(0, 63, 0), reg().default_of("oak_log").unwrap());
        let day = World { clock: 24000 * 5 + 6000, rain: false, thunder: false, time: 0, ..Default::default() };
        let (many, few) = (census(5, 5), census(1, 9));
        let mut ctx = Ctx::new(&w, day, &many, 1, 1);
        // maxcount：少于 3 只才对上
        assert!(!rules[0].matches(&mut ask(IVec3::new(0, 64, 0), None, &mut ctx)));
        let mut ctx = Ctx::new(&w, day, &few, 1, 1);
        assert!(rules[0].matches(&mut ask(IVec3::new(0, 64, 0), None, &mut ctx)));
        assert!(rules[1].matches(&mut ask(IVec3::new(0, 64, 0), Some("diamond_axe"), &mut ctx)));
        assert!(!rules[1].matches(&mut ask(IVec3::new(0, 64, 0), Some("iron_axe"), &mut ctx)));
        assert_eq!(rules[1].acts.message.as_deref(), Some("不许砍"));
        assert!(rules[2].matches(&mut ask(IVec3::new(0, 64, 0), None, &mut ctx)));
        let mut ctx = Ctx::new(&w, World { clock: 13500, rain: false, thunder: false, time: 0, ..Default::default() }, &few, 1, 1);
        assert!(!rules[2].matches(&mut ask(IVec3::new(0, 64, 0), None, &mut ctx)));
    }
}
