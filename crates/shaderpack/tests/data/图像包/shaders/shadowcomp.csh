#version 430 compatibility
// 挨着萤石的格子写成橙色；另外数一数跑了几帧
layout(local_size_x = 4, local_size_y = 4, local_size_z = 4) in;
const ivec3 workGroups = ivec3(4, 4, 4);
uniform usampler3D voxtex;
layout(rgba8) uniform writeonly image3D lit;
layout(r32ui) uniform uimage1D kept;
layout(r32ui) uniform uimage1D each;
layout(std430, binding = 0) buffer Counts { uint frames; uint list[]; } counts;
void main() {
    ivec3 at = ivec3(gl_GlobalInvocationID);
    uint near = 0u;
    for (int i = 0; i < 3; i++) {
        ivec3 d = ivec3(i == 0, i == 1, i == 2);
        near += texelFetch(voxtex, max(at - d, ivec3(0)), 0).r + texelFetch(voxtex, min(at + d, ivec3(15)), 0).r;
    }
    imageStore(lit, at, near > 0u ? vec4(1.0, 0.4, 0.0, 1.0) : vec4(0.0));
    if (at == ivec3(0)) {
        counts.frames += 1u;
        counts.list[1] = counts.frames;
        imageStore(kept, 0, imageLoad(kept, 0) + 1u);
        imageStore(each, 0, imageLoad(each, 0) + 1u);
    }
}
