//! 测试台：装了电脑的一整局，几个人各有一块自己收到的屏幕。两边说的话都写成字节再读回来。
//!
//! Lua 跑在另一个线程里，屏幕上的字用有期限的循环等（[`Rig::shows`]）。ROM 编在程序里，不读本机的 jar。

use cc_system_devices::client::App;
use cc_system_devices::client::screen::TermScreen;
use cc_system_devices::net::{Ask, Tell};
use cc_system_devices::{RESOURCES, setup};
use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use modapi::client::key::{KeyInput, Mods};
use modapi::client::screen::{Screen, ScreenCtx};
use modapi::{ModDef, Slot, Stack};
use modtest::{RulesDir, modjar};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::hooks::{Hooks, PayloadTarget, PayloadValue};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use world::{AIR, BlockId, STONE, reg};

static MADE: OnceLock<App> = OnceLock::new();

/// 和 `MOD` 一样，只是把句柄留下来。
static WHOLE: ModDef = ModDef {
    id: "cc_system_devices",
    deps: &[],
    init: |r| {
        let _ = MADE.set(setup(r));
    },
};

fn install() -> &'static Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS.get_or_init(|| {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("cc_system_devices", RESOURCES);
        modjar::install(jars).expect("装得上自带的数据");
        let rules = RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let built = sim::hooks::build_all(&[&WHOLE], &env).unwrap_or_else(|e| panic!("应通过启动检查：{e}"));
        Arc::new(built.install().expect("一个进程只装这一次"))
    })
}

/// 全进程只有一份钩子，它的消息队列也只有一份：同一时间只开一局。
static ONE: Mutex<()> = Mutex::new(());

pub fn st(name: &str) -> Slot {
    let s = Stack::named(name, 1);
    assert!(s.is_some(), "没有物品 {name}");
    s
}

pub fn block(name: &str) -> BlockId {
    reg().parse(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

/// 测试自己的目录，用完删。
struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 电脑放在这儿，正面朝着人。
pub const AT: IVec3 = IVec3::new(0, 64, 2);
/// 主机的玩家、后来的人。
pub const JIA: &str = "甲";
pub const YI: &str = "乙";

pub struct Rig {
    pub g: Game,
    pub w: Flat,
    hooks: Arc<Hooks>,
    /// 甲的客户端这一侧。
    pub app: App,
    /// 甲开着的界面。
    pub page: Option<TermScreen>,
    pub clipboard: Option<String>,
    /// 说给乙的。
    pub yi: Vec<Tell>,
    /// 说给甲的，屏幕不算。
    pub told: Vec<Tell>,
    /// 放在后面：电脑先关，再删它的文件。
    dir: Dir,
    _one: MutexGuard<'static, ()>,
}

impl Rig {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let hooks = install().clone();
        // 上一局没取走的
        hooks.take_payloads_to_client();
        hooks.take_payloads_to_server();
        let app = MADE.get().expect("模组应初始化过").clone();
        let dir = Dir(std::env::temp_dir().join(format!("rmc-test-cc-{}-{}", std::process::id(), N.fetch_add(1, Relaxed))));
        std::fs::create_dir_all(&dir.0).unwrap();
        let mut g = Game::new(FEET, GameMode::Survival);
        g.lv.save_dir = Some(dir.0.clone());
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks.clone());
        g.player.on_ground = true;
        g.player.flying = false;
        g.spawned = true;
        g.inv = Default::default();
        g.world_spawn = Some(IVec3::new(0, 64, 0));
        g.time.set(6000.0);
        g.set_me(Me::new(JIA, 1));
        let mut r = Self { g, w: Flat::default(), hooks, app, page: None, clipboard: None, yi: Vec::new(), told: Vec::new(), dir, _one: one };
        r.tick();
        r
    }

    /// 往 `id` 号电脑的盘里写一个文件。
    pub fn write(&self, id: u32, name: &str, data: impl AsRef<[u8]>) {
        let disk = self.dir.0.join("computercraft/computer").join(id.to_string());
        std::fs::create_dir_all(&disk).unwrap();
        std::fs::write(disk.join(name), data).unwrap();
    }

    pub fn edit<T>(&mut self, f: impl FnOnce(&mut Edits) -> T) -> T {
        edit(&mut self.w, &mut self.g.lv, f)
    }

    pub fn put(&mut self, name: &str, p: IVec3) {
        let id = block(name);
        self.edit(|e| e.set(p, id));
        assert_eq!(self.at(p), id, "{name} 应放上了");
    }

    pub fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 再来一个人，站在甲旁边。返回他的编号。
    pub fn join(&mut self) -> u32 {
        let mut s = Someone::new(Me::new(YI, 2), GameMode::Survival);
        s.player = Player::new(FEET + DVec3::X, GameMode::Survival);
        (s.player.on_ground, s.spawned) = (true, true);
        self.g.join(s)
    }

    /// 写成字节再读出来。
    fn wire(&self, kind: usize, v: &PayloadValue) -> PayloadValue {
        let t = &self.hooks.payload_types()[kind];
        let bytes = (t.encode)(&**v).unwrap_or_else(|e| panic!("写不成包：{e}"));
        (t.decode)(&bytes).unwrap_or_else(|e| panic!("读不出来：{e}"))
    }

    /// 走一刻：甲的界面走一刻，说给各人的各自收下。
    pub fn tick(&mut self) {
        self.g.player.vitals.food = 20;
        if let Some(p) = &mut self.page {
            p.tick();
        }
        self.deliver(None);
        self.g.tick(&mut self.w, &mut NoHost::default());
        self.receive();
    }

    /// 客户端要说的交给服务端。`None` 是甲说的。
    fn deliver(&mut self, id: Option<u32>) {
        for (kind, v) in self.hooks.take_payloads_to_server() {
            let v = self.wire(kind, &v);
            let w = &mut self.w;
            match id {
                None => self.g.payload(kind, &v, JIA, w),
                Some(id) => self.g.as_player(id, |g| g.payload(kind, &v, YI, w)).expect("人在"),
            }
        }
    }

    fn receive(&mut self) {
        for (kind, to, v) in self.hooks.take_payloads_to_client() {
            let t = self.wire(kind, &v).downcast_ref::<Tell>().expect("是 Tell").clone();
            match to {
                PayloadTarget::Player(n) if n == YI => {
                    self.yi.push(t);
                    continue;
                }
                PayloadTarget::Player(n) => assert_eq!(n, JIA),
                PayloadTarget::Sender => {}
                _ => panic!("电脑的事不该说给所有人：{t:?}"),
            }
            if matches!(t, Tell::Open { .. } | Tell::Close | Tell::Looks(_)) {
                self.app.tell(t.clone());
            }
            match &t {
                Tell::Open { id, pocket } => {
                    let mut p = TermScreen::new(self.app.clone(), *id, *pocket);
                    with_ctx(&self.app, None, |cx| p.init(cx));
                    self.page = Some(p);
                }
                Tell::Close => self.page = None,
                Tell::Screen(_) => {
                    self.app.tell(t);
                    continue;
                }
                _ => {}
            }
            self.told.push(t);
        }
    }

    /// 乙从网上发来一件事。
    pub fn yi_says(&mut self, id: u32, a: Ask) {
        self.deliver(None);
        self.app.ask(a);
        self.deliver(Some(id));
        self.receive();
    }

    /// 右键电脑朝着人的那一面。
    pub fn click(&mut self) {
        let hit = hit();
        self.g.act(Action::UseItemOn { hit }, &mut self.w);
        self.tick();
    }

    pub fn yi_clicks(&mut self, id: u32) {
        let (hit, w) = (hit(), &mut self.w);
        self.g.as_player(id, |g| drop(g.act(Action::UseItemOn { hit }, w))).expect("人在");
        self.tick();
    }

    /// 放一台、右键打开，等它开好机。返回编号。
    #[track_caller]
    pub fn open(&mut self) -> u32 {
        self.put("cc_system_devices:system_computer[facing=north,state=off]", AT);
        self.click();
        let id = self.opened();
        self.shows("开好机", |r| r.rows().iter().any(|l| l == ">"));
        id
    }

    /// 刚打开的是几号。
    #[track_caller]
    pub fn opened(&mut self) -> u32 {
        self.told.iter().rev().find_map(|t| if let Tell::Open { id, .. } = t { Some(*id) } else { None }).expect("没有打开电脑")
    }

    /// 甲的界面上的每一行，去掉行尾的空格。
    pub fn rows(&self) -> Vec<String> {
        self.page.as_ref().and_then(|p| p.out()).map_or_else(Vec::new, |o| rows(&o))
    }

    pub fn on(&self) -> bool {
        self.page.as_ref().and_then(|p| p.out()).is_some_and(|o| o.on)
    }

    /// 乙最后收到的屏幕。
    pub fn yi_rows(&self) -> Option<Vec<String>> {
        self.yi.iter().rev().find_map(|t| if let Tell::Screen(s) = t { Some(rows(&s.out)) } else { None })
    }

    /// 等到这样，最多 20 秒。
    #[track_caller]
    pub fn shows(&mut self, what: &str, ok: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            self.tick();
            if ok(self) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}\n开着 {}，屏幕：{:#?}", self.on(), self.rows());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    pub fn line(&mut self, line: &str) {
        self.shows(line, |r| r.rows().iter().any(|l| l == line));
    }

    pub fn page(&mut self) -> &mut TermScreen {
        self.page.as_mut().expect("开着电脑的界面")
    }

    pub fn press(&mut self, key: i32, ctrl: bool) {
        let k = KeyInput { key, mods: Mods { ctrl, ..Default::default() }, repeat: false };
        let (app, text) = (self.app.clone(), self.clipboard.clone());
        with_ctx(&app, text, |cx| self.page().key_pressed(&k, cx));
    }

    pub fn release(&mut self, key: i32) {
        self.page().key_released(&KeyInput { key, mods: Mods::default(), repeat: false });
    }

    /// 按一下再松开，`c` 是系统给的字。
    pub fn key(&mut self, key: i32, c: Option<char>) {
        self.press(key, false);
        if let Some(c) = c {
            self.page().char_typed(c);
        }
        self.release(key);
    }

    /// 打一行小写字母和空格，不回车。
    pub fn types(&mut self, text: &str) {
        for c in text.chars() {
            let key = if c == ' ' { 44 } else { hid(c) };
            self.key(key, Some(c));
        }
    }

    pub fn enter(&mut self) {
        self.key(40, None);
    }
}

fn hit() -> BlockHit {
    BlockHit { pos: AT, normal: IVec3::NEG_Z, point: AT.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), inside: false }
}

/// 字母键的键码。
pub fn hid(c: char) -> i32 {
    assert!(c.is_ascii_lowercase(), "没写 {c} 是哪个键");
    c as i32 - 'a' as i32 + 4
}

pub fn rows(o: &computer::Out) -> Vec<String> {
    o.term.text.chunks(o.term.w).map(|r| String::from_utf8_lossy(r).trim_end().to_string()).collect()
}

fn with_ctx<T>(app: &App, clipboard: Option<String>, f: impl FnOnce(&mut ScreenCtx) -> T) -> T {
    f(&mut ScreenCtx { width: 427, height: 240, widgets: &mut Vec::new(), font_width: &mut |_| 0, screens: app.screens(), inventory_key: None, clipboard: &mut || clipboard.clone() })
}
