//! 光照 3D 贴图：相机周围 16×16 列（256×256 格），竖直也只放相机上下 256 格，三个方向都取模环形存放。
//! 每格 u16：bit 0..4 方块光，bit 4..8 天空光，bit 8 AO 暗格，bit 9 不透光（见 world::light）。
//! 另有一个“槽位归属”缓冲：记录每个槽现在放的是哪一列、从哪个高度起，着色器查之前先核对，对不上就当露天（天空光 15）。

use crate::context::Gpu;
use crate::mem::{Buffer, Location, immediate};
use ash::vk;

pub const SLOTS: u32 = 16;
pub const DIM: u32 = SLOTS * 16;
pub const HEIGHT: u32 = 256;
pub const COLUMN_BYTES: u64 = 16 * HEIGHT as u64 * 16 * 2;
/// 还没有数据的格子：天空光 15。
pub const DEFAULT: u32 = 15 << 4;

/// “这个槽没有列”：一个不可能的列坐标。
pub const NO_OWNER: u32 = 0x8000_0000;

pub struct LightColumn {
    pub col: [i32; 2],
    /// 竖直窗口的起点（16 的倍数），放 window..window+256。
    pub window: i32,
    /// 填一列：参数是世界 y 和要写的 16 格（x 方向），按 (z, y) 调用。
    pub source: std::sync::Arc<dyn LightSource>,
}

pub trait LightSource: Send + Sync {
    /// 第 z 行、高度 y 的 16 格。
    fn row(&self, z: usize, y: i32, out: &mut [u16]);
}

pub struct LightVolume {
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub owner: Buffer,
}

impl LightVolume {
    pub fn new(gpu: &Gpu) -> Result<Self, vk::Result> {
        let dev = &gpu.device;
        unsafe {
            let image = dev.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_3D)
                    .format(vk::Format::R16_UINT)
                    .extent(vk::Extent3D { width: DIM, height: HEIGHT, depth: DIM })
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
                None,
            )?;
            let req = dev.get_image_memory_requirements(image);
            let props = gpu.instance.get_physical_device_memory_properties(gpu.physical);
            let ty = (0..props.memory_type_count)
                .find(|&i| req.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            dev.bind_image_memory(image, memory, 0)?;
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
            let view = dev.create_image_view(
                &vk::ImageViewCreateInfo::default().image(image).view_type(vk::ImageViewType::TYPE_3D).format(vk::Format::R16_UINT).subresource_range(range),
                None,
            )?;
            let owner = Buffer::new(gpu, (SLOTS * SLOTS * 16) as u64, vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST, Location::Device)?;
            immediate(gpu, |cmd| {
                let to_dst = [vk::ImageMemoryBarrier2::default()
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::GENERAL)
                    .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                    .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ)
                    .image(image)
                    .subresource_range(range)];
                dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&to_dst));
                dev.cmd_clear_color_image(cmd, image, vk::ImageLayout::GENERAL, &vk::ClearColorValue { uint32: [DEFAULT, 0, 0, 0] }, &[range]);
                // 归属全部写成一个不可能的列坐标。
                dev.cmd_fill_buffer(cmd, owner.handle, 0, vk::WHOLE_SIZE, NO_OWNER);
            })?;
            Ok(Self { image, memory, view, owner })
        }
    }

    fn slot(col: [i32; 2]) -> (u32, u32) {
        (col[0].rem_euclid(SLOTS as i32) as u32, col[1].rem_euclid(SLOTS as i32) as u32)
    }

    /// 把一列写进暂存区并录制拷贝。返回用掉的暂存字节数。
    pub fn record_upload(&self, dev: &ash::Device, cmd: vk::CommandBuffer, staging: &Buffer, offset: u64, c: &LightColumn) -> u64 {
        let mut data = vec![0u16; (COLUMN_BYTES / 2) as usize];
        for (i, row) in data.chunks_exact_mut(16).enumerate() {
            let (z, ring) = (i / HEIGHT as usize, (i % HEIGHT as usize) as i32);
            c.source.row(z, c.window + (ring - c.window).rem_euclid(HEIGHT as i32), row);
        }
        let bytes: &[u8] = unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), data.len() * 2) };
        staging.write(offset, bytes);
        let (sx, sz) = Self::slot(c.col);
        let mut own = [0u8; 16];
        for (d, v) in own.chunks_exact_mut(4).zip([c.col[0], c.col[1], c.window, 0]) {
            d.copy_from_slice(&v.to_le_bytes());
        }
        let own_off = offset + COLUMN_BYTES;
        staging.write(own_off, &own);
        unsafe {
            dev.cmd_copy_buffer_to_image(
                cmd,
                staging.handle,
                self.image,
                vk::ImageLayout::GENERAL,
                &[vk::BufferImageCopy::default()
                    .buffer_offset(offset)
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                    .image_offset(vk::Offset3D { x: (sx * 16) as i32, y: 0, z: (sz * 16) as i32 })
                    .image_extent(vk::Extent3D { width: 16, height: HEIGHT, depth: 16 })],
            );
            dev.cmd_copy_buffer(cmd, staging.handle, self.owner.handle, &[vk::BufferCopy { src_offset: own_off, dst_offset: ((sz * SLOTS + sx) * 16) as u64, size: 16 }]);
        }
        COLUMN_BYTES + 16
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            gpu.device.destroy_image_view(self.view, None);
            gpu.device.destroy_image(self.image, None);
            gpu.device.free_memory(self.memory, None);
        }
        self.owner.destroy(gpu);
    }
}
