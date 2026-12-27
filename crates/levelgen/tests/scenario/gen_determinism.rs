//! 能力 gen-determinism 的场景测试：同一个种子在任何机器上生成的方块相同。
//! 不读本机文件，CI 和本机都跑：两边 CPU 不同，要算出同一个常数。
//! 矿脉那条是 `world` 的单元测试 `ore::tests::unchanged_without_mods`，同样是写定的常数。

use std::path::{Path, PathBuf};

use levelgen::*;

/// FNV-1a，逐字节。
fn hash(values: impl IntoIterator<Item = u64>) -> u64 {
    values.into_iter().flat_map(u64::to_le_bytes).fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3))
}

/// 场景：固定的输入得到固定的结果（高斯随机数）
#[test]
fn gaussian_is_fixed() {
    let draws = |mut r: RandomSource| (0..20_000).map(move |_| r.next_gaussian().to_bits());
    let h = hash([0, 12345, -4172144997902289642].into_iter().flat_map(|s| draws(RandomSource::xoroshiro(s)).chain(draws(RandomSource::legacy(s)))));
    assert_eq!(h, GAUSSIAN, "算出来的是 {h:#x}");
}

/// 同一份 `next_gaussian` 和原版导出的数逐位对过（`levelgen_noise::random_sequence`），再定的这个数。
const GAUSSIAN: u64 = 0xE01E_0B21_3769_E1D7;

const SETTINGS: &str = r#"{
    "noise": { "min_y": 0, "height": 256 },
    "sea_level": 63,
    "default_block": "minecraft:stone",
    "default_fluid": "minecraft:water",
    "legacy_random_source": false,
    "spawn_target": [],
    "material_rule": { "type": "minecraft:block", "result_state": "minecraft:stone" },
    "noise_router": ROUTER
}"#;

/// 场景：固定的输入得到固定的结果（带 `log` 和 `pow` 的密度函数）
#[test]
fn log_and_pow_are_fixed() {
    // y 从 0 到 256 对应 0.01 到 40，数里带小数，次幂不是平方、开方那几个特例
    let y = r#"{ "type": "gradient", "axis": "y", "from_coordinate": 0, "to_coordinate": 256, "from_value": 0.01, "to_value": 40.0 }"#;
    let functions = [
        ("log", format!(r#"{{ "type": "log", "input": {y} }}"#)),
        ("pow", format!(r#"{{ "type": "pow", "base": {y}, "exponent": 1.7 }}"#)),
        ("exp", format!(r#"{{ "type": "pow", "base": 1.3, "exponent": {y} }}"#)),
        ("both", format!(r#"{{ "type": "pow", "base": {y}, "exponent": {{ "type": "log", "input": {y} }} }}"#)),
    ];
    let names = NoiseRouter::NAMES.map(|n| format!("\"{n}\": 0.0")).join(", ");
    let settings = SETTINGS.replace("ROUTER", &format!("{{ {names} }}"));
    let paths: Vec<String> = functions.iter().map(|(n, _)| format!("density_function/{n}.json")).collect();
    let mut files: Vec<(&str, &str)> = paths.iter().zip(&functions).map(|(p, (_, text))| (p.as_str(), text.as_str())).collect();
    files.push(("noise_settings/test.json", &settings));
    let data = WorldgenData::from_files(files).unwrap();
    let state = RandomState::new(&data, &data.noise_settings("test").unwrap(), 1).unwrap();

    let mut all = Vec::new();
    for (name, _) in &functions {
        let sampler = state.sampler(&data.density_function(name).unwrap());
        let values: Vec<f32> = (0..=256).map(|y| sampler.sample_value(&mut SamplerContext::uncached(), 3, y, -5)).collect();
        assert!(values.iter().all(|v| v.is_finite()) && values[0] != values[256], "前提：{name} 真的随高度变");
        all.extend(values.into_iter().map(|v| v.to_bits() as u64));
    }
    let h = hash(all);
    assert_eq!(h, LOG_AND_POW, "算出来的是 {h:#x}");
}

const LOG_AND_POW: u64 = 0x57DA_A150_9AB4_7663;

/// 标准库里精度没有规定、交给系统数学库算的函数。
const UNSPECIFIED: [&str; 24] = [
    "ln", "ln_1p", "log", "log2", "log10", "exp", "exp2", "exp_m1", "powf", "cbrt", "hypot", "sin", "cos", "tan", "sin_cos", "asin", "acos", "atan",
    "atan2", "sinh", "cosh", "tanh", "asinh", "acosh",
];

/// 一段代码里用了标准库的这些函数的行：`x.sin()`、`f64::sin(x)`、`f64::sin`。
/// 标准库的 `log` 要给底数；`.log()` 是 `Interval` 自己的方法，不算。
fn std_math(code: &str) -> Vec<(usize, &str)> {
    let ends = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    let used = |line: &str| {
        let line = line.split("//").next().unwrap().replace(".log()", "");
        let path = |f: &str| ["f32::", "f64::"].iter().any(|t| line.split(&format!("{t}{f}")).skip(1).any(ends));
        UNSPECIFIED.iter().any(|f| line.contains(&format!(".{f}(")) || path(f))
    };
    code.lines().enumerate().filter(|(_, l)| used(l)).map(|(i, l)| (i + 1, l.trim())).collect()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("读不了 {}：{e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// 场景：有人写回去
#[test]
fn no_system_math_in_generation() {
    // 扫描自己认得出：每个函数的两种写法都报，换成 libm 的、注释里的、名字只是开头相同的不报
    for f in UNSPECIFIED {
        assert_eq!(std_math(&format!("let a = 1;\nlet b = x.{f}(y);")).len(), 1, "认不出 .{f}(");
        assert_eq!(std_math(&format!("let b = v.map(f64::{f});")).len(), 1, "认不出 f64::{f}");
    }
    assert!(std_math("libm::sin(x); // 原来是 x.sin()\nx.sqrt(); x.floor(); f64::expect(x); x.sinful();").is_empty());

    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![crates.join("../mods/real_earth/src/ore.rs")];
    sources(&crates.join("levelgen/src"), &mut files);
    sources(&crates.join("structure/src"), &mut files);
    assert!(files.len() > 30, "前提：扫到了生成代码，只有 {} 个文件", files.len());
    let mut bad = Vec::new();
    for file in files {
        let code = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("读不了 {}：{e}", file.display()));
        bad.extend(std_math(&code).into_iter().map(|(n, l)| format!("{}:{n}: {l}", file.strip_prefix(crates).unwrap().display())));
    }
    assert!(bad.is_empty(), "生成代码要用 libm，标准库的这些函数在不同机器上末位可能不同：\n{}", bad.join("\n"));
}
