#version 330 compatibility
// 草方块绿，水蓝，别的灰
flat in int id;
in vec4 color;
/* RENDERTARGETS: 0 */
layout(location = 0) out vec4 o;
void main() {
    vec3 c = vec3(0.5);
    if (id == 10001) { c = vec3(0.0, 0.8, 0.0); }
    if (id == 10002) { c = vec3(0.0, 0.0, 0.8); }
    o = vec4(c, 1.0);
}
