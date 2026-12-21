//! name: 半透明盖到画面上（系统）
//! kind: generic
//!
//! g_albedo = 还原出来的底色（a = 覆盖率），g_normal = 算完光的半透明物体。在 sRGB 数值上混合（原版的方式）。

fn enc(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, 12.92 * x, x <= vec3(0.0031308));
}

fn dec(x: vec3<f32>) -> vec3<f32> {
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let p = vec2<i32>(id.xy);
    let src = textureLoad(hdr_in, p, 0);
    let a = textureLoad(g_albedo, p, 0).a;
    if a <= 0.0 {
        textureStore(hdr_out, p, src);
        return;
    }
    let lit = textureLoad(g_normal, p, 0).rgb;
    textureStore(hdr_out, p, vec4(dec(mix(enc(src.rgb), enc(lit), a)), src.a));
}
