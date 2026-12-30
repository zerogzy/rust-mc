//! 声音输出：cpal 打开默认输出设备，自己混音。
//!
//! - 声音数据：ogg vorbis 解码成单声道 f32（原版的音效都是单声道；立体声的取平均）。
//! - 每个声音：音量、音调（= 播放速度，线性插值重采样）、可选的 3D 位置。
//! - 3D：原版 OpenAL 用 AL_LINEAR_DISTANCE_CLAMPED（参考距离 0，最大距离 = attenuation_distance，默认 16）：
//!   增益 = 1 − 距离 / 最大距离（夹到 0..1）；左右声道按声音相对听者右方向的分量做等功率声像。
//!   〔原版 OpenAL 的声像是它内部的球面混音，这里用等功率近似〕

pub mod events;

pub use events::{SoundEntry, SoundEvents, read_mod_sound, sound_file};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use glam::Vec3;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct Clip {
    pub rate: u32,
    pub samples: Arc<Vec<f32>>,
}

/// 逐包解码 ogg vorbis；on(采样率, 声道数, 交错样本) 返回 false 就停。
fn decode(bytes: Vec<u8>, ext: &str, mut on: impl FnMut(u32, usize, &[f32]) -> bool) -> Result<(), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("没有音轨")?;
    let id = track.id;
    let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != id {
            continue;
        }
        let Ok(buf) = dec.decode(&packet) else { continue };
        let spec = *buf.spec();
        let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
        sb.copy_interleaved_ref(buf);
        if !on(spec.rate, spec.channels.count().max(1), sb.samples()) {
            break;
        }
    }
    Ok(())
}

/// 解码 ogg vorbis（整段读进内存，单声道）。
pub fn decode_ogg(bytes: Vec<u8>) -> Result<Clip, String> {
    let (mut rate, mut out) = (44100, Vec::new());
    decode(bytes, "ogg", |r, ch, s| {
        rate = r;
        out.extend(s.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
        true
    })?;
    Ok(Clip { rate, samples: Arc::new(out) })
}

/// 解码 mp3（电脑的 audio.play；Mp3PcmDecoder）：整段解成单声道；中途换采样率/声道数、超过 256 MiB（按 16 位算）报错。
/// 〔原版立体声的 mp3 交给 OpenAL 时不分方位，这里一律混成单声道按位置衰减〕
pub fn decode_mp3(bytes: Vec<u8>) -> Result<Clip, String> {
    const MAX: usize = 268_435_456 / 2;
    let (mut fmt, mut out, mut err) = (None, Vec::new(), None);
    decode(bytes, "mp3", |r, ch, s| {
        if *fmt.get_or_insert((r, ch)) != (r, ch) {
            err = Some("MP3 changes sample format mid-stream");
            return false;
        }
        if out.len() + s.len() > MAX {
            err = Some("Decoded MP3 exceeds the 256 MiB client safety limit");
            return false;
        }
        out.extend(s.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
        true
    })?;
    if let Some(e) = err {
        return Err(e.into());
    }
    match fmt {
        Some((rate, 1 | 2)) if !out.is_empty() => Ok(Clip { rate, samples: Arc::new(out) }),
        _ => Err("MP3 contains no playable mono/stereo samples".into()),
    }
}

/// 声音类别个数（含主音量），顺序由客户端定，0 = 主音量。
pub const CATEGORIES: usize = 11;

/// 音乐：后台线程边解码边送，内存里只留大约两秒。
struct Music {
    shared: Arc<MusicShared>,
    frac: f64,
    volume: f32,
    category: usize,
}

#[derive(Default)]
struct MusicShared {
    buf: Mutex<(u32, VecDeque<[f32; 2]>)>,
    done: AtomicBool,
    stop: AtomicBool,
}

#[derive(Clone)]
pub struct Play {
    pub clip: Arc<Vec<f32>>,
    pub rate: u32,
    pub volume: f32,
    pub pitch: f32,
    /// None = 不分方位（界面声音）。
    pub pos: Option<Vec3>,
    pub attenuation: f32,
    /// 类别（音量设置里的一项）。
    pub category: usize,
    /// 声音事件的名字，[`Audio::stop_where`] 按它找；没有名字的写空的。
    pub name: Arc<str>,
}

impl Play {
    /// 是不是这一类的、这个名字的；没写的不限。
    fn fits(&self, category: Option<usize>, name: Option<&str>) -> bool {
        category.is_none_or(|c| c == self.category) && name.is_none_or(|n| *n == *self.name)
    }
}

struct Voice {
    p: Play,
    cursor: f64,
    /// 编号：hold 的循环声音，或 start / append 起的声音；0 = 放完就没了。
    key: u64,
    /// 是 hold 起的（每刻要重报）。
    held: bool,
    /// 被 [`Mixer::stop_where`] 停了，但还在重报：不出声。
    hushed: bool,
    looping: bool,
    /// 上一块结尾的左右音量：一块里慢慢过渡，免得音量一变就“嗒”一声。
    last: Option<[f32; 2]>,
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
    listener: Vec3,
    right: Vec3,
    /// 各类别的音量，[0] = 主音量。
    volumes: [f32; CATEGORIES],
    music: Option<Music>,
}

impl Mixer {
    fn stop_where(&mut self, category: Option<usize>, name: Option<&str>) {
        self.voices.retain_mut(|v| {
            let hit = v.p.fits(category, name);
            v.hushed |= hit;
            !hit || v.held
        });
    }
}

pub struct Audio {
    _stream: cpal::Stream,
    mixer: Arc<Mutex<Mixer>>,
    out_rate: u32,
}

impl Audio {
    /// 所有输出设备的名字。
    pub fn devices() -> Vec<String> {
        cpal::default_host().output_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default()
    }

    /// 打开输出设备；name = None 或找不到时用系统默认。
    pub fn new(name: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let named = name.and_then(|n| host.output_devices().ok()?.find(|d| d.name().is_ok_and(|x| x == n)));
        let dev = named.or_else(|| host.default_output_device()).ok_or("没有声音输出设备")?;
        let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
        let out_rate = cfg.sample_rate().0;
        let channels = cfg.channels() as usize;
        let mixer = Arc::new(Mutex::new(Mixer { volumes: [1.0; CATEGORIES], right: Vec3::X, ..Default::default() }));
        let m2 = mixer.clone();
        let config: cpal::StreamConfig = cfg.clone().into();
        let err = |e| eprintln!("声音输出出错：{e}");
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_output_stream(&config, move |data: &mut [f32], _| fill(&m2, data, channels, out_rate), err, None),
            cpal::SampleFormat::I16 => {
                let mut tmp = Vec::new();
                dev.build_output_stream(
                    &config,
                    move |data: &mut [i16], _| {
                        tmp.resize(data.len(), 0.0);
                        fill(&m2, &mut tmp, channels, out_rate);
                        for (d, s) in data.iter_mut().zip(&tmp) {
                            *d = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                        }
                    },
                    err,
                    None,
                )
            }
            f => return Err(format!("不支持的输出格式 {f:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, mixer, out_rate })
    }

    pub fn play(&self, p: Play) {
        if let Ok(mut m) = self.mixer.lock() {
            if m.voices.len() < 247 {
                m.voices.push(Voice { p, cursor: 0.0, key: 0, held: false, hushed: false, looping: false, last: None });
            }
        }
    }

    /// 循环播放（鞘翅的风声、蜜蜂嗡嗡）：同一个编号再调就只改音量、音调、位置。list 里没有的停掉。
    pub fn hold(&self, list: Vec<(u64, Play)>) {
        let Ok(mut m) = self.mixer.lock() else { return };
        m.voices.retain(|v| !v.held || list.iter().any(|l| l.0 == v.key));
        for (key, p) in list {
            match m.voices.iter_mut().find(|v| v.held && v.key == key) {
                Some(v) => v.p = p,
                None => m.voices.push(Voice { p, cursor: 0.0, key, held: true, hushed: false, looping: true, last: None }),
            }
        }
    }

    /// 起一个带编号的声音（换掉同编号的）；之后用 update 改位置音量、stop 停、playing 看放完没有。
    pub fn start(&self, key: u64, p: Play, looping: bool) {
        let Ok(mut m) = self.mixer.lock() else { return };
        m.voices.retain(|v| v.held || v.key != key);
        m.voices.push(Voice { p, cursor: 0.0, key, held: false, hushed: false, looping, last: None });
    }

    /// 流：往同编号的声音后面接样本（没有就新起一个，模板 p 的 clip 不用）。放空了就自己没了，再接就从头起。
    pub fn append(&self, key: u64, p: Play, samples: &[f32]) {
        let Ok(mut m) = self.mixer.lock() else { return };
        match m.voices.iter_mut().find(|v| !v.held && v.key == key) {
            Some(v) => {
                let start = (v.cursor as usize).min(v.p.clip.len());
                let mut c = Vec::with_capacity(v.p.clip.len() - start + samples.len());
                c.extend_from_slice(&v.p.clip[start..]);
                c.extend_from_slice(samples);
                v.cursor -= start as f64;
                v.p = Play { clip: Arc::new(c), ..p };
            }
            None => m.voices.push(Voice { p: Play { clip: Arc::new(samples.to_vec()), ..p }, cursor: 0.0, key, held: false, hushed: false, looping: false, last: None }),
        }
    }

    pub fn update(&self, key: u64, pos: Option<Vec3>, volume: f32, attenuation: f32) {
        let Ok(mut m) = self.mixer.lock() else { return };
        if let Some(v) = m.voices.iter_mut().find(|v| !v.held && v.key == key) {
            (v.p.pos, v.p.volume, v.p.attenuation) = (pos, volume, attenuation);
        }
    }

    pub fn stop(&self, key: u64) {
        if let Ok(mut m) = self.mixer.lock() {
            m.voices.retain(|v| v.held || v.key != key);
        }
    }

    /// 停掉这一类的、这个名字的（没写的不限），不管有没有编号。还在每刻重报的循环声音（[`Self::hold`]）不出声，直到不再报它。
    pub fn stop_where(&self, category: Option<usize>, name: Option<&str>) {
        if let Ok(mut m) = self.mixer.lock() {
            m.stop_where(category, name);
        }
    }

    pub fn playing(&self, key: u64) -> bool {
        self.mixer.lock().is_ok_and(|m| m.voices.iter().any(|v| !v.held && v.key == key))
    }

    pub fn set_volumes(&self, v: [f32; CATEGORIES]) {
        if let Ok(mut m) = self.mixer.lock() {
            m.volumes = v;
        }
    }

    /// 停掉所有音效（退出世界时；音乐不动）。
    pub fn stop_voices(&self) {
        if let Ok(mut m) = self.mixer.lock() {
            m.voices.clear();
        }
    }

    /// 放一首音乐（换掉正在放的）。
    pub fn play_music(&self, bytes: Vec<u8>, volume: f32, category: usize) {
        self.stop_music();
        let shared = Arc::new(MusicShared::default());
        let s = shared.clone();
        let spawned = std::thread::Builder::new().name("music".into()).spawn(move || {
            let r = decode(bytes, "ogg", |rate, ch, samples| {
                loop {
                    if s.stop.load(Ordering::Relaxed) {
                        return false;
                    }
                    let Ok(mut b) = s.buf.lock() else { return false };
                    if b.1.len() < rate as usize * 2 {
                        b.0 = rate;
                        b.1.extend(samples.chunks(ch).map(|f| [f[0], f[if ch > 1 { 1 } else { 0 }]]));
                        return true;
                    }
                    drop(b);
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            });
            if let Err(e) = r {
                eprintln!("音乐解码失败：{e}");
            }
            s.done.store(true, Ordering::Release);
        });
        if spawned.is_ok()
            && let Ok(mut m) = self.mixer.lock()
        {
            m.music = Some(Music { shared, frac: 0.0, volume, category });
        }
    }

    pub fn stop_music(&self) {
        if let Ok(mut m) = self.mixer.lock()
            && let Some(x) = m.music.take()
        {
            x.shared.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn music_playing(&self) -> bool {
        self.mixer.lock().is_ok_and(|m| m.music.is_some())
    }

    /// 听者位置和朝向（右方向）。
    pub fn set_listener(&self, pos: Vec3, right: Vec3) {
        if let Ok(mut m) = self.mixer.lock() {
            m.listener = pos;
            m.right = right.normalize_or(Vec3::X);
        }
    }

    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }
}

fn fill(m: &Arc<Mutex<Mixer>>, data: &mut [f32], channels: usize, out_rate: u32) {
    data.fill(0.0);
    let Ok(mut m) = m.lock() else { return };
    let (listener, right, volumes) = (m.listener, m.right, m.volumes);
    let frames = data.len() / channels.max(1);
    let gain = |c: usize| if c == 0 { volumes[0] } else { volumes[0] * volumes[c.min(CATEGORIES - 1)] };
    fill_music(&mut m.music, data, channels, out_rate, gain);
    m.voices.retain_mut(|v| {
        if v.hushed {
            return true;
        }
        // 模组能给出不是数的音量、音调、位置：放了会让整个输出都变成 NaN，还永远放不完
        if !v.p.volume.is_finite() || !v.p.pitch.is_finite() || v.p.pos.is_some_and(|p| !p.is_finite()) {
            return false;
        }
        let (mut gl, mut gr) = (v.p.volume, v.p.volume);
        if let Some(pos) = v.p.pos {
            let d = pos - listener;
            let dist = d.length();
            let g = (1.0 - dist / v.p.attenuation.max(0.001)).clamp(0.0, 1.0);
            let pan = if dist > 1e-4 { d.dot(right) / dist } else { 0.0 };
            let a = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            gl *= g * a.cos() * std::f32::consts::SQRT_2;
            gr *= g * a.sin() * std::f32::consts::SQRT_2;
            gl = gl.min(v.p.volume);
            gr = gr.min(v.p.volume);
        }
        let master = gain(v.p.category);
        let step = v.p.rate as f64 / out_rate as f64 * v.p.pitch as f64;
        let s = &v.p.clip;
        let [l0, r0] = v.last.replace([gl, gr]).unwrap_or([gl, gr]);
        for f in 0..frames {
            let mut i = v.cursor as usize;
            if i + 1 >= s.len() {
                if !v.looping || s.len() < 2 {
                    return false;
                }
                v.cursor %= (s.len() - 1) as f64;
                i = v.cursor as usize;
            }
            let k = f as f32 / frames as f32;
            let (gl, gr) = (l0 + (gl - l0) * k, r0 + (gr - r0) * k);
            let t = (v.cursor - i as f64) as f32;
            let x = (s[i] * (1.0 - t) + s[i + 1] * t) * master;
            if channels >= 2 {
                data[f * channels] += x * gl;
                data[f * channels + 1] += x * gr;
            } else {
                data[f * channels] += x * (gl + gr) * 0.5;
            }
            v.cursor += step;
        }
        true
    });
}

fn fill_music(music: &mut Option<Music>, data: &mut [f32], channels: usize, out_rate: u32, gain: impl Fn(usize) -> f32) {
    let Some(x) = music else { return };
    let g = gain(x.category) * x.volume;
    let mut end = false;
    if let Ok(mut b) = x.shared.buf.lock() {
        let step = b.0 as f64 / out_rate as f64;
        for f in data.chunks_mut(channels.max(1)) {
            let (Some(&p), Some(&q)) = (b.1.front(), b.1.get(1)) else {
                end = x.shared.done.load(Ordering::Acquire);
                break;
            };
            let t = x.frac as f32;
            let s = [(p[0] * (1.0 - t) + q[0] * t) * g, (p[1] * (1.0 - t) + q[1] * t) * g];
            if channels >= 2 {
                f[0] += s[0];
                f[1] += s[1];
            } else {
                f[0] += (s[0] + s[1]) * 0.5;
            }
            x.frac += step;
            while x.frac >= 1.0 && b.1.len() > 1 {
                b.1.pop_front();
                x.frac -= 1.0;
            }
        }
    }
    if end {
        *music = None;
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop_music();
    }
}

#[cfg(test)]
mod stop_tests;
