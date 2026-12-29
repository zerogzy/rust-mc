//! 原版扩展模组（`vanilla_extra`）：底层不做的原版 26.3 内容放在这里，装上就是完整的原版
//! （openspec 变更 vanilla-extra-mobs，`docs/总纲/内容取舍.md`「原版扩展模组」）。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/EntityTypes.java、ai/attributes/DefaultAttributes.java、
//! SpawnPlacements.java、item/Items.java 里这几种的登记
//! 改动：注册写成本项目的 `Registrar`，挂在 `minecraft` 命名空间下（design.md D2）。
//!
//! 一种生物一个文件；没有照到的写在各个文件头和变更的 `debt.md`。模型、贴图、声音、战利品表运行时从官方 jar 读。

pub mod armor;
pub mod client;
pub mod creeper;
pub mod items;
pub mod skeleton;
pub mod spider;
pub mod zombie;

use modapi::{AttributeSupplier, EntityKey, EntityTypeBuilder, ItemProps, ModDef, Registrar};

/// 原版扩展模组。
pub static MOD: ModDef = ModDef { id: ID, deps: &[], init };

pub const ID: &str = "vanilla_extra";

pub fn init(r: &mut Registrar) {
    r.in_namespace("minecraft", |r| {
        let bow = items::register(r);
        armor::register(r);
        // 次序照 `EntityTypes`（按名字排）
        let creeper = creeper::register(r);
        let skeleton = skeleton::register(r);
        let spider = spider::register(r);
        let zombie = zombie::register(r);
        client::register(r, bow, &client::Keys { creeper, skeleton, spider, zombie });
    });
}

/// 类型、属性、刷怪蛋（`<名字>_spawn_egg`）一起登记。
fn mob(r: &mut Registrar, name: &str, ty: EntityTypeBuilder, attributes: AttributeSupplier) -> EntityKey {
    let key = r.entity_type(name, ty);
    r.entity_attributes(key, attributes);
    let egg = r.spawn_egg_item(&format!("{name}_spawn_egg"), ItemProps::of(), key);
    r.creative_tab_accept("minecraft:spawn_eggs", egg);
    key
}
