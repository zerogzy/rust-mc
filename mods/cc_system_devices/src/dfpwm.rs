//! 扬声器的样本在网上用 DFPWM1a 压成一位一个（照 CC: Tweaked 的 `DfpwmEncoder`、`DfpwmStream`）：48 kHz 是每秒 6 KB。
//! 每一段单独编：开头写上第一个样本，解的人从它开始，段和段之间不用记状态。

const PREC: i32 = 10;
const LOW_PASS: i32 = 140;

#[derive(Default)]
struct State {
    charge: i32,
    strength: i32,
    last: bool,
}

impl State {
    /// 走一位，返回走之前的电荷和这一位跟上一位一不一样。
    fn step(&mut self, bit: bool) -> (i32, bool) {
        let target = if bit { 127 } else { -128 };
        let mut next = self.charge + ((self.strength * (target - self.charge) + (1 << (PREC - 1))) >> PREC);
        if next == self.charge && next != target {
            next += if bit { 1 } else { -1 };
        }
        let same = bit == self.last;
        let z = if same { (1 << PREC) - 1 } else { 0 };
        if self.strength != z {
            self.strength += if same { 1 } else { -1 };
        }
        self.strength = self.strength.max(2 << (PREC - 8));
        let was = std::mem::replace(&mut self.charge, next);
        self.last = bit;
        (was, same)
    }
}

/// 第一个字节是开头的电荷，后面八个样本一个字节，不够的补最后那个。
pub fn encode(samples: &[i8]) -> Vec<u8> {
    let Some((&first, &last)) = samples.first().zip(samples.last()) else { return Vec::new() };
    let mut s = State { charge: first as i32, ..Default::default() };
    let mut out = Vec::with_capacity(1 + samples.len().div_ceil(8));
    out.push(first as u8);
    for c in samples.chunks(8) {
        let mut byte = 0u8;
        for i in 0..8 {
            let level = *c.get(i).unwrap_or(&last) as i32;
            let bit = level > s.charge || level == s.charge && s.charge == 127;
            s.step(bit);
            byte = byte >> 1 | (bit as u8) << 7;
        }
        out.push(byte);
    }
    out
}

pub fn decode(bytes: &[u8]) -> Vec<i8> {
    let Some((&first, rest)) = bytes.split_first() else { return Vec::new() };
    let mut s = State { charge: first as i8 as i32, ..Default::default() };
    let mut low = s.charge;
    let mut out = Vec::with_capacity(rest.len() * 8);
    for b in rest {
        for i in 0..8 {
            let (was, same) = s.step(b >> i & 1 == 1);
            // 反抖动，再过低通
            let to = if same { s.charge } else { (s.charge + was + 1) / 2 };
            low += ((to - low) * LOW_PASS + 0x80) >> 8;
            out.push(low.clamp(-128, 127) as i8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // cc-system-devices / 声音 / 压过再解开差不多
    #[test]
    fn 正弦来回差不多() {
        let wave: Vec<i8> = (0..4800).map(|i| ((i as f64 / 48000.0 * std::f64::consts::TAU * 440.0).sin() * 100.0) as i8).collect();
        let bytes = encode(&wave);
        assert_eq!(bytes.len(), 601);
        let back = decode(&bytes);
        assert_eq!(back.len(), wave.len());
        // 头几个周期强度还没上来
        let off: f64 = wave.iter().zip(&back).skip(1000).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / 3800.0;
        assert!(off < 25.0, "平均差 {off}");
        assert!(back.iter().skip(1000).any(|v| *v > 60) && back.iter().skip(1000).any(|v| *v < -60), "振幅还在");
        assert!(decode(&encode(&[])).is_empty());
    }
}
