//! 真实相机（Real Camera，`realcamera`）：第一人称的镜头长在玩家头上，低头能看到自己的身体
//! （openspec 变更 realcamera-mod，`specs/realcamera`）。
//!
//! 移植自 xTracr/RealCamera（1.21.1，许可证在本目录 LICENSE.txt）com/xtracr/realcamera/{RealCameraCore,KeyMappings}.java、
//! config/{ModConfig,BindTarget,ClassicConfig,ConfigFile}.java、util/{BindingContext,DisableHelper}.java
//! 改动：
//! - 原件为了认各种改过的玩家模型，每帧把模型画一遍、按贴图坐标找脸在哪；这里只有一种模型，直接用引擎给的头部矩阵
//!   （和它默认配置选的是同一个点：脸正面中间偏下），所以没有那个选点界面。
//! - 没有设置界面（原件靠 Cloth Config），改 `realcamera.json`。

mod config;
mod core;

use core::State;
use modapi::client::camera::{CameraController, CameraScene, CameraView};
use modapi::client::{ClientRegistrar, KEY_UNBOUND, KeyMapping};
use modapi::{ModDef, Registrar};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

pub use config::Config;

/// 真实相机。
pub static MOD: ModDef = ModDef { id: "realcamera", deps: &[], init };

/// 自带的语言文件（只有按键的名字）。
pub static RESOURCES: &[(&str, &[u8])] = &[
    ("assets/realcamera/lang/en_us.json", include_bytes!("../assets/realcamera/lang/en_us.json")),
    ("assets/realcamera/lang/zh_cn.json", include_bytes!("../assets/realcamera/lang/zh_cn.json")),
];

#[derive(Default)]
struct Shared {
    state: State,
    /// 配置目录；没给过（测试）时不存。
    dir: Option<PathBuf>,
}

struct Controller(Arc<Mutex<Shared>>);

fn lock(s: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl CameraController for Controller {
    fn update(&self, scene: &CameraScene) -> Option<CameraView> {
        lock(&self.0).state.update(scene)
    }

    fn reset(&self) {
        lock(&self.0).state.reset();
    }
}

/// F6 的键码（USB HID 用法码）。
const KEY_F6: i32 = 63;

type Press = fn(&mut Config);

/// `KeyMappings`：名字、默认的键、按一下做什么。
const KEYS: [(&str, i32, Press); 12] = [
    ("togglePerspective", KEY_F6, |c| c.enabled = !c.enabled),
    ("toggleAdjustMode", KEY_UNBOUND, Config::cycle_adjust),
    ("toggleCameraMode", KEY_UNBOUND, |c| c.is_classic = !c.is_classic),
    ("adjustUP", KEY_UNBOUND, |c| c.adjust(1, 1.0)),
    ("adjustDOWN", KEY_UNBOUND, |c| c.adjust(1, -1.0)),
    ("adjustLEFT", KEY_UNBOUND, |c| c.adjust(2, 1.0)),
    ("adjustRIGHT", KEY_UNBOUND, |c| c.adjust(2, -1.0)),
    ("adjustFRONT", KEY_UNBOUND, |c| c.adjust(0, 1.0)),
    ("adjustBACK", KEY_UNBOUND, |c| c.adjust(0, -1.0)),
    ("activeConfigIndexNEXT", KEY_UNBOUND, |c| c.index = (c.index + 1).min(2)),
    ("activeConfigIndexPREV", KEY_UNBOUND, |c| c.index = c.index.saturating_sub(1)),
    ("activeConfigIndexRESET", KEY_UNBOUND, |c| c.index = 0),
];

fn init(r: &mut Registrar) {
    let s: Arc<Mutex<Shared>> = Arc::default();
    let shared = s.clone();
    r.on_config_dir(move |dir| {
        let mut s = lock(&shared);
        s.state.cfg = Config::load(dir);
        s.dir = Some(dir.to_path_buf());
    });
    r.register_camera_controller(Controller(s.clone()));
    let keys = KEYS.map(|(name, key, act)| (r.register_key_mapping(KeyMapping::new(&format!("key.xtracr_realcamera.{name}"), key, "xtracr_realcamera:general")), act));
    r.on_client_tick(move |_| {
        for (key, act) in &keys {
            while key.consume_click() {
                let mut s = lock(&s);
                act(&mut s.state.cfg);
                if let Some(dir) = &s.dir {
                    s.state.cfg.save(dir);
                }
            }
        }
    });
}
