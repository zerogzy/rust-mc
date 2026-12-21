//! CC 电脑（CC:Tweaked 的内核 + cc_sable_control 的系统设备 API）。
//!
//! 所有电脑的 Lua 都在一个后台线程（"cc"）里跑；游戏这边通过 [`Host`] 发命令、读结果：
//! - 命令：开机、关机、重启、事件（按键、红石……）、每刻、位置、主线程任务的结果。
//! - 结果（[`Shared`]）：每台电脑的屏幕、开没开、标签、红石输出、Unicode 字形表、声音；要主线程做的任务（雷达、口袋定位）。
//!
//! 原版是 Cobalt（Java 写的 Lua 5.2）；这里用官方 Lua 5.2，ROM（bios.lua + rom/）原样编进来。

pub mod term;
pub mod vfs;
mod date;
mod machine;
mod pack;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};

pub use term::Term;

/// 在 Lua 和游戏之间传的值（事件参数、任务结果、调制解调器的内容）。
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Nil,
    Bool(bool),
    Num(f64),
    Str(Vec<u8>),
    /// 表：按顺序的键值对。
    Table(Vec<(Val, Val)>),
}

impl Val {
    pub fn s(s: &str) -> Self {
        Val::Str(s.as_bytes().to_vec())
    }

    pub fn n(x: impl Into<f64>) -> Self {
        Val::Num(x.into())
    }

    /// 键都是字符串的表。
    pub fn map(kv: Vec<(&str, Val)>) -> Self {
        Val::Table(kv.into_iter().map(|(k, v)| (Val::s(k), v)).collect())
    }

    /// 1..n 的数组。
    pub fn list(v: Vec<Val>) -> Self {
        Val::Table(v.into_iter().enumerate().map(|(i, v)| (Val::Num(i as f64 + 1.0), v)).collect())
    }

    pub fn vec3(x: f64, y: f64, z: f64) -> Self {
        Val::map(vec![("x", Val::Num(x)), ("y", Val::Num(y)), ("z", Val::Num(z))])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 系统高级电脑（51×19）。
    Computer,
    /// 系统高级口袋电脑（26×20）。
    Pocket,
}

impl Kind {
    pub fn size(self) -> (usize, usize) {
        match self {
            Kind::Computer => (51, 19),
            Kind::Pocket => (26, 20),
        }
    }
}

/// 要游戏主线程做的事（@LuaFunction(mainThread = true)）：做完用 [`Host::finish`] 交回结果。
#[derive(Clone, Debug)]
pub struct Task {
    pub computer: u32,
    pub id: u32,
    /// "radar.position" / "radar.scan" / "radar.living" / "radar.projectiles" / "radar.structures" / "pocketloc.state"
    pub what: &'static str,
    pub args: Vec<Val>,
}

/// 内置扬声器要放的声音（在电脑的位置放）。
#[derive(Clone, Debug)]
pub struct Sound {
    pub computer: u32,
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
}

/// audio.play 的一段 mp3（客户端按位置放）。
#[derive(Clone, Debug)]
pub struct Playback {
    pub id: String,
    pub bytes: Arc<Vec<u8>>,
    pub looping: bool,
    pub volume: f32,
    pub range: f32,
    pub duration: f64,
}

/// 一台电脑往外给的东西。
#[derive(Clone, Debug)]
pub struct Out {
    pub kind: Kind,
    pub on: bool,
    pub term: Term,
    /// 屏幕每变一次加一。
    pub version: u64,
    pub label: Option<String>,
    /// 六个面（bottom, top, back, front, right, left）的红石输出、捆绑线输出。
    pub rs: [u8; 6],
    pub bundled: [u16; 6],
    /// unicode.encode 的动态字形：码 → 字。
    pub glyphs: Vec<(u8, String)>,
    pub audio: Vec<Playback>,
    /// speaker.playAudio 的样本（-128..127，48kHz）：(编号, 样本, 音量)；客户端放了就删。
    pub pcm: Vec<(u64, Arc<Vec<i8>>, f32)>,
    /// 流被停掉的次数（变了客户端就停掉正在放的）。
    pub pcm_stops: u64,
    /// audio.setVolume / setRange 现在的值（AudioApi 按它发开始和位置包）。
    pub audio_volume: f32,
    pub audio_range: f32,
}

#[derive(Default)]
pub struct Shared {
    pub computers: HashMap<u32, Out>,
    pub tasks: Vec<Task>,
    pub sounds: Vec<Sound>,
}

pub(crate) enum Cmd {
    Dir(PathBuf),
    TurnOn { id: u32, kind: Kind, label: Option<String> },
    Shutdown(u32),
    Reboot(u32),
    /// 拿走（方块拆了、口袋电脑没人拿着）：关机、不留结果。
    Remove(u32),
    Event(u32, String, Vec<Val>),
    /// 每游戏刻：世界时间（getDayTime）、总刻数。
    Tick { day_time: i64, game_time: i64 },
    Pos { id: u32, pos: [f64; 3], block: [i32; 3] },
    /// 红石输入（六个面）、捆绑线输入。
    Input { id: u32, rs: [u8; 6], bundled: [u16; 6] },
    Label(u32, Option<String>),
    Finish { computer: u32, task: u32, result: Result<Vec<Val>, String> },
}

#[derive(Clone)]
pub struct Host {
    tx: Sender<Cmd>,
    pub shared: Arc<Mutex<Shared>>,
}

impl Host {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let s = shared.clone();
        std::thread::Builder::new().name("cc".into()).stack_size(16 << 20).spawn(move || machine::run(rx, s)).expect("开不了 cc 线程");
        Self { tx, shared }
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    /// 存电脑文件的目录（<世界>/computercraft）。
    pub fn set_dir(&self, dir: PathBuf) {
        self.send(Cmd::Dir(dir));
    }

    pub fn turn_on(&self, id: u32, kind: Kind, label: Option<String>) {
        self.send(Cmd::TurnOn { id, kind, label });
    }

    pub fn shutdown(&self, id: u32) {
        self.send(Cmd::Shutdown(id));
    }

    pub fn reboot(&self, id: u32) {
        self.send(Cmd::Reboot(id));
    }

    pub fn remove(&self, id: u32) {
        self.send(Cmd::Remove(id));
    }

    pub fn queue(&self, id: u32, name: &str, args: Vec<Val>) {
        self.send(Cmd::Event(id, name.to_string(), args));
    }

    pub fn tick(&self, day_time: i64, game_time: i64) {
        self.send(Cmd::Tick { day_time, game_time });
    }

    pub fn set_pos(&self, id: u32, pos: [f64; 3], block: [i32; 3]) {
        self.send(Cmd::Pos { id, pos, block });
    }

    pub fn set_input(&self, id: u32, rs: [u8; 6], bundled: [u16; 6]) {
        self.send(Cmd::Input { id, rs, bundled });
    }

    pub fn set_label(&self, id: u32, label: Option<String>) {
        self.send(Cmd::Label(id, label));
    }

    pub fn finish(&self, computer: u32, task: u32, result: Result<Vec<Val>, String>) {
        self.send(Cmd::Finish { computer, task, result });
    }

    /// 拿走要主线程做的任务和要放的声音。
    pub fn take(&self) -> (Vec<Task>, Vec<Sound>) {
        let mut s = self.shared.lock().unwrap();
        (std::mem::take(&mut s.tasks), std::mem::take(&mut s.sounds))
    }

    /// 一台电脑现在的样子（拷一份）。
    pub fn get(&self, id: u32) -> Option<Out> {
        self.shared.lock().unwrap().computers.get(&id).cloned()
    }

    /// 只看开没开、标签、红石输出（不拷屏幕）。
    pub fn state(&self, id: u32) -> Option<(bool, bool, Option<String>, [u8; 6], [u16; 6])> {
        self.shared.lock().unwrap().computers.get(&id).map(|o| (o.on, o.on && o.term.cursor_visible(), o.label.clone(), o.rs, o.bundled))
    }
}

impl Default for Host {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn drain(rx: &Receiver<Cmd>, block: bool) -> Option<Vec<Cmd>> {
    let mut v = Vec::new();
    if block {
        match rx.recv() {
            Ok(c) => v.push(c),
            Err(_) => return None,
        }
    }
    loop {
        match rx.try_recv() {
            Ok(c) => v.push(c),
            Err(TryRecvError::Empty) => return Some(v),
            Err(TryRecvError::Disconnected) => return if v.is_empty() { None } else { Some(v) },
        }
    }
}

/// IDAssigner.getNextId("computer")：computercraft/ids.json 里存的是用过的最大编号，没有就从 0 开始。
pub fn next_id(dir: &std::path::Path) -> u32 {
    let path = dir.join("ids.json");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut map: Vec<(String, i64)> = Vec::new();
    let t = text.trim().trim_start_matches('{').trim_end_matches('}');
    for part in t.split(',') {
        if let Some((k, v)) = part.split_once(':')
            && let Ok(n) = v.trim().parse::<i64>()
        {
            map.push((k.trim().trim_matches('"').to_string(), n));
        }
    }
    let next = map.iter().find(|(k, _)| k == "computer").map_or(0, |e| e.1 + 1);
    match map.iter_mut().find(|(k, _)| k == "computer") {
        Some(e) => e.1 = next,
        None => map.push(("computer".into(), next)),
    }
    let body: Vec<String> = map.iter().map(|(k, v)| format!("  \"{k}\": {v}")).collect();
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join("ids.json.new");
    if std::fs::write(&tmp, format!("{{\n{}\n}}", body.join(",\n"))).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
    next as u32
}
