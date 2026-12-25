#version 330 compatibility
uniform sampler2D colortex4;
uniform sampler2D colortex6;
in vec2 uv;
/* RENDERTARGETS: 4,6 */
layout(location = 0) out vec4 o;
layout(location = 1) out vec4 computed;
void main() {
    vec4 c = texture(colortex4, uv);
    o = vec4(c.r, c.g, c.g * 0.5, 1.0);
    c = texture(colortex6, uv);
    computed = vec4(c.r, c.g, c.r * 0.5, 1.0);
}
