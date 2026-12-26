//! UUID、玩家档案和离线 UUID（照 `net/minecraft/core/UUIDUtil.java`）。

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Uuid(pub u128);

impl Uuid {
    /// 照 `java.util.UUID.nameUUIDFromBytes`：MD5，版本号 3。
    pub fn name_from_bytes(name: &[u8]) -> Uuid {
        let mut h = md5(name);
        h[6] = h[6] & 0x0f | 0x30;
        h[8] = h[8] & 0x3f | 0x80;
        Uuid(u128::from_be_bytes(h))
    }

    /// 离线模式下由名字算出的 UUID，照 `UUIDUtil.createOfflinePlayerUUID`。
    pub fn offline_player(name: &str) -> Uuid {
        Uuid::name_from_bytes(format!("OfflinePlayer:{name}").as_bytes())
    }
}

/// 照 `java.util.UUID.fromString` 的写法：五段十六进制，8-4-4-4-12 位。
impl std::str::FromStr for Uuid {
    type Err = String;

    fn from_str(s: &str) -> Result<Uuid, String> {
        let bad = || format!("不是 UUID：{s}");
        let mut n = 0u128;
        let mut parts = s.split('-');
        for len in [8, 4, 4, 4, 12] {
            let p = parts.next().filter(|p| p.len() == len && p.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(bad)?;
            n = n << (len * 4) | u128::from_str_radix(p, 16).map_err(|_| bad())?;
        }
        if parts.next().is_some() { Err(bad()) } else { Ok(Uuid(n)) }
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = format!("{:032x}", self.0);
        write!(f, "{}-{}-{}-{}-{}", &s[..8], &s[8..12], &s[12..16], &s[16..20], &s[20..])
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Uuid({self})")
    }
}

/// 玩家档案。
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct GameProfile {
    pub id: Uuid,
    pub name: String,
    /// 账号服务器给的，皮肤在 `textures` 里。离线模式没有。
    pub properties: Vec<Property>,
}

/// 档案的一个属性，照 authlib 的 `Property`。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Property {
    pub name: String,
    pub value: String,
    /// 账号服务器的签名，Base64。
    pub signature: Option<String>,
}

impl GameProfile {
    /// 照 `UUIDUtil.createOfflineProfile`。
    pub fn offline(name: &str) -> GameProfile {
        GameProfile { id: Uuid::offline_player(name), name: name.to_owned(), properties: Vec::new() }
    }
}

/// RFC 1321。只用来从名字算 UUID，不用于安全。
fn md5(data: &[u8]) -> [u8; 16] {
    const SHIFT: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&(data.len() as u64).wrapping_mul(8).to_le_bytes());

    let mut state = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in msg.chunks_exact(64) {
        let word = |i: usize| u32::from_le_bytes(block[i * 4..i * 4 + 4].try_into().expect("正好 4 字节"));
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), 7 * i % 16),
            };
            let k = (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let sum = a.wrapping_add(f).wrapping_add(k).wrapping_add(word(g));
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(sum.rotate_left(SHIFT[i / 16][i % 4]));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    let mut out = [0; 16];
    for (o, s) in out.chunks_exact_mut(4).zip(state) {
        o.copy_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 1321 附录 A.5 的对照值；80 个字符的那条跨两块。
    #[test]
    fn md5_reference_vectors() {
        let hex = |s: &str| md5(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(&"1234567890".repeat(8)), "57edf4a22be3c955ac49da2e2107b67a");
    }

    #[test]
    fn version_and_variant() {
        let id = Uuid::offline_player("someone").0;
        assert_eq!(id >> 76 & 0xf, 3);
        assert_eq!(id >> 62 & 0b11, 0b10);
    }

    #[test]
    fn parses_what_it_prints() {
        let id = Uuid::offline_player("Alice");
        assert_eq!(id.to_string().parse(), Ok(id));
        for bad in ["", "x", "0-0-0-0-0", &id.to_string()[1..], &format!("{id}-0"), &id.to_string().replace('-', "+")] {
            assert!(bad.parse::<Uuid>().is_err(), "{bad}");
        }
    }
}
