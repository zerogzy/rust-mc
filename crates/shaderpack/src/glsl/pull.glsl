// 地形的顶点着色器自己取数（design.md D1）。照着 gfx/shaders/terrain.wgsl 的 vs_main、surface 和 smooth_light 写，那边改了格式这里要跟着改。
// set 2 就是地形的描述符集；set 3 是光影包另加的表：图集怎么排、材质和四边形的编号。
// rmc_fetch 把结果写进 in_ 开头的全局量，和 layout(location) in 的那一套同名。
struct RmcMaterial { uint base; uint overlay; uint flags; uint pad; vec4 tint; };
struct RmcQuad { float pos[12]; float uv[8]; uint layer; uint flags; uint tint; uint pad; };
struct RmcBody { vec4 r0; vec4 r1; vec4 r2; ivec4 dry_lo; uvec4 dry_dim; vec4 dry_s; };
layout(std140, set = 2, binding = 0) uniform rmc_frame_block {
    mat4 view_proj;
    mat4 cull_view_proj;
    vec4 planes[6];
    ivec4 cam_block; // w = 世界最低的方块高度
    vec4 cam_frac;
    ivec4 cull_block;
    vec4 cull_frac;
    vec4 hiz_size;
    uvec4 params;
    vec4 sky;
    vec4 radii[2];
    ivec4 crack;
    ivec4 climate;
    vec4 wind;
} rmc_frame;
layout(std430, set = 2, binding = 1) readonly buffer rmc_faces_block { uvec2 rmc_faces[]; };
layout(std430, set = 2, binding = 2) readonly buffer rmc_metas_block { uint rmc_metas[]; };
layout(std430, set = 2, binding = 7) readonly buffer rmc_materials_block { RmcMaterial rmc_materials[]; };
layout(set = 2, binding = 9) uniform sampler rmc_samp;
layout(set = 2, binding = 10) uniform utexture3D rmc_light_vol;
layout(std430, set = 2, binding = 11) readonly buffer rmc_owner_block { ivec4 rmc_owner[]; };
layout(std430, set = 2, binding = 12) readonly buffer rmc_quads_block { RmcQuad rmc_quads[]; };
layout(std430, set = 2, binding = 15) readonly buffer rmc_climate_block { uint rmc_climate[]; };
layout(std430, set = 2, binding = 19) readonly buffer rmc_bodies_block { RmcBody rmc_bodies[]; };
layout(std430, set = 2, binding = 20) readonly buffer rmc_pages_block { uint rmc_pages[]; };
// [0] 图集一行几格 [1] 宽 [2] 高（像素） [3] 64×64 的大图从第几行开始 [4] 四边形的编号从第几个字开始
// [5] 流动贴图从第几行开始 [6] 白格是第几层 [7] 水的编号 [8] 岩浆的编号；从 16 起先是材质的编号，再是四边形的。
// 编号：低 16 位有符号的编号，再 8 位渲染类型，再 8 位自发光
layout(std430, set = 3, binding = 0) readonly buffer rmc_table_block { uint rmc_table[]; };

uint rmc_body = 0u;
uint rmc_page = 0u;
ivec3 rmc_origin = ivec3(0);
// 这个顶点不画：整个四边形缩成一点
bool rmc_skip = false;

vec3 rmc_srgb(vec3 c) {
    vec3 x = clamp(c, vec3(0.0), vec3(1.0));
    vec3 a = 1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055;
    vec3 b = 12.92 * x;
    return vec3(x.x <= 0.0031308 ? b.x : a.x, x.y <= 0.0031308 ? b.y : a.y, x.z <= 0.0031308 ? b.z : a.z);
}
vec3 rmc_rgb(uint c) {
    return vec3(float(c & 255u), float((c >> 8u) & 255u), float((c >> 16u) & 255u)) / 255.0;
}
ivec3 rmc_dir(uint d) {
    if (d == 0u) { return ivec3(1, 0, 0); }
    if (d == 1u) { return ivec3(-1, 0, 0); }
    if (d == 2u) { return ivec3(0, 1, 0); }
    if (d == 3u) { return ivec3(0, -1, 0); }
    if (d == 4u) { return ivec3(0, 0, 1); }
    return ivec3(0, 0, -1);
}
// 草、树叶、水在当地的颜色（sRGB）；没有图就用 plain
vec3 rmc_climate_tint(uint kind, ivec2 b, vec3 plain) {
    if (kind == 0u || rmc_frame.climate.z == 0) { return plain; }
    vec2 p = clamp(vec2(b - rmc_frame.climate.xy) / float(rmc_frame.climate.z) - 0.5, vec2(0.0), vec2(510.99));
    uvec2 i = uvec2(p);
    vec2 f = p - floor(p);
    uint k = (i.y * 512u + i.x) * 3u + kind - 1u;
    vec3 a = mix(rmc_rgb(rmc_climate[k]), rmc_rgb(rmc_climate[k + 3u]), f.x);
    vec3 c = mix(rmc_rgb(rmc_climate[k + 1536u]), rmc_rgb(rmc_climate[k + 1539u]), f.x);
    return mix(a, c, f.y);
}

uint rmc_light_raw(ivec3 b) {
    if (rmc_body != 0u) {
        if (rmc_page == 0u) { return 240u; }
        ivec3 l = b - (rmc_origin - ivec3(2));
        if (l.x < 0 || l.y < 0 || l.z < 0 || l.x >= 20 || l.y >= 20 || l.z >= 20) { return 240u; }
        uint k = uint((l.y * 20 + l.z) * 20 + l.x);
        return (rmc_pages[(rmc_page - 1u) * 4000u + (k >> 1u)] >> ((k & 1u) * 16u)) & 0xffffu;
    }
    if (b.y < rmc_frame.cam_block.w) { return 768u; }
    ivec2 c = ivec2(b.x >> 4, b.z >> 4);
    ivec4 o = rmc_owner[(c.y & 15) * 16 + (c.x & 15)];
    if (o.x != c.x || o.y != c.y || b.y < o.z || b.y >= o.z + 256) { return 240u; }
    return texelFetch(usampler3D(rmc_light_vol, rmc_samp), ivec3(b.x & 255, b.y & 255, b.z & 255), 0).r;
}
uint rmc_coords(uint raw) { return ((raw & 15u) << 4u) | (((raw >> 4u) & 15u) << 20u); }
bool rmc_dense(uint raw) { return (raw & 512u) != 0u; }
float rmc_shade(uint raw) { return (raw & 256u) != 0u ? 0.2 : 1.0; }
// LightCoordsUtil.smoothBlend
uint rmc_fill(uint n, uint c) {
    if (n == 0u) { return c; }
    if (((n >> 20u) & 0xffffu) == 0u) { return n | (c & 0xff0000u); }
    return n;
}
uint rmc_blend(uint n1, uint n2, uint n3, uint c) {
    uint a = n1;
    uint b = n2;
    uint d = n3;
    if (((c >> 20u) & 0xffffu) > 2u || ((c >> 4u) & 0xfffu) > 2u) {
        a = rmc_fill(a, c);
        b = rmc_fill(b, c);
        d = rmc_fill(d, c);
    }
    return ((a + b + d + c) >> 2u) & 0xff00ffu;
}
// AdjacencyInfo 的侧向：k = 0、1 相对，2、3 相对
ivec3 rmc_side(uint dir, uint k) {
    const uint east = 0u;
    const uint west = 1u;
    const uint up = 2u;
    const uint down = 3u;
    const uint south = 4u;
    const uint north = 5u;
    uint a = up;
    uint c = north;
    if (dir == 0u) { a = down; c = north; }
    if (dir == 1u) { a = up; c = north; }
    if (dir == 2u) { a = east; c = north; }
    if (dir == 3u) { a = west; c = north; }
    if (dir == 4u) { a = west; c = down; }
    if (dir == 5u) { a = up; c = east; }
    uint d = k < 2u ? a : c;
    // 编号差最低位的两个方向相对
    return rmc_dir((k & 1u) == 0u ? d : d ^ 1u);
}
// 面上一个点的 (方块光, 天空光, 遮蔽)，光是 0～1；fp 是点在格子里的位置
vec3 rmc_smooth_light(ivec3 block, uint dir, bool cubic, vec3 fp) {
    ivec3 d = rmc_dir(dir);
    ivec3 base = cubic ? block + d : block;
    ivec3 c0 = rmc_side(dir, 0u);
    ivec3 c2 = rmc_side(dir, 2u);
    float wa = dot(vec3(c0), fp) + max(0.0, -float(c0.x + c0.y + c0.z));
    float wb = dot(vec3(c2), fp) + max(0.0, -float(c2.x + c2.y + c2.z));
    uint r0 = rmc_light_raw(base + c0);
    uint r1 = rmc_light_raw(base - c0);
    uint r2 = rmc_light_raw(base + c2);
    uint r3 = rmc_light_raw(base - c2);
    bool b0 = rmc_dense(rmc_light_raw(base + c0 + d));
    bool b1 = rmc_dense(rmc_light_raw(base - c0 + d));
    bool b2 = rmc_dense(rmc_light_raw(base + c2 + d));
    bool b3 = rmc_dense(rmc_light_raw(base - c2 + d));
    uint rc = rmc_light_raw(base);
    uint rm = rc;
    if (!cubic) {
        uint ro = rmc_light_raw(block + d);
        if ((ro & 768u) != 768u) { rm = ro; }
    }
    uint center = rmc_coords(rm);
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 4; i++) {
        bool near_a = i < 2;
        bool near_c = (i & 1) == 0;
        uint ra = near_a ? r0 : r1;
        uint rb = near_c ? r2 : r3;
        uint rd = r0;
        if (!((near_a ? b0 : b1) && (near_c ? b2 : b3))) {
            rd = rmc_light_raw(base + (near_a ? c0 : -c0) + (near_c ? c2 : -c2));
        }
        uint m = rmc_blend(rmc_coords(rb), rmc_coords(ra), rmc_coords(rd), center);
        vec3 l = vec3(float(m & 0xffu) / 240.0, float((m >> 16u) & 0xffu) / 240.0, (rmc_shade(ra) + rmc_shade(rb) + rmc_shade(rd) + rmc_shade(rc)) * 0.25);
        sum += l * (near_a ? wa : 1.0 - wa) * (near_c ? wb : 1.0 - wb);
    }
    return sum;
}

// 图集里的位置，单位像素：layer 是贴图层，q 是一格里的 0～1
vec2 rmc_tile(uint layer, vec2 q) {
    uint cols = rmc_table[0];
    if ((layer & 0x80000000u) != 0u) {
        uint k = layer & 0x7fffffffu;
        uint n = cols / 4u;
        return (vec2(float((k % n) * 4u), float(rmc_table[3] + (k / n) * 4u)) + q * 4.0) * 16.0;
    }
    return (vec2(float(layer % cols), float(layer / cols)) + q) * 16.0;
}
// 流动贴图：四块拼成 32×32，q 是 0～2
vec2 rmc_flow(uint k, vec2 q) {
    uint n = rmc_table[0] / 2u;
    return (vec2(float((k % n) * 2u), float(rmc_table[5] + (k / n) * 2u)) + q) * 16.0;
}
uint rmc_hash(ivec3 p) {
    uint h = (uint(p.x) * 3129871u) ^ (uint(p.z) * 116129781u) ^ uint(p.y);
    h ^= h >> 15u;
    h *= 0x2c1b3c6du;
    h ^= h >> 12u;
    h *= 0x297a2d39u;
    h ^= h >> 15u;
    return h;
}

// 取一个角要的东西，四个角共用
uvec2 rmc_f;
uint rmc_kind; // 0 整格 1 四边形 2 流体
uint rmc_quad_flags;
uint rmc_layer;
uint rmc_flowing; // 流动贴图是第几块 + 1
uint rmc_turn;
bool rmc_mirror;

struct RmcCorner { vec3 at; vec2 uv; };

RmcCorner rmc_fluid(uint ci) {
    uint w0 = rmc_f.x;
    uint w1 = rmc_f.y;
    uint c = (w0 & 0x2000u) != 0u ? 3u - ci : ci;
    vec4 h = vec4(float(w1 & 63u), float((w1 >> 6u) & 63u), float((w1 >> 12u) & 63u), float((w1 >> 18u) & 63u)) / 63.0 - 0.001;
    uint dir = (w0 >> 20u) & 7u;
    float low = (w0 & 0x8000u) != 0u ? 0.001 : 0.0;
    bool far_x = c >= 2u;
    bool mid = c == 1u || c == 2u;
    RmcCorner o;
    if ((w0 & 0x1000000u) != 0u) {
        o.at = vec3(far_x ? float((w1 & 15u) + 1u) : 0.0, 8.0 / 9.0 - 0.001, mid ? float(((w1 >> 4u) & 15u) + 1u) : 0.0);
        o.uv = o.at.xz;
        return o;
    }
    if (dir == 2u) {
        float x = far_x ? 1.0 : 0.0;
        float z = mid ? 1.0 : 0.0;
        float y = c == 0u ? h.x : c == 1u ? h.y : c == 2u ? h.z : h.w;
        o.at = vec3(x, y, z);
        uint flow = w1 >> 24u;
        o.uv = vec2(x, z);
        if (flow != 0u) {
            float a = float(flow - 1u) / 254.0 * 6.2831853 - 1.5707963;
            float s = sin(a) * 0.25;
            float k = cos(a) * 0.25;
            vec2 q = vec2(-k - s, -k + s);
            if (c == 1u) { q = vec2(-k + s, k + s); }
            if (c == 2u) { q = vec2(k + s, k - s); }
            if (c == 3u) { q = vec2(k - s, -k - s); }
            o.uv = (q + 0.5) * 2.0;
        }
        return o;
    }
    if (dir == 3u) {
        o.at = vec3(mid ? 1.0 : 0.0, low, far_x ? 1.0 : 0.0);
        o.uv = o.at.xz;
        return o;
    }
    float hh = 0.0;
    vec3 at = vec3(0.0);
    if (dir == 5u) { hh = mid ? h.w : h.x; at = vec3(mid ? 1.0 : 0.0, 0.0, 0.001); }
    else if (dir == 4u) { hh = mid ? h.y : h.z; at = vec3(mid ? 0.0 : 1.0, 0.0, 0.999); }
    else if (dir == 1u) { hh = mid ? h.x : h.y; at = vec3(0.001, 0.0, mid ? 0.0 : 1.0); }
    else { hh = mid ? h.z : h.w; at = vec3(0.999, 0.0, mid ? 1.0 : 0.0); }
    bool top = c < 2u;
    at.y = top ? hh : low;
    o.at = at;
    o.uv = vec2(mid ? 1.0 : 0.0, top ? 1.0 - hh : 1.0);
    if ((w0 & 0x4000u) != 0u) { o.uv *= 0.5; }
    return o;
}

// 一个角：格子里的位置，图集里的像素
RmcCorner rmc_corner(uint c) {
    RmcCorner o;
    if (rmc_kind == 2u) {
        o = rmc_fluid(c);
        o.uv = rmc_flowing != 0u ? rmc_flow(rmc_flowing - 1u, o.uv) : rmc_tile(rmc_layer, o.uv);
        return o;
    }
    if (rmc_kind == 1u) {
        uint q = rmc_f.y;
        uint k = c * 3u;
        o.at = vec3(rmc_quads[q].pos[k], rmc_quads[q].pos[k + 1u], rmc_quads[q].pos[k + 2u]);
        o.uv = rmc_tile(rmc_layer, vec2(rmc_quads[q].uv[c * 2u], rmc_quads[q].uv[c * 2u + 1u]));
        return o;
    }
    uint dir = (rmc_f.x >> 20u) & 7u;
    float a = (c == 1u || c == 2u) ? 1.0 : 0.0;
    float b = c >= 2u ? 1.0 : 0.0;
    vec3 at = vec3(b, a, 0.0);
    vec2 q = vec2(0.0);
    if (dir == 0u) { at = vec3(1.0, a, b); q = vec2(1.0 - b, 1.0 - a); }
    else if (dir == 1u) { at = vec3(0.0, b, a); q = vec2(a, 1.0 - b); }
    else if (dir == 2u) { at = vec3(b, 1.0, a); q = vec2(b, a); }
    else if (dir == 3u) { at = vec3(a, 0.0, b); q = vec2(a, 1.0 - b); }
    else if (dir == 4u) { at = vec3(a, b, 1.0); q = vec2(a, 1.0 - b); }
    else { q = vec2(1.0 - b, 1.0 - a); }
    if (rmc_turn == 1u) { q = vec2(1.0 - q.y, q.x); }
    else if (rmc_turn == 2u) { q = 1.0 - q; }
    else if (rmc_turn == 3u) { q = vec2(q.y, 1.0 - q.x); }
    if (rmc_mirror) { q.x = 1.0 - q.x; }
    o.at = at;
    o.uv = rmc_tile(rmc_layer, q);
    return o;
}

void rmc_fetch() {
    uint corner = uint(gl_VertexIndex) & 3u;
    rmc_f = rmc_faces[uint(gl_VertexIndex) >> 2u];
    uint w0 = rmc_f.x;
    uint m = uint(gl_InstanceIndex) * 16u;
    rmc_origin = ivec3(int(rmc_metas[m]), int(rmc_metas[m + 1u]), int(rmc_metas[m + 2u]));
    rmc_body = rmc_metas[m + 14u];
    rmc_page = rmc_metas[m + 15u];
    uint level = rmc_body == 0u ? rmc_metas[m + 13u] >> 16u : 0u;
    ivec3 lp = ivec3(int(w0 & 15u), int((w0 >> 4u) & 15u), int((w0 >> 8u) & 15u));
    ivec3 block = rmc_origin + lp;
    uint dir = (w0 >> 20u) & 7u;
    vec3 tint = vec3(1.0);
    vec3 shift = vec3(0.0);
    uint light_dir = dir;
    bool cubic = true;
    bool flat_light = false;
    uint emit = 0u;
    uint id = 0xffffu;
    rmc_skip = level != 0u;
    vec3 normal = vec3(rmc_dir(dir < 6u ? dir : 2u));
    if ((w0 & 0x80000000u) != 0u) {
        rmc_kind = 2u;
        bool lava = (w0 & 0x1000u) != 0u;
        uint own = ((w0 >> 16u) & 15u) | ((w0 >> 21u) & 0xf0u);
        bool flowing = dir != 3u && (dir != 2u || (rmc_f.y >> 24u) != 0u) && (w0 & 0x1000000u) == 0u;
        rmc_layer = lava ? 16u : 10u;
        id = rmc_table[lava ? 8u : 7u];
        rmc_flowing = flowing ? (lava ? 2u : 1u) : 0u;
        if (own != 0u) {
            rmc_layer = rmc_materials[own - 1u].base;
            id = 0xffffu;
            tint = rmc_srgb(rmc_materials[own - 1u].tint.rgb);
            uint first = rmc_materials[own - 1u].flags;
            rmc_flowing = flowing ? own + 2u : 0u;
            if (flowing && (first & 0x40000000u) != 0u) {
                rmc_flowing = 0u;
                rmc_layer = first & 0x3fffffffu;
            }
        } else if (!lava) {
            tint = rmc_climate_tint(3u, block.xz, vec3(63.0, 118.0, 228.0) / 255.0);
        }
        if ((w0 & 0x4000u) != 0u) {
            rmc_flowing = 0u;
            rmc_layer = own != 0u ? rmc_materials[own - 1u].overlay : 15u;
        }
    } else if ((w0 & 0x800000u) != 0u) {
        rmc_kind = 1u;
        uint q = rmc_f.y;
        uint fl = rmc_quads[q].flags;
        rmc_layer = rmc_quads[q].layer;
        tint = rmc_climate_tint((fl >> 20u) & 3u, block.xz, rmc_rgb(rmc_quads[q].tint));
        id = rmc_table[rmc_table[4] + q];
        light_dir = fl & 7u;
        cubic = (fl & 256u) != 0u;
        flat_light = (fl & 8u) != 0u;
        emit = (fl >> 12u) & 15u;
        if ((w0 & 0x10000000u) != 0u) {
            float maxv = (w0 & 0x40000000u) != 0u ? 0.1 : 0.2;
            shift = vec3((float((w0 >> 12u) & 15u) / 15.0 - 0.5) * 0.5, (float((w0 >> 24u) & 15u) / 15.0 - 1.0) * maxv, (float((w0 >> 16u) & 15u) / 15.0 - 0.5) * 0.5);
        }
        uint sd = (fl >> 16u) & 7u;
        if (sd < 6u) {
            normal = vec3(rmc_dir(sd));
        } else {
            vec3 p0 = vec3(rmc_quads[q].pos[0], rmc_quads[q].pos[1], rmc_quads[q].pos[2]);
            vec3 p1 = vec3(rmc_quads[q].pos[3], rmc_quads[q].pos[4], rmc_quads[q].pos[5]);
            vec3 p2 = vec3(rmc_quads[q].pos[6], rmc_quads[q].pos[7], rmc_quads[q].pos[8]);
            normal = normalize(cross(p1 - p0, p2 - p0));
        }
        // 树叶片的贴图坐标会超出一格，光影包的网格里没有；切换那几帧还在的不画
        if (((fl >> 22u) & 3u) == 3u) { rmc_skip = true; }
    } else {
        rmc_kind = 0u;
        uint fl = rmc_materials[rmc_f.y].flags;
        bool over = (w0 & 0x10000000u) != 0u;
        rmc_layer = over ? rmc_materials[rmc_f.y].overlay : rmc_materials[rmc_f.y].base;
        id = rmc_table[16u + rmc_f.y];
        flat_light = (fl & 128u) != 0u;
        emit = (fl >> 12u) & 15u;
        vec3 plain = rmc_srgb(rmc_materials[rmc_f.y].tint.rgb);
        if ((fl & (over ? 2u : 1u)) != 0u || rmc_layer == 0xffffffffu) {
            tint = rmc_climate_tint((fl >> 16u) & 3u, block.xz, plain);
        }
        if (rmc_layer == 0xffffffffu) { rmc_layer = rmc_table[6]; }
        uint h = rmc_hash(block) >> 16u;
        bool flat_face = dir == 2u || dir == 3u;
        rmc_turn = (fl >> 4u) & 3u;
        rmc_mirror = (fl & 64u) != 0u;
        if ((fl & 4u) != 0u && flat_face) { rmc_turn = h & 3u; }
        if ((fl & 8u) != 0u) {
            rmc_mirror = (h & 1u) != 0u;
            if (flat_face && (h & 2u) != 0u) { rmc_turn = 2u; }
        }
    }

    RmcCorner c0 = rmc_corner(0u);
    RmcCorner c1 = rmc_corner(1u);
    RmcCorner c2 = rmc_corner(2u);
    RmcCorner c3 = rmc_corner(3u);
    vec3 at = c0.at;
    vec2 uv = c0.uv;
    if (corner == 1u) { at = c1.at; uv = c1.uv; }
    if (corner == 2u) { at = c2.at; uv = c2.uv; }
    if (corner == 3u) { at = c3.at; uv = c3.uv; }
    vec2 atlas = vec2(float(rmc_table[1]), float(rmc_table[2]));

    // NormalHelper.computeTangent
    vec3 e1 = c1.at - c0.at;
    vec3 e2 = c2.at - c0.at;
    vec2 d1 = c1.uv - c0.uv;
    vec2 d2 = c2.uv - c0.uv;
    float den = d1.x * d2.y - d2.x * d1.y;
    float f = den == 0.0 ? 1.0 : 1.0 / den;
    vec3 tangent = f * (d2.y * e1 - d1.y * e2);
    vec3 bitangent = f * (d1.x * e2 - d2.x * e1);
    tangent = dot(tangent, tangent) > 0.0 ? normalize(tangent) : vec3(1.0, 0.0, 0.0);
    float side = dot(bitangent, cross(tangent, normal)) < 0.0 ? -1.0 : 1.0;

    // 光：(方块光, 天空光, 遮蔽)
    vec3 light = vec3(0.0, 1.0, 1.0);
    if (rmc_kind == 2u) {
        ivec3 b = dir == 3u ? block - ivec3(0, 1, 0) : block;
        uint l0 = rmc_light_raw(b);
        uint l1 = rmc_light_raw(b + ivec3(0, 1, 0));
        light = vec3(float(max(l0 & 15u, l1 & 15u)) / 15.0, float(max((l0 >> 4u) & 15u, (l1 >> 4u) & 15u)) / 15.0, 1.0);
    } else if (flat_light) {
        uint r = rmc_light_raw(cubic ? block + rmc_dir(light_dir) : block);
        light = vec3(float(r & 15u) / 15.0, float((r >> 4u) & 15u) / 15.0, 1.0);
    } else {
        light = rmc_smooth_light(block, light_dir, cubic, clamp(at, vec3(0.0), vec3(1.0)));
    }
    light.xy = max(light.xy, vec2(float(emit) / 15.0));

    vec3 rel = vec3(rmc_body == 0u ? rmc_origin - rmc_frame.cam_block.xyz + lp : rmc_origin + lp);
    if (rmc_body == 0u) { rel -= rmc_frame.cam_frac.xyz; }
    // 草叶的风不在这里动：光影包自己会按 mc_Entity 摆
    rel += at + shift;
    if (rmc_body != 0u) {
        uint k = floatBitsToUint(rmc_frame.wind.z) + rmc_body - 1u;
        vec3 r0 = rmc_bodies[k].r0.xyz;
        vec3 r1 = rmc_bodies[k].r1.xyz;
        vec3 r2 = rmc_bodies[k].r2.xyz;
        rel = vec3(dot(r0, rel) + rmc_bodies[k].r0.w, dot(r1, rel) + rmc_bodies[k].r1.w, dot(r2, rel) + rmc_bodies[k].r2.w);
        normal = vec3(dot(r0, normal), dot(r1, normal), dot(r2, normal));
        tangent = vec3(dot(r0, tangent), dot(r1, tangent), dot(r2, tangent));
    }

    float ao = mix(1.0, light.z, RMC_AO_LEVEL);
    in_iris_Position = rel;
    in_iris_Color = RMC_SEPARATE_AO ? vec4(tint, ao) : vec4(tint * ao, 1.0);
    in_iris_UV0 = uv / atlas;
    in_iris_UV1 = ivec2(0, 10);
    in_iris_UV2 = ivec2(light.xy * 240.0 + 0.5);
    in_iris_Normal = normal;
    int raw = int(id & 0xffffu);
    in_mc_Entity = ivec2(raw >= 32768 ? raw - 65536 : raw, int((id >> 16u) & 255u));
    in_mc_midTexCoord = (c0.uv + c1.uv + c2.uv + c3.uv) * 0.25 / atlas;
    in_at_tangent = vec4(tangent, side);
    in_at_midBlock = vec4((0.5 - at - shift) * 64.0, float(id >> 24u)) / 127.0;
    in_dhMaterialId = 0;
}
