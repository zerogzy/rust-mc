//! GLSL 的解析、改写和输出。`parse` → `lower` → `print` → naga。

pub(crate) mod fold;
pub(crate) mod lower;
pub(crate) mod parse;
pub(crate) mod print;
pub(crate) mod types;

/// 顶点输入的固定表：名字、GLSL 类型，位置是下标。
pub const VERTEX_INPUTS: &[(&str, &str)] = &[
    ("iris_Position", "vec3"),
    ("iris_Color", "vec4"),
    ("iris_UV0", "vec2"),
    // 实体的受伤、爆炸覆盖色
    ("iris_UV1", "ivec2"),
    // 光照，0～240
    ("iris_UV2", "ivec2"),
    ("iris_Normal", "vec3"),
    // 方块编号、渲染类型
    ("mc_Entity", "ivec2"),
    ("mc_midTexCoord", "vec2"),
    ("at_tangent", "vec4"),
    // 到方块中心的偏移，字节归一化，着色器里乘 127；w 是方块自己的光
    ("at_midBlock", "vec4"),
    // 远景的材质编号（DH_BLOCK_*）
    ("dhMaterialId", "int"),
];

/// 变换块的成员：矩阵都给 OpenGL 式的（深度 -1～1、正向）。
pub(crate) const TRANSFORM: &[(&str, &str)] = &[
    ("ModelViewMat", "mat4"),
    ("ModelViewMatInverse", "mat4"),
    ("ProjMat", "mat4"),
    ("ProjMatInverse", "mat4"),
    ("TextureMat", "mat4"),
    ("NormalMat", "mat3"),
    ("ColorModulator", "vec4"),
    ("ModelOffset", "vec3"),
];

/// push constant 的成员。前四个照 Iris 的 `VulkanPushConstants`。
pub(crate) const PUSH: &[(&str, &str)] = &[
    ("atlasSize", "ivec2"),
    ("entityId", "int"),
    ("iris_currentAlphaTest", "float"),
    ("renderStage", "int"),
    ("blockEntityId", "int"),
    ("currentRenderedItemId", "int"),
    // 远景这一次画哪些：0 都画，1 不画水，2 只画水
    ("rmc_part", "int"),
    ("entityColor", "vec4"),
];
