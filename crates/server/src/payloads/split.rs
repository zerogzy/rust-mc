//! 大物品界面照 NeoForge 26.3 的 network/filters/GenericPacketSplitter.java 和
//! network/payload/SplitPacketPayload.java。只接收登记为可分片的客户端消息，
//! 不把远端提供的字节当成任意游戏包重新派发。单人直送不用分片。

use super::*;
use net::Bytes;
use protocol::{Component, ConnectionProtocol, Protocols, RegisterClientPayloadHandlersEvent, SplitBuffer as Incoming, SplitPacketPayload as Part};
use std::collections::VecDeque;
use std::sync::OnceLock;

const FIRST: u8 = 1;
const LAST: u8 = 2;
const MAX: usize = 128 << 20;
const PIECES: usize = 65535;
const TOO_BIG: &str = "neoforge.network.packet_splitter.too_big";
const UNKNOWN: &str = "neoforge.network.packet_splitter.unknown";

// determineMaxPayloadSize：包号、通道名、状态、最大 VarInt 和 int。
const PREFIX: usize = 1 + 1 + Part::ID.len() + 1 + 5 + 4;
const REMOTE: usize = 8 << 20;
const MEMORY: usize = 2 << 20;

fn write(o: &mut FriendlyByteBuf, part: &Part) -> Result<(), CodecError> {
    o.write_count(1 + part.data.len())?;
    o.write_byte(part.state);
    o.write_bytes(&part.data);
    Ok(())
}

fn read(i: &mut ByteReader) -> Result<Part, CodecError> {
    let bytes = i.read_byte_array_max(REMOTE - PREFIX + 1)?;
    let (&state, data) = bytes.split_first().ok_or_else(|| CodecError::new("分片缺少状态"))?;
    Ok(Part { state, data: Bytes::copy_from_slice(data) })
}

pub(super) fn register(e: &mut RegisterPayloadHandlersEvent) {
    e.registrar("neoforge", "1").optional().play_to_client(of(write, read));
}

#[derive(Default)]
pub(crate) struct Outgoing {
    waiting: VecDeque<(&'static str, PayloadValue, bool)>,
    pieces: VecDeque<Part>,
}

impl Outgoing {
    pub(crate) fn pending(&self) -> bool {
        !self.pieces.is_empty() || !self.waiting.is_empty()
    }

    pub(crate) fn push(&mut self, to: &ConnectionHandle, ty: &sim::hooks::PayloadType, value: PayloadValue) {
        let name = ty.name.as_str();
        if !to.has_channel_named(name) {
            return;
        }
        // 只替换队尾尚未开始发送、且模组确认已被新快照覆盖的消息。
        if let Some((last, old, _)) = self.waiting.back_mut()
            && *last == name && ty.supersedes.is_some_and(|replace| replace(old, &value))
        {
            *old = value;
        } else {
            self.waiting.push_back((name, value, ty.split));
        }
        self.flush(to);
    }

    // 每次只展开一条。连接队列限制在途字节，不限制单条消息的总大小。
    pub(crate) fn flush(&mut self, to: &ConnectionHandle) {
        while self.pending() && to.queued_bytes() < 16 << 20 {
            if let Some(part) = self.pieces.pop_front() {
                let _ = to.send_payload(part);
                continue;
            }
            let Some((name, value, split)) = self.waiting.pop_front() else { break };
            let mut msg = AnyPayload::raw(name, value);
            // 后到的普通消息也要排队，但不能改变它原来的编码和派发方式。
            if !split {
                let _ = to.send_payloads_filtered(vec![msg]);
                continue;
            }
            let Ok(buf) = to.encode_payload(&mut msg) else {
                to.disconnect(Component::translatable(TOO_BIG));
                return;
            };
            let limit = if to.is_memory_connection() { MEMORY } else { REMOTE };
            if buf.len() > MAX {
                to.disconnect(Component::translatable(TOO_BIG));
                return;
            }
            if buf.len() <= limit {
                let _ = to.send_payloads_filtered(vec![msg]);
            } else if to.has_channel::<Part>() {
                parts(buf, limit, |part| self.pieces.push_back(part));
            } else {
                to.disconnect(Component::translatable(UNKNOWN));
                return;
            }
        }
    }
}

fn parts(mut buf: Bytes, limit: usize, mut send: impl FnMut(Part)) {
    let mut state = FIRST;
    while !buf.is_empty() {
        let data = buf.split_to(buf.len().min(limit - PREFIX));
        send(Part { state: if buf.is_empty() { LAST } else { state }, data });
        state = 0;
    }
}

trait Assemble {
    fn append(&mut self, p: &Part) -> Result<Option<Vec<u8>>, &'static str>;
}

impl Assemble for Incoming {
    fn append(&mut self, p: &Part) -> Result<Option<Vec<u8>>, &'static str> {
        if p.state == FIRST {
            *self = Self::default();
        } else if self.count == 0 || !matches!(p.state, 0 | LAST) {
            *self = Self::default();
            return Err(UNKNOWN);
        }
        if self.count >= PIECES || p.data.len() > MAX - self.data.len() {
            *self = Self::default();
            return Err(TOO_BIG);
        }
        self.data.extend_from_slice(&p.data);
        self.count += 1;
        Ok((p.state == LAST).then(|| std::mem::take(self).data))
    }
}

fn dispatch(hooks: &Hooks, connection: &ConnectionHandle, bytes: &[u8]) -> Option<()> {
    // 标准游戏包表的包号和模组通道表无关。只允许重新派发 custom_payload。
    static ID: OnceLock<Option<i32>> = OnceLock::new();
    let id = ID.get_or_init(|| {
        let p = Protocols::game(Arc::default()).ok()?;
        let play = p.get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
        play.list_packets().find(|(_, t, _)| t.id == "minecraft:custom_payload").map(|(n, _, _)| n as i32)
    });
    let mut i = ByteReader::new(bytes);
    if Some(i.read_var_int().ok()?) != *id {
        return None;
    }
    let name = i.read_utf().ok()?;
    if !connection.has_channel_named(&name) {
        return None;
    }
    let (kind, t) = hooks.payload_types().iter().enumerate().find(|(_, t)| t.split && t.flow.to_client() && t.name.as_str() == name)?;
    let v = (t.decode)(i.read_bytes(i.remaining()).ok()?).ok()?;
    hooks.handle_client_payload(kind, &v);
    Some(())
}

pub(super) fn receive(e: &mut RegisterClientPayloadHandlersEvent, hooks: Arc<Hooks>) {
    e.register(move |part: &Part, ctx| {
        let result = ctx.connection().split_buffer().append(part);
        match result {
            Ok(Some(bytes)) if dispatch(&hooks, ctx.connection(), &bytes).is_none() => ctx.disconnect(Component::translatable(UNKNOWN)),
            Err(key) => ctx.disconnect(Component::translatable(key)),
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 两个大箱子的界面分片收齐才交付() {
        assert_eq!(PREFIX, 26);
        let original = Bytes::from((0..9 * 1024 * 1024).map(|i| (i % 251) as u8).collect::<Vec<_>>());
        for limit in [MEMORY, REMOTE] {
            let mut incoming = Incoming::default();
            let mut got = None;
            let mut n = 0;
            parts(original.clone(), limit, |p| {
                assert!(got.is_none());
                let mut out = FriendlyByteBuf::new();
                write(&mut out, &p).unwrap();
                assert!(out.len() <= limit);
                let p = read(&mut ByteReader::new(&out.into_vec())).unwrap();
                assert_eq!(p.state, if n == 0 { FIRST } else if p.data.len() < limit - PREFIX { LAST } else { 0 });
                got = incoming.append(&p).unwrap();
                n += 1;
            });
            assert_eq!(n, if limit == MEMORY { 5 } else { 2 });
            assert_eq!(got.as_deref(), Some(original.as_ref()));
        }
    }

    #[test]
    fn 分片中断重来和片数上限() {
        let part = |state, b| Part { state, data: Bytes::from(vec![b]) };
        let mut v = Incoming::default();
        assert_eq!(v.append(&part(LAST, 1)), Err(UNKNOWN));
        assert_eq!(v.append(&part(FIRST, 2)), Ok(None));
        assert_eq!(v.append(&part(FIRST, 3)), Ok(None));
        assert_eq!(v.append(&part(LAST, 4)), Ok(Some(vec![3, 4])));
        v.append(&part(FIRST, 0)).unwrap();
        let mid = part(0, 1);
        for _ in 1..PIECES {
            assert_eq!(v.append(&mid), Ok(None));
        }
        assert_eq!(v.append(&part(LAST, 1)), Err(TOO_BIG));
        assert_eq!((v.count, v.data.len()), (0, 0));
    }
}
