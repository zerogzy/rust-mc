//! 模组生物的模型、贴图和每帧姿势（openspec 变更 mod-entities，design.md D10）。
//!
//! `Herd::load` 在内置模型和图集读完以后调 [`ModMobs::load`]：烘焙登记的层（面接在顶点数组后面）、造渲染器、把声明的贴图
//! 从模组 jar 读进图集下面。`Herd::frame` 遇到模组种类时交给这里填渲染状态、摆姿势、写零件矩阵。

use modapi::client::entity::EntityRenderContent;

/// 加载好的模组生物：渲染器、层的面范围、贴图在图集里的位置。
pub struct ModMobs {}

impl ModMobs {
    /// 烘焙、造渲染器、读贴图。`vertices` 是内置模型的面（往后接），`skin` 是内置图集（往下长）。
    /// 要的层没登记、零件太多时返回错误（带层名和类型全名）。
    pub fn load(content: &EntityRenderContent, vertices: &mut Vec<u8>, skin: &mut gfx::Skin) -> Result<Self, String> {
        let _ = (content, vertices, skin);
        todo!("mod-entities 第 8 组")
    }
}
