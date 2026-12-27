//! 能力 shaderpack-glsl 的场景测试（openspec/changes/shaderpack-core/specs/shaderpack-glsl/spec.md）。
//! 小光影包在内存里造。数值结果用 `common` 里的解释器跑翻译后的 SPIR-V 得到，对照值按 GLSL 规范手算。
//! 「真实的包翻译得过」和标准 uniform 表里试点包那一半在 `jar_shaderpack_pilots`。
use crate::common;

use common::{Host, Inputs, Io, Outputs, Resource, Sample, Shader};
use shaderpack::directives::Target;
use shaderpack::glsl::VERTEX_INPUTS;
use shaderpack::include::{Line, Text};
use shaderpack::translate::{
    BlockLayout, DepthMode, FRAME_BINDING, FRAME_SET, FragmentOutput, ImageSource, SAMPLER_SET, SamplerKind, TRANSFORM_BINDING, push_layout,
    transform_layout,
};
use shaderpack::{CacheStatus, Env, Os, Outcome, Pack, Source, Stage, Translated, TranslatedProgram};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

// ───────────────────────── 造包 ─────────────────────────

/// 老式光影包里最常见的顶点着色器。
const VSH: &str = "#version 330 compatibility
varying vec2 uv;
void main() {
    gl_Position = ftransform();
    uv = gl_MultiTexCoord0.xy;
}
";

fn env() -> Env {
    Env { mc_version: [26, 3, 0], os: Os::Windows, ..Env::default() }
}

fn load_with(files: &[(&str, &str)], changed: &[(&str, &str)], env: &Env) -> Pack {
    let source = Source::from_files("t", files.iter().map(|(p, s)| (p.to_string(), s.as_bytes().to_vec())));
    let changed = changed.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    Pack::load(&source, &changed, env).unwrap_or_else(|e| panic!("包读不进：{e}"))
}

fn load(files: &[(&str, &str)]) -> Pack {
    load_with(files, &[], &env())
}

/// 一个片元着色器：声明加 `main` 的内容。
fn frag(version: &str, buffers: &str, decls: &str, body: &str) -> String {
    format!("#version {version}\n/* DRAWBUFFERS:{buffers} */\nvarying vec2 uv;\n{decls}\nvoid main() {{\n{body}\n}}\n")
}

/// 翻译成功、两个阶段都读回来校验过的程序。测试失败时把中间 GLSL 打印出来。
struct Prog<'a> {
    path: String,
    t: &'a Translated,
    p: &'a TranslatedProgram,
    vs: Shader,
    fs: Shader,
}

impl Drop for Prog<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            dump(&self.path, self.p);
        }
    }
}

fn dump(path: &str, p: &TranslatedProgram) {
    eprintln!("==== {path} 顶点 ====\n{}\n==== {path} 片元 ====\n{}", p.vertex_glsl, p.fragment_glsl);
}

fn prog<'a>(t: &'a Translated, path: &str) -> Prog<'a> {
    let p = match t.programs.get(path) {
        Some(Outcome::Ok(p)) => p,
        Some(o) => panic!("{path} 没翻译成：{o:?}"),
        None => panic!("结果里没有 {path}，只有 {:?}", t.programs.keys().collect::<Vec<_>>()),
    };
    // 读回来失败时还没有 Prog，用一个守卫打印
    struct Guard<'a>(&'a str, &'a TranslatedProgram);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                dump(self.0, self.1);
            }
        }
    }
    let _guard = Guard(path, p);
    let (vs, fs) = (common::read(&p.vertex), common::read(&p.fragment));
    Prog { path: path.into(), t, p, vs, fs }
}

type Sampler<'a> = &'a dyn Fn(&str, &Sample) -> [f32; 4];

/// 跑一个程序要的东西；没写的用默认值。
struct Run<'a> {
    /// 顶点输入，按名字
    inputs: &'a [(&'a str, &'a [f64])],
    /// uniform，按名字
    uniforms: &'a [(&'a str, &'a [f64])],
    /// 片元的 `gl_FragCoord`，Vulkan 给的原样
    frag_coord: [f64; 4],
    /// 按采样器的名字回答
    sample: Sampler<'a>,
}

impl Default for Run<'_> {
    fn default() -> Self {
        Run {
            inputs: &[],
            uniforms: &[],
            frag_coord: [0.5, 0.5, 0.5, 1.0],
            sample: &|name, s| panic!("没想到会取样 {name}：{s:?}"),
        }
    }
}

impl Prog<'_> {
    fn values(&self, run: &Run) -> BTreeMap<String, Vec<f64>> {
        let mut values = BTreeMap::new();
        // 变换块：矩阵给单位阵，颜色给白，其余 0；push constant 给 0。都能被测试写的值盖掉
        for m in transform_layout().members.iter().chain(&push_layout().members) {
            let identity = |n: usize| (0..n * n).map(|i| (i % (n + 1) == 0) as u8 as f64).collect();
            let v: Vec<f64> = match m.ty.as_str() {
                "mat4" => identity(4),
                "mat3" => identity(3),
                "vec4" if m.name != "entityColor" => vec![1.0; 4],
                _ => vec![0.0; 16],
            };
            values.insert(m.name.clone(), v);
        }
        values.extend(run.uniforms.iter().map(|(k, v)| (k.to_string(), v.to_vec())));
        values
    }

    fn exec(&self, shader: &Shader, inputs: &Inputs, run: &Run) -> Outputs {
        let name = |s: &Sample| {
            let b = self.p.manifest.samplers.iter().find(|b| b.binding == s.binding);
            b.unwrap_or_else(|| panic!("清单里没有绑定 {}", s.binding)).name.clone()
        };
        let values = self.values(run);
        let sample = |s: &Sample| (run.sample)(&name(s), s);
        common::run(shader, inputs, &Host { frame: &self.t.frame, values: &values, sample: &sample, image_size: [16, 8, 4] })
    }

    fn vertex(&self, run: &Run) -> Outputs {
        let mut inputs = Inputs::default();
        for i in &self.p.manifest.inputs {
            let v = match run.inputs.iter().find(|(n, _)| *n == i.name) {
                Some((_, v)) => v.to_vec(),
                None => match i.name.as_str() {
                    "iris_Position" => vec![0.25, 0.75, 0.0],
                    "iris_UV0" => vec![0.25, 0.75],
                    "iris_Color" => vec![1.0; 4],
                    "iris_Normal" => vec![0.0, 0.0, 1.0],
                    _ => vec![0.0; 4],
                },
            };
            inputs.locations.insert(i.location, v);
        }
        self.exec(&self.vs, &inputs, run)
    }

    /// 顶点跑一遍，输出按位置接到片元上再跑一遍。返回片元的输出。
    fn draw(&self, run: &Run) -> Outputs {
        let v = self.vertex(run);
        let locations = v.locations.iter().map(|(k, v)| (*k, v.flat())).collect();
        self.exec(&self.fs, &Inputs { locations, frag_coord: run.frag_coord }, run)
    }

    #[track_caller]
    fn check(&self, out: &Outputs, location: u32, want: [f64; 4]) {
        assert!(!out.discarded, "{}：片元被丢掉了", self.path);
        let got = out.locations.get(&location).unwrap_or_else(|| panic!("{} 没有写输出 {location}", self.path)).flat();
        close(&format!("{} 的输出 {location}", self.path), &got, &want);
    }
}

#[track_caller]
fn close(what: &str, got: &[f64], want: &[f64]) {
    let same = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 1e-4 * w.abs().max(1.0));
    assert!(same, "{what}：算出来 {got:?}，应该是 {want:?}");
}

/// 逐行去掉空白，好比较。
fn squeeze(t: &Text) -> Vec<String> {
    t.lines.iter().map(|l| l.text.split_whitespace().collect::<String>()).filter(|l| !l.is_empty()).collect()
}

fn text(file: &str, source: &str) -> Text {
    let line = |(i, l): (usize, &str)| Line { text: l.into(), file: file.into(), line: i as u32 + 1 };
    Text { lines: source.lines().enumerate().map(line).collect() }
}

// ───────────────────────── 预处理 ─────────────────────────

/// shaderpack-glsl / 预处理 / 宏和条件
#[test]
fn macros_and_conditionals_expand_like_hand_computed() {
    let source = "#version 330 compatibility
#define A 3
#define B 2
#define SQ(x) ((x) * (x))
#define ADD(a, b) (a + SQ(b))
#define CAT(a, b) a ## b
#define LONG(x) x + \\
    x * \\
    2
#define REC(x) REC(x + 1)
#define P Q
#define Q P
#define foobar 77
r1 = ADD(1, SQ(2));
#if defined A && (B + 1) * 2 > 5
r2 = 1;
#else
r2 = 2;
#endif
#undef B
#define B 1
#if defined A && (B + 1) * 2 > 5
r3 = 1;
#elif B == 1
r3 = 2;
#else
r3 = 3;
#endif
#if NOT_DEFINED == 0 && !defined(NOT_DEFINED) && !NOT_DEFINED
r4 = 1;
#endif
r5 = CAT(a, 1) + CAT(foo, bar);
r6 = LONG(5);
r7 = REC(1);
r8 = P + Q;
r9 = 1 /* 跨行的
注释 */ + 2; // 行尾
#ifdef NOT_DEFINED
#if A == 3
r10 = 1;
#else
r10 = 2;
#endif
#elif 1
r10 = 3;
#endif
";
    let out = shaderpack::pp::preprocess(&text("a.fsh", source), &[]).unwrap();
    assert_eq!(out.version.as_deref(), Some("330 compatibility"));
    let sq2 = "((2)*(2))";
    let all = squeeze(&out.text).concat();
    let want = [
        format!("r1=(1+(({sq2})*({sq2})));"),
        "r2=1;".into(),
        "r3=2;".into(),
        "r4=1;".into(),
        "r5=a1+77;".into(),
        "r6=5+5*2;".into(),
        // 展开到自己的名字时停下
        "r7=REC(1+1);".into(),
        "r8=P+Q;".into(),
        "r9=1+2;".into(),
        "r10=3;".into(),
    ];
    assert_eq!(all, want.concat());

    // 每一行还记得原来的行号，跨行的宏不会让后面的错位
    let r6 = out.text.lines.iter().find(|l| l.text.contains("r6")).unwrap();
    let line = source.lines().position(|l| l.starts_with("r6")).unwrap() as u32 + 1;
    assert_eq!((&*r6.file, r6.line), ("a.fsh", line));
}

/// shaderpack-glsl / 预处理 / 环境宏
#[test]
fn environment_macros_follow_version_os_and_distant_horizons() {
    let body = "    float a = 0.0, b = 0.0, c = 0.0;
#if MC_VERSION >= 260300 && defined IS_IRIS && defined MC_OS_WINDOWS
    a = 1.0;
#endif
#ifdef DISTANT_HORIZONS
    b = 1.0;
#endif
#if MC_GL_VERSION == 0 && MC_GLSL_VERSION == 450
    c = 1.0;
#endif
    gl_FragData[0] = vec4(a, b, c, 1.0);";
    let fsh = frag("330 compatibility", "0", "", body);
    let run = |env: Env| {
        let t = shaderpack::translate(&load_with(&[("composite.vsh", VSH), ("composite.fsh", &fsh)], &[], &env));
        let p = prog(&t, "composite");
        p.draw(&Run::default()).locations[&0].flat()
    };
    assert_eq!(run(Env { distant_horizons: true, ..env() }), [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(run(Env { distant_horizons: false, ..env() }), [1.0, 0.0, 1.0, 1.0]);
    // 换了系统或版本，第一处就不成立
    assert_eq!(run(Env { os: Os::Linux, distant_horizons: false, ..env() }), [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(run(Env { mc_version: [26, 2, 0], distant_horizons: false, ..env() }), [0.0, 0.0, 1.0, 1.0]);
}

/// shaderpack-glsl / 预处理 / 错误的位置
#[test]
fn errors_name_the_included_file_and_line() {
    let good = frag("330 compatibility", "0", "", "gl_FragData[0] = vec4(1.0);");
    let main = "#version 330 compatibility\nvarying vec2 uv;\n#include \"/lib/a.glsl\"\nvoid main() {\n    gl_FragColor = vec4(bad());\n}\n";
    // 语法错误、预处理指令的错误，都在 lib/a.glsl 第 3 行
    for lib in ["// 第一行\n\nfloat bad() { return 1.0 + ; }\n", "// 第一行\n\n#if (1 + \n#endif\nfloat bad() { return 1.0; }\n"] {
        let files = [("composite.vsh", VSH), ("composite.fsh", &*good), ("final.vsh", VSH), ("final.fsh", main), ("lib/a.glsl", lib)];
        let t = shaderpack::translate(&load(&files));
        match &t.programs["final"] {
            Outcome::Error(e) => assert!(e.contains("lib/a.glsl:3"), "错误里没有 lib/a.glsl:3：{e}"),
            o => panic!("应该出错，得到 {o:?}"),
        }
        // 别的程序不受影响
        prog(&t, "composite");
    }
}

// ───────────────────────── 换掉兼容模式的内置量 ─────────────────────────

/// 画几何的写法，也拿来当全屏程序。
const GEOMETRY_VSH: &str = "#version 330 compatibility
attribute vec4 mc_Entity;
attribute vec4 at_tangent;
varying vec2 uv;
varying vec2 lm;
varying vec4 c;
varying vec3 n;
varying vec4 entity;
varying vec4 tangent;
void main() {
    gl_Position = ftransform();
    uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
    lm = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
    c = gl_Color;
    n = gl_NormalMatrix * gl_Normal;
    entity = mc_Entity;
    tangent = at_tangent;
}
";
const GEOMETRY_FSH: &str = "#version 330 compatibility
varying vec2 uv;
varying vec2 lm;
varying vec4 c;
varying vec3 n;
varying vec4 entity;
varying vec4 tangent;
/* DRAWBUFFERS:0123 */
void main() {
    gl_FragData[0] = c;
    gl_FragData[1] = vec4(uv, lm);
    gl_FragData[2] = vec4(n, entity.x);
    gl_FragData[3] = tangent;
}
";

/// 清单的顶点输入：名字、位置、类型照固定表，和 SPIR-V 里的一致。返回名字。
fn check_vertex_inputs(p: &Prog) -> BTreeSet<String> {
    let mut want = vec![];
    for i in &p.p.manifest.inputs {
        let (name, ty) = VERTEX_INPUTS[i.location as usize];
        assert_eq!((i.name.as_str(), i.ty.as_str()), (name, ty), "位置 {} 和固定表不一致", i.location);
        want.push((i.location, i.ty.clone()));
    }
    want.sort();
    let got: Vec<_> = p.vs.inputs().into_iter().map(|i| (i.location, i.ty)).collect();
    assert_eq!(got, want, "SPIR-V 的顶点输入和清单不一致");
    p.p.manifest.inputs.iter().map(|i| i.name.clone()).collect()
}

fn names(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// shaderpack-glsl / 换掉兼容模式的内置量 / 画几何的程序
#[test]
fn geometry_program_lists_vertex_inputs_at_fixed_locations() {
    let t = shaderpack::translate(&load(&[("gbuffers_terrain.vsh", GEOMETRY_VSH), ("gbuffers_terrain.fsh", GEOMETRY_FSH)]));
    let p = prog(&t, "gbuffers_terrain");
    let want = ["iris_Position", "iris_UV0", "iris_UV2", "iris_Color", "iris_Normal", "mc_Entity", "at_tangent"];
    assert_eq!(check_vertex_inputs(&p), names(&want));
    assert_eq!(p.p.manifest.depth, DepthMode::Reversed);
}

/// shaderpack-glsl / 换掉兼容模式的内置量 / 全屏的程序
#[test]
fn fullscreen_program_fills_the_screen_with_white_color() {
    let t = shaderpack::translate(&load(&[("composite.vsh", GEOMETRY_VSH), ("composite.fsh", GEOMETRY_FSH)]));
    let p = prog(&t, "composite");
    assert_eq!(check_vertex_inputs(&p), names(&["iris_Position", "iris_UV0"]));
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let inputs: [(&str, &[f64]); 2] = [("iris_Position", &[x, y, 0.0]), ("iris_UV0", &[x, y])];
        let run = Run { inputs: &inputs, ..Run::default() };
        let pos = p.vertex(&run).position.expect("没有写 gl_Position");
        close("gl_Position", &[pos[0] as f64, pos[1] as f64, pos[3] as f64], &[x * 2.0 - 1.0, y * 2.0 - 1.0, 1.0]);
        assert!((0.0..=1.0).contains(&pos[2]), "深度 {} 在裁剪范围外", pos[2]);
        let out = p.draw(&run);
        p.check(&out, 0, [1.0; 4]);
        close("贴图坐标", &out.locations[&1].flat()[..2], &[x, y]);
    }
}

/// shaderpack-glsl / 换掉兼容模式的内置量 / 远景的程序
#[test]
fn distant_terrain_program_lists_its_inputs_and_uniforms() {
    let vsh = "#version 330 compatibility
uniform mat4 dhProjection;
varying vec4 c;
flat out int material;
void main() {
    gl_Position = dhProjection * gl_ModelViewMatrix * gl_Vertex;
    c = gl_Color;
    material = dhMaterialId;
}
";
    let fsh = "#version 330 compatibility
varying vec4 c;
flat in int material;
/* DRAWBUFFERS:0 */
void main() {
    gl_FragData[0] = material == DH_BLOCK_WATER ? vec4(0.0, 0.0, 1.0, 1.0) : c;
}
";
    let t = shaderpack::translate(&load(&[("dh_terrain.vsh", vsh), ("dh_terrain.fsh", fsh)]));
    let p = prog(&t, "dh_terrain");
    assert_eq!(check_vertex_inputs(&p), names(&["iris_Position", "iris_Color", "dhMaterialId"]));
    assert!(p.p.manifest.frame_uniforms.contains(&"dhProjection".to_string()), "{:?}", p.p.manifest.frame_uniforms);
    assert!(t.frame.members.iter().any(|m| m.name == "dhProjection" && m.ty == "mat4" && m.size == 64));
}

/// shaderpack-glsl / 换掉兼容模式的内置量 / 老函数和片元输出
#[test]
fn legacy_texture_functions_and_draw_buffers() {
    let decls = "uniform sampler2D colortex0;\nuniform sampler2D colortex1;\nuniform sampler2DShadow shadowtex0;";
    let body = "    gl_FragData[0] = texture2D(colortex0, uv);
    gl_FragData[1] = vec4(texture2DLod(colortex1, uv, 2.0).xyz, shadow2D(shadowtex0, vec3(uv, 0.5)).r);";
    let fsh = frag("120", "27", decls, body);
    let last = "#version 120\nvarying vec2 uv;\nvoid main() { gl_FragColor = vec4(uv, 0.0, 1.0); }\n";
    let vsh = VSH.replace("330 compatibility", "120");
    let files = [("composite.vsh", &*vsh), ("composite.fsh", &*fsh), ("final.vsh", &*vsh), ("final.fsh", last)];
    let t = shaderpack::translate(&load(&files));
    let p = prog(&t, "composite");
    let output = |location, target| FragmentOutput { location, target };
    assert_eq!(p.p.manifest.outputs, [output(0, Target::Color(2)), output(1, Target::Color(7))]);

    let sample = |name: &str, s: &Sample| {
        close(name, &s.coord[..2].iter().map(|&v| v as f64).collect::<Vec<_>>(), &[0.25, 0.75]);
        match name {
            "colortex0" => {
                assert_eq!((s.level, s.depth_ref), (None, None));
                [0.1, 0.2, 0.3, 0.4]
            }
            "colortex1" => {
                assert_eq!(s.level, Some(2.0));
                [0.5, 0.6, 0.7, 0.8]
            }
            "shadowtex0" => {
                assert_eq!(s.depth_ref, Some(0.5));
                [0.9; 4]
            }
            n => panic!("没想到会取样 {n}"),
        }
    };
    let out = p.draw(&Run { sample: &sample, ..Run::default() });
    p.check(&out, 0, [0.1, 0.2, 0.3, 0.4]);
    p.check(&out, 1, [0.5, 0.6, 0.7, 0.9]);

    let p = prog(&t, "final");
    assert_eq!(p.p.manifest.outputs, [output(0, Target::Screen)]);
    p.check(&p.draw(&Run::default()), 0, [0.25, 0.75, 0.0, 1.0]);
}

// ───────────────────────── uniform 和绑定 ─────────────────────────

/// SPIR-V 里的块和布局逐个成员相同：偏移、大小、类型（`bool` 存成 `int`）。
#[track_caller]
fn check_block(what: &str, got: &[common::BlockMember], want: &BlockLayout) {
    let got: Vec<_> = got.iter().map(|m| (m.offset, m.size, m.ty.clone())).collect();
    let ty = |t: &str| if t == "bool" { "int".to_string() } else { t.to_string() };
    let want: Vec<_> = want
        .members
        .iter()
        .map(|m| (m.offset, m.size, m.count.map_or(ty(&m.ty), |n| format!("{}[{n}]", ty(&m.ty)))))
        .collect();
    assert_eq!(got, want, "{what} 和 SPIR-V 不一致");
}

/// shaderpack-glsl / uniform 和绑定 / 布局和 SPIR-V 一致
#[test]
fn frame_block_layout_matches_spirv_decorations() {
    let a = frag(
        "330 compatibility",
        "01",
        "uniform float frameTimeCounter;
uniform vec3 cameraPosition;
uniform int isEyeInWater;
uniform bool hideGUI;
uniform float sunAngle;
uniform float foo = 2.0;
uniform float bar;",
        "    gl_FragData[0] = vec4(frameTimeCounter, cameraPosition.y, float(isEyeInWater), hideGUI ? 1.0 : 0.0);
    gl_FragData[1] = vec4(foo, bar, 0.0, 1.0);",
    );
    let b = frag(
        "330 compatibility",
        "0",
        "uniform mat4 gbufferModelView;\nuniform ivec2 eyeBrightness;\nuniform vec2 jitter;\nuniform vec3 cameraPosition;",
        "    gl_FragData[0] = vec4(gbufferModelView[1][2], float(eyeBrightness.y), jitter.y, cameraPosition.z);",
    );
    let files = [
        ("composite.vsh", VSH),
        ("composite.fsh", &*a),
        ("composite1.vsh", VSH),
        ("composite1.fsh", &*b),
        ("shaders.properties", "uniform.vec2.jitter = vec2(0.25, 0.5)\n"),
    ];
    let t = shaderpack::translate(&load(&files));

    // 按名字排，std140 的偏移手算；没有 sunAngle、foo、bar
    let got: Vec<_> = t.frame.members.iter().map(|m| (m.name.as_str(), m.offset, m.size)).collect();
    let want = [
        ("cameraPosition", 0, 12),
        ("eyeBrightness", 16, 8),
        ("frameTimeCounter", 24, 4),
        ("gbufferModelView", 32, 64),
        ("hideGUI", 96, 4),
        ("isEyeInWater", 100, 4),
        ("jitter", 104, 8),
    ];
    assert_eq!(got, want);
    assert_eq!(t.frame.size, 112);

    let (pa, pb) = (prog(&t, "composite"), prog(&t, "composite1"));
    let mut blocks = vec![];
    for p in [&pa, &pb] {
        for s in [&p.vs, &p.fs] {
            blocks.extend(s.block(FRAME_SET, FRAME_BINDING));
        }
    }
    assert!(blocks.len() >= 2, "两个程序的片元都用到每帧块");
    for b in &blocks {
        check_block("每帧块", b, &t.frame);
    }
    // hideGUI 按 int 存
    assert_eq!(blocks[0].iter().find(|m| m.offset == 96).unwrap().ty, "int");

    let used = |p: &Prog| p.p.manifest.frame_uniforms.iter().cloned().collect::<BTreeSet<_>>();
    assert_eq!(used(&pa), names(&["cameraPosition", "frameTimeCounter", "hideGUI", "isEyeInWater"]));
    assert_eq!(used(&pb), names(&["cameraPosition", "eyeBrightness", "gbufferModelView", "jitter"]));

    // 着色器真的从这些偏移读到各自的值
    let matrix: Vec<f64> = (1..=16).map(f64::from).collect();
    let uniforms: [(&str, &[f64]); 7] = [
        ("cameraPosition", &[10.0, 20.0, 30.0]),
        ("eyeBrightness", &[40.0, 50.0]),
        ("frameTimeCounter", &[60.0]),
        ("gbufferModelView", &matrix),
        ("hideGUI", &[1.0]),
        ("isEyeInWater", &[70.0]),
        ("jitter", &[80.0, 90.0]),
    ];
    let run = Run { uniforms: &uniforms, ..Run::default() };
    let out = pa.draw(&run);
    pa.check(&out, 0, [60.0, 20.0, 70.0, 1.0]);
    // foo 是常量 2，bar 是 0
    pa.check(&out, 1, [2.0, 0.0, 0.0, 1.0]);
    pb.check(&pb.draw(&run), 0, [7.0, 50.0, 90.0, 30.0]);
}

/// shaderpack-glsl / uniform 和绑定 / 布局和 SPIR-V 一致（每次绘制更新的那两块是固定布局）
#[test]
fn per_draw_uniforms_use_the_fixed_blocks() {
    let push = push_layout();
    let head: Vec<_> = push.members.iter().take(4).map(|m| (m.name.as_str(), m.ty.as_str(), m.offset, m.size)).collect();
    // 前 20 字节照 Iris 的 VulkanPushConstants
    let want = [
        ("atlasSize", "ivec2", 0, 8),
        ("entityId", "int", 8, 4),
        ("iris_currentAlphaTest", "float", 12, 4),
        ("renderStage", "int", 16, 4),
    ];
    assert_eq!(head, want);
    assert!(push.size <= 128, "push constant 有 {} 字节", push.size);

    let fsh = frag(
        "330 compatibility",
        "0",
        "uniform int entityId;\nuniform ivec2 atlasSize;\nuniform vec4 entityColor;",
        "    gl_FragData[0] = vec4(float(entityId), float(atlasSize.y), entityColor.g, 1.0);",
    );
    let files = [("gbuffers_textured.vsh", VSH), ("gbuffers_textured.fsh", &*fsh)];
    let t = shaderpack::translate(&load(&files));
    let p = prog(&t, "gbuffers_textured");
    assert_eq!(t.frame.members, [], "这几个都不是每帧的");
    let used: BTreeSet<_> = p.p.manifest.push_uniforms.iter().cloned().collect();
    assert!(used.is_superset(&names(&["entityId", "atlasSize", "entityColor"])), "{used:?}");
    assert!(!p.p.manifest.transform_uniforms.is_empty(), "ftransform() 要用变换块");
    check_block("push constant", &p.fs.push_block().expect("片元没有 push constant"), &push);
    let transform = p.vs.block(FRAME_SET, TRANSFORM_BINDING).expect("顶点没有变换块");
    check_block("变换块", &transform, &transform_layout());

    let uniforms: [(&str, &[f64]); 3] =
        [("entityId", &[7.0]), ("atlasSize", &[512.0, 256.0]), ("entityColor", &[0.1, 0.2, 0.3, 0.0])];
    let out = p.draw(&Run { uniforms: &uniforms, ..Run::default() });
    p.check(&out, 0, [7.0, 256.0, 0.2, 1.0]);
}

/// shaderpack-glsl / uniform 和绑定 / 采样器
#[test]
fn sampler_bindings_match_between_stages_and_manifest() {
    let vsh = "#version 330 compatibility
uniform sampler2D noisetex;
varying vec2 uv;
varying vec4 noise;
void main() {
    gl_Position = ftransform();
    uv = gl_MultiTexCoord0.xy;
    noise = texture2D(noisetex, uv);
}
";
    let fsh = frag(
        "330 compatibility",
        "0",
        "varying vec4 noise;
uniform sampler2D colortex9;
uniform sampler2DShadow shadowtex0;
uniform sampler3D noise3d;
uniform sampler2D noisetex;",
        "    gl_FragData[0] = vec4(noise.x, texture2D(noisetex, uv).y, texture3D(noise3d, vec3(uv, 0.5)).z, shadow2D(shadowtex0, vec3(uv, 0.5)).r);",
    );
    let files = [
        ("composite.vsh", vsh),
        ("composite.fsh", &*fsh),
        ("shaders.properties", "customTexture.noise3d = noise.bin TEXTURE_3D R8 2 2 2 RED UNSIGNED_BYTE\n"),
        ("noise.bin", "12345678"),
    ];
    let t = shaderpack::translate(&load(&files));
    let p = prog(&t, "composite");

    // 按名字排，第 i 个的图像在 2i；没用的 colortex9 不在
    let got: Vec<_> = p
        .p
        .manifest
        .samplers
        .iter()
        .map(|s| (s.name.as_str(), s.dim, s.array, s.kind, s.binding, s.stages.iter().copied().collect::<BTreeSet<_>>()))
        .collect();
    let (v, f) = (Stage::Vertex, Stage::Fragment);
    let want = [
        ("noise3d", 3, false, SamplerKind::Float, 0, BTreeSet::from([f])),
        ("noisetex", 2, false, SamplerKind::Float, 2, BTreeSet::from([v, f])),
        ("shadowtex0", 2, false, SamplerKind::Shadow, 4, BTreeSet::from([f])),
    ];
    assert_eq!(got, want);

    // 和两份 SPIR-V 里的一致
    for (stage, shader) in [(v, &p.vs), (f, &p.fs)] {
        let mut want = BTreeMap::new();
        for s in p.p.manifest.samplers.iter().filter(|s| s.stages.contains(&stage)) {
            let comparison = s.kind == SamplerKind::Shadow;
            want.insert((SAMPLER_SET, s.binding), Resource::Image { dim: s.dim, array: s.array, depth: comparison });
            want.insert((SAMPLER_SET, s.binding + 1), Resource::Sampler { comparison });
        }
        assert_eq!(shader.resources(), want, "{stage:?}");
    }

    let sample = |name: &str, s: &Sample| {
        assert_eq!(s.sampler, Some(s.binding + 1), "图像和采样器没有配对");
        match (name, s.level) {
            // 顶点着色器没有导数，读第 0 级
            ("noisetex", Some(0.0)) => [0.1; 4],
            ("noisetex", None) => [0.2; 4],
            ("noise3d", None) => [0.3; 4],
            ("shadowtex0", _) => [0.4; 4],
            other => panic!("没想到的取样 {other:?}"),
        }
    };
    let out = p.draw(&Run { sample: &sample, ..Run::default() });
    p.check(&out, 0, [0.1, 0.2, 0.3, 0.4]);
}

// ───────────────────────── 阶段之间的接口 ─────────────────────────

/// 片元的每个输入，顶点都在同一个位置写了同样类型的输出；两边都没有重叠。
fn check_interface(p: &Prog) -> (Vec<Io>, Vec<Io>) {
    let (out, input) = (p.vs.outputs(), p.fs.inputs());
    for v in [&out, &input] {
        let unique: BTreeSet<_> = v.iter().map(|i| i.location).collect();
        assert_eq!(unique.len(), v.len(), "位置重叠：{v:?}");
    }
    for i in &input {
        let o = out.iter().find(|o| o.location == i.location);
        let o = o.unwrap_or_else(|| panic!("片元读位置 {}，顶点没有写", i.location));
        assert_eq!(o, i, "位置 {} 两边不一致", i.location);
    }
    (out, input)
}

/// shaderpack-glsl / 阶段之间的接口 / 位置对得上
#[test]
fn varyings_match_by_name_across_stages() {
    let vsh = "#version 330 compatibility
out mat3 tbn;
flat out int id;
out vec2 uv[2];
out vec3 a;
void main() {
    gl_Position = ftransform();
    tbn = mat3(1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0);
    id = 42;
    uv[0] = vec2(10.0, 11.0);
    uv[1] = vec2(12.0, 13.0);
    a = vec3(14.0, 15.0, 16.0);
}
";
    let fsh = "#version 330 compatibility
in vec3 a;
in vec2 uv[2];
flat in int id;
in mat3 tbn;
/* DRAWBUFFERS:0123 */
void main() {
    gl_FragData[0] = vec4(tbn[0], float(id));
    gl_FragData[1] = vec4(tbn[1], a.x);
    gl_FragData[2] = vec4(tbn[2], a.z);
    gl_FragData[3] = vec4(uv[0], uv[1]);
}
";
    let t = shaderpack::translate(&load(&[("composite.vsh", vsh), ("composite.fsh", fsh)]));
    let p = prog(&t, "composite");
    let (_, input) = check_interface(&p);
    // mat3 占三个 vec3，加上 a 一共四个；uv[2] 占两个 vec2；id 一个 int，只有它是 Flat
    let mut kinds: Vec<_> = input.iter().map(|i| (i.ty.as_str(), i.flat)).collect();
    kinds.sort();
    let want = [("int", true), ("vec2", false), ("vec2", false), ("vec3", false), ("vec3", false), ("vec3", false), ("vec3", false)];
    assert_eq!(kinds, want);

    let out = p.draw(&Run::default());
    p.check(&out, 0, [1.0, 2.0, 3.0, 42.0]);
    p.check(&out, 1, [4.0, 5.0, 6.0, 14.0]);
    p.check(&out, 2, [7.0, 8.0, 9.0, 16.0]);
    p.check(&out, 3, [10.0, 11.0, 12.0, 13.0]);
}

/// shaderpack-glsl / 阶段之间的接口 / 对不上的输入
#[test]
fn mismatched_varyings_are_zero_filled_or_truncated() {
    let vsh = "#version 330 compatibility
out vec2 c;
out vec4 d;
void main() {
    gl_Position = ftransform();
    c = vec2(1.0, 2.0);
    d = vec4(3.0, 4.0, 5.0, 6.0);
}
";
    let fsh = "#version 330 compatibility
in vec4 b;
in vec3 c;
in vec2 d;
/* DRAWBUFFERS:012 */
void main() {
    gl_FragData[0] = b;
    gl_FragData[1] = vec4(c, 1.0);
    gl_FragData[2] = vec4(d, 0.0, 1.0);
}
";
    let t = shaderpack::translate(&load(&[("composite.vsh", vsh), ("composite.fsh", fsh)]));
    let p = prog(&t, "composite");
    check_interface(&p);
    let out = p.draw(&Run::default());
    p.check(&out, 0, [0.0; 4]);
    p.check(&out, 1, [1.0, 2.0, 0.0, 1.0]);
    p.check(&out, 2, [3.0, 4.0, 0.0, 1.0]);
}

// ───────────────────────── Vulkan 和 OpenGL 的差别 ─────────────────────────

/// shaderpack-glsl / Vulkan 和 OpenGL 的差别 / 顶点输出的深度
#[test]
fn vertex_depth_is_reversed_for_main_and_forward_for_shadow() {
    // 拿 frameTimeCounter 当 z，w 是 2
    let vsh = "#version 330 compatibility
uniform float frameTimeCounter;
varying vec2 uv;
void main() {
    gl_Position = vec4(0.5, 0.25, frameTimeCounter, 2.0);
    uv = gl_MultiTexCoord0.xy;
}
";
    let fsh = frag("330 compatibility", "0", "", "    gl_FragData[0] = vec4(uv, 0.0, 1.0);");
    let mut files = vec![];
    for name in ["gbuffers_terrain", "composite", "shadow"] {
        files.push((format!("{name}.vsh"), vsh));
        files.push((format!("{name}.fsh"), &*fsh));
    }
    let files: Vec<_> = files.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    let t = shaderpack::translate(&load(&files));
    for (name, mode, near, far) in [
        ("gbuffers_terrain", DepthMode::Reversed, 1.0, 0.0),
        ("composite", DepthMode::Reversed, 1.0, 0.0),
        ("shadow", DepthMode::Forward, 0.0, 1.0),
    ] {
        let p = prog(&t, name);
        assert_eq!(p.p.manifest.depth, mode, "{name}");
        // 近平面 z = -w，远平面 z = w，正中 z = 0
        for (z, want) in [(-2.0, near), (2.0, far), (0.0, 0.5)] {
            let out = p.vertex(&Run { uniforms: &[("frameTimeCounter", &[z])], ..Run::default() });
            let pos = out.position.expect("没有写 gl_Position").map(f64::from);
            close(&format!("{name} 的 z/w（z = {z}）"), &[pos[2] / pos[3]], &[want]);
            // x、y、w 不变，y 不翻
            close(name, &[pos[0], pos[1], pos[3]], &[0.5, 0.25, 2.0]);
        }
    }
}

const DEPTH_DECLS: &str = "uniform sampler2D depthtex0;
uniform sampler2D depthtex1;
uniform sampler2D colortex0;
float readRed(sampler2D tex, vec2 p) { return texture2D(tex, p).r; }";
const DEPTH_BODY: &str = "    gl_FragData[0] = vec4(texture2D(depthtex0, uv).r, readRed(depthtex1, uv), readRed(colortex0, uv), 1.0);
    gl_FragData[1] = vec4(gl_FragCoord.z, texelFetch(depthtex0, ivec2(0), 0).x, gl_FragCoord.xy);
    gl_FragDepth = 0.25;";

fn depth_sample(name: &str, _: &Sample) -> [f32; 4] {
    match name {
        "depthtex0" => [0.1, 0.0, 0.0, 1.0],
        "depthtex1" => [0.3, 0.0, 0.0, 1.0],
        "colortex0" => [0.4, 0.0, 0.0, 1.0],
        n => panic!("没想到会取样 {n}"),
    }
}

/// shaderpack-glsl / Vulkan 和 OpenGL 的差别 / 读深度
#[test]
fn depth_reads_are_inverted_and_color_reads_are_not() {
    let fsh = frag("330 compatibility", "01", DEPTH_DECLS, DEPTH_BODY);
    let last = frag("330 compatibility", "0", "", "    gl_FragData[0] = vec4(gl_FragCoord.z, 0.0, 0.0, 1.0);\n    gl_FragDepth = 0.25;");
    let files = [
        ("gbuffers_textured.vsh", VSH),
        ("gbuffers_textured.fsh", &*fsh),
        ("composite.vsh", VSH),
        ("composite.fsh", &*fsh),
        ("shadow.vsh", VSH),
        ("shadow.fsh", &*last),
    ];
    let t = shaderpack::translate(&load(&files));
    let run = Run { sample: &depth_sample, frag_coord: [5.5, 6.5, 0.2, 1.0], ..Run::default() };
    for name in ["gbuffers_textured", "composite"] {
        let p = prog(&t, name);
        let out = p.draw(&run);
        p.check(&out, 0, [0.9, 0.7, 0.4, 1.0]);
        // gl_FragCoord.xy 不变，y 不翻
        p.check(&out, 1, [0.8, 0.9, 5.5, 6.5]);
        close("gl_FragDepth", &[out.frag_depth.expect("没有写 gl_FragDepth") as f64], &[0.75]);
    }
    // 阴影图是正向深度，不换算
    let p = prog(&t, "shadow");
    let out = p.draw(&run);
    p.check(&out, 0, [0.2, 0.0, 0.0, 1.0]);
    close("阴影的 gl_FragDepth", &[out.frag_depth.expect("没有写 gl_FragDepth") as f64], &[0.25]);
}

/// shaderpack-distant / 远景的深度 / 读到画外
#[test]
fn depth_fetched_outside_the_image_is_zero() {
    // 画面是 16×8；对角的一个在里面，另外三个在外面
    let fsh = frag(
        "330 compatibility",
        "01",
        "uniform sampler2D dhDepthTex0;\nuniform sampler2D colortex0;\nuniform sampler2D depthtex1;\nfloat at(int x, int y) { return texelFetch(dhDepthTex0, ivec2(x, y), 0).x; }",
        "    gl_FragData[0] = vec4(at(15, 7), at(-1, 0), at(16, 0), at(0, 8));
    gl_FragData[1] = vec4(texelFetch(depthtex1, ivec2(0, -1), 0).x, texelFetch(depthtex1, ivec2(0), 0).x, texelFetch(colortex0, ivec2(99), 0).x, 1.0);",
    );
    let t = shaderpack::translate(&load(&[("composite.vsh", VSH), ("composite.fsh", &*fsh)]));
    let p = prog(&t, "composite");
    let sample = |name: &str, s: &Sample| if name == "dhDepthTex0" { [0.1, 0.0, 0.0, 1.0] } else { depth_sample(name, s) };
    let out = p.draw(&Run { sample: &sample, ..Run::default() });
    p.check(&out, 0, [0.9, 0.0, 0.0, 0.0]);
    p.check(&out, 1, [0.0, 0.7, 0.4, 1.0]);
}

/// shaderpack-glsl / Vulkan 和 OpenGL 的差别 / 读深度（包用自己的贴图顶掉深度图的名字时不换算，design.md D5）
#[test]
fn overridden_depth_texture_is_read_as_is() {
    let fsh = frag("330 compatibility", "01", DEPTH_DECLS, DEPTH_BODY);
    let files = [
        ("composite.vsh", VSH),
        ("composite.fsh", &*fsh),
        ("shaders.properties", "texture.composite.depthtex1 = own.bin TEXTURE_2D R8 2 2 RED UNSIGNED_BYTE\n"),
        ("own.bin", "1234"),
    ];
    let t = shaderpack::translate(&load(&files));
    let p = prog(&t, "composite");
    let out = p.draw(&Run { sample: &depth_sample, ..Run::default() });
    p.check(&out, 0, [0.9, 0.3, 0.4, 1.0]);
}

// ───────────────────────── 老写法和编译器的缺口 ─────────────────────────

struct Snippet {
    name: &'static str,
    version: &'static str,
    decls: &'static str,
    body: &'static str,
    want: [f64; 4],
}

const fn snippet(name: &'static str, decls: &'static str, body: &'static str, want: [f64; 4]) -> Snippet {
    Snippet { name, version: "430 compatibility", decls, body, want }
}

/// 每个小程序单独翻译、单独跑，最后一起报告没过的。
fn check_snippets(list: &[Snippet]) {
    // gather 返回 分量*10 + 第几个；别的取样返回固定的颜色
    let sample = |_: &str, s: &Sample| match s.gather {
        Some(c) => [1.0, 2.0, 3.0, 4.0].map(|v| c as f32 * 10.0 + v),
        None => [0.5, 0.25, 0.125, 1.0],
    };
    let mut bad = vec![];
    for s in list {
        let fsh = frag(s.version, "0", s.decls, s.body);
        let one = || {
            let t = shaderpack::translate(&load(&[("composite.vsh", VSH), ("composite.fsh", &fsh)]));
            let p = prog(&t, "composite");
            // frameCounter 是 1：让下标、条件不能在编译时算掉
            let out = p.draw(&Run { sample: &sample, uniforms: &[("frameCounter", &[1.0])], ..Run::default() });
            p.check(&out, 0, s.want);
        };
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(one)) {
            let e = e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string()));
            bad.push(format!("【{}】{}", s.name, e.unwrap_or_default()));
        }
    }
    assert!(bad.is_empty(), "{} 个没过：\n{}", bad.len(), bad.join("\n"));
}

/// shaderpack-glsl / 老写法和编译器的缺口 / 逐种写法
#[test]
fn every_legacy_construct_translates() {
    check_snippets(&[
        snippet(
            "textureGather 和取第几个分量",
            "uniform sampler2D colortex0;",
            "vec4 a = textureGather(colortex0, uv);\nvec4 b = textureGather(colortex0, uv, 2);\ngl_FragData[0] = vec4(a.xy, b.zw);",
            [1.0, 2.0, 23.0, 24.0],
        ),
        snippet(
            "不写长度的数组",
            "const float w[] = float[](1.0, 2.0, 3.0);",
            "float l[] = float[](7.0, 8.0);\ngl_FragData[0] = vec4(float(w.length()), w[2], float(l.length()), l[frameCounter]);",
            [3.0, 3.0, 2.0, 8.0],
        ),
        snippet(
            "常量里用 transpose 和 inverse",
            "const mat2 T = transpose(mat2(1.0, 2.0, 3.0, 4.0));\nconst mat2 I = inverse(mat2(2.0, 0.0, 0.0, 4.0));",
            "gl_FragData[0] = vec4(T[0], I[0][0], I[1][1]);",
            [1.0, 3.0, 0.5, 0.25],
        ),
        snippet(
            "标量取 .xxx",
            "uniform sampler2D colortex0;",
            "float s = 3.0;\nvec3 v = s.xxx;\nvec2 r = texture2D(colortex0, uv).r.xx;\ngl_FragData[0] = vec4(v.xy, r);",
            [3.0, 3.0, 0.5, 0.5],
        ),
        snippet(
            "数组元素当 inout 参数",
            "void bump(inout float x) { x += 1.0; }",
            "float a[3];\na[0] = 1.0; a[1] = 2.0; a[2] = 3.0;\nbump(a[0]);\nbump(a[frameCounter]);\ngl_FragData[0] = vec4(a[0], a[1], a[2], 1.0);",
            [2.0, 3.0, 3.0, 1.0],
        ),
        snippet(
            "函数末尾缺 return",
            "float pick(float x) { if (x > 0.0) return 1.0; else return 2.0; }\nfloat only(float x) { if (x > 0.0) { return 5.0; } }",
            "gl_FragData[0] = vec4(pick(uv.x), pick(-uv.x), only(uv.y), 1.0);",
            [1.0, 2.0, 5.0, 1.0],
        ),
        snippet(
            "modf",
            "",
            "float i;\nfloat f = modf(3.25, i);\nvec2 i2;\nvec2 f2 = modf(vec2(1.5, -2.25), i2);\ngl_FragData[0] = vec4(f, i, f2.y, i2.y);",
            [0.25, 3.0, -0.25, -2.0],
        ),
        snippet(
            "^^",
            "",
            "bool a = uv.x > 0.0, b = uv.x > 1.0;\ngl_FragData[0] = vec4(float(a ^^ b), float(a ^^ a), float(b ^^ b), float(b ^^ a));",
            [1.0, 0.0, 0.0, 1.0],
        ),
        snippet(
            "matrixCompMult",
            "",
            "mat2 m = matrixCompMult(mat2(1.0, 2.0, 3.0, 4.0), mat2(5.0, 6.0, 7.0, 8.0));\ngl_FragData[0] = vec4(m[0], m[1]);",
            [5.0, 12.0, 21.0, 32.0],
        ),
        snippet(
            "二维数组",
            "",
            "float g[2][3];\nfor (int i = 0; i < 2; ++i) for (int j = 0; j < 3; ++j) g[i][j] = float(i * 10 + j);\ngl_FragData[0] = vec4(g[1][2], g[0][1], g[frameCounter][0], float(g.length() * 10 + g[0].length()));",
            [12.0, 1.0, 10.0, 23.0],
        ),
        snippet(
            "const 形参",
            "float sq(const float x) { return x * x; }\nfloat sum(const in vec2 v) { return v.x + v.y; }",
            "gl_FragData[0] = vec4(sq(3.0), sum(vec2(4.0, 5.0)), 0.0, 1.0);",
            [9.0, 9.0, 0.0, 1.0],
        ),
        snippet(
            "int 和 float 混用",
            "",
            "float x = 1;\nx += 2;\nint n = 3;\nfloat y = n * 0.5;\ny = y + n / 2;\nvec3 v = vec3(1) * n;\ngl_FragData[0] = vec4(x, y, v.x, max(1, 0.5));",
            [3.0, 2.5, 3.0, 1.0],
        ),
        snippet(
            "重载函数",
            "float f(float x) { return x; }\nfloat f(vec2 x) { return x.x + 10.0; }\nfloat f(int x) { return float(x) + 100.0; }\nfloat f(float x, float y) { return x * y; }",
            "gl_FragData[0] = vec4(f(1.0), f(vec2(2.0)), f(3), f(4.0, 5.0));",
            [1.0, 12.0, 103.0, 20.0],
        ),
        Snippet {
            version: "330 compatibility",
            ..snippet(
                "用 sample、texture 当变量名",
                "float twice(float sample) { return sample * 2.0; }",
                "vec2 sample = vec2(1.0, 2.0);\nfloat texture = 4.0;\ngl_FragData[0] = vec4(sample, texture, twice(texture));",
                [1.0, 2.0, 4.0, 8.0],
            )
        },
        Snippet {
            version: "120",
            ..snippet(
                "用 texture 当采样器的名字",
                "uniform sampler2D texture;",
                "gl_FragData[0] = texture2D(texture, uv);",
                [0.5, 0.25, 0.125, 1.0],
            )
        },
    ].map(with_counter));
}

/// 每个小程序都声明 `frameCounter`；老版本也认。
fn with_counter(s: Snippet) -> Snippet {
    let decls = format!("uniform int frameCounter;\n{}", s.decls);
    // 测试里的几十个字符串，泄漏掉省得改成 String
    Snippet { decls: decls.leak(), ..s }
}

/// shaderpack-glsl / 老写法和编译器的缺口 / 算出来的值不变
#[test]
fn translated_code_computes_the_same_values() {
    const TOUCH: &str = "bool touch(inout int c) { c++; return true; }\nint bump(inout int c) { c += 10; return c; }";
    check_snippets(&[
        snippet(
            "二维数组：读写、整行复制、另一种声明写法",
            "const int T[2][3] = int[2][3](int[3](1, 2, 3), int[3](4, 5, 6));",
            "int m[2][3];
for (int i = 0; i < 2; i++) for (int j = 0; j < 3; j++) m[i][j] = i * 10 + j;
int row[3] = m[1];
float[3] b[2];
b[0][2] = 3.0;
b[1][2] = 7.0;
m[0][frameCounter] += 100;
gl_FragData[0] = vec4(T[1][0], m[0][1], row[2], b[1][2]);",
            // m[0][1] = 1 + 100，row 是 m[1] = 10、11、12
            [4.0, 101.0, 12.0, 7.0],
        ),
        snippet(
            "二维数组：变量当下标",
            "const int T[2][3] = int[2][3](int[3](1, 2, 3), int[3](4, 5, 6));",
            "int n = frameCounter;\ngl_FragData[0] = vec4(T[n][n], T[0][n + 1], T[n][0], T[n - 1][n]);",
            [5.0, 3.0, 4.0, 2.0],
        ),
        snippet(
            "inout 是进来复制、出去写回，不是引用",
            "float g;\nvoid h(inout float x) { x *= 2.0; g = 100.0; x += g; }",
            "g = 5.0;\nh(g);\ngl_FragData[0] = vec4(g, 0.0, 0.0, 1.0);",
            // x = 5 * 2 + 100；当成引用会得到 200
            [110.0, 0.0, 0.0, 1.0],
        ),
        snippet(
            "inout 的下标只在调用前算一次",
            "int i;\nvoid n(inout float v) { i = 2; v = 9.0; }",
            "float a[3];\na[0] = 1.0; a[1] = 2.0; a[2] = 3.0;\ni = frameCounter - 1;\nn(a[i]);\ngl_FragData[0] = vec4(a[0], a[1], a[2], float(i));",
            [9.0, 2.0, 3.0, 2.0],
        ),
        snippet(
            "inout 传打乱次序的分量",
            "void sw(inout vec2 p) { p = p * 10.0 + vec2(1.0, 0.0); }",
            "vec3 v = vec3(1.0, 2.0, 3.0);\nsw(v.yx);\ngl_FragData[0] = vec4(v, 1.0);",
            // p = (2, 1) → (21, 10)，写回 v.y、v.x
            [10.0, 21.0, 3.0, 1.0],
        ),
        snippet(
            "下标里的自增只算一次",
            "",
            "float a[3];\na[0] = 1.0; a[1] = 2.0; a[2] = 3.0;\nint k = frameCounter;\na[k++] += 5.0;\ngl_FragData[0] = vec4(a[0], a[1], a[2], float(k));",
            [1.0, 7.0, 3.0, 2.0],
        ),
        snippet(
            "短路：不该算的那边没有副作用",
            TOUCH,
            "int c = 0;
bool r1 = false && touch(c);
bool r2 = true || touch(c);
bool r3 = true && touch(c);
bool r4 = false || touch(c);
gl_FragData[0] = vec4(float(c), float(r1), float(r2), float(r3 && r4));",
            [2.0, 0.0, 1.0, 1.0],
        ),
        snippet(
            "短路：在条件、循环和 ?: 里",
            TOUCH,
            "int c = 0, n = 0, d = 0;
if (n > 100 && touch(c)) c = 50;
while (n < 3 && touch(n)) {}
float t = n > 100 ? float(bump(d)) : 4.0;
gl_FragData[0] = vec4(float(c), float(n), float(d), t);",
            [0.0, 3.0, 0.0, 4.0],
        ),
        snippet(
            "modf：负数、写到分量里",
            "",
            "float i;\nfloat f = modf(-2.75, i);\nvec3 q = vec3(0.0);\nfloat f2 = modf(5.5, q.y) + 10.0;\ngl_FragData[0] = vec4(f, i, f2, q.y);",
            [-0.75, -2.0, 10.5, 5.0],
        ),
        snippet(
            "^^：两边都算，优先级在 && 和 || 之间",
            TOUCH,
            "int c = 0;
bool x = touch(c) ^^ touch(c);
bool t = uv.x > 0.0, f = uv.x > 1.0;
bool p = t || t ^^ t;
bool q = f && t ^^ t;
gl_FragData[0] = vec4(float(c), float(x), float(p), float(q));",
            // p = t || (t ^^ t)，q = (f && t) ^^ t
            [2.0, 0.0, 1.0, 1.0],
        ),
        snippet(
            "循环、switch 的贯穿、do-while、整数除法",
            "",
            "int s = 0;
for (int i = 0; i < 10; i++) {
    if (i == 3) continue;
    if (i == 6) break;
    s += i;
}
int w = 0;
switch (frameCounter) {
    case 0: w += 1;
    case 1: w += 10;
    case 2: w += 100; break;
    default: w += 1000;
}
int n = 0;
do { n++; } while (n < 0);
gl_FragData[0] = vec4(float(s), float(w), float(n), float(-7 / 2));",
            // 0 + 1 + 2 + 4 + 5
            [12.0, 110.0, 1.0, -3.0],
        ),
        snippet(
            "矩阵按列存，左乘和右乘不同",
            "",
            "mat2 m = mat2(1.0, 2.0, 3.0, 4.0);\nvec2 v = vec2(5.0, 6.0);\ngl_FragData[0] = vec4(m * v, v * m);",
            [23.0, 34.0, 17.0, 39.0],
        ),
        snippet(
            "常用函数",
            "",
            "gl_FragData[0] = vec4(mod(-1.5, 4.0), fract(-0.25), atan(1.0, -1.0), smoothstep(0.0, 2.0, 0.5));",
            // atan(1, -1) = 3π/4；t = 0.25，t²(3 - 2t) = 0.15625
            [2.5, 0.75, 2.356_194_5, 0.156_25],
        ),
    ].map(with_counter));
}

// ───────────────────────── 翻译不了的说清楚 ─────────────────────────

/// shaderpack-glsl / 翻译不了的说清楚 / 不支持的功能
#[test]
fn unsupported_features_are_named_per_program() {
    let good = frag("330 compatibility", "0", "", "    gl_FragData[0] = vec4(uv, 0.0, 1.0);");
    let gsh = "#version 330 compatibility
layout(triangles) in;
layout(triangle_strip, max_vertices = 3) out;
void main() {
    for (int i = 0; i < 3; i++) { gl_Position = gl_in[i].gl_Position; EmitVertex(); }
    EndPrimitive();
}
";
    let counter = frag("430 compatibility", "0", "layout(binding = 0) uniform atomic_uint hits;", "    gl_FragData[0] = vec4(atomicCounter(hits));");
    let block = frag("430 compatibility", "0", "uniform Data { float value; } data;", "    gl_FragData[0] = vec4(data.value);");
    let files = [
        ("gbuffers_terrain.vsh", VSH),
        ("gbuffers_terrain.gsh", gsh),
        ("gbuffers_terrain.fsh", &*good),
        ("composite1.vsh", VSH),
        ("composite1.fsh", &*good),
        ("composite1.tcs", "void main() {}"),
        ("composite1.tes", "void main() {}"),
        ("composite2.vsh", VSH),
        ("composite2.fsh", &*counter),
        ("composite3.vsh", VSH),
        ("composite3.fsh", &*block),
        ("composite.vsh", VSH),
        ("composite.fsh", &*good),
    ];
    let t = shaderpack::translate(&load(&files));
    for (path, feature) in
        [("gbuffers_terrain", "几何着色器"), ("composite1", "曲面细分着色器"), ("composite2", "atomic_uint"), ("composite3", "自定义 uniform 块 Data")]
    {
        match t.programs.get(path) {
            Some(Outcome::Unsupported(v)) => {
                assert!(v.iter().any(|f| f.contains(feature)), "{path} 应该写着 {feature}，写的是 {v:?}")
            }
            o => panic!("{path} 应该标成不支持，得到 {o:?}"),
        }
    }
    let p = prog(&t, "composite");
    p.check(&p.draw(&Run::default()), 0, [0.25, 0.75, 0.0, 1.0]);
}

// ───────────────────────── 图像和 SSBO ─────────────────────────

/// SPIR-V 里的指令：操作码和后面的字。
fn ops(code: &[u32]) -> Vec<(u32, &[u32])> {
    let (mut at, mut out) = (5, Vec::new());
    while at < code.len() {
        let n = (code[at] >> 16).max(1) as usize;
        out.push((code[at] & 0xffff, &code[at + 1..(at + n).min(code.len())]));
        at += n;
    }
    out
}

/// 绑在 set 1 某个号上的存储图像的维数（1D 是 0，2D 是 1，3D 是 2）。
fn image_dim(code: &[u32], binding: u32) -> Option<u32> {
    let ops = ops(code);
    let decorated = |kind: u32, value: u32| ops.iter().filter(move |o| o.0 == 71 && o.1[1] == kind && o.1.get(2) == Some(&value)).map(|o| o.1[0]);
    // Binding 33、DescriptorSet 34
    let id = decorated(33, binding).find(|i| decorated(34, SAMPLER_SET).any(|x| x == *i))?;
    let pointer = ops.iter().find(|o| o.0 == 59 && o.1[1] == id)?.1[0];
    let image = ops.iter().find(|o| o.0 == 32 && o.1[0] == pointer)?.1[2];
    // OpTypeImage 的第 7 个字是 2：直接读写的
    let ty = ops.iter().find(|o| o.0 == 25 && o.1[0] == image)?.1;
    (ty[6] == 2).then_some(ty[2])
}

const VOXELS: &str = "image.vox = voxtex red_integer r8ui unsigned_int true false 32 32 32
image.sum = sumtex red_integer r32ui unsigned_int false false 16
bufferObject.0 = 1024
";

/// shaderpack-glsl / 图像和 SSBO / 顶点着色器写图像
#[test]
fn a_vertex_shader_writes_a_custom_image() {
    let vsh = "#version 430 compatibility
writeonly uniform uimage3D vox;
layout(r32ui) uniform coherent uimage1D sum;
out vec2 uv;
void put(writeonly uimage3D to, ivec3 at, uint v) { if (all(lessThan(at, imageSize(to)))) imageStore(to, at, uvec4(v)); }
void main() {
    put(vox, ivec3(gl_Vertex.xyz), 7u);
    uv = vec2(imageLoad(sum, 3).x);
    gl_Position = ftransform();
}
";
    let fsh = "#version 430 compatibility
in vec2 uv;
uniform usampler3D voxtex;
uniform sampler2D colortex1;
void main() { gl_FragData[0] = vec4(texelFetch(voxtex, ivec3(uv, 1), 0).x) + texture(colortex1, uv); }
";
    let pack = load(&[("shaders.properties", VOXELS), ("composite.vsh", vsh), ("composite.fsh", fsh)]);
    let t = shaderpack::translate(&pack);
    let Outcome::Ok(p) = &t.programs["composite"] else { panic!("{:?}", t.programs["composite"]) };
    let images: Vec<_> = p.manifest.images.iter().map(|i| (i.source.clone(), i.binding)).collect();
    // 两个采样器占 0～3
    let custom = |n: &str| ImageSource::Custom(n.into());
    assert_eq!(images, [(custom("sum"), 4), (custom("vox"), 5)], "{}", p.vertex_glsl);
    assert_eq!((image_dim(&p.vertex, 4), image_dim(&p.vertex, 5)), (Some(0), Some(2)), "{}", p.vertex_glsl);
    // 格式是实际建的，不是写的
    assert!(p.vertex_glsl.contains("r8ui") && p.vertex_glsl.contains("r32ui"), "{}", p.vertex_glsl);
    assert_eq!(p.manifest.samplers.iter().find(|s| s.name == "voxtex").map(|s| (s.dim, s.kind)), Some((3, SamplerKind::Uint)));
}

/// shaderpack-glsl / 图像和 SSBO / 原子操作（没有官方 shaderc 的那一半；有的在 `jar_shaderpack_pilots`）
#[test]
fn image_atomics_need_the_right_format() {
    let program = |body: &str| {
        let fsh = frag("430 compatibility", "0", "uniform uimage3D vox;\nuniform uimage1D sum;", body);
        let t = shaderpack::translate(&load(&[("shaders.properties", VOXELS), ("composite.vsh", VSH), ("composite.fsh", &fsh)]));
        t.programs["composite"].clone()
    };
    let o = program("    gl_FragData[0] = vec4(imageAtomicMax(vox, ivec3(0), 1u));");
    assert!(matches!(&o, Outcome::Error(e) if e.contains("vox") && e.contains("r32ui")), "{o:?}");
    let o = program("    gl_FragData[0] = vec4(imageAtomicMax(sum, 0, 1u));");
    assert!(matches!(&o, Outcome::Unsupported(v) if v[0].contains("原子操作")), "{o:?}");
}

/// shaderpack-glsl / 图像和 SSBO / std430 的块
#[test]
fn std430_blocks_keep_their_layout() {
    let csh = "#version 430 compatibility
layout(local_size_x = 4) in;
const ivec3 workGroups = ivec3(1, 1, 1);
struct Cell { vec3 at; float light; };
layout(std430, binding = 0) buffer B { uint n; vec4 list[]; } b;
void main() {
    uint i = gl_GlobalInvocationID.x;
    if (i < b.n) b.list[i].xy += vec2(1.0);
}
";
    let t = shaderpack::translate(&load(&[("shaders.properties", VOXELS), ("composite.csh", csh)]));
    let c = t.computes["composite"].as_ref().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.buffers.iter().map(|b| (b.number, b.binding)).collect::<Vec<_>>(), [(0, 0)]);
    let ops = ops(&c.code);
    // OpMemberDecorate Offset、OpDecorate ArrayStride
    assert!(ops.iter().any(|o| o.0 == 72 && o.1[1..] == [1, 35, 16]), "list 的偏移要是 16：{}", c.glsl);
    assert!(ops.iter().any(|o| o.0 == 71 && o.1[1..] == [6, 16]), "list 的步长要是 16：{}", c.glsl);
}

/// shaderpack-glsl / 图像和 SSBO / 没声明的
#[test]
fn undeclared_images_and_buffers_are_errors() {
    for (decl, body, name) in [
        ("uniform image2D nowhere;", "imageStore(nowhere, ivec2(0), vec4(1.0));", "nowhere"),
        ("layout(std430, binding = 5) buffer B { float v[4]; };", "v[1] = 1.0;", "bufferObject.5"),
        ("uniform uimage2D vox;", "imageStore(vox, ivec2(0), uvec4(1));", "vox"),
        ("uniform image3D vox;", "imageStore(vox, ivec3(0), vec4(1.0));", "vox"),
    ] {
        let fsh = frag("430 compatibility", "0", decl, &format!("    {body}\n    gl_FragData[0] = vec4(1.0);"));
        let t = shaderpack::translate(&load(&[("shaders.properties", VOXELS), ("composite.vsh", VSH), ("composite.fsh", &fsh)]));
        let o = &t.programs["composite"];
        assert!(matches!(o, Outcome::Error(e) if e.contains(name)), "{decl}：{o:?}");
    }
}

/// 在另一个线程里翻译一份片元源码，5 秒内要有结果。
fn translate_in_time(label: &str, fsh: Vec<u8>) -> Translated {
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let files = [("final.vsh", VSH.as_bytes().to_vec()), ("final.fsh", fsh)];
        let pack = Pack::load(&Source::from_files("t", files), &BTreeMap::new(), &env());
        let pack = pack.unwrap_or_else(|e| panic!("坏的着色器让整个包读不进：{e}"));
        let _ = send.send(shaderpack::translate_with(&pack, 1, None));
    });
    match recv.recv_timeout(Duration::from_secs(5)) {
        Ok(t) => t,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("{label}：5 秒还没有结果"),
        Err(e) => panic!("{label}：翻译的线程崩了（{e}）"),
    }
}

/// 拿来弄坏的源码：各种写法都有一点。
const VICTIM: &str = "#version 330 compatibility
#define SAMPLES 4 // [2 4 8]
#define sq(x) ((x) * (x))
#ifdef DISTANT_HORIZONS
const float scale = 2.0;
#else
const float scale = 1.0;
#endif
uniform sampler2D colortex0;
uniform sampler2D depthtex0;
uniform mat4 gbufferProjectionInverse;
uniform float frameTimeCounter;
varying vec2 uv;
struct Light { vec3 color; float power; };
const vec2 offsets[4] = vec2[4](vec2(0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0));
vec3 toView(vec3 p) {
    vec4 q = gbufferProjectionInverse * vec4(p * 2.0 - 1.0, 1.0);
    return q.xyz / q.w;
}
void add(inout Light l, const in vec3 c) { l.color += c; l.power++; }
/* DRAWBUFFERS:0 */
void main() {
    Light l = Light(vec3(0.0), 0.0);
    for (int i = 0; i < SAMPLES; i++) {
        vec4 c = texture2D(colortex0, uv + offsets[i] * 0.01);
        if (c.a < 0.5 && i > 0) continue;
        add(l, sq(c.rgb) * scale);
    }
    float z = texture2D(depthtex0, uv).r;
    l.color *= z < 1.0 ? length(toView(vec3(uv, z))) : sin(frameTimeCounter);
    gl_FragData[0] = vec4(l.color / max(l.power, 1.0), 1.0);
}
";

/// 固定种子的伪随机（xorshift64）。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// shaderpack-glsl / 翻译不了的说清楚 / 坏源码不崩（截断、改字符）
#[test]
fn broken_sources_always_return_a_result() {
    // 没弄坏的那份要能翻，不然下面测的都是同一个错误
    let whole = translate_in_time("原样", VICTIM.into());
    prog(&whole, "final");

    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let bytes = VICTIM.as_bytes();
    for i in 0..100 {
        let n = rng.below(bytes.len());
        let t = translate_in_time(&format!("第 {i} 份：截断到 {n} 字节"), bytes[..n].to_vec());
        assert!(t.programs.contains_key("final"), "截断到 {n} 字节后没有结果");
    }
    // 语法里有意义的字符，加上不是 UTF-8 的字节和 0
    let pool = b"(){}[];,.#\\\"'/*+-<>=&|^%?:!~ \n\t0159eExfuz_\x00\xff\xe4";
    for i in 0..150 {
        let mut b = bytes.to_vec();
        let mut changes = vec![];
        for _ in 0..1 + rng.below(4) {
            let (at, c) = (rng.below(b.len()), pool[rng.below(pool.len())]);
            b[at] = c;
            changes.push((at, c));
        }
        let t = translate_in_time(&format!("第 {i} 份：改了 {changes:?}"), b);
        assert!(t.programs.contains_key("final"), "改了 {changes:?} 后没有结果");
    }
}

/// shaderpack-glsl / 翻译不了的说清楚 / 坏源码不崩（1 万层括号、指数展开的宏）
#[test]
fn deep_nesting_and_exploding_macros_return_errors() {
    const N: usize = 10_000;
    let wrap = |decls: &str, body: &str| frag("330 compatibility", "0", decls, body).into_bytes();
    let nest = |open: &str, middle: &str, close: &str| format!("{}{middle}{}", open.repeat(N), close.repeat(N));
    let double = |first: &str, step: &dyn Fn(usize) -> String| {
        (1..=40).fold(first.to_string(), |s, i| s + &step(i))
    };
    let cases = [
        ("圆括号", wrap("", &format!("float x = {};", nest("(", "1.0", ")")))),
        ("没有闭合的圆括号", wrap("", &format!("float x = {}1.0;", "(".repeat(N)))),
        ("花括号", wrap("", &nest("{", "", "}"))),
        ("if", wrap("", &nest("if (uv.x > 0.0) ", ";", ""))),
        ("函数调用", wrap("", &format!("float x = {};", nest("sin(", "1.0", ")")))),
        ("下标", wrap("float a[2];", &format!("float x = {};", nest("a[int(", "0", ")]")))),
        ("负号", wrap("", &format!("float x = {}1.0;", "- ".repeat(N)))),
        ("?:", wrap("", &format!("float x = {}1.0;", "uv.x > 0.0 ? 1.0 : ".repeat(N)))),
        ("#if 里的括号", wrap(&format!("#if {}\n#endif", nest("(", "1", ")")), "gl_FragData[0] = vec4(1.0);")),
        // 每层翻一倍，40 层
        (
            "不带参数的宏",
            wrap(&double("#define A0 1.0 +\n", &|i| format!("#define A{i} A{0} A{0}\n", i - 1)), "float x = A40 0.0;"),
        ),
        (
            "带参数的宏",
            wrap(&double("#define A0(x) x + x\n", &|i| format!("#define A{i}(x) A{0}(x + x)\n", i - 1)), "float x = A40(1.0);"),
        ),
        (
            "#if 里的宏",
            wrap(&(double("#define A0 1 +\n", &|i| format!("#define A{i} A{0} A{0}\n", i - 1)) + "#if A40 0\n#endif"), ""),
        ),
    ];
    for (label, fsh) in cases {
        let t = translate_in_time(label, fsh);
        match t.programs.get("final") {
            // 层数、展开次数都有上限（design.md D9）；没崩、按时回来就行，成功也可以
            Some(Outcome::Error(e)) => assert!(!e.is_empty(), "{label}：错误没有写原因"),
            Some(Outcome::Ok(_)) => {}
            o => panic!("{label}：得到 {o:?}"),
        }
    }
}

// ───────────────────────── 确定的结果和磁盘缓存 ─────────────────────────

/// 有选项、有好几个程序的包，缓存和确定性用。
fn cached_files() -> Vec<(String, String)> {
    let mut files = vec![];
    for i in 0..12 {
        let name = if i == 0 { "composite".to_string() } else { format!("composite{i}") };
        let decls = format!(
            "//#define BRIGHT\nuniform sampler2D colortex{i};\nuniform sampler2D noisetex;\nuniform float frameTimeCounter;\nuniform vec3 {};",
            if i % 2 == 0 { "cameraPosition" } else { "sunPosition" }
        );
        let body = format!(
            "vec4 c = texture2D(colortex{i}, uv) + texture2D(noisetex, uv * {i}.0);
#ifdef BRIGHT
c *= 2.0;
#endif
gl_FragData[0] = c * frameTimeCounter + {}.x;",
            if i % 2 == 0 { "cameraPosition" } else { "sunPosition" }
        );
        files.push((format!("{name}.vsh"), VSH.to_string()));
        files.push((format!("{name}.fsh"), frag("330 compatibility", "0", &decls, &body)));
    }
    files
}

fn load_owned(files: &[(String, String)], changed: &[(&str, &str)], env: &Env) -> Pack {
    load_with(&files.iter().map(|(p, s)| (p.as_str(), s.as_str())).collect::<Vec<_>>(), changed, env)
}

fn all_ok(t: &Translated, count: usize) {
    assert_eq!(t.programs.len(), count);
    for (path, o) in &t.programs {
        assert!(matches!(o, Outcome::Ok(_)), "{path} 没翻译成：{o:?}");
    }
}

/// shaderpack-glsl / 确定的结果和磁盘缓存 / 结果确定
#[test]
fn result_does_not_depend_on_thread_count() {
    let files = cached_files();
    let one = shaderpack::translate_with(&load_owned(&files, &[], &env()), 1, None);
    all_ok(&one, 12);
    for _ in 0..3 {
        let eight = shaderpack::translate_with(&load_owned(&files, &[], &env()), 8, None);
        assert_eq!(one.frame, eight.frame);
        for (path, o) in &one.programs {
            assert!(eight.programs.get(path) == Some(o), "{path} 和单线程的结果不同");
        }
        assert!(one == eight);
    }
}

/// 测试用的缓存目录，用完删掉。
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("rmc-test-shaderpack-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn cache_files(&self) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().path());
        entries.filter(|p| p.extension().is_some_and(|e| e == "rmcsp")).collect()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cached(pack: &Pack, dir: &Path, want: CacheStatus, what: &str) -> Translated {
    let (t, status) = shaderpack::translate_cached(pack, dir, None);
    assert_eq!(status, want, "{what}");
    t
}

/// shaderpack-glsl / 确定的结果和磁盘缓存 / 命中和失效
#[test]
fn cache_hits_until_options_or_files_change() {
    use CacheStatus::{Hit, Miss};
    let dir = TempDir::new("hit");
    let mut files = cached_files();
    let first = cached(&load_owned(&files, &[], &env()), &dir.0, Miss, "第一遍");
    all_ok(&first, 12);
    let second = cached(&load_owned(&files, &[], &env()), &dir.0, Hit, "第二遍");
    assert!(first == second, "缓存读回来的不一样");

    // 改一个选项
    let pack = load_owned(&files, &[("BRIGHT", "true")], &env());
    assert_eq!(pack.options.value("BRIGHT").as_deref(), Some("true"), "选项没有改成");
    let bright = cached(&pack, &dir.0, Miss, "改了选项");
    all_ok(&bright, 12);
    assert!(first != bright, "改了选项，结果应该变");
    assert!(bright == shaderpack::translate(&pack), "改了选项后的结果不对");

    // 改环境
    let other = Env { distant_horizons: !env().distant_horizons, ..env() };
    cached(&load_owned(&files, &[], &other), &dir.0, Miss, "改了环境宏");

    // 改一个文件
    let fsh = &mut files.iter_mut().find(|(p, _)| p == "composite5.fsh").unwrap().1;
    *fsh = fsh.replace("frameTimeCounter +", "frameTimeCounter -");
    let pack = load_owned(&files, &[], &env());
    let changed = cached(&pack, &dir.0, Miss, "改了文件");
    assert!(first.programs["composite5"] != changed.programs["composite5"], "改了文件，结果应该变");
    assert!(changed == shaderpack::translate(&pack), "改了文件后的结果不对");
}

/// shaderpack-glsl / 确定的结果和磁盘缓存 / 坏缓存
#[test]
fn damaged_cache_is_replaced() {
    use CacheStatus::{Hit, Miss};
    let dir = TempDir::new("bad");
    let pack = load_owned(&cached_files(), &[], &env());
    let right = cached(&pack, &dir.0, Miss, "第一遍");
    all_ok(&right, 12);
    let [file] = &dir.cache_files()[..] else { panic!("应该正好有一个 .rmcsp 文件：{:?}", dir.cache_files()) };
    let good = std::fs::read(file).unwrap();

    let flip = |at: usize| {
        let mut b = good.clone();
        for v in &mut b[at..at + 4] {
            *v ^= 0x5a;
        }
        b
    };
    let n = good.len();
    let cases = [
        ("截断一半", good[..n / 2].to_vec()),
        ("少最后一个字节", good[..n - 1].to_vec()),
        ("开头几个字节改了", flip(0)),
        ("前四分之一处改了", flip(n / 4)),
        ("正中改了", flip(n / 2)),
        ("末尾几个字节改了", flip(n - 4)),
        ("空文件", vec![]),
    ];
    for (what, bytes) in cases {
        std::fs::write(file, bytes).unwrap();
        assert!(cached(&pack, &dir.0, Miss, what) == right, "{what}：重新翻译的结果不对");
        // 换成了好的
        assert!(cached(&pack, &dir.0, Hit, what) == right, "{what}：换上的缓存不对");
    }
}

// ───────────────────────── 标准 uniform 名字表 ─────────────────────────

/// Iris 82c5f0ad net/irisshaders/iris/uniforms/ 下各个 `add*Uniforms` 登记的名字和 GLSL 类型。
/// 没有抄的：`iris_` 开头的内部名字；没有地方调用的 HardcodedCustomUniforms 和
/// `addExternallyManagedUniforms116`（u_ModelScale、u_TextureScale）。
const IRIS_UNIFORMS: &[(&str, &[&str])] = &[
    (
        "bool",
        &[
            // CommonUniforms
            "hideGUI",
            "isRightHanded",
            "is_sneaking",
            "is_sprinting",
            "is_hurt",
            "is_invisible",
            "is_burning",
            "is_on_ground",
            // IrisExclusiveUniforms
            "feetInWater",
            "inSwimmingAnimation",
            "isRiding",
            "isElytraFlying",
            "vehicleInWater",
            "heavyFog",
            "firstPersonCamera",
            "isSpectator",
            "hasCeiling",
            "hasSkylight",
        ],
    ),
    (
        "int",
        &[
            // BiomeUniforms
            "biome",
            "biome_category",
            "biome_precipitation",
            // CommonUniforms
            "entityId",
            "renderStage",
            "gtextureId",
            "textureReloadCount",
            "isEyeInWater",
            "blockEntityId",
            "currentRenderedItemId",
            "anisotropicFiltering",
            "dhRenderDistance",
            // FogUniforms
            "fogMode",
            "fogShape",
            // IdMapUniforms
            "heldItemId",
            "heldItemId2",
            "heldBlockLightValue",
            "heldBlockLightValue2",
            // IrisExclusiveUniforms
            "currentColorSpace",
            "textureFilteringMode",
            "vehicleId",
            "currentSelectedBlockId",
            "seaLevel",
            "bedrockLevel",
            "heightLimit",
            "logicalHeightLimit",
            // SystemTimeUniforms、WorldTimeUniforms
            "frameCounter",
            "worldTime",
            "worldDay",
            "moonPhase",
        ],
    ),
    (
        "float",
        &[
            // BiomeUniforms
            "rainfall",
            "temperature",
            // CameraUniforms
            "near",
            "far",
            "eyeAltitude",
            // CelestialUniforms
            "sunAngle",
            "shadowAngle",
            // CommonUniforms
            "alphaTestRef",
            "blindness",
            "darknessFactor",
            "darknessLightFactor",
            "nightVision",
            "screenBrightness",
            "pi",
            "playerMood",
            "constantMood",
            "rainStrength",
            "wetness",
            "dhFarPlane",
            "dhNearPlane",
            // FogUniforms
            "fogDensity",
            "fogStart",
            "fogEnd",
            // IrisExclusiveUniforms
            "chunkFadeTimeInv",
            "thunderStrength",
            "glintAlpha",
            "currentPlayerHealth",
            "maxPlayerHealth",
            "currentPlayerHunger",
            "maxPlayerHunger",
            "endFlashIntensity",
            "previousEndFlashIntensity",
            "currentPlayerArmor",
            "maxPlayerArmor",
            "currentPlayerAir",
            "maxPlayerAir",
            "cloudTime",
            "cloudHeight",
            "ambientLight",
            // SystemTimeUniforms、ViewportUniforms
            "frameTime",
            "frameTimeCounter",
            "viewHeight",
            "viewWidth",
            "aspectRatio",
        ],
    ),
    ("ivec2", &["atlasSize", "gtextureSize", "eyeBrightness", "eyeBrightnessSmooth", "currentYearTime"]),
    ("ivec3", &["cameraPositionInt", "previousCameraPositionInt", "currentDate", "currentTime"]),
    ("ivec4", &["blendFunc"]),
    (
        "vec3",
        &[
            // CameraUniforms
            "cameraPosition",
            "previousCameraPosition",
            "cameraPositionFract",
            "previousCameraPositionFract",
            // CelestialUniforms
            "sunPosition",
            "moonPosition",
            "shadowLightPosition",
            "endFlashPosition",
            "upPosition",
            // CommonUniforms、FogUniforms
            "skyColor",
            "fogColor",
            // IdMapUniforms
            "heldBlockLightColor",
            "heldBlockLightColor2",
            // IrisExclusiveUniforms
            "vehicleLookVector",
            "relativeVehiclePosition",
            "currentSelectedBlockPos",
            "eyePosition",
            "relativeEyePosition",
            "playerLookVector",
            "playerBodyVector",
        ],
    ),
    ("vec4", &["entityColor", "lightningBoltPosition"]),
    (
        "mat4",
        &[
            // ExternallyManagedUniforms
            "u_ModelViewProjectionMatrix",
            // MatrixUniforms
            "gbufferModelView",
            "gbufferModelViewInverse",
            "gbufferPreviousModelView",
            "gbufferProjection",
            "gbufferProjectionInverse",
            "gbufferPreviousProjection",
            "dhProjection",
            "dhProjectionInverse",
            "dhPreviousProjection",
            "shadowModelView",
            "shadowModelViewInverse",
            "shadowProjection",
            "shadowProjectionInverse",
        ],
    ),
];

/// shaderpack-glsl / 标准 uniform 名字表 / 表是完整的（和 Iris 源码对照的那一半）
#[test]
fn standard_uniform_table_covers_iris() {
    let table = shaderpack::uniforms::table();
    let mut seen = BTreeSet::new();
    for u in table {
        assert!(seen.insert(u.name), "{} 重名", u.name);
        assert!(!u.meaning.trim().is_empty(), "{} 没有写含义", u.name);
        if let Some(why) = u.missing {
            assert!(!why.trim().is_empty(), "{} 给不出，但没有写原因", u.name);
        }
    }
    let mut bad = vec![];
    for (ty, list) in IRIS_UNIFORMS {
        for name in *list {
            match shaderpack::uniforms::find(name) {
                None => bad.push(format!("没有 {ty} {name}")),
                Some(u) if u.ty != *ty => bad.push(format!("{name} 是 {}，Iris 是 {ty}", u.ty)),
                Some(_) => {}
            }
        }
    }
    assert!(bad.is_empty(), "{} 处和 Iris 不一致：\n{}", bad.len(), bad.join("\n"));
}
