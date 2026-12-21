//! 轻松建造（Effortless Building 3.x）：建造模式（线、墙、长方体、圆……）、图案（镜像、阵列、径向、随机方块）、
//! 替换、复制粘贴、撤销重做，全部做进游戏本体。
//!
//! 照原版的流程：EffortlessClientStructureBuilder（点击 → 记一下点 → 点够了就建）、Context（追踪、体积、收集格子）、
//! BatchBuildSession（格子 → 操作 → 手里物品 → 图案）、BlockStateUpdateOperation（每一格能不能做、做）。
//! 一个人玩不用发包：客户端那份 BUILD_CLIENT 和服务器那份 BUILD 合成一次真做。
//!
//! 许可证：Effortless Building 是 LGPL-3.0（data/effortless/LICENSE.txt），图标和文字随程序带。

pub mod app;
pub mod build;
pub mod draw;
pub mod pattern;
pub mod screens;
pub mod shape;
pub mod wheel;

use crate::inventory::Inventory;
use glam::{DVec3, IVec3};
use pattern::{Op, Pattern, What};
use serde::{Deserialize, Serialize};
pub use shape::MODES;
use shape::{Eye, Features, First, Hit, Mode, Traced};

/// 剪贴板历史留几个（存在设置文件里，太多会大）。
pub const CLIP_HISTORY: usize = 16;
use sim::collide::{pick_block, pick_fluid};
use sim::place::{Edits, Use};
use sim::player::{GameMode, Player};
use world::BlockId;
use world::blocks::reg;

/// 一次最多改多少格（ConstraintConfig：maxBlockBreak/Place/InteractVolume、maxStructureCopyPasteVolume，整合包里都是 10000）。
pub const MAX_VOLUME: i64 = 10_000;
/// 第一下最远够多远（maxReachDistance）。
pub const MAX_REACH: f64 = 128.0;

/// 设置（ClientConfig 里要存的那些）。存在 options.json。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 每个模式各自的选项（structureMap），按 MODES 顺序。
    pub features: Vec<Features>,
    /// 被动模式：只有按住“被动建造”键才接管点击。
    pub passive: bool,
    /// 工具留几点耐久不用（reservedToolDurability，0–32）。
    pub reserved: u16,
    /// 显示方块预览（showBlockPreview）。
    pub preview: bool,
    /// 超过这么多格就不画预览、不算结果（maxRenderVolume）。
    pub max_render: i64,
    /// 预览画多远（maxRenderDistance）。
    pub max_distance: f64,
    /// 转换器预设（PatternConfig）。
    pub presets: Vec<pattern::Transformer>,
    /// 存下来的结构（ClipboardConfig：收藏、历史）。
    pub collections: Vec<Snapshot>,
    pub history: Vec<Snapshot>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            features: vec![Features::default(); MODES.len()],
            passive: false,
            reserved: 1,
            preview: true,
            max_render: 1000,
            max_distance: 128.0,
            presets: pattern::default_transformers(),
            collections: Vec::new(),
            history: Vec::new(),
        }
    }
}

impl Config {
    pub fn features(&self, m: Mode) -> Features {
        self.features.get(m.index()).copied().unwrap_or_default()
    }
}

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
        let blocks = ids.iter().map(|(p, id)| (p.to_array(), reg().full_name(*id))).collect();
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
        use world::turn::{mirror_state, rotate_state};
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

/// 要交给外面做的事（聊天、底部提示、声音、打开界面）。
#[derive(Clone, Debug)]
pub enum Out {
    /// 聊天栏一行（已经是要显示的文字；key + 参数，由界面翻译）。
    Chat(Line),
    /// 快捷栏上面那行（player.sendMessage(_, true)）；空 = 清掉。
    Bar(Line),
    /// 一批做完（或撤销）以后的声音：放 / 拆 / 敲 / 失败，方块，几次。
    Sounds(Vec<(usize, BlockId, u32)>, DVec3),
    /// 预览格子数变了时轻轻一声（空气的敲击声）：在哪、多少格。
    Tick(DVec3),
    /// 挥手。
    Swing,
    /// 工具用坏了。
    ToolBroke,
    /// 复制了一块结构：记进剪贴板历史。
    History(Snapshot),
}

/// 一行要翻译的字：片段（语言键或原文）和颜色。
#[derive(Clone, Debug, Default)]
pub struct Line(pub Vec<(String, u32, Vec<String>)>);

impl Line {
    pub fn tr(key: &str, color: u32) -> Self {
        Line(vec![(key.to_string(), color, Vec::new())])
    }
    pub fn tr_args(key: &str, color: u32, args: Vec<String>) -> Self {
        Line(vec![(key.to_string(), color, args)])
    }
    pub fn raw(s: impl Into<String>, color: u32) -> Self {
        Line(vec![(format!("\u{0}{}", s.into()), color, Vec::new())])
    }
    pub fn push(mut self, o: Line) -> Self {
        self.0.extend(o.0);
        self
    }
    /// getSystemMessage：灰色 “[轻松建造] ” 加白字。
    pub fn system(msg: Line) -> Self {
        Line::raw("[", 0xAAAAAA).push(Line::tr("effortless.symbol", 0xAAAAAA)).push(Line::raw("] ", 0xAAAAAA)).push(msg)
    }
}

/// 右下角提示框的一条（TooltipRenderer.Entry：出现、停留 30 刻、淡出）。
#[derive(Clone, Debug)]
pub struct Tip {
    pub id: u64,
    pub priority: i32,
    pub alive: i32,
    pub left: i32,
    pub body: TipBody,
}

#[derive(Clone, Debug, Default)]
pub struct TipBody {
    /// 物品行（语言键、颜色、物品）。
    pub items: Vec<(&'static str, u32, Vec<(BlockId, u32)>)>,
    /// 没有物品时那句灰字（语言键）。
    pub note: Option<&'static str>,
    /// 左右两列（左白右金）：语言键。
    pub rows: Vec<(String, String)>,
    pub icon: Mode,
}

/// 预览：这一刻算出来的每一格。
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub done: Vec<Done>,
    /// 点过的格子的外框（showContext 的 BoundingBox3d）。
    pub bounds: Option<(IVec3, IVec3)>,
    /// 太大了不算（超过 maxRenderVolume）。
    pub skipped: bool,
    /// 点过的（含这一下要点的）格子。
    pub hits: Vec<IVec3>,
    /// 同色格子的轮廓：颜色 → (起点, 轴, 长度)。
    pub outlines: Vec<(u32, Vec<(IVec3, usize, i32)>)>,
}

/// 轻松建造的全部状态（Context + 历史 + 提示）。
#[derive(Default)]
pub struct Eff {
    pub mode: Mode,
    pub state: State,
    /// 点过的几下（Context.interactions；都是打中了的）。
    pub hits: Vec<Hit>,
    pub pattern: Pattern,
    pub strategy: Strategy,
    pub quick: bool,
    pub clip: bool,
    pub snapshot: Snapshot,
    /// Context.Extras.seed：每刻换一个（预览里的随机每刻都变，和原版一样）。
    seed: i64,
    undo: Vec<Batch>,
    redo: Vec<Batch>,
    pub preview: Preview,
    pub tips: Vec<Tip>,
    pub out: Vec<Out>,
    /// 上一刻预览的体积（变了就响一声）。
    last_volume: i64,
    bar_shown: bool,
    rng: u64,
    /// 被动建造键按着。
    pub passive_held: bool,
    /// 交互冷却（interactionCooldown）：按着左右键时不减。
    cooldown: u32,
    /// 这一次建造的编号（提示框按它认）。
    ctx_id: u64,
}

/// 点击的种类（InteractionType）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Attack,
    Use,
}

/// 手里那叠是不是方块物品（ItemStack.isBlock）。
fn is_block(inv: &Inventory) -> bool {
    inv.selected_stack().is_some_and(|s| reg().as_block(s.id).is_some())
}

fn bounds(hits: &[Hit]) -> (IVec3, IVec3) {
    build::span(hits.iter().map(|h| h.pos)).unwrap_or_default()
}

/// 剪贴板挪一下的方向（Effortless 的 moveLeft/Right/Forward/Backward/Up/Down：按玩家朝向）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nudge {
    Left,
    Right,
    Forward,
    Backward,
    Up,
    Down,
}

impl Eff {
    pub fn new() -> Self {
        Self { rng: 0x9E37_79B9_7F4A_7C15, ..Default::default() }
    }

    fn random(&mut self) -> i64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng as i64
    }

    pub fn disabled(&self) -> bool {
        self.mode == Mode::Disabled
    }

    /// isBuilding。
    pub fn building(&self) -> bool {
        self.mode != Mode::Disabled && self.state != State::Idle
    }

    /// 被动模式下没按着键、也没在建：不接管。
    pub fn active(&self, cfg: &Config) -> bool {
        !self.disabled() && !(cfg.passive && !self.passive_held && !self.building())
    }

    /// Context.newInteraction。
    pub fn reset(&mut self) {
        self.state = State::Idle;
        self.hits.clear();
        self.ctx_id += 1;
    }

    /// setStructure。
    pub fn set_mode(&mut self, m: Mode) {
        self.reset();
        self.mode = m;
        if m == Mode::Disabled {
            self.tips.clear();
            self.preview = Preview::default();
        }
    }

    pub fn set_clip(&mut self, on: bool) {
        self.reset();
        self.clip = on;
    }

    fn eye(p: &Player) -> Eye {
        Eye { eye: p.pos + DVec3::Y * p.eye_height_target() as f64, look: p.look_vector().as_dvec3().normalize_or_zero() }
    }

    fn who(&self, cfg: &Config, p: &Player, shift: bool) -> build::Who {
        build::Who {
            creative: p.mode == GameMode::Creative,
            spectator: p.mode == GameMode::Spectator,
            reserved: cfg.reserved,
            strategy: self.strategy,
            yaw: p.y_rot,
            pitch: p.x_rot,
            shift,
            bbox: p.bbox(),
            eye: Self::eye(p).eye,
            hungry: p.can_eat(false),
        }
    }

    /// Context.trace：下一下会点在哪。
    fn trace(&self, state: State, cfg: &Config, p: &Player, inv: &Inventory, shift: bool, e: &Edits) -> Traced {
        let index = self.hits.len();
        if index >= self.mode.clicks() {
            return Traced::None;
        }
        let eye = Self::eye(p);
        let held = inv.selected_stack();
        let name = held.map_or("", |s| s.name());
        let empty_bucket = name == "bucket";
        let full_bucket = name.ends_with("_bucket") && name != "bucket";
        let item = held.map_or(world::AIR, |s| s.id);
        let ray = || {
            let h = if empty_bucket { pick_fluid(e, eye.eye, eye.look, MAX_REACH, true) } else { pick_block(e, eye.eye, eye.look, MAX_REACH) };
            h.map(|h| Hit { pos: h.pos, face: h.normal, point: h.point, inside: h.inside })
        };
        let replaceable = |pos: IVec3| {
            let Some(h) = ray() else { return false };
            e.can_replace(item, Use { pos, face: sim::place::dir_of(h.face), point: h.point, inside: h.inside, yaw: p.y_rot, pitch: p.x_rot, shift })
        };
        let first = First {
            ray: &ray,
            replaceable: &replaceable,
            placing: !matches!(state, State::Break | State::Interact | State::Copy),
            quick: self.quick,
            bucket: full_bucket && state == State::Interact,
        };
        shape::trace(self.mode, &cfg.features(self.mode), index, &eye, &first, &self.hits)
    }

    /// 体积：点过的格子外框（或者剪贴板）× 图案倍数。
    fn volume(&self, state: State, hits: &[Hit]) -> i64 {
        let base = if state == State::Paste {
            self.snapshot.volume()
        } else if hits.is_empty() {
            0
        } else {
            let (lo, hi) = bounds(hits);
            let s = hi - lo + 1;
            s.x as i64 * s.y as i64 * s.z as i64
        };
        (base as f64 * self.pattern.multiplier() as f64) as i64
    }

    /// 没在建时按手里的东西猜要做什么（getContextTraced）。
    fn guess(&self, inv: &Inventory) -> State {
        if self.state != State::Idle {
            return self.state;
        }
        if self.clip {
            if self.snapshot.is_empty() { State::Copy } else { State::Paste }
        } else if is_block(inv) {
            State::Place
        } else if inv.selected_stack().is_some_and(|s| s.durability() > 0) {
            State::Break
        } else {
            State::Interact
        }
    }

    /// 收集要做的格子（collectInteractions + BatchBuildSession.create）。
    fn ops(&self, state: State, hits: &[Hit], cfg: &Config, inv: &Inventory, who: &build::Who, e: &mut Edits) -> Vec<Op> {
        let Some(h0) = hits.first().copied() else { return Vec::new() };
        let at = |pos: IVec3, what: What| Op { pos, face: h0.face, at: h0.point + (pos - h0.pos).as_dvec3(), inside: h0.inside, what };
        let base: Vec<Op> = match state {
            State::Idle => Vec::new(),
            State::Paste => self.snapshot.ids.iter().map(|&(rel, id)| at(h0.pos + rel, What::Update(Some(id)))).collect(),
            _ => {
                let pts: Vec<IVec3> = hits.iter().map(|h| h.pos).collect();
                let what = match state {
                    State::Break | State::Place => What::Update(Some(world::AIR)),
                    State::Interact => What::Interact,
                    _ => What::Copy,
                };
                shape::collect(self.mode, &cfg.features(self.mode), &pts).list.into_iter().map(|p| at(p, what)).collect()
            }
        };
        let b = pattern::Build {
            base: &base,
            placing: state == State::Place,
            hand: inv.selected_stack().map(|s| s.id),
            seed: self.seed,
            survival: !who.creative,
        };
        let bbox = who.bbox;
        pattern::apply(&self.pattern, &b, inv, &mut |item, op| e.placement_state(item, who.use_at(op), &bbox))
    }

    /// 提示框的内容（showSummaryTooltip）。
    fn tip_body(&self, cfg: &Config, batch: Option<&Batch>) -> TipBody {
        let mut b = TipBody { icon: self.mode, ..Default::default() };
        match batch {
            Some(bt) => {
                b.items = bt.summary();
                if b.items.is_empty() {
                    b.note = Some("effortless.build.summary.no_item_summary");
                }
            }
            None => b.note = Some("effortless.build.summary.pending_item_summary"),
        }
        b.rows.push(("effortless.build.summary.structure".into(), format!("effortless.mode.{}", self.mode.name())));
        b.rows.push(("effortless.option.replace".into(), format!("effortless.action.{}", self.strategy.name())));
        let f = cfg.features(self.mode);
        for &ft in self.mode.features() {
            b.rows.push((format!("effortless.option.{}", ft.category()), format!("effortless.action.{}", ft.names()[f.get(ft) as usize])));
        }
        if self.pattern.enabled {
            b.rows.push(("effortless.build.summary.pattern".into(), "effortless.build.summary.pattern_enabled".into()));
        }
        b
    }

    fn tick_tips(&mut self) {
        for t in &mut self.tips {
            t.alive += 1;
            t.left -= 1;
        }
        self.tips.retain(|t| t.left >= 0);
    }

    /// TooltipRenderer.showEntry：同一个 (id, 优先级) 换内容；正在淡出的重新淡入。immediate = 直接显示。
    fn show_tip(&mut self, id: u64, priority: i32, body: TipBody, immediate: bool) {
        let mut t = Tip { id, priority, alive: 0, left: TIP_ALIVE, body };
        if let Some(i) = self.tips.iter().position(|o| o.id == id && o.priority == priority) {
            let old = self.tips.remove(i);
            if !immediate {
                if old.left < TIP_FADE {
                    let k = old.left as f32 / TIP_FADE as f32;
                    t.alive = (TIP_FADE as f32 * k * k) as i32;
                } else {
                    t.alive = old.alive;
                }
            }
        }
        if immediate {
            t.alive = TIP_FADE;
        }
        self.tips.push(t);
    }

    /// hideEntry（不立刻）：10 刻内淡出。
    fn hide_tips(&mut self, priority: i32) {
        for t in self.tips.iter_mut().filter(|t| t.priority == priority) {
            t.left = t.left.min(TIP_FADE);
            t.alive = TIP_FADE;
        }
    }

    fn chat(&mut self, msg: Line) {
        self.out.push(Out::Chat(Line::system(msg)));
    }

    /// 每刻（onClientTick）：重新算预览、提示框、快捷栏上面那行字。`e` 只看不写。
    pub fn tick(&mut self, cfg: &Config, p: &Player, inv: &Inventory, shift: bool, keys_down: bool, e: &mut Edits) {
        self.tick_tips();
        if self.cooldown > 0 && !keys_down {
            self.cooldown -= 1;
        }
        if !p.alive() {
            self.reset();
        }
        if self.disabled() || p.mode == GameMode::Spectator {
            if self.bar_shown {
                self.out.push(Out::Bar(Line::default()));
                self.bar_shown = false;
            }
            self.preview = Preview::default();
            self.hide_tips(0);
            return;
        }
        if !self.active(cfg) {
            self.hide_tips(0);
            self.preview = Preview::default();
            if self.bar_shown {
                self.out.push(Out::Bar(Line::default()));
                self.bar_shown = false;
            }
            return;
        }
        self.seed = self.random();
        let state = self.guess(inv);
        let traced = self.trace(state, cfg, p, inv, shift, e);
        let mut hits = self.hits.clone();
        if let Traced::Hit(h) = traced {
            hits.push(h);
        }
        let missing = traced == Traced::Miss;
        let volume = self.volume(state, &hits);
        let who = self.who(cfg, p, shift);
        self.preview = Preview { bounds: (!hits.is_empty()).then(|| bounds(&hits)), hits: hits.iter().map(|h| h.pos).collect(), ..Default::default() };
        if hits.is_empty() || volume > cfg.max_render {
            self.preview.skipped = volume > cfg.max_render;
            let body = self.tip_body(cfg, None);
            self.show_tip(0, 0, body, false);
        } else {
            let ops = self.ops(state, &hits, cfg, inv, &who, e);
            let mut copy = inv.clone();
            let (done, _) = build::run(&ops, &who, &mut copy, e, false);
            let batch = Batch { state, mode: self.mode, done };
            let body = self.tip_body(cfg, Some(&batch));
            self.show_tip(0, 0, body, false);
            self.preview.done = batch.done;
            self.preview.outlines = outlines(&self.preview.done);
        }
        // showBuildMessage
        let bar = if !missing && !hits.is_empty() {
            let (lo, hi) = bounds(&hits);
            let s = if state == State::Paste { self.snapshot.size() } else { hi - lo + 1 };
            let mut dims: Vec<String> = [s.x, s.y, s.z].iter().filter(|&&v| v > 1).map(|v| v.to_string()).collect();
            if dims.is_empty() {
                dims.push("1".into());
            }
            Line::tr_args(&format!("effortless.state.{}.build_mode", state.key()), 0xFFFFFF, vec![format!("effortless.mode.{}", self.mode.name())])
                .push(Line::raw(format!(" ({}=", dims.join("x")), 0xFFFFFF))
                .push(Line::raw(volume.to_string(), if volume > MAX_VOLUME { 0xFF5555 } else { 0xFFFFFF }))
                .push(Line::raw(")", 0xFFFFFF))
        } else {
            Line::tr_args(&format!("effortless.state.{}.build_mode", state.key()), 0xFFFFFF, vec![format!("effortless.mode.{}", self.mode.name())])
        };
        self.out.push(Out::Bar(bar));
        self.bar_shown = true;
        if self.last_volume != volume {
            self.last_volume = volume;
            if !hits.is_empty() {
                self.out.push(Out::Tick(sound_at(p, hits.iter().map(|h| h.pos), 3.0)));
            }
        }
    }

    /// 点了一下（onPlayerInteract）。返回 true = 吃掉了这一下（不交给原来的挖 / 放）。`e` 会写回世界。
    pub fn click(&mut self, c: Click, cfg: &Config, p: &Player, inv: &mut Inventory, shift: bool, e: &mut Edits) -> bool {
        if !self.active(cfg) || p.mode == GameMode::Spectator {
            return false;
        }
        if self.cooldown > 0 {
            return true;
        }
        self.cooldown = 1;
        let state = match c {
            Click::Attack if self.clip => State::Copy,
            Click::Attack => State::Break,
            Click::Use if self.clip => State::Paste,
            Click::Use if is_block(inv) => State::Place,
            Click::Use => State::Interact,
        };
        let state = if self.clip && state == State::Paste && self.snapshot.is_empty() { State::Copy } else { state };
        let traced = self.trace(state, cfg, p, inv, shift, e);
        let h = match traced {
            Traced::None => {
                self.reset();
                return true;
            }
            Traced::Miss => {
                let eye = Self::eye(p);
                let far = pick_block(e, eye.eye, eye.look, 4096.0).map_or(-1.0, |h| h.point.distance(eye.eye));
                let d = if far < 0.0 { "∞".to_string() } else { format!("{far:.0}") };
                self.chat(Line::tr("effortless.message.building.client.cannot_reach_target", 0xFFFFFF).push(Line::raw(format!(" ({d}/{MAX_REACH:.0})"), 0xFF5555)));
                self.reset();
                return true;
            }
            Traced::Hit(h) => h,
        };
        if self.building() && state != self.state {
            self.chat(Line::tr(&format!("effortless.message.building.client.{}", canceled(self.state)), 0xFFFFFF));
            self.reset();
            return true;
        }
        if !self.building() && state == State::Copy && c == Click::Attack && !self.snapshot.is_empty() {
            self.chat(Line::tr("effortless.message.building.client.structure_pasting_canceled", 0xFFFFFF));
            self.snapshot = Snapshot::default();
            self.reset();
            return true;
        }
        let mut hits = self.hits.clone();
        hits.push(h);
        let volume = self.volume(state, &hits);
        if volume > MAX_VOLUME {
            self.chat(
                Line::tr(&format!("effortless.message.building.client.{}", too_large(state)), 0xFFFFFF)
                    .push(Line::raw(format!(" ({volume}/{MAX_VOLUME})"), 0xFF5555)),
            );
            self.reset();
            return true;
        }
        self.state = state;
        self.hits = hits;
        let fulfilled = state == State::Paste && self.hits.len() == 1 || self.hits.len() >= self.mode.clicks();
        if fulfilled {
            self.commit(state, cfg, p, inv, shift, e);
        }
        true
    }

    /// 点够了：真做（BuildSession.commit）。
    fn commit(&mut self, state: State, cfg: &Config, p: &Player, inv: &mut Inventory, shift: bool, e: &mut Edits) {
        let hits = std::mem::take(&mut self.hits);
        let id = self.ctx_id;
        self.reset();
        let who = self.who(cfg, p, shift);
        let ops = self.ops(state, &hits, cfg, inv, &who, e);
        let (done, broke) = build::run(&ops, &who, inv, e, true);
        let batch = Batch { state, mode: self.mode, done };
        if state == State::Copy {
            let h0 = hits[0].pos;
            let ids: Vec<(IVec3, BlockId)> = batch.done.iter().filter(|d| d.res.ok() && d.before != world::AIR).map(|d| (d.op.pos - h0, d.before)).collect();
            if !ids.is_empty() {
                let snap = Snapshot::new(String::new(), now_ms(), ids);
                self.out.push(Out::History(snap.clone()));
                self.snapshot = snap;
            }
        }
        let body = self.tip_body(cfg, Some(&batch));
        self.show_tip(id, 1024, body, true);
        let at = sound_at(p, hits.iter().map(|h| h.pos), 12.0);
        self.out.push(Out::Sounds(build::sounds(&batch.done), at));
        if broke {
            self.out.push(Out::ToolBroke);
        }
        self.out.push(Out::Swing);
        if batch.affected() > 0 && state != State::Copy {
            self.redo.clear();
            self.undo.push(batch);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
    }

    /// 撤销 / 重做：把成功改过的格子改回 before（照样要工具、要物品）。
    fn revert(&mut self, redo: bool, cfg: &Config, p: &Player, inv: &mut Inventory, shift: bool, e: &mut Edits) {
        let from = if redo { &mut self.redo } else { &mut self.undo };
        let Some(b) = from.pop() else {
            let key = if redo { "effortless.history.nothing_to_redo" } else { "effortless.history.nothing_to_undo" };
            self.chat(Line::tr(key, 0xFFFFFF));
            return;
        };
        let ops: Vec<Op> = b.done.iter().rev().filter(|d| d.res == Res::Success && matches!(d.op.what, What::Update(_))).map(|d| Op { what: What::Update(Some(d.before)), ..d.op }).collect();
        let who = self.who(cfg, p, shift);
        let (done, broke) = build::run(&ops, &who, inv, e, true);
        let back = Batch { state: b.state, mode: b.mode, done };
        let at = sound_at(p, back.done.iter().map(|d| d.op.pos), 12.0);
        self.out.push(Out::Sounds(build::sounds(&back.done), at));
        if broke {
            self.out.push(Out::ToolBroke);
        }
        let key = if redo { "effortless.message.history.server.redo" } else { "effortless.message.history.server.undo" };
        self.chat(Line::tr_args(key, 0xFFFFFF, vec![format!("effortless.state.{}", b.state.key()), back.affected().to_string()]));
        if redo { self.undo.push(back) } else { self.redo.push(back) }
    }

    pub fn undo(&mut self, cfg: &Config, p: &Player, inv: &mut Inventory, shift: bool, e: &mut Edits) {
        self.revert(false, cfg, p, inv, shift, e);
    }

    pub fn redo(&mut self, cfg: &Config, p: &Player, inv: &mut Inventory, shift: bool, e: &mut Edits) {
        self.revert(true, cfg, p, inv, shift, e);
    }

    pub fn toggle_clip(&mut self) {
        self.set_clip(!self.clip);
        let v = if self.clip { "effortless.action.clipboard_enabled" } else { "effortless.action.clipboard_disabled" };
        self.chat(Line::tr_args("effortless.message.building.server.toggle_clipboard", 0xFFFFFF, vec![v.into()]));
    }

    pub fn toggle_pattern(&mut self) {
        self.pattern.enabled = !self.pattern.enabled;
        let v = if self.pattern.enabled { "effortless.build.summary.pattern_enabled" } else { "effortless.build.summary.pattern_disabled" };
        self.chat(Line::tr_args("effortless.message.building.server.toggle_pattern", 0xFFFFFF, vec![v.into()]));
    }

    pub fn toggle_replace(&mut self) {
        self.strategy = self.strategy.next();
        let v = format!("effortless.action.{}", self.strategy.name());
        self.chat(Line::tr_args("effortless.message.building.server.toggle_replace", 0xFFFFFF, vec![v]));
    }

    /// 剪贴板里的结构转、翻、挪（EffortlessClientManager 的剪贴板按键）。
    pub fn transform(&mut self, t: Transform) {
        if self.snapshot.is_empty() {
            return;
        }
        self.snapshot.transform(t);
    }

    /// 按玩家朝向挪剪贴板。
    pub fn nudge(&mut self, n: Nudge, p: &Player) {
        let yaw = p.y_rot.to_radians() as f64;
        // 玩家正前方（水平最近的轴）
        let (fx, fz) = (-yaw.sin(), yaw.cos());
        let fwd = if fx.abs() > fz.abs() { IVec3::new(fx.signum() as i32, 0, 0) } else { IVec3::new(0, 0, fz.signum() as i32) };
        let left = IVec3::new(fwd.z, 0, -fwd.x);
        let d = match n {
            Nudge::Forward => fwd,
            Nudge::Backward => -fwd,
            Nudge::Left => left,
            Nudge::Right => -left,
            Nudge::Up => IVec3::Y,
            Nudge::Down => -IVec3::Y,
        };
        self.transform(Transform::Move(d));
    }
}

fn canceled(s: State) -> &'static str {
    match s {
        State::Break => "block_breaking_canceled",
        State::Place => "block_placing_canceled",
        State::Interact => "block_interacting_canceled",
        State::Copy => "structure_copying_canceled",
        State::Paste => "structure_pasting_canceled",
        State::Idle => "build_canceled",
    }
}

fn too_large(s: State) -> &'static str {
    match s {
        State::Break => "block_break_volume_too_large",
        State::Interact => "block_interact_volume_too_large",
        State::Copy => "structure_copy_volume_too_large",
        State::Paste => "structure_paste_volume_too_large",
        _ => "block_place_volume_too_large",
    }
}

/// 按颜色把格子分组，算每组的轮廓。
fn outlines(done: &[Done]) -> Vec<(u32, Vec<(IVec3, usize, i32)>)> {
    let mut groups: Vec<(u32, world::fast::Set<IVec3>)> = Vec::new();
    for d in done {
        let Some(c) = d.color() else { continue };
        match groups.iter_mut().find(|g| g.0 == c) {
            Some(g) => _ = g.1.insert(d.op.pos),
            None => groups.push((c, std::iter::once(d.op.pos).collect())),
        }
    }
    groups.into_iter().map(|(c, cells)| (c, draw::cluster(&cells))).collect()
}

/// 声音在哪响：视线上，离眼睛 min(到最近那格的距离, max)。
fn sound_at(p: &Player, cells: impl Iterator<Item = IVec3>, max: f64) -> DVec3 {
    let e = Eff::eye(p);
    let d = cells.map(|c| e.eye.distance(c.as_dvec3() + 0.5)).fold(f64::INFINITY, f64::min);
    e.eye + e.look * if d.is_finite() { d.min(max) } else { 0.0 }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// 撤销最多记几次。
const HISTORY: usize = 64;
/// 提示框停留 / 淡入淡出（刻）。
pub const TIP_ALIVE: i32 = 30;
pub const TIP_FADE: i32 = 10;
