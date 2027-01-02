//! 图形层：直接用 Vulkan 1.3（ash）。
//!
//! 每帧：地形 + 实体写 G-buffer（反照率、法线、深度）→ 光影模块链（post）→ 拷到交换链 → 叠加调参面板（egui）。

pub mod backdrop;
pub mod context;
pub mod entity;
pub mod glass;
pub mod gui;
pub mod lightvol;
pub mod mem;
pub mod mobs;
pub mod models;
pub mod pack;
pub mod post;
pub mod shadow;
pub mod swapchain;
pub mod terrain;
pub mod textures;

pub use ash::vk;
pub use backdrop::{Backdrop, Panorama};
pub use context::{Gpu, InitError};
pub use entity::{EntityVertex, SKIN_SHEET, Skin, SkinPatch};
pub use gui::{ATLAS, AtlasUpload, GUI_UPLOAD_BYTES, GuiDraw, GuiVertex, MAP_LAYERS, MAP_TILE, MAP_UPLOADS};
pub use models::{FxDraw, FxVertex, ModelDraw, ModelFrame, ModelTexture, ModelUploads, ModelVertex};
pub use mobs::{MAX_BONES, MAX_MOBS, MobDraw, MobFrame, MobInstance, MobModels, Rows};
pub use lightvol::{LightColumn, LightSource};
pub use post::clouds::Clouds;
pub use post::{Environment, PostSystem};
pub use shadow::ShadowRequest;
pub use swapchain::PresentPolicy;
pub use terrain::{BUCKETS, BodyDraw, DryDraw, MAX_BODIES, PAGE_WORDS, Camera, ClimateMap, FrameInput, GlassSection, Material, TerrainAssets, TerrainMesh, TerrainStats, TREAD};

use mem::Image;
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use std::collections::VecDeque;
use std::path::PathBuf;
use swapchain::{Swapchain, color_range};
use terrain::Terrain;

const FRAMES_IN_FLIGHT: usize = 2;
const MARK: u32 = 2 + 2 * post::MAX_MODULES as u32;
/// 一帧里分段计时（跑分时打印）：上传、阴影、地形先画的、遮挡剔除、地形补画的、生物和物件、半透明、光影。
pub const STAGES: [&str; 8] = ["上传", "阴影", "地形", "遮挡剔除", "地形补画", "生物物件", "半透明", "光影"];
const QUERIES: u32 = MARK + STAGES.len() as u32;

struct Frame {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    image_available: vk::Semaphore,
    fence: vk::Fence,
    queries: vk::QueryPool,
    queries_written: bool,
    /// 这一帧录制时跑了几个光影模块。
    modules_ran: usize,
    /// 这一帧是光影包画的。
    by_pack: bool,
}

/// 一帧画完后的结果。
pub struct FrameResult {
    /// 这一帧真的提交了（窗口最小化时为 false）。
    pub presented: bool,
    /// 上一轮用同一组资源的那一帧在 GPU 上花的毫秒数（晚两帧拿到）。
    pub gpu_ms: Option<f32>,
}

/// 调参面板这一帧要画的东西。
pub struct UiFrame {
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub textures: egui::TexturesDelta,
    pub pixels_per_point: f32,
}

struct Targets {
    albedo: Image,
    normal: Image,
    light: Image,
    hdr: [Image; 2],
    glass: glass::Glass,
}

struct Blit {
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    /// 源：hdr[0]、hdr[1]、反照率（一个模块都没开时）、菜单背景
    sets: [vk::DescriptorSet; 4],
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    menu: vk::Pipeline,
}

impl Blit {
    /// 把第 `src` 个来源拷满 `view`（交换链的图），再在同一遍里画 `more`。
    #[allow(clippy::too_many_arguments)]
    unsafe fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, view: vk::ImageView, extent: vk::Extent2D, src: usize, pipeline: vk::Pipeline, vignette: [[f32; 4]; 2], more: &mut dyn FnMut()) {
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
        let c = [vk::RenderingAttachmentInfo::default()
            .image_view(view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE)];
        unsafe {
            dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c));
            dev.cmd_set_viewport(cmd, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 }]);
            dev.cmd_set_scissor(cmd, 0, &[area]);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, self.layout, 0, &[self.sets[src]], &[]);
            dev.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::FRAGMENT, 0, &std::mem::transmute::<[[f32; 4]; 2], [u8; 32]>(vignette));
            dev.cmd_draw(cmd, 3, 1, 0, 0);
            more();
            dev.cmd_end_rendering(cmd);
        }
    }
}

/// 录制：把交换链的图抄到主存。`last` 是它现在的状态，抄完换成新的。
unsafe fn copy_out(
    gpu: &Gpu,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    extent: vk::Extent2D,
    frame: usize,
    last: &mut (vk::ImageLayout, vk::PipelineStageFlags2, vk::AccessFlags2),
) -> Result<PendingShot, vk::Result> {
    let dev = &gpu.device;
    let buffer = mem::Buffer::new(gpu, (extent.width * extent.height * 4) as u64, vk::BufferUsageFlags::TRANSFER_DST, mem::Location::Readback)?;
    let src = (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::PipelineStageFlags2::TRANSFER, vk::AccessFlags2::TRANSFER_READ);
    unsafe {
        image_barrier(dev, cmd, image, *last, src);
        *last = src;
        let region = vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 })
            .image_extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 });
        dev.cmd_copy_image_to_buffer(cmd, image, vk::ImageLayout::TRANSFER_SRC_OPTIMAL, buffer.handle, &[region]);
        let host = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];
        dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&host));
    }
    Ok(PendingShot { buffer, frame, size: (extent.width, extent.height) })
}

/// 一张截图：RGB，一行挨一行。
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

struct PendingShot {
    buffer: mem::Buffer,
    frame: usize,
    size: (u32, u32),
}

/// 一种截图：下一帧要截；抄出来等 GPU 画完；抄好了。
#[derive(Default)]
struct Grab {
    wanted: bool,
    pending: Option<PendingShot>,
    done: Option<Shot>,
}

pub struct Renderer {
    /// 各段平均毫秒数的累计和次数（STAGES）。
    stage_sum: ([f64; STAGES.len()], u32),
    swapchain: Swapchain,
    /// 连界面一起的。
    shot: Grab,
    /// 只有世界、没有界面的。
    bare: Grab,
    frames: Vec<Frame>,
    frame_index: usize,
    terrain: Terrain,
    entities: Option<entity::EntityRenderer>,
    mobs: mobs::MobRenderer,
    models: models::ModelRenderer,
    post: PostSystem,
    shadow: shadow::ShadowMap,
    targets: Option<Targets>,
    blit: Blit,
    gui: gui::GuiRenderer,
    backdrop: backdrop::BackdropRenderer,
    /// 选了光影包时用它画世界，和这一帧的情况
    pack: Option<Box<pack::PackRenderer>>,
    /// 要销毁了；后台建管线的各拿着一份
    closing: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pack_scene: pack::Scene,
    ui: egui_ash_renderer::Renderer<egui_ash_renderer::allocator::DefaultAllocator>,
    ui_pool: vk::CommandPool,
    /// 面板还没用上的贴图增量。窗口最小化、交换链过期的那一帧不画，要留到下一帧。
    ui_textures: egui::TexturesDelta,
    policy: PresentPolicy,
    size: (u32, u32),
    needs_rebuild: bool,
    // 最后析构：其他资源都依赖它。
    gpu: Gpu,
}

impl Renderer {
    pub fn new(
        display: RawDisplayHandle,
        window: RawWindowHandle,
        size: (u32, u32),
        policy: PresentPolicy,
        assets: &TerrainAssets,
        skins: Vec<SkinPatch>,
        mobs: &MobModels,
        shader_dir: PathBuf,
    ) -> Result<Self, InitError> {
        let gpu = Gpu::new(display, window)?;
        let swapchain = Swapchain::new(&gpu, size, policy, vk::SwapchainKHR::null())?;
        unsafe {
            let mut frames = Vec::with_capacity(FRAMES_IN_FLIGHT);
            for _ in 0..FRAMES_IN_FLIGHT {
                let pool = gpu.device.create_command_pool(
                    &vk::CommandPoolCreateInfo::default().queue_family_index(gpu.queue_family).flags(vk::CommandPoolCreateFlags::TRANSIENT),
                    None,
                )?;
                let cmd = gpu.device.allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1),
                )?[0];
                let image_available = gpu.device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
                let fence = gpu.device.create_fence(&vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED), None)?;
                let queries =
                    gpu.device.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(QUERIES), None)?;
                frames.push(Frame { pool, cmd, image_available, fence, queries, queries_written: false, modules_ran: 0, by_pack: false });
            }

            let mut terrain = Terrain::new(&gpu, assets)?;
            terrain.resize(&gpu, swapchain.extent)?;
            let gui = gui::GuiRenderer::new(&gpu)?;
            // 一张皮肤也没有（没有官方 jar）就不画人
            let entities = if skins.is_empty() {
                None
            } else {
                let mut e = entity::EntityRenderer::new(&gpu, terrain::DEPTH_FORMAT, terrain.block_textures(), gui.atlas_view())?;
                skins.into_iter().for_each(|s| e.put_skin(s));
                Some(e)
            };
            let mobs = mobs::MobRenderer::new(&gpu, mobs)?;
            let models = models::ModelRenderer::new(&gpu)?;
            let buffers = terrain.shadow_buffers();
            let shadow = shadow::ShadowMap::new(&gpu, buffers, terrain.cutout_sources())?;
            let post = PostSystem::new(&gpu, shader_dir, shadow.view)?;
            let blit = create_blit(&gpu, swapchain.format)?;
            let backdrop = backdrop::BackdropRenderer::new(&gpu)?;

            let ui_pool = gpu.device.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(gpu.queue_family).flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )?;
            let ui = egui_ash_renderer::Renderer::with_default_allocator(
                &gpu.instance,
                gpu.physical,
                gpu.device.clone(),
                egui_ash_renderer::RenderMode::DynamicRendering(egui_ash_renderer::DynamicRendering {
                    color_attachment_format: swapchain.format,
                    depth_attachment_format: None,
                    stencil_attachment_format: None,
                }),
                egui_ash_renderer::Options { in_flight_frames: FRAMES_IN_FLIGHT, srgb_framebuffer: true, ..Default::default() },
            )
            .map_err(|e| InitError::NoDevice(format!("界面渲染器初始化失败：{e}")))?;

            let mut r = Self {
                gpu,
                swapchain,
                stage_sum: Default::default(),
                shot: Default::default(),
                bare: Default::default(),
                frames,
                frame_index: 0,
                terrain,
                entities,
                mobs,
                models,
                post,
                shadow,
                targets: None,
                blit,
                gui,
                backdrop,
                pack: None,
                closing: Default::default(),
                pack_scene: Default::default(),
                ui,
                ui_pool,
                ui_textures: Default::default(),
                policy,
                size,
                needs_rebuild: false,
            };
            r.rebuild_targets()?;
            Ok(r)
        }
    }

    /// 换了皮肤大图里的一块，下一帧起用新的。
    pub fn put_skin(&mut self, p: SkinPatch) {
        if let Some(e) = &mut self.entities {
            e.put_skin(p);
        }
    }

    pub fn gpu_name(&self) -> &str {
        &self.gpu.name
    }

    pub fn gpu_vendor(&self) -> &'static str {
        match self.gpu.props.vendor_id {
            0x10DE => "NVIDIA",
            0x1002 | 0x1022 => "AMD",
            0x8086 => "Intel",
            0x13B5 => "ARM",
            0x5143 => "Qualcomm",
            _ => "<unknown>",
        }
    }

    /// 26.3 F3 里显卡名后面的那一截。
    pub fn gpu_kind(&self) -> &'static str {
        match self.gpu.props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => " (dGPU)",
            vk::PhysicalDeviceType::INTEGRATED_GPU => " (iGPU)",
            vk::PhysicalDeviceType::VIRTUAL_GPU => " (vGPU)",
            vk::PhysicalDeviceType::CPU => " (software)",
            _ => "",
        }
    }

    pub fn driver(&self) -> &str {
        &self.gpu.driver
    }

    pub fn present_mode(&self) -> String {
        format!("{:?}", self.swapchain.present_mode)
    }

    pub fn extent(&self) -> (u32, u32) {
        (self.swapchain.extent.width, self.swapchain.extent.height)
    }

    pub fn post(&mut self) -> &mut PostSystem {
        &mut self.post
    }

    /// 玩家身上有哪些后处理效果，按叠加的次序；`blur` 是设置里的菜单背景模糊。每帧调，没变就不做事。
    pub fn set_post_effects(&mut self, ids: &[String], blur: f32, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<(), vk::Result> {
        self.post.chain.menu_blur = blur;
        self.post.chain.set(&self.gpu, ids, read)
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if size != self.size {
            self.size = size;
            self.needs_rebuild = true;
        }
    }

    /// 换呈现方式（垂直同步开关）。
    pub fn set_policy(&mut self, policy: PresentPolicy) {
        if policy != self.policy {
            self.policy = policy;
            self.needs_rebuild = true;
        }
    }

    /// 标题画面的全景图（后台读好了再给）。
    pub fn set_panorama(&mut self, p: &Panorama) -> Result<(), vk::Result> {
        unsafe { self.gpu.device.device_wait_idle()? };
        self.backdrop.set_panorama(&self.gpu, p)
    }

    /// 要画地图了：第一次调用时分配图块的显存。
    pub fn enable_map(&mut self) -> Result<(), vk::Result> {
        if self.gui.map_enabled() {
            return Ok(());
        }
        unsafe { self.gpu.device.device_wait_idle()? };
        self.gui.enable_map(&self.gpu)
    }

    /// 换资源包：换掉方块贴图、材质、四边形，删掉全部网格，光照留着。光影包先要关掉（它的材质编号是照旧表做的）。
    pub fn set_assets(&mut self, assets: &TerrainAssets) -> Result<(), vk::Result> {
        debug_assert!(self.pack.is_none(), "换方块贴图前先关光影包");
        unsafe { self.gpu.device.device_wait_idle()? };
        self.terrain.set_assets(&self.gpu, assets)?;
        if let Some(e) = &self.entities {
            e.set_blocks(&self.gpu.device, self.terrain.block_textures());
        }
        self.shadow.set_cutout(&self.gpu.device, self.terrain.cutout_sources());
        Ok(())
    }

    /// 方块贴图最远用到第几级 mip（0 = 不用）。
    pub fn set_mip_levels(&mut self, levels: u32) -> Result<(), vk::Result> {
        unsafe { self.gpu.device.device_wait_idle()? };
        self.terrain.set_mip_levels(&self.gpu, levels)?;
        self.shadow.set_cutout(&self.gpu.device, self.terrain.cutout_sources());
        Ok(())
    }

    /// 换资源包：换掉动物的模型和贴图。光影包先要关掉（它引用着旧的缓冲）。
    pub fn set_mobs(&mut self, m: &MobModels) -> Result<(), vk::Result> {
        debug_assert!(self.pack.is_none(), "换动物贴图前先关光影包");
        unsafe { self.gpu.device.device_wait_idle()? };
        let new = mobs::MobRenderer::new(&self.gpu, m)?;
        std::mem::replace(&mut self.mobs, new).destroy(&self.gpu);
        Ok(())
    }

    /// 退出世界：清掉显卡里的全部地形和光照。
    pub fn clear_world(&mut self) {
        self.terrain.clear_world();
    }

    /// 重建和屏幕尺寸有关的图（G-buffer、HDR），并更新所有引用它们的描述符。调用前 GPU 必须空闲。
    fn rebuild_targets(&mut self) -> Result<(), vk::Result> {
        let gpu = &self.gpu;
        if let Some(t) = self.targets.take() {
            for i in [&t.albedo, &t.normal, &t.light, &t.hdr[0], &t.hdr[1]] {
                i.destroy(gpu);
            }
            t.glass.destroy(gpu);
        }
        let e = self.swapchain.extent;
        use vk::ImageUsageFlags as U;
        let albedo = Image::new(gpu, e, terrain::ALBEDO_FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, vk::ImageAspectFlags::COLOR, 1)?;
        let normal = Image::new(gpu, e, terrain::NORMAL_FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, vk::ImageAspectFlags::COLOR, 1)?;
        let light = Image::new(gpu, e, terrain::LIGHT_FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, vk::ImageAspectFlags::COLOR, 1)?;
        let hdr = [
            Image::new(gpu, e, post::HDR_FORMAT, U::COLOR_ATTACHMENT | U::STORAGE | U::SAMPLED | U::TRANSFER_SRC | U::TRANSFER_DST, vk::ImageAspectFlags::COLOR, 1)?,
            Image::new(gpu, e, post::HDR_FORMAT, U::COLOR_ATTACHMENT | U::STORAGE | U::SAMPLED | U::TRANSFER_SRC | U::TRANSFER_DST, vk::ImageAspectFlags::COLOR, 1)?,
        ];
        post::to_general(gpu, &[hdr[0].handle, hdr[1].handle])?;
        self.models.set_depth(gpu, self.terrain.depth_view());
        let glass = glass::Glass::new(gpu, e)?;
        if let Some(er) = &self.entities {
            er.set_depth(&gpu.device, self.terrain.depth_view());
        }
        let gv = post::GlassViews {
            color: glass.color.view,
            normal: glass.normal.view,
            light: glass.light.view,
            depth: glass.depth.view,
            albedo: glass.albedo.view,
            lit: glass.lit.view,
        };
        self.post.set_targets(
            gpu,
            &post::Targets { extent: e, albedo: albedo.view, normal: normal.view, light: light.view, depth: self.terrain.depth_view(), hdr: [hdr[0].view, hdr[1].view], hdr_images: [hdr[0].handle, hdr[1].handle], glass: gv },
        )?;
        unsafe {
            let scene = [(hdr[0].view, vk::ImageLayout::GENERAL), (hdr[1].view, vk::ImageLayout::GENERAL), (albedo.view, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let menu = self.backdrop.resize(&self.gpu, e, scene, self.gui.atlas_view())?;
            let srcs = [scene[0], scene[1], scene[2], (menu, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            for (set, (view, layout)) in self.blit.sets.iter().zip(srcs) {
                let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: view, image_layout: layout }];
                gpu.device.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default().dst_set(*set).dst_binding(0).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii)],
                    &[],
                );
            }
        }
        let ui_view = self.gui.resize(&self.gpu, e)?;
        unsafe {
            let ii = [vk::DescriptorImageInfo { sampler: vk::Sampler::null(), image_view: ui_view, image_layout: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL }];
            let atlas = [vk::DescriptorImageInfo::default().image_view(self.gui.atlas_view()).image_layout(vk::ImageLayout::GENERAL)];
            for set in self.blit.sets {
                self.gpu.device.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(2).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&atlas)],
                    &[],
                );
                self.gpu.device.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default().dst_set(set).dst_binding(1).descriptor_type(vk::DescriptorType::SAMPLED_IMAGE).image_info(&ii)],
                    &[],
                );
            }
        }
        if let Some(p) = &mut self.pack {
            p.resize(&self.gpu, e, &self.terrain, hdr[0].view)?;
        }
        self.targets = Some(Targets { albedo, normal, light, hdr, glass });
        Ok(())
    }

    fn rebuild_swapchain(&mut self) -> Result<(), vk::Result> {
        unsafe { self.gpu.device.device_wait_idle()? };
        let new = Swapchain::new(&self.gpu, self.size, self.policy, self.swapchain.handle)?;
        let mut old = std::mem::replace(&mut self.swapchain, new);
        old.destroy(&self.gpu);
        self.terrain.resize(&self.gpu, self.swapchain.extent)?;
        self.rebuild_targets()?;
        self.needs_rebuild = false;
        Ok(())
    }

    /// 换光影包；`None` 是关掉，回到内置光影。出错时原来的不动。
    pub fn set_pack(&mut self, source: Option<(pack::PackSource, pack::Programs)>) -> Result<(), vk::Result> {
        unsafe { self.gpu.device.device_wait_idle()? };
        let new = source.map(|(s, p)| pack::PackRenderer::new(&self.gpu, &self.terrain, self.mobs.parts(), self.models.parts(), s, p)).transpose()?;
        if let Some(mut old) = std::mem::replace(&mut self.pack, new.map(Box::new)) {
            old.destroy(&self.gpu);
        }
        self.terrain.extra_depth_usage = if self.pack.is_some() { vk::ImageUsageFlags::TRANSFER_SRC } else { vk::ImageUsageFlags::empty() };
        self.terrain.resize(&self.gpu, self.swapchain.extent)?;
        self.rebuild_targets()
    }

    /// 显卡能不能用几何着色器。
    pub fn geometry_shader(&self) -> bool {
        self.gpu.geometry_shader
    }

    /// 显卡能不能在顶点、片元着色器里写图像和缓冲。
    pub fn storage_writes(&self) -> bool {
        self.gpu.storage_writes
    }

    /// 在别的线程上建光影包的管线用。
    pub fn pack_builder(&self) -> pack::Builder {
        let l = &self.gpu.props.limits;
        pack::Builder {
            device: self.gpu.device.clone(),
            terrain: self.terrain.set_layout(),
            closing: self.closing.clone(),
            // 特性没有的显卡（桌面上都有）一个计算着色器也不跑，免得往写不了的格式里写
            most: if self.gpu.storage_formats { (l.max_compute_work_group_size, l.max_compute_work_group_invocations) } else { ([0; 3], 0) },
        }
    }

    pub fn pack_name(&self) -> Option<&str> {
        self.pack.as_ref().map(|p| p.name())
    }

    /// 截图视图用：屏幕上这一点（-1～1，y 朝上）看过去是不是云，见 [`pack::PackRenderer::cloud_at`]。
    pub fn pack_cloud_at(&self, at: [f32; 2], margin: f32) -> Option<bool> {
        self.pack.as_ref()?.cloud_at(&self.pack_scene, at, margin)
    }

    /// 光影包这一帧要知道的；没选包时不用给。
    pub fn set_pack_scene(&mut self, scene: pack::Scene) {
        self.pack_scene = scene;
    }

    /// 下一帧连界面一起截下来，过两帧用 take_shot 取。
    pub fn want_shot(&mut self) {
        self.shot.wanted = true;
    }

    pub fn take_shot(&mut self) -> Option<Shot> {
        self.shot.done.take()
    }

    /// 下一个画世界的帧里，趁界面还没叠上去截下来；屏幕上看不出来。过两帧用 [`Self::take_bare`] 取。
    pub fn want_bare(&mut self) {
        self.bare.wanted = true;
    }

    pub fn take_bare(&mut self) -> Option<Shot> {
        self.bare.done.take()
    }

    /// 那一帧画完了：把像素拿出来。
    fn finish_shot(&mut self, fi: usize) {
        for g in [&mut self.shot, &mut self.bare] {
            if let Some(p) = g.pending.take_if(|p| p.frame == fi) {
                let (w, h) = p.size;
                let px = unsafe { std::slice::from_raw_parts(p.buffer.mapped, (w * h * 4) as usize) };
                let bgr = matches!(self.swapchain.format, vk::Format::B8G8R8A8_SRGB | vk::Format::B8G8R8A8_UNORM);
                let rgb = px.chunks_exact(4).flat_map(|c| if bgr { [c[2], c[1], c[0]] } else { [c[0], c[1], c[2]] }).collect();
                p.buffer.destroy(&self.gpu);
                g.done = Some(Shot { width: w, height: h, rgb });
            }
        }
    }

    /// 从上次清零到现在每段平均几毫秒。
    pub fn stages(&self) -> [f32; STAGES.len()] {
        self.stage_sum.0.map(|v| (v / self.stage_sum.1.max(1) as f64) as f32)
    }

    pub fn clear_stages(&mut self) {
        self.stage_sum = Default::default();
    }

    pub fn stats(&self) -> TerrainStats {
        self.terrain.stats
    }

    /// 画一帧。`world` = None 时只有菜单（gui.backdrop 里给全景图）。
    /// `removals`、`meshes` 是待上传的地形改动，这一帧传不完的留在里面。
    /// `late` 在等完显卡和交换链、开始录制之前调，视角可以在这时换成最新的。
    pub fn render(
        &mut self,
        world: Option<(&mut FrameInput, &Environment)>,
        mut ui: Option<UiFrame>,
        gui: &GuiDraw,
        removals: &mut Vec<[i32; 4]>,
        meshes: &mut VecDeque<TerrainMesh>,
        lights: &mut VecDeque<LightColumn>,
        late: &mut dyn FnMut(&mut FrameInput, &mut pack::Scene),
    ) -> Result<FrameResult, vk::Result> {
        profile::zone!("render");
        if let Some(u) = &mut ui {
            self.ui_textures.append(std::mem::take(&mut u.textures));
        }
        if self.size.0 == 0 || self.size.1 == 0 {
            return Ok(FrameResult { presented: false, gpu_ms: None });
        }
        if self.needs_rebuild {
            self.rebuild_swapchain()?;
        }

        let fi = self.frame_index;
        let mut gpu_ms = None;
        unsafe {
            let dev = self.gpu.device.clone();
            {
                profile::zone!("wait_fence");
                dev.wait_for_fences(&[self.frames[fi].fence], true, u64::MAX)?;
            }
            self.finish_shot(fi);
            let f = &self.frames[fi];
            if f.queries_written
                && let Some(ns) = self.gpu.timestamp_ns
            {
                let n = 2 + 2 * f.modules_ran;
                let mut ts = vec![0u64; n];
                if dev.get_query_pool_results(f.queries, 0, &mut ts, vk::QueryResultFlags::TYPE_64).is_ok() {
                    let ms = |a: u64, b: u64| (b.wrapping_sub(a) as f64 * ns / 1.0e6) as f32;
                    gpu_ms = Some(ms(ts[0], ts[1]));
                    let per: Vec<f32> = (0..f.modules_ran).map(|k| ms(ts[2 + 2 * k], ts[3 + 2 * k])).collect();
                    self.post.read_timings(&per);
                    let mut m = [0u64; STAGES.len()];
                    if (f.modules_ran > 0 || f.by_pack) && dev.get_query_pool_results(f.queries, MARK, &mut m, vk::QueryResultFlags::TYPE_64).is_ok() {
                        let mut from = ts[0];
                        for (sum, t) in self.stage_sum.0.iter_mut().zip(m) {
                            *sum += ms(from, t) as f64;
                            from = t;
                        }
                        self.stage_sum.1 += 1;
                    }
                }
            }
            self.terrain.read_stats(fi, f.queries_written);
            self.post.poll_changes();

            // 面板贴图更新（它自己提交，要在录制之前）。
            for (id, deltas) in self.ui_textures.set.drain() {
                for delta in &deltas {
                    let _ = self.ui.set_texture(self.gpu.queue, self.ui_pool, id, delta);
                }
            }

            let acquired = {
                profile::zone!("acquire");
                self.gpu.swapchain_fn.acquire_next_image(self.swapchain.handle, u64::MAX, self.frames[fi].image_available, vk::Fence::null())
            };
            let image_index = match acquired {
                Ok((i, suboptimal)) => {
                    if suboptimal {
                        self.needs_rebuild = true;
                    }
                    i
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.needs_rebuild = true;
                    return Ok(FrameResult { presented: false, gpu_ms });
                }
                Err(e) => return Err(e),
            };
            let world = world.map(|(input, env)| {
                late(input, &mut self.pack_scene);
                (&*input, env)
            });
            let image = self.swapchain.images[image_index as usize];
            let view = self.swapchain.views[image_index as usize];
            let render_done = self.swapchain.render_done[image_index as usize];
            let extent = self.swapchain.extent;
            let t = self.targets.as_ref().expect("targets");
            let (albedo, normal, light) = (t.albedo.handle, t.normal.handle, t.light.handle);
            let gviews = (t.albedo.view, t.normal.view, t.light.view);

            let f = &mut self.frames[fi];
            dev.reset_fences(&[f.fence])?;
            dev.reset_command_pool(f.pool, vk::CommandPoolResetFlags::empty())?;
            let cmd = f.cmd;
            dev.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            dev.cmd_reset_query_pool(cmd, f.queries, 0, QUERIES);
            dev.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::TOP_OF_PIPE, f.queries, 0);
            let queries = f.queries;

            self.terrain.record_uploads(&dev, cmd, fi, removals, meshes, lights, world.map(|w| &w.0.texture_updates[..]).unwrap_or(&[]), world.and_then(|w| w.0.climate.as_ref()), world.map(|w| &w.0.cover), world.map(|w| w.0));
            if let Some(e) = &mut self.entities {
                e.upload_skins(&dev, cmd, fi);
            }
            let mark = |k: u32| dev.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::ALL_COMMANDS, queries, MARK + k);
            mark(0);
            let mut final_hdr = None;
            self.frames[fi].modules_ran = 0;
            self.frames[fi].by_pack = self.pack.is_some() && world.is_some();
            if let (Some(p), Some((input, _))) = (&mut self.pack, world) {
                self.mobs.prepare(fi, &input.mobs);
                self.models.prepare(&self.gpu, cmd, fi, &input.models)?;
                let hdr = &self.targets.as_ref().expect("targets").hdr[0];
                let others = pack::Others { mobs: &self.mobs, models: &self.models, entities: self.entities.as_ref(), gui: self.gui.atlas_view() };
                p.record(&self.gpu, cmd, fi, &mut self.terrain, others, input, &self.pack_scene, hdr.view, &mark);
                self.post.chain.record(&dev, cmd, 0);
                final_hdr = Some(0);
            } else if let Some((input, env)) = world {
                for img in [albedo, normal, light] {
                    image_barrier(
                        &dev,
                        cmd,
                        img,
                        (vk::ImageLayout::UNDEFINED, vk::PipelineStageFlags2::ALL_COMMANDS, vk::AccessFlags2::NONE),
                        (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE),
                    );
                }

                self.mobs.prepare(fi, &input.mobs);
                self.models.prepare(&self.gpu, cmd, fi, &input.models)?;
                let mut casters = Vec::new();
                if input.shadow.is_some() {
                    casters.extend(input.entities.iter().filter(|v| v.info[3] == 0 && !matches!(v.info[2], 2 | 5 | 6)).copied());
                    casters.extend_from_slice(&input.shadow_entities);
                }
                let shadow = self.shadow.record(
                    &dev,
                    cmd,
                    fi,
                    input.shadow,
                    input.wind,
                    &input.camera,
                    self.terrain.slot_count(),
                    input.lod_levels,
                    input.lod_radii,
                    input.gaps,
                    self.terrain.index_buffer(),
                    &casters,
                    (&self.mobs, &input.mobs.casters),
                    (&self.models, &input.models.casters),
                );
                mark(1);
                self.terrain.record_frame(&dev, cmd, fi, gviews, extent, input, None, |k| mark(2 + k));
                let aspect = extent.width as f32 / extent.height.max(1) as f32;
                let plain_view_proj = input.camera.view_proj(aspect);
                let jit = glam::Mat4::from_translation(glam::Vec3::new(input.jitter[0], input.jitter[1], 0.0));
                let view_proj = jit * plain_view_proj;
                let depth_range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::DEPTH).level_count(1).layer_count(1);
                let counts = self.entities.as_ref().map(|er| er.prepare(fi, view_proj, jit * input.hand_proj, input.jitter, &input.entities, &input.glass_entities)).unwrap_or_default();
                if counts.0 > 0 || !input.mobs.draws.is_empty() || !input.models.world.is_empty() || !input.models.hands.is_empty() {
                    let b = [vk::ImageMemoryBarrier2::default()
                        .old_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                        .new_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                        .src_stage_mask(vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS | vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                        .src_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS | vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                        .dst_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_READ | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                        .image(self.terrain.depth_image())
                        .subresource_range(depth_range)];
                    dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
                    entity::pass(&dev, cmd, gviews, self.terrain.depth_view(), extent, || {
                        self.mobs.draw(&dev, cmd, fi, &view_proj, self.terrain.index_buffer(), &input.mobs.draws, false);
                        self.models.draw(&dev, cmd, fi, &view_proj, self.terrain.index_buffer(), &input.models.world, false);
                        // 手上的：法线要世界方向，所以根矩阵也是世界方向的，这里再转回相机；深度压到最前面。
                        self.models.draw(&dev, cmd, fi, &(jit * hand_front(input.hand_proj) * input.camera.view), self.terrain.index_buffer(), &input.models.hands, false);
                        if let Some(er) = &self.entities
                            && counts.0 > 0
                        {
                            er.record(&dev, cmd, fi, counts.0);
                        }
                    });
                }

                mark(5);
                // G-buffer → 给光影模块读。
                let read = vk::PipelineStageFlags2::COMPUTE_SHADER | vk::PipelineStageFlags2::FRAGMENT_SHADER;
                for img in [albedo, normal, light] {
                    image_barrier(
                        &dev,
                        cmd,
                        img,
                        (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE),
                        (vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, read, vk::AccessFlags2::SHADER_SAMPLED_READ),
                    );
                }
                let b = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                    .new_layout(vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL)
                    .src_stage_mask(vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS)
                    .src_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE)
                    .dst_stage_mask(read)
                    .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                    .image(self.terrain.depth_image())
                    .subresource_range(depth_range)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));

                // 半透明物体画进另一套图。
                let has_glass = input.has_glass();
                if has_glass {
                    let glass = &self.targets.as_ref().expect("targets").glass;
                    glass.record(&dev, cmd, || {
                        self.terrain.record_glass(&dev, cmd, fi, input, None);
                        if let Some(er) = &self.entities
                            && counts.1 > 0
                        {
                            er.record_glass(&dev, cmd, fi, counts.0, counts.1);
                        }
                    });
                }

                mark(6);
                // 光影模块链。
                final_hdr = self.post.record(cmd, fi, view_proj, plain_view_proj, input.jitter, &shadow, env, has_glass, &input.outline, queries, 2);
                self.frames[fi].modules_ran = self.post.ran_count();
                if input.models.late()
                    && let Some(i) = final_hdr
                {
                    let hdr = &self.targets.as_ref().expect("targets").hdr[i];
                    self.models.late(&self.gpu, cmd, fi, extent, (hdr.handle, hdr.view), self.terrain.index_buffer(), &input.models)?;
                }
                mark(7);
            }
            // 游戏界面层（菜单开着时，前一部分和画面一起进菜单背景）。
            let mut src = final_hdr.unwrap_or(2);
            let mut pipeline = self.blit.pipeline;
            let total = gui.verts.len() as u32;
            self.gui.prepare(&dev, cmd, fi, extent, gui);
            // 交换链的图里现在是什么（布局、阶段、访问）；还没画过。
            let mut held = (vk::ImageLayout::UNDEFINED, vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::NONE);
            if world.is_some() && std::mem::take(&mut self.bare.wanted) && self.bare.pending.is_none() {
                // 界面层先清空、只拷世界，抄出来以后下面照常再画一遍
                self.gui.record(&dev, cmd, fi, extent, 0, 0);
                let drawing = (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE);
                image_barrier(&dev, cmd, image, held, drawing);
                held = drawing;
                self.blit.record(&dev, cmd, view, extent, src, pipeline, Default::default(), &mut || ());
                self.bare.pending = Some(copy_out(&self.gpu, cmd, image, extent, fi, &mut held)?);
            }
            let behind = if let Some(b) = &gui.backdrop {
                self.backdrop.record(&dev, cmd, fi, extent, b, src, &self.gui, gui.behind, gui.vignette);
                (src, pipeline) = (3, self.blit.menu);
                gui.behind
            } else {
                0
            };
            self.gui.record(&dev, cmd, fi, extent, behind, total.saturating_sub(behind));

            // 拷到交换链 + 面板。
            image_barrier(
                &dev,
                cmd,
                image,
                held,
                (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE),
            );
            let panel = &mut self.ui;
            self.blit.record(&dev, cmd, view, extent, src, pipeline, gui.vignette, &mut || {
                if let Some(u) = &ui {
                    let _ = panel.cmd_draw(cmd, extent, u.pixels_per_point, &u.primitives);
                }
            });

            let mut last = (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT, vk::AccessFlags2::COLOR_ATTACHMENT_WRITE);
            if std::mem::take(&mut self.shot.wanted) && self.shot.pending.is_none() {
                self.shot.pending = Some(copy_out(&self.gpu, cmd, image, extent, fi, &mut last)?);
            }
            image_barrier(
                &dev,
                cmd,
                image,
                last,
                (vk::ImageLayout::PRESENT_SRC_KHR, vk::PipelineStageFlags2::NONE, vk::AccessFlags2::NONE),
            );
            dev.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::BOTTOM_OF_PIPE, queries, 1);
            dev.end_command_buffer(cmd)?;

            let f = &mut self.frames[fi];
            let waits = [vk::SemaphoreSubmitInfo::default().semaphore(f.image_available).stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
            let signals = [vk::SemaphoreSubmitInfo::default().semaphore(render_done).stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
            {
                profile::zone!("submit");
                dev.queue_submit2(
                    self.gpu.queue,
                    &[vk::SubmitInfo2::default().wait_semaphore_infos(&waits).command_buffer_infos(&cmds).signal_semaphore_infos(&signals)],
                    f.fence,
                )?;
            }
            f.queries_written = true;

            for id in std::mem::take(&mut self.ui_textures.free) {
                let _ = self.ui.free_texture(id);
            }

            let swapchains = [self.swapchain.handle];
            let indices = [image_index];
            let wait = [render_done];
            let present = {
                profile::zone!("present");
                self.gpu.swapchain_fn.queue_present(self.gpu.queue, &vk::PresentInfoKHR::default().wait_semaphores(&wait).swapchains(&swapchains).image_indices(&indices))
            };
            match present {
                Ok(false) => {}
                Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.needs_rebuild = true,
                Err(e) => return Err(e),
            }
        }
        self.frame_index = (self.frame_index + 1) % FRAMES_IN_FLIGHT;
        Ok(FrameResult { presented: true, gpu_ms })
    }
}

/// 手的投影：深度压到最前面，不会插进墙里（和 entity.wgsl 一样 z = w·0.9 + z·0.1）。
pub fn hand_front(proj: glam::Mat4) -> glam::Mat4 {
    glam::Mat4::from_cols_array(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.0, 0.9, 1.0]) * proj
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // egui 不许丢弃没用上的增量（带断言的编译里会 panic）
        self.ui_textures.clear();
        // 后台还在建光影包的管线：叫停，等它把设备放开（正在编的那一条编完才停得下）
        self.closing.store(true, std::sync::atomic::Ordering::Relaxed);
        while std::sync::Arc::strong_count(&self.closing) > 1 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        unsafe {
            let dev = &self.gpu.device;
            let _ = dev.device_wait_idle();
            for f in &self.frames {
                dev.destroy_query_pool(f.queries, None);
                dev.destroy_fence(f.fence, None);
                dev.destroy_semaphore(f.image_available, None);
                dev.destroy_command_pool(f.pool, None);
            }
            dev.destroy_command_pool(self.ui_pool, None);
            dev.destroy_pipeline(self.blit.pipeline, None);
            dev.destroy_pipeline(self.blit.menu, None);
            dev.destroy_pipeline_layout(self.blit.layout, None);
            dev.destroy_descriptor_pool(self.blit.pool, None);
            dev.destroy_descriptor_set_layout(self.blit.set_layout, None);
        }
        if let Some(t) = self.targets.take() {
            for i in [&t.albedo, &t.normal, &t.light, &t.hdr[0], &t.hdr[1]] {
                i.destroy(&self.gpu);
            }
            t.glass.destroy(&self.gpu);
        }
        self.post.destroy(&self.gpu);
        self.shadow.destroy(&self.gpu);
        self.gui.destroy(&self.gpu);
        self.backdrop.destroy(&self.gpu);
        if let Some(p) = &mut self.pack {
            p.destroy(&self.gpu);
        }
        self.terrain.destroy(&self.gpu);
        if let Some(e) = &self.entities {
            e.destroy(&self.gpu);
        }
        self.mobs.destroy(&self.gpu);
        self.models.destroy(&self.gpu);
        for p in [self.shot.pending.take(), self.bare.pending.take()].into_iter().flatten() {
            p.buffer.destroy(&self.gpu);
        }
        self.swapchain.destroy(&self.gpu);
    }
}

fn create_blit(gpu: &Gpu, color_format: vk::Format) -> Result<Blit, vk::Result> {
    let dev = &gpu.device;
    unsafe {
        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
        ];
        let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
        let pool = dev.create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::default().max_sets(4).pool_sizes(&[vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: 12 }]),
            None,
        )?;
        let s = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout; 4]))?;
        let push = [vk::PushConstantRange::default().stage_flags(vk::ShaderStageFlags::FRAGMENT).size(32)];
        let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]).push_constant_ranges(&push), None)?;
        let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/blit.spv"))[..])).expect("SPIR-V");
        let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
        let pipeline = fullscreen_pipeline(gpu, module, c"fs_main", layout, color_format)?;
        let menu = fullscreen_pipeline(gpu, module, c"fs_menu", layout, color_format)?;
        dev.destroy_shader_module(module, None);
        Ok(Blit { set_layout, pool, sets: [s[0], s[1], s[2], s[3]], layout, pipeline, menu })
    }
}

/// 全屏三角形 + 一个片元着色器的管线（不混合）。
pub(crate) fn fullscreen_pipeline(gpu: &Gpu, module: vk::ShaderModule, fs: &std::ffi::CStr, layout: vk::PipelineLayout, color_format: vk::Format) -> Result<vk::Pipeline, vk::Result> {
    let dev = &gpu.device;
    unsafe {
        let stages = [
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(module).name(c"vs_main"),
            vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(module).name(fs),
        ];
        let vi = vk::PipelineVertexInputStateCreateInfo::default();
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default().polygon_mode(vk::PolygonMode::FILL).cull_mode(vk::CullModeFlags::NONE).line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let ba = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
        let bs = vk::PipelineColorBlendStateCreateInfo::default().attachments(&ba);
        let ds = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let formats = [color_format];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vi)
            .input_assembly_state(&ia)
            .viewport_state(&vp)
            .rasterization_state(&rs)
            .multisample_state(&ms)
            .color_blend_state(&bs)
            .dynamic_state(&ds)
            .layout(layout)
            .push_next(&mut rendering);
        Ok(dev.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None).map_err(|(_, e)| e)?[0])
    }
}

unsafe fn image_barrier(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    from: (vk::ImageLayout, vk::PipelineStageFlags2, vk::AccessFlags2),
    to: (vk::ImageLayout, vk::PipelineStageFlags2, vk::AccessFlags2),
) {
    let b = [vk::ImageMemoryBarrier2::default()
        .old_layout(from.0)
        .src_stage_mask(from.1)
        .src_access_mask(from.2)
        .new_layout(to.0)
        .dst_stage_mask(to.1)
        .dst_access_mask(to.2)
        .image(image)
        .subresource_range(color_range())];
    unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) };
}
