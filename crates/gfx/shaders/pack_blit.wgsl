// 光影包画完的一张（sRGB 数值，第 0 行在最下面）→ 引擎贴屏用的线性颜色，上下翻过来。

@group(0) @binding(0) var src: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(uv * 2.0 - 1.0, 0.0, 1.0);
}

@group(0) @binding(1) var dst_size: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let out = vec2<f32>(textureDimensions(dst_size));
    let size = vec2<f32>(textureDimensions(src));
    let at = vec2(pos.x, out.y - pos.y) / out * size;
    let x = clamp(textureLoad(src, clamp(vec2<i32>(at), vec2(0), vec2<i32>(size) - 1), 0).rgb, vec3(0.0), vec3(1.0));
    return vec4(select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045)), 1.0);
}

// 调试用（RMC_PACK_VIEW）：看一张中间图。NaN、无穷大是洋红，负数是绿，其余压成 (x/(1+x))^(1/4)，很暗很亮的都看得见。
@fragment
fn fs_peek(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let out = vec2<f32>(textureDimensions(dst_size));
    let size = vec2<f32>(textureDimensions(src));
    let at = vec2(pos.x, out.y - pos.y) / out * size;
    let x = textureLoad(src, clamp(vec2<i32>(at), vec2(0), vec2<i32>(size) - 1), 0).rgb;
    let bits = bitcast<vec3<u32>>(x) & vec3(0x7f800000u);
    if any(bits == vec3(0x7f800000u)) {
        return vec4(1.0, 0.0, 1.0, 1.0);
    }
    if any(x < vec3(0.0)) {
        return vec4(0.0, 1.0, 0.0, 1.0);
    }
    let y = pow(x / (1.0 + x), vec3(0.25));
    return vec4(select(pow((y + 0.055) / 1.055, vec3(2.4)), y / 12.92, y <= vec3(0.04045)), 1.0);
}
