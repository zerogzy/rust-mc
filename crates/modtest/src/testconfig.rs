//! 模组配置测试用的临时目录（openspec 变更 mod-config-commands，design.md D10）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// 临时配置目录：`<系统临时目录>/rmc-test-<进程号>-<序号>-config`，drop 时连同里面的文件删掉。
/// 刚建好时目录还不存在（加载配置时自己建）；[`Self::write`] 会建。
pub struct ConfigDir(PathBuf);

impl ConfigDir {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-config", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        Self(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// 写一个文件，内容原样写（换行不转换）。
    pub fn write(&self, name: &str, text: &str) {
        std::fs::create_dir_all(&self.0).expect("建临时配置目录");
        std::fs::write(self.0.join(name), text).expect("写配置文件");
    }

    /// 文件的内容，原样（Windows 上换行是 CRLF）。没有这个文件时 panic，信息里列出目录里有什么。
    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_else(|e| panic!("读 {name}：{e}；目录里有 {:?}", self.files()))
    }

    /// 文件的每一行（不含换行符）。
    pub fn lines(&self, name: &str) -> Vec<String> {
        self.read(name).lines().map(str::to_string).collect()
    }

    /// 目录里的文件名，排好序；目录不存在时是空的。
    pub fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
}

impl Default for ConfigDir {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ConfigDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
