//! 界面试玩和演示（openspec 变更 mod-client-events，design.md D9）。
//!
//! - `--mods mousetweaks --ui-test ui-play:config`：从标题画面点“模组”、点 Mouse Tweaks 那一行、把 RMB Tweak 点成 OFF、点 Done，再进去一次，截图。
//! - `--ui-test ui-play:world`：在世界里开暂停菜单，后面一样。
//! - `--ui-test ui-demo`：自己往世界的事件总线上装一个演示模组：快捷栏上面插一层、准星后面写字、世界里画线框，截图。
//!
//! 点击造成 winit 的鼠标事件交给 `App::window_event`，和玩家点的走同一条路。设置界面会写文件，
//! 所以 `ui-play` 一定要带 `--config <临时目录>`。出过错时配 `--out` 截完图以退出码 1 退出。

use crate::App;
use crate::gui::menu::Do;
use modapi::client::event::{ClientBus, ClientEvents, GuiLayerPost};
use modapi::client::gui_layer::{CROSSHAIR, GuiLayers, HOTBAR, LayerAt};
use modapi::client::level_stage::{RenderLevelStage, Stage};
use modapi::{ModDef, Prio, Registrar};
use crate::front::Quit;
use winit::event::{DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};

/// 界面试玩的进度。
pub(crate) struct Play {
    in_world: bool,
    step: u32,
    /// 离下一步还有几帧。
    wait: u32,
    pub(crate) errors: u32,
}

/// 两步之间等几帧。
const WAIT: u32 = 15;
const SCREEN: &str = "mousetweaks:config";
const MODS: &str = "minecraft:menu/mods";

impl App {
    /// `--ui-test ui-play:<config|world>` 时开始（见模块说明）。
    pub(crate) fn ui_play_start(&mut self) {
        let Some(what) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("ui-play:")) else { return };
        let mut p = Play { in_world: what == "world", step: 0, wait: WAIT, errors: 0 };
        if !matches!(what, "config" | "world") || !std::env::args().any(|a| a == "--config") {
            eprintln!("界面试玩：只有 ui-play:config、ui-play:world，而且要带 --config <临时目录>");
            (p.step, p.errors) = (u32::MAX, 1);
        }
        self.ui_play = Some(p);
    }

    /// 每帧调：到时候了走一步。
    pub(crate) fn ui_play(&mut self, el: &Quit) {
        let Some(mut p) = self.ui_play.take() else { return };
        if self.renderer.is_some() && (!p.in_world || self.load_done.is_some()) && !self.shot_asked {
            if p.wait > 0 {
                p.wait -= 1;
            } else {
                p.wait = WAIT;
                if let Err(e) = self.ui_play_step(el, &p) {
                    eprintln!("界面试玩第 {} 步：{e}", p.step);
                    p.errors += 1;
                    p.step = u32::MAX;
                }
                p.step = p.step.saturating_add(1);
            }
        }
        self.ui_play = Some(p);
    }

    fn ui_play_step(&mut self, el: &Quit, p: &Play) -> Result<(), String> {
        match p.step {
            0 => {
                if p.in_world {
                    self.pause();
                }
            }
            1 | 7 => self.click_do(el, if p.step == 1 { Do::Open(crate::gui::menu::Page::Mods) } else { self.config_row()? })?,
            2 => {
                self.expect(MODS)?;
                let row = self.config_row()?;
                self.click_do(el, row)?;
            }
            3 => {
                self.expect(SCREEN)?;
                self.expect_label("RMB Tweak: ON")?;
                self.click_label(el, "RMB Tweak")?;
            }
            4 => {
                self.expect_label("RMB Tweak: OFF")?;
                self.click_label(el, "Done")?;
            }
            5 => self.expect(MODS)?,
            6 => {}
            8 => {
                self.expect(SCREEN)?;
                self.expect_label("RMB Tweak: OFF")?;
                println!("界面试玩：设置存下来了，再打开还是 OFF");
            }
            _ => {
                self.shot_asked = true;
                if let Some(r) = self.renderer.as_mut() {
                    r.want_shot();
                }
            }
        }
        Ok(())
    }

    pub(crate) fn expect(&self, id: &str) -> Result<(), String> {
        let now = self.ui.current();
        if now == Some(id) { Ok(()) } else { Err(format!("当前界面应是 {id}，实际是 {now:?}")) }
    }

    /// “模组”页里 Mouse Tweaks 那一行。
    fn config_row(&self) -> Result<Do, String> {
        let hooks = self.live_hooks();
        let at = ClientBus::of(&hooks).configs().iter().position(|c| c.mod_id == "mousetweaks");
        at.map(|i| Do::ModConfig(i as u16)).ok_or("Mouse Tweaks 没有登记设置界面".into())
    }

    pub(crate) fn click_do(&mut self, el: &Quit, id: Do) -> Result<(), String> {
        let (Some(m), Some(g)) = (self.menu.as_mut(), self.gui.as_mut()) else { return Err("菜单没开着".into()) };
        let (x, y) = m.center_of(g, &self.options, id).ok_or_else(|| format!("菜单里没有 {id:?}"))?;
        self.click_at(el, x, y);
        Ok(())
    }

    /// 模组界面上每个控件的字和中心。
    fn mod_labels(&self) -> Vec<(String, f32, f32)> {
        let Some(g) = &self.gui else { return Vec::new() };
        self.ui.widgets().iter().map(|w| (crate::gui::modui::label(g, w), w.x as f32 + w.w as f32 / 2.0, w.y as f32 + w.h as f32 / 2.0)).collect()
    }

    /// 语言是中文时 ON、OFF 是译文，换回来比。
    fn expect_label(&self, want: &str) -> Result<(), String> {
        let tr = |k: &str| self.gui.as_ref().map_or(String::new(), |g| g.tr(k));
        let want = want.replace("OFF", &tr("options.off")).replace("ON", &tr("options.on"));
        let all: Vec<String> = self.mod_labels().into_iter().map(|l| l.0.replace('：', ": ")).collect();
        if all.contains(&want) { Ok(()) } else { Err(format!("界面上应有“{want}”，实际是 {all:?}")) }
    }

    fn click_label(&mut self, el: &Quit, start: &str) -> Result<(), String> {
        let done = self.gui.as_ref().map_or(String::new(), |g| g.tr("gui.done"));
        let start = if start == "Done" { &done } else { start };
        let (_, x, y) = self.mod_labels().into_iter().find(|l| l.0.starts_with(start)).ok_or_else(|| format!("界面上没有“{start}”"))?;
        self.click_at(el, x, y);
        Ok(())
    }

    /// 鼠标移到 (x, y)（界面像素），按下松开左键，照窗口事件走。
    pub(crate) fn click_at(&mut self, el: &Quit, x: f32, y: f32) {
        self.click_with(el, MouseButton::Left, x, y);
    }

    /// 同 [`Self::click_at`]，按哪个键自己说。
    pub(crate) fn click_with(&mut self, el: &Quit, button: MouseButton, x: f32, y: f32) {
        self.point_at(el, x, y);
        for state in [ElementState::Pressed, ElementState::Released] {
            self.window_event(el, WindowEvent::MouseInput { device_id: DeviceId::dummy(), state, button });
        }
    }

    /// 鼠标移到 (x, y)（界面像素），滚几格。
    pub(crate) fn wheel_at(&mut self, el: &Quit, lines: f32, x: f32, y: f32) {
        self.point_at(el, x, y);
        self.window_event(el, WindowEvent::MouseWheel { device_id: DeviceId::dummy(), delta: MouseScrollDelta::LineDelta(0.0, lines), phase: TouchPhase::Moved });
    }

    pub(crate) fn point_at(&mut self, el: &Quit, x: f32, y: f32) {
        let k = self.gui.as_ref().map_or(1.0, |g| g.scale as f64);
        self.window_event(el, WindowEvent::CursorMoved { device_id: DeviceId::dummy(), position: winit::dpi::PhysicalPosition::new(x as f64 * k, y as f64 * k) });
    }

    /// `--ui-test ui-demo`：往世界的事件总线上装演示模组。
    pub(crate) fn ui_demo_start(&mut self) {
        match modapi::build(&[&DEMO], &modapi::Env::default()) {
            Ok(h) => self.camera.game.lv.set_hooks(std::sync::Arc::new(h)),
            Err(e) => eprintln!("演示模组装不上：{e}"),
        }
        let p = &mut self.camera.game.player;
        p.set_mode(sim::player::GameMode::Survival);
        (p.y_rot, p.x_rot) = (0.0, 15.0);
    }
}

static DEMO: ModDef = ModDef { id: "rmc_ui_demo", deps: &[], init: demo };

/// 演示：快捷栏上面一条绿色的层，准星后面写字，玩家出生点前面两个方框（红的不透明、蓝的半透明）和一条黄线。
fn demo(r: &mut Registrar) {
    r.add_gui_layer(LayerAt::Above(HOTBAR), "rmc_ui_demo:bar", |g, _| {
        let (w, h) = (g.gui_width(), g.gui_height());
        g.fill(w / 2 - 91, h - 24, w / 2 + 91, h - 22, 0xFF40_FF40);
    });
    r.on_client::<GuiLayerPost>(Prio::Normal, |ev| {
        if ev.layer == CROSSHAIR {
            let (w, h) = (ev.g.gui_width(), ev.g.gui_height());
            ev.g.text("after minecraft:crosshair", w / 2 + 12, h / 2 - 4, 0xFFFF_FFFF, true);
        }
    });
    let origin = std::sync::OnceLock::new();
    r.on_client::<RenderLevelStage>(Prio::Normal, move |ev| {
        if ev.stage == Stage::AfterTranslucentBlocks {
            let o = *origin.get_or_init(|| ev.camera.floor());
            let at = |x: f64, y: f64, z: f64| o + glam::DVec3::new(x, y, z);
            ev.lines.line_box(at(-2.0, -1.0, 4.0), at(-1.0, 0.0, 5.0), 0xFFFF_0000);
            ev.lines.line_box(at(1.0, -1.0, 4.0), at(3.0, 1.0, 6.0), 0x8040_80FF);
            ev.lines.line(at(-2.0, 1.0, 5.0), at(3.0, 2.0, 5.0), 0xFFFF_FF00);
        }
    });
}
