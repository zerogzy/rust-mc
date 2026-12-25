#version 430 compatibility
layout(local_size_x = 16, local_size_y = 4) in;
const vec2 workGroupsRender = vec2(1.0, 1.0);
layout(rgba8) uniform image2D colorimg6;
void main() {
    ivec2 at = ivec2(gl_GlobalInvocationID.xy);
    vec4 c = imageLoad(colorimg6, at);
    imageStore(colorimg6, at, vec4(c.g * 0.5, c.g, 0.0, 1.0));
}
