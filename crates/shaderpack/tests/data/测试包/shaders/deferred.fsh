#version 330 compatibility
uniform sampler2D colortex4;
in vec2 uv;
/* RENDERTARGETS: 4 */
layout(location = 0) out vec4 o;
void main() {
    vec4 c = texture(colortex4, uv);
    o = vec4(c.r, c.r * 0.5, 0.0, 1.0);
}
