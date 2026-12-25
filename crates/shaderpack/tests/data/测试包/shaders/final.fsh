#version 330 compatibility
uniform sampler2D colortex0;
uniform sampler2D colortex4;
uniform sampler2D colortex5;
uniform sampler2D depthtex0;
uniform sampler2D shadowtex1;
uniform int worldTime;
in vec2 uv;
void main() {
    vec3 c = texture2D(colortex0, uv).rgb;
    // 最下面一条（画面高的十分之一）是六个色块，从左到右
    if (uv.y < 0.1) {
        int i = int(uv.x * 6.0);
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
    }
    gl_FragColor = vec4(c, 1.0);
}
