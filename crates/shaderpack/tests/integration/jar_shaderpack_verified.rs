//! 读本机的 BSL 10.1.10 和 Complementary Reimagined r5.10.1（openspec 变更 launcher-support，任务 4.2，design.md D7）。
//! 兼容清单（能力 verified-content，需求「有测试才进清单」）里这两项点名的就是这里的测试。
//!
//! 名字以 `jar_` 开头：要本机文件，CI 上不跑（tools/ci/test.ps1）。包只读，直接从 zip 读，不解压到磁盘；找不到就失败，不跳过，
//! 找的地方见 [`zip_path`]。期望的程序名单从 zip 里的文件名自己数，不用被测的代码；默认选项下包自己关掉的列在测试里。

use shaderpack::{Env, Outcome, Pack, Source, translate};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// 三个维度的目录。两个包的程序都在里面，`shaders/` 下面没有直接放的。
const DIMS: [&str; 3] = ["world0", "world-1", "world1"];

/// 找光影包 `file`：先看仓库的 `run/shaderpacks`，再看仓库旁边的 `jars/`、`rust-mc-wt/jars/` 里的 `光影包/<dir>`
/// （design.md D6 的次序）。都没有就 panic。
fn zip_path(dir: &str, file: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let up = root.parent().expect("仓库的上一级目录");
    let shaders = |jars: PathBuf| jars.join("光影包").join(dir);
    let places = [root.join("run").join("shaderpacks"), shaders(up.join("jars")), shaders(up.join("rust-mc-wt").join("jars"))];
    places.iter().map(|d| d.join(file)).find(|p| p.is_file()).unwrap_or_else(|| {
        let dirs: Vec<String> = places.iter().map(|d| d.display().to_string()).collect();
        panic!("缺光影包 {file}（不随程序分发），找过：{}", dirs.join("、"))
    })
}

/// zip 里 `shaders/` 下的文件（自己读，不用被测的代码）：去掉 `shaders/` 的路径 → 内容。
fn in_zip(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let f = std::fs::File::open(path).unwrap_or_else(|e| panic!("打不开 {}：{e}", path.display()));
    let mut z = zip::ZipArchive::new(f).unwrap_or_else(|e| panic!("{} 不是有效的 zip：{e}", path.display()));
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap_or_else(|e| panic!("{} 的第 {i} 项读不了：{e}", path.display()));
        let name = e.name().to_string();
        let Some(rel) = name.strip_prefix("shaders/").filter(|r| !r.is_empty() && !r.ends_with('/')) else { continue };
        let mut b = Vec::new();
        e.read_to_end(&mut b).unwrap_or_else(|e| panic!("{} 的 {name} 解压不了：{e}", path.display()));
        out.insert(rel.to_string(), b);
    }
    out
}

/// 从 zip 读包，用默认选项翻译一遍：没关掉的程序一个不少，全部翻得过。
/// `off` 是默认选项下包自己关掉的程序，`count` 是剩下的个数。
fn translates(dir: &str, file: &str, off: &BTreeSet<String>, count: usize) {
    let path = zip_path(dir, file);
    let files = in_zip(&path);
    let source = Source::open(&path).unwrap_or_else(|e| panic!("{file}：{e}"));
    let got: BTreeSet<&str> = source.paths().collect();
    assert_eq!(got, files.keys().map(String::as_str).collect::<BTreeSet<_>>(), "{file} 读出来的文件");
    for (p, b) in &files {
        assert!(source.get(p) == Some(b.as_slice()), "{file} 的 {p} 读出来的内容和 zip 里的不一样");
    }

    let pack = Pack::load(&source, &BTreeMap::new(), &Env::default()).unwrap_or_else(|e| panic!("{file}：{e}"));
    assert!(pack.unsupported.is_empty(), "{file} 默认选项下用到不支持的功能：{:?}", pack.unsupported);

    // clrwl_ 开头的是给 Colorwheel 用的，不是 Iris 的程序名
    let is_program = |p: &str| p.split_once('/').is_some_and(|(d, n)| DIMS.contains(&d) && !n.starts_with("clrwl_"));
    let all: BTreeSet<String> = files.keys().filter_map(|p| p.strip_suffix(".fsh")).filter(|p| is_program(p)).map(str::to_string).collect();
    assert!(off.is_subset(&all), "前提：关掉的程序 zip 里都有，多写了：{:?}", off.difference(&all).collect::<Vec<_>>());
    let want: BTreeSet<String> = all.difference(off).cloned().collect();
    assert_eq!(want.len(), count, "前提：{file} 默认开着的程序数");

    let start = std::time::Instant::now();
    let t = translate(&pack);
    assert_eq!(t.programs.keys().cloned().collect::<BTreeSet<_>>(), want, "{file} 翻译了的程序");
    // 计算着色器只有 shadowcomp，默认选项下关着
    assert!(t.computes.is_empty(), "{file} 默认选项下不应有计算着色器：{:?}", t.computes.keys().collect::<Vec<_>>());

    let spirv = |code: &[u32]| code.first() == Some(&0x0723_0203);
    let mut bad = Vec::new();
    for (path, o) in &t.programs {
        let Outcome::Ok(p) = o else {
            bad.push(format!("{path}：{o:?}"));
            continue;
        };
        if !spirv(&p.vertex) || !spirv(&p.fragment) {
            bad.push(format!("{path}：翻出来的不是 SPIR-V"));
        }
        // 画几何体的程序都另有一份自己取数的顶点着色器，画地形用
        let name = path.rsplit('/').next().unwrap_or(path);
        let geometry = name.starts_with("gbuffers_") || name.starts_with("dh_") || name == "shadow" || name.starts_with("shadow_");
        match &p.terrain {
            Some(Ok(code)) if geometry && spirv(code) => {}
            None if !geometry => {}
            Some(Err(e)) => bad.push(format!("{path} 的取数变体：{e}")),
            Some(Ok(_)) => bad.push(format!("{path}：不该有取数变体，或者它不是 SPIR-V")),
            None => bad.push(format!("{path}：没有取数变体")),
        }
    }
    println!("{file}：{} 个程序，{:.2} 秒", t.programs.len(), start.elapsed().as_secs_f32());
    assert!(bad.is_empty(), "{file} 有 {} 处不对：\n{}", bad.len(), bad.join("\n"));
}

// verified-content / 有测试才进清单（design.md D7：从 zip 读、默认选项下全部程序翻译得过）
#[test]
fn bsl_translates() {
    // MOTION_BLUR、DOF 默认关；下界的 shadow、composite1 还要 MULTICOLORED_BLOCKLIGHT，也默认关
    let mut off: BTreeSet<String> = DIMS.iter().flat_map(|d| [format!("{d}/composite2"), format!("{d}/composite3")]).collect();
    off.extend(["world-1/shadow".to_string(), "world-1/composite1".to_string()]);
    translates("BSL", "BSL_v10.1.10.zip", &off, 86);
}

// verified-content / 有测试才进清单（design.md D7：从 zip 读、默认选项下全部程序翻译得过）
#[test]
fn complementary_translates() {
    // WORLD_BLUR 默认关
    let off: BTreeSet<String> = DIMS.iter().map(|d| format!("{d}/composite3")).collect();
    translates("Complementary", "ComplementaryReimagined_r5.10.1.zip", &off, 93);
}
