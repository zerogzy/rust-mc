#version 330 compatibility
in vec4 mc_Entity;
flat out int id;
out vec4 color;
void main() {
    gl_Position = ftransform();
    id = int(mc_Entity.x);
    color = gl_Color;
}
