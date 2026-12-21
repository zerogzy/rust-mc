//! name: 半透明底色还原（系统）
//! kind: generic
//!
//! g_albedo 绑的是半透明物体叠加后的颜色（sRGB 数值，预乘透明度）。除掉透明度、转成线性，给光照模块当反照率。

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let p = vec2<i32>(id.xy);
    let c = textureLoad(g_albedo, p, 0);
    let x = c.rgb / max(c.a, 1e-4);
    let lin = select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
    textureStore(hdr_out, p, vec4(lin, c.a));
}
