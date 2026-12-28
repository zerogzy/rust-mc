//! 画模组的方块实体渲染器（openspec 变更 mod-menus，design.md D10），接在 `live::emit` 后面。
//!
//! 照 26.3 `BlockEntityRenderDispatcher`：离相机 64 格以内（`BlockEntityRenderer.shouldRender`，按格子中心算）、类型注册了
//! 渲染器的，每帧调一次。

use crate::blockitem::Verts;
use crate::modgeom::Geometry;
use crate::modworld::{ModWorld, Mode};
use glam::{DVec3, IVec3, Mat4};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRenderers, VIEW_DISTANCE};
use sim::level::{BlockEntity, Level};
use std::sync::Once;
use world::BlockId;

/// `get` 取方块，`light` 取 (天空光, 方块光)，`pt` 是这一帧在这一刻里的进度。没有模组注册渲染器时一次判断就返回。
pub fn emit<'a>(out: &mut Verts, lv: &Level, seen: impl Iterator<Item = (IVec3, &'a BlockEntity)>, get: impl Fn(IVec3) -> BlockId, cam: DVec3, pt: f32, gui: Option<&mut crate::gui::Gui>, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    let Some(list) = BlockEntityRenderers::of(&lv.hooks) else { return };
    static CHECK: Once = Once::new();
    CHECK.call_once(|| {
        for id in list.ids().filter(|id| !sim::block_entity::exists(id)) {
            world::log::warn(format!("方块实体渲染器：没有方块实体类型 {id}，不会画"));
        }
    });
    let mut w = Geometry { base: ModWorld { verts: out, mode: Mode::Layer, cam_pos: cam }, gui };
    for (pos, be) in seen {
        if (pos.as_dvec3() + 0.5).distance_squared(cam) >= VIEW_DISTANCE * VIEW_DISTANCE {
            continue;
        }
        let state = get(pos);
        let Some(f) = sim::block_entity::of_state(state).and_then(|t| list.get(t.id.as_str())) else { continue };
        let (s, b) = light(pos.x, pos.y, pos.z);
        let ctx = BlockEntityRenderCtx {
            pos,
            state,
            items: &be.items,
            numbers: &be.data,
            game_time: lv.time,
            partial_tick: pt,
            light: [s as f32 / 15.0, b as f32 / 15.0],
            pose: Mat4::from_translation((pos.as_dvec3() - cam).as_vec3()),
            extra: &be.extra,
        };
        f(&mut w, &ctx);
    }
}
