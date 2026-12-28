//! 物理结构：方块搭的刚体（船），会浮、会撞、会压在一起。物理内核是 `phys`，系数照 Sable，设计见 `docs/物理/物理引擎设计.md`。
//!
//! 现在还没有让玩家自己造船的办法，只有测试视图 `--ui-test physics_structures:{ships=<几艘>|sea=<几艘>}` 会放。

use modapi::client::event::{ClientEvents, UiTest};
use modapi::client::sub_level::SubLevelRegistrar;
use modapi::{ModDef, Prio, Registrar};

mod ships;

pub use ships::Ships;

pub static MOD: ModDef = ModDef { id: "physics_structures", deps: &[], init };

fn init(r: &mut Registrar) {
    r.register_sub_levels(|| Box::new(Ships::default()));
    r.on_client::<UiTest>(Prio::Normal, |ev| {
        if ev.mod_id != MOD.id {
            return;
        }
        let (what, n) = ev.what.split_once('=').unwrap_or((ev.what, "1"));
        match (what, n.parse()) {
            ("ships" | "sea", Ok(n)) => ships::want(n, what == "sea"),
            _ => panic!("没有 {} 这个视图", ev.what),
        }
    });
}
