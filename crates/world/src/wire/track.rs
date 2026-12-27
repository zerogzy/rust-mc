// 照抄原版 26.3 net/minecraft/server/level/ChunkTrackingView.java、server/network/PlayerChunkSender.java、
// client/multiplayer/ChunkBatchSizeCalculator.java
// 改动：不碰连接和时钟，由调用方给；多看一眼连接上还压着多少字节；数着发过几条方块改动（design.md D6、D7）
//! 一个玩家看得见哪些列，按什么次序和快慢发给他。

use crate::fast::Set;

const MIN_PER_TICK: f32 = 0.01;
const MAX_PER_TICK: f32 = 64.0;
const START_PER_TICK: f32 = 9.0;
const MAX_UNACKNOWLEDGED: u32 = 10;
/// 连接上压着这么多字节就先不发。
const MAX_QUEUED: usize = 1 << 20;
/// 从上一批起发过这么多格改动，就补一个空批次，让客户端把账清掉。
const MARK_CELLS: usize = 4096;

/// 一个玩家的视野：圆角的方形，照 `ChunkTrackingView.Positioned`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub center: (i32, i32),
    pub radius: i32,
}

impl View {
    pub fn contains(&self, (x, z): (i32, i32)) -> bool {
        let far = |a: i32, b: i32| ((a - b).abs() as i64 - 2).max(0);
        let (dx, dz) = (far(x, self.center.0), far(z, self.center.1));
        dx * dx + dz * dz < self.radius as i64 * self.radius as i64
    }

    /// 看得见的全部列。
    pub fn columns(self) -> impl Iterator<Item = (i32, i32)> {
        let (r, (cx, cz)) = (self.radius + 1, self.center);
        (cx - r..=cx + r).flat_map(move |x| (cz - r..=cz + r).map(move |z| (x, z))).filter(move |&c| self.contains(c))
    }

    /// 从 `from` 变成 `to`：(新看见的，不再看见的)。
    pub fn difference(from: Option<View>, to: Option<View>) -> (Vec<(i32, i32)>, Vec<(i32, i32)>) {
        let only = |a: Option<View>, b: Option<View>| a.into_iter().flat_map(View::columns).filter(|&c| !b.is_some_and(|b| b.contains(c))).collect();
        if from == to { (Vec::new(), Vec::new()) } else { (only(to, from), only(from, to)) }
    }
}

/// 发给一个玩家的列：哪些等着发，这一刻发哪些。
pub struct Sender {
    pending: Set<(i32, i32)>,
    sent: Set<(i32, i32)>,
    per_tick: f32,
    quota: f32,
    unacknowledged: u32,
    max_unacknowledged: u32,
    /// 发过几条方块改动。
    seq: u64,
    /// 从上一批起发过几格改动。
    cells: usize,
}

impl Default for Sender {
    fn default() -> Self {
        Self {
            pending: Default::default(),
            sent: Default::default(),
            per_tick: START_PER_TICK,
            quota: 0.0,
            unacknowledged: 0,
            max_unacknowledged: 1,
            seq: 0,
            cells: 0,
        }
    }
}

impl Sender {
    /// 看见了：等着发。
    pub fn enter(&mut self, col: (i32, i32)) {
        if !self.sent.contains(&col) {
            self.pending.insert(col);
        }
    }

    /// 整列要重发（群系改了）：他手里有的才排上，发到之前手里那份照用。
    pub fn resend(&mut self, col: (i32, i32)) {
        if self.sent.contains(&col) {
            self.pending.insert(col);
        }
    }

    /// 不再看见。返回 true = 已经发过，要告诉他撤掉。
    pub fn leave(&mut self, col: (i32, i32)) -> bool {
        self.pending.remove(&col);
        self.sent.remove(&col)
    }

    /// 他手里有没有这一列：有才发它的改动，没有的等发整列时带上。
    pub fn sent(&self, col: (i32, i32)) -> bool {
        self.sent.contains(&col)
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// 等着发的列，由近到远。
    pub fn waiting(&self, center: (i32, i32)) -> Vec<(i32, i32)> {
        let far = |&(x, z): &(i32, i32)| ((x - center.0) as i64).pow(2) + ((z - center.1) as i64).pow(2);
        let mut near: Vec<(i32, i32)> = self.pending.iter().copied().collect();
        // 一样远的按坐标排：集合里的次序不固定，不排的话每次不一样
        near.sort_unstable_by_key(|c| (far(c), *c));
        near
    }

    /// 这一刻发哪些列，由近到远；空的 = 不发。`queued` = 连接上还压着多少字节，`ready` = 这一列能发了没有。
    /// 每批前后发 `chunk_batch_start`（带 [`Self::seq`]）和 `chunk_batch_finished`；这一刻的方块改动要在它之前发完。
    pub fn next(&mut self, center: (i32, i32), queued: usize, mut ready: impl FnMut((i32, i32)) -> bool) -> Vec<(i32, i32)> {
        if self.unacknowledged >= self.max_unacknowledged || queued > MAX_QUEUED {
            return Vec::new();
        }
        self.quota = (self.quota + self.per_tick).min(self.per_tick.max(1.0));
        if self.quota < 1.0 || self.pending.is_empty() {
            return Vec::new();
        }
        let batch: Vec<(i32, i32)> = self.waiting(center).into_iter().filter(|&c| ready(c)).take(self.quota as usize).collect();
        if !batch.is_empty() {
            for c in &batch {
                self.pending.remove(c);
                self.sent.insert(*c);
            }
            self.unacknowledged += 1;
            self.quota -= batch.len() as f32;
            self.cells = 0;
        }
        batch
    }

    /// 客户端收完一批，报上每刻吃得下几列。
    pub fn acknowledged(&mut self, per_tick: f32) {
        self.unacknowledged = self.unacknowledged.saturating_sub(1);
        self.per_tick = if per_tick.is_nan() { MIN_PER_TICK } else { per_tick.clamp(MIN_PER_TICK, MAX_PER_TICK) };
        if self.unacknowledged == 0 {
            self.quota = 1.0;
        }
        self.max_unacknowledged = MAX_UNACKNOWLEDGED;
    }

    /// 发了一条方块改动，里面有几格。
    pub fn updated(&mut self, cells: usize) {
        self.seq += 1;
        self.cells += cells;
    }

    /// 发过几条方块改动：写进 `chunk_batch_start`，这一批里的列已经含着这些改动。
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// 该补一个空批次了（发出去就算补过）。空批次照样要等确认。
    pub fn mark_due(&mut self) -> bool {
        let due = self.cells >= MARK_CELLS && self.unacknowledged < self.max_unacknowledged;
        if due {
            self.cells = 0;
            self.unacknowledged += 1;
        }
        due
    }
}

/// 客户端估算自己每刻吃得下几列：一刻里最多花 7 毫秒在新到的列上。
#[derive(Clone, Debug)]
pub struct BatchPace {
    per_chunk: f64,
    weight: u32,
    started: u64,
}

impl Default for BatchPace {
    fn default() -> Self {
        Self { per_chunk: 2_000_000.0, weight: 1, started: 0 }
    }
}

impl BatchPace {
    /// 收到一批的开头。`now` = 单调时钟的纳秒数。
    pub fn start(&mut self, now: u64) {
        self.started = now;
    }

    /// 一批收完了，里面有几列。
    pub fn finish(&mut self, columns: usize, now: u64) {
        if columns == 0 {
            return;
        }
        let each = now.saturating_sub(self.started) as f64 / columns as f64;
        let each = each.clamp(self.per_chunk / 3.0, self.per_chunk * 3.0);
        self.per_chunk = (self.per_chunk * self.weight as f64 + each) / (self.weight + 1) as f64;
        self.weight = (self.weight + 1).min(49);
    }

    /// 报给服务器的数。
    pub fn per_tick(&self) -> f32 {
        (7_000_000.0 / self.per_chunk) as f32
    }
}
