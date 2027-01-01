//! 场景测试：compat-bridge 里要本机模组 jar 的场景（openspec 变更 compat-bridge，specs/compat-bridge/spec.md，design.md D10）：
//! 窗户原 jar 和移植版一致、活板门和小径直接能用、试点 jar 不缺。用测试模组的场景在 `scenario_compat_bridge.rs`。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。jar 从仓库的 `run/mods/` 复制到临时目录再装；找不到 jar、Java 25、
//! 原版 jar、NeoForge 参考源码时直接失败，不跳过。
//!
//! JVM 和全局注册表一个进程只能装一次，所以每种装法在自己的子进程里跑（[`run_child`]）。窗户的对照（[`compare`]）：
//! 同一段脚本在两个子进程里各跑一次，一个装移植版、一个走桥，各自把结果写成文本，父进程逐行比。

use glam::{DVec3, IVec3};
use modjar::Jars;
use modtest::Game;
use sim::hooks::{Env, Hooks};
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::place::{UP, from_yaw, vec as step};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use world::blocks::{Block, Box6, opposite, reg};
use world::log::Capture;
use world::{AIR, BlockId, STONE};

const WINDOWS_JAR: &str = "mcw-windows-2.4.3-mc26.3neoforge.jar";
const TRAPDOORS_JAR: &str = "mcw-trapdoors-1.1.5-mc26.3neoforge.jar";
const PATHS_JAR: &str = "mcw-paths-1.1.1-mc26.3neoforge.jar";
const FURNITURE_JAR: &str = "mcw-furniture-3.4.2-mc26.3neoforge.jar";
/// compat-bridge-4 的试点（compat-bridge-waddles / Waddles 的原 jar 能装上 / 链接检查）。
const WADDLES_JAR: &str = "Waddles-neoforge-26.3-0.15.0.jar";

// ---------------- 文件和目录 ----------------

/// 仓库根目录（worktree 里就是 worktree 的根）。
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").to_path_buf()
}

/// `run/mods/` 里的模组 jar，只读。
fn mod_jar(file: &str) -> PathBuf {
    let p = root().join("run").join("mods").join(file);
    assert!(p.is_file(), "缺模组 jar：把 {file} 放到仓库的 run/mods 目录里（找的是 {}）", p.display());
    p
}

/// 系统临时目录下的 `rmc-test-bridge-jar-<进程号>-<序号>`，drop 时删掉。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-bridge-jar-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：要跑的测试名、装法、父进程建好的临时目录。
const CHILD: &str = "RMC_TEST_BRIDGE_JAR_CHILD";
const CHILD_HOW: &str = "RMC_TEST_BRIDGE_JAR_HOW";
const CHILD_DIR: &str = "RMC_TEST_BRIDGE_JAR_DIR";
/// 子进程最多跑多久。
const CHILD_LIMIT: Duration = Duration::from_secs(300);

/// 装法：Rust 移植版、走桥。
const PORTED: &str = "ported";
const BRIDGED: &str = "bridged";

/// 当前进程是不是跑测试 `test` 的子进程；是的话返回（装法，临时目录）。
fn child_of(test: &str) -> Option<(String, PathBuf)> {
    (std::env::var(CHILD).as_deref() == Ok(test)).then(|| {
        let how = std::env::var(CHILD_HOW).expect("父进程应给装法");
        (how, std::env::var_os(CHILD_DIR).expect("父进程应给临时目录").into())
    })
}

/// 把自己这个测试程序再跑一遍、只跑 `test`，等它结束；退出码不是 0 或者超时就失败，报错里有子进程的输出。返回 stderr。
fn run_child(test: &str, how: &str, dir: &Path) -> String {
    let mut child = Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args(["--exact", &format!("jar_compat_bridge::{test}"), "--nocapture"])
        .env(CHILD, test)
        .env(CHILD_HOW, how)
        .env(CHILD_DIR, dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("跑不起子进程");
    // 边跑边读，管道满了子进程会卡住
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let end = Instant::now() + CHILD_LIMIT;
    let status = loop {
        if let Some(s) = child.try_wait().expect("等子进程") {
            break Some(s);
        }
        if Instant::now() >= end {
            // 只结束自己启动的这一个
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (out, err) = (out.join().unwrap(), err.join().unwrap());
    let text = format!("---- 子进程 stdout ----\n{out}\n---- 子进程 stderr ----\n{err}");
    let Some(status) = status else { panic!("{test}（{how}）的子进程超过 {} 秒没结束，已结束它\n{text}", CHILD_LIMIT.as_secs()) };
    assert_eq!(status.code(), Some(0), "{test}（{how}）在子进程里失败了\n{text}");
    // 名字写错时一个测试也不跑，退出码也是 0
    assert!(out.contains("1 passed"), "子进程里没有跑到 {test}\n{text}");
    err
}

/// 另开线程读到底。
fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = r.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    })
}

/// 在子进程里由桥装上 `jar`，再跑 `body`。
fn with_bridged(test: &str, jar: &str, body: impl FnOnce(&Started)) {
    if let Some((how, dir)) = child_of(test) {
        body(&start(&dir, jar, &how));
        return;
    }
    let dir = TempDir::new();
    run_child(test, BRIDGED, &dir.0);
}

// ---------------- 启动 ----------------

struct Started {
    hooks: Arc<Hooks>,
    /// 启动时写的警告和错误。
    log: Vec<String>,
}

/// 完整的启动（design.md D2），只有 `jar` 一个模组：扫 `<dir>/mods` → 桥 → 检查 → 装 jar 表 → 建注册表并冻结。
/// 装法是 [`PORTED`] 时装 Rust 移植版 `mcwwindows`、jar 只读资源；是 [`BRIDGED`] 时一个 Rust 模组也不装，jar 走桥。
fn start(dir: &Path, jar: &str, how: &str) -> Started {
    let log = Capture::start();
    let mods = dir.join("mods");
    let rules = dir.join("rules");
    std::fs::create_dir_all(&mods).expect("建模组目录");
    std::fs::create_dir_all(&rules).expect("建规则目录");
    std::fs::copy(mod_jar(jar), mods.join(jar)).unwrap_or_else(|e| panic!("复制不了 {jar}：{e}"));

    let ported: &[&str] = match how {
        PORTED => &["mcwwindows"],
        BRIDGED => &[],
        _ => panic!("不认识的装法 {how}"),
    };
    let mut jars = Jars::scan(&mods).expect("扫模组目录");
    let o = jvmbridge::Options { java_dir: root().join("run"), ..Default::default() };
    let bridged = jvmbridge::load(&mut jars, ported, &o);
    // 装错了边，对照就成了自己比自己
    assert_eq!(bridged.len(), usize::from(how == BRIDGED), "{how}：桥装上的模组个数，日志：{:#?}", log.lines());
    assert_eq!(jvmbridge::started(), how == BRIDGED, "{how}：JVM 启动了没有");
    let ids: Vec<&str> = ported.iter().copied().chain(bridged.iter().map(|m| m.id)).collect();
    jars.check(&ids, &[]);
    modjar::install(jars).expect("装模组 jar 表");
    let hooks = modlist::start_with(Some(ported), &bridged, &Env { rules_dir: rules }).unwrap_or_else(|e| panic!("启动失败：{e}"));
    Started { hooks: Arc::new(hooks), log: log.lines() }
}

// ---------------- 注册表 ----------------

/// 命名空间 `ns` 的方块，按注册顺序。
fn blocks(ns: &str) -> Vec<&'static Block> {
    reg().blocks.iter().filter(|b| b.ident.namespace() == ns).collect()
}

/// 命名空间 `ns` 的物品的 id，按注册顺序。
fn items(ns: &str) -> Vec<&'static str> {
    reg().items.iter().map(|i| i.ident).filter(|i| i.namespace() == ns).map(|i| i.as_str()).collect()
}

/// 模组 `ns` 注册的分页：（分页 id，里面的物品 id）。
fn tabs(ns: &str) -> Vec<(&'static str, Vec<&'static str>)> {
    let r = reg();
    r.mod_tabs.iter().filter(|t| t.id.namespace() == ns).map(|t| (t.id.as_str(), r.tabs[t.index].iter().map(|&i| r.items[i as usize].ident.as_str()).collect())).collect()
}

/// `full_id`，方括号里的属性按名字排：两边属性的先后可以不同，不算不一致。
fn state_id(id: BlockId) -> String {
    let s = reg().full_id(id);
    let Some((name, rest)) = s.split_once('[') else { return s };
    let mut props: Vec<&str> = rest.trim_end_matches(']').split(',').collect();
    props.sort_unstable();
    format!("{name}[{}]", props.join(","))
}

fn state(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有方块 {name}"))
}

/// 手里拿一个 `name`。
fn hold(name: &str) -> Slot {
    Some(Stack::named(name, 1).unwrap_or_else(|| panic!("注册表里没有物品 {name}")))
}

// ---------------- 形状 ----------------

/// 盒子盖住的区域，写成和盒子怎么拆无关的样子（单位 1/16 格）：同一个区域总是同一串文字，不同的区域一定不同。
///
/// 坐标先取到百万分之一格（f32 的误差比它小，0.01/16 格是 625 个），用全部盒子的边把空间切成网格，
/// 去掉两侧完全一样的切面（剩下的切面只由区域决定），最后把每排 x 方向上连着的小格并成一段。
fn region(boxes: &[Box6]) -> String {
    let b: Vec<[i64; 6]> = boxes.iter().map(|b| b.map(|v| (v as f64 * 1e6).round() as i64)).filter(|b| (0..3).all(|k| b[k] < b[k + 3])).collect();
    if b.is_empty() {
        return "空".into();
    }
    let cuts: [Vec<i64>; 3] = std::array::from_fn(|k| b.iter().flat_map(|b| [b[k], b[k + 3]]).collect::<BTreeSet<_>>().into_iter().collect());
    let n: [usize; 3] = std::array::from_fn(|k| cuts[k].len() - 1);
    let filled = |i: [usize; 3]| b.iter().any(|b| (0..3).all(|k| b[k] <= cuts[k][i[k]] && cuts[k][i[k] + 1] <= b[k + 3]));
    // 第 k 个轴的第 j 层和前一层有没有不一样的地方
    let differs = |k: usize, j: usize| {
        let (u, v) = ((k + 1) % 3, (k + 2) % 3);
        (0..n[u]).any(|a| {
            (0..n[v]).any(|c| {
                let mut i = [0; 3];
                (i[u], i[v], i[k]) = (a, c, j);
                let here = filled(i);
                i[k] = j - 1;
                here != filled(i)
            })
        })
    };
    // 留下的每一层从原来的第几层开始；一层里面处处一样，看第一层就行
    let keep: [Vec<usize>; 3] = std::array::from_fn(|k| (0..n[k]).filter(|&j| j == 0 || differs(k, j)).collect());
    let lo = |k: usize, m: usize| cuts[k][keep[k][m]];
    let hi = |k: usize, m: usize| cuts[k][keep[k].get(m + 1).copied().unwrap_or(n[k])];
    let px = |v: i64| (v * 16) as f64 / 1e6;
    let mut out = Vec::new();
    for y in 0..keep[1].len() {
        for z in 0..keep[2].len() {
            let on = |x: usize| x < keep[0].len() && filled([keep[0][x], keep[1][y], keep[2][z]]);
            let mut x = 0;
            while x < keep[0].len() {
                if !on(x) {
                    x += 1;
                    continue;
                }
                let from = x;
                while on(x) {
                    x += 1;
                }
                let v = [lo(0, from), lo(1, y), lo(2, z), hi(0, x - 1), hi(1, y), hi(2, z)].map(|v| px(v).to_string());
                out.push(format!("({})", v.join(",")));
            }
        }
    }
    out.join("+")
}

/// `Block.box(x0, y0, z0, x1, y1, z1)`：单位 1/16 格。
fn px_box(b: [f32; 6]) -> Box6 {
    b.map(|v| v / 16.0)
}

// 辅助自查：同一个区域的不同拆法写出来一样，差一点点的写出来不同。对照窗户的形状靠它。
#[test]
fn region_ignores_how_boxes_are_split() {
    let r = |b: &[[f32; 6]]| region(&b.iter().map(|b| px_box(*b)).collect::<Vec<_>>());
    let whole = r(&[[0.0, 0.0, 0.0, 16.0, 16.0, 16.0]]);
    assert_eq!(whole, "(0,0,0,16,16,16)");
    assert_eq!(r(&[[0.0, 0.0, 0.0, 16.0, 7.0, 16.0], [0.0, 5.0, 0.0, 16.0, 16.0, 16.0]]), whole, "叠着的两块");
    assert_eq!(r(&[[0.0, 0.0, 0.0, 3.0, 16.0, 16.0], [3.0, 0.0, 0.0, 16.0, 16.0, 9.0], [3.0, 0.0, 9.0, 16.0, 16.0, 16.0]]), whole, "拼起来的三块");
    // 十字两种拆法
    let cross = r(&[[7.0, 0.0, 0.0, 9.0, 16.0, 16.0], [0.0, 0.0, 7.0, 16.0, 16.0, 9.0]]);
    assert_eq!(r(&[[0.0, 0.0, 7.0, 7.0, 16.0, 9.0], [9.0, 0.0, 7.0, 16.0, 16.0, 9.0], [7.0, 0.0, 0.0, 9.0, 16.0, 7.0], [7.0, 0.0, 7.0, 9.0, 16.0, 16.0]]), cross);
    assert_ne!(cross, whole);
    assert_eq!(r(&[[0.0, 0.01, 0.0, 16.0, 0.99, 16.0]]), "(0,0.01,0,16,0.99,16)");
    assert_ne!(r(&[[0.0, 0.01, 0.0, 16.0, 0.99, 16.0]]), r(&[[0.0, 0.0, 0.0, 16.0, 0.99, 16.0]]));
    assert_eq!(r(&[]), "空");
    assert_eq!(r(&[[0.0, 0.0, 0.0, 0.0, 0.1, 0.0]]), "空", "没有体积的盒子");
}

// ---------------- 操作 ----------------

/// 放方块的格子：地面（y < 64 是石头）上面，离玩家（0.5, 64, 0.5）几格远。
const P: IVec3 = IVec3::new(5, 64, 5);

/// 点 `on` 的顶面，点在格内 (dx, dz) 处，手里拿一个 `name`：把它放到 `on` 上面一格。走完整的右键。
fn put(g: &mut Game, name: &str, on: IVec3, dx: f64, dz: f64) {
    g.held = hold(name);
    g.right_click(on, UP, on.as_dvec3() + DVec3::new(dx, 1.0, dz));
    g.held = None;
}

/// 手里拿 `held`，点 `p` 朝着玩家的那一面（玩家朝 `g.player.y_rot`），点在格内 (dx, 0.5, dz) 投到那一面上的位置。
fn click(g: &mut Game, p: IVec3, held: Slot, dx: f64, dz: f64) {
    let face = opposite(from_yaw(g.player.y_rot));
    let n = step(face);
    let mut at = DVec3::new(dx, 0.5, dz);
    if n.x != 0 {
        at.x = f64::from(n.x.max(0));
    } else {
        at.z = f64::from(n.z.max(0));
    }
    g.held = held;
    g.right_click(p, face, p.as_dvec3() + at);
}

// ---------------- 窗户：两边对照 ----------------

/// 结果的一行：归到哪个方块、是什么、值。前两项合起来不能重复。
fn line(out: &mut String, block: &str, key: &str, value: &str) {
    for s in [block, key, value] {
        assert!(!s.contains(['\t', '\n', '\r']), "结果里不能有制表符和换行：{s:?}");
    }
    out.push_str(&format!("{block}\t{key}\t{value}\n"));
}

/// 窗户的对照：`script` 在两个子进程里各跑一次（移植版、走桥），父进程比较写出来的结果，有不同就失败。
fn compare(test: &str, script: fn(&Started, &str) -> String) {
    const FILE: &str = "out.txt";
    if let Some((how, dir)) = child_of(test) {
        let s = start(&dir, WINDOWS_JAR, &how);
        std::fs::write(dir.join(FILE), script(&s, &how)).expect("写结果");
        return;
    }
    let (a, b) = (TempDir::new(), TempDir::new());
    // 两个子进程同时跑
    let err = std::thread::scope(|s| {
        let ported = s.spawn(|| run_child(test, PORTED, &a.0));
        let err = run_child(test, BRIDGED, &b.0);
        if let Err(e) = ported.join() {
            std::panic::resume_unwind(e);
        }
        err
    });
    let read = |d: &TempDir| std::fs::read_to_string(d.0.join(FILE)).expect("子进程应写了结果");
    if let Some(d) = difference(&read(&a), &read(&b)) {
        // 回调出错时桥按没重写处理，原因只在日志里
        let errors: Vec<&str> = err.lines().filter(|l| l.starts_with("错误：")).take(20).collect();
        panic!("窗户原 jar 和移植版不一致：{d}\n走桥那边的错误日志（前 20 条）：{errors:#?}");
    }
}

/// 比较两边的结果；一样时是 None，否则是报错用的说明：不同的总行数、按方块归类的数量、前 40 处。
fn difference(ported: &str, bridged: &str) -> Option<String> {
    let (a, b) = (parse(ported), parse(bridged));
    assert!(!a.is_empty(), "移植版那边一行结果也没有");
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).copied().collect();
    let bad: Vec<_> = keys.into_iter().filter(|k| a.get(k) != b.get(k)).collect();
    if bad.is_empty() {
        return None;
    }
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for (block, _) in &bad {
        *count.entry(*block).or_default() += 1;
    }
    let mut out = format!("移植版 {} 行，走桥 {} 行，不同的有 {} 行\n按方块归类（{} 种）：", a.len(), b.len(), bad.len(), count.len());
    out += &count.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join("、");
    out += "\n前 40 处：";
    for k in bad.iter().take(40) {
        let show = |v: Option<&&str>| v.copied().unwrap_or("（没有这一行）").to_string();
        out += &format!("\n{} | {}\n    移植版：{}\n    走桥：  {}", k.0, k.1, show(a.get(k)), show(b.get(k)));
    }
    Some(out)
}

/// 一边的结果：（方块，是什么）→ 值。
fn parse(text: &str) -> BTreeMap<(&str, &str), &str> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        let mut f = l.splitn(3, '\t');
        let (Some(block), Some(key), Some(value)) = (f.next(), f.next(), f.next()) else { panic!("结果的这一行不对：{l:?}") };
        assert!(m.insert((block, key), value).is_none(), "结果里 {block} 的 {key} 写了两次");
    }
    m
}

// compat-bridge / 窗户原 jar 和移植版一致 / 注册的内容一致
#[test]
fn windows_registry_matches_port() {
    compare("windows_registry_matches_port", |s, how| {
        let r = reg();
        let (blocks, items, tabs) = (blocks("mcwwindows"), items("mcwwindows"), tabs("mcwwindows"));
        assert_eq!(blocks.len(), 346, "{how}：方块个数，日志：{:#?}", s.log);
        assert_eq!(items.len(), 351, "{how}：物品个数，日志：{:#?}", s.log);
        assert!(!tabs.is_empty(), "{how}：应有创造模式分页");
        let mut out = String::new();
        // 需求「Java 模组注册内容」：同一类按登记的顺序注册，移植版也照 jar 登记的顺序
        for (i, b) in blocks.iter().enumerate() {
            line(&mut out, "（方块的顺序）", &format!("{i:03}"), b.ident.as_str());
        }
        for (i, name) in items.iter().enumerate() {
            line(&mut out, "（物品的顺序）", &format!("{i:03}"), name);
        }
        for (tab, list) in &tabs {
            line(&mut out, tab, "个数", &list.len().to_string());
            for (i, name) in list.iter().enumerate() {
                line(&mut out, tab, &format!("{i:03}"), name);
            }
        }
        for b in &blocks {
            let name = b.ident.as_str();
            let mut props = Vec::new();
            let mut defaults = Vec::new();
            for p in &b.props {
                let mut v = p.values.clone();
                v.sort_unstable();
                props.push(format!("{}={}", p.name, v.join("|")));
                defaults.push(format!("{}={}", p.name, r.get(b.base, p.name).expect("自己的属性")));
            }
            props.sort_unstable();
            defaults.sort_unstable();
            let sounds = b.sounds.map(|s| s.strip_prefix("minecraft:").unwrap_or(s));
            line(&mut out, name, "属性和取值", &props.join(" "));
            line(&mut out, name, "默认状态", &defaults.join(" "));
            line(&mut out, name, "硬度", &b.hardness.to_string());
            line(&mut out, name, "抗爆", &b.resistance.to_string());
            line(&mut out, name, "声音（破坏、踩、放、敲、音量、音调）", &format!("{} {} {}", sounds.join(" "), b.volume, b.pitch));
            line(&mut out, name, "活塞推动反应", &format!("{:?}", b.push));
            line(&mut out, name, "要对的工具", &b.needs_tool.to_string());
        }
        out
    });
}

// compat-bridge / 窗户原 jar 和移植版一致 / 每个状态的形状一致
#[test]
fn windows_shapes_match_port() {
    compare("windows_shapes_match_port", |s, how| {
        let r = reg();
        let blocks = blocks("mcwwindows");
        assert_eq!(blocks.len(), 346, "{how}：方块个数，日志：{:#?}", s.log);
        // 很多状态共用同一个形状，按形状编号只算一次
        let mut seen: HashMap<u16, String> = HashMap::new();
        let mut shape = |i: u16| seen.entry(i).or_insert_with(|| region(&r.shapes[i as usize])).clone();
        let mut out = String::new();
        for b in blocks {
            for id in b.base..b.base + b.count {
                let st = r.state(id);
                let v = format!("轮廓 {} 碰撞 {} 挡光 {}", shape(st.outline), shape(st.collision), st.dampen);
                line(&mut out, b.ident.as_str(), &state_id(id), &v);
            }
        }
        out
    });
}

// compat-bridge / 窗户原 jar 和移植版一致：每个状态转 90°、180°、270°，南北翻、东西翻的结果一样（锤子、转台用）
#[test]
fn windows_turns_match_port() {
    compare("windows_turns_match_port", |s, how| {
        let blocks = blocks("mcwwindows");
        assert_eq!(blocks.len(), 346, "{how}：方块个数，日志：{:#?}", s.log);
        let mut out = String::new();
        let mut moved = 0;
        for b in blocks {
            for id in b.base..b.base + b.count {
                let to = [1, 2, 3].map(|q| sim::turn::rotate_state(id, q)).into_iter().chain([2, 0].map(|axis| sim::turn::mirror_state(id, axis)));
                let to: Vec<BlockId> = to.collect();
                moved += to.iter().filter(|&&t| t != id).count();
                line(&mut out, b.ident.as_str(), &state_id(id), &to.iter().map(|&t| state_id(t)).collect::<Vec<_>>().join(" → "));
            }
        }
        assert!(moved > 0, "{how}：没有一个状态会转");
        out
    });
}

/// 玩家的四个朝向（原版 yaw）。
const YAWS: [(f32, &str); 4] = [(180.0, "朝北"), (270.0, "朝东"), (0.0, "朝南"), (90.0, "朝西")];

/// [`P`] 附近（x、z 从 -1 到 3，y 从 -1 到 3）和空地不一样的格子，写成 `(dx,dy,dz)状态`。
/// 三个一排的都在里面，没想到会改的格子改了也看得到。
fn cells(g: &Game) -> String {
    let mut v = Vec::new();
    for y in -1..=3 {
        for z in -1..=3 {
            for x in -1..=3 {
                let b = g.world.block(P + IVec3::new(x, y, z));
                let empty = if y < 0 { STONE } else { AIR };
                if b != empty {
                    v.push(format!("({x},{y},{z}){}", state_id(b)));
                }
            }
        }
    }
    v.join(" ")
}

// compat-bridge / 窗户原 jar 和移植版一致 / 放置和右键一致
//
// 场景里的操作对全部方块都做一遍（不只哥特窗、连通窗）。锤子会在连通窗、哥特窗的方块对象上留一个标记
//（`wasInteractedWith`，之后不再按邻居重算），所以每种方块先做三个一排的，再用锤子。
#[test]
fn windows_operations_match_port() {
    compare("windows_operations_match_port", |s, how| {
        let mut g = Game::with_hooks(s.hooks.clone(), 1);
        let blocks = blocks("mcwwindows");
        assert_eq!(blocks.len(), 346, "{how}：方块个数，日志：{:#?}", s.log);
        // 每段操作前换一个新的空世界，互不影响
        let clear = |g: &mut Game, yaw: f32| {
            g.world = Default::default();
            g.lv.events.clear();
            g.player.y_rot = yaw;
        };
        let mut out = String::new();
        // 没放下去的，走桥那边会在对照里看出来；移植版那边要全放得下，不然比的是空地
        let mut missing = Vec::new();
        for b in blocks {
            let name = b.ident.as_str();
            let mut check = |g: &Game, p: IVec3, what: &str| {
                if !reg().same_block(g.world.block(p), b.base) {
                    missing.push(format!("{name} {what}"));
                }
            };

            // 三个一排：竖着、沿 x、沿 z，再拆掉中间一个
            for (d, row) in [(IVec3::Y, "竖着"), (IVec3::X, "沿 x"), (IVec3::Z, "沿 z")] {
                for (yaw, look) in YAWS {
                    clear(&mut g, yaw);
                    for i in 0..3 {
                        let at = P + d * i;
                        put(&mut g, name, at - IVec3::Y, 0.3, 0.7);
                        let what = format!("{look}{row}放三个：第 {} 个", i + 1);
                        check(&g, at, &what);
                        line(&mut out, name, &what, &cells(&g));
                    }
                    let dug = g.dig(P + d);
                    line(&mut out, name, &format!("{look}{row}放三个：拆掉中间一个"), &format!("拆掉了={dug} {}", cells(&g)));
                }
            }

            // 放下、空手右键、锤子右键、钥匙右键，一步接一步。点的位置取两处：往哪边开、铰链在哪边看它
            for (dx, dz) in [(0.3, 0.7), (0.7, 0.3)] {
                for (yaw, look) in YAWS {
                    clear(&mut g, yaw);
                    let key = |step: &str| format!("{look}点({dx},{dz})：{step}");
                    put(&mut g, name, P - IVec3::Y, dx, dz);
                    check(&g, P, &key("放下"));
                    line(&mut out, name, &key("1 放下"), &cells(&g));
                    click(&mut g, P, None, dx, dz);
                    line(&mut out, name, &key("2 空手右键"), &cells(&g));
                    click(&mut g, P, hold("mcwwindows:hammer"), dx, dz);
                    line(&mut out, name, &key("3 锤子右键"), &cells(&g));
                    click(&mut g, P, hold("mcwwindows:key"), dx, dz);
                    line(&mut out, name, &key("4 钥匙右键"), &cells(&g));
                }
            }
        }
        assert!(how != PORTED || missing.is_empty(), "移植版有放不下去的：{missing:#?}");
        out
    });
}

// ---------------- 活板门和小径 ----------------

// compat-bridge / 活板门和小径直接能用 / 活板门注册齐
#[test]
fn trapdoors_registered() {
    with_bridged("trapdoors_registered", TRAPDOORS_JAR, |s| {
        assert_eq!(blocks("mcwtrpdoors").len(), 224, "方块个数，日志：{:#?}", s.log);
        assert_eq!(items("mcwtrpdoors").len(), 237, "物品个数，日志：{:#?}", s.log);
        let tabs = tabs("mcwtrpdoors");
        assert_eq!(tabs.len(), 1, "应有一个创造模式分页：{tabs:?}");
        assert_eq!(tabs[0].1.len(), 237, "分页里的物品个数");
        assert_eq!(tabs[0].1[0], "mcwtrpdoors:print_classic", "分页里的第一个");
    });
}

// compat-bridge / 活板门和小径直接能用 / 活板门能放能开
#[test]
fn trapdoors_place_and_open() {
    with_bridged("trapdoors_place_and_open", TRAPDOORS_JAR, |s| {
        let r = reg();
        for (name, open) in [("mcwtrpdoors:oak_barn_trapdoor", "true"), ("mcwtrpdoors:metal_trapdoor", "false")] {
            let mut g = Game::with_hooks(s.hooks.clone(), 1);
            put(&mut g, name, P - IVec3::Y, 0.5, 0.5);
            let b = g.world.block(P);
            assert!(r.same_block(b, state(name)), "应放下 {name}，是 {}", r.full_id(b));
            assert_eq!(r.get(b, "open"), Some("false"), "{name} 放下时是关着的");
            click(&mut g, P, None, 0.5, 0.5);
            let b = g.world.block(P);
            assert!(r.same_block(b, state(name)), "右键后应还是 {name}，是 {}", r.full_id(b));
            assert_eq!(r.get(b, "open"), Some(open), "空手右键 {name} 以后");
        }
    });
}

// compat-bridge / 活板门和小径直接能用 / 小径注册齐
#[test]
fn paths_registered() {
    with_bridged("paths_registered", PATHS_JAR, |s| {
        assert_eq!(blocks("mcwpaths").len(), 317, "方块个数，日志：{:#?}", s.log);
        assert_eq!(items("mcwpaths").len(), 317, "物品个数，日志：{:#?}", s.log);
        let tabs = tabs("mcwpaths");
        assert_eq!(tabs.len(), 1, "应有一个创造模式分页：{tabs:?}");
        assert_eq!(tabs[0].1.len(), 317, "分页里的物品个数");
    });
}

/// `PathBlock` 类的方块。来源：`javap -c -p` 看小径 1.1.1 的 jar 里 `com/mcwpaths/kikoz/init/BlockInit.class`，
/// 各个 `lambda$static$N` 里 `new` 的类和后面的名字。前四个是 `PathBlock`（一共 130 个，取四种样式），
/// 后两个是它的子类 `FacingPathBlock`（一共 26 个，没重写 `getShape`）。
const PATH_BLOCKS: [&str; 6] = [
    "mcwpaths:andesite_diamond_paving",
    "mcwpaths:stone_flagstone_path",
    "mcwpaths:brick_running_bond_path",
    "mcwpaths:dark_prismarine_crystal_floor_path",
    "mcwpaths:oak_planks_path",
    "mcwpaths:cobblestone_dumble_paving",
];

// compat-bridge / 活板门和小径直接能用 / 小径的形状和刻痕
#[test]
fn paths_shapes_and_carving() {
    with_bridged("paths_shapes_and_carving", PATHS_JAR, |s| {
        let r = reg();
        let thin = region(&[px_box([0.0, 0.01, 0.0, 16.0, 0.99, 16.0])]);
        for name in PATH_BLOCKS {
            let b = r.block(state(name));
            for id in b.base..b.base + b.count {
                assert_eq!(region(r.outline(id)), thin, "{} 的轮廓", r.full_id(id));
            }
        }

        let full = region(&[px_box([0.0, 0.0, 0.0, 16.0, 16.0, 16.0])]);
        let carved = region(&[px_box([0.0, 0.0, 0.0, 16.0, 15.0, 16.0])]);
        // 个数的来源同 PATH_BLOCKS：BlockInit 里 new 了 52 个 EngravedBlock、5 个 FlattenedBlock；属性名在这两个类的静态初始化里
        for (prop, tool, count) in [("engraved", "iron_pickaxe", 52), ("flattened", "iron_shovel", 5)] {
            let list: Vec<_> = blocks("mcwpaths").into_iter().filter(|b| b.has(prop)).collect();
            assert_eq!(list.len(), count, "有属性 {prop} 的方块个数，日志：{:#?}", s.log);
            for b in list {
                let name = b.ident.as_str();
                let mut g = Game::with_hooks(s.hooks.clone(), 1);
                assert_eq!(g.player.mode, sim::player::GameMode::Survival, "要在生存模式");
                put(&mut g, name, P - IVec3::Y, 0.5, 0.5);
                let before = g.world.block(P);
                assert!(r.same_block(before, b.base), "应放下 {name}，是 {}", r.full_id(before));
                assert_eq!(r.get(before, prop), Some("false"), "{name} 放下时");
                assert_eq!(region(r.outline(before)), full, "{name} 放下时的轮廓");

                let new = hold(tool);
                assert_eq!(new.clone().unwrap().damage, 0, "工具是新的");
                click(&mut g, P, new, 0.5, 0.5);
                let after = g.world.block(P);
                assert!(r.same_block(after, b.base), "右键后应还是 {name}，是 {}", r.full_id(after));
                assert_eq!(r.get(after, prop), Some("true"), "拿 {tool} 右键 {name} 以后");
                assert_eq!(region(r.outline(after)), carved, "拿 {tool} 右键 {name} 以后的轮廓");
                let held = g.held.expect("工具还在手里");
                assert_eq!((held.name(), held.damage), (tool, 1), "右键 {name} 后工具的耐久应少 1");
            }
        }
    });
}

// ---------------- 其余 Macaw jar ----------------

/// 装上 `jar`，核对命名空间 `ns` 的方块、物品个数，再把每种方块放下、旁边再放一个、空手右键、拆掉：
/// 每种都要放得下，全程不能有桥的错误（回调抛异常、缺类都会写日志）。
/// 个数的来源：`javap -c -p` 数 jar 里 `BlockInit`、`ItemInit` 的静态初始化里调了几次 `DeferredRegister.register`。
fn macaw(test: &str, jar: &str, ns: &str, n_blocks: usize, n_items: usize) {
    with_bridged(test, jar, |s| {
        assert_eq!(blocks(ns).len(), n_blocks, "{ns} 的方块个数，日志：{:#?}", s.log);
        assert_eq!(items(ns).len(), n_items, "{ns} 的物品个数，日志：{:#?}", s.log);
        assert_eq!(tabs(ns).len(), 1, "应有一个创造模式分页");
        let log = Capture::start();
        let mut missing = Vec::new();
        let mut g = Game::with_hooks(s.hooks.clone(), 1);
        for b in blocks(ns) {
            let name = b.ident.as_str();
            let here = |g: &Game| reg().same_block(g.world.block(P), b.base);
            g.world = Default::default();
            put(&mut g, name, P - IVec3::Y, 0.5, 0.5);
            if !here(&g) {
                // 要挂在墙上的：点一块石头朝着玩家的那一面
                g.world = Default::default();
                let face = opposite(from_yaw(g.player.y_rot));
                let wall = P - step(face);
                g.world.set(wall, STONE);
                click(&mut g, wall, hold(name), 0.5, 0.5);
            }
            if !here(&g) {
                // 要吊在天花板上的：点上面那块石头的底面
                g.world = Default::default();
                g.world.set(P + IVec3::Y, STONE);
                g.held = hold(name);
                g.right_click(P + IVec3::Y, opposite(UP), P.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
                g.held = None;
            }
            if !here(&g) {
                missing.push(name);
                continue;
            }
            put(&mut g, name, P + IVec3::X - IVec3::Y, 0.5, 0.5);
            click(&mut g, P, None, 0.5, 0.5);
            g.dig(P);
        }
        assert!(missing.is_empty(), "放不下去的有 {} 种：{missing:?}", missing.len());
        // 不归桥管的两类：引擎还不认的配方和战利品表写法（变更 mod-recipes-loot）、design.md 写明不做事的方法
        let known = |l: &str| l.starts_with("配方 ") || l.starts_with("战利品表 ") || l.ends_with("还没有对应的功能，调用被忽略");
        let lines: Vec<String> = log.lines().into_iter().filter(|l| !known(l)).collect();
        assert!(lines.is_empty(), "放置和右键时写了 {} 条警告或错误：{:#?}", lines.len(), &lines[..lines.len().min(30)]);
    });
}

// compat-bridge 任务 8.2：其余 Macaw jar 装得上，每种方块放得下、点得了
#[test]
fn stairs_jar_works() {
    macaw("stairs_jar_works", "mcw-stairs-1.0.2-mc26.3neoforge.jar", "mcwstairs", 240, 240);
}

#[test]
fn roofs_jar_works() {
    macaw("roofs_jar_works", "mcw-roofs-2.3.3-mc26.3neoforge.jar", "mcwroofs", 633, 635);
}

#[test]
fn fences_jar_works() {
    macaw("fences_jar_works", "mcw-fences-1.2.1-mc26.3neoforge.jar", "mcwfences", 198, 198);
}

#[test]
fn lights_jar_works() {
    macaw("lights_jar_works", "mcw-lights-1.1.5-mc26.3neoforge.jar", "mcwlights", 145, 145);
}

#[test]
fn doors_jar_works() {
    macaw("doors_jar_works", "mcw-doors-1.1.5-mc26.3neoforge.jar", "mcwdoors", 300, 313);
}

#[test]
fn bridges_jar_works() {
    macaw("bridges_jar_works", "mcw-bridges-3.1.2-mc26.3neoforge.jar", "mcwbridges", 157, 158);
}

// ---------------- 链接检查 ----------------

/// 参考资料 `reference/<name>`。worktree 里没有时用主工作区的：worktree 的 `.git` 是文件，写着
/// `gitdir: <主工作区>/.git/worktrees/<名字>`。
fn reference(name: &str) -> PathBuf {
    let here = root().join("reference").join(name);
    if here.is_dir() {
        return here;
    }
    let git = std::fs::read_to_string(root().join(".git")).unwrap_or_default();
    let main = git.trim().strip_prefix("gitdir:").and_then(|d| Path::new(d.trim()).ancestors().nth(3)).map(|m| m.join("reference").join(name));
    main.filter(|d| d.is_dir()).unwrap_or_else(|| panic!("缺参考资料 reference/{name}（找过 {} 和主工作区）", here.display()))
}

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`，只认 26.3。
fn vanilla_jar() -> PathBuf {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到原版 26.3 的客户端 jar，找过 {list:?}"))
}

// compat-bridge / 链接检查 / 试点 jar 不缺；compat-bridge-furniture / 家具 jar 装得上 / 链接检查；
// compat-bridge-waddles / Waddles 的原 jar 能装上 / 链接检查
#[test]
fn pilot_jars_link() {
    let places = jvmbridge::java_home::places(&root().join("run"));
    let java = jvmbridge::java_home::find(&places, "bin/java.exe").unwrap_or_else(|e| panic!("要 Java 25 才能跑链接检查，找过：{e}")).join("bin/java.exe");
    // 复制到临时目录再跑：原来的目录名有中文，系统编码不是中文时 java 的命令行认不得
    let dir = TempDir::new();
    let tool = dir.0.join("LinkCheck.java");
    std::fs::copy(root().join("tools/链接检查/LinkCheck.java"), &tool).expect("复制链接检查工具");
    let out = Command::new(java)
        .args(["-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8"])
        .arg(&tool)
        // build.rs 编好、嵌进程序的那一份
        .arg("--bridge")
        .arg(Path::new(env!("OUT_DIR")).join("bridge.zip"))
        .arg("--vanilla")
        .arg(vanilla_jar())
        .arg("--neoforge")
        .arg(reference("NeoForge-26.3"))
        .args([WINDOWS_JAR, TRAPDOORS_JAR, PATHS_JAR, FURNITURE_JAR, WADDLES_JAR].map(mod_jar))
        .stdin(Stdio::null())
        .output()
        .expect("跑不起 java");
    let (o, e) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "五个试点 jar 应一个不缺（1 是有缺的，2 是没查成）\n{o}\n{e}");
}
