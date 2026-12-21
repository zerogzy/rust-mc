//! 每台电脑的 Lua 虚拟机和 API（CobaltLuaMachine + ComputerExecutor + Environment + 各 *API.java，
//! 加上 cc_sable_control 的 systemdevice / computerfs / radar / systemmodem / audio / speaker / unicode / pocketloc）。

use crate::term::Term;
use crate::vfs::{self, Fs, Handle};
use crate::{Cmd, Kind, Out, Playback, Shared, Sound, Task, Val};
use mlua::{ChunkMode, Function, IntoLuaMulti, LightUserData, Lua, LuaOptions, MultiValue, StdLib, Table, Thread, ThreadStatus, Value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// TimeoutState：一次 resume 超过 7 秒不让出就报错，再过 1.5 秒强制停。
const TIMEOUT: Duration = Duration::from_secs(7);
const ABORT_TIMEOUT: Duration = Duration::from_millis(1500);
const ABORT_MESSAGE: &str = "Too long without yielding";
/// ComputerExecutor.QUEUE_LIMIT
const QUEUE_LIMIT: usize = 256;
const HOST: &str = "ComputerCraft 1.120.2 (Minecraft 1.21.1)";
const SIDES: [&str; 6] = ["bottom", "top", "back", "front", "right", "left"];
/// computerfs / audio 用的挂载容量（MOUNT_CAPACITY）。
const MOUNT_CAPACITY: f64 = 2305843009213693951.0;

thread_local! {
    static DEADLINE: Cell<Option<(Instant, Instant)>> = const { Cell::new(None) };
    static SOFT_THROWN: Cell<bool> = const { Cell::new(false) };
    static HARD: Cell<bool> = const { Cell::new(false) };
}

/// 计数钩子：超时就在 Lua 里抛错（字符串，和原版一样能被 pcall 接住）；强制停以后每条指令都抛。
unsafe extern "C-unwind" fn hook(l: *mut mlua::ffi::lua_State, _ar: *mut mlua::ffi::lua_Debug) {
    let Some((soft, hard)) = DEADLINE.get() else { return };
    let now = Instant::now();
    let throw = if now >= hard {
        HARD.set(true);
        unsafe { mlua::ffi::lua_sethook(l, Some(hook), mlua::ffi::LUA_MASKCOUNT, 1) };
        true
    } else if now >= soft && !SOFT_THROWN.get() {
        SOFT_THROWN.set(true);
        true
    } else {
        false
    };
    if throw {
        unsafe {
            mlua::ffi::lua_pushlstring(l, ABORT_MESSAGE.as_ptr() as *const _, ABORT_MESSAGE.len());
            mlua::ffi::lua_error(l);
        }
    }
}

/// 原生函数出错时返回的记号（Lua 那层包一下，变成 error(消息, 2)）。
static ERR_MARK: u8 = 0;

fn err_mark() -> Value {
    Value::LightUserData(LightUserData(&ERR_MARK as *const u8 as *mut std::ffi::c_void))
}

type Ret = Result<MultiValue, String>;

fn ret(lua: &Lua, v: impl IntoLuaMulti) -> Ret {
    v.into_lua_multi(lua).map_err(|e| e.to_string())
}

fn none() -> Ret {
    Ok(MultiValue::new())
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Nil => "nil",
        Value::Boolean(_) => "boolean",
        Value::Integer(_) | Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Table(_) => "table",
        Value::Function(_) => "function",
        Value::Thread(_) => "thread",
        _ => "userdata",
    }
}

fn num_type(x: f64) -> &'static str {
    if x.is_nan() {
        "nan"
    } else if x == f64::INFINITY {
        "inf"
    } else if x == f64::NEG_INFINITY {
        "-inf"
    } else {
        "number"
    }
}

fn bad(i: usize, exp: &str, got: &str) -> String {
    format!("bad argument #{} ({exp} expected, got {got})", i + 1)
}

/// 参数（IArguments）。
struct A(Vec<Value>);

impl A {
    fn get(&self, i: usize) -> &Value {
        self.0.get(i).unwrap_or(&Value::Nil)
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    fn bytes(&self, i: usize) -> Result<Vec<u8>, String> {
        match self.get(i) {
            Value::String(s) => Ok(s.as_bytes().to_vec()),
            v => Err(bad(i, "string", type_name(v))),
        }
    }

    fn string(&self, i: usize) -> Result<String, String> {
        self.bytes(i).map(|b| latin1(&b))
    }

    fn opt_string(&self, i: usize) -> Result<Option<String>, String> {
        if self.get(i).is_nil() { Ok(None) } else { self.string(i).map(Some) }
    }

    fn num(&self, i: usize) -> Result<f64, String> {
        match self.get(i) {
            Value::Number(x) => Ok(*x),
            Value::Integer(x) => Ok(*x as f64),
            v => Err(bad(i, "number", type_name(v))),
        }
    }

    fn finite(&self, i: usize) -> Result<f64, String> {
        let x = self.num(i)?;
        if x.is_finite() { Ok(x) } else { Err(bad(i, "number", num_type(x))) }
    }

    fn opt_finite(&self, i: usize) -> Result<Option<f64>, String> {
        if self.get(i).is_nil() { Ok(None) } else { self.finite(i).map(Some) }
    }

    fn int(&self, i: usize) -> Result<i32, String> {
        Ok(self.finite(i)? as i32)
    }

    fn long(&self, i: usize) -> Result<i64, String> {
        Ok(self.finite(i)? as i64)
    }

    fn opt_int(&self, i: usize) -> Result<Option<i32>, String> {
        if self.get(i).is_nil() { Ok(None) } else { self.int(i).map(Some) }
    }

    fn opt_long(&self, i: usize) -> Result<Option<i64>, String> {
        if self.get(i).is_nil() { Ok(None) } else { self.long(i).map(Some) }
    }

    fn bool(&self, i: usize) -> Result<bool, String> {
        match self.get(i) {
            Value::Boolean(b) => Ok(*b),
            v => Err(bad(i, "boolean", type_name(v))),
        }
    }

    fn opt_bool(&self, i: usize) -> Result<Option<bool>, String> {
        if self.get(i).is_nil() { Ok(None) } else { self.bool(i).map(Some) }
    }

    fn table(&self, i: usize) -> Result<Table, String> {
        match self.get(i) {
            Value::Table(t) => Ok(t.clone()),
            v => Err(bad(i, "table", type_name(v))),
        }
    }

    /// ComputerSide（不分大小写）。
    fn side(&self, i: usize) -> Result<usize, String> {
        let s = self.string(i)?;
        SIDES.iter().position(|n| n.eq_ignore_ascii_case(&s)).ok_or_else(|| format!("bad argument #{} (unknown option {s})", i + 1))
    }
}

/// Lua 字符串（字节）→ Java String（每个字节一个字符，CC 的做法）。
fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn unlatin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect()
}

fn msg_of(e: &mlua::Error) -> String {
    match e {
        mlua::Error::RuntimeError(s) | mlua::Error::SyntaxError { message: s, .. } => s.clone(),
        mlua::Error::CallbackError { cause, .. } => msg_of(cause),
        e => e.to_string(),
    }
}

// ---------------------------------------------------------------- 值的转换

fn to_lua(lua: &Lua, v: &Val) -> mlua::Result<Value> {
    Ok(match v {
        Val::Nil => Value::Nil,
        Val::Bool(b) => Value::Boolean(*b),
        Val::Num(x) => Value::Number(*x),
        Val::Str(s) => Value::String(lua.create_string(s)?),
        Val::Table(kv) => {
            let t = lua.create_table()?;
            for (k, v) in kv {
                let k = to_lua(lua, k)?;
                if !k.is_nil() {
                    t.raw_set(k, to_lua(lua, v)?)?;
                }
            }
            Value::Table(t)
        }
    })
}

/// CobaltLuaMachine.toObject：函数、协程、userdata 变成 nil；表深拷贝（循环引用只拷一次）。
fn from_lua(v: &Value, depth: u32) -> Val {
    match v {
        Value::Nil => Val::Nil,
        Value::Boolean(b) => Val::Bool(*b),
        Value::Integer(x) => Val::Num(*x as f64),
        Value::Number(x) => Val::Num(*x),
        Value::String(s) => Val::Str(s.as_bytes().to_vec()),
        Value::Table(t) if depth < 64 => {
            let mut kv = Vec::new();
            for (k, v) in t.clone().pairs::<Value, Value>().flatten() {
                let (k, v) = (from_lua(&k, depth + 1), from_lua(&v, depth + 1));
                if k != Val::Nil && v != Val::Nil {
                    kv.push((k, v));
                }
            }
            Val::Table(kv)
        }
        _ => Val::Nil,
    }
}

// ---------------------------------------------------------------- 电脑

enum Event {
    /// os.queueEvent（第一个是名字）。
    Lua(Vec<Value>),
    Ext(String, Vec<Val>),
}

impl Event {
    fn name(&self) -> Vec<u8> {
        match self {
            Event::Lua(v) => match v.first() {
                Some(Value::String(s)) => s.as_bytes().to_vec(),
                _ => Vec::new(),
            },
            Event::Ext(n, _) => n.as_bytes().to_vec(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum StateCmd {
    Shutdown,
    Reboot,
}

/// DFPWM 编码器的状态（DfpwmState）和客户端解码器的低通（DfpwmStream.lowPassCharge）。
#[derive(Default)]
struct Dfpwm {
    charge: i32,
    strength: i32,
    prev: bool,
    unplayed: bool,
    end: Option<Instant>,
    pending: Option<(i32, i32, bool, Vec<u8>, f32)>,
    volume: f32,
    lowpass: i32,
}

struct Env {
    id: u32,
    kind: Kind,
    label: Option<String>,
    term: Term,
    version: u64,
    on: bool,
    queue: VecDeque<Event>,
    timers: BTreeMap<i32, i64>,
    next_timer: i32,
    alarms: BTreeMap<i32, (f64, i32)>,
    next_alarm: i32,
    clock: i64,
    time: f64,
    day: i32,
    fs: Option<Fs>,
    dir: PathBuf,
    rs_in: [u8; 6],
    rs_out: [u8; 6],
    b_in: [u16; 6],
    b_out: [u16; 6],
    cmd: Option<StateCmd>,
    pos: [f64; 3],
    block: [i32; 3],
    modem: BTreeSet<u16>,
    modem_out: Vec<(u16, u16, Val)>,
    glyphs: BTreeMap<u8, String>,
    next_code: u16,
    tasks: Vec<Task>,
    next_task: u32,
    sounds: Vec<Sound>,
    notes: usize,
    sound_pending: bool,
    audio: Vec<(Playback, i64)>,
    volume: f64,
    range: f64,
    dfpwm: Option<Dfpwm>,
    pcm: Vec<(u64, Arc<Vec<i8>>, f32)>,
    pcm_seq: u64,
    /// speaker.stop / playSound 停掉流的次数。
    pcm_stops: u64,
    game_time: i64,
    /// 要发出去（屏幕以外的东西变了）。
    dirty: bool,
}

impl Env {
    fn queue_ext(&mut self, name: &str, args: Vec<Val>) {
        if self.on && self.queue.len() < QUEUE_LIMIT {
            self.queue.push_back(Event::Ext(name.to_string(), args));
        }
    }

    fn touch(&mut self) {
        self.version += 1;
    }

    fn fs(&mut self) -> Result<&mut Fs, String> {
        self.fs.as_mut().ok_or_else(|| "File system is not mounted".to_string())
    }

    fn computers_dir(&self) -> PathBuf {
        self.dir.join("computer")
    }

    fn task(&mut self, what: &'static str, args: Vec<Val>) -> u32 {
        self.next_task += 1;
        self.tasks.push(Task { computer: self.id, id: self.next_task, what, args });
        self.next_task
    }
}

struct Vm {
    lua: Lua,
    co: Thread,
    filter: Option<Vec<u8>>,
}

struct Machine {
    env: Rc<RefCell<Env>>,
    vm: Option<Vm>,
    /// 发过的屏幕版本。
    sent: u64,
}

impl Machine {
    fn new(id: u32, kind: Kind, dir: PathBuf) -> Self {
        let (w, h) = kind.size();
        let env = Env {
            id,
            kind,
            label: None,
            term: Term::new(w, h),
            version: 1,
            on: false,
            queue: VecDeque::new(),
            timers: BTreeMap::new(),
            next_timer: 0,
            alarms: BTreeMap::new(),
            next_alarm: 0,
            clock: 0,
            time: 0.0,
            day: 0,
            fs: None,
            dir,
            rs_in: [0; 6],
            rs_out: [0; 6],
            b_in: [0; 6],
            b_out: [0; 6],
            cmd: None,
            pos: [0.0; 3],
            block: [0; 3],
            modem: BTreeSet::new(),
            modem_out: Vec::new(),
            glyphs: BTreeMap::new(),
            next_code: 242,
            tasks: Vec::new(),
            next_task: 0,
            sounds: Vec::new(),
            notes: 0,
            sound_pending: false,
            audio: Vec::new(),
            volume: 1.0,
            range: 64.0,
            dfpwm: None,
            pcm: Vec::new(),
            pcm_seq: 0,
            pcm_stops: 0,
            game_time: 0,
            dirty: true,
        };
        Self { env: Rc::new(RefCell::new(env)), vm: None, sent: 0 }
    }

    /// ComputerExecutor.displayFailure
    fn display_failure(&self, msg: &str, extra: Option<&str>) {
        let mut e = self.env.borrow_mut();
        e.term.reset();
        e.term.fg = 15 - 1; // Colour.RED
        e.term.write(msg.as_bytes());
        if let Some(x) = extra {
            let y = e.term.cy + 1;
            e.term.cx = 0;
            e.term.cy = y;
            e.term.write(&unlatin1(x));
        }
        e.touch();
    }

    fn turn_on(&mut self, day_time: i64, game_time: i64) {
        if self.env.borrow().on {
            return;
        }
        {
            let mut e = self.env.borrow_mut();
            e.term.reset();
            e.touch();
            e.queue.clear();
            let root = e.computers_dir().join(e.id.to_string());
            e.fs = Some(Fs::new(root));
            // Environment.reset + 各 API 的 startup
            e.timers.clear();
            e.next_timer = 0;
            e.time = ((day_time + 6000).rem_euclid(24000)) as f64 / 1000.0;
            e.day = ((day_time + 6000) / 24000) as i32 + 1;
            e.clock = 0;
            e.alarms.clear();
            e.glyphs.clear();
            e.next_code = 242;
            e.game_time = game_time;
            e.dirty = true;
        }
        match create_vm(self.env.clone()) {
            Ok(vm) => {
                self.vm = Some(vm);
                self.env.borrow_mut().on = true;
                self.env.borrow_mut().dirty = true;
                // wasPaused：先不带参数跑一次
                self.resume(None);
            }
            Err(m) => {
                self.display_failure("Error loading bios.lua", Some(&m));
                self.shutdown();
            }
        }
    }

    fn shutdown(&mut self) {
        self.vm = None;
        let mut e = self.env.borrow_mut();
        e.on = false;
        e.queue.clear();
        e.timers.clear();
        e.alarms.clear();
        e.modem.clear();
        e.audio.clear();
        e.dfpwm = None;
        e.pcm.clear();
        e.pcm_stops += 1;
        e.rs_out = [0; 6];
        e.b_out = [0; 6];
        e.fs = None;
        e.cmd = None;
        e.dirty = true;
    }

    /// SHUTDOWN / REBOOT 命令。
    fn command(&mut self, c: StateCmd, day_time: i64, game_time: i64) {
        if !self.env.borrow().on {
            return;
        }
        {
            let mut e = self.env.borrow_mut();
            e.term.reset();
            e.touch();
        }
        self.shutdown();
        if c == StateCmd::Reboot {
            self.turn_on(day_time, game_time);
        }
    }

    /// handleEvent：过滤、resume、看结果。
    fn resume(&mut self, ev: Option<Event>) {
        enum End {
            Ok,
            Fail(Option<String>),
        }
        let end = {
            let Some(vm) = &mut self.vm else { return };
            let name = ev.as_ref().map(|e| e.name());
            if let (Some(f), Some(n)) = (&vm.filter, &name)
                && f != n
                && n != b"terminate"
            {
                return;
            }
            let args = match ev {
                None => Ok(MultiValue::new()),
                Some(Event::Lua(v)) => Ok(MultiValue::from_iter(v)),
                Some(Event::Ext(n, args)) => (|| {
                    let mut mv = MultiValue::new();
                    mv.push_back(Value::String(vm.lua.create_string(&n)?));
                    for a in &args {
                        mv.push_back(to_lua(&vm.lua, a)?);
                    }
                    Ok::<_, mlua::Error>(mv)
                })(),
            };
            let Ok(args) = args else { return };
            let now = Instant::now();
            DEADLINE.set(Some((now + TIMEOUT, now + TIMEOUT + ABORT_TIMEOUT)));
            SOFT_THROWN.set(false);
            HARD.set(false);
            let r = vm.co.resume::<MultiValue>(args);
            DEADLINE.set(None);
            if HARD.replace(false) {
                End::Fail(Some(ABORT_MESSAGE.into()))
            } else {
                match r {
                    Err(e) => End::Fail(Some(msg_of(&e))),
                    Ok(_) if vm.co.status() != ThreadStatus::Resumable => End::Fail(None),
                    Ok(v) => {
                        vm.filter = match v.front() {
                            Some(Value::String(s)) => Some(s.as_bytes().to_vec()),
                            _ => None,
                        };
                        End::Ok
                    }
                }
            }
        };
        if let End::Fail(m) = end {
            self.display_failure("Error running computer", m.as_deref());
            self.shutdown();
        }
    }

    fn has_work(&self) -> bool {
        let e = self.env.borrow();
        e.on && (!e.queue.is_empty() || e.cmd.is_some())
    }

    /// Environment.tick + OSAPI.update + 扬声器、音频。
    fn tick(&mut self, day_time: i64, game_time: i64) {
        let mut guard = self.env.borrow_mut();
        let e = &mut *guard;
        e.game_time = game_time;
        if !e.on {
            return;
        }
        // 计时器
        let mut fired = Vec::new();
        for (id, left) in e.timers.iter_mut() {
            *left -= 1;
            if *left <= 0 {
                fired.push(*id);
            }
        }
        for id in fired {
            e.timers.remove(&id);
            e.queue_ext("timer", vec![Val::n(id)]);
        }
        // OSAPI.update
        e.clock += 1;
        let (prev_t, prev_d) = (e.time, e.day);
        let time = ((day_time + 6000).rem_euclid(24000)) as f64 / 1000.0;
        let day = ((day_time + 6000) / 24000) as i32 + 1;
        if time > prev_t || day > prev_d {
            let now = prev_d as f64 * 24.0 + prev_t;
            let due: Vec<i32> = e.alarms.iter().filter(|(_, (t, d))| now >= *d as f64 * 24.0 + t).map(|(k, _)| *k).collect();
            for k in due {
                e.alarms.remove(&k);
                e.queue_ext("alarm", vec![Val::n(k)]);
            }
        }
        e.time = time;
        e.day = day;
        // SpeakerPeripheral.update：这一刻的音符、声音已经发出去了
        e.notes = 0;
        e.sound_pending = false;
        let inst = Instant::now();
        if let Some(d) = &mut e.dfpwm
            && d.pending.is_some()
            && d.end.is_none_or(|end| inst + Duration::from_millis(500) >= end)
            && let Some(p) = d.pending.take()
        {
            // pullPending：客户端那边解码（DfpwmStream.push）
            let (mut charge, mut strength, mut prev, bytes, vol) = p;
            let mut out = Vec::with_capacity(bytes.len() * 8);
            for mut b in bytes {
                for _ in 0..8 {
                    let bit = b & 1 != 0;
                    let target = if bit { 127 } else { -128 };
                    let mut next = charge + ((strength * (target - charge) + (1 << 9)) >> 10);
                    if next == charge && next != target {
                        next += if bit { 1 } else { -1 };
                    }
                    let z = if bit == prev { (1 << 10) - 1 } else { 0 };
                    let mut ns = strength;
                    if strength != z {
                        ns += if bit == prev { 1 } else { -1 };
                    }
                    if ns < 2 << 2 {
                        ns = 2 << 2;
                    }
                    let aj = if bit == prev { next } else { (next + charge + 1) >> 1 };
                    d.lowpass += ((aj - d.lowpass) * 140 + 0x80) >> 8;
                    charge = next;
                    strength = ns;
                    prev = bit;
                    out.push(d.lowpass as u8 as i8);
                    b >>= 1;
                }
            }
            let secs = out.len() as f64 / 48000.0;
            let start = d.end.map_or(inst, |end| end.max(inst));
            d.end = Some(start + Duration::from_secs_f64(secs));
            d.unplayed = false;
            e.pcm_seq += 1;
            let seq = e.pcm_seq;
            e.pcm.push((seq, Arc::new(out), vol));
            e.pcm.retain(|p| p.0 + 8 > seq);
            e.dirty = true;
            e.queue_ext("speaker_audio_empty", vec![Val::s("speaker")]);
        }
        // AudioApi.serverTick：放完的（不循环）去掉
        let before = e.audio.len();
        e.audio.retain(|(p, start)| p.looping || ((game_time - start) as f64) <= ((p.duration + 10.0) * 20.0).ceil());
        if e.audio.len() != before {
            e.dirty = true;
        }
    }

    fn out(&self) -> Out {
        let e = self.env.borrow();
        Out {
            kind: e.kind,
            on: e.on,
            term: e.term.clone(),
            version: e.version,
            label: e.label.clone(),
            rs: e.rs_out,
            bundled: e.b_out,
            glyphs: e.glyphs.iter().map(|(k, v)| (*k, v.clone())).collect(),
            audio: e.audio.iter().map(|a| a.0.clone()).collect(),
            pcm: e.pcm.clone(),
            pcm_stops: e.pcm_stops,
            audio_volume: e.volume as f32,
            audio_range: e.range as f32,
        }
    }
}

// ---------------------------------------------------------------- 工作线程

struct Worker {
    dir: PathBuf,
    machines: HashMap<u32, Machine>,
    shared: Arc<Mutex<Shared>>,
    day_time: i64,
    game_time: i64,
}

pub(crate) fn run(rx: Receiver<Cmd>, shared: Arc<Mutex<Shared>>) {
    let dir = std::env::temp_dir().join(format!("craft_cc_{}", std::process::id()));
    let mut w = Worker { dir, machines: HashMap::new(), shared, day_time: 0, game_time: 0 };
    loop {
        let busy = w.machines.values().any(|m| m.has_work());
        let Some(cmds) = crate::drain(&rx, !busy) else { return };
        for c in cmds {
            w.handle(c);
        }
        w.run_events();
        w.deliver();
        w.publish();
    }
}

impl Worker {
    fn machine(&mut self, id: u32, kind: Kind) -> &mut Machine {
        let dir = self.dir.clone();
        self.machines.entry(id).or_insert_with(|| Machine::new(id, kind, dir))
    }

    fn handle(&mut self, c: Cmd) {
        let (dt, gt) = (self.day_time, self.game_time);
        match c {
            Cmd::Dir(d) => self.dir = d,
            Cmd::TurnOn { id, kind, label } => {
                let m = self.machine(id, kind);
                if label.is_some() {
                    m.env.borrow_mut().label = label;
                }
                m.turn_on(dt, gt);
            }
            Cmd::Shutdown(id) => {
                if let Some(m) = self.machines.get_mut(&id) {
                    m.command(StateCmd::Shutdown, dt, gt);
                }
            }
            Cmd::Reboot(id) => {
                if let Some(m) = self.machines.get_mut(&id) {
                    m.command(StateCmd::Reboot, dt, gt);
                }
            }
            Cmd::Remove(id) => {
                if let Some(mut m) = self.machines.remove(&id) {
                    m.shutdown();
                }
                self.shared.lock().unwrap().computers.remove(&id);
            }
            Cmd::Event(id, name, args) => {
                if let Some(m) = self.machines.get_mut(&id) {
                    m.env.borrow_mut().queue_ext(&name, args);
                }
            }
            Cmd::Tick { day_time, game_time } => {
                self.day_time = day_time;
                self.game_time = game_time;
                for m in self.machines.values_mut() {
                    m.tick(day_time, game_time);
                }
            }
            Cmd::Pos { id, pos, block } => {
                if let Some(m) = self.machines.get_mut(&id) {
                    let mut e = m.env.borrow_mut();
                    e.pos = pos;
                    e.block = block;
                }
            }
            Cmd::Input { id, rs, bundled } => {
                if let Some(m) = self.machines.get_mut(&id) {
                    let mut e = m.env.borrow_mut();
                    if e.rs_in != rs || e.b_in != bundled {
                        e.rs_in = rs;
                        e.b_in = bundled;
                        e.queue_ext("redstone", vec![]);
                    }
                }
            }
            Cmd::Label(id, label) => {
                if let Some(m) = self.machines.get_mut(&id) {
                    let mut e = m.env.borrow_mut();
                    e.label = label;
                    e.dirty = true;
                }
            }
            Cmd::Finish { computer, task, result } => {
                if let Some(m) = self.machines.get_mut(&computer) {
                    let mut args = vec![Val::n(task)];
                    match result {
                        Ok(v) => {
                            args.push(Val::Bool(true));
                            args.extend(v);
                        }
                        Err(msg) => {
                            args.push(Val::Bool(false));
                            args.push(Val::s(&msg));
                        }
                    }
                    m.env.borrow_mut().queue_ext("task_complete", args);
                }
            }
        }
    }

    /// 轮流跑各台电脑的事件；一台最多连着跑 50 毫秒，别的命令（每刻、按键）不会被饿着。
    fn run_events(&mut self) {
        let (dt, gt) = (self.day_time, self.game_time);
        for m in self.machines.values_mut() {
            let start = Instant::now();
            loop {
                let cmd = m.env.borrow_mut().cmd.take();
                if let Some(c) = cmd {
                    m.command(c, dt, gt);
                    continue;
                }
                let ev = {
                    let mut e = m.env.borrow_mut();
                    if !e.on {
                        e.queue.clear();
                        None
                    } else {
                        e.queue.pop_front()
                    }
                };
                let Some(ev) = ev else { break };
                m.resume(Some(ev));
                if start.elapsed() > Duration::from_millis(50) {
                    break;
                }
            }
        }
    }

    /// 系统调制解调器：全世界、跨维度，自己不收（WirelessNetwork.transmitInterdimensional）。
    fn deliver(&mut self) {
        let mut sent = Vec::new();
        for m in self.machines.values() {
            let mut e = m.env.borrow_mut();
            if !e.modem_out.is_empty() {
                sent.push((e.id, e.pos, std::mem::take(&mut e.modem_out)));
            }
        }
        for (from, pos, packets) in sent {
            for m in self.machines.values() {
                let mut e = m.env.borrow_mut();
                if e.id == from || !e.on {
                    continue;
                }
                for (ch, reply, payload) in &packets {
                    if e.modem.contains(ch) {
                        let d = ((e.pos[0] - pos[0]).powi(2) + (e.pos[1] - pos[1]).powi(2) + (e.pos[2] - pos[2]).powi(2)).sqrt();
                        e.queue_ext("modem_message", vec![Val::s("system"), Val::n(*ch), Val::n(*reply), payload.clone(), Val::Num(d)]);
                    }
                }
            }
        }
    }

    fn publish(&mut self) {
        let mut s = self.shared.lock().unwrap();
        for m in self.machines.values_mut() {
            let mut e = m.env.borrow_mut();
            s.tasks.append(&mut e.tasks);
            s.sounds.append(&mut e.sounds);
            let changed = e.dirty || e.version != m.sent;
            if changed {
                e.dirty = false;
                m.sent = e.version;
                drop(e);
                let o = m.out();
                s.computers.insert(o_id(m), o);
            }
        }
    }
}

fn o_id(m: &Machine) -> u32 {
    m.env.borrow().id
}

// ---------------------------------------------------------------- 建虚拟机

/// 建虚拟机时先跑（装 API、补 Cobalt 和官方 5.2 的差别）。
const PRELUDE: &str = include_str!("prelude.lua");

struct Api {
    names: &'static [&'static str],
    fns: Vec<(&'static str, Function)>,
    tasks: Vec<(&'static str, Function)>,
}

fn create_vm(env: Rc<RefCell<Env>>) -> Result<Vm, String> {
    let lua = unsafe { Lua::unsafe_new_with(StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::BIT | StdLib::MATH | StdLib::DEBUG, LuaOptions::new()) };
    let r = (|| -> mlua::Result<Vm> {
        unsafe {
            lua.exec_raw::<()>((), |l| {
                mlua::ffi::lua_sethook(l, Some(hook), mlua::ffi::LUA_MASKCOUNT, 1000);
            })?;
        }
        let g = lua.globals();
        g.raw_set("_HOST", HOST)?;
        g.raw_set("_CC_DEFAULT_SETTINGS", "")?;
        let natives = lua.create_table()?;
        for api in apis(&lua, &env)? {
            let t = lua.create_table()?;
            t.raw_set("names", lua.create_sequence_from(api.names.iter().copied())?)?;
            let fns = lua.create_table()?;
            for (k, f) in api.fns {
                fns.raw_set(k, f)?;
            }
            t.raw_set("fns", fns)?;
            let tasks = lua.create_table()?;
            for (k, f) in api.tasks {
                tasks.raw_set(k, f)?;
            }
            t.raw_set("tasks", tasks)?;
            natives.raw_set(api.names[0], t)?;
        }
        g.raw_set("natives_pack", pack_table(&lua)?)?;
        lua.load(PRELUDE).set_name("=prelude").call::<()>((err_mark(), natives))?;
        let bios = lua.load(vfs::bios()).set_name("@bios.lua").set_mode(ChunkMode::Text).into_function()?;
        let co: Thread = lua.load("return coroutine.create(...)").set_name("=prelude").call(bios)?;
        Ok(Vm { lua: lua.clone(), co, filter: None })
    })();
    r.map_err(|e| msg_of(&e))
}

/// 一个原生函数：出错返回 (记号, 消息)。
fn native(lua: &Lua, f: impl Fn(&Lua, A) -> Ret + 'static) -> mlua::Result<Function> {
    lua.create_function(move |lua, mv: MultiValue| {
        Ok(match f(lua, A(mv.into_iter().collect())) {
            Ok(v) => v,
            Err(m) => {
                let mut out = MultiValue::new();
                out.push_back(err_mark());
                out.push_back(Value::String(lua.create_string(unlatin1(&m))?));
                out
            }
        })
    })
}

fn pack_table(lua: &Lua) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(
        "pack",
        native(lua, |lua, a| {
            let fmt = a.bytes(0).map_err(|m| m.replacen("#1", "#1 to 'pack'", 1))?;
            let owned: Vec<Result<f64, Result<Vec<u8>, &'static str>>> = a.0[1..]
                .iter()
                .map(|v| match v {
                    Value::Number(x) => Ok(*x),
                    Value::Integer(x) => Ok(*x as f64),
                    Value::String(s) => Err(Ok(s.as_bytes().to_vec())),
                    v => Err(Err(type_name(v))),
                })
                .collect();
            let vals: Vec<crate::pack::Arg> = owned
                .iter()
                .map(|v| match v {
                    Ok(x) => crate::pack::Arg::Num(*x),
                    Err(Ok(s)) => crate::pack::Arg::Str(s),
                    Err(Err(t)) => crate::pack::Arg::Other(t),
                })
                .collect();
            let r = crate::pack::pack(&fmt, &vals)?;
            ret(lua, lua.create_string(r).map_err(|e| e.to_string())?)
        })?,
    )?;
    t.raw_set(
        "packsize",
        native(lua, |lua, a| {
            let fmt = a.bytes(0)?;
            ret(lua, crate::pack::packsize(&fmt)? as f64)
        })?,
    )?;
    t.raw_set(
        "unpack",
        native(lua, |lua, a| {
            let fmt = a.bytes(0)?;
            let data = a.bytes(1)?;
            let init = a.opt_long(2)?.unwrap_or(1);
            let (vals, next) = crate::pack::unpack(&fmt, &data, init)?;
            let mut mv = MultiValue::new();
            for v in vals {
                mv.push_back(match v {
                    crate::pack::Got::Num(x) => Value::Number(x),
                    crate::pack::Got::Str(s) => Value::String(lua.create_string(s).map_err(|e| e.to_string())?),
                });
            }
            mv.push_back(Value::Number(next as f64));
            Ok(mv)
        })?,
    )?;
    Ok(t)
}

fn apis(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Vec<Api>> {
    let kind = env.borrow().kind;
    let mut v = vec![term_api(lua, env)?, fs_api(lua, env)?, os_api(lua, env)?, rs_api(lua, env)?, peripheral_api(lua)?];
    if kind == Kind::Pocket {
        v.push(pocket_api(lua)?);
        v.push(pocketloc_api(lua, env)?);
    }
    v.extend([device_api(lua, env)?, computerfs_api(lua, env)?, radar_api(lua, env)?, modem_api(lua, env)?, audio_api(lua, env)?, speaker_api(lua, env)?, unicode_api(lua, env)?]);
    Ok(v)
}

macro_rules! f {
    ($lua:expr, $env:expr, |$l:ident, $a:ident, $e:ident| $body:expr) => {{
        let env = $env.clone();
        #[allow(unused_variables, unused_mut)]
        native($lua, move |$l, $a| {
            let mut $e = env.borrow_mut();
            #[allow(unused_variables)]
            let $a = $a;
            $body
        })?
    }};
}

// ---------------------------------------------------------------- term

/// TermMethods.parseColour
fn parse_colour(c: i32) -> Result<u8, String> {
    if c <= 0 {
        return Err("Colour out of range".into());
    }
    let c = 32 - (c as u32).leading_zeros() as i32 - 1;
    if !(0..=15).contains(&c) {
        return Err("Colour out of range".into());
    }
    Ok(c as u8)
}

fn term_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let tostring: Function = lua.globals().get("tostring")?;
    let mut fns = Vec::new();
    let ts = tostring.clone();
    fns.push((
        "write",
        f!(lua, env, |l, a, e| {
            let text = match a.get(0) {
                Value::String(s) => s.as_bytes().to_vec(),
                v => ts.call::<mlua::String>(v.clone()).map_err(|x| msg_of(&x))?.as_bytes().to_vec(),
            };
            e.term.write(&text);
            e.term.cx += text.len() as i32;
            e.touch();
            none()
        }),
    ));
    fns.push((
        "scroll",
        f!(lua, env, |l, a, e| {
            let n = a.int(0)?;
            e.term.scroll(n);
            e.touch();
            none()
        }),
    ));
    fns.push(("getCursorPos", f!(lua, env, |l, a, e| ret(l, (e.term.cx + 1, e.term.cy + 1)))));
    fns.push((
        "setCursorPos",
        f!(lua, env, |l, a, e| {
            let (x, y) = (a.int(0)?, a.int(1)?);
            if e.term.cx != x - 1 || e.term.cy != y - 1 {
                e.term.cx = x.wrapping_sub(1);
                e.term.cy = y.wrapping_sub(1);
                e.touch();
            }
            none()
        }),
    ));
    fns.push(("getCursorBlink", f!(lua, env, |l, a, e| ret(l, e.term.blink))));
    fns.push((
        "setCursorBlink",
        f!(lua, env, |l, a, e| {
            let b = a.bool(0)?;
            if e.term.blink != b {
                e.term.blink = b;
                e.touch();
            }
            none()
        }),
    ));
    fns.push(("getSize", f!(lua, env, |l, a, e| ret(l, (e.term.w, e.term.h)))));
    fns.push((
        "clear",
        f!(lua, env, |l, a, e| {
            e.term.clear();
            e.touch();
            none()
        }),
    ));
    fns.push((
        "clearLine",
        f!(lua, env, |l, a, e| {
            e.term.clear_line();
            e.touch();
            none()
        }),
    ));
    for n in ["getTextColour", "getTextColor"] {
        fns.push((n, f!(lua, env, |l, a, e| ret(l, 1u32 << e.term.fg))));
    }
    for n in ["setTextColour", "setTextColor"] {
        fns.push((
            n,
            f!(lua, env, |l, a, e| {
                let c = parse_colour(a.int(0)?)?;
                if e.term.fg != c {
                    e.term.fg = c;
                    e.touch();
                }
                none()
            }),
        ));
    }
    for n in ["getBackgroundColour", "getBackgroundColor"] {
        fns.push((n, f!(lua, env, |l, a, e| ret(l, 1u32 << e.term.bg))));
    }
    for n in ["setBackgroundColour", "setBackgroundColor"] {
        fns.push((
            n,
            f!(lua, env, |l, a, e| {
                let c = parse_colour(a.int(0)?)?;
                if e.term.bg != c {
                    e.term.bg = c;
                    e.touch();
                }
                none()
            }),
        ));
    }
    for n in ["isColour", "isColor"] {
        fns.push((n, f!(lua, env, |l, a, e| ret(l, true))));
    }
    fns.push((
        "blit",
        f!(lua, env, |l, a, e| {
            let (t, f, b) = (a.bytes(0)?, a.bytes(1)?, a.bytes(2)?);
            if f.len() != t.len() || b.len() != t.len() {
                return Err("Arguments must be the same length".into());
            }
            e.term.blit(&t, &f, &b);
            e.term.cx += t.len() as i32;
            e.touch();
            none()
        }),
    ));
    for n in ["setPaletteColour", "setPaletteColor"] {
        fns.push((
            n,
            f!(lua, env, |l, a, e| {
                let c = 15 - parse_colour(a.int(0)?)?;
                let rgb = if a.len() == 2 {
                    crate::term::rgb(a.int(1)? as u32)
                } else {
                    [a.finite(1)?, a.finite(2)?, a.finite(3)?]
                };
                e.term.palette[c as usize] = rgb;
                e.touch();
                none()
            }),
        ));
    }
    for n in ["getPaletteColour", "getPaletteColor"] {
        fns.push((
            n,
            f!(lua, env, |l, a, e| {
                let c = 15 - parse_colour(a.int(0)?)?;
                let [r, g, b] = e.term.palette[c as usize];
                ret(l, (r, g, b))
            }),
        ));
    }
    for n in ["nativePaletteColour", "nativePaletteColor"] {
        fns.push((
            n,
            f!(lua, env, |l, a, e| {
                let c = 15 - parse_colour(a.int(0)?)?;
                let [r, g, b] = crate::term::rgb(crate::term::DEFAULT_PALETTE[c as usize]);
                ret(l, (r, g, b))
            }),
        ));
    }
    Ok(Api { names: &["term"], fns, tasks: vec![] })
}

// ---------------------------------------------------------------- fs

fn fs_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("list", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        let v = e.fs()?.list(&p)?;
        ret(l, l.create_sequence_from(v.iter().map(|s| unlatin1(s)).map(|b| l.create_string(b).unwrap())).map_err(|x| x.to_string())?)
    })));
    fns.push(("combine", f!(lua, env, |l, a, e| {
        let mut s = vfs::sanitize(&a.string(0)?, true);
        for i in 1..a.len().max(1) {
            let part = vfs::sanitize(&a.string(i)?, true);
            if !s.is_empty() && !part.is_empty() {
                s.push('/');
            }
            s.push_str(&part);
        }
        ret(l, l.create_string(unlatin1(&vfs::sanitize(&s, true))).map_err(|x| x.to_string())?)
    })));
    fns.push(("getName", f!(lua, env, |l, a, e| ret(l, l.create_string(unlatin1(&vfs::get_name(&a.string(0)?))).map_err(|x| x.to_string())?))));
    fns.push(("getDir", f!(lua, env, |l, a, e| ret(l, l.create_string(unlatin1(&vfs::get_dir(&a.string(0)?))).map_err(|x| x.to_string())?))));
    fns.push(("getSize", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        ret(l, e.fs()?.size(&p)? as f64)
    })));
    fns.push(("exists", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        ret(l, e.fs()?.exists(&p).unwrap_or(false))
    })));
    fns.push(("isDir", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        ret(l, e.fs()?.is_dir(&p).unwrap_or(false))
    })));
    fns.push(("isReadOnly", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        ret(l, e.fs()?.is_read_only(&p).unwrap_or(false))
    })));
    fns.push(("makeDir", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        e.fs()?.make_dir(&p)?;
        none()
    })));
    fns.push(("move", f!(lua, env, |l, a, e| {
        let (p, d) = (a.string(0)?, a.string(1)?);
        e.fs()?.move_(&p, &d)?;
        none()
    })));
    fns.push(("copy", f!(lua, env, |l, a, e| {
        let (p, d) = (a.string(0)?, a.string(1)?);
        e.fs()?.copy(&p, &d)?;
        none()
    })));
    fns.push(("delete", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        e.fs()?.delete(&p)?;
        none()
    })));
    let env2 = env.clone();
    fns.push((
        "open",
        native(lua, move |l, a| {
            let (path, mode) = (a.string(0)?, a.string(1)?);
            if mode.is_empty() {
                return Err("Unsupported mode".into());
            }
            let binary = mode.contains('b');
            let opened = {
                let mut e = env2.borrow_mut();
                let fs = e.fs()?;
                match mode.as_str() {
                    "r" | "rb" => fs.open_read(&path).map(|h| (h, true, false, false)),
                    "w" | "wb" => fs.open_write_ext(&path, false, true, true, false).map(|h| (h, false, true, true)),
                    "a" | "ab" => fs.open_write_ext(&path, true, true, false, false).map(|h| (h, false, true, false)),
                    "r+" | "r+b" => fs.open_write_ext(&path, false, false, false, true).map(|h| (h, true, true, true)),
                    "w+" | "w+b" => fs.open_write_ext(&path, false, true, true, true).map(|h| (h, true, true, true)),
                    _ => return Err("Unsupported mode".into()),
                }
            };
            match opened {
                Ok((h, read, write, seek)) => {
                    let t = handle_table(l, &env2, h, binary, read, write, seek).map_err(|x| x.to_string())?;
                    ret(l, t)
                }
                Err(m) => ret(l, (Value::Nil, l.create_string(unlatin1(&m)).map_err(|x| x.to_string())?)),
            }
        })?,
    ));
    fns.push(("getDrive", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        let fs = e.fs()?;
        if fs.exists(&p)? { ret(l, fs.drive(&p)?) } else { none() }
    })));
    fns.push(("getFreeSpace", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        ret(l, e.fs()?.free_space(&p)? as f64)
    })));
    fns.push(("getCapacity", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        match e.fs()?.capacity(&p)? {
            Some(c) => ret(l, c as f64),
            None => ret(l, Value::Nil),
        }
    })));
    fns.push(("attributes", f!(lua, env, |l, a, e| {
        let p = a.string(0)?;
        let fs = e.fs()?;
        let (m, c, size, dir) = fs.attributes(&p)?;
        let ro = fs.is_read_only(&p)?;
        let t = l.create_table().map_err(|x| x.to_string())?;
        let set = |k: &str, v: Value| t.raw_set(k, v).map_err(|x| x.to_string());
        set("modification", Value::Number(m as f64))?;
        set("modified", Value::Number(m as f64))?;
        set("created", Value::Number(c as f64))?;
        set("size", Value::Number(if dir { 0.0 } else { size as f64 }))?;
        set("isDir", Value::Boolean(dir))?;
        set("isReadOnly", Value::Boolean(ro))?;
        ret(l, t)
    })));
    Ok(Api { names: &["fs"], fns, tasks: vec![] })
}

/// 文件句柄（ReadHandle / WriteHandle / ReadWriteHandle）：函数表，不用冒号调。
fn handle_table(lua: &Lua, env: &Rc<RefCell<Env>>, h: Handle, binary: bool, read: bool, write: bool, seek: bool) -> mlua::Result<Table> {
    let h = Rc::new(RefCell::new(Some(h)));
    let t = lua.create_table()?;
    let closed = || "attempt to use a closed file".to_string();
    {
        let h = h.clone();
        t.raw_set(
            "close",
            native(lua, move |_, _| {
                if h.borrow_mut().take().is_none() {
                    return Err(closed());
                }
                none()
            })?,
        )?;
    }
    if read {
        let hh = h.clone();
        t.raw_set(
            "read",
            native(lua, move |l, a| {
                let mut g = hh.borrow_mut();
                let h = g.as_mut().ok_or_else(closed)?;
                let count = a.opt_int(0)?;
                if binary && count.is_none() {
                    let mut b = [0u8];
                    return match h.read(&mut b) {
                        Ok(1) => ret(l, b[0] as f64),
                        _ => none(),
                    };
                }
                let count = count.unwrap_or(1);
                if count < 0 {
                    return Err("Cannot read a negative number of bytes".into());
                }
                if count == 0 {
                    let (p, s) = (h.pos(), h.size());
                    return if p >= s { none() } else { ret(l, "") };
                }
                let mut buf = vec![0u8; count as usize];
                let mut n = 0;
                while n < buf.len() {
                    match h.read(&mut buf[n..]) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => n += k,
                    }
                }
                if n == 0 {
                    return none();
                }
                buf.truncate(n);
                ret(l, l.create_string(buf).map_err(|x| x.to_string())?)
            })?,
        )?;
        let hh = h.clone();
        t.raw_set(
            "readAll",
            native(lua, move |l, _| {
                let mut g = hh.borrow_mut();
                let h = g.as_mut().ok_or_else(closed)?;
                let mut v = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    match h.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => v.extend_from_slice(&buf[..k]),
                    }
                }
                ret(l, l.create_string(v).map_err(|x| x.to_string())?)
            })?,
        )?;
        let hh = h.clone();
        t.raw_set(
            "readLine",
            native(lua, move |l, a| {
                let mut g = hh.borrow_mut();
                let h = g.as_mut().ok_or_else(closed)?;
                let trailing = a.opt_bool(0)?.unwrap_or(false);
                let mut out = Vec::new();
                let (mut any, mut rc) = (false, false);
                loop {
                    let mut b = [0u8];
                    if !matches!(h.read(&mut b), Ok(1)) {
                        if rc {
                            out.push(b'\r');
                        }
                        return if any { ret(l, l.create_string(out).map_err(|x| x.to_string())?) } else { none() };
                    }
                    any = true;
                    let c = b[0];
                    if c == b'\n' {
                        if trailing {
                            if rc {
                                out.push(b'\r');
                            }
                            out.push(c);
                        }
                        return ret(l, l.create_string(out).map_err(|x| x.to_string())?);
                    }
                    if rc {
                        out.push(b'\r');
                    }
                    rc = c == b'\r';
                    if !rc {
                        out.push(c);
                    }
                }
            })?,
        )?;
    }
    if write {
        let tostring: Function = lua.globals().get("tostring")?;
        for line in [false, true] {
            let (hh, env, ts) = (h.clone(), env.clone(), tostring.clone());
            t.raw_set(
                if line { "writeLine" } else { "write" },
                native(lua, move |_l, a| {
                    let mut g = hh.borrow_mut();
                    let h = g.as_mut().ok_or_else(closed)?;
                    let data = match a.get(0) {
                        Value::Number(x) if binary && !line => vec![*x as i64 as u8],
                        Value::Integer(x) if binary && !line => vec![*x as u8],
                        Value::String(s) => s.as_bytes().to_vec(),
                        Value::Number(_) | Value::Integer(_) => ts.call::<mlua::String>(a.get(0).clone()).map_err(|x| msg_of(&x))?.as_bytes().to_vec(),
                        v if line => ts.call::<mlua::String>(v.clone()).map_err(|x| msg_of(&x))?.as_bytes().to_vec(),
                        v => return Err(bad(0, "string", type_name(v))),
                    };
                    let mut e = env.borrow_mut();
                    let fs = e.fs()?;
                    fs.write_to(h, "", &data)?;
                    if line {
                        fs.write_to(h, "", b"\n")?;
                    }
                    none()
                })?,
            )?;
        }
        let hh = h.clone();
        t.raw_set(
            "flush",
            native(lua, move |_, _| {
                let mut g = hh.borrow_mut();
                let h = g.as_mut().ok_or_else(closed)?;
                if let Handle::File(f) = h {
                    let _ = f.sync_data();
                }
                none()
            })?,
        )?;
    }
    if seek {
        let hh = h.clone();
        t.raw_set(
            "seek",
            native(lua, move |l, a| {
                let mut g = hh.borrow_mut();
                let h = g.as_mut().ok_or_else(closed)?;
                let whence = a.opt_string(0)?;
                let off = a.opt_long(1)?.unwrap_or(0);
                let to = match whence.as_deref().unwrap_or("cur") {
                    "set" => off,
                    "cur" => h.pos() as i64 + off,
                    "end" => h.size() as i64 + off,
                    w => return Err(format!("bad argument #1 to 'seek' (invalid option '{w}'")),
                };
                match h.seek(to) {
                    Ok(p) => ret(l, p as f64),
                    Err(()) => ret(l, (Value::Nil, "Position is negative")),
                }
            })?,
        )?;
    }
    Ok(t)
}

// ---------------------------------------------------------------- os

fn os_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    let env2 = env.clone();
    fns.push((
        "queueEvent",
        native(lua, move |_, a| {
            a.string(0)?;
            let mut e = env2.borrow_mut();
            if e.queue.len() < QUEUE_LIMIT {
                e.queue.push_back(Event::Lua(a.0));
            }
            none()
        })?,
    ));
    fns.push(("startTimer", f!(lua, env, |l, a, e| {
        let t = a.finite(0)?;
        let ticks = (t / 0.05 + 0.5).floor() as i64;
        let id = e.next_timer;
        e.next_timer += 1;
        e.timers.insert(id, ticks);
        ret(l, id)
    })));
    fns.push(("cancelTimer", f!(lua, env, |l, a, e| {
        let id = a.int(0)?;
        e.timers.remove(&id);
        none()
    })));
    fns.push(("setAlarm", f!(lua, env, |l, a, e| {
        let t = a.finite(0)?;
        if !(0.0..24.0).contains(&t) {
            return Err("Number out of range".into());
        }
        let day = if t > e.time { e.day } else { e.day + 1 };
        let id = e.next_alarm;
        e.next_alarm += 1;
        e.alarms.insert(id, (t, day));
        ret(l, id)
    })));
    fns.push(("cancelAlarm", f!(lua, env, |l, a, e| {
        let id = a.int(0)?;
        e.alarms.remove(&id);
        none()
    })));
    fns.push(("shutdown", f!(lua, env, |l, a, e| {
        e.cmd = Some(StateCmd::Shutdown);
        none()
    })));
    fns.push(("reboot", f!(lua, env, |l, a, e| {
        e.cmd = Some(StateCmd::Reboot);
        none()
    })));
    for n in ["getComputerID", "computerID"] {
        fns.push((n, f!(lua, env, |l, a, e| ret(l, e.id))));
    }
    for n in ["getComputerLabel", "computerLabel"] {
        fns.push((n, f!(lua, env, |l, a, e| match &e.label {
            Some(s) => ret(l, l.create_string(unlatin1(s)).map_err(|x| x.to_string())?),
            None => none(),
        })));
    }
    fns.push(("setComputerLabel", f!(lua, env, |l, a, e| {
        let s = a.opt_string(0)?;
        e.label = s.map(|s| normalise_label(&s));
        e.dirty = true;
        none()
    })));
    fns.push(("clock", f!(lua, env, |l, a, e| ret(l, e.clock as f64 * 0.05))));
    fns.push(("time", f!(lua, env, |l, a, e| {
        if let Value::Table(t) = a.get(0) {
            return ret(l, from_table(t)? as f64);
        }
        let p = a.opt_string(0)?.unwrap_or_else(|| "ingame".into()).to_lowercase();
        let now = crate::date::now_ms().div_euclid(1000);
        match p.as_str() {
            "utc" => ret(l, crate::date::hours(now)),
            "local" => ret(l, crate::date::hours(now + crate::date::local_offset())),
            "ingame" => ret(l, e.time),
            _ => Err("Unsupported operation".into()),
        }
    })));
    fns.push(("day", f!(lua, env, |l, a, e| {
        let p = a.opt_string(0)?.unwrap_or_else(|| "ingame".into()).to_lowercase();
        let now = crate::date::now_ms().div_euclid(1000);
        match p.as_str() {
            "utc" => ret(l, crate::date::day_number(now) as f64),
            "local" => ret(l, crate::date::day_number(now + crate::date::local_offset()) as f64),
            "ingame" => ret(l, e.day),
            _ => Err("Unsupported operation".into()),
        }
    })));
    fns.push(("epoch", f!(lua, env, |l, a, e| {
        let p = a.opt_string(0)?.unwrap_or_else(|| "ingame".into()).to_lowercase();
        match p.as_str() {
            "utc" | "local" => ret(l, crate::date::now_ms() as f64),
            "ingame" => ret(l, (e.day as i64 * 86400000 + (e.time * 3600000.0) as i64) as f64),
            _ => Err("Unsupported operation".into()),
        }
    })));
    fns.push(("date", f!(lua, env, |l, a, e| {
        let mut fmt = a.opt_string(0)?.map(|s| unlatin1(&s)).unwrap_or_else(|| b"%c".to_vec());
        let time = a.opt_long(1)?.unwrap_or_else(|| crate::date::now_ms().div_euclid(1000));
        let offset = if fmt.first() == Some(&b'!') {
            fmt.remove(0);
            0
        } else {
            crate::date::local_offset()
        };
        let tm = crate::date::split(time + offset);
        if fmt == b"*t" {
            let t = l.create_table().map_err(|x| x.to_string())?;
            let set = |k: &str, v: Value| t.raw_set(k, v).map_err(|x| x.to_string());
            set("year", Value::Number(tm.year as f64))?;
            set("month", Value::Number(tm.month as f64))?;
            set("day", Value::Number(tm.day as f64))?;
            set("hour", Value::Number(tm.hour as f64))?;
            set("min", Value::Number(tm.min as f64))?;
            set("sec", Value::Number(tm.sec as f64))?;
            set("wday", Value::Number((tm.dow % 7 + 1) as f64))?;
            set("yday", Value::Number(tm.yday as f64))?;
            set("isdst", Value::Boolean(false))?;
            return ret(l, t);
        }
        let mut out = Vec::new();
        crate::date::format(&fmt, &tm, offset, &mut out)?;
        ret(l, l.create_string(out).map_err(|x| x.to_string())?)
    })));
    Ok(Api { names: &["os"], fns, tasks: vec![] })
}

/// LuaDateTime.fromTable（本地时间）。
fn from_table(t: &Table) -> Result<i64, String> {
    let field = |k: &str, def: i64| -> Result<i64, String> {
        match t.raw_get::<Value>(k).unwrap_or(Value::Nil) {
            Value::Number(x) => Ok(x as i32 as i64),
            Value::Integer(x) => Ok(x),
            _ if def >= 0 => Ok(def),
            _ => Err(format!("field \"{k}\" missing in date table")),
        }
    };
    let (y, m, d) = (field("year", -1)?, field("month", -1)?, field("day", -1)?);
    let (h, mi, s) = (field("hour", 12)?, field("min", 0)?, field("sec", 0)?);
    match t.raw_get::<Value>("isdst").unwrap_or(Value::Nil) {
        Value::Nil | Value::Boolean(_) => {}
        _ => return Err("field \"isdst\" missing in date table".into()),
    }
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(0..=23).contains(&h) || !(0..=59).contains(&mi) || !(0..=59).contains(&s) {
        return Err("Invalid date".into());
    }
    let days = crate::date::days_from_civil(y, m, d);
    Ok(days * 86400 + h * 3600 + mi * 60 + s - crate::date::local_offset())
}

/// StringUtil.normaliseLabel：去掉控制字符，最多 32 个字。
fn normalise_label(s: &str) -> String {
    s.chars().filter(|&c| c as u32 >= 32 && c as u32 != 127).take(32).collect()
}

// ---------------------------------------------------------------- redstone

fn rs_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("getSides", f!(lua, env, |l, a, e| ret(l, l.create_sequence_from(SIDES).map_err(|x| x.to_string())?))));
    fns.push(("setOutput", f!(lua, env, |l, a, e| {
        let (s, on) = (a.side(0)?, a.bool(1)?);
        let v = if on { 15 } else { 0 };
        if e.rs_out[s] != v {
            e.rs_out[s] = v;
            e.dirty = true;
        }
        none()
    })));
    fns.push(("getOutput", f!(lua, env, |l, a, e| {
        let s = a.side(0)?;
        ret(l, e.rs_out[s] > 0)
    })));
    fns.push(("getInput", f!(lua, env, |l, a, e| {
        let s = a.side(0)?;
        ret(l, e.rs_in[s] > 0)
    })));
    for n in ["setAnalogOutput", "setAnalogueOutput"] {
        fns.push((n, f!(lua, env, |l, a, e| {
            let (s, v) = (a.side(0)?, a.int(1)?);
            if !(0..=15).contains(&v) {
                return Err("Expected number in range 0-15".into());
            }
            if e.rs_out[s] != v as u8 {
                e.rs_out[s] = v as u8;
                e.dirty = true;
            }
            none()
        })));
    }
    for n in ["getAnalogOutput", "getAnalogueOutput"] {
        fns.push((n, f!(lua, env, |l, a, e| {
            let s = a.side(0)?;
            ret(l, e.rs_out[s])
        })));
    }
    for n in ["getAnalogInput", "getAnalogueInput"] {
        fns.push((n, f!(lua, env, |l, a, e| {
            let s = a.side(0)?;
            ret(l, e.rs_in[s])
        })));
    }
    fns.push(("setBundledOutput", f!(lua, env, |l, a, e| {
        let (s, v) = (a.side(0)?, a.int(1)?);
        if e.b_out[s] != v as u16 {
            e.b_out[s] = v as u16;
            e.dirty = true;
        }
        none()
    })));
    fns.push(("getBundledOutput", f!(lua, env, |l, a, e| {
        let s = a.side(0)?;
        ret(l, e.b_out[s])
    })));
    fns.push(("getBundledInput", f!(lua, env, |l, a, e| {
        let s = a.side(0)?;
        ret(l, e.b_in[s])
    })));
    fns.push(("testBundledInput", f!(lua, env, |l, a, e| {
        let (s, m) = (a.side(0)?, a.int(1)?);
        ret(l, (e.b_in[s] as i32 & m) == m)
    })));
    Ok(Api { names: &["rs", "redstone"], fns, tasks: vec![] })
}

// ---------------------------------------------------------------- peripheral（这一版没有外设）

fn peripheral_api(lua: &Lua) -> mlua::Result<Api> {
    let fns = vec![
        ("isPresent", native(lua, |l, a| {
            a.string(0)?;
            ret(l, false)
        })?),
        ("getType", native(lua, |_, a| {
            a.string(0)?;
            none()
        })?),
        ("hasType", native(lua, |_, a| {
            a.string(0)?;
            a.string(1)?;
            none()
        })?),
        ("getMethods", native(lua, |_, a| {
            a.string(0)?;
            none()
        })?),
        ("call", native(lua, |_, a| {
            a.string(0)?;
            a.string(1)?;
            Err("No peripheral attached".into())
        })?),
    ];
    Ok(Api { names: &["peripheral"], fns, tasks: vec![] })
}

// ---------------------------------------------------------------- pocket

fn pocket_api(lua: &Lua) -> mlua::Result<Api> {
    let fns = vec![
        ("equipBack", native(lua, |l, _| ret(l, (false, "Cannot find a valid upgrade")))?),
        ("unequipBack", native(lua, |l, _| ret(l, (false, "Nothing to unequip")))?),
    ];
    Ok(Api { names: &["pocket"], fns, tasks: vec![] })
}

fn pocketloc_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let tasks = vec![("state", f!(lua, env, |l, a, e| ret(l, e.task("pocketloc.state", vec![]))))];
    Ok(Api { names: &["pocketloc"], fns: vec![], tasks })
}

// ---------------------------------------------------------------- 系统设备

fn device_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let fns = vec![(
        "info",
        f!(lua, env, |l, a, e| {
            let t = l.create_table().map_err(|x| x.to_string())?;
            let set = |k: &str, v: Value| t.raw_set(k, v).map_err(|x| x.to_string());
            set("id", Value::Number(e.id as f64))?;
            set("label", Value::String(l.create_string(unlatin1(e.label.as_deref().unwrap_or(""))).map_err(|x| x.to_string())?))?;
            set("kind", Value::String(l.create_string(if e.kind == Kind::Pocket { "pocket" } else { "computer" }).map_err(|x| x.to_string())?))?;
            set("dimension", Value::String(l.create_string("minecraft:overworld").map_err(|x| x.to_string())?))?;
            set("x", Value::Number(e.block[0] as f64))?;
            set("y", Value::Number(e.block[1] as f64))?;
            set("z", Value::Number(e.block[2] as f64))?;
            set("systemAccess", Value::Boolean(true))?;
            ret(l, t)
        }),
    )];
    Ok(Api { names: &["systemdevice"], fns, tasks: vec![] })
}

/// SystemFileApi.safePath
fn safe_path(path: &str, allow_root: bool) -> Result<String, String> {
    let mut p = path.replace('\\', "/");
    while p.starts_with('/') {
        p.remove(0);
    }
    while p.ends_with('/') {
        p.pop();
    }
    if p.contains('\0') {
        return Err("路径无效".into());
    }
    for seg in p.split('/') {
        if seg == ".." || seg == "." || seg.is_empty() && !p.is_empty() {
            return Err("路径不能包含空段、. 或 ..".into());
        }
    }
    if !allow_root && p.is_empty() {
        return Err("不能修改电脑根目录".into());
    }
    Ok(p)
}

fn io_fail(action: &str, detail: &str) -> String {
    if detail.is_empty() { action.to_string() } else { format!("{action}: {detail}") }
}

/// 别的电脑的目录（ComputerCraftAPI.createSaveDirMount("computer/<id>")）。
fn mount_dir(e: &Env, id: i32) -> Result<PathBuf, String> {
    if id < 0 {
        return Err("电脑 ID 不能小于 0".into());
    }
    Ok(e.computers_dir().join(id.to_string()))
}

fn real(root: &std::path::Path, p: &str) -> PathBuf {
    if p.is_empty() { root.to_path_buf() } else { root.join(p) }
}

fn read_file(e: &Env, id: i32, path: &str) -> Result<Vec<u8>, String> {
    let p = safe_path(path, false)?;
    let r = real(&mount_dir(e, id)?, &p);
    if r.is_dir() {
        return Err(io_fail("无法读取文件", vfs::NOT_A_FILE));
    }
    std::fs::read(&r).map_err(|_| io_fail("无法读取文件", if r.exists() { vfs::ACCESS_DENIED } else { vfs::NO_SUCH_FILE }))
}

fn make_tree(root: &std::path::Path, path: &str) -> Result<(), String> {
    let mut cur = String::new();
    for seg in path.split('/') {
        if !cur.is_empty() {
            cur.push('/');
        }
        cur.push_str(seg);
        let r = real(root, &cur);
        if !r.exists() {
            std::fs::create_dir_all(&r).map_err(|_| vfs::ACCESS_DENIED.to_string())?;
        } else if !r.is_dir() {
            return Err(format!("{cur} 不是目录"));
        }
    }
    Ok(())
}

fn make_parents(root: &std::path::Path, path: &str) -> Result<(), String> {
    match path.rfind('/') {
        Some(i) if i > 0 => make_tree(root, &path[..i]),
        _ => {
            let _ = std::fs::create_dir_all(root);
            Ok(())
        }
    }
}

fn write_file(e: &Env, id: i32, path: &str, data: &[u8]) -> Result<usize, String> {
    let p = safe_path(path, false)?;
    let root = mount_dir(e, id)?;
    let fail = |m: &str| io_fail("无法写入文件", m);
    make_parents(&root, &p).map_err(|m| fail(&m))?;
    let target = real(&root, &p);
    if target.is_dir() {
        return Err(fail("目标路径是目录"));
    }
    let tag = format!("{:016x}", rand64());
    let tmp = real(&root, &format!("{p}.ccsystem-{tag}.tmp"));
    let bak = real(&root, &format!("{p}.ccsystem-{tag}.bak"));
    std::fs::write(&tmp, data).map_err(|_| fail(vfs::ACCESS_DENIED))?;
    let moved = target.exists() && std::fs::rename(&target, &bak).is_ok();
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_file(&tmp);
        if moved {
            let _ = std::fs::rename(&bak, &target);
        }
        return Err(fail(vfs::ACCESS_DENIED));
    }
    if moved {
        let _ = std::fs::remove_file(&bak);
    }
    Ok(data.len())
}

thread_local! {
    static RNG: Cell<u64> = Cell::new(crate::date::now_ms() as u64 ^ 0x9E37_79B9_7F4A_7C15);
}

fn rand64() -> u64 {
    RNG.with(|r| {
        let mut x = r.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        r.set(x);
        x
    })
}

fn uuid() -> String {
    let (a, b) = (rand64(), rand64());
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    let a = (a & 0xffff_ffff_ffff_0fff) | 0x4000;
    format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xffff, a & 0xffff, b >> 48, b & 0xffff_ffff_ffff)
}

fn dir_used(p: &std::path::Path) -> u64 {
    let mut n = 500;
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let m = e.metadata();
            if m.as_ref().is_ok_and(|m| m.is_dir()) {
                n += dir_used(&e.path());
            } else {
                n += m.map_or(0, |m| m.len()).max(500);
            }
        }
    }
    n
}

fn computerfs_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("currentId", f!(lua, env, |l, a, e| ret(l, e.id))));
    fns.push(("listComputers", f!(lua, env, |l, a, e| {
        let mut ids: Vec<u64> = std::fs::read_dir(e.computers_dir())
            .map(|rd| rd.flatten().filter(|x| x.path().is_dir()).filter_map(|x| x.file_name().to_str().filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())).and_then(|s| s.parse().ok())).collect())
            .unwrap_or_default();
        ids.sort();
        ret(l, l.create_sequence_from(ids.into_iter().map(|x| x as f64)).map_err(|x| x.to_string())?)
    })));
    fns.push(("list", f!(lua, env, |l, a, e| {
        let (id, path) = (a.int(0)?, a.string(1)?);
        let p = safe_path(&path, true)?;
        let r = real(&mount_dir(&e, id)?, &p);
        if !p.is_empty() && !r.exists() {
            return Err(io_fail("无法读取目录", vfs::NO_SUCH_FILE));
        }
        if !p.is_empty() && !r.is_dir() {
            return Err(io_fail("无法读取目录", vfs::NOT_A_DIRECTORY));
        }
        let mut v: Vec<String> = std::fs::read_dir(&r).map(|rd| rd.flatten().map(|x| x.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        v.sort();
        ret(l, l.create_sequence_from(v.iter().map(|s| l.create_string(s).unwrap())).map_err(|x| x.to_string())?)
    })));
    fns.push(("stat", f!(lua, env, |l, a, e| {
        let (id, path) = (a.int(0)?, a.string(1)?);
        let p = safe_path(&path, true)?;
        let root = mount_dir(&e, id)?;
        let r = real(&root, &p);
        let exists = p.is_empty() || r.exists();
        let t = l.create_table().map_err(|x| x.to_string())?;
        let set = |k: &str, v: Value| t.raw_set(k, v).map_err(|x| x.to_string());
        set("exists", Value::Boolean(exists))?;
        if exists {
            let dir = p.is_empty() || r.is_dir();
            set("directory", Value::Boolean(dir))?;
            set("size", Value::Number(if dir { 0.0 } else { r.metadata().map_or(0, |m| m.len()) as f64 }))?;
            set("readOnly", Value::Boolean(false))?;
        }
        set("capacity", Value::Number(MOUNT_CAPACITY))?;
        let used = if root.exists() { dir_used(&root) } else { 500 } as f64;
        set("remaining", Value::Number((MOUNT_CAPACITY + 500.0 - used).max(0.0)))?;
        ret(l, t)
    })));
    fns.push(("read", f!(lua, env, |l, a, e| {
        let (id, path) = (a.int(0)?, a.string(1)?);
        let data = read_file(&e, id, &path)?;
        ret(l, l.create_string(data).map_err(|x| x.to_string())?)
    })));
    fns.push(("write", f!(lua, env, |l, a, e| {
        let (id, path, data) = (a.int(0)?, a.string(1)?, a.bytes(2)?);
        ret(l, write_file(&e, id, &path, &data)? as f64)
    })));
    fns.push(("append", f!(lua, env, |l, a, e| {
        let (id, path, data) = (a.int(0)?, a.string(1)?, a.bytes(2)?);
        let p = safe_path(&path, false)?;
        let root = mount_dir(&e, id)?;
        let fail = |m: &str| io_fail("无法追加文件", m);
        make_parents(&root, &p).map_err(|m| fail(&m))?;
        let r = real(&root, &p);
        if r.is_dir() {
            return Err(fail(vfs::CANNOT_WRITE_TO_DIRECTORY));
        }
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&r).map_err(|_| fail(vfs::ACCESS_DENIED))?;
        f.write_all(&data).map_err(|_| fail(vfs::ACCESS_DENIED))?;
        ret(l, data.len() as f64)
    })));
    fns.push(("mkdir", f!(lua, env, |l, a, e| {
        let (id, path) = (a.int(0)?, a.string(1)?);
        let p = safe_path(&path, false)?;
        make_tree(&mount_dir(&e, id)?, &p).map_err(|m| io_fail("无法创建目录", &m))?;
        ret(l, true)
    })));
    fns.push(("delete", f!(lua, env, |l, a, e| {
        let (id, path) = (a.int(0)?, a.string(1)?);
        let p = safe_path(&path, false)?;
        let r = real(&mount_dir(&e, id)?, &p);
        if !r.exists() {
            return ret(l, false);
        }
        let res = if r.is_dir() { std::fs::remove_dir_all(&r) } else { std::fs::remove_file(&r) };
        res.map_err(|_| io_fail("无法删除路径", vfs::ACCESS_DENIED))?;
        ret(l, true)
    })));
    fns.push(("push", f!(lua, env, |l, a, e| {
        let (sid, spath, tid, tpath) = (a.int(0)?, a.string(1)?, a.int(2)?, a.string(3)?);
        let data = read_file(&e, sid, &spath)?;
        ret(l, write_file(&e, tid, &tpath, &data)? as f64)
    })));
    Ok(Api { names: &["computerfs"], fns, tasks: vec![] })
}

/// RadarApi.range
fn radar_range(r: i32) -> Result<i32, String> {
    if r != -1 && r < 1 { Err("扫描距离必须是正整数或 -1".into()) } else { Ok(r) }
}

fn radar_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut tasks = Vec::new();
    tasks.push(("position", f!(lua, env, |l, a, e| ret(l, e.task("radar.position", vec![])))));
    tasks.push(("scan", f!(lua, env, |l, a, e| {
        let range = radar_range(a.int(0)?)?;
        let mut opts = [true; 3];
        if !a.get(1).is_nil() {
            let t = a.table(1)?;
            for (i, k) in ["living", "projectiles", "structures"].iter().enumerate() {
                match t.raw_get::<Value>(*k).unwrap_or(Value::Nil) {
                    Value::Nil => {}
                    Value::Boolean(b) => opts[i] = b,
                    _ => return Err(format!("radar.scan 选项 {k} 必须是布尔值")),
                }
            }
        }
        ret(l, e.task("radar.scan", vec![Val::n(range), Val::Bool(opts[0]), Val::Bool(opts[1]), Val::Bool(opts[2])]))
    })));
    for (n, what) in [("living", "radar.living"), ("projectiles", "radar.projectiles"), ("structures", "radar.structures")] {
        tasks.push((n, f!(lua, env, |l, a, e| {
            let range = radar_range(a.int(0)?)?;
            ret(l, e.task(what, vec![Val::n(range)]))
        })));
    }
    Ok(Api { names: &["radar"], fns: vec![], tasks })
}

fn channel(a: &A, i: usize) -> Result<u16, String> {
    let c = a.int(i)?;
    if !(0..=65535).contains(&c) { Err("频道必须是 0..65535".into()) } else { Ok(c as u16) }
}

fn modem_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("open", f!(lua, env, |l, a, e| {
        let c = channel(&a, 0)?;
        e.modem.insert(c);
        none()
    })));
    fns.push(("isOpen", f!(lua, env, |l, a, e| {
        let c = channel(&a, 0)?;
        ret(l, e.modem.contains(&c))
    })));
    fns.push(("close", f!(lua, env, |l, a, e| {
        let c = channel(&a, 0)?;
        e.modem.remove(&c);
        none()
    })));
    fns.push(("closeAll", f!(lua, env, |l, a, e| {
        e.modem.clear();
        none()
    })));
    fns.push(("transmit", f!(lua, env, |l, a, e| {
        let (c, r) = (channel(&a, 0)?, channel(&a, 1)?);
        let payload = from_lua(a.get(2), 0);
        e.modem_out.push((c, r, payload));
        none()
    })));
    fns.push(("isWireless", native(lua, |l, _| ret(l, true))?));
    fns.push(("isInterdimensional", native(lua, |l, _| ret(l, true))?));
    Ok(Api { names: &["systemmodem"], fns, tasks: vec![] })
}

/// JLayer Bitstream.readFrame + Header.bitrate：找第一个 MPEG 音频帧，返回比特率（bit/s）。
fn mp3_bitrate(b: &[u8]) -> Option<f64> {
    let mut i = 0;
    // ID3v2 标签
    if b.len() > 10 && &b[..3] == b"ID3" {
        let n = ((b[6] as usize & 0x7f) << 21) | ((b[7] as usize & 0x7f) << 14) | ((b[8] as usize & 0x7f) << 7) | (b[9] as usize & 0x7f);
        i = 10 + n;
    }
    const V1L3: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
    const V1L2: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0];
    const V1L1: [u32; 16] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0];
    const V2L1: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0];
    const V2L23: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
    while i + 4 <= b.len() {
        if b[i] == 0xFF && b[i + 1] & 0xE0 == 0xE0 {
            let ver = (b[i + 1] >> 3) & 3;
            let layer = (b[i + 1] >> 1) & 3;
            let br = (b[i + 2] >> 4) as usize;
            let sr = (b[i + 2] >> 2) & 3;
            if ver != 1 && layer != 0 && br != 0 && br != 15 && sr != 3 {
                let kbps = match (ver == 3, layer) {
                    (true, 1) => V1L3[br],
                    (true, 2) => V1L2[br],
                    (true, _) => V1L1[br],
                    (false, 3) => V2L1[br],
                    (false, _) => V2L23[br],
                };
                return Some(kbps as f64 * 1000.0);
            }
        }
        i += 1;
    }
    None
}

fn audio_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("play", f!(lua, env, |l, a, e| {
        let path = a.string(0)?;
        let looping = a.opt_bool(1)?.unwrap_or(false);
        let mut p = path.replace('\\', "/");
        while p.starts_with('/') {
            p.remove(0);
        }
        if !p.to_lowercase().ends_with(".mp3") {
            return Err("只能播放 .mp3 文件".into());
        }
        if p.is_empty() || p.contains('\0') {
            return Err("MP3 路径无效".into());
        }
        if p.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
            return Err("MP3 路径不能包含空段、. 或 ..".into());
        }
        let r = real(&mount_dir(&e, e.id as i32)?, &p);
        let bytes = std::fs::read(&r).map_err(|_| format!("无法读取 MP3: {}", if r.exists() { vfs::NOT_A_FILE } else { vfs::NO_SUCH_FILE }))?;
        if bytes.is_empty() {
            return Err("MP3 大小必须是 1..2147483647 字节".into());
        }
        let rate = mp3_bitrate(&bytes).ok_or("MP3 没有有效音频帧")?;
        let duration = (bytes.len() as f64 * 8.0 / rate * 1.5).max(0.1);
        let id = uuid();
        let (volume, range, gt) = (e.volume as f32, e.range as f32, e.game_time);
        e.audio.push((Playback { id: id.clone(), bytes: Arc::new(bytes), looping, volume, range, duration }, gt));
        e.dirty = true;
        ret(l, id)
    })));
    fns.push(("stop", f!(lua, env, |l, a, e| {
        let id = a.string(0)?;
        if id.trim().is_empty() || id.chars().count() > 64 {
            return Err("播放 ID 无效".into());
        }
        let n = e.audio.len();
        e.audio.retain(|p| p.0.id != id);
        e.dirty = true;
        ret(l, e.audio.len() != n)
    })));
    fns.push(("stopAll", f!(lua, env, |l, a, e| {
        let n = e.audio.len();
        e.audio.clear();
        e.dirty = true;
        ret(l, n)
    })));
    fns.push(("setVolume", f!(lua, env, |l, a, e| {
        let v = a.num(0)?;
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err("音量必须是 0..1".into());
        }
        e.volume = v;
        e.dirty = true;
        ret(l, v)
    })));
    fns.push(("getVolume", f!(lua, env, |l, a, e| ret(l, e.volume))));
    fns.push(("setRange", f!(lua, env, |l, a, e| {
        let v = a.num(0)?;
        if !v.is_finite() || v < 0.0 {
            return Err("声音范围必须是非负有限数字".into());
        }
        e.range = v;
        e.dirty = true;
        ret(l, v)
    })));
    fns.push(("getRange", f!(lua, env, |l, a, e| ret(l, e.range))));
    fns.push(("status", f!(lua, env, |l, a, e| {
        let list = l.create_table().map_err(|x| x.to_string())?;
        for (i, (p, _)) in e.audio.iter().enumerate() {
            let t = l.create_table().map_err(|x| x.to_string())?;
            let set = |k: &str, v: Value| t.raw_set(k, v).map_err(|x| x.to_string());
            set("id", Value::String(l.create_string(&p.id).map_err(|x| x.to_string())?))?;
            set("loop", Value::Boolean(p.looping))?;
            set("bytes", Value::Number(p.bytes.len() as f64))?;
            set("duration", Value::Number(p.duration))?;
            set("listeners", Value::Number(0.0))?;
            list.raw_set(i + 1, t).map_err(|x| x.to_string())?;
        }
        ret(l, list)
    })));
    Ok(Api { names: &["audio"], fns, tasks: vec![] })
}

/// NoteBlockInstrument 的名字（只有能用的那些）。
const INSTRUMENTS: [&str; 16] = ["harp", "basedrum", "snare", "hat", "bass", "flute", "bell", "guitar", "chime", "xylophone", "iron_xylophone", "cow_bell", "didgeridoo", "bit", "banjo", "pling"];

fn speaker_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("playNote", f!(lua, env, |l, a, e| {
        let inst = a.string(0)?;
        let volume = a.opt_finite(1)?.unwrap_or(1.0).clamp(0.0, 3.0) as f32;
        let pitch = a.opt_finite(2)?.unwrap_or(1.0) as f32;
        let Some(name) = INSTRUMENTS.iter().find(|n| n.eq_ignore_ascii_case(&inst)) else {
            return Err("Invalid instrument, \"null\"!".into());
        };
        if e.notes >= 8 {
            return ret(l, false);
        }
        e.notes += 1;
        let id = e.id;
        e.sounds.push(Sound { computer: id, name: format!("block.note_block.{name}"), volume, pitch: 2f64.powf((pitch as f64 - 12.0) / 12.0) as f32 });
        ret(l, true)
    })));
    fns.push(("playSound", f!(lua, env, |l, a, e| {
        let name = a.string(0)?;
        let volume = a.opt_finite(1)?.unwrap_or(1.0).clamp(0.0, 3.0) as f32;
        let pitch = a.opt_finite(2)?.unwrap_or(1.0) as f32;
        if name.chars().count() > 512 {
            return Err("bad argument #1 (sound name is too long)".into());
        }
        let ok = |s: &str, ns: bool| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.') || (!ns && c == '/'));
        let (ns, path) = name.split_once(':').unwrap_or(("minecraft", &name));
        if !ok(ns, true) || !ok(path, false) {
            return Err("bad argument #1 (malformed sound name)".into());
        }
        // 唱片的歌不让放
        if path.starts_with("music_disc.") {
            return ret(l, false);
        }
        if e.sound_pending || e.dfpwm.as_ref().is_some_and(|d| d.unplayed || d.end.is_some_and(|end| end >= Instant::now())) {
            return ret(l, false);
        }
        if e.dfpwm.take().is_some() {
            e.pcm.clear();
            e.pcm_stops += 1;
            e.dirty = true;
        }
        e.sound_pending = true;
        let id = e.id;
        e.sounds.push(Sound { computer: id, name: path.to_string(), volume, pitch });
        ret(l, true)
    })));
    fns.push(("playAudio", f!(lua, env, |l, a, e| {
        let t = a.table(0)?;
        let vol = a.opt_finite(1)?;
        let len = t.raw_len();
        if len == 0 {
            return Err("Cannot play empty audio".into());
        }
        if len > 128 * 1024 {
            return Err("Audio data is too large".into());
        }
        let playing = e.dfpwm.as_ref().is_some_and(|d| d.unplayed || d.end.is_some_and(|end| end >= Instant::now()));
        if !playing {
            e.dfpwm = Some(Dfpwm { unplayed: true, volume: 1.0, ..Default::default() });
        }
        e.sound_pending = false;
        let d = e.dfpwm.as_mut().unwrap();
        if d.pending.is_some() {
            return ret(l, false);
        }
        // DfpwmState.pushBuffer：编码
        let (c0, s0, p0) = (d.charge, d.strength, d.prev);
        let mut out = Vec::with_capacity(len / 8);
        for i in 0..len / 8 {
            let mut byte = 0i32;
            for j in 1..=8 {
                let k = i * 8 + j;
                let level = match t.raw_get::<Value>(k).unwrap_or(Value::Nil) {
                    Value::Number(x) if x.is_finite() => x as i32,
                    Value::Integer(x) => x as i32,
                    Value::Number(x) => return Err(format!("bad item #{k} (number expected, got {})", num_type(x))),
                    v => return Err(format!("bad item #{k} (number expected, got {})", type_name(&v))),
                };
                if !(-128..=127).contains(&level) {
                    return Err(format!("table item #{k} must be between -128 and 127"));
                }
                let bit = level > d.charge || (level == d.charge && d.charge == 127);
                let target = if bit { 127 } else { -128 };
                let mut next = d.charge + ((d.strength * (target - d.charge) + (1 << 9)) >> 10);
                if next == d.charge && next != target {
                    next += if bit { 1 } else { -1 };
                }
                let z = if bit == d.prev { (1 << 10) - 1 } else { 0 };
                let mut ns = d.strength;
                if d.strength != z {
                    ns += if bit == d.prev { 1 } else { -1 };
                }
                if ns < 2 << 2 {
                    ns = 2 << 2;
                }
                d.charge = next;
                d.strength = ns;
                d.prev = bit;
                byte = (byte >> 1) + if bit { 128 } else { 0 };
            }
            out.push(byte as u8);
        }
        d.volume = vol.unwrap_or(d.volume as f64).clamp(0.0, 3.0) as f32;
        d.pending = Some((c0, s0, p0, out, d.volume));
        ret(l, true)
    })));
    fns.push(("stop", f!(lua, env, |l, a, e| {
        e.dfpwm = None;
        e.pcm.clear();
        e.pcm_stops += 1;
        e.dirty = true;
        none()
    })));
    Ok(Api { names: &["speaker"], fns, tasks: vec![] })
}

fn unicode_api(lua: &Lua, env: &Rc<RefCell<Env>>) -> mlua::Result<Api> {
    let mut fns = Vec::new();
    fns.push(("encode", f!(lua, env, |l, a, e| {
        let b = a.bytes(0)?;
        let text = std::str::from_utf8(&b).map_err(|_| "文本必须是有效的 UTF-8 编码".to_string())?;
        let mut out = Vec::with_capacity(text.len() * 2);
        for c in text.chars() {
            let p = c as u32;
            if p < 128 {
                out.push(p as u8);
            } else if let Some(pair) = crate::term::encode_point(p) {
                out.extend_from_slice(&pair);
            } else {
                let g = c.to_string();
                let code = match e.glyphs.iter().find(|(_, v)| **v == g) {
                    Some((k, _)) => *k,
                    None => {
                        if e.next_code > 255 {
                            return Err("当前画面的非中文 Unicode 字符过多，请先调用 uterm.clear()".into());
                        }
                        let k = e.next_code as u8;
                        e.next_code += 1;
                        e.glyphs.insert(k, g);
                        k
                    }
                };
                out.push(code);
                out.push(b' ');
            }
        }
        e.dirty = true;
        ret(l, l.create_string(out).map_err(|x| x.to_string())?)
    })));
    fns.push(("reset", f!(lua, env, |l, a, e| {
        e.glyphs.clear();
        e.next_code = 242;
        e.dirty = true;
        none()
    })));
    fns.push(("glyphCount", f!(lua, env, |l, a, e| ret(l, e.glyphs.len()))));
    fns.push(("sync", f!(lua, env, |l, a, e| {
        e.dirty = true;
        none()
    })));
    Ok(Api { names: &["unicode"], fns, tasks: vec![] })
}
