#version 430 compatibility
// 萤石所在的格子写进以相机为中心的 16×16×16 体素图
writeonly uniform uimage3D vox;
uniform mat4 shadowModelViewInverse;
uniform vec3 cameraPosition;
in vec4 mc_Entity;
in vec4 at_midBlock;
void main() {
    vec3 p = (shadowModelViewInverse * gl_ModelViewMatrix * gl_Vertex).xyz;
    ivec3 cell = ivec3(floor(p + at_midBlock.xyz / 64.0 + fract(cameraPosition))) + 8;
    if (int(mc_Entity.x + 0.5) == 10 && all(greaterThanEqual(cell, ivec3(0))) && all(lessThan(cell, imageSize(vox)))) {
        imageStore(vox, cell, uvec4(1u));
    }
    gl_Position = ftransform();
}
