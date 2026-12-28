//! 模块用 `//! load` 声明的共享纹理（tex3d_0、tex3d_1、tex2d_0）：从文件读、上传到显卡。
//! 没加载时是 1×1(×1) 的黑色占位图。

use ash::vk;

pub struct UserTex {
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub dims: [u32; 3],
    /// 当前内容来自哪个文件（空 = 占位图）。
    pub source: String,
}

pub struct Uploader {
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
    pub mem_props: vk::PhysicalDeviceMemoryProperties,
}

impl Uploader {
    fn memory_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> Option<u32> {
        (0..self.mem_props.memory_type_count).find(|&i| bits & (1 << i) != 0 && self.mem_props.memory_types[i as usize].property_flags.contains(flags))
    }

    /// 建一张贴图并把 RGBA8 数据传上去，最后转成 GENERAL。
    pub fn create(&self, dims: [u32; 3], three_d: bool, rgba: &[u8], source: String) -> Result<UserTex, String> {
        let dev = &self.device;
        let format = vk::Format::R8G8B8A8_UNORM;
        let e = |r: vk::Result| r.to_string();
        unsafe {
            let image = dev
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(if three_d { vk::ImageType::TYPE_3D } else { vk::ImageType::TYPE_2D })
                        .format(format)
                        .extent(vk::Extent3D { width: dims[0], height: dims[1], depth: if three_d { dims[2] } else { 1 } })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
                    None,
                )
                .map_err(e)?;
            let req = dev.get_image_memory_requirements(image);
            let ty = self.memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL).ok_or("没有合适的显存类型")?;
            let memory = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None).map_err(e)?;
            dev.bind_image_memory(image, memory, 0).map_err(e)?;

            // 暂存缓冲
            let sb = dev
                .create_buffer(&vk::BufferCreateInfo::default().size(rgba.len() as u64).usage(vk::BufferUsageFlags::TRANSFER_SRC), None)
                .map_err(e)?;
            let sreq = dev.get_buffer_memory_requirements(sb);
            let sty = self
                .memory_type(sreq.memory_type_bits, vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT)
                .ok_or("没有主机可见显存")?;
            let smem = dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(sreq.size).memory_type_index(sty), None).map_err(e)?;
            dev.bind_buffer_memory(sb, smem, 0).map_err(e)?;
            let ptr = dev.map_memory(smem, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty()).map_err(e)?;
            std::ptr::copy_nonoverlapping(rgba.as_ptr(), ptr.cast(), rgba.len());
            dev.unmap_memory(smem);

            let pool = dev.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(self.queue_family), None).map_err(e)?;
            let cmd = dev
                .allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1))
                .map_err(e)?[0];
            dev.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)).map_err(e)?;
            let range = vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1);
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .image(image)
                .subresource_range(range)];
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            dev.cmd_copy_buffer_to_image(
                cmd,
                sb,
                image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers::default().aspect_mask(vk::ImageAspectFlags::COLOR).layer_count(1))
                    .image_extent(vk::Extent3D { width: dims[0], height: dims[1], depth: if three_d { dims[2] } else { 1 } })],
            );
            let b = [vk::ImageMemoryBarrier2::default()
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::GENERAL)
                .src_stage_mask(vk::PipelineStageFlags2::COPY)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::MEMORY_READ)
                .image(image)
                .subresource_range(range)];
            dev.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b));
            dev.end_command_buffer(cmd).map_err(e)?;
            let fence = dev.create_fence(&vk::FenceCreateInfo::default(), None).map_err(e)?;
            let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
            dev.queue_submit2(self.queue, &[vk::SubmitInfo2::default().command_buffer_infos(&cmds)], fence).map_err(e)?;
            dev.wait_for_fences(&[fence], true, u64::MAX).map_err(e)?;
            dev.destroy_fence(fence, None);
            dev.destroy_command_pool(pool, None);
            dev.destroy_buffer(sb, None);
            dev.free_memory(smem, None);

            let view = dev
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(if three_d { vk::ImageViewType::TYPE_3D } else { vk::ImageViewType::TYPE_2D })
                        .format(format)
                        .subresource_range(range),
                    None,
                )
                .map_err(e)?;
            Ok(UserTex { image, memory, view, dims, source })
        }
    }

    pub fn placeholder(&self, three_d: bool) -> Result<UserTex, String> {
        self.create([1, 1, 1], three_d, &[0, 0, 0, 0], String::new())
    }

    pub fn destroy(&self, t: &UserTex) {
        unsafe {
            self.device.destroy_image_view(t.view, None);
            self.device.destroy_image(t.image, None);
            self.device.free_memory(t.memory, None);
        }
    }
}

/// 读文件成 RGBA8。原始数据按声明的尺寸和格式（rgba8 / rgb8）；png 自动识别。
pub fn read_file(path: &std::path::Path, dims: &[u32], format: &str) -> Result<([u32; 3], Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("读不了 {}：{e}", path.display()))?;
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        let mut dec = png::Decoder::new(&bytes[..]);
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = dec.read_info().map_err(|e| e.to_string())?;
        let mut buf = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let src = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => src.to_vec(),
            png::ColorType::Rgb => src.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => src.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Grayscale => src.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err("调色板 png 应已展开".into()),
        };
        return Ok(([info.width, info.height, 1], rgba));
    }
    let d = [dims.first().copied().unwrap_or(1), dims.get(1).copied().unwrap_or(1), dims.get(2).copied().unwrap_or(1)];
    let n = (d[0] * d[1] * d[2]) as usize;
    let rgba = match format {
        "rgb8" => {
            if bytes.len() < n * 3 {
                return Err(format!("{} 大小不够（要 {} 字节）", path.display(), n * 3));
            }
            bytes[..n * 3].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        }
        _ => {
            if bytes.len() < n * 4 {
                return Err(format!("{} 大小不够（要 {} 字节）", path.display(), n * 4));
            }
            bytes[..n * 4].to_vec()
        }
    };
    Ok((d, rgba))
}
