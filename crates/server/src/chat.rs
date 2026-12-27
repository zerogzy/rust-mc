//! 聊天、命令和补全的包怎么读、怎么写，单人和专用服务器共用（openspec 变更 net-commands，design.md D1、D3、D4）。
//! 照 26.3 `ServerGamePacketListenerImpl.tryHandleChat`、`handleCustomCommandSuggestions`、`Commands.sendCommands`。

use protocol::game::chat::{ClientboundPlayerInfoUpdate, ClientboundSystemChat, PlayerInfoActions, PlayerInfoEntry, ServerboundChat, ServerboundChatCommand};
use protocol::game::commands::{ClientboundCommandSuggestions, ClientboundCommands, CommandNode, CommandNodeStub, CommandSuggestion, ServerboundCommandSuggestion};
use protocol::game::hud::{ClientboundClearTitles, ClientboundSetActionBarText, ClientboundSetSubtitleText, ClientboundSetTitleText, ClientboundSetTitlesAnimation};
use protocol::game::login::{ClientCommandAction, ServerboundClientCommand};
use protocol::game::player::ServerboundPlayerAbilities;
use protocol::{AnyPacket, Component, GameProfile, Received};
use sim::commands::TitleCmd;
use sim::commands::share::{SharedArg, SharedNode, SharedTree};
use sim::hooks::command::{ChatFormatting, Feedback, Text};
use std::borrow::Cow;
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
    match text {
        Text::Literal(s) => Component::literal(s.clone()),
        Text::Translatable { key, args } => Component::translatable_with(key, args.clone()),
        Text::TranslatableWith { key, args } => Component::translatable_with(key, args.iter().map(component)),
        Text::Joined(parts) => parts.iter().map(component).reduce(Component::append).unwrap_or_else(|| Component::literal("")),
        Text::Styled { color, text } => component(text).with_color(color.rgb()),
        Text::ItemName(stack) => match sim::item::title_text(stack.title) {
            // 注册表不记是不是方块物品，都发 `item.`，客户端没有这一条时改查 `block.`（design.md D3）
            "" => {
                let (ns, path) = stack.name().split_once(':').unwrap_or(("minecraft", stack.name()));
                Component::Translatable { key: Cow::Owned(format!("item.{ns}.{}", path.replace('/', "."))), args: Vec::new() }
            }
            title => Component::literal(title),
        },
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

/// 权威一侧已经写成字的一行，颜色是 0xAARRGGBB；白的不写颜色。
pub fn line(text: String, color: u32) -> Component {
    let c = Component::literal(text);
    if color == game::command::WHITE { c } else { c.with_color(color & 0xFF_FFFF) }
}

pub fn system(content: Component) -> ClientboundSystemChat {
    ClientboundSystemChat { content, overlay: false }
}

/// 照 `TitleCommand`。
pub fn title(t: TitleCmd) -> AnyPacket {
    let text = |s: String, color: Option<u32>| match color {
        Some(c) => Component::literal(s).with_color(c),
        None => Component::literal(s),
    };
    match t {
        TitleCmd::Title(s, c) => Arc::new(ClientboundSetTitleText { text: text(s, c) }),
        TitleCmd::Subtitle(s, c) => Arc::new(ClientboundSetSubtitleText { text: text(s, c) }),
        TitleCmd::Actionbar(s, c) => Arc::new(ClientboundSetActionBarText { text: text(s, c) }),
        TitleCmd::Times(fade_in, stay, fade_out) => Arc::new(ClientboundSetTitlesAnimation { fade_in, stay, fade_out }),
        TitleCmd::Clear => Arc::new(ClientboundClearTitles { reset_times: false }),
        TitleCmd::Reset => Arc::new(ClientboundClearTitles { reset_times: true }),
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
        assert_eq!(line("x".into(), 0xFFFF_FFFF), Component::literal("x"));
        assert_eq!(line("x".into(), 0xFF12_3456).color(), Some(0x12_3456));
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
