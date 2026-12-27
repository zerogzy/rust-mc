//! 读本机的两个试点光影包（Derivative、iterationT）。名字以 `jar_` 开头：要本机文件，CI 上不跑（tools/ci/test.ps1）。
//! 找不到包就失败，不跳过。找法：设了环境变量 `RMC_SHADERPACKS` 就只看它，没设先看工作区的 `reference/参考光影`，再看主工作区的。

use shaderpack::{Env, Outcome, Pack, Source, Stage, translate};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut tried = Vec::new();
    let mut dirs = vec![here.join("reference/参考光影")];
    // worktree 的 .git 是一个文件，写着主工作区的位置
    if let Ok(t) = std::fs::read_to_string(here.join(".git")) {
        let main = t.trim().trim_start_matches("gitdir:").trim().split("/.git/").next().unwrap_or("").to_string();
        dirs.push(Path::new(&main).join("reference/参考光影"));
    }
    // 指定了就只看那里，写错了要失败，不悄悄用别处的
    if let Some(d) = std::env::var_os("RMC_SHADERPACKS") {
        dirs = vec![d.into()];
    }
    for d in dirs {
        if d.join("Derivative").is_dir() && d.join("iterationT").is_dir() {
            return d;
        }
        tried.push(d);
    }
    panic!("找不到试点光影包，找过 {tried:?}；可以用环境变量 RMC_SHADERPACKS 指定");
}

/// 包的根：`shaders` 目录在哪一层都行。
fn open(name: &str) -> (Source, PathBuf) {
    fn find(d: &Path, depth: u32) -> Option<PathBuf> {
        if d.join("shaders").is_dir() {
            return Some(d.into());
        }
        let mut subs: Vec<_> = std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        subs.sort();
        (depth > 0).then(|| subs.iter().find_map(|s| find(s, depth - 1)))?
    }
    let dir = find(&root().join(name), 2).unwrap_or_else(|| panic!("{name} 里没有 shaders 目录"));
    let source = Source::open(&dir).unwrap_or_else(|e| panic!("{name}: {e}"));
    (source, dir.join("shaders"))
}

fn load(name: &str) -> (Pack, PathBuf) {
    let (source, dir) = open(name);
    let pack = Pack::load(&source, &BTreeMap::new(), &Env::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    (pack, dir)
}

/// 磁盘上一个目录里的程序名（自己数，不用被测的代码）。
fn on_disk(dir: &Path) -> BTreeSet<String> {
    let Ok(list) = std::fs::read_dir(dir) else { return BTreeSet::new() };
    let mut out = BTreeSet::new();
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some((stem, "vsh" | "fsh" | "gsh" | "csh")) = name.rsplit_once('.') else { continue };
        let b = stem.as_bytes();
        let letter = name.ends_with(".csh") && b.len() > 2 && b[b.len() - 2] == b'_';
        out.insert(if letter { stem[..stem.len() - 2].into() } else { stem.into() });
    }
    out
}

fn check(name: &str, warnings: &[String]) {
    let (pack, dir) = load(name);
    for (d, set) in &pack.sets {
        let got: BTreeSet<String> = set.programs.keys().cloned().collect();
        assert_eq!(got, on_disk(&dir.join(d)), "{name} 的目录「{d}」");
        for p in set.programs.values() {
            for (stage, text) in &p.stages {
                assert!(text.is_ok(), "{name} {} {stage:?}：{}", p.path(), text.as_ref().unwrap_err());
            }
            assert!(p.stages.contains_key(&Stage::Fragment) || !p.compute.is_empty(), "{}", p.path());
        }
    }
    assert_eq!(pack.warnings, warnings, "{name} 的警告");
}

#[test]
fn derivative_loads() {
    check("Derivative", &[]);
}

#[test]
fn iteration_t_loads() {
    // 都是包自己写错的：键里多了 `program.`；界面里列了没有被 #ifdef 引用、不算选项的开关（Iris 里是一格空位）
    let mut want = Vec::new();
    for dim in ["world-1", "world1"] {
        want.extend((9..=13).map(|i| format!("shaders.properties 的 program.{dim}/program.composite{i}.enabled = 1：没有这样的程序名")));
    }
    want.extend(["DEBUG_COUNTER", "SODIUM_TEMPFIX"].map(|o| format!("screen.DEBUG 里的 {o} 不是选项")));
    check("iterationT", &want);
}

/// 用默认选项和每个预设各翻译一遍。`unsupported` 是列明翻不了的程序和原因，此外全部要成功。
/// `broken` 是包自己的源码在某个预设下就有错的：预设、程序、错误。
fn translates(name: &str, unsupported: &[(&str, &str)], broken: &[(&str, &str, &str)]) {
    let unsupported: BTreeMap<&str, &str> = unsupported.iter().copied().collect();
    let (source, _) = open(name);
    let default = Pack::load(&source, &BTreeMap::new(), &Env::default()).unwrap();
    let mut runs = vec![("默认".to_string(), default)];
    for p in runs[0].1.profiles.clone() {
        let changed = p.values.iter().map(|(k, v)| (k.clone(), v.text())).collect();
        runs.push((p.name, Pack::load(&source, &changed, &Env::default()).unwrap()));
    }
    assert!(runs.len() > 1, "{name} 没有预设");
    let mut bad = Vec::new();
    for (label, pack) in &runs {
        let start = std::time::Instant::now();
        let t = translate(pack);
        let mut ok = 0;
        for (path, o) in &t.programs {
            match o {
                Outcome::Ok(p) => {
                    ok += 1;
                    assert!(!p.vertex.is_empty() && !p.fragment.is_empty(), "{path}");
                    // 画几何体的程序都另有一份自己取数的顶点着色器
                    let geometry = ["gbuffers_", "shadow", "dh_"].iter().any(|k| path.rsplit('/').next().unwrap_or("").starts_with(k)) && !path.contains("shadowcomp");
                    match &p.terrain {
                        Some(Ok(code)) => assert!(geometry && !code.is_empty(), "{path}"),
                        Some(Err(e)) => bad.push(format!("{label} {path} 的取数变体：{e}")),
                        None => assert!(!geometry, "{path} 没有取数变体"),
                    }
                    if unsupported.contains_key(path.as_str()) {
                        bad.push(format!("{label} {path}：翻得过，名单该去掉它"));
                    }
                }
                Outcome::Unsupported(why) if unsupported.get(path.as_str()) == Some(&why.join("、").as_str()) => {}
                Outcome::Error(e) if broken.contains(&(label, path, e)) => {}
                o => bad.push(format!("{label} {path}：{o:?}")),
            }
        }
        for (path, why) in &unsupported {
            assert!(t.programs.contains_key(*path), "{label} 里没有 {path}（{why}）");
        }
        // 开着的计算着色器一个不少，都翻得过
        let enabled = pack.sets.values().flat_map(|s| s.programs.values()).filter(|p| p.enabled);
        let want: BTreeSet<String> = enabled.flat_map(|p| p.compute.keys().map(|k| format!("{}{k}", p.path()))).collect();
        assert_eq!(t.computes.keys().cloned().collect::<BTreeSet<_>>(), want, "{label}");
        for (path, c) in &t.computes {
            match c {
                Ok(c) => assert!(!c.code.is_empty() && !c.images.is_empty(), "{path}"),
                Err(e) => bad.push(format!("{label} {path}：{e}")),
            }
        }
        println!("{name} {label}：{} 个计算着色器，{} 个程序，{ok} 个翻译得过，{:.2} 秒", t.computes.len(), t.programs.len(), start.elapsed().as_secs_f32());
    }
    assert!(bad.is_empty(), "{name} 有 {} 个：\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn derivative_translates() {
    translates("Derivative", &[], &[]);
}

/// shaderpack-distant / 计算着色器 / Derivative 的 deferred4：默认就开着，规划里有它，日志里没有跳过它。
/// 反射的滤波（deferred8）要开高光贴图才有，另外打开看一遍。
#[test]
fn derivative_runs_its_compute_filters() {
    let (source, _) = open("Derivative");
    let on = BTreeMap::from([("SPECULAR_MAP".to_string(), "true".to_string()), ("REFLECTION_FILTER".to_string(), "true".to_string())]);
    for (changed, want) in [(BTreeMap::new(), vec!["world0/deferred4"]), (on, vec!["world0/deferred4", "world0/deferred8"])] {
        let pack = Pack::load(&source, &changed, &Env::default()).unwrap();
        let t = translate(&pack);
        let set = pack.dimension("minecraft:overworld").unwrap();
        let p = shaderpack::plan::plan(&pack, set, &t, [1600, 900]).unwrap_or_else(|e| panic!("{e}"));
        let got: Vec<&str> = p.deferred.iter().flat_map(|x| &x.computes).map(|s| s.as_str()).collect();
        assert_eq!(got, want);
        assert!(!p.notes.iter().any(|n| n.contains("计算着色器")), "{:?}", p.notes);
        // 半个画面，8×8 一组；反射是整个画面，32×32 一组
        assert_eq!(t.computes["world0/deferred4"].as_ref().unwrap().dispatch([1600, 900]), [100, 57, 1]);
        if let Some(c) = t.computes.get("world0/deferred8") {
            assert_eq!(c.as_ref().unwrap().dispatch([1600, 900]), [50, 29, 1]);
        }
    }
}

#[test]
fn iteration_t_translates() {
    let geometry = "几何着色器";
    let unsupported = [
        ("gbuffers_skytextured", geometry),
        ("gbuffers_terrain", geometry),
        ("world-1/gbuffers_terrain", geometry),
        ("world1/gbuffers_terrain", geometry),
    ];
    // Low 关掉 GI_RSM，函数的定义在 #ifdef GI_RSM 里，这个程序照样开着、照样调用
    translates("iterationT", &unsupported, &[("Low", "world1/deferred2", "world1/deferred2.fsh:43: 没有函数 GI_TemporalFilter")]);
}

/// 源码里声明的 uniform（类型、名字），自己按文字找，不用被测的解析器。
fn declared(line: &str) -> Vec<(String, String)> {
    let code = line.split("//").next().unwrap_or("");
    let Some(rest) = code.trim_start().strip_prefix("uniform ") else { return vec![] };
    let rest = rest.split(';').next().unwrap_or("").trim();
    let Some((ty, names)) = rest.split_once(char::is_whitespace) else { return vec![] };
    let names = names.split(',').map(|n| n.split(['=', '[']).next().unwrap_or("").trim().to_string());
    names.filter(|n| !n.is_empty()).map(|n| (ty.to_string(), n)).collect()
}

/// 规格「标准 uniform 的名字表」里试点包那一半。
#[test]
fn pilot_uniforms_are_all_in_the_table() {
    let mut bad = BTreeSet::new();
    let mut seen = 0;
    for name in ["Derivative", "iterationT"] {
        let (pack, _) = load(name);
        let custom: BTreeSet<&str> = pack.properties.custom.iter().map(|c| c.name.as_str()).collect();
        let texts = pack.sets.values().flat_map(|s| s.programs.values()).flat_map(|p| p.stages.values().chain(p.compute.values()).flatten());
        for (ty, n) in texts.flat_map(|t| &t.lines).flat_map(|l| declared(&l.text)) {
            if ["sampler", "isampler", "usampler", "image", "iimage", "uimage"].iter().any(|p| ty.starts_with(p)) || custom.contains(n.as_str()) {
                continue;
            }
            seen += 1;
            match shaderpack::uniforms::find(&n) {
                // bool 在块里存成 int，glUniform1i 设 bool 和 int 也是一样的（iterationT 把 hideGUI 声明成 int）
                Some(u) if u.ty == ty || (u.ty == "bool" && ty == "int") => {}
                Some(u) => _ = bad.insert(format!("{name}：{n} 声明成 {ty}，表里是 {}", u.ty)),
                None => _ = bad.insert(format!("{name}：{ty} {n} 不在表里")),
            }
        }
    }
    assert!(seen > 1000, "只找到 {seen} 处声明，找法不对");
    assert!(bad.is_empty(), "{bad:#?}");
}

/// shaderpack-glsl / 图像和 SSBO / 原子操作：naga 翻不了，要官方 shaderc；返回值用两次也只执行一次。
#[test]
fn atomics_run_once() {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    let client = home.join("horizon-tools/minecraft-26.3/versions/26.3/26.3.jar");
    let cache = std::env::temp_dir().join(format!("rmc-test-shaderc-atomic-{}", std::process::id()));
    let lib = shaderpack::Shaderc::load(&client, &cache, false).unwrap_or_else(|e| panic!("{e}"));
    let vsh = "#version 430 compatibility
uniform uimage3D vox;
layout(std430, binding = 0) buffer B { uint n; uint list[]; } b;
out float v;
void main() {
    uint old = imageAtomicMax(vox, ivec3(gl_Vertex.xyz), 3u);
    v = float(old + old) + float(atomicAdd(b.list[2], 1u));
    gl_Position = ftransform();
}
";
    let fsh = "#version 430 compatibility
in float v;
void main() { gl_FragData[0] = vec4(v); }
";
    let props = "image.vox = none red_integer r32ui unsigned_int true false 8 8 8\nbufferObject.0 = 64\n";
    let files = [("shaders.properties", props), ("composite.vsh", vsh), ("composite.fsh", fsh)].map(|(n, s)| (n, s.as_bytes().to_vec()));
    let pack = Pack::load(&Source::from_files("t", files), &BTreeMap::new(), &Env::default()).unwrap_or_else(|e| panic!("{e}"));
    let t = shaderpack::translate_with(&pack, 1, Some(&lib));
    let Outcome::Ok(p) = &t.programs["composite"] else { panic!("{:?}", t.programs["composite"]) };
    let (mut at, mut max, mut add) = (5, 0, 0);
    while at < p.vertex.len() {
        // OpAtomicUMax、OpAtomicIAdd
        max += (p.vertex[at] & 0xffff == 239) as u32;
        add += (p.vertex[at] & 0xffff == 234) as u32;
        at += (p.vertex[at] >> 16).max(1) as usize;
    }
    assert_eq!((max, add), (1, 1), "{}", p.vertex_glsl);
    drop(lib);
    std::fs::remove_dir_all(&cache).unwrap();
}

/// iterationT 的地形和太阳月亮带几何着色器：有官方 shaderc 时翻得过，没有时算不支持。
#[test]
fn geometry_programs_need_the_official_shaderc() {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    let client = home.join("horizon-tools/minecraft-26.3/versions/26.3/26.3.jar");
    let cache = std::env::temp_dir().join(format!("rmc-test-shaderc-pilot-{}", std::process::id()));
    let lib = shaderpack::Shaderc::load(&client, &cache, false).unwrap_or_else(|e| panic!("{e}"));
    let (pack, _) = load("iterationT");
    let with = shaderpack::translate_with(&pack, 0, Some(&lib));
    let without = translate(&pack);
    for name in ["gbuffers_terrain", "gbuffers_skytextured"] {
        match &with.programs[name] {
            Outcome::Ok(p) => {
                // SPIR-V 的魔数；OpEntryPoint（15）的执行模型 3 是 Geometry
                let code = p.geometry.as_ref().expect("没有几何着色器");
                assert_eq!(code[0], 0x0723_0203);
                let mut at = 5;
                let mut model = None;
                while at < code.len() {
                    if code[at] & 0xffff == 15 {
                        model = Some(code[at + 1]);
                    }
                    at += (code[at] >> 16).max(1) as usize;
                }
                assert_eq!(model, Some(3), "{name}");
            }
            o => panic!("{name}: {o:?}"),
        }
        assert!(matches!(&without.programs[name], Outcome::Unsupported(v) if v[0].contains("几何着色器")), "{name}");
    }
    drop(lib);
    std::fs::remove_dir_all(&cache).unwrap();
}
