//! 资源包的截图视图（openspec 变更 texture-packs-out，任务 5.1）。都不读写玩家的设置、存档和 `run\resourcepacks\`。
//!
//! - `--ui-test packs:screen`：走真实输入点进选择界面，选上第一个包，鼠标停在它上面截一张。
//! - `--ui-test packs:swap`：对着一面泥土墙和一头定住的牛，选上把泥土和牛换成纯红的包、点完成，换好后截一张（`<out>` 旁边的 `…-1.png`），
//!   再取消、换回来截一张（`<out>`）；断言第一次墙是红的，第二次和没换过时（`…-0.png`）一样。
//! - `--ui-test texpacks[:back|:gui]`：把 `RMC_RESOURCE_PACKS` 指的文件夹里的包全选上（编号靠前的在上面），摆一片花草、矿物。
//!
//! `packs:swap` 比的是颜色，要带 `--preset 原版`：别的预设有自动曝光，同一面墙的亮度一直在变。
//!
//! 环境变量 `RMC_RESOURCE_PACKS` 指包的文件夹；没设时前两个在临时目录里现做两个小包。

use std::path::{Path, PathBuf};
use std::time::Instant;

use glam::IVec3;
use winit::application::ApplicationHandler;
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use crate::gui::menu::{Do, Page};
use crate::options::Options;
use crate::{App, Args, packswap};

const RED: &str = "file/红泥土";

fn temp() -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-packs-view-{}", std::process::id()))
}

fn split(test: Option<&str>) -> Option<&str> {
    test?.strip_prefix("packs:")
}

/// 读完命令行、设置以后调。
pub(crate) fn prepare(a: &Args, o: &mut Options) {
    let all = a.ui_test.as_deref().is_some_and(|t| t.starts_with("texpacks"));
    if !all && split(a.ui_test.as_deref()).is_none() {
        return;
    }
    let dir = match std::env::var_os("RMC_RESOURCE_PACKS") {
        Some(d) => PathBuf::from(d),
        None if all => {
            eprintln!("资源包视图：没设 RMC_RESOURCE_PACKS，画的是官方的样子");
            temp()
        }
        None => {
            if let Err(e) = make(&temp()) {
                eprintln!("资源包视图：测试包做不出来：{e}");
                std::process::exit(1);
            }
            temp()
        }
    };
    if all {
        let found = assets::packs::discover(&dir);
        println!("资源包视图：选上 {:?}", found.iter().map(|p| &p.title).collect::<Vec<_>>());
        let mut ids: Vec<String> = found.iter().map(|p| p.id.clone()).collect();
        ids.push(assets::packs::VANILLA.into());
        packswap::store(o, &ids, &found);
    }
    let _ = packswap::OTHER_DIR.set(dir);
}

/// 两个小包：泥土是纯红的，和一个旧格式的。
fn make(dir: &Path) -> Result<(), String> {
    let pack = |name: &str, meta: &str, color: [u8; 4]| -> Result<(), String> {
        let root = dir.join(name);
        let blocks = root.join("assets/minecraft/textures/block");
        std::fs::create_dir_all(&blocks).map_err(|e| e.to_string())?;
        std::fs::write(root.join("pack.mcmeta"), meta).map_err(|e| e.to_string())?;
        let px = color.repeat(256);
        for p in [root.join("pack.png"), blocks.join("dirt.png")] {
            assets::write_png(&p, 16, 16, &px).map_err(|e| e.to_string())?;
        }
        // 牛（装了 betteranimalmodels 时画的是它自己的，不看这张）
        let cow = root.join("assets/minecraft/textures/entity/cow");
        std::fs::create_dir_all(&cow).map_err(|e| e.to_string())?;
        assets::write_png(&cow.join("cow_temperate.png"), 64, 64, &color.repeat(64 * 64)).map_err(|e| e.to_string())?;
        Ok(())
    };
    pack("红泥土", r#"{"pack":{"description":[{"text":"泥土换成","color":"gray"},{"text":"纯红色","color":"red"},"，测试用"],"min_format":97,"max_format":97}}"#, [255, 0, 0, 255])?;
    pack("旧格式的包", r#"{"pack":{"description":"1.21.4 的格式","pack_format":46}}"#, [0, 80, 255, 255])
}

pub(crate) struct Play {
    step: u32,
    wait: u32,
    begun: Instant,
    /// 等着要的截图；拿到的。
    asked: bool,
    shots: Vec<gfx::Shot>,
    /// 换包期间最长的一帧（毫秒）。
    longest: f32,
    last: Instant,
    pub(crate) errors: u32,
}

impl Play {
    /// 截图是给这个视图比较用的就收下。
    pub(crate) fn takes(&self) -> bool {
        self.asked
    }

    pub(crate) fn take(&mut self, s: gfx::Shot) {
        self.asked = false;
        self.shots.push(s);
    }
}

/// 截图前等多少刻：自己要截图，不按刻数。
pub(crate) fn shot_after(test: Option<&str>) -> Option<u64> {
    split(test).map(|_| u64::MAX)
}

/// 截图里一块（左、上、右、下，像素）的平均颜色。
fn mean(s: &gfx::Shot, [x0, y0, x1, y1]: [usize; 4]) -> [f32; 3] {
    let (mut c, mut n) = ([0.0; 3], 0.0);
    for y in y0..y1 {
        for x in x0..x1 {
            (0..3).for_each(|i| c[i] += s.rgb[(y * s.width as usize + x) * 3 + i] as f32);
            n += 1.0;
        }
    }
    c.map(|v| v / n)
}

/// 画面中间那面墙（避开准星）。
fn middle(s: &gfx::Shot) -> [f32; 3] {
    let (w, h) = (s.width as usize, s.height as usize);
    mean(s, [w * 40 / 100, h * 40 / 100, w * 46 / 100, h * 46 / 100])
}

/// 左下那头牛的身子。
fn cow(s: &gfx::Shot) -> [f32; 3] {
    let (w, h) = (s.width as usize, s.height as usize);
    mean(s, [w * 21 / 100, h * 60 / 100, w * 23 / 100, h * 63 / 100])
}

/// 快捷栏第 `slot` 格的图标中间一块。
fn icon(s: &gfx::Shot, scale: usize, slot: usize) -> [f32; 3] {
    let (w, h) = (s.width as usize / scale, s.height as usize / scale);
    let (x, y) = (w / 2 - 91 + 11 + slot * 20, h - 11);
    mean(s, [(x - 2) * scale, (y - 2) * scale, (x + 2) * scale, (y + 2) * scale])
}

fn is_red(c: [f32; 3]) -> bool {
    c[0] > 60.0 && c[1] * 4.0 < c[0] && c[2] * 4.0 < c[0]
}

impl App {
    fn move_mouse(&mut self, el: &ActiveEventLoop, (x, y): (f32, f32)) {
        let k = self.gui.as_ref().map_or(1.0, |g| g.scale as f64);
        self.window_event(el, WindowId::dummy(), WindowEvent::CursorMoved { device_id: DeviceId::dummy(), position: winit::dpi::PhysicalPosition::new(x as f64 * k, y as f64 * k) });
    }

    /// 点一个包图标的左上角（选中，或者取消）。
    fn click_pack(&mut self, el: &ActiveEventLoop, id: &str) -> Result<(), String> {
        let (Some(m), Some(g)) = (self.menu.as_mut(), self.gui.as_ref()) else { return Err("菜单没开着".into()) };
        let at = m.packs().ok_or("资源包界面没开着")?.spot(g, id).ok_or_else(|| format!("界面里没有 {id}"))?;
        self.move_mouse(el, at);
        for state in [ElementState::Pressed, ElementState::Released] {
            self.window_event(el, WindowId::dummy(), WindowEvent::MouseInput { device_id: DeviceId::dummy(), state, button: MouseButton::Left });
        }
        Ok(())
    }

    fn ask_shot(&mut self, p: &mut Play) -> Result<(), String> {
        p.asked = true;
        self.renderer.as_mut().ok_or("没有渲染器")?.want_shot();
        Ok(())
    }

    /// 每帧调一次。
    pub(crate) fn packs_play_frame(&mut self, el: &ActiveEventLoop) {
        let Some(scene) = split(self.args.ui_test.as_deref()).map(str::to_string) else { return };
        if !self.in_world || self.shot_asked {
            return;
        }
        let new = || Play { step: 0, wait: 40, begun: Instant::now(), asked: false, shots: Vec::new(), longest: 0.0, last: Instant::now(), errors: 0 };
        let mut p = self.packs_play.take().unwrap_or_else(new);
        let ms = p.last.elapsed().as_secs_f32() * 1000.0;
        p.last = Instant::now();
        if self.swap.busy() {
            p.longest = p.longest.max(ms);
        }
        if p.wait > 0 {
            p.wait -= 1;
        } else if !p.asked {
            let r = if p.begun.elapsed().as_secs() > 180 { Err("等了三分钟还没走完".into()) } else { self.packs_step(el, &scene, &mut p) };
            match r {
                Ok(true) => (p.step, p.wait) = (p.step + 1, 12),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("资源包视图第 {} 步：{e}", p.step);
                    p.errors += 1;
                    self.finish_packs();
                }
            }
        }
        self.packs_play = Some(p);
    }

    /// 截最后一张，存好就退出。
    fn finish_packs(&mut self) {
        self.shot_asked = true;
        if let Some(r) = &mut self.renderer {
            r.want_shot();
        }
        if std::env::var_os("RMC_RESOURCE_PACKS").is_none() {
            let _ = std::fs::remove_dir_all(temp());
        }
    }

    fn packs_step(&mut self, el: &ActiveEventLoop, scene: &str, p: &mut Play) -> Result<bool, String> {
        let page = self.menu.as_ref().map(|m| m.page());
        let settled = self.streamer.settled() && self.pending_meshes.is_empty() && !self.swap.busy();
        // 从世界点进资源包界面的三步，和从界面一路退回世界
        let into = |me: &mut Self, k: u32| -> Result<bool, String> {
            match k {
                0 => me.pause(),
                1 => me.click_do(el, Do::Open(Page::Options))?,
                _ => me.click_do(el, Do::Open(Page::ResourcePacks))?,
            }
            Ok(true)
        };
        let out = |me: &mut Self| -> Result<bool, String> {
            match page {
                None => Ok(true),
                Some(Page::Pause) => me.click_do(el, Do::Resume).map(|()| false),
                Some(_) => me.click_do(el, Do::Back).map(|()| false),
            }
        };
        match (scene, p.step) {
            (_, 0) => {
                // 视图共用的背包在载入完成后才摆上，等它摆完
                if !settled || self.edit_test.0 == 0 {
                    return Ok(false);
                }
                let feet = self.camera.game.player.pos.floor().as_ivec3();
                let r = world::blocks::reg();
                let (dirt, stone) = (r.default_of("dirt").ok_or("没有泥土")?, r.default_of("stone").ok_or("没有石头")?);
                let mut list = Vec::new();
                for x in -5..=5 {
                    for y in 0..5 {
                        list.push(((feet + IVec3::new(x, y, 4)).to_array(), if x.abs() < 5 { dirt } else { stone }));
                    }
                }
                self.streamer.set_blocks(&list);
                let game = &mut self.camera.game;
                (game.player.y_rot, game.player.x_rot) = (0.0, 0.0);
                game.inv.items[game.inv.selected] = crate::inventory::Stack::named("dirt", 1);
                // 画面左下一头定住的牛
                game.mobs.freeze = true;
                game.mobs.spawn(sim::mob::Kind::Cow, feet.as_dvec3() + glam::DVec3::new(2.3, 0.0, 3.0), false, false);
                Ok(true)
            }
            ("screen", 1..=3) => into(self, p.step - 1),
            ("screen", 4) => {
                let id = self.menu.as_mut().and_then(|m| m.packs()).and_then(|c| c.choice.unselected.iter().find(|i| c.choice.pack(i).is_some_and(|p| p.compat == assets::packs::Compat::Compatible)).cloned()).ok_or("没有兼容的包")?;
                self.click_pack(el, &id)?;
                let c = self.menu.as_mut().and_then(|m| m.packs()).ok_or("界面没开着")?;
                if c.choice.selected != [id.clone(), assets::packs::VANILLA.into()] {
                    return Err(format!("点了 {id}，选中的是 {:?}", c.choice.selected));
                }
                // 它挪到右边最上面了，鼠标跟过去
                let at = c.spot(self.gui.as_ref().ok_or("没有界面")?, &id).ok_or("选中的不在右边")?;
                self.move_mouse(el, at);
                Ok(true)
            }
            ("screen", 5) => {
                self.finish_packs();
                Ok(false)
            }
            ("swap", 1 | 9 | 17) => {
                if !settled {
                    return Ok(false);
                }
                if p.step == 17 {
                    // 最后一张走平常的截图，存成 --out；这里先要一张比
                    println!("资源包视图：换包期间最长的一帧 {:.0} 毫秒", p.longest);
                }
                self.ask_shot(p)?;
                Ok(true)
            }
            ("swap", 2..=4) => into(self, p.step - 2),
            ("swap", 10..=12) => into(self, p.step - 10),
            ("swap", 5 | 13) => self.click_pack(el, RED).map(|()| true),
            ("swap", 6 | 14) => {
                let want = if p.step == 6 { 1 } else { 2 };
                if page == Some(Page::ResourcePacks) {
                    self.click_do(el, Do::Back)?;
                    if !self.swap.busy() {
                        return Err("点了完成，没有开始换".into());
                    }
                    return Ok(false);
                }
                Ok(self.swap.done == want)
            }
            ("swap", 7 | 15) => out(self),
            ("swap", 8 | 16) => Ok(settled),
            ("swap", 18) => {
                let [a, b, c] = &p.shots[..] else { return Err(format!("截图应有 3 张，实际 {} 张", p.shots.len())) };
                if let Some(file) = &self.args.out {
                    for (i, s) in [a, b].into_iter().enumerate() {
                        let name = format!("{}-{i}.png", file.file_stem().unwrap_or_default().to_string_lossy());
                        crate::write_shot(&file.with_file_name(name), s).map_err(|e| e.to_string())?;
                    }
                }
                let scale = self.gui.as_ref().map_or(1, |g| g.scale as usize);
                let slot = self.camera.game.inv.selected;
                let looks = [("墙", [a, b, c].map(middle)), ("牛", [a, b, c].map(cow)), ("图标", [a, b, c].map(|s| icon(s, scale, slot)))];
                for (what, [a, b, c]) in looks {
                    println!("资源包视图：{what}的颜色 换之前 {a:.0?}，换上红的 {b:.0?}，换回来 {c:.0?}");
                    if is_red(a) || !is_red(b) {
                        return Err(format!("{what}应该换上以后才是红的"));
                    }
                    if a.iter().zip(c).any(|(a, c)| (a - c).abs() > 4.0) {
                        return Err(format!("换回来以后，{what}和没换过时不一样"));
                    }
                }
                println!("资源包视图：第二次换包 {:.0} 毫秒", self.swap.took);
                self.finish_packs();
                Ok(false)
            }
            _ => Err(format!("不认得视图 packs:{scene}（只有 screen、swap）")),
        }
    }
}
