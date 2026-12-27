//! Vulkan 1.3 实例、表面、物理设备选择与逻辑设备。

use ash::vk;
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use std::ffi::{CStr, c_char};

pub struct Gpu {
    pub entry: ash::Entry,
    pub instance: ash::Instance,
    debug: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    pub surface_fn: ash::khr::surface::Instance,
    pub surface: vk::SurfaceKHR,
    pub physical: vk::PhysicalDevice,
    pub props: vk::PhysicalDeviceProperties,
    pub device: ash::Device,
    pub queue: vk::Queue,
    pub queue_family: u32,
    pub swapchain_fn: ash::khr::swapchain::Device,
    /// 一个时间戳刻度是多少纳秒；`None` 表示这个队列不支持时间戳。
    pub timestamp_ns: Option<f64>,
    pub geometry_shader: bool,
    /// 计算着色器能往全部颜色格式的图像里写
    pub storage_formats: bool,
    /// 顶点、片元着色器能写图像和缓冲
    pub storage_writes: bool,
    pub name: String,
    pub driver: String,
}

#[derive(Debug)]
pub enum InitError {
    Loader(ash::LoadingError),
    Vk(vk::Result),
    NoDevice(String),
}

impl std::fmt::Display for InitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Loader(e) => write!(f, "找不到 Vulkan 驱动：{e}"),
            Self::Vk(e) => write!(f, "Vulkan 错误：{e}"),
            Self::NoDevice(why) => write!(f, "没有满足要求的显卡（需要 Vulkan 1.3）：{why}"),
        }
    }
}

impl std::error::Error for InitError {}

impl From<vk::Result> for InitError {
    fn from(e: vk::Result) -> Self {
        Self::Vk(e)
    }
}

const VALIDATION: &CStr = c"VK_LAYER_KHRONOS_validation";

impl Gpu {
    pub fn new(display: RawDisplayHandle, window: RawWindowHandle) -> Result<Self, InitError> {
        unsafe {
            let entry = ash::Entry::load().map_err(InitError::Loader)?;

            // 校验层只在 debug 构建、并且本机装了 Vulkan SDK 时打开。
            let want_validation = cfg!(debug_assertions)
                && entry
                    .enumerate_instance_layer_properties()?
                    .iter()
                    .any(|l| l.layer_name_as_c_str().ok() == Some(VALIDATION));
            let layers: Vec<*const c_char> = if want_validation { vec![VALIDATION.as_ptr()] } else { vec![] };

            let mut exts: Vec<*const c_char> = ash_window::enumerate_required_extensions(display)?.to_vec();
            if want_validation {
                exts.push(ash::ext::debug_utils::NAME.as_ptr());
            }

            let app = vk::ApplicationInfo::default()
                .application_name(c"engine")
                .engine_name(c"engine")
                .api_version(vk::API_VERSION_1_3);
            let instance = entry.create_instance(
                &vk::InstanceCreateInfo::default().application_info(&app).enabled_layer_names(&layers).enabled_extension_names(&exts),
                None,
            )?;

            let debug = if want_validation {
                let f = ash::ext::debug_utils::Instance::new(&entry, &instance);
                let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                    .message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::WARNING | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR)
                    .message_type(
                        vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                            | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                            | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
                    )
                    .pfn_user_callback(Some(debug_callback));
                let m = f.create_debug_utils_messenger(&info, None)?;
                Some((f, m))
            } else {
                None
            };

            let surface_fn = ash::khr::surface::Instance::new(&entry, &instance);
            let surface = ash_window::create_surface(&entry, &instance, display, window, None)?;

            let (physical, queue_family) = pick_device(&instance, &surface_fn, surface)?;
            let props = instance.get_physical_device_properties(physical);
            let name = props.device_name_as_c_str().unwrap_or(c"?").to_string_lossy().into_owned();
            let driver = driver_version_string(&props);

            let qprops = instance.get_physical_device_queue_family_properties(physical);
            let timestamp_ns = (qprops[queue_family as usize].timestamp_valid_bits > 0).then_some(props.limits.timestamp_period as f64);

            // 现在就把后面要用的特性全打开：间接绘制计数（GPU 剔除）、bindless、缓冲区设备地址、时间线信号量。
            let mut f12 = vk::PhysicalDeviceVulkan12Features::default()
                .draw_indirect_count(true)
                .descriptor_indexing(true)
                .runtime_descriptor_array(true)
                .descriptor_binding_partially_bound(true)
                .descriptor_binding_variable_descriptor_count(true)
                .shader_sampled_image_array_non_uniform_indexing(true)
                .descriptor_binding_sampled_image_update_after_bind(true)
                .buffer_device_address(true)
                .timeline_semaphore(true)
                .host_query_reset(true)
                .scalar_block_layout(true);
            let mut f13 = vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true).synchronization2(true).maintenance4(true);
            // 光影包的几何着色器；有就开
            let have = instance.get_physical_device_features(physical);
            let geometry_shader = have.geometry_shader == vk::TRUE;
            // 光影包的计算着色器往 r11f_g11f_b10f 一类的图像里写要这个；有就开
            let formats = have.shader_storage_image_extended_formats == vk::TRUE;
            // 光影包的顶点、片元着色器写体素图要这两个；有就开
            let writes = have.vertex_pipeline_stores_and_atomics == vk::TRUE && have.fragment_stores_and_atomics == vk::TRUE;
            let core = vk::PhysicalDeviceFeatures::default().vertex_pipeline_stores_and_atomics(writes).fragment_stores_and_atomics(writes).geometry_shader(geometry_shader).shader_storage_image_extended_formats(formats).multi_draw_indirect(true).draw_indirect_first_instance(true).sampler_anisotropy(true).independent_blend(true);

            let prio = [1.0f32];
            let qinfo = [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_family).queue_priorities(&prio)];
            let dev_exts = [ash::khr::swapchain::NAME.as_ptr()];
            let info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&qinfo)
                .enabled_extension_names(&dev_exts)
                .enabled_features(&core)
                .push_next(&mut f12)
                .push_next(&mut f13);
            let device = instance.create_device(physical, &info, None)?;
            let queue = device.get_device_queue(queue_family, 0);
            let swapchain_fn = ash::khr::swapchain::Device::new(&instance, &device);

            Ok(Self {
                entry,
                instance,
                debug,
                surface_fn,
                surface,
                physical,
                props,
                device,
                queue,
                queue_family,
                swapchain_fn,
                timestamp_ns,
                geometry_shader,
                storage_formats: formats,
                storage_writes: writes,
                name,
                driver,
            })
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.destroy_device(None);
            self.surface_fn.destroy_surface(self.surface, None);
            if let Some((f, m)) = self.debug.take() {
                f.destroy_debug_utils_messenger(m, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

unsafe fn pick_device(
    instance: &ash::Instance,
    surface_fn: &ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Result<(vk::PhysicalDevice, u32), InitError> {
    let mut best: Option<(i32, vk::PhysicalDevice, u32)> = None;
    let mut reasons = Vec::new();
    for pd in unsafe { instance.enumerate_physical_devices()? } {
        let props = unsafe { instance.get_physical_device_properties(pd) };
        let name = props.device_name_as_c_str().unwrap_or(c"?").to_string_lossy().into_owned();
        if props.api_version < vk::API_VERSION_1_3 {
            reasons.push(format!("{name}: 不支持 Vulkan 1.3"));
            continue;
        }
        let mut f12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut f12).push_next(&mut f13);
        unsafe { instance.get_physical_device_features2(pd, &mut f2) };
        let core = f2.features;
        let ok = core.independent_blend == 1
            && f13.dynamic_rendering == 1
            && f13.synchronization2 == 1
            && f13.maintenance4 == 1
            && f12.draw_indirect_count == 1
            && f12.descriptor_indexing == 1
            && f12.runtime_descriptor_array == 1
            && f12.descriptor_binding_partially_bound == 1
            && f12.descriptor_binding_variable_descriptor_count == 1
            && f12.shader_sampled_image_array_non_uniform_indexing == 1
            && f12.descriptor_binding_sampled_image_update_after_bind == 1
            && f12.buffer_device_address == 1
            && f12.timeline_semaphore == 1
            && f12.host_query_reset == 1
            && f12.scalar_block_layout == 1
            && core.multi_draw_indirect == 1
            && core.draw_indirect_first_instance == 1
            && core.sampler_anisotropy == 1;
        if !ok {
            reasons.push(format!("{name}: 缺少必需特性"));
            continue;
        }
        let families = unsafe { instance.get_physical_device_queue_family_properties(pd) };
        let family = families.iter().enumerate().find_map(|(i, q)| {
            let present = unsafe { surface_fn.get_physical_device_surface_support(pd, i as u32, surface) }.unwrap_or(false);
            (q.queue_flags.contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE) && present).then_some(i as u32)
        });
        let Some(family) = family else {
            reasons.push(format!("{name}: 没有能画图又能显示的队列"));
            continue;
        };
        let score = match props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 1000,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 100,
            _ => 10,
        };
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, pd, family));
        }
    }
    best.map(|b| (b.1, b.2)).ok_or_else(|| InitError::NoDevice(reasons.join("；")))
}

fn driver_version_string(p: &vk::PhysicalDeviceProperties) -> String {
    let v = p.driver_version;
    if p.vendor_id == 0x10DE {
        // NVIDIA 的版本号编码方式不同。
        format!("{}.{}", (v >> 22) & 0x3ff, (v >> 14) & 0xff)
    } else {
        format!("{}.{}.{}", vk::api_version_major(v), vk::api_version_minor(v), vk::api_version_patch(v))
    }
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _ty: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user: *mut std::ffi::c_void,
) -> vk::Bool32 {
    let msg = unsafe { (*data).message_as_c_str() }.map(|m| m.to_string_lossy()).unwrap_or_default();
    eprintln!("[vulkan {severity:?}] {msg}");
    vk::FALSE
}
