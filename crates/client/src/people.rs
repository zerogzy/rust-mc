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
use glam::{Affine2, DVec3, Mat4, Quat, Vec2};
use protocol::Uuid;
use sim::commands::EntityId;
use sim::player::GameMode;
use std::collections::HashMap;

/// 名字多远看得见：站着的（属性 `name_tag_distance` 的默认值）、潜行的。
const NAME_FAR: f64 = 64.0;
const NAME_FAR_CROUCHING: f64 = 32.0;
/// 名字的字高（格）：9 个像素。
const NAME_TALL: f64 = 9.0 * 0.025;
/// 名字的底板平常有多黑，设置里能改（`getBackgroundOpacity(0.25)`）。
const NAME_PLATE: f32 = 0.25;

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

/// 照在玩家身上和手上的 (天空, 方块) / 15：眼睛那一格的，着火时方块光是满的（`EntityRenderer.getPackedLightCoords`）。
/// 和镜头在哪无关。
pub fn light_of(p: &sim::player::Player, pt: f32, light: impl Fn(i32, i32, i32) -> (u8, u8)) -> [f32; 2] {
    let eye = (p.pos_at(pt as f64) + DVec3::Y * p.eye_height_target() as f64).floor().as_ivec3();
    let (sky, block) = light(eye.x, eye.y, eye.z);
    [sky as f32 / 15.0, if p.vitals.fire > 0 { 1.0 } else { block as f32 / 15.0 }]
}

/// `unseen` = 镜头在他脑袋里的那个人，不画。
pub fn emit(out: &mut Verts, replica: &Replica, unseen: Option<u32>, game: &Game, looks: &Looks, eye: Eye, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    for p in replica.entities.people.list().iter().filter(|p| !p.player.hidden && unseen != Some(p.id)) {
        if !crate::drawopts::sees_box(&p.player.bbox(), p.player.pos.distance_squared(eye.pos)) {
            continue;
        }
        person(out, p, game, looks.get(&p.uuid).copied().unwrap_or_default(), eye, light_of(&p.player, eye.pt, &light));
    }
}

fn person(out: &mut Verts, p: &Person, game: &Game, look: Look, eye: Eye, light: [f32; 2]) {
    use crate::curio::Worn;
    let show = if p.player.mode == GameMode::Spectator { Show::Head } else { Show::All };
    let held = p.inv.selected_stack();
    let gear = crate::curio::Gear { look, other: true, swing_off: p.swing.off, ..p.inv.gear() };
    let seen = crate::modclient::ClientPlayer { other: true, ..crate::modclient::ClientPlayer::new(&p.player, &p.inv) };
    let mods = ModRender { content: modapi::client::render::RenderContent::of(&game.lv.hooks), player: &seen, layers: show == Show::All };
    let attack = if p.swing.active || p.swing.old > 0.0 { p.swing.get(eye.pt) } else { 0.0 };
    build(out, &p.player, eye.pt, eye.pos, show, attack, held, gear, light, eye.yaw, true, &mods);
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

/// 名字画在世界里的那一份（`SubmitNodeCollection.submitNameTag` 的 `DisplayMode.NORMAL`），受光、会被挡住。站着的是不透明的白字、
/// 没有底板，亮度至少 2；潜行的带底板。
pub fn emit_names(out: &mut Verts, replica: &Replica, gui: &mut crate::gui::Gui, eye: Eye, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    // 展示实体的字往右偏 1 像素，名字没有
    let m = Mat4::from_quat(eye.turn) * Mat4::from_translation(glam::Vec3::X * -0.025);
    let (seen, sneaking): (Vec<_>, Vec<_>) = names(replica, eye.pos, eye.pt).into_iter().partition(|n| n.2 == 0xFF);
    let plate = gui.look.back(NAME_PLATE);
    let mut draw = |list: Vec<(String, DVec3, u8)>, background: u32, least: u8| {
        let list: Vec<Shown> = (list.into_iter())
            .map(|(text, pos, opacity)| Shown { shape: Shape::Text(Label { text, color: None, line_width: i16::MAX as i32, background, opacity, shadow: false, align: "center".into() }), pos, m })
            .collect();
        display_entities::emit(out, &list, gui, eye.pos, |x, y, z| {
            let (sky, block) = light(x, y, z);
            (sky.max(least), block.max(least))
        });
    };
    draw(seen, 0, 2);
    draw(sneaking, plate, 0);
}

/// 名字盖在画面上的那一份（`DisplayMode.SEE_THROUGH`）：四分之一黑的底板、一半透明的白字，不受光，隔着墙也看得见。潜行的没有。
/// 它和世界里的那一份叠在一起。画在算完光、调完色的画面上，光影怎样都读得清。`cam` = 镜头的位置、世界（相对镜头）→ 裁剪空间，
/// `size` 是画面的像素。
pub fn overlay_names(cv: &mut crate::gui::canvas::Canvas, gui: &mut crate::gui::Gui, replica: &Replica, cam: (DVec3, Mat4), size: Vec2, pt: f32) {
    let mut list = names(replica, cam.0, pt);
    list.retain(|n| n.2 == 0xFF);
    // 远的先画
    list.sort_by(|a, b| b.1.distance_squared(cam.0).total_cmp(&a.1.distance_squared(cam.0)));
    let (scale, xf) = (std::mem::replace(&mut cv.scale, 1.0), cv.xf);
    for (text, pos, _) in list {
        let at = cam.1 * (pos - cam.0).as_vec3().extend(1.0);
        if at.w < 0.05 {
            continue; // 在镜头后面
        }
        // 名字正对着镜头：竖直方向 1 格 = 画面高的 (投影矩阵的 y 缩放) / 深度 / 2
        let tall = cam.1.row(1).truncate().length();
        let k = 0.025 * tall / at.w * size.y / 2.0;
        let spot = (Vec2::new(at.x, -at.y) / at.w + 1.0) * size / 2.0;
        let width = gui.text_width(&text);
        cv.xf = Some(Affine2::from_scale_angle_translation(Vec2::splat(k), 0.0, spot) * Affine2::from_translation(Vec2::new(-width / 2.0, -9.0)));
        cv.fill(-1.0, -1.0, width, 9.0, gui.look.back(NAME_PLATE));
        gui.text(cv, &text, 0.0, 0.0, 0x80FF_FFFF, false);
    }
    (cv.scale, cv.xf) = (scale, xf);
}
