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
use glam::DVec3;
use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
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
#[derive(Clone, Debug, PartialEq)]
pub enum PayloadTarget {
    /// 玩家的名字。
    Player(String),
    /// 正在处理谁的事（他发来的消息、他引起的事件），就给谁。
    Sender,
    All,
    /// 离 `at` 比 `radius` 近的（`PacketDistributor.sendToPlayersNear`）；`radius` 是 None 时是手里有 `at` 那一列区块的
    /// （`sendToPlayersTrackingChunk`）。`but` = 除了谁。
    Around { at: DVec3, radius: Option<f64>, but: Option<But> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum But {
    /// 同 [`PayloadTarget::Sender`]。
    Sender,
    Player(String),
}

/// 注册过的消息。第一次读之前都还能登记：走桥的模组在配置加载以后才登记（openspec 变更 bridge-payloads），那时 `Hooks` 已经建好。
pub(crate) struct Types {
    /// 读过以后是 None。
    draft: Mutex<Option<Vec<PayloadType>>>,
    done: OnceLock<Vec<PayloadType>>,
}

impl Default for Types {
    fn default() -> Self {
        Self { draft: Mutex::new(Some(Vec::new())), done: OnceLock::new() }
    }
}

impl Types {
    fn draft(&self) -> std::sync::MutexGuard<'_, Option<Vec<PayloadType>>> {
        self.draft.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn get(&self) -> &[PayloadType] {
        self.done.get_or_init(|| self.draft().take().unwrap_or_default())
    }

    /// 返回它的序号，和名字有没有重；`strict` 时重名是错误，不登记。
    fn add(&self, t: PayloadType, strict: bool) -> Result<(usize, bool), String> {
        let mut draft = self.draft();
        let Some(all) = &mut *draft else { return Err(format!("消息 {} 登记得太晚，消息表已经在用了", t.name)) };
        let again = all.iter().any(|p| p.name == t.name);
        if strict && again {
            return Err(format!("消息 {} 已经注册过了", t.name));
        }
        all.push(t);
        Ok((all.len() - 1, again))
    }
}

/// `Hooks` 建好以后还能登记消息，到消息表第一次被读为止（[`Registrar::late_payloads`]）。
#[derive(Clone)]
pub struct LatePayloads {
    types: Arc<Types>,
    queue: Queue,
}

impl LatePayloads {
    /// 名字用 `t.name`，不管是哪个命名空间。重名、登记得太晚时是错误，什么也不登记。
    pub fn register<T: Send + Sync + 'static>(&self, t: PayloadType) -> Result<Payload<T>, String> {
        let name = t.name;
        let (kind, _) = self.types.add(t, true)?;
        Ok(Payload { name, kind, queue: self.queue.clone(), _t: std::marker::PhantomData })
    }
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
    /// 收到就处理，不等下一个世界刻（`HandlerThread.NETWORK`）。
    pub at_once: bool,
    /// 这个客户端消息可能装有多件大物品，发送前按完整包的大小决定是否分片。
    pub split: bool,
    /// 两条相邻且尚未编码的快照，后一条能否完全替代前一条。
    pub supersedes: Option<fn(&PayloadValue, &PayloadValue) -> bool>,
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
        self.send_to(PayloadTarget::All, value);
    }

    /// 服务端发给 `to`。
    pub fn send_to(&self, to: PayloadTarget, value: T) {
        lock(&self.queue).to_client.push_back((self.kind, to, Arc::new(value)));
    }
}

impl Registrar<'_> {
    /// 登记一种消息 `<模组 id>:<path>`。模组用 `modapi::payload` 里带类型的写法，不直接调它。
    /// 同一个名字登记两次由 `build` 报错，报错里含有这个名字；`t.name` 不用填。
    pub fn payload_type<T: Send + Sync + 'static>(&mut self, path: &str, mut t: PayloadType) -> Payload<T> {
        let id = self.own_id("消息", path).unwrap_or(Identifier::AIR);
        if t.version.trim().is_empty() {
            self.errors.push(format!("模组 {} 注册消息 {id}：没有写版本", self.mod_id));
        }
        t.name = id;
        // 重名时也占一个序号（build 会报错，不会真用到），句柄和处理器的序号总是对得上
        let (kind, again) = self.hooks.payloads.add(t, false).expect("注册期间没有人读消息表");
        if id != Identifier::AIR && again {
            self.errors.push(format!("模组 {} 注册消息 {id}：这个名字已经注册过了", self.mod_id));
        }
        Payload { name: id, kind, queue: self.hooks.payload_queue.clone(), _t: std::marker::PhantomData }
    }

    /// 留到 `Hooks` 建好以后再登记消息用（加载配置时，[`Self::on_config_dir`]）。
    pub fn late_payloads(&self) -> LatePayloads {
        LatePayloads { types: self.hooks.payloads.clone(), queue: self.hooks.payload_queue.clone() }
    }
}

impl Hooks {
    /// 注册过的消息，按注册顺序；下标就是序号。读过以后不能再登记。
    pub fn payload_types(&self) -> &[PayloadType] {
        self.payloads.get()
    }

    /// 取走客户端发出的（联机时由客户端编码以后发给服务器）。
    pub fn take_payloads_to_server(&self) -> Vec<(usize, PayloadValue)> {
        // 每刻都调，平常是空的
        if self.payload_types().is_empty() {
            return Vec::new();
        }
        lock(&self.payload_queue).to_server.drain(..).collect()
    }

    /// 只取走收到就处理的那些（[`PayloadType::at_once`]），别的留着、次序不变。
    pub fn take_payloads_at_once(&self) -> Vec<(usize, PayloadValue)> {
        if !self.payload_types().iter().any(|p| p.at_once) {
            return Vec::new();
        }
        let mut q = lock(&self.payload_queue);
        if !q.to_server.iter().any(|p| self.payload_types()[p.0].at_once) {
            return Vec::new();
        }
        let (now, later): (Vec<_>, Vec<_>) = q.to_server.drain(..).partition(|p| self.payload_types()[p.0].at_once);
        q.to_server.extend(later);
        now
    }

    /// 取走服务端发出的。
    pub fn take_payloads_to_client(&self) -> Vec<(usize, PayloadTarget, PayloadValue)> {
        if self.payload_types().is_empty() {
            return Vec::new();
        }
        lock(&self.payload_queue).to_client.drain(..).collect()
    }

    /// 刚处理完 `sender` 的事：给"正在处理的玩家"的写上是给谁。换人之前调（`Game::as_player`）。
    pub fn address_replies(&self, sender: &str) {
        if self.payload_types().is_empty() {
            return;
        }
        for (_, to, _) in &mut lock(&self.payload_queue).to_client {
            match to {
                PayloadTarget::Sender => *to = PayloadTarget::Player(sender.to_owned()),
                PayloadTarget::Around { but: Some(but), .. } if *but == But::Sender => *but = But::Player(sender.to_owned()),
                _ => {}
            }
        }
    }

    /// 客户端收到一条：交给它的处理器。
    pub fn handle_client_payload(&self, kind: usize, value: &PayloadValue) {
        if let Some(t) = self.payload_types().get(kind)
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
    let Some(t) = hooks.payload_types().get(kind) else { return Vec::new() };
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
