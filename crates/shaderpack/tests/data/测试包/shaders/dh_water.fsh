#version 330 compatibility
// 远处的水青色；近处的地形挡住的不画
uniform sampler2D depthtex1;
/* RENDERTARGETS: 0 */
layout(location = 0) out vec4 o;
void main() {
    if (texelFetch(depthtex1, ivec2(gl_FragCoord.xy), 0).r < 1.0) { discard; }
    o = vec4(0.0, 0.8, 0.8, 1.0);
}
