//! 客户端这边的渲染器（openspec 变更 render-thread，design.md D1～D7）。
//!
//! 真的 `gfx::Renderer` 在渲染线程上，包在 [`Canvas`] 里。[`Painter`] 是它在客户端逻辑这边的样子：每帧发一个
//! [`Packet`]，少见的操作发过去等回话；尺寸、统计这些读渲染线程写回的上一次的值，不等。

use crate::late::{Aim, Mouse, apply};
use crate::render_thread::{Draw, RenderHandle};
use crate::uploads::Uploads;
use gfx::pack::{Builder, PackSource, Programs, Scene};
use gfx::{Environment, FrameInput, GuiDraw, PostSystem, PresentPolicy, Renderer, STAGES, Shot, SkinPatch, TerrainStats, UiFrame};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use winit::platform::windows::WindowExtWindows;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle, RawWindowHandle};

/// 一帧要画的，整个交给渲染线程。
#[derive(Default)]
pub struct Packet {
    /// 没有就只画菜单。
    pub scene: Option<(FrameInput, Environment)>,
    pub gui: GuiDraw,
    pub ui: Option<UiFrame>,
    /// 逻辑用上的最后一次鼠标事件。
    pub input: Option<Instant>,
    /// 能补视角时才有。
    pub aim: Option<Aim>,
}

/// 和帧包一起过去的零碎，由 [`Painter`] 攒着。
struct Extra {
    seq: u64,
    up: Uploads,
    pack_scene: Option<Scene>,
    size: (u32, u32),
    policy: PresentPolicy,
    blur: f32,
    skins: Vec<SkinPatch>,
    shot: bool,
    bare: bool,
}

/// 显卡和驱动，建好以后不变。
#[derive(Clone, Default)]
pub struct Info {
    pub gpu: String,
    /// 哪家的；` (dGPU)` 这样的哪一类（F3 用）。
    pub vendor: &'static str,
    pub kind: &'static str,
    pub driver: String,
    pub present_mode: String,
    pub geometry: bool,
    /// 着色器能往图像里写。
    pub storage: bool,
}

/// 渲染线程写回的，逻辑每帧抄一份。
#[derive(Clone, Default)]
pub struct View {
    pub extent: (u32, u32),
    pub pack: Option<String>,
    pub sun_tilt: Option<f32>,
    pub shadow_distance: Option<f32>,
    pub taa_blend: Option<f32>,
    /// 开着原版光照模块
    pub vanilla_light: bool,
}

/// 画完的一帧。
#[derive(Clone, Copy)]
pub struct Done {
    /// 提交完的时刻。
    pub at: Instant,
    pub presented: bool,
    /// 画的是世界（不是只有菜单）。
    pub world: bool,
    pub gpu_ms: Option<f32>,
    pub stats: TerrainStats,
    /// 这一帧实际用上的最后一次鼠标事件。
    pub input: Option<Instant>,
}

#[derive(Default)]
struct Back {
    view: View,
    /// 上传队列合并到第几包了。
    seq: u64,
    /// 还没传上显卡的网格、光照有几个，和其中地形网格的 (级, x, z)。
    left: (usize, Vec<(u32, i32, i32)>),
    done: Vec<Done>,
    shot: Option<Shot>,
    bare: Option<Shot>,
}

fn lock(b: &Mutex<Back>) -> MutexGuard<'_, Back> {
    b.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 渲染线程上的。
pub struct Canvas {
    pub r: Renderer,
    held: Uploads,
    seq: u64,
    back: Arc<Mutex<Back>>,
    mouse: Arc<Mouse>,
    /// 建渲染器用过的贴图，等着还回去（界面的图标还要用）。
    assets: Option<gfx::TerrainAssets>,
}

impl Canvas {
    fn report(&mut self, done: Option<Done>) {
        let post = self.r.post();
        let [sun_tilt, shadow_distance, taa_blend] = ["sun_tilt", "shadow_distance", "taa_blend"].map(|id| post.engine_param(id));
        let vanilla_light = post.modules.iter().any(|m| m.enabled && m.file == "vanilla_light.wgsl");
        let view = View { extent: self.r.extent(), pack: self.r.pack_name().map(str::to_string), sun_tilt, shadow_distance, taa_blend, vanilla_light };
        let (shot, bare) = (self.r.take_shot(), self.r.take_bare());
        let left = (self.held.meshes.len(), self.held.waiting().collect());
        let mut b = lock(&self.back);
        (b.view, b.seq, b.left) = (view, self.seq, left);
        b.done.extend(done);
        if shot.is_some() {
            b.shot = shot;
        }
        if bare.is_some() {
            b.bare = bare;
        }
    }
}

impl Draw for Canvas {
    type Frame = Box<(Packet, PacketExtra)>;

    fn draw(&mut self, frame: Self::Frame) -> Result<(), String> {
        let (mut p, PacketExtra(x)) = *frame;
        self.r.resize(x.size);
        self.r.set_policy(x.policy);
        self.r.post().chain.menu_blur = x.blur;
        x.skins.into_iter().for_each(|s| self.r.put_skin(s));
        if x.shot {
            self.r.want_shot();
        }
        if x.bare {
            self.r.want_bare();
        }
        if let Some(s) = x.pack_scene {
            self.r.set_pack_scene(s);
        }
        self.held.merge(x.up);
        self.seq = x.seq;
        let before = (self.held.meshes.len(), self.held.lights.len());
        let (mut input, aim, mouse) = (p.input, p.aim, &self.mouse);
        let mut late = |i: &mut FrameInput, s: &mut Scene| {
            let Some(aim) = &aim else { return };
            let (turn, at) = aim.catch_up(mouse);
            input = at.or(input);
            if let Some(turn) = turn {
                apply(&turn, i, s);
            }
        };
        let u = &mut self.held;
        let world = p.scene.as_mut().map(|(i, e)| (i, &*e));
        let got = self.r.render(world, p.ui, &p.gui, &mut u.removals, &mut u.meshes, &mut u.lights, &mut late).map_err(|e| e.to_string())?;
        profile::frame_mark();
        self.held.taken(before);
        let done = Done { at: Instant::now(), presented: got.presented, world: p.scene.is_some(), gpu_ms: got.gpu_ms, stats: self.r.stats(), input };
        self.report(Some(done));
        Ok(())
    }
}

/// [`Extra`] 只由 [`Painter::send`] 造。
pub struct PacketExtra(Extra);

/// 发走了、还没并进渲染线程那份的网格。
struct Sent {
    seq: u64,
    count: usize,
    keys: Vec<(u32, i32, i32)>,
}

pub struct Painter {
    thread: RenderHandle<Canvas>,
    back: Arc<Mutex<Back>>,
    pub info: Info,
    /// 上一次 [`Self::sync`] 时的。
    pub view: View,
    left: (usize, Vec<(u32, i32, i32)>),
    sent: VecDeque<Sent>,
    seq: u64,
    size: (u32, u32),
    policy: PresentPolicy,
    pack_scene: Option<Scene>,
    skins: Vec<SkinPatch>,
    bare: bool,
    shot: bool,
    map: bool,
    /// 开着哪些后处理效果，和菜单背景的模糊。
    effects: Vec<String>,
    blur: f32,
}

/// 建渲染器要的，除了窗口。
pub struct Setup {
    pub size: (u32, u32),
    pub policy: PresentPolicy,
    pub assets: gfx::TerrainAssets,
    pub skins: Vec<SkinPatch>,
    pub mobs: gfx::MobModels,
    pub shaders: std::path::PathBuf,
}

impl Painter {
    /// 开渲染线程、在那边建渲染器，等它建好；方块贴图用完还回来。`wake` 从渲染线程调。
    pub fn new(window: &winit::window::Window, s: Setup, mouse: Arc<Mouse>, wake: impl Fn() + Send + 'static) -> Result<(Self, gfx::TerrainAssets), String> {
        let say = |e: &dyn std::fmt::Display| e.to_string();
        // 窗口是窗口线程建的，别的线程上 `window_handle` 不给。SAFETY：句柄只拿来建交换链，窗口在渲染器销毁以后才关（D7）
        let handle = unsafe { window.window_handle_any_thread() };
        // 句柄里是整数，可以交给别的线程（D1）
        let handles = (window.display_handle().map_err(|e| say(&e))?.as_raw(), handle.map_err(|e| say(&e))?.as_raw());
        let (RawDisplayHandle::Windows(display), RawWindowHandle::Win32(window)) = handles else { return Err("只会在 Windows 的窗口上画".into()) };
        let back = Arc::<Mutex<Back>>::default();
        let (b, size, policy) = (back.clone(), s.size, s.policy);
        let make = move || {
            let topo = jobs::topology();
            jobs::pin_current_thread(&topo, &topo.performance);
            let r = Renderer::new(display.into(), window.into(), s.size, s.policy, &s.assets, s.skins, &s.mobs, s.shaders).map_err(|e| e.to_string())?;
            Ok(Canvas { r, held: Uploads::default(), seq: 0, back: b, mouse, assets: Some(s.assets) })
        };
        let thread = RenderHandle::spawn(make, wake).map_err(|e| format!("开不了渲染线程：{e}"))?;
        let mut p = Self {
            thread,
            back,
            info: Info::default(),
            view: View::default(),
            left: Default::default(),
            sent: VecDeque::new(),
            seq: 0,
            size,
            policy,
            pack_scene: None,
            skins: Vec::new(),
            shot: false,
            bare: false,
            map: false,
            effects: Vec::new(),
            blur: 0.0,
        };
        let (info, assets) = p.call(|c| {
            let info = Info { gpu: c.r.gpu_name().into(), vendor: c.r.gpu_vendor(), kind: c.r.gpu_kind(), driver: c.r.driver().into(), present_mode: c.r.present_mode(), geometry: c.r.geometry_shader(), storage: c.r.storage_writes() };
            (info, c.assets.take().unwrap_or_default())
        })?;
        p.info = info;
        Ok((p, assets))
    }

    /// 能不能做下一帧：渲染线程把上一包取走了。
    pub fn ready(&self) -> bool {
        self.thread.ready()
    }

    /// 渲染线程停了的原因。
    pub fn fault(&self) -> Option<String> {
        self.thread.fault()
    }

    /// 抄一份渲染线程写回的。
    pub fn sync(&mut self) {
        let b = lock(&self.back);
        self.view.clone_from(&b.view);
        self.left.clone_from(&b.left);
        while self.sent.front().is_some_and(|s| s.seq <= b.seq) {
            self.sent.pop_front();
        }
    }

    /// 上次取过以后画完的帧。
    pub fn done(&mut self) -> Vec<Done> {
        std::mem::take(&mut lock(&self.back).done)
    }

    /// 发一帧。先看过 [`Self::ready`]；渲染线程停了时这一帧就不要了。
    pub fn send(&mut self, p: Packet, up: Uploads) {
        self.seq += 1;
        if !up.meshes.is_empty() {
            self.sent.push_back(Sent { seq: self.seq, count: up.meshes.len(), keys: up.waiting().collect() });
        }
        let x = Extra {
            seq: self.seq,
            up,
            pack_scene: self.pack_scene.take(),
            size: self.size,
            policy: self.policy,
            blur: self.blur,
            skins: std::mem::take(&mut self.skins),
            shot: std::mem::take(&mut self.shot),
            bare: std::mem::take(&mut self.bare),
        };
        let _ = self.thread.send(Box::new((p, PacketExtra(x))));
    }

    /// 在渲染线程上做一件事，等它做完；排在已经发走的帧后面。
    pub fn call<R: Send + 'static>(&mut self, f: impl FnOnce(&mut Canvas) -> R + Send + 'static) -> Result<R, String> {
        let r = self.thread.call(move |c| {
            let r = f(c);
            c.report(None);
            r
        });
        self.sync();
        r
    }

    /// 改光影模块。
    pub fn post<R: Send + 'static>(&mut self, f: impl FnOnce(&mut PostSystem) -> R + Send + 'static) -> Result<R, String> {
        self.call(|c| f(c.r.post()))
    }

    /// 网格都传上显卡了。`unsent` 是还没发走的。
    pub fn landed(&self, unsent: &Uploads) -> bool {
        unsent.meshes.is_empty() && self.left.0 == 0 && self.sent.iter().all(|s| s.count == 0)
    }

    /// 还没传上显卡的地形网格的 (级, x, z)。
    pub fn waiting(&self, unsent: &Uploads) -> HashSet<(u32, i32, i32)> {
        unsent.waiting().chain(self.sent.iter().flat_map(|s| s.keys.iter().copied())).chain(self.left.1.iter().copied()).collect()
    }

    pub fn extent(&self) -> (u32, u32) {
        self.view.extent
    }

    pub fn pack_name(&self) -> Option<&str> {
        self.view.pack.as_deref()
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        self.size = size;
    }

    pub fn set_policy(&mut self, policy: PresentPolicy) {
        self.policy = policy;
    }

    pub fn put_skin(&mut self, p: SkinPatch) {
        self.skins.push(p);
    }

    pub fn set_pack_scene(&mut self, s: Scene) {
        self.pack_scene = Some(s);
    }

    /// 下一帧连界面一起截下来，过几帧用 [`Self::take_shot`] 取。
    pub fn want_shot(&mut self) {
        self.shot = true;
    }

    pub fn take_shot(&mut self) -> Option<Shot> {
        lock(&self.back).shot.take()
    }

    /// 同 [`Self::want_shot`]，只有世界、没有界面；用 [`Self::take_bare`] 取。
    pub fn want_bare(&mut self) {
        self.bare = true;
    }

    pub fn take_bare(&mut self) -> Option<Shot> {
        lock(&self.back).bare.take()
    }

    pub fn set_panorama(&mut self, p: gfx::Panorama) -> Result<(), String> {
        self.call(move |c| c.r.set_panorama(&p).map_err(|e| e.to_string()))?
    }

    pub fn enable_map(&mut self) -> Result<(), String> {
        if !self.map {
            self.call(|c| c.r.enable_map().map_err(|e| e.to_string()))??;
            self.map = true;
        }
        Ok(())
    }

    /// 换资源包：地形网格全部重做，没传的不要了。贴图用完还回来。
    pub fn set_assets(&mut self, assets: gfx::TerrainAssets) -> Result<gfx::TerrainAssets, String> {
        self.call(move |c| {
            c.held.clear_terrain();
            c.r.set_assets(&assets).map(|()| assets).map_err(|e| e.to_string())
        })?
    }

    /// 方块贴图最远用到第几级 mip（0 = 不用）。
    pub fn set_mip_levels(&mut self, levels: u32) -> Result<(), String> {
        self.call(move |c| c.r.set_mip_levels(levels).map_err(|e| e.to_string()))?
    }

    /// 换动物的模型和贴图。
    pub fn set_mobs(&mut self, models: gfx::MobModels) -> Result<(), String> {
        self.call(move |c| c.r.set_mobs(&models).map_err(|e| e.to_string()))?
    }

    /// 退出世界。
    pub fn clear_world(&mut self) {
        let _ = self.call(|c| {
            c.held = Uploads::default();
            c.r.clear_world();
        });
        // 旧世界的帧不算到下一个世界的计时里
        self.done();
    }

    pub fn set_pack(&mut self, source: Option<(PackSource, Programs)>) -> Result<(), String> {
        self.call(|c| c.r.set_pack(source).map_err(|e| e.to_string()))?
    }

    /// 截图视图用：屏幕上这些点（-1～1，y 朝上）看过去是不是云，见 `gfx::Renderer::pack_cloud_at`。
    pub fn pack_clouds_at(&mut self, points: Vec<[f32; 2]>, margin: f32) -> Result<Vec<Option<bool>>, String> {
        self.call(move |c| points.into_iter().map(|p| c.r.pack_cloud_at(p, margin)).collect())
    }

    pub fn pack_builder(&mut self) -> Result<Builder, String> {
        self.call(|c| c.r.pack_builder())
    }

    /// 玩家身上有哪些后处理效果。每帧调，没变就不做事；变了先在这边把文件读好。
    pub fn set_post_effects(&mut self, ids: &[String], blur: f32, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<(), String> {
        self.blur = blur;
        if self.effects == ids {
            return Ok(());
        }
        self.effects = ids.to_vec();
        let names = ids.iter().filter_map(|i| i.split_once(':')).map(|(space, path)| format!("assets/{space}/post_effect/{path}.json"));
        let files: HashMap<String, Vec<u8>> = names.filter_map(|n| read(&n).map(|b| (n, b))).collect();
        let ids = ids.to_vec();
        self.call(move |c| c.r.set_post_effects(&ids, blur, &mut |n| files.get(n).cloned()).map_err(|e| e.to_string()))?
    }

    /// 资源换了：后处理效果的文件下次重新读。
    pub fn forget_effects(&mut self) {
        self.effects.iter_mut().for_each(String::clear);
        let _ = self.post(|p| p.chain.forget());
    }

    pub fn clear_stages(&mut self) {
        let _ = self.call(|c| c.r.clear_stages());
    }

    /// 各段平均几毫秒，和开着的光影模块各几毫秒。
    pub fn timings(&mut self) -> Result<([f32; STAGES.len()], Vec<(String, f32)>), String> {
        self.call(|c| (c.r.stages(), c.r.post().modules.iter().filter(|m| m.enabled).map(|m| (m.header.name.clone(), m.gpu_ms)).collect()))
    }
}
