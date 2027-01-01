//! 照脚本走的试玩，`--ui-test script:<脚本.json>`：设置、命令、按键、拍照都写在文件里，换一种看法不用重新编译。
//!
//! 没写 `connect` 时开一个平地世界；写了就从标题画面连过去，
//! 可以开两个客户端互相看。世界在临时目录（`rmc-test-` 开头），做完就删，不读也不写用户的设置。
//! `connect: "item-data"` 启动本机临时专用服务器。两份物品脚本按 `--size 1280x720 --mods vanilla_extra,sophisticatedbackpacks` 写；
//! 单人由 `beside_play::prepare` 启动服务端线程。
//!
//! ```json
//! { "options": {"mainHand": "left"}, "connect": "127.0.0.1:25565",
//!   "steps": [{"say": "/time set noon"}, {"wait": 500}, "shot", {"film": [8, 200]}, {"hold": "Attack"}] }
//! ```
//!
//! `options` 的写法同 `options.json`。拍的存成 `<--out 的文件名>-01.png`、`-02.png`……，走完再拍一张存到 `--out`。
//! 脚本写错、哪一步做不了时以退出码 1 退出。

use crate::gui::menu::{Menu, Page};
use crate::multiplayer_play::Host;
use crate::options::{Act, Opt, Options};
use crate::{App, Args, Quit};
use serde::Deserialize;
use sim::alchemy::{Potion, PotionContents};
use sim::item::{Burst, Firework, Name, Slot, Stack};
use sim::player::GameMode;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use vanilla_extra::banner::{Layer, set_layers};

/// 最多等多久进到世界里。
const LIMIT: Duration = Duration::from_secs(90);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    #[serde(default)]
    options: serde_json::Map<String, serde_json::Value>,
    /// 连哪个服务器（`主机:端口` 或本机临时服 `item-data`）。
    connect: Option<String>,
    steps: VecDeque<Step>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "snake_case")]
enum Step {
    /// 在聊天栏里说一句，`/` 开头是命令。
    Say(String),
    /// 在本机临时专用服务器的控制台执行一条命令。
    Console(String),
    /// 在服务端放好物品。
    ItemData,
    /// 等客户端收到物品，逐格核对后才继续。
    CheckItemData,
    /// 等多少毫秒。
    Wait(u64),
    Shot,
    /// 连拍：几张、隔多少毫秒。
    Film(u32, u64),
    /// 按下再松开、按住、松开，名字是 [`Act`] 的。
    Key(Act),
    Hold(Act),
    Release(Act),
    /// 偏航、俯仰。
    Look(f32, f32),
    /// 鼠标移到（界面像素，左上角是 0 0）、移过去点一下左键、移过去滚几格。
    Point(f32, f32),
    Click(f32, f32),
    Wheel(f32, f32, f32),
    /// 在游戏里打开菜单的一页。
    Page(String),
    /// 关掉开着的容器界面（同按 Esc），没有就关掉菜单。`key` 不经过界面，开着容器时用它按物品栏键会直接换成物品栏。
    Close,
    /// 改几项设置，写法同 `options`，马上生效。
    Options(serde_json::Map<String, serde_json::Value>),
    /// 藏起抬头显示和手。
    HideGui(bool),
}

pub(crate) struct ScriptPlay {
    script: Script,
    options: Options,
    /// 什么时候走下一步。
    next: Instant,
    began: Instant,
    /// 连拍还剩几张、隔多久。
    film: (u32, Duration),
    shots: u32,
    asked: bool,
    saving: Vec<std::thread::JoinHandle<Result<(), String>>>,
    host: Option<Host>,
    item_data: Option<([Slot; 6], Instant)>,
    pub(crate) errors: u32,
}

impl ScriptPlay {
    /// 要的那张还没拿到。
    pub(crate) fn takes(&self) -> bool {
        self.asked
    }
}

fn path(a: &Args) -> Option<&str> {
    a.ui_test.as_deref()?.strip_prefix("script:")
}

/// 在现在的设置上改几项。
fn changed(o: &Options, map: &serde_json::Map<String, serde_json::Value>) -> Result<Options, String> {
    let mut v = serde_json::to_value(o).map_err(|e| e.to_string())?;
    let all = v.as_object_mut().ok_or("设置不是一张表")?;
    for (k, x) in map {
        if !all.contains_key(k) {
            return Err(format!("设置里没有 {k}"));
        }
        all.insert(k.clone(), x.clone());
    }
    Options::parse(&v.to_string())
}

fn read(at: &str) -> Result<Script, String> {
    let s = std::fs::read_to_string(at).map_err(|e| format!("{at}：{e}"))?;
    serde_json::from_str(&s).map_err(|e| format!("{at}：{e}"))
}

/// 开窗口之前：读脚本、换设置。写错了当场退出。
pub(crate) fn load(a: &Args, o: &mut Options) -> Option<ScriptPlay> {
    let script = path(a).map(read)?;
    let done = script.and_then(|s| Ok((changed(o, &s.options)?, s)));
    let (options, script) = done.unwrap_or_else(|e| {
        eprintln!("脚本试玩：{e}");
        std::process::exit(1)
    });
    *o = options.clone();
    let now = Instant::now();
    Some(ScriptPlay { script, options, next: now, began: now, film: (0, Duration::ZERO), shots: 0, asked: false, saving: Vec::new(), host: None, item_data: None, errors: 0 })
}

/// 两条试玩路径共用的六格快捷栏，按脚本检查的顺序摆放。
fn sample_stacks() -> Result<[Slot; 6], String> {
    let stack = |name, count| Stack::named(name, count).ok_or_else(|| format!("没有物品 {name}（背包需要 --mods sophisticatedbackpacks）"));
    let sharpness = sim::components::try_load(r#"{"minecraft:enchantments":{"minecraft:sharpness":2}}"#, usize::MAX).ok_or("读不出锋利 II")?;
    let sword = stack("diamond_sword", 1)?.with_title(Name::new("斩铁")).with_comps(sharpness);
    let mut potion = stack("potion", 1)?;
    PotionContents {
        potion: Some(Potion::parse("minecraft:swiftness").ok_or("没有迅捷药水")?),
        custom_color: Some(255),
        custom_effects: Vec::new(),
        custom_name: None,
    }.put(&mut potion);
    let shulker = stack("shulker_box", 1)?.with_contents(vec![
        Some(stack("stone", 64)?), Some(stack("diamond", 3)?), Some(stack("egg", 16)?),
    ]);
    let backpack = stack("sophisticatedbackpacks:backpack", 1)?;
    let mut banner = stack("white_banner", 1)?;
    set_layers(&mut banner, &[Layer::new("circle", "red").ok_or("没有红色圆形旗帜图案")?]);
    let rocket = stack("firework_rocket", 64)?.with_firework(&Firework {
        flight: 1,
        bursts: vec![Burst { shape: 1, colors: vec![0xB3312C, 0xEB8844], fade: vec![0x6689D3], trail: true, twinkle: true }],
    });
    Ok([sword, potion, shulker, backpack, banner, rocket].map(Some))
}

fn install_item_data(g: &mut ::game::Game, items: [Slot; 6]) {
    g.set_personal_game_type(GameMode::Survival);
    g.inv.items[..items.len()].clone_from_slice(&items);
    g.inv.selected = 0;
}

/// 从标题画面开始的。
pub(crate) fn connects(p: &Option<ScriptPlay>) -> bool {
    p.as_ref().is_some_and(|p| p.script.connect.is_some())
}

impl App {
    /// 每帧调：到时候了走一步。
    pub(crate) fn script_play(&mut self, el: &Quit) {
        let Some(mut p) = self.script_play.take() else { return };
        if self.renderer.is_some() && !self.shot_asked && !p.asked && p.errors == 0 && Instant::now() >= p.next {
            if let Err(e) = self.script_step(el, &mut p) {
                eprintln!("脚本试玩：{e}");
                p.errors += 1;
                self.script_end(&mut p);
            }
        }
        self.script_play = Some(p);
    }

    fn script_end(&mut self, p: &mut ScriptPlay) {
        for s in p.saving.drain(..) {
            if let Err(e) = s.join().unwrap_or_else(|_| Err("存图的线程崩了".into())) {
                eprintln!("脚本试玩：{e}");
                p.errors += 1;
            }
        }
        println!("脚本试玩做完，拍了 {} 张，出错 {} 处", p.shots, p.errors);
        self.shot_asked = true;
        if let Some(r) = self.renderer.as_mut() {
            r.want_shot();
        }
    }

    /// 中途拍的一张画好了。
    pub(crate) fn script_shot(&mut self, s: gfx::Shot) {
        let (Some(p), Some(out)) = (self.script_play.as_mut(), &self.args.out) else { return };
        p.asked = false;
        p.shots += 1;
        let name = out.file_stem().unwrap_or_default().to_string_lossy();
        let path = out.with_file_name(format!("{name}-{:02}.png", p.shots));
        p.saving.push(std::thread::spawn(move || crate::write_shot(&path, &s).map_err(|e| format!("{} 没存上：{e}", path.display()))));
    }

    fn script_step(&mut self, el: &Quit, p: &mut ScriptPlay) -> Result<(), String> {
        if let Some(at) = p.script.connect.take_if(|_| self.menu.is_some()) {
            let at = if at == "item-data" {
                let host = Host::start("item-data")?;
                let address = host.address.strip_prefix("quic://").ok_or("服务器没有 QUIC 地址")?.to_owned();
                p.host = Some(host);
                address
            } else {
                at
            };
            let (host, port) = at.rsplit_once(':').and_then(|(h, n)| Some((h, n.parse().ok()?))).ok_or_else(|| format!("{at} 不是 主机:端口"))?;
            let Some(g) = self.gui.as_mut() else { return Err("界面还没好".into()) };
            Menu::transfer(g, &self.options, host, port);
            self.menu = Some(Menu::left_server(g, &self.options));
            return Ok(());
        }
        if !self.in_world || self.load_done.is_none() {
            return if p.began.elapsed() > LIMIT { Err("一直没进到世界里".into()) } else { Ok(()) };
        }
        let now = Instant::now();
        if p.film.0 > 0 {
            p.film.0 -= 1;
            p.next = now + p.film.1;
            return self.script_ask(p);
        }
        match p.script.steps.pop_front() {
            None => self.script_end(p),
            Some(Step::Say(line)) => self.say_line(&line),
            Some(Step::Console(line)) => {
                p.host.as_ref().ok_or("没有本机临时专用服务器")?.console.send(line).map_err(|_| "服务器停了")?;
            }
            Some(Step::ItemData) => {
                let expected = sample_stacks()?;
                let items = expected.clone();
                if let Some(host) = &p.host {
                    host.jobs.send(Box::new(move |g| {
                        // 本机临时服只有这次试玩的玩家。
                        if let [id] = g.ids().as_slice() {
                            let _ = g.as_player(*id, |g| install_item_data(g, items));
                        }
                    })).map_err(|_| "服务器停了")?;
                } else {
                    let beside = self.camera.local.beside.as_ref().ok_or("单人物品数据试玩需要 --server-thread")?;
                    beside.post(move |g, _| install_item_data(g, items));
                }
                p.item_data = Some((expected, Instant::now() + Duration::from_secs(5)));
            }
            Some(Step::CheckItemData) => {
                let (expected, deadline) = p.item_data.as_ref().ok_or("还没有布置物品")?;
                let game = &self.camera.game;
                let got = &game.inv.items[..expected.len()];
                if got == expected.as_slice() && game.player.mode == GameMode::Survival {
                    p.item_data = None;
                } else if now >= *deadline {
                    if let Some(i) = got.iter().zip(expected).position(|(got, want)| got != want) {
                        return Err(format!("快捷栏第 {} 格收到 {:?}，应为 {:?}", i + 1, got[i], expected[i]));
                    }
                    return Err(format!("应收到生存模式，实为 {:?}", game.player.mode));
                } else {
                    p.script.steps.push_front(Step::CheckItemData);
                    p.next = now + Duration::from_millis(50);
                }
            }
            Some(Step::Wait(ms)) => p.next = now + Duration::from_millis(ms),
            Some(Step::Shot) => return self.script_ask(p),
            Some(Step::Film(n, ms)) => p.film = (n, Duration::from_millis(ms)),
            Some(Step::Key(a)) => {
                self.bind_event(self.options.bind(a), true, false);
                self.bind_event(self.options.bind(a), false, false);
            }
            Some(Step::Hold(a)) => self.bind_event(self.options.bind(a), true, false),
            Some(Step::Release(a)) => self.bind_event(self.options.bind(a), false, false),
            Some(Step::Look(yaw, pitch)) => (self.camera.game.player.y_rot, self.camera.game.player.x_rot) = (yaw, pitch),
            Some(Step::Point(x, y)) => self.point_at(el, x, y),
            Some(Step::Click(x, y)) => self.click_at(el, x, y),
            Some(Step::Wheel(x, y, lines)) => self.wheel_at(el, lines, x, y),
            Some(Step::Page(name)) => {
                let page = Page::parse(&name).ok_or_else(|| format!("没有 {name} 这一页"))?;
                self.pause();
                if let (Some(m), Some(g)) = (self.menu.as_mut(), self.gui.as_ref()) {
                    m.open(page, g, &self.options);
                }
            }
            Some(Step::Close) if self.gui.as_ref().is_some_and(|g| g.screen.is_some()) => self.close_screen(),
            Some(Step::Close) => self.menu = None,
            Some(Step::HideGui(hide)) => self.hide_gui = hide,
            Some(Step::Options(map)) => {
                p.options = changed(&p.options, &map)?;
                self.options = p.options.clone();
                // 有后续动作的几项；别的下一帧自己照着新的画
                for o in [Opt::RenderDistance, Opt::MipmapLevels, Opt::MainHand] {
                    self.apply_option(o);
                }
            }
        }
        Ok(())
    }

    fn script_ask(&mut self, p: &mut ScriptPlay) -> Result<(), String> {
        if self.args.out.is_none() {
            return Err("要拍照得写 --out".into());
        }
        p.asked = true;
        if let Some(r) = self.renderer.as_mut() {
            r.want_shot();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_read_and_reject() {
        let s: Script = serde_json::from_str(r#"{"steps": [{"say": "/seed"}, {"film": [8, 200]}, "shot", {"hold": "Attack"}, {"look": [0, 5.5]}, {"point": [10, 20.5]}, {"click": [1, 2]}, {"wheel": [1, 2, -1]}, {"options": {"ao": false}}]}"#).unwrap();
        assert_eq!(s.steps.len(), 9);
        assert!(matches!(s.steps[1], Step::Film(8, 200)));
        assert!(serde_json::from_str::<Script>(r#"{"steps": ["dance"]}"#).is_err());
        assert!(serde_json::from_str::<Script>(r#"{"step": []}"#).is_err());
        let o = changed(&Options::default(), &serde_json::from_str(r#"{"ao": false}"#).unwrap()).unwrap();
        assert!(!o.smooth_lighting);
        assert!(changed(&o, &serde_json::from_str(r#"{"smooth": false}"#).unwrap()).is_err(), "名字写错了要报");
    }
}
