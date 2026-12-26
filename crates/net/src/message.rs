use std::any::Any;

use bytes::Bytes;

use crate::RELIABLE_CHANNELS;

/// 消息走哪条通道。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    /// 可靠有序，通道号 `0..RELIABLE_CHANNELS`。不同通道之间没有先后关系。
    Reliable(u8),
    /// 可丢、可乱序，一条最多 `MAX_UNRELIABLE` 字节。
    Unreliable,
}

impl Channel {
    pub(crate) const COUNT: usize = RELIABLE_CHANNELS as usize + 1;
    pub(crate) const UNRELIABLE_INDEX: usize = RELIABLE_CHANNELS as usize;

    pub(crate) fn index(self) -> Option<usize> {
        match self {
            Channel::Reliable(n) if n < RELIABLE_CHANNELS => Some(n as usize),
            Channel::Reliable(_) => None,
            Channel::Unreliable => Some(Self::UNRELIABLE_INDEX),
        }
    }

    pub(crate) fn from_index(i: usize) -> Channel {
        if i == Self::UNRELIABLE_INDEX { Channel::Unreliable } else { Channel::Reliable(i as u8) }
    }
}

/// 还没编码的消息。内存通道原样递给对端；网络实现在后台线程上调 `encode`。
pub trait Packet: Any + Send {
    /// 把内容接在 `out` 后面。
    fn encode(&self, out: &mut Vec<u8>);
    /// 编码后大约多少字节，用来算背压，不用准。
    fn size_hint(&self) -> usize {
        64
    }
    /// 内容自己已经压过，传输层不再压。同一份数据发给很多人时，由上层压一次。
    fn precompressed(&self) -> bool {
        false
    }
}

/// 一条消息。
///
/// 从网络收到的总是 `Bytes`；从内存通道收到的是对端发的那一种，原样不动。
pub enum Message {
    Bytes(Bytes),
    Packet(Box<dyn Packet>),
}

impl Message {
    pub fn packet(p: impl Packet) -> Message {
        Message::Packet(Box::new(p))
    }

    /// 取出内存通道递过来的对象；类型不对或者是字节时原样还回来。
    pub fn downcast<T: Packet>(self) -> Result<Box<T>, Message> {
        match self {
            Message::Packet(p) if (&*p as &dyn Any).is::<T>() => {
                Ok((p as Box<dyn Any>).downcast().expect("上一行查过类型"))
            }
            m => Err(m),
        }
    }

    /// 变成字节，对象在这里编码。
    pub fn into_bytes(self) -> Bytes {
        match self {
            Message::Bytes(b) => b,
            Message::Packet(p) => {
                let mut v = Vec::with_capacity(p.size_hint());
                p.encode(&mut v);
                v.into()
            }
        }
    }

    pub(crate) fn size(&self) -> usize {
        match self {
            Message::Bytes(b) => b.len(),
            Message::Packet(p) => p.size_hint(),
        }
    }
}

impl From<Bytes> for Message {
    fn from(b: Bytes) -> Message {
        Message::Bytes(b)
    }
}

impl From<Vec<u8>> for Message {
    fn from(b: Vec<u8>) -> Message {
        Message::Bytes(b.into())
    }
}

impl From<&'static [u8]> for Message {
    fn from(b: &'static [u8]) -> Message {
        Message::Bytes(Bytes::from_static(b))
    }
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Message::Bytes(b) => write!(f, "Bytes({} 字节)", b.len()),
            Message::Packet(p) => write!(f, "Packet(约 {} 字节)", p.size_hint()),
        }
    }
}
