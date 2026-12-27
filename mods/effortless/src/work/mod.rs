//! 轻松建造（Effortless Building 3.x）归权威一侧的部分：形状、图案、一批格子怎么做、撤销记的东西（openspec 变更 game-mods D4）。
//! 选点、预览、提示和界面在 `client/src/effortless`。来源和许可证见那边的文件头。

mod act;
pub mod build;
pub mod pattern;
pub mod shape;

pub use act::{Build, Built, History, Plan, Reverted, Summary, bounds};

use glam::{DVec3, IVec3};
use pattern::{Op, What};
use serde::{Deserialize, Serialize};
use shape::Mode;
use world::BlockId;
use world::blocks::reg;

/// 一次最多改多少格（ConstraintConfig：maxBlockBreak/Place/InteractVolume、maxStructureCopyPasteVolume，整合包里都是 10000）。
pub const MAX_VOLUME: i64 = 10_000;
/// 第一下最远够多远（maxReachDistance）。
pub const MAX_REACH: f64 = 128.0;

/// 撤销最多记几次。
pub const HISTORY: usize = 64;

/// BuildState。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Break,
    Place,
    Interact,
    Copy,
    Paste,
}

impl State {
    pub fn key(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Break => "breaking_block",
            State::Place => "placing_block",
            State::Interact => "interacting_block",
            State::Copy => "copying_structure",
            State::Paste => "pasting_structure",
        }
    }
}

/// ReplaceStrategy。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Strategy {
    #[default]
    Disabled,
    BlocksAndAir,
    BlocksOnly,
    OffhandOnly,
}

impl Strategy {
    pub fn next(self) -> Self {
        match self {
            Strategy::Disabled => Strategy::BlocksAndAir,
            Strategy::BlocksAndAir => Strategy::BlocksOnly,
            Strategy::BlocksOnly => Strategy::OffhandOnly,
            Strategy::OffhandOnly => Strategy::Disabled,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Strategy::Disabled => "replace_disabled",
            Strategy::BlocksAndAir => "replace_blocks_and_air",
            Strategy::BlocksOnly => "replace_blocks_only",
            Strategy::OffhandOnly => "replace_offhand_only",
        }
    }
}

/// 复制下来的一块结构（Snapshot）：相对第一下那格的位置 → 状态（空气不记）。
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub name: String,
    /// 什么时候存的（Unix 毫秒）。
    pub time: i64,
    /// 方块按名字存（换了编号也认得）：位置、方块名、属性。
    pub blocks: Vec<([i32; 3], String)>,
    #[serde(skip)]
    pub ids: Vec<(IVec3, BlockId)>,
}

impl Snapshot {
    pub fn new(name: String, time: i64, ids: Vec<(IVec3, BlockId)>) -> Self {
        let blocks = ids.iter().map(|(p, id)| (p.to_array(), world::name_of(*id))).collect();
        Self { name, time, blocks, ids }
    }
    /// 从名字恢复编号（读设置以后）。
    pub fn load(&mut self) {
        if self.ids.is_empty() && !self.blocks.is_empty() {
            self.ids = self.blocks.iter().filter_map(|(p, s)| Some((IVec3::from(*p), reg().parse(s)?))).collect();
        }
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
    /// box()：每根轴最大减最小加一。
    pub fn size(&self) -> IVec3 {
        let Some(first) = self.ids.first() else { return IVec3::ZERO };
        let (lo, hi) = self.ids.iter().fold((first.0, first.0), |(a, b), (p, _)| (a.min(*p), b.max(*p)));
        hi - lo + 1
    }
    pub fn volume(&self) -> i64 {
        let s = self.size();
        s.x as i64 * s.y as i64 * s.z as i64
    }
    /// SnapshotTransform：转、翻、挪。
    pub fn transform(&mut self, t: Transform) {
        use sim::turn::{mirror_state, rotate_state};
        let c = DVec3::splat(0.5);
        for (p, id) in &mut self.ids {
            let m = p.as_dvec3() + 0.5;
            match t {
                Transform::Rotate(axis) => {
                    let v = pattern::rot(m - c, axis, std::f64::consts::FRAC_PI_2);
                    *p = (c + v).floor().as_ivec3();
                    // RotateContext.rotateBlockState：π/2 - π 落在“顺时针”那段之外的“逆时针一下”
                    *id = rotate_state(*id, -1);
                }
                Transform::Mirror(axis) => {
                    let mut v = m;
                    let i = axis.i();
                    v[i] = c[i] + (c[i] - v[i]);
                    *p = v.floor().as_ivec3();
                    *id = mirror_state(*id, axis.i());
                }
                Transform::Move(d) => *p += d,
            }
        }
        *self = Snapshot::new(std::mem::take(&mut self.name), self.time, std::mem::take(&mut self.ids));
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Transform {
    Rotate(pattern::Axis),
    Mirror(pattern::Axis),
    Move(IVec3),
}

/// 一格做完的结果（BlockOperationResultType 里用得到的那些）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Res {
    Success,
    Consume,
    FailGameMode,
    FailNull,
    FailAir,
    FailHeight,
    FailReplaceRule,
    FailReplaceFlags,
    FailTool,
    FailItems,
    FailInteractTool,
    FailUnknown,
}

impl Res {
    pub fn ok(self) -> bool {
        matches!(self, Res::Success | Res::Consume)
    }
}

/// 一格的结果：做的什么、原来是什么、做完是什么。
#[derive(Clone, Copy, Debug)]
pub struct Done {
    pub op: Op,
    pub res: Res,
    pub before: BlockId,
}

impl Done {
    /// BlockOperationRenderer.getColorByOpResult；None = 不画。
    pub fn color(&self) -> Option<u32> {
        if self.res == Res::FailHeight {
            return None;
        }
        Some(match self.op.what {
            What::Update(Some(s)) if s != world::AIR => match self.res {
                r if r.ok() => 0xFFFFFF,
                Res::FailItems => 0xEB0000,
                _ => 0x808080,
            },
            What::Update(Some(_)) => {
                if self.res.ok() {
                    0xEB0000
                } else {
                    0x808080
                }
            }
            What::Update(None) => return None,
            What::Interact => {
                if self.res.ok() {
                    0xFFFF00
                } else {
                    0x808080
                }
            }
            What::Copy => {
                if self.res.ok() {
                    0x00EB00
                } else {
                    0x808080
                }
            }
        })
    }

    /// getBlockStateForRenderer：放的画要放的，拆的画原来的。
    pub fn shown(&self) -> Option<BlockId> {
        match self.op.what {
            What::Update(Some(s)) if s != world::AIR => Some(s),
            _ => (self.before != world::AIR).then_some(self.before),
        }
    }
}

/// 一批的结果。
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub state: State,
    pub mode: Mode,
    pub done: Vec<Done>,
}

impl Batch {
    /// getAffectedBlockCount。
    pub fn affected(&self) -> usize {
        self.done.iter().filter(|d| d.res.ok() && matches!(d.op.what, What::Update(_))).count()
    }

    /// 物品汇总（ItemSummary 顺序）：(语言键, 颜色, 物品和数量)。
    pub fn summary(&self) -> Vec<(&'static str, u32, Vec<(BlockId, u32)>)> {
        let item = |s: BlockId| -> Option<(BlockId, u32)> {
            let r = reg();
            let n = if r.block(s).is("SlabBlock") && r.is(s, "type", "double") { 2 } else { 1 };
            Some((r.item_id(s)?, n))
        };
        let mut out = Vec::new();
        type Pick = fn(&Done) -> Option<BlockId>;
        let rows: [(&str, u32, Pick); 9] = [
            ("blocks_placed", 0xFFFFFF, |d| match d.op.what {
                What::Update(Some(s)) if s != world::AIR && d.res.ok() => Some(s),
                _ => None,
            }),
            ("blocks_destroyed", 0xFF5555, |d| match d.op.what {
                What::Update(Some(_)) if d.res.ok() && d.before != world::AIR => Some(d.before),
                _ => None,
            }),
            ("blocks_interacted", 0xFFFF55, |d| (d.op.what == What::Interact && d.res.ok() && d.before != world::AIR).then_some(d.before)),
            ("blocks_copied", 0x55FF55, |d| (d.op.what == What::Copy && d.res.ok() && d.before != world::AIR).then_some(d.before)),
            ("blocks_not_replaceable", 0xAAAAAA, |d| matches!(d.res, Res::FailReplaceRule | Res::FailReplaceFlags).then_some(d.before)),
            ("blocks_not_breakable", 0xAAAAAA, |d| (d.res == Res::FailReplaceFlags).then_some(d.before)),
            ("blocks_items_insufficient", 0xFF5555, |d| match d.op.what {
                What::Update(Some(s)) if d.res == Res::FailItems => Some(s),
                _ => None,
            }),
            ("blocks_tools_insufficient", 0xAAAAAA, |d| (d.res == Res::FailTool).then_some(d.before)),
            ("blocks_not_interactable", 0xAAAAAA, |d| (d.op.what == What::Interact && d.res == Res::FailInteractTool).then_some(d.before)),
        ];
        for (key, color, pick) in rows {
            let mut items: Vec<(BlockId, u32)> = Vec::new();
            for (id, n) in self.done.iter().filter_map(pick).filter(|&s| s != world::AIR).filter_map(item) {
                match items.iter_mut().find(|(i, _)| *i == id) {
                    Some(e) => e.1 += n,
                    None => items.push((id, n)),
                }
            }
            if !items.is_empty() {
                out.push((key, color, items));
            }
        }
        out
    }
}
