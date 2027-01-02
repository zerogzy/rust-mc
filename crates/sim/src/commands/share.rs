//! 命令树发给客户端的样子，和客户端照它补全（openspec 变更 net-commands，design.md D4、D5）。
//! 照原版 26.3 `Commands.sendCommands`、`ClientboundCommandsPacket`、`commands/synchronization/ArgumentTypeInfos.java`。
//! 包本身在 `protocol`，这里不依赖它，由服务端和客户端各换一次。

use super::args::Ty;
use super::function::TagBook;
use super::loot;
use super::numbers;
use super::tree::{Missing, Node, To, Tree};
use crate::hooks::command::PermissionLevel;
use crate::hooks::command::reader::Reader;

/// 候选只有服务端知道（`SuggestionProviders.ASK_SERVER`）。
pub const ASK_SERVER: &str = "minecraft:ask_server";

/// 参数的类型。
#[derive(Clone, Debug, PartialEq)]
pub struct SharedArg {
    /// `command_argument_type` 里的名字。
    pub ty: String,
    /// 类型自己的参数，照各 `ArgumentTypeInfo.serializeToNetwork`。
    pub properties: Vec<u8>,
    /// 候选从哪来；None 用类型自己的。
    pub suggestions: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharedNode {
    pub name: String,
    /// None 是字面量（根也是）。
    pub arg: Option<SharedArg>,
    pub executable: bool,
    /// 要权限才能用。
    pub restricted: bool,
    /// 后面接着按哪个节点解析。
    pub redirect: Option<u32>,
    pub children: Vec<u32>,
}

/// 一棵命令树，下标都是 `nodes` 里的。
#[derive(Clone, Debug, PartialEq)]
pub struct SharedTree {
    pub nodes: Vec<SharedNode>,
    pub root: u32,
}

/// 只有一个根。
impl Default for SharedTree {
    fn default() -> Self {
        let root = SharedNode { name: String::new(), arg: None, executable: false, restricted: false, redirect: None, children: Vec::new() };
        Self { nodes: vec![root], root: 0 }
    }
}

impl SharedTree {
    /// 在 `parent` 下面加一个，返回它的下标。
    pub(crate) fn add(&mut self, parent: u32, node: SharedNode) -> u32 {
        let i = self.nodes.len() as u32;
        self.nodes.push(node);
        self.nodes[parent as usize].children.push(i);
        i
    }

    /// 根下面叫这个名字的命令。
    pub fn command(&self, name: &str) -> Option<u32> {
        let root = &self.nodes[self.root as usize];
        root.children.iter().copied().find(|i| self.nodes[*i as usize].name == name)
    }
}

impl Tree {
    /// 把 `level` 能用、`keep` 要的命令加进 `out`；`out` 里已经有的同名命令不加。
    /// 重定向到不在里面的命令时不写重定向（`Commands.fillUsableCommands`）。
    pub(super) fn share(&self, level: PermissionLevel, keep: &dyn Fn(&str) -> bool, out: &mut SharedTree) {
        let mut redirects = Vec::new();
        let root = out.root;
        for c in self.root.children.iter().filter(|c| level >= c.level && keep(c.name)) {
            if out.command(c.name).is_none() {
                share_node(c, level, root, out, &mut redirects);
            }
        }
        for (i, to) in redirects {
            out.nodes[i as usize].redirect = match to {
                To::Root => Some(root),
                To::Command(name) => out.command(name),
            };
        }
    }
}

fn share_node(n: &Node, level: PermissionLevel, parent: u32, out: &mut SharedTree, redirects: &mut Vec<(u32, To)>) {
    let node = SharedNode {
        name: n.name.to_string(),
        arg: n.ty.as_ref().map(shared),
        executable: n.exec.is_some(),
        restricted: n.level > PermissionLevel::All,
        redirect: None,
        children: Vec::new(),
    };
    let i = out.add(parent, node);
    redirects.extend(n.to.map(|to| (i, to)));
    for c in n.children.iter().filter(|c| level >= c.level) {
        share_node(c, level, i, out, redirects);
    }
}

impl SharedArg {
    pub(crate) fn new(ty: &str, properties: Vec<u8>) -> Self {
        Self { ty: ty.to_string(), properties, suggestions: None }
    }

    /// 有上下限的数，`None` 是没有限制（`ArgumentUtils.createNumberFlags`）。
    pub(crate) fn number<const N: usize>(ty: &str, min: Option<[u8; N]>, max: Option<[u8; N]>) -> Self {
        let mut p = vec![min.is_some() as u8 | (max.is_some() as u8) << 1];
        p.extend(min.iter().chain(&max).flatten());
        Self::new(ty, p)
    }

    /// `brigadier:string`：0 一个词，1 可以加引号，2 到行尾。
    pub(crate) fn string(kind: u8) -> Self {
        Self::new("brigadier:string", vec![kind])
    }

    pub(crate) fn entity(single: bool, players: bool) -> Self {
        Self::new("minecraft:entity", vec![single as u8 | (players as u8) << 1])
    }

    pub(crate) fn asking(mut self) -> Self {
        self.suggestions = Some(ASK_SERVER.to_string());
        self
    }
}

/// 引擎的参数类型在线上怎么写。候选要看服务端状态的都去问（和 `Tree::suggest` 里要查东西的那几种一致）。
fn shared(ty: &Ty) -> SharedArg {
    let plain = |name: &str| SharedArg::new(&format!("minecraft:{name}"), Vec::new());
    // 长度不到 128，VarInt 就是一个字节
    let of = |name: &str, registry: &str| {
        let id = super::full_id(registry);
        SharedArg::new(&format!("minecraft:{name}"), [&[id.len() as u8], id.as_bytes()].concat())
    };
    match *ty {
        Ty::Bool => SharedArg::new("brigadier:bool", Vec::new()),
        Ty::Int(min, max) => SharedArg::number("brigadier:integer", (min != i32::MIN).then(|| min.to_be_bytes()), (max != i32::MAX).then(|| max.to_be_bytes())),
        Ty::Float(min, max) => SharedArg::number("brigadier:float", (min != f32::MIN).then(|| min.to_be_bytes()), (max != f32::MAX).then(|| max.to_be_bytes())),
        Ty::Double => SharedArg::number::<8>("brigadier:double", None, None),
        Ty::DoubleIn(min, max) => SharedArg::number("brigadier:double", (min != -f64::MAX).then(|| min.to_be_bytes()), (max != f64::MAX).then(|| max.to_be_bytes())),
        Ty::Word => SharedArg::string(0),
        Ty::Str => SharedArg::string(1),
        Ty::Pack { .. } => SharedArg::string(1).asking(),
        Ty::Rest => SharedArg::string(2),
        Ty::Criterion => SharedArg::string(2).asking(),
        Ty::Provider(kind) => plain(match kind {
            numbers::Kind::Float => "context_float_provider",
            numbers::Kind::Int => "context_int_provider",
            numbers::Kind::Predicate => "loot_predicate",
        })
        .asking(),
        Ty::Id => plain("resource_location"),
        Ty::Resource(registry, _) => of("resource", registry),
        Ty::Time(min) => SharedArg::new("minecraft:time", min.to_be_bytes().to_vec()),
        Ty::IntRange => plain("int_range"),
        Ty::FloatRange => plain("float_range"),
        Ty::Target { single, players } => SharedArg::entity(single, players),
        Ty::Holder { multiple } => SharedArg::new("minecraft:score_holder", vec![multiple as u8]),
        Ty::Objective => plain("objective"),
        Ty::Team => plain("team"),
        Ty::TeamColor => plain("team_color"),
        Ty::Criteria => plain("objective_criteria"),
        Ty::DisplaySlot => plain("scoreboard_slot"),
        Ty::Operation => plain("operation"),
        Ty::BlockPos => plain("block_pos"),
        Ty::ColumnPos => plain("column_pos"),
        Ty::Vec2 => plain("vec2"),
        // `Vec3Argument` 登记时也不带要不要挪到格子中间
        Ty::Vec3 | Ty::Delta => plain("vec3"),
        Ty::Rotation => plain("rotation"),
        Ty::Swizzle => plain("swizzle"),
        Ty::Anchor => plain("entity_anchor"),
        Ty::Dimension => plain("dimension").asking(),
        Ty::Heightmap => plain("heightmap"),
        Ty::Biome => of("resource_or_tag", "worldgen/biome"),
        // 和原版不一样：没有带是哪个注册表，引擎的这个类型不记
        Ty::IdOrTag => plain("resource_or_tag_key"),
        Ty::Block => plain("block_state"),
        Ty::BlockTest => plain("block_predicate"),
        Ty::Item => plain("item_stack"),
        Ty::ItemTest => plain("item_predicate"),
        Ty::SlotSource => plain("slot_source"),
        Ty::Slot => plain("item_slot"),
        Ty::Loot(kind) => plain(match kind {
            loot::Kind::Predicate => "loot_predicate",
            loot::Kind::Modifier => "loot_modifier",
            _ => "loot_table",
        }),
        Ty::Enchantment => of("resource", "enchantment").asking(),
        Ty::Attribute => of("resource", "attribute"),
        Ty::DamageType => of("resource", "damage_type").asking(),
        Ty::SwingAnimation => plain("swing_animation"),
        Ty::Recipe => of("resource_key", "recipe"),
        Ty::Advancement => of("resource_key", "advancement").asking(),
        Ty::Kind => of("resource", "entity_type"),
        Ty::Effect => of("resource", "mob_effect"),
        Ty::Particle => plain("particle"),
        Ty::GameMode => plain("gamemode"),
        Ty::Component => plain("component"),
        Ty::Style => plain("style"),
        Ty::Tag => plain("nbt_tag"),
        Ty::Compound | Ty::EntityNbt => plain("nbt_compound_tag"),
        Ty::Path => plain("nbt_path"),
        Ty::Message => plain("message"),
        Ty::Function => plain("function"),
        Ty::Uuid => plain("uuid"),
        Ty::Profiles => plain("game_profile"),
        Ty::Named(_) => plain("resource_location").asking(),
        Ty::HexColor => plain("hex_color"),
        Ty::Dialog => plain("dialog").asking(),
    }
}

/// 客户端怎么读一个参数。
#[derive(Debug, PartialEq)]
enum Shape {
    Ty(Ty),
    Long,
    /// 一个 id，后面可以跟 `{…}`；或者直接一段 NBT。有没有这个东西只有服务端知道，只看写法。
    Loose,
    /// 不认识的类型：一个词，候选去问服务端。
    Unknown,
}

/// 依次读属性里的字节，不够是 None。
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    /// 标志和上下限，没有写的用 `all` 的。
    fn range<const N: usize, T>(&mut self, all: (T, T), f: fn([u8; N]) -> T) -> Option<(T, T)> {
        let flags = self.byte()?;
        let min = if flags & 1 != 0 { f(self.take()?) } else { all.0 };
        let max = if flags & 2 != 0 { f(self.take()?) } else { all.1 };
        Some((min, max))
    }
}

impl Shape {
    fn new(a: &SharedArg) -> Self {
        Self::known(&a.ty, Bytes(&a.properties)).unwrap_or(Self::Unknown)
    }

    fn known(ty: &str, mut p: Bytes) -> Option<Self> {
        let Some(name) = ty.strip_prefix("minecraft:") else {
            return Some(Self::Ty(match ty.strip_prefix("brigadier:")? {
                "bool" => Ty::Bool,
                "integer" => p.range((i32::MIN, i32::MAX), i32::from_be_bytes).map(|(a, b)| Ty::Int(a, b))?,
                "float" => p.range((f32::MIN, f32::MAX), f32::from_be_bytes).map(|(a, b)| Ty::Float(a, b))?,
                // 范围不看：超了服务端会说
                "double" => Ty::Double,
                "long" => return Some(Self::Long),
                "string" => match p.byte()? {
                    0 => Ty::Word,
                    1 => Ty::Str,
                    2 => Ty::Rest,
                    _ => return None,
                },
                _ => return None,
            }));
        };
        Some(Self::Ty(match name {
            "resource" => {
                let id = std::str::from_utf8(p.0.get(1..)?).ok()?;
                match super::cmd::registry_names(id) {
                    Some((registry, all)) => Ty::Resource(registry, all),
                    None if id == "minecraft:attribute" => Ty::Attribute,
                    None => Ty::Id,
                }
            }
            "resource_location" | "resource_key" | "dimension" => Ty::Id,
            "resource_or_tag" | "resource_or_tag_key" | "function" => Ty::IdOrTag,
            "context_float_provider" | "context_int_provider" | "loot_table" | "loot_predicate" | "loot_modifier" | "slot_source" | "particle" | "dialog" => return Some(Self::Loose),
            "entity" => {
                let flags = p.byte()?;
                Ty::Target { single: flags & 1 != 0, players: flags & 2 != 0 }
            }
            "score_holder" => Ty::Holder { multiple: p.byte()? & 1 != 0 },
            "time" => Ty::Time(i32::from_be_bytes(p.take()?)),
            "game_profile" => Ty::Profiles,
            "int_range" => Ty::IntRange,
            "float_range" => Ty::FloatRange,
            "objective" => Ty::Objective,
            "team" => Ty::Team,
            "team_color" => Ty::TeamColor,
            "objective_criteria" => Ty::Criteria,
            "scoreboard_slot" => Ty::DisplaySlot,
            "operation" => Ty::Operation,
            "block_pos" => Ty::BlockPos,
            "column_pos" => Ty::ColumnPos,
            "vec2" => Ty::Vec2,
            "vec3" => Ty::Vec3,
            "rotation" => Ty::Rotation,
            "swizzle" => Ty::Swizzle,
            "entity_anchor" => Ty::Anchor,
            "heightmap" => Ty::Heightmap,
            "block_state" => Ty::Block,
            "block_predicate" => Ty::BlockTest,
            "item_stack" => Ty::Item,
            "item_predicate" => Ty::ItemTest,
            "item_slot" => Ty::Slot,
            "swing_animation" => Ty::SwingAnimation,
            "gamemode" => Ty::GameMode,
            "component" => Ty::Component,
            "style" => Ty::Style,
            "nbt_tag" => Ty::Tag,
            "nbt_compound_tag" => Ty::Compound,
            "nbt_path" => Ty::Path,
            "message" => Ty::Message,
            "uuid" => Ty::Uuid,
            "hex_color" => Ty::HexColor,
            _ => return None,
        }))
    }

    /// 读得过去吗；读过去时光标在它后面。
    fn read(&self, r: &mut Reader, tags: &TagBook) -> bool {
        let mut go = |ty: Ty| ty.read(r, tags, &mut Missing::default()).is_ok();
        match self {
            Self::Ty(ty) => go(*ty),
            Self::Long => r.read_number::<i64>("parsing.long.expected", "parsing.long.invalid").is_ok(),
            Self::Loose => {
                if !go(Ty::Id) {
                    return go(Ty::Tag);
                }
                r.peek() != Some('{') || Ty::Compound.read(r, tags, &mut Missing::default()).is_ok()
            }
            Self::Unknown => {
                while r.peek().is_some_and(|c| c != ' ') {
                    r.cursor += 1;
                }
                true
            }
        }
    }
}

struct ClientNode {
    name: String,
    arg: Option<Shape>,
    /// 候选去问服务端。
    ask: bool,
    redirect: Option<u32>,
    children: Vec<u32>,
}

/// 客户端收到的命令树。只用来补全，执行都在服务端。
pub struct ClientTree {
    nodes: Vec<ClientNode>,
    root: u32,
    /// 空的：标签、战利品表这些客户端没有。
    tags: TagBook,
}

/// 一次补全的结果。
#[derive(Debug, Default, PartialEq)]
pub struct Suggested {
    /// 客户端自己就知道的，排好序。
    pub list: Vec<String>,
    /// 还有要问服务端的。
    pub ask: bool,
}

impl ClientTree {
    /// `tree` 里的下标要都在范围里（`protocol` 解码时查过）。
    pub fn new(tree: SharedTree) -> Self {
        let node = |n: SharedNode| {
            let arg = n.arg.as_ref().map(Shape::new);
            let ask = arg == Some(Shape::Unknown) || n.arg.is_some_and(|a| a.suggestions.is_some_and(|s| s == ASK_SERVER));
            ClientNode { name: n.name, arg, ask, redirect: n.redirect, children: n.children }
        };
        Self { nodes: tree.nodes.into_iter().map(node).collect(), root: tree.root, tags: TagBook::default() }
    }

    /// 根下面全部命令的名字。
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.children(self.root).map(|c| c.name.as_str())
    }

    fn children(&self, i: u32) -> impl Iterator<Item = &ClientNode> {
        self.nodes[i as usize].children.iter().map(|c| &self.nodes[*c as usize])
    }

    /// 已经打完了 `before`（不带斜杠，也不带最后的空格），下一个词能是什么。`names` 是在线的人。
    pub fn suggest(&self, before: &str, names: &[String]) -> Suggested {
        let text: Vec<char> = before.chars().collect();
        let mut at = Vec::new();
        self.walk(self.root, &text, 0, &mut at);
        let mut out = Suggested::default();
        for c in at.into_iter().flat_map(|i| self.children(i)) {
            out.ask |= c.ask;
            match &c.arg {
                None => out.list.push(c.name.clone()),
                Some(Shape::Ty(Ty::Attribute)) => out.list.extend(crate::attribute::TABLE.iter().map(|r| r.0.to_string())),
                Some(Shape::Ty(ty)) if !c.ask => {
                    out.list.extend(ty.examples().iter().map(|s| s.to_string()));
                    if matches!(ty, Ty::Target { .. } | Ty::Holder { .. } | Ty::Profiles) {
                        out.list.extend(names.iter().cloned());
                    }
                }
                Some(_) => {}
            }
        }
        out.list.sort();
        out.list.dedup();
        out
    }

    /// 从 `at` 起把 `text` 正好读完能停在哪些节点，同 `Tree::walk`。每往下一层至少用掉一个字，重定向成环也会停。
    fn walk(&self, at: u32, text: &[char], from: usize, out: &mut Vec<u32>) {
        if from >= text.len() {
            if !out.contains(&at) {
                out.push(at);
            }
            return;
        }
        let word = || text[from..].iter().take_while(|c| **c != ' ');
        for &i in &self.nodes[at as usize].children {
            let c = &self.nodes[i as usize];
            let mut r = Reader { text, cursor: from };
            match &c.arg {
                None if word().copied().eq(c.name.chars()) => r.cursor += word().count(),
                Some(shape) if shape.read(&mut r, &self.tags) => {}
                _ => continue,
            }
            if r.peek().is_none_or(|c| c == ' ') {
                self.walk(c.redirect.unwrap_or(i), text, r.cursor + 1, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::packs::Packs;
    use super::*;
    use PermissionLevel::{All, Gamemasters, Owners};

    const ME: &str = "Alice";

    fn share(dedicated: bool, level: PermissionLevel) -> SharedTree {
        let mut out = SharedTree::default();
        super::super::tree(dedicated).share(level, &|_| true, &mut out);
        out
    }

    /// 引擎自己补全的，和发出去再补全的。
    fn both(client: &ClientTree, level: PermissionLevel, before: &str) -> (Vec<String>, Suggested) {
        let input = if before.is_empty() { String::new() } else { format!("{before} ") };
        let engine = super::super::tree(false).suggest(&input, level, &TagBook::default(), &Packs::default(), ME, &|_| Vec::new());
        (engine, client.suggest(before, &[ME.to_string()]))
    }

    /// 每条只有字面量的路上，客户端补全的和引擎的一样；要问服务端的，本地那部分不多出东西。
    #[test]
    fn every_literal_path_suggests_the_same() {
        for level in [All, Gamemasters, Owners] {
            let shared = share(false, level);
            let client = ClientTree::new(shared.clone());
            let mut paths = vec![(shared.root, String::new())];
            let mut asked = 0;
            let mut n = 0;
            while let Some((i, path)) = paths.pop() {
                let (engine, got) = both(&client, level, &path);
                if got.ask {
                    asked += 1;
                    assert!(got.list.iter().all(|s| engine.contains(s)), "{path}：{got:?} 比 {engine:?} 多");
                } else {
                    assert_eq!(got.list, engine, "{path}");
                }
                n += 1;
                for &c in &shared.nodes[i as usize].children {
                    let c_node = &shared.nodes[c as usize];
                    if c_node.arg.is_none() && c_node.redirect.is_none() {
                        paths.push((c, format!("{path} {}", c_node.name).trim_start().to_string()));
                    }
                }
            }
            if level == Owners {
                assert!(n > 300 && asked > 3, "前提：走到的路够多：{n}，要问的 {asked}");
            }
        }
    }

    #[test]
    fn arguments_and_redirects_are_followed() {
        let client = ClientTree::new(share(false, Owners));
        for before in [
            "execute as @e[type=pig,limit=1] at @s positioned ~ ~1 ~ if",
            "execute as @s run gamemode",
            "gamemode creative",
            "give @s minecraft:stone",
            "setblock 1 ~ -3 oak_log[axis=x]",
            "scoreboard players operation a b",
            "effect give @s speed 10",
            "attribute @s",
            "attribute @s minecraft:luck",
            "forceload add",
            "forceload add ~ 5",
            "worldborder center",
            "worldborder set 100.5",
            "worldborder set 100.5 20",
            "time set noon",
            "time of minecraft:overworld",
            r#"tellraw @s {"text":"a b"}"#,
            "title Alice",
            "nosuch",
            "tp 1 2",
        ] {
            let (engine, got) = both(&client, Owners, before);
            assert_eq!(got, Suggested { list: engine, ask: false }, "{before}");
        }
        assert!(!both(&client, Owners, "execute as @s run gamemode").0.is_empty(), "前提：真的走过去了");
    }

    /// 只有服务端知道有没有的东西，客户端也能读过去，补全它后面的。
    #[test]
    fn server_only_names_do_not_stop_the_walk() {
        let client = ClientTree::new(share(false, Owners));
        for (before, next) in [("loot give @s loot mymod:chests/one", None), ("damage @s 3 mymod:zap", Some("at")), ("execute if predicate mymod:p", Some("run"))] {
            let got = client.suggest(before, &[]);
            if let Some(next) = next {
                assert!(got.list.iter().any(|s| s == next), "{before} 后面该有 {next}：{got:?}");
            }
        }
        assert!(client.suggest("damage @s 3", &[]).ask);
        assert!(client.suggest("datapack enable", &[]).ask);
        for prefix in ["execute in", "execute if dimension", "clone from", "clone 0 0 0 1 1 1 to"] {
            assert!(client.suggest(prefix, &[]).ask, "{prefix}");
        }
    }

    #[test]
    fn levels_filter_and_redirects_resolve() {
        let low = share(false, All);
        assert!(low.command("help").is_some() && low.command("time").is_none());
        let t = share(false, Owners);
        let child = |i: u32, name: &str| t.nodes[i as usize].children.iter().copied().find(|c| t.nodes[*c as usize].name == name).unwrap();
        let execute = t.command("execute").unwrap();
        assert_eq!(t.nodes[child(execute, "run") as usize].redirect, Some(t.root));
        let targets = child(child(execute, "as"), "targets");
        assert_eq!(t.nodes[targets as usize].redirect, Some(execute));
        assert!(t.nodes[execute as usize].restricted && !t.nodes[t.command("help").unwrap() as usize].restricted);
        let time = child(child(t.command("time").unwrap(), "set"), "time");
        assert_eq!(t.nodes[time as usize].arg, Some(SharedArg::new("minecraft:time", vec![0; 4])));
        assert!(t.nodes[time as usize].executable);

        // 已经有的不加，不要的不加；重定向的目标不在里面就没有重定向
        let mut out = SharedTree::default();
        super::super::tree(false).share(Owners, &|n| n == "help" || n == "tell", &mut out);
        let n = out.nodes.len();
        super::super::tree(false).share(Owners, &|n| n == "help", &mut out);
        assert_eq!(out.nodes.len(), n);
        assert!(out.nodes.iter().all(|n| n.redirect.is_none_or(|r| (r as usize) < out.nodes.len())));
    }

    /// 每一种参数类型写出去都能读回来：没有一个变成不认识的。
    #[test]
    fn every_engine_type_is_known_to_the_client() {
        for dedicated in [false, true] {
            for n in share(dedicated, Owners).nodes {
                if let Some(a) = &n.arg {
                    assert_ne!(Shape::new(a), Shape::Unknown, "{}：{a:?}", n.name);
                }
            }
        }
        let range = |a: SharedArg| Shape::new(&a);
        assert_eq!(range(shared(&Ty::Int(1, 64))), Shape::Ty(Ty::Int(1, 64)));
        assert_eq!(range(shared(&Ty::Int(i32::MIN, 5))), Shape::Ty(Ty::Int(i32::MIN, 5)));
        assert_eq!(range(shared(&Ty::Float(0.5, f32::MAX))), Shape::Ty(Ty::Float(0.5, f32::MAX)));
        assert_eq!(range(shared(&Ty::PLAYERS)), Shape::Ty(Ty::PLAYERS));
    }

    /// 坏的属性、不认识的类型都不出错，当成一个词。
    #[test]
    fn broken_and_unknown_types_are_one_word() {
        let bad = [("brigadier:integer", vec![1, 0]), ("minecraft:time", vec![]), ("minecraft:resource", vec![]), ("brigadier:string", vec![9]), ("mymod:thing", vec![1]), ("nope", vec![])];
        for (ty, p) in bad {
            let mut t = SharedTree::default();
            let node = |name: &str, arg| SharedNode { name: name.into(), arg, executable: true, restricted: false, redirect: None, children: vec![] };
            let a = t.add(0, node("a", None));
            let b = t.add(a, node("b", Some(SharedArg::new(ty, p))));
            t.add(b, node("after", None));
            let c = ClientTree::new(t);
            assert_eq!(c.suggest("a", &[]), Suggested { list: vec![], ask: true }, "{ty}");
            assert_eq!(c.suggest("a 奇怪的{词", &[]), Suggested { list: vec!["after".into()], ask: false }, "{ty}");
        }
    }
}
