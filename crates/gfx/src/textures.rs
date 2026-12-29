//! 方块贴图：二维贴图数组（每层一张），sRGB 格式。16×16 那张带 5 级 mip（mip 由 assets 算好），
//! 64×64 的大图（箱子、告示牌……）只有 1 级，原版的实体贴图也不做 mip。
//! 采样器：照原版，三线性、不开各向异性；着色器用原版 sampleNearest 保持像素风。

use crate::context::Gpu;
use crate::mem::{Buffer, Location, immediate};
use ash::vk;

/// 一张 Vulkan 贴图数组最多几层（maxImageArrayLayers，N 卡、A 卡都是 2048）。层数超了就分成几张，
/// 着色器里每 2048 层去下一张取（terrain / shadow / entity 的 sample 函数）。
pub const PART_LAYERS: u32 = 2048;
/// 着色器认得几张。现有内容再加上 Macaw 全套 jar 就超过 4096 层，两张不够。
pub const MAX_PARTS: usize = 4;

struct Part {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    layers: u32,
}

pub struct TextureArray {
    parts: Vec<Part>,
    /// 每一张的视图；没有那么多张时，多出来的和最后一张一样。
    pub views: [vk::ImageView; MAX_PARTS],
    pub sampler: vk::Sampler,
    size: u32,
    mips: u32,
    layers: u32,
}

/// 一层全部 mip 的字节数。
fn chain_bytes(size: u32, mips: u32) -> u64 {
    (0..mips).map(|m| ((size >> m) * (size >> m) * 4) as u64).sum()
}

impl TextureArray {
    /// `layers`：每层的全部 mip 连着放。
    pub fn new(gpu: &Gpu, size: u32, mips: u32, layers: &[Vec<u8>]) -> Result<Self, vk::Result> {
        // 没有贴图时放一张白图，保证描述符有效。
        let chain = chain_bytes(size, mips);
        let white = vec![vec![255u8; chain as usize]];
        let layers: &[Vec<u8>] = if layers.is_empty() { &white } else { layers };
        let parts = layers.chunks(PART_LAYERS as usize).map(|c| Self::part(gpu, size, mips, c)).collect::<Result<Vec<_>, _>>()?;
        let sampler = Self::sampler(gpu, mips - 1)?;
        assert!(parts.len() <= MAX_PARTS, "贴图有 {} 层，着色器只认 {MAX_PARTS} 张、共 {} 层", layers.len(), PART_LAYERS as usize * MAX_PARTS);
        let views = std::array::from_fn(|i| parts[i.min(parts.len() - 1)].view);
        Ok(Self { parts, views, sampler, size, mips, layers: layers.len() as u32 })
    }

    /// 最远用到第几级 mip（0 = 不用）。调用前 GPU 必须空闲；用着旧采样器的描述符由调用方重写。
    pub fn limit_mips(&mut self, gpu: &Gpu, levels: u32) -> Result<(), vk::Result> {
        let new = Self::sampler(gpu, levels.min(self.mips - 1))?;
        let old = std::mem::replace(&mut self.sampler, new);
        unsafe { gpu.device.destroy_sampler(old, None) };
        Ok(())
    }

    /// 原版地形采样器（LevelRenderer.chunkLayerSampler）：CLAMP_TO_EDGE、放大缩小都线性、mip 线性，
    /// 纹理过滤默认 NONE（不开各向异性）。像素风靠着色器里的 sampleNearest。
    fn sampler(gpu: &Gpu, levels: u32) -> Result<vk::Sampler, vk::Result> {
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .anisotropy_enable(false)
            .min_lod(0.0)
            .max_lod(levels as f32);
        unsafe { gpu.device.create_sampler(&info, None) }
    }

    fn part(gpu: &Gpu, size: u32, mips: u32, layers: &[Vec<u8>]) -> Result<Part, vk::Result> {
        let chain = chain_bytes(size, mips);
        let count = layers.len() as u32;
        let staging = Buffer::new(gpu, chain * count as u64, vk::BufferUsageFlags::TRANSFER_SRC, Location::Upload)?;
        let mut regions = Vec::new();
        let (mut off, mut from) = (0u64, 0usize);
        for m in 0..mips {
            let s = size >> m;
            let bytes = (s * s * 4) as usize;
            for (i, l) in layers.iter().enumerate() {
                assert_eq!(l.len() as u64, chain, "贴图尺寸不对");
                staging.write(off + (i * bytes) as u64, &l[from..from + bytes]);
            }
            regions.push(
                vk::BufferImageCopy::default()
                    .buffer_offset(off)
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).mip_level(m).layer_count(count))
                    .image_extent(vk::Extent3D { width: s, height: s, depth: 1 }),
            );
            off += bytes as u64 * count as u64;
            from += bytes;
        }

        unsafe {
            let dev = &gpu.device;
            let format = vk::Format::R8G8B8A8_SRGB;
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D { width: size, height: size, depth: 1 })
                    .mip_levels(mips)
                    .array_layers(count)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC),
                None,
            )?;
            let req = dev.get_image_memory_requirements(image);
            let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
            let ty = (0..props.memory_type_count)
                .find(|&i| {
                    req.memory_type_bits & (1 << i) != 0
                        && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            dev.bind_image_memory(image, memory, 0)?;

            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(mips)
                .layer_count(count);
            immediate(gpu, |cmd| {
                let to_dst = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                    .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .image(image)
                    .subresource_range(range)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&to_dst));
                dev.cmd_copy_buffer_to_image(cmd, staging.handle, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &regions);
                let to_read = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::FRAGMENT_SHADER)
                    .dst_access_mask(vk::AccessFlags2::SHADER_SAMPLED_READ)
                    .image(image)
                    .subresource_range(range)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&to_read));
            })?;
            staging.destroy(gpu);

            let view = dev.create_image_view(
                &vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_2D_ARRAY).format(format).subresource_range(range),
                None,
            )?;
            Ok(Part { image, memory, view, layers: count })
        }
    }

    pub fn layers(&self) -> u32 {
        self.layers
    }

    pub fn mips(&self) -> u32 {
        self.mips
    }

    /// 第几层在哪张图的第几层。
    pub fn locate(&self, layer: u32) -> (vk::Image, u32) {
        (self.parts[(layer / PART_LAYERS) as usize].image, layer % PART_LAYERS)
    }

    /// 换掉几层的内容（动画贴图）。数据写进 `staging` 的 `offset` 处，返回用掉的字节数。
    pub fn record_update(&self, dev: &ash::Device, cmd: vk::CommandBuffer, staging: &Buffer, offset: u64, updates: &[(u32, Vec<u8>)]) -> u64 {
        let mut at = offset;
        for (k, part) in self.parts.iter().enumerate() {
            let lo = k as u32 * PART_LAYERS;
            let mut regions = Vec::new();
            for (layer, data) in updates.iter().filter(|u| u.0 < self.layers && u.0 / PART_LAYERS == k as u32) {
                staging.write(at, data);
                for m in 0..self.mips {
                    let s = self.size >> m;
                    regions.push(
                        vk::BufferImageCopy::default()
                            .buffer_offset(at)
                            .image_subresource(
                                vk::ImageSubresourceLayers::default()
                                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                                    .mip_level(m)
                                    .base_array_layer(*layer - lo)
                                    .layer_count(1),
                            )
                            .image_extent(vk::Extent3D { width: s, height: s, depth: 1 }),
                    );
                    at += (s * s * 4) as u64;
                }
            }
            if regions.is_empty() {
                continue;
            }
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(self.mips).layer_count(part.layers);
            let barrier = |old, new, src: (vk::PipelineStageFlags2, vk::AccessFlags2), dst: (vk::PipelineStageFlags2, vk::AccessFlags2)| {
                let b = [vk::ImageMemoryBarrier2::default()
                    .old_layout(old)
                    .new_layout(new)
                    .src_stage_mask(src.0)
                    .src_access_mask(src.1)
                    .dst_stage_mask(dst.0)
                    .dst_access_mask(dst.1)
                    .image(part.image)
                    .subresource_range(range)];
                unsafe { dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) };
            };
            let read = (vk::PipelineStageFlags2::FRAGMENT_SHADER, vk::AccessFlags2::SHADER_SAMPLED_READ);
            let copy = (vk::PipelineStageFlags2::COPY, vk::AccessFlags2::TRANSFER_WRITE);
            barrier(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::TRANSFER_DST_OPTIMAL, read, copy);
            unsafe { dev.cmd_copy_buffer_to_image(cmd, staging.handle, part.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &regions) };
            barrier(vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, copy, read);
        }
        at - offset
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            gpu.device.destroy_sampler(self.sampler, None);
            for p in &self.parts {
                gpu.device.destroy_image_view(p.view, None);
                gpu.device.destroy_image(p.image, None);
                gpu.device.free_memory(p.memory, None);
            }
        }
    }
}
