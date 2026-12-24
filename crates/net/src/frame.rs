//! 消息的编码和压缩（design.md D12）。收到的数据都当成坏的来查。

use std::io::Read;

use bytes::Bytes;
use ruzstd::decoding::{FrameDecoder, StreamingDecoder};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use crate::message::Message;

/// 超过这么大的压缩、解压挪出异步线程做，不卡住别的连接。
const HEAVY: usize = 32 * 1024;
/// 解压窗口的上限。`ruzstd` 的编码器用的窗口比这小。
const MAX_WINDOW: u64 = 1 << 20;

fn heavy<T>(bytes: usize, f: impl FnOnce() -> T) -> T {
    let in_runtime = tokio::runtime::Handle::try_current().is_ok();
    if bytes > HEAVY && in_runtime { tokio::task::block_in_place(f) } else { f() }
}

/// 编码一条可靠消息，返回（要不要标"压缩过"，内容）。
pub(crate) fn encode(m: Message, compress_over: Option<usize>, max: usize) -> Result<(bool, Bytes), String> {
    let raw = m.into_bytes();
    if raw.len() > max {
        return Err(format!("要发的消息编码后有 {} 字节，超过上限 {max}", raw.len()));
    }
    if compress_over.is_some_and(|n| raw.len() > n) {
        let packed = heavy(raw.len(), || {
            let body = compress_to_vec(&raw[..], CompressionLevel::Fastest);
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
    heavy(len, || {
        let mut d = FrameDecoder::new();
        d.set_max_window_size(MAX_WINDOW);
        let bad = |e: String| format!("压缩的消息解不开：{e}");
        let s = StreamingDecoder::new_with_decoder(body, d).map_err(|e| bad(e.to_string()))?;
        // 边解边长，不按对方声明的长度先分配；多解出一个字节就知道不对。
        let mut out = Vec::new();
        s.take(len as u64 + 1).read_to_end(&mut out).map_err(|e| bad(e.to_string()))?;
        if out.len() != len {
            return Err("压缩的消息和声明的长度不符".into());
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
