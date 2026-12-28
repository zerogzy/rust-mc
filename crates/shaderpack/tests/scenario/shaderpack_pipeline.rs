//! 能力 shaderpack-pipeline 里不用显卡的场景测试（openspec/changes/shaderpack-pipeline/specs/shaderpack-pipeline/spec.md）。
//! 小光影包在内存里造，测的是 `shaderpack::plan` 给出的规划。
//! 规格没写细的地方，对照值来自 Iris 82c5f0ad 的 CompositeRenderer、FinalPassRenderer、ClearPassCreator、ProgramId。

use shaderpack::plan::{Clear, Flipped, FramePlan, Geometry, Pass, Write, plan};
use shaderpack::{Env, Outcome, Pack, Source, Translated, translate};
use std::collections::BTreeMap;

const SCREEN: [u32; 2] = [1920, 1080];

const VSH: &str = "#version 330 compatibility
varying vec2 uv;
void main() {
    gl_Position = ftransform();
    uv = gl_MultiTexCoord0.xy;
}
";

/// 少一个右括号，预处理能过，解析不能过。
const BROKEN: &str = "#version 330 compatibility
varying vec2 uv;
void main() {
    gl_FragData[0] = vec4(uv, 0.0, 1.0;
}
";

const COMPUTE: &str = "#version 430 compatibility
layout(local_size_x = 8, local_size_y = 8) in;
layout(rgba16f) uniform image2D colorimg0;
layout(binding = 0) uniform atomic_uint hits;
void main() { imageStore(colorimg0, ivec2(0), vec4(atomicCounter(hits))); }
";

// ───────────────────────── 造包 ─────────────────────────

/// 片元着色器：采样 `reads` 里的每个 colortex，把结果写到 `writes` 里的每个目标；`extra` 是另外的声明。
fn frag(reads: &[u32], writes: &[u32], extra: &str) -> String {
    let join = |list: Vec<String>, sep: &str| list.join(sep);
    let targets = join(writes.iter().map(u32::to_string).collect(), ",");
    let samplers = join(reads.iter().map(|n| format!("uniform sampler2D colortex{n};\n")).collect(), "");
    let sum = join(reads.iter().map(|n| format!(" + texture2D(colortex{n}, uv)")).collect(), "");
    let out = join((0..writes.len()).map(|i| format!("    gl_FragData[{i}] = c;\n")).collect(), "");
    format!(
        "#version 330 compatibility\n/* RENDERTARGETS:{targets} */\n{extra}\nvarying vec2 uv;\n{samplers}void main() {{\n    vec4 c = vec4(uv, 0.0, 1.0){sum};\n{out}}}\n"
    )
}

/// 包的文件，一个一个往里加。
#[derive(Default)]
struct Files(Vec<(String, String)>);

impl Files {
    fn file(mut self, path: &str, text: &str) -> Files {
        self.0.push((path.into(), text.into()));
        self
    }

    /// 一个光栅程序：公用的顶点着色器加给的片元着色器。
    fn program(self, name: &str, fsh: &str) -> Files {
        self.file(&format!("{name}.vsh"), VSH).file(&format!("{name}.fsh"), fsh)
    }

    fn props(self, text: &str) -> Files {
        self.file("shaders.properties", text)
    }

    #[track_caller]
    fn build(self) -> Built {
        let source = Source::from_files("t", self.0);
        let pack = Pack::load(&source, &BTreeMap::new(), &Env::default()).unwrap_or_else(|e| panic!("包应该读得进：{e}"));
        let translated = translate(&pack);
        Built { pack, translated }
    }

    /// 规划，要求成功。
    #[track_caller]
    fn plan(self) -> FramePlan {
        let b = self.build();
        b.plan(SCREEN).unwrap_or_else(|e| panic!("应该规划得出：{e}"))
    }
}

struct Built {
    pack: Pack,
    translated: Translated,
}

impl Built {
    fn plan(&self, screen: [u32; 2]) -> shaderpack::Result<FramePlan> {
        plan(&self.pack, &self.pack.sets[""], &self.translated, screen)
    }

    /// 程序翻译失败的原因；翻译得过就说明测试的包造错了。
    #[track_caller]
    fn error(&self, path: &str) -> &str {
        match &self.translated.programs[path] {
            Outcome::Error(e) => e,
            o => panic!("{path} 应该翻译失败：{o:?}"),
        }
    }

    #[track_caller]
    fn assert_ok(&self, path: &str) {
        let o = &self.translated.programs[path];
        assert!(matches!(o, Outcome::Ok(_)), "{path} 应该翻译得过：{o:?}");
    }
}

fn names(passes: &[Pass]) -> Vec<&str> {
    passes.iter().map(|p| p.program.as_str()).collect()
}

fn w(target: u32, alt: bool) -> Write {
    Write { target, alt }
}

// ───────────────────────── 按规划走几帧 ─────────────────────────

/// 照规划模拟目标里的内容：每张图只记最后写它的是谁。
struct Sim<'a> {
    plan: &'a FramePlan,
    /// （目标，是不是副的）→ 内容
    images: BTreeMap<(u32, bool), String>,
}

impl<'a> Sim<'a> {
    fn new(plan: &'a FramePlan) -> Sim<'a> {
        let images = plan.targets.keys().flat_map(|n| [((*n, false), "刚建好".to_string()), ((*n, true), "刚建好".to_string())]).collect();
        Sim { plan, images }
    }

    /// 跑一帧，返回每个全屏程序（含 `final`）读 `target` 时看到的内容。
    fn frame(&mut self, number: u32, target: u32) -> Vec<(String, String)> {
        for (n, t) in &self.plan.targets {
            if t.clear.is_some() {
                self.images.insert((*n, false), "清除".into());
                self.images.insert((*n, true), "清除".into());
            }
        }
        let p = self.plan;
        let mut seen = Vec::new();
        for pass in [&p.begin, &p.prepare, &p.deferred, &p.composite].into_iter().flatten().chain(&p.last) {
            seen.push((pass.program.clone(), self.images[&(target, pass.reads.contains(&target))].clone()));
            for w in &pass.writes {
                self.images.insert((w.target, w.alt), format!("第 {number} 帧 {}", pass.program));
            }
        }
        for n in &p.swaps {
            let alt = self.images[&(*n, true)].clone();
            self.images.insert((*n, false), alt);
        }
        seen
    }
}

// ───────────────────────── 阶段和渲染目标 ─────────────────────────

/// 场景：全屏阶段来回交换。
#[test]
fn neighbouring_passes_swap_the_two_images() {
    let rw = frag(&[3], &[3], "");
    // 编号有空档，10 排在 2 后面
    let p = Files::default()
        .program("composite", &rw)
        .program("composite2", &rw)
        .program("composite10", &rw)
        .program("final", &frag(&[3], &[0], ""))
        .plan();

    assert_eq!(names(&p.composite), ["composite", "composite2", "composite10"]);
    // 第一个读主的、写副的，之后轮流
    assert_eq!(p.composite.iter().map(|c| c.reads.contains(&3)).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(p.composite.iter().map(|c| c.writes.clone()).collect::<Vec<_>>(), [vec![w(3, true)], vec![w(3, false)], vec![w(3, true)]]);
    for pair in p.composite.windows(2) {
        assert_eq!(pair[1].reads.contains(&3), pair[0].writes[0].alt, "{} 要读 {} 写的那一张", pair[1].program, pair[0].program);
        assert_ne!(pair[1].reads.contains(&3), pair[1].writes[0].alt, "{} 不能写正在读的那一张", pair[1].program);
    }
    // final 读最后写的那一张，自己写屏幕
    let last = p.last.as_ref().expect("有 final");
    assert_eq!(last.reads, Flipped::from([3]));
    assert!(last.writes.is_empty());
}

/// 场景：全屏阶段来回交换。隔着阶段也接着上一个阶段的状态。
#[test]
fn swapping_carries_over_between_stages() {
    let rw = frag(&[3], &[3], "");
    let p = Files::default().program("prepare", &rw).program("deferred", &rw).program("composite", &rw).program("final", &frag(&[3], &[0], "")).plan();
    let seen = Sim::new(&p).frame(1, 3);
    let seen: Vec<(&str, &str)> = seen.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(seen, [("prepare", "清除"), ("deferred", "第 1 帧 prepare"), ("composite", "第 1 帧 deferred"), ("final", "第 1 帧 composite")]);
}

/// 场景：不清除的目标留到下一帧。翻过一次的帧末抄回，清除的不抄。
#[test]
fn kept_target_flipped_once_is_copied_back() {
    let p = Files::default()
        .program("composite", &frag(&[4, 5], &[4, 5], "const bool colortex4Clear = false;"))
        .program("final", &frag(&[4, 5], &[0], ""))
        .plan();
    assert_eq!(p.targets[&4].clear, None);
    assert!(p.targets[&5].clear.is_some());
    // 4 和 5 都翻过一次，只抄不清除的 4
    assert_eq!(p.last.as_ref().unwrap().reads, Flipped::from([4, 5]));
    assert_eq!(p.swaps, [4]);

    let mut sim = Sim::new(&p);
    sim.frame(1, 4);
    assert_eq!(sim.frame(2, 4)[0], ("composite".into(), "第 1 帧 composite".into()));
    assert_eq!(sim.frame(3, 4)[0], ("composite".into(), "第 2 帧 composite".into()));
    // 清除的那个每帧从头来
    assert_eq!(sim.frame(4, 5)[0], ("composite".into(), "清除".into()));
}

/// 场景：不清除的目标留到下一帧。翻了两次，最后写的就在主的那一张，不用抄。
#[test]
fn kept_target_flipped_twice_needs_no_copy() {
    let rw = frag(&[4], &[4], "const bool colortex4Clear = false;");
    let p = Files::default().program("composite", &rw).program("composite1", &rw).program("final", &frag(&[4], &[0], "")).plan();
    assert_eq!(p.targets[&4].clear, None);
    assert!(!p.last.as_ref().unwrap().reads.contains(&4));
    assert!(p.swaps.is_empty());

    let mut sim = Sim::new(&p);
    sim.frame(1, 4);
    assert_eq!(sim.frame(2, 4)[0], ("composite".into(), "第 1 帧 composite1".into()));
}

/// 场景：不清除的目标留到下一帧。清除的颜色：包写了用包的，没写用 Iris 的默认值；不清除的刚建好时也用它。
#[test]
fn default_clear_colors() {
    let consts = "const vec4 colortex3ClearColor = vec4(0.25, 0.5, 0.75, 1.0);\nconst bool colortex4Clear = false;";
    let p = Files::default().program("composite", &frag(&[], &[0, 1, 2, 3, 4], consts)).program("final", &frag(&[0], &[0], "")).plan();
    let zero = Clear::Color([0.0; 4]);
    assert_eq!(p.targets[&0].clear, Some(Clear::Fog));
    assert_eq!(p.targets[&1].clear, Some(Clear::Color([1.0; 4])));
    assert_eq!(p.targets[&2].clear, Some(zero));
    assert_eq!(p.targets[&3].clear, Some(Clear::Color([0.25, 0.5, 0.75, 1.0])));
    assert_eq!(p.targets[&4].clear, None);
    // ClearPassCreator 的 fullClear：不清除的也用同一套颜色
    assert_eq!([0, 1, 2, 4].map(|n| p.targets[&n].first), [Clear::Fog, Clear::Color([1.0; 4]), zero, zero]);
}

/// 场景：一个程序写尺寸不同的目标。
#[test]
fn different_target_sizes_in_one_pass_are_an_error() {
    let files = |size: &str| {
        Files::default()
            .program("composite", &frag(&[], &[0], ""))
            .program("composite1", &frag(&[], &[0, 5], ""))
            .program("final", &frag(&[0], &[0], ""))
            .props(size)
            .build()
    };
    let e = files("size.buffer.colortex5 = 0.5 0.5\n").plan(SCREEN).expect_err("尺寸不一样，要报错").0;
    for part in ["composite1", "colortex0", "colortex5"] {
        assert!(e.contains(part), "错误里要有 {part}：{e}");
    }

    // 比的是实际的像素数：写死的尺寸和屏幕一样大时可以，屏幕变了就不行
    let b = files("size.buffer.colortex5 = 1920 1080\n");
    assert!(b.plan(SCREEN).is_ok());
    assert!(b.plan([1280, 720]).is_err());
}

/// 场景：一个程序写尺寸不同的目标。要写的目标以 `RENDERTARGETS` 为准，着色器里没给值的也算（CompositeRenderer 按 getDrawBuffers 检查）。
#[test]
fn size_check_covers_declared_but_unassigned_targets() {
    let fsh = "#version 330 compatibility\n/* RENDERTARGETS:0,5 */\nvarying vec2 uv;\nvoid main() { gl_FragData[0] = vec4(uv, 0.0, 1.0); }\n";
    let b = Files::default().program("composite", fsh).program("final", &frag(&[0], &[0], "")).props("size.buffer.colortex5 = 0.5 0.5\n").build();
    b.assert_ok("composite");
    let e = b.plan(SCREEN).expect_err("尺寸不一样，要报错").0;
    assert!(e.contains("composite") && e.contains("colortex5"), "{e}");
}

/// 几何体写的是正在读的那一张：不透明的接着 `prepare` 之后的状态，半透明的接着 `deferred` 之后的。
#[test]
fn geometry_follows_the_flips() {
    let p = Files::default()
        .program("prepare", &frag(&[], &[1, 2], ""))
        .program("gbuffers_terrain", &frag(&[], &[1, 2, 3], ""))
        .program("deferred", &frag(&[1, 2, 3], &[2, 3], ""))
        .program("gbuffers_water", &frag(&[], &[1, 2, 3], ""))
        .program("composite", &frag(&[1, 2, 3], &[0], ""))
        .program("final", &frag(&[0], &[0], ""))
        .plan();
    assert_eq!(p.opaque, Flipped::from([1, 2]));
    // deferred 把 2 翻回主的，把 3 翻到副的
    assert_eq!(p.translucent, Flipped::from([1, 3]));
    assert_eq!(p.flips(Geometry::TerrainSolid), &p.opaque);
    assert_eq!(p.flips(Geometry::Water), &p.translucent);
    // 几何体画的就是接下来的全屏程序读的
    assert_eq!(p.deferred[0].reads, p.opaque);
    assert_eq!(p.composite[0].reads, p.translucent);
}

/// 实体、粒子在 deferred 之前还是之后，照包的声明；选中框和裂纹总在之前，包要给它们打光。
#[test]
fn packs_choose_what_is_drawn_after_deferred() {
    use Geometry::*;
    let late = |props: &str, deferred: bool| {
        let f = Files::default().program("final", &frag(&[0], &[0], "")).props(props);
        let p = if deferred { f.program("deferred", &frag(&[1], &[1], "")) } else { f }.plan();
        for g in Geometry::ALL {
            assert_eq!(p.flips(g), if p.late.contains(&g) { &p.translucent } else { &p.opaque }, "{g:?}");
        }
        for g in [Line, DamagedBlock, Entities, Block, TerrainSolid, TerrainCutout, Hand] {
            assert!(!p.late.contains(&g), "{g:?}");
        }
        assert!([Water, HandWater, Clouds, Weather].iter().all(|g| p.late.contains(g)));
        [EntitiesTranslucent, BlockTranslucent, Particles, ParticlesTranslucent].map(|g| p.late.contains(&g))
    };
    // 依次是：半透明的实体、半透明的方块实体、粒子、半透明的粒子
    assert_eq!(late("", true), [false, false, true, true]);
    assert_eq!(late("", false), [false, false, false, true]);
    assert_eq!(late("separateEntityDraws = true\n", true), [true, true, false, true]);
    assert_eq!(late("particles.before.deferred = true\n", true), [false; 4]);
    assert_eq!(late("particles.ordering = mixed\n", true), [false, false, false, true]);
    assert_eq!(late("particles.ordering = after\n", false), [false, false, true, true]);
}

/// `flip.<程序>.<缓冲> = false`：写了也不交换。
#[test]
fn explicit_flip_false_does_not_swap() {
    let rw = frag(&[3, 4], &[3, 4], "");
    let p = Files::default()
        .program("composite", &rw)
        .program("composite1", &rw)
        .program("final", &frag(&[3, 4], &[0], ""))
        .props("flip.composite.colortex3 = false\n")
        .plan();
    assert_eq!(p.composite[0].writes, [w(3, true), w(4, true)]);
    // 只有 4 换了；3 照旧读主的、写副的
    assert_eq!(p.composite[1].reads, Flipped::from([4]));
    assert_eq!(p.composite[1].writes, [w(3, true), w(4, false)]);
    // 只管写明的那个程序：composite1 之后 3 照常交换
    assert_eq!(p.last.as_ref().unwrap().reads, Flipped::from([3]));
}

/// 只有计算着色器的程序用到不支持的东西：照 Iris 整个包不用（shaderpack-distant「计算着色器照 Iris」），写明是哪个、为什么。
#[test]
fn unsupported_compute_only_pass_rejects_the_pack() {
    let rw = frag(&[3], &[3], "");
    let files = |compute: &str| Files::default().file("deferred.csh", compute).program("deferred1", &rw).program("final", &frag(&[3], &[0], ""));
    let e = files(COMPUTE).build().plan(SCREEN).expect_err("计算着色器用到 atomic_uint").to_string();
    assert!(e.contains("计算着色器 deferred：") && e.contains("atomic_uint"), "{e}");
    // 去掉不支持的那句就规划得出，两遍都跑
    let good = COMPUTE.replace("layout(binding = 0) uniform atomic_uint hits;\n", "").replace("atomicCounter(hits)", "1.0");
    let p = files(&good).plan();
    assert_eq!(names(&p.deferred), ["deferred", "deferred1"]);
}

// ───────────────────────── 几何体走各自的程序 ─────────────────────────

const TERRAIN: [Geometry; 3] = [Geometry::TerrainSolid, Geometry::TerrainCutout, Geometry::Water];

/// 场景：程序缺了走回退链。
#[test]
fn missing_programs_fall_back() {
    let p = Files::default().program("gbuffers_textured", &frag(&[], &[0], "")).program("final", &frag(&[0], &[0], "")).plan();
    for g in TERRAIN {
        assert_eq!(p.geometry.get(&g).map(String::as_str), Some("gbuffers_textured"), "{g:?}");
    }
    // textured 不在 basic 的链上；阴影和远景的链到不了 gbuffers
    for g in [Geometry::Basic, Geometry::SkyBasic, Geometry::Line, Geometry::ShadowSolid, Geometry::DhTerrain] {
        assert_eq!(p.geometry.get(&g), None, "{g:?}");
    }
}

/// 场景：程序翻不过也走回退链。
#[test]
fn broken_programs_fall_back_with_a_note() {
    let b = Files::default()
        .program("gbuffers_terrain", BROKEN)
        .program("gbuffers_textured_lit", &frag(&[], &[0], ""))
        .program("final", &frag(&[0], &[0], ""))
        .build();
    let why = b.error("gbuffers_terrain");
    assert!(!why.is_empty());
    b.assert_ok("gbuffers_textured_lit");
    let p = b.plan(SCREEN).expect("一个几何体程序坏了，包照样能用");
    for g in TERRAIN {
        assert_eq!(p.geometry.get(&g).map(String::as_str), Some("gbuffers_textured_lit"), "{g:?}");
    }
    assert!(p.notes.iter().any(|n| n.contains("gbuffers_terrain") && n.contains(why)), "要写明程序和原因「{why}」：{:?}", p.notes);
}

// ───────────────────────── 编译不卡住画面 ─────────────────────────

/// 场景：坏包（不用显卡的一半）：`final` 有语法错误时整个包用不了，错误里写明是 `final` 和错误的内容。
#[test]
fn broken_final_is_an_error() {
    let b = Files::default().program("composite", &frag(&[0], &[0], "")).program("final", BROKEN).build();
    b.assert_ok("composite");
    let why = b.error("final");
    assert!(!why.is_empty());
    let e = b.plan(SCREEN).expect_err("final 坏了，包不能用").0;
    assert!(e.contains("final") && e.contains(why), "要写明 final 和「{why}」：{e}");
}
