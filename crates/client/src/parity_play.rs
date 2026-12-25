//! 五处照原版对齐的试玩视图（openspec 变更 vanilla-parity-2 第 6 组），`--ui-test parity:<哪一个>`：
//!
//! - `create`：标题画面点进新建世界，把“允许作弊”点成开，截图。
//! - `seed`：种子框里输进超出 32 位的数，建世界，核对世界的种子；退出去点“重新创建”，种子框里还是那个数，截图。
//! - `seed-text`：种子框里输进一串字，截图。
//! - `keys`：两个上下文不重叠、绑在同一个键上的模组按键，按键设置页里都标成重复，截图。
//! - `f1`：装着界面演示模组（`ui-demo`）按 F1：快捷栏、准星这些原版的层不画，层事件里画的字还在；
//!   模组用新方法插的层（底下的绿线）照样画，和 NeoForge 一样由层自己决定看不看隐藏，截图。
//! - `void-fall`：超平坦世界创造模式站在基岩上，左键挖穿，掉下去时抬头看最底下那一面，截图。
//! - `void`：同上，一直掉到死，截死亡画面。
//!
//! 点击、按键都造成窗口事件，和玩家走同一条路。会建世界的几个存在临时目录（`rmc-test-` 开头），做完就删。
//! 出过错时截完图以退出码 1 退出。

use crate::App;
use crate::gui::menu::{Do, Field, Page};
use crate::interact::EditWorld;
use crate::options::Act;
use glam::{DVec3, IVec3};
use modapi::client::key::KeyConflictContext;
use modapi::client::{ClientContent, ClientRegistrar, KeyMapping};
use modapi::{ModDef, Registrar};
use sim::player::GameMode;
use std::path::PathBuf;
use winit::application::ApplicationHandler;
use winit::event::{DeviceId, Ime, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;
use world::AIR;

const VIEWS: [&str; 7] = ["create", "seed", "seed-text", "keys", "f1", "void-fall", "void"];
/// 两步之间等几帧。
const WAIT: u32 = 15;
/// 一步最多试多少帧。
const LIMIT: u32 = 60_000;
/// 超出 32 位的种子。
const SEED: i64 = -4_172_144_997_902_289_642;
/// 绑在同一个键上的两个模组按键。
const KEYS: [&str; 2] = ["key.rmc_parity.in_game", "key.rmc_parity.in_gui"];

pub(crate) struct ParityPlay {
    what: String,
    step: u32,
    wait: u32,
    /// 这一步试了几帧。
    tried: u32,
    pub(crate) errors: u32,
}

/// 从标题画面开始的几个。
pub(crate) fn from_title(what: Option<&str>) -> bool {
    matches!(what, Some("parity:create" | "parity:seed" | "parity:seed-text"))
}

fn saves() -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-{}-parity", std::process::id()))
}

/// 命令行：存档放临时目录。
pub(crate) fn prepare(a: &crate::Args) {
    if a.ui_test.as_deref().is_some_and(|m| m.starts_with("parity:")) {
        crate::paths::set_saves(saves());
    }
}

static MOD: ModDef = ModDef { id: "rmc_parity", deps: &[], init };

fn init(r: &mut Registrar) {
    // 14 = K
    r.register_key_mapping(KeyMapping::new(KEYS[0], 14, "rmc_parity:main").context(KeyConflictContext::InGame));
    r.register_key_mapping(KeyMapping::new(KEYS[1], 14, "rmc_parity:main").context(KeyConflictContext::Gui));
}

impl App {
    pub(crate) fn parity_play_start(&mut self) {
        let Some(what) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("parity:")) else { return };
        let mut p = ParityPlay { what: what.into(), step: 0, wait: WAIT, tried: 0, errors: 0 };
        if !VIEWS.contains(&what) {
            eprintln!("对齐试玩：没有 {what}，只有 {VIEWS:?}");
            (p.what, p.errors) = (String::new(), 1);
        }
        self.parity_play = Some(p);
    }

    /// 每帧调：到时候了走一步。
    pub(crate) fn parity_play(&mut self, el: &ActiveEventLoop) {
        let Some(mut p) = self.parity_play.take() else { return };
        if self.renderer.is_some() && !self.shot_asked && (!self.in_world || self.load_done.is_some()) {
            if p.wait > 0 {
                p.wait -= 1;
            } else {
                p.tried += 1;
                let r = match p.what.as_str() {
                    "create" | "seed" | "seed-text" => self.parity_menu(el, &p),
                    "keys" => self.parity_keys(el, &p),
                    "f1" => self.parity_f1(&p),
                    "void" | "void-fall" => self.parity_void(&p),
                    _ => Ok(Go::Shot),
                };
                let r = if matches!(r, Ok(Go::Again)) && p.tried > LIMIT { Err("等不到".into()) } else { r };
                match r {
                    Ok(Go::Again) => {}
                    Ok(Go::Next) => (p.step, p.wait, p.tried) = (p.step + 1, WAIT, 0),
                    Ok(Go::Shot) => self.parity_shot(&p),
                    Err(e) => {
                        eprintln!("对齐试玩 {} 第 {} 步：{e}", p.what, p.step);
                        p.errors += 1;
                        self.parity_shot(&p);
                    }
                }
            }
        }
        self.parity_play = Some(p);
    }

    fn parity_shot(&mut self, p: &ParityPlay) {
        println!("对齐试玩 {} 做完，出错 {} 处", p.what, p.errors);
        self.shot_asked = true;
        // 临时的世界不用了：等后台写完、放开锁再删
        if let Some(mut s) = self.save.take() {
            s.finish();
        }
        if saves().exists()
            && let Err(e) = std::fs::remove_dir_all(saves())
        {
            eprintln!("对齐试玩：临时目录没删掉：{e}");
        }
        if let Some(r) = self.renderer.as_mut() {
            r.want_shot();
        }
    }

    fn parity_menu(&mut self, el: &ActiveEventLoop, p: &ParityPlay) -> Result<Go, String> {
        match (p.what.as_str(), p.step) {
            // 临时目录里一个世界都没有，直接到新建世界
            (_, 0) => self.click_do(el, Do::Open(Page::Worlds))?,
            ("create", 1) => {
                self.expect(Page::Create.id())?;
                self.click_do(el, Do::Cheats)?;
            }
            ("create", _) => return Ok(Go::Shot),
            (_, 1) => {
                self.expect(Page::Create.id())?;
                self.click_do(el, Do::Tab(1))?;
            }
            // 换到有种子框的世界类型
            (_, 2) => {
                if self.click_do(el, Do::Field(Field::Seed)).is_err() {
                    if p.tried > 10 {
                        return Err("哪种世界类型都没有种子框".into());
                    }
                    self.click_do(el, Do::MapType)?;
                    return Ok(Go::Again);
                }
                let text = if p.what == "seed" { SEED.to_string() } else { "原版 parity".into() };
                self.window_event(el, WindowId::dummy(), WindowEvent::Ime(Ime::Commit(text)));
            }
            ("seed-text", _) => return Ok(Go::Shot),
            (_, 3) => self.click_do(el, Do::Create)?,
            (_, 4) => {
                if !self.in_world {
                    return Err("世界没打开".into());
                }
                if self.seed != SEED {
                    return Err(format!("世界的种子是 {}，应该是 {SEED}", self.seed));
                }
                println!("对齐试玩：世界的种子是 {}", self.seed);
                self.close_world();
            }
            (_, 5) => self.click_do(el, Do::Open(Page::Worlds))?,
            (_, 6) => self.click_do(el, Do::World(0))?,
            (_, 7) => self.click_do(el, Do::Recreate)?,
            (_, 8) => self.click_do(el, Do::Tab(1))?,
            _ => return Ok(Go::Shot),
        }
        Ok(Go::Next)
    }

    fn parity_keys(&mut self, el: &ActiveEventLoop, p: &ParityPlay) -> Result<Go, String> {
        match p.step {
            0 => {
                let h = modapi::build(&[&MOD], &modapi::Env::default()).map_err(|e| e.to_string())?;
                let h = std::sync::Arc::new(h);
                self.camera.game.lv.set_hooks(h.clone());
                // 按键设置页读的是这一份
                if let Some(g) = self.gui.as_mut() {
                    g.mod_hooks = Some(h);
                }
                crate::modkeys::apply(&mut self.options, ClientContent::of(&self.camera.game.lv.hooks));
                self.pause();
            }
            1 => self.click_do(el, Do::Open(Page::Options))?,
            2 => self.click_do(el, Do::Open(Page::Controls))?,
            3 => self.click_do(el, Do::Open(Page::Keys))?,
            // 模组的分类排在最后：滚到底
            4 => {
                self.expect(Page::Keys.id())?;
                let (device_id, phase) = (DeviceId::dummy(), TouchPhase::Moved);
                self.window_event(el, WindowId::dummy(), WindowEvent::MouseWheel { device_id, delta: MouseScrollDelta::LineDelta(0.0, -1000.0), phase });
            }
            // 停在第一个上面，看提示里写的是另一个
            5 => {
                let at = ClientContent::of(&self.camera.game.lv.hooks).keys().iter().position(|k| k.name() == KEYS[0]).ok_or("没有登记按键")?;
                self.hover_do(el, Do::BindMod(at as u16))?;
            }
            _ => return Ok(Go::Shot),
        }
        Ok(Go::Next)
    }

    fn parity_f1(&mut self, p: &ParityPlay) -> Result<Go, String> {
        match p.step {
            0 => self.ui_demo_start(),
            1 => {
                self.parity_key(Act::ToggleGui, true);
                self.parity_key(Act::ToggleGui, false);
                if !self.hide_gui {
                    return Err("按了 F1，界面没有隐藏".into());
                }
            }
            _ => return Ok(Go::Shot),
        }
        Ok(Go::Next)
    }

    fn parity_void(&mut self, p: &ParityPlay) -> Result<Go, String> {
        let at = self.camera.game.player.pos;
        let cell = IVec3::new(at.x.floor() as i32, 0, at.z.floor() as i32);
        match p.step {
            // 从地面挖一口 3×3 的井到基岩上面，人站到井底往下看
            0 => {
                let top = at.y.ceil() as i32 + 2;
                let shaft = (-1..=1).flat_map(|x| (-1..=1).flat_map(move |z| (1..=top).map(move |y| ((cell + IVec3::new(x, y, z)).to_array(), AIR))));
                let list: Vec<_> = shaft.collect();
                crate::WorldEdit(&mut self.streamer, &self.lod).apply(&list);
                let g = &mut self.camera.game;
                g.drops.list.clear();
                g.player.set_mode(GameMode::Creative);
                g.player.flying = false;
                (g.inv.items, g.inv.offhand) = ([None; 36], None);
                g.place(cell.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), 0.0, 90.0);
            }
            1 => {
                if at.y != 1.0 {
                    return Err(format!("应该站在基岩上面 y = 1，现在 {at:.2}"));
                }
                self.parity_key(Act::Attack, true);
                self.parity_key(Act::Attack, false);
            }
            2 => {
                if self.streamer.block(cell.x, 0, cell.z) != Some(AIR) {
                    return Ok(Go::Again);
                }
                println!("对齐试玩：挖穿了 {cell}");
                self.camera.game.player.x_rot = -90.0;
                return Ok(Go::Next);
            }
            _ if p.what == "void-fall" => {
                if at.y > -8.0 {
                    return Ok(Go::Again);
                }
                println!("对齐试玩：掉到了 y = {:.1}", at.y);
                return Ok(Go::Shot);
            }
            _ => {
                if self.gui.as_ref().is_none_or(|g| g.death.is_none()) {
                    return Ok(Go::Again);
                }
                println!("对齐试玩：死在 y = {:.1}，{:?}", at.y, self.camera.game.player.vitals.dead);
                if at.y > self.streamer.height().void() {
                    return Err("还没掉出世界就死了".into());
                }
                return Ok(Go::Shot);
            }
        }
        Ok(Go::Next)
    }

    /// 鼠标停在菜单的一个控件上。
    fn hover_do(&mut self, el: &ActiveEventLoop, id: Do) -> Result<(), String> {
        let (Some(m), Some(g)) = (self.menu.as_mut(), self.gui.as_mut()) else { return Err("菜单没开着".into()) };
        let (x, y) = m.center_of(g, &self.options, id).ok_or_else(|| format!("菜单里没有 {id:?}"))?;
        let k = g.scale as f64;
        let position = winit::dpi::PhysicalPosition::new(x as f64 * k, y as f64 * k);
        self.window_event(el, WindowId::dummy(), WindowEvent::CursorMoved { device_id: DeviceId::dummy(), position });
        Ok(())
    }

    /// 按下、松开绑在这个操作上的键，走真实键盘鼠标同一条路。
    fn parity_key(&mut self, a: Act, down: bool) {
        self.bind_event(self.options.bind(a), down, false);
    }
}

/// 这一步做完以后。
enum Go {
    Next,
    /// 还没等到，下一帧再试。
    Again,
    Shot,
}
