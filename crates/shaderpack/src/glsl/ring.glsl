// 远景的一个像素归不归这一级画。照 gfx/shaders/cover.inc 的 mine 写，那边改了这里要跟着改。
// 改动：最细的那级往里不裁，近处的地形后画、会盖住它（design.md D3）。
layout(std430, set = 2, binding = 17) readonly buffer rmc_cover_block { uint rmc_cover[]; };

float rmc_radius(uint level) { return rmc_frame.radii[level / 4u][level % 4u]; }
bool rmc_shown(uint k, ivec2 b) {
    int shift = 3 + int(max(k, 1u));
    uvec2 t = uvec2(ivec2(b.x >> shift, b.y >> shift) & ivec2(255));
    return ((rmc_cover[k * 2048u + t.y * 8u + (t.x >> 5u)] >> (t.x & 31u)) & 1u) != 0u;
}
bool rmc_bare(uint first, uint end, ivec2 b) {
    for (uint k = first; k < end; k++) {
        if (rmc_shown(k, b)) { return false; }
    }
    return true;
}
bool rmc_mine(vec4 ring) {
    uint level = uint(ring.w + 0.5);
    float d = length(ring.xz);
    uint top = rmc_frame.params.w;
    uint t = 0u;
    while (t < top && d >= rmc_radius(t)) { t++; }
    if (level == t || (level == 1u && t == 0u)) { return true; }
    if (level == t + 1u && d >= rmc_radius(t) - 4.0 * float(1u << level)) { return true; }
    if ((rmc_frame.params.z & 2u) == 0u) { return false; }
    ivec2 b = rmc_frame.cam_block.xz + ivec2(floor(rmc_frame.cam_frac.xz + ring.xz));
    if (level < t) { return rmc_bare(level + 1u, top + 1u, b); }
    int w = int(1u << level);
    return rmc_bare(t, level, b) || rmc_bare(t, level, b + ivec2(w, w)) || rmc_bare(t, level, b + ivec2(-w, w))
        || rmc_bare(t, level, b + ivec2(w, -w)) || rmc_bare(t, level, b - ivec2(w, w));
}
