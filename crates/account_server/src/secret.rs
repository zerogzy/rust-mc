//! 随机数、哈希、密码。

use std::sync::{Condvar, Mutex, OnceLock, PoisonError};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use sha2::{Digest, Sha256};

pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    getrandom::fill(&mut out).expect("系统给不出随机数");
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 新的令牌：32 字节随机数。
pub fn new_token() -> String {
    hex(&random::<32>())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// 随机的无符号 UUID（版本 4）。
pub fn uuid_v4() -> String {
    with_version(random(), 4)
}

/// 原版离线模式从名字算的 UUID（`UUID.nameUUIDFromBytes("OfflinePlayer:" + name)`），无符号。
pub fn uuid_offline(name: &str) -> String {
    with_version(md5(format!("OfflinePlayer:{name}").as_bytes()), 3)
}

fn with_version(mut bytes: [u8; 16], version: u8) -> String {
    bytes[6] = bytes[6] & 0x0f | version << 4;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    hex(&bytes)
}

/// MD5（RFC 1321）。只用来算离线 UUID，不为它加依赖。
fn md5(input: &[u8]) -> [u8; 16] {
    const S: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let k: [u32; 64] = std::array::from_fn(|i| ((i as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32);
    let mut data = input.to_vec();
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend((input.len() as u64 * 8).to_le_bytes());
    let mut state = [0x6745_2301_u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in data.chunks_exact(64) {
        let m: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(block[i * 4..i * 4 + 4].try_into().unwrap()));
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => (b & c | !b & d, i),
                1 => (d & b | !d & c, (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), 7 * i % 16),
            };
            let sum = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(sum.rotate_left(S[i / 16][i % 4]));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    let mut out = [0; 16];
    for (chunk, s) in out.chunks_exact_mut(4).zip(state) {
        chunk.copy_from_slice(&s.to_le_bytes());
    }
    out
}

/// 同时最多算几个密码哈希：一个要 19 MiB 内存，不限的话大量登录请求能把内存吃光。
const HASHING: usize = 4;

static SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(HASHING), Condvar::new());

struct Slot;

impl Slot {
    fn take() -> Slot {
        let free = SLOTS.0.lock().unwrap_or_else(PoisonError::into_inner);
        *SLOTS.1.wait_while(free, |free| *free == 0).unwrap_or_else(PoisonError::into_inner) -= 1;
        Slot
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *SLOTS.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        SLOTS.1.notify_one();
    }
}

/// argon2id，19 MiB、2 轮（`argon2` 的默认值，也是 OWASP 的建议值）。
pub fn hash_password(password: &str) -> String {
    let _slot = Slot::take();
    Argon2::default().hash_password(password.as_bytes()).expect("默认参数算得出来").to_string()
}

/// `hash` 是 `None`（没有这个用户）时也照样算一次，时间上分不出来。
pub fn verify_password(password: &str, hash: Option<&str>) -> bool {
    static NOBODY: OnceLock<String> = OnceLock::new();
    let known = hash.is_some();
    let hash = hash.unwrap_or_else(|| NOBODY.get_or_init(|| hash_password(&new_token())));
    let _slot = Slot::take();
    let same = PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok());
    known && same
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known_answers() {
        // RFC 1321 附录 A.5
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"message digest")), "f96b697d7cb7938d525a2f31aaf161d0");
        assert_eq!(
            hex(&md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890")),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn passwords() {
        let hash = hash_password("correct horse");
        assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"), "{hash}");
        assert!(verify_password("correct horse", Some(&hash)));
        assert!(!verify_password("wrong", Some(&hash)));
        assert!(!verify_password("x", None));
        assert!(!verify_password("x", Some("不是哈希")));
        assert_ne!(hash, hash_password("correct horse"));
    }

    #[test]
    fn uuid_versions() {
        let v4 = uuid_v4();
        assert_eq!(v4.len(), 32);
        assert_eq!(&v4[12..13], "4");
        assert_eq!(uuid_offline("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
    }
}
