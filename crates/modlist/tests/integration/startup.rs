//! 从干净的进程走一遍 client 的启动顺序（design.md D3）：`modlist::start` 是第一件碰注册表的事，装注册表要成功。
//!
//! 独立的测试二进制：这个进程里别的东西都没碰过注册表。本文件只能有这一个测试。

#[test]
fn start_installs_registry() {
    let rules = modtest::RulesDir::new();
    let env = modapi::Env { rules_dir: rules.path().to_path_buf() };
    let hooks = modlist::start(None, &env).unwrap_or_else(|e| panic!("启动失败：{e}"));
    assert_eq!(hooks.count::<modapi::BlockDrops>(), 0, "什么模组都没装，事件总线里没有掉落处理器");
    assert!(modapi::reg().find("minecraft:stone").is_some());
    // 装过以后再启动一次：注册表已经冻结
    let e = modlist::start(None, &env).err().expect("第二次启动应失败");
    assert!(e.contains("冻结"), "{e}");
}
