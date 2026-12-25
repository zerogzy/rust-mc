#version 330 compatibility
// colortex4：每个阶段接着上一个阶段写的往下算，最后 final 查链条有没有断
/* RENDERTARGETS: 4 */
layout(location = 0) out vec4 o;
void main() {
    o = vec4(1.0, 0.0, 0.0, 1.0);
}
