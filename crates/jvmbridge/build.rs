//! 编桥的 Java 那一半和测试模组（design.md D4）。
//!
//! 有 JDK 25：`java/` 编成类、压成 `bridge.zip` 给程序嵌进去；`testmod/<名字>/`（`src/` 是源码，`res/` 是原样放进 jar 的文件）
//! 各编成 `<名字>.jar`。没有：`bridge.zip` 是空文件，给一条 `cargo:warning`，照样编得过。javac 报错时编译失败。

#[path = "src/java_home.rs"]
#[allow(dead_code)]
mod java_home;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let root = here.ancestors().nth(2).unwrap().to_path_buf();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/java_home.rs");
    println!("cargo:rerun-if-changed=java");
    println!("cargo:rerun-if-changed=testmod");
    println!("cargo:rerun-if-env-changed=RMC_JAVA_HOME");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    // 只在文件有的时候盯着它：盯一个不存在的文件，cargo 每次都会重编
    let hint = root.join("run/java-home.txt");
    if hint.is_file() {
        println!("cargo:rerun-if-changed={}", hint.display());
    }
    println!("cargo:rustc-env=RMC_TEST_MOD_DIR={}", out.join("testmod").display());

    let zip = out.join("bridge.zip");
    let javac = if cfg!(windows) { "bin/javac.exe" } else { "bin/javac" };
    let places: Vec<_> = java_home::places(&root).into_iter().filter(|p| p.what != "run/jre").collect();
    let jdk = match java_home::find(&places, javac) {
        Ok(d) => d,
        Err(why) => {
            println!("cargo:warning=没有找到 JDK 25，程序里不带兼容桥的 Java 那一半，要跑 Java 的模组 jar 会跳过。找过：{why}");
            fs::write(&zip, b"").unwrap();
            return;
        }
    };

    let classes = out.join("classes");
    compile(&jdk.join(javac), &here.join("java"), None, &classes);
    pack(&zip, &[&classes]);

    let mods = out.join("testmod");
    let _ = fs::remove_dir_all(&mods);
    fs::create_dir_all(&mods).unwrap();
    for e in fs::read_dir(here.join("testmod")).into_iter().flatten().flatten() {
        if !e.path().is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let c = out.join("testmod-classes").join(&name);
        compile(&jdk.join(javac), &e.path().join("src"), Some(&classes), &c);
        // `gone` 包里的类编的时候要有、jar 里不要，测"运行时找不到类"
        for d in fs::read_dir(&c).into_iter().flatten().flatten() {
            let _ = fs::remove_dir_all(d.path().join("gone"));
        }
        pack(&mods.join(format!("{name}.jar")), &[&c, &e.path().join("res")]);
    }
}

/// 编 `src` 下全部 `.java` 到 `to`（先清空）。
fn compile(javac: &Path, src: &Path, classpath: Option<&Path>, to: &Path) {
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to).unwrap();
    let list = files(src).into_iter().filter(|p| p.extension().is_some_and(|x| x == "java")).collect::<Vec<_>>();
    // 文件太多，命令行放不下，写成参数文件；路径里的反斜杠要转义
    let args = to.with_extension("args");
    let text: String = list.iter().map(|p| format!("\"{}\"\n", p.display().to_string().replace('\\', "/"))).collect();
    fs::write(&args, text).unwrap();
    let mut c = Command::new(javac);
    // 参数文件按系统默认编码读，源码目录可能有中文，所以指定 UTF-8
    c.args(["-J-Dfile.encoding=UTF-8", "-J-Dstdout.encoding=UTF-8", "-J-Dstderr.encoding=UTF-8", "--release", "25", "-encoding", "UTF-8", "-proc:none", "-parameters", "-nowarn", "-d"]).arg(to);
    if let Some(cp) = classpath {
        c.arg("-cp").arg(cp);
    }
    c.arg(format!("@{}", args.display()));
    let o = c.output().unwrap_or_else(|e| panic!("跑不了 {}：{e}", javac.display()));
    if !o.status.success() {
        panic!("javac 编 {} 失败：\n{}{}", src.display(), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}

/// 把几个目录下的文件压成一个 zip（相对路径，按名字排序，内容一样时结果一样）。
fn pack(to: &Path, dirs: &[&Path]) {
    let mut z = zip::ZipWriter::new(fs::File::create(to).unwrap());
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for d in dirs {
        for f in files(d) {
            z.start_file(f.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"), opt).unwrap();
            z.write_all(&fs::read(&f).unwrap()).unwrap();
        }
    }
    z.finish().unwrap();
}

/// 目录下的全部文件，排好序；目录不存在时是空的。
fn files(d: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { v.extend(files(&p)) } else { v.push(p) }
    }
    v.sort();
    v
}
