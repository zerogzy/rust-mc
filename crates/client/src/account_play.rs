//! 账号试玩视图（openspec 变更 account-client 第 4 组），`--ui-test account:<哪一个>`，要用 `testmods` 特性编的 client：
//!
//! - `form`：标题画面点进账号页，填好地址、邮箱、密码，截图（密码是星号）。
//! - `choose`：接着登录，停在选角色，截图。
//! - `done`：接着选第二个角色，截登录好的账号页。
//! - `skin`：接着建一个超平坦世界，等皮肤下载好，第三人称从背后看皮肤和披风，截图。看光影包里的加 `--shaderpack <包>`。
//! - `front`：同上，从前面看。
//! - `hand`：同上，空着手，第一人称看手。
//! - `bag`：同上，打开物品栏看小人。
//!
//! 账号服务器是假的，在本机自己起。存档、账号文件、皮肤缓存都在临时目录（`rmc-test-` 开头），做完就删。
//! 出过错时截完图以退出码 1 退出。

use crate::App;
use crate::camera::CameraType;
use crate::gui::menu::{Do, Field, Page};
use crate::options::Act;
use account::Status;
use std::any::Any;
use std::path::PathBuf;
use winit::application::ApplicationHandler;
use winit::event::{Ime, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

const VIEWS: [&str; 7] = ["form", "choose", "done", "skin", "front", "hand", "bag"];
/// 两步之间等几帧。
const WAIT: u32 = 15;
/// 一步最多试多少帧。
const LIMIT: u32 = 60_000;
const EMAIL: &str = "player@example.com";
const PASSWORD: &str = "test-password";

pub(crate) struct AccountPlay {
    what: String,
    step: u32,
    wait: u32,
    tried: u32,
    /// 假账号服务器，留着它才一直开着。
    server: Option<(String, Box<dyn Any>)>,
    pub(crate) errors: u32,
}

pub(crate) fn is_view(what: Option<&str>) -> bool {
    what.is_some_and(|m| m.starts_with("account:"))
}

fn saves() -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-{}-account", std::process::id()))
}

/// 命令行：存档放临时目录。
pub(crate) fn prepare(a: &crate::Args) {
    if is_view(a.ui_test.as_deref()) {
        crate::paths::set_saves(saves());
    }
}

#[cfg(feature = "testmods")]
fn start_server() -> Result<(String, Box<dyn Any>), String> {
    use account::SkinModel;
    use account::fake::{FakeProfile, FakeServer};
    let png = |w: u32, h: u32, color: &dyn Fn(u32, u32) -> [u8; 4]| -> Result<Vec<u8>, String> {
        let pixels: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| color(x, y)).collect();
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.write_header().and_then(|mut w| w.write_image_data(&pixels)).map_err(|e| e.to_string())?;
        Ok(out)
    };
    // 每个部位一种颜色，两格一换深浅，看得出贴图对没对上
    let skin = png(64, 64, &|x, y| {
        let base = match (x, y) {
            (8..16, 8..16) if y == 11 && matches!(x, 10 | 13) => return [20, 20, 40, 255],
            (0..32, 0..16) => [240, 200, 160],
            // 头的外层空着，看得见脸
            (32.., 0..16) => return [0; 4],
            (16..40, 16..48) => [40, 160, 90],
            (40.., 16..48) => [220, 120, 40],
            (0..16, _) | (16..32, 48..) => [60, 70, 170],
            _ => [200, 60, 60],
        };
        let [r, g, b] = if (x / 2 + y / 2) % 2 == 0 { base } else { base.map(|c: u8| c - c / 6) };
        [r, g, b, 255]
    })?;
    let cape = png(64, 32, &|x, y| if (x + y) % 8 < 4 { [170, 30, 160, 255] } else { [250, 210, 60, 255] })?;
    let one = FakeProfile::new(protocol::Uuid(1), "TestOne");
    let two = FakeProfile { model: SkinModel::Slim, skin: Some(skin), cape: Some(cape), ..FakeProfile::new(protocol::Uuid(2), "TestTwo") };
    let s = FakeServer::start();
    s.add_user(EMAIL, PASSWORD, vec![one, two]);
    Ok((s.root(), Box::new(s)))
}

#[cfg(not(feature = "testmods"))]
fn start_server() -> Result<(String, Box<dyn Any>), String> {
    Err("没有假账号服务器，要用 testmods 特性编".into())
}

impl App {
    pub(crate) fn account_play_start(&mut self) {
        let Some(what) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("account:")) else { return };
        let mut p = AccountPlay { what: what.into(), step: 0, wait: WAIT, tried: 0, server: None, errors: 0 };
        let ready = if VIEWS.contains(&what) { start_server() } else { Err(format!("没有 {what}，只有 {VIEWS:?}")) };
        match ready {
            Ok(s) => p.server = Some(s),
            Err(e) => {
                eprintln!("账号试玩：{e}");
                (p.what, p.errors) = (String::new(), 1);
            }
        }
        self.account_play = Some(p);
    }

    /// 每帧调：到时候了走一步。
    pub(crate) fn account_play(&mut self, el: &ActiveEventLoop) {
        let Some(mut p) = self.account_play.take() else { return };
        if self.renderer.is_some() && !self.shot_asked && (!self.in_world || self.load_done.is_some()) {
            if p.wait > 0 {
                p.wait -= 1;
            } else {
                p.tried += 1;
                let r = match self.account_step(el, &p) {
                    Ok(Go::Again) if p.tried > LIMIT => Err("等不到".into()),
                    r => r,
                };
                match r {
                    Ok(Go::Again) => {}
                    Ok(Go::Next) => (p.step, p.wait, p.tried) = (p.step + 1, WAIT, 0),
                    Ok(Go::Shot) => self.account_shot(&p),
                    Err(e) => {
                        eprintln!("账号试玩 {} 第 {} 步：{e}", p.what, p.step);
                        p.errors += 1;
                        self.account_shot(&p);
                    }
                }
            }
        }
        self.account_play = Some(p);
    }

    fn account_shot(&mut self, p: &AccountPlay) {
        println!("账号试玩 {} 做完，出错 {} 处", p.what, p.errors);
        self.shot_asked = true;
        // 临时的世界不用了：等后台写完、放开锁再删
        if let Some(mut s) = self.save.take() {
            s.finish();
        }
        for d in [saves(), crate::test_file("")] {
            if d.exists()
                && let Err(e) = std::fs::remove_dir_all(&d)
            {
                eprintln!("账号试玩：临时目录没删掉：{e}");
            }
        }
        if let Some(r) = self.renderer.as_mut() {
            r.want_shot();
        }
    }

    fn login_status(&self) -> Option<Status> {
        Some(self.gui.as_ref()?.login.as_ref()?.status())
    }

    fn account_step(&mut self, el: &ActiveEventLoop, p: &AccountPlay) -> Result<Go, String> {
        let Some((address, _)) = &p.server else { return Ok(Go::Shot) };
        let view = p.what.as_str();
        match p.step {
            0 => self.click_do(el, Do::Open(Page::Account))?,
            step @ 1..=3 => {
                let (field, text) = [(Field::Address, address.as_str()), (Field::Email, EMAIL), (Field::Password, PASSWORD)][step as usize - 1];
                self.expect(Page::Account.id())?;
                self.click_do(el, Do::Field(field))?;
                self.window_event(el, WindowId::dummy(), WindowEvent::Ime(Ime::Commit(text.into())));
            }
            4 if view == "form" => return Ok(Go::Shot),
            4 => self.click_do(el, Do::SignIn)?,
            5 => match self.login_status() {
                Some(Status::Busy) => return Ok(Go::Again),
                Some(Status::Choosing(list)) if list.len() == 2 => {}
                s => return Err(format!("应该停在选角色，现在 {s:?}")),
            },
            6 if view == "choose" => return Ok(Go::Shot),
            6 => self.click_do(el, Do::Profile(1))?,
            7 => match self.login_status() {
                Some(Status::Busy) => return Ok(Go::Again),
                Some(Status::SignedIn) => {}
                s => return Err(format!("应该登录好了，现在 {s:?}")),
            },
            // 皮肤下完了再截，不然删了临时目录又写回来
            8 if view == "done" => return Ok(if self.wardrobe.as_ref().is_some_and(|w| w.busy()) { Go::Again } else { Go::Shot }),
            8 => self.click_do(el, Do::Back)?,
            // 临时目录里一个世界都没有，直接到新建世界
            9 => self.click_do(el, Do::Open(Page::Worlds))?,
            10 => self.click_do(el, Do::Tab(1))?,
            11 => {
                if self.menu.as_ref().is_some_and(|m| m.preset().id.as_str() != "minecraft:flat") {
                    if p.tried > 20 {
                        return Err("没有超平坦".into());
                    }
                    self.click_do(el, Do::MapType)?;
                    return Ok(Go::Again);
                }
            }
            12 => self.click_do(el, Do::Create)?,
            13 => {
                if !self.in_world {
                    return Err("世界没打开".into());
                }
                let g = &mut self.camera.game;
                if g.cmd.me.name != "TestTwo" {
                    return Err(format!("世界里的玩家叫 {}", g.cmd.me.name));
                }
                (g.player.y_rot, g.player.x_rot) = (150.0, 10.0);
                self.camera.camera_type = match view {
                    "hand" => CameraType::FirstPerson,
                    "front" => CameraType::ThirdFront,
                    _ => CameraType::ThirdBack,
                };
                if view == "hand" {
                    g.inv.selected = 8;
                }
                if view == "bag" {
                    self.bind_event(self.options.bind(Act::Inventory), true, false);
                }
            }
            14 => {
                if self.wardrobe.as_ref().is_none_or(|w| w.busy()) {
                    return Ok(Go::Again);
                }
                let look = self.camera.hands.look;
                if !look.slim || look.cape.is_none() {
                    return Err(format!("皮肤没有换上：{look:?}"));
                }
            }
            // 披风慢慢落下来
            15 if p.tried < 200 => return Ok(Go::Again),
            _ => return Ok(Go::Shot),
        }
        Ok(Go::Next)
    }
}

/// 这一步做完以后。
enum Go {
    Next,
    /// 还没等到，下一帧再试。
    Again,
    Shot,
}
