//! 电视、吊扇。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{BlockId, Cause, DVec3, IVec3};

use crate::home::*;
use crate::shape::blades;

/// 电视频道：(名字, 声音, 换台时的权重)。
pub const CHANNELS: [(&str, &str, i32); 12] = [
    ("white_noise", "white_noise", 0),
    ("black_noise", "white_noise", 0),
    ("herobrine", "colour_test", 0),
    ("heart_screensaver", "", 10),
    ("colour_test", "colour_test", 1),
    ("dance_music", "dance_music", 10),
    ("villager_news", "villager_news", 10),
    ("rip_blizzard", "chirp_song", 5),
    ("ocean_sunset", "ocean_sunset", 10),
    ("block_game", "blocky_game", 10),
    ("pong", "retro_song", 10),
    ("silly_face", "", 10),
];
const NOISE: u8 = 0;
const BLACK: u8 = 1;
const WATCHER: u8 = 2;
const TEST_CARD: u8 = 4;
pub const SUNSET: u8 = 8;

/// 换台：先是一阵雪花，再跳到别的频道。
pub fn change_channel(e: &mut Edits, p: IVec3, id: BlockId) -> bool {
    if !on(id, "powered") {
        return false;
    }
    let wait = 5 + (e.float() * 15.0) as u8;
    let h = e.home(p);
    if h.flick == 0 && !h.lock {
        (h.before, h.channel, h.flick) = (h.channel, NOISE, wait);
    }
    true
}

/// 换台落定；雷雨天没信号，等上一分钟会有别的东西冒出来。
pub fn tick_tv(e: &mut Edits, p: IVec3, id: BlockId) {
    let storm = e.lv.weather.thundering && e.lv.weather.raining;
    let r = e.float();
    let h = e.home(p);
    if h.flick > 0 {
        h.flick -= 1;
        if h.flick == 0 {
            let before = h.before;
            let all = || (0..CHANNELS.len() as u8).filter(|&c| CHANNELS[c as usize].2 > 0 && c != before);
            let mut pick = (r * (all().map(|c| CHANNELS[c as usize].2).sum::<i32>() + 1) as f32) as i32;
            let found = all().find(|&c| {
                pick -= CHANNELS[c as usize].2;
                pick < 0
            });
            h.channel = if storm { TEST_CARD } else { found.or(all().last()).unwrap_or(TEST_CARD) };
        }
    }
    if !on(id, "powered") {
        h.timer = 0;
        return;
    }
    if storm {
        if h.calm == 0 {
            if h.channel != NOISE {
                (h.calm, h.channel) = (h.channel + 1, TEST_CARD);
            }
            return;
        }
        match h.channel {
            TEST_CARD => {
                h.timer += 1;
                if h.timer >= 1200 {
                    (h.channel, h.timer) = (WATCHER, 0);
                }
            }
            WATCHER => {
                h.timer += 1;
                if h.timer >= 100 {
                    (h.channel, h.timer, h.lock) = (BLACK, 0, true);
                }
            }
            _ => {}
        }
    } else if h.calm > 0 {
        h.channel = h.calm - 1;
        (h.calm, h.lock, h.timer) = (0, false, 0);
    }
}

/// 遥控器：16 格以内对着屏幕按。
pub fn remote(e: &mut Edits, eye: DVec3, look: DVec3) -> bool {
    let Some(hit) = modapi::building::sim::collide::pick_block(e, eye, look, 16.0) else { return false };
    let id = e.get(hit.pos);
    kind(id) == K::Tv && dir_of(hit.normal) == front(id) && change_channel(e, hit.pos, id)
}

pub fn tick_fan(e: &mut Edits, p: IVec3, id: BlockId) {
    if !on(id, "powered") {
        return;
    }
    let [a, b] = blades(facing_of(id));
    let bb = modapi::combat::Aabb { min: p.as_dvec3() + DVec3::from(a), max: p.as_dvec3() + DVec3::from(b) };
    for body in 0..e.lv.bodies.len() {
        if e.lv.bodies[body].living && e.lv.bodies[body].bbox.intersects(&bb) {
            e.lv.events.push(Event::Harm { body, cause: Cause::Fan, damage: 0.5 });
        }
    }
}
