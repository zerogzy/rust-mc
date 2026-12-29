//! 命令树和补全、难度、规则、刻速、游戏模式、转服、对话框、带身份的聊天。
//!
//! 和原版不一样的地方：
//! - 命令参数类型写名字（`minecraft:entity`），不写编号：参数类型不在同步的注册表里。它的参数是一段字节，协议层不看内容。
//! - `ClientboundPlayerChat` 没有签名、`salt`、已读列表和过滤掩码（引擎不做聊天签名）。
//! - 聊天类型只有 `chat_type` 注册表里的编号，不能内联。

use net::Bytes;
use world::id::Identifier;

use super::testing::{Sample, c2s, s2c};
use super::types::*;
use super::{AddGamePacket, GamePacket};
use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use crate::uuid::Uuid;

const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);
const CHAT: PacketSpec = PacketSpec::on(PacketChannel::Chat);
const ACTION: PacketSpec = PacketSpec::on(PacketChannel::PlayerAction);
const CONTROL: PacketSpec = PacketSpec::on(PacketChannel::Control);

/// 一棵命令树最多多少个节点，一个节点最多多少个子节点。
pub const MAX_COMMAND_NODES: usize = 65536;
/// 一棵命令树的子节点加起来最多多少个。
pub const MAX_COMMAND_EDGES: usize = 1 << 20;
/// 一个参数类型的参数最多多少字节。
pub const MAX_ARGUMENT_PROPERTIES: usize = 4096;
/// 一次最多多少条补全。
pub const MAX_SUGGESTIONS: usize = 65536;
/// 要补全的命令最长多少个字符，照 `ServerboundCommandSuggestionPacket`。
pub const MAX_SUGGESTION_COMMAND: usize = 32500;
/// 一个包最多多少条游戏规则。
pub const MAX_GAME_RULES: usize = 4096;
/// 照 `ServerboundCustomClickActionPacket.UNTRUSTED_TAG_CODEC`。
pub const MAX_CLICK_PAYLOAD: usize = 65536;
/// 照 `SignedMessageBody.Packed`。
const MAX_CHAT_CONTENT: usize = 256;

// ---------- 命令树 ----------

/// 节点的种类，照 `ClientboundCommandsPacket.NodeStub`。
#[derive(Clone, Debug, PartialEq)]
pub enum CommandNodeStub {
    Root,
    Literal {
        id: String,
    },
    Argument {
        id: String,
        /// `command_argument_type` 里的名字，比如 `brigadier:integer`。
        argument_type: Identifier,
        /// 参数类型自己的参数（整数的上下限等），由用的那一侧编。
        properties: Bytes,
        /// 补全从哪来，比如 `minecraft:ask_server`；空着用参数类型自己的。
        suggestion_id: Option<Identifier>,
    },
}

/// 照 `ClientboundCommandsPacket.Entry`。下标都是 [`ClientboundCommands::entries`] 里的。
#[derive(Clone, Debug, PartialEq)]
pub struct CommandNode {
    pub stub: CommandNodeStub,
    /// 命令写到这里就能执行。
    pub executable: bool,
    /// 要权限才能用。
    pub restricted: bool,
    /// 后面接着按哪个节点解析。
    pub redirect: Option<u32>,
    pub children: Vec<u32>,
}

impl CommandNode {
    // 第一个字节，照原版：低两位是种类，其余是标志。
    const MASK_TYPE: u8 = 3;
    const TYPE_ROOT: u8 = 0;
    const TYPE_LITERAL: u8 = 1;
    const TYPE_ARGUMENT: u8 = 2;
    const FLAG_EXECUTABLE: u8 = 4;
    const FLAG_REDIRECT: u8 = 8;
    const FLAG_CUSTOM_SUGGESTIONS: u8 = 16;
    const FLAG_RESTRICTED: u8 = 32;

    fn flags(&self) -> u8 {
        let (ty, suggestions) = match &self.stub {
            CommandNodeStub::Root => (Self::TYPE_ROOT, false),
            CommandNodeStub::Literal { .. } => (Self::TYPE_LITERAL, false),
            CommandNodeStub::Argument { suggestion_id, .. } => (Self::TYPE_ARGUMENT, suggestion_id.is_some()),
        };
        let flag = |on: bool, bit: u8| if on { bit } else { 0 };
        ty | flag(self.executable, Self::FLAG_EXECUTABLE)
            | flag(self.redirect.is_some(), Self::FLAG_REDIRECT)
            | flag(suggestions, Self::FLAG_CUSTOM_SUGGESTIONS)
            | flag(self.restricted, Self::FLAG_RESTRICTED)
    }

    fn encode(&self, o: &mut FriendlyByteBuf) -> Result<(), CodecError> {
        o.write_byte(self.flags());
        o.write_count(self.children.len())?;
        self.children.iter().for_each(|c| o.write_var_int(*c as i32));
        if let Some(redirect) = self.redirect {
            o.write_var_int(redirect as i32);
        }
        match &self.stub {
            CommandNodeStub::Root => Ok(()),
            CommandNodeStub::Literal { id } => o.write_utf(id),
            CommandNodeStub::Argument { id, argument_type, properties, suggestion_id } => {
                o.write_utf(id)?;
                o.write_identifier(*argument_type)?;
                bytes(MAX_ARGUMENT_PROPERTIES).encode(o, properties)?;
                suggestion_id.map_or(Ok(()), |s| o.write_identifier(s))
            }
        }
    }

    /// `edges` 是整棵树还能有多少个子节点。
    fn decode(i: &mut ByteReader, edges: usize) -> Result<CommandNode, CodecError> {
        let flags = i.read_byte()?;
        let known = Self::MASK_TYPE
            | Self::FLAG_EXECUTABLE
            | Self::FLAG_REDIRECT
            | Self::FLAG_CUSTOM_SUGGESTIONS
            | Self::FLAG_RESTRICTED;
        if flags & !known != 0 {
            return Err(CodecError(format!("命令节点的标志 {flags:#x} 超出了 {known:#x}")));
        }
        let ty = flags & Self::MASK_TYPE;
        let suggestions = flags & Self::FLAG_CUSTOM_SUGGESTIONS != 0;
        if suggestions && ty != Self::TYPE_ARGUMENT {
            return Err(CodecError::new("不是参数的命令节点带了补全来源"));
        }

        let n = i.read_count_max(MAX_COMMAND_NODES.min(edges))?;
        let mut children = Vec::with_capacity(n);
        for _ in 0..n {
            children.push(VAR_U32.decode(i)?);
        }
        let redirect = if flags & Self::FLAG_REDIRECT != 0 { Some(VAR_U32.decode(i)?) } else { None };
        let stub = match ty {
            Self::TYPE_ROOT => CommandNodeStub::Root,
            Self::TYPE_LITERAL => CommandNodeStub::Literal { id: i.read_utf()? },
            Self::TYPE_ARGUMENT => CommandNodeStub::Argument {
                id: i.read_utf()?,
                argument_type: i.read_identifier()?,
                properties: bytes(MAX_ARGUMENT_PROPERTIES).decode(i)?,
                suggestion_id: if suggestions { Some(i.read_identifier()?) } else { None },
            },
            n => return no_variant("CommandNodeStub", n as i32),
        };
        Ok(CommandNode {
            stub,
            executable: flags & Self::FLAG_EXECUTABLE != 0,
            restricted: flags & Self::FLAG_RESTRICTED != 0,
            redirect,
            children,
        })
    }
}

/// 这个玩家能用的全部命令，客户端拿它上色和补全。照 `ClientboundCommandsPacket`。
///
/// 父子可以有几万层，用的那一侧不要递归着建。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundCommands {
    pub entries: Vec<CommandNode>,
    pub root_index: u32,
}

impl ClientboundCommands {
    /// 这棵树能不能建出来。编码和解码都查，服务端造错了自己先知道。
    ///
    /// 环照原版 `validateEntries` 分两遍查：重定向自己不成环，父子自己不成环。两种混着的环是正常的，
    /// `execute run` 就重定向回根。
    fn validate(&self) -> Result<(), CodecError> {
        let n = self.entries.len();
        if n > MAX_COMMAND_NODES {
            return Err(CodecError(format!("命令树有 {n} 个节点，最多 {MAX_COMMAND_NODES}")));
        }
        let edges: usize = self.entries.iter().map(|e| e.children.len()).sum();
        if edges > MAX_COMMAND_EDGES || self.entries.iter().any(|e| e.children.len() > MAX_COMMAND_NODES) {
            return Err(CodecError(format!("命令树的子节点太多：一共 {edges} 个")));
        }
        let outside = |i: &&u32| **i as usize >= n;
        if let Some(i) = self.entries.iter().flat_map(|e| e.children.iter().chain(&e.redirect)).find(outside) {
            return Err(CodecError(format!("命令树有 {n} 个节点，没有第 {i} 个")));
        }
        match self.entries.get(self.root_index as usize) {
            None => return Err(CodecError(format!("命令树有 {n} 个节点，根却是第 {} 个", self.root_index))),
            Some(root) if root.stub != CommandNodeStub::Root => return Err(CodecError::new("命令树的根不是根节点")),
            Some(_) => {}
        }
        if !acyclic(&self.entries, |e| e.redirect.as_slice()) {
            return Err(CodecError::new("命令树的重定向成环"));
        }
        if !acyclic(&self.entries, |e| &e.children) {
            return Err(CodecError::new("命令树的父子成环"));
        }
        Ok(())
    }
}

/// 拓扑排序，全排得出来就没有环。`next` 给的下标要都在表里。
fn acyclic(entries: &[CommandNode], next: impl Fn(&CommandNode) -> &[u32]) -> bool {
    let mut incoming = vec![0u32; entries.len()];
    for e in entries {
        next(e).iter().for_each(|&i| incoming[i as usize] += 1);
    }
    let mut ready: Vec<usize> = (0..entries.len()).filter(|&i| incoming[i] == 0).collect();
    let mut done = 0;
    while let Some(i) = ready.pop() {
        done += 1;
        for &to in next(&entries[i]) {
            let to = to as usize;
            incoming[to] -= 1;
            if incoming[to] == 0 {
                ready.push(to);
            }
        }
    }
    done == entries.len()
}

impl GamePacket for ClientboundCommands {
    const ID: &'static str = "minecraft:commands";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                v.validate()?;
                o.write_count(v.entries.len())?;
                v.entries.iter().try_for_each(|e| e.encode(o))?;
                VAR_U32.encode(o, &v.root_index)
            },
            |i| {
                let n = i.read_count_max(MAX_COMMAND_NODES)?;
                let mut entries = Vec::with_capacity(n);
                let mut edges = MAX_COMMAND_EDGES;
                for _ in 0..n {
                    let e = CommandNode::decode(i, edges)?;
                    edges -= e.children.len();
                    entries.push(e);
                }
                let tree = ClientboundCommands { entries, root_index: VAR_U32.decode(i)? };
                tree.validate()?;
                Ok(tree)
            },
        )
    }

    fn size_hint(&self) -> usize {
        let node = |e: &CommandNode| {
            let stub = match &e.stub {
                CommandNodeStub::Root => 0,
                CommandNodeStub::Literal { id } => id.len(),
                CommandNodeStub::Argument { id, properties, suggestion_id, .. } => {
                    24 + id.len() + properties.len() + suggestion_id.map_or(0, |s| s.as_str().len())
                }
            };
            6 + e.children.len() * 3 + stub
        };
        16 + self.entries.iter().map(node).sum::<usize>()
    }
}

// ---------- 补全 ----------

wire_struct! {
    /// 照 `ClientboundCommandSuggestionsPacket.Entry`。
    CommandSuggestion / command_suggestion {
        text: String = STRING_UTF8,
        tooltip: Option<Component> = optional(COMPONENT),
    }
}

game_packet! {
    /// 回答一次 [`ServerboundCommandSuggestion`]：把命令里 `start` 起的 `length` 个字符换成其中一条。
    "minecraft:command_suggestions" ClientboundCommandSuggestions {
        id: i32 = VAR_INT,
        start: i32 = VAR_INT,
        length: i32 = VAR_INT,
        suggestions: Vec<CommandSuggestion> = list_max(command_suggestion(), MAX_SUGGESTIONS),
    }
    size(p) { 16 + p.suggestions.iter().map(|s| 4 + s.text.len() + s.tooltip.as_ref().map_or(0, |_| 32)).sum::<usize>() }
}

game_packet! {
    /// 命令写到这里，后面能接什么。带开头的 `/`。
    "minecraft:command_suggestion" ServerboundCommandSuggestion {
        /// 回答里原样带回来。
        id: i32 = VAR_INT,
        command: String = string_utf8(MAX_SUGGESTION_COMMAND),
    }
}

wire_enum! {
    /// 照 `ClientboundCustomChatCompletionsPacket.Action`。
    ChatCompletionsAction / ChatCompletionsActionCodec { Add, Remove, Set }
}

game_packet! {
    /// 聊天时除了玩家名还能补全哪些词。
    "minecraft:custom_chat_completions" ClientboundCustomChatCompletions {
        action: ChatCompletionsAction = ChatCompletionsActionCodec,
        entries: Vec<String> = list_max(STRING_UTF8, MAX_SUGGESTIONS),
    }
    size(p) { 16 + p.entries.iter().map(|e| 3 + e.len()).sum::<usize>() }
}

// ---------- 难度、规则、刻速、游戏模式 ----------

game_packet! {
    "minecraft:change_difficulty" ClientboundChangeDifficulty {
        difficulty: Difficulty = DIFFICULTY,
        locked: bool = BOOL,
    }
}

game_packet! {
    "minecraft:change_difficulty" ServerboundChangeDifficulty {
        difficulty: Difficulty = DIFFICULTY,
    }
}

game_packet! {
    "minecraft:lock_difficulty" ServerboundLockDifficulty {
        locked: bool = BOOL,
    }
}

wire_struct! {
    /// 照 `ServerboundSetGameRulePacket.Entry`。
    GameRuleEntry / game_rule_entry {
        /// `game_rule` 注册表里的名字。
        game_rule_key: Identifier = IDENTIFIER,
        /// 写成字符串的值。
        value: String = STRING_UTF8,
    }
}

game_packet! {
    /// 全部规则现在的值，客户端打开规则界面时要的。原版是一张表，这里按次序列出来。
    "minecraft:game_rule_values" ClientboundGameRuleValues {
        values: Vec<GameRuleEntry> = list_max(game_rule_entry(), MAX_GAME_RULES),
    }
    size(p) { 16 + p.values.iter().map(|e| 40 + e.value.len()).sum::<usize>() }
}

game_packet! {
    "minecraft:set_game_rule" ServerboundSetGameRule {
        entries: Vec<GameRuleEntry> = list_max(game_rule_entry(), MAX_GAME_RULES),
    }
    size(p) { 16 + p.entries.iter().map(|e| 40 + e.value.len()).sum::<usize>() }
}

game_packet! {
    /// 每秒多少刻，是不是冻住了。
    "minecraft:ticking_state" ClientboundTickingState {
        tick_rate: f32 = FLOAT,
        is_frozen: bool = BOOL,
    }
}

game_packet! {
    /// 冻住时再走几刻。
    "minecraft:ticking_step" ClientboundTickingStep {
        tick_steps: i32 = VAR_INT,
    }
}

game_packet! {
    /// 游戏模式切换界面（F3+F4）选了一个。
    "minecraft:change_game_mode" ServerboundChangeGameMode {
        mode: GameType = GAME_TYPE,
    }
}

// ---------- 转服、对话框 ----------

game_packet! {
    /// 断开这里，去连另一台服务器。
    "minecraft:transfer" ClientboundTransfer {
        host: String = STRING_UTF8,
        port: i32 = VAR_INT,
    }
}

/// 照 `Holder<Dialog>`。
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    /// 数据包里注册过的。
    Registered(Identifier),
    /// 直接给的定义，协议层不看内容。
    Inline(Bytes),
}

fn dialog() -> impl StreamCodec<Value = Dialog> {
    either(IDENTIFIER, DATA).map(
        |v| match v {
            Either::Left(id) => Dialog::Registered(id),
            Either::Right(data) => Dialog::Inline(data),
        },
        |v: &Dialog| match v {
            Dialog::Registered(id) => Either::Left(*id),
            Dialog::Inline(data) => Either::Right(data.clone()),
        },
    )
}

game_packet! {
    "minecraft:show_dialog" ClientboundShowDialog {
        dialog: Dialog = dialog(),
    }
    size(p) { 64 + if let Dialog::Inline(data) = &p.dialog { data.len() } else { 0 } }
}

game_packet! {
    "minecraft:clear_dialog" ClientboundClearDialog {}
}

wire_struct! {
    DialogEntry / dialog_entry {
        id: Identifier = IDENTIFIER,
        data: Bytes = DATA,
    }
}

wire_struct! {
    DialogTag / dialog_tag {
        id: Identifier = IDENTIFIER,
        /// 在 [`ClientboundDialogs::entries`] 里的第几个。
        members: Vec<u32> = list(VAR_U32),
    }
}

game_packet! {
    /// 换掉整个 `dialog` 注册表和它的标签（openspec 变更 net-dialogs-camera design.md D2）。原版只在配置阶段给，
    /// 单人的内存连接进游戏阶段时世界还没打开，我们的 `/reload` 又会重读对话框。
    "rmc:dialogs" ClientboundDialogs {
        entries: Vec<DialogEntry> = list(dialog_entry()),
        tags: Vec<DialogTag> = list(dialog_tag()),
    }
    size(p) { 64 + p.entries.iter().map(|e| 64 + e.data.len()).sum::<usize>() + p.tags.iter().map(|t| 64 + t.members.len() * 5).sum::<usize>() }
}

wire_struct! {
    EnchantmentEntry / enchantment_entry {
        id: Identifier = IDENTIFIER,
        data: Bytes = DATA,
    }
}

wire_struct! {
    EnchantmentTag / enchantment_tag {
        id: Identifier = IDENTIFIER,
        /// 在 [`ClientboundEnchantments::entries`] 里的第几个。
        members: Vec<u32> = list(VAR_U32),
    }
}

game_packet! {
    /// 换掉整个 `enchantment` 注册表和它的标签（openspec 变更 vanilla-extra-enchantments design.md D3）。为什么要有同 [`ClientboundDialogs`]。
    "rmc:enchantments" ClientboundEnchantments {
        entries: Vec<EnchantmentEntry> = list(enchantment_entry()),
        tags: Vec<EnchantmentTag> = list(enchantment_tag()),
    }
    size(p) { 64 + p.entries.iter().map(|e| 64 + e.data.len()).sum::<usize>() + p.tags.iter().map(|t| 64 + t.members.len() * 5).sum::<usize>() }
}

game_packet! {
    /// 点了文字或对话框里的自定义动作。
    "minecraft:custom_click_action" ServerboundCustomClickAction {
        id: Identifier = IDENTIFIER,
        /// 客户端给的 NBT。原版解它时限 32768 的额度、16 层，用的那一侧要照着限。
        payload: Option<Bytes> = optional(bytes(MAX_CLICK_PAYLOAD)),
    }
    size(p) { 64 + p.payload.as_ref().map_or(0, |d| d.len()) }
}

// ---------- 聊天 ----------

wire_struct! {
    /// 照 `ChatType.Bound`：按哪种样子写，谁说的，对谁说的。
    ChatTypeBound / chat_type_bound {
        /// `chat_type` 注册表里的编号。
        chat_type: u32 = VAR_U32,
        name: Component = COMPONENT,
        target_name: Option<Component> = optional(COMPONENT),
    }
}

game_packet! {
    /// 不是玩家说的，但是照玩家说话的样子写（控制台的 `/say`）。
    "minecraft:disguised_chat" ClientboundDisguisedChat {
        message: Component = COMPONENT,
        chat_type: ChatTypeBound = chat_type_bound(),
    }
}

wire_struct! {
    /// 照 `SignedMessageBody.Packed`，去掉 `salt` 和 `lastSeen`。
    MessageBody / message_body {
        content: String = string_utf8(MAX_CHAT_CONTENT),
        /// 毫秒，1970 年起。
        time_stamp: i64 = LONG,
    }
}

game_packet! {
    /// 一个玩家说的话。
    "minecraft:player_chat" ClientboundPlayerChat {
        /// 发给这个客户端的第几条。
        global_index: i32 = VAR_INT,
        sender: Uuid = UUID,
        /// 这个玩家说的第几条。
        index: i32 = VAR_INT,
        body: MessageBody = message_body(),
        /// 服务端改写过的内容，有就显示它。
        unsigned_content: Option<Component> = optional(COMPONENT),
        chat_type: ChatTypeBound = chat_type_bound(),
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundCommands>(WORLD.compress())
        .add::<ClientboundCommandSuggestions>(CHAT)
        .add::<ClientboundCustomChatCompletions>(CHAT)
        .add::<ClientboundChangeDifficulty>(WORLD)
        .add::<ClientboundGameRuleValues>(WORLD)
        .add::<ClientboundTickingState>(WORLD)
        .add::<ClientboundTickingStep>(WORLD)
        .add::<ClientboundTransfer>(CONTROL)
        .add::<ClientboundShowDialog>(WORLD)
        .add::<ClientboundClearDialog>(WORLD)
        .add::<ClientboundDialogs>(WORLD.compress())
        .add::<ClientboundEnchantments>(WORLD.compress())
        // 照原版 `isSkippable`：编不出来只丢这一条。
        .add::<ClientboundDisguisedChat>(CHAT.skippable())
        .add::<ClientboundPlayerChat>(CHAT.skippable())
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundCommandSuggestion>(CHAT)
        .add::<ServerboundChangeDifficulty>(WORLD)
        .add::<ServerboundLockDifficulty>(WORLD)
        .add::<ServerboundSetGameRule>(WORLD)
        // 换完模式马上挖放，要按先后。
        .add::<ServerboundChangeGameMode>(ACTION)
        .add::<ServerboundCustomClickAction>(WORLD)
}

pub(super) fn samples() -> Vec<Sample> {
    let id = |s: &str| Identifier::parse(s).expect("写死的名字");
    let node = |stub, redirect, children: &[u32]| CommandNode {
        stub,
        executable: false,
        restricted: false,
        redirect,
        children: children.to_vec(),
    };
    let literal = |s: &str| CommandNodeStub::Literal { id: s.into() };
    let argument = |s: &str, ty: &str, properties: &'static [u8], suggestion_id| CommandNodeStub::Argument {
        id: s.into(),
        argument_type: id(ty),
        properties: Bytes::from_static(properties),
        suggestion_id,
    };
    let rule = |key: &str, value: &str| GameRuleEntry { game_rule_key: id(key), value: value.into() };
    let bound = |target_name| ChatTypeBound { chat_type: 3, name: Component::literal("史蒂夫"), target_name };
    let chat = |content: String, unsigned_content, target_name| {
        s2c(ClientboundPlayerChat {
            global_index: i32::MAX,
            sender: Uuid(u128::MAX - 1),
            index: 0,
            body: MessageBody { content, time_stamp: 1_798_000_000_000 },
            unsigned_content,
            chat_type: bound(target_name),
        })
    };
    vec![
        s2c(ClientboundCommands {
            // 根不在最前面；`run` 重定向回根。
            entries: vec![
                CommandNode { restricted: true, ..node(literal("tp"), Some(2), &[]) },
                node(CommandNodeStub::Root, None, &[0, 2, 4]),
                CommandNode { restricted: true, ..node(literal("teleport"), None, &[3]) },
                CommandNode {
                    executable: true,
                    ..node(argument("目标", "minecraft:entity", &[1], Some(id("minecraft:ask_server"))), None, &[])
                },
                node(literal("run"), Some(1), &[5]),
                node(argument("count", "brigadier:integer", &[], None), None, &[]),
            ],
            root_index: 1,
        }),
        s2c(ClientboundCommands { entries: vec![node(CommandNodeStub::Root, None, &[])], root_index: 0 }),
        s2c(ClientboundCommandSuggestions {
            id: 7,
            start: 1,
            length: 3,
            suggestions: vec![
                CommandSuggestion { text: "teleport".into(), tooltip: Some(Component::literal("传送")) },
                CommandSuggestion { text: "史蒂夫".into(), tooltip: None },
            ],
        }),
        s2c(ClientboundCommandSuggestions { id: -1, start: 0, length: i32::MAX, suggestions: vec![] }),
        s2c(ClientboundCustomChatCompletions {
            action: ChatCompletionsAction::Set,
            entries: vec![":笑:".into(), String::new()],
        }),
        s2c(ClientboundCustomChatCompletions { action: ChatCompletionsAction::Add, entries: vec![] }),
        s2c(ClientboundChangeDifficulty { difficulty: Difficulty::Hard, locked: true }),
        s2c(ClientboundGameRuleValues {
            values: vec![rule("minecraft:keep_inventory", "true"), rule("minecraft:random_tick_speed", "-3")],
        }),
        s2c(ClientboundGameRuleValues { values: vec![] }),
        s2c(ClientboundTickingState { tick_rate: 10_000.0, is_frozen: true }),
        s2c(ClientboundTickingStep { tick_steps: i32::MAX }),
        s2c(ClientboundTransfer { host: "例子.example.com".into(), port: 65535 }),
        s2c(ClientboundShowDialog { dialog: Dialog::Registered(id("minecraft:server_links")) }),
        s2c(ClientboundShowDialog { dialog: Dialog::Inline(Bytes::from_static(&[10, 0])) }),
        s2c(ClientboundClearDialog {}),
        s2c(ClientboundDialogs {
            entries: vec![DialogEntry { id: id("rmc_test:a"), data: Bytes::from_static(b"{}") }, DialogEntry { id: id("rmc_test:b"), data: Bytes::new() }],
            tags: vec![DialogTag { id: id("minecraft:quick_actions"), members: vec![1, 0] }],
        }),
        s2c(ClientboundDialogs { entries: vec![], tags: vec![] }),
        s2c(ClientboundEnchantments {
            entries: vec![EnchantmentEntry { id: id("rmc_test:a"), data: Bytes::from_static(b"{}") }, EnchantmentEntry { id: id("rmc_test:b"), data: Bytes::new() }],
            tags: vec![EnchantmentTag { id: id("minecraft:curse"), members: vec![1, 0] }],
        }),
        s2c(ClientboundEnchantments { entries: vec![], tags: vec![] }),
        s2c(ClientboundDisguisedChat { message: Component::literal("你好"), chat_type: bound(None) }),
        chat("好".repeat(20), Some(Component::literal("改过的")), Some(Component::literal("爱丽丝"))),
        chat(String::new(), None, None),
        c2s(ServerboundCommandSuggestion { id: 7, command: "/tp 史".into() }),
        c2s(ServerboundChangeDifficulty { difficulty: Difficulty::Peaceful }),
        c2s(ServerboundLockDifficulty { locked: true }),
        c2s(ServerboundSetGameRule { entries: vec![rule("minecraft:keep_inventory", "false")] }),
        c2s(ServerboundChangeGameMode { mode: GameType::Spectator }),
        c2s(ServerboundCustomClickAction {
            id: id("rmc_test:click"),
            payload: Some(Bytes::from_static(&[8, 0, 1, b'a'])),
        }),
        c2s(ServerboundCustomClickAction { id: id("rmc_test:click"), payload: None }),
    ]
}
