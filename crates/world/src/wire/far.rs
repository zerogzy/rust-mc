//! 玩家没看见的地方被改过哪里：几列的改动编在一起（openspec 变更 remote-far，design.md D4）。

use std::sync::Arc;

use super::buf::{Reader, WireError, put_var};
use super::delta::{put_edits, read_edits};
use super::{Incoming, inflate};
use crate::BlockId;
use crate::chunks::ColumnEdits;
use crate::height::LevelHeight;

type Col = (i32, i32);

/// 一次最多几列。
pub const FAR_COLUMNS: usize = 64;
/// 一列的改动最多几格；再多的不发。
pub const FAR_CELLS: usize = 1 << 18;
/// 几列加起来到了这么多格就不再加，所以一次最多是它加上 [`FAR_CELLS`]。
pub const FAR_ENOUGH: usize = 1 << 15;
/// 解压以后最多多少字节：一格的位置最多 5 字节，方块最多 5 字节。
const MAX_BYTES: usize = 8 + FAR_COLUMNS * 16 + (FAR_CELLS + FAR_ENOUGH) * 10;

/// 编好的已经压过（[`decode_far`] 还原）。
pub fn encode_far(list: &[(Col, Arc<ColumnEdits>)]) -> Vec<u8> {
    let mut o = Vec::new();
    put_var(&mut o, list.len() as u32);
    for (c, edits) in list {
        o.extend(c.0.to_be_bytes());
        o.extend(c.1.to_be_bytes());
        put_edits(&mut o, Some(edits));
    }
    lz4_flex::compress_prepend_size(&o)
}

pub fn decode_far(bytes: &[u8], height: LevelHeight, names: &Incoming) -> Result<Vec<(Col, Vec<(u32, BlockId)>)>, WireError> {
    let raw = inflate(bytes, MAX_BYTES)?;
    let mut i = Reader(&raw);
    let mut out = Vec::new();
    for _ in 0..i.count(FAR_COLUMNS)? {
        let c = (i32::from_be_bytes(i.array()?), i32::from_be_bytes(i.array()?));
        out.push((c, read_edits(&mut i, FAR_CELLS, height, names)?));
    }
    i.end()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::Names;
    use super::*;
    use crate::height::cell;

    #[test]
    fn round_trip_and_bad_bytes() {
        let height = LevelHeight::new(-64, 384).unwrap();
        let names = Incoming::new(&Names::local(None)).unwrap();
        let edits = |list: &[(i32, i32, i32, BlockId)]| Arc::new(list.iter().map(|&(x, y, z, id)| (cell(x, y, z), id)).collect::<ColumnEdits>());
        let list = [((-3, 1 << 20), edits(&[(0, -64, 0, 1), (15, 319, 15, 2), (7, 5, 9, 0)])), ((4, 5), edits(&[]))];
        let bytes = encode_far(&list);
        let back = decode_far(&bytes, height, &names).unwrap();
        let back: Vec<_> = back.into_iter().map(|(c, cells)| (c, Arc::new(cells.into_iter().collect::<ColumnEdits>()))).collect();
        assert_eq!(back, list);

        // 世界外面的格子、多出来的字节、列数太多
        assert!(decode_far(&encode_far(&[((0, 0), edits(&[(0, 320, 0, 1)]))]), height, &names).is_err());
        let mut more = lz4_flex::decompress_size_prepended(&bytes).unwrap();
        more.push(0);
        assert!(decode_far(&lz4_flex::compress_prepend_size(&more), height, &names).is_err());
        let many: Vec<_> = (0..=FAR_COLUMNS as i32).map(|x| ((x, 0), edits(&[]))).collect();
        assert!(decode_far(&encode_far(&many), height, &names).is_err());
    }
}
