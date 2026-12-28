//! 场景测试：能力 mod-bundled-resources（openspec 变更 polymorph-mod，`specs/mod-bundled-resources/spec.md`）。
//! 模组目录是 `rmc-test-*` 临时目录，测完删掉。

use modjar::{Files, Jars};
use std::io::Write;
use world::log::Capture;

const FILES: Files = &[("assets/rmc_test_own/textures/a.png", b"own"), ("data/rmc_test_own/tags/item/b.json", b"{}")];

// mod-bundled-resources / 模组自带资源 / 读自带的文件
#[test]
fn reads_like_a_jar() {
    let mut j = Jars::empty();
    assert_eq!(j.read("rmc_test_own", "assets/rmc_test_own/textures/a.png"), None, "没加进来时读不到");
    j.add_bundled("rmc_test_own", FILES);
    assert_eq!(j.read("rmc_test_own", "assets/rmc_test_own/textures/a.png").as_deref(), Some(&b"own"[..]));
    assert_eq!(j.read("rmc_test_own", "assets/rmc_test_own/textures/none.png"), None);
    let tags: Vec<_> = j.data_files("tags/item").into_iter().map(|f| (f.namespace, f.path, f.bytes)).collect();
    assert_eq!(tags, [("rmc_test_own".to_owned(), "b".to_owned(), b"{}".to_vec())]);
}

// mod-bundled-resources / 模组自带资源 / 读自带的文件：命名空间不是模组自己的 id 也读得到
#[test]
fn reads_another_namespace() {
    const OTHER: Files = &[("assets/rmc_test_other/models/a.json", b"{}"), ("assets/rmc_test_own/textures/a.png", b"other")];
    let mut j = Jars::empty();
    j.add_bundled("rmc_test_third", OTHER);
    assert_eq!(j.read("rmc_test_other", OTHER[0].0).as_deref(), Some(&b"{}"[..]));
    j.add_bundled("rmc_test_own", FILES);
    assert_eq!(j.read("rmc_test_own", FILES[0].0).as_deref(), Some(&b"own"[..]), "先用这个命名空间自己的模组");
}

// mod-bundled-resources / 模组自带资源 / 同一个模组也有 jar
#[test]
fn bundled_wins_over_the_jar() {
    let dir = std::env::temp_dir().join(format!("rmc-test-{}-bundled", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut z = zip::ZipWriter::new(std::fs::File::create(dir.join("own-9.jar")).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    for (name, text) in [("META-INF/neoforge.mods.toml", "[[mods]]\nmodId=\"rmc_test_own\"\nversion=\"9\"\n"), (FILES[0].0, "jar")] {
        z.start_file(name, o).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    let mut j = Jars::scan(&dir).unwrap();
    assert_eq!(j.read("rmc_test_own", FILES[0].0).as_deref(), Some(&b"jar"[..]), "前提：jar 里有这个文件");
    let log = Capture::start();
    j.add_bundled("rmc_test_own", FILES);
    assert_eq!(j.read("rmc_test_own", FILES[0].0).as_deref(), Some(&b"own"[..]));
    assert_eq!(j.jars.len(), 1);
    assert!(log.lines().iter().any(|l| l.contains("own-9.jar")), "{:?}", log.lines());
    drop(j);
    let _ = std::fs::remove_dir_all(&dir);
}
