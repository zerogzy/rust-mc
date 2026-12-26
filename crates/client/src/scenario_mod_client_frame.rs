//! 场景测试：能力 mod-client-frame（openspec 变更 diorama-mod）。「套着用」在 `gui/modgfx.rs` 的 `pose_and_scissor`，
//! 「编辑」在 `crates/modapi/src/client/edit_box.rs`。

use crate::gui::{Gui, canvas::Canvas, modgfx::ModGfx};
use crate::modframe;
use modapi::client::GuiGraphics;
use modapi::client::cli::{CliHost, CliRegistrar};
use modapi::client::event::{ClientBus, ClientEvents};
use modapi::client::frame::{ClientLevel, Pools, RenderFramePost, RenderFramePre, wanted};
use modapi::client::map_source::MapSource;
use modapi::client::texture::{NativeImage, TextureRegistrar};
use modapi::{DVec3, Env, Hooks, ModDef, Prio, Registrar};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use world::terrain_gen::Terrain;

fn built(m: &'static ModDef) -> Hooks {
    modapi::build(&[m], &Env::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// 一次事件都不该去读的世界。
struct Level;
impl ClientLevel for Level {
    fn save_dir(&self) -> Option<&Path> {
        None
    }
    fn min_y(&self) -> i32 {
        -64
    }
    fn terrain(&self) -> Arc<Terrain> {
        unimplemented!()
    }
    fn map_source(&self) -> Option<Arc<dyn MapSource>> {
        None
    }
    fn edits(&self) -> &HashMap<(i32, i32), Arc<world::stream::ColumnEdits>> {
        unimplemented!()
    }
    fn take_touched(&mut self) -> Vec<(i32, i32)> {
        Vec::new()
    }
    fn loading(&self) -> bool {
        false
    }
    fn block_textures(&self) -> [Arc<Vec<Vec<u8>>>; 2] {
        unimplemented!()
    }
    fn pools(&self) -> Arc<Pools> {
        unimplemented!()
    }
    fn player(&self) -> (DVec3, f32) {
        (DVec3::ZERO, 0.0)
    }
    fn player_dead(&self) -> bool {
        false
    }
    fn may_teleport(&self) -> bool {
        false
    }
    fn teleport(&mut self, _: f64, _: Option<f64>, _: f64) {}
    fn camera(&self) -> Option<(DVec3, glam::Mat4)> {
        None
    }
}

static SEEN: Mutex<Vec<(&str, Option<i32>)>> = Mutex::new(Vec::new());

/// mod-client-frame / 每帧事件 / 先后和世界
#[test]
fn frame_events() {
    static M: ModDef = ModDef {
        id: "rmc_test_frame",
        deps: &[],
        init: |r: &mut Registrar| {
            // 倒着登记：先后看事件，不看登记的次序
            r.on_client::<RenderFramePost>(Prio::Normal, |f| {
                SEEN.lock().unwrap().push(("之后", f.level.as_ref().map(|l| l.min_y())));
                f.map_tiles.extend((0..40).map(|i| (i, Vec::new())));
            });
            r.on_client::<RenderFramePre>(Prio::Normal, |f| SEEN.lock().unwrap().push(("之前", f.level.as_ref().map(|l| l.min_y()))));
        },
    };
    assert!(!wanted(ClientBus::of(&Hooks::shared_empty())), "没有模组听时不用准备");
    let hooks = built(&M);
    let bus = ClientBus::of(&hooks);
    assert!(wanted(bus));
    for in_world in [false, true] {
        let mut l = in_world.then_some(Level);
        let pre = modframe::fire::<RenderFramePre>(bus, l.as_mut().map(|l| l as _), 0.05, false);
        let post = modframe::fire::<RenderFramePost>(bus, l.as_mut().map(|l| l as _), 0.05, false);
        assert_eq!((pre.len(), post.len()), (0, 12), "一帧最多传 12 块");
    }
    assert_eq!(*SEEN.lock().unwrap(), [("之前", None), ("之后", None), ("之前", Some(-64)), ("之后", Some(-64))]);
}

static ASKED: AtomicU32 = AtomicU32::new(0);

/// mod-client-frame / 模组自己算的贴图 / 算一次
#[test]
fn dynamic_texture_is_made_once() {
    static M: ModDef = ModDef {
        id: "rmc_test_tex",
        deps: &[],
        init: |r: &mut Registrar| {
            r.register_dynamic_textures(|name, _| {
                (name == "made").then(|| {
                    ASKED.fetch_add(1, Ordering::Relaxed);
                    NativeImage { width: 2, height: 3, pixels: vec![255; 24] }
                })
            })
        },
    };
    const FILE: &[u8] = include_bytes!("../../../mods/diorama/assets/diorama/textures/icon/home.png");
    let mut jars = modjar::Jars::empty();
    jars.add_bundled("rmc_test_tex", &[("assets/rmc_test_tex/textures/file.png", FILE)]);
    let mut g = Gui::new(None, None, "en_us");
    g.size = (320.0, 240.0);
    g.mod_hooks = Some(Arc::new(built(&M)));
    g.mod_jars = Some(Box::leak(Box::new(jars)));
    let mut cv = Canvas::new(1.0, g.atlas.white);
    let mut m = ModGfx::new(&mut g, &mut cv);
    for name in ["rmc_test_tex:made", "rmc_test_tex:made", "rmc_test_tex:textures/file.png", "rmc_test_tex:none"] {
        m.blit(name, 0, 0, 0.0, 0.0, 8, 8, 8, 8, 0xFFFF_FFFF);
    }
    drop(m);
    assert_eq!(ASKED.load(Ordering::Relaxed), 1, "同一个名字只算一次");
    assert_eq!(cv.verts.len(), 3 * 6, "算的两次、文件的一次，找不到的不画");
    let size = |g: &mut Gui, id: &str| g.mod_texture(id).map(|r| (r.w, r.h));
    assert_eq!(size(&mut g, "rmc_test_tex:made").map(|(w, h)| (w as u32, h as u32)), Some((2, 3)));
    assert_eq!(size(&mut g, "rmc_test_tex:textures/file.png").map(|(w, h)| (w as u32, h as u32)), Some((11, 11)));
}

/// mod-client-frame / 命令行工具 / 找工具
#[test]
fn cli_tool_is_found() {
    static M: ModDef = ModDef {
        id: "rmc_test_cli",
        deps: &[],
        init: |r: &mut Registrar| r.register_cli_tool("rmc-test-tool", |_: &dyn CliHost, _| Err("跑到了".into())),
    };
    let hooks = built(&M);
    let words = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
    let args = words("--mods a --rmc-test-tool 1 2 --seed 3");
    let (_, rest) = modframe::find_tool(&hooks, &args).expect("应找到登记的工具");
    assert_eq!(rest, ["1", "2"]);
    assert!(modframe::find_tool(&hooks, &words("--mods rmc-test-tool --other 1")).is_none(), "没登记的、不带 -- 的都不算");
}
