//! 把决定生成结果的源码和数据算成一个数（openspec 变更 gen-handshake，design.md D1），联机两端拿它认引擎是不是一样。

use std::path::Path;

const DIRS: [&str; 4] = ["../levelgen/src", "../structure/src", "src", "data"];

/// FNV-1a，128 位。`\r` 不算：检出时换行方式不同，编出来的程序是一样的。
struct Hash(u128);

impl Hash {
    fn add(&mut self, bytes: &[u8]) {
        for &b in bytes.iter().filter(|b| **b != b'\r') {
            self.0 = (self.0 ^ b as u128).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
        }
        // 隔开前后两段
        self.0 = (self.0 ^ 0x100).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    }
}

fn walk(dir: &Path, name: &str, hash: &mut Hash) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("读不了 {}：{e}", dir.display())).map(|e| e.unwrap()).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = format!("{name}/{}", e.file_name().to_string_lossy());
        if e.file_type().unwrap().is_dir() {
            walk(&e.path(), &name, hash);
        } else {
            hash.add(name.as_bytes());
            hash.add(&std::fs::read(e.path()).unwrap_or_else(|err| panic!("读不了 {}：{err}", e.path().display())));
        }
    }
}

fn main() {
    let mut hash = Hash(0x6C62_272E_07BB_0142_62B8_2175_6295_C58D);
    for dir in DIRS {
        println!("cargo:rerun-if-changed={dir}");
        walk(Path::new(dir), dir, &mut hash);
    }
    println!("cargo:rustc-env=RMC_GENERATOR_ENGINE={:032x}", hash.0);
}
