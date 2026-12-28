#version 330 compatibility
uniform mat4 gbufferModelViewInverse;
out vec4 tint;
out vec2 uv;
out float down;
void main() {
    gl_Position = ftransform();
    tint = gl_Color;
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    down = -(mat3(gbufferModelViewInverse) * normalize(gl_NormalMatrix * gl_Normal)).y;
}
