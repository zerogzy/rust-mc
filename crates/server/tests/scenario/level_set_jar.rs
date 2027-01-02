//! 场景测试：从模组 jar 的 mod_data 读取维度和维度类型。

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use modjar::Jars;
use server::world::session::{self, Config, Create};
use sim::hooks::Hooks;
use sim::player::GameMode;
use zip::write::SimpleFileOptions;

use crate::level_storage::{Root, WORLD};

/// 在模组目录里现场写一个 jar，两个维度和它们引用的类型都只在归档里。
fn write_jar(path: &Path) {
    let entries = [
        ("META-INF/neoforge.mods.toml", "[[mods]]\nmodId=\"rmc_test_level_jar\"\nversion=\"1\"\n"),
        ("data/rmc_test_level_jar/dimension/cave.json", r#"{
            "type": "rmc_test_level_jar:low",
            "generator": {
                "type": "minecraft:flat",
                "settings": {
                    "biome": "minecraft:plains",
                    "features": false,
                    "lakes": false,
                    "layers": [{"block": "minecraft:stone", "height": 1}],
                    "structure_overrides": []
                }
            }
        }"#),
        ("data/rmc_test_level_jar/dimension/deep.json", r#"{
            "type": "rmc_test_level_jar:low",
            "generator": {
                "type": "minecraft:noise",
                "settings": "minecraft:nether",
                "biome_source": {"type": "minecraft:multi_noise", "preset": "minecraft:nether"}
            }
        }"#),
        ("data/rmc_test_level_jar/dimension_type/low.json", r##"{
            "has_skylight": false,
            "has_ceiling": true,
            "has_ender_dragon_fight": false,
            "coordinate_scale": 1.0,
            "min_y": 0,
            "height": 128,
            "logical_height": 96,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0,
            "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0
        }"##),
    ];
    let mut jar = zip::ZipWriter::new(File::create(path).expect("建测试模组 jar"));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, contents) in entries {
        jar.start_file(name, options).expect("写 jar 条目");
        jar.write_all(contents.as_bytes()).expect("写 jar 内容");
    }
    jar.finish().expect("写完 jar");
}

// level-set / 一局里有哪些世界 / 需求的说明：维度类型在模组 jar 里找
// level-set / 一局里有哪些世界 / 引擎还生成不了的维度
#[test]
fn 从模组归档找维度类型() {
    const CHILD_DIR: &str = "RMC_TEST_LEVEL_SET_JAR_DIR";
    let Some(mods_dir) = std::env::var_os(CHILD_DIR) else {
        // 模组 jar 表只能装一次，在子进程里安装，由父进程清理临时目录。
        let root = Root::new("level-set-jar");
        write_jar(&root.0.join("level-set.jar"));
        let (_, test) = concat!(module_path!(), "::从模组归档找维度类型")
            .split_once("::")
            .expect("测试应在模块里");
        let out = Command::new(std::env::current_exe().expect("找不到测试程序"))
            .args([test, "--exact", "--nocapture"])
            .env(CHILD_DIR, &root.0)
            .output()
            .expect("启动子测试进程");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "子进程应跑过一个测试：\n{stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    };

    let jars = Jars::scan(Path::new(&mods_dir)).expect("扫描模组目录");
    assert!(jars.by_mod("rmc_test_level_jar").is_some(), "前提：扫描到测试模组 jar");
    modjar::install(jars).expect("安装模组 jar 表");

    // 开新世界，只让默认启用的 mod_data 提供这个维度及其类型。
    let config = Config {
        dir: None,
        jar: None,
        extra_packs: &[],
        hooks: Hooks::shared_empty(),
        debug: None,
    };
    let new = Create {
        name: WORLD.into(),
        seed: 7,
        mode: GameMode::Survival,
        allow_commands: false,
        difficulty: Default::default(),
        preset: "minecraft:flat".into(),
        settings: None,
    };
    let log = world::log::Capture::start();
    let prepared = session::prepare(&config, None, &new, WORLD).expect("应能打开引用模组维度类型的世界");
    let [cave] = prepared.others.as_slice() else {
        panic!("mod_data 应加一个维度，实际有 {} 个", prepared.others.len());
    };
    assert_eq!(cave.id.as_str(), "rmc_test_level_jar:cave");
    let dimension = &cave.terrain.stem().dimension;
    assert_eq!(dimension.id.as_str(), "rmc_test_level_jar:low");
    assert_eq!(dimension.height.min_y(), 0);
    assert_eq!(dimension.height.height(), 128);
    assert_eq!(dimension.logical_height, 96);
    assert!(!dimension.has_skylight, "归档里的维度类型没有天空光");
    // 同一归档里的下界噪声维度应省略，并指出是哪一个维度和哪份地形设置。
    let lines = log.lines();
    assert!(
        lines.iter().any(|l| l.contains("rmc_test_level_jar:deep") && l.contains("minecraft:nether")),
        "日志应指出归档里不支持的维度和噪声设置：{lines:?}"
    );
}
