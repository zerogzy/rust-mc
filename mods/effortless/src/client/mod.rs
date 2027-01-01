//! 客户端的状态：点过的几下、预览、提示框、设置（EffortlessClientStructureBuilder、Context、TooltipRenderer.Entry）。

pub mod app;
pub mod draw;
pub mod screens;
pub mod ui;
pub mod wheel;

pub use crate::work::{Batch, Build, Built, Done, MAX_REACH, MAX_VOLUME, Plan, Reverted, Snapshot, State, Strategy, Summary, Transform, bounds, build, pattern, shape};
use glam::{DVec3, IVec3};
use modapi::building::{sim, world};
use modapi::{PlayerItems, warn};
use pattern::Pattern;
use serde::{Deserialize, Serialize};
pub use shape::MODES;
use shape::{Eye, Features, First, Hit, Mode, Traced};
use std::path::Path;

/// 剪贴板历史留几个（存在设置文件里，太多会大）。
pub const CLIP_HISTORY: usize = 16;
use sim::collide::{pick_block, pick_fluid};
use sim::place::{Edits, Use};
use sim::player::{GameMode, Player};
use world::BlockId;
use world::blocks::reg;

const FILE: &str = "effortless.json";

/// 设置（ClientConfig 里要存的那些）。存在模组配置目录的 `effortless.json`。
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

    /// 没有就用默认的；读不懂的改个名留着。
    pub fn load(dir: &Path) -> Self {
        let f = dir.join(FILE);
        let Ok(b) = std::fs::read(&f) else { return Self::default() };
        serde_json::from_slice(&b).unwrap_or_else(|e| {
            warn(format!("轻松建造的设置 {FILE} 读不懂（{e}），用默认的，原文件改名为 {FILE}.damaged"));
            let _ = std::fs::rename(&f, f.with_extension("json.damaged"));
            Self::default()
        })
    }

    pub fn save(&self, dir: &Path) {
        let r = serde_json::to_vec_pretty(self).map_err(std::io::Error::other).and_then(|b| std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(FILE), b)));
        if let Err(e) = r {
            warn(format!("轻松建造的设置没存上：{e}"));
        }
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

/// 一下点击怎么处理了。
pub enum Took {
    /// 不要，还给平常的左右键。
    No,
    Yes,
    /// 点够了：提示框的编号、要做的一批。
    Build(u64, Box<Build>),
}

/// 手里那叠是不是方块物品（ItemStack.isBlock）。
fn is_block(inv: &PlayerItems) -> bool {
    inv.selected_stack().is_some_and(|s| reg().as_block(s.id).is_some())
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

    /// 0..1 的随机数（工具坏掉那一声的音高）。
    pub fn chance(&mut self) -> f32 {
        (self.random() as u64 >> 40) as f32 / (1u64 << 24) as f32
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
        build::Who::of(p, self.strategy, cfg.reserved, shift)
    }

    /// 照现在的设置，对着这几下点击要做什么。
    fn plan<'a>(&'a self, state: State, hits: &'a [Hit], cfg: &Config) -> Plan<'a> {
        Plan { state, mode: self.mode, features: cfg.features(self.mode), hits, pattern: &self.pattern, snapshot: &self.snapshot, seed: self.seed }
    }

    /// Context.trace：下一下会点在哪。
    fn trace(&self, state: State, cfg: &Config, p: &Player, inv: &PlayerItems, shift: bool, e: &Edits) -> Traced {
        let index = self.hits.len();
        if index >= self.mode.clicks() {
            return Traced::None;
        }
        let eye = Self::eye(p);
        let held = inv.selected_stack();
        let name = held.clone().map_or("", |s| s.name());
        let empty_bucket = name == "bucket";
        let full_bucket = name.ends_with("_bucket") && name != "bucket" || reg().mod_bucket(name).is_some();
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

    /// 没在建时按手里的东西猜要做什么（getContextTraced）。
    fn guess(&self, inv: &PlayerItems) -> State {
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
    pub fn tick(&mut self, cfg: &Config, p: &Player, inv: &PlayerItems, shift: bool, keys_down: bool, e: &mut Edits) {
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
        let volume = self.plan(state, &hits, cfg).volume();
        let who = self.who(cfg, p, shift);
        self.preview = Preview { bounds: (!hits.is_empty()).then(|| bounds(&hits)), hits: hits.iter().map(|h| h.pos).collect(), ..Default::default() };
        if hits.is_empty() || volume > cfg.max_render {
            self.preview.skipped = volume > cfg.max_render;
            let body = self.tip_body(cfg, None);
            self.show_tip(0, 0, body, false);
        } else {
            let ops = self.plan(state, &hits, cfg).ops(inv, &who, e);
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

    /// 点了一下（onPlayerInteract）。点够了的返回要交给权威一侧做的那一批（BuildSession.commit），做完用 [`Self::built`] 收结果。`e` 只看不写。
    pub fn click(&mut self, c: Click, cfg: &Config, p: &Player, inv: &PlayerItems, shift: bool, e: &mut Edits) -> Took {
        if !self.active(cfg) || p.mode == GameMode::Spectator {
            return Took::No;
        }
        if self.cooldown > 0 {
            return Took::Yes;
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
                return Took::Yes;
            }
            Traced::Miss => {
                let eye = Self::eye(p);
                let far = pick_block(e, eye.eye, eye.look, 4096.0).map_or(-1.0, |h| h.point.distance(eye.eye));
                let d = if far < 0.0 { "∞".to_string() } else { format!("{far:.0}") };
                self.chat(Line::tr("effortless.message.building.client.cannot_reach_target", 0xFFFFFF).push(Line::raw(format!(" ({d}/{MAX_REACH:.0})"), 0xFF5555)));
                self.reset();
                return Took::Yes;
            }
            Traced::Hit(h) => h,
        };
        if self.building() && state != self.state {
            self.chat(Line::tr(&format!("effortless.message.building.client.{}", canceled(self.state)), 0xFFFFFF));
            self.reset();
            return Took::Yes;
        }
        if !self.building() && state == State::Copy && c == Click::Attack && !self.snapshot.is_empty() {
            self.chat(Line::tr("effortless.message.building.client.structure_pasting_canceled", 0xFFFFFF));
            self.snapshot = Snapshot::default();
            self.reset();
            return Took::Yes;
        }
        let mut hits = self.hits.clone();
        hits.push(h);
        let volume = self.plan(state, &hits, cfg).volume();
        if volume > MAX_VOLUME {
            self.chat(
                Line::tr(&format!("effortless.message.building.client.{}", too_large(state)), 0xFFFFFF)
                    .push(Line::raw(format!(" ({volume}/{MAX_VOLUME})"), 0xFF5555)),
            );
            self.reset();
            return Took::Yes;
        }
        self.state = state;
        self.hits = hits;
        let fulfilled = state == State::Paste && self.hits.len() == 1 || self.hits.len() >= self.mode.clicks();
        if !fulfilled {
            return Took::Yes;
        }
        let (id, hits) = (self.ctx_id, std::mem::take(&mut self.hits));
        self.reset();
        Took::Build(id, Box::new(Build {
            state,
            mode: self.mode,
            features: cfg.features(self.mode),
            hits,
            pattern: self.pattern.clone(),
            // 只有粘贴用得着，别的不带
            snapshot: if state == State::Paste { self.snapshot.clone() } else { Snapshot::default() },
            seed: self.seed,
            strategy: self.strategy,
            reserved: cfg.reserved,
            shift,
        }))
    }

    /// 权威一侧做完了一批：提示框、声音、挥手，复制到的记进剪贴板。`id`、`hits` 是点够那时的；None = 没让做。
    pub fn built(&mut self, id: u64, hits: &[Hit], built: Option<Built>, cfg: &Config, p: &Player) {
        let Some(Built { batch, broke }) = built else { return };
        if batch.state == State::Copy {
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
    }

    /// 撤销、重做做完了。
    pub fn reverted(&mut self, r: Reverted, p: &Player) {
        let redo = r.redo;
        let Some(back) = r.what else {
            let key = if redo { "effortless.history.nothing_to_redo" } else { "effortless.history.nothing_to_undo" };
            self.chat(Line::tr(key, 0xFFFFFF));
            return;
        };
        self.out.push(Out::Sounds(back.sounds, along(p, back.distance, 12.0)));
        if back.broke {
            self.out.push(Out::ToolBroke);
        }
        let key = if redo { "effortless.message.history.server.redo" } else { "effortless.message.history.server.undo" };
        self.chat(Line::tr_args(key, 0xFFFFFF, vec![format!("effortless.state.{}", back.state.key()), back.affected.to_string()]));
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
    let eye = Eff::eye(p).eye;
    along(p, cells.map(|c| eye.distance(c.as_dvec3() + 0.5)).fold(f64::INFINITY, f64::min), max)
}

/// 视线上离眼睛 min(`d`, `max`) 的地方；`d` 是无穷（一格也没有）时就在眼睛那里。
fn along(p: &Player, d: f64, max: f64) -> DVec3 {
    let e = Eff::eye(p);
    e.eye + e.look * if d.is_finite() { d.min(max) } else { 0.0 }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// 提示框停留 / 淡入淡出（刻）。
pub const TIP_ALIVE: i32 = 30;
pub const TIP_FADE: i32 = 10;
