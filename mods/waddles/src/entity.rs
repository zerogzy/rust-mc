//! 企鹅的类型、属性、实体类、刷怪蛋。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/init/PenguinRegistry.class、entity/AdeliePenguinEntity.class、
//! entity/AdeliePenguinEntity$EntityAIExtinguishFire.class、Waddles.class（register、lambda$register$0）、
//! Waddles$Events.class（addEntityAttributes、addToCreativeTab）和 init/WaddlesSounds.class
//! 改动：实体类写成 `EntityClass` 数据（mod-entities design.md D3；字段、`aiStep`、`getWalkTargetValue` 见 mod-entity-ai design.md D11）。

use crate::config::Config;
use crate::spawn::PENGUIN_SPAWNABLE_BLOCKS;
use modapi::{Attribute, AttributeSupplier, EntityClass, EntityFields, EntityKey, EntityTypeBuilder, Goal, GoalCtx, ItemProps, MobCategory, MobView, Registrar, Sounds, WalkTarget};

/// `AdeliePenguinEntity.TEMPTATION_ITEMS`：`Ingredient.of(Items.COD, Items.SALMON)`；`isFood` 和 `TemptGoal` 用的是同一份。
pub const TEMPTATION_ITEMS: &[&str] = &["minecraft:cod", "minecraft:salmon"];

/// `PenguinRegistry.registerPenguin("adelie_penguin", AdeliePenguinEntity::new, 0.4F, 0.95F)` 的路径。
pub const ADELIE_PENGUIN: &str = "adelie_penguin";

/// `EntityAIExtinguishFire.canUse`：`isBaby() || isOnFire()` 才看 `PanicGoal.canUse`。引擎的生物不会着火，`is_on_fire` 永远是 false。
fn extinguish_fire(m: &MobView) -> bool {
    m.is_baby() || m.is_on_fire()
}

/// `AdeliePenguinEntity` 的字段。jar 里没有存、读方法，不随存档。
///
/// 照搬的失效：`moveFlipper` 构造时置 false、全 jar 没有别处改它，所以 `rotationFlipper` 一直是 0，鳍不拍动。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Penguin {
    pub rotation_flipper: i16,
    pub move_flipper: bool,
}

/// `AdeliePenguinEntity.aiStep`。原件拿 `getX()` 和 `zo` 比（不是 `xo`），照搬；原件只在客户端做，引擎不分两端。
fn ai_step(c: &mut GoalCtx) {
    let moved = c.position().x != c.old_position().z;
    if let Some(p) = c.data_mut::<Penguin>()
        && moved
        && p.move_flipper
    {
        p.rotation_flipper = p.rotation_flipper.wrapping_add(1);
    }
}

/// `AdeliePenguinEntity.getWalkTargetValue`：脚下在标签 `waddles:penguin_spawnable_blocks` 里是 10，否则照 `Animal`。
fn walk_target_value(t: &WalkTarget) -> f32 {
    if t.below_is(PENGUIN_SPAWNABLE_BLOCKS) { 10.0 } else { t.animal() }
}

/// `AdeliePenguinEntity` 这个类：`registerGoals`、`isFood`、`getDefaultDimensions`（`BABY_DIMENSIONS`）、`shouldDropLoot`。
pub fn class(cfg: &Config) -> EntityClass {
    let drop_fish = cfg.drop_fish.clone();
    EntityClass::animal()
        .goal(0, Goal::Float)
        .goal(1, Goal::Panic { speed: 2.0, when: Some(extinguish_fire) })
        .goal(2, Goal::Panic { speed: 1.5, when: None })
        .goal(3, Goal::Breed { speed: 0.8 })
        // 引擎没有北极熊，这一条谁也躲不着，启动时写警告
        .goal(4, Goal::AvoidEntity { avoid: "minecraft:polar_bear", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(5, Goal::Tempt { speed: 1.0, items: TEMPTATION_ITEMS, can_scare: false })
        .goal(6, Goal::FollowParent { speed: 1.1 })
        .goal(7, Goal::RandomStroll { speed: 1.0 })
        .goal(8, Goal::LookAtPlayer { distance: 6.0 })
        .goal(10, Goal::RandomLookAround)
        .fields(EntityFields::of(Penguin::default).sync(
            |p, out| out.extend(p.rotation_flipper.to_le_bytes()),
            |p, b| {
                if let Ok(b) = b.try_into() {
                    p.rotation_flipper = i16::from_le_bytes(b);
                }
            },
        ))
        .ai_step(ai_step)
        .walk_target_value(walk_target_value)
        .food(TEMPTATION_ITEMS)
        // BABY_DIMENSIONS = ADELIE_PENGUIN.getDimensions().scale(0.5F).withEyeHeight(0.5F)
        .baby_dimensions(0.5, 0.5)
        // shouldDropLoot 返回 dropFish。jar 的战利品表放在 loot_tables/（复数），26.3 读 loot_table/，原模组里本来也读不到
        .should_drop_loot_by(move || *drop_fish.get())
        // getAmbientSound：isBaby ? ADELIE_BABY_AMBIENT : ADELIE_AMBIENT；getHurtSound、getDeathSound
        .sounds(SOUNDS)
}

/// `WaddlesSounds`：`createSound(name)` 注册的是 `waddles:<name>`；声音文件在 jar 的 `assets/waddles/sounds.json`。
pub const SOUNDS: Sounds = Sounds { ambient: "waddles:adelie.ambient", baby_ambient: "waddles:adelie.baby.ambient", hurt: "waddles:adelie.hurt", death: "waddles:adelie.death" };

/// 注册企鹅的类型、属性、刷怪蛋，把蛋加进刷怪蛋物品页。返回企鹅的类型。
pub fn register(r: &mut Registrar, cfg: &Config) -> EntityKey {
    // EntityType.Builder.of(AdeliePenguinEntity::new, CREATURE).sized(0.4F, 0.95F).clientTrackingRange(64).updateInterval(1)
    //   .eyeHeight(0.9F).canSpawnFarFromPlayer().build(key)
    let penguin = r.entity_type(
        ADELIE_PENGUIN,
        EntityTypeBuilder::of(class(cfg), MobCategory::Creature).sized(0.4, 0.95).client_tracking_range(64).update_interval(1).eye_height(0.9).can_spawn_far_from_player(),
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
