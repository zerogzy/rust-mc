//! 模组 jar（兼容桥第 1 层，openspec 变更 mod-registry，design.md D9，`specs/mod-resources`）。
//!
//! - [`Jars::scan`] 扫一个目录里的 `*.jar`：读 `META-INF/neoforge.mods.toml` 的 `[[mods]]` 下的 `modId`、`version`。
//!   不是 zip、没有 `neoforge.mods.toml` 的跳过并写警告；两个 jar 声明同一个 modId 时返回错误（报错里有两个文件名）。
//! - jar 只读 zip 的目录，用到哪个条目解压哪个，不整个读进内存。
//! - 命名空间就是 modId：`<ns>:<路径>` 的资源到 modId 为 `<ns>` 的 jar 里找。模组 jar 里 `assets/minecraft/` 下的文件不读
//!   （Non-Goals），[`Jars::read`] 对 `minecraft` 命名空间总是 None。
//! - 游戏启动时最先建一份装进全局（[`install`]，只能一次），之后用 [`get`] 取；没装过时 [`get`] 是空的。测试用
//!   `rmc-test-*` 临时目录建自己的，不装全局。
//! - 警告都走 `world::log::warn`（测试用 `world::log::Capture` 收）。

use std::path::{Path, PathBuf};

/// 一个模组 jar。
pub struct ModJar {
    /// 文件名（`mcw-windows-2.4.3-mc26.3neoforge.jar`），报错和警告里用。
    pub file_name: String,
    pub path: PathBuf,
    /// `[[mods]]` 下第一个 `modId`。
    pub mod_id: String,
    /// `[[mods]]` 下第一个 `version`。
    pub version: String,
}

impl ModJar {
    /// 读 jar 里的条目 `name`（相对 jar 根目录，例如 `assets/mcwwindows/blockstates/oak_window.json`）；没有这个条目是 None。
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let _ = name;
        todo!("任务 11.3")
    }

    /// jar 里以 `prefix` 开头的全部条目名（不含目录本身），按名字排序。
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let _ = prefix;
        todo!("任务 11.3")
    }
}

/// 一个目录里认出来的模组 jar，按文件名排序。
#[derive(Default)]
pub struct Jars {
    pub jars: Vec<ModJar>,
}

impl Jars {
    /// 没有 jar。
    pub fn empty() -> Self {
        Self::default()
    }

    /// 扫目录 `dir` 里的 `*.jar`（不进子目录）。目录不存在时当作空目录。坏 jar 跳过并写一条含文件名的警告；
    /// 两个 jar 的 modId 相同时返回错误，报错里含有两个文件名（NeoForge 对重复模组的处理）。
    pub fn scan(dir: &Path) -> Result<Self, String> {
        let _ = dir;
        todo!("任务 11.3")
    }

    /// modId 为 `id` 的 jar。
    pub fn by_mod(&self, id: &str) -> Option<&ModJar> {
        let _ = id;
        todo!("任务 11.3")
    }

    /// 读命名空间 `ns` 的资源：到 modId 为 `ns` 的 jar 里读条目 `name`（相对 jar 根目录）。`ns` 是 `minecraft`、
    /// 或者没有这个模组的 jar 时是 None。
    pub fn read(&self, ns: &str, name: &str) -> Option<Vec<u8>> {
        let _ = (ns, name);
        todo!("任务 11.3")
    }

    /// 所有 jar 里 `data/<任意命名空间>/<dir>/` 下的 `.json` 文件，按 jar 的顺序、jar 里按名字排：
    /// (命名空间, `dir` 下面去掉 `.json` 的相对路径, 来自哪个 jar 的文件名, 内容)。例如 `dir` 是 `tags/block` 时，
    /// `data/minecraft/tags/block/mineable/axe.json` 是 (`minecraft`, `mineable/axe`, …)。数据文件不分是不是 `minecraft`
    /// 命名空间都读（只有 `assets/minecraft/` 不读）。
    pub fn data_files(&self, dir: &str) -> Vec<DataFile> {
        let _ = dir;
        todo!("任务 11.3")
    }

    /// 启动时检查（装好模组列表以后调）：
    /// - modId 不在 `mods`（游戏的模组列表里的 id）里的 jar：不读，写一条含文件名和 modId 的警告（还没有 Rust 实现）；
    /// - `wanted` 里（模组声明要从 jar 读资源：(modId, 移植时对照的版本)）找不到 jar 的：写一条含 modId 和版本的警告；
    /// - jar 的版本和对照的版本不同的：照样读，写一条含两个版本号的警告。
    ///
    /// 不在 `mods` 里的 jar 从表里拿掉，之后 [`Self::read`] 读不到它。
    pub fn check(&mut self, mods: &[&str], wanted: &[(&str, &str)]) {
        let _ = (mods, wanted);
        todo!("任务 11.3")
    }
}

/// [`Jars::data_files`] 的一项。
pub struct DataFile {
    pub namespace: String,
    pub path: String,
    pub jar: String,
    pub bytes: Vec<u8>,
}

/// 解析 `neoforge.mods.toml`：`[[mods]]` 表里的 (`modId`, `version`)，按出现顺序。只认 `key="value"` 这种写法
/// （手写的最小解析，design.md D9）。
pub fn parse_mods_toml(text: &str) -> Vec<(String, String)> {
    let _ = text;
    todo!("任务 11.3")
}

/// 去掉 UTF-8 的 BOM（模组 jar 里有的 json 以 BOM 开头，serde_json 不认）。
pub fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)
}

static GLOBAL: std::sync::OnceLock<Jars> = std::sync::OnceLock::new();

/// 装上全局的模组 jar 表，只能一次；第二次返回错误。
pub fn install(j: Jars) -> Result<(), String> {
    GLOBAL.set(j).map_err(|_| "模组 jar 表已经装过一次，不能再装".to_string())
}

/// 全局的模组 jar 表；没装过时是空表。
pub fn get() -> &'static Jars {
    static EMPTY: Jars = Jars { jars: Vec::new() };
    GLOBAL.get().unwrap_or(&EMPTY)
}
