//! 区段方块存储：调色板 + 下标。
//!
//! 一个区段 16³ = 4096 格。整段一种方块只存调色板一项；≤256 种每格 1 字节；再多每格 2 字节。
//! 编号本身是 32 位（科技模组状态多），但地形区段绝大多数只有几种方块，占的比原来每格 u16 还小。
//! 改方块时调色板只增不减；满了先压一遍（去掉没人用的），还不够才升级下标宽度。

use crate::BlockId;

#[derive(Clone)]
enum Data {
    /// 整段都是 palette[0]。
    One,
    U8(Box<[u8; 4096]>),
    U16(Box<[u16; 4096]>),
}

#[derive(Clone)]
pub struct Section {
    palette: Vec<BlockId>,
    data: Data,
    /// 见 [`Self::buried`]。
    buried: bool,
}

impl Section {
    /// 整段一种方块。
    pub fn filled(id: BlockId) -> Self {
        Self { palette: vec![id], data: Data::One, buried: false }
    }

    /// 标成没有动过的实心地底：光照和网格化一眼跳过（`terrain_gen::buried`）。改了内容标记就没了。
    pub(crate) fn buried(self) -> Self {
        Self { buried: true, ..self }
    }

    /// 去掉上面的标记：挖到附近，矿和地物都放好了。
    pub(crate) fn open(self) -> Self {
        Self { buried: false, ..self }
    }

    pub(crate) fn is_buried(&self) -> bool {
        self.buried
    }

    /// 按格子下标逐个给方块。
    pub fn from_fn(mut f: impl FnMut(usize) -> BlockId) -> Self {
        let first = f(0);
        let mut s = Self::filled(first);
        let mut last = (first, 0usize);
        for i in 1..4096 {
            let id = f(i);
            if id == last.0 {
                if last.1 != 0 || !matches!(s.data, Data::One) {
                    s.put(i, last.1);
                }
                continue;
            }
            let k = s.slot(id);
            s.put(i, k);
            last = (id, k);
        }
        s
    }

    /// 出现过的方块（可能含已经没有格子用的旧项）。
    #[inline]
    pub fn palette(&self) -> &[BlockId] {
        &self.palette
    }

    /// 整段只有一种方块就返回它。
    #[inline]
    pub fn uniform(&self) -> Option<BlockId> {
        matches!(self.data, Data::One).then_some(self.palette[0])
    }

    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = &BlockId> + '_ {
        (0..4096).map(move |i| &self[i])
    }

    /// 从 start 起连续拷 out.len() 格。
    pub fn copy_to(&self, start: usize, out: &mut [BlockId]) {
        let p = &self.palette;
        match &self.data {
            Data::One => out.fill(p[0]),
            Data::U8(d) => out.iter_mut().zip(&d[start..]).for_each(|(o, &k)| *o = p[k as usize]),
            Data::U16(d) => out.iter_mut().zip(&d[start..]).for_each(|(o, &k)| *o = p[k as usize]),
        }
    }

    pub fn set(&mut self, i: usize, id: BlockId) {
        if self[i] == id {
            return;
        }
        self.buried = false;
        let k = self.slot(id);
        self.put(i, k);
    }

    #[inline]
    fn put(&mut self, i: usize, k: usize) {
        match &mut self.data {
            Data::One => unreachable!(),
            Data::U8(d) => d[i] = k as u8,
            Data::U16(d) => d[i] = k as u16,
        }
    }

    /// 调色板里这个方块的位置，没有就加；加完保证下标宽度放得下、data 不是 One。
    fn slot(&mut self, id: BlockId) -> usize {
        if matches!(self.data, Data::One) {
            self.data = Data::U8(Box::new([0; 4096]));
        }
        if let Some(k) = self.palette.iter().position(|&p| p == id) {
            return k;
        }
        let cap = if matches!(self.data, Data::U8(_)) { 256 } else { 65536 };
        if self.palette.len() == cap {
            self.compact();
            if self.palette.len() == 256 && cap == 256 {
                let Data::U8(d) = &self.data else { unreachable!() };
                self.data = Data::U16(Box::new(std::array::from_fn(|i| d[i] as u16)));
            }
        }
        self.palette.push(id);
        self.palette.len() - 1
    }

    /// 去掉没有格子用的调色板项。
    fn compact(&mut self) {
        let mut used = vec![false; self.palette.len()];
        match &self.data {
            Data::One => return,
            Data::U8(d) => d.iter().for_each(|&k| used[k as usize] = true),
            Data::U16(d) => d.iter().for_each(|&k| used[k as usize] = true),
        }
        let mut map = vec![0u16; self.palette.len()];
        let mut n = 0;
        for k in 0..self.palette.len() {
            if used[k] {
                self.palette[n] = self.palette[k];
                map[k] = n as u16;
                n += 1;
            }
        }
        self.palette.truncate(n);
        match &mut self.data {
            Data::One => {}
            Data::U8(d) => d.iter_mut().for_each(|k| *k = map[*k as usize] as u8),
            Data::U16(d) => d.iter_mut().for_each(|k| *k = map[*k as usize]),
        }
    }
}

impl std::ops::Index<usize> for Section {
    type Output = BlockId;
    #[inline]
    fn index(&self, i: usize) -> &BlockId {
        match &self.data {
            Data::One => &self.palette[0],
            Data::U8(d) => &self.palette[d[i] as usize],
            Data::U16(d) => &self.palette[d[i] as usize],
        }
    }
}

impl PartialEq for Section {
    fn eq(&self, o: &Self) -> bool {
        (0..4096).all(|i| self[i] == o[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_and_compacts() {
        let mut s = Section::filled(7);
        assert_eq!(s.uniform(), Some(7));
        for i in 0..4096 {
            s.set(i, 1000 + i as BlockId);
        }
        for i in 0..4096 {
            assert_eq!(s[i], 1000 + i as BlockId);
        }
        for i in 0..4096 {
            s.set(i, 5 + (i % 3) as BlockId);
        }
        // 反复改来改去也不会无限长
        for r in 0..300u32 {
            s.set(r as usize, 90_000 + r);
        }
        assert!(s.palette().len() <= 65536);
        let mut row = [0; 16];
        s.copy_to(4000, &mut row);
        assert_eq!(row[0], 5 + (4000 % 3));
        let t = Section::from_fn(|i| s[i]);
        assert!(t == s);
    }
}
