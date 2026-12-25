//! 翻译结果的磁盘缓存（design.md D8）。

use crate::shaderc::Shaderc;
use crate::{Pack, Translated};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

/// 翻译器改了、同一个包会翻出不同的东西时加一。
const VERSION: u32 = 6;
const MAGIC: &[u8; 8] = b"RMCSP\0\0\x01";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheStatus {
    Hit,
    Miss,
}

/// 先在 `dir` 里找，没有就翻译并存进去。存不进去不算错。一个包一个文件，扩展名 `.rmcsp`。
pub fn translate_cached(pack: &Pack, dir: &Path, shaderc: Option<&Shaderc>) -> (Translated, CacheStatus) {
    let path = dir.join(format!("{}.rmcsp", hex(&key(pack, shaderc))));
    if let Some(t) = std::fs::read(&path).ok().and_then(|b| decode(&b)) {
        return (t, CacheStatus::Hit);
    }
    let t = crate::translate_with(pack, 0, shaderc);
    if let Some(b) = encode(&t) {
        // 先写临时文件再改名，别人不会读到半截。带进程号，两个进程同时写不串
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(dir)?;
            std::fs::File::create(&temp)?.write_all(&b)?;
            std::fs::rename(&temp, &path)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&temp);
        }
    }
    (t, CacheStatus::Miss)
}

/// 影响结果的全部东西：翻译器版本、包的文件、选项、环境宏、用哪个 shaderc。
fn key(pack: &Pack, shaderc: Option<&Shaderc>) -> [u8; 32] {
    let mut h = Sha256::new();
    let mut add = |s: &[u8]| {
        h.update((s.len() as u64).to_le_bytes());
        h.update(s);
    };
    add(&VERSION.to_le_bytes());
    add(&pack.source_hash);
    add(shaderc.map_or(&[][..], |s| s.id.as_bytes()));
    add(&[shaderc.is_some_and(|s| s.every) as u8]);
    for (k, v) in &pack.defines {
        add(k.as_bytes());
        add(v.as_bytes());
    }
    for name in pack.options.defs.keys() {
        add(name.as_bytes());
        add(pack.options.value(name).unwrap_or_default().as_bytes());
    }
    h.finalize().into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// 头、长度、内容、内容的 SHA-256。
fn encode(t: &Translated) -> Option<Vec<u8>> {
    let body = serde_json::to_vec(t).ok()?;
    let mut out = MAGIC.to_vec();
    out.extend((body.len() as u64).to_le_bytes());
    out.extend(&body);
    out.extend(Sha256::digest(&body));
    Some(out)
}

fn decode(b: &[u8]) -> Option<Translated> {
    let b = b.strip_prefix(MAGIC)?;
    let (n, b) = b.split_at_checked(8)?;
    let (body, sum) = b.split_at_checked(usize::try_from(u64::from_le_bytes(n.try_into().ok()?)).ok()?)?;
    if sum != Sha256::digest(body).as_slice() {
        return None;
    }
    serde_json::from_slice(body).ok()
}

/// 存一块别的数据（显卡驱动的管线缓存），带校验；写坏、写一半的读出来是空的。
pub fn store_blob(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let done = std::fs::write(&temp, [Sha256::digest(data).as_slice(), data].concat()).and_then(|()| std::fs::rename(&temp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

pub fn load_blob(path: &Path) -> Vec<u8> {
    let Ok(all) = std::fs::read(path) else { return Vec::new() };
    match all.split_at_checked(32) {
        Some((sum, data)) if sum == Sha256::digest(data).as_slice() => data.to_vec(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_blob_reads_as_empty() {
        let dir = std::env::temp_dir().join(format!("rmc-test-blob-{}", std::process::id()));
        let path = dir.join("a.bin");
        assert!(load_blob(&path).is_empty());
        store_blob(&path, b"hello").unwrap();
        assert_eq!(load_blob(&path), b"hello");
        let mut b = std::fs::read(&path).unwrap();
        *b.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &b).unwrap();
        assert!(load_blob(&path).is_empty());
        std::fs::write(&path, &b[..10]).unwrap();
        assert!(load_blob(&path).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
