#version 330 compatibility
in vec4 mc_Entity;
flat out int id;
out vec4 color;
out vec2 uv;
void main() {
    gl_Position = ftransform();
    id = int(mc_Entity.x);
    color = gl_Color;
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
}
