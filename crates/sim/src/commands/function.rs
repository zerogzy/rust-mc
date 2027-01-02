//! 函数文件：函数库、标签、宏、排期，照抄原版 26.3 `commands/functions/{CommandFunction,MacroFunction,StringTemplate}`、
//! `server/{ServerFunctionLibrary,ServerFunctionManager}`（design.md D3、D5、D6）。

use super::args::{KindSet, Members};
use super::dialog::Dialogs;
use super::entity::EType;
use super::ids::{Registry, vanilla};
use super::advancement;
use super::loot::{Kind, Loot};
use super::nbt::{Compound, Tag};
use super::numbers::Numbers;
use super::tree::Parsed;
use super::{Commands, err, tree};
use crate::enchantment::Enchantments;
use crate::hooks::command::{CommandError, PermissionLevel, Text};
use modjar::pack::Pack;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use world::blocks::reg;
use world::log::warn;
use world::tag::Entry;

/// 函数里一行最长（`CommandFunction.checkCommandLineLength`）。
const MAX_LINE: usize = 2_000_000;
/// 宏函数记住几组参数（`MacroFunction.MAX_CACHE_ENTRIES`）。
const CACHE: usize = 8;

type Lines = Arc<Vec<Arc<Parsed>>>;

/// 一个函数（`CommandFunction`）。
pub(crate) struct Function {
    pub id: String,
    body: Body,
}

enum Body {
    Plain(Lines),
    Macro { lines: Vec<Line>, params: Vec<String>, cache: Mutex<VecDeque<(Vec<String>, Lines)>> },
}

enum Line {
    Plain(Arc<Parsed>),
    Macro(Template),
}

/// `StringTemplate`：字和参数交替，参数是第几个。
struct Template {
    parts: Vec<(String, Option<usize>)>,
}

impl Function {
    pub fn is_macro(&self) -> bool {
        matches!(self.body, Body::Macro { .. })
    }

    /// 代入参数（`CommandFunction.instantiate`）。
    pub fn instantiate(&self, given: Option<&Compound>, c: &Commands) -> Result<Lines, Text> {
        let (lines, params, cache) = match &self.body {
            Body::Plain(l) => return Ok(l.clone()),
            Body::Macro { lines, params, cache } => (lines, params, cache),
        };
        let Some(given) = given else { return Err(Text::translatable("commands.function.error.missing_arguments", &[&self.id])) };
        let mut values = Vec::with_capacity(params.len());
        for p in params {
            let v = given.get(p).ok_or_else(|| Text::translatable("commands.function.error.missing_argument", &[&self.id, p]))?;
            values.push(stringify(v));
        }
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache.iter().position(|e| e.0 == values)
            && let Some(hit) = cache.remove(i)
        {
            let lines = hit.1.clone();
            cache.push_back(hit);
            return Ok(lines);
        }
        let mut out = Vec::with_capacity(lines.len());
        for l in lines {
            out.push(match l {
                Line::Plain(p) => p.clone(),
                Line::Macro(t) => {
                    let line: String = t.parts.iter().flat_map(|(s, i)| [s.as_str(), i.map_or("", |i| values[i].as_str())]).collect();
                    let bad = |why: String| Text::translatable("commands.function.error.parse", &[&self.id, &line, &why]);
                    if line.chars().count() > MAX_LINE {
                        return Err(bad("Command too long".into()));
                    }
                    Arc::new(c.lib.parse(&line, c.lib.setup.function_level).map_err(|e| bad(plain(&e)))?)
                }
            });
        }
        let lines = Arc::new(out);
        if cache.len() >= CACHE {
            cache.pop_front();
        }
        cache.push_back((values, lines.clone()));
        Ok(lines)
    }
}

/// 日志里写的错误：语言键、参数和位置。
fn plain(e: &CommandError) -> String {
    let at = e.at.as_ref().map_or(String::new(), |a| {
        let near: String = a.0.chars().take(a.1).collect::<Vec<_>>().into_iter().rev().take(10).collect::<Vec<_>>().into_iter().rev().collect();
        format!("（第 {} 个字，“{near}”之后）", a.1)
    });
    let text = e.message.render(&|k, a| if a.is_empty() { k.to_string() } else { format!("{k}({})", a.join(", ")) });
    format!("{text}{at}")
}

/// `MacroFunction.stringify`：小数是 `DecimalFormat("#")` 最多 15 位小数。
fn stringify(t: &Tag) -> String {
    let decimal = |v: f64| {
        if !v.is_finite() {
            return if v.is_nan() { "NaN".into() } else if v > 0.0 { "∞".into() } else { "-∞".into() };
        }
        let s = format!("{v:.15}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        // DecimalFormat("#") 不写整数部分的 0
        let s = match (s.strip_prefix("0."), s.strip_prefix("-0.")) {
            (Some(f), _) => format!(".{f}"),
            (_, Some(f)) => format!("-.{f}"),
            _ => s.to_string(),
        };
        if s.is_empty() { "0".into() } else { s }
    };
    match t {
        Tag::Float(v) => decimal(*v as f64),
        Tag::Double(v) => decimal(*v),
        Tag::Byte(v) => v.to_string(),
        Tag::Short(v) => v.to_string(),
        Tag::Int(v) => v.to_string(),
        Tag::Long(v) => v.to_string(),
        Tag::String(s) => s.clone(),
        t => t.to_string(),
    }
}

impl Template {
    /// `StringTemplate.fromString`；`params` 里没有的名字加进去。
    fn read(line: &str, params: &mut Vec<String>) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut rest = line;
        let mut from = 0;
        while let Some(i) = rest[from..].find('$').map(|i| i + from) {
            if !rest[i + 1..].starts_with('(') {
                from = i + 1;
                continue;
            }
            let end = rest[i..].find(')').ok_or("宏的变量没有写完")? + i;
            let name = &rest[i + 2..end];
            if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(format!("宏的变量名“{name}”不合法"));
            }
            let n = params.iter().position(|p| p == name).unwrap_or_else(|| {
                params.push(name.to_string());
                params.len() - 1
            });
            parts.push((rest[..i].to_string(), Some(n)));
            (rest, from) = (&rest[end + 1..], 0);
        }
        if parts.is_empty() {
            return Err("宏的行里没有变量".into());
        }
        parts.push((rest.to_string(), None));
        Ok(Self { parts })
    }
}

/// `CommandFunction.fromLines`；返回函数和用到的缺的东西。
fn read_function(id: &str, text: &str, lib: &Library) -> Result<(Function, Vec<String>), String> {
    let lines: Vec<&str> = text.lines().collect();
    let (mut out, mut params, mut missing) = (Vec::new(), Vec::new(), Vec::new());
    let mut i = 0;
    while i < lines.len() {
        let number = i + 1;
        let mut line = lines[i].trim().to_string();
        while line.ends_with('\\') {
            i += 1;
            let next = lines.get(i).ok_or_else(|| format!("第 {number} 行：文件末尾的行不能以 \\ 结束"))?;
            line.pop();
            line.push_str(next.trim());
        }
        i += 1;
        if line.chars().count() > MAX_LINE {
            return Err(format!("第 {number} 行太长"));
        }
        match line.chars().next() {
            None | Some('#') => {}
            Some('/') => return Err(format!("第 {number} 行“{line}”：命令前面不要写斜杠，注释用 #")),
            Some('$') => {
                let t = Template::read(&line[1..], &mut params).map_err(|e| format!("第 {number} 行：{e}"))?;
                missing.extend(lib.guess_missing(&t));
                out.push(Line::Macro(t));
            }
            Some(_) => {
                let p = lib.parse(&line, lib.setup.function_level).map_err(|e| format!("第 {number} 行“{line}”：{}", plain(&e)))?;
                missing.extend_from_slice(p.missing());
                out.push(Line::Plain(Arc::new(p)));
            }
        }
    }
    let mut seen = HashSet::new();
    missing.retain(|m| seen.insert(m.clone()));
    let plain: Option<Vec<Arc<Parsed>>> = out.iter().map(|l| if let Line::Plain(p) = l { Some(p.clone()) } else { None }).collect();
    let body = match plain {
        Some(l) => Body::Plain(Arc::new(l)),
        None => Body::Macro { lines: out, params, cache: Mutex::default() },
    };
    Ok((Function { id: id.to_string(), body }, missing))
}

// ---------------- 标签 ----------------

/// 数据包里的方块、物品、实体标签，和模组注册的粒子：解析参数时要用。
#[derive(Clone, Default)]
pub(crate) struct TagBook {
    block: HashMap<String, Arc<HashSet<String>>>,
    item: HashMap<String, Arc<HashSet<String>>>,
    kind: HashMap<String, Arc<HashSet<String>>>,
    pub particles: HashSet<String>,
    /// 数值提供器，和它们引用的谓词。
    pub numbers: Numbers,
    /// 战利品表、谓词、修饰器、附魔、配方。
    pub loot: Arc<Loot>,
    pub dialogs: Arc<Dialogs>,
    /// 登记了的附魔。
    pub enchantments: Arc<Enchantments>,
}

/// 原版有的方块标签名。
fn vanilla_block_tags() -> &'static HashSet<String> {
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| world::tag::vanilla()["block"].as_object().into_iter().flat_map(|m| m.keys()).map(|k| format!("minecraft:{k}")).collect())
}

/// 原版的物品标签（完整名字）→ 引擎有的成员（完整 id），引用别的标签的已经展开。
fn vanilla_item_tags() -> &'static HashMap<String, Arc<HashSet<String>>> {
    static TAGS: OnceLock<HashMap<String, Arc<HashSet<String>>>> = OnceLock::new();
    TAGS.get_or_init(|| {
        let v = world::tag::vanilla();
        let files = v["item"].as_object().expect("vanilla_tags.json 没有 item");
        let builders = files.iter().map(|(k, t)| {
            let f = world::tag::parse(t).unwrap_or_else(|e| panic!("vanilla_tags.json 的物品标签 {k} 坏了：{e}"));
            (format!("minecraft:{k}"), world::tag::vanilla_optional(f.values))
        });
        let r = reg();
        let built = world::tag::build(&builders.collect(), |id| r.item(id), "原版物品标签");
        let names = |l: Vec<_>| l.into_iter().filter_map(|i| r.item_ident(i)).map(|i| i.as_str().to_string()).collect();
        built.into_iter().map(|(k, l)| (k, Arc::new(names(l.unwrap_or_default())))).collect()
    })
}

/// 原版自带的实体类型标签：标签 → 成员，都不带 `minecraft:`，引用别的标签的已经展开。
fn vanilla_entity_tags() -> &'static HashMap<&'static str, Vec<&'static str>> {
    static TAGS: OnceLock<HashMap<&'static str, Vec<&'static str>>> = OnceLock::new();
    TAGS.get_or_init(|| {
        let lines = include_str!("../../data/vanilla_entity_tags.txt").lines();
        lines.map(|l| l.split_once(' ').unwrap_or((l, ""))).map(|(tag, rest)| (tag, rest.split_whitespace().collect())).collect()
    })
}

/// 这种生物在不在原版自带的实体标签 `minecraft:<tag>` 里（数据包改过的不看）。
pub(crate) fn kind_in_vanilla_tag(kind: crate::mob::Kind, tag: &str) -> bool {
    let id = super::entity::kind_id(kind);
    id.strip_prefix("minecraft:").is_some_and(|n| vanilla_entity_tags().get(tag).is_some_and(|l| l.contains(&n)))
}

/// 这个世界的实体标签：数据包里的，和原版自带的。
#[derive(Clone, Default)]
pub struct EntityTags(pub(super) Arc<TagBook>);

impl EntityTags {
    /// `kind`（完整 id）在不在标签 `tag`（完整 id，不带 #）里。
    pub fn has(&self, tag: &str, kind: &str) -> bool {
        self.0.kind_ids(tag).is_some_and(|l| l.iter().any(|k| k == kind))
    }
}

impl TagBook {
    /// 认得的附魔（全名）：原版的，和这个世界的数据包、模组里的。只认名字，不管登没登记。
    pub fn knows_enchantment(&self, id: &str) -> bool {
        crate::components::is_vanilla_enchantment(id) || self.loot.has(super::loot::Kind::Enchantment, id)
    }

    /// 同 `components::check`，附魔照这个世界的。
    pub fn check(&self, key: &str, v: Tag) -> Result<Tag, String> {
        crate::components::check_with(key, v, &|id| self.knows_enchantment(id))
    }

    pub fn block(&self, id: &str) -> Option<Members> {
        if let Some(s) = self.block.get(id) {
            return Some(Members::Pack(s.clone()));
        }
        (vanilla_block_tags().contains(id) || reg().has_tag(id)).then(|| Members::Engine(id.to_string()))
    }

    pub fn item(&self, id: &str) -> Option<Members> {
        if let Some(s) = self.item.get(id) {
            return Some(Members::Pack(s.clone()));
        }
        if !crate::rules::rules().tag(id.strip_prefix("minecraft:").unwrap_or(id)).is_empty() {
            return Some(Members::Engine(id.to_string()));
        }
        // 规则表里只有引擎用到的标签，原版的别的标签看原版标签表
        vanilla_item_tags().get(id).cloned().map(Members::Pack)
    }

    /// 实体标签：数据包里的，或者原版自带的（`data/vanilla_entity_tags.txt`，由 `tools/命令导出/entity_tags.py` 导出）。
    /// 成员里引擎没有的种类不算。
    pub fn kinds(&self, id: &str) -> Option<KindSet> {
        Some(KindSet(self.kind_ids(id)?.iter().filter_map(|id| EType::parse(id).ok().flatten()).collect()))
    }

    /// 实体标签里的完整 id，引擎没有的也在。
    pub fn kind_ids(&self, id: &str) -> Option<Vec<String>> {
        if let Some(s) = self.kind.get(id) {
            return Some(s.iter().cloned().collect());
        }
        let members = vanilla_entity_tags().get(id.strip_prefix("minecraft:")?)?;
        Some(members.iter().map(|m| format!("minecraft:{m}")).collect())
    }

    pub fn has_particle(&self, id: &str) -> bool {
        self.particles.contains(id)
    }

    fn load(jar: Option<&Path>, packs: &[Pack], vanilla_at: Option<usize>, particles: HashSet<String>, before: Option<&Self>) -> Self {
        let block = |id: &str| reg().find(id).is_some() || vanilla(Registry::Block, id);
        let item = |id: &str| reg().item(id).is_some() || vanilla(Registry::Item, id);
        Self {
            block: contents(packs, "block", block),
            item: contents(packs, "item", item),
            kind: contents(packs, "entity_type", |id| EType::parse(id).is_ok()),
            particles,
            numbers: Numbers::load(jar, packs, vanilla_at),
            loot: Arc::default(),
            dialogs: Arc::new(Dialogs::load(jar, packs, before.map(|b| &*b.dialogs), |all| listed(packs, "dialog", |id| all.contains_key(id)))),
            enchantments: Arc::default(),
        }
    }
}

/// 数据包的 `tags/<kind>`，成员按写的次序。
fn listed(packs: &[Pack], kind: &str, known: impl Fn(&str) -> bool) -> HashMap<String, Vec<String>> {
    let mut all = HashMap::new();
    tag_files(packs, kind, &mut all);
    members(&all, known, &format!("数据包的 {kind} 标签"))
}

/// 合并好的标签展开成 id。缺了必需条目的整个标签都没有（`TagLoader.tryBuildTag`），`what` 写在警告里。
pub(super) fn members(all: &HashMap<String, Vec<Entry>>, known: impl Fn(&str) -> bool, what: &str) -> HashMap<String, Vec<String>> {
    let names: RefCell<Vec<String>> = RefCell::default();
    let index = |id: &str| {
        let mut names = names.borrow_mut();
        names.iter().position(|n| n == id).or_else(|| {
            known(id).then(|| {
                names.push(id.to_string());
                names.len() - 1
            })
        })
    };
    let built = world::tag::build(all, index, what);
    let names = names.into_inner();
    built.into_iter().filter_map(|(n, v)| Some((n, v?.into_iter().map(|i| names[i].clone()).collect()))).collect()
}

/// 数据包写了哪些 `tags/<kind>` 标签，各有什么（原版标签的内容也算进去）。
fn contents(packs: &[Pack], kind: &str, known: impl Fn(&str) -> bool) -> HashMap<String, Arc<HashSet<String>>> {
    let mut all: HashMap<String, Vec<Entry>> = HashMap::new();
    if !packs.iter().any(|p| p.data(&format!("tags/{kind}"), ".json").next().is_some()) {
        return HashMap::new();
    }
    if let Some(m) = world::tag::vanilla()[kind].as_object() {
        for (name, json) in m {
            if let Ok(f) = world::tag::parse(json) {
                all.insert(format!("minecraft:{name}"), f.values);
            }
        }
    }
    if kind == "entity_type" {
        for (tag, ids) in vanilla_entity_tags() {
            let list = ids.iter().map(|id| Entry { id: format!("minecraft:{id}"), tag: false, required: true }).collect();
            all.insert(format!("minecraft:{tag}"), list);
        }
    }
    let own = tag_files(packs, kind, &mut all);
    let names: RefCell<Vec<String>> = RefCell::default();
    let built = world::tag::build(
        &all,
        |id| {
            known(id).then(|| {
                names.borrow_mut().push(id.to_string());
                names.borrow().len() - 1
            })
        },
        &format!("数据包的 {kind} 标签"),
    );
    let names = names.into_inner();
    own.into_iter().filter_map(|n| Some((n.clone(), Arc::new(built.get(&n)?.as_ref()?.iter().map(|i| names[*i].clone()).collect())))).collect()
}

/// 把各个包的 `tags/<kind>/**.json` 合并进 `all`，返回写了哪些标签（`TagLoader.load`）。
pub(super) fn tag_files(packs: &[Pack], kind: &str, all: &mut HashMap<String, Vec<Entry>>) -> HashSet<String> {
    let mut own = HashSet::new();
    for p in packs {
        for (id, file) in p.data(&format!("tags/{kind}"), ".json") {
            let read = p.read(&file).ok_or_else(|| "读不出来".to_string());
            let json = read.and_then(|b| serde_json::from_slice(modjar::strip_bom(&b)).map_err(|e| e.to_string()));
            // 原版先记下有这个标签，再解析格式：是 JSON 但写得不对的，标签照样有，只是里面的不要
            let file_of = json.and_then(|j: serde_json::Value| {
                own.insert(id.clone());
                Ok((all.entry(id.clone()).or_default(), world::tag::parse(&j)?))
            });
            match file_of {
                Ok((list, f)) => {
                    if f.replace {
                        list.clear();
                    }
                    list.extend(f.values);
                }
                Err(e) => warn(format!("数据包 {} 的 {file} 不是合格的标签文件：{e}，跳过", p.name)),
            }
        }
    }
    own
}

// ---------------- 函数库 ----------------

/// `ServerFunctionLibrary`
#[derive(Default)]
pub(crate) struct Library {
    functions: BTreeMap<String, Arc<Function>>,
    tags: BTreeMap<String, Vec<Arc<Function>>>,
    /// 每个函数用到了哪些引擎没有的东西。
    pub gaps: BTreeMap<String, Vec<String>>,
    /// 没载入的函数：(名字, 原因)。
    pub failed: Vec<(String, String)>,
    pub advancements: Arc<advancement::Book>,
    pub book: Arc<TagBook>,
    /// 配方整表回退时，点火仍按上次发布的提供器及其依赖求值。
    pub previous_fuels: Option<Arc<TagBook>>,
    pub setup: Setup,
}

/// 开服时定下的。
#[derive(Clone, Copy)]
pub(crate) struct Setup {
    /// 用专用服务器的命令树。
    pub dedicated: bool,
    /// 函数里的命令按几级权限解析（`function-permission-level`，默认 2）。
    pub function_level: PermissionLevel,
}

impl Default for Setup {
    fn default() -> Self {
        Self { dedicated: false, function_level: PermissionLevel::Gamemasters }
    }
}

impl Library {
    /// `jar`、`vanilla` 是官方 jar（路径、打开的）：只从里面读数值提供器和战利品表这类，标签引擎自己有。
    /// `enchants`：官方 jar 里的附魔算不算登记；`before` 是重读之前的，对话框、伤害种类、附魔的定义接着用它的，None 是刚打开世界。
    pub fn load(jar: Option<&Path>, vanilla: Option<Arc<Pack>>, packs: Vec<Pack>, vanilla_at: Option<usize>, particles: HashSet<String>, setup: Setup, enchants: bool, before: Option<&Library>) -> Self {
        let mut book = TagBook::load(jar, &packs, vanilla_at, particles, before.map(|b| &*b.book));
        let packs = Arc::new(packs);
        let mut loot = Loot::new(vanilla, packs.clone(), vanilla_at, enchants, before.map(|b| &*b.book.loot));
        loot.load_fuels(&book);
        let previous_fuels = if loot.check_recipe_sync(before.map(|b| &*b.book.loot)) {
            None
        } else {
            before.map(|b| b.previous_fuels.as_ref().unwrap_or(&b.book).clone())
        };
        book.loot = Arc::new(loot);
        book.loot.check(&book);
        let mut enchantments = book.loot.enchantments(&book);
        if !enchantments.is_empty() {
            // 附魔提供器和附魔一样是打开世界时定下的，`/reload` 不重读
            enchantments.providers = before.map_or_else(|| book.loot.enchantment_providers(), |b| b.book.enchantments.providers.clone());
        }
        book.enchantments = Arc::new(enchantments);
        let packs: &[Pack] = &packs;
        let advancements = Arc::new(advancement::Book::load(&book.loot, &book));
        let failed = book.loot.bad(Kind::Advancement).into_iter().map(|(id, why)| (format!("进度 {id}"), why)).collect();
        let mut lib = Self { book: Arc::new(book), previous_fuels, setup, advancements, failed, ..Default::default() };
        // 同名的后读的盖掉先读的
        let mut files: BTreeMap<String, (&Pack, String)> = BTreeMap::new();
        for p in packs {
            files.extend(p.data("function", ".mcfunction").map(|(id, file)| (id, (p, file))));
        }
        for (id, (pack, file)) in files {
            let text = pack.read(&file).ok_or_else(|| "读不出来".to_string());
            let made = text.and_then(|b| read_function(&id, &String::from_utf8_lossy(modjar::strip_bom(&b)), &lib));
            match made {
                Ok((f, missing)) => {
                    if !missing.is_empty() {
                        warn(format!("数据包 {} 的函数 {id} 用到了还没有的：{}", pack.name, missing.join("、")));
                        lib.gaps.insert(id.clone(), missing);
                    }
                    lib.functions.insert(id, Arc::new(f));
                }
                Err(e) => {
                    warn(format!("数据包 {} 的函数 {id} 没有载入：{e}", pack.name));
                    lib.failed.push((id, e));
                }
            }
        }
        let mut tags = HashMap::new();
        tag_files(packs, "function", &mut tags);
        let list: Vec<&Arc<Function>> = lib.functions.values().collect();
        let index: HashMap<&str, usize> = list.iter().enumerate().map(|(i, f)| (f.id.as_str(), i)).collect();
        let built = world::tag::build(&tags, |id| index.get(id).copied(), "函数标签");
        lib.tags = built.into_iter().filter_map(|(n, v)| Some((n, v?.into_iter().map(|i| list[i].clone()).collect()))).collect();
        lib
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.functions.keys()
    }

    pub fn parse(&self, line: &str, level: PermissionLevel) -> Result<Parsed, CommandError> {
        tree(self.setup.dedicated).parse(line, level, &self.book)
    }

    /// `FunctionArgument.getFunctionCollection`
    pub fn find(&self, tag: bool, id: &str) -> Result<Vec<Arc<Function>>, CommandError> {
        if tag {
            // 没有这个标签时原版得到的是空的，不报 arguments.function.tag.unknown
            return Ok(self.tagged(id));
        }
        self.functions.get(id).map(|f| vec![f.clone()]).ok_or_else(|| err("arguments.function.unknown", &[id]))
    }

    /// 函数标签里的；没有这个标签是空的（`ServerFunctionLibrary.getTag`）。
    pub fn tagged(&self, id: &str) -> Vec<Arc<Function>> {
        self.tags.get(id).cloned().unwrap_or_default()
    }

    /// 宏行要代入以后才能解析：拿几个样子的值试着代入，解析得过就按它列缺的；都不行时不列。
    fn guess_missing(&self, t: &Template) -> Vec<String> {
        for v in ["0", "a", "minecraft:stone", "{}", "~ ~ ~", "north"] {
            let line: String = t.parts.iter().flat_map(|(s, i)| [s.as_str(), if i.is_some() { v } else { "" }]).collect();
            if let Ok(p) = self.parse(&line, self.setup.function_level) {
                return p.missing;
            }
        }
        Vec::new()
    }
}
