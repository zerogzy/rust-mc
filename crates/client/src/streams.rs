//! 模组自己放的声音（openspec 变更 cc-system-devices-mod，[`modapi::client::actions::StreamCmd`]）：一段 mp3，或者一直往后接的样本。

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use modapi::client::actions::{StreamAt, StreamCmd};

use crate::sound::Sounds;

/// 避开引擎自己的编号。
const KEY_BASE: u64 = 1 << 63;

/// 还在后台解码的 mp3。
struct Decoding {
    done: Receiver<Result<audio::Clip, String>>,
    category: usize,
    looping: bool,
    at: StreamAt,
}

#[derive(Default)]
pub struct Streams {
    decoding: HashMap<u64, Decoding>,
    /// 放过的，换世界时停掉。
    started: Vec<u64>,
}

fn play(clip: Arc<Vec<f32>>, rate: u32, category: usize, at: StreamAt) -> audio::Play {
    let volume = at.volume.clamp(0.0, 1.0);
    audio::Play { clip, rate, volume, pitch: 1.0, pos: at.pos.map(|p| p.as_vec3()), attenuation: at.attenuation, category, name: "".into() }
}

impl Streams {
    pub fn run(&mut self, c: StreamCmd, sounds: &Sounds) {
        let category = |c: &str| {
            let i = crate::options::SOUND_CATEGORIES.iter().position(|n| *n == c);
            if i.is_none() {
                world::log::warn(format!("没有声音类别 {c}，不放模组的声音"));
            }
            i
        };
        match c {
            StreamCmd::Mp3 { category: name, key, bytes, looping, at } => {
                let Some(category) = category(name).filter(|_| sounds.device().is_some()) else { return };
                let (tx, done) = channel();
                let _ = std::thread::Builder::new().name("mod-mp3".into()).spawn(move || {
                    let _ = tx.send(audio::decode_mp3(Arc::unwrap_or_clone(bytes)));
                });
                self.decoding.insert(key, Decoding { done, category, looping, at });
            }
            StreamCmd::Samples { category: name, key, rate, samples, at } => {
                let (Some(category), Some(a)) = (category(name), sounds.device()) else { return };
                a.append(KEY_BASE | key, play(Default::default(), rate, category, at), &samples);
                self.note(key);
            }
            StreamCmd::Move { key, at } => {
                if let Some(d) = self.decoding.get_mut(&key) {
                    d.at = at;
                }
                if let Some(a) = sounds.device() {
                    a.update(KEY_BASE | key, at.pos.map(|p| p.as_vec3()), at.volume.clamp(0.0, 1.0), at.attenuation);
                }
            }
            StreamCmd::Stop { key } => {
                self.decoding.remove(&key);
                self.started.retain(|k| *k != key);
                if let Some(a) = sounds.device() {
                    a.stop(KEY_BASE | key);
                }
            }
        }
    }

    fn note(&mut self, key: u64) {
        if !self.started.contains(&key) {
            self.started.push(key);
        }
    }

    /// 每帧：解好的放出来。
    pub fn frame(&mut self, sounds: &Sounds) {
        let Some(a) = sounds.device() else { return };
        let mut ready = Vec::new();
        self.decoding.retain(|key, d| match d.done.try_recv() {
            Ok(Ok(c)) => {
                a.start(KEY_BASE | key, play(c.samples, c.rate, d.category, d.at), d.looping);
                ready.push(*key);
                false
            }
            Ok(Err(e)) => {
                world::log::warn(format!("模组的 mp3 解不了：{e}"));
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => false,
        });
        ready.into_iter().for_each(|k| self.note(k));
    }

    /// 换世界：全停。
    pub fn reset(&mut self, sounds: &Sounds) {
        self.decoding.clear();
        for key in std::mem::take(&mut self.started) {
            if let Some(a) = sounds.device() {
                a.stop(KEY_BASE | key);
            }
        }
    }
}
