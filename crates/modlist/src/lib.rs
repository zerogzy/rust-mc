//! 游戏装载的模组列表，客户端和服务器共用这一份（design.md D3）。
//!
//! 列表的顺序就是初始化顺序，也是同一优先级里处理器的先后；加一个模组就是这里加一行。

use modapi::{Env, Hooks, ModDef};

pub static ALL: &[&ModDef] = &[&incontrol::MOD, &mcwwindows::MOD];

/// 启动：按 `--mods` 过滤模组列表（`only` 为 None 时装全部）→ 初始化、建事件总线和注册表 → 装上注册表（冻结）。
/// 必须是进程里第一件碰注册表的事（design.md D3）；之前有代码碰过时报错，报错里有那次取用的调用栈。
pub fn start(only: Option<&[&str]>, env: &Env) -> Result<Hooks, String> {
    let list: Vec<&ModDef> = match only {
        None => ALL.to_vec(),
        Some(ids) => {
            if let Some(bad) = ids.iter().find(|id| !ALL.iter().any(|m| m.id == **id)) {
                return Err(format!("--mods 里的模组 {bad} 不在游戏的模组列表里（有 {}）", ALL.iter().map(|m| m.id).collect::<Vec<_>>().join("、")));
            }
            // 顺序仍按游戏的模组列表
            ALL.iter().filter(|m| ids.contains(&m.id)).copied().collect()
        }
    };
    modapi::build_all(&list, env)?.install()
}