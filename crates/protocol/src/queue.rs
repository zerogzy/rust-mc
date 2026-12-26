//! 从 `tick` 交到游戏线程的东西，照 `PacketProcessor`。

use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use crate::component::Component;
use crate::connection::{ConnectionHandle, generic, lock};
use crate::info::{AnyPacket, ConnectionProtocol, PacketFlow, Received};
use crate::packets::CustomPayload;
use crate::payload::{Handler, HandlerThread, PayloadContext};

pub(crate) enum Item {
    Event(Event),
    Payload { connection: ConnectionHandle, flow: PacketFlow, protocol: ConnectionProtocol, handler: Handler, value: AnyPacket },
    Work { connection: ConnectionHandle, flow: PacketFlow, protocol: ConnectionProtocol, work: Work },
}

pub(crate) type Work = Box<dyn FnOnce(&mut PayloadContext) + Send>;

/// 两端的事件放在同一种队列里，取出来时各自认自己的。
pub(crate) enum Event {
    Server(crate::server::ServerEvent),
    Client(crate::client::ClientEvent),
}

#[derive(Clone, Default)]
pub(crate) struct Queue(Arc<Mutex<VecDeque<Item>>>);

impl Queue {
    pub fn push(&self, item: Item) {
        lock(&self.0).push_back(item);
    }

    pub fn len(&self) -> usize {
        lock(&self.0).len()
    }

    /// 执行到队列空为止；执行中新加进来的也算。事件交给 `event`。
    pub fn process(&self, host: &mut dyn Any, mut event: impl FnMut(&mut dyn Any, Event)) {
        self.process_until(host, |host, e| {
            event(host, e);
            false
        });
    }

    /// 同 [`Queue::process`]，`event` 返回真就停，剩下的留在队列里。
    pub fn process_until(&self, host: &mut dyn Any, mut event: impl FnMut(&mut dyn Any, Event) -> bool) {
        loop {
            let Some(item) = lock(&self.0).pop_front() else { return };
            match item {
                Item::Event(e) => {
                    if event(host, e) {
                        return;
                    }
                }
                Item::Payload { connection, flow, protocol, handler, value } => {
                    self.run(connection, flow, protocol, Some(host), |ctx| (handler.run)(&value, ctx));
                }
                Item::Work { connection, flow, protocol, work } => {
                    self.run(connection, flow, protocol, Some(host), |ctx| work(ctx));
                }
            }
        }
    }

    fn run(
        &self,
        connection: ConnectionHandle,
        flow: PacketFlow,
        protocol: ConnectionProtocol,
        host: Option<&mut dyn Any>,
        f: impl FnOnce(&mut PayloadContext),
    ) {
        // 本端已经断开的，剩下的不处理，照 `PacketListener.shouldHandleMessage`
        if connection.locally_closed().is_some() {
            return;
        }
        let mut ctx = PayloadContext { connection: connection.clone(), flow, protocol, host, queue: self.clone() };
        if catch_unwind(AssertUnwindSafe(|| f(&mut ctx))).is_err() {
            connection.disconnect(generic("Internal Exception: 处理模组消息时出错"));
        }
    }

    /// 收到一条模组消息，照 `NetworkRegistry.handleModdedPayload`。返回断开的原因。
    pub fn dispatch(
        &self,
        connection: &ConnectionHandle,
        flow: PacketFlow,
        protocol: ConnectionProtocol,
        payload: &CustomPayload,
    ) -> Result<(), Component> {
        let incompatible = |what: &str| {
            Component::translatable_with("multiplayer.disconnect.incompatible", [format!("{what} {}", payload.id)])
        };
        if !connection.has_channel_in(protocol, &payload.id) {
            return Err(incompatible("No Channel for"));
        }
        // 查自己的登记表：内存通道上包里带的是发送方的那一份
        let own = connection.payloads().get(protocol, &payload.id);
        let handler = own.and_then(|r| match flow {
            PacketFlow::Serverbound => r.server_handler.as_ref(),
            PacketFlow::Clientbound => r.client_handler.as_ref(),
        });
        let (Some(handler), Some(value)) = (handler, &payload.value) else {
            return Err(incompatible("No Handler for"));
        };
        match handler.thread {
            HandlerThread::Network => {
                self.run(connection.clone(), flow, protocol, None, |ctx| (handler.run)(value, ctx));
            }
            HandlerThread::Main => self.push(Item::Payload {
                connection: connection.clone(),
                flow,
                protocol,
                handler: handler.clone(),
                value: value.clone(),
            }),
        }
        Ok(())
    }
}

/// 一个包里有没有模组消息。
pub(crate) fn as_payload(r: &Received) -> Option<&CustomPayload> {
    r.get()
}
