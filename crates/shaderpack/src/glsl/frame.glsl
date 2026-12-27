// 地形的帧参数，和 gfx/shaders/terrain.wgsl 的 Frame 一样。
layout(std140, set = 2, binding = 0) uniform rmc_frame_block {
    mat4 view_proj;
    mat4 cull_view_proj;
    vec4 planes[6];
    ivec4 cam_block; // w = 世界最低的方块高度
    vec4 cam_frac;
    ivec4 cull_block;
    vec4 cull_frac;
    vec4 hiz_size;
    uvec4 params;
    vec4 sky;
    vec4 radii[2];
    ivec4 cracks[8];
    ivec4 climate;
    vec4 wind;
} rmc_frame;
