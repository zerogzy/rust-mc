//! 场景测试：Spooky Foods 原 jar 走兼容桥和移植版一致（openspec 变更 compat-bridge-2，specs/compat-bridge-items/spec.md
//! 最后一个需求，design.md D10、D11）。「试玩」场景不在这里。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。jar 从仓库的 `run/mods/` 复制到临时目录再装；找不到 jar、Java 25、
//! 原版 jar、NeoForge 参考源码时直接失败，不跳过。
//!
//! JVM 和全局注册表一个进程只能装一次，所以同一段脚本在两个子进程里各跑一次（[`both`]），一个装移植版、一个走桥，
//! 各自把结果写成文本，父进程比。吃完走引擎真正的入口（[`eat`]，先后照 client 的 `interact.rs`）。

use crate::common::{TempDir, options, subdir};
use glam::DVec3;
use modjar::Jars;
use modtest::Game;
use sim::hooks::{Cmd, Env, Hooks};
use sim::item::{Slot, Stack};
use sim::level::Level;
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::BlockId;
use world::blocks::{Item, reg};
use world::log::Capture;

const JAR: &str = "ls_spooky_foods-1.0.3-neoforge-26.3.jar";
/// 模组 id，也是命名空间。
const NS: &str = "ls_spooky_foods";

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

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：要跑的测试名、装法、父进程建好的临时目录。
const CHILD: &str = "RMC_TEST_BRIDGE_FOODS_CHILD";
const CHILD_HOW: &str = "RMC_TEST_BRIDGE_FOODS_HOW";
const CHILD_DIR: &str = "RMC_TEST_BRIDGE_FOODS_DIR";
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
        .args(["--exact", &format!("jar_compat_bridge_foods::{test}"), "--nocapture"])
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

/// 两边写出来的结果。
struct Results {
    ported: String,
    bridged: String,
    /// 走桥那边的错误日志（`错误：` 开头的行）。
    errors: Vec<String>,
}

/// `script` 在两个子进程里各跑一次（移植版、走桥，同时跑），父进程拿到两边的结果；子进程里跑完返回 None。
fn both(test: &str, script: fn(&Started, &str) -> String) -> Option<Results> {
    const FILE: &str = "out.txt";
    if let Some((how, dir)) = child_of(test) {
        let s = start(&dir, &how);
        std::fs::write(dir.join(FILE), script(&s, &how)).expect("写结果");
        return None;
    }
    let (a, b) = (TempDir::new(), TempDir::new());
    let err = std::thread::scope(|s| {
        let ported = s.spawn(|| run_child(test, PORTED, &a.0));
        let err = run_child(test, BRIDGED, &b.0);
        if let Err(e) = ported.join() {
            std::panic::resume_unwind(e);
        }
        err
    });
    let read = |d: &TempDir| std::fs::read_to_string(d.0.join(FILE)).expect("子进程应写了结果");
    let errors = err.lines().filter(|l| l.starts_with("错误：")).map(str::to_string).collect();
    Some(Results { ported: read(&a), bridged: read(&b), errors })
}

// ---------------- 启动 ----------------

struct Started {
    hooks: Arc<Hooks>,
    /// 启动和加载配置时写的警告和错误。
    log: Vec<String>,
}

/// 完整的启动，只有 [`JAR`] 一个模组：扫 `<dir>/mods` → 桥 → 检查 → 装 jar 表 → 建注册表并冻结 → 加载配置
/// （随后触发启动阶段的事件）。装法是 [`PORTED`] 时装 Rust 移植版、jar 只读资源；是 [`BRIDGED`] 时一个 Rust 模组也不装，jar 走桥。
fn start(dir: &Path, how: &str) -> Started {
    let log = Capture::start();
    let mods = subdir(dir, "mods");
    std::fs::copy(mod_jar(JAR), mods.join(JAR)).unwrap_or_else(|e| panic!("复制不了 {JAR}：{e}"));

    let ported: &[&str] = match how {
        PORTED => &[NS],
        BRIDGED => &[],
        _ => panic!("不认识的装法 {how}"),
    };
    let mut jars = Jars::scan(&mods).expect("扫模组目录");
    let bridged = jvmbridge::load(&mut jars, ported, &options());
    // 装错了边，对照就成了自己比自己
    assert_eq!(bridged.len(), usize::from(how == BRIDGED), "{how}：桥装上的模组个数，日志：{:#?}", log.lines());
    assert_eq!(jvmbridge::started(), how == BRIDGED, "{how}：JVM 启动了没有");
    let ids: Vec<&str> = ported.iter().copied().chain(bridged.iter().map(|m| m.id)).collect();
    jars.check(&ids, &[]);
    modjar::install(jars).expect("装模组 jar 表");
    let hooks = modlist::start_with(Some(ported), &bridged, &Env { rules_dir: subdir(dir, "rules") }).unwrap_or_else(|e| panic!("启动失败：{e}"));
    hooks.load_configs(&subdir(dir, "config")).unwrap_or_else(|e| panic!("加载配置失败：{e}"));
    Started { hooks: Arc::new(hooks), log: log.lines() }
}

/// 模组注册的 14 种食物，按注册顺序。
fn foods(s: &Started, how: &str) -> Vec<&'static Item> {
    let list: Vec<&Item> = reg().items.iter().filter(|i| i.ident.namespace() == NS).collect();
    assert_eq!(list.len(), 14, "{how}：物品个数，日志：{:#?}", s.log);
    list
}

/// 编号对应的物品的完整 id。
fn item_id(id: BlockId) -> &'static str {
    reg().item_of(id).unwrap_or_else(|| panic!("编号 {id} 不是物品")).ident.as_str()
}

// ---------------- 结果 ----------------

/// 结果的一行：归到哪一项、是什么、值。前两项合起来不能重复。
fn line(out: &mut String, item: &str, key: &str, value: &str) {
    for s in [item, key, value] {
        assert!(!s.contains(['\t', '\n', '\r']), "结果里不能有制表符和换行：{s:?}");
    }
    out.push_str(&format!("{item}\t{key}\t{value}\n"));
}

/// 一边的结果：（哪一项，是什么）→ 值。
fn parse(text: &str) -> BTreeMap<(&str, &str), &str> {
    let mut m = BTreeMap::new();
    for l in text.lines() {
        let mut f = l.splitn(3, '\t');
        let (Some(item), Some(key), Some(value)) = (f.next(), f.next(), f.next()) else { panic!("结果的这一行不对：{l:?}") };
        assert!(m.insert((item, key), value).is_none(), "结果里 {item} 的 {key} 写了两次");
    }
    m
}

/// 逐行比两边的结果；一样时是 None，否则是报错用的说明：不同的总行数、前 40 处。
fn difference(ported: &str, bridged: &str) -> Option<String> {
    let (a, b) = (parse(ported), parse(bridged));
    assert!(!a.is_empty(), "移植版那边一行结果也没有");
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).copied().collect();
    let bad: Vec<_> = keys.into_iter().filter(|k| a.get(k) != b.get(k)).collect();
    if bad.is_empty() {
        return None;
    }
    let mut out = format!("移植版 {} 行，走桥 {} 行，不同的有 {} 行，前 40 处：", a.len(), b.len(), bad.len());
    for k in bad.iter().take(40) {
        let show = |v: Option<&&str>| v.copied().unwrap_or("（没有这一行）").to_string();
        out += &format!("\n{} | {}\n    移植版：{}\n    走桥：  {}", k.0, k.1, show(a.get(k)), show(b.get(k)));
    }
    Some(out)
}

// ---------------- 注册 ----------------

// compat-bridge-items / Spooky Foods 原 jar 和移植版一致 / 注册的内容一致
#[test]
fn foods_registry_matches_port() {
    let Some(r) = both("foods_registry_matches_port", |s, how| {
        let r = reg();
        let mut out = String::new();
        for (i, item) in foods(s, how).into_iter().enumerate() {
            let name = item.ident.as_str();
            let f = item.food.unwrap_or_else(|| panic!("{how}：{name} 没有食物数值"));
            line(&mut out, "（物品的顺序）", &format!("{i:02}"), name);
            line(&mut out, name, "最多叠几个", &item.max_stack.to_string());
            line(&mut out, name, "营养", &f.food.nutrition.to_string());
            // 吃完实际加的，算法照 Player::feed。直接吃看不出来：饱和不能超过饥饿值，加得多的会被截掉
            line(&mut out, name, "加的饱和", &(f.food.nutrition as f32 * f.food.saturation_modifier * 2.0).to_string());
            line(&mut out, name, "随时能吃", &f.food.can_always_eat.to_string());
            line(&mut out, name, "吃多少刻", &f.ticks.to_string());
            line(&mut out, name, "是喝的", &f.drink.to_string());
            line(&mut out, name, "换成什么", f.converts_to.map_or("（不换）", item_id));
        }
        let tabs: Vec<_> = r.mod_tabs.iter().filter(|t| t.id.namespace() == NS).collect();
        assert_eq!(tabs.len(), 1, "{how}：应有一个创造模式分页，日志：{:#?}", s.log);
        for t in tabs {
            let id = t.id.as_str();
            line(&mut out, id, "标题", &t.title);
            line(&mut out, id, "图标", item_id(t.icon));
            for (i, &k) in r.tabs[t.index].iter().enumerate() {
                line(&mut out, id, &format!("{i:02}"), r.items[k as usize].ident.as_str());
            }
        }
        out
    }) else {
        return;
    };
    if let Some(d) = difference(&r.ported, &r.bridged) {
        panic!("Spooky Foods 原 jar 和移植版注册的内容不一致：{d}\n走桥那边的错误日志：{:#?}", r.errors);
    }
    // 子进程只做了启动、加载配置和读注册表
    assert!(r.errors.is_empty(), "走桥那边的日志里有错误：{:#?}", r.errors);
}

// ---------------- 吃完 ----------------

/// 玩家脚下的位置：x、z 都不是整数，z 是负数，位置写死、取整取错方向都看得出来。
const FEET: DVec3 = DVec3::new(10.3, 64.0, -7.6);

/// 每次吃之前换上的新玩家：生存模式，饥饿值 4（加上最多的 14 也不会被 20 截掉）、饱和 0.5，冻结 30 刻（清掉、设成别的都看得出来）。
fn eater() -> Player {
    let mut p = Player::new(FEET, GameMode::Survival);
    p.vitals.food = 4;
    p.vitals.saturation = 0.5;
    p.vitals.frozen = 30;
    p
}

/// 吃完一个，先后照 client 的 `interact.rs`：`finish`（结算、调物品行为）→ 换成容器 → 吃完再调一次的行为。
/// 返回（手里剩的，另外给玩家的，交出的命令），命令还没执行。
fn eat(p: &mut Player, lv: &mut Level, held: Stack) -> (Slot, Slot, Vec<Cmd>) {
    let food = sim::vitals::food(held.name()).unwrap_or_else(|| panic!("{} 不是食物", held.name()));
    let (out, mut cmds) = sim::item_use::finish(p, lv, held.clone(), &mut |p, _, s| p.consume(s.name(), &food));
    let left = food.left.and_then(|n| Stack::named(n, 1));
    let (hand, extra) = sim::item_use::remainder(held.count, out, left, p.mode == GameMode::Creative);
    cmds.extend(sim::item_behavior::finish_using_item(p, held.id, lv));
    (hand, extra, cmds)
}

/// 一格物品写成文字。
fn slot(s: Slot) -> String {
    s.map_or("空".into(), |s| format!("{}×{}（损坏 {}）", item_id(s.id), s.count, s.damage))
}

/// 吃完一次的结果，整理成一行。
///
/// 命令的先后不同不算不一致，除非会影响结果：
/// - 改玩家的（效果、着火、冻结）按交出的先后执行到 `p` 上（照 client 的 `hooks::apply`），比最后的样子。
///   点燃清冻结、同一种效果加两次这类先后有关系的，执行完自然不同；互不相干的先后看不出来；
/// - 爆炸写上轮到它时玩家的抗性提升：苦力怕蛋糕先给抗性再炸，反过来玩家会受伤；
/// - 其余的（粒子、生成生物……）互不影响，按文字排序。
///
/// 延后的命令不写进来：移植版交 `Cmd::After`，原 jar 在自己的队列里等每刻事件，这时两边本来就不一样。
/// 只有岩浆曲奇有，由 [`magma_cookie_fire_resistance_delayed`] 比。
fn outcome(name: &str, p: &mut Player, hand: Slot, extra: Slot, cmds: Vec<Cmd>) -> String {
    let mut rest = Vec::new();
    for c in cmds {
        match c {
            Cmd::Potion(e, ticks, amp) => p.affect(e, ticks, amp),
            Cmd::AddEffect(e) => p.add_effect(e),
            Cmd::RemoveEffect(e) => p.remove_effect(e),
            Cmd::Fire(secs) if secs > 0 => p.vitals.fire = p.vitals.fire.max(secs.saturating_mul(20)),
            Cmd::Freeze(ticks) => p.vitals.frozen = ticks.max(0),
            Cmd::Explode { pos, power, interaction } => {
                let guard = p.vitals.amp(Effect::Resistance);
                rest.push(format!("爆炸 威力 {power} {interaction:?} 在 {pos:?} 当时的抗性提升 {guard:?}"));
            }
            Cmd::After { .. } => assert_eq!(name, "ls_spooky_foods:magma_cookie", "只有岩浆曲奇有延后的命令：{c:?}"),
            c => rest.push(format!("{c:?}")),
        }
    }
    rest.sort_unstable();
    let v = &p.vitals;
    let mut effects: Vec<String> = v.effects.iter().map(|(e, ticks, amp)| format!("{e:?} {ticks} 刻等级 {amp}")).collect();
    // 关了粒子或图标的
    effects.extend(v.flags.iter().map(|(e, f)| format!("{e:?} {f:?}")));
    effects.sort_unstable();
    format!(
        "饥饿值 {} 饱和 {} 血 {} 手里 {} 另给 {} 着火 {} 冻结 {} 效果 [{}] 其余 [{}]",
        v.food,
        v.saturation,
        v.health,
        slot(hand),
        slot(extra),
        v.fire,
        v.frozen,
        effects.join("、"),
        rest.join("、")
    )
}

/// 每种食物吃多少次。两边都是随机的，频率之差的标准差最大（p = 0.5）是 sqrt(0.5 / n) = 0.005，
/// 0.03 是 6 个标准差；最少见的结果（0.04）平均出现 800 次，不会有一边碰巧一次也没有。
const TIMES: u32 = 20_000;
/// 同一种结果两边的频率最多差多少（规格）。
const MAX_GAP: f64 = 0.03;

/// 一边吃完的结果：食物 → 结果 → 频率。
fn frequencies(text: &str) -> BTreeMap<&str, BTreeMap<&str, f64>> {
    let mut m: BTreeMap<&str, BTreeMap<&str, f64>> = BTreeMap::new();
    let mut total: BTreeMap<&str, u32> = BTreeMap::new();
    for ((name, what), n) in parse(text) {
        let n: u32 = n.parse().expect("次数");
        *total.entry(name).or_default() += n;
        m.entry(name).or_default().insert(what, f64::from(n) / f64::from(TIMES));
    }
    assert_eq!(m.len(), 14, "应有 14 种食物：{:?}", m.keys());
    assert!(total.values().all(|&n| n == TIMES), "每种食物应各吃 {TIMES} 次：{total:?}");
    m
}

// compat-bridge-items / Spooky Foods 原 jar 和移植版一致 / 吃完的效果一致
#[test]
fn foods_eaten_match_port() {
    let Some(r) = both("foods_eaten_match_port", |s, how| {
        let mut out = String::new();
        let mut g = Game::with_hooks(s.hooks.clone(), 1);
        for item in foods(s, how) {
            let name = item.ident.as_str();
            // 能叠的拿 3 个，看得出少了几个
            let held = Stack::new(item.id, item.max_stack.min(3));
            let mut count: HashMap<String, u32> = HashMap::new();
            for _ in 0..TIMES {
                let mut p = eater();
                let (hand, extra, cmds) = eat(&mut p, &mut g.lv, held.clone());
                *count.entry(outcome(name, &mut p, hand, extra, cmds)).or_default() += 1;
            }
            for (what, n) in &count {
                line(&mut out, name, what, &n.to_string());
            }
        }
        out
    }) else {
        return;
    };
    let (a, b) = (frequencies(&r.ported), frequencies(&r.bridged));
    // 对照用得上的前提：移植版那边各个随机分支都走到了。6 种没有随机的各 1 种结果，末影蛋两个独立的概率是 4 种，其余 7 种各 2 种
    assert_eq!(a.values().map(BTreeMap::len).sum::<usize>(), 24, "移植版出现过的结果的种数：{a:#?}");

    let mut bad = Vec::new();
    let names: BTreeSet<&str> = a.keys().chain(b.keys()).copied().collect();
    let none = BTreeMap::new();
    for name in names {
        let (a, b) = (a.get(name).unwrap_or(&none), b.get(name).unwrap_or(&none));
        let all: BTreeSet<&str> = a.keys().chain(b.keys()).copied().collect();
        for what in all {
            let why = match (a.get(what), b.get(what)) {
                (Some(x), Some(y)) if (x - y).abs() <= MAX_GAP => continue,
                (Some(x), Some(y)) => format!("频率差得太多：移植版 {x}，走桥 {y}"),
                (Some(x), None) => format!("只有移植版有，频率 {x}"),
                (None, Some(y)) => format!("只有走桥有，频率 {y}"),
                (None, None) => unreachable!("结果是从两边收来的"),
            };
            bad.push(format!("{name}：{why}\n    {what}"));
        }
    }
    assert!(
        bad.is_empty(),
        "Spooky Foods 原 jar 和移植版吃完的结果有 {} 处不一致，前 40 处：\n{}\n走桥那边的错误日志：{:#?}",
        bad.len(),
        bad[..bad.len().min(40)].join("\n"),
        r.errors
    );
}

// ---------------- 岩浆曲奇 ----------------

// compat-bridge-items / Spooky Foods 原 jar 和移植版一致 / 岩浆曲奇延后加效果
#[test]
fn magma_cookie_fire_resistance_delayed() {
    let Some(r) = both("magma_cookie_fire_resistance_delayed", |s, _| {
        /// `cmds` 里加抗火的，记成（第几刻，时长，等级）。
        fn note(seen: &mut Vec<(u32, i32, u8)>, tick: u32, cmds: &[Cmd]) {
            for c in cmds {
                match c {
                    Cmd::Potion(Effect::FireResistance, ticks, amp) => seen.push((tick, *ticks, *amp)),
                    Cmd::AddEffect(e) if e.effect == Effect::FireResistance => seen.push((tick, e.duration, e.amplifier)),
                    _ => {}
                }
            }
        }
        let mut g = Game::with_hooks(s.hooks.clone(), 1);
        g.player = eater();
        let cookie = Stack::named("ls_spooky_foods:magma_cookie", 1).expect("注册表里没有岩浆曲奇");
        let (.., cmds) = eat(&mut g.player, &mut g.lv, cookie);
        let mut seen = Vec::new();
        // 第 0 刻是吃完当场
        note(&mut seen, 0, &cmds);
        g.apply(cmds);
        for tick in 1..=100 {
            // 先后照 Game::live：世界走一刻（里面触发玩家每刻事件）→ 事件交出的命令 → 延后到时间的命令。
            // 不调 Player::live，效果的时长不往下走
            g.tick(1);
            let cmds = g.take_cmds();
            note(&mut seen, tick, &cmds);
            g.apply(cmds);
            let cmds = g.lv.release_later();
            note(&mut seen, tick, &cmds);
            g.apply(cmds);
        }
        let on: Vec<_> = g.player.vitals.effects.iter().filter(|e| e.0 == Effect::FireResistance).collect();
        let mut out = String::new();
        line(&mut out, "岩浆曲奇", "加抗火的命令", &seen.iter().map(|(at, ticks, amp)| format!("{at} {ticks} {amp}")).collect::<Vec<_>>().join(","));
        line(&mut out, "岩浆曲奇", "身上的抗火", &format!("{on:?}"));
        out
    }) else {
        return;
    };
    let at = |how: &str, text: &str| -> i32 {
        let m = parse(text);
        let seen = m[&("岩浆曲奇", "加抗火的命令")];
        // 加了几次的用逗号隔开，解析不成一个数
        let Some(tick) = seen.strip_suffix(" 540 1").and_then(|t| t.parse::<i32>().ok()) else {
            panic!("{how}：100 刻里应恰好加一次抗火 540 刻等级 1，实际（第几刻 时长 等级）：{seen:?}\n走桥那边的错误日志：{:#?}", r.errors)
        };
        assert!((79..=81).contains(&tick), "{how}：应在第 80 刻前后加上抗火，实际是第 {tick} 刻");
        assert_eq!(m[&("岩浆曲奇", "身上的抗火")], "[(FireResistance, 540, 1)]", "{how}：走完 100 刻后身上的抗火");
        tick
    };
    let (a, b) = (at("移植版", &r.ported), at("走桥", &r.bridged));
    assert!((a - b).abs() <= 1, "两边加上抗火的时刻相差应不超过 1 刻：移植版第 {a} 刻，走桥第 {b} 刻");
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

// compat-bridge-items / Spooky Foods 原 jar 和移植版一致 / 不缺类和成员
#[test]
fn spooky_foods_jar_links() {
    let places = jvmbridge::java_home::places(&root().join("run"));
    let java = jvmbridge::java_home::find(&places, "bin/java.exe").unwrap_or_else(|e| panic!("要 Java 25 才能跑链接检查，找过：{e}")).join("bin/java.exe");
    // 复制到临时目录再跑：原来的目录名有中文，系统编码不是中文时 java 的命令行认不得
    let dir = TempDir::new();
    let tool = dir.0.join("LinkCheck.java");
    std::fs::copy(root().join("tools/链接检查/LinkCheck.java"), &tool).expect("复制链接检查工具");
    let jar = dir.0.join(JAR);
    std::fs::copy(mod_jar(JAR), &jar).unwrap_or_else(|e| panic!("复制不了 {JAR}：{e}"));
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
        .arg(&jar)
        .stdin(Stdio::null())
        .output()
        .expect("跑不起 java");
    let (o, e) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "{JAR} 应一个不缺（1 是有缺的，2 是没查成）\n{o}\n{e}");
}
