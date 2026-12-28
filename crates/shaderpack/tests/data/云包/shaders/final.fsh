#version 330 compatibility
uniform sampler2D colortex4;
in vec2 uv;
void main() {
    gl_FragColor = vec4(texture(colortex4, uv).rgb, 1.0);
}
