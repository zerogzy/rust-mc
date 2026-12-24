//! 客户端到服务端的消息（openspec 变更 mod-interaction-events，design.md D12）：照 NeoForge `PayloadRegistrar.playToServer`
//! 和 `ClientPacketDistributor.sendToServer`。单进程里不编码、不走网络：发出的消息进 `Hooks` 里的一条先进先出的队列，
//! 下一个世界刻开始时、玩家每刻事件之前逐条交给处理器。

use super::{Actor, Cmd, Ctx};
use crate::level::{Level, View};
use std::any::Any;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use world::Identifier;

/// 一条还没送达的消息：(这种消息的序号, 内容)。
pub(crate) type Queued = (usize, Box<dyn Any + Send>);

/// 发出、还没送达的消息，不同种类之间也按发出的先后。
pub(crate) type Queue = Arc<Mutex<VecDeque<Queued>>>;

/// 一种消息的处理器：(内容, 发消息的玩家, 上下文)。
pub(crate) type PayloadHandler = Box<dyn Fn(Box<dyn Any + Send>, &Actor, &mut Ctx) + Send + Sync>;

/// 注册过的一种消息。
pub(crate) struct PayloadType {
    pub(crate) name: Identifier,
    pub(crate) handler: PayloadHandler,
}

/// 一种消息的句柄（`Registrar::play_to_server` 的返回值）：模组放进自己的状态里，客户端那边的代码拿它发。能 `Clone`。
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

impl<T: Send + 'static> Payload<T> {
    pub(crate) fn new(name: Identifier, kind: usize, queue: Queue) -> Self {
        Self { name, kind, queue, _t: std::marker::PhantomData }
    }

    /// 这种消息的名字 `<模组 id>:<路径>`。
    pub fn name(&self) -> Identifier {
        self.name
    }

    /// 发出一条（`ClientPacketDistributor.sendToServer`）：进队列，下一个世界刻开始时送达。
    pub fn send_to_server(&self, value: T) {
        self.queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back((self.kind, Box::new(value)));
    }
}

/// 处理器 panic 时写"处理消息 `<名字>` 时出错"（名字的命名空间就是注册它的模组），像事件处理器那样；panic 照样往上传。
struct Blame(Identifier);

impl Drop for Blame {
    fn drop(&mut self) {
        if std::thread::panicking() {
            world::log::error(format!("模组 {} 处理消息 {} 时出错", self.0.namespace(), self.0));
        }
    }
}

/// 送达（design.md D12）：把队列里的消息按发出的先后取走，逐条建上下文（和 `Level::fire` 一样带世界、玩家、方块实体的附件）、
/// 调处理器。返回交出的命令（按消息的先后），由调用方照现有规则执行。client 每刻在受伤、死亡、重生的分发之后、玩家每刻
/// 事件之前调；队列空时什么也不做、不分配。
pub fn deliver_payloads(lv: &mut Level, view: &dyn View, actor: &Actor) -> Vec<Cmd> {
    let hooks = lv.hooks.clone();
    let due: Vec<Queued> = {
        let mut q = hooks.payload_queue.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if q.is_empty() {
            return Vec::new();
        }
        q.drain(..).collect()
    };
    let mut cmds = Vec::new();
    for (kind, value) in due {
        let Some(t) = hooks.payloads.get(kind) else { continue };
        let (rng, out) = {
            let mut ctx = Ctx::new(view, lv.world_info(), &lv.census, lv.hook_rng, 1).with_data(lv.sources(Some(actor)));
            let _blame = Blame(t.name);
            (t.handler)(value, actor, &mut ctx);
            ctx.finish()
        };
        lv.hook_rng = rng;
        cmds.extend(out);
    }
    cmds
}
