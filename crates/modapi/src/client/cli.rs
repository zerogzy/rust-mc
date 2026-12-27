//! 模组的命令行工具：客户端带着 `--<名字>` 启动时不开窗口，跑完就退出（openspec 变更 diorama-mod，design.md D5）。
//! 原版和 NeoForge 没有对应的东西（最像的是数据生成器 `runData`），名字是自己起的。

use super::map_source::MapSource;
use crate::Registrar;
use std::path::Path;
use std::sync::Arc;
use world::terrain_gen::Terrain;

/// 工具能用的，可以分到几个线程里用。
pub trait CliHost: Sync {
    /// 照世界预设造主世界的地形，种子是 0；预设不认识时报错。
    fn terrain(&self, preset: &str, settings: &serde_json::Value) -> Result<Arc<Terrain>, String>;
    fn map_source(&self, terrain: &Terrain) -> Option<Arc<dyn MapSource>>;
    /// 同 [`ClientLevel::block_textures`](super::frame::ClientLevel::block_textures)。
    fn block_textures(&self) -> [Arc<Vec<Vec<u8>>>; 2];
    fn write_png(&self, path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String>;
}

/// 工具本身，参数是名字后面的那些。出错时打印出来、以 1 退出。
pub type CliTool = fn(&dyn CliHost, &[String]) -> Result<(), String>;

/// 登记的工具。
#[derive(Default)]
pub struct CliTools(Vec<(&'static str, CliTool)>);

impl CliTools {
    /// `arg` 是带 `--` 的那个参数。
    pub fn get(&self, arg: &str) -> Option<CliTool> {
        let name = arg.strip_prefix("--")?;
        self.0.iter().find(|e| e.0 == name).map(|e| e.1)
    }
}

pub trait CliRegistrar {
    /// 登记一个工具；名字已经有了启动失败。
    fn register_cli_tool(&mut self, name: &'static str, f: CliTool);
}

impl CliRegistrar for Registrar<'_> {
    fn register_cli_tool(&mut self, name: &'static str, f: CliTool) {
        let t = self.ext::<CliTools>();
        if t.0.iter().any(|e| e.0 == name) {
            self.error(format!("命令行工具 --{name} 已经有了"));
            return;
        }
        t.0.push((name, f));
    }
}
