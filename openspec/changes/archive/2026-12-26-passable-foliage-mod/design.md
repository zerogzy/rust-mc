# 设计：passable-foliage-mod

## Context

对照的原件：`PassableFoliage-1.21.1-NeoForge-9.3.2.jar`（源码标签 `neoforge-9.3.2`，提交 `b563018`）的 `PassableFoliage.onEntityCollidedWithLeaves`、`mixin/BlockStateMixin`、`mixin/PathfindingContextMixin`、`PassableFoliageCommonConfig` 的默认值，标签 `passables`（`#minecraft:leaves`）、`no_slowness`（蝙蝠）。原件用 Mixin，NeoForge 没有对应的事件。

## Decisions

### D1 按标签去掉碰撞

`Registrar::no_collision_blocks(标签, 回调)`：建注册表、展开标签以后，给标签里每个方块的状态加上 `flag::PASSABLE`。这个标志原来由底层按类 `LeavesBlock` 加，改成只由模组加。碰撞形状表不动：雪、水、火把照样认它有形状（原件用 `suppressPassableCheck` 做到同样的事）。标签不存在时报错。两个模组登记同一个方块，后登记的说了算。

### D2 回调

`EntityInsideFn = fn(&mut InsideCtx)`，`InsideCtx { state, first, entity }`，`entity` 是 `dyn InsideEntity`（摔落距离、速度、放声音、`cause_fall_damage` 等，方法名照原版 `Entity`、`LivingEntity`）。每刻移动以后，对身子碰着的每一格调一次；`first` 是这个实体这一刻的第一格（原件的 `isSlownessHandled`）。飞着的玩家不调，和现在一样。

`crates/sim/src/entity_inside.rs` 放 trait、表和给玩家、生物的实现。

### D3 和现在不一样的地方（照原件改）

- 碰着几格树叶就按几格各放一次沙沙声；原来只放一次。
- 生物也沙沙响，摔得太高也按 20 格的一半受一次伤；原来只减速。蝙蝠不受影响。
- 摔进树叶受伤时带原版摔伤的声音（`causeFallDamage` 自己放的）。

### D4 出生点

`spawn.rs` 去掉"树叶算不算"的参数和落脚处的树叶检查，都看实体碰撞箱（原版 `getCollisionShape`）。装着模组时世界出生点也跟着看不见树叶，和原件的 Mixin 一致。

## Risks

- 热路径：没有模组时少一次扫描；装着时和现在一样只在附近有这种方块时才查。
