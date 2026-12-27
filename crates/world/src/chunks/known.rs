//! 连着别的服务器时，记下每一列和生成结果不同的格子（openspec 变更 remote-far，design.md D3）：远景和地图照单人的办法
//! 从 [`ChunkStore::edits`] 里取，列撤了也留着。
//!
//! 换上真的地形（[`ChunkStore::set_terrain`]）以前什么也不记；换的那一刻手里有的列都比一遍。

use super::*;

type Col = (i32, i32);

/// 得知哪里改过。
pub enum Learned {
    /// 收到了整列：和自己生成的比。
    Whole(Col, Arc<Column>),
    /// 服务器说的这一列的全部改动。
    Edits(Col, ColumnEdits),
    /// 又改了几格。
    Cells(Vec<([i32; 3], BlockId)>),
}

#[derive(Default)]
pub(super) struct Known {
    /// 换上了真的地形。
    on: bool,
    serial: u64,
    /// 后台正在比的列：第几次，从那时起又改了哪些格子。
    comparing: crate::fast::Map<Col, (u64, Vec<(u32, BlockId)>)>,
}

/// 两份列不同的格子，取 `new` 的。
fn differences(old: &Column, new: &Column) -> ColumnEdits {
    let mut out = ColumnEdits::new();
    let (mut a, mut b) = ([AIR; 4096], [AIR; 4096]);
    let read = |s: &Option<SectionBlocks>, to: &mut [BlockId; 4096]| match s {
        Some(s) => s.copy_to(0, to),
        None => to.fill(AIR),
    };
    for i in 0..new.height.sections() {
        read(&old.sections[i], &mut a);
        read(&new.sections[i], &mut b);
        let y0 = new.height.section_y(i) * 16;
        for k in (0..4096).filter(|&k| a[k] != b[k]) {
            out.insert(cell(k as i32 & 15, y0 + (k as i32 >> 8), k as i32 >> 4 & 15), b[k]);
        }
    }
    out
}

impl ChunkStore {
    /// 接收方：有了和服务器一样的地形，从现在起记改动。
    pub fn set_terrain(&mut self, terrain: Arc<Terrain>) {
        debug_assert!(self.receives && terrain.height() == self.height);
        self.terrain = terrain;
        self.known.on = true;
        let loaded: Vec<_> = self.columns().map(|(c, col)| (c, col.clone())).collect();
        for (c, col) in loaded {
            self.learn(Learned::Whole(c, col));
        }
    }

    /// 接收方：没有和服务器一样的，远处照粗的画（openspec 变更 remote-sketch）。改过哪里服务器已经套上了，不记。
    pub fn set_sketch(&mut self, terrain: Arc<Terrain>) {
        debug_assert!(self.receives && !self.known.on && terrain.height() == self.height);
        self.terrain = terrain;
    }

    /// 接收方：得知哪里改过。
    pub fn learn(&mut self, learned: Learned) {
        if !self.known.on {
            return;
        }
        match learned {
            Learned::Cells(cells) => self.note(&cells),
            Learned::Whole(c, col) => self.compare(c, Some(col), ColumnEdits::new()),
            Learned::Edits(c, edits) => {
                // 以前改过、现在改回去了的，要知道原来是什么
                if self.edits.get(&c).is_some_and(|old| old.keys().any(|k| !edits.contains_key(k))) {
                    self.compare(c, None, edits);
                } else {
                    self.known.comparing.remove(&c);
                    self.learned(c, edits);
                }
            }
        }
    }

    /// 后台正在比的有几列。
    pub fn comparing(&self) -> usize {
        self.known.comparing.len()
    }

    /// 在后台生成这一列，得出全部改动：`col` 和它不同的，加上 `edits`，加上以前改过、现在和它一样的。
    fn compare(&mut self, c: Col, col: Option<Arc<Column>>, mut edits: ColumnEdits) {
        self.known.serial += 1;
        let serial = self.known.serial;
        self.known.comparing.insert(c, (serial, Vec::new()));
        let (tx, terrain, old) = (self.tx.clone(), self.terrain.clone(), self.edits.get(&c).cloned());
        self.pools.background.spawn(move || {
            let made = terrain.column(c.0, c.1, 0).map(|base| {
                let base = crate::wire::settle(&terrain, c, &base);
                if let Some(col) = col {
                    edits = differences(&base, &col);
                }
                for &k in old.iter().flat_map(|e| e.keys()) {
                    let (x, y, z) = uncell(k);
                    edits.entry(k).or_insert_with(|| base.get(x, y, z));
                }
                edits
            });
            let _ = tx.send(Done::Known(c, serial, made));
        });
    }

    /// 比完了。
    pub(super) fn compared(&mut self, c: Col, serial: u64, made: Option<ColumnEdits>) {
        if self.known.comparing.get(&c).is_none_or(|w| w.0 != serial) {
            return;
        }
        let later = self.known.comparing.remove(&c).map(|w| w.1).unwrap_or_default();
        // 生成不出来：这一列当作没改过
        let Some(mut edits) = made else { return };
        edits.extend(later);
        self.learned(c, edits);
    }

    fn learned(&mut self, c: Col, edits: ColumnEdits) {
        if self.edits.get(&c).map_or(edits.is_empty(), |old| **old == edits) {
            return;
        }
        self.edits.insert(c, Arc::new(edits));
        self.touched.insert(c);
        self.tops.push(c);
    }

    fn note(&mut self, cells: &[([i32; 3], BlockId)]) {
        for &([x, y, z], id) in cells {
            let (c, k) = ((x >> 4, z >> 4), cell(x, y, z));
            if let Some((_, later)) = self.known.comparing.get_mut(&c) {
                later.push((k, id));
                continue;
            }
            Arc::make_mut(self.edits.entry(c).or_default()).insert(k, id);
            self.touched.insert(c);
            if !self.cols.contains_key(&c) && self.tops.last() != Some(&c) {
                self.tops.push(c);
            }
        }
    }

    /// 手里的列变了这几格。
    pub(super) fn changed_here(&mut self, blocks: &[([i32; 3], BlockId)]) {
        if !self.known.on {
            return;
        }
        self.note(blocks);
        for &([x, _, z], _) in blocks {
            if let Some(d) = self.cols.get(&(x >> 4, z >> 4)).and_then(|s| s.data.as_ref()) {
                let (y, id) = d.top((x & 15) as usize, (z & 15) as usize);
                self.top_changes.push((x, z, y, id));
            }
        }
    }
}
