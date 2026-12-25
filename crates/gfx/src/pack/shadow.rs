//! 阴影这一遍要画哪些区段：显卡上剔除，出三份间接绘制命令（实心、其余、远景）。

use super::build::R;
use crate::context::Gpu;
use crate::mem::{Buffer, Location};
use crate::terrain::Terrain;
use ash::vk;
use glam::Mat4;

const FRAMES: usize = crate::FRAMES_IN_FLIGHT;
/// 每份最多几条命令。
const MAX_DRAWS: u32 = 60_000;
const STRIDE: u64 = 256;

pub struct Cull {
    uniforms: Buffer,
    draws: Buffer,
    counters: Buffer,
    set_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: Vec<vk::DescriptorSet>,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl Cull {
    pub fn new(gpu: &Gpu, terrain: &Terrain) -> R<Cull> {
        use vk::BufferUsageFlags as U;
        use vk::DescriptorType as T;
        let dev = &gpu.device;
        let uniforms = Buffer::new(gpu, STRIDE * FRAMES as u64, U::UNIFORM_BUFFER, Location::Upload)?;
        let draws = Buffer::new(gpu, MAX_DRAWS as u64 * 60, U::STORAGE_BUFFER | U::INDIRECT_BUFFER, Location::Device)?;
        let counters = Buffer::new(gpu, 16, U::STORAGE_BUFFER | U::INDIRECT_BUFFER | U::TRANSFER_DST, Location::Device)?;
        let (_, metas, _, bodies) = terrain.shadow_buffers();
        let kind = |i: usize| if i == 0 { T::UNIFORM_BUFFER } else { T::STORAGE_BUFFER };
        let bindings: Vec<_> = (0..5)
            .map(|i| vk::DescriptorSetLayoutBinding::default().binding(i as u32).descriptor_type(kind(i)).descriptor_count(1).stage_flags(vk::ShaderStageFlags::COMPUTE))
            .collect();
        let n = FRAMES as u32;
        let sizes = [vk::DescriptorPoolSize { ty: T::UNIFORM_BUFFER, descriptor_count: n }, vk::DescriptorPoolSize { ty: T::STORAGE_BUFFER, descriptor_count: 4 * n }];
        unsafe {
            let set_layout = dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings), None)?;
            let pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(n).pool_sizes(&sizes), None)?;
            let sets = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&[set_layout; FRAMES]))?;
            for (f, set) in sets.iter().enumerate() {
                for (i, b) in [&uniforms, metas, &draws, &counters, bodies].into_iter().enumerate() {
                    let (offset, range) = if i == 0 { (f as u64 * STRIDE, STRIDE) } else { (0, vk::WHOLE_SIZE) };
                    let info = [vk::DescriptorBufferInfo { buffer: b.handle, offset, range }];
                    dev.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(*set).dst_binding(i as u32).descriptor_type(kind(i)).buffer_info(&info)], &[]);
                }
            }
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[set_layout]), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(&include_bytes!(concat!(env!("OUT_DIR"), "/pack_shadow.spv"))[..])).expect("SPIR-V");
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(c"cs_main");
            let made = dev.create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout)], None).map_err(|(_, e)| e);
            dev.destroy_shader_module(module, None);
            Ok(Cull { uniforms, draws, counters, set_layout, pool, sets, layout, pipeline: made?[0] })
        }
    }

    /// `mat`：相对相机的位置 → 阴影的裁剪空间。`distance` 是负数时不按远近剔除，只管近处的。`distant`：出不出远景的。
    #[allow(clippy::too_many_arguments)]
    pub fn record(&self, dev: &ash::Device, cmd: vk::CommandBuffer, frame: usize, terrain: &Terrain, camera: &crate::terrain::Camera, mat: Mat4, distance: f32, distant: bool) {
        let slots = terrain.slot_count();
        let mut b: Vec<u8> = mat.to_cols_array().iter().flat_map(|v| v.to_le_bytes()).collect();
        b.extend(camera.block.extend(0).to_array().iter().flat_map(|v| v.to_le_bytes()));
        b.extend(camera.frac.extend(0.0).to_array().iter().flat_map(|v| v.to_le_bytes()));
        b.extend([slots, MAX_DRAWS, (frame * crate::terrain::MAX_BODIES) as u32, distant as u32].iter().flat_map(|v| v.to_le_bytes()));
        b.extend([distance, 0.0, 0.0, 0.0].iter().flat_map(|v| v.to_le_bytes()));
        self.uniforms.write(frame as u64 * STRIDE, &b);
        unsafe {
            dev.cmd_fill_buffer(cmd, self.counters.handle, 0, vk::WHOLE_SIZE, 0);
            super::build::barrier(dev, cmd);
            dev.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
            dev.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[self.sets[frame]], &[]);
            dev.cmd_dispatch(cmd, slots.div_ceil(64).max(1), 1, 1);
        }
        super::build::barrier(dev, cmd);
    }

    pub fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, index: vk::Buffer, list: u64) {
        unsafe {
            dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
            dev.cmd_draw_indexed_indirect_count(cmd, self.draws.handle, list * MAX_DRAWS as u64 * 20, self.counters.handle, list * 4, MAX_DRAWS, 20);
        }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        [&self.uniforms, &self.draws, &self.counters].into_iter().for_each(|b| b.destroy(gpu));
        unsafe {
            gpu.device.destroy_pipeline(self.pipeline, None);
            gpu.device.destroy_pipeline_layout(self.layout, None);
            gpu.device.destroy_descriptor_pool(self.pool, None);
            gpu.device.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
