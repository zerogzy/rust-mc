// Hi-Z 第 0 级：从深度图缩一半，每个格子取覆盖区域内最远的深度（反向 Z 取最小值），保证保守。

@group(0) @binding(0) var src: texture_depth_2d;
@group(0) @binding(1) var dst: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let ds = textureDimensions(dst);
    if id.x >= ds.x || id.y >= ds.y {
        return;
    }
    let ss = textureDimensions(src);
    let x0 = id.x * ss.x / ds.x;
    let y0 = id.y * ss.y / ds.y;
    let x1 = max(x0 + 1u, ((id.x + 1u) * ss.x + ds.x - 1u) / ds.x);
    let y1 = max(y0 + 1u, ((id.y + 1u) * ss.y + ds.y - 1u) / ds.y);
    var m = 1.0;
    for (var y = y0; y < min(y1, ss.y); y++) {
        for (var x = x0; x < min(x1, ss.x); x++) {
            m = min(m, textureLoad(src, vec2(x, y), 0));
        }
    }
    textureStore(dst, id.xy, vec4(m, 0.0, 0.0, 0.0));
}
