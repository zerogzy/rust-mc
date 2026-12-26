//! 声音事件（原版 SoundManager / WeighedSoundEvents / SoundEngine 的做法）：
//! - sounds.json：事件 → 若干个声音（名字、volume、pitch、weight、attenuation_distance；type = event 时引用别的事件）；
//! - 播放时按 weight 随机挑一个，实际音量 = 调用给的音量 × 声音自己的 volume，音调同理；
//!   音量夹到 [0, 1]，音调夹到 [0.5, 2]（SoundEngine.calculateVolume / calculatePitch）；
//! - 3D 衰减：线性，最远 attenuation_distance（默认 16），声音的“音量 > 1”时最远距离放大（16 × 音量），和原版一样；
//! - ogg 文件在资源索引里：minecraft/sounds/<名字>.ogg，第一次用时解码，之后缓存；
//! - 模组 jar 的声音（openspec 变更 mod-registry，design.md D9）：事件 id 带命名空间（`mcwwindows:block.window_open`），
//!   从 `assets/<modId>/sounds.json` 读，ogg 从那个模组的 jar 里读。

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;
use serde_json::Value;

use crate::options::{Options, SND_MUSIC, SND_UI};

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    volume: f32,
    pitch: f32,
    weight: u32,
    attenuation: f32,
    is_event: bool,
}

/// 现在该放哪种音乐。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situation {
    Menu,
    Creative,
    Game,
}

impl Situation {
    /// 放哪个声音事件。
    fn event(self) -> &'static str {
        match self {
            Situation::Menu => "music.menu",
            Situation::Creative => "music.creative",
            Situation::Game => "music.game",
        }
    }
}

pub struct Sounds {
    audio: Option<audio::Audio>,
    index: Option<assets::AssetIndex>,
    events: HashMap<String, Vec<Entry>>,
    clips: HashMap<String, Option<(u32, Arc<Vec<f32>>)>>,
    rng: u64,
    /// 正在放的是哪种音乐。
    music: Option<Situation>,
    /// 还有多少刻放下一首。
    next_song: u32,
    /// 这一刻还在响的循环声音；混音器里有没有循环的。
    loops: Vec<(u64, audio::Play)>,
    looping: bool,
}

impl Sounds {
    pub fn new(index: Option<assets::AssetIndex>, o: &Options) -> Self {
        let mut s = Self::without_device(index);
        s.open_device(o);
        s
    }

    /// 只读声音事件，不开输出设备（放什么都没声音）。测试用这个：cpal 的设备枚举器是全局的，
    /// 跟着第一个用它的线程的 COM 走，那个线程退出后别的线程再用会访问违规；测试正好一个测试一个线程。
    pub fn without_device(index: Option<assets::AssetIndex>) -> Self {
        let mut events = HashMap::new();
        let own = index.as_ref().and_then(|i| i.read("minecraft/sounds.json"));
        for b in [own.as_deref(), assets::extra("farm_sounds.json"), assets::extra("gun_sounds.json"), assets::extra("furniture_sounds.json"), assets::extra("warborn_sounds.json"), assets::extra("food_sounds.json"), assets::extra("tech_sounds.json"), Some(include_bytes!("../data/parcool/sounds.json"))].into_iter().flatten() {
            let v = serde_json::from_slice::<Value>(b).unwrap_or_default();
            for (k, ev) in v.as_object().into_iter().flatten() {
                let mut list = Vec::new();
                for s in ev.get("sounds").and_then(|s| s.as_array()).into_iter().flatten() {
                    let e = match s {
                        Value::String(n) => Entry { name: n.clone(), volume: 1.0, pitch: 1.0, weight: 1, attenuation: 16.0, is_event: false },
                        Value::Object(m) => Entry {
                            name: m.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
                            volume: m.get("volume").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            pitch: m.get("pitch").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                            weight: m.get("weight").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
                            attenuation: m.get("attenuation_distance").and_then(|x| x.as_f64()).unwrap_or(16.0) as f32,
                            is_event: m.get("type").and_then(|t| t.as_str()) == Some("event"),
                        },
                        _ => continue,
                    };
                    list.push(e);
                }
                events.insert(k.clone(), list);
            }
        }
        // 模组 jar 的事件带着命名空间记，和上面没有命名空间的原版、老模块事件分开
        let mut mods = audio::SoundEvents::new();
        mods.add_mod_jars(modjar::get());
        for (k, list) in mods.iter().filter(|(k, _)| !k.starts_with("minecraft:")) {
            let list = list
                .iter()
                .map(|e| Entry { name: e.name.clone(), volume: e.volume, pitch: e.pitch, weight: e.weight, attenuation: e.attenuation, is_event: e.is_event })
                .collect();
            events.insert(k.to_string(), list);
        }
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        Self { audio: None, index, events, clips: HashMap::new(), rng: 0x2545_F491_4F6C_DD1D ^ t, music: None, next_song: 20, loops: Vec::new(), looping: false }
    }

    /// 打开（换）输出设备。
    pub fn open_device(&mut self, o: &Options) {
        self.audio = None;
        self.music = None;
        match audio::Audio::new(o.sound_device.as_deref()) {
            Ok(a) => {
                a.set_volumes(o.volume_array());
                self.audio = Some(a);
            }
            Err(e) => eprintln!("声音不可用：{e}"),
        }
    }

    pub fn set_volumes(&self, o: &Options) {
        if let Some(a) = &self.audio {
            a.set_volumes(o.volume_array());
        }
    }

    pub fn device(&self) -> Option<&audio::Audio> {
        self.audio.as_ref()
    }

    pub fn stop_voices(&self) {
        if let Some(a) = &self.audio {
            a.stop_voices();
        }
    }

    /// 按钮声（SoundEvents.UI_BUTTON_CLICK，forUI 音量 0.25）。
    pub fn click(&mut self) {
        self.play(SND_UI, "ui.button.click", None, 0.25, 1.0);
    }

    fn rand_range(&mut self, a: u32, b: u32) -> u32 {
        a + (self.rand() * (b.saturating_sub(a) + 1) as f32) as u32
    }

    /// MusicManager.tick，每游戏刻一次。
    pub fn tick_music(&mut self, now: Situation, frequency: u8) {
        let Some(playing) = self.audio.as_ref().map(|a| a.music_playing()) else { return };
        let (min, max) = if now == Situation::Menu { (20, 600) } else { (12000, 24000) };
        let event = now.event();
        if let Some(was) = self.music {
            if was != now && (now == Situation::Menu || was == Situation::Menu) {
                // 进出标题画面换曲子
                if let Some(a) = &self.audio {
                    a.stop_music();
                }
                self.music = None;
                self.next_song = self.rand_range(0, min / 2);
            } else if !playing {
                self.music = None;
                let limit = [20 * 1200, 10 * 1200, 0][frequency.min(2) as usize];
                self.next_song = if frequency >= 2 { 100 } else { self.rand_range(min.min(limit), max.min(limit)) };
            } else {
                return;
            }
        }
        self.next_song = self.next_song.min(max).saturating_sub(1);
        if self.next_song > 0 {
            return;
        }
        self.next_song = max;
        let Some(e) = self.pick(event, 0) else { return };
        let n = e.name.trim_start_matches("minecraft:");
        if let Some(b) = self.index.as_ref().and_then(|i| i.read(&format!("minecraft/sounds/{n}.ogg")))
            && let Some(a) = &self.audio
        {
            a.play_music(b, e.volume, SND_MUSIC);
            self.music = Some(now);
        }
    }

    pub fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 40) as f32 / (1u64 << 24) as f32
    }

    fn pick(&mut self, event: &str, depth: u32) -> Option<Entry> {
        let list = self.events.get(event.trim_start_matches("minecraft:"))?.clone();
        // 权重按 u64 加：模组的 sounds.json 里每个权重最大到 i32::MAX，几个加起来会超过 u32
        let total: u64 = list.iter().map(|e| e.weight as u64).sum();
        if total == 0 {
            return None;
        }
        let mut r = ((self.rand() as f64 * total as f64) as u64).min(total - 1);
        for e in list {
            let w = e.weight as u64;
            if r < w {
                if e.is_event && depth < 4 {
                    let mut inner = self.pick(&e.name, depth + 1)?;
                    inner.volume *= e.volume;
                    inner.pitch *= e.pitch;
                    return Some(inner);
                }
                return Some(e);
            }
            r -= w;
        }
        None
    }

    fn clip(&mut self, name: &str) -> Option<(u32, Arc<Vec<f32>>)> {
        if let Some(c) = self.clips.get(name) {
            return c.clone();
        }
        let n = name.trim_start_matches("minecraft:");
        let file = format!("sounds/{n}.ogg");
        let bytes = match audio::read_mod_sound(modjar::get(), n) {
            Some(b) => Some(b),
            None => parcool_clip(n).or_else(|| assets::extra(&file)).map(|b| b.to_vec()).or_else(|| self.index.as_ref().and_then(|i| i.read(&format!("minecraft/{file}")))),
        };
        let c = bytes
            .and_then(|b| audio::decode_ogg(b).ok())
            .map(|c| (c.rate, c.samples));
        self.clips.insert(name.to_string(), c.clone());
        c
    }

    /// 循环的声音：每刻把还在响的都报一遍，最后调 end_loops，没报的就停。
    pub fn hold(&mut self, key: u64, category: usize, event: &str, pos: Option<Vec3>, volume: f32, pitch: f32) {
        if self.audio.is_none() {
            return;
        }
        let Some(e) = self.pick(event, 0) else { return };
        let Some((rate, data)) = self.clip(&e.name) else { return };
        let v = volume * e.volume;
        let play = audio::Play { clip: data, rate, volume: v.clamp(0.0, 1.0), pitch: (pitch * e.pitch).clamp(0.5, 2.0), pos, attenuation: e.attenuation * v.max(1.0), category, name: bare(event) };
        self.loops.push((key, play));
    }

    pub fn end_loops(&mut self) {
        let list = std::mem::take(&mut self.loops);
        // 没有循环的声音时不去碰混音器的锁
        if list.is_empty() && !self.looping {
            return;
        }
        self.looping = !list.is_empty();
        if let Some(a) = &self.audio {
            a.hold(list);
        }
    }

    /// 播放一个声音事件。`pos` = None 表示不分方位（界面里的声音）。
    pub fn play(&mut self, category: usize, event: &str, pos: Option<Vec3>, volume: f32, pitch: f32) {
        if self.audio.is_none() {
            return;
        }
        let Some(e) = self.pick(event, 0) else { return };
        let Some((rate, data)) = self.clip(&e.name) else { return };
        let v = volume * e.volume;
        let attenuation = e.attenuation * v.max(1.0);
        let play = audio::Play { clip: data, rate, volume: v.clamp(0.0, 1.0), pitch: (pitch * e.pitch).clamp(0.5, 2.0), pos, attenuation, category, name: bare(event) };
        if let Some(a) = &self.audio {
            a.play(play);
        }
    }

    /// `SoundManager.stop`：停掉这一类的、这个事件的声音，没写的不限。音乐也算。
    pub fn stop(&mut self, category: Option<usize>, event: Option<&str>) {
        let Some(a) = &self.audio else { return };
        let event = event.map(|e| e.trim_start_matches("minecraft:"));
        a.stop_where(category, event);
        let song = self.music.map(|m| m.event());
        if song.is_some() && category.is_none_or(|c| c == SND_MUSIC) && event.is_none_or(|e| song == Some(e)) {
            a.stop_music();
        }
    }

    pub fn set_listener(&self, pos: Vec3, right: Vec3) {
        if let Some(a) = &self.audio {
            a.set_listener(pos, right);
        }
    }
}

/// 声音事件的名字，不带 `minecraft:`（`stopsound` 按它找）。
fn bare(event: &str) -> Arc<str> {
    event.trim_start_matches("minecraft:").into()
}

/// ParCool 的声音（随程序带，LGPL-3.0，见 data/parcool/LICENSE.txt）。
fn parcool_clip(name: &str) -> Option<&'static [u8]> {
    Some(match name.strip_prefix("parcool:")? {
        "grabbing" => include_bytes!("../data/parcool/sounds/grabbing.ogg"),
        "jumping" => include_bytes!("../data/parcool/sounds/jumping.ogg"),
        "landing" => include_bytes!("../data/parcool/sounds/landing.ogg"),
        "roll_and_dodge" => include_bytes!("../data/parcool/sounds/roll_and_dodge.ogg"),
        "sliding_1" => include_bytes!("../data/parcool/sounds/sliding_1.ogg"),
        "sliding_2" => include_bytes!("../data/parcool/sounds/sliding_2.ogg"),
        "sliding_3" => include_bytes!("../data/parcool/sounds/sliding_3.ogg"),
        "wallrun_and_running" => include_bytes!("../data/parcool/sounds/wallrun_and_running.ogg"),
        _ => return None,
    })
}
