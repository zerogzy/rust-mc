//! 半透明物体（染色玻璃、冰、粘液块……）的另一套 G-buffer。
//!
//! 流程：不透明的都画完 → 半透明面从远到近画进这套图（颜色按透明度叠加，法线 / 光照 / 深度留最近一层）
//! → 还原成不带透明度的底色 → 用开着的那个光照模块再算一遍光 → 按透明度盖到场景上（天空、云之后，雾和调色之前）。
//! 后面三步光照模块可以自己在一遍里做完（`glass_over` 入口，默认的原版光照带着），没带的照三遍走，画面一样。
//! 所以玻璃的光照、阴影和普通方块一样，换什么光影都跟着变。画面里没有半透明物体时整个跳过。

use crate::context::Gpu;
use crate::mem::Image;
use crate::terrain::{DEPTH_FORMAT, LIGHT_FORMAT, NORMAL_FORMAT};
use ash::vk;

/// 预乘透明度的颜色（sRGB 数值，原版就是在 sRGB 数值上混合的）。
pub const COLOR_FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;

pub struct Glass {
    pub color: Image,
    pub normal: Image,
    pub light: Image,
    pub depth: Image,
    /// 还原出来的底色（线性，a = 覆盖率）和算完光的结果，都是计算着色器写的，一直 GENERAL。
    /// 光照模块一遍做完时不写底色，算完光的只在头在水里时写。
    pub albedo: Image,
    pub lit: Image,
}

/// 三张图的混合方式：颜色叠加，法线和光照直接覆盖。
pub fn blend() -> [vk::PipelineColorBlendAttachmentState; 3] {
    let plain = vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA);
    let over = plain
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA);
    [over, plain, plain]
}

impl Glass {
    pub fn new(gpu: &Gpu, e: vk::Extent2D) -> Result<Self, vk::Result> {
        use vk::ImageUsageFlags as U;
        let c = vk::ImageAspectFlags::COLOR;
        let hdr = crate::post::HDR_FORMAT;
        let s = Self {
            color: Image::new(gpu, e, COLOR_FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, c, 1)?,
            normal: Image::new(gpu, e, NORMAL_FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, c, 1)?,
            light: Image::new(gpu, e, LIGHT_FORMAT, U::COLOR_ATTACHMENT | U::SAMPLED, c, 1)?,
            depth: Image::new(gpu, e, DEPTH_FORMAT, U::DEPTH_STENCIL_ATTACHMENT | U::SAMPLED, vk::ImageAspectFlags::DEPTH, 1)?,
            albedo: Image::new(gpu, e, hdr, U::STORAGE | U::SAMPLED, c, 1)?,
            lit: Image::new(gpu, e, hdr, U::STORAGE | U::SAMPLED, c, 1)?,
        };
        crate::post::to_general(gpu, &[s.albedo.handle, s.lit.handle])?;
        Ok(s)
    }

    pub fn destroy(&self, gpu: &Gpu) {
        for i in [&self.color, &self.normal, &self.light, &self.depth, &self.albedo, &self.lit] {
            i.destroy(gpu);
        }
    }

    fn barriers(&self, dev: &ash::Device, cmd: vk::CommandBuffer, start: bool) {
        use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
        let draw = S::COLOR_ATTACHMENT_OUTPUT | S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS;
        let list: Vec<_> = [(&self.color, false), (&self.normal, false), (&self.light, false), (&self.depth, true)]
            .into_iter()
            .map(|(i, depth)| {
                let (att, read, aspect) = if depth {
                    (L::DEPTH_ATTACHMENT_OPTIMAL, L::DEPTH_READ_ONLY_OPTIMAL, vk::ImageAspectFlags::DEPTH)
                } else {
                    (L::COLOR_ATTACHMENT_OPTIMAL, L::SHADER_READ_ONLY_OPTIMAL, vk::ImageAspectFlags::COLOR)
                };
                let write = A::COLOR_ATTACHMENT_WRITE | A::DEPTH_STENCIL_ATTACHMENT_WRITE | A::DEPTH_STENCIL_ATTACHMENT_READ | A::COLOR_ATTACHMENT_READ;
                let b = vk::ImageMemoryBarrier2::default()
                    .image(i.handle)
                    .subresource_range(vk::ImageSubresourceRange::default().aspect_mask(aspect).level_count(1).layer_count(1));
                if start {
                    b.old_layout(L::UNDEFINED).new_layout(att).src_stage_mask(S::ALL_COMMANDS).dst_stage_mask(draw).dst_access_mask(write)
                } else {
                    b.old_layout(att).new_layout(read).src_stage_mask(draw).src_access_mask(write).dst_stage_mask(S::COMPUTE_SHADER).dst_access_mask(A::SHADER_SAMPLED_READ)
                }
            })
            .collect();
        unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&list)) };
    }

    /// 清空并画进这套图。不透明物体的深度图必须已经是只读状态。
    pub fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, draw: impl FnOnce()) {
        self.barriers(dev, cmd, true);
        let e = self.color.extent;
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent: e };
        let att = |v: vk::ImageView, layout: vk::ImageLayout| {
            vk::RenderingAttachmentInfo::default()
                .image_view(v)
                .image_layout(layout)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue::default())
        };
        let c = [&self.color, &self.normal, &self.light].map(|i| att(i.view, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL));
        let d = att(self.depth.view, vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL);
        unsafe {
            dev.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&c).depth_attachment(&d));
            dev.cmd_set_viewport(cmd, 0, &[vk::Viewport { x: 0.0, y: 0.0, width: e.width as f32, height: e.height as f32, min_depth: 0.0, max_depth: 1.0 }]);
            dev.cmd_set_scissor(cmd, 0, &[area]);
            draw();
            dev.cmd_end_rendering(cmd);
        }
        self.barriers(dev, cmd, false);
    }
}
