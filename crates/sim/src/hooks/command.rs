//! 模组指令（openspec 变更 mod-config-commands，design.md D6、D7）。
//!
//! 照 NeoForge 26.3 `net/neoforged/neoforge/event/RegisterCommandsEvent.java`、brigadier 1.3.10 `CommandDispatcher`、`StringReader`，
//! 原版 26.3 `net/minecraft/commands/Commands.java`、`commands/arguments/EntityArgument.java`、`commands/arguments/selector/EntitySelectorParser.java`。
//! 改动：没有重定向和分叉；选择器不支持条件 `[...]`；单人游戏里选到的玩家就是执行者；位置按字数，不按 UTF-16。

pub(crate) mod reader;
pub(crate) mod usage;

use super::server::{LevelCtx, LevelStep, NoServer, ServerView};
use super::{Actor, AttachData, AttachKey, Attachments, Ctx, Hooks, Registrar};
use crate::commands::entities::{offline_uuid, parse_uuid, uuid_text};
use crate::commands::share::{SharedArg, SharedNode, SharedTree};
use crate::haul::Load;
use crate::item::Stack;
use reader::Reader;

/// `PermissionLevel`：0～4 级。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PermissionLevel {
    All,
    Moderators,
    Gamemasters,
    Admins,
    Owners,
}

/// 执行者（`CommandSourceStack`）。
pub struct CommandSource<'a> {
    pub actor: &'a Actor<'a>,
    /// 玩家名（[`PLAYER_NAME`]）。
    pub name: &'a str,
    pub level: PermissionLevel,
    /// 服务端的只读视图（ftb-essentials-mod design.md D2）。
    pub server: &'a dyn ServerView,
    /// 世界上的附件：只有补全时给，执行时用 [`Ctx::data`]。
    pub level_data: Option<&'a Attachments>,
}

/// 单人游戏里玩家的名字。
pub const PLAYER_NAME: &str = "Player";

impl<'a> CommandSource<'a> {
    /// 单人游戏里的玩家，没有服务端视图。
    pub fn new(actor: &'a Actor<'a>, level: PermissionLevel) -> Self {
        Self { actor, name: PLAYER_NAME, level, server: &NoServer, level_data: None }
    }

    /// 补全时读世界上的附件；没有是默认值。
    pub fn level_data<T: AttachData>(&self, key: AttachKey<T>) -> T {
        self.level_data.and_then(|a| a.get(key)).cloned().unwrap_or_else(|| key.default_value())
    }

    /// 玩家身上的附件；没有是默认值。
    pub fn player_data<T: AttachData>(&self, key: AttachKey<T>) -> T {
        self.actor.player.attachments.get(key).cloned().unwrap_or_else(|| key.default_value())
    }

    /// 玩家的 UUID（`getUUID().toString()`）。
    pub fn uuid(&self) -> String {
        uuid_text(offline_uuid(self.name))
    }

    /// `Commands.hasPermission(level)`。
    pub fn has_permission(&self, level: PermissionLevel) -> bool {
        self.level >= level
    }
}

// ---------------- 文字、错误、反馈 ----------------

/// 文字的颜色（`ChatFormatting`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatFormatting {
    Black,
    DarkBlue,
    DarkGreen,
    DarkAqua,
    DarkRed,
    DarkPurple,
    Gold,
    Gray,
    DarkGray,
    Blue,
    Green,
    Aqua,
    Red,
    LightPurple,
    Yellow,
    White,
}

impl ChatFormatting {
    /// `getColor()`：0xRRGGBB。
    pub fn rgb(self) -> u32 {
        const RGB: [u32; 16] = [0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF];
        RGB[self as usize]
    }
}

/// 一段文字（`Component`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Literal(String),
    /// 语言键和参数。
    Translatable { key: &'static str, args: Vec<String> },
    /// 同上，参数本身也是要翻译的文字。
    TranslatableWith { key: &'static str, args: Vec<Text> },
    /// 接在一起的几段。
    Joined(Vec<Text>),
    /// 有颜色的，用 [`Text::color`] 建。
    Styled { color: ChatFormatting, text: Box<Text> },
    /// 物品的名字（`ItemStack.getHoverName`）。
    ItemName(Stack),
}

impl Text {
    pub fn literal(s: impl Into<String>) -> Self {
        Self::Literal(s.into())
    }
    pub fn translatable(key: &'static str, args: &[&str]) -> Self {
        Self::Translatable { key, args: args.iter().map(|s| s.to_string()).collect() }
    }
    /// `withStyle(ChatFormatting)`。
    pub fn color(self, color: ChatFormatting) -> Self {
        Self::Styled { color, text: Box::new(self) }
    }
    /// 最外面那层的颜色（0xRRGGBB）；没有是 None。聊天栏一行只有一种颜色，用它。
    pub fn outer_color(&self) -> Option<u32> {
        if let Self::Styled { color, .. } = self { Some(color.rgb()) } else { None }
    }
    /// 去掉外面的颜色。
    fn plain(&self) -> &Text {
        if let Self::Styled { text, .. } = self { text.plain() } else { self }
    }
    /// 变成字：`tr` 给语言键和参数，返回翻译好的字（没有这个键时返回键）。
    pub fn render(&self, tr: &dyn Fn(&str, &[String]) -> String) -> String {
        match self {
            Self::Literal(s) => s.clone(),
            Self::Translatable { key, args } => tr(key, args),
            Self::TranslatableWith { key, args } => tr(key, &args.iter().map(|t| t.render(tr)).collect::<Vec<_>>()),
            Self::Joined(v) => v.iter().map(|t| t.render(tr)).collect(),
            Self::Styled { text, .. } => text.render(tr),
            Self::ItemName(s) => {
                let title = crate::item::title_text(s.title);
                if !title.is_empty() {
                    return title.to_string();
                }
                let (ns, path) = s.name().split_once(':').unwrap_or(("minecraft", s.name()));
                let named = ["item", "block"].iter().find_map(|kind| {
                    let key = format!("{kind}.{ns}.{}", path.replace('/', "."));
                    Some(tr(&key, &[])).filter(|t| *t != key)
                });
                named.unwrap_or_else(|| s.name().to_string())
            }
        }
    }
}

/// `CommandSyntaxException`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandError {
    pub message: Text,
    /// 出错的位置：整行（不带斜杠）和第几个字；执行函数自己报的错没有。
    pub at: Option<(String, usize)>,
}

impl CommandError {
    /// 执行函数里自己报错用。
    pub fn new(message: Text) -> Self {
        Self { message, at: None }
    }
    /// 语言键；写死的文字是 None。
    pub fn key(&self) -> Option<&str> {
        if let Text::Translatable { key, .. } = self.message.plain() { Some(key) } else { None }
    }
    /// 语言键的参数。
    pub fn args(&self) -> &[String] {
        if let Text::Translatable { args, .. } = self.message.plain() { args } else { &[] }
    }
    /// 出错的位置（第几个字，从 0 数）。
    pub fn cursor(&self) -> Option<usize> {
        self.at.as_ref().map(|a| a.1)
    }

    /// `Commands.finishParsing` 的第二行：出错位置之前最多 10 个字、剩下的、“此处”。
    pub(crate) fn context(&self) -> Option<Text> {
        let (line, cursor) = self.at.as_ref()?;
        let chars: Vec<char> = line.chars().collect();
        let cursor = (*cursor).min(chars.len());
        let mut v = Vec::new();
        if cursor > 10 {
            // CommonComponents.ELLIPSIS
            v.push(Text::literal("..."));
        }
        v.push(Text::Literal(chars[cursor.saturating_sub(10)..].iter().collect()));
        v.push(Text::translatable("command.context.here", &[]));
        Some(Text::Joined(v))
    }
}

/// 一条反馈。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// `sendSuccess`
    Success(Text),
    /// `sendFailure`
    Failure(Text),
}

/// 执行一行的结果。
#[derive(Clone, Debug)]
pub struct CommandOutcome {
    /// 执行函数返回的数，或者解析、执行时的错误。
    pub result: Result<i32, CommandError>,
    /// 按先后的反馈。出错时错误也在里面：解析错误是两条（说明、出错位置的上下文），执行函数返回的错误是一条。
    pub feedback: Vec<Feedback>,
    /// 执行完交出的命令以后，宿主按先后走的几步（[`CommandContext::with_level`]），反馈接在 `feedback` 后面。
    pub steps: Vec<LevelStep>,
}

/// 选到的玩家（`ServerPlayer`）。单人游戏里只会是执行者。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerRef {
    pub name: String,
}

// ---------------- 参数 ----------------

/// 参数类型。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArgumentType {
    Bool,
    Integer { min: i32, max: i32 },
    Long { min: i64, max: i64 },
    Float { min: f32, max: f32 },
    Double { min: f64, max: f64 },
    /// `StringArgumentType.word()`：一个词。
    Word,
    /// `StringArgumentType.string()`：一个词，或者加引号的一段。
    Phrase,
    /// `StringArgumentType.greedyString()`：到行尾。
    Greedy,
    /// `EntityArgument.player()`
    Player,
    /// `EntityArgument.players()`
    Players,
    /// `UuidArgument.uuid()`，用 [`CommandContext::get_string`] 取，写法统一成小写、补齐位数。
    Uuid,
}

/// 读出来的参数。
#[derive(Clone, Debug)]
enum Arg {
    Bool(bool),
    Integer(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Text(String),
    /// 玩家选择器：None = 选择器（单人游戏里都是执行者），Some = 玩家名。
    Player(Option<String>),
}

/// 数字参数读完以后看范围；出错时位置在参数开头，参数是（界限，读到的）。
fn in_range<T: PartialOrd + std::fmt::Display>(r: &Reader, start: usize, v: T, min: T, max: T, keys: [&'static str; 2]) -> Result<T, CommandError> {
    if v < min {
        return Err(r.error_at(start, keys[0], &[&min.to_string(), &v.to_string()]));
    }
    if v > max {
        return Err(r.error_at(start, keys[1], &[&max.to_string(), &v.to_string()]));
    }
    Ok(v)
}

impl ArgumentType {
    /// `IntegerArgumentType.integer()`：不限范围。
    pub const INTEGER: Self = Self::Integer { min: i32::MIN, max: i32::MAX };
    pub const LONG: Self = Self::Long { min: i64::MIN, max: i64::MAX };
    pub const FLOAT: Self = Self::Float { min: -f32::MAX, max: f32::MAX };
    pub const DOUBLE: Self = Self::Double { min: -f64::MAX, max: f64::MAX };

    /// `ArgumentType.parse`
    fn parse(self, r: &mut Reader) -> Result<Arg, CommandError> {
        let start = r.cursor;
        Ok(match self {
            Self::Bool => Arg::Bool(r.read_bool()?),
            Self::Integer { min, max } => {
                let v = r.read_number("parsing.int.expected", "parsing.int.invalid")?;
                Arg::Integer(in_range(r, start, v, min, max, ["argument.integer.low", "argument.integer.big"])?)
            }
            Self::Long { min, max } => {
                let v = r.read_number("parsing.long.expected", "parsing.long.invalid")?;
                Arg::Long(in_range(r, start, v, min, max, ["argument.long.low", "argument.long.big"])?)
            }
            Self::Float { min, max } => {
                let v = r.read_number("parsing.float.expected", "parsing.float.invalid")?;
                Arg::Float(in_range(r, start, v, min, max, ["argument.float.low", "argument.float.big"])?)
            }
            Self::Double { min, max } => {
                let v = r.read_number("parsing.double.expected", "parsing.double.invalid")?;
                Arg::Double(in_range(r, start, v, min, max, ["argument.double.low", "argument.double.big"])?)
            }
            Self::Word => Arg::Text(r.read_unquoted()),
            Self::Phrase => Arg::Text(r.read_string()?),
            Self::Greedy => Arg::Text(r.rest()),
            Self::Player | Self::Players => Arg::Player(selector(r, self == Self::Player)?),
            Self::Uuid => {
                let s: String = r.text[r.cursor..].iter().take_while(|c| c.is_ascii_hexdigit() || **c == '-').collect();
                let Some(id) = parse_uuid(&s) else { return Err(CommandError::new(Text::translatable("argument.uuid.invalid", &[]))) };
                r.cursor += s.len();
                Arg::Text(uuid_text(id))
            }
        })
    }

    /// 在发给客户端的命令树里怎么写。
    fn shared(self) -> SharedArg {
        match self {
            Self::Bool => SharedArg::new("brigadier:bool", Vec::new()),
            Self::Integer { min, max } => SharedArg::number("brigadier:integer", (min != i32::MIN).then(|| min.to_be_bytes()), (max != i32::MAX).then(|| max.to_be_bytes())),
            Self::Long { min, max } => SharedArg::number("brigadier:long", (min != i64::MIN).then(|| min.to_be_bytes()), (max != i64::MAX).then(|| max.to_be_bytes())),
            Self::Float { min, max } => SharedArg::number("brigadier:float", (min != f32::MIN).then(|| min.to_be_bytes()), (max != f32::MAX).then(|| max.to_be_bytes())),
            Self::Double { min, max } => SharedArg::number("brigadier:double", (min != f64::MIN).then(|| min.to_be_bytes()), (max != f64::MAX).then(|| max.to_be_bytes())),
            Self::Word => SharedArg::string(0),
            Self::Phrase => SharedArg::string(1),
            Self::Greedy => SharedArg::string(2),
            Self::Player => SharedArg::entity(true, true),
            Self::Players => SharedArg::entity(false, true),
            Self::Uuid => SharedArg::new("minecraft:uuid", Vec::new()),
        }
    }

    /// 类型自带的候选（`listSuggestions`）。
    fn suggestions(self, source: &CommandSource) -> Vec<String> {
        match self {
            Self::Bool => vec!["true".into(), "false".into()],
            // EntitySelectorParser.fillSelectorSuggestions；@e、@n 选不了玩家，原版照样列
            Self::Player | Self::Players => [source.name, "@p", "@a", "@r", "@s", "@e", "@n"].map(str::to_string).to_vec(),
            _ => Vec::new(),
        }
    }
}

/// `EntityArgument.parse`（只要玩家的）加 `EntitySelectorParser.parse`。
fn selector(r: &mut Reader, single: bool) -> Result<Option<String>, CommandError> {
    let start = r.cursor;
    // 这两种错误的位置原版写死在整行开头（reader.setCursor(0)）
    if r.peek() != Some('@') {
        let name = r.read_string()?;
        if is_uuid(&name) {
            return Err(r.error_at(0, "argument.player.entities", &[]));
        }
        if name.is_empty() || name.chars().count() > 16 {
            return Err(r.error_at(start, "argument.entity.invalid", &[]));
        }
        return Ok(Some(name));
    }
    r.cursor += 1;
    let Some(kind) = r.peek() else { return Err(r.error("argument.entity.selector.missing", &[])) };
    if !matches!(kind, 'a' | 'e' | 'n' | 'p' | 'r' | 's') {
        return Err(r.error("argument.entity.selector.unknown", &[&format!("@{kind}")]));
    }
    r.cursor += 1;
    if r.peek() == Some('[') {
        // 条件不支持（design.md Non-Goals 3）：明说，不当成没有条件去执行
        return Err(r.error("command.exception", &["选择器的条件 [...] 还不支持"]));
    }
    match kind {
        'a' if single => Err(r.error_at(0, "argument.player.toomany", &[])),
        'e' if single => Err(r.error_at(0, "argument.player.toomany", &[])),
        'e' | 'n' => Err(r.error_at(0, "argument.player.entities", &[])),
        _ => Ok(None),
    }
}

/// `UUID.fromString` 认不认：五段十六进制。
fn is_uuid(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    p.len() == 5 && s.len() <= 36 && p.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_hexdigit()))
}

// ---------------- 执行函数拿到的东西 ----------------

/// 执行函数拿到的东西（`CommandContext<CommandSourceStack>`）。取参数时名字或类型不对会 panic（写错了模组代码）。
pub struct CommandContext<'c, 'w> {
    pub source: &'c CommandSource<'c>,
    /// 只读世界，[`Ctx::cmd`] 交命令。
    pub ctx: &'c mut Ctx<'w>,
    /// 手上搬着的东西（遗留：Carry On 的逻辑迁成模组以后删）。
    pub legacy_carry: Option<&'c Load>,
    args: Vec<(&'c str, Arg)>,
    feedback: Vec<Feedback>,
    steps: Vec<LevelStep>,
}

/// 取一种参数。
macro_rules! getter {
    ($f:ident, $v:ident, $t:ty) => {
        pub fn $f(&self, name: &str) -> $t {
            match self.arg(name) {
                Arg::$v(v) => *v,
                a => panic!("指令参数 {name} 不是 {}：{a:?}", stringify!($t)),
            }
        }
    };
}

impl CommandContext<'_, '_> {
    fn arg(&self, name: &str) -> &Arg {
        &self.args.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("指令没有参数 {name}")).1
    }
    getter!(get_bool, Bool, bool);
    getter!(get_integer, Integer, i32);
    getter!(get_long, Long, i64);
    getter!(get_float, Float, f32);
    getter!(get_double, Double, f64);
    pub fn get_string(&self, name: &str) -> &str {
        match self.arg(name) {
            Arg::Text(s) => s,
            a => panic!("指令参数 {name} 不是字符串：{a:?}"),
        }
    }
    /// `EntityArgument.getPlayer`：没选到时返回错误，用 `?` 传出去。
    pub fn get_player(&self, name: &str) -> Result<PlayerRef, CommandError> {
        let Arg::Player(who) = self.arg(name) else { panic!("指令参数 {name} 不是玩家") };
        // PlayerList.getPlayerByName 不分大小写
        if who.as_ref().is_some_and(|w| !w.eq_ignore_ascii_case(self.source.name)) {
            return Err(CommandError::new(Text::translatable("argument.entity.notfound.player", &[])));
        }
        Ok(PlayerRef { name: self.source.name.to_string() })
    }
    /// `EntityArgument.getPlayers`：一个都没选到时返回错误。
    pub fn get_players(&self, name: &str) -> Result<Vec<PlayerRef>, CommandError> {
        self.get_player(name).map(|p| vec![p])
    }
    pub fn send_success(&mut self, text: Text) {
        self.feedback.push(Feedback::Success(text));
    }
    pub fn send_failure(&mut self, text: Text) {
        self.feedback.push(Feedback::Failure(text));
    }
    /// 要当场改世界、反馈又取决于结果的（往箱子里放东西）：执行函数返回、交出的命令执行完以后宿主马上走这一步，
    /// 返回的文字是成功的反馈，返回错误是失败的反馈（ftb-essentials-mod design.md D2）。
    pub fn with_level(&mut self, f: impl Fn(&mut LevelCtx) -> Result<Vec<Text>, CommandError> + 'static) {
        self.steps.push(LevelStep(std::sync::Arc::new(f)));
    }
}

// ---------------- 指令树 ----------------

type Requirement = Box<dyn Fn(&CommandSource) -> bool + Send + Sync>;
type Command = Box<dyn Fn(&mut CommandContext) -> Result<i32, CommandError> + Send + Sync>;
type Suggest = Box<dyn Fn(&CommandSource) -> Vec<String> + Send + Sync>;

/// `CommandNode`。`ty` 是 None 时是字面量（根节点也是）。
#[derive(Default)]
struct Node {
    name: String,
    ty: Option<ArgumentType>,
    children: Vec<Node>,
    requires: Option<Requirement>,
    command: Option<Command>,
    suggests: Option<Suggest>,
}

/// 一个节点和它下面的树（`LiteralArgumentBuilder`、`RequiredArgumentBuilder`）。
pub struct CommandBuilder(Node);

/// `Commands.literal(name)`
pub fn literal(name: &str) -> CommandBuilder {
    CommandBuilder(Node { name: name.to_string(), ..Default::default() })
}

/// `Commands.argument(name, type)`
pub fn argument(name: &str, ty: ArgumentType) -> CommandBuilder {
    CommandBuilder(Node { name: name.to_string(), ty: Some(ty), ..Default::default() })
}

impl CommandBuilder {
    pub fn then(mut self, child: CommandBuilder) -> Self {
        self.0.add(child.0);
        self
    }
    /// 条件不满足时这个节点当作不存在。
    pub fn requires(mut self, f: impl Fn(&CommandSource) -> bool + Send + Sync + 'static) -> Self {
        self.0.requires = Some(Box::new(f));
        self
    }
    pub fn executes(mut self, f: impl Fn(&mut CommandContext) -> Result<i32, CommandError> + Send + Sync + 'static) -> Self {
        self.0.command = Some(Box::new(f));
        self
    }
    /// 参数自己的候选（`RequiredArgumentBuilder.suggests`），代替类型自带的。
    pub fn suggests(mut self, f: impl Fn(&CommandSource) -> Vec<String> + Send + Sync + 'static) -> Self {
        self.0.suggests = Some(Box::new(f));
        self
    }
}

/// 走到的节点和它在行里的起止。
type Step<'n> = (&'n Node, usize, usize);

/// `ParseResults`
struct Parsed<'n> {
    steps: Vec<Step<'n>>,
    args: Vec<(&'n str, Arg)>,
    /// 读到第几个字。
    cursor: usize,
    errors: Vec<CommandError>,
}

impl Node {
    /// `CommandNode.addChild`：同名的合并，后来的执行函数盖掉旧的，条件和类型留先来的。
    fn add(&mut self, n: Node) {
        match self.children.iter_mut().find(|c| c.name == n.name) {
            Some(old) => {
                if n.command.is_some() {
                    old.command = n.command;
                }
                for c in n.children {
                    old.add(c);
                }
            }
            None => self.children.push(n),
        }
    }

    fn can_use(&self, s: &CommandSource) -> bool {
        self.requires.as_ref().is_none_or(|f| f(s))
    }

    /// `getRelevantNodes`：下一个词正好是一个字面量时只有它，不然是全部参数。
    fn relevant(&self, r: &Reader) -> Vec<&Node> {
        let word: String = r.text[r.cursor..].iter().take_while(|c| **c != ' ').collect();
        match self.children.iter().find(|c| c.ty.is_none() && c.name == word) {
            Some(l) => vec![l],
            None => self.children.iter().filter(|c| c.ty.is_some()).collect(),
        }
    }

    /// `CommandDispatcher.parseNodes`
    fn parse<'n>(&'n self, r: &Reader, source: &CommandSource, steps: &[Step<'n>], args: &[(&'n str, Arg)]) -> Parsed<'n> {
        let mut errors = Vec::new();
        let mut found: Vec<Parsed<'n>> = Vec::new();
        for child in self.relevant(r) {
            if !child.can_use(source) {
                continue;
            }
            let (mut r, start) = (r.clone(), r.cursor);
            let mut args = args.to_vec();
            let read = match child.ty {
                None => {
                    r.cursor += child.name.chars().count();
                    Ok(())
                }
                Some(t) => t.parse(&mut r).map(|a| args.push((&child.name, a))),
            };
            let read = read.and_then(|()| if r.peek().is_some_and(|c| c != ' ') { Err(r.error("command.expected.separator", &[])) } else { Ok(()) });
            if let Err(e) = read {
                errors.push(e);
                continue;
            }
            let mut steps = steps.to_vec();
            steps.push((child, start, r.cursor));
            if r.can_read(2) {
                r.cursor += 1;
                found.push(child.parse(&r, source, &steps, &args));
            } else {
                found.push(Parsed { steps, args, cursor: r.cursor, errors: Vec::new() });
            }
        }
        // 先要读完整行的，再要没有错误的；一样的留先来的
        let end = r.text.len();
        found.into_iter().min_by_key(|p| (p.cursor < end, !p.errors.is_empty())).unwrap_or_else(|| Parsed { steps: steps.to_vec(), args: args.to_vec(), cursor: r.cursor, errors })
    }
}

impl usage::Usage for Node {
    fn name(&self) -> &str {
        &self.name
    }
    fn is_literal(&self) -> bool {
        self.ty.is_none()
    }
    fn children(&self) -> &[Self] {
        &self.children
    }
    fn runs(&self) -> bool {
        self.command.is_some()
    }
}

/// `CommandDispatcher<CommandSourceStack>`
#[derive(Default)]
pub struct CommandDispatcher {
    root: Node,
    errors: Vec<String>,
}

impl CommandDispatcher {
    /// 加一棵树；同名的节点合并（`CommandNode.addChild`）。
    pub fn register(&mut self, command: CommandBuilder) {
        fn check(n: &Node, out: &mut Vec<String>) {
            if n.name.is_empty() || n.ty.is_none() && n.name.contains(' ') {
                out.push(format!("指令节点的名字「{}」不合法", n.name));
            }
            n.children.iter().for_each(|c| check(c, out));
        }
        check(&command.0, &mut self.errors);
        if command.0.ty.is_some() {
            self.errors.push(format!("指令 {} 的根不是字面量", command.0.name));
        }
        self.root.add(command.0);
    }

    /// 全部根指令的名字，按字母顺序。
    pub fn roots(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.root.children.iter().map(|c| c.name.as_str()).collect();
        v.sort_unstable();
        v
    }

    /// 把执行者能用的加进要发给客户端的树（`Commands.fillUsableCommands`）。
    pub fn share(&self, source: &CommandSource, out: &mut SharedTree) {
        fn add(n: &Node, source: &CommandSource, parent: u32, out: &mut SharedTree) {
            let arg = n.ty.map(|t| if n.suggests.is_some() { t.shared().asking() } else { t.shared() });
            let node = SharedNode { name: n.name.clone(), arg, executable: n.command.is_some(), restricted: n.requires.is_some(), redirect: None, children: Vec::new() };
            let i = out.add(parent, node);
            n.children.iter().filter(|c| c.can_use(source)).for_each(|c| add(c, source, i, out));
        }
        let root = out.root;
        self.root.children.iter().filter(|c| c.can_use(source)).for_each(|c| add(c, source, root, out));
    }

    /// 执行者能用的指令：(名字, 整条的用法)，按注册的次序（`getSmartUsage`）。
    pub fn usage(&self, source: &CommandSource) -> Vec<(String, String)> {
        let line = |c: &Node| Some((c.name.clone(), usage::smart(c, &|n| n.can_use(source), false, false)?));
        self.root.children.iter().filter_map(line).collect()
    }

    /// 解析并执行一行（不带斜杠）。交出的命令留在 `ctx` 里，由调用方执行。
    pub fn execute(&self, line: &str, source: &CommandSource, ctx: &mut Ctx, legacy_carry: Option<&Load>) -> CommandOutcome {
        let text: Vec<char> = line.chars().collect();
        let p = self.root.parse(&Reader { text: &text, cursor: 0 }, source, &[], &[]);
        let end = Reader { text: &text, cursor: p.cursor };
        // Commands.getParseException，再 ContextChain.tryFlatten
        let command = if end.can_read(1) {
            Err(match p.errors.as_slice() {
                [e] => e.clone(),
                _ if p.steps.is_empty() => end.error("command.unknown.command", &[]),
                _ => end.error("command.unknown.argument", &[]),
            })
        } else {
            p.steps.last().and_then(|s| s.0.command.as_ref()).ok_or_else(|| end.error("command.unknown.command", &[]))
        };
        let command = match command {
            Ok(c) => c,
            Err(e) => {
                let feedback = [Some(e.message.clone()), e.context()].into_iter().flatten().map(Feedback::Failure).collect();
                return CommandOutcome { result: Err(e), feedback, steps: Vec::new() };
            }
        };
        let mut c = CommandContext { source, ctx, legacy_carry, args: p.args, feedback: Vec::new(), steps: Vec::new() };
        let result = command(&mut c);
        if let Err(e) = &result {
            c.feedback.push(Feedback::Failure(e.message.clone()));
        }
        CommandOutcome { result, feedback: c.feedback, steps: c.steps }
    }

    /// 输入（不带斜杠）打到这里时，最后一个词的候选，按字母顺序、不分大小写；已经打了一部分的按开头筛。
    pub fn suggest(&self, input: &str, source: &CommandSource) -> Vec<String> {
        let text: Vec<char> = input.chars().collect();
        let p = self.root.parse(&Reader { text: &text, cursor: 0 }, source, &[], &[]);
        // CommandContextBuilder.findSuggestionContext，光标在行尾：最后一个节点后面还有字，补它的下一级；正好停在节点末尾，补这个节点自己
        let (parent, start) = match p.steps.as_slice() {
            [] => (&self.root, 0),
            [.., (n, _, end)] if *end < text.len() => (*n, end + 1),
            [.., (parent, ..), (_, start, _)] => (*parent, *start),
            [(_, start, _)] => (&self.root, *start),
        };
        let typed: String = text[start.min(text.len())..].iter().collect();
        let low = typed.to_lowercase();
        let mut out: Vec<String> = Vec::new();
        for c in parent.children.iter().filter(|c| c.can_use(source)) {
            let list = match (&c.suggests, c.ty) {
                (Some(f), _) => f(source),
                (None, Some(t)) => t.suggestions(source),
                (None, None) => vec![c.name.clone()],
            };
            out.extend(list.into_iter().filter(|s| *s != typed && s.to_lowercase().starts_with(&low)));
        }
        out.sort_by_cached_key(|s| (s.to_lowercase(), s.clone()));
        out.dedup();
        out
    }
}

impl Registrar<'_> {
    /// 订阅 `RegisterCommandsEvent`：当场调一次，往分发器里注册指令。
    pub fn register_commands(&mut self, f: impl FnOnce(&mut CommandDispatcher)) {
        let d = self.ext::<CommandDispatcher>();
        f(d);
        let errors = std::mem::take(&mut d.errors);
        let id = self.mod_id();
        for e in errors {
            self.error(format!("模组 {id}：{e}"));
        }
    }
}

impl Hooks {
    /// 模组注册的指令；没有模组注册过时是 None。
    pub fn commands(&self) -> Option<&CommandDispatcher> {
        self.ext()
    }
}

#[cfg(test)]
mod tests {
    use super::super::World;
    use super::*;
    use crate::player::{GameMode, Player};
    use glam::DVec3;

    struct Void;
    impl crate::level::View for Void {
        fn block(&self, _: glam::IVec3) -> world::BlockId {
            world::AIR
        }
        fn light(&self, _: glam::IVec3) -> [u8; 2] {
            [15, 0]
        }
    }

    fn with<R>(f: impl FnOnce(&CommandSource, &mut Ctx) -> R) -> R {
        let p = Player::new(DVec3::ZERO, GameMode::Survival);
        let actor = Actor::new(&p, None);
        let source = CommandSource::new(&actor, PermissionLevel::Owners);
        f(&source, &mut Ctx::new(&Void, World::default(), &[], 1, 1))
    }

    fn one(ty: ArgumentType) -> CommandDispatcher {
        let mut d = CommandDispatcher::default();
        d.register(literal("t").then(argument("x", ty).executes(|_| Ok(1))));
        d
    }

    fn error(d: &CommandDispatcher, line: &str) -> (String, usize) {
        with(|s, c| {
            let e = d.execute(line, s, c, None).result.expect_err(line);
            (e.key().unwrap().to_string(), e.cursor().unwrap())
        })
    }

    #[test]
    fn reader_errors() {
        let e = |ty, line: &str| error(&one(ty), line);
        assert_eq!(e(ArgumentType::Phrase, "t \"ab"), ("parsing.quote.expected.end".into(), 5));
        assert_eq!(e(ArgumentType::Phrase, "t \"a\\n\""), ("parsing.quote.escape".into(), 5));
        assert_eq!(e(ArgumentType::Bool, "t maybe"), ("parsing.bool.invalid".into(), 2));
        assert_eq!(e(ArgumentType::Bool, "t !"), ("parsing.bool.expected".into(), 2));
        assert_eq!(e(ArgumentType::INTEGER, "t 1.5"), ("parsing.int.invalid".into(), 2));
        assert_eq!(e(ArgumentType::INTEGER, "t 99999999999"), ("parsing.int.invalid".into(), 2));
        assert_eq!(e(ArgumentType::Double { min: 0.0, max: 1.0 }, "t -1"), ("argument.double.low".into(), 2));
    }

    #[test]
    fn selector_errors() {
        let e = |ty, line: &str| error(&one(ty), line);
        assert_eq!(e(ArgumentType::Player, "t @a"), ("argument.player.toomany".into(), 0));
        assert_eq!(e(ArgumentType::Players, "t @"), ("argument.entity.selector.missing".into(), 3));
        assert_eq!(e(ArgumentType::Players, "t @x"), ("argument.entity.selector.unknown".into(), 3));
        assert_eq!(e(ArgumentType::Players, "t @a[tag=x]"), ("command.exception".into(), 4));
        assert_eq!(e(ArgumentType::Players, "t aaaaaaaaaaaaaaaaa"), ("argument.entity.invalid".into(), 2));
        assert_eq!(e(ArgumentType::Players, "t 0-0-0-0-1"), ("argument.player.entities".into(), 0));
    }

    #[test]
    fn literals_win_over_arguments_and_the_best_branch_is_taken() {
        let mut d = CommandDispatcher::default();
        d.register(
            literal("t")
                .then(literal("all").executes(|_| Ok(1)))
                .then(argument("n", ArgumentType::INTEGER).executes(|_| Ok(2)))
                .then(argument("w", ArgumentType::Word).executes(|_| Ok(3)).then(literal("more").executes(|_| Ok(4)))),
        );
        let run = |line: &str| with(|s, c| d.execute(line, s, c, None).result.unwrap());
        assert_eq!([run("t all"), run("t 5"), run("t abc"), run("t 5 more")], [1, 2, 3, 4]);
    }

    #[test]
    fn suggestions_while_typing() {
        let mut d = one(ArgumentType::Players);
        d.register(literal("tea"));
        let at = |line: &str| with(|s, _| d.suggest(line, s));
        assert_eq!(at(""), ["t", "tea"]);
        assert_eq!(at("t"), ["tea"]);
        assert_eq!(at("t @"), ["@a", "@e", "@n", "@p", "@r", "@s"]);
        assert_eq!(at("t pl"), ["Player"]);
        assert!(at("nope x").is_empty());
    }

    #[test]
    fn number_ranges_and_types() {
        let e = |ty, line: &str| error(&one(ty), line);
        let long = ArgumentType::Long { min: 0, max: 5 };
        assert_eq!(e(ArgumentType::Integer { min: 1, max: 5 }, "t 0"), ("argument.integer.low".into(), 2));
        assert_eq!([e(long, "t -1"), e(long, "t 6")], [("argument.long.low".into(), 2), ("argument.long.big".into(), 2)]);
        let float = ArgumentType::Float { min: 0.0, max: 1.0 };
        assert_eq!([e(float, "t -1"), e(float, "t 1.5")], [("argument.float.low".into(), 2), ("argument.float.big".into(), 2)]);
        assert_eq!(e(ArgumentType::Double { min: 0.0, max: 1.0 }, "t 2"), ("argument.double.big".into(), 2));
        let mut d = CommandDispatcher::default();
        d.register(literal("t").then(argument("x", ArgumentType::Float { min: 0.0, max: 9.0 }).executes(|c| {
            assert_eq!(c.get_float("x"), 1.5);
            Ok(7)
        })));
        d.register(literal("w").then(argument("who", ArgumentType::Player).executes(|c| {
            assert_eq!(c.get_player("who")?.name, PLAYER_NAME);
            Ok(8)
        })));
        let run = |line: &str| with(|s, c| d.execute(line, s, c, None).result.unwrap());
        // 单个玩家：选择器只能选出一个的行，名字不分大小写
        assert_eq!([run("t 1.5"), run("w @s"), run("w player")], [7, 8, 8]);
    }

    #[test]
    fn merging_keeps_the_first_requirement() {
        let mut d = CommandDispatcher::default();
        d.register(literal("t").then(literal("x").requires(|s| s.has_permission(PermissionLevel::Admins)).executes(|_| Ok(1))));
        d.register(literal("t").then(literal("x").executes(|_| Ok(2))));
        d.register(literal("b"));
        assert_eq!(d.roots(), ["b", "t"]);
        let p = Player::new(DVec3::ZERO, GameMode::Survival);
        let actor = Actor::new(&p, None);
        let run = |level| {
            let s = CommandSource::new(&actor, level);
            d.execute("t x", &s, &mut Ctx::new(&Void, World::default(), &[], 1, 1), None).result
        };
        assert!(run(PermissionLevel::Gamemasters).is_err());
        assert_eq!(run(PermissionLevel::Admins), Ok(2));
    }

    #[test]
    fn parse_errors_give_two_red_lines() {
        let tr = |key: &str, args: &[String]| format!("<{key}{}>", args.concat());
        let lines = |d: &CommandDispatcher, line: &str| -> Vec<String> {
            let f = with(|s, c| d.execute(line, s, c, None).feedback);
            f.iter().map(|f| if let Feedback::Failure(t) = f { t.render(&tr) } else { panic!("不是红字：{f:?}") }).collect()
        };
        let d = one(ArgumentType::INTEGER);
        assert_eq!(lines(&d, "t x"), ["<parsing.int.expected>", "t x<command.context.here>"]);
        // 出错位置之前最多 10 个字
        let mut d = CommandDispatcher::default();
        d.register(literal("abcdefghijkl").then(argument("x", ArgumentType::INTEGER)));
        assert_eq!(lines(&d, "abcdefghijkl x")[1], "...defghijkl x<command.context.here>");
        // 执行函数自己报的错只有一行
        d.register(literal("e").executes(|_| Err(CommandError::new(Text::literal("不行")))));
        assert_eq!(lines(&d, "e"), ["不行"]);
    }

    #[test]
    fn bad_names_fail_the_start() {
        let m = super::super::ModDef { id: "cmd", deps: &[], init: |r| r.register_commands(|d| d.register(literal("a b"))) };
        let e = super::super::build(&[&m], &super::super::Env::default()).err().expect("名字里有空格");
        assert!(e.contains("cmd") && e.contains("a b"), "{e}");
    }
}
