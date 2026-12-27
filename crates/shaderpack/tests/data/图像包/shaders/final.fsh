#version 430 compatibility
// 四条竖着的色块，从左到右；对应 crates/client/src/shader_view.rs 的 check_images
uniform sampler3D littex;
uniform usampler1D kepttex;
uniform usampler1D eachtex;
layout(std430, binding = 0) readonly buffer Counts { uint frames; uint list[]; } counts;
in vec2 uv;
void main() {
    int i = int(uv.x * 4.0);
    vec3 c = vec3(0.0);
    // 0：萤石（人前面 4 格、脚的高度）上面那一格，应当是橙；拿走以后是黑
    if (i == 0) { c = texelFetch(littex, ivec3(8, 8, 12), 0).rgb; }
    // 1：离萤石远的一格，应当是蓝
    if (i == 1) { c = texelFetch(littex, ivec3(8, 8, 4), 0).rgb + vec3(0.0, 0.0, 1.0); }
    // 2：不清的图像和缓冲数到一样多、超过 10 帧，应当是绿
    if (i == 2) { c = counts.frames >= 10u && counts.list[1] == counts.frames && texelFetch(kepttex, 0, 0).r == counts.frames ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0); }
    // 3：每帧清的只数到 1，应当是青
    if (i == 3) { c = texelFetch(eachtex, 0, 0).r == 1u ? vec3(0.0, 1.0, 1.0) : vec3(1.0, 0.0, 0.0); }
    gl_FragColor = vec4(c, 1.0);
}
