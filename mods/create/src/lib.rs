//! 照 Create 6.0.10 com/simibubi/create/Create.java 的模组入口移植。
//! 改动：通过本项目的 Registrar 登记，资源由玩家的原始 jar 提供。

use modapi::{ModDef, Registrar};

pub static MOD: ModDef = ModDef { id: "create", deps: &[], init };

fn init(r: &mut Registrar) {
    r.resources_from_jar("6.0.10");
}
