//! create-registry 的可选加载。实际 DLL 和原包一起启动的场景另测。

use modtest::RulesDir;

/// 启动会冻结全局注册表，每个场景在独立进程里启动一次。
fn in_child(test: &str, body: impl FnOnce(&modapi::Env)) {
    const CHILD: &str = "RMC_TEST_CREATE_REGISTRY_CHILD";
    if std::env::var(CHILD).as_deref() == Ok(test) {
        let rules = RulesDir::new();
        body(&modapi::Env { rules_dir: rules.path().to_path_buf() });
        return;
    }

    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试程序"))
        .arg(format!("create_registry::{test}"))
        .args(["--exact", "--nocapture"])
        .env(CHILD, test)
        .output()
        .expect("启动测试子进程");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && stdout.contains("1 passed"), "子进程未通过场景 {test}：\n{stdout}\n{stderr}");
}

// create-registry / 可选加载 / 空目录
#[test]
fn 空目录() {
    in_child("空目录", |env| {
        let dir = RulesDir::new();
        modlist::link();
        let (jars, choices) = modload::pick(dir.path(), None).expect("扫描空模组目录");
        assert!(jars.jars.is_empty(), "空目录不应扫出 jar");
        assert!(!choices.iter().any(|m| m.id() == "create"), "空目录不应选中 create");
        let defaults = modlist::selected(None).expect("默认选择");
        assert!(!defaults.iter().any(|m| m.id == "create"), "默认不应启用 create");

        modlist::start(None, env).expect("默认启动");
        let reg = modapi::reg();
        assert!(reg.find("minecraft:stone").is_some(), "应能查到原版石头");
        assert!(reg.find("create:shaft").is_none(), "原版注册表不应有机械动力的传动杆");
    });
}

// create-registry / 可选加载 / 原包（只核对模组标识和资源版本声明）
#[test]
fn 原包声明() {
    in_child("原包声明", |env| {
        for (name, ids) in [("OPTIONAL", modlist::OPTIONAL), ("KNOWN", modload::KNOWN)] {
            assert_eq!(ids.iter().filter(|&&id| id == "create").count(), 1, "{name} 应恰好列出一次 create");
        }
        assert_eq!(modlist::ALL.iter().filter(|m| m.id == "create").count(), 1, "模组列表应恰好有一个 create");
        let only: Option<&[&str]> = Some(&["create"]);
        let selected = modlist::selected(only).expect("按原包标识选择机械动力");
        assert_eq!(selected.iter().map(|m| m.id).collect::<Vec<_>>(), ["create"]);

        let hooks = modlist::start(only, env).expect("只启用机械动力");
        assert_eq!(hooks.jar_resources(), &[("create", "6.0.10")], "应只声明一次机械动力原包及其版本");
    });
}
