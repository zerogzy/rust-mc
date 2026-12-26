//! FTB Essentials 的指令：家、路径点、返回、随机传送、治疗饱食飞行无敌速度、随身界面、套件
//! （openspec 变更 ftb-essentials-mod，`specs/ftb-essentials`）。
//!
//! 照 FTB Essentials 2101.1.10（ftb-essentials-neoforge-2101.1.10.jar）dev/ftb/mods/ftbessentials/commands/groups/{CheatCommands,
//! TeleportingCommands,MiscCommands}.java、FTBEEventHandler.java；其余来源写在各文件开头。
//! 改动：数据放附件；配置用原件的默认值（`FTBEConfig`）；只有一个维度；要第二个玩家才有意义的指令没有注册（见变更的 debt.md）。

mod data;
mod duration;
mod kit;
mod places;
mod player;

use data::Keys;
use modapi::{ModDef, PermissionLevel, PlayerClone, PlayerLoggedIn, PlayerTick, Prio, Registrar, CommandSource};

/// FTB Essentials 模组。
pub static MOD: ModDef = ModDef { id: "ftbessentials", deps: &[], init };

fn init(r: &mut Registrar) {
    r.language("en_us", include_str!("../lang/en_us.json"));
    r.language("zh_cn", include_str!("../lang/zh_cn.json"));
    let k = Keys::register(r);
    r.register_commands(|d| {
        player::register(d, k);
        places::register(d, k);
        kit::register(d, k);
    });
    // FTBEEventHandler
    r.on::<PlayerLoggedIn>(Prio::Normal, move |e, ctx| kit::auto_grant(e.actor, ctx, k));
    r.on::<PlayerClone>(Prio::Normal, move |e, ctx| places::remember_death(e, ctx, k));
    r.on::<PlayerTick>(Prio::Normal, move |e, ctx| player::keep_abilities(e.actor, ctx, k));
}

/// `CommandUtils.isGamemaster()`
fn gamemaster(s: &CommandSource) -> bool {
    s.has_permission(PermissionLevel::Gamemasters)
}
