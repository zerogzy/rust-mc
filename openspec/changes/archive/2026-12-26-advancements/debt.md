# advancements 欠下的事

## 只认写法、不会触发的触发器

引擎没有对应的系统，或者那处代码没有接：

- 没有系统的：`enchanted_item`、`brewed_potion`、`construct_beacon`、`used_ender_eye`、`summoned_entity`、`cured_zombie_villager`、`villager_trade`、`levitation`、`changed_dimension`、`nether_travel`、`used_totem`、`fishing_rod_hooked`、`channeled_lightning`、`shot_crossbow`、`spear_mobs`、`killed_by_arrow`、`hero_of_the_village`、`voluntary_exile`、`target_hit`、`kill_mob_near_sculk_catalyst`、`allay_drop_item_on_block`、`avoid_vibration`、`fall_after_explosion`、`ride_entity_in_lava`、`crafter_recipe_crafted`、`player_sheared_equipment`、`thrown_item_picked_up_by_entity`。
- 引擎有这件事、还没接的：`bee_nest_destroyed`（挖蜂巢）、`slide_down_block`（贴着蜂蜜块滑）、`lightning_strike`、`thrown_item_picked_up_by_player`。

## 没做的

- 进度界面；进度的说明、背景、藏不藏只检查写法。
- 经验奖励（引擎没有经验），`experience` 变更补上。
- 学会配方时的提示（`RecipeToast`）。
- 聊天栏里进度的名字没有颜色（原版 task、goal 绿色，challenge 深紫色），也没有悬停说明：聊天栏的一行只有一种颜色。
- 多个玩家各自的进度：引擎现在只有一个玩家的命令数据。

## 和原版不一样的

- 触发晚到下一刻开头才判断（design D1），所以条件里看到的玩家、方块、实体是那时候的。
- 玩家挨生物打时只记了是哪种生物，算在最近的同种生物头上；条件写 `source_entity` 时，两只同种的挨着站可能认错。
- 耐久、物品栏逐格比：用坏了消失的那一下、同一刻里互换两把工具的磨损不触发或算错。
- 创造模式里方块自己的反应用了手里的东西、东西却没少的，算成 `default_block_use`，原版是 `item_used_on_block`。创造模式拿空桶舀水不触发 `filled_bucket`。
- 展示框、盔甲架这类不在 `Mobs` 里的实体，右键点它们不触发 `player_interacted_with_entity`。
- 切石机等工作台以外的合成不触发 `recipe_crafted`，也不会因此学会配方。工作台的配方靠产物和材料反推，几个配方对得上时取第一个。
- 繁殖不看是不是玩家喂的。
- `effects_changed` 写了 `source` 的不成立：引擎不记效果是谁给的。
- 判断里的随机数用自己的种子，不和原版的序列对。
- 找不到的进度，存档里留着不丢；原版读档时丢掉。
- 模组 jar 里 1.21.1 的旧写法尽力读，读不懂的写警告、跳过。
- 提示按现实时间走，没有接“通知显示时间”的辅助选项。
