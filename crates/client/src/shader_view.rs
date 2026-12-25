//! 光影包的截图视图（openspec 变更 shaderpack-pipeline，任务 2.6、6.1、7.1），都不读写存档：
//!
//! - `--ui-test shaderpack:<test|derivative|iterationt>[:day|night|water|indoor|dig|far|sea]`：用这个包画一处场景；`dig` 是夜里拿着火把挖铁块，
//!   `far`、`sea` 看视距外的山和海（视距 8，远景开着）。
//!   `test` 是仓库里自己写的小包（`crates/shaderpack/tests/data/测试包`），截图存好以后照 [`check`] 断言像素，不对就以退出码 1 退出。
//!   另两个从 `run/shaderpacks/` 读。
//! - `--ui-test shaderpack:switch`：运行中换包：没选 → Derivative → 有语法错误的包 → 测试包 → 关掉，量后台编译时每帧多久。
//!
//! 前面的参数（`--time`、`--start`、`--size` 等）照样能改。

use crate::{App, Args, terrain_view};
use glam::IVec3;
use std::path::PathBuf;
use std::time::Instant;
use world::{AIR, BlockId};

const TEST_PACK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../shaderpack/tests/data/测试包");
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
    a.minimap = false;
    a.fov.get_or_insert(70.0);
    a.time.get_or_insert(if matches!(scene, "night" | "dig") { 17000.0 } else { 6000.0 });
    match pack {
        "switch" => return,
        "test" => a.shaderpack = Some(TEST_PACK.into()),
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
    if scene == "sea" || pack != "test" && !matches!(scene, "indoor" | "dig") {
        a.world_preset.get_or_insert(terrain_view::PRESET.into());
    }
}

/// 截图前等多少刻：这些包把前面的帧累起来降噪，iterationT 开头还有几秒大字。
pub(crate) fn shot_after(test: Option<&str>) -> Option<u64> {
    let (pack, _) = split(test?)?;
    Some(match pack {
        "test" => 60,
        "switch" => u64::MAX,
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
        if !["day", "night", "water", "indoor", "dig", "far", "sea"].contains(&scene) {
            return Err(format!("不认得场景 {scene}（只有 day、night、water、indoor、dig、far、sea）"));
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
        if pack == "test" {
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
                    next = Some((Step::Test, Some(TEST_PACK.to_string())));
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
    pub(crate) fn shader_view_ok(&self, shot: &gfx::Shot) -> bool {
        let wrong = match self.args.ui_test.as_deref().and_then(split) {
            Some(("test", "day")) => check(shot),
            Some(("test", scene @ ("far" | "sea"))) => check_far(shot, scene == "sea"),
            _ => return true,
        };
        wrong.iter().for_each(|w| eprintln!("测试包的画面不对：{w}"));
        if wrong.is_empty() {
            println!("测试包的画面断言通过");
        }
        wrong.is_empty()
    }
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

/// 测试包（`final.fsh`）下面一条的七个色块，和池子、草地、天空。
fn check(s: &gfx::Shot) -> Vec<String> {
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
        ("天空", 0.5, 0.05, [204, 0, 204]),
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
