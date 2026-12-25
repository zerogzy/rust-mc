//! 经典 TIFF：只认分块存储、8 位单波段（ESA WorldCover 的 COG、柯本气候图）。

use std::io::Read;

#[derive(Clone, Debug)]
pub struct Ifd {
    pub width: u32,
    pub height: u32,
    pub tile_w: u32,
    pub tile_h: u32,
    pub compression: u16,
    pub offsets: Vec<u64>,
    pub counts: Vec<u64>,
}

impl Ifd {
    pub fn tiles_across(&self) -> u32 {
        self.width.div_ceil(self.tile_w)
    }
}

/// 解析一个经典 TIFF 的全部 IFD（只认分块存储、8 位单波段）。`head` 只要包含所有 IFD 和它们引用的数组。
pub fn parse_tiff(head: &[u8]) -> Option<Vec<Ifd>> {
    let le = match head.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let b: [u8; 2] = head.get(o..o + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let b: [u8; 4] = head.get(o..o + 4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let mut off = u32_at(4)? as usize;
    let mut out = Vec::new();
    while off != 0 && out.len() < 32 {
        let n = u16_at(off)? as usize;
        let mut ifd = Ifd {
            width: 0,
            height: 0,
            tile_w: 0,
            tile_h: 0,
            compression: 1,
            offsets: Vec::new(),
            counts: Vec::new(),
        };
        for i in 0..n {
            let e = off + 2 + i * 12;
            let (tag, typ, count) = (u16_at(e)?, u16_at(e + 2)?, u32_at(e + 4)? as usize);
            let size = match typ {
                3 => 2,
                4 => 4,
                _ => 0,
            };
            let values = |count: usize| -> Option<Vec<u64>> {
                if size == 0 {
                    return Some(Vec::new());
                }
                let base = if size * count <= 4 {
                    e + 8
                } else {
                    u32_at(e + 8)? as usize
                };
                (0..count)
                    .map(|k| {
                        if size == 2 {
                            u16_at(base + k * 2).map(|v| v as u64)
                        } else {
                            u32_at(base + k * 4).map(|v| v as u64)
                        }
                    })
                    .collect()
            };
            match tag {
                256 => ifd.width = *values(1)?.first()? as u32,
                257 => ifd.height = *values(1)?.first()? as u32,
                259 => ifd.compression = *values(1)?.first()? as u16,
                322 => ifd.tile_w = *values(1)?.first()? as u32,
                323 => ifd.tile_h = *values(1)?.first()? as u32,
                324 => ifd.offsets = values(count)?,
                325 => ifd.counts = values(count)?,
                _ => {}
            }
        }
        if ifd.tile_w == 0 || ifd.offsets.len() != ifd.counts.len() {
            return None;
        }
        out.push(ifd);
        off = u32_at(off + 2 + n * 12)? as usize;
    }
    (!out.is_empty()).then_some(out)
}

pub fn decode_tile(ifd: &Ifd, data: &[u8]) -> Option<Vec<u8>> {
    let n = (ifd.tile_w * ifd.tile_h) as usize;
    let mut out = match ifd.compression {
        1 => data.to_vec(),
        8 | 32946 => {
            let mut v = Vec::with_capacity(n);
            flate2::read::ZlibDecoder::new(data)
                .read_to_end(&mut v)
                .ok()?;
            v
        }
        5 => weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
            .decode(data)
            .ok()?,
        _ => return None,
    };
    out.resize(n, 0);
    Some(out)
}

