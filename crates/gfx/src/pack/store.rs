//! 包自己声明的图像和 SSBO（IrisImages、ShaderStorageBufferHolder）。只有一份，写进去的留到下一帧。

use super::build::{self, Filter, Format, R, Texture};
use super::{COLOR, GENERAL};
use crate::context::Gpu;
use crate::mem::{Buffer, Location, immediate};
use ash::vk;
use shaderpack::translate::{SamplerBinding, SamplerKind};
use shaderpack::{ImageSize, ShaderProperties};
use std::collections::BTreeMap;

struct Kept {
    texture: Texture,
    format: Format,
    dim: u32,
    size: [u32; 3],
    clear: bool,
    sampler: Option<String>,
}

#[derive(Default)]
pub struct Store {
    images: BTreeMap<String, Kept>,
    buffers: BTreeMap<u32, Buffer>,
}

impl Store {
    /// 照画面的大小建；已经有的、大小没变的留着，里面的内容也留着。调用前 GPU 必须空闲。
    pub fn resize(&mut self, gpu: &Gpu, props: &ShaderProperties, screen: [u32; 2]) -> R<()> {
        for (name, i) in &props.images {
            let size = i.size.pixels(screen);
            if self.images.get(name).is_some_and(|k| k.size == size) {
                continue;
            }
            debug_assert!(matches!(i.size, ImageSize::Relative(_)) || !self.images.contains_key(name));
            let format = build::format(&i.format);
            let texture = Texture::storage(gpu, i.dim, size, format.vk)?;
            let kept = Kept { texture, format, dim: i.dim, size, clear: i.clear, sampler: i.sampler.clone() };
            if let Some(old) = self.images.insert(name.clone(), kept) {
                old.texture.destroy(gpu);
            }
        }
        for (n, b) in &props.buffer_objects {
            let size = b.size(screen).next_multiple_of(4);
            if self.buffers.get(n).is_some_and(|b| b.size == size) {
                continue;
            }
            use vk::BufferUsageFlags as U;
            let made = Buffer::new(gpu, size, U::STORAGE_BUFFER | U::TRANSFER_DST, Location::Device)?;
            immediate(gpu, |cmd| {
                unsafe { gpu.device.cmd_fill_buffer(cmd, made.handle, 0, vk::WHOLE_SIZE, 0) };
                build::barrier(&gpu.device, cmd);
            })?;
            if let Some(old) = self.buffers.insert(*n, made) {
                old.destroy(gpu);
            }
        }
        Ok(())
    }

    /// 帧开头，写了要清的清成 0（IrisRenderingPipeline.beginLevelRendering）。
    pub fn clear(&self, dev: &ash::Device, cmd: vk::CommandBuffer) {
        if self.images.is_empty() && self.buffers.is_empty() {
            return;
        }
        // 等上一帧用完
        build::barrier(dev, cmd);
        for k in self.images.values().filter(|k| k.clear) {
            unsafe { dev.cmd_clear_color_image(cmd, k.texture.handle(), GENERAL, &vk::ClearColorValue::default(), &[build::range(COLOR)]) };
        }
    }

    pub fn image(&self, name: &str) -> vk::ImageView {
        // 翻译时查过声明，声明了的都建了
        self.images[name].texture.view
    }

    pub fn buffer(&self, number: u32) -> vk::Buffer {
        self.buffers[&number].handle
    }

    /// 当贴图采样：整数的取最近，别的线性。种类、维数对不上的不给。
    pub fn sampled(&self, b: &SamplerBinding) -> Option<(vk::ImageView, vk::ImageLayout, Filter)> {
        let k = self.images.values().find(|k| k.sampler.as_deref() == Some(b.name.as_str()))?;
        let filter = if k.format.kind == SamplerKind::Float { Filter::Linear } else { Filter::Nearest };
        (!b.array && k.dim == b.dim && k.format.kind == b.kind).then_some((k.texture.view, GENERAL, filter))
    }

    pub fn destroy(&self, gpu: &Gpu) {
        self.images.values().for_each(|k| k.texture.destroy(gpu));
        self.buffers.values().for_each(|b| b.destroy(gpu));
    }
}
