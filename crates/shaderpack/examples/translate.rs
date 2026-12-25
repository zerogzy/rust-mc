//! 读一个光影包并翻译全部程序，报用时和翻不过的程序。
//! 用法：cargo run -p shaderpack --release --example translate -- <包> [--set 选项=值]... [--dump 空目录] [--cache 目录]
//! `--dump` 把每个程序的中间 GLSL 和 SPIR-V 写出来，给别的工具核对。

use shaderpack::{Env, Outcome, Pack, Source, translate, translate_cached, translate_with};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

const ROUNDS: usize = 5;

/// 跑几遍，给出最后的结果和用时的中位数（毫秒）。
fn time<T>(mut f: impl FnMut() -> T) -> (T, f64) {
    let mut ms = Vec::new();
    let mut last = None;
    for _ in 0..ROUNDS {
        let t = Instant::now();
        last = Some(f());
        ms.push(t.elapsed().as_secs_f64() * 1e3);
    }
    ms.sort_by(f64::total_cmp);
    (last.unwrap(), ms[ROUNDS / 2])
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (mut path, mut dump, mut cache, mut changed) = (None, None, None, BTreeMap::new());
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(format!("{a} 后面要有值"));
        match a.as_str() {
            "--dump" => dump = Some(PathBuf::from(value()?)),
            "--cache" => cache = Some(PathBuf::from(value()?)),
            "--set" => {
                let v = value()?;
                let (k, v) = v.split_once('=').ok_or("--set 要写成 选项=值")?;
                changed.insert(k.to_string(), v.to_string());
            }
            _ if a.starts_with("--") || path.is_some() => return Err(format!("不认识的参数 {a}").into()),
            _ => path = Some(PathBuf::from(a)),
        }
    }
    let path = path.ok_or("要给出光影包的位置")?;
    let env = Env::default();
    let load = || Source::open(&path).and_then(|s| Pack::load(&s, &changed, &env));
    let (pack, load_ms) = time(load);
    let pack = pack?;
    let (t, all_ms) = time(|| translate(&pack));
    let (_, one_ms) = time(|| translate_with(&pack, 1, None));

    let mut ok = 0;
    let mut bytes = 0;
    for (path, o) in &t.programs {
        match o {
            Outcome::Ok(p) => {
                ok += 1;
                bytes += (p.vertex.len() + p.fragment.len()) * 4;
                if let Some(d) = &dump {
                    std::fs::create_dir_all(d)?;
                    let name = path.replace('/', "__");
                    for (ext, glsl, spv) in [("vert", &p.vertex_glsl, &p.vertex), ("frag", &p.fragment_glsl, &p.fragment)] {
                        std::fs::write(d.join(format!("{name}.{ext}")), glsl)?;
                        std::fs::write(d.join(format!("{name}.{ext}.spv")), spv.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>())?;
                    }
                }
            }
            Outcome::Unsupported(why) => println!("  不支持 {path}：{}", why.join("、")),
            Outcome::Error(e) => println!("  出错 {path}：{e}"),
        }
    }
    println!("{ok}/{} 个程序翻译得过，警告 {} 条，SPIR-V {:.1} MB", t.programs.len(), pack.warnings.len(), bytes as f64 / 1e6);
    println!("读包 {load_ms:.0} ms，翻译 {all_ms:.0} ms（一个线程 {one_ms:.0} ms），{ROUNDS} 遍的中位数");
    if let Some(d) = cache {
        translate_cached(&pack, &d, None);
        let ((_, status), ms) = time(|| translate_cached(&pack, &d, None));
        println!("有缓存 {ms:.0} ms（{status:?}）");
    }
    Ok(())
}
