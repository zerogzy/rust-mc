//! 企鹅的类型、属性、实体类、刷怪蛋。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/init/PenguinRegistry.class、entity/AdeliePenguinEntity.class、
//! entity/AdeliePenguinEntity$EntityAIExtinguishFire.class、Waddles.class（register、lambda$register$0）、
//! Waddles$Events.class（addEntityAttributes、addToCreativeTab）、utils/ConfigurationHandler.class
//! 和 init/WaddlesSounds.class
//! 改动：实体类写成 `EntityClass` 数据（mod-entities design.md D3、D4）；配置不读文件，取 jar 里的默认值写成常量。

use modapi::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, Goal, ItemProps, MobCategory, MobView, Registrar, Sounds};

/// `ConfigurationHandler$General.dropFish` 的默认值：`shouldDropLoot` 返回它。
pub const DROP_FISH: bool = false;
/// `ConfigurationHandler$General.dropExp` 的默认值。引擎的生物都不掉经验，用不上（design.md Non-Goals 10）。
pub const DROP_EXP: bool = true;
/// `ConfigurationHandler$General.darkostoDefault` 的默认值（渲染器选贴图用，见 `client.rs`）。
pub const DARKOSTO_DEFAULT: bool = false;

/// `AdeliePenguinEntity.TEMPTATION_ITEMS`：`Ingredient.of(Items.COD, Items.SALMON)`；`isFood` 和 `TemptGoal` 用的是同一份。
pub const TEMPTATION_ITEMS: &[&str] = &["minecraft:cod", "minecraft:salmon"];

/// `PenguinRegistry.registerPenguin("adelie_penguin", AdeliePenguinEntity::new, 0.4F, 0.95F)` 的路径。
pub const ADELIE_PENGUIN: &str = "adelie_penguin";

/// `EntityAIExtinguishFire.canUse`：`isBaby() || isOnFire()` 才看 `PanicGoal.canUse`。引擎的生物不会着火，`is_on_fire` 永远是 false。
fn extinguish_fire(m: &MobView) -> bool {
    m.is_baby() || m.is_on_fire()
}

// 照搬的失效：`aiStep` 在客户端 `getX() != zo && moveFlipper` 时给 `rotationFlipper` 加一，但 `moveFlipper` 构造时置 false、
// 再没有地方改它（比较的还是 zo 而不是 xo），所以 `rotationFlipper` 永远是 0，没有用到它的东西，这里不移植。

/// `AdeliePenguinEntity` 这个类：`registerGoals`、`isFood`、`getDefaultDimensions`（`BABY_DIMENSIONS`）、`shouldDropLoot`。
pub fn class() -> EntityClass {
    EntityClass::animal()
        .goal(0, Goal::Float)
        .goal(1, Goal::Panic { speed: 2.0, when: Some(extinguish_fire) })
        .goal(2, Goal::Panic { speed: 1.5, when: None })
        .goal(3, Goal::Breed { speed: 0.8 })
        // 引擎没有北极熊，这一条换算不了，启动时写警告（design.md Non-Goals 3）
        .goal(4, Goal::AvoidEntity { avoid: "minecraft:polar_bear", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(5, Goal::Tempt { speed: 1.0, items: TEMPTATION_ITEMS, can_scare: false })
        .goal(6, Goal::FollowParent { speed: 1.1 })
        .goal(7, Goal::RandomStroll { speed: 1.0 })
        .goal(8, Goal::LookAtPlayer { distance: 6.0 })
        .goal(10, Goal::RandomLookAround)
        .food(TEMPTATION_ITEMS)
        // BABY_DIMENSIONS = ADELIE_PENGUIN.getDimensions().scale(0.5F).withEyeHeight(0.5F)
        .baby_dimensions(0.5, 0.5)
        // shouldDropLoot 返回 dropFish。jar 的战利品表放在 loot_tables/（复数），26.3 读 loot_table/，原模组里本来也读不到
        .should_drop_loot(DROP_FISH)
        // getAmbientSound：isBaby ? ADELIE_BABY_AMBIENT : ADELIE_AMBIENT；getHurtSound、getDeathSound
        .sounds(SOUNDS)
}

/// `WaddlesSounds`：`createSound(name)` 注册的是 `waddles:<name>`；声音文件在 jar 的 `assets/waddles/sounds.json`。
pub const SOUNDS: Sounds = Sounds { ambient: "waddles:adelie.ambient", baby_ambient: "waddles:adelie.baby.ambient", hurt: "waddles:adelie.hurt", death: "waddles:adelie.death" };

/// 注册企鹅的类型、属性、刷怪蛋，把蛋加进刷怪蛋物品页。返回企鹅的类型。
pub fn register(r: &mut Registrar) -> EntityKey {
    // EntityType.Builder.of(AdeliePenguinEntity::new, CREATURE).sized(0.4F, 0.95F).clientTrackingRange(64).updateInterval(1)
    //   .eyeHeight(0.9F).canSpawnFarFromPlayer().build(key)
    let penguin = r.entity_type(
        ADELIE_PENGUIN,
        EntityTypeBuilder::of(class(), MobCategory::Creature).sized(0.4, 0.95).client_tracking_range(64).update_interval(1).eye_height(0.9).can_spawn_far_from_player(),
    );
    // Waddles$Events.addEntityAttributes：put(ADELIE_PENGUIN, AdeliePenguinEntity.createAttributes().build())
    // createAttributes = Animal.createAnimalAttributes().add(MAX_HEALTH, 8.0).add(MOVEMENT_SPEED, 0.16)
    r.entity_attributes(penguin, AttributeSupplier::animal().add(Attribute::MaxHealth, 8.0).add(Attribute::MovementSpeed, 0.16));
    // Waddles.register：ITEM_DEFERRED.registerItem(name + "_spawn_egg", p -> new SpawnEggItem(p.spawnEgg(type)))
    let egg = r.spawn_egg_item(&format!("{ADELIE_PENGUIN}_spawn_egg"), ItemProps::of(), penguin);
    // Waddles$Events.addToCreativeTab：getTabKey() == CreativeModeTabs.SPAWN_EGGS 时 accept
    r.creative_tab_accept("minecraft:spawn_eggs", egg);
    penguin
}
