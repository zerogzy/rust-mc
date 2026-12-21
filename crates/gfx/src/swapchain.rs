//! 交换链：创建、重建、每张图一个“画完”信号量。

use crate::context::Gpu;
use ash::vk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentPolicy {
    /// 垂直同步（FIFO）。
    Vsync,
    /// 不锁帧、不撕裂（MAILBOX），没有就退回 IMMEDIATE。
    LowLatency,
    /// 完全不等（IMMEDIATE），基准测试用。
    Uncapped,
}

pub struct Swapchain {
    pub handle: vk::SwapchainKHR,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
    pub present_mode: vk::PresentModeKHR,
    pub images: Vec<vk::Image>,
    pub views: Vec<vk::ImageView>,
    /// 每张交换链图一个，避免信号量在图还没呈现完时被复用。
    pub render_done: Vec<vk::Semaphore>,
}

impl Swapchain {
    pub fn new(gpu: &Gpu, size: (u32, u32), policy: PresentPolicy, old: vk::SwapchainKHR) -> Result<Self, vk::Result> {
        unsafe {
            let caps = gpu.surface_fn.get_physical_device_surface_capabilities(gpu.physical, gpu.surface)?;
            let formats = gpu.surface_fn.get_physical_device_surface_formats(gpu.physical, gpu.surface)?;
            let modes = gpu.surface_fn.get_physical_device_surface_present_modes(gpu.physical, gpu.surface)?;

            let format = formats
                .iter()
                .find(|f| f.format == vk::Format::B8G8R8A8_SRGB && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR)
                .or_else(|| formats.iter().find(|f| f.format == vk::Format::R8G8B8A8_SRGB))
                .copied()
                .unwrap_or(formats[0]);

            let wanted: &[vk::PresentModeKHR] = match policy {
                PresentPolicy::Vsync => &[vk::PresentModeKHR::FIFO],
                PresentPolicy::LowLatency => &[vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE],
                PresentPolicy::Uncapped => &[vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX],
            };
            let present_mode = wanted.iter().copied().find(|m| modes.contains(m)).unwrap_or(vk::PresentModeKHR::FIFO);

            let extent = if caps.current_extent.width != u32::MAX {
                caps.current_extent
            } else {
                vk::Extent2D {
                    width: size.0.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                    height: size.1.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
                }
            };

            let mut count = caps.min_image_count + 1;
            if caps.max_image_count > 0 {
                count = count.min(caps.max_image_count);
            }

            let info = vk::SwapchainCreateInfoKHR::default()
                .surface(gpu.surface)
                .min_image_count(count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(present_mode)
                .clipped(true)
                .old_swapchain(old);
            let handle = gpu.swapchain_fn.create_swapchain(&info, None)?;
            let images = gpu.swapchain_fn.get_swapchain_images(handle)?;

            let mut views = Vec::with_capacity(images.len());
            let mut render_done = Vec::with_capacity(images.len());
            for &image in &images {
                let v = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format.format)
                    .subresource_range(color_range());
                views.push(gpu.device.create_image_view(&v, None)?);
                render_done.push(gpu.device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?);
            }

            Ok(Self { handle, format: format.format, extent, present_mode, images, views, render_done })
        }
    }

    /// 调用前必须确认 GPU 已经不再使用它（device_wait_idle）。
    pub fn destroy(&mut self, gpu: &Gpu) {
        unsafe {
            for &v in &self.views {
                gpu.device.destroy_image_view(v, None);
            }
            for &s in &self.render_done {
                gpu.device.destroy_semaphore(s, None);
            }
            gpu.swapchain_fn.destroy_swapchain(self.handle, None);
        }
        self.views.clear();
        self.render_done.clear();
        self.images.clear();
    }
}

pub fn color_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1)
}
