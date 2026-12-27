//! 一个人动手和走路，旁边的人听到、看到什么（openspec 变更 net-block-effects D1～D3）。
//! 照 26.3 `ServerPlayerGameMode.tick`、`incrementDestroyProgress`，`ServerLevel.destroyBlockProgress`，`BlockItem.place`。

use crate::effects::{self, Out};
use crate::sync::entity::{Class, wire};
use game::Game;
use game::drops::Rng;
use game::interact::Event;
use game::show::{DESTROY_PROGRESS, DESTROY_PROGRESS_SOUND, FACES, Show, Source};
use glam::{DVec3, IVec3};
use protocol::game::misc::ClientboundBlockDestruction;
use sim::collide::Blocks;
use sim::player::steps::Steps;
use world::AIR;
use world::blocks::reg;

/// 裂纹发给离那一格多近的人。
const CRACKS: f64 = 32.0;
/// 清掉裂纹（原版的 -1）。
const CLEAR: u8 = 255;
/// 一刻里挪得比这还远的是传送，不算走路。
const TELEPORT: f64 = 10.0;

/// 每个人一份：走了多远，上次说他挖到哪了。
#[derive(Default)]
pub struct Heard {
    steps: Steps,
    /// 上一刻在哪。
    at: Option<DVec3>,
    crack: Option<(IVec3, u8)>,
}

impl Heard {
    /// 走完一刻，`g` 已经轮到他。返回要发的，true = 也发给他自己。`told` = 工具用坏这类声音要告诉他：他那边只预测手，
    /// 不知道坏没坏。
    pub(crate) fn tick(&mut self, g: &Game, events: &[Event], w: &impl Blocks, rng: &mut Rng, told: bool) -> Vec<(Out, bool)> {
        let mut out = Vec::new();
        let block = |p: IVec3| w.block(p.x, p.y, p.z);
        let mut show = |s: Show, all: bool, rng: &mut Rng| out.extend(effects::write(s, rng, &block).map(|o| (o, all)));
        for e in events {
            match *e {
                Event::Placed { pos, id } if id != AIR => {
                    let b = reg().block(id);
                    show(sound(b.sounds[2], Source::Blocks, pos.as_dvec3() + 0.5, (b.volume + 1.0) / 2.0, b.pitch * 0.8), false, rng);
                }
                // 开始挖的那一下只有他自己听到
                Event::Hit { pos, face, destroy_ticks, .. } if destroy_ticks != u32::MAX => {
                    let event = if (destroy_ticks + 1) % 4 == 0 { DESTROY_PROGRESS_SOUND } else { DESTROY_PROGRESS };
                    let face = FACES.iter().position(|f| *f == face).unwrap_or(0);
                    show(Show::LevelEvent { event, pos: pos.as_dvec3() + 0.5, data: face as u32 }, true, rng);
                }
                Event::Sound(name) => {
                    let pitch = 0.8 + rng.f() * 0.4;
                    show(sound(name, Source::Players, g.player.pos, 0.8, pitch), told, rng);
                }
                _ => {}
            }
        }
        let p = &g.player;
        let moved = p.pos - self.at.replace(p.pos).unwrap_or(p.pos);
        if moved.length() < TELEPORT {
            for h in self.steps.after_move(w, p, moved, || rng.f()) {
                show(sound(h.sound, Source::Players, p.pos, h.volume, h.pitch), false, rng);
            }
        }
        let now = g.hands_on.cracking();
        if now != self.crack {
            let mut tell = |pos: IVec3, progress: u8| {
                out.push((Out::near(ClientboundBlockDestruction { id: wire(Class::Player, g.id), pos: pos.to_array(), progress }, pos.as_dvec3(), CRACKS), false));
            };
            if let Some((old, _)) = self.crack.filter(|c| now.is_none_or(|n| n.0 != c.0)) {
                tell(old, CLEAR);
            }
            if let Some((pos, stage)) = now {
                tell(pos, stage);
            }
            self.crack = now;
        }
        out
    }
}

fn sound(name: &str, source: Source, pos: DVec3, volume: f32, pitch: f32) -> Show {
    Show::Sound { sound: name.into(), source, pos, volume, pitch, spread: 0.0 }
}
