//! 模组消息（openspec 变更 mod-interaction-events design.md D12、mod-payloads）：照 NeoForge `PayloadRegistrar`、
//! `ClientPacketDistributor.sendToServer` 和 `PacketDistributor`。
//!
//! 发出的消息先进 `Hooks` 里先进先出的队列。单进程里不编码、不走网络：客户端发的在下一个世界刻开始时、玩家每刻事件
//! 之前逐条交给处理器（[`deliver_payloads`]），服务端发的由客户端在走完一刻时取走。联机时两端各自从队列取走，编码以后
//! 用 `custom_payload` 包送（`server::payloads`、客户端的 `replica`）。
//! 登记的写法在 `modapi::payload`，这里只有擦掉类型以后的样子。

use super::command::PlayerRef;
use super::{Actor, Cmd, Ctx, Hooks, Registrar};
use crate::level::{Level, View};
use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use world::Identifier;

/// 一条消息的内容，类型已经擦掉。
pub type PayloadValue = Arc<dyn Any + Send + Sync>;

/// 往哪个方向发。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayloadFlow {
    ToServer,
    ToClient,
    Both,
}

impl PayloadFlow {
    pub fn to_server(self) -> bool {
        self != PayloadFlow::ToClient
    }

    pub fn to_client(self) -> bool {
        self != PayloadFlow::ToServer
    }
}

/// 服务端发的给谁。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PayloadTarget {
    /// 玩家的名字。
    Player(String),
    /// 处理器正在处理的那条消息是谁发来的，就给谁。
    Sender,
    All,
}

/// 发出、还没送走的消息：第一个数是这种消息在 `Hooks` 里的序号。不同种类之间也按发出的先后。
#[derive(Default)]
pub(crate) struct Queues {
    to_server: VecDeque<(usize, PayloadValue)>,
    to_client: VecDeque<(usize, PayloadTarget, PayloadValue)>,
}

pub(crate) type Queue = Arc<Mutex<Queues>>;

fn lock(q: &Mutex<Queues>) -> std::sync::MutexGuard<'_, Queues> {
    q.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub type EncodePayload = Arc<dyn Fn(&dyn Any) -> Result<Vec<u8>, String> + Send + Sync>;
pub type DecodePayload = Arc<dyn Fn(&[u8]) -> Result<PayloadValue, String> + Send + Sync>;
/// 服务端的处理器：(内容, 发消息的玩家, 上下文)。
pub type ServerPayloadHandler = Box<dyn Fn(&PayloadValue, &Actor, &mut Ctx) + Send + Sync>;
/// 客户端的处理器：(内容)。
pub type ClientPayloadHandler = Box<dyn Fn(&PayloadValue) + Send + Sync>;

/// 注册过的一种消息。
pub struct PayloadType {
    pub name: Identifier,
    pub version: String,
    /// 对端没有这一种也能连。
    pub optional: bool,
    pub flow: PayloadFlow,
    pub encode: EncodePayload,
    pub decode: DecodePayload,
    /// 发往服务端的一定有。
    pub on_server: Option<ServerPayloadHandler>,
    /// 发往客户端的一定有。
    pub on_client: Option<ClientPayloadHandler>,
}

/// 一种消息的句柄（登记时的返回值）：模组放进自己的状态里，拿它发。能 `Clone`。
pub struct Payload<T> {
    name: Identifier,
    /// 这种消息在 `Hooks` 里的序号。
    kind: usize,
    queue: Queue,
    _t: std::marker::PhantomData<fn(T)>,
}

impl<T> Clone for Payload<T> {
    fn clone(&self) -> Self {
        Self { name: self.name, kind: self.kind, queue: self.queue.clone(), _t: std::marker::PhantomData }
    }
}

impl<T: Send + Sync + 'static> Payload<T> {
    /// 这种消息的名字 `<模组 id>:<路径>`。
    pub fn name(&self) -> Identifier {
        self.name
    }

    /// 客户端发出一条（`ClientPacketDistributor.sendToServer`）。单进程里下一个世界刻开始时送达。
    pub fn send_to_server(&self, value: T) {
        lock(&self.queue).to_server.push_back((self.kind, Arc::new(value)));
    }

    /// 服务端发给一个玩家（`PacketDistributor.sendToPlayer`），走完这一刻时送出。
    pub fn send_to_player(&self, player: &PlayerRef, value: T) {
        lock(&self.queue).to_client.push_back((self.kind, PayloadTarget::Player(player.name.clone()), Arc::new(value)));
    }

    /// 在服务端的处理器里回一条给发来的那个玩家（`IPayloadContext.reply`）；在 `PlayerTick` 和它交出的
    /// `Cmd::Edit` 里是发给这个玩家。
    pub fn reply(&self, value: T) {
        lock(&self.queue).to_client.push_back((self.kind, PayloadTarget::Sender, Arc::new(value)));
    }

    /// 服务端发给所有玩家（`PacketDistributor.sendToAllPlayers`）。
    pub fn send_to_all_players(&self, value: T) {
        lock(&self.queue).to_client.push_back((self.kind, PayloadTarget::All, Arc::new(value)));
    }
}

impl Registrar<'_> {
    /// 登记一种消息 `<模组 id>:<path>`。模组用 `modapi::payload` 里带类型的写法，不直接调它。
    /// 同一个名字登记两次由 `build` 报错，报错里含有这个名字；`t.name` 不用填。
    pub fn payload_type<T: Send + Sync + 'static>(&mut self, path: &str, mut t: PayloadType) -> Payload<T> {
        let id = self.own_id("消息", path).unwrap_or(Identifier::AIR);
        if id != Identifier::AIR && self.hooks.payloads.iter().any(|p| p.name == id) {
            self.errors.push(format!("模组 {} 注册消息 {id}：这个名字已经注册过了", self.mod_id));
        }
        if t.version.trim().is_empty() {
            self.errors.push(format!("模组 {} 注册消息 {id}：没有写版本", self.mod_id));
        }
        t.name = id;
        // 重名时也占一个序号（build 会报错，不会真用到），句柄和处理器的序号总是对得上
        let kind = self.hooks.payloads.len();
        self.hooks.payloads.push(t);
        Payload { name: id, kind, queue: self.hooks.payload_queue.clone(), _t: std::marker::PhantomData }
    }
}

impl Hooks {
    /// 注册过的消息，按注册顺序；下标就是序号。
    pub fn payload_types(&self) -> &[PayloadType] {
        &self.payloads
    }

    /// 取走客户端发出的（联机时由客户端编码以后发给服务器）。
    pub fn take_payloads_to_server(&self) -> Vec<(usize, PayloadValue)> {
        // 每刻都调，平常是空的
        if self.payloads.is_empty() {
            return Vec::new();
        }
        lock(&self.payload_queue).to_server.drain(..).collect()
    }

    /// 取走服务端发出的。
    pub fn take_payloads_to_client(&self) -> Vec<(usize, PayloadTarget, PayloadValue)> {
        if self.payloads.is_empty() {
            return Vec::new();
        }
        lock(&self.payload_queue).to_client.drain(..).collect()
    }

    /// 刚处理完 `sender` 发来的一条：处理器回的写上是给谁。单进程里只有一个人，不用调。
    pub fn address_replies(&self, sender: &str) {
        for (_, to, _) in &mut lock(&self.payload_queue).to_client {
            if *to == PayloadTarget::Sender {
                *to = PayloadTarget::Player(sender.to_owned());
            }
        }
    }

    /// 客户端收到一条：交给它的处理器。
    pub fn handle_client_payload(&self, kind: usize, value: &PayloadValue) {
        if let Some(t) = self.payloads.get(kind)
            && let Some(h) = &t.on_client
        {
            let _blame = Blame(t.name);
            h(value);
        }
    }

    /// 退出世界时调：丢掉还没送达的消息，不带进下一个世界（design.md D12）。
    pub fn clear_payloads(&self) {
        *lock(&self.payload_queue) = Queues::default();
    }
}

/// 处理器 panic 时写"处理消息 `<名字>` 时出错"（名字的命名空间就是注册它的模组），像事件处理器那样；panic 照样往上传。
pub(super) struct Blame(pub(super) Identifier);

impl Drop for Blame {
    fn drop(&mut self) {
        if std::thread::panicking() {
            world::log::error(format!("模组 {} 处理消息 {} 时出错", self.0.namespace(), self.0));
        }
    }
}

/// 送达（design.md D12）：把客户端发的按发出的先后取走，逐条交给处理器。返回交出的命令（按消息的先后），由调用方照现有
/// 规则执行。每刻在受伤、死亡、重生的分发之后、玩家每刻事件之前调；队列空时什么也不做、不分配。
pub fn deliver_payloads(lv: &mut Level, view: &dyn View, actor: &Actor) -> Vec<Cmd> {
    let hooks = lv.hooks.clone();
    let mut cmds = Vec::new();
    for (kind, value) in hooks.take_payloads_to_server() {
        cmds.extend(deliver_payload(lv, view, actor, kind, &value));
    }
    cmds
}

/// 送达一条：建上下文（和 `Level::fire` 一样带世界、玩家、方块实体的附件）、调处理器。
pub fn deliver_payload(lv: &mut Level, view: &dyn View, actor: &Actor, kind: usize, value: &PayloadValue) -> Vec<Cmd> {
    let hooks = lv.hooks.clone();
    let Some(t) = hooks.payloads.get(kind) else { return Vec::new() };
    let Some(handler) = &t.on_server else { return Vec::new() };
    let (rng, out) = {
        let mut ctx = Ctx::new(view, lv.world_info(), &lv.census, lv.hook_rng, 1).with_data(lv.sources(Some(actor)));
        let _blame = Blame(t.name);
        handler(value, actor, &mut ctx);
        ctx.finish()
    };
    lv.hook_rng = rng;
    out
}
