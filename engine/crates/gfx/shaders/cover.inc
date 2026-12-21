
// 每个像素归哪一级画；terrain.wgsl 和 shadow.wgsl 共用（build.rs 把它接在后面）。
// 用到的外面的东西：cover、radius()、top_level()、gaps()。表的格式见 world/src/lod.rs 的 mark。

// 第 k 级盖着世界坐标 b 的那一块到显卡上了吗。
fn shown(k: u32, b: vec2<i32>) -> bool {
    let t = vec2<u32>((b >> vec2(3u + max(k, 1u))) & vec2(255));
    return ((cover[k * 2048u + t.y * 8u + (t.x >> 5u)] >> (t.x & 31u)) & 1u) != 0u;
}

// from 到 to（不含）级在 b 处一块都没有。
fn bare(from_: u32, to: u32, b: vec2<i32>) -> bool {
    for (var k = from_; k < to; k++) {
        if shown(k, b) {
            return false;
        }
    }
    return true;
}

// 第 level 级的一点归不归它画：d = 离相机的水平距离，b = 世界坐标。
// 平时只看距离，粗的那级往里多画 4 个格子；该画的那级还没到的地方，先用更粗的、再用更细的顶上。
fn mine(level: u32, d: f32, b: vec2<i32>) -> bool {
    let top = top_level();
    var t = 0u;
    while t < top && d >= radius(t) {
        t++;
    }
    if level == t || level == t + 1u && d >= radius(t) - 4.0 * f32(1u << level) {
        return true;
    }
    if !gaps() {
        return false;
    }
    if level < t {
        return bare(level + 1u, top + 1u, b);
    }
    // 往旁边也多画一点，盖住和细的那级之间的缝
    let w = i32(1u << level);
    return bare(t, level, b) || bare(t, level, b + vec2(w, w)) || bare(t, level, b + vec2(-w, w)) || bare(t, level, b + vec2(w, -w)) || bare(t, level, b - vec2(w, w));
}
