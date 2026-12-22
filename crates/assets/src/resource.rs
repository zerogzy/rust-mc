//! 按命名空间读资源（openspec 变更 mod-registry，design.md D9，`specs/mod-resources`）：`minecraft` 到原版 jar（和叠加包
//! `EXTRA`），其余命名空间到那个模组的 jar（`modjar`）。资源引用没写命名空间的当 `minecraft`。
//!
//! 这里是给测试和工具看一个方块状态、一个模型、一个物品、一种语言的入口；游戏里的烘焙（[`crate::bake::bake`]）
//! 走同一套查找。

use crate::Jar;
use std::collections::HashMap;
use world::BlockId;

/// 缺失贴图的名字：找不到的贴图都用它（26.3 `MissingTextureAtlasSprite`）。
pub const MISSING: &str = "minecraft:missingno";

/// 方块状态选中的一个模型（方块状态文件里的变体或 multipart 的一部分）。
#[derive(Clone, Debug, PartialEq)]
pub struct StateModel {
    /// 模型 id，带命名空间（`mcwwindows:block/resizeable/oak_single`）。
    pub model: String,
    pub x: i32,
    pub y: i32,
    pub uvlock: bool,
}

/// 烘焙出来的一个面。
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// 四个角，方块坐标 0..1。
    pub pos: [[f32; 3]; 4],
    /// 朝向（E W UP DOWN S N）。
    pub dir: usize,
    /// 用的贴图 id，带命名空间（`minecraft:block/oak_planks`）；找不到的是 [`MISSING`]。
    pub texture: String,
    /// 画在半透明层。
    pub translucent: bool,
    /// 画在镂空层（cutout、cutout_mipped）。
    pub cutout: bool,
}

/// 方块状态 `state` 选中的模型：读 `assets/<ns>/blockstates/<路径>.json`（`variants` 或 `multipart`）。
/// 方块状态文件找不到时是空的。
pub fn state_models(jar: &Jar, state: BlockId) -> Vec<StateModel> {
    let _ = (jar, state);
    todo!("任务 11.6")
}

/// 烘焙模型 `model`（带命名空间的 id），绕 x、y 转（度，90 的倍数），`uvlock` 照方块状态文件的写法。父模型、贴图引用
/// 能跨命名空间；`render_type`（NeoForge）决定面画在哪一层。找不到的模型、贴图用缺失贴图，写一条含那个引用的警告。
pub fn bake_model(jar: &Jar, model: &str, x: i32, y: i32, uvlock: bool) -> Vec<Face> {
    let _ = (jar, model, x, y, uvlock);
    todo!("任务 11.6")
}

/// 物品 `item`（完整 id）的模型：按 26.3 物品模型定义 `assets/<ns>/items/<路径>.json` 找（取 `minecraft:model` 那种）。
pub fn item_model(jar: &Jar, item: &str) -> Option<String> {
    let _ = (jar, item);
    todo!("任务 11.6")
}

/// 语言 `code` 的翻译表：原版 jar 和各模组 jar 的 `assets/<ns>/lang/`，先放 `en_us`，再用 `code` 的盖上（26.3 的回退：
/// 当前语言没有的键用 `en_us` 的）。只有资源文件里的，游戏自带的老模块文字不在这里。
pub fn lang(jar: &Jar, code: &str) -> HashMap<String, String> {
    let _ = (jar, code);
    todo!("任务 11.6")
}
