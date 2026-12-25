// 远景的面（shaderpack-distant 的 design.md D2）。照 gfx/shaders/terrain.wgsl 的 vs_main 里合并过的面写，接在 pull.glsl 后面。
layout(set = 2, binding = 8) uniform texture2DArray rmc_tex0;
layout(set = 2, binding = 18) uniform texture2DArray rmc_tex1;
layout(set = 2, binding = 23) uniform texture2DArray rmc_tex2;
layout(set = 2, binding = 24) uniform texture2DArray rmc_tex3;

// 一层贴图的平均色：最小的一级 mip。颜色是线性的
vec4 rmc_average(uint layer) {
    ivec3 at = ivec3(0, 0, int(layer & 2047u));
    if (layer >= 6144u) { return texelFetch(sampler2DArray(rmc_tex3, rmc_samp), at, 4); }
    if (layer >= 4096u) { return texelFetch(sampler2DArray(rmc_tex2, rmc_samp), at, 4); }
    if (layer >= 2048u) { return texelFetch(sampler2DArray(rmc_tex1, rmc_samp), at, 4); }
    return texelFetch(sampler2DArray(rmc_tex0, rmc_samp), at, 4);
}

// part：0 都画，1 不画水，2 只画水
void rmc_fetch_distant(int part) {
    uint corner = uint(gl_VertexIndex) & 3u;
    uvec2 f = rmc_faces[uint(gl_VertexIndex) >> 2u];
    uint m = uint(gl_InstanceIndex) * 16u;
    ivec3 origin = ivec3(int(rmc_metas[m]), int(rmc_metas[m + 1u]), int(rmc_metas[m + 2u]));
    uint sc = rmc_metas[m + 13u];
    uint id = rmc_table[16u + f.y];
    int material = int((id >> 20u) & 15u);
    bool water = material == 12;
    // 流体、四边形的面不在远景的网格里
    rmc_skip = (f.x & 0x80800000u) != 0u || (part == 1 && water) || (part == 2 && !water);

    int w = int((f.x >> 12u) & 15u) + 1;
    int h = int((f.x >> 16u) & 15u) + 1;
    uint dir = (f.x >> 20u) & 7u;
    ivec3 n = max(rmc_dir(dir), ivec3(0));
    ivec3 u = ivec3(0, 1, 0);
    ivec3 v = ivec3(0, 0, 1);
    if (dir == 1u) { u = ivec3(0, 0, 1); v = ivec3(0, 1, 0); }
    if (dir == 2u) { u = ivec3(0, 0, 1); v = ivec3(1, 0, 0); }
    if (dir == 3u) { u = ivec3(1, 0, 0); v = ivec3(0, 0, 1); }
    if (dir == 4u) { u = ivec3(1, 0, 0); v = ivec3(0, 1, 0); }
    if (dir == 5u) { u = ivec3(0, 1, 0); v = ivec3(1, 0, 0); }
    bool far_u = corner == 1u || corner == 2u;
    bool far_v = corner >= 2u;
    ivec3 cell = ivec3(int(f.x & 15u), int((f.x >> 4u) & 15u), int((f.x >> 8u) & 15u)) + n + u * (far_u ? w : 0) + v * (far_v ? h : 0);
    int hs = 1 << int(sc & 255u);
    int vs = 1 << int((sc >> 8u) & 255u);
    ivec3 p = cell * ivec3(hs, vs, hs);
    vec3 rel = vec3(origin - rmc_frame.cam_block.xyz + p) - rmc_frame.cam_frac.xyz;
    // 每条边往外伸一丁点，盖住合并过的大面之间比像素还细的缝
    float grow = length(rel) * 0.00005;
    rel += (vec3(u) * (far_u ? 1.0 : -1.0) + vec3(v) * (far_v ? 1.0 : -1.0)) * grow;

    uint flags = rmc_materials[f.y].flags;
    vec3 tint = rmc_climate_tint((flags >> 16u) & 3u, origin.xz + p.xz, rmc_srgb(rmc_materials[f.y].tint.rgb));
    vec4 color = vec4(tint, 1.0);
    uint base = rmc_materials[f.y].base;
    if (base != 0xffffffffu) {
        vec4 c = rmc_average(base);
        color = vec4(rmc_srgb(c.rgb), water ? c.a : 1.0);
        if ((flags & 1u) != 0u) { color.rgb *= tint; }
        uint over = rmc_materials[f.y].overlay;
        if (over != 0xffffffffu) {
            vec4 o = rmc_average(over);
            vec3 top = rmc_srgb(o.rgb);
            if ((flags & 2u) != 0u) { top *= tint; }
            color.rgb = mix(color.rgb, top, o.a);
        }
    }

    in_iris_Position = rel;
    in_iris_Color = color;
    in_iris_UV0 = vec2(0.0);
    in_iris_UV1 = ivec2(0, 10);
    in_iris_UV2 = ivec2(int((flags >> 12u) & 15u) * 16, 240);
    in_iris_Normal = vec3(rmc_dir(dir));
    in_mc_Entity = ivec2(-1, 0);
    in_mc_midTexCoord = vec2(0.0);
    in_at_tangent = vec4(1.0, 0.0, 0.0, 1.0);
    in_at_midBlock = vec4(0.0);
    in_dhMaterialId = material;
    rmc_ring_out = vec4(rel, float(sc >> 16u));
}
