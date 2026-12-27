//! CC 电脑的屏幕（openspec 变更 net-computers D2）：开着哪台、手上拿着哪台，就发哪台的。
//! 客户端收到以后放进影子 `Level::cc_seen`。

use crate::action::Page;
use crate::payloads;
use computer::term::DEFAULT_PALETTE;
use computer::{Kind, Out, Term};
use game::Game;
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf};
use sim::uses::Menu;
use std::collections::BTreeMap;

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
    pub fn write(&self, o: &mut FriendlyByteBuf) -> Result<(), CodecError> {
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

    pub fn read(i: &mut ByteReader) -> Result<Self, CodecError> {
        let bad = |why: &str| CodecError(format!("电脑的屏幕：{why}"));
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

/// 发过的：哪台，第几版屏幕，开没开。
#[derive(Default)]
pub struct Seen(BTreeMap<u32, (u64, bool)>);

/// 手上拿着的口袋电脑。
pub fn held(inv: &game::inventory::Inventory) -> impl Iterator<Item = u32> {
    [inv.items[inv.selected], inv.offhand].into_iter().flatten().filter(|s| s.name() == "system_pocket_computer").filter_map(|s| sim::tech::cc::item_state(&s).0)
}

impl Seen {
    /// 收的人换在上面时调。
    pub fn send(&mut self, game: &Game, page: Option<&Page>, to: &ConnectionHandle) {
        let Some(cc) = game.lv.cc.as_ref() else { return };
        let open = page.and_then(|p| if let Menu::Cc(_, id) = p.menu { Some(id) } else { None });
        let ids: Vec<u32> = open.into_iter().chain(held(&game.inv)).collect();
        self.0.retain(|id, _| ids.contains(id));
        for id in ids {
            let out = {
                let all = cc.host.shared.lock().unwrap_or_else(|e| e.into_inner());
                let Some(o) = all.computers.get(&id) else { continue };
                let now = (o.version, o.on);
                if self.0.insert(id, now) == Some(now) {
                    continue;
                }
                // 声音、红石不发，不拷
                Out { term: o.term.clone(), glyphs: o.glyphs.clone(), audio: Vec::new(), pcm: Vec::new(), label: None, ..*o }
            };
            payloads::send_screen(to, ScreenDown { id, out });
        }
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
        let mut o = FriendlyByteBuf::new();
        s.write(&mut o)?;
        let bytes = o.into_vec();
        let mut i = ByteReader::new(&bytes);
        let back = ScreenDown::read(&mut i)?;
        assert_eq!(i.remaining(), 0, "读完了");
        Ok(back)
    }

    // net-computers /CC 电脑（屏幕跟着服务端那台走）
    #[test]
    fn 屏幕来回一样() {
        let s = screen(26, 20);
        assert_eq!(format!("{:?}", there_and_back(&s).unwrap()), format!("{s:?}"));
    }

    // net-computers /CC 电脑（读不出来的不画）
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
