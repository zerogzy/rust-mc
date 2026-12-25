#version 430 compatibility
// colortex6：composite.csh 写、composite_a.csh 接着算、composite.fsh 再接着算，最后 final 查
layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba8) uniform image2D colorimg6;
void main() {
    imageStore(colorimg6, ivec2(gl_GlobalInvocationID.xy), vec4(0.0, 1.0, 0.0, 1.0));
}
