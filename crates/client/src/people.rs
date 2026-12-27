//! 画别的玩家和他们头顶的名字（openspec 变更 player-sync）。人用第三人称画自己的那一套，名字照
//! `LivingEntityRenderer.shouldShowName`、`EntityRenderer.extractNameTags`。

use crate::blockitem::{Solid, Verts};
use crate::display_entities::{self, Label, Shape, Shown};
use crate::modworld::ModRender;
use crate::player_model::{Show, build};
use crate::replica::Replica;
use crate::replica::player::Person;
use crate::skins::Look;
use game::Game;
use glam::{DVec3, Mat4, Quat};
use protocol::Uuid;
use sim::commands::EntityId;
use sim::player::GameMode;
use std::collections::HashMap;

/// 名字多远看得见：站着的（属性 `name_tag_distance` 的默认值）、潜行的。
const NAME_FAR: f64 = 64.0;
const NAME_FAR_CROUCHING: f64 = 32.0;
/// 名字的字高（格）：9 个像素。
const NAME_TALL: f64 = 9.0 * 0.025;

/// 外观还没准备好的人用默认的。
pub type Looks = HashMap<Uuid, Look>;

/// 镜头。
#[derive(Clone, Copy)]
pub struct Eye {
    pub pos: DVec3,
    /// 镜头 → 世界。
    pub turn: Quat,
    /// 镜头的偏航，度。
    pub yaw: f32,
    pub pt: f32,
}

/// `unseen` = 镜头在他脑袋里的那个人，不画。
pub fn emit(out: &mut Verts, replica: &Replica, unseen: Option<u32>, game: &Game, looks: &Looks, eye: Eye, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    for p in replica.entities.people.list().iter().filter(|p| !p.player.hidden && unseen != Some(p.id)) {
        let head = (p.player.pos_at(eye.pt as f64) + DVec3::Y * p.player.eye_height_target() as f64).floor().as_ivec3();
        let (sky, block) = light(head.x, head.y, head.z);
        person(out, p, game, looks.get(&p.uuid).copied().unwrap_or_default(), eye, [sky as f32 / 15.0, block as f32 / 15.0]);
    }
}

fn person(out: &mut Verts, p: &Person, game: &Game, look: Look, eye: Eye, light: [f32; 2]) {
    use crate::curio::Worn;
    let show = if p.player.mode == GameMode::Spectator { Show::Head } else { Show::All };
    let held = p.inv.selected_stack();
    let gear = crate::curio::Gear { look, other: true, ..p.inv.gear() };
    let seen = crate::modclient::ClientPlayer::new(&p.player, &p.inv);
    let mods = ModRender { content: modapi::client::render::RenderContent::of(&game.lv.hooks), player: &seen, layers: show == Show::All };
    let attack = if p.swing.active || p.swing.old > 0.0 { p.swing.get(eye.pt) } else { 0.0 };
    let hands = build(out, &p.player, eye.pt, eye.pos, show, attack, held, None, gear, light, eye.yaw, true, &mods);
    // 手里的枪：自己的由 `guns` 画，别人的在这里
    if let Some(s) = held.filter(|h| show == Show::All && crate::guns::data::gun_of(h.id).is_some()) {
        let (id, tag) = (s.id, s.tag);
        out.solids.push(Solid { id, tag, at: hands[0] * crate::guns::view::display(id, "thirdperson_righthand", false), light });
    }
}

/// 要显示的名字：(名字, 字的下沿在哪, 不透明度)。镜头跟着的那个人的不显示（`shouldShowName`）。
pub fn names(replica: &Replica, eye: DVec3, pt: f32) -> Vec<(String, DVec3, u8)> {
    let shown = |p: &Person| {
        let b = &p.player;
        let at = b.pos_at(pt as f64);
        let far = if b.crouching { NAME_FAR_CROUCHING } else { NAME_FAR };
        if b.hidden || replica.camera == Some(EntityId::Player(p.id)) || at.distance_squared(eye) >= far * far {
            return None;
        }
        let name = replica.chat.players.iter().find(|o| o.0 == p.uuid)?.1.clone();
        // 潜行的字半透明
        Some((name, at + DVec3::Y * (b.height(b.pose) + 0.5 - NAME_TALL), if b.crouching { 0x80 } else { 0xFF }))
    };
    replica.entities.people.list().iter().filter_map(shown).collect()
}

pub fn emit_names(out: &mut Verts, replica: &Replica, gui: &mut crate::gui::Gui, eye: Eye, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    let list: Vec<Shown> = names(replica, eye.pos, eye.pt)
        .into_iter()
        .map(|(text, pos, opacity)| Shown {
            shape: Shape::Text(Label { text, color: None, line_width: i16::MAX as i32, background: 0x3F00_0000, opacity, shadow: false, align: "center".into() }),
            pos,
            m: Mat4::from_quat(eye.turn),
        })
        .collect();
    display_entities::emit(out, &list, gui, eye.pos, light);
}
