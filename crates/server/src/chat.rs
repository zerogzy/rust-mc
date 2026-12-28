//! 聊天、命令和补全的包怎么读、怎么写，单人和专用服务器共用（openspec 变更 net-commands，design.md D1、D3、D4）。
//! 照 26.3 `ServerGamePacketListenerImpl.tryHandleChat`、`handleCustomCommandSuggestions`、`Commands.sendCommands`。

use protocol::game::chat::{ClientboundPlayerInfoUpdate, ClientboundSystemChat, PlayerInfoActions, PlayerInfoEntry, ServerboundChat, ServerboundChatCommand};
use protocol::game::commands::{ClientboundCommandSuggestions, ClientboundCommands, CommandNode, CommandNodeStub, CommandSuggestion, ServerboundCommandSuggestion};
use protocol::game::hud::{ClientboundClearTitles, ClientboundSetActionBarText, ClientboundSetSubtitleText, ClientboundSetTitleText, ClientboundSetTitlesAnimation};
use protocol::game::login::{ClientCommandAction, ServerboundClientCommand};
use protocol::game::player::{PlayerCommandAction, ServerboundPlayerAbilities, ServerboundPlayerCommand};
use game::Out;
use protocol::{AnyPacket, Component, GameProfile, MAX_DEPTH, Received, Style};
use sim::commands::Titled;
use sim::commands::share::{SharedArg, SharedNode, SharedTree};
use sim::hooks::command::{ChatFormatting, Feedback, Text};
use sim::text::{fill, item_key};
use sim::uses::Arg;
use std::sync::Arc;
use world::id::Identifier;

/// 玩家发来、要按先后办的：聊天栏的和动手的。
#[derive(Clone, Debug)]
pub enum Request {
    Chat(String),
    /// 不带 `/`。
    Command(String),
    /// 问命令写到这里能接什么。`command` 是输入框里光标前的全部，带 `/`。
    Suggestions { id: i32, command: String },
    /// 一个动作（[`crate::play`]）。带序号的办完要确认。
    Action { action: game::Action, sequence: Option<i32> },
    /// 转到这个朝向，后面的动作按它算。
    Look { y_rot: f32, x_rot: f32 },
    /// 下一次攻击时画面上的生物在第几刻。
    Aimed(f64),
    /// 没有要做的，只确认序号。
    Ack(i32),
    /// 死亡界面上点了重生。
    Respawn,
    /// 自己开始飞、落下来。
    Fly(bool),
    /// 床上点了起床。
    GetUp,
}

impl Request {
    /// 不是这一类的包返回 None；里面有不允许的字符时是断开的原因。
    pub fn read(packet: &Received) -> Option<Result<Request, Component>> {
        let (text, request) = if let Some(p) = packet.get::<ServerboundChat>() {
            (&p.message, Request::Chat(p.message.clone()))
        } else if let Some(p) = packet.get::<ServerboundChatCommand>() {
            (&p.command, Request::Command(p.command.clone()))
        } else if let Some(p) = packet.get::<ServerboundClientCommand>() {
            return (p.action == ClientCommandAction::PerformRespawn).then_some(Ok(Request::Respawn));
        } else if let Some(p) = packet.get::<ServerboundPlayerAbilities>() {
            return Some(Ok(Request::Fly(p.is_flying)));
        } else if let Some(p) = packet.get::<ServerboundPlayerCommand>() {
            // 别的几种归走路（`sync::walk`）
            return (p.action == PlayerCommandAction::StopSleeping).then_some(Ok(Request::GetUp));
        } else {
            let p = packet.get::<ServerboundCommandSuggestion>()?;
            // 这个不查，同原版：它不会给别人看
            return Some(Ok(Request::Suggestions { id: p.id, command: p.command.clone() }));
        };
        Some(if text.chars().all(is_allowed_chat_character) { Ok(request) } else { Err(Component::translatable("multiplayer.disconnect.illegal_characters")) })
    }
}

/// 照 `StringUtil.isAllowedChatCharacter`。
pub fn is_allowed_chat_character(c: char) -> bool {
    c != '§' && c >= ' ' && c != '\x7f'
}

/// 发给客户端的写法，语言键留给客户端翻译。
pub fn component(text: &Text) -> Component {
    fn at(text: &Text, depth: u32) -> Component {
        // 收的一方只认 MAX_DEPTH 层，再里面的写成原文；外面可能还要套一层颜色，多留一层
        if depth + 2 >= MAX_DEPTH {
            return Component::literal(text.render(&|key, args| fill(key.to_string(), args)));
        }
        let inner = |t: &Text| at(t, depth + 1);
        match text {
            Text::Literal(s) => Component::literal(s.clone()),
            Text::Translatable { key, args } => Component::Translatable { key: key.clone(), args: args.iter().map(|s| inner(&Text::from(s))).collect() },
            Text::TranslatableWith { key, args } => Component::Translatable { key: key.clone(), args: args.iter().map(inner).collect() },
            Text::Joined(parts) if parts.is_empty() => Component::literal(""),
            Text::Joined(parts) => Component::Compound(parts.iter().map(inner).collect()),
            Text::Styled { style: s, text } => inner(text).with_style(Style {
                color: s.color,
                bold: s.bold,
                italic: s.italic,
                underlined: s.underlined,
                strikethrough: s.strikethrough,
                obfuscated: s.obfuscated,
            }),
            Text::OrElse { text, fallback } => Component::OrElse { text: Box::new(inner(text)), fallback: fallback.clone() },
            // 注册表不记是不是方块物品，都发 `item.`，客户端没有这一条时改查 `block.`（net-commands design.md D3）
            Text::ItemName(stack) => at(&sim::components::name_text(stack).unwrap_or_else(|| Text::key(item_key("item", stack.name()))), depth),
        }
    }
    at(text, 0)
}

/// [`component`] 的反面，客户端用。
pub fn text(c: &Component) -> Text {
    match c {
        Component::Literal(s) => Text::literal(s.clone()),
        Component::Translatable { key, args } => Text::with(key.clone(), args.iter().map(text).collect()),
        Component::Compound(parts) => Text::Joined(parts.iter().map(text).collect()),
        Component::Styled { style: s, text: t } => Text::Styled {
            style: sim::text::Style {
                color: s.color,
                bold: s.bold,
                italic: s.italic,
                underlined: s.underlined,
                strikethrough: s.strikethrough,
                obfuscated: s.obfuscated,
            },
            text: Box::new(text(t)),
        },
        Component::OrElse { text: t, fallback } => Text::OrElse { text: Box::new(text(t)), fallback: fallback.clone() },
    }
}

/// 命令的反馈：失败的是红的（`CommandSourceStack.sendFailure`），字自己有颜色时用自己的。
pub fn feedback(f: &Feedback) -> Component {
    match f {
        Feedback::Success(t) => component(t),
        Feedback::Failure(t) if t.outer_color().is_some() => component(t),
        Feedback::Failure(t) => component(t).with_color(ChatFormatting::Red.rgb()),
    }
}

pub fn system(content: Component) -> ClientboundSystemChat {
    ClientboundSystemChat { content, overlay: false }
}

/// 照 `TitleCommand`。
pub fn title(t: &Titled) -> AnyPacket {
    match t {
        Titled::Title(t) => Arc::new(ClientboundSetTitleText { text: component(t) }),
        Titled::Subtitle(t) => Arc::new(ClientboundSetSubtitleText { text: component(t) }),
        Titled::Actionbar(t) => Arc::new(ClientboundSetActionBarText { text: component(t) }),
        &Titled::Times(fade_in, stay, fade_out) => Arc::new(ClientboundSetTitlesAnimation { fade_in, stay, fade_out }),
        Titled::Clear => Arc::new(ClientboundClearTitles { reset_times: false }),
        Titled::Reset => Arc::new(ClientboundClearTitles { reset_times: true }),
    }
}

/// 快捷栏上方的一句提示；不是提示的返回 None。
pub fn hint(out: &Out) -> Option<Text> {
    let arg = |a: &Arg| match a {
        Arg::Item(id) => world::blocks::reg().item_of(*id).map_or_else(Text::default, |it| Text::key(item_key("item", it.name))),
        Arg::Num(n) => Text::from(*n),
        Arg::Tenths(n) => Text::Literal(format!("{}.{}", n / 10, n % 10)),
        Arg::Key(k) => Text::key(*k),
        Arg::Text(s) => Text::from(s),
    };
    match out {
        Out::Say(key, args) => Some(Text::with(*key, args.iter().map(arg).collect())),
        // `@` 开头的是语言键
        Out::Note(key, args) => Some(Text::with(*key, args.iter().map(|a| a.strip_prefix('@').map_or_else(|| Text::from(a), |k| Text::key(k.to_string()))).collect())),
        _ => None,
    }
}

/// 回答一次补全：`command` 里最后一个空格后面那个词换成 `list` 里的一个。
pub fn suggestions(id: i32, command: &str, list: Vec<String>) -> ClientboundCommandSuggestions {
    let n = command.chars().count();
    // 没有空格时从 `/` 后面起
    let start = command.chars().rev().position(|c| c == ' ').map_or(n.min(1), |word| n - word);
    let suggestions = list.into_iter().map(|text| CommandSuggestion { text, tooltip: None }).collect();
    ClientboundCommandSuggestions { id, start: start as i32, length: (n - start) as i32, suggestions }
}

/// 新来的人进玩家列表。
pub fn joined(entries: Vec<PlayerInfoEntry>) -> ClientboundPlayerInfoUpdate {
    ClientboundPlayerInfoUpdate { actions: PlayerInfoActions::ALL, entries }
}

/// 玩家列表里的一项。
pub fn player_info(profile: &GameProfile, latency: u32) -> PlayerInfoEntry {
    PlayerInfoEntry { profile: Some(profile.clone()), listed: true, latency: latency as i32, ..PlayerInfoEntry::new(profile.id) }
}

/// 命令树换成包。
pub fn commands(tree: SharedTree) -> ClientboundCommands {
    let entry = |(i, n): (usize, SharedNode)| {
        let stub = match n.arg {
            _ if i == tree.root as usize => CommandNodeStub::Root,
            None => CommandNodeStub::Literal { id: n.name },
            // 名字都是写死的，解析不了就是写错了；当成一个词，不让一个参数毁掉整棵树
            Some(a) => CommandNodeStub::Argument {
                id: n.name,
                argument_type: Identifier::try_parse(&a.ty).unwrap_or_else(|| Identifier::parse("minecraft:unknown").expect("写死的名字")),
                properties: a.properties.into(),
                suggestion_id: a.suggestions.as_deref().and_then(Identifier::try_parse),
            },
        };
        CommandNode { stub, executable: n.executable, restricted: n.restricted, redirect: n.redirect, children: n.children }
    };
    ClientboundCommands { root_index: tree.root, entries: tree.nodes.into_iter().enumerate().map(entry).collect() }
}

/// [`commands`] 的反面，客户端用。
pub fn command_tree(packet: &ClientboundCommands) -> SharedTree {
    let node = |e: &CommandNode| {
        let (name, arg) = match &e.stub {
            CommandNodeStub::Root => (String::new(), None),
            CommandNodeStub::Literal { id } => (id.clone(), None),
            CommandNodeStub::Argument { id, argument_type, properties, suggestion_id } => {
                let arg = SharedArg { ty: argument_type.to_string(), properties: properties.to_vec(), suggestions: suggestion_id.map(|s| s.to_string()) };
                (id.clone(), Some(arg))
            }
        };
        SharedNode { name, arg, executable: e.executable, restricted: e.restricted, redirect: e.redirect, children: e.children.clone() }
    };
    SharedTree { nodes: packet.entries.iter().map(node).collect(), root: packet.root_index }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_replace_the_last_word() {
        let at = |s: &str| {
            let p = suggestions(1, s, vec![]);
            (p.start, p.length)
        };
        assert_eq!(at("/datapack enable "), (17, 0));
        assert_eq!(at("/datapack en"), (10, 2));
        assert_eq!(at("/da"), (1, 2));
        assert_eq!(at("/"), (1, 0));
        assert_eq!(at(""), (0, 0));
        // 按字数，不按字节
        assert_eq!(at("/me 你好 啊"), (7, 1));
    }

    #[test]
    fn failures_are_red_unless_colored() {
        let red = Some(0xFF5555);
        let t = Text::translatable("k", &["a"]);
        assert_eq!(feedback(&Feedback::Success(t.clone())), Component::translatable_with("k", ["a"]));
        assert_eq!(feedback(&Feedback::Failure(t.clone())).color(), red);
        let gold = t.color(ChatFormatting::Gold);
        assert_eq!(feedback(&Feedback::Failure(gold.clone())).color(), Some(0xFFAA00));
        assert_eq!(feedback(&Feedback::Success(gold)).color(), Some(0xFFAA00));
        assert_eq!(component(&Text::literal("x")), Component::literal("x"));
        assert_eq!(component(&Text::literal("x").tinted(Some(0x12_3456))).color(), Some(0x12_3456));
    }

    #[test]
    fn text_survives_the_trip() {
        let style = sim::text::Style { color: Some(1), bold: Some(true), italic: Some(false), ..Default::default() };
        let parts = Text::Joined(vec![Text::literal("a").styled(style), Text::with("k", vec![Text::key("b"), "c".into()])]);
        let t = Text::OrElse { text: Box::new(Text::with("top", vec![parts])), fallback: "%s".into() };
        assert_eq!(text(&component(&t)), t);
    }

    /// 套得太深的，收的一方也读得了：里面的写成原文。
    #[test]
    fn deep_text_is_cut_to_what_the_client_reads() {
        fn depth(c: &Component) -> u32 {
            let inner = match c {
                Component::Literal(_) => return 1,
                Component::Translatable { args, .. } => args.iter().map(depth).max(),
                Component::Compound(parts) => parts.iter().map(depth).max(),
                Component::Styled { text, .. } | Component::OrElse { text, .. } => Some(depth(text)),
            };
            1 + inner.unwrap_or(0)
        }
        let deep = (0..40).fold(Text::literal("芯"), |t, _| Text::with("k %s", vec![t]));
        let c = feedback(&Feedback::Failure(deep.clone()));
        assert!(depth(&c) <= MAX_DEPTH, "{}", depth(&c));
        let tr = |key: &str, args: &[String]| fill(key.to_string(), args);
        assert_eq!(text(&c).render(&tr), deep.render(&tr), "字一个不少");
    }

    /// 整棵树换成包再换回来不变，而且包能编码。
    #[test]
    fn the_whole_tree_round_trips() {
        let engine = sim::commands::Commands::new(None, &sim::hooks::Hooks::default());
        let mut tree = SharedTree::default();
        engine.share(sim::hooks::command::PermissionLevel::Owners, &|_| true, &mut tree);
        assert!(tree.nodes.len() > 500, "前提：树是完整的");
        let packet = commands(tree.clone());
        assert_eq!(command_tree(&packet), tree);
        let protocols = protocol::Protocols::game(Arc::default()).unwrap();
        let info = protocols.get(protocol::ConnectionProtocol::Play, protocol::PacketFlow::Clientbound).bind(None);
        let bytes = info.encode(&packet).unwrap();
        assert_eq!(info.decode(&bytes).unwrap().get::<ClientboundCommands>(), Some(&packet));
    }
}
