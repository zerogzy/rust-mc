//! 文件放在哪。和从哪个目录启动无关，都按编译时的源码位置算：
//! - 源码里带的数据（着色器、规则）在 `engine\`；
//! - 游戏自己写的东西（存档、存档备份、设置、光影预设、截图、跑分）在 `MC-从零重写\运行\`，不和源码混在一起。

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// `engine\`（本 crate 在 `engine\crates\client`）。
static ENGINE: LazyLock<PathBuf> = LazyLock::new(|| Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("engine 目录").to_path_buf());

/// `MC-从零重写\运行\`，没有就建。
static RUN: LazyLock<PathBuf> = LazyLock::new(|| {
    let d = ENGINE.parent().expect("项目根目录").join("运行");
    let _ = std::fs::create_dir_all(&d);
    d
});

/// 着色器（光影模块热重载从这里读，原版天空贴图也提取到这里的 `vanilla\`）。
pub fn shaders() -> PathBuf {
    ENGINE.join("shaders")
}

/// 规则（InControl）：`engine\规则\*.json`。
pub fn rules() -> PathBuf {
    ENGINE.join("规则")
}

/// 存档：`运行\saves\<世界名>\`。
pub fn saves() -> PathBuf {
    RUN.join("saves")
}

/// 存档备份：`运行\backups\`。
pub fn backups() -> PathBuf {
    RUN.join("backups")
}

/// 设置：`运行\options.json`。
pub fn options() -> PathBuf {
    RUN.join("options.json")
}

/// 光影预设：`运行\presets\*.json`（“上次”退出时自动存）。
pub fn presets() -> PathBuf {
    RUN.join("presets")
}

/// 截图：`运行\screenshots\`。
pub fn screenshots() -> PathBuf {
    RUN.join("screenshots")
}

/// 跑分报告：`运行\bench-results\`。
pub fn bench() -> PathBuf {
    RUN.join("bench-results")
}
