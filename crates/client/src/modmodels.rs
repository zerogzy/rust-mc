//! 模组画骨骼模型、每帧事件在 client 这边的事（openspec 变更 pointblank-mod，规格 mod-models、mod-client-frame）：
//! 画板 [`Board`]、物品的立体画法、世界里每帧给模组看的 [`Frame`]。

use crate::bones::{self, Layer, Paint};
use crate::interact::EditWorld;
use crate::modclient::ClientPlayer;
use ::game::{Action, Game, PlayerAct};
use gfx::FxVertex;
use glam::{DVec3, IVec3, Mat4, Vec3};
use modapi::client::client_frame::FrameAccess;
use modapi::client::models::{ItemRenderer, ItemRenderers, ModelCanvas, ModelDraw, ModelLayer, ModelTexture, QuadVertex};
use modapi::client::render::ItemDisplayContext;
use sim::item::Stack;
use sim::player::Player;
use sim::player::ext::DynBlocks;
use world::BlockId;

fn texture(t: ModelTexture, own: u32) -> u32 {
    match t {
        ModelTexture::Own => own,
        ModelTexture::Path(p) => bones::texture(p),
        ModelTexture::Skin => bones::skin(),
        ModelTexture::White => bones::white(),
    }
}

fn verts(quads: &[QuadVertex]) -> Vec<FxVertex> {
    quads.iter().map(|v| FxVertex { pos: v.pos, uv: v.uv, color: v.color, flags: v.flags }).collect()
}

impl ModelCanvas for Paint {
    fn model(&mut self, d: &ModelDraw) {
        let Some(look) = bones::modded(d.model) else { return };
        let layer = match d.layer {
            ModelLayer::World => Layer::World,
            ModelLayer::Hands => Layer::Hands,
            ModelLayer::Shadow => Layer::Shadow,
            ModelLayer::Panel => Layer::Panel,
        };
        // 少给的骨头当没有
        let n = look.model.bones.len();
        let mats: Vec<Mat4> = (0..n).map(|i| d.bones.get(i).copied().unwrap_or(Mat4::IDENTITY)).collect();
        let show: Vec<bool> = (0..n).map(|i| i < d.bones.len() && d.shown.get(i).copied().unwrap_or(true)).collect();
        self.piece(layer, &look, texture(d.texture, look.texture), &d.root, &mats, &show, d.light, d.tint, d.glow);
    }
    fn mark(&self) -> usize {
        self.f.instances.len()
    }
    fn hole(&mut self, first: usize, near: Mat4, far: Mat4, round: bool) {
        Paint::hole(self, first.min(self.f.instances.len()), near, far, round);
    }
    fn quads(&mut self, tex: ModelTexture, mask: Option<&str>, add: bool, quads: &[QuadVertex]) {
        self.fx(texture(tex, bones::white()), mask.map(bones::texture), add, &verts(quads));
    }
    fn back(&mut self, tex: ModelTexture, add: bool, quads: &[QuadVertex]) {
        Paint::back(self, texture(tex, bones::white()), add, &verts(quads));
    }
    fn panel(&mut self, projection: Mat4) {
        self.f.panel_mat = projection;
    }
}

/// 当立体模型画的物品（枪、配件这些）：登记过的画法。
fn with<R>(id: BlockId, f: impl FnOnce(&dyn ItemRenderer) -> R) -> Option<R> {
    ItemRenderers::get(&crate::hooks::shared(), id).map(f)
}

pub fn is_solid(id: BlockId) -> bool {
    with(id, |_| ()).is_some()
}

/// 某个场合的摆放；没登记的是只挪到中心。
pub fn display(s: &Stack, at: ItemDisplayContext) -> Mat4 {
    with(s.id, |r| r.transform(s, at)).unwrap_or(Mat4::from_translation(Vec3::splat(-0.5)))
}

pub fn solid(paint: &mut Paint, layer: ModelLayer, s: &crate::blockitem::Solid) {
    with(s.stack.id, |r| r.render(paint, layer, &s.stack, &s.at, s.light));
}

/// 自己手里的这件由模组画，引擎不画手和它。
pub fn owns_hand(s: Option<Stack>, first_person: bool) -> bool {
    s.is_some_and(|s| with(s.id, |r| r.owns_hand(&s, first_person)).unwrap_or(false))
}

/// 换到快捷栏第几格。
pub fn select_slot(game: &mut Game, w: &mut impl EditWorld, slot: usize) {
    game.act(Action::SetCarriedItem { slot: slot as i16 }, w);
}

pub fn swap_hands(game: &mut Game, w: &mut impl EditWorld) {
    game.act(Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO }, w);
}

/// 每帧事件里的世界。
pub struct Frame<'a, W> {
    pub game: &'a mut Game,
    pub w: &'a mut W,
    pub local: &'a mut crate::replica::Local,
    pub replica: &'a mut crate::replica::Replica,
    pub interact: &'a mut crate::interact::Interact,
    pub predictor: &'a mut crate::predict::blocks::Predictor,
    pub no_sprint: &'a mut bool,
}

impl<W: EditWorld> FrameAccess for Frame<'_, W> {
    fn player(&self) -> &Player {
        &self.game.player
    }
    fn items(&self) -> modapi::PlayerItems {
        crate::hooks::items_of(&self.game.inv)
    }
    fn blocks(&self) -> DynBlocks<'_> {
        DynBlocks(self.w)
    }
    fn mobs(&self) -> &[sim::mob::Mob] {
        self.replica.entities.mobs()
    }
    fn others(&self) -> Vec<(u32, &Player)> {
        let all = self.replica.entities.people.list().iter();
        all.filter(|p| p.player.alive() && p.player.mode != sim::player::GameMode::Spectator).map(|p| (p.id, &p.player)).collect()
    }
    fn vehicle(&self) -> Option<u32> {
        self.game.ride
    }
    fn block_entities(&self, from: DVec3, reach: f64, wanted: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)> {
        let near = self.replica.block_entities.iter().map(|b| b.0).filter(|at| (at.as_dvec3() + 0.5).distance_squared(from) < reach * reach);
        near.map(|at| (at, self.w.block(at.x, at.y, at.z))).filter(|b| wanted(b.1)).collect()
    }
    fn block_entity(&self, p: IVec3) -> Option<&modapi::BlockEntity> {
        self.replica.block_entities.get(p)
    }
    fn set_rotation(&mut self, x_rot: f32, y_rot: f32) {
        (self.game.player.x_rot, self.game.player.y_rot) = (x_rot.clamp(-90.0, 90.0), y_rot);
    }
    fn prevent_sprint(&mut self) {
        *self.no_sprint = true;
    }
    fn select_slot(&mut self, slot: usize) {
        if slot < 9 {
            select_slot(self.game, self.w, slot);
        }
    }
    fn swap_hands(&mut self) {
        swap_hands(self.game, self.w);
    }
    fn press_use(&mut self) {
        self.interact.press_use();
    }
    fn release_attack_and_use(&mut self) {
        (self.interact.attack_down, self.interact.use_down) = (false, false);
    }
    fn send_now(&mut self) {
        crate::camera::send_actions(self.game, self.replica, self.local, self.predictor);
        self.local.payloads_at_once(self.game, self.w, self.replica);
    }
}

/// 引擎里画第一人称的手之前问：两只手里有没有一件是模组自己画的。
pub fn hands_taken(p: &ClientPlayer) -> bool {
    use modapi::client::LocalPlayer;
    owns_hand(p.main_hand(), true) || owns_hand(p.off_hand(), true)
}
