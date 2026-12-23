//! 企鹅的模型层、动作、渲染器。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/client/ClientHandler.class、client/ClientHelper.class、
//! client/model/PenguinModel.class、client/renderer/PenguinRenderer.class、client/renderer/PenguinRenderState.class
//! 改动：渲染状态用引擎固定的 `LivingEntityRenderState`（名字由引擎填，mod-entities design.md D9）；
//! `rotationFlipper` 是常量 0（实体里 `moveFlipper` 永远是 false，见 design.md D13）。

use modapi::{EntityKey, Registrar};

/// 登记两个层和企鹅的渲染器（`ClientHandler`）。
pub fn register(r: &mut Registrar, penguin: EntityKey) {
    let _ = (r, penguin);
    todo!("mod-entities 第 7 组")
}
