//! 消息的编码和压缩（design.md D12）。收到的数据都当成坏的来查。

use bytes::{BufMut, Bytes, BytesMut};
use lz4_flex::block;

use crate::message::Message;

/// 超过这么大的压缩、解压挪出异步线程做，不卡住别的连接。
const HEAVY: usize = 32 * 1024;
/// 不超过这么大的消息可以每条通道同时收一条；更大的整个连接一次只收一条上限那么多（openspec 变更 net-memory-limits）。
pub(crate) const SMALL: usize = 64 * 1024;
/// LZ4 的一个字节最多解出这么多。
const MAX_RATIO: usize = 255;

/// 变长整数最多几个字节。
const MAX_VARINT: usize = 5;

/// 每字节低 7 位是数据，低位在前，最高位表示后面还有（openspec 变更 net-frame-slim）。`v` 不超过 35 位。
pub(crate) fn put_varint(out: &mut BytesMut, mut v: u64) {
    debug_assert!(v < 1 << (7 * MAX_VARINT));
    while v >= 0x80 {
        out.put_u8(v as u8 | 0x80);
        v >>= 7;
    }
    out.put_u8(v as u8);
}

/// 读开头的变长整数，返回（值，占几个字节）；还没收全返回 `None`。只认最短的写法。
pub(crate) fn varint(b: &[u8]) -> Result<Option<(u64, usize)>, String> {
    let mut v = 0;
    for (i, &x) in b.iter().take(MAX_VARINT).enumerate() {
        v |= u64::from(x & 0x7F) << (7 * i);
        if x & 0x80 == 0 {
            if x == 0 && i > 0 {
                return Err("长度不是最短的写法".into());
            }
            return Ok(Some((v, i + 1)));
        }
    }
    if b.len() >= MAX_VARINT { Err("长度的字节太多".into()) } else { Ok(None) }
}

fn heavy<T>(bytes: usize, f: impl FnOnce() -> T) -> T {
    let in_runtime = tokio::runtime::Handle::try_current().is_ok();
    if bytes > HEAVY && in_runtime { tokio::task::block_in_place(f) } else { f() }
}

/// 一条可靠消息照默认的压缩门槛压完有多少字节，不含帧头。跑分按包的种类拆流量用。
pub fn packed_len(raw: Vec<u8>) -> usize {
    let n = raw.len();
    encode(Message::Bytes(raw.into()), crate::Limits::default().compress_over, usize::MAX).map_or(n, |m| m.1.len())
}

/// 编码一条可靠消息，返回（要不要标"压缩过"，内容）。
pub(crate) fn encode(m: Message, compress_over: Option<usize>, max: usize) -> Result<(bool, Bytes), String> {
    let precompressed = matches!(&m, Message::Packet(p) if p.precompressed());
    let raw = m.into_bytes();
    if raw.len() > max {
        return Err(format!("要发的消息编码后有 {} 字节，超过上限 {max}", raw.len()));
    }
    if !precompressed && compress_over.is_some_and(|n| raw.len() > n) {
        let packed = heavy(raw.len(), || {
            let body = block::compress(&raw);
            // 不变小就不要了。
            (body.len() + 4 < raw.len()).then(|| {
                let mut v = Vec::with_capacity(body.len() + 4);
                v.extend_from_slice(&(raw.len() as u32).to_le_bytes());
                v.extend_from_slice(&body);
                Bytes::from(v)
            })
        });
        if let Some(p) = packed {
            return Ok((true, p));
        }
    }
    Ok((false, raw))
}

/// 还原一条可靠消息。`data` 的长度调用方已经按上限查过。
pub(crate) fn decode(compressed: bool, data: Bytes, max: usize) -> Result<Bytes, String> {
    if !compressed {
        return Ok(data);
    }
    let Some((len, body)) = data.split_first_chunk::<4>() else {
        return Err("压缩的消息太短".into());
    };
    let len = u32::from_le_bytes(*len) as usize;
    if len > max {
        return Err(format!("消息解压后有 {len} 字节，超过上限 {max}"));
    }
    let mismatch = || "压缩的消息和声明的长度不符".to_owned();
    // 先查再分配：对方不能用几个字节让这边分配几 MB。
    if len > body.len().saturating_mul(MAX_RATIO) {
        return Err(mismatch());
    }
    heavy(len, || {
        let out = block::decompress(body, len).map_err(|e| format!("压缩的消息解不开：{e}"))?;
        if out.len() != len {
            return Err(mismatch());
        }
        Ok(out.into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(mut s: u64, n: usize) -> Vec<u8> {
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (s >> 56) as u8
            })
            .collect()
    }

    #[test]
    fn varints() {
        let max = (1u64 << 35) - 1;
        for (v, len) in [(0, 1), (1, 1), (127, 1), (128, 2), (16383, 2), (16384, 3), (u32::MAX as u64, 5), (max, 5)] {
            let mut b = BytesMut::new();
            put_varint(&mut b, v);
            assert_eq!(b.len(), len, "{v}");
            for cut in 0..len {
                assert_eq!(varint(&b[..cut]), Ok(None), "{v} 只到了 {cut} 个字节");
            }
            b.put_slice(&[0xFF; 3]);
            assert_eq!(varint(&b), Ok(Some((v, len))), "后面还有别的");
        }
        assert!(varint(&[0x80, 0]).is_err(), "不是最短的写法");
        assert!(varint(&[0xFF, 0x80, 0]).is_err(), "不是最短的写法");
        assert!(varint(&[0xFF; 5]).is_err(), "第 5 个字节还说后面有");
        assert!(varint(&[0x80, 0x80, 0x80, 0x80, 0x80, 1]).is_err(), "6 个字节");
    }

    #[test]
    fn round_trip() {
        for n in [0, 1, 1000, 100_000, 3_000_000] {
            // 一半重复一半随机
            let mut v = noise(7, n / 2);
            v.resize(n, 9);
            let (c, b) = encode(v.clone().into(), Some(100), 4 << 20).unwrap();
            assert_eq!(c, n > 100, "{n}");
            assert_eq!(decode(c, b, 4 << 20).unwrap(), v);
        }
    }

    #[test]
    fn incompressible_goes_raw() {
        let v = noise(1, 50_000);
        let (c, b) = encode(v.clone().into(), Some(100), 1 << 20).unwrap();
        assert!(!c && b == v);
        let (c, _) = encode(vec![0; 50_000].into(), None, 1 << 20).unwrap();
        assert!(!c);
    }

    /// 声明自己压过的原样发。
    #[test]
    fn precompressed_is_left_alone() {
        struct P;
        impl crate::Packet for P {
            fn encode(&self, out: &mut Vec<u8>) {
                out.resize(out.len() + 5000, 7);
            }
            fn precompressed(&self) -> bool {
                true
            }
        }
        let (c, b) = encode(Message::packet(P), Some(100), 1 << 20).unwrap();
        assert!(!c && b == vec![7; 5000]);
    }

    #[test]
    fn limits() {
        assert!(encode(vec![0; 101].into(), None, 100).is_err());
        let (c, b) = encode(vec![0; 5000].into(), Some(1), 5000).unwrap();
        assert!(c);
        assert!(decode(true, b.clone(), 4999).is_err(), "声明的长度超限");
        let mut lie = b.to_vec();
        lie[..4].copy_from_slice(&4000u32.to_le_bytes());
        assert!(decode(true, lie.clone().into(), 5000).is_err(), "实际比声明的长");
        lie[..4].copy_from_slice(&100_000_000u32.to_le_bytes());
        assert!(decode(true, lie.into(), usize::MAX).is_err(), "实际比声明的短");
        assert!(decode(true, Bytes::from_static(b"abc"), 5000).is_err());
    }

    /// 坏数据只许报错，不许 panic。
    #[test]
    fn corrupt_data_never_panics() {
        let mut v = noise(3, 4000);
        v.extend(b"rust-mc rust-mc ".repeat(300));
        let (c, good) = encode(v.into(), Some(1), 1 << 20).unwrap();
        assert!(c);
        for i in 0..3000u64 {
            let mut b = good.to_vec();
            for r in noise(i + 100, 9).chunks(3) {
                let at = (r[0] as usize * 256 + r[1] as usize) % b.len();
                b[at] ^= r[2] | 1;
            }
            b.truncate(b.len() - (i as usize % 50));
            let _ = decode(true, b.into(), 1 << 20);
        }
    }
}
