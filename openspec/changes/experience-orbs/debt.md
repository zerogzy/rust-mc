# 没照搬的、留着的

- `/summon experience_orb`、选择器和 `/kill` 选经验球：物件（药水云等）现在都选不到，等命令认得物件时一起。
- 幽匿方块、钓鱼、交易、砂轮、附魔之瓶、末影龙给的经验：引擎还没有这些，或者在别的变更里，到时候调 `Level::award`。
- 兼容桥不转发 `LivingExperienceDropEvent`、`PlayerXpEvent`。
- 每个球用世界的随机源，原版每个实体一个：落点的分布一样，逐个对不上。
- 球进传送门：26.3 任何实体都能过门，这里的球碰到传送门什么都不发生。
- 岩浆、火、仙人掌、黏住它的方块只看每刻走完以后的位置；26.3 看一路经过的格子（`Entity.checkInsideBlocks`）。球一刻走不到一格，差的只有擦过方块角的那一下。
- 气泡柱推球：还没有气泡柱。
- NeoForge 的 `XpOrbTargetingEvent`（改球跟着谁）、`IItemStackExtension.getXpRepairRatio`（物品自己定经验能修多少）没做：还没有模组用。
- 坐在模组的船、椅子上捡球时，范围只算玩家自己的碰撞箱，不带上座位的：引擎拿不到模组实体的碰撞箱。
- 点燃的 TNT 是谁点的不存档：点着以后存档再读，炸掉的矿石不给经验、炸死的不算那个玩家的。原版存 `owner`。
- 兼容桥没有接 `getExpDrop`：原 jar 的矿石经桥进来，挖掉不给经验。
- 骑着小僵尸的鸡给 10 点：引擎还没有鸡骑士。
- 玩家死时 `LivingExperienceDrop::attacking_player` 总是 None：没有记玩家最近被哪个玩家打过。
