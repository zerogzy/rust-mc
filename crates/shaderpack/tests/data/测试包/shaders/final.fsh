#version 330 compatibility
uniform sampler2D colortex0;
uniform sampler2D colortex4;
uniform sampler2D colortex5;
uniform sampler2D colortex6;
uniform sampler2D depthtex0;
uniform sampler2D shadowtex1;
uniform int worldTime;
uniform sampler2D dhDepthTex0;
uniform sampler2D dhDepthTex1;
uniform mat4 dhProjectionInverse;
uniform int dhRenderDistance;
uniform float far;
in vec2 uv;
// 选项（openspec shaderpack-options）：默认值下画面和没有这几行时一样
//#define INVERT_TOP // 把画面上面三成的颜色反过来
#define TINT 0 // 上面三成的色调 [0 1 2]
#define STRENGTH 1.0 // [0.5 1.0 1.5 2.0]
void main() {
    vec3 c = texture2D(colortex0, uv).rgb;
#ifdef INVERT_TOP
    if (uv.y > 0.7) { c = vec3(1.0) - c; }
#endif
#if TINT == 1
    if (uv.y > 0.7) { c = mix(c, vec3(1.0, 0.0, 0.0), 0.25 * STRENGTH); }
#endif
#if TINT == 2
    if (uv.y > 0.7) { c = mix(c, vec3(0.0, 0.0, 1.0), 0.25 * STRENGTH); }
#endif
    // 远景的像素：用深度还原的距离不在视距附近和远景距离之间就涂红，水面以下的深度没有更远涂黄
    bool land = distance(c, vec3(0.8, 0.4, 0.0)) < 0.02;
    bool sea = distance(c, vec3(0.0, 0.8, 0.8)) < 0.02;
    if (land || sea) {
        float z = texture2D(dhDepthTex0, uv).r;
        vec4 p = dhProjectionInverse * vec4(vec3(uv, z) * 2.0 - 1.0, 1.0);
        float d = length(p.xyz / p.w);
        if (d < far * 0.5 || d > float(dhRenderDistance) * 1.2) { c = vec3(1.0, 0.0, 0.0); }
        else if (sea && texture2D(dhDepthTex1, uv).r < z) { c = vec3(1.0, 1.0, 0.0); }
    }
    // 最下面一条（画面高的十分之一）是七个色块，从左到右
    if (uv.y < 0.1) {
        int i = int(uv.x * 7.0);
        // 0：prepare、deferred、composite 依次写，应当是 (1, 0.5, 0.25)
        if (i == 0) { c = texture2D(colortex4, vec2(0.5)).rgb; }
        // 1：不清除的目标累加到 1，应当是红
        if (i == 1) { c = texture2D(colortex5, vec2(0.5)).rgb; }
        // 2：时间，正午 6000 应当是 (0, 0.25, 0)
        if (i == 2) { c = vec3(0.0, float(worldTime) / 24000.0, 0.0); }
        // 3：天空的深度是 1，应当是蓝
        if (i == 3) { c = vec3(0.0, 0.0, texture2D(depthtex0, vec2(0.5, 0.98)).r >= 1.0 ? 1.0 : 0.0); }
        // 4：阴影图里画了东西，应当是黄
        if (i == 4) { c = texture2D(shadowtex1, vec2(0.5)).r < 1.0 ? vec3(1.0, 1.0, 0.0) : vec3(0.0); }
        // 5：恒定的青，说明走到了 final
        if (i == 5) { c = vec3(0.0, 1.0, 1.0); }
        // 6：两个计算着色器、composite 依次写，看右上角（最后一组），应当是 (0.5, 1, 0.25)
        if (i == 6) { c = texture2D(colortex6, vec2(0.999)).rgb; }
    }
    gl_FragColor = vec4(c, 1.0);
}
