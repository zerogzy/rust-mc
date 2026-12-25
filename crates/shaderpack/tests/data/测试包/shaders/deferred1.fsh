#version 330 compatibility
// colortex5 不清除：每帧加一点，过一会儿满
const bool colortex5Clear = false;
uniform sampler2D colortex5;
in vec2 uv;
/* RENDERTARGETS: 5 */
layout(location = 0) out vec4 o;
void main() {
    o = vec4(min(texture(colortex5, uv).r + 0.05, 1.0), 0.0, 0.0, 1.0);
}
