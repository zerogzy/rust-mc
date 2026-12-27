//! 场景测试：能力 diorama（openspec 变更 diorama-mod，specs/diorama/spec.md）。
//!
//! 走事件总线上的真实登记：按键、每刻、每帧、HUD 层都照客户端的次序发，画图记在 [`Recorded`] 里。
//! 小地图关着（设置里写好），所以不算图块、不要方块贴图；出图在截图里看。

use glam::{DVec3, Mat4, Vec3};
use modapi::client::ClientContent;
use modapi::client::event::{ClientBus, ClientTickPost, TickInfo};
use modapi::client::frame::{ClientLevel, Pools, RenderFrame, RenderFramePost, RenderFramePre};
use modapi::client::key::{KeyInput, Mods};
use modapi::client::map_source::MapSource;
use modapi::client::screen::{Screen, ScreenCmd, ScreenCtx};
use modapi::generator::Terrain;
use modapi::mapping::stream::ColumnEdits;
use modapi::{Env, Hooks};
use modtest::client::{FakePlayer, Recorded, draw_hud};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const KEY_M: i32 = 16;

/// 一个临时目录，用完删。
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("rmc-test-diorama-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }

    fn json(&self, file: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.0.join(file)).unwrap_or_else(|e| panic!("应有 {file}：{e}"))).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Level {
    save: Option<PathBuf>,
    terrain: Arc<Terrain>,
    edits: HashMap<(i32, i32), Arc<ColumnEdits>>,
    pos: DVec3,
    dead: bool,
}

impl Level {
    fn new(save: Option<&Path>) -> Self {
        Self { save: save.map(Path::to_owned), terrain: Arc::new(Terrain::flat()), edits: HashMap::new(), pos: DVec3::new(10.5, 64.0, -3.5), dead: false }
    }
}

impl ClientLevel for Level {
    fn save_dir(&self) -> Option<&Path> {
        self.save.as_deref()
    }
    fn min_y(&self) -> i32 {
        0
    }
    fn terrain(&self) -> Arc<Terrain> {
        self.terrain.clone()
    }
    fn map_source(&self) -> Option<Arc<dyn MapSource>> {
        None
    }
    fn edits(&self) -> &HashMap<(i32, i32), Arc<ColumnEdits>> {
        &self.edits
    }
    fn take_touched(&mut self) -> Vec<(i32, i32)> {
        Vec::new()
    }
    fn loading(&self) -> bool {
        false
    }
    fn block_textures(&self) -> [Arc<Vec<Vec<u8>>>; 2] {
        panic!("地图都关着时不该要方块贴图")
    }
    fn pools(&self) -> Arc<Pools> {
        panic!("地图都关着时不该要线程池")
    }
    fn player(&self) -> (DVec3, f32) {
        (self.pos, 0.0)
    }
    fn player_dead(&self) -> bool {
        self.dead
    }
    fn may_teleport(&self) -> bool {
        false
    }
    fn teleport(&mut self, _x: f64, _y: Option<f64>, _z: f64) {
        panic!("没有人要传送")
    }
    /// 朝南（+Z）看，视角 70°。
    fn camera(&self) -> Option<(DVec3, Mat4)> {
        let eye = self.pos + DVec3::Y * 1.62;
        Some((eye, Mat4::perspective_rh(70f32.to_radians(), 16.0 / 9.0, 0.05, 4096.0) * Mat4::look_to_rh(Vec3::ZERO, Vec3::Z, Vec3::Y)))
    }
}

/// 装上模组，小地图关着。
fn load(config: &Dir) -> Hooks {
    if !config.0.join("diorama.json").exists() {
        std::fs::write(config.0.join("diorama.json"), r#"{ "minimap": false }"#).unwrap();
    }
    let hooks = modapi::build(&[&diorama::MOD], &Env::default()).unwrap_or_else(|e| panic!("{e}"));
    hooks.load_configs(&config.0).unwrap();
    hooks
}

fn press(hooks: &Hooks, name: &str) {
    let name = format!("key.diorama.{name}");
    ClientContent::of(hooks).keys().iter().find(|k| k.name() == name).unwrap_or_else(|| panic!("应有按键 {name}")).press();
}

fn tick(hooks: &Hooks, in_world: bool) {
    ClientBus::of(hooks).fire::<ClientTickPost>(&mut TickInfo { in_world, ..Default::default() });
}

/// 一帧：之前的事件、HUD、之后的事件。返回 HUD 上的字。
fn frame(hooks: &Hooks, level: Option<&mut Level>) -> Vec<String> {
    let bus = ClientBus::of(hooks);
    let mut f = RenderFrame { level: level.map(|l| l as &mut dyn ClientLevel), dt: 0.05, hide_gui: false, map_tiles: Vec::new() };
    bus.fire::<RenderFramePre>(&mut f);
    let mut rec = Recorded::new(640, 360);
    draw_hud(ClientContent::of(hooks), &FakePlayer::default(), &mut rec, 1.0, 0);
    bus.fire::<RenderFramePost>(&mut f);
    assert!(f.map_tiles.is_empty(), "地图都关着时不传图块");
    rec.of_layer("diorama:minimap").iter().map(|d| d.name.clone()).filter(|s| !s.is_empty()).collect()
}

fn opened(hooks: &Hooks) -> Option<Box<dyn Screen>> {
    ClientBus::of(hooks).take_screen_cmds().into_iter().find_map(|c| if let ScreenCmd::Open(s) = c { Some(s) } else { None })
}

fn closed(hooks: &Hooks) -> bool {
    ClientBus::of(hooks).take_screen_cmds().iter().any(|c| matches!(c, ScreenCmd::Close))
}

fn key(hooks: &Hooks, s: &mut dyn Screen, code: i32) {
    let screens = ClientBus::of(hooks).screens();
    let mut cx = ScreenCtx { width: 640, height: 360, widgets: &mut Vec::new(), font_width: &mut |s| s.chars().count() as i32 * 6, screens, inventory_key: None, clipboard: &mut || None };
    s.key_pressed(&KeyInput::new(code, Mods::default()), &mut cx);
}

/// diorama / 世界地图 / 按 M 开关
#[test]
fn m_opens_and_closes() {
    let config = Dir::new("open");
    let hooks = load(&config);
    press(&hooks, "map");
    tick(&hooks, false);
    assert!(opened(&hooks).is_none(), "标题画面上打不开");
    frame(&hooks, Some(&mut Level::new(None)));
    press(&hooks, "map");
    tick(&hooks, true);
    let mut s = opened(&hooks).expect("按 M 应打开世界地图");
    assert_eq!(s.id(), "diorama:world_map");
    assert!(!s.is_pause_screen(), "开着地图世界照常走");
    s.render(&mut Recorded::new(640, 360), 0, 0, 1.0);
    key(&hooks, &mut *s, KEY_M);
    assert!(closed(&hooks), "再按一次 M 应关掉");
}

/// diorama / 路标 / 死亡点
#[test]
fn death_is_marked() {
    let (config, save) = (Dir::new("death"), Dir::new("death-save"));
    let hooks = load(&config);
    let mut l = Level::new(Some(&save.0));
    frame(&hooks, Some(&mut l));
    for i in 0..7 {
        (l.pos.x, l.dead) = (100.5 + i as f64, true);
        // 死亡画面开着的好几帧只记一次
        frame(&hooks, Some(&mut l));
        frame(&hooks, Some(&mut l));
        l.dead = false;
        frame(&hooks, Some(&mut l));
    }
    let list = save.json("waypoints.json");
    let at: Vec<i64> = list.as_array().unwrap().iter().map(|p| p["pos"][0].as_i64().unwrap()).collect();
    assert_eq!(at, [102, 103, 104, 105, 106], "死了 7 次，只留最近 5 个：{list}");
    assert!(list.as_array().unwrap().iter().all(|p| p["name"] == "死亡点"));
}

/// diorama / 路标 / 世界里看得到
#[test]
fn points_show_in_world() {
    let (config, save) = (Dir::new("pins"), Dir::new("pins-save"));
    std::fs::write(save.0.join("waypoints.json"), r#"[{ "name": "家", "pos": [10, 65, 96], "icon": "home", "color": 255 }, { "name": "矿", "pos": [10, 65, -100], "icon": "mine", "color": 255 }]"#).unwrap();
    let hooks = load(&config);
    let mut l = Level::new(Some(&save.0));
    let hud = frame(&hooks, Some(&mut l));
    assert!(hud.iter().any(|t| t == "家 · 100 格"), "准星正对着的写名字和距离，画的是 {hud:?}");
    assert!(!hud.iter().any(|t| t.contains('矿')), "身后的不画，画的是 {hud:?}");
    // 换到没有路标的世界
    assert_eq!(frame(&hooks, None), Vec::<String>::new());
    assert_eq!(frame(&hooks, Some(&mut Level::new(None))), Vec::<String>::new());
}

/// diorama / 小地图 / 缩放存得住
#[test]
fn zoom_is_saved() {
    let config = Dir::new("zoom");
    let hooks = load(&config);
    press(&hooks, "zoom_in");
    tick(&hooks, true);
    assert_eq!(config.json("diorama.json")["zoom"], 1);
    let hooks = load(&config);
    press(&hooks, "zoom_out");
    press(&hooks, "zoom_out");
    tick(&hooks, true);
    assert_eq!(config.json("diorama.json")["zoom"], -1, "重开以后接着上次的");
}
