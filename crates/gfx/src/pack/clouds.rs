//! 光影包里的云：照原版 26.3 net/minecraft/client/renderer/CloudRenderer.java 建网格，
//! 顶点数据照 Iris 82c5f0ad net/irisshaders/iris/pipeline/transform/transformer/VanillaTransformer.java 里云的那几段。
//! 改动：原版剔除背面，这里不剔除，看不见的面在 CPU 上就不出（openspec shaderpack-clouds 的 design.md D1）。

use super::Scene;
use super::build::{R, barrier};
use crate::context::Gpu;
use crate::mem::{Buffer, Location};
use ash::vk;
use shaderpack::CloudSetting;

pub const STRIDE: u32 = 28;
pub const LAYOUT: [(&str, vk::Format, u32); 5] = [
    ("iris_Position", vk::Format::R32G32B32_SFLOAT, 0),
    ("iris_Color", vk::Format::R8G8B8A8_UNORM, 12),
    ("iris_UV0", vk::Format::R16G16_UNORM, 16),
    ("iris_UV2", vk::Format::R16G16_SINT, 20),
    ("iris_Normal", vk::Format::R8G8B8A8_SNORM, 24),
];
/// 一格云的宽、高（格）。
const CELL: f32 = 12.0;
const HEIGHT: f32 = 4.0;
/// 最多多少个面，超出的（最远的）不画。官方贴图在最大距离下约 3.8 万个。
const MAX_FACES: usize = 65_536;
const FACE_BYTES: usize = STRIDE as usize * 4;

/// 面的方向，编号照原版 Direction。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Dir {
    Down,
    Up,
    North,
    South,
    West,
    East,
}
use Dir::*;

impl Dir {
    /// 四个角，照 clouds.vsh 的次序。
    fn corners(self) -> [[u8; 3]; 4] {
        match self {
            Down => [[1, 0, 0], [1, 0, 1], [0, 0, 1], [0, 0, 0]],
            Up => [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
            North => [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]],
            South => [[1, 0, 1], [1, 1, 1], [0, 1, 1], [0, 0, 1]],
            West => [[0, 0, 1], [0, 1, 1], [0, 1, 0], [0, 0, 0]],
            East => [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]],
        }
    }

    fn normal(self) -> [i8; 3] {
        match self {
            Down => [0, -1, 0],
            Up => [0, 1, 0],
            North => [0, 0, -1],
            South => [0, 0, 1],
            West => [-1, 0, 0],
            East => [1, 0, 0],
        }
    }

    fn shade(self) -> f32 {
        match self {
            Down => 0.7,
            Up => 1.0,
            North | South => 0.8,
            West | East => 0.9,
        }
    }
}

/// 相机相对云层。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Above,
    Inside,
    Below,
}

/// 网格由什么决定；变了才重建。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    cell: [i32; 2],
    side: Side,
    fancy: bool,
    radius: i32,
}

/// 一个面：相对相机的云格、方向、是不是朝里的。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Face {
    cell: [i32; 2],
    dir: Dir,
    inner: bool,
}

/// 哪几格有云。
struct Map {
    size: [u32; 2],
    filled: Vec<bool>,
}

impl Map {
    fn new(size: [u32; 2], rgba: &[u8]) -> Map {
        Map { size, filled: rgba.chunks_exact(4).map(|p| p[3] >= 10).collect() }
    }

    fn at(&self, x: i32, z: i32) -> bool {
        let [w, h] = self.size.map(|n| n as i32);
        self.filled[(x.rem_euclid(w) + z.rem_euclid(h) * w) as usize]
    }
}

/// `CloudRenderer.buildMesh`，由近到远。
fn faces(map: &Map, key: &Key) -> Vec<Face> {
    let mut out = Vec::new();
    let r = key.radius;
    let mut cell = |x: i32, z: i32| {
        let (i, j) = (key.cell[0] + x, key.cell[1] + z);
        if !map.at(i, j) {
            return;
        }
        let mut put = |dir, inner| out.push(Face { cell: [x, z], dir, inner });
        if !key.fancy {
            return put(Down, false);
        }
        match key.side {
            Side::Above => put(Up, false),
            Side::Below => put(Down, false),
            Side::Inside => {}
        }
        for (dir, faces_camera, next) in [(North, z > 0, [0, -1]), (South, z < 0, [0, 1]), (West, x > 0, [-1, 0]), (East, x < 0, [1, 0])] {
            if faces_camera && !map.at(i + next[0], j + next[1]) {
                put(dir, false);
            }
        }
        if x.abs() <= 1 && z.abs() <= 1 {
            // 相机要在这个面的里侧，才看得见它朝里的一面
            let sees = [(Down, key.side != Side::Below), (Up, key.side != Side::Above), (North, z <= 0), (South, z >= 0), (West, x <= 0), (East, x >= 0)];
            sees.into_iter().filter(|s| s.1).for_each(|(dir, _)| put(dir, true));
        }
    };
    for ring in 0..=2 * r {
        for x in -ring..=ring {
            let z = ring - x.abs();
            if z <= r && x * x + z * z <= r * r {
                if z != 0 {
                    cell(x, -z);
                }
                cell(x, z);
            }
        }
    }
    out
}

/// 面 → 顶点。位置从相机所在云格的角上算起；颜色还没乘云的颜色。
fn vertices(list: &[Face], fancy: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(list.len() * FACE_BYTES);
    for f in list {
        let shade = (if fancy { f.dir.shade() } else { Up.shade() } * 255.0).round() as u8;
        let mut corners = f.dir.corners();
        if f.inner {
            corners.reverse();
        }
        for c in corners {
            let p = [(f.cell[0] + c[0] as i32) as f32 * CELL, c[1] as f32 * HEIGHT, (f.cell[1] + c[2] as i32) as f32 * CELL];
            out.extend(p.iter().flat_map(|v| v.to_le_bytes()));
            // Iris 的面亮度带 0.8 的透明度
            out.extend([shade, shade, shade, 204]);
            out.extend([32768u16; 2].iter().flat_map(|v| v.to_le_bytes()));
            out.extend([240i16; 2].iter().flat_map(|v| v.to_le_bytes()));
            out.extend(f.dir.normal().map(|n| (n * 127) as u8));
            out.push(0);
        }
    }
    out
}

/// 画哪种：0 关、1 流畅、2 高品质。包写了的听包的，视距小于 4 个区块时不听（MixinOptions_CloudsOverride.java）。
fn mode(pack: Option<CloudSetting>, scene: &Scene) -> u32 {
    match pack {
        Some(s) if scene.far >= 64.0 => match s {
            CloudSetting::Off => 0,
            CloudSetting::Fast => 1,
            CloudSetting::Fancy => 2,
        },
        _ => scene.cloud_mode,
    }
}

/// `cloudTime`：MixinLevelRenderer.java。
fn time(scene: &Scene, width: u32) -> f32 {
    (scene.cloud_ticks.rem_euclid(width.max(1) as i64 * 400) as f32 + scene.cloud_partial) * 0.03
}

/// 这一帧画什么：网格的键，和网格的原点相对相机在哪。
fn place(scene: &Scene, size: [u32; 2], mode: u32) -> (Key, [f32; 3]) {
    let at = crate::Clouds { ticks: scene.cloud_ticks, partial: scene.cloud_partial, ..Default::default() }.place(scene.camera.to_array(), 1.0, size);
    let bottom = (scene.cloud_height as f64 - scene.camera.y) as f32;
    let side = if bottom + HEIGHT < 0.0 {
        Side::Above
    } else if bottom > 0.0 {
        Side::Below
    } else {
        Side::Inside
    };
    let radius = (scene.cloud_range as f32 * 16.0 / CELL).ceil() as i32;
    (Key { cell: [at[0] as i32, at[1] as i32], side, fancy: mode == 2, radius }, [-at[2], bottom, -at[3]])
}

pub struct Clouds {
    map: Option<Map>,
    /// 有没有画云的管线；缓冲建不出来以后也是假
    drawn: bool,
    /// 顶点，和每个在途帧一份上传用的；头一次画云时才建
    buffers: Option<(Buffer, Buffer)>,
    built: Option<Key>,
    count: u32,
}

/// 顶点的缓冲，和上传用的。
fn buffers(gpu: &Gpu) -> R<(Buffer, Buffer)> {
    use vk::BufferUsageFlags as U;
    let bytes = (MAX_FACES * FACE_BYTES) as u64;
    let staging = Buffer::new(gpu, bytes * crate::FRAMES_IN_FLIGHT as u64, U::TRANSFER_SRC, Location::Upload)?;
    match Buffer::new(gpu, bytes, U::VERTEX_BUFFER | U::TRANSFER_DST, Location::Device) {
        Ok(b) => Ok((b, staging)),
        Err(e) => {
            staging.destroy(gpu);
            Err(e)
        }
    }
}

impl Clouds {
    pub fn new(picture: Option<([u32; 2], Vec<u8>)>, drawn: bool) -> Clouds {
        let map = picture.filter(|(size, px)| size[0] * size[1] > 0 && px.len() == (size[0] * size[1] * 4) as usize).map(|(size, px)| Map::new(size, &px));
        Clouds { map, drawn, buffers: None, built: None, count: 0 }
    }

    pub fn time(&self, scene: &Scene) -> f32 {
        self.map.as_ref().map_or(0.0, |m| time(scene, m.size[0]))
    }

    /// 该重建就重建。给出网格的原点相对相机在哪；这一帧不画云就是 `None`。
    pub fn prepare(&mut self, gpu: &Gpu, cmd: vk::CommandBuffer, frame: usize, scene: &Scene, pack: Option<CloudSetting>) -> Option<[f32; 3]> {
        let dev = &gpu.device;
        let map = self.map.as_ref()?;
        let mode = mode(pack, scene);
        if !self.drawn || mode == 0 || scene.cloud_color[3] <= 0.0 {
            return None;
        }
        if self.buffers.is_none() {
            match buffers(gpu) {
                Ok(b) => self.buffers = Some(b),
                Err(e) => {
                    eprintln!("光影包：云的顶点缓冲建不了（{e}），不画云");
                    self.drawn = false;
                }
            }
        }
        let (buffer, staging) = self.buffers.as_ref()?;
        let (key, origin) = place(scene, map.size, mode);
        if self.built != Some(key) {
            let mut list = faces(map, &key);
            list.truncate(MAX_FACES);
            self.count = list.len() as u32;
            self.built = Some(key);
            if !list.is_empty() {
                let bytes = vertices(&list, key.fancy);
                let from = (frame * MAX_FACES * FACE_BYTES) as u64;
                staging.write(from, &bytes);
                // 前一帧可能还在读
                barrier(dev, cmd);
                let copy = vk::BufferCopy { src_offset: from, dst_offset: 0, size: bytes.len() as u64 };
                unsafe { dev.cmd_copy_buffer(cmd, staging.handle, buffer.handle, &[copy]) };
                barrier(dev, cmd);
            }
        }
        (self.count > 0).then_some(origin)
    }

    /// 截图视图对画面用：往屏幕上这一点（-1～1，y 朝上）看，云底那一层是不是有云。
    /// 看不到那一层、太远、离格子的边太近（`margin` 格）说不准的是 `None`。
    pub fn covers(&self, scene: &Scene, at: [f32; 2], margin: f32) -> Option<bool> {
        let map = self.map.as_ref()?;
        let (key, origin) = place(scene, map.size, 1);
        let tan = (scene.fov_y * 0.5).tan();
        let aspect = scene.screen[0] as f32 / scene.screen[1].max(1) as f32;
        let ray = scene.view.inverse().transform_vector3(glam::Vec3::new(at[0] * tan * aspect, at[1] * tan, -1.0));
        let t = origin[1] / ray.y;
        if !t.is_finite() || t <= 0.0 {
            return None;
        }
        let p = [ray.x * t - origin[0], ray.z * t - origin[2]].map(|v| v / CELL);
        let edge = margin / CELL;
        if p.iter().any(|v| v.rem_euclid(1.0) < edge || v.rem_euclid(1.0) > 1.0 - edge) || p[0].hypot(p[1]) > (key.radius - 2) as f32 {
            return None;
        }
        Some(map.at(key.cell[0] + p[0].floor() as i32, key.cell[1] + p[1].floor() as i32))
    }

    /// 管线和描述符已经绑好；`index` 是四边形的索引，`constant` 是常数属性的缓冲。
    pub fn draw(&self, dev: &ash::Device, cmd: vk::CommandBuffer, index: vk::Buffer, constant: (vk::Buffer, u64)) {
        let Some((buffer, _)) = &self.buffers else { return };
        unsafe {
            dev.cmd_bind_vertex_buffers(cmd, 0, &[buffer.handle, constant.0], &[0, constant.1]);
            dev.cmd_bind_index_buffer(cmd, index, 0, vk::IndexType::UINT32);
            dev.cmd_draw_indexed(cmd, self.count * 6, 1, 0, 0, 0);
        }
    }

    pub fn destroy(&self, gpu: &Gpu) {
        if let Some((a, b)) = &self.buffers {
            a.destroy(gpu);
            b.destroy(gpu);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16×16 的图，只有给的几格有云。
    fn map(cells: &[[i32; 2]]) -> Map {
        let mut px = vec![0u8; 16 * 16 * 4];
        for [x, z] in cells {
            px[((x + z * 16) * 4 + 3) as usize] = 255;
        }
        Map::new([16, 16], &px)
    }

    fn seen(m: &Map, cell: [i32; 2], side: Side, fancy: bool) -> Vec<Face> {
        faces(m, &Key { cell, side, fancy, radius: 6 })
    }

    fn outer(list: &[Face]) -> Vec<Dir> {
        assert!(list.iter().all(|f| !f.inner), "{list:?}");
        let mut v: Vec<_> = list.iter().map(|f| f.dir).collect();
        v.sort();
        v
    }

    /// shaderpack-clouds / 光影包里的云 / 看得见哪些面
    #[test]
    fn only_faces_towards_the_camera() {
        let m = map(&[[8, 8]]);
        // 云在相机的东南：x、z 都大
        assert_eq!(outer(&seen(&m, [5, 5], Side::Below, true)), [Down, North, West]);
        assert_eq!(outer(&seen(&m, [5, 5], Side::Above, true)), [Up, North, West]);
        assert_eq!(outer(&seen(&m, [5, 5], Side::Inside, true)), [North, West]);
        assert_eq!(outer(&seen(&m, [11, 11], Side::Below, true)), [Down, South, East]);
        // 挨着的两块之间没有面
        let pair = map(&[[8, 8], [9, 8]]);
        assert_eq!(outer(&seen(&pair, [5, 5], Side::Below, true)), [Down, Down, North, North, West]);
        // 出了半径的不画
        assert!(seen(&m, [2, 2], Side::Below, true).is_empty());
    }

    /// shaderpack-clouds / 光影包里的云 / 流畅只有一层
    #[test]
    fn fast_clouds_are_one_layer() {
        let m = map(&[[8, 8], [8, 9]]);
        for side in [Side::Above, Side::Inside, Side::Below] {
            let list = seen(&m, [8, 8], side, false);
            assert_eq!(outer(&list), [Down, Down]);
            let bytes = vertices(&list, false);
            assert_eq!(bytes.len(), 2 * FACE_BYTES);
            assert!(bytes.chunks_exact(STRIDE as usize).all(|v| v[12..16] == [255, 255, 255, 204]));
        }
    }

    /// shaderpack-clouds / 光影包里的云 / 钻在云里
    #[test]
    fn inside_a_cloud_the_inner_faces_show() {
        let m = map(&[[8, 8]]);
        let list = seen(&m, [8, 8], Side::Inside, true);
        assert!(list.iter().all(|f| f.inner));
        assert_eq!(list.iter().map(|f| f.dir).collect::<Vec<_>>(), [Down, Up, North, South, West, East]);
        // 站在旁边一格：隔着的那块只看得见里面远的一侧，两格以外没有朝里的面
        let east: Vec<_> = seen(&m, [7, 8], Side::Inside, true).into_iter().filter(|f| f.inner).map(|f| f.dir).collect();
        assert_eq!(east, [Down, Up, North, South, East]);
        assert!(seen(&m, [6, 8], Side::Inside, true).iter().all(|f| !f.inner));
    }

    /// 顶点：位置、亮度、法线。
    #[test]
    fn vertices_follow_iris() {
        let bytes = vertices(&[Face { cell: [2, -3], dir: East, inner: false }], true);
        let f = |v: usize, i: usize| f32::from_le_bytes(bytes[v * STRIDE as usize + i * 4..][..4].try_into().unwrap());
        let at: Vec<_> = (0..4).map(|v| [f(v, 0), f(v, 1), f(v, 2)]).collect();
        assert_eq!(at, [[36.0, 0.0, -36.0], [36.0, 4.0, -36.0], [36.0, 4.0, -24.0], [36.0, 0.0, -24.0]]);
        assert_eq!(bytes[12..16], [230, 230, 230, 204]);
        assert_eq!(bytes[20..28], [240, 0, 240, 0, 127, 0, 0, 0]);
    }

    /// shaderpack-clouds / 光影包里的云 / 包说了算
    #[test]
    fn the_pack_decides() {
        let s = |cloud_mode, chunks: u32| Scene { cloud_mode, far: (chunks * 16) as f32, ..Default::default() };
        assert_eq!(mode(Some(CloudSetting::Off), &s(2, 12)), 0);
        assert_eq!(mode(Some(CloudSetting::Fast), &s(0, 12)), 1);
        assert_eq!(mode(Some(CloudSetting::Fancy), &s(1, 4)), 2);
        assert_eq!(mode(None, &s(1, 12)), 1);
        assert_eq!(mode(Some(CloudSetting::Off), &s(2, 3)), 2);
        assert_eq!(mode(Some(CloudSetting::Fast), &s(0, 3)), 0);
    }

    /// shaderpack-clouds / 光影包里的云 / cloudTime
    #[test]
    fn cloud_time_follows_the_world() {
        let s = |cloud_ticks| Scene { cloud_ticks, cloud_partial: 0.5, ..Default::default() };
        assert!((time(&s(1000), 256) - 30.015).abs() < 1e-4);
        assert_eq!(time(&s(1000), 256), time(&s(103_400), 256));
    }

    /// 网格的原点：格内的偏移，和云底离相机多高。
    #[test]
    fn the_mesh_moves_with_the_clouds() {
        let at = |y: f64, ticks| place(&Scene { camera: glam::DVec3::new(5.0, y, 30.0), cloud_ticks: ticks, cloud_height: 192.0, cloud_range: 128, ..Default::default() }, [256, 256], 2);
        let (key, origin) = at(100.0, 1000);
        assert_eq!(key, Key { cell: [2, 2], side: Side::Below, fancy: true, radius: 171 });
        assert!((origin[0] + 11.0).abs() < 1e-3 && origin[1] == 92.0 && (origin[2] + 9.96).abs() < 1e-3, "{origin:?}");
        // 同一格里往前走，网格不用重建
        assert_eq!(at(100.0, 1010).0, key);
        assert_ne!(at(100.0, 1100).0, key);
        assert_eq!([at(192.0, 0), at(196.0, 0), at(196.1, 0)].map(|v| v.0.side), [Side::Inside, Side::Inside, Side::Above]);
    }
}
