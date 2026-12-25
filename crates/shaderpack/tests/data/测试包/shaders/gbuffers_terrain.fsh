#version 330 compatibility
// 草方块绿，水蓝，箱子橄榄，别的灰；图集缩小的级没有内容（留着白底）的涂红
uniform sampler2D gtexture;
flat in int id;
in vec4 color;
in vec2 uv;
/* RENDERTARGETS: 0 */
layout(location = 0) out vec4 o;
void main() {
    vec3 c = vec3(0.5);
    if (id == 10001) { c = vec3(0.0, 0.8, 0.0); }
    if (id == 10002) { c = vec3(0.0, 0.0, 0.8); }
    if (id == 10003) { c = vec3(0.4, 0.4, 0.0); }
    if (textureLod(gtexture, uv, 2.0) == vec4(1.0) && textureLod(gtexture, uv, 0.0) != vec4(1.0)) { c = vec3(1.0, 0.0, 0.0); }
    o = vec4(c, 1.0);
}
