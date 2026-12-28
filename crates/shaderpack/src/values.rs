//! 标准 uniform 每帧的值。引擎把这一帧的情况填进 [`Scene`]，这里照 Iris 82c5f0ad
//! net/irisshaders/iris/uniforms/*.java、shadows/ShadowMatrices.java 的约定换算。
//! 矩阵都是 OpenGL 式的（正向、-1～1）。

use crate::translate::BlockLayout;
use crate::{CustomUniforms, PackDirectives, Value};
use glam::{DVec3, Mat4, Vec3, Vec4};
use std::collections::BTreeMap;
use std::f32::consts::PI;

/// 光照图的输入，原版的环境属性（LightmapRenderStateExtractor.java）。颜色是 sRGB 数值。
#[derive(Clone, Copy, Debug)]
pub struct LightMap {
    pub sky_factor: f32,
    /// 1.4 加闪烁
    pub block_factor: f32,
    pub block_tint: [f32; 3],
    pub sky_color: [f32; 3],
    pub ambient: [f32; 3],
    pub night_color: [f32; 3],
}

impl Default for LightMap {
    fn default() -> Self {
        LightMap { sky_factor: 1.0, block_factor: 1.4, block_tint: [1.0, 0.85, 0.55], sky_color: [1.0; 3], ambient: [0.0; 3], night_color: [0.6; 3] }
    }
}

impl LightMap {
    /// 16×16 的 RGBA8，横着是方块光、竖着是天空光。照原版 26.3 assets/minecraft/shaders/core/lightmap.fsh，
    /// 引擎没有的首领战变暗、黑暗效果不算。
    pub fn texture(&self, night_vision: f32, brightness: f32) -> Vec<u8> {
        let curve = |l: f32| l / (4.0 - 3.0 * l);
        let base = Vec3::from(self.ambient).max(Vec3::from(self.night_color) * night_vision);
        let mut out = Vec::with_capacity(1024);
        for sky in 0..16 {
            for block in 0..16 {
                let (b, s) = (block as f32 / 15.0, sky as f32 / 15.0);
                let mix = 0.9 * (2.0 * b - 1.0) * (2.0 * b - 1.0);
                let block_color = Vec3::from(self.block_tint).lerp(Vec3::ONE, mix);
                let c = base + Vec3::from(self.sky_color) * curve(s) * self.sky_factor + block_color * curve(b) * self.block_factor;
                let c = c.clamp(Vec3::ZERO, Vec3::ONE);
                let top = c.max_element();
                let bright = if top > 0.0 { c * ((1.0 - (1.0 - top).powi(4)) / top) } else { c };
                let c = c.lerp(bright, brightness).clamp(Vec3::ZERO, Vec3::ONE);
                out.extend(c.to_array().map(|v| (v * 255.0 + 0.5) as u8));
                out.push(255);
            }
        }
        out
    }
}

/// 引擎给的。默认值是"没有这个信息"时用的。
#[derive(Clone, Debug)]
pub struct Scene {
    /// 相机的世界坐标、玩家眼睛的世界坐标
    pub camera: DVec3,
    pub eye: DVec3,
    /// 世界 → 视图的旋转，视图朝 -Z
    pub view: Mat4,
    /// 竖直视野，弧度
    pub fov_y: f32,
    pub screen: [u32; 2],
    /// 近处地形的视距，格
    pub far: f32,
    /// 远景画到多远，格；没有远景是 0
    pub dh_far: f32,
    /// 近处有的地方还没加载，远景顶上了：远景的近平面拉到跟前
    pub dh_close: bool,
    /// 这一帧用了几秒
    pub dt: f32,
    /// 时间线给的角度，度；正午太阳是 0
    pub sun_angle: f32,
    pub moon_angle: f32,
    pub moon_phase: i32,
    pub world_time: i32,
    pub world_day: i32,
    pub rain: f32,
    pub thunder: f32,
    /// sRGB 数值
    pub sky_color: [f32; 3],
    pub fog_color: [f32; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    /// 眼睛处的方块光、天光，0～15
    pub eye_light: [i32; 2],
    /// 0 空气 1 水 2 岩浆 3 细雪
    pub eye_in: i32,
    pub night_vision: f32,
    pub light: LightMap,
    /// 度，画星星用
    pub star_angle: f32,
    pub star_brightness: f32,
    /// 晨昏的霞光，alpha 是浓淡
    pub sunset: [f32; 4],
    pub min_y: i32,
    pub height: i32,
    pub logical_height: i32,
    pub sea_level: i32,
    pub cloud_height: f32,
    pub cloud_time: f32,
    /// 视频设置的「云」（0 关、1 流畅、2 高品质）和「云层距离」（区块）
    pub cloud_mode: u32,
    pub cloud_range: u32,
    pub cloud_color: [f32; 4],
    /// 世界的刻数，和不足一刻的部分
    pub cloud_ticks: i64,
    pub cloud_partial: f32,
    pub ambient_light: f32,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    /// 群系：编号、温度、降水量、降水（0 没有 1 雨 2 雪）
    pub biome: i32,
    pub temperature: f32,
    pub rainfall: f32,
    pub precipitation: i32,
    /// 主手、副手：物品编号、亮度
    pub held: [(i32, i32); 2],
    /// 指着的方块：编号、中心的世界坐标
    pub selected: Option<(i32, DVec3)>,
    /// 0～1，和上限
    pub health: [f32; 2],
    pub hunger: f32,
    pub armor: f32,
    pub sneaking: bool,
    pub sprinting: bool,
    pub on_ground: bool,
    pub burning: bool,
    pub hurt: bool,
    pub spectator: bool,
    pub elytra: bool,
    pub swimming: bool,
    pub feet_in_water: bool,
    pub first_person: bool,
    pub hide_gui: bool,
    pub body_yaw: f32,
    pub brightness: f32,
    /// 本机时间：年月日、时分秒、今年第几秒、今年还剩几秒
    pub date: [i32; 3],
    pub time: [i32; 3],
    pub year: [i32; 2],
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            camera: DVec3::ZERO,
            eye: DVec3::ZERO,
            view: Mat4::IDENTITY,
            fov_y: 70f32.to_radians(),
            screen: [1, 1],
            far: 256.0,
            dh_far: 0.0,
            dh_close: false,
            dt: 0.0,
            sun_angle: 0.0,
            moon_angle: 180.0,
            moon_phase: 0,
            world_time: 6000,
            world_day: 0,
            rain: 0.0,
            thunder: 0.0,
            sky_color: [0.47, 0.65, 1.0],
            fog_color: [0.75, 0.85, 1.0],
            fog_start: 0.0,
            fog_end: 256.0,
            eye_light: [0, 15],
            eye_in: 0,
            night_vision: 0.0,
            light: LightMap::default(),
            star_angle: 0.0,
            star_brightness: 0.0,
            sunset: [0.0; 4],
            min_y: 0,
            height: 256,
            logical_height: 256,
            sea_level: 63,
            cloud_height: 192.0,
            cloud_time: 0.0,
            cloud_mode: 0,
            cloud_range: 0,
            cloud_color: [1.0; 4],
            cloud_ticks: 0,
            cloud_partial: 0.0,
            ambient_light: 0.0,
            has_skylight: true,
            has_ceiling: false,
            biome: 0,
            temperature: 0.8,
            rainfall: 0.4,
            precipitation: 1,
            held: [(-1, 0); 2],
            selected: None,
            health: [1.0, 20.0],
            hunger: 1.0,
            armor: 0.0,
            sneaking: false,
            sprinting: false,
            on_ground: true,
            burning: false,
            hurt: false,
            spectator: false,
            elytra: false,
            swimming: false,
            feet_in_water: false,
            first_person: true,
            hide_gui: false,
            body_yaw: 0.0,
            brightness: 0.5,
            date: [2026, 1, 1],
            time: [0; 3],
            year: [0; 2],
        }
    }
}

/// 按半衰期平滑（SmoothedFloat.java）。半衰期的单位是十分之一秒。
#[derive(Clone, Copy, Debug, Default)]
struct Smoothed(Option<f32>);

impl Smoothed {
    fn step(&mut self, value: f32, up: f32, down: f32, dt: f32) -> f32 {
        let old = self.0.unwrap_or(value);
        let half = if value > old { up } else { down } * 0.1;
        let k = if half > 0.0 { 1.0 - (-dt * std::f32::consts::LN_2 / half).exp() } else { 1.0 };
        *self.0.insert(old + (value - old) * k)
    }
}

/// 要平滑的量，[`FrameValues`] 里各有一格。
const SMOOTH: [&str; 18] = [
    "wetness", "eye_block", "eye_sky", "rainStrengthS", "rainStrengthS2", "rainStrengthShiningStars", "isDry", "isRainy", "isSnowy", "cave",
    "frameTimeSmooth", "eyeBrightnessM", "isPrecipitationRain", "touchmybody", "sneakSmooth", "burningSmooth", "speed", "moved",
];

/// 一帧接一帧地求值：上一帧的矩阵、平滑量、相机的整段平移都在这里。
pub struct FrameValues {
    sun_path_rotation: f32,
    /// 雨变湿、变干，眼睛亮度的半衰期
    half_life: [f32; 3],
    shadow: ShadowView,
    smooth: [Smoothed; SMOOTH.len()],
    starter: Smoothed,
    shift: DVec3,
    camera: DVec3,
    frame: i32,
    clock: f32,
    values: BTreeMap<&'static str, Value>,
    custom: CustomUniforms,
    matrices: Matrices,
}

#[derive(Clone, Copy, Debug)]
struct ShadowView {
    distance: f32,
    near: f32,
    far: f32,
    interval: f32,
    fov: Option<f32>,
}

/// 画几何体要用的矩阵。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Matrices {
    pub view: Mat4,
    pub projection: Mat4,
    pub dh_projection: Mat4,
    pub shadow_view: Mat4,
    pub shadow_projection: Mat4,
}

/// 正向、-1～1 的透视。
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    Mat4::perspective_rh_gl(fov_y, aspect, near, far)
}

/// 太阳的 sunAngle：日出 0、正午 0.25（CelestialUniforms.getSunAngle）。
fn turn(angle: f32) -> f32 {
    (angle + 90.0).rem_euclid(360.0) / 360.0
}

/// 天体在世界里的方向，长度 100。
fn celestial(angle: f32, path: f32) -> Vec3 {
    let m = Mat4::from_rotation_y(-PI / 2.0) * Mat4::from_rotation_z(path.to_radians()) * Mat4::from_rotation_x(angle.to_radians());
    m.transform_vector3(Vec3::new(0.0, 100.0, 0.0))
}

fn mat(m: Mat4) -> Value {
    Value::Mat4(m.to_cols_array_2d())
}

fn vec3(v: Vec3) -> Value {
    Value::Vec3(v.to_array())
}

impl FrameValues {
    pub fn new(directives: &PackDirectives, custom: CustomUniforms) -> FrameValues {
        let s = &directives.shadow;
        FrameValues {
            sun_path_rotation: directives.sun_path_rotation,
            half_life: [directives.wetness_half_life, directives.dryness_half_life, directives.eye_brightness_half_life],
            shadow: ShadowView { distance: s.distance, near: s.near_plane, far: s.far_plane, interval: s.interval_size, fov: s.fov },
            smooth: Default::default(),
            starter: Smoothed::default(),
            shift: DVec3::ZERO,
            camera: DVec3::ZERO,
            frame: -1,
            clock: 0.0,
            values: BTreeMap::new(),
            custom,
            matrices: Matrices::default(),
        }
    }

    pub fn matrices(&self) -> &Matrices {
        &self.matrices
    }

    /// 某个 uniform 这一帧的值；包自己定义的优先。
    pub fn get(&self, name: &str) -> Option<Value> {
        self.custom.value(name).or_else(|| self.values.get(name).copied())
    }

    /// 算一帧。每帧调用一次。
    pub fn step(&mut self, s: &Scene) {
        use Value::{Bool as B, Float as F, IVec2, IVec3 as I3, Int as I, Vec3 as V3};
        let old: BTreeMap<&'static str, Value> = std::mem::take(&mut self.values);
        let first = self.frame < 0;
        self.frame = (self.frame + 1) % 720_720;
        self.clock = (self.clock + s.dt) % 3600.0;

        // 相机：离原点远了整段平移（CameraUniforms.CameraPositionTracker）
        let last = if first { s.camera } else { self.camera };
        let mut camera = s.camera + self.shift;
        let mut previous = last + self.shift;
        for i in [0, 2] {
            if camera[i].abs() > 30000.0 || (camera[i] - previous[i]).abs() > 1000.0 {
                let d = -(camera[i] - camera[i] % 30000.0);
                self.shift[i] += d;
                camera[i] += d;
                previous[i] += d;
            }
        }
        self.camera = s.camera;

        let aspect = s.screen[0] as f32 / s.screen[1].max(1) as f32;
        // 原版的远裁剪面是视距的 4 倍，不近于云层距离（Camera.java 的 depthFar）
        let projection = perspective(s.fov_y, aspect, 0.05, (s.far.max(32.0) * 4.0).max(s.cloud_range as f32 * 16.0));
        // DHCompatInternal.getFarPlane；近平面 Iris 向 Distant Horizons 要，这里自己定（shaderpack-distant 的 design.md D5）
        let dh_near = if s.dh_close { 1.0 } else { (s.far * 0.4).max(1.0) };
        let dh_far = (s.dh_far.max(s.far) + 512.0) * std::f32::consts::SQRT_2;
        let dh_projection = perspective(s.fov_y, aspect, dh_near, dh_far);
        let sun = turn(s.sun_angle);
        let moon = turn(s.moon_angle);
        let is_day = sun < 0.5;
        let shadow_angle = if is_day { sun } else { moon };
        let shadow_view = self.shadow_view(shadow_angle, s.camera);
        let half = self.shadow.distance;
        let end = |v: f32, sign: f32| if (v + 1.0).abs() < 1e-5 { sign * s.dh_far.max(s.far) } else { v };
        let shadow_projection = match self.shadow.fov {
            Some(fov) => perspective(fov.to_radians(), 1.0, 0.05, 256.0),
            None => Mat4::orthographic_rh_gl(-half, half, -half, half, end(self.shadow.near, -1.0), end(self.shadow.far, 1.0)),
        };
        self.matrices = Matrices { view: s.view, projection, dh_projection, shadow_view, shadow_projection };

        let path = self.sun_path_rotation;
        let in_view = |v: Vec3| s.view.transform_vector3(v);
        let sun_pos = in_view(celestial(s.sun_angle, path));
        let moon_pos = in_view(celestial(s.moon_angle, path));

        let sky = s.eye_light[1] as f32 * 16.0;
        let moved = (s.camera - last).abs().element_sum();
        let speed = (s.camera - last).length() as f32;
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        let [wet, dry, eye] = self.half_life;
        let rows: [(f32, f32, f32); SMOOTH.len()] = [
            (s.rain, wet, dry),
            (s.eye_light[0] as f32 * 16.0, eye, eye),
            (sky, eye, eye),
            (s.rain, 15.0, 15.0),
            (s.rain, 70.0, 1.0),
            (s.rain, 10.0, 11.0),
            (on(s.precipitation == 0), 20.0, 10.0),
            (on(s.precipitation == 1), 20.0, 10.0),
            (on(s.precipitation == 2), 20.0, 10.0),
            (if s.eye.y < 5.0 { 1.0 - sky / 240.0 } else { 0.0 }, 6.0, 12.0),
            (s.dt, 5.0, 5.0),
            (sky / 240.0, 5.0, 5.0),
            (on(s.precipitation == 1 && s.camera.y < 96.0), 6.0, 6.0),
            (if s.hurt { 0.4 } else { 0.0 }, 0.0, 0.1),
            (on(s.sneaking), 2.0, 0.9),
            (on(s.burning), 1.0, 2.0),
            (if s.dt > 0.0 { speed / s.dt } else { 0.0 }, 1.0, 1.5),
            (on(moved > 0.0 && moved < 1.0), 0.0, 31_536_000.0),
        ];
        let mut smooth = [0.0; SMOOTH.len()];
        for ((out, state), (v, up, down)) in smooth.iter_mut().zip(&mut self.smooth).zip(rows) {
            *out = state.step(v, up, down, s.dt);
        }
        let sm = |n: &str| smooth[SMOOTH.iter().position(|x| *x == n).unwrap_or(0)];
        let starter = self.starter.step(sm("moved"), 20.0, 20.0, s.dt);

        let time_angle = s.world_time as f32 / 24000.0;
        let adjusted = ((s.world_time as f32 / 1000.0 + 6.0) % 24.0 - 12.0).abs();
        let day = (5.4 - adjusted).clamp(0.0, 1.0);
        let night = (adjusted - 6.0).clamp(0.0, 1.0);
        let fract = |v: DVec3| V3((v - v.floor()).as_vec3().to_array());
        let whole = |v: DVec3| I3(v.floor().as_ivec3().to_array());
        let look = s.view.inverse().transform_vector3(Vec3::NEG_Z);
        let yaw = s.body_yaw.to_radians();
        // Iris 的 getSunAngle 给的是度，这两个公式直接拿它用，照抄
        let fade = |angle: f32, a: f32, k: f32| (1.0 - (((angle * 360.0 - 0.5).abs() - 0.25).abs() - a) * k).clamp(0.0, 1.0);
        let prev = |n: &str, now: Mat4| old.get(n).copied().unwrap_or(mat(now));

        let v = &mut self.values;
        let mut put = |list: &[(&'static str, Value)]| v.extend(list.iter().copied());
        put(&[
            ("gbufferModelView", mat(s.view)),
            ("gbufferModelViewInverse", mat(s.view.inverse())),
            ("gbufferProjection", mat(projection)),
            ("gbufferProjectionInverse", mat(projection.inverse())),
            ("gbufferPreviousModelView", prev("gbufferModelView", s.view)),
            ("gbufferPreviousProjection", prev("gbufferProjection", projection)),
            ("shadowModelView", mat(shadow_view)),
            ("shadowModelViewInverse", mat(shadow_view.inverse())),
            ("shadowProjection", mat(shadow_projection)),
            ("shadowProjectionInverse", mat(shadow_projection.inverse())),
            ("dhProjection", mat(dh_projection)),
            ("dhProjectionInverse", mat(dh_projection.inverse())),
            ("dhPreviousProjection", prev("dhProjection", dh_projection)),
            ("dhNearPlane", F(dh_near)),
            ("dhFarPlane", F(dh_far)),
            ("dhRenderDistance", I(s.dh_far.max(s.far) as i32)),
            ("cameraPosition", vec3(camera.as_vec3())),
            ("previousCameraPosition", vec3(previous.as_vec3())),
            ("cameraPositionFract", fract(s.camera)),
            ("cameraPositionInt", whole(s.camera)),
            ("previousCameraPositionFract", fract(last)),
            ("previousCameraPositionInt", whole(last)),
            ("eyePosition", vec3(s.eye.as_vec3())),
            ("relativeEyePosition", vec3((s.camera - s.eye).as_vec3())),
            ("eyeAltitude", F(s.camera.y as f32)),
            ("playerLookVector", vec3(look)),
            ("playerBodyVector", V3([-yaw.sin(), 0.0, yaw.cos()])),
            ("near", F(0.05)),
            ("far", F(s.far)),
            ("viewWidth", F(s.screen[0] as f32)),
            ("viewHeight", F(s.screen[1] as f32)),
            ("aspectRatio", F(aspect)),
            ("sunAngle", F(sun)),
            ("shadowAngle", F(shadow_angle)),
            ("sunPosition", vec3(sun_pos)),
            ("moonPosition", vec3(moon_pos)),
            ("shadowLightPosition", vec3(if is_day { sun_pos } else { moon_pos })),
            ("upPosition", vec3(in_view(Vec3::new(0.0, 100.0, 0.0)))),
            ("moonPhase", I(s.moon_phase)),
            ("worldTime", I(s.world_time)),
            ("worldDay", I(s.world_day)),
            ("timeAngle", F(time_angle)),
            ("timeBrightness", F((time_angle * PI * 2.0).sin().max(0.0))),
            ("moonBrightness", F((time_angle * PI * -2.0).sin().max(0.0))),
            ("shadowFade", F(fade(shadow_angle, 0.23, 100.0))),
            ("shdFade", F(fade(sun, 0.225, 40.0))),
            ("day", F(day)),
            ("night", F(night)),
            ("dawnDusk", F(1.0 - day - night)),
        ]);
        put(&[
            ("frameCounter", I(self.frame)),
            ("frameTime", F(s.dt)),
            ("frameTimeCounter", F(self.clock)),
            ("frameTimeSmooth", F(sm("frameTimeSmooth"))),
            ("currentDate", I3(s.date)),
            ("currentTime", I3(s.time)),
            ("currentYearTime", IVec2(s.year)),
            ("rainStrength", F(s.rain)),
            ("thunderStrength", F(s.thunder)),
            ("wetness", F(sm("wetness"))),
            ("rainStrengthS", F(sm("rainStrengthS"))),
            ("rainFactor", F(sm("rainStrengthS"))),
            ("rainStrengthS2", F(sm("rainStrengthS2"))),
            ("rainStrengthShiningStars", F(sm("rainStrengthShiningStars"))),
            ("isDry", F(sm("isDry"))),
            ("isRainy", F(sm("isRainy"))),
            ("isSnowy", F(sm("isSnowy"))),
            ("isPrecipitationRain", F(sm("isPrecipitationRain"))),
            ("skyColor", V3(s.sky_color)),
            ("fogColor", V3(s.fog_color)),
            ("fogStart", F(s.fog_start)),
            ("fogEnd", F(s.fog_end)),
            ("fogDensity", F(0.0)),
            ("fogMode", I(9729)),
            ("fogShape", I(1)),
            ("heavyFog", B(false)),
            ("eyeBrightness", IVec2(s.eye_light.map(|l| l * 16))),
            ("eyeBrightnessSmooth", IVec2([sm("eye_block") as i32, sm("eye_sky") as i32])),
            ("eyeBrightnessM", F(sm("eyeBrightnessM"))),
            ("isEyeInWater", I(s.eye_in)),
            ("isEyeInCave", F(if s.eye_in == 0 { sm("cave") } else { 0.0 })),
            ("nightVision", F(s.night_vision)),
            ("screenBrightness", F(s.brightness)),
            ("bedrockLevel", I(s.min_y)),
            ("heightLimit", I(s.height)),
            ("logicalHeightLimit", I(s.logical_height)),
            ("seaLevel", I(s.sea_level)),
            ("cloudHeight", F(s.cloud_height)),
            ("cloudTime", F(s.cloud_time)),
            ("ambientLight", F(s.ambient_light)),
            ("hasSkylight", B(s.has_skylight)),
            ("hasCeiling", B(s.has_ceiling)),
            ("biome", I(s.biome)),
            ("biome_precipitation", I(s.precipitation)),
            ("temperature", F(s.temperature)),
            ("BiomeTemp", F(s.temperature)),
            ("rainfall", F(s.rainfall)),
        ]);
        let (selected, at) = s.selected.unwrap_or((0, s.camera - DVec3::splat(256.0)));
        put(&[
            ("heldItemId", I(s.held[0].0)),
            ("heldItemId2", I(s.held[1].0)),
            ("heldBlockLightValue", I(s.held[0].1)),
            ("heldBlockLightValue2", I(s.held[1].1)),
            ("heldBlockLightColor", V3([1.0; 3])),
            ("heldBlockLightColor2", V3([1.0; 3])),
            ("currentSelectedBlockId", I(selected)),
            ("currentSelectedBlockPos", vec3((at - s.camera).as_vec3())),
            ("currentPlayerHealth", F(s.health[0])),
            ("maxPlayerHealth", F(s.health[1])),
            ("currentPlayerHunger", F(s.hunger)),
            ("maxPlayerHunger", F(20.0)),
            ("currentPlayerArmor", F(s.armor)),
            ("maxPlayerArmor", F(50.0)),
            ("currentPlayerAir", F(1.0)),
            ("maxPlayerAir", F(300.0)),
            ("is_sneaking", B(s.sneaking)),
            ("is_sprinting", B(s.sprinting)),
            ("is_on_ground", B(s.on_ground)),
            ("is_burning", B(s.burning)),
            ("is_hurt", B(s.hurt)),
            ("is_invisible", B(false)),
            ("isRightHanded", B(true)),
            ("isSpectator", B(s.spectator)),
            ("isElytraFlying", B(s.elytra)),
            ("inSwimmingAnimation", B(s.swimming)),
            ("feetInWater", B(s.feet_in_water)),
            ("firstPersonCamera", B(s.first_person)),
            ("hideGUI", B(s.hide_gui)),
            ("vehicleId", I(0)),
            ("velocity", F(speed)),
            ("starter", F(starter)),
            ("touchmybody", F(sm("touchmybody"))),
            ("sneakSmooth", F(sm("sneakSmooth"))),
            ("burningSmooth", F(sm("burningSmooth"))),
            ("effectStrength", F(1.0 - (-sm("speed") * 0.003906).exp())),
            ("glintAlpha", F(0.75)),
            ("pi", F(PI)),
        ]);
        let values = &self.values;
        self.custom.eval(&|n| values.get(n).copied(), s.dt);
    }

    fn shadow_view(&self, shadow_angle: f32, camera: DVec3) -> Mat4 {
        let sky = if shadow_angle < 0.25 { shadow_angle + 0.75 } else { shadow_angle - 0.25 };
        let mut m = Mat4::from_rotation_x(PI / 2.0) * Mat4::from_rotation_z(sky * -2.0 * PI) * Mat4::from_rotation_x(self.sun_path_rotation.to_radians());
        let step = self.shadow.interval;
        if step != 0.0 {
            m *= Mat4::from_translation(camera.as_vec3().map(|v| v % step - step / 2.0));
        }
        m
    }

    /// 按布局写成一块 uniform 缓冲；没有值的是 0。
    pub fn block(&self, layout: &BlockLayout) -> Vec<u8> {
        write_block(layout, &|n| self.get(n))
    }
}

pub fn write_block(layout: &BlockLayout, get: &dyn Fn(&str) -> Option<Value>) -> Vec<u8> {
    let mut out = vec![0; layout.size as usize];
    for m in &layout.members {
        let Some(v) = get(&m.name) else { continue };
        let words: Vec<[u8; 4]> = match v {
            Value::Bool(b) => vec![(b as i32).to_le_bytes()],
            Value::Int(i) => vec![i.to_le_bytes()],
            Value::Float(f) => vec![f.to_le_bytes()],
            Value::Vec2(v) => v.map(f32::to_le_bytes).to_vec(),
            Value::Vec3(v) => v.map(f32::to_le_bytes).to_vec(),
            Value::Vec4(v) => v.map(f32::to_le_bytes).to_vec(),
            Value::IVec2(v) => v.map(i32::to_le_bytes).to_vec(),
            Value::IVec3(v) => v.map(i32::to_le_bytes).to_vec(),
            Value::IVec4(v) => v.map(i32::to_le_bytes).to_vec(),
            Value::Mat4(m) => m.iter().flatten().map(|f| f.to_le_bytes()).collect(),
        };
        let bytes = words.concat();
        let n = bytes.len().min(m.size as usize);
        out[m.offset as usize..][..n].copy_from_slice(&bytes[..n]);
    }
    out
}

/// 变换块的内容（[`crate::translate::transform_layout`]）。
pub fn transform_block(view: Mat4, projection: Mat4, texture: Mat4, color: [f32; 4]) -> Vec<u8> {
    transform_block_at(view, projection, texture, color, [0.0; 3])
}

/// `offset`：加在顶点位置上的 `ModelOffset`。
pub fn transform_block_at(view: Mat4, projection: Mat4, texture: Mat4, color: [f32; 4], offset: [f32; 3]) -> Vec<u8> {
    let normal = view.inverse().transpose();
    let mut out = Vec::new();
    for m in [view, view.inverse(), projection, projection.inverse(), texture] {
        out.extend(m.to_cols_array().iter().flat_map(|f| f.to_le_bytes()));
    }
    for c in [normal.x_axis, normal.y_axis, normal.z_axis] {
        out.extend(Vec4::new(c.x, c.y, c.z, 0.0).to_array().iter().flat_map(|f| f.to_le_bytes()));
    }
    out.extend(color.iter().chain(&offset).chain(&[0.0]).flat_map(|f| f.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3, e: f32) -> bool {
        (a - b).length() < e
    }

    /// 对照 ShadowMatrices.java 里自带的那组数：日出时的阴影视图矩阵。
    #[test]
    fn shadow_view_matches_iris_dawn() {
        let f = FrameValues::new(&PackDirectives::new(), CustomUniforms::default());
        let m = f.shadow_view(0.03451777, DVec3::new(0.646045982837677, 82.53274536132812, -514.0264282226562));
        // Iris 那组数写于还有 -100 平移的时候，去掉它再比
        let want = [
            0.21545040607452393f32, 5.820481518981069e-8, 0.9765146970748901, 0.0, -0.9765147466795349, 1.2841844920785661e-8, 0.21545039117336273, 0.0, 0.0,
            -0.9999999403953552, 5.960464477539063e-8, 0.0, 0.38002151250839233, 1.0264281034469604, -0.4463119506836, 1.0,
        ];
        for (a, b) in m.to_cols_array().iter().zip(want) {
            assert!((a - b).abs() < 5e-4, "{m:?}");
        }
    }

    #[test]
    fn transform_block_matches_the_layout() {
        let layout = crate::translate::transform_layout();
        assert_eq!(transform_block(Mat4::IDENTITY, Mat4::IDENTITY, Mat4::IDENTITY, [1.0; 4]).len(), layout.size as usize);
        assert_eq!(layout.members.iter().find(|m| m.name == "ColorModulator").unwrap().offset, 368);
        let at = layout.members.iter().find(|m| m.name == "ModelOffset").unwrap().offset as usize;
        let block = transform_block_at(Mat4::IDENTITY, Mat4::IDENTITY, Mat4::IDENTITY, [1.0; 4], [2.0, 3.0, 4.0]);
        assert_eq!(block[at..at + 12], [2f32, 3.0, 4.0].map(f32::to_le_bytes).concat());
    }

    /// shaderpack-clouds / 光影包里的云 / 远处的云不被切掉
    #[test]
    fn the_far_plane_reaches_the_clouds() {
        for (range, want) in [(128, 2048.0), (2, 768.0)] {
            let mut f = FrameValues::new(&PackDirectives::new(), CustomUniforms::default());
            f.step(&Scene { far: 192.0, cloud_range: range, ..Default::default() });
            let depth = |d: f32| {
                let p = f.matrices().projection * Vec4::new(0.0, 0.0, -d, 1.0);
                p.z / p.w
            };
            assert!((depth(want) - 1.0).abs() < 1e-5, "{range}: {}", depth(want));
            assert!(depth(want * 0.9) < 1.0 && depth(want * 1.1) > 1.0, "{range}");
        }
    }

    /// 影子从光那边看过去：光在阴影视图里朝 +z（朝着看的人）。
    #[test]
    fn shadow_view_looks_from_the_light() {
        for angle in [-60.0, 0.0, 50.0, 170.0] {
            let mut d = PackDirectives::new();
            d.sun_path_rotation = 25.0;
            let mut f = FrameValues::new(&d, CustomUniforms::default());
            f.step(&Scene { sun_angle: angle, moon_angle: angle + 180.0, ..Default::default() });
            let light = if turn(angle) < 0.5 { celestial(angle, 25.0) } else { celestial(angle + 180.0, 25.0) };
            let v = f.matrices().shadow_view.transform_vector3(light);
            assert!(close(v, Vec3::new(0.0, 0.0, 100.0), 0.01), "{angle}: {v}");
        }
    }

    /// 场景：太阳的位置。相机歪着看，转回世界方向以后正午的太阳在正上方。
    #[test]
    fn the_noon_sun_is_overhead() {
        let mut f = FrameValues::new(&PackDirectives::new(), CustomUniforms::default());
        let view = Mat4::from_rotation_x(0.6) * Mat4::from_rotation_y(1.1);
        f.step(&Scene { sun_angle: 0.0, moon_angle: 180.0, view, ..Default::default() });
        let Some(Value::Vec3(sun)) = f.get("sunPosition") else { panic!("没有 sunPosition") };
        let world = view.inverse().transform_vector3(sun.into());
        assert!(close(world, Vec3::new(0.0, 100.0, 0.0), 0.01), "{world}");
        assert_eq!(f.get("shadowLightPosition"), f.get("sunPosition"));
    }

    /// 场景：上一帧的矩阵。
    #[test]
    fn previous_values_are_last_frames() {
        let mut f = FrameValues::new(&PackDirectives::new(), CustomUniforms::default());
        f.step(&Scene { camera: DVec3::new(10.25, 70.0, -3.0), view: Mat4::from_rotation_y(0.3), ..Default::default() });
        let first = (f.get("gbufferModelView"), f.get("cameraPosition"));
        f.step(&Scene { camera: DVec3::new(11.0, 71.5, -3.0), view: Mat4::from_rotation_y(0.9), ..Default::default() });
        assert!(first.0.is_some() && first.1.is_some());
        assert_ne!((f.get("gbufferModelView"), f.get("cameraPosition")), first, "前提：相机动了");
        assert_eq!((f.get("gbufferPreviousModelView"), f.get("previousCameraPosition")), first);
    }

    #[test]
    fn camera_shift_keeps_the_difference() {
        let mut f = FrameValues::new(&PackDirectives::new(), CustomUniforms::default());
        let at = |x: f64| Scene { camera: DVec3::new(x, 70.0, 0.0), ..Default::default() };
        f.step(&at(29999.5));
        f.step(&at(30000.5));
        let get = |n: &str| match f.get(n) {
            Some(Value::Vec3(v)) => v[0],
            v => panic!("{v:?}"),
        };
        assert_eq!((get("cameraPosition"), get("previousCameraPosition")), (0.5, -0.5));
        assert_eq!(f.get("cameraPositionInt"), Some(Value::IVec3([30000, 70, 0])));
    }
}
