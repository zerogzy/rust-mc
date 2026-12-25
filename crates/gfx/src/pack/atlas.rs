//! 光影包要的一张二维方块图集：从引擎的贴图数组抄过来，一层一格。
//!
//! 排法（shaderpack 的 pull.glsl 照它算 uv）：先是 16×16 的层，再是 64×64 的大图（各占 4×4 格），
//! 再是流动的流体（四块拼成 2×2 格）。

use super::build::{R, barrier, range, transition};
use crate::context::Gpu;
use crate::mem::{Image, immediate};
use crate::terrain::Terrain;
use crate::textures::TextureArray;
use ash::vk;

/// 一行多少格。
const COLS: u32 = 256;
const CELL: u32 = 16;
/// 流动贴图：水、岩浆，再是模组流体（面里只有 8 位，最多 255 种）。
const FLOWS: u32 = 257;
/// 水、岩浆流动贴图的第一层（terrain.wgsl 的 WATER_FLOW、LAVA_FLOW）。
const FLOW_LAYERS: [u32; 2] = [11, 17];
const C: vk::ImageAspectFlags = vk::ImageAspectFlags::COLOR;

pub struct Atlas {
    image: Image,
    pub size: [u32; 2],
    /// 编号表开头的 16 个字；第 4、7、8 个由别处填
    pub header: [u32; 16],
    /// (层, 图集里的格)，按层排
    places: Vec<(u32, [u32; 2])>,
}

impl Atlas {
    pub fn new(gpu: &Gpu, terrain: &Terrain) -> R<Atlas> {
        let (small, big) = terrain.arrays();
        // 多出来的一格留白，给没有贴图、只有颜色的方块用
        let big_row = (small.layers() + 1).div_ceil(COLS);
        let flow_row = big_row + big.layers().div_ceil(COLS / 4) * 4;
        let rows = flow_row + FLOWS.div_ceil(COLS / 2) * 2;
        let size = [COLS * CELL, rows * CELL];
        let mut header = [0; 16];
        (header[0], header[1], header[2], header[3]) = (COLS, size[0], size[1], big_row);
        (header[5], header[6]) = (flow_row, small.layers());

        let mut places: Vec<(u32, [u32; 2])> = (0..small.layers()).map(|l| (l, [l % COLS, l / COLS])).collect();
        let starts = FLOW_LAYERS.into_iter().chain(terrain.fluid_layers().iter().copied());
        for (k, first) in starts.take(FLOWS as usize).enumerate() {
            let k = k as u32;
            let at = [k % (COLS / 2) * 2, flow_row + k / (COLS / 2) * 2];
            places.extend((0..4).filter(|q| first.saturating_add(3) < small.layers() && *q < 4).map(|q| (first + q, [at[0] + (q & 1), at[1] + (q >> 1)])));
        }
        places.sort();

        use vk::ImageUsageFlags as U;
        let extent = vk::Extent2D { width: size[0], height: size[1] };
        let image = Image::new(gpu, extent, vk::Format::R8G8B8A8_UNORM, U::SAMPLED | U::TRANSFER_DST | U::TRANSFER_SRC, C, small.mips())?;
        let dev = &gpu.device;
        let atlas = Atlas { image, size, header, places };
        immediate(gpu, |cmd| {
            transition(dev, cmd, &[(atlas.image.handle, C, vk::ImageLayout::UNDEFINED, vk::ImageLayout::GENERAL)]);
            let white = vk::ClearColorValue { float32: [1.0; 4] };
            unsafe { dev.cmd_clear_color_image(cmd, atlas.image.handle, vk::ImageLayout::GENERAL, &white, &[range(C)]) };
            barrier(dev, cmd);
            atlas.copy(dev, cmd, small, &atlas.places, CELL);
            let big_places: Vec<_> = (0..big.layers()).map(|l| (l, [l % (COLS / 4) * 4, big_row + l / (COLS / 4) * 4])).collect();
            atlas.copy(dev, cmd, big, &big_places, CELL * 4);
            // 大图的数组只有 1 级，更小的几级在这里隔点缩出来：引擎自己画大图也总是取原图。不补的话远处是白的
            for m in 1..atlas.image.mips {
                let sub = |m| vk::ImageSubresourceLayers::default().aspect_mask(C).mip_level(m).layer_count(1);
                let area = |m: u32| [(0, big_row, 0), (COLS, flow_row, 1)].map(|(x, y, z)| vk::Offset3D { x: ((x * CELL) >> m) as i32, y: ((y * CELL) >> m) as i32, z });
                let blit = [vk::ImageBlit::default().src_subresource(sub(m - 1)).src_offsets(area(m - 1)).dst_subresource(sub(m)).dst_offsets(area(m))];
                let (image, layout) = (atlas.image.handle, vk::ImageLayout::GENERAL);
                if flow_row > big_row {
                    unsafe { dev.cmd_blit_image(cmd, image, layout, image, layout, &blit, vk::Filter::NEAREST) };
                    barrier(dev, cmd);
                }
            }
        })?;
        Ok(atlas)
    }

    pub fn view(&self) -> vk::ImageView {
        self.image.view
    }

    /// 动画换了内容的层跟着换。数组那边的上传要已经录好。
    pub fn update(&self, dev: &ash::Device, cmd: vk::CommandBuffer, terrain: &Terrain, updates: &[(u32, Vec<u8>)]) {
        if updates.is_empty() {
            return;
        }
        let mut list = Vec::new();
        for (layer, _) in updates {
            let from = self.places.partition_point(|p| p.0 < *layer);
            list.extend(self.places[from..].iter().take_while(|p| p.0 == *layer).copied());
        }
        self.copy(dev, cmd, terrain.arrays().0, &list, CELL);
    }

    fn copy(&self, dev: &ash::Device, cmd: vk::CommandBuffer, from: &TextureArray, places: &[(u32, [u32; 2])], edge: u32) {
        let (read, src) = (vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
        // 一张数组图一批
        let mut batches: Vec<(vk::Image, Vec<vk::ImageCopy>)> = Vec::new();
        for (layer, cell) in places {
            let (image, l) = from.locate(*layer);
            if batches.last().is_none_or(|b| b.0 != image) {
                batches.push((image, Vec::new()));
            }
            let regions = &mut batches.last_mut().expect("刚放的").1;
            for m in 0..from.mips() {
                let sub = |base| vk::ImageSubresourceLayers::default().aspect_mask(C).mip_level(m).base_array_layer(base).layer_count(1);
                let at = cell.map(|c| ((c * CELL) >> m) as i32);
                let e = edge >> m;
                regions.push(
                    vk::ImageCopy::default()
                        .src_subresource(sub(l))
                        .dst_subresource(sub(0))
                        .dst_offset(vk::Offset3D { x: at[0], y: at[1], z: 0 })
                        .extent(vk::Extent3D { width: e, height: e, depth: 1 }),
                );
            }
        }
        for (image, regions) in &batches {
            transition(dev, cmd, &[(*image, C, read, src)]);
            unsafe { dev.cmd_copy_image(cmd, *image, src, self.image.handle, vk::ImageLayout::GENERAL, regions) };
            transition(dev, cmd, &[(*image, C, src, read)]);
        }
        barrier(dev, cmd);
    }

    pub fn destroy(&self, gpu: &Gpu) {
        self.image.destroy(gpu);
    }
}
