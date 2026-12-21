//! 游戏装载的模组列表，客户端和服务器共用这一份（design.md D3）。
//!
//! 列表的顺序就是初始化顺序，也是同一优先级里处理器的先后；加一个模组就是这里加一行。

use modapi::ModDef;

pub static ALL: &[&ModDef] = &[&incontrol::MOD];
