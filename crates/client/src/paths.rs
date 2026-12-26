//! 文件放在哪。和从哪个目录启动无关，都按编译时的源码位置算：
//! - 源码里带的数据（着色器、规则）在仓库根目录的 `shaders\`、`rules\`；
//! - 游戏自己写的东西（存档、存档备份、设置、光影预设、截图、跑分）在 `run\`，不和源码混在一起。

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// 仓库根目录（本 crate 在 `crates\client`）。
static ROOT: LazyLock<PathBuf> = LazyLock::new(|| Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").to_path_buf());

/// `run\`，没有就建。
static RUN: LazyLock<PathBuf> = LazyLock::new(|| {
    let d = ROOT.join("run");
    let _ = std::fs::create_dir_all(&d);
    d
});

/// 仓库根目录。
pub fn root() -> PathBuf {
    ROOT.clone()
}

/// 着色器（光影模块热重载从这里读，原版天空贴图也提取到这里的 `vanilla\`）。
pub fn shaders() -> PathBuf {
    ROOT.join("shaders")
}

/// 规则（InControl）：`rules\*.json`。
pub fn rules() -> PathBuf {
    ROOT.join("rules")
}

/// 模组 jar：`run\mods\*.jar`（自己放进来，不进 git；mod-resources）。不自动建目录，没有就当没有模组 jar。
pub fn mods() -> PathBuf {
    ROOT.join("run").join("mods")
}

/// 模组配置：`run\config\`（不进 git；mod-config-commands）。第一次加载配置时建；命令行 `--config` 能换，见 [`crate::modconfig::dir`]。
pub fn config() -> PathBuf {
    ROOT.join("run").join("config")
}

/// 登录的账号（令牌在里面，不进 git）。
pub fn account() -> PathBuf {
    RUN.join("account.json")
}

/// 服务器列表和认过的证书指纹放的目录（multiplayer-screens）。
pub fn multiplayer() -> PathBuf {
    RUN.clone()
}

/// 下载的皮肤、披风。
pub fn skins() -> PathBuf {
    RUN.join("cache").join("skins")
}

/// 命令行 `--jar` 指定的官方 jar，启动时记一次。
static JAR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

pub fn set_jar(p: Option<PathBuf>) {
    let _ = JAR.set(p);
}

/// 原版 26.3 的官方 jar；本机没有时是 None。
pub fn jar() -> Option<PathBuf> {
    assets::find_jar(JAR.get().and_then(|p| p.as_deref()))
}

static SAVES: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 存档换个地方放（试玩视图用临时目录，不碰用户的存档），启动时设一次。
pub fn set_saves(p: PathBuf) {
    let _ = SAVES.set(p);
}

/// 存档：`run\saves\<世界名>\`。
pub fn saves() -> PathBuf {
    SAVES.get().cloned().unwrap_or_else(|| RUN.join("saves"))
}

/// 存档备份：`run\backups\`。
pub fn backups() -> PathBuf {
    RUN.join("backups")
}

/// 设置：`run\options.json`。
pub fn options() -> PathBuf {
    RUN.join("options.json")
}

/// 光影预设：`run\presets\*.json`（“上次”退出时自动存）。
pub fn presets() -> PathBuf {
    RUN.join("presets")
}

/// 截图：`run\screenshots\`。
pub fn screenshots() -> PathBuf {
    RUN.join("screenshots")
}

/// 命令写的调试文件（`/debug function`、`/perf`）：`run\debug\`。
pub fn debug() -> PathBuf {
    RUN.join("debug")
}

/// 跑分报告：`run\bench-results\`。
pub fn bench() -> PathBuf {
    RUN.join("bench-results")
}
