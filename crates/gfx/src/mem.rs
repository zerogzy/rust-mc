//! 显存与缓冲区的简单封装。分配次数很少（十几个大块），直接用 vkAllocateMemory。

use crate::context::Gpu;
use ash::vk;

pub struct Buffer {
    pub handle: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub size: u64,
    /// 主机可见的缓冲区常驻映射；设备本地的为空指针。
    pub mapped: *mut u8,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Location {
    Device,
    Upload,
    Readback,
}

pub fn find_memory(gpu: &Gpu, bits: u32, want: &[vk::MemoryPropertyFlags]) -> Option<u32> {
    let props = unsafe { gpu.instance.get_physical_device_memory_properties(gpu.physical) };
    for &flags in want {
        for i in 0..props.memory_type_count {
            if bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(flags) {
                return Some(i);
            }
        }
    }
    None
}

impl Buffer {
    pub fn new(gpu: &Gpu, size: u64, usage: vk::BufferUsageFlags, loc: Location) -> Result<Self, vk::Result> {
        unsafe {
            let handle = gpu.device.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None)?;
            let req = gpu.device.get_buffer_memory_requirements(handle);
            let want: &[vk::MemoryPropertyFlags] = match loc {
                Location::Device => &[vk::MemoryPropertyFlags::DEVICE_LOCAL],
                Location::Upload => &[vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT],
                Location::Readback => &[
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT | vk::MemoryPropertyFlags::HOST_CACHED,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                ],
            };
            let ty = find_memory(gpu, req.memory_type_bits, want).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = gpu.device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            gpu.device.bind_buffer_memory(handle, memory, 0)?;
            let mapped = if loc == Location::Device {
                std::ptr::null_mut()
            } else {
                gpu.device.map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?.cast()
            };
            Ok(Self { handle, memory, size, mapped })
        }
    }

    /// 往映射的缓冲区写字节。
    pub fn write(&self, offset: u64, bytes: &[u8]) {
        assert!(!self.mapped.is_null() && offset + bytes.len() as u64 <= self.size);
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.mapped.add(offset as usize), bytes.len()) };
    }

    pub fn read<T: Copy>(&self, offset: u64) -> T {
        assert!(!self.mapped.is_null() && offset + std::mem::size_of::<T>() as u64 <= self.size);
        unsafe { std::ptr::read_unaligned(self.mapped.add(offset as usize).cast()) }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            gpu.device.destroy_buffer(self.handle, None);
            gpu.device.free_memory(self.memory, None);
        }
    }
}

pub struct Image {
    pub handle: vk::Image,
    pub memory: vk::DeviceMemory,
    /// 全部 mip 的视图。
    pub view: vk::ImageView,
    /// 每级一个视图。
    pub mip_views: Vec<vk::ImageView>,
    pub extent: vk::Extent2D,
    pub mips: u32,
}

impl Image {
    pub fn new(
        gpu: &Gpu,
        extent: vk::Extent2D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        mips: u32,
    ) -> Result<Self, vk::Result> {
        Self::make(gpu, extent, format, usage, aspect, mips, None)
    }

    /// 贴图数组（一层一级）。
    pub fn array(gpu: &Gpu, extent: vk::Extent2D, format: vk::Format, usage: vk::ImageUsageFlags, layers: u32) -> Result<Self, vk::Result> {
        Self::make(gpu, extent, format, usage, vk::ImageAspectFlags::COLOR, 1, Some(layers))
    }

    fn make(
        gpu: &Gpu,
        extent: vk::Extent2D,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect: vk::ImageAspectFlags,
        mips: u32,
        array: Option<u32>,
    ) -> Result<Self, vk::Result> {
        let layers = array.unwrap_or(1);
        let kind = if array.is_some() { vk::ImageViewType::TYPE_2D_ARRAY } else { vk::ImageViewType::TYPE_2D };
        unsafe {
            let info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(format)
                .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
                .mip_levels(mips)
                .array_layers(layers)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(usage);
            let handle = gpu.device.create_image(&info, None)?;
            let req = gpu.device.get_image_memory_requirements(handle);
            let ty = find_memory(gpu, req.memory_type_bits, &[vk::MemoryPropertyFlags::DEVICE_LOCAL]).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
            let memory = gpu.device.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(req.size).memory_type_index(ty), None)?;
            gpu.device.bind_image_memory(handle, memory, 0)?;
            let make_view = |base: u32, count: u32| {
                gpu.device.create_image_view(
                    &vk::ImageViewCreateInfo::default().image(handle).view_type(kind).format(format).subresource_range(
                        vk::ImageSubresourceRange::default().aspect_mask(aspect).base_mip_level(base).level_count(count).layer_count(layers),
                    ),
                    None,
                )
            };
            let view = make_view(0, mips)?;
            let mut mip_views = Vec::new();
            if mips > 1 {
                for m in 0..mips {
                    mip_views.push(make_view(m, 1)?);
                }
            }
            Ok(Self { handle, memory, view, mip_views, extent, mips })
        }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        unsafe {
            for &v in &self.mip_views {
                gpu.device.destroy_image_view(v, None);
            }
            gpu.device.destroy_image_view(self.view, None);
            gpu.device.destroy_image(self.handle, None);
            gpu.device.free_memory(self.memory, None);
        }
    }
}

/// 在 GPU 上立即执行一段命令并等它做完（只在初始化时用）。
pub fn immediate(gpu: &Gpu, f: impl FnOnce(vk::CommandBuffer)) -> Result<(), vk::Result> {
    unsafe {
        let pool = gpu.device.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(gpu.queue_family), None)?;
        let cmd = gpu.device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1),
        )?[0];
        gpu.device.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
        f(cmd);
        gpu.device.end_command_buffer(cmd)?;
        let fence = gpu.device.create_fence(&vk::FenceCreateInfo::default(), None)?;
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
        gpu.device.queue_submit2(gpu.queue, &[vk::SubmitInfo2::default().command_buffer_infos(&cmds)], fence)?;
        gpu.device.wait_for_fences(&[fence], true, u64::MAX)?;
        gpu.device.destroy_fence(fence, None);
        gpu.device.destroy_command_pool(pool, None);
        Ok(())
    }
}

/// 首次适配的区间分配器（单位：面）。
pub struct RangeAlloc {
    free: std::collections::BTreeMap<u32, u32>,
    pub used: u64,
}

impl RangeAlloc {
    pub fn new(capacity: u32) -> Self {
        let mut free = std::collections::BTreeMap::new();
        free.insert(0, capacity);
        Self { free, used: 0 }
    }

    pub fn alloc(&mut self, len: u32) -> Option<u32> {
        let (&start, &size) = self.free.iter().find(|&(_, &s)| s >= len)?;
        self.free.remove(&start);
        if size > len {
            self.free.insert(start + len, size - len);
        }
        self.used += len as u64;
        Some(start)
    }

    pub fn free(&mut self, start: u32, len: u32) {
        self.used -= len as u64;
        let mut start = start;
        let mut len = len;
        // 和后面相邻的空闲块合并。
        if let Some(&next_len) = self.free.get(&(start + len)) {
            self.free.remove(&(start + len));
            len += next_len;
        }
        // 和前面相邻的空闲块合并。
        if let Some((&prev, &prev_len)) = self.free.range(..start).next_back()
            && prev + prev_len == start
        {
            self.free.remove(&prev);
            start = prev;
            len += prev_len;
        }
        self.free.insert(start, len);
    }
}
