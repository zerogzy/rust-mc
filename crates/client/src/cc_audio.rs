//! 电脑放的声音（客户端）：
//! - audio.play 的 mp3：ChipAudioClient。在范围（audio.setRange）里就解码、按电脑位置放（线性衰减到 range，音量 × 主音量）；
//!   出了范围停掉，再进来从头放（服务端对离开的玩家发停止、回来重发开始）；位置、音量、范围每 5 刻更新。
//! - speaker.playAudio 的样本：DfpwmStream / SpeakerSound。48 kHz 单声道接成一条流，类别“唱片机”，
//!   衰减距离 16 × max(音量, 1)，音量夹到 0..1（SoundEngine.play）。
//! 音符和 playSound 走普通音效（sim 的 sound_at）。

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use glam::DVec3;

use crate::sound::Sounds;

/// 一段 mp3 在客户端的情况。
enum Mp3 {
    /// 后台解码中。
    Decoding(Receiver<Result<audio::Clip, String>>),
    /// 起过声音了（放完了也留着，免得服务端还挂着它时又从头放）。
    Started(u64),
    /// 解不了：不再试。
    Failed,
}

#[derive(Default)]
pub struct CcAudio {
    /// (电脑, 播放编号) → 状态。
    mp3: HashMap<(u32, String), Mp3>,
    /// 每台电脑：放到第几段样本了、停止次数、流的声音编号。
    pcm: HashMap<u32, (u64, u64, u64)>,
    next_key: u64,
    tick_acc: f32,
}

const KEY_BASE: u64 = 0xCC00_0000_0000_0000;
const SND_RECORD: usize = 2;

impl CcAudio {
    fn key(&mut self) -> u64 {
        self.next_key += 1;
        KEY_BASE + self.next_key
    }

    /// 换世界：全停。
    pub fn reset(&mut self, sounds: &Sounds) {
        if let Some(a) = sounds.device() {
            for m in self.mp3.values() {
                if let Mp3::Started(k) = m {
                    a.stop(*k);
                }
            }
            for p in self.pcm.values() {
                a.stop(p.2);
            }
        }
        *self = Self { next_key: self.next_key, ..Default::default() };
    }

    pub fn frame(&mut self, sounds: &Sounds, lv: &sim::level::Level, listener: DVec3, dt: f32) {
        let Some(cc) = lv.cc.as_ref() else { return };
        let Some(a) = sounds.device() else { return };
        // 位置包每 5 刻一次
        self.tick_acc += dt;
        let update = self.tick_acc >= 0.25;
        if update {
            self.tick_acc = 0.0;
        }
        let list: Vec<(u32, computer::Out)> = {
            let s = cc.host.shared.lock().unwrap();
            cc.alive.keys().filter_map(|id| s.computers.get(id).filter(|o| o.on && (!o.audio.is_empty() || !o.pcm.is_empty() || self.pcm.contains_key(id) || self.mp3.keys().any(|k| k.0 == *id))).map(|o| (*id, o.clone()))).collect()
        };
        let mut live: Vec<(u32, String)> = Vec::new();
        for (id, o) in &list {
            let Some(al) = cc.alive.get(id) else { continue };
            // AudioApi.worldPosition：所在方块的中心
            let at = al.at.floor() + 0.5;
            let pos = Some(at.as_vec3());
            let (vol, range) = (o.audio_volume, o.audio_range);
            // validStart：范围 1..512、音量 0..1，不然客户端不放
            let valid = vol.is_finite() && (0.0..=1.0).contains(&vol) && range.is_finite() && (1.0..=512.0).contains(&range);
            let near = listener.distance_squared(at) <= (range as f64) * (range as f64);
            for p in &o.audio {
                let k = (*id, p.id.clone());
                if !near || !valid {
                    continue;
                }
                live.push(k.clone());
                match self.mp3.get(&k) {
                    None => {
                        let (tx, rx) = channel();
                        let bytes = p.bytes.clone();
                        let _ = std::thread::Builder::new().name("cc-mp3".into()).spawn(move || {
                            let _ = tx.send(audio::decode_mp3(Arc::unwrap_or_clone(bytes)));
                        });
                        self.mp3.insert(k, Mp3::Decoding(rx));
                    }
                    Some(Mp3::Decoding(rx)) => match rx.try_recv() {
                        Ok(Ok(c)) => {
                            let key = self.key();
                            a.start(key, audio::Play { clip: c.samples, rate: c.rate, volume: vol, pitch: 1.0, pos, attenuation: range, category: 0 }, p.looping);
                            self.mp3.insert(k, Mp3::Started(key));
                        }
                        Ok(Err(e)) => {
                            eprintln!("MP3 {} could not be decoded: {e}", p.id);
                            self.mp3.insert(k, Mp3::Failed);
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {}
                        Err(_) => {
                            self.mp3.insert(k, Mp3::Failed);
                        }
                    },
                    Some(Mp3::Started(key)) => {
                        if update {
                            a.update(*key, pos, vol, range);
                        }
                    }
                    Some(Mp3::Failed) => {}
                }
            }
            // 扬声器的流
            let e = self.pcm.entry(*id).or_insert_with(|| {
                // 第一次看到这台：之前的段只放最新那段
                let last = o.pcm.iter().map(|p| p.0).max().unwrap_or(0);
                (last.saturating_sub(1), o.pcm_stops, 0)
            });
            if e.1 != o.pcm_stops {
                a.stop(e.2);
                e.1 = o.pcm_stops;
            }
            let mut chunks: Vec<_> = o.pcm.iter().filter(|p| p.0 > e.0).collect();
            chunks.sort_by_key(|p| p.0);
            for (seq, samples, v) in chunks {
                e.0 = *seq;
                if e.2 == 0 || !a.playing(e.2) {
                    self.next_key += 1;
                    e.2 = KEY_BASE + self.next_key;
                }
                let s: Vec<f32> = samples.iter().map(|&x| x as f32 / 128.0).collect();
                a.append(e.2, audio::Play { clip: Arc::new(Vec::new()), rate: 48000, volume: v.clamp(0.0, 1.0), pitch: 1.0, pos, attenuation: 16.0 * v.max(1.0), category: SND_RECORD }, &s);
            }
            if update && e.2 != 0 {
                a.update(e.2, pos, o.pcm.last().map_or(1.0, |p| p.2).clamp(0.0, 1.0), 16.0 * o.pcm.last().map_or(1.0, |p| p.2).max(1.0));
            }
        }
        // 没了的（服务端停了、出了范围、电脑关了/拿走了）
        self.mp3.retain(|k, m| {
            let keep = live.contains(k);
            if !keep && let Mp3::Started(key) = m {
                a.stop(*key);
            }
            keep
        });
        self.pcm.retain(|id, e| {
            let keep = list.iter().any(|(i, _)| i == id);
            if !keep {
                a.stop(e.2);
            }
            keep
        });
    }
}
