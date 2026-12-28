//! 场景测试：Waddles（企鹅）的原 jar 走兼容桥（openspec 变更 compat-bridge-4，specs/compat-bridge-waddles/spec.md，design.md D9）。
//! 这里是需求「Waddles 的原 jar 能装上」的「装上」和需求「和移植版一致」的全部场景；「链接检查」和「试玩」不在这个文件。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。jar 从仓库的 `run/mods/` 复制到临时目录再装；找不到 jar、Java 25 时直接失败，
//! 不跳过。
//!
//! JVM 和全局注册表一个进程只能装一次，所以测试本体都在子进程里跑（做法照 `jar_compat_bridge_furniture.rs`）：
//! - 和移植版对照的：同一段脚本在两个子进程里各跑一次（[`both`]），一个装移植版 `mods/waddles`（jar 只读资源）、一个走桥，
//!   各自把结果一行一行写成文本，父进程逐行比（[`assert_same`]）；规格里写了具体数字的，父进程对两边各再断言一次数字；
//! - 「装上」只走桥（[`alone`]）。
//!
//! 约定：
//! - 走桥的生物在引擎里就是普通的实体类型，所以脚本只用引擎的接口（`sim`、`modapi`、`world`）导出，两边跑的是同一段，
//!   不碰 `waddles` 和桥自己的类型；
//! - 小数用 `{:?}` 写（能原样读回来的最短写法），不按固定位数写，差一个末位也比得出来；只有「动画和贴图」的姿势照规格
//!   按 [`POSE_EPS`] 比，别的都要一字不差；
//! - 没有先后含义的集合（食物、引诱的物品、登记的属性）排过序再写；有先后含义的（Goal、零件、面、物品页里的位置）照原样；
//! - 两边不一致就是失败，这里不跳过任何一项。
//! - 测试世界是 `modtest::Flat`（y < 64 是石头，其余空气，光照默认天空光 15），玩家站在 (0.5,64,0.5)。

use crate::common::{TURN, TempDir, options, subdir};
use glam::{DVec3, IVec3};
use modapi::Identifier;
use modapi::client::entity::{EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::{ModelLayerLocation, ModelPart, PartPose};
use modjar::Jars;
use modtest::Game;
use sim::hooks::{Env, Hooks};
use sim::level::View;
use sim::mob::types::{self, Attribute, Band, EntityType, Goal, SpawnCtx};
use sim::mob::{Kind, Mob};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::BlockId;
use world::blocks::reg;
use world::log::Capture;

const JAR: &str = "Waddles-neoforge-26.3-0.15.0.jar";
/// 模组 id，也是命名空间。
const NS: &str = "waddles";
/// 企鹅的类型全名。
const PENGUIN: &str = "waddles:adelie_penguin";
/// 企鹅刷怪蛋的物品全名。
const EGG: &str = "waddles:adelie_penguin_spawn_egg";
/// 企鹅能落脚的方块标签（jar 的 `data/waddles/tags/block/penguin_spawnable_blocks.json`）。
const SPAWNABLE: &str = "waddles:penguin_spawnable_blocks";
/// jar 里的群系修改器文件。
const MODIFIER: &str = "data/waddles/neoforge/biome_modifier/add_penguin_spawn.json";
/// 两个模型层：(模型, 层)。
const LAYERS: [(&str, &str); 2] = [("waddles:penguin", "penguin"), ("waddles:penguin_baby", "penguin_baby")];

/// 规格里写的数字（尺寸、属性、速度倍数）的容差。
const EPS: f64 = 1e-6;
/// 「动画和贴图」里每个零件姿势的每个数最多差多少（规格：差不超过 1e-6）。
const POSE_EPS: f64 = 1e-6;

/// `run/mods/` 里的模组 jar，只读。
fn mod_jar(file: &str) -> PathBuf {
    let p = options().java_dir.join("mods").join(file);
    assert!(p.is_file(), "缺模组 jar：把 {file} 放到仓库的 run/mods 目录里（找的是 {}）", p.display());
    p
}

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：要跑的测试名、装法、父进程建好的临时目录。
const CHILD: &str = "RMC_TEST_BRIDGE_WADDLES_CHILD";
const CHILD_HOW: &str = "RMC_TEST_BRIDGE_WADDLES_HOW";
const CHILD_DIR: &str = "RMC_TEST_BRIDGE_WADDLES_DIR";
/// 子进程最多跑多久。
const CHILD_LIMIT: Duration = Duration::from_secs(300);

/// 装法：Rust 移植版、走桥。
const PORTED: &str = "ported";
const BRIDGED: &str = "bridged";

/// 子进程写结果的文件。
const OUT: &str = "out.txt";

/// 子进程要做的事。
struct Child {
    how: String,
    dir: PathBuf,
}

/// 当前进程是不是跑测试 `test` 的子进程。
fn child_of(test: &str) -> Option<Child> {
    (std::env::var(CHILD).as_deref() == Ok(test)).then(|| Child {
        how: std::env::var(CHILD_HOW).expect("父进程应给装法"),
        dir: std::env::var_os(CHILD_DIR).expect("父进程应给临时目录").into(),
    })
}

/// 把自己这个测试程序再跑一遍、只跑 `test`，等它结束；退出码不是 0 或者超时就失败，报错里有子进程的输出。返回 stderr。
fn run_child(test: &str, how: &str, dir: &Path) -> String {
    let mut child = Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args(["--exact", &format!("jar_compat_bridge_waddles::{test}"), "--nocapture"])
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

/// 子进程 stderr 里的错误日志（`错误：` 开头的行）。
fn errors_in(err: &str) -> Vec<String> {
    err.lines().filter(|l| l.starts_with("错误：")).map(str::to_string).collect()
}

fn read_out(d: &TempDir) -> String {
    std::fs::read_to_string(d.0.join(OUT)).expect("子进程应写了结果")
}

/// 两边写出来的结果。
struct Results {
    ported: String,
    bridged: String,
    /// 走桥那边的错误日志。
    errors: Vec<String>,
}

/// `script` 在两个子进程里各跑一次（移植版、走桥，同时跑），父进程拿到两边的结果；子进程里跑完返回 None。
fn both(test: &str, script: fn(&Started) -> String) -> Option<Results> {
    if let Some(c) = child_of(test) {
        let s = start(&c.dir, &c.how);
        std::fs::write(c.dir.join(OUT), script(&s)).expect("写结果");
        return None;
    }
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (a, b) = (TempDir::new(), TempDir::new());
    let err = std::thread::scope(|s| {
        let ported = s.spawn(|| run_child(test, PORTED, &a.0));
        let err = run_child(test, BRIDGED, &b.0);
        if let Err(e) = ported.join() {
            std::panic::resume_unwind(e);
        }
        err
    });
    Some(Results { ported: read_out(&a), bridged: read_out(&b), errors: errors_in(&err) })
}

/// 只走桥，在子进程里跑 `script`（断言写在里面）；跑完后走桥那边不能有错误日志。
fn alone(test: &str, script: fn(&Started)) {
    if let Some(c) = child_of(test) {
        return script(&start(&c.dir, &c.how));
    }
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = TempDir::new();
    let errors = errors_in(&run_child(test, BRIDGED, &dir.0));
    assert!(errors.is_empty(), "走桥的日志里有错误：{errors:#?}");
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
    // 企鹅是哪一边注册的要和装法对得上
    assert_eq!(jvmbridge::bridged_mob(PENGUIN), how == BRIDGED, "{how}：{PENGUIN} 是不是走桥注册的，日志：{:#?}", log.lines());
    Started { hooks: Arc::new(hooks), log: log.lines() }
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

/// 逐行比两边的结果，两边都有的行用 `same(是什么, 移植版的值, 走桥的值)` 比；一样时是 None，否则是报错用的说明：
/// 不同的总行数、前 40 处。
fn difference(ported: &str, bridged: &str, same: impl Fn(&str, &str, &str) -> bool) -> Option<String> {
    let (a, b) = (parse(ported), parse(bridged));
    assert!(!a.is_empty(), "移植版那边一行结果也没有");
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).copied().collect();
    let bad: Vec<_> = keys
        .into_iter()
        .filter(|k| match (a.get(k), b.get(k)) {
            (Some(&x), Some(&y)) => !same(k.1, x, y),
            _ => true,
        })
        .collect();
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

/// 两边按 `same` 比都一样，而且走桥那边没有错误日志。
fn assert_same_by(what: &str, r: &Results, same: impl Fn(&str, &str, &str) -> bool) {
    if let Some(d) = difference(&r.ported, &r.bridged, same) {
        panic!("Waddles 原 jar 和移植版的{what}不一致：{d}\n走桥那边的错误日志：{:#?}", r.errors);
    }
    assert!(r.errors.is_empty(), "走桥那边的日志里有错误：{:#?}", r.errors);
}

/// 两边一字不差，而且走桥那边没有错误日志。
fn assert_same(what: &str, r: &Results) {
    assert_same_by(what, r, |_, a, b| a == b);
}

/// 两个值按空格分成几段，段数一样，每一段要么一字不差，要么都是数而且差不超过 `eps`。
fn close(a: &str, b: &str, eps: f64) -> bool {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    x.len() == y.len()
        && x.iter().zip(&y).all(|(p, q)| {
            p == q
                || match (p.parse::<f64>(), q.parse::<f64>()) {
                    (Ok(m), Ok(n)) => (m - n).abs() <= eps,
                    _ => false,
                }
        })
}

/// 结果里键是 `key`、值满足 `f` 的有几行。对照之前用来确认移植版那边真的走到了要比的情况。
fn count(text: &str, key: &str, f: impl Fn(&str) -> bool) -> usize {
    parse(text).iter().filter(|((_, k), v)| *k == key && f(v)).count()
}

/// 结果里键是 `key` 的那些行一共有几种不同的值。
fn distinct(text: &str, key: &str) -> usize {
    parse(text).iter().filter(|((_, k), _)| *k == key).map(|(_, v)| *v).collect::<BTreeSet<_>>().len()
}

/// 结果里 `item` 的 `key` 的值；没有这一行直接失败。
fn value<'a>(text: &'a str, item: &str, key: &str) -> &'a str {
    text.lines()
        .find_map(|l| {
            let mut f = l.splitn(3, '\t');
            if f.next()? == item && f.next()? == key { f.next() } else { None }
        })
        .unwrap_or_else(|| panic!("结果里没有 {item} 的 {key}：\n{text}"))
}

/// 两边的结果，带上是哪一边。
fn sides(r: &Results) -> [(&'static str, &str); 2] {
    [("移植版", r.ported.as_str()), ("走桥", r.bridged.as_str())]
}

/// `who` 那边 `item` 的 `key` 是数 `want`（容差 [`EPS`]）。
fn assert_number(who: &str, text: &str, item: &str, key: &str, want: f64) {
    let v = value(text, item, key);
    let n: f64 = v.parse().unwrap_or_else(|_| panic!("{who}：{item} 的 {key} 应是数 {want}，实际写的是 {v:?}"));
    assert!((n - want).abs() < EPS, "{who}：{item} 的 {key} 应是 {want}，实际 {n}");
}

/// f32 写成文字：能原样读回来的最短写法。`+ 0.0` 把 -0.0 变成 0.0（两个是同一个数，只是写法不同）。
fn f32_text(v: f32) -> String {
    format!("{:?}", v + 0.0)
}

/// f64 写成文字，同 [`f32_text`]。
fn f64_text(v: f64) -> String {
    format!("{:?}", v + 0.0)
}

/// 一串名字写成一个值；空的写「（没有）」。
fn joined(names: &[String], sep: &str) -> String {
    if names.is_empty() { "（没有）".into() } else { names.join(sep) }
}

/// 没有先后含义的一组名字：排好序再写。
fn sorted(names: &[&str]) -> String {
    let mut v: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    v.sort_unstable();
    joined(&v, ",")
}

// ---------------- 引擎里的企鹅 ----------------

/// 类型表里的企鹅；没有直接失败。
fn penguin() -> &'static EntityType {
    let kind = Kind::named(PENGUIN).unwrap_or_else(|| panic!("类型表里按全名查不到 {PENGUIN}"));
    types::get(kind).unwrap_or_else(|| panic!("{PENGUIN} 应是装进来的模组类型（种类编号 {}）", kind.index()))
}

fn default_state(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

/// 建一局：玩家站在 (0.5,64,0.5)，生存模式，空手。
fn game(s: &Started) -> Game {
    Game::with_hooks(s.hooks.clone(), 1)
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找不到编号 {id} 的生物"))
}

/// 放一只企鹅，确认放出来的是企鹅、成年幼年和要的一样。
fn spawn(g: &mut Game, pos: DVec3, baby: bool) -> u32 {
    let kind = penguin().kind;
    let id = g.mobs.spawn(kind, pos, baby, false);
    let m = mob(g, id);
    assert_eq!(m.kind, kind, "前提：放出来的是企鹅");
    assert_eq!(m.baby(), baby, "前提：放的是{}", if baby { "幼年的" } else { "成年的" });
    id
}

/// 玩家打编号 `id` 的生物一下（伤害 1，不会死）。
fn hit(g: &mut Game, id: u32) {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找不到编号 {id} 的生物"));
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.4);
    let m = mob(g, id);
    assert!(m.alive(), "前提：打一下不应打死");
    assert!(m.health < m.max_hp(), "前提：确实挨了打（生命 {}，上限 {}）", m.health, m.max_hp());
}

/// 登记的一条 Goal 写成（种类, 参数）。带条件的逃跑只看得出"带不带条件"，条件本身是函数，比不了；
/// 模组自己写的 Goal（`Custom`、`CustomWith`）和引擎没有的（`Other`）登记里没有参数。
fn goal_text(g: Goal) -> (&'static str, String) {
    const NONE: &str = "（没有参数）";
    const HIDDEN: &str = "（登记里取不到参数）";
    match g {
        Goal::Float => ("Float", NONE.into()),
        Goal::Panic { speed, when } => ("Panic", format!("速度 {}，{}", f32_text(speed), if when.is_some() { "带条件" } else { "不带条件" })),
        Goal::Breed { speed } => ("Breed", format!("速度 {}", f32_text(speed))),
        Goal::AvoidEntity { avoid, max_dist, walk, sprint } => ("AvoidEntity", format!("躲 {avoid}，多远 {}，走 {}，跑 {}", f32_text(max_dist), f64_text(walk), f64_text(sprint))),
        Goal::Tempt { speed, items, can_scare } => ("Tempt", format!("速度 {}，物品 {}，会被吓走 {can_scare}", f32_text(speed), sorted(items))),
        Goal::FollowParent { speed } => ("FollowParent", format!("速度 {}", f32_text(speed))),
        Goal::RandomStroll { speed } => ("RandomStroll", format!("速度 {}", f32_text(speed))),
        Goal::LookAtPlayer { distance } => ("LookAtPlayer", format!("多远 {}", f32_text(distance))),
        Goal::RandomLookAround => ("RandomLookAround", NONE.into()),
        Goal::WaterAvoidingRandomStroll { speed } => ("WaterAvoidingRandomStroll", format!("速度 {}", f64_text(speed))),
        Goal::RestrictSun => ("RestrictSun", NONE.into()),
        Goal::FleeSun { speed } => ("FleeSun", format!("速度 {}", f64_text(speed))),
        Goal::LeapAtTarget { yd } => ("LeapAtTarget", format!("往上 {}", f64_text(yd))),
        Goal::MeleeAttack { speed, follow_even_if_not_seen } => ("MeleeAttack", format!("速度 {}，看不见也追 {follow_even_if_not_seen}", f64_text(speed))),
        Goal::NearestAttackableTarget { target, must_see } => ("NearestAttackableTarget", format!("目标 {target}，要看得见 {must_see}")),
        Goal::HurtByTarget { ignore, alert_others } => ("HurtByTarget", format!("不理 {}，叫上同伴 {alert_others}", sorted(ignore))),
        Goal::Custom { .. } => ("Custom", HIDDEN.into()),
        // 走桥：继承原版 Goal 并重写了方法的一条，包着引擎的同一条；重写的方法就是它的条件。
        // 包着不带条件的逃跑的，和移植版"带条件的逃跑"是同一条；包着别的照里面那条写，后面注明是重写过的
        Goal::CustomWith { arg, .. } => match jvmbridge::wrapped_goal(arg) {
            Some(Goal::Panic { speed, when: None }) => ("Panic", format!("速度 {}，带条件", f32_text(speed))),
            Some(inner) => {
                let (kind, params) = goal_text(inner);
                (kind, format!("{params}（模组重写了方法）"))
            }
            None => ("CustomWith", HIDDEN.into()),
        },
        Goal::Other(_) => ("Other", HIDDEN.into()),
    }
}

// ---------------- 模型和渲染 ----------------

/// 根零件在结果里的名字。
const ROOT: &str = "（根）";

/// 零件树按深度优先、先父后子、子零件按登记的先后摊平：(路径, 零件)。根是第 0 个；次序就是烘焙时给面编的骨头号。
fn parts(root: &ModelPart) -> Vec<(String, &ModelPart)> {
    fn walk<'a>(prefix: &str, p: &'a ModelPart, out: &mut Vec<(String, &'a ModelPart)>) {
        for (name, child) in p.children() {
            let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            out.push((path.clone(), child));
            walk(&path, child, out);
        }
    }
    let mut out = vec![(ROOT.to_string(), root)];
    walk("", root, &mut out);
    out
}

/// 姿势的 9 个数：位置、旋转、缩放。
fn pose_text(p: PartPose) -> String {
    [p.x, p.y, p.z, p.x_rot, p.y_rot, p.z_rot, p.x_scale, p.y_scale, p.z_scale].map(f32_text).join(" ")
}

/// 登记在事件总线扩展槽里的模型层和渲染器。
fn render_content(s: &Started) -> &EntityRenderContent {
    EntityRenderContent::of(&s.hooks).unwrap_or_else(|| panic!("应登记了模型层和渲染器，日志：{:#?}", s.log))
}

fn layer_at(model: &str, layer: &'static str) -> ModelLayerLocation {
    ModelLayerLocation::new(Identifier::parse(model).unwrap_or_else(|e| panic!("层的模型名不合法：{}", e.0)), layer)
}

/// 用登记的建法造出企鹅的渲染器（照 client 加载生物模型时的做法）。
fn renderer(s: &Started) -> Box<dyn EntityRenderer> {
    let content = render_content(s);
    let ty = content.renderers.iter().map(|r| r.0).find(|t| t.id.as_str() == PENGUIN).unwrap_or_else(|| panic!("应登记了 {PENGUIN} 的渲染器，日志：{:#?}", s.log));
    let factory = content.renderer(ty).expect("上面刚找到的类型应取得到建法");
    let lookup = |at: &ModelLayerLocation| content.layer(at).map(|f| f());
    factory(&mut EntityRendererContext::new(&lookup, ty.id)).unwrap_or_else(|e| panic!("造不出 {PENGUIN} 的渲染器：{e}"))
}

/// 规格给的那组渲染状态：走路位置、速度、俯仰、头的左右角（成年和幼年另算）。
const WALK_POS: [f32; 3] = [0.0, 1.3, 7.0];
const WALK_SPEED: [f32; 2] = [0.0, 0.6];
const PITCH: [f32; 2] = [-20.0, 35.0];
const HEAD_YAW: [f32; 2] = [-50.0, 10.0];
/// 一共几个渲染状态。
const STATES: usize = 2 * WALK_POS.len() * WALK_SPEED.len() * PITCH.len() * HEAD_YAW.len();

/// 一个渲染状态：只有规格给的几项不同，其余固定（幼体的缩放照 client：幼年 0.5、成年 1）。
fn render_state(baby: bool, walk_pos: f32, walk_speed: f32, pitch: f32, head_yaw: f32) -> LivingEntityRenderState {
    LivingEntityRenderState {
        entity_type: Identifier::parse(PENGUIN).unwrap_or_else(|e| panic!("类型名不合法：{}", e.0)),
        age_in_ticks: 0.0,
        body_rot: 0.0,
        y_rot: head_yaw,
        x_rot: pitch,
        walk_animation_pos: walk_pos,
        walk_animation_speed: walk_speed,
        is_baby: baby,
        scale: 1.0,
        age_scale: if baby { 0.5 } else { 1.0 },
        death_time: 0.0,
        has_red_overlay: false,
        is_in_water: false,
        custom_name: None,
        data: Default::default(),
    }
}

/// 结果里姿势那些行的键的开头；只有这些行按 [`POSE_EPS`] 比。
const POSE: &str = "姿势 ";

// ---------------- Waddles 的原 jar 能装上 ----------------

// compat-bridge-waddles / Waddles 的原 jar 能装上 / 装上
//
// 「日志里没有这个模组的错误」：只装了这一个 jar，[`alone`] 要求子进程的日志里一条错误也没有。
#[test]
fn waddles_jar_loads() {
    alone("waddles_jar_loads", |s| {
        assert!(jvmbridge::bridged_mob(PENGUIN), "前提：{PENGUIN} 是走桥注册的，日志：{:#?}", s.log);
        let kind = Kind::named(PENGUIN).unwrap_or_else(|| panic!("类型表里应有 {PENGUIN}，日志：{:#?}", s.log));
        let t = types::get(kind).unwrap_or_else(|| panic!("{PENGUIN} 应在装进来的模组类型里，日志：{:#?}", s.log));
        assert_eq!(t.id.as_str(), PENGUIN, "类型表里这一项的全名");
        let r = reg();
        let egg = r.item(EGG).unwrap_or_else(|| panic!("物品里应有 {EGG}，日志：{:#?}", s.log));
        let it = r.item_of(egg).unwrap_or_else(|| panic!("{EGG} 的编号 {egg} 应是物品"));
        assert_eq!(it.ident.as_str(), EGG, "按名字查到的物品的全名");
    });
}

// ---------------- 和移植版一致 ----------------

/// 引擎用得上的属性：各问一遍放出来的那只现在的值。
const ATTRIBUTES: [Attribute; 8] = [
    Attribute::MaxHealth,
    Attribute::MovementSpeed,
    Attribute::FollowRange,
    Attribute::TemptRange,
    Attribute::AttackDamage,
    Attribute::Armor,
    Attribute::ArmorToughness,
    Attribute::KnockbackResistance,
];

// compat-bridge-waddles / 和移植版一致 / 类型和属性
#[test]
fn waddles_type_and_attributes_match_port() {
    let Some(r) = both("waddles_type_and_attributes_match_port", |s| {
        let t = penguin();
        let b = &t.builder;
        let mut out = String::new();
        // 类型登记的各项
        line(&mut out, PENGUIN, "全名", t.id.as_str());
        line(&mut out, PENGUIN, "类别", &format!("{:?}", b.category));
        line(&mut out, PENGUIN, "宽", &f32_text(b.size[0]));
        line(&mut out, PENGUIN, "高", &f32_text(b.size[1]));
        line(&mut out, PENGUIN, "眼高", &b.eye_height.map_or("没写".to_string(), f32_text));
        line(&mut out, PENGUIN, "跟踪范围", &b.client_tracking_range.to_string());
        line(&mut out, PENGUIN, "更新间隔", &b.update_interval.to_string());
        line(&mut out, PENGUIN, "离玩家远也能生成", &b.can_spawn_far_from_player.to_string());
        line(&mut out, PENGUIN, "不怕火", &b.fire_immune.to_string());
        // 引擎照登记换算出来的数值表
        line(&mut out, PENGUIN, "数值表的名字", t.spec.name);
        line(&mut out, PENGUIN, "数值表的宽", &f64_text(t.spec.size[0]));
        line(&mut out, PENGUIN, "数值表的高", &f64_text(t.spec.size[1]));
        line(&mut out, PENGUIN, "数值表的生命", &f32_text(t.spec.hp));
        line(&mut out, PENGUIN, "数值表的移动速度", &f32_text(t.spec.speed));
        // 登记的属性：一个属性一行，先后没有含义
        line(&mut out, PENGUIN, "登记的属性个数", &t.attributes.values.len().to_string());
        for &(a, v) in &t.attributes.values {
            line(&mut out, PENGUIN, &format!("登记的属性 {}", a.id()), &f64_text(v));
        }
        // 放出来的一只身上各属性现在的值
        let mut g = game(s);
        let id = spawn(&mut g, DVec3::new(4.5, 64.0, 0.5), false);
        let m = mob(&g, id);
        for a in ATTRIBUTES {
            line(&mut out, PENGUIN, &format!("成年的一只的 {}", a.id()), &f64_text(m.attribute_value(a)));
        }
        line(&mut out, PENGUIN, "成年的一只的生命", &f32_text(m.health));
        line(&mut out, PENGUIN, "成年的一只的生命上限", &f32_text(m.max_hp()));
        line(&mut out, PENGUIN, "成年的一只的宽", &f64_text(m.width()));
        line(&mut out, PENGUIN, "成年的一只的高", &f64_text(m.height()));
        out
    }) else {
        return;
    };
    // 规格写的数字，两边各断言一次
    for (who, text) in sides(&r) {
        for (key, want) in [
            ("宽", 0.4),
            ("高", 0.95),
            ("眼高", 0.9),
            ("跟踪范围", 64.0),
            ("更新间隔", 1.0),
            ("登记的属性 minecraft:max_health", 8.0),
            ("登记的属性 minecraft:movement_speed", 0.16),
            ("成年的一只的 minecraft:max_health", 8.0),
            ("成年的一只的 minecraft:movement_speed", 0.16),
        ] {
            assert_number(who, text, PENGUIN, key, want);
        }
    }
    assert_same("类型和属性", &r);
}

// compat-bridge-waddles / 和移植版一致 / Goal 清单
#[test]
fn waddles_goals_match_port() {
    let Some(r) = both("waddles_goals_match_port", |s| {
        let class = &penguin().builder.class;
        let mut out = String::new();
        // 登记的清单，按登记的先后
        line(&mut out, PENGUIN, "行为选择器登记的条数", &class.goals.len().to_string());
        for (i, &(priority, g)) in class.goals.iter().enumerate() {
            let (kind, params) = goal_text(g);
            line(&mut out, PENGUIN, &format!("第 {i} 个登记的 优先级"), &priority.to_string());
            line(&mut out, PENGUIN, &format!("第 {i} 个登记的 名字"), g.name());
            line(&mut out, PENGUIN, &format!("第 {i} 个登记的 种类"), kind);
            line(&mut out, PENGUIN, &format!("第 {i} 个登记的 参数"), &params);
        }
        line(&mut out, PENGUIN, "目标选择器登记的条数", &class.target_goals.len().to_string());
        for (i, &(priority, g)) in class.target_goals.iter().enumerate() {
            let (kind, params) = goal_text(g);
            line(&mut out, PENGUIN, &format!("目标选择器第 {i} 个登记的"), &format!("优先级 {priority} 名字 {} 种类 {kind} 参数 {params}", g.name()));
        }
        // 一只企鹅身上跑起来的清单（选择器在第一次想的时候建）
        let mut g = game(s);
        let id = spawn(&mut g, DVec3::new(4.5, 64.0, 0.5), false);
        g.mob_ticks(1);
        let m = mob(&g, id);
        let running = m.goal_selector();
        line(&mut out, PENGUIN, "一只身上行为选择器的条数", &running.len().to_string());
        for (i, w) in running.iter().enumerate() {
            line(&mut out, PENGUIN, &format!("一只身上第 {i} 条"), &format!("优先级 {} 名字 {}", w.priority, w.name));
        }
        line(&mut out, PENGUIN, "一只身上目标选择器的条数", &m.target_selector().len().to_string());
        out
    }) else {
        return;
    };
    // 规格：共 10 条
    for (who, text) in sides(&r) {
        assert_number(who, text, PENGUIN, "行为选择器登记的条数", 10.0);
        assert_number(who, text, PENGUIN, "一只身上行为选择器的条数", 10.0);
    }
    assert_same("Goal 清单", &r);
}

// compat-bridge-waddles / 和移植版一致 / 带条件的逃跑
//
// 「第 1 条」「第 2 条」是优先级 1、2 的那两条。在跑的 Goal 这里只写优先级，名字在「Goal 清单」里比。
#[test]
fn waddles_conditional_panic_matches_port() {
    let Some(r) = both("waddles_conditional_panic_matches_port", |s| {
        let mut out = String::new();
        for (age, baby) in [("幼年", true), ("成年", false)] {
            // 各用一局，互不影响
            let mut g = game(s);
            let id = spawn(&mut g, DVec3::new(4.5, 64.0, 0.5), baby);
            hit(&mut g, id);
            g.mob_ticks(1);
            let m = mob(&g, id);
            assert!(m.alive(), "前提：{age}的挨打后过 1 刻还活着");
            let running: Vec<String> = m.goal_selector().iter().filter(|w| w.running).map(|w| w.priority.to_string()).collect();
            line(&mut out, age, "在做什么", &format!("{:?}", m.doing()));
            line(&mut out, age, "速度倍数", &f32_text(m.pace()));
            line(&mut out, age, "在跑的优先级", &joined(&running, ","));
        }
        out
    }) else {
        return;
    };
    // 规格：幼年的以 2.0 逃（第 1 条），成年的以 1.5 逃（第 2 条）；两边各断言一次
    for (who, text) in sides(&r) {
        for (age, speed, runs, idle) in [("幼年", 2.0, "1", "2"), ("成年", 1.5, "2", "1")] {
            assert_eq!(value(text, age, "在做什么"), "Flee", "{who}：{age}的挨打后过 1 刻应在逃");
            assert_number(who, text, age, "速度倍数", speed);
            let running: Vec<&str> = value(text, age, "在跑的优先级").split(',').collect();
            assert!(running.contains(&runs) && !running.contains(&idle), "{who}：{age}的应是优先级 {runs} 的那条在跑、优先级 {idle} 的那条没跑，在跑的优先级：{running:?}");
        }
    }
    assert_same("带条件的逃跑", &r);
}

// compat-bridge-waddles / 和移植版一致 / （需求正文里列了、没有单列场景的：食物、四个叫声、幼年尺寸、刷怪蛋和它在的物品页）
//
// 实体类登记的别的几项（掉不掉、自己的字段、重写了哪些方法）也在这里比。
#[test]
fn waddles_food_sounds_baby_egg_match_port() {
    let Some(r) = both("waddles_food_sounds_baby_egg_match_port", |s| {
        let t = penguin();
        let class = &t.builder.class;
        let mut out = String::new();

        // 食物：登记的（全名）和数值表里的（引擎的物品名），先后没有含义
        line(&mut out, "食物", "登记的", &sorted(&class.food));
        line(&mut out, "食物", "数值表的", &sorted(t.spec.food));

        // 四个叫声：登记的和数值表里的
        let sounds = class.sounds;
        for (key, name, in_spec) in [
            ("平常", sounds.ambient, t.spec.voice.idle),
            ("幼年平常", sounds.baby_ambient, t.spec.voice.baby_idle),
            ("受伤", sounds.hurt, t.spec.voice.hurt),
            ("死亡", sounds.death, t.spec.voice.death),
        ] {
            line(&mut out, "叫声", &format!("登记的 {key}"), name);
            line(&mut out, "叫声", &format!("数值表的 {key}"), in_spec);
        }
        line(&mut out, "叫声", "数值表的 脚步", t.spec.voice.step);
        line(&mut out, "叫声", "数值表的 音量", &f32_text(t.spec.voice.volume));

        // 幼年尺寸：登记的倍数和眼高，放出来的一只的宽高
        line(&mut out, "幼年", "尺寸倍数", &f32_text(class.baby_scale));
        line(&mut out, "幼年", "眼高", &class.baby_eye_height.map_or("没写".to_string(), f32_text));
        let mut g = game(s);
        let id = spawn(&mut g, DVec3::new(4.5, 64.0, 0.5), true);
        let m = mob(&g, id);
        line(&mut out, "幼年", "放出来的一只的宽", &f64_text(m.width()));
        line(&mut out, "幼年", "放出来的一只的高", &f64_text(m.height()));

        // 实体类登记的别的几项
        line(&mut out, "实体类", "掉不掉", &format!("{:?}", class.drop_loot));
        line(&mut out, "实体类", "有自己的字段", &class.fields.is_some().to_string());
        line(&mut out, "实体类", "重写了 aiStep", &class.ai_step.is_some().to_string());
        line(&mut out, "实体类", "重写了 getWalkTargetValue", &class.walk_target_value.is_some().to_string());

        // 刷怪蛋：类型记着的蛋、按物品名反查的种类、物品本身、它在哪些物品页的第几个
        let r = reg();
        let eggs: Vec<&str> = t.eggs.iter().map(|e| e.as_str()).collect();
        line(&mut out, "刷怪蛋", "类型记着的蛋", &sorted(&eggs));
        line(&mut out, "刷怪蛋", "按物品名反查的种类", Kind::of_spawn_egg(EGG).map_or("查不到", |k| k.spec().name));
        let egg = r.item(EGG).unwrap_or_else(|| panic!("物品里应有 {EGG}，日志：{:#?}", s.log));
        let it = r.item_of(egg).unwrap_or_else(|| panic!("{EGG} 的编号 {egg} 应是物品"));
        line(&mut out, "刷怪蛋", "全名", it.ident.as_str());
        line(&mut out, "刷怪蛋", "一组几个", &it.max_stack.to_string());
        line(&mut out, "刷怪蛋", "耐久", &it.durability.to_string());
        line(&mut out, "刷怪蛋", "类", it.class);
        line(&mut out, "刷怪蛋", "是方块", &it.block.is_some().to_string());
        line(&mut out, "刷怪蛋", "能吃", &it.food.is_some().to_string());
        line(&mut out, "刷怪蛋", "燃烧刻数", &it.fuel.to_string());
        let index = r.item_index_of(egg).unwrap_or_else(|| panic!("{EGG} 应在物品表里"));
        let mut pages = Vec::new();
        for (page, tab) in r.tabs.iter().enumerate() {
            if let Some(at) = tab.iter().position(|&i| i == index) {
                let before = at.checked_sub(1).map_or("（没有）", |p| r.items[tab[p] as usize].ident.as_str());
                pages.push(format!("第 {page} 页第 {at} 个（这一页共 {} 个，前一个是 {before}）", tab.len()));
            }
        }
        line(&mut out, "刷怪蛋", "在的物品页", &joined(&pages, "；"));
        line(&mut out, "刷怪蛋", "模组自己的物品页个数", &r.mod_tabs.iter().filter(|t| t.id.namespace() == NS).count().to_string());
        out
    }) else {
        return;
    };
    // 前提：移植版那边确实登记了这些（不然两边都是空的也算一样）
    let p = &r.ported;
    assert_eq!(value(p, "食物", "登记的"), "minecraft:cod,minecraft:salmon", "前提：移植版登记的食物");
    for (key, want) in [("平常", "waddles:adelie.ambient"), ("幼年平常", "waddles:adelie.baby.ambient"), ("受伤", "waddles:adelie.hurt"), ("死亡", "waddles:adelie.death")] {
        assert_eq!(value(p, "叫声", &format!("登记的 {key}")), want, "前提：移植版登记的{key}叫声");
        assert_eq!(value(p, "叫声", &format!("数值表的 {key}")), want, "前提：移植版数值表里的{key}叫声");
    }
    for (key, want) in [("尺寸倍数", 0.5), ("眼高", 0.5), ("放出来的一只的宽", 0.2), ("放出来的一只的高", 0.475)] {
        assert_number("移植版", p, "幼年", key, want);
    }
    assert_eq!(value(p, "刷怪蛋", "类型记着的蛋"), EGG, "前提：移植版的类型记着的蛋");
    assert_eq!(value(p, "刷怪蛋", "按物品名反查的种类"), PENGUIN, "前提：移植版按刷怪蛋反查的种类");
    // 引擎的刷怪蛋物品页是第 9 页（`sim::hooks::entity` 的 SPAWN_EGG_TAB）
    assert!(value(p, "刷怪蛋", "在的物品页").starts_with("第 9 页第 "), "前提：移植版的刷怪蛋在刷怪蛋物品页里，实际：{}", value(p, "刷怪蛋", "在的物品页"));
    assert_same("食物、叫声、幼年尺寸、刷怪蛋", &r);
}

// compat-bridge-waddles / 和移植版一致 / 模型层
#[test]
fn waddles_model_layers_match_port() {
    let Some(r) = both("waddles_model_layers_match_port", |s| {
        let content = render_content(s);
        let mut out = String::new();
        // 这个模组登记了哪些层
        let mut names: Vec<String> = content.layers.iter().filter(|l| l.0.model.namespace() == NS).map(|l| l.0.to_string()).collect();
        names.sort_unstable();
        names.dedup();
        line(&mut out, "登记的层", "名字", &joined(&names, "、"));

        for (model, layer) in LAYERS {
            let at = layer_at(model, layer);
            let name = at.to_string();
            let def = content.layer(&at).unwrap_or_else(|| panic!("应登记了模型层 {name}，日志：{:#?}", s.log))();
            let baked = def.bake();
            line(&mut out, &name, "贴图宽高", &format!("{}×{}", def.tex_width, def.tex_height));
            line(&mut out, &name, "零件数", &baked.parts.to_string());
            assert_eq!(baked.faces.len() % 96, 0, "前提：{name} 的面是 96 字节一个");
            line(&mut out, &name, "面数", &(baked.faces.len() / 96).to_string());

            // 每个零件：次序（骨头号）、初始姿势、方块、面数
            let all = parts(&baked.root);
            assert_eq!(all.len(), baked.parts, "前提：{name} 摊平的零件数和烘焙说的一样");
            let mut faces = vec![0usize; all.len()];
            for (i, f) in baked.faces.chunks_exact(96).enumerate() {
                // 一个面 4 个顶点，各 24 字节，最后一个字节是骨头号
                let bone = f[23] as usize;
                assert!(bone < faces.len(), "前提：{name} 第 {i} 个面的骨头号 {bone} 在零件数以内");
                faces[bone] += 1;
                let hex: String = f.iter().map(|b| format!("{b:02x}")).collect();
                line(&mut out, &name, &format!("第 {i} 个面"), &hex);
            }
            for (bone, (path, p)) in all.iter().enumerate() {
                line(&mut out, &name, &format!("零件 {path} 的次序"), &bone.to_string());
                line(&mut out, &name, &format!("零件 {path} 的初始姿势"), &pose_text(p.initial_pose()));
                line(&mut out, &name, &format!("零件 {path} 烘焙出来的姿势"), &pose_text(p.store_pose()));
                line(&mut out, &name, &format!("零件 {path} 看得见"), &p.visible.to_string());
                line(&mut out, &name, &format!("零件 {path} 的方块数"), &p.cubes.len().to_string());
                for (i, c) in p.cubes.iter().enumerate() {
                    let text = format!(
                        "贴图偏移 {},{} 起点 {} 宽高深 {} 外扩 {} 镜像 {}",
                        c.tex[0],
                        c.tex[1],
                        c.origin.map(f32_text).join(","),
                        c.size.map(f32_text).join(","),
                        c.grow.map(f32_text).join(","),
                        c.mirror
                    );
                    line(&mut out, &name, &format!("零件 {path} 的第 {i} 个方块"), &text);
                }
                line(&mut out, &name, &format!("零件 {path} 的面数"), &faces[bone].to_string());
            }
        }
        out
    }) else {
        return;
    };
    // 前提：移植版那边两个层都烘焙出了东西（根加 8 个零件，各一个方块，6 个面）
    for (model, layer) in LAYERS {
        let name = format!("{model}#{layer}");
        assert_eq!(value(&r.ported, &name, "零件数"), "9", "前提：移植版 {name} 的零件数（含根）");
        assert_eq!(value(&r.ported, &name, "面数"), "48", "前提：移植版 {name} 的面数");
        assert_eq!(value(&r.ported, &name, "零件 head 的方块数"), "1", "前提：移植版 {name} 的 head 有一个方块");
    }
    assert_same("模型层", &r);
}

// compat-bridge-waddles / 和移植版一致 / 动画和贴图
//
// 一帧照 client 画模组生物的先后（`client/src/modmobs.rs` 的 `push`）：引擎填渲染状态 → `extract_render_state` →
// `get_texture_location` → `model` → 整棵零件还原 → `setup_anim`，再读每个零件的姿势。
#[test]
fn waddles_animation_and_texture_match_port() {
    let Some(r) = both("waddles_animation_and_texture_match_port", |s| {
        let mut g = game(s);
        let ids = [(false, 4.5), (true, 6.5)].map(|(baby, x)| (baby, spawn(&mut g, DVec3::new(x, 64.0, 0.5), baby)));
        // 走一刻：走桥的那边，Java 里的副本在生物头一次想的时候才建，没建的那一帧不画
        g.mob_ticks(1);
        let mut renderer = renderer(s);
        let mut out = String::new();
        let declared: Vec<String> = renderer.textures().iter().map(|t| t.to_string()).collect();
        line(&mut out, "渲染器", "声明的贴图", &joined(&declared, "、"));
        line(&mut out, "渲染器", "影子半径", &f32_text(renderer.shadow_radius()));

        for (baby, id) in ids {
            let m = mob(&g, id);
            assert!(m.alive() && m.baby() == baby, "前提：编号 {id} 的还活着，成年幼年没变");
            for walk_pos in WALK_POS {
                for walk_speed in WALK_SPEED {
                    for pitch in PITCH {
                        for head_yaw in HEAD_YAW {
                            let item = format!("{} 走路位置 {walk_pos:?} 速度 {walk_speed:?} 俯仰 {pitch:?} 头左右 {head_yaw:?}", if baby { "幼年" } else { "成年" });
                            let mut state = render_state(baby, walk_pos, walk_speed, pitch, head_yaw);
                            renderer.extract_render_state(m, &mut state, 1.0);
                            let texture = renderer.get_texture_location(&state);
                            line(&mut out, &item, "贴图", texture.as_str());
                            let model = renderer.model(&state);
                            model.root_mut().reset_all();
                            model.setup_anim(&state);
                            let all = parts(model.root());
                            assert!(all[0].1.visible, "前提：{item} 这一帧画了（整个模型看得见；走桥时说明副本已经建好）");
                            line(&mut out, &item, "零件数", &all.len().to_string());
                            for (path, p) in all {
                                // 9 个姿势，最后是看不看得见
                                line(&mut out, &item, &format!("{POSE}{path}"), &format!("{} {}", pose_text(p.store_pose()), p.visible));
                            }
                        }
                    }
                }
            }
        }
        out
    }) else {
        return;
    };
    // 前提：移植版那边规格给的每个状态都算了一帧，成年幼年各选了自己的贴图，头的姿势随俯仰和左右角变了
    let p = &r.ported;
    assert_eq!(count(p, "贴图", |_| true), STATES, "前提：移植版算了几帧");
    assert_eq!(count(p, "贴图", |v| v == "waddles:textures/entity/penguin/adelie.png"), STATES / 2, "前提：移植版成年的贴图");
    assert_eq!(count(p, "贴图", |v| v == "waddles:textures/entity/penguin/adelie_child.png"), STATES / 2, "前提：移植版幼年的贴图");
    assert_eq!(count(p, "零件数", |v| v == "9"), STATES, "前提：移植版每一帧都是根加 8 个零件");
    assert!(distinct(p, &format!("{POSE}head")) >= PITCH.len() * HEAD_YAW.len(), "前提：移植版 head 的姿势随俯仰和头的左右角变，实际只有 {} 种", distinct(p, &format!("{POSE}head")));
    assert!(distinct(p, &format!("{POSE}feet_left")) >= 3, "前提：移植版 feet_left 的姿势随走路变，实际只有 {} 种", distinct(p, &format!("{POSE}feet_left")));
    // 姿势差不超过 POSE_EPS，别的（贴图、零件数、声明的贴图）一字不差
    assert_same_by("动画和贴图", &r, |key, a, b| if key.starts_with(POSE) { close(a, b, POSE_EPS) } else { a == b });
}

/// 「生成」问生成规则的三个位置：(结果里的名字, 脚下在不在 [`SPAWNABLE`] 里, 落脚格的天空光和方块光, 规格要的回答)。
/// 亮度是两种光里大的那个：9、8、15。
const QUESTIONS: [(&str, bool, [u8; 2], &str); 3] = [("脚下在标签里、亮度 9", true, [9, 3], "真"), ("脚下在标签里、亮度 8", true, [8, 8], "假"), ("脚下不在标签里、亮度 15", false, [15, 0], "假")];

// compat-bridge-waddles / 和移植版一致 / 生成
#[test]
fn waddles_spawn_matches_port() {
    let Some(r) = both("waddles_spawn_matches_port", |s| {
        let t = penguin();
        let mut out = String::new();

        // 群系修改器：启动时读 jar 里那份 json，对每个气候带问一遍登记的解析函数，结果在自然生成名单里
        let jar = modjar::get().by_mod(NS).unwrap_or_else(|| panic!("jar 表里应有 {NS} 的 jar"));
        assert!(jar.read(MODIFIER).is_some(), "前提：jar 里有 {MODIFIER}");
        let table = types::spawns().unwrap_or_else(|| panic!("读了 jar 的群系修改器应有自然生成名单，日志：{:#?}", s.log));
        for b in Band::ALL {
            let band = format!("气候带 {b:?}");
            let added: Vec<String> = table.added(b).iter().map(|d| format!("{} 权重 {} 一群 {}～{}", d.ty.id, d.weight, d.min_count, d.max_count)).collect();
            line(&mut out, &band, "追加的生成项", &joined(&added, "、"));
            let list: Vec<String> = table.list(b).iter().map(|&(k, weight)| format!("{} 权重 {weight}", k.spec().name)).collect();
            line(&mut out, &band, "名单", &joined(&list, "、"));
        }
        line(&mut out, PENGUIN, "一群几只", &format!("{:?}", table.herd(t.kind)));

        // 生成规则三问
        let rule = t.placement.unwrap_or_else(|| panic!("{PENGUIN} 应登记了生成位置规则，日志：{:#?}", s.log));
        let (inside, outside) = (default_state("minecraft:grass_block"), default_state("minecraft:stone"));
        assert!(reg().tag(inside, SPAWNABLE), "前提：草方块在 {SPAWNABLE} 里");
        assert!(!reg().tag(outside, SPAWNABLE), "前提：石头不在 {SPAWNABLE} 里");
        let mut g = game(s);
        for (i, (name, in_tag, light, _)) in QUESTIONS.into_iter().enumerate() {
            // 每问一个位置；x、z 都不是 0，z 是负数，坐标用错了看得出来
            let pos = IVec3::new(3 + 2 * i as i32, 64, -7);
            let below = if in_tag { inside } else { outside };
            g.world.set(pos - IVec3::Y, below);
            g.world.set_light(pos, light);
            assert_eq!(View::block(&g.world, pos - IVec3::Y), below, "前提：{name} 脚下的方块");
            assert_eq!(View::light(&g.world, pos), light, "前提：{name} 落脚格的（天空光, 方块光）");
            let ctx = SpawnCtx::new(t.kind, pos, &g.world);
            assert_eq!((ctx.below, ctx.light), (below, light[0].max(light[1])), "前提：{name} 生成规则看到的脚下的方块和亮度");
            line(&mut out, "生成规则", name, if rule(&ctx) { "真" } else { "假" });
        }
        out
    }) else {
        return;
    };
    // 前提：移植版那边只有寒冷带追加了企鹅（jar 的 json：权重 10、一群 1～4，群系在 #c:is_snowy 里、不在森林山地下界里）
    assert_eq!(value(&r.ported, "气候带 Cold", "追加的生成项"), "waddles:adelie_penguin 权重 10 一群 1～4", "前提：移植版寒冷带追加的生成项");
    assert_eq!(count(&r.ported, "追加的生成项", |v| v == "（没有）"), Band::ALL.len() - 1, "前提：移植版别的气候带都没有追加");
    // 规格：生成规则的回答都是真、假、假；两边各断言一次
    for (who, text) in sides(&r) {
        for (name, _, _, want) in QUESTIONS {
            assert_eq!(value(text, "生成规则", name), want, "{who}：生成规则对「{name}」的回答");
        }
    }
    assert_same("生成", &r);
}
