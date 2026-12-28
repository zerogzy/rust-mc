//! 光影包的截图视图（openspec 变更 shaderpack-pipeline，任务 2.6、6.1、7.1），都不读写存档：
//!
//! - `--ui-test shaderpack:<test|derivative|iterationt>[:day|night|water|indoor|dig|far|sea]`：用这个包画一处场景；`dig` 是夜里拿着火把挖铁块，
//!   `far`、`sea` 看视距外的山和海（视距 8，远景开着）。
//!   `test` 是仓库里自己写的小包（`crates/shaderpack/tests/data/测试包`），截图存好以后照 [`check`] 断言像素，不对就以退出码 1 退出。
//!   另两个从 `run/shaderpacks/` 读。
//! - `--ui-test shaderpack:image[:empty]`（openspec shaderpack-images）：测试包「图像包」，阴影写体素图、计算着色器扩散；`empty` 不摆萤石。
//!   截图存好以后照 [`check_images`] 断言像素。
//! - `--ui-test shaderpack:clouds`（openspec shaderpack-clouds）：测试包「云包」，抬头看天，只画云。截图存好以后照 [`check_clouds`] 断言像素。
//! - `--ui-test shaderpack:switch`：运行中换包：没选 → Derivative → 有语法错误的包 → 测试包 → 关掉，量后台编译时每帧多久。
//! - `--ui-test shaderpack:options[:apply|cancel]`（openspec shaderpack-options）：测试包复制到临时目录，走真实输入点进选项界面。
//!   不带场景：界面开着截一张。`apply`：点「上半边反色」、应用、等换上、回到世界截一张，断言换上之前画面照画、换上以后上面变了。
//!   `cancel`：点了以后取消，断言画面和选项文件都没变。
//! - `--ui-test shaderpack:<包>:options`：真的包，点进选项界面截一张（不改它的选项）。
//!
//! 前面的参数（`--time`、`--start`、`--size` 等）照样能改。

use crate::{App, Args, terrain_view};
use glam::IVec3;
use std::path::PathBuf;
use std::time::Instant;
use world::{AIR, BlockId};

/// 几个测试包都从仓库根目录算，找法见 [`crate::paths::Dirs::test_data`]。
const TEST_PACK: &str = "crates/shaderpack/tests/data/测试包";
const CLOUD_PACK: &str = "crates/shaderpack/tests/data/云包";
const IMAGE_PACK: &str = "crates/shaderpack/tests/data/图像包";
/// 后台编译时，一帧最多这么久（毫秒）：换包前自己量的最长一帧的倍数，和不管多快都允许的。
const SLOWER: f32 = 4.0;
const ALLOWED: f32 = 100.0;
/// 每一步最多等多少刻。
const LIMIT: u64 = 2400;

/// `shaderpack:<包>[:<场景>]`
fn split(test: &str) -> Option<(&str, &str)> {
    let rest = test.strip_prefix("shaderpack:")?;
    Some(rest.split_once(':').unwrap_or((rest, "day")))
}

/// 读完命令行以后调：没写明的参数按场景填。
pub(crate) fn prepare(a: &mut Args) {
    let Some(test) = a.ui_test.clone() else { return };
    let Some((pack, scene)) = split(&test) else { return };
    a.fov.get_or_insert(70.0);
    a.time.get_or_insert(if matches!(scene, "night" | "dig") { 17000.0 } else { 6000.0 });
    match pack {
        "switch" => return,
        "test" => a.shaderpack = Some(crate::paths::test_data(TEST_PACK).to_string_lossy().into_owned()),
        "image" => a.shaderpack = Some(crate::paths::test_data(IMAGE_PACK).to_string_lossy().into_owned()),
        "clouds" => a.shaderpack = Some(crate::paths::test_data(CLOUD_PACK).to_string_lossy().into_owned()),
        "options" => {
            // 选项文件写在包的旁边，不能写进仓库：复制一份出来用
            let to = options_dir().join("测试包");
            let _ = std::fs::remove_dir_all(options_dir());
            if let Err(e) = copy_dir(&crate::paths::test_data(TEST_PACK), &to) {
                eprintln!("光影包视图：测试包复制不出来：{e}");
                std::process::exit(1);
            }
            a.shaderpack = Some(to.to_string_lossy().into_owned());
        }
        "derivative" => a.shaderpack = Some("Derivative".into()),
        "iterationt" => a.shaderpack = Some("iterationT".into()),
        other => a.shaderpack = Some(other.into()),
    }
    // 视距小一点，画面里远景才多
    if matches!(scene, "far" | "sea") {
        a.view.get_or_insert(8);
        a.lod.get_or_insert(5);
    }
    // 屋里的在平地上盖一间；测试包要固定的画面，也用平地
    if scene == "sea" || !matches!(pack, "test" | "image" | "clouds" | "options") && !matches!(scene, "indoor" | "dig") {
        a.world_preset.get_or_insert(terrain_view::PRESET.into());
    }
}

/// 截图前等多少刻：这些包把前面的帧累起来降噪，iterationT 开头还有几秒大字。
pub(crate) fn shot_after(test: Option<&str>) -> Option<u64> {
    let (pack, scene) = split(test?)?;
    Some(match pack {
        _ if scene == "options" => u64::MAX,
        "test" | "image" | "clouds" => 60,
        "switch" | "options" => u64::MAX,
        _ => 260,
    })
}

enum Step {
    /// 换包以前量一段
    Idle,
    Pack,
    Broken,
    Test,
    Off,
    Done,
}

pub(crate) struct Switch {
    step: Step,
    since: u64,
    last: Instant,
    /// 换包以前、后台在编的时候，最长的一帧（毫秒）
    idle: f32,
    busy: f32,
    broken: PathBuf,
    shot: bool,
    pub(crate) errors: u32,
}

impl Drop for Switch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.broken);
    }
}

/// 列出来的方块里引擎有的第一个；都没有就是空气。
fn block(names: &[&str]) -> BlockId {
    names.iter().find_map(|n| world::blocks::reg().default_of(n)).unwrap_or_else(|| {
        eprintln!("光影包视图：没有方块 {names:?}");
        AIR
    })
}

impl App {
    /// 进了世界、还没加载时调：站到场景里。
    pub(crate) fn shader_view_start(&mut self) -> Result<(), String> {
        let Some(test) = self.args.ui_test.clone() else { return Ok(()) };
        let Some((pack, scene)) = split(&test) else { return Ok(()) };
        if pack == "options" {
            return if ["day", "apply", "cancel"].contains(&scene) { Ok(()) } else { Err(format!("shaderpack:options 后面只能跟 apply、cancel，不认得 {scene}")) };
        }
        if pack == "image" {
            return if ["day", "empty"].contains(&scene) { Ok(()) } else { Err(format!("shaderpack:image 后面只能跟 empty，不认得 {scene}")) };
        }
        if pack == "clouds" {
            return if scene == "day" { Ok(()) } else { Err(format!("shaderpack:clouds 后面不跟场景，不认得 {scene}")) };
        }
        if !["day", "night", "water", "indoor", "dig", "far", "sea", "options"].contains(&scene) {
            return Err(format!("不认得场景 {scene}（只有 day、night、water、indoor、dig、far、sea、options）"));
        }
        if (pack, scene) == ("test", "far") && self.args.start.is_none() {
            // 平地上空，看得见近处、远景、天空和它们的交界
            let mut at = self.camera.game.player.pos;
            let g = self.streamer.terrain().grounds(at.x.floor() as i32, at.z.floor() as i32, 4, 1).ok_or("地面还没算好")?[0];
            at.y = g.top.max(g.water) as f64 + 25.0;
            self.camera.game.place(at, 0.0, 12.0);
            return Ok(());
        }
        if pack == "switch" || pack == "test" && scene != "sea" || matches!(scene, "indoor" | "dig") || self.args.start.is_some() {
            return Ok(());
        }
        let (at, yaw, pitch) = terrain_view::find(self.streamer.terrain(), if matches!(scene, "water" | "sea") { "coast" } else { "mountain" })?;
        // 看海要背着岸，站高一点
        let (at, yaw, pitch) = if scene == "sea" { (at + glam::DVec3::Y * 40.0, yaw + 180.0, 14.0) } else { (at, yaw, pitch) };
        println!("光影包视图 {scene}：站在 {:.0} {:.0} {:.0}，朝向 {yaw} {pitch}", at.x, at.y, at.z);
        self.camera.game.place(at, yaw, pitch);
        Ok(())
    }

    /// 周围加载好以后调一次：摆方块。
    pub(crate) fn shader_view_scene(&mut self) {
        let Some((pack, scene)) = self.args.ui_test.as_deref().and_then(split) else { return };
        self.camera.game.drops.list.clear();
        self.hide_gui = scene != "dig";
        let feet = self.camera.game.player.pos.floor().as_ivec3();
        let mut list: Vec<([i32; 3], BlockId)> = Vec::new();
        if pack == "switch" {
            let broken = std::env::temp_dir().join(format!("rmc-test-{}-broken-pack", std::process::id()));
            let shaders = broken.join("shaders");
            let vertex = "#version 330 compatibility\nvoid main() { gl_Position = ftransform(); }\n";
            let fragment = "#version 330 compatibility\nvoid main() { gl_FragData[0] = vec4(没写完; }\n";
            let made = std::fs::create_dir_all(&shaders).and_then(|()| std::fs::write(shaders.join("final.vsh"), vertex)).and_then(|()| std::fs::write(shaders.join("final.fsh"), fragment));
            let errors = made.inspect_err(|e| eprintln!("写不了坏包：{e}")).is_err() as u32;
            self.shader_switch = Some(Switch { step: Step::Idle, since: self.camera.game.ticks, last: Instant::now(), idle: 0.0, busy: 0.0, broken, shot: false, errors });
            return;
        }
        if pack == "test" && matches!(scene, "far" | "sea") {
            return;
        }
        if pack == "options" || scene == "options" {
            self.options_play = Some(OptionsPlay { step: 0, wait: 40, last: Instant::now(), idle: 0.0, busy: 0.0, old_frames: 0, dropped: 0, waited: 0, errors: 0 });
        }
        if pack == "clouds" {
            self.camera.game.player.y_rot = 30.0;
            self.camera.game.player.x_rot = -75.0;
        } else if pack == "image" {
            if scene != "empty" {
                list.push(((feet + IVec3::new(0, 0, 4)).to_array(), block(&["glowstone", "sea_lantern"])));
            }
        } else if matches!(pack, "test" | "options") {
            // 正前方（朝南）3 到 9 格一池水，低头看着池子中间
            let water = block(&["water"]);
            for x in -3..=3 {
                list.extend((3..=9).map(|z| ((feet + IVec3::new(x, -1, z)).to_array(), water)));
            }
            // 池子后面一排箱子：64×64 的大图
            let chest = block(&["chest"]);
            list.extend((-3..=3).map(|x| ((feet + IVec3::new(x, 0, 10)).to_array(), chest)));
            self.camera.game.player.y_rot = 0.0;
            self.camera.game.player.x_rot = 15.0;
        } else if scene == "indoor" {
            room(feet, &mut list);
            self.camera.game.player.y_rot = 20.0;
            self.camera.game.player.x_rot = 8.0;
        } else if scene == "dig" {
            // 空手挖要 500 刻，截图时裂到一半
            list.push(((feet + IVec3::new(0, 0, 2)).to_array(), block(&["iron_block"])));
            list.push(((feet + IVec3::new(1, 0, 3)).to_array(), block(&["oak_planks"])));
            self.camera.game.player.y_rot = 0.0;
            self.camera.game.player.x_rot = 32.0;
            self.camera.game.player.set_mode(sim::player::GameMode::Survival);
            let at = self.camera.game.inv.selected;
            self.camera.game.inv.items[at] = sim::item::Stack::named("torch", 1);
        }
        if !list.is_empty() && !self.streamer.set_blocks(&list) {
            eprintln!("光影包视图：方块没摆上");
        }
        if scene == "dig" {
            self.terrain_key(crate::options::Act::Attack, true);
        }
    }

    /// 每帧调：换包视图走一步。
    pub(crate) fn shader_switch_frame(&mut self) {
        let Some(mut s) = self.shader_switch.take() else { return };
        let ms = s.last.elapsed().as_secs_f32() * 1000.0;
        s.last = Instant::now();
        let ticks = self.camera.game.ticks;
        let waited = ticks.saturating_sub(s.since);
        let name = self.renderer.as_ref().and_then(|r| r.pack_name()).map(str::to_string);
        let ready = !self.packs.busy() && self.streamer.settled();
        let fail = |s: &mut Switch, e: String| {
            eprintln!("换包：{e}");
            s.errors += 1;
        };
        let mut next = None;
        match s.step {
            Step::Idle => {
                // 头几帧还在补加载时欠下的
                if waited > 20 {
                    s.idle = s.idle.max(ms);
                }
                if waited >= 80 {
                    next = Some((Step::Pack, Some("Derivative".to_string())));
                }
            }
            Step::Pack => {
                if self.packs.busy() && name.is_none() {
                    s.busy = s.busy.max(ms);
                }
                if ready && name.is_some() && waited > 20 {
                    println!("换包：平时最长一帧 {:.1} 毫秒，后台编译时最长一帧 {:.1} 毫秒，从选到网格重做完 {waited} 刻", s.idle, s.busy);
                    let limit = (s.idle * SLOWER).max(ALLOWED);
                    if s.busy > limit {
                        let e = format!("后台编译时有一帧 {:.1} 毫秒，超过 {limit:.0}", s.busy);
                        fail(&mut s, e);
                    }
                    if !world::mesh::split() {
                        fail(&mut s, "换上了光影包，网格还是合并的".into());
                    }
                    next = Some((Step::Broken, Some(s.broken.to_string_lossy().into_owned())));
                }
            }
            Step::Broken => {
                if ready && waited > 20 && name.is_none() {
                    next = Some((Step::Test, Some(crate::paths::test_data(TEST_PACK).to_string_lossy().into_owned())));
                }
            }
            Step::Test => {
                if ready && waited > 20 && name.is_some() {
                    next = Some((Step::Off, None));
                }
            }
            Step::Off => {
                if ready && waited > 20 && name.is_none() {
                    if world::mesh::split() {
                        fail(&mut s, "关了光影包，网格还是不合并的".into());
                    }
                    println!("换包：走完了");
                    s.step = Step::Done;
                    s.since = ticks;
                }
            }
            Step::Done => {}
        }
        if let Some((step, choice)) = next {
            self.packs.choose(choice);
            (s.step, s.since) = (step, ticks);
        } else if waited > LIMIT && !matches!(s.step, Step::Done) {
            let e = format!("等了 {LIMIT} 刻还没换好（现在是 {name:?}）");
            fail(&mut s, e);
            (s.step, s.since) = (Step::Done, ticks);
        }
        if matches!(s.step, Step::Done) && ticks > s.since + 20 && !s.shot {
            s.shot = true;
            if let Some(r) = &mut self.renderer {
                r.want_shot();
            }
        }
        self.shader_switch = Some(s);
    }

    /// 截图存好以后调：测试包的画面对不对。不对的逐条打印，返回假。
    pub(crate) fn shader_view_ok(&mut self, shot: &gfx::Shot) -> bool {
        let wrong = match self.args.ui_test.as_deref().and_then(split) {
            Some(("test", "day")) => check(shot),
            Some(("image", scene)) => check_images(shot, scene != "empty"),
            Some(("clouds", _)) => check_clouds(shot, |at| self.renderer.as_mut().ok_or("没有渲染器".to_string())?.pack_clouds_at(at, 2.0)),
            Some(("test", scene @ ("far" | "sea"))) => check_far(shot, scene == "sea"),
            // 取消：和没动过一样；应用：上面三成反过来了，别处不变
            Some(("options", "cancel")) => check(shot),
            Some(("options", "apply")) => check_with_sky(shot, [51, 255, 51]),
            _ => return true,
        };
        wrong.iter().for_each(|w| eprintln!("测试包的画面不对：{w}"));
        if wrong.is_empty() {
            println!("测试包的画面断言通过");
        }
        wrong.is_empty()
    }
}

/// 云包：在画面上取一片点，照视线落在哪格云上算出该是云还是空的，和截图对。离格子边近的不看。
fn check_clouds(s: &gfx::Shot, clouds: impl FnOnce(Vec<[f32; 2]>) -> Result<Vec<Option<bool>>, String>) -> Vec<String> {
    let (w, h) = (s.width as usize, s.height as usize);
    let (mut seen, mut wrong) = ([0; 2], Vec::new());
    let points: Vec<_> = (0..64).flat_map(|j| (0..128).map(move |i| ((i * 2 + 1) * w / 256, (j * 2 + 1) * h / 128))).collect();
    let at = points.iter().map(|&(x, y)| [(x as f32 + 0.5) / w as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / h as f32 * 2.0]).collect();
    let on = match clouds(at) {
        Ok(v) => v,
        Err(e) => return vec![e],
    };
    for ((x, y), on) in points.into_iter().zip(on) {
        let Some(on) = on else { continue };
        seen[on as usize] += 1;
        // 红是朝下的法线，绿是亮度，蓝是透明度 0.8 × 0.8
        let want: [u8; 3] = if on { [255, 255, 163] } else { [0; 3] };
        let got = &s.rgb[(y * w + x) * 3..][..3];
        if got.iter().zip(want).any(|(a, b)| a.abs_diff(b) > 3) {
            wrong.push(format!("({x}, {y}) 是 {got:?}，应当是 {want:?}"));
        }
    }
    println!("云包：看了 {} 个有云的点、{} 个没云的点，{} 个不对", seen[1], seen[0], wrong.len());
    let mut out: Vec<_> = wrong.iter().take(5).cloned().collect();
    if seen.iter().any(|&n| n < 100) {
        out.push(format!("有云、没云的点各要至少 100 个，只有 {}、{}", seen[1], seen[0]));
    }
    out
}

/// 图像包（`final.fsh`）的四条竖色块：各看中间一点。
fn check_images(s: &gfx::Shot, block: bool) -> Vec<String> {
    let want = [
        ("萤石旁边的格子", if block { [255, 102, 0] } else { [0, 0, 0] }),
        ("离萤石远的格子", [0, 0, 255]),
        ("留到下一帧的图像和缓冲", [0, 255, 0]),
        ("每帧清的图像", [0, 255, 255]),
    ];
    let (w, h) = (s.width as usize, s.height as usize);
    let mut out = Vec::new();
    for (i, (what, c)) in want.into_iter().enumerate() {
        let at = (h / 2 * w + (i * 2 + 1) * w / 8) * 3;
        let got = &s.rgb[at..at + 3];
        println!("图像包 {what}：{got:?}");
        if got.iter().zip(c).any(|(a, b)| a.abs_diff(b) > 3) {
            out.push(format!("{what}是 {got:?}，应当是 {c:?}"));
        }
    }
    out
}

/// 一间 9×9、高 4 的屋子，人站在里面靠北：石砖墙、木地板、南墙有窗，里面有灯笼、箱子、工作台、书架。
fn room(feet: IVec3, list: &mut Vec<([i32; 3], BlockId)>) {
    let [brick, planks, glass, lantern, glow] = [&["stone_bricks"][..], &["oak_planks"], &["glass"], &["lantern"], &["glowstone", "shroomlight", "sea_lantern", "jack_o_lantern"]].map(block);
    let mut put = |x: i32, y: i32, z: i32, b: BlockId| list.push(((feet + IVec3::new(x, y, z)).to_array(), b));
    for x in -4..=4 {
        for z in -2..=7 {
            for y in -1..=4 {
                let wall = x == -4 || x == 4 || z == -2 || z == 7;
                let b = match y {
                    -1 | 4 => planks,
                    1 | 2 if z == 7 && (-1..=1).contains(&x) => glass,
                    _ if wall => brick,
                    _ => AIR,
                };
                put(x, y, z, b);
            }
        }
    }
    put(-3, 0, 6, block(&["crafting_table"]));
    put(-2, 0, 6, block(&["bookshelf"]));
    put(3, 0, 6, block(&["bookshelf"]));
    put(3, 0, 5, block(&["chest"]));
    put(3, 1, 6, lantern);
    put(-3, 3, 3, glow);
}

/// 远景的画面：只看下面一条色块以上的。平地（`far`）还要没有缝：一列里从上往下碰到地面以后不再有天空。
fn check_far(s: &gfx::Shot, sea: bool) -> Vec<String> {
    let (w, h) = (s.width as usize, s.height as usize);
    let rows = h * 89 / 100;
    let is = |x: usize, y: usize, c: [u8; 3]| s.rgb[(y * w + x) * 3..][..3].iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 3);
    let count = |c| (0..rows).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| is(x, y, c)).count();
    let (land, water, sky) = ([204, 102, 0], [0, 204, 204], [204, 0, 204]);
    let all = w * rows;
    let mut out = Vec::new();
    let mut least = |what: &str, c, n: usize| {
        let got = count(c);
        println!("测试包 {what}：{got} 个像素，占 {:.2}%", got as f32 * 100.0 / all as f32);
        if got < n {
            out.push(format!("{what} 只有 {got} 个像素，至少要 {n}"));
        }
    };
    least("天空", sky, all / 10);
    if sea {
        least("远处的水", water, all / 50);
        least("近处的水", [0, 0, 204], all / 50);
    } else {
        least("远处的地", land, all / 50);
        least("近处的草", [0, 204, 0], all / 10);
    }
    for (what, c) in [("还原的距离不对", [255, 0, 0]), ("画水前后的深度一样", [255, 255, 0])] {
        let n = count(c);
        if n > 0 {
            out.push(format!("{n} 个远景像素{what}"));
        }
    }
    if !sea {
        let holes: Vec<_> = (0..w).flat_map(|x| (1..rows).filter(move |&y| is(x, y, sky) && !is(x, y - 1, sky)).map(move |y| (x, y))).collect();
        if !holes.is_empty() {
            out.push(format!("地面里露出天空的缝，{} 处，头一处 {:?}", holes.len(), holes[0]));
        }
    }
    out
}

/// 选项视图用的那份测试包放在哪（一个进程一个，退出时删）。
fn options_dir() -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-{}-pack-options", std::process::id()))
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let to = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &to)? } else { std::fs::copy(e.path(), &to).map(|_| ())? }
    }
    Ok(())
}

/// 选项视图走到哪一步。
pub(crate) struct OptionsPlay {
    step: u32,
    /// 还要等几帧再走下一步
    wait: u32,
    last: Instant,
    /// 点应用以前、后台在编的时候，最长的一帧（毫秒）
    idle: f32,
    busy: f32,
    /// 后台在编的时候画了几帧（用的还是原来那套管线）
    old_frames: u32,
    /// 后台在编的时候有几帧掉回了内置的画法
    dropped: u32,
    /// 第 0 步等了几帧
    waited: u32,
    pub(crate) errors: u32,
}

impl Drop for OptionsPlay {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(options_dir());
    }
}

/// 测试包主屏上「上半边反色」那一格（`screen = <profile> INVERT_TOP …`）。
const INVERT: u16 = 1;

impl App {
    /// 每帧调：选项视图走一步。点、按都照窗口事件走。
    pub(crate) fn options_play_frame(&mut self, el: &crate::front::Quit) {
        let Some(mut p) = self.options_play.take() else { return };
        let ms = p.last.elapsed().as_secs_f32() * 1000.0;
        p.last = Instant::now();
        let busy = self.packs.busy();
        match p.step {
            0 => p.waited += 1,
            2..=5 => p.idle = p.idle.max(ms),
            6 if busy => {
                p.busy = p.busy.max(ms);
                // 后台在编的时候画面用的还是原来那个包，没有掉回内置的画法
                if self.renderer.as_ref().is_some_and(|r| r.pack_name().is_some()) {
                    p.old_frames += 1;
                } else {
                    p.dropped += 1;
                }
            }
            _ => {}
        }
        if p.wait > 0 {
            p.wait -= 1;
        } else if p.step != u32::MAX && !self.shot_asked {
            match self.options_play_step(el, &p) {
                Ok(true) => (p.step, p.wait) = (p.step + 1, 12),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("选项视图第 {} 步：{e}", p.step);
                    p.errors += 1;
                    p.step = u32::MAX;
                    self.shot_asked = true;
                    if let Some(r) = &mut self.renderer {
                        r.want_shot();
                    }
                }
            }
        }
        self.options_play = Some(p);
    }

    /// 走一步；返回假是这一步还要等。
    fn options_play_step(&mut self, el: &crate::front::Quit, p: &OptionsPlay) -> Result<bool, String> {
        use crate::gui::menu::{Do, Page};
        // 别的包（`shaderpack:<包>:options`）只打开界面截一张
        let scene = self.args.ui_test.as_deref().and_then(split).map_or("day", |s| if s.0 == "options" { s.1 } else { "day" }).to_string();
        let file = options_dir().join("测试包.txt");
        let page = self.menu.as_ref().map(|m| m.page());
        let loaded = !self.packs.busy() && self.streamer.settled() && self.renderer.as_ref().is_some_and(|r| r.pack_name().is_some());
        let on = |want: Page| if page == Some(want) { Ok(()) } else { Err(format!("应该在 {want:?}，实际是 {page:?}")) };
        match p.step {
            0 => {
                if !loaded {
                    // 包用不了（没有这个包、编不过）就别等到超时
                    return if !self.packs.busy() && p.waited > 600 { Err("光影包没有换上".into()) } else { Ok(false) };
                }
                self.pause();
            }
            1 => self.click_do(el, Do::Open(Page::Options))?,
            2 => self.click_do(el, Do::Open(Page::Video))?,
            3 => self.click_do(el, Do::Open(Page::PackOptions))?,
            4 => {
                on(Page::PackOptions)?;
                if scene == "day" {
                    // 鼠标还停在刚点过的地方，挪开，提示框别挡着格子
                    use winit::event::{DeviceId, WindowEvent};
                    let position = winit::dpi::PhysicalPosition::new(2.0, 2.0);
                    self.window_event(el,WindowEvent::CursorMoved { device_id: DeviceId::dummy(), position });
                    return Ok(true);
                }
                self.click_do(el, Do::PackCell(INVERT))?;
            }
            5 => match scene.as_str() {
                "day" => {
                    self.shot_asked = true;
                    self.renderer.as_mut().ok_or("没有渲染器")?.want_shot();
                    // 截了就不往下走了（要了截图以后不再进这里）
                    return Ok(false);
                }
                "apply" => {
                    if file.exists() || self.packs.busy() {
                        return Err("还没点应用，选项文件就写了或者包就在重编".into());
                    }
                    self.click_do(el, Do::PackApply)?;
                    if !self.packs.busy() {
                        return Err("点了应用，包没有开始重编".into());
                    }
                }
                _ => self.click_do(el, Do::PackCancel)?,
            },
            6 => {
                if !loaded {
                    return Ok(false);
                }
                let saved = shaderpack::options::read_config(&file).unwrap_or_default();
                if scene == "apply" {
                    println!("选项视图：平时最长一帧 {:.1} 毫秒，重编时画了 {} 帧、最长一帧 {:.1} 毫秒，选项文件 {saved:?}", p.idle, p.old_frames, p.busy);
                    let limit = (p.idle * SLOWER).max(ALLOWED);
                    if p.old_frames < 2 {
                        return Err(format!("重编的时候只画了 {} 帧，画面没有接着画", p.old_frames));
                    }
                    if p.dropped > 0 {
                        return Err(format!("重编的时候有 {} 帧掉回了内置的画法", p.dropped));
                    }
                    if p.busy > limit {
                        return Err(format!("重编时有一帧 {:.1} 毫秒，超过 {limit:.0}", p.busy));
                    }
                    if saved.get("INVERT_TOP").map(String::as_str) != Some("true") || saved.len() != 1 {
                        return Err(format!("选项文件里应该只有 INVERT_TOP=true，实际是 {saved:?}"));
                    }
                    on(Page::PackOptions)?;
                } else {
                    on(Page::Video)?;
                    if file.exists() {
                        return Err(format!("取消以后不该有选项文件，实际是 {saved:?}"));
                    }
                    println!("选项视图：取消以后没有选项文件，包没有重编");
                }
            }
            // 一层一层退回世界
            7 => match page {
                None => {}
                Some(Page::Pause) => {
                    self.click_do(el, Do::Resume)?;
                    return Ok(false);
                }
                Some(_) => {
                    self.click_do(el, Do::Back)?;
                    return Ok(false);
                }
            },
            8 => {
                if self.packs.busy() {
                    return Err("退出界面的时候包又重编了一次".into());
                }
                self.shot_asked = true;
                self.renderer.as_mut().ok_or("没有渲染器")?.want_shot();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// 测试包（`final.fsh`）下面一条的七个色块，和池子、草地、天空。
fn check(s: &gfx::Shot) -> Vec<String> {
    check_with_sky(s, [204, 0, 204])
}

/// `sky`：天空该是什么颜色（开了「上半边反色」是反过来的）。
fn check_with_sky(s: &gfx::Shot, sky: [u8; 3]) -> Vec<String> {
    let want: [(&str, f32, f32, [u8; 3]); 10] = [
        ("prepare、deferred、composite 依次写的目标", 0.5 / 7.0, 0.95, [255, 128, 64]),
        ("不清除的目标累加", 1.5 / 7.0, 0.95, [255, 0, 0]),
        ("worldTime", 2.5 / 7.0, 0.95, [0, 64, 0]),
        ("天空的深度", 3.5 / 7.0, 0.95, [0, 0, 255]),
        ("阴影图", 4.5 / 7.0, 0.95, [255, 255, 0]),
        ("走到 final", 5.5 / 7.0, 0.95, [0, 255, 255]),
        ("两个计算着色器、composite 依次写的目标", 6.5 / 7.0, 0.95, [128, 255, 64]),
        // 池子在正前方，避开正中间的准星
        ("水面", 0.53, 0.55, [0, 0, 204]),
        ("草方块", 0.05, 0.85, [0, 204, 0]),
        ("天空", 0.5, 0.05, sky),
    ];
    let mut out = Vec::new();
    for (what, x, y, c) in want {
        let at = ((s.height as f32 * y) as usize * s.width as usize + (s.width as f32 * x) as usize) * 3;
        let got = &s.rgb[at..at + 3];
        if got.iter().zip(c).any(|(a, b)| a.abs_diff(b) > 2) {
            out.push(format!("{what} 应是 {c:?}，画出来是 {got:?}"));
        }
    }
    // 色块条以上
    let above = &s.rgb[..s.width as usize * (s.height as usize * 89 / 100) * 3];
    let count = |c: [u8; 3]| above.chunks_exact(3).filter(|p| p.iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 2)).count();
    let (chest, blank) = (count([102, 102, 0]), count([255, 0, 0]));
    println!("测试包 箱子：{chest} 个像素，图集缩小的级是空的：{blank} 个");
    if chest < 1000 || blank > 0 {
        out.push(format!("箱子只有 {chest} 个像素（至少 1000），图集缩小的级是空的 {blank} 个（应是 0）"));
    }
    out
}
