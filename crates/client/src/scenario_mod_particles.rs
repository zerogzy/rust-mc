//! 场景测试：能力 mod-particles 里要客户端的那些（openspec 变更 mod-effects-particles，任务 4.2）。
//!
//! 每个测试上方的注释按「能力 / 需求 / 场景名」写；规格正文里写了、没有单独场景的，写「（需求正文）」。
//! sim 那半（类型注册、「效果冒的粒子」）在 `crates/sim/tests/scenario/mod_effects.rs`。
//!
//! 约定：
//! - 要用测试模组的在子进程里跑（`testkit::with_mods`），事件总线从 `crate::hooks::shared()` 取；只用原版粒子的直接跑。
//! - 名字以 `jar` 开头的要读本机的原版 jar（`assets::find_jar`），找不到就失败。它们照启动时的顺序走
//!   `definitions` → `textures` → 烘焙 → `resolve` → `Kinds::new`。
//! - 其余测试的贴图是编的：每种粒子给几张假的贴图层，第 i 张的层号就是 i。
//! - 原版粒子的数值从 26.3 源码 `net/minecraft/client/particle/` 里的类算出来，注释里写了是哪个类。随机的部分放很多个，
//!   查全部落在范围里，也查确实是随机的（碰得到范围的两头）。

use crate::particles::{self, Kinds, MAX, Particles, SpriteUv, vanilla, vanilla_id};
use crate::testkit::{Flat, Rig, with_mods};
use glam::DVec3;
use modapi::client::particle::{ParticleCtx, ParticleProvider, ParticleProviders, ParticleRegistrar, ParticleTick, Sprite, SpriteParticle};
use modtest::{RulesDir, TEST_A};
use sim::hooks::{Cmd, Hooks, ModDef, Registrar};
use sim::level::Event;
use sim::player::GameMode;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use world::Identifier;
use world::log::Capture;

/// 镜头和放粒子的中心（规格里的 (0, 65, 0)）。
const AT: DVec3 = DVec3::new(0.0, 65.0, 0.0);

/// design.md D9 列出的原版粒子（照文档抄，不从实现里取）。
const D9: [&str; 53] = [
    "angry_villager", "heart", "cloud", "sneeze", "composter", "happy_villager", "mycelium", "dolphin", "egg_crack", "crit", "enchanted_hit",
    "damage_indicator", "entity_effect", "effect", "instant_effect", "witch", "infested", "raid_omen", "trial_omen", "end_rod", "totem_of_undying",
    "flame", "small_flame", "soul_fire_flame", "copper_fire_flame", "smoke", "large_smoke", "white_smoke", "poof", "spit", "soul", "sculk_soul",
    "snowflake", "squid_ink", "glow_squid_ink", "glow", "wax_on", "wax_off", "electric_spark", "scrape", "lava", "note", "portal", "reverse_portal",
    "campfire_cosy_smoke", "campfire_signal_smoke", "sweep_attack", "gust", "small_gust", "explosion", "explosion_emitter", "sonic_boom", "bubble_pop",
];

// ---------------- 测试模组 rmc_test_p：各种数值的粒子 ----------------

/// 速度参数原样当速度、不碰撞、没有重力的粒子，再按函数改几个数。
struct Probe(fn(&mut SpriteParticle));

impl ParticleProvider for Probe {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        (p.vel, p.has_physics, p.gravity, p.lifetime) = (c.vel, false, 0.0, 100);
        (self.0)(&mut p);
        p
    }
}

/// 自己写每刻逻辑和大小的粒子：每刻往上挪 1 格、冒一个 `rmc_test_p:short`；大小是 0.25 × (年龄 + 1)。
struct Riser;

impl ParticleProvider for Riser {
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle {
        let mut p = SpriteParticle::new(c);
        // 要是默认的每刻逻辑也走了，会往 X 走、往下掉
        (p.vel, p.gravity, p.has_physics, p.lifetime) = (DVec3::X, 1.0, false, 100);
        p
    }
    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        if p.grow_older() {
            p.pos.y += 1.0;
            t.add_particle(ident("rmc_test_p:short"), p.pos, DVec3::ZERO);
        }
    }
    fn quad_size(&self, p: &SpriteParticle, _: f32) -> f32 {
        0.25 * (p.age + 1) as f32
    }
}

fn init_probe(r: &mut Registrar) {
    let list: [(&str, fn(&mut SpriteParticle)); 4] = [
        ("drift", |p| (p.gravity, p.friction, p.lifetime) = (1.0, 0.5, 10)),
        ("short", |p| p.lifetime = 5),
        ("aged", |p| (p.lifetime, p.sprite) = (10, Sprite::FromAge)),
        ("faller", |p| (p.gravity, p.has_physics) = (1.0, true)),
    ];
    for (path, f) in list {
        let id = r.particle_type(path, false);
        r.register_particle_provider(id, Probe(f));
    }
    let id = r.particle_type("riser", false);
    r.register_particle_provider(id, Riser);
    // 有类型、没有样子
    r.particle_type("bare", false);
}

static PROBE: ModDef = ModDef { id: "rmc_test_p", deps: &[], init: init_probe };

// ---------------- 辅助 ----------------

fn ident(s: &str) -> Identifier {
    Identifier::parse(s).unwrap_or_else(|_| panic!("前提：{s} 应是合法的 id"))
}

fn ember() -> Identifier {
    ident("rmc_test_a:ember")
}

/// 装上 `rmc_test_a` 和 `rmc_test_p`，在子进程里跑。
fn modded(test: &str, body: impl FnOnce()) {
    with_mods(test, &[&TEST_A, &PROBE], body);
}

/// 编的贴图：原版的和注册过的粒子每种 `n` 张，第 i 张的层号是 i。
fn kinds(hooks: &Hooks, n: usize) -> Kinds {
    let uv: Vec<SpriteUv> = (0..n).map(|i| (i as u32, [1.0; 2])).collect();
    let ids = vanilla::ids().chain(sim::particle::types(hooks).iter().map(|t| t.id));
    Kinds::new(hooks, ids.map(|id| (id, uv.clone())).collect())
}

/// 站在 `AT` 朝 -Z 看，左右上下都是 90 度。
fn ahead() -> particles::Sight {
    particles::Sight::new(&gfx::Camera { block: glam::IVec3::ZERO, frac: glam::Vec3::ZERO, view: glam::Mat4::IDENTITY, fov_y: 90f32.to_radians() }, 1.0)
}

/// 只有原版粒子的一份，每种 `n` 张图。
fn vanilla_fx(n: usize) -> Particles {
    Particles::with_kinds(kinds(&Hooks::shared_empty(), n))
}

/// 带模组粒子的一份（在 [`modded`] 里用），每种 3 张图。
fn mod_fx() -> Particles {
    Particles::with_kinds(kinds(&crate::hooks::shared(), 3))
}

/// 走一刻：y < 64 是石头，玩家在很远的地方，镜头在 [`AT`]。
fn tick(fx: &mut Particles) {
    fx.tick(&Flat::default(), (DVec3::new(0.0, 64.0, 1000.0), DVec3::ZERO), AT);
}

/// 处理器交出命令 → `hooks::apply` 执行 → `Event::Particles` → 放进 `fx`，镜头在 [`AT`]。
fn issue(fx: &mut Particles, cmd: Cmd) {
    let mut r = Rig::new(crate::hooks::shared(), GameMode::Survival);
    crate::hooks::apply(vec![cmd], &mut r.p, &mut r.inv, &mut r.w, &mut r.lv, &mut None);
    let mut n = 0;
    for e in &r.lv.events {
        if let Event::Particles(c) = e {
            fx.put(c, AT);
            n += 1;
        }
    }
    assert_eq!(n, 1, "一条放粒子的命令应变成一个粒子事件");
}

/// 现在有的粒子。
fn all(fx: &Particles) -> Vec<(Identifier, SpriteParticle)> {
    fx.iter().map(|(id, p)| (id, p.clone())).collect()
}

/// 应正好有一个粒子，返回它。
fn only(fx: &Particles) -> SpriteParticle {
    let mut l = all(fx);
    assert_eq!(l.len(), 1, "应正好有 1 个粒子，实际 {:?}", l.iter().map(|x| x.0).collect::<Vec<_>>());
    l.remove(0).1
}

/// 原版粒子 `name` 的样子（查大小、亮度用）。
fn look(name: &str) -> vanilla::Vanilla {
    vanilla::ALL.iter().find(|x| x.0 == name).unwrap_or_else(|| panic!("没有 {name}")).2
}

/// 在 [`AT`] 放 600 个原版粒子 `name`，速度参数都是 `vel`。
fn sample(name: &str, vel: DVec3) -> Vec<SpriteParticle> {
    let mut fx = vanilla_fx(4);
    for _ in 0..600 {
        fx.add(vanilla_id(name), None, AT, vel, AT);
    }
    let l = all(&fx);
    assert_eq!(l.len(), 600, "{name} 应都放出来");
    l.into_iter().map(|x| x.1).collect()
}

#[track_caller]
fn near(got: DVec3, want: DVec3, what: &str) {
    assert!((got - want).abs().max_element() < 1e-6, "{what}：期望 {want}，实际 {got}");
}

/// 每个值都在 [lo, hi] 里，而且碰得到两头各 1/4（确实是随机的）。
#[track_caller]
fn spread(list: &[SpriteParticle], what: &str, lo: f64, hi: f64, f: impl Fn(&SpriteParticle) -> f64) {
    let (min, max) = list.iter().map(f).fold((f64::MAX, f64::MIN), |a, x| (a.0.min(x), a.1.max(x)));
    let (e, q) = (1e-6, (hi - lo) / 4.0);
    assert!(min >= lo - e && max <= hi + e, "{what} 应在 {lo}～{hi}，实际 {min}～{max}");
    assert!(min <= lo + q && max >= hi - q, "{what} 应在 {lo}～{hi} 里随机，实际只有 {min}～{max}");
}

/// 每个值都在 [lo, hi] 里。
#[track_caller]
fn within(list: &[SpriteParticle], what: &str, lo: f64, hi: f64, f: impl Fn(&SpriteParticle) -> f64) {
    for p in list {
        let x = f(p);
        assert!(x >= lo - 1e-6 && x <= hi + 1e-6, "{what} 应在 {lo}～{hi}，实际 {x}");
    }
}

/// 灰的：三个颜色分量一样，亮度在 lo～hi 里随机。
#[track_caller]
fn grey(list: &[SpriteParticle], lo: f64, hi: f64) {
    assert!(list.iter().all(|p| p.color[0] == p.color[1] && p.color[1] == p.color[2]), "三个颜色分量应一样");
    spread(list, "亮度", lo, hi, |p| p.color[0] as f64);
}

/// 建不起事件总线的模组，返回错误（在子进程里用）。
fn build_err(m: &ModDef) -> String {
    let rules = RulesDir::new();
    match sim::hooks::build(&[m], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("模组 {} 应该建不起事件总线", m.id),
        Err(e) => e,
    }
}

// ---------------- 假 jar ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-particles-<名字>`，丢掉时删除。
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-particles-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_jar(path: &Path, entries: &[(&str, &[u8])]) {
    std::fs::create_dir_all(path.parent().expect("有上级目录")).expect("建 jar 所在目录");
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).expect("建假 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 16×16、一种颜色的 png。
fn png16(c: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, 16, 16);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().expect("写 png 头").write_image_data(&c.repeat(256)).expect("写 png 数据");
    }
    out
}

/// 模组 `rmc_test_a` 的假 jar 放进 `dir/mods`，扫成模组 jar 表。
fn mod_jars(dir: &Temp, entries: &[(&str, &[u8])]) -> &'static modjar::Jars {
    let toml = b"modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    let mut list: Vec<(&str, &[u8])> = vec![("META-INF/neoforge.mods.toml", toml)];
    list.extend_from_slice(entries);
    let mods = dir.0.join("mods");
    write_jar(&mods.join("rmc-test-a.jar"), &list);
    let jars = modjar::Jars::scan(&mods).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_a").is_some(), "前提：应认出假模组 rmc_test_a");
    Box::leak(Box::new(jars))
}

/// 空的假原版 jar 加上 `rmc_test_a` 的假 jar。
fn fake_jar(dir: &Temp, entries: &[(&str, &[u8])]) -> assets::Jar {
    let p = dir.0.join("vanilla").join("client.jar");
    write_jar(&p, &[("rmc-test.txt", b"x")]);
    assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0)).with_mods(mod_jars(dir, entries))
}

/// 照启动时那样，用本机的原版 jar 和 `rmc_test_a` 的假 jar 读定义、烘焙贴图、建种类表。
fn bake(dir: &Temp, entries: &[(&str, &[u8])]) -> (Kinds, assets::bake::Baked) {
    let p = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），这个测试要读它");
    let mut jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开原版 jar：{}", e.0)).with_mods(mod_jars(dir, entries));
    let hooks = crate::hooks::shared();
    let defs = particles::definitions(&mut jar, &hooks);
    let baked = assets::bake::bake(&jar, &particles::textures(&defs, &[])).unwrap_or_else(|e| panic!("烘焙失败：{}", e.0));
    (Kinds::new(&hooks, particles::resolve(&defs, &baked.extra)), baked)
}

/// 16×16 贴图的左上角像素。
fn first_pixel(b: &assets::bake::Baked, uv: SpriteUv) -> [u8; 4] {
    assert_eq!(uv.1, [1.0; 2], "16×16 的图应占满贴图层");
    let layer = b.layers.get(uv.0 as usize).unwrap_or_else(|| panic!("没有第 {} 层贴图", uv.0));
    layer[..4].try_into().unwrap()
}

/// 烘焙好的缺失贴图；顺带查它左上角是黑的、第 9 列开始是紫的（26.3 `MissingTextureAtlasSprite`）。
fn missing(b: &assets::bake::Baked) -> SpriteUv {
    let uv = *b.extra.get(assets::bake::MISSING).expect("应总是烘焙缺失贴图");
    assert_eq!(first_pixel(b, uv), [0, 0, 0, 255]);
    assert_eq!(b.layers[uv.0 as usize][8 * 4..9 * 4], [0xF8, 0, 0xF8, 255]);
    uv
}

const RED: [u8; 4] = [200, 30, 10, 255];
const GREEN: [u8; 4] = [20, 180, 40, 255];

// ================ 注册粒子类型 ================

// mod-particles / 注册粒子类型 / 注册后查得到（客户端那半：有它的样子）
#[test]
fn 注册后有样子() {
    modded(concat!(module_path!(), "::注册后有样子"), || {
        let h = crate::hooks::shared();
        let t = sim::particle::types(&h).iter().find(|t| t.id == ember()).expect("类型表里应有 rmc_test_a:ember");
        assert!(!t.override_limiter);
        assert_eq!(ParticleProviders::of(&h).iter().filter(|p| p.0 == ember()).count(), 1, "应有 rmc_test_a:ember 的样子");
        assert!(kinds(&h, 1).sprites(ember()).is_some(), "种类表里应有 rmc_test_a:ember");
    });
}

fn init_no_type(r: &mut Registrar) {
    r.register_particle_provider(ident("rmc_test_np:nothing"), Riser);
}

fn init_look_twice(r: &mut Registrar) {
    let id = r.particle_type("again", false);
    r.register_particle_provider(id, Riser);
    r.register_particle_provider(id, Riser);
}

fn init_bad_path(r: &mut Registrar) {
    r.particle_type("Bad Path", false);
}

// mod-particles / 注册粒子类型 / 样子没有对应的类型启动失败
#[test]
fn 样子没有对应的类型启动失败() {
    modded(concat!(module_path!(), "::样子没有对应的类型启动失败"), || {
        let e = build_err(&ModDef { id: "rmc_test_np", deps: &[], init: init_no_type });
        assert!(e.contains("nothing") && e.contains("rmc_test_np"), "错误里应有 nothing 和模组 id：{e}");
    });
}

// mod-particles / 注册粒子类型 /（需求正文）同一个类型的样子注册两次、路径不合法时启动失败
#[test]
fn 样子注册两次和路径不合法启动失败() {
    modded(concat!(module_path!(), "::样子注册两次和路径不合法启动失败"), || {
        let e = build_err(&ModDef { id: "rmc_test_lt", deps: &[], init: init_look_twice });
        assert!(e.contains("again") && e.contains("rmc_test_lt"), "错误里应有 again 和模组 id：{e}");
        let e = build_err(&ModDef { id: "rmc_test_bp", deps: &[], init: init_bad_path });
        assert!(e.contains("Bad Path") && e.contains("rmc_test_bp"), "错误里应有那段路径和模组 id：{e}");
    });
}

// ================ 粒子的定义和贴图从 jar 读 ================

// mod-particles / 粒子的定义和贴图从 jar 读 / 按定义读贴图
#[test]
fn jar按定义读贴图() {
    modded(concat!(module_path!(), "::jar按定义读贴图"), || {
        let dir = Temp::new("order");
        let (red, green) = (png16(RED), png16(GREEN));
        let (k, b) = bake(
            &dir,
            &[
                ("assets/rmc_test_a/particles/ember.json", br#"{"textures":["rmc_test_a:ember_0","rmc_test_a:ember_1","minecraft:flame"]}"#),
                ("assets/rmc_test_a/textures/particle/ember_0.png", &red),
                ("assets/rmc_test_a/textures/particle/ember_1.png", &green),
            ],
        );
        let s = k.sprites(ember()).expect("应有 rmc_test_a:ember");
        assert_eq!(s.len(), 3, "ember 应有 3 张图");
        assert_eq!(first_pixel(&b, s[0]), RED, "第一张是 ember_0");
        assert_eq!(first_pixel(&b, s[1]), GREEN, "第二张是 ember_1");
        // 原版 particles/flame.json 只写了 minecraft:flame 一张
        let flame = k.sprites(vanilla_id("flame")).expect("应有 minecraft:flame");
        assert_eq!(flame.len(), 1);
        assert_eq!(s[2], flame[0], "第三张是原版的火焰");
        assert_ne!(s[2], missing(&b), "原版的火焰不应是缺失贴图");
    });
}

// mod-particles / 粒子的定义和贴图从 jar 读 / 没有定义文件用缺失贴图
#[test]
fn 没有定义文件用缺失贴图() {
    modded(concat!(module_path!(), "::没有定义文件用缺失贴图"), || {
        let dir = Temp::new("ghost");
        let h = crate::hooks::shared();
        let log = Capture::start();
        let mut jar = fake_jar(&dir, &[("assets/rmc_test_a/particles/ember.json", br#"{"textures":["rmc_test_a:ember_0"]}"#)]);
        let defs = particles::definitions(&mut jar, &h);
        assert!(particles::textures(&defs, &[]).iter().any(|n| n == assets::bake::MISSING), "应要缺失贴图");
        let k = Kinds::new(&h, particles::resolve(&defs, &HashMap::from([(assets::bake::MISSING.to_string(), (77, [1.0; 2]))])));
        let n = log.lines().iter().filter(|l| l.contains("rmc_test_a:ghost")).count();
        assert_eq!(n, 1, "应有一条含 rmc_test_a:ghost 的警告：{:?}", log.lines());
        assert_eq!(k.sprites(ident("rmc_test_a:ghost")), Some(&[(77, [1.0; 2])][..]), "ghost 应有 1 张图，是缺失贴图");
    });
}

// mod-particles / 粒子的定义和贴图从 jar 读 /（需求正文）定义读不了、`textures` 是空的：警告、用缺失贴图；没写命名空间的是 minecraft
#[test]
fn 定义读不了或是空的用缺失贴图() {
    modded(concat!(module_path!(), "::定义读不了或是空的用缺失贴图"), || {
        let dir = Temp::new("bad-def");
        let h = crate::hooks::shared();
        let mut jar = fake_jar(
            &dir,
            &[
                ("assets/rmc_test_a/particles/ember.json", b"{ not json"),
                ("assets/rmc_test_a/particles/ghost.json", br#"{"textures":[]}"#),
            ],
        );
        let log = Capture::start();
        let defs = particles::definitions(&mut jar, &h);
        for id in ["rmc_test_a:ember", "rmc_test_a:ghost"] {
            assert!(log.has(id), "应有一条含 {id} 的警告：{:?}", log.lines());
            let d = defs.iter().find(|d| d.0 == ident(id)).unwrap_or_else(|| panic!("应有 {id} 的定义"));
            assert_eq!(d.1, [assets::bake::MISSING], "{id} 应用缺失贴图");
        }

        let dir = Temp::new("no-namespace");
        let mut jar = fake_jar(&dir, &[("assets/rmc_test_a/particles/ember.json", br#"{"textures":["flame"]}"#), ("assets/rmc_test_a/particles/ghost.json", br#"{"textures":["minecraft:flame"]}"#)]);
        let defs = particles::definitions(&mut jar, &h);
        let of = |id: &str| defs.iter().find(|d| d.0 == ident(id)).unwrap().1.clone();
        assert_eq!(of("rmc_test_a:ember").len(), 1);
        assert_eq!(of("rmc_test_a:ember"), of("rmc_test_a:ghost"), "没写命名空间的应当成 minecraft");
    });
}

/// 定义里写了 `spark_0`、`spark_1`，jar 里只有 `spark_0`。贴图名里特意没有粒子的 id。
fn bake_one_missing(dir: &Temp) -> (Kinds, assets::bake::Baked) {
    let red = png16(RED);
    bake(
        dir,
        &[
            ("assets/rmc_test_a/particles/ember.json", br#"{"textures":["rmc_test_a:spark_0","rmc_test_a:spark_1"]}"#),
            ("assets/rmc_test_a/textures/particle/spark_0.png", &red),
        ],
    )
}

// mod-particles / 粒子的定义和贴图从 jar 读 / 少一张贴图
#[test]
fn jar少一张贴图() {
    modded(concat!(module_path!(), "::jar少一张贴图"), || {
        let dir = Temp::new("one-missing");
        let log = Capture::start();
        let (k, b) = bake_one_missing(&dir);
        assert!(log.has("spark_1"), "应有一条含 spark_1 的警告");
        assert!(!log.has("spark_0"), "spark_0 在 jar 里，不应有警告");
        let s = k.sprites(ember()).expect("应有 rmc_test_a:ember");
        assert_eq!(s.len(), 2);
        assert_eq!(first_pixel(&b, s[0]), RED, "第一张正常");
        assert_eq!(s[1], missing(&b), "第二张是缺失贴图");
    });
}

// mod-particles / 粒子的定义和贴图从 jar 读 /（需求正文）某张贴图找不到时，警告带粒子 id
#[test]
fn jar少贴图的警告带粒子id() {
    modded(concat!(module_path!(), "::jar少贴图的警告带粒子id"), || {
        let dir = Temp::new("missing-id");
        let log = Capture::start();
        bake_one_missing(&dir);
        let l: Vec<String> = log.lines().into_iter().filter(|l| l.contains("spark_1") || l.contains("rmc_test_a:ember")).collect();
        assert!(l.iter().any(|l| l.contains("rmc_test_a:ember")), "贴图 spark_1 找不到的警告里应有粒子 id rmc_test_a:ember，相关的警告：{l:?}");
    });
}

// ================ 放粒子的命令 ================

// mod-particles / 放粒子的命令 / 放模组的粒子
#[test]
fn 放模组的粒子() {
    modded(concat!(module_path!(), "::放模组的粒子"), || {
        let mut fx = mod_fx();
        issue(&mut fx, Cmd::send_particles(ember(), AT, 5, DVec3::ZERO, 0.0));
        let l = all(&fx);
        assert_eq!(l.len(), 5);
        for (id, p) in l {
            assert_eq!(id, ember());
            assert_eq!(p.pos, AT);
            assert_eq!(p.vel, DVec3::ZERO);
        }
    });
}

// mod-particles / 放粒子的命令 / 数量是 0 时速度是给定的
#[test]
fn 数量是0时速度是给定的() {
    modded(concat!(module_path!(), "::数量是0时速度是给定的"), || {
        let mut fx = mod_fx();
        issue(&mut fx, Cmd::send_particles(ember(), AT, 0, DVec3::new(0.0, 2.0, 0.0), 1.0));
        let p = only(&fx);
        assert_eq!(p.vel, DVec3::new(0.0, 2.0, 0.0));
        assert_eq!(p.pos, AT, "位置就是中心");
        // 速度参数是散布 × 速度
        let mut fx = mod_fx();
        issue(&mut fx, Cmd::send_particles(ember(), AT, 0, DVec3::new(1.0, 2.0, -4.0), 0.5));
        assert_eq!(only(&fx).vel, DVec3::new(0.5, 1.0, -2.0));
    });
}

// mod-particles / 放粒子的命令 /（需求正文）数量大于 0：位置是中心加正态随机数 × 散布，速度参数是正态随机数 × 速度
#[test]
fn 数量大于0时位置和速度是正态随机的() {
    modded(concat!(module_path!(), "::数量大于0时位置和速度是正态随机的"), || {
        let mut fx = mod_fx();
        issue(&mut fx, Cmd::send_particles(ember(), AT, 4000, DVec3::new(1.0, 2.0, 0.0), 0.5));
        let l = all(&fx);
        assert_eq!(l.len(), 4000);
        // (平均, 标准差, 一个标准差以内的比例)
        let stat = |f: &dyn Fn(&SpriteParticle) -> f64| {
            let x: Vec<f64> = l.iter().map(|p| f(&p.1)).collect();
            let n = x.len() as f64;
            let mean = x.iter().sum::<f64>() / n;
            let sd = (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
            (mean, sd, x.iter().filter(|v| (*v - mean).abs() < sd).count() as f64 / n)
        };
        let check = |what: &str, want: f64, f: &dyn Fn(&SpriteParticle) -> f64| {
            let (mean, sd, inside) = stat(f);
            assert!(mean.abs() < want * 0.1, "{what} 的平均应约为 0，实际 {mean}");
            assert!((sd / want - 1.0).abs() < 0.1, "{what} 的标准差应约为 {want}，实际 {sd}");
            // 正态是 68%，均匀分布是 58%
            assert!((0.64..0.73).contains(&inside), "{what} 应是正态分布，一个标准差以内的占 {inside}");
        };
        check("x 偏移", 1.0, &|p| p.pos.x - AT.x);
        check("y 偏移", 2.0, &|p| p.pos.y - AT.y);
        check("x 速度", 0.5, &|p| p.vel.x);
        check("y 速度", 0.5, &|p| p.vel.y);
        check("z 速度", 0.5, &|p| p.vel.z);
        assert!(l.iter().all(|p| p.1.pos.z == AT.z), "z 的散布是 0，不应偏");
    });
}

// mod-particles / 放粒子的命令 / 放原版的粒子
#[test]
fn 放原版的粒子() {
    modded(concat!(module_path!(), "::放原版的粒子"), || {
        let mut fx = mod_fx();
        issue(&mut fx, Cmd::send_particles(ident("minecraft:heart"), AT, 3, DVec3::ZERO, 0.0));
        let l = all(&fx);
        assert_eq!(l.len(), 3);
        for (id, p) in l {
            assert_eq!(id, vanilla_id("heart"));
            assert_eq!(p.lifetime, 16);
        }
    });
}

// mod-particles / 放粒子的命令 / 太远的不放
#[test]
fn 太远的不放() {
    modded(concat!(module_path!(), "::太远的不放"), || {
        let mut fx = mod_fx();
        let far = DVec3::new(40.0, 65.0, 0.0);
        issue(&mut fx, Cmd::send_particles(ember(), far, 1, DVec3::ZERO, 0.0));
        issue(&mut fx, Cmd::send_particles(vanilla_id("poof"), far, 1, DVec3::ZERO, 0.0));
        assert_eq!(all(&fx).iter().map(|x| x.0).collect::<Vec<_>>(), [vanilla_id("poof")]);
        // 需求正文：超过 32 格的不放
        for (x, n) in [(31.9, 1), (32.1, 0)] {
            let mut fx = mod_fx();
            issue(&mut fx, Cmd::add_particle(ember(), DVec3::new(x, 65.0, 0.0), DVec3::ZERO));
            assert_eq!(fx.iter().count(), n, "离镜头 {x} 格");
        }
    });
}

/// 放 `id` 两次：没有粒子，只有一条含它的警告；之后别的照样能放。
fn assert_unknown(id: &str) {
    let mut fx = mod_fx();
    let log = Capture::start();
    for _ in 0..2 {
        issue(&mut fx, Cmd::send_particles(ident(id), AT, 1, DVec3::ZERO, 0.0));
    }
    assert_eq!(fx.iter().count(), 0, "{id} 什么都不应放");
    let l: Vec<String> = log.lines().into_iter().filter(|l| l.contains(id)).collect();
    assert_eq!(l.len(), 1, "应只有一条含 {id} 的警告：{l:?}");
    tick(&mut fx);
    issue(&mut fx, Cmd::send_particles(ember(), AT, 1, DVec3::ZERO, 0.0));
    assert_eq!(fx.iter().count(), 1, "游戏照常，别的粒子还能放");
}

// mod-particles / 放粒子的命令 / 不认识的粒子
#[test]
fn 不认识的粒子() {
    modded(concat!(module_path!(), "::不认识的粒子"), || assert_unknown("nomod:nothing"));
}

// mod-particles / 放粒子的命令 /（需求正文）没有样子的，每种只警告一次，什么都不放
#[test]
fn 没有样子的粒子不放() {
    modded(concat!(module_path!(), "::没有样子的粒子不放"), || assert_unknown("rmc_test_p:bare"));
}

// mod-particles / 原版粒子的样子 /（需求正文）引擎没有做的原版粒子按不认识处理
#[test]
fn 没有做的原版粒子按不认识处理() {
    // elder_guardian 是原版有的，D9 没列
    modded(concat!(module_path!(), "::没有做的原版粒子按不认识处理"), || assert_unknown("minecraft:elder_guardian"));
}

// ================ 粒子每刻的变化 ================

// mod-particles / 粒子每刻的变化 / 重力和摩擦
#[test]
fn 重力和摩擦() {
    modded(concat!(module_path!(), "::重力和摩擦"), || {
        let mut fx = mod_fx();
        fx.add(ident("rmc_test_p:drift"), None, AT, DVec3::X, AT);
        let p = only(&fx);
        assert_eq!((p.has_physics, p.gravity, p.friction, p.lifetime, p.vel), (false, 1.0, 0.5, 10, DVec3::X), "前提");
        tick(&mut fx);
        let p = only(&fx);
        near(p.pos - AT, DVec3::new(1.0, -0.04, 0.0), "移动");
        near(p.vel, DVec3::new(0.5, -0.02, 0.0), "速度");
    });
}

// mod-particles / 粒子每刻的变化 / 到寿命消失
#[test]
fn 到寿命消失() {
    modded(concat!(module_path!(), "::到寿命消失"), || {
        let mut fx = mod_fx();
        fx.add(ident("rmc_test_p:short"), None, AT, DVec3::ZERO, AT);
        assert_eq!(only(&fx).lifetime, 5, "前提");
        for n in 1..=5 {
            tick(&mut fx);
            assert_eq!(fx.iter().count(), 1, "走 {n} 刻时应还在");
        }
        tick(&mut fx);
        assert_eq!(fx.iter().count(), 0, "第 6 刻应没了");
    });
}

// mod-particles / 粒子每刻的变化 / 按年龄换图（查画出来的贴图层；编的贴图第 i 张是第 i 层）
#[test]
fn 按年龄换图() {
    modded(concat!(module_path!(), "::按年龄换图"), || {
        let mut fx = mod_fx();
        fx.add(ident("rmc_test_p:aged"), None, AT, DVec3::ZERO, AT);
        let mut seen = Vec::new();
        for age in 0..=10 {
            let p = only(&fx);
            assert_eq!(p.age, age);
            let mut v = crate::blockitem::Verts::default();
            fx.emit(&mut v, &ahead(), AT, 0.0, glam::Quat::IDENTITY, |_| [1.0, 0.0]);
            let layers: HashSet<u32> = v.solid.iter().chain(&v.glass).map(|v| v.info[1]).collect();
            assert_eq!(layers.len(), 1, "一个粒子只用一张图");
            let layer = *layers.iter().next().unwrap();
            assert_eq!(layer as i32, age * 2 / 10, "第 {age} 刻");
            assert_eq!(p.sprite_index(3), layer as usize);
            seen.push(layer);
            tick(&mut fx);
        }
        assert_eq!([seen[0], seen[5], seen[10]], [0, 1, 2]);
    });
}

// mod-particles / 粒子每刻的变化 / 落在地上（带一点水平速度，顺带查需求正文的“落地时水平速度再乘 0.7”）
#[test]
fn 落在地上() {
    modded(concat!(module_path!(), "::落在地上"), || {
        let mut fx = mod_fx();
        fx.add(ident("rmc_test_p:faller"), None, DVec3::new(0.5, 64.5, 0.5), DVec3::new(0.1, 0.0, 0.0), AT);
        let p = only(&fx);
        assert_eq!((p.has_physics, p.gravity, p.friction, p.lifetime), (true, 1.0, 0.98, 100), "前提");
        let mut landed = 0;
        for n in 1..=40 {
            let before = only(&fx).vel.x;
            tick(&mut fx);
            let p = only(&fx);
            assert!(p.pos.y >= 64.0 - 1e-6, "第 {n} 刻穿进石头了：{}", p.pos);
            let k = if p.on_ground { 0.98 * 0.7 } else { 0.98 };
            assert!((p.vel.x - before * k).abs() < 1e-6, "第 {n} 刻水平速度应是 {before} × {k}，实际 {}", p.vel.x);
            landed += p.on_ground as i32;
        }
        assert!(landed > 0, "应落过地");
        let p = only(&fx);
        assert!((p.pos.y - 64.0).abs() < 1e-6, "应停在石头顶面 64，实际 {}", p.pos.y);
    });
}

// mod-particles / 粒子每刻的变化 /（需求正文）模组能换掉每刻的逻辑和大小随年龄的变化
#[test]
fn 换掉每刻的逻辑和大小() {
    modded(concat!(module_path!(), "::换掉每刻的逻辑和大小"), || {
        let (riser, short) = (ident("rmc_test_p:riser"), ident("rmc_test_p:short"));
        let mut fx = mod_fx();
        fx.add(riser, None, AT, DVec3::ZERO, AT);
        // 画出来的方片有多宽（大小是边长的一半）
        let width = |fx: &Particles| {
            let mut v = crate::blockitem::Verts::default();
            fx.emit(&mut v, &ahead(), AT, 0.0, glam::Quat::IDENTITY, |_| [1.0, 0.0]);
            // riser 是第一个放的，前 6 个顶点是它的
            let x: Vec<f32> = v.solid[..6].iter().map(|v| v.pos[0]).collect();
            x.iter().fold(f32::MIN, |a, &b| a.max(b)) - x.iter().fold(f32::MAX, |a, &b| a.min(b))
        };
        assert!((width(&fx) - 0.5).abs() < 1e-5, "第 0 刻大小 0.25，实际宽 {}", width(&fx));
        tick(&mut fx);
        let l = all(&fx);
        assert_eq!(l.iter().map(|x| x.0).collect::<Vec<_>>(), [riser, short], "应冒出一个 short");
        near(l[0].1.pos, AT + DVec3::Y, "只走自己的逻辑：往上 1 格");
        near(l[1].1.pos, AT + DVec3::Y, "冒出来的粒子的位置");
        assert!((width(&fx) - 1.0).abs() < 1e-5, "第 1 刻大小 0.5，实际宽 {}", width(&fx));
    });
}

// mod-particles / 粒子每刻的变化 / 数量有上限
#[test]
fn 数量有上限() {
    modded(concat!(module_path!(), "::数量有上限"), || {
        assert_eq!(MAX, 16384);
        let mut fx = mod_fx();
        let x = |i: usize| i as f64 / 1024.0;
        for i in 0..20000 {
            fx.add(ember(), None, AT + DVec3::X * x(i), DVec3::ZERO, AT);
        }
        let l = all(&fx);
        assert_eq!(l.len(), 16384);
        for (k, (_, p)) in l.iter().enumerate() {
            assert_eq!(p.pos.x, x(20000 - 16384 + k), "留下的应是后放的 16384 个");
        }
        // 一条命令放 20000 个也一样
        let mut fx = mod_fx();
        issue(&mut fx, Cmd::send_particles(ember(), AT, 20000, DVec3::ZERO, 0.0));
        assert_eq!(fx.iter().count(), 16384);
    });
}

// ================ 原版粒子的样子 ================

// mod-particles / 原版粒子的样子 / 音爆（16 张图是编的；原版的定义确实有 16 张在 jar列出的都能放 里查）
#[test]
fn 音爆() {
    let mut fx = vanilla_fx(16);
    let Cmd::Particles(c) = Cmd::send_particles(ident("minecraft:sonic_boom"), AT, 0, DVec3::new(0.0, 2.0, 0.0), 1.0) else { unreachable!() };
    fx.put(&c, AT);
    let mut used = HashSet::new();
    for age in 0..=16 {
        let p = only(&fx);
        assert_eq!((p.age, p.lifetime), (age, 16));
        assert_eq!(look("sonic_boom").quad_size(&p, 0.5), 1.5, "大小");
        assert_eq!(look("sonic_boom").light(&p, 0.5, [0.0, 0.0]), [1.0, 1.0], "应全亮");
        assert_eq!((p.pos, p.old), (AT, AT), "不应移动");
        assert_eq!(p.sprite_index(16) as i32, age * 15 / 16, "第 {age} 刻的图");
        used.insert(p.sprite_index(16));
        tick(&mut fx);
    }
    assert_eq!(used.len(), 16, "16 张图都应用到");
    assert_eq!(fx.iter().count(), 0, "第 17 刻应没了");
}

// mod-particles / 原版粒子的样子 / 带颜色的效果粒子
#[test]
fn 带颜色的效果粒子() {
    let mut fx = vanilla_fx(8);
    let Cmd::Particles(c) = Cmd::send_particles(vanilla_id("entity_effect"), AT, 1, DVec3::ZERO, 0.0) else { unreachable!() };
    for _ in 0..600 {
        fx.put(&c.color(0xAA0000), AT);
    }
    let l: Vec<SpriteParticle> = all(&fx).into_iter().map(|x| x.1).collect();
    assert_eq!(l.len(), 600);
    for p in &l {
        assert!((p.color[0] - 170.0 / 255.0).abs() < 1e-6 && p.color[1] == 0.0 && p.color[2] == 0.0, "颜色 {:?}", p.color);
    }
    spread(&l, "寿命", 8.0, 40.0, |p| p.lifetime as f64);
    // SpellParticle：速度参数 x、z 都是 0 时水平速度再乘 0.1，竖直乘 0.2；重力 −0.1、摩擦 0.96、不碰撞、半透明
    spread(&l, "大小", 0.075, 0.15, |p| p.quad_size as f64);
    within(&l, "x 速度", -0.018, 0.018, |p| p.vel.x);
    within(&l, "y 速度", -0.016, 0.056, |p| p.vel.y);
    within(&l, "z 速度", -0.018, 0.018, |p| p.vel.z);
    assert!(l.iter().all(|p| (p.gravity, p.friction, p.has_physics, p.translucent) == (-0.1, 0.96, false, true)));
}

// mod-particles / 原版粒子的样子 / 大爆炸冒出一串爆炸
#[test]
fn 大爆炸冒出一串爆炸() {
    let mut fx = vanilla_fx(16);
    fx.add(vanilla_id("explosion_emitter"), None, AT, DVec3::ZERO, AT);
    let mut total = 0;
    for n in 0..8 {
        tick(&mut fx);
        // 这一刻冒出来的下一刻才开始走，年龄是 0
        let new: Vec<SpriteParticle> = all(&fx).into_iter().filter(|(id, p)| *id == vanilla_id("explosion") && p.age == 0).map(|x| x.1).collect();
        total += new.len();
        for p in new {
            assert!((p.pos - AT).abs().max_element() <= 4.0, "应在中心 4 格以内：{}", p.pos);
            // HugeExplosionSeedParticle：第 n 刻冒的速度参数是 n / 8，HugeExplosionParticle 的大小是 2 × (1 − 它 / 2)
            let want = 2.0 * (1.0 - n as f32 / 8.0 * 0.5);
            assert!((p.quad_size - want).abs() < 1e-6, "第 {n} 刻冒的大小应是 {want}，实际 {}", p.quad_size);
        }
    }
    assert_eq!(total, 48, "8 刻一共应冒 48 个");
    assert!(all(&fx).iter().all(|x| x.0 == vanilla_id("explosion")), "走完 8 刻爆炸源应没了");
}

// mod-particles / 原版粒子的样子 / 列出的都能放
#[test]
fn jar列出的都能放() {
    modded(concat!(module_path!(), "::jar列出的都能放"), || {
        let dir = Temp::new("all");
        let log = Capture::start();
        let (k, b) = bake(&dir, &[]);
        let missing = missing(&b);
        for name in D9 {
            let s = k.sprites(vanilla_id(name)).unwrap_or_else(|| panic!("没有做 {name}"));
            if name != "explosion_emitter" {
                assert!(!s.is_empty(), "{name} 应有至少一张图");
                assert!(!s.contains(&missing), "{name} 的图不应是缺失贴图");
            }
        }
        assert_eq!(k.sprites(vanilla_id("sonic_boom")).unwrap().len(), 16, "原版的音爆有 16 张图");
        let mut fx = Particles::with_kinds(k);
        for name in D9 {
            let id = vanilla_id(name);
            issue(&mut fx, Cmd::send_particles(id, AT, 1, DVec3::ZERO, 0.0));
            assert_eq!(fx.iter().filter(|x| x.0 == id).count(), 1, "{name} 应放得出来");
        }
        tick(&mut fx);
        let left: HashSet<Identifier> = fx.iter().map(|x| x.0).collect();
        for name in D9 {
            assert!(left.contains(&vanilla_id(name)), "{name} 走 1 刻应还在");
            // 带引号或空白收尾地找，免得 flame 认到 small_flame 上；id 都带 minecraft: 前缀，前面不会混
            let id = format!("minecraft:{name}");
            let hit = |l: &String| l.match_indices(&id).any(|(i, _)| !l[i + id.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '/'));
            let bad: Vec<String> = log.lines().into_iter().filter(|l| l.contains("粒子") && hit(l)).collect();
            assert!(bad.is_empty(), "{name} 不应有警告：{bad:?}");
        }
    });
}

// 下面几个：mod-particles / 原版粒子的样子 /（需求正文）数值照原版的粒子类，随机的部分落在原版的范围里。
// `SingleQuadParticle` 的大小是 0.1～0.2；带速度的构造函数给的随机速度长 0.06～0.18，竖直再加 0.1。

// mod-particles / 原版粒子的样子 /（需求正文）heart：HeartParticle
#[test]
fn 爱心的数值() {
    let l = sample("heart", DVec3::new(3.0, 3.0, 3.0));
    assert!(l.iter().all(|p| p.lifetime == 16 && p.friction == 0.86 && p.gravity == 0.0 && !p.has_physics && p.speed_up_when_y_motion_is_blocked));
    assert!(l.iter().all(|p| p.color == [1.0; 3] && p.pos == AT));
    spread(&l, "大小", 0.15, 0.3, |p| p.quad_size as f64);
    // 速度参数不用：随机速度 × 0.01，竖直加 0.1
    within(&l, "x 速度", -0.0018, 0.0018, |p| p.vel.x);
    within(&l, "y 速度", 0.0992, 0.1028, |p| p.vel.y);
    within(&l, "z 速度", -0.0018, 0.0018, |p| p.vel.z);
    // getQuadSize：(年龄 + a) / 寿命 × 32，封顶 1，再乘大小
    let p = &l[0];
    assert_eq!(look("heart").quad_size(p, 0.0), 0.0);
    assert!((look("heart").quad_size(p, 0.25) - p.quad_size * 0.5).abs() < 1e-6);
    assert!((look("heart").quad_size(p, 1.0) - p.quad_size).abs() < 1e-6);
}

// mod-particles / 原版粒子的样子 /（需求正文）smoke、large_smoke：BaseAshSmokeParticle
#[test]
fn 烟的数值() {
    // 速度：随机速度 × 0.1 加速度参数
    for (name, scale) in [("smoke", 1.0), ("large_smoke", 2.5)] {
        let l = sample(name, DVec3::new(0.5, 1.0, -0.5));
        assert!(l.iter().all(|p| p.friction == 0.96 && p.gravity == -0.1 && p.has_physics && p.speed_up_when_y_motion_is_blocked), "{name}");
        assert!(l.iter().all(|p| p.sprite == Sprite::FromAge), "{name} 按年龄换图");
        // (int)(8 / (0.2～1.0) × scale)
        spread(&l, "寿命", 8.0 * scale, 40.0 * scale, |p| p.lifetime as f64);
        spread(&l, "大小", 0.075 * scale, 0.15 * scale, |p| p.quad_size as f64);
        grey(&l, 0.0, 0.3);
        within(&l, "x 速度", 0.482, 0.518, |p| p.vel.x);
        within(&l, "y 速度", 0.992, 1.028, |p| p.vel.y);
        within(&l, "z 速度", -0.518, -0.482, |p| p.vel.z);
    }
}

/// 寿命 12～44 刻、摩擦 0.96、速度是速度参数加随机速度 × 0.01、位置离中心 0.05 以内（`RisingParticle`）。
#[track_caller]
fn assert_rising(l: &[SpriteParticle], vel: DVec3) {
    spread(l, "寿命", 12.0, 44.0, |p| p.lifetime as f64);
    assert!(l.iter().all(|p| p.friction == 0.96 && p.gravity == 0.0));
    for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
        within(l, &format!("{axis} 位置"), -0.05, 0.05, |p| p.pos[i] - AT[i]);
        within(l, &format!("{axis} 速度"), -0.0018, 0.0028, |p| p.vel[i] - vel[i]);
    }
}

// mod-particles / 原版粒子的样子 /（需求正文）flame、soul 刚出来时的位置：RisingParticle 的构造函数把 x、y、z 各加上
// (r − r) × 0.05，但没有挪碰撞箱；第一次 move 又从碰撞箱取位置，所以走一刻以后正好在中心 + 速度。
#[test]
fn 火焰和灵魂刚出来时位置随机偏一点() {
    for name in ["flame", "soul"] {
        let vel = DVec3::new(0.0, 0.5, -0.25);
        let l = sample(name, vel);
        for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
            spread(&l, &format!("{name} 刚出来时的 {axis} 位置"), -0.05, 0.05, |p| p.pos[i] - AT[i]);
        }
        let mut fx = vanilla_fx(1);
        fx.add(vanilla_id(name), None, AT, vel, AT);
        let v = only(&fx).vel;
        tick(&mut fx);
        near(only(&fx).pos, AT + v, "走一刻以后的位置");
    }
}

// mod-particles / 原版粒子的样子 /（需求正文）flame：FlameParticle
#[test]
fn 火焰的数值() {
    let vel = DVec3::new(0.0, 0.5, -0.25);
    let l = sample("flame", vel);
    assert_rising(&l, vel);
    spread(&l, "大小", 0.1, 0.2, |p| p.quad_size as f64);
    assert!(l.iter().all(|p| p.color == [1.0; 3]));
    // getQuadSize：大小 × (1 − s² / 2)，s 是 (年龄 + a) / 寿命
    let mut p = l[0].clone();
    (p.age, p.lifetime) = (10, 20);
    assert!((look("flame").quad_size(&p, 0.0) - p.quad_size * 0.875).abs() < 1e-6);
    // move 是直接挪，不管方块：往石头里走也不停
    let mut fx = vanilla_fx(1);
    fx.add(vanilla_id("flame"), None, DVec3::new(0.5, 64.2, 0.5), DVec3::new(0.0, -1.0, 0.0), AT);
    tick(&mut fx);
    assert!(only(&fx).pos.y < 63.3, "火焰不碰撞，应穿进石头：{}", only(&fx).pos);
}

// mod-particles / 原版粒子的样子 /（需求正文）soul：EmissiveRisingParticle
#[test]
fn 灵魂的数值() {
    let vel = DVec3::new(0.0, 0.5, -0.25);
    let l = sample("soul", vel);
    assert_rising(&l, vel);
    spread(&l, "大小", 0.15, 0.3, |p| p.quad_size as f64);
    assert!(l.iter().all(|p| p.sprite == Sprite::FromAge && p.translucent && p.alpha == 1.0));
    // soul 用世界的亮度，不发光
    assert_eq!(look("soul").light(&l[0], 0.0, [0.4, 0.2]), [0.4, 0.2]);
}

// mod-particles / 原版粒子的样子 /（需求正文）poof：ExplodeParticle
#[test]
fn 噗的数值() {
    let vel = DVec3::new(0.5, 1.0, -0.5);
    let l = sample("poof", vel);
    // (int)(16 / (0.2～1.0)) + 2
    spread(&l, "寿命", 18.0, 82.0, |p| p.lifetime as f64);
    assert!(l.iter().all(|p| p.gravity == -0.1 && p.friction == 0.9 && p.has_physics && p.sprite == Sprite::FromAge));
    grey(&l, 0.7, 1.0);
    // 0.1 × (r × r × 6 + 1)
    spread(&l, "大小", 0.1, 0.7, |p| p.quad_size as f64);
    for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
        spread(&l, &format!("{axis} 速度"), -0.05, 0.05, |p| p.vel[i] - vel[i]);
    }
}

// mod-particles / 原版粒子的样子 /（需求正文）cloud：PlayerCloudParticle
#[test]
fn 云的数值() {
    let l = sample("cloud", DVec3::new(0.5, 1.0, -0.5));
    // (int)((int)(8 / (0.3～1.1)) × 2.5)
    spread(&l, "寿命", 17.0, 65.0, |p| p.lifetime as f64);
    assert!(l.iter().all(|p| p.friction == 0.96 && p.gravity == 0.0 && !p.has_physics && p.translucent && p.sprite == Sprite::FromAge));
    grey(&l, 0.7, 1.0);
    spread(&l, "大小", 0.1875, 0.375, |p| p.quad_size as f64);
    within(&l, "x 速度", 0.482, 0.518, |p| p.vel.x);
    within(&l, "y 速度", 0.992, 1.028, |p| p.vel.y);
    within(&l, "z 速度", -0.518, -0.482, |p| p.vel.z);
}

// mod-particles / 原版粒子的样子 /（需求正文）crit：CritParticle（构造函数最后就走了一刻）
#[test]
fn 暴击的数值() {
    let l = sample("crit", DVec3::new(1.0, 0.0, 0.0));
    // (int)(6 / (0.6～1.4))
    spread(&l, "寿命", 4.0, 10.0, |p| p.lifetime as f64);
    assert!(l.iter().all(|p| p.age == 1), "放出来时已经走过一刻");
    assert!(l.iter().all(|p| p.friction == 0.7 && p.gravity == 0.5 && !p.has_physics));
    spread(&l, "大小", 0.075, 0.15, |p| p.quad_size as f64);
    // 颜色 0.6～0.9 的灰，走一刻绿 × 0.96、蓝 × 0.9
    spread(&l, "红", 0.6, 0.9, |p| p.color[0] as f64);
    for p in &l {
        let [r, g, b] = p.color;
        assert!((g - r * 0.96).abs() < 1e-5 && (b - r * 0.9).abs() < 1e-5, "颜色 {:?}", p.color);
    }
    // 速度：随机速度 × 0.1 + 速度参数 × 0.4，走一刻竖直减 0.02，再乘摩擦 0.7
    within(&l, "x 位置", 0.382, 0.418, |p| p.pos.x - AT.x);
    within(&l, "x 速度", 0.382 * 0.7, 0.418 * 0.7, |p| p.vel.x);
    within(&l, "y 速度", -0.028 * 0.7, 0.008 * 0.7, |p| p.vel.y);
    within(&l, "z 速度", -0.018 * 0.7, 0.018 * 0.7, |p| p.vel.z);
}

// mod-particles / 原版粒子的样子 /（需求正文）explosion：HugeExplosionParticle
#[test]
fn 爆炸的数值() {
    for (size, want) in [(0.0, 2.0), (1.0, 1.0)] {
        let l = sample("explosion", DVec3::new(size, 0.0, 0.0));
        assert!(l.iter().all(|p| (p.quad_size - want).abs() < 1e-6), "速度参数 x = {size} 时大小应是 {want}");
        spread(&l, "寿命", 6.0, 9.0, |p| p.lifetime as f64);
        grey(&l, 0.4, 1.0);
        assert!(l.iter().all(|p| p.sprite == Sprite::FromAge));
        assert_eq!(look("explosion").light(&l[0], 0.0, [0.0, 0.0]), [1.0, 1.0], "应全亮");
    }
    let mut fx = vanilla_fx(16);
    fx.add(vanilla_id("explosion"), None, AT, DVec3::ZERO, AT);
    for _ in 0..3 {
        tick(&mut fx);
        assert_eq!(only(&fx).pos, AT, "爆炸不移动");
    }
}
