//! 能力 shaderpack-loader 的场景测试（最后一条需求「真实的包读得进」在 jar_shaderpack_pilots）。
//! 小光影包都写在内存里；要测文件夹和 zip 的写到系统临时目录的 `rmc-test-` 目录，测完删掉。

use shaderpack::options::{Screen, read_config, write_config};
use shaderpack::{
    AlphaTest, BlendFactor, BlendMode, BlockState, CloudSetting, CompareFunc, CustomUniforms, Env, Extent, OptionKind,
    OptionValue, Pack, ProgramSet, RenderLayer, ScreenElement, Source, Stage, StageTexture, Texture, TextureDim,
    TextureStage, Value,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const VSH: &str = "#version 330 compatibility\nvoid main() { gl_Position = ftransform(); }\n";
const FSH: &str = "#version 330 compatibility\nvoid main() { gl_FragData[0] = vec4(1.0); }\n";

// ---------------------------------------------------------------- 公用函数

/// 系统临时目录里的新目录，离开作用域时删掉。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-shaderpack-{}-{nanos}-{n}", std::process::id()));
        // create_dir 遇到已有的目录会失败，不会误用别人的
        std::fs::create_dir(&dir).unwrap();
        TempDir(dir)
    }

    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// 写一个 zip，每个文件名前面加 `prefix`。
fn write_zip(path: &Path, prefix: &str, files: &[(&str, &str)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, text) in files {
        z.start_file(format!("{prefix}{name}"), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn try_load(files: &[(&str, &str)], changed: &[(&str, &str)]) -> shaderpack::Result<Pack> {
    let source = Source::from_files("test", files.iter().map(|(p, t)| (*p, *t)));
    Pack::load(&source, &map(changed), &Env::default())
}

#[track_caller]
fn load(files: &[(&str, &str)], changed: &[(&str, &str)]) -> Pack {
    match try_load(files, changed) {
        Ok(p) => p,
        Err(e) => panic!("包应该读得进：{e}"),
    }
}

/// 只有一份 `shaders.properties` 和一个 `final` 程序的包。
#[track_caller]
fn load_props(props: &str) -> Pack {
    load(&[("final.vsh", VSH), ("final.fsh", FSH), ("shaders.properties", props)], &[])
}

fn names(set: &ProgramSet) -> Vec<&str> {
    set.programs.keys().map(|s| s.as_str()).collect()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// 一个阶段展开后的源码：（文件，行号，内容），不要空行。
#[track_caller]
fn lines(set: &ProgramSet, program: &str, stage: Stage) -> Vec<(String, u32, String)> {
    let text = match &set.programs[program].stages[&stage] {
        Ok(t) => t,
        Err(e) => panic!("{program} 应该展开得了：{e}"),
    };
    text.lines
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| (l.file.to_string(), l.line, l.text.trim().to_string()))
        .collect()
}

/// 片元着色器展开后的各行内容。
#[track_caller]
fn fragment(set: &ProgramSet, program: &str) -> Vec<String> {
    lines(set, program, Stage::Fragment).into_iter().map(|(_, _, t)| t).collect()
}

/// 片元着色器展开时的错误。
#[track_caller]
fn fragment_error(set: &ProgramSet, program: &str) -> String {
    match &set.programs[program].stages[&Stage::Fragment] {
        Ok(_) => panic!("{program} 的 include 应该出错"),
        Err(e) => e.0.clone(),
    }
}

fn warnings_about<'a>(pack: &'a Pack, word: &str) -> Vec<&'a String> {
    pack.warnings.iter().filter(|w| w.contains(word)).collect()
}

#[track_caller]
fn assert_near(got: f32, want: f64, tolerance: f64, what: &str) {
    assert!((got as f64 - want).abs() <= tolerance, "{what}：得到 {got}，应为 {want}");
}

#[track_caller]
fn float(values: &BTreeMap<String, Value>, name: &str) -> f32 {
    match values.get(name) {
        Some(Value::Float(v)) => *v,
        other => panic!("{name} 应该是浮点数，得到 {other:?}"),
    }
}

// ---------------------------------------------------------------- 读光影包的文件

/// 三种来源共用的包。
const SMALL_PACK: &[(&str, &str)] = &[
    ("composite.vsh", VSH),
    ("composite.fsh", "#version 330 compatibility\n#include \"/lib/common.glsl\"\nvoid main() {}\n"),
    ("world-1/final.vsh", VSH),
    ("world-1/final.fsh", FSH),
    ("lib/common.glsl", "#define A\n#ifdef A\n#endif\n#define D 2 // 档位 [1 2 4]\n"),
    ("shaders.properties", "sliders = D\n"),
];

// shaderpack-loader / 读光影包的文件 / 文件夹和 zip 读出来一样
#[test]
fn folder_and_zips_read_the_same() {
    let tmp = TempDir::new();
    let folder = tmp.join("folder");
    for (name, text) in SMALL_PACK {
        write_file(&folder.join("shaders").join(name), text);
    }
    // 包根以外的文件不算包的内容
    write_file(&folder.join("README.txt"), "read me");
    let plain = tmp.join("plain.zip");
    write_zip(&plain, "shaders/", SMALL_PACK);
    let nested = tmp.join("nested.zip");
    write_zip(&nested, "Some-Pack-master/shaders/", SMALL_PACK);

    let sources = [&folder, &plain, &nested].map(|p| Source::open(p).unwrap());
    let mut want: Vec<&str> = SMALL_PACK.iter().map(|(n, _)| *n).collect();
    want.sort();
    for s in &sources {
        assert_eq!(s.paths().collect::<Vec<_>>(), want);
        assert_eq!(s.hash(), sources[0].hash());
        let pack = match Pack::load(s, &BTreeMap::new(), &Env::default()) {
            Ok(p) => p,
            Err(e) => panic!("{} 应该读得进：{e}", s.name),
        };
        assert_eq!(pack.sets.keys().collect::<Vec<_>>(), ["", "world-1"], "{}", s.name);
        assert_eq!(names(&pack.sets[""]), ["composite"], "{}", s.name);
        assert_eq!(names(&pack.sets["world-1"]), ["final"], "{}", s.name);
        assert_eq!(pack.options.defs.keys().collect::<Vec<_>>(), ["A", "D"], "{}", s.name);
        assert_eq!(pack.options.defs["A"].kind, OptionKind::Bool { default: true });
        assert_eq!(pack.options.defs["D"].kind, OptionKind::String { default: "2".into(), allowed: strings(&["1", "2", "4"]) });
    }

    // 哈希真的看内容：改一个字节就不同
    let mut changed = SMALL_PACK.to_vec();
    changed[5].1 = "sliders = A\n";
    let changed = Source::from_files("folder", changed);
    assert_ne!(changed.hash(), sources[0].hash());
}

// shaderpack-loader / 读光影包的文件 / 坏包返回错误
#[test]
fn broken_packs_return_errors() {
    let tmp = TempDir::new();
    let whole = tmp.join("whole.zip");
    write_zip(&whole, "shaders/", SMALL_PACK);
    // 没截断时读得进，下面的失败才说明问题
    Source::open(&whole).unwrap();
    let bytes = std::fs::read(&whole).unwrap();
    for keep in [0, bytes.len() / 2, bytes.len() - 30] {
        let cut = tmp.join("truncated.zip");
        std::fs::write(&cut, &bytes[..keep]).unwrap();
        let e = Source::open(&cut).expect_err("截断的 zip 应该报错");
        assert!(e.0.contains("truncated.zip"), "只留 {keep} 字节：{e}");
    }

    write_file(&tmp.join("empty/readme.txt"), "这里没有着色器");
    let e = Source::open(&tmp.join("empty")).expect_err("没有 shaders 目录应该报错");
    assert!(e.0.contains("shaders"), "{e}");

    let e = Source::open(&tmp.join("missing.zip")).expect_err("不存在的路径应该报错");
    assert!(e.0.contains("missing.zip"), "{e}");
}

// shaderpack-loader / 读光影包的文件 / 往包外指的路径
#[test]
fn paths_out_of_the_pack_are_refused() {
    const ESCAPING: &str = "#version 330 compatibility\n#include \"/../../../secret.glsl\"\nvoid main() {}\n";
    let tmp = TempDir::new();
    let zip_path = tmp.join("evil.zip");
    let evil = "../../evil.txt";
    write_zip(&zip_path, "shaders/", &[("final.vsh", VSH), ("final.fsh", ESCAPING), (evil, "SECRET_MARK")]);
    // 先确认写进 zip 的名字没有被改干净
    let archive = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
    assert!(archive.file_names().any(|n| n == "shaders/../../evil.txt"));

    // 文件夹的包外面真放着这个文件，每一层都放
    let folder = tmp.join("a/b/pack");
    write_file(&folder.join("shaders/final.vsh"), VSH);
    write_file(&folder.join("shaders/final.fsh"), ESCAPING);
    for outside in ["secret.glsl", "a/secret.glsl", "a/b/secret.glsl", "a/b/pack/secret.glsl"] {
        write_file(&tmp.join(outside), "SECRET_MARK\n");
    }

    for path in [&zip_path, &folder] {
        let source = Source::open(path).unwrap();
        assert_eq!(source.paths().collect::<Vec<_>>(), ["final.fsh", "final.vsh"]);
        let pack = match Pack::load(&source, &BTreeMap::new(), &Env::default()) {
            Ok(p) => p,
            Err(e) => panic!("include 出错只坏一个程序：{e}"),
        };
        let e = fragment_error(&pack.sets[""], "final");
        assert!(e.contains("final.fsh:2") && e.contains("secret.glsl"), "{e}");
        assert!(!e.contains("SECRET_MARK"), "{e}");
    }
}

// ---------------------------------------------------------------- 程序清单

// shaderpack-loader / 程序清单 / 认程序和编号
#[test]
fn recognizes_program_names_and_numbers() {
    let pack = load(
        &[
            ("gbuffers_terrain.vsh", VSH),
            ("gbuffers_terrain.fsh", FSH),
            ("composite.fsh", FSH),
            ("composite7.vsh", VSH),
            ("composite7.fsh", FSH),
            ("deferred4_a.csh", "#version 430\nlayout(local_size_x = 1) in;\nvoid main() {}\n"),
            ("composite100.fsh", FSH),
            ("notes.fsh", FSH),
        ],
        &[],
    );
    let set = &pack.sets[""];
    assert_eq!(names(set), ["composite", "composite7", "deferred4", "gbuffers_terrain"]);

    let stages = |name: &str| set.programs[name].stages.keys().copied().collect::<Vec<_>>();
    assert_eq!(stages("gbuffers_terrain"), [Stage::Vertex, Stage::Fragment]);
    assert_eq!(stages("composite7"), [Stage::Vertex, Stage::Fragment]);

    let deferred = &set.programs["deferred4"];
    assert_eq!(deferred.compute.keys().collect::<Vec<_>>(), ["_a"]);
    assert!(!deferred.stages.contains_key(&Stage::Vertex) && !deferred.stages.contains_key(&Stage::Fragment));
    assert!(set.get("deferred4").is_some());

    // 缺的顶点着色器用内置的那份，内容照 Iris ProgramSet.readProgramSource
    assert_eq!(stages("composite"), [Stage::Vertex, Stage::Fragment]);
    let vertex: Vec<String> = lines(set, "composite", Stage::Vertex).into_iter().map(|(_, _, t)| t).collect();
    assert!(vertex.iter().any(|l| l == "gl_Position = ftransform();"), "{vertex:?}");
    assert!(vertex.iter().any(|l| l == "irs_texCoords[0] = gl_TextureMatrix[0] * gl_MultiTexCoord0;"), "{vertex:?}");
    assert_eq!(set.get("composite").unwrap().path(), "composite");
}

// shaderpack-loader / 程序清单 / 维度目录代替根目录
#[test]
fn dimension_folder_replaces_root() {
    let pack = load(
        &[
            ("final.vsh", VSH),
            ("final.fsh", FSH),
            ("composite.vsh", VSH),
            ("composite.fsh", FSH),
            ("world-1/final.vsh", VSH),
            ("world-1/final.fsh", "#version 330 compatibility\nvoid main() { /* nether */ }\n"),
        ],
        &[],
    );
    let overworld = pack.dimension("minecraft:overworld").unwrap();
    assert_eq!((overworld.dir.as_str(), names(overworld)), ("", vec!["composite", "final"]));

    let nether = pack.dimension("minecraft:the_nether").unwrap();
    assert_eq!((nether.dir.as_str(), names(nether)), ("world-1", vec!["final"]));
    assert!(nether.get("composite").is_none());
    assert_eq!(nether.get("final").unwrap().path(), "world-1/final");
    assert_eq!(lines(nether, "final", Stage::Fragment)[0].0, "world-1/final.fsh");
}

// shaderpack-loader / 程序清单 / dimension.properties
#[test]
fn dimension_properties_choose_folders() {
    let pack = load(
        &[
            ("dimension.properties", "dimension.dark = minecraft:the_nether mymod:cave\ndimension.main = *\n"),
            ("dark/final.vsh", VSH),
            ("dark/final.fsh", FSH),
            ("main/composite.vsh", VSH),
            ("main/composite.fsh", FSH),
        ],
        &[],
    );
    for id in ["minecraft:the_nether", "mymod:cave"] {
        let set = pack.dimension(id).unwrap();
        assert_eq!((set.dir.as_str(), names(set)), ("dark", vec!["final"]), "{id}");
    }
    for id in ["minecraft:overworld", "minecraft:the_end", "mymod:sky"] {
        let set = pack.dimension(id).unwrap();
        assert_eq!((set.dir.as_str(), names(set)), ("main", vec!["composite"]), "{id}");
    }
}

// shaderpack-loader / 程序清单 / 缺的程序往回找
#[test]
fn missing_programs_fall_back() {
    let pack = load(
        &[
            ("gbuffers_textured_lit.vsh", VSH),
            ("gbuffers_textured_lit.fsh", FSH),
            ("gbuffers_basic.vsh", VSH),
            ("gbuffers_basic.fsh", FSH),
        ],
        &[],
    );
    let set = &pack.sets[""];
    let resolve = |name: &str| set.resolve(name).map(|p| p.name.as_str());
    assert!(set.get("gbuffers_water").is_none());
    assert_eq!(resolve("gbuffers_water"), Some("gbuffers_textured_lit"));
    assert_eq!(resolve("gbuffers_skybasic"), Some("gbuffers_basic"));
    assert_eq!(resolve("shadow"), None);
}

// ---------------------------------------------------------------- 展开 include

// shaderpack-loader / 展开 include / 相对和绝对路径
#[test]
fn includes_relative_and_absolute() {
    let pack = load(
        &[
            ("world0/final.vsh", VSH),
            ("world0/final.fsh", "#version 330 compatibility\n#include \"/lib/a.glsl\"\nvoid main() {}\n"),
            ("lib/a.glsl", "float inA = 1.0;\n#include \"sub/../b.glsl\"\nfloat afterB = 3.0;\n"),
            ("lib/b.glsl", "float inB = 2.0;\n"),
        ],
        &[],
    );
    let got = lines(pack.dimension("minecraft:overworld").unwrap(), "final", Stage::Fragment);
    let want = [
        ("world0/final.fsh", 1, "#version 330 compatibility"),
        ("lib/a.glsl", 1, "float inA = 1.0;"),
        ("lib/b.glsl", 1, "float inB = 2.0;"),
        ("lib/a.glsl", 3, "float afterB = 3.0;"),
        ("world0/final.fsh", 3, "void main() {}"),
    ];
    assert_eq!(got, want.map(|(f, l, t)| (f.to_string(), l, t.to_string())));
}

// shaderpack-loader / 展开 include / 环和缺文件
#[test]
fn include_cycles_and_missing_files_break_one_program() {
    let pack = load(
        &[
            ("composite.vsh", VSH),
            ("composite.fsh", "#version 330 compatibility\n#include \"/a.glsl\"\nvoid main() {}\n"),
            ("a.glsl", "float a;\n#include \"/b.glsl\"\n"),
            ("b.glsl", "float b;\nfloat b2;\n#include \"/a.glsl\"\n"),
            ("composite1.vsh", VSH),
            ("composite1.fsh", "#version 330 compatibility\n\n\n#include \"/no.glsl\"\nvoid main() {}\n"),
            ("final.vsh", VSH),
            ("final.fsh", FSH),
        ],
        &[],
    );
    let set = &pack.sets[""];
    // 环从哪一头报都行，但要指着构成环的那一行 include
    let e = fragment_error(set, "composite");
    assert!(e.contains("a.glsl:2") || e.contains("b.glsl:3"), "{e}");
    let e = fragment_error(set, "composite1");
    assert!(e.contains("composite1.fsh:4") && e.contains("no.glsl"), "{e}");

    // 出错的程序没坏的阶段和别的程序照常可用
    assert!(set.programs["composite"].stages[&Stage::Vertex].is_ok());
    assert!(set.get("final").is_some());
    assert_eq!(fragment(set, "final")[1], "void main() { gl_FragData[0] = vec4(1.0); }");
}

// ---------------------------------------------------------------- 选项

/// 规格「认出选项」里的那份源码。
const OPTIONS_FSH: &str = "#version 330 compatibility
#define A
//#define B // 说明
#define C
#define D 2 // 档位 [1 2 4]
const int shadowMapResolution = 2048; // [1024 2048]
const int other = 3; // [3 4]
#ifdef A
float a = 1.0;
#endif
#ifndef B
float b = 1.0;
#endif
void main() {}
";

fn options_pack(changed: &[(&str, &str)]) -> Pack {
    load(&[("composite.vsh", VSH), ("composite.fsh", OPTIONS_FSH)], changed)
}

// shaderpack-loader / 选项 / 认出选项
#[test]
fn finds_options_in_source() {
    let pack = options_pack(&[]);
    let defs = &pack.options.defs;
    assert_eq!(defs.keys().collect::<Vec<_>>(), ["A", "B", "D", "shadowMapResolution"]);
    assert_eq!(defs["A"].kind, OptionKind::Bool { default: true });
    assert_eq!(defs["B"].kind, OptionKind::Bool { default: false });
    assert_eq!(defs["B"].comment.as_deref(), Some("说明"));
    assert_eq!(defs["D"].kind, OptionKind::String { default: "2".into(), allowed: strings(&["1", "2", "4"]) });
    assert_eq!(defs["D"].comment.as_deref(), Some("档位"));
    assert_eq!(
        defs["shadowMapResolution"].kind,
        OptionKind::String { default: "2048".into(), allowed: strings(&["1024", "2048"]) }
    );

    assert!(pack.options.changed.is_empty());
    let values = ["A", "B", "D", "shadowMapResolution", "C", "other"].map(|n| pack.options.value(n));
    assert_eq!(values.each_ref().map(|v| v.as_deref()), [Some("true"), Some("false"), Some("2"), Some("2048"), None, None]);
}

// shaderpack-loader / 选项 / 改选项
#[test]
fn changed_options_edit_their_lines() {
    let before = fragment(&options_pack(&[]).sets[""], "composite");
    // 默认值不动源码
    assert_eq!(before, OPTIONS_FSH.lines().map(|l| l.trim()).collect::<Vec<_>>());

    let pack = options_pack(&[("A", "false"), ("B", "true"), ("D", "4"), ("shadowMapResolution", "1024")]);
    let after = fragment(&pack.sets[""], "composite");
    assert_eq!(after.len(), before.len());
    assert_eq!(after[1], "//#define A");
    assert_eq!(after[2], "#define B // 说明");
    // 值后面的注释 Iris 会换掉，不管它
    assert_eq!(after[4].split_whitespace().take(3).collect::<Vec<_>>(), ["#define", "D", "4"]);
    assert_eq!(after[5].split("//").next().unwrap().trim(), "const int shadowMapResolution = 1024;");
    for i in (0..before.len()).filter(|i| ![1, 2, 4, 5].contains(i)) {
        assert_eq!(after[i], before[i], "第 {} 行不该变", i + 1);
    }

    let changed = [
        ("A", OptionValue::Bool(false)),
        ("B", OptionValue::Bool(true)),
        ("D", OptionValue::String("4".into())),
        ("shadowMapResolution", OptionValue::String("1024".into())),
    ];
    assert_eq!(pack.options.changed, changed.map(|(k, v)| (k.to_string(), v)).into());
}

// shaderpack-loader / 选项 / 默认值对不上的选项
#[test]
fn conflicting_defaults_are_not_options() {
    // 名字取得特别，免得警告里别的字正好包含它
    const ONE: &str = "#version 330 compatibility\n#define CLASHING 1 // [1 2 4]\n#define FINE 1 // [1 2]\nvoid main() {}\n";
    const TWO: &str = "#version 330 compatibility\n#define CLASHING 2 // [1 2 4]\n#define FINE 1 // [1 2]\nvoid main() {}\n";
    let files = [("composite.vsh", VSH), ("composite.fsh", ONE), ("final.vsh", VSH), ("final.fsh", TWO)];
    let pack = load(&files, &[("CLASHING", "4"), ("FINE", "2")]);
    assert_eq!(pack.options.defs.keys().collect::<Vec<_>>(), ["FINE"]);
    assert_eq!(fragment(&pack.sets[""], "composite")[1], "#define CLASHING 1 // [1 2 4]");
    assert_eq!(fragment(&pack.sets[""], "final")[1], "#define CLASHING 2 // [1 2 4]");
    assert_eq!(warnings_about(&pack, "CLASHING").len(), 1, "{:?}", pack.warnings);
    assert!(warnings_about(&pack, "FINE").is_empty(), "{:?}", pack.warnings);
}

// shaderpack-loader / 选项 / 存取选项文件
#[test]
fn option_file_round_trip() {
    let tmp = TempDir::new();
    let path = tmp.join("pack.zip.txt");
    assert_eq!(read_config(&path).unwrap(), BTreeMap::new(), "没有文件是空的");

    let pack = options_pack(&[("A", "false"), ("D", "4")]);
    write_config(&path, &pack.options).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let mut entries: Vec<&str> = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
    entries.sort();
    assert_eq!(entries, ["A=false", "D=4"]);

    let read = read_config(&path).unwrap();
    assert_eq!(read, map(&[("A", "false"), ("D", "4")]));
    let again = load(&[("composite.vsh", VSH), ("composite.fsh", OPTIONS_FSH)], &[("A", &read["A"]), ("D", &read["D"])]);
    assert_eq!(again.options.changed, pack.options.changed);

    // 明写成默认值也算默认
    let defaults = options_pack(&[("A", "true"), ("D", "2")]);
    assert!(defaults.options.changed.is_empty());
    write_config(&path, &defaults.options).unwrap();
    assert!(!path.exists(), "全是默认值时应该删掉文件");
}

const PROFILES: &str = "profile.LOW = !A D=1\nprofile.HIGH = profile.LOW A D=4 !program.composite\n";

fn profile_pack(changed: &[(&str, &str)]) -> Pack {
    load(&[("composite.vsh", VSH), ("composite.fsh", OPTIONS_FSH), ("shaders.properties", PROFILES)], changed)
}

// shaderpack-loader / 选项 / 预设
#[test]
fn profiles_match_option_values() {
    let high = profile_pack(&[("D", "4")]);
    assert_eq!(high.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["LOW", "HIGH"]);
    // HIGH 先抄 LOW 的，再用自己写的盖掉
    assert_eq!(
        high.profiles[1].values,
        BTreeMap::from([("A".to_string(), OptionValue::Bool(true)), ("D".to_string(), OptionValue::String("4".into()))])
    );
    assert_eq!(high.profiles[1].disabled_programs, BTreeSet::from(["composite".to_string()]));
    assert_eq!(high.current_profile.as_deref(), Some("HIGH"));
    assert!(!high.sets[""].programs["composite"].enabled);
    assert!(high.sets[""].get("composite").is_none());

    let low = profile_pack(&[("A", "false"), ("D", "1")]);
    assert_eq!(low.current_profile.as_deref(), Some("LOW"));
    assert!(low.sets[""].get("composite").is_some());

    let custom = profile_pack(&[]);
    assert_eq!(custom.current_profile, None);
    assert!(custom.sets[""].get("composite").is_some());
}

// shaderpack-loader / 选项 / 预设
#[test]
fn profiles_including_each_other_are_an_error() {
    let props = "profile.ONE = profile.TWO A\nprofile.TWO = profile.ONE D=1\n";
    let files = [("composite.vsh", VSH), ("composite.fsh", OPTIONS_FSH), ("shaders.properties", props)];
    let e = try_load(&files, &[]).err().expect("预设互相包含应该报错");
    assert!(e.0.contains("ONE") || e.0.contains("TWO"), "{e}");
}

// shaderpack-loader / 选项 / 界面布局
#[test]
fn screen_layout() {
    let props = "profile.LOW = !A
screen = <profile> A [SUB] <empty> *
screen.SUB = D
screen.SUB.columns = 1
sliders = D
";
    let pack = load(&[("composite.vsh", VSH), ("composite.fsh", OPTIONS_FSH), ("shaders.properties", props)], &[]);
    assert_eq!(pack.screens.keys().collect::<Vec<_>>(), ["", "SUB"]);

    let option = |name: &str, slider| ScreenElement::Option { name: name.into(), slider };
    let main = &pack.screens[""];
    assert_eq!(
        main.elements[..4],
        [ScreenElement::Profile, option("A", false), ScreenElement::Screen("SUB".into()), ScreenElement::Empty]
    );
    // `*` 展开成别处没出现过的，次序不管
    let mut rest: Vec<&str> = main.elements[4..]
        .iter()
        .map(|e| match e {
            ScreenElement::Option { name, slider: false } => name.as_str(),
            other => panic!("`*` 里不该有 {other:?}"),
        })
        .collect();
    rest.sort();
    assert_eq!(rest, ["B", "shadowMapResolution"]);

    assert_eq!(pack.screens["SUB"], Screen { columns: 1, elements: vec![option("D", true)] });
}

// ---------------------------------------------------------------- shaders.properties 的指令

// shaderpack-loader / shaders.properties 里的指令 / 渲染指令
#[test]
fn render_directives() {
    let pack = load_props(
        "blend.gbuffers_water = SRC_ALPHA ONE_MINUS_SRC_ALPHA ONE ZERO
blend.gbuffers_water.colortex4 = off
alphaTest.gbuffers_terrain = GREATER 0.25
scale.composite2 = 0.5 0.25 0.5
size.buffer.colortex3 = 0.5 0.5
size.buffer.colortex5 = 256 128
flip.composite1.colortex5 = true
clouds = off
oldLighting = false
notARealKey = 1
",
    );
    let p = &pack.properties;
    let blend = BlendMode {
        src: BlendFactor::SrcAlpha,
        dst: BlendFactor::OneMinusSrcAlpha,
        src_alpha: BlendFactor::One,
        dst_alpha: BlendFactor::Zero,
    };
    assert_eq!(p.blend, BTreeMap::from([("gbuffers_water".to_string(), Some(blend))]));
    assert_eq!(p.buffer_blend, BTreeMap::from([("gbuffers_water".to_string(), BTreeMap::from([(4, None)]))]));
    let alpha = AlphaTest { func: CompareFunc::Greater, reference: 0.25 };
    assert_eq!(p.alpha_test, BTreeMap::from([("gbuffers_terrain".to_string(), alpha)]));
    assert_eq!(p.scale, BTreeMap::from([("composite2".to_string(), [0.5, 0.25, 0.5])]));
    assert_eq!(
        p.buffer_size,
        BTreeMap::from([
            ("colortex3".to_string(), [Extent::Relative(0.5), Extent::Relative(0.5)]),
            ("colortex5".to_string(), [Extent::Pixels(256), Extent::Pixels(128)]),
        ])
    );
    assert_eq!(
        p.flip,
        BTreeMap::from([("composite1".to_string(), BTreeMap::from([("colortex5".to_string(), true)]))])
    );
    assert_eq!(p.clouds, Some(CloudSetting::Off));
    assert_eq!(p.flags.get("oldLighting"), Some(&false));
    // 没写的开关不出现；认不出的键记警告
    assert_eq!(p.flags.get("sun"), None);
    assert_eq!(warnings_about(&pack, "notARealKey").len(), 1, "{:?}", pack.warnings);
}

// shaderpack-loader / shaders.properties 里的指令 / 条件里的指令
#[test]
fn conditional_directives() {
    let props = "sun = true
moon = true
stars = true
#if MC_VERSION >= 260300
sun = false
#endif
#if MC_VERSION >= 260400
stars = false
#endif
#ifdef A
moon = false
#endif
";
    let files = [("composite.vsh", VSH), ("composite.fsh", OPTIONS_FSH), ("shaders.properties", props)];
    let flags = |changed: &[(&str, &str)]| {
        let p = load(&files, changed).properties;
        ["sun", "stars", "moon"].map(|k| p.flags.get(k).copied())
    };
    assert_eq!(flags(&[]), [Some(false), Some(true), Some(false)]);
    assert_eq!(flags(&[("A", "false")]), [Some(false), Some(true), Some(true)]);
}

// shaderpack-loader / shaders.properties 里的指令 / 关掉程序
#[test]
fn disabled_programs() {
    let props = "program.composite3.enabled = A && !B\nprogram.world-1/final.enabled = false\n";
    let files = [
        ("composite.vsh", VSH),
        ("composite.fsh", OPTIONS_FSH),
        ("composite3.vsh", VSH),
        ("composite3.fsh", FSH),
        ("final.vsh", VSH),
        ("final.fsh", FSH),
        ("world-1/final.vsh", VSH),
        ("world-1/final.fsh", FSH),
    ];
    let files = [&files[..], &[("shaders.properties", props)]].concat();
    // A、B 的默认值是开、关
    for (changed, usable) in [
        (&[][..], true),
        (&[("A", "false")][..], false),
        (&[("B", "true")][..], false),
        (&[("A", "false"), ("B", "true")][..], false),
    ] {
        let pack = load(&files, changed);
        let set = &pack.sets[""];
        assert_eq!(set.programs["composite3"].enabled, usable, "{changed:?}");
        assert_eq!(set.get("composite3").is_some(), usable, "{changed:?}");
    }

    let pack = load(&files, &[]);
    let nether = pack.dimension("minecraft:the_nether").unwrap();
    assert!(!nether.programs["final"].enabled);
    assert!(nether.get("final").is_none());
    assert!(pack.dimension("minecraft:overworld").unwrap().get("final").is_some());
}

/// 1×1 的 PNG。
const PNG: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01,
    0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41,
    0x54, 0x78, 0xda, 0x63, 0x64, 0xf8, 0xcf, 0x50, 0x0f, 0x00, 0x03, 0x86, 0x01, 0x80, 0x5a, 0x34, 0x7d, 0x6b, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

// shaderpack-loader / shaders.properties 里的指令 / 自定义贴图
#[test]
fn custom_textures() {
    let props = "texture.noise = tex/n.png
texture.composite.colortex4 = tex/a.png
texture.deferred.colortex5.1 = tex/v.bin TEXTURE_3D RGBA8 4 4 4 RGBA UNSIGNED_BYTE
customTexture.lut = minecraft:dynamic/lightmap_1
texture.composite.depthtex0 = tex/no.png
";
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("final.vsh", VSH.into()),
        ("final.fsh", FSH.into()),
        ("shaders.properties", props.into()),
        ("tex/n.png", PNG.into()),
        ("tex/a.png", PNG.into()),
        ("tex/a.png.mcmeta", br#"{"texture": {"blur": true, "clamp": true}}"#.to_vec()),
        ("tex/v.bin", vec![0; 4 * 4 * 4 * 4]),
    ];
    let pack = match Pack::load(&Source::from_files("test", files), &BTreeMap::new(), &Env::default()) {
        Ok(p) => p,
        Err(e) => panic!("缺一张贴图不该让整个包读不进：{e}"),
    };
    let p = &pack.properties;
    assert_eq!(p.noise_texture, Some(Texture::Png { path: "tex/n.png".into(), blur: false, clamp: false }));
    assert_eq!(p.custom_textures, BTreeMap::from([("lut".to_string(), Texture::LightMap)]));

    let find = |stage, sampler: &str| p.textures.iter().filter(|t| t.stage == stage && t.sampler == sampler).collect::<Vec<_>>();
    let png = StageTexture {
        stage: TextureStage::Composite,
        sampler: "colortex4".into(),
        texture: Texture::Png { path: "tex/a.png".into(), blur: true, clamp: true },
    };
    assert_eq!(find(TextureStage::Composite, "colortex4"), [&png]);
    // 采样器名后面的 `.1` 去掉；原始数据没有 .mcmeta 时 Iris 默认 blur、clamp 都开
    let raw = StageTexture {
        stage: TextureStage::Deferred,
        sampler: "colortex5".into(),
        texture: Texture::Raw {
            path: "tex/v.bin".into(),
            dim: TextureDim::D3,
            format: "RGBA8".into(),
            size: [4, 4, 4],
            pixel_format: "RGBA".into(),
            pixel_type: "UNSIGNED_BYTE".into(),
            blur: true,
            clamp: true,
        },
    };
    assert_eq!(find(TextureStage::Deferred, "colortex5"), [&raw]);

    // 不存在的那张只记警告，不进清单（Iris 读不到就不放进表里）
    assert!(find(TextureStage::Composite, "depthtex0").is_empty());
    assert_eq!(warnings_about(&pack, "tex/no.png").len(), 1, "{:?}", pack.warnings);
}

// shaderpack-loader / shaders.properties 里的指令 / 自定义图像和 SSBO 的声明
#[test]
fn images_and_buffers_are_read() {
    use shaderpack::shader_props::{BufferObject, CustomImage, ImageSize};
    let text = "image.vox = voxtex red_integer r8ui unsigned_int true false 32 16 32\nimage.half = none rgba rgba16f half_float false true 0.5 0.5\n\
        bufferObject.0 = 256\nbufferObject.1 = 16 true 1 0.5\nbufferObject.3 = 0\niris.features.required = SSBO CUSTOM_IMAGES\n";
    let pack = load_props(text);
    let p = &pack.properties;
    let vox = CustomImage { sampler: Some("voxtex".into()), dim: 3, format: "R8UI".into(), clear: true, size: ImageSize::Pixels([32, 16, 32]) };
    let half = CustomImage { sampler: None, dim: 2, format: "RGBA16F".into(), clear: false, size: ImageSize::Relative([0.5, 0.5]) };
    assert_eq!(p.images, [("half".to_string(), half.clone()), ("vox".to_string(), vox)].into());
    assert_eq!(half.size.pixels([1601, 900]), [800, 450, 1]);
    // 写 0 的是关掉
    let two = [(0, BufferObject { bytes: 256, relative: None }), (1, BufferObject { bytes: 16, relative: Some([1.0, 0.5]) })];
    assert_eq!(p.buffer_objects, two.into());
    assert_eq!(two.map(|b| b.1.size([1600, 900])), [256, 16 * 1600 * 450]);
    assert!(pack.unsupported.is_empty(), "{:?}", pack.unsupported);
}

// shaderpack-loader / shaders.properties 里的指令 / 还不支持的标出来
#[test]
fn unsupported_features_are_listed() {
    let pack = load_props("bufferObject.2 = 64 data/init.bin\nindirect.composite = 0 0\niris.features.required = TESSELLATION_SHADERS\n");
    let p = &pack.properties;
    assert_eq!(p.filled_buffers, [(2, "64 data/init.bin".to_string())].into());
    assert_eq!(p.indirect, map(&[("composite", "0 0")]));
    assert_eq!(p.features_required, ["TESSELLATION_SHADERS"]);
    for word in ["bufferObject.2", "indirect.composite", "TESSELLATION_SHADERS"] {
        assert!(pack.unsupported.iter().any(|u| u.contains(word)), "清单里没有 {word}：{:?}", pack.unsupported);
    }
    assert_eq!(pack.unsupported.len(), 3, "三样各占一条：{:?}", pack.unsupported);

    assert!(load_props("sun = true\n").unsupported.is_empty());
}

// ---------------------------------------------------------------- 自定义 uniform

// shaderpack-loader / 自定义 uniform / 求值
#[test]
fn evaluates_expressions() {
    let pack = load_props(
        "uniform.vec2.jitter = vec2(1.0 / viewWidth, frac(frameCounter / 1.3247179572 + 0.5) * 2.0 - 1.0)
uniform.float.inBiome = if(in(biome, 1, 3), 1.0, biome > 5, 0.5, 0.0)
uniform.int.precedence = -2 + 3 * 4
uniform.float.precedenceAsFloat = -2 + 3 * 4
uniform.bool.logic = !(1 > 2) && true
uniform.float.element = shadowModelViewInverse.2.0
",
    );
    // 每个元素都不同：第 c 列第 r 行是 10c + r
    let matrix = std::array::from_fn(|c| std::array::from_fn(|r| (10 * c + r) as f32));
    let eval = |biome: i32| {
        let input = |name: &str| match name {
            "viewWidth" => Some(Value::Float(1920.0)),
            "frameCounter" => Some(Value::Int(7)),
            "biome" => Some(Value::Int(biome)),
            "shadowModelViewInverse" => Some(Value::Mat4(matrix)),
            _ => None,
        };
        pack.custom_uniforms().eval(&input, 0.1).clone()
    };

    let values = eval(3);
    let Some(Value::Vec2([x, y])) = values.get("jitter") else { panic!("jitter 应该是 vec2：{:?}", values.get("jitter")) };
    // 1/1920；7/1.3247179572 + 0.5 = 5.7841436639，小数部分乘 2 减 1
    assert_near(*x, 0.000_520_833_333, 1e-5, "jitter.x");
    assert_near(*y, 0.568_287_327_8, 1e-5, "jitter.y");
    assert_eq!(values.get("precedence"), Some(&Value::Int(10)));
    assert_near(float(&values, "precedenceAsFloat"), 10.0, 1e-5, "整数转浮点");
    assert_eq!(values.get("logic"), Some(&Value::Bool(true)));
    // `.2` 取第 2 列（Iris 的 Matrix4f.getColumn），`.0` 取它的第 0 个
    assert_near(float(&values, "element"), 20.0, 1e-5, "矩阵分量");

    for (biome, want) in [(3, 1.0), (1, 1.0), (6, 0.5), (4, 0.0)] {
        assert_near(float(&eval(biome), "inBiome"), want, 1e-5, &format!("biome = {biome}"));
    }
}

// shaderpack-loader / 自定义 uniform / 求值（变量按依赖先后求，和写的顺序无关）
#[test]
fn variables_are_evaluated_in_dependency_order() {
    let pack = load_props(
        "uniform.float.last = middle + 1.0
variable.float.middle = first * 2.0
variable.float.first = viewWidth / 960.0
",
    );
    let input = |name: &str| (name == "viewWidth").then_some(Value::Float(1920.0));
    let mut custom = pack.custom_uniforms();
    // 第一帧就要对，不能晚一帧
    let values = custom.eval(&input, 0.1);
    assert_near(float(values, "first"), 2.0, 1e-5, "first");
    assert_near(float(values, "middle"), 4.0, 1e-5, "middle");
    assert_near(float(values, "last"), 5.0, 1e-5, "last");
}

// shaderpack-loader / 自定义 uniform / 随时间平滑
#[test]
fn smooth_over_time() {
    let pack = load_props("uniform.float.smoothed = smooth(rainStrength, 1, 2)\n");
    let mut custom = pack.custom_uniforms();
    let step = |custom: &mut CustomUniforms, x: f32| {
        let input = move |name: &str| (name == "rainStrength").then_some(Value::Float(x));
        float(custom.eval(&input, 0.1), "smoothed")
    };

    // SmoothFloat：k = ln2 / (时间 × 0.1)，每帧新值 = 目标 + (旧值 - 目标) × e^(-k·dt)。
    // 上升时间 1：半衰期 0.1 秒，0.1 秒一帧正好每帧走掉一半
    assert_eq!(step(&mut custom, 0.0), 0.0, "第一帧等于 x");
    let mut last = 0.0;
    for frame in 2..=10 {
        let v = step(&mut custom, 1.0);
        assert!(v > last && v < 1.0, "第 {frame} 帧应该更靠近 1：{last} → {v}");
        assert_near(v, 1.0 - 0.5f64.powi(frame - 1), 1e-4, &format!("第 {frame} 帧"));
        last = v;
    }
    assert_near(last, 0.998_046_875, 1e-4, "第 10 帧");

    // 下降时间 2：半衰期 0.2 秒，一帧乘 2^(-1/2)
    let v = step(&mut custom, 0.0);
    assert_near(v, 0.998_046_875 * std::f64::consts::FRAC_1_SQRT_2, 1e-4, "回落一帧");

    // 新的求值器从头开始：第一帧不平滑
    assert_eq!(step(&mut pack.custom_uniforms(), 1.0), 1.0);
}

// shaderpack-loader / 自定义 uniform / 写错的表达式
#[test]
fn broken_expressions_are_dropped() {
    let pack = load_props(
        "uniform.float.badName = noSuchThing + 1.0
uniform.float.loopOne = loopTwo + 1.0
uniform.float.loopTwo = loopOne + 1.0
uniform.float.badSyntax = 1 + * 2
uniform.float.good = 2.0 * 3.0
",
    );
    let bad = ["badName", "loopOne", "loopTwo", "badSyntax"];
    for name in bad {
        assert!(!warnings_about(&pack, name).is_empty(), "{name} 没有警告：{:?}", pack.warnings);
    }
    let about = pack.warnings.iter().filter(|w| bad.iter().any(|n| w.contains(n))).count();
    assert_eq!(about, 4, "四个变量各一条：{:?}", pack.warnings);
    assert!(warnings_about(&pack, "good").is_empty(), "{:?}", pack.warnings);

    let mut custom = pack.custom_uniforms();
    let values = custom.eval(&|_| None, 0.1);
    assert_eq!(values.keys().collect::<Vec<_>>(), ["good"]);
    assert_near(float(values, "good"), 6.0, 1e-5, "good");
}

// ---------------------------------------------------------------- 源码里的约定

// shaderpack-loader / 源码里的约定 / 写哪些渲染目标
#[test]
fn draw_buffer_comments() {
    let pack = load(
        &[
            ("composite.vsh", VSH),
            ("composite.fsh", "#version 330 compatibility\n/* DRAWBUFFERS:035 */\nvoid main() {}\n"),
            ("composite1.vsh", VSH),
            ("composite1.fsh", "#version 330 compatibility\n/* DRAWBUFFERS:4 */\n/* RENDERTARGETS: 10,2 */\nvoid main() {}\n"),
            ("composite2.vsh", VSH),
            ("composite2.fsh", FSH),
            ("composite3.vsh", VSH),
            ("composite3.fsh", "#version 330 compatibility\n/* RENDERTARGETS: 10,2 */\n/* DRAWBUFFERS:4 */\nvoid main() {}\n"),
        ],
        &[],
    );
    let targets = |name: &str| pack.sets[""].programs[name].directives.draw_buffers.clone();
    assert_eq!(targets("composite"), [0, 3, 5]);
    assert_eq!(targets("composite1"), [10, 2]);
    assert_eq!(targets("composite2"), [0]);
    // 两种都写时取靠后的（design.md D3）
    assert_eq!(targets("composite3"), [4]);
}

// shaderpack-loader / 源码里的约定 / 约定常量
#[test]
fn constant_directives() {
    let pack = load(
        &[
            ("composite.vsh", VSH),
            (
                "composite.fsh",
                "#version 330 compatibility
/*
const int colortex3Format = RGBA16F;
*/
const bool colortex3Clear = false;
const vec4 colortex1ClearColor = vec4(1.0, 0.5, 0.0, 1.0);
const int shadowMapResolution = 4096;
const float sunPathRotation = -35.0;
const float drynessHalflife = 50.0;
void main() {}
",
            ),
            ("composite5.vsh", VSH),
            (
                "composite5.fsh",
                // `composite` 是 colortex3 的老名字
                "#version 330 compatibility
const bool colortex5MipmapEnabled = true;
const bool compositeMipmapEnabled = true;
void main() {}
",
            ),
        ],
        &[],
    );
    let set = &pack.sets[""];
    let d = &set.directives;
    let buffer = |i| {
        let b = d.buffer(i);
        (b.format, b.clear, b.clear_color)
    };
    assert_eq!(buffer(3), ("RGBA16F".to_string(), false, None));
    assert_eq!(buffer(1), ("RGBA".to_string(), true, Some([1.0, 0.5, 0.0, 1.0])));
    assert_eq!(d.shadow.resolution, 4096);
    assert_eq!(d.sun_path_rotation, -35.0);
    // mipmap 只算写了它的那个程序
    assert_eq!(set.programs["composite5"].directives.mipmapped, BTreeSet::from([3, 5]));
    assert!(set.programs["composite"].directives.mipmapped.is_empty());

    // 没写的取默认值
    assert_eq!(buffer(9), ("RGBA".to_string(), true, None));
    assert_eq!(d.noise_resolution, 256);
    assert_eq!(d.shadow.distance, 160.0);

    // drynessHalflife 写进 wetnessHalfLife，是照搬 Iris 的错误（design.md D3）
    assert_eq!((d.wetness_half_life, d.dryness_half_life), (50.0, 200.0));
}

// ---------------------------------------------------------------- 编号表

fn state(name: &str, props: &[(&str, &str)]) -> BlockState {
    BlockState { name: name.into(), props: map(props) }
}

// shaderpack-loader / 编号表 / 方块
#[test]
fn block_ids() {
    let pack = load(
        &[
            ("final.vsh", VSH),
            ("final.fsh", FSH),
            (
                "block.properties",
                "block.10 = stone \\
#if MC_VERSION >= 260300
 oak_stairs:half=top:facing=east \\
#else
 dirt \\
#endif
 mymod:thing
block.11 = oak_stairs
#if MC_VERSION < 260300
block.12 = sand
#endif
",
            ),
        ],
        &[],
    );
    let id = |s: BlockState| pack.ids.block(&s, &|_, _| false);
    let stairs = |facing, half| {
        state("minecraft:oak_stairs", &[("facing", facing), ("half", half), ("shape", "straight"), ("waterlogged", "false")])
    };
    // 两行都对得上，先写的算数（Iris BlockMaterialMapping 用 putIfAbsent）
    assert_eq!(id(stairs("east", "top")), Some(10));
    assert_eq!(id(stairs("east", "bottom")), Some(11));
    assert_eq!(id(stairs("north", "top")), Some(11));
    assert_eq!(id(state("minecraft:stone", &[])), Some(10));
    assert_eq!(id(state("mymod:thing", &[])), Some(10));
    // 没写的，和条件不成立的
    assert_eq!(id(state("minecraft:cobblestone", &[])), None);
    assert_eq!(id(state("minecraft:thing", &[])), None);
    assert_eq!(id(state("minecraft:dirt", &[])), None);
    assert_eq!(id(state("minecraft:sand", &[])), None);
}

// shaderpack-loader / 编号表 / 物品、实体、粒子
#[test]
fn item_entity_particle_ids() {
    let pack = load(
        &[
            ("final.vsh", VSH),
            ("final.fsh", FSH),
            ("item.properties", "item.5 = torch minecraft:lantern\n"),
            ("entity.properties", "entity.7 = zombie\n"),
            ("particle.properties", "particle.3 = flame\n"),
        ],
        &[],
    );
    let ids = |pairs: &[(&str, i32)]| pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>();
    assert_eq!(pack.ids.items, ids(&[("minecraft:torch", 5), ("minecraft:lantern", 5)]));
    assert_eq!(pack.ids.entities, ids(&[("minecraft:zombie", 7)]));
    assert_eq!(pack.ids.particles, ids(&[("minecraft:flame", 3)]));
}

// shaderpack-loader / 编号表 / 标签和渲染层
#[test]
fn block_tags_and_layers() {
    let pack = load(
        &[
            ("final.vsh", VSH),
            ("final.fsh", FSH),
            (
                "block.properties",
                "block.20 = %minecraft:leaves\nblock.21 = birch_leaves\nlayer.translucent = glass\n",
            ),
        ],
        &[],
    );
    let tags = |tag: &str, block: &str| {
        tag == "minecraft:leaves" && ["minecraft:oak_leaves", "minecraft:birch_leaves"].contains(&block)
    };
    let leaves = |name| state(name, &[("distance", "7"), ("persistent", "false"), ("waterlogged", "false")]);
    assert_eq!(pack.ids.block(&leaves("minecraft:oak_leaves"), &tags), Some(20));
    assert_eq!(pack.ids.block(&state("minecraft:stone", &[]), &tags), None);
    // 直接写的方块优先于标签，和先后无关（Iris 先填方块再填标签）
    assert_eq!(pack.ids.block(&leaves("minecraft:birch_leaves"), &tags), Some(21));
    assert_eq!(pack.ids.layers, BTreeMap::from([("minecraft:glass".to_string(), RenderLayer::Translucent)]));
}

// ---------------------------------------------------------------- 语言文件

// shaderpack-loader / 语言文件 / 选项的显示文字
#[test]
fn option_labels_fall_back_to_english() {
    let pack = load(
        &[
            ("final.vsh", VSH),
            ("final.fsh", FSH),
            ("lang/en_US.lang", "option.A=Alpha\noption.B=Beta\n"),
            ("lang/zh_CN.lang", "option.A=甲\n"),
        ],
        &[],
    );
    // 语言代码不分大小写
    for lang in ["zh_cn", "zh_CN"] {
        assert_eq!(pack.lang.get(lang, "option.A"), Some("甲"));
        assert_eq!(pack.lang.get(lang, "option.B"), Some("Beta"));
        assert_eq!(pack.lang.get(lang, "option.C"), None);
    }
    assert_eq!(pack.lang.get("en_us", "option.A"), Some("Alpha"));
}
