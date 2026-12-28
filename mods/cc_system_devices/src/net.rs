//! 电脑在网络上怎么走：客户端发 [`Ask`]（对开着的那台做了什么），服务端用 [`Tell`] 回：打开哪台、屏幕、口袋电脑亮不亮、声音。
//!
//! 屏幕和声音按字节写；单人时这些值不编码，直接递过去。

use computer::term::DEFAULT_PALETTE;
use computer::{Kind, Out, Term};
use modapi::DVec3;
use modapi::client::actions::StreamAt;
use modapi::payload::{CodecError, Reader, Writer};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::dfpwm;
use crate::input::CcInput;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// 对开着的 `id` 号做的。
    Input { id: u32, input: CcInput },
    /// 关了界面。
    Close,
    /// 截图自测摆东西；编不进网络包，只有单人时走得通。
    #[serde(skip)]
    Test(String),
}

#[derive(Clone, Debug)]
pub enum Tell {
    Open { id: u32, pocket: bool },
    Close,
    Screen(ScreenDown),
    /// 身上的口袋电脑的样子：编号 → 0 关着、1 开着、2 光标在闪。
    Looks(Vec<(u32, u8)>),
    /// `audio.play` 的 mp3 的一块，`last` 到齐了就放。
    Mp3 { key: u64, looping: bool, last: bool, at: StreamAt, bytes: Vec<u8> },
    /// `speaker.playAudio` 的样本，48 kHz。
    Pcm { key: u64, at: StreamAt, samples: Arc<Vec<i8>> },
    Move { key: u64, at: StreamAt },
    Stop { key: u64 },
}

pub fn write_ask(o: &mut Writer, v: &Ask) -> Result<(), CodecError> {
    o.write_byte_array(&serde_json::to_vec(v).map_err(|e| CodecError::new(e.to_string()))?)
}

pub fn read_ask(i: &mut Reader) -> Result<Ask, CodecError> {
    serde_json::from_slice(i.read_byte_array()?).map_err(|e| CodecError::new(e.to_string()))
}

fn write_at(o: &mut Writer, at: &StreamAt) {
    o.write_bool(at.pos.is_some());
    at.pos.iter().flat_map(|p| p.to_array()).for_each(|v| o.write_bytes(&v.to_be_bytes()));
    [at.volume, at.attenuation].iter().for_each(|v| o.write_bytes(&v.to_be_bytes()));
}

fn read_at(i: &mut Reader) -> Result<StreamAt, CodecError> {
    let bad = || CodecError::new("声音的位置不对".to_string());
    let mut pos = None;
    if i.read_bool()? {
        let mut p = [0.0; 3];
        for v in &mut p {
            *v = f64::from_be_bytes(i.read_bytes(8)?.try_into().map_err(|_| bad())?);
        }
        pos = Some(DVec3::from(p));
    }
    let mut v = [0.0; 2];
    for v in &mut v {
        *v = f32::from_be_bytes(i.read_bytes(4)?.try_into().map_err(|_| bad())?);
    }
    if !pos.is_none_or(|p| p.is_finite()) || !v.iter().all(|v| v.is_finite()) {
        return Err(bad());
    }
    Ok(StreamAt { pos, volume: v[0], attenuation: v[1] })
}

pub fn write_tell(o: &mut Writer, v: &Tell) -> Result<(), CodecError> {
    match v {
        Tell::Open { id, pocket } => {
            o.write_var_int(0);
            o.write_var_int(*id as i32);
            o.write_bool(*pocket);
        }
        Tell::Close => o.write_var_int(1),
        Tell::Screen(s) => {
            o.write_var_int(2);
            s.write(o)?;
        }
        Tell::Looks(l) => {
            o.write_var_int(3);
            o.write_count(l.len())?;
            for (id, look) in l {
                o.write_var_int(*id as i32);
                o.write_var_int(*look as i32);
            }
        }
        Tell::Mp3 { key, looping, last, at, bytes } => {
            o.write_var_int(4);
            o.write_var_long(*key as i64);
            o.write_bool(*looping);
            o.write_bool(*last);
            write_at(o, at);
            o.write_byte_array(bytes)?;
        }
        Tell::Pcm { key, at, samples } => {
            o.write_var_int(5);
            o.write_var_long(*key as i64);
            write_at(o, at);
            o.write_byte_array(&dfpwm::encode(samples))?;
        }
        Tell::Move { key, at } => {
            o.write_var_int(6);
            o.write_var_long(*key as i64);
            write_at(o, at);
        }
        Tell::Stop { key } => {
            o.write_var_int(7);
            o.write_var_long(*key as i64);
        }
    }
    Ok(())
}

pub fn read_tell(i: &mut Reader) -> Result<Tell, CodecError> {
    Ok(match i.read_var_int()? {
        0 => Tell::Open { id: i.read_var_int()? as u32, pocket: i.read_bool()? },
        1 => Tell::Close,
        2 => Tell::Screen(ScreenDown::read(i)?),
        3 => {
            let n = i.read_count()?;
            let mut l = Vec::new();
            for _ in 0..n {
                l.push((i.read_var_int()? as u32, i.read_var_int()? as u8));
            }
            Tell::Looks(l)
        }
        4 => Tell::Mp3 { key: i.read_var_long()? as u64, looping: i.read_bool()?, last: i.read_bool()?, at: read_at(i)?, bytes: i.read_byte_array()?.to_vec() },
        5 => Tell::Pcm { key: i.read_var_long()? as u64, at: read_at(i)?, samples: Arc::new(dfpwm::decode(i.read_byte_array()?)) },
        6 => Tell::Move { key: i.read_var_long()? as u64, at: read_at(i)? },
        7 => Tell::Stop { key: i.read_var_long()? as u64 },
        n => return Err(CodecError::new(format!("电脑的消息没有第 {n} 种"))),
    })
}

/// 一行、一列最多几格。
const MAX_SIDE: usize = 256;
/// 一个动态字形最多几个字节。
const MAX_GLYPH: usize = 64;

/// 编号，那台现在的样子（只有屏幕和开没开）。
#[derive(Clone, Debug)]
pub struct ScreenDown {
    pub id: u32,
    pub out: Out,
}

impl ScreenDown {
    pub fn write(&self, o: &mut Writer) -> Result<(), CodecError> {
        let t = &self.out.term;
        o.write_var_int(self.id as i32);
        o.write_bool(self.out.kind == Kind::Pocket);
        o.write_bool(self.out.on);
        o.write_var_long(self.out.version as i64);
        for n in [t.w as i32, t.h as i32, t.cx, t.cy] {
            o.write_var_int(n);
        }
        o.write_bool(t.blink);
        for part in [&[t.fg, t.bg][..], &t.text, &t.fgs, &t.bgs] {
            o.write_byte_array(part)?;
        }
        let custom = t.palette != DEFAULT_PALETTE.map(computer::term::rgb);
        o.write_bool(custom);
        if custom {
            t.palette.iter().flatten().for_each(|c| o.write_bytes(&c.to_be_bytes()));
        }
        o.write_count(self.out.glyphs.len())?;
        for (code, text) in &self.out.glyphs {
            o.write_byte_array(&[*code])?;
            o.write_utf_max(text, MAX_GLYPH)?;
        }
        Ok(())
    }

    pub fn read(i: &mut Reader) -> Result<Self, CodecError> {
        let bad = |why: &str| CodecError::new(format!("电脑的屏幕：{why}"));
        let id = i.read_var_int()? as u32;
        let kind = if i.read_bool()? { Kind::Pocket } else { Kind::Computer };
        let on = i.read_bool()?;
        let version = i.read_var_long()? as u64;
        let [w, h] = [i.read_var_int()?, i.read_var_int()?].map(|n| usize::try_from(n).ok().filter(|n| (1..=MAX_SIDE).contains(n)));
        let (Some(w), Some(h)) = (w, h) else { return Err(bad("大小不对")) };
        let mut term = Term::new(w, h);
        (term.cx, term.cy, term.blink) = (i.read_var_int()?, i.read_var_int()?, i.read_bool()?);
        let mut part = |n: usize| i.read_byte_array_max(n).and_then(|b| if b.len() == n { Ok(b.to_vec()) } else { Err(bad("长短不对")) });
        let pen = part(2)?;
        if pen.iter().any(|c| *c > 15) {
            return Err(bad("没有这种颜色"));
        }
        (term.fg, term.bg) = (pen[0], pen[1]);
        (term.text, term.fgs, term.bgs) = (part(w * h)?, part(w * h)?, part(w * h)?);
        if i.read_bool()? {
            for c in term.palette.iter_mut().flatten() {
                *c = f64::from_be_bytes(i.read_bytes(8)?.try_into().map_err(|_| bad("调色板不对"))?);
                if !c.is_finite() {
                    return Err(bad("调色板不对"));
                }
            }
        }
        let n = i.read_count()?;
        let mut glyphs = Vec::new();
        for _ in 0..n {
            let code = i.read_byte_array_max(1)?.first().copied().ok_or_else(|| bad("字形没有编号"))?;
            glyphs.push((code, i.read_utf_max(MAX_GLYPH)?));
        }
        let out = Out {
            kind,
            on,
            term,
            version,
            glyphs,
            label: None,
            rs: [0; 6],
            bundled: [0; 6],
            audio: Vec::new(),
            pcm: Vec::new(),
            pcm_stops: 0,
            audio_volume: 0.0,
            audio_range: 0.0,
        };
        Ok(Self { id, out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(w: usize, h: usize) -> ScreenDown {
        let mut term = Term::new(w, h);
        term.write("hello".as_bytes());
        (term.cx, term.cy, term.blink, term.fg) = (-3, 7, true, 4);
        term.palette[3] = [0.1, 0.2, 0.3];
        let out = Out { kind: Kind::Pocket, on: true, term, version: 1 << 40, label: None, rs: [0; 6], bundled: [0; 6], glyphs: vec![(129, "字".into())], audio: Vec::new(), pcm: Vec::new(), pcm_stops: 0, audio_volume: 0.0, audio_range: 0.0 };
        ScreenDown { id: 70_000, out }
    }

    fn there_and_back(s: &ScreenDown) -> Result<ScreenDown, CodecError> {
        let mut o = Writer::new();
        s.write(&mut o)?;
        let bytes = o.into_vec();
        let mut i = Reader::new(&bytes);
        let back = ScreenDown::read(&mut i)?;
        assert_eq!(i.remaining(), 0, "读完了");
        Ok(back)
    }

    // cc-system-devices / 联机（屏幕跟着服务端那台走）
    #[test]
    fn 屏幕来回一样() {
        let s = screen(26, 20);
        assert_eq!(format!("{:?}", there_and_back(&s).unwrap()), format!("{s:?}"));
    }

    // cc-system-devices / 联机（读不出来的不画）
    #[test]
    fn 大小不对的读不出来() {
        assert!(there_and_back(&screen(MAX_SIDE + 1, 2)).is_err(), "太宽");
        let mut s = screen(26, 20);
        s.out.term.text.pop();
        assert!(there_and_back(&s).is_err(), "少了一个字");
        let mut s = screen(26, 20);
        s.out.term.fg = 16;
        assert!(there_and_back(&s).is_err(), "没有第 16 种颜色");
    }
}
