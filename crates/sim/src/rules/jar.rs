// 摘用 Horizon 833aa39ae crates/horizon-world/src/tag_layers.rs 的 push 分层逻辑。
// 改动：原版层按启用位置插入，用现有 world::tag 条目，按 26.3 只处理 replace 和 values。
//! 模组 jar 里的数据转成规则表的内部写法（design.md D9）：`data/<ns>/recipe/` 的 `crafting_shaped`、`crafting_shapeless`、`crafting_transmute`、`crafting_imbue`，
//! `data/<ns>/tags/item/` 的物品标签。格式照 26.3：
//! - 配方：`ShapedRecipe`、`ShapelessRecipe` 的 codec；材料（`Ingredient`）是 id、`#标签` 或 id 的列表；产出 `{id, count}`；
//!   `category` 缺省 `misc`，`group` 缺省空。材料或产出的物品不存在时整条配方不加载（26.3 解析失败，记错误跳过）。
//! - 切石、烧炼、模组登记的类型（mod-recipes-loot）不走内部写法，收进 [`Extra`]。战利品表在 `crate::loot`。
//! - 物品标签：照 `TagLoader`，`replace`、`#引用`、`required`。

use super::{Ids, Recipe};
use crate::hooks::DataTypes;
use crate::item::Stack;
use crate::recipes::{Custom, RecipeCx};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use world::BlockId;
use world::blocks::reg;
use world::log::warn;

/// 去掉 `minecraft:`：规则表内部的原版名字、标签名都是短的。
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

pub(crate) fn parse(bytes: &[u8], what: &str, jar: &str) -> Option<Value> {
    match serde_json::from_slice(modjar::strip_bom(bytes)) {
        Ok(v) => Some(v),
        Err(e) => {
            warn(format!("{what} 读不出来（{jar}）：{e}"));
            None
        }
    }
}

/// jar 里不走内部写法的规则（mod-recipes-loot design.md D1、D2、D6）。
#[derive(Default)]
pub(super) struct Extra {
    split_cooking: bool,
    fast_base: std::collections::HashSet<(&'static str, BlockId)>,
    /// 切石：材料、产出。
    cut: Vec<(Ids, Stack)>,
    /// 熔炉一族：炉子、材料、产出、刻数、配方书的页和组。
    cook: Vec<(&'static str, Ids, Stack, i32, String, String)>,
    custom: Custom,
    loaded: std::collections::HashSet<String>,
    loot: crate::loot::JarLoot,
}

/// 把 jar 里的数据并进规则表的 json `j`（`tags`、`shaped`、`loose`），其余的返回，由 [`Extra::add`] 加进建好的规则表。
pub(super) fn merge(j: &mut Value, jars: &modjar::Jars, types: &DataTypes) -> Extra {
    if !jars.jars.is_empty() {
        item_tags(j, jars.data_files("tags/item"), Some(0));
    }
    let mut extra = Extra::default();
    let files = jars.data_files("recipe").into_iter().map(|f| (format!("{}:{}", f.namespace, f.path), f.jar, f.bytes));
    let mut files: Vec<_> = official(&types.official_recipes).into_iter().chain(files).collect();
    let mut names = std::collections::HashSet::new();
    files.reverse();
    files.retain(|(name, _, _)| names.insert(name.clone()));
    split_sources(j, &mut extra, |id| names.contains(id));
    extra.loaded = recipes(j, files.into_iter().rev(), types, &mut extra);
    extra.loot = crate::loot::load(j, jars, types);
    // 作息也在官方 jar 里，和上面两样一起在启动时读
    crate::mob::brain_ai::schedule::load();
    if let Some(m) = j.as_object_mut() {
        m.remove(SPARE);
    }
    extra
}

impl Extra {
    pub(super) fn add(self, r: &mut super::Rules) {
        r.split_cooking = self.split_cooking;
        r.fast_base = self.fast_base;
        for (from, out) in self.cut {
            for &i in &from {
                r.cut.entry(i).or_default().push(out.clone());
            }
        }
        for (station, from, out, time, page, group) in self.cook {
            // 两条都对得上时用第一条
            for &i in &from {
                r.jar_cook.entry((station, i)).or_insert((out.clone(), time));
            }
            if station != "campfire" {
                r.book.push(Recipe { w: 0, h: 0, key: vec![from], out, cook: time, page, group, station: Some(station) });
            }
        }
        r.custom = self.custom;
        r.loaded_recipes = self.loaded;
        r.jar_loot = self.loot;
    }
}

/// 不写回规则表的原版物品标签（design.md D9）：短名 → 成员，只在读 jar 的配方和战利品表时查；配方用到的挪进 `tags`。
/// [`merge`] 最后删掉。
const SPARE: &str = "spare_tags";

/// 物品标签 `t`（短名）：规则表里的，或者没写回的原版标签。
fn find_tag<'a>(j: &'a Value, t: &str) -> Option<&'a Value> {
    j["tags"].get(t).or_else(|| j[SPARE].get(t))
}

/// 物品标签（design.md D9）：和方块标签同一套（`world::tag`，照 26.3 `TagLoader`），来源也一样：原版物品标签的原样写法 +
/// 规则表里的标签 + jar 的文件（按顺序合并，解析失败只跳过这个文件，`replace` 为真时换掉之前的），再按依赖展开，引用的标签
/// 先建；必需的条目找不到时整个标签不加载（规则表里原有的留成空表，项目自己的配方还引用着它）。规则表里原版也有的标签，其中
/// 不在 `minecraft` 命名空间的物品（老模块加的）展开以后原样并回去；原版没有的标签当直接条目。写回规则表的只有规则表里原有的
/// 标签和 jar 里有文件的标签，其余放进 [`SPARE`]（配方用到时再挪进来）。写回时标签名是短的，成员是完整 id。没有 jar 时
/// 规则表不动。
fn item_tags(j: &mut Value, files: Vec<modjar::DataFile>, vanilla_at: Option<usize>) {
    use world::tag::{Entry, vanilla_optional};
    let r = reg();
    let full = |s: &str| if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") };
    let mut builders: HashMap<String, Vec<Entry>> = HashMap::new();
    let mut vanilla = HashMap::new();
    for (path, t) in world::tag::vanilla()["item"].as_object().into_iter().flatten() {
        let f = world::tag::parse(t).unwrap_or_else(|e| panic!("vanilla_tags.json 的物品标签 {path} 坏了：{e}"));
        vanilla.insert(format!("minecraft:{path}"), (f.replace, vanilla_optional(f.values)));
    }
    let mut existing: Vec<String> = Vec::new();
    let mut late: Vec<(String, BlockId)> = Vec::new();
    for (k, v) in j["tags"].as_object().into_iter().flatten() {
        let name = full(k);
        // 规则表里老模块的物品写的是短名：先认出物品，按它真正的命名空间分
        let members: Vec<BlockId> = v.as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|s| r.item(s)).collect();
        if vanilla.contains_key(&name) {
            builders.entry(name.clone()).or_default();
            late.extend(members.into_iter().filter(|&i| r.item_ident(i).is_some_and(|id| id.namespace() != "minecraft")).map(|i| (name.clone(), i)));
        } else {
            builders.insert(name.clone(), members.into_iter().filter_map(|i| r.item_ident(i)).map(|id| Entry { id: id.as_str().to_string(), tag: false, required: false }).collect());
        }
        existing.push(name);
    }
    let mut from_jar: Vec<String> = Vec::new();
    let mut files = files.into_iter();
    for i in 0..=files.len() {
        if vanilla_at == Some(i) {
            for (name, (replace, entries)) in vanilla.drain() {
                let list = builders.entry(name).or_default();
                if replace {
                    list.clear();
                }
                list.extend(entries);
            }
        }
        let Some(f) = files.next() else { break };
        let name = format!("{}:{}", f.namespace, f.path);
        from_jar.push(name.clone());
        let Some(v) = parse(&f.bytes, &format!("物品标签 {name}"), &f.jar) else { continue };
        // 26.3 TagLoader.load：先建条目表再解析格式，格式不对的文件跳过，标签照样有
        let list = builders.entry(name.clone()).or_default();
        let file = match world::tag::parse(&v) {
            Ok(file) => file,
            Err(e) => {
                warn(format!("物品标签 {name} 读不出来（{}）：{e}", f.jar));
                continue;
            }
        };
        if file.replace {
            list.clear();
        }
        list.extend(vanilla_optional(file.values));
    }
    let mut built = world::tag::build(&builders, |id| r.item(id), "物品标签");
    for (tag, i) in late {
        if let Some(Some(v)) = built.get_mut(&tag)
            && !v.contains(&i)
        {
            v.push(i);
        }
    }
    let mut spare = Map::new();
    let tags = j["tags"].as_object_mut().expect("规则表没有 tags");
    for (name, members) in built {
        let keep = existing.contains(&name) || from_jar.contains(&name);
        let list = match members {
            Some(m) => m.into_iter().filter_map(|i| r.item_ident(i)).map(|i| Value::String(i.as_str().to_string())).collect(),
            None if existing.contains(&name) => Vec::new(),
            None => continue,
        };
        let to = if keep { &mut *tags } else { &mut spare };
        to.insert(short(&name).to_string(), Value::Array(list));
    }
    j[SPARE] = Value::Object(spare);
}

/// 一条配方为什么不加载。
pub(crate) enum Fail {
    /// 用到本项目砍掉的原版物品（`minecraft:` 命名空间、注册表里没有）：不写警告（design.md D9）。
    Cut,
    /// 写法不支持、别的命名空间的物品找不到：写警告。
    Bad(String),
}

impl From<&str> for Fail {
    fn from(s: &str) -> Self {
        Fail::Bad(s.to_string())
    }
}

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail::Bad(s)
    }
}

/// 物品 `id` 找不到时：原版命名空间的当作砍掉的。
fn missing_item(id: &str, what: &str) -> Fail {
    if id.contains(':') && !id.starts_with("minecraft:") { Fail::Bad(format!("{what} {id} 不存在")) } else { Fail::Cut }
}

/// 一个材料（26.3 `Ingredient`）转成内部写法：`a|b`、`#短标签名`。认不出的返回 Err（缺的 id 或标签）。
fn alternatives(j: &Value, key: &str) -> usize {
    key.split('|').filter(|s| !s.is_empty()).map(|s| match s.strip_prefix('#') {
        Some(t) => find_tag(j, t).and_then(Value::as_array).map_or(0, Vec::len),
        None => 1,
    }).sum()
}

fn ingredient(j: &Value, v: &Value) -> Result<String, Fail> {
    let one = |s: &str| -> Result<String, Fail> {
        match s.strip_prefix('#') {
            Some(t) if find_tag(j, short(t)).is_some() => {
                if !find_tag(j, short(t)).and_then(Value::as_array).is_some_and(|items|
                    items.iter().any(|id| id.as_str().and_then(|s| reg().item(s)).is_some())) {
                    return Err(format!("标签 {s} 没有可用的物品").into());
                }
                Ok(format!("#{}", short(t)))
            }
            Some(_) => Err(format!("标签 {s} 不存在").into()),
            None if reg().item(s).is_some() => Ok(s.to_string()),
            None => Err(missing_item(s, "物品")),
        }
    };
    let choices = match v {
        Value::String(_) => std::slice::from_ref(v),
        Value::Array(l) if !l.is_empty() => l.as_slice(),
        v => return Err(format!("材料写法 {v} 不认识").into()),
    };
    let mut seen = std::collections::HashSet::new();
    let mut key = Vec::new();
    let mut count = 0;
    for x in choices {
        let s = x.as_str().ok_or_else(|| Fail::from(format!("材料写法 {x} 不认识")))?;
        if seen.insert(s) {
            let part = one(s)?;
            count += alternatives(j, &part);
            if count > super::sync::MAX_ROWS {
                return Err("材料展开后超过同步上限".into());
            }
            key.push(part);
        }
    }
    Ok(key.join("|"))
}

/// 产出（`ItemStackTemplate`）：`{id, count}`，count 是 1..=99（缺省 1）；带 `components` 的不支持。
fn result(v: &Value) -> Result<(String, u64), Fail> {
    let id = v["id"].as_str().ok_or("产出没有 id")?;
    if reg().item(id).is_none() {
        return Err(missing_item(id, "产出的物品"));
    }
    if v.get("components").is_some_and(|c| c.as_object().is_none_or(|m| !m.is_empty())) {
        return Err("产出带 components".into());
    }
    // ExtraCodecs.intRange(1, 99).optionalFieldOf("count", 1)：写了就要是 1..=99 的整数
    let count = match v.get("count") {
        None => 1,
        Some(c) => c.as_u64().filter(|n| (1..=99).contains(n)).ok_or_else(|| format!("产出的 count {c} 不在 1..=99"))?,
    };
    Ok((id.to_string(), count))
}

/// 注册到 `minecraft` 的模组物品的合成，从官方 jar 读和物品同名的那一条（vanilla-extra-mobs design.md D14），
/// 加上模组指定的目录 `dirs` 里的全部（vanilla-extra-brewing design.md D1）。
fn official(dirs: &[String]) -> Vec<(String, String, Vec<u8>)> {
    let r = reg();
    let mut names: Vec<String> = r.items[r.vanilla_items..].iter().filter(|i| i.ident.namespace() == "minecraft").map(|i| i.ident.path().to_string()).collect();
    for d in dirs {
        const ROOT: &str = "data/minecraft/recipe/";
        let Some(files) = modjar::list_official(&format!("{ROOT}{d}/")) else {
            warn(format!("读不到官方 jar，配方目录 {d} 是空的"));
            continue;
        };
        names.extend(files.iter().filter_map(|f| Some(f.strip_prefix(ROOT)?.strip_suffix(".json")?.to_string())));
    }
    if names.is_empty() {
        return Vec::new();
    }
    let files: Vec<String> = names.iter().map(|n| format!("data/minecraft/recipe/{n}.json")).collect();
    let Some(found) = modjar::read_official(&files) else {
        warn(format!("读不到官方 jar，{} 条原版配方加载不了", names.len()));
        return Vec::new();
    };
    names.iter().zip(found).filter_map(|(n, b)| Some((format!("minecraft:{n}"), "官方 jar".to_string(), b?))).collect()
}

fn recipes(j: &mut Value, files: impl IntoIterator<Item = (String, String, Vec<u8>)>, types: &DataTypes, extra: &mut Extra) -> std::collections::HashSet<String> {
    let mut valid = std::collections::HashSet::new();
    // 同步的 JSON 每个物品编号至少占一个数字和一个分隔符。在建表之前限制全部展开量。
    let mut left = super::sync::MAX_BYTES / 2;
    let mut charge = |count| -> Result<(), Fail> {
        left = left.checked_sub(count).ok_or("累计材料展开量超过同步上限")?;
        Ok(())
    };
    for (name, jar, bytes) in files {
        let Some(v) = parse(&bytes, &format!("配方 {name}"), &jar) else { continue };
        let ty = v["type"].as_str().unwrap_or("");
        if let Err(e) = no_conditions(&v) {
            warn(format!("配方 {name}（{ty}，{jar}）用了不支持的 {e}，跳过"));
            continue;
        }
        let page = v["category"].as_str().unwrap_or("misc").to_string();
        let group = v["group"].as_str().unwrap_or("").to_string();
        if page.len() > 256 || group.len() > 32767 {
            warn(format!("配方 {name}（{jar}）的分类或分组太长，跳过"));
            continue;
        }
        let made = match ty {
            "minecraft:crafting_shaped" => shaped(j, &v).map(|(w, key, out, n)| ("shaped", json!([w, key, out, n, page, group]))),
            "minecraft:crafting_shapeless" => shapeless(j, &v).map(|(key, out, n)| ("loose", json!([key, out, n, page, group]))),
            "minecraft:crafting_transmute" => transmute(j, &v).map(|(from, with, out)| ("transmute", json!([from, with, out, page, group]))),
            "minecraft:crafting_imbue" => imbue(j, &v).map(|(source, material, out, n)| ("imbue", json!([source, material, out, n, page, group]))),
            _ => {
                // 没有这种炉子的方块（高炉、烟熏炉装了 vanilla_extra 才有）：照旧跳过、写警告
                let station = match ty {
                    "minecraft:smelting" => Some("furnace"),
                    "minecraft:blasting" => Some("blast_furnace"),
                    "minecraft:smoking" => Some("smoker"),
                    "minecraft:campfire_cooking" => Some("campfire"),
                    _ => None,
                }
                .filter(|s| reg().find(s).is_some());
                let cook = |station: &'static str| cooking(j, &v).map(|(from, out, time)| (station, from, out, time, page.clone(), group.clone()));
                let done = match ty {
                    _ if let Some(s) = station => cook(s).and_then(|c| {
                        charge(c.1.len())?;
                        extra.cook.push(c);
                        Ok(())
                    }),
                    "minecraft:stonecutting" => ingredient_ids(j, &v["ingredient"]).and_then(|i| {
                        let out = result_stack(&v["result"])?;
                        charge(i.len())?;
                        extra.cut.push((i, out));
                        Ok(())
                    }),
                    _ => match types.serializers.iter().find(|s| s.0.as_str() == ty) {
                        Some((_, parse)) => {
                            let cx = RecipeCx::new(j);
                            parse(&name, &v, &cx, &mut extra.custom).map_err(|e| if cx.take_cut() { Fail::Cut } else { Fail::Bad(e) })
                        }
                        None => {
                            warn(format!("配方 {name} 的类型 {ty} 还不支持，跳过（{jar}）"));
                            continue;
                        }
                    },
                };
                match done {
                    Ok(()) if station.is_some() || ty == "minecraft:stonecutting" => { valid.insert(name); }
                    Ok(()) => {}
                    Err(Fail::Bad(e)) => warn(format!("配方 {name}（{ty}，{jar}）不加载：{e}")),
                    Err(Fail::Cut) => {}
                }
                continue;
            }
        };
        match made {
            Ok((list, r)) => {
                let size = |v: &Value| alternatives(j, v.as_str().unwrap_or(""));
                let count = match list {
                    "shaped" => r[1].as_array().into_iter().flatten().map(size).sum(),
                    "loose" => r[0].as_array().into_iter().flatten().map(size).sum(),
                    "imbue" => size(&r[0]) + 8 * size(&r[1]),
                    _ => size(&r[0]) + size(&r[1]),
                };
                if charge(count).is_err() {
                    warn(format!("配方 {name}（{ty}，{jar}）不加载：累计材料展开量超过同步上限"));
                    continue;
                }
                valid.insert(name);
                // 材料（shaped 的第 2 项、loose 的第 1 项，是列表；transmute、imbue 的前两项，是字符串）用到的没写回的原版标签挪进规则表（design.md D9）
                let used: Vec<String> = r.as_array().into_iter().flatten().flat_map(|v| v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice)).filter_map(Value::as_str).flat_map(|k| k.split('|')).filter_map(|t| t.strip_prefix('#')).map(str::to_string).collect();
                for t in used {
                    if let Some(v) = j[SPARE].as_object_mut().and_then(|m| m.remove(&t)) {
                        j["tags"].as_object_mut().expect("规则表没有 tags").insert(t, v);
                    }
                }
                // rules.json 里没有的一类（imbue）从空表开始
                if j[list].is_null() {
                    j[list] = json!([]);
                }
                j[list].as_array_mut().expect("规则表没有配方表").push(r)
            }
            Err(Fail::Cut) => {}
            Err(Fail::Bad(e)) => warn(format!("配方 {name}（{ty}，{jar}）不加载：{e}")),
        }
    }
    valid
}

/// 只在世界带来新配方或物品标签时构建。模组包已经在启用名单里，不能再叠一次。
pub(crate) fn world_table(packs: &[modjar::pack::Pack], vanilla_at: Option<usize>) -> Option<std::sync::Arc<super::Rules>> {
    if vanilla_at == Some(0) && !packs.iter().any(|p| !p.is_mod() && (p.data("recipe", ".json").next().is_some() || p.data("tags/item", ".json").next().is_some())
        || ["context_int_provider", "context_float_provider"].into_iter().any(|dir| p.data(dir, ".json").any(|(id, _)| id.starts_with("minecraft:cooking/")))) {
        return None;
    }
    let types = crate::hooks::installed_data();
    let mut j = super::base();
    let mut tags = Vec::new();
    let mut vanilla_tags = vanilla_at.map(|_| 0);
    let mut sources = HashMap::new();
    for (index, p) in packs.iter().enumerate() {
        for (id, file) in p.data("tags/item", ".json") {
            if let Some((ns, path)) = id.split_once(':')
                && let Some(bytes) = p.read(&file)
            {
                tags.push(modjar::DataFile { namespace: ns.into(), path: path.into(), jar: p.name.clone(), bytes });
            }
        }
        if vanilla_at.is_some_and(|at| index < at) {
            vanilla_tags = Some(tags.len());
        }
        for (id, file) in p.data("recipe", ".json") {
            sources.insert(id, (index, file));
        }
    }
    let split_cooking = !tags.is_empty();
    item_tags(&mut j, tags, vanilla_tags);
    let mut extra = Extra::default();
    extra.split_cooking = split_cooking;
    let mut overridden = |id: &str| {
        let Some(at) = vanilla_at else { return true };
        if sources.get(id).is_some_and(|(i, _)| *i < at) {
            sources.remove(id);
        }
        sources.contains_key(id)
    };
    split_sources(&mut j, &mut extra, &mut overridden)?;
    // 官方 jar 的补项也来自原版包，先按同一顺序挑选，再遍历剩下的数据包文件。
    let official: Vec<_> = official(&types.official_recipes).into_iter().filter(|(id, _, _)| !overridden(id)).collect();
    // 按包和文件名排好，同样的输入总能得到相同的配方书序号。
    let mut ordered: Vec<_> = sources.iter().collect();
    ordered.sort_unstable_by_key(|(_, source)| *source);
    let files = ordered.into_iter().filter_map(|(id, (index, file))| {
        let p = &packs[*index];
        let bytes = p.read(file).or_else(|| {
            warn(format!("配方 {id} 读不出来（{}）", p.name));
            None
        })?;
        Some((id.clone(), p.name.clone(), bytes))
    });
    extra.loaded = recipes(&mut j, official.into_iter().chain(files), &types, &mut extra);
    let mut rules = super::from_json(j);
    extra.add(&mut rules);
    Some(std::sync::Arc::new(rules))
}

/// 导出表后接 mob_rules.json 的原版补项。老模组自己起的名字不拿原版物品名猜。
fn split_sources(j: &mut Value, extra: &mut Extra, mut overridden: impl FnMut(&str) -> bool) -> Option<()> {
    let mut names: HashMap<String, Vec<String>> = serde_json::from_str(include_str!("../../data/recipe_ids.json"))
        .map_err(|e| warn(format!("内置配方名表损坏：{e}"))).ok()?;
    let base: Value = serde_json::from_str(include_str!("../../data/rules.json")).ok()?;
    for kind in ["shaped", "loose", "transmute", "smelt", "campfire", "cut"] {
        if names.get(kind).map(Vec::len) != base[kind].as_array().map(Vec::len) {
            warn(format!("内置配方名表 {kind} 与配方条数不符"));
            return None;
        }
    }
    names.entry("shaped".into()).or_default().extend(["compass", "clock", "map", "item_frame", "armor_stand", "lead", "saddle", "carrot_on_a_stick"].map(str::to_owned));
    names.entry("loose".into()).or_default().extend(["firework_rocket_simple", "glow_item_frame"].map(str::to_owned));
    for (kind, names) in names {
        if let Some(rows) = j[&kind].as_array_mut() {
            let mut names = names.into_iter();
            rows.retain(|_| {
                let remove = names.next().is_some_and(|path| overridden(&format!("minecraft:{path}")));
                extra.split_cooking |= remove && matches!(kind.as_str(), "smelt" | "campfire");
                !remove
            });
        }
    }
    let sources: Value = serde_json::from_str(include_str!("../../data/cooking_sources.json"))
        .map_err(|e| warn(format!("炉子配方名表损坏：{e}"))).ok()?;
    let fast = sources["fast"].as_object().or_else(|| { warn("没有快速烧炼配方"); None })?;
    let replaced: std::collections::HashSet<_> = fast.keys().filter(|path| overridden(&format!("minecraft:{path}"))).collect();
    extra.split_cooking |= !replaced.is_empty();
    if !extra.split_cooking {
        return Some(());
    }
    for (name, row) in fast {
        if replaced.contains(name) {
            continue;
        }
        let station = match row[0].as_str() {
            Some("smoker") => "smoker",
            Some("blast_furnace") => "blast_furnace",
            _ => { warn(format!("快速烧炼配方 {name} 炉种无效")); return None }
        };
        let Some(out) = row[2].as_str().and_then(|id| Stack::named(id, 1)) else { continue };
        let from = ids(j, row[1].as_str().unwrap_or_default());
        if !from.is_empty() {
            extra.fast_base.extend(from.iter().map(|&id| (station, id)));
            let Some(time) = row[3].as_i64().and_then(|n| i32::try_from(n).ok()).filter(|&n| n >= 2) else {
                warn(format!("快速烧炼配方 {name} 时间无效"));
                return None;
            };
            let time = time / 2;
            extra.cook.push((station, from, out, time, row[4].as_str().unwrap_or("misc").into(), row[5].as_str().unwrap_or_default().into()));
        }
    }
    Some(())
}

/// `ShapedRecipePattern`：各行一样宽，图案里的字符都在 `key` 里（空格是空格子）。
fn shaped(j: &Value, v: &Value) -> Result<(usize, Vec<String>, String, u64), Fail> {
    let rows: Vec<&str> = v["pattern"].as_array().ok_or("没有 pattern")?.iter().map(|r| r.as_str().ok_or("pattern 的一行不是字符串")).collect::<Result<_, _>>()?;
    let w = rows.first().map_or(0, |r| r.chars().count());
    if rows.is_empty() || w == 0 || rows.len() > 3 || w > 3 || rows.iter().any(|r| r.chars().count() != w) {
        return Err(format!("pattern {rows:?} 不合 3×3 以内、各行一样宽").into());
    }
    let key = v["key"].as_object().ok_or("没有 key")?;
    if rows.iter().all(|row| row.chars().all(|c| c == ' ')) {
        return Err("配方图案全是空格".into());
    }
    let mut cells = Vec::new();
    for c in rows.iter().flat_map(|r| r.chars()) {
        cells.push(match c {
            ' ' => String::new(),
            c => ingredient(j, key.get(&c.to_string()).ok_or_else(|| format!("pattern 里的 {c} 不在 key 里"))?)?,
        });
    }
    let (out, n) = result(&v["result"])?;
    Ok((w, cells, out, n))
}

/// `TransmuteRecipe`：一件 `input` 加一件 `material` 换成 `result`，附带的数据跟着走。几件材料、产出几个的写法还不支持。
fn transmute(j: &Value, v: &Value) -> Result<(String, String, String), Fail> {
    let one = v.get("material_count").is_none_or(|c| c.as_u64() == Some(1) || c["min"].as_u64() == Some(1) && c["max"].as_u64() == Some(1));
    if !one || v["add_material_count_to_result"].as_bool() == Some(true) {
        return Err("material_count 不是 1 的写法还不支持".into());
    }
    let (from, with) = (ingredient(j, &v["input"])?, ingredient(j, &v["material"])?);
    match result(&v["result"])? {
        (out, 1) => Ok((from, with, out)),
        (_, n) => Err(format!("产出 {n} 个的写法还不支持").into()),
    }
}

/// `ImbueRecipe`：中间一瓶药水，周围八格材料。
fn imbue(j: &Value, v: &Value) -> Result<(String, String, String, u64), Fail> {
    let (source, material) = (ingredient(j, &v["source"])?, ingredient(j, &v["material"])?);
    let (out, n) = result(&v["result"])?;
    Ok((source, material, out, n))
}

fn shapeless(j: &Value, v: &Value) -> Result<(Vec<String>, String, u64), Fail> {
    let l = v["ingredients"].as_array().ok_or("没有 ingredients")?;
    if l.is_empty() || l.len() > 9 {
        return Err(format!("材料 {} 个，要 1～9 个", l.len()).into());
    }
    let key = l.iter().map(|x| ingredient(j, x)).collect::<Result<Vec<_>, _>>()?;
    let (out, n) = result(&v["result"])?;
    Ok((key, out, n))
}

/// 带 `neoforge:conditions`（按条件加载）的文件不支持；空列表等于没写。
pub(crate) fn no_conditions(v: &Value) -> Result<(), String> {
    match v.get("neoforge:conditions") {
        Some(c) if c.as_array().is_none_or(|l| !l.is_empty()) => Err("neoforge:conditions".into()),
        _ => Ok(()),
    }
}

/// 内部写法的材料（[`ingredient`] 的结果）展开成物品。
fn ids(j: &Value, s: &str) -> Ids {
    let r = reg();
    s.split('|')
        .flat_map(|s| match s.strip_prefix('#') {
            Some(t) => find_tag(j, t).and_then(Value::as_array).into_iter().flatten().filter_map(|x| r.item(x.as_str()?)).collect::<Vec<_>>(),
            None => r.item(s).into_iter().collect(),
        })
        .collect()
}

/// 材料（26.3 `Ingredient`）→ 认得的物品。
pub(crate) fn ingredient_ids(j: &Value, v: &Value) -> Result<Ids, Fail> {
    ingredient(j, v).map(|s| ids(j, &s))
}

/// 产出（`ItemStackTemplate`）。
pub(crate) fn result_stack(v: &Value) -> Result<Stack, Fail> {
    let (id, n) = result(v)?;
    let id = reg().item(&id).ok_or_else(|| missing_item(&id, "产出的物品"))?;
    Ok(Stack::new(id, n as u8))
}

/// `HolderSet` 写法的物品：id、`#标签` 或 id 的列表。认不得的 id 略过，标签不存在是错误。
pub(crate) fn item_ids(j: &Value, v: &Value) -> Result<Vec<BlockId>, String> {
    let r = reg();
    let one = |s: &str| -> Result<Vec<BlockId>, String> {
        Ok(match s.strip_prefix('#') {
            Some(t) => find_tag(j, short(t)).and_then(Value::as_array).ok_or_else(|| format!("（物品标签 {s} 不存在）"))?.iter().filter_map(|x| r.item(x.as_str()?)).collect(),
            None => r.item(s).into_iter().collect(),
        })
    };
    match v {
        Value::String(s) => one(s),
        Value::Array(l) => Ok(l.iter().map(|x| x.as_str().ok_or("（items 写法）").map_err(String::from).and_then(one)).collect::<Result<Vec<_>, _>>()?.concat()),
        _ => Err("（items 写法）".into()),
    }
}

/// 烧炼配方（`AbstractCookingRecipe.cookingMapCodec`）；`cookingtime` 必须有。`experience` 不用（引擎没有经验）。
fn cooking(j: &Value, v: &Value) -> Result<(Ids, Stack, i32), Fail> {
    let time = v["cookingtime"].as_f64().ok_or("没有 cookingtime")?;
    Ok((ingredient_ids(j, &v["ingredient"])?, result_stack(&v["result"])?, time.clamp(1.0, i32::MAX as f64) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_tag_choices_are_bounded() {
        let j = json!({"tags":{"many":["minecraft:stone","minecraft:gravel"]}});
        let choices = json!(vec!["#many"; 4096]);
        assert_eq!(ingredient_ids(&j, &choices).ok().unwrap().len(), 2);
    }

    #[test]
    fn exported_names_follow_the_recipe_rows() {
        let rows: Value = serde_json::from_str(include_str!("../../data/rules.json")).unwrap();
        let ids: HashMap<String, Vec<String>> = serde_json::from_str(include_str!("../../data/recipe_ids.json")).unwrap();
        let mut seen = std::collections::HashSet::new();
        for kind in ["shaped", "loose", "transmute", "smelt", "campfire", "cut"] {
            assert_eq!(ids[kind].len(), rows[kind].as_array().unwrap().len(), "{kind}");
            for name in &ids[kind] {
                assert!(seen.insert(name), "重复的配方名 {name}");
            }
        }
        let stick = ids["shaped"].iter().position(|n| n == "stick").unwrap();
        assert_eq!(rows["shaped"][stick][2], "stick");
    }

    #[test]
    fn empty_pattern_is_not_a_free_recipe() {
        let recipe = json!({"pattern":["  "],"key":{},"result":{"id":"minecraft:stone"}});
        assert!(shaped(&Value::Null, &recipe).is_err());
        let tags = json!({"tags":{"empty":[]}});
        assert!(ingredient_ids(&tags, &json!("#minecraft:empty")).is_err());
    }

    /// 26.3 `ItemStackTemplate.CODEC`：count 缺省 1，写了要在 1..=99。
    #[test]
    fn result_count_range() {
        let ok = |v: Value| result(&v).ok().map(|(_, n)| n);
        assert_eq!(ok(json!({"id": "minecraft:stick"})), Some(1));
        assert_eq!(ok(json!({"id": "minecraft:stick", "count": 99})), Some(99));
        for bad in [json!(0), json!(100), json!(256), json!(-1), json!(1.5), json!("4")] {
            assert_eq!(ok(json!({"id": "minecraft:stick", "count": bad})), None, "count {bad} 应不认");
        }
    }
}
