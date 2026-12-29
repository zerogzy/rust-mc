//! 每帧事件和命令行工具的客户端一侧（openspec 变更 diorama-mod，design.md D1、D5）：给模组看的世界、出图工具的宿主。

use crate::camera::Controller;
use glam::{DVec3, Mat4};
use modapi::client::ClientContent;
use modapi::client::cli::{CliHost, CliTool, CliTools};
use modapi::client::event::{ClientBus, ClientEvent};
use modapi::client::frame::{ClientLevel, MAP_UPLOADS, RenderFrame};
use modapi::client::map_source::MapSource;
use sim::player::GameMode;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use world::stream::Streamer;
use world::terrain_gen::Terrain;

/// 这一帧的世界。
pub struct Level<'a> {
    pub camera: &'a mut Controller,
    pub streamer: &'a mut Streamer,
    pub hooks: &'a sim::hooks::Hooks,
    pub pools: &'a Arc<jobs::Pools>,
    pub textures: [Arc<Vec<Vec<u8>>>; 2],
    pub save_dir: Option<&'a Path>,
    pub loading: bool,
    /// 这一帧的相机。
    pub view: Option<(DVec3, Mat4)>,
}

fn map_source(hooks: &sim::hooks::Hooks, terrain: &Terrain) -> Option<Arc<dyn MapSource>> {
    let stem = terrain.stem();
    ClientContent::of(hooks).map_sources().create(stem.generator, &stem.settings)
}

impl ClientLevel for Level<'_> {
    fn save_dir(&self) -> Option<&Path> {
        self.save_dir
    }
    fn min_y(&self) -> i32 {
        self.streamer.height().min_y()
    }
    fn terrain(&self) -> Arc<Terrain> {
        self.streamer.terrain().clone()
    }
    fn map_source(&self) -> Option<Arc<dyn MapSource>> {
        map_source(self.hooks, self.streamer.terrain())
    }
    fn edits(&self) -> &HashMap<(i32, i32), Arc<world::stream::ColumnEdits>> {
        self.streamer.edits()
    }
    fn take_touched(&mut self) -> Vec<(i32, i32)> {
        self.streamer.store.touched.drain().collect()
    }
    fn loading(&self) -> bool {
        self.loading
    }
    fn block_textures(&self) -> [Arc<Vec<Vec<u8>>>; 2] {
        self.textures.clone()
    }
    fn pools(&self) -> Arc<jobs::Pools> {
        self.pools.clone()
    }
    fn player(&self) -> (DVec3, f32) {
        let p = &self.camera.game.player;
        (p.pos_at(self.camera.pt() as f64), p.y_rot)
    }
    fn player_dead(&self) -> bool {
        self.camera.game.player.vitals.dead.is_some()
    }
    fn may_teleport(&self) -> bool {
        self.camera.game.player.mode == GameMode::Creative
    }
    /// 人在哪由服务端说了算：手里的 `Game` 是影子时只挪它的话，服务端不知道，近的被拉回来，远的两边互相等
    /// （服务端不加载那里，客户端等不到区块就不走刻、不报位置）。
    fn teleport(&mut self, x: f64, y: Option<f64>, z: f64) {
        if let Some(b) = &self.camera.local.beside {
            b.post(move |g, _| g.teleport(x, y, z));
        } else if self.camera.remote() {
            // 联机只有命令能传送，行不行看那边的权限。算不出地面的高度不变
            let (bx, bz) = (x.floor() as i32, z.floor() as i32);
            let y = y.or_else(|| self.streamer.terrain().grounds(bx, bz, 1, 1).map(|g| g[0].top.max(g[0].water) as f64 + 1.0));
            let y = y.map_or("~".to_string(), |y| y.to_string());
            self.camera.send_line(&format!("/tp @s {x} {y} {z}"));
        } else {
            self.camera.game.teleport(x, y, z);
        }
    }
    fn camera(&self) -> Option<(DVec3, Mat4)> {
        self.view
    }
}

/// 发一次每帧事件，返回模组要传的地图图块。
pub fn fire<E: for<'x> ClientEvent<Of<'x> = RenderFrame<'x>>>(bus: &ClientBus, level: Option<&mut dyn ClientLevel>, dt: f32, hide_gui: bool) -> Vec<(u32, Vec<u8>)> {
    if !bus.has::<E>() {
        return Vec::new();
    }
    let mut ev = RenderFrame { level, dt, hide_gui, map_tiles: Vec::new() };
    bus.fire::<E>(&mut ev);
    ev.map_tiles.truncate(MAP_UPLOADS);
    ev.map_tiles
}

/// 出图工具能用的。
struct Host {
    textures: [Arc<Vec<Vec<u8>>>; 2],
}

impl CliHost for Host {
    fn terrain(&self, preset: &str, settings: &serde_json::Value) -> Result<Arc<Terrain>, String> {
        crate::save::GeneratorData::of_preset(preset, Some(settings)).and_then(|g| g.terrain(0, &[], &Default::default(), &[], crate::paths::jar().as_deref()))
    }
    fn map_source(&self, terrain: &Terrain) -> Option<Arc<dyn MapSource>> {
        map_source(&crate::hooks::shared(), terrain)
    }
    fn block_textures(&self) -> [Arc<Vec<Vec<u8>>>; 2] {
        self.textures.clone()
    }
    fn write_png(&self, path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
        assets::write_png(path, width, height, rgba).map_err(|e| format!("{} 写不出去：{e}", path.display()))
    }
}

/// 命令行里第一个是工具名的参数，和它后面到下一个 `--` 之前的参数。
pub fn find_tool<'a>(hooks: &sim::hooks::Hooks, args: &'a [String]) -> Option<(CliTool, &'a [String])> {
    let tools = hooks.ext::<CliTools>()?;
    let (at, tool) = args.iter().enumerate().find_map(|(i, a)| Some((i, tools.get(a)?)))?;
    let rest = &args[at + 1..];
    let n = rest.iter().position(|a| a.starts_with("--")).unwrap_or(rest.len());
    Some((tool, &rest[..n]))
}

/// 命令行里有模组登记的工具时跑它，返回跑完的结果；没有时返回 None。
pub fn run_cli(args: &[String], textures: impl FnOnce() -> [Arc<Vec<Vec<u8>>>; 2]) -> Option<Result<(), String>> {
    let (tool, args) = find_tool(&crate::hooks::shared(), args)?;
    Some(tool(&Host { textures: textures() }, args))
}
