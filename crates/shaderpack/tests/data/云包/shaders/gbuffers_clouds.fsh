#version 330 compatibility
// 红：法线朝下；绿：面的亮度乘云的颜色；蓝：透明度 0.8 × 0.8。对应 crates/client/src/shader_view.rs 的 check_clouds
uniform sampler2D gtexture;
in vec4 tint;
in vec2 uv;
in float down;
/* RENDERTARGETS: 4 */
layout(location = 0) out vec4 color;
void main() {
    vec4 c = texture(gtexture, uv) * tint;
    color = vec4(down, c.g, c.a, 1.0);
}
