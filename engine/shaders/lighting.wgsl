//! name: 光照
//! kind: lighting
//!
//! 把 G-buffer（反照率 + 法线）变成有光照的 HDR 颜色。天空像素先写 0，由后面的天空模块补上。
//! 可用的数据见 _系统声明（只读参考）.wgsl。
//!
//! section: 太阳和月亮
//! param sun_strength: float = 1.0 [0, 8] "太阳光强度"
//! param sun_tint: color = 1 1 1 "太阳光颜色"
//! param moon_strength: float = 0.15 [0, 2] "月光强度"
//! param moon_tint: color = 0.6 0.7 1.0 "月光颜色"
//! param wrap: float = 0.0 [0, 1] "背光面包裹（越大越软）"
//! section: 环境光
//! param sky_ambient: float = 1.0 [0, 4] "天空环境光"
//! param ground_bounce: float = 0.3 [0, 1] "地面反弹光"
//! param min_light: float = 0.002 [0, 0.2] "最暗亮度（夜里不至于全黑）"
//! param min_tint: color = 0.7 0.8 1.0 "最暗亮度的颜色"
//! section: 风格
//! param vanilla_shade: float = 0.0 [0, 1] "原版方向明暗（上1 下0.5 南北0.8 东西0.6）"
//! param albedo_boost: float = 1.0 [0, 2] "反照率倍数"
//! param saturation: float = 1.0 [0, 2] "反照率饱和度"
//! param cloud_shadow: float = 1.0 [0, 1] "云影强度"

fn cloud_shadow_at(world: vec3<f32>) -> f32 {
    let s = shared_data[16];
    if s.z < 0.5 || frame.sun_dir.y <= 0.01 {
        return 1.0;
    }
    // 沿太阳方向投到云层中间高度，再查云影图。
    let t = (s.y - world.y) / frame.sun_dir.y;
    let p = world + frame.sun_dir.xyz * t;
    let uv = (p.xz - frame.cam_pos.xz) / (2.0 * s.x) + 0.5;
    if any(uv < vec2(0.0)) || any(uv > vec2(1.0)) {
        return 1.0;
    }
    let v = textureSampleLevel(cloud_shadow, samp_clamp, uv, 0.0).r;
    return mix(1.0, v, s.w * P.cloud_shadow);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(frame.resolution.xy);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    let p = vec2<i32>(id.xy);
    let depth = textureLoad(g_depth, p, 0);
    if depth <= 0.0 {
        textureStore(hdr_out, p, vec4(0.0));
        return;
    }
    let uv = pixel_uv(id.xy);
    var albedo = textureLoad(g_albedo, p, 0).rgb * P.albedo_boost;
    albedo = max(mix(vec3(luminance(albedo)), albedo, P.saturation), vec3(0.0));
    let n = normalize(textureLoad(g_normal, p, 0).xyz * 2.0 - 1.0);
    let world = frame.cam_pos.xyz + rel_pos(uv, depth);

    let sun_c = shared_data[2].rgb * P.sun_tint * P.sun_strength;
    let ndl = dot(n, frame.sun_dir.xyz);
    let sun_term = max((ndl + P.wrap) / (1.0 + P.wrap), 0.0);
    var light = sun_c * sun_term * cloud_shadow_at(world);

    let moon_c = P.moon_tint * P.moon_strength * max(frame.moon_dir.y, 0.0);
    light += moon_c * max(dot(n, frame.moon_dir.xyz), 0.0);

    // 天空环境光：朝上的面拿天顶的光，侧面拿地平线的光，朝下的面拿地面反弹。
    let up = shared_data[0].rgb;
    let side = shared_data[1].rgb;
    var amb = mix(side, up, max(n.y, 0.0));
    amb = mix(amb, side * P.ground_bounce, max(-n.y, 0.0));
    light += amb * P.sky_ambient;
    light += P.min_tint * P.min_light;

    // 可选：原版那种按朝向变暗。
    var shade = 1.0;
    if n.y > 0.5 {
        shade = 1.0;
    } else if n.y < -0.5 {
        shade = 0.5;
    } else if abs(n.z) > 0.5 {
        shade = 0.8;
    } else {
        shade = 0.6;
    }
    light *= mix(1.0, shade, P.vanilla_shade);

    textureStore(hdr_out, p, vec4(albedo * light, 1.0));
}
