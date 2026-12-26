//! 计时程序（compat-bridge-4 tasks.md 8.1）：Waddles 的企鹅走桥和移植版各要多久。只打印，不断言时间。
//!
//! 默认不跑（时间和机器有关，数字记在 openspec 变更的 bench.md）。JVM 和全局注册表一个进程只能装一次，所以两种装法
//! 各跑一遍进程，装法由环境变量 `RMC_BENCH_WADDLES` 给（`bridged`：jar 走桥，缺省；`ported`：Rust 移植版）：
//! `cargo test --release -p jvmbridge --test integration -- bench_bridge_waddles:: --ignored --nocapture`
//!
//! jar 从仓库的 `run/mods/` 复制到临时目录再装，找不到直接失败。

use crate::common::{TempDir, options, subdir};
use glam::DVec3;
use modapi::Identifier;
use modapi::client::entity::{EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::ModelLayerLocation;
use modjar::Jars;
use modtest::Game;
use sim::hooks::{Env, Hooks};
use sim::mob::Kind;
use std::sync::Arc;
use std::time::Instant;

const JAR: &str = "Waddles-neoforge-26.3-0.15.0.jar";
const PENGUIN: &str = "waddles:adelie_penguin";
/// 量之前先走这么多刻（画这么多帧），让 JIT 编好。
const WARM: u32 = 20_000;
/// 量几轮，取中位数。
const ROUNDS: usize = 9;

/// 跑 `n` 次 `f` 平均一次多少纳秒，几轮的中位数和最小、最大。
fn time(what: &str, n: u32, mut f: impl FnMut()) -> f64 {
    let mut v: Vec<f64> = (0..ROUNDS)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..n {
                f();
            }
            t.elapsed().as_nanos() as f64 / n as f64
        })
        .collect();
    v.sort_by(f64::total_cmp);
    println!("{what}：{:.0} 纳秒（{:.0}～{:.0}，{ROUNDS} 轮各 {n} 次）", v[ROUNDS / 2], v[0], v[ROUNDS - 1]);
    v[ROUNDS / 2]
}

/// 只装 Waddles 一个模组的完整启动（照 `jar_compat_bridge_waddles.rs` 的 `start`）。
fn start(dir: &std::path::Path, bridged: bool) -> Arc<Hooks> {
    let mods = subdir(dir, "mods");
    let from = options().root.join("run").join("mods").join(JAR);
    assert!(from.is_file(), "缺模组 jar：把 {JAR} 放到仓库的 run/mods 目录里（找的是 {}）", from.display());
    std::fs::copy(&from, mods.join(JAR)).unwrap_or_else(|e| panic!("复制不了 {JAR}：{e}"));
    let ported: &[&str] = if bridged { &[] } else { &["waddles"] };
    let mut jars = Jars::scan(&mods).expect("扫模组目录");
    let loaded = jvmbridge::load(&mut jars, ported, &options());
    assert_eq!(loaded.len(), usize::from(bridged), "桥装上的模组个数");
    let ids: Vec<&str> = ported.iter().copied().chain(loaded.iter().map(|m| m.id)).collect();
    jars.check(&ids, &[]);
    modjar::install(jars).expect("装模组 jar 表");
    let hooks = modlist::start_with(Some(ported), &loaded, &Env { rules_dir: subdir(dir, "rules") }).unwrap_or_else(|e| panic!("启动失败：{e}"));
    hooks.load_configs(&subdir(dir, "config")).unwrap_or_else(|e| panic!("加载配置失败：{e}"));
    assert_eq!(jvmbridge::bridged_mob(PENGUIN), bridged, "{PENGUIN} 是不是走桥注册的");
    Arc::new(hooks)
}

/// 放 `n` 只成年企鹅（隔 3 格一只），预热后量生物走一刻要多久；返回（纳秒, 量之前 200 刻平均每刻进 JVM 几次, 量完还剩几只）。
fn mob_tick(hooks: &Arc<Hooks>, n: u32) -> (f64, f64, usize) {
    let mut g = Game::with_hooks(hooks.clone(), 1);
    let kind = Kind::named(PENGUIN).expect("类型表里的企鹅");
    for i in 0..n {
        g.mobs.spawn(kind, DVec3::new(8.5 + 3.0 * (i % 5) as f64, 64.0, 8.5 + 3.0 * (i / 5) as f64), false, false);
    }
    g.mob_ticks(WARM);
    let before = jvmbridge::upcalls();
    g.mob_ticks(200);
    let calls = (jvmbridge::upcalls() - before) as f64 / 200.0;
    let ns = time(&format!("生物走一刻，{n} 只企鹅"), 200, || g.mob_ticks(1));
    let left = g.mobs.list.iter().filter(|m| m.kind == kind && m.alive()).count();
    (ns, calls, left)
}

/// 画一只要算的那部分（取渲染状态、问贴图、摆姿势）要多久；返回（纳秒, 一帧进 JVM 几次）。
fn frame(hooks: &Arc<Hooks>) -> (f64, u64) {
    let content = EntityRenderContent::of(hooks).expect("应登记了模型层和渲染器");
    let ty = content.renderers.iter().map(|r| r.0).find(|t| t.id.as_str() == PENGUIN).expect("企鹅的渲染器");
    let lookup = |at: &ModelLayerLocation| content.layer(at).map(|f| f());
    let mut r: Box<dyn EntityRenderer> = content.renderer(ty).expect("建法")(&mut EntityRendererContext::new(&lookup, ty.id)).expect("造渲染器");
    let mut g = Game::with_hooks(hooks.clone(), 1);
    let kind = Kind::named(PENGUIN).expect("类型表里的企鹅");
    let id = g.mobs.spawn(kind, DVec3::new(4.5, 64.0, 0.5), false, false);
    g.mob_ticks(1);
    let m = g.mobs.get(id).expect("刚放的企鹅");
    let mut i = 0u32;
    let mut one = || {
        i = i.wrapping_add(1);
        let mut state = LivingEntityRenderState {
            entity_type: Identifier::parse(PENGUIN).expect("类型名"),
            age_in_ticks: i as f32,
            body_rot: 0.0,
            y_rot: 10.0,
            x_rot: -20.0,
            walk_animation_pos: i as f32 * 0.1,
            walk_animation_speed: 0.6,
            is_baby: false,
            scale: 1.0,
            age_scale: 1.0,
            death_time: 0.0,
            has_red_overlay: false,
            is_in_water: false,
            custom_name: None,
            data: Default::default(),
        };
        r.extract_render_state(m, &mut state, 1.0);
        std::hint::black_box(r.get_texture_location(&state));
        let model = r.model(&state);
        model.root_mut().reset_all();
        model.setup_anim(&state);
        std::hint::black_box(model.root().visible);
    };
    for _ in 0..WARM {
        one();
    }
    let before = jvmbridge::upcalls();
    one();
    let calls = jvmbridge::upcalls() - before;
    (time("画一只企鹅要算的部分（取状态、问贴图、摆姿势）", 10_000, one), calls)
}

#[test]
#[ignore = "计时程序，不断言；跑法见文件头"]
fn bench() {
    let how = std::env::var("RMC_BENCH_WADDLES").unwrap_or_else(|_| "bridged".into());
    let bridged = match how.as_str() {
        "bridged" => true,
        "ported" => false,
        _ => panic!("RMC_BENCH_WADDLES 只认 bridged、ported，给的是 {how}"),
    };
    println!("装法：{how}");
    let dir = TempDir::new();
    let t = Instant::now();
    let hooks = start(&dir.0, bridged);
    println!("启动（扫 jar、桥、建注册表）：{:.0} 毫秒", t.elapsed().as_secs_f64() * 1e3);

    let (none, _, _) = mob_tick(&hooks, 0);
    let (one, calls1, left1) = mob_tick(&hooks, 1);
    let (twenty, calls20, left20) = mob_tick(&hooks, 20);
    println!("一只企鹅每刻：{:.0} 纳秒，进 JVM {calls1:.2} 次（量完还有 {left1} 只）", one - none);
    println!("20 只企鹅一刻多花：{:.0} 纳秒，合每只 {:.0} 纳秒，进 JVM {calls20:.2} 次（量完还有 {left20} 只）", twenty - none, (twenty - none) / 20.0);
    let (ns, calls) = frame(&hooks);
    println!("每帧每只：{ns:.0} 纳秒，进 JVM {calls} 次");
}
