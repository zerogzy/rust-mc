## MODIFIED Requirements

### Requirement: 模组和物品注册

模组列表里 SHALL 有 `ls_spooky_foods`，默认不装，版本 `1.0.3`。它 SHALL 注册 14 个物品：`ashen_apple`、`creeper_cake`、`ender_egg`、`fireball_lollipop`、`frozen_rotten_flesh`、`magma_cookie`、`mud_bread`、`phantom_ghast_drink`、`rotten_apple`、`sculk_steak`、`skeleton_bone_broth`、`slimy_honeycomb`、`spider_eye_soup`、`spoiled_chicken_bowl`，名字都带 `ls_spooky_foods:` 前缀。物品的模型、贴图、名字 SHALL 从 `run/mods/` 里这个模组的 jar 读。创造模式物品栏 SHALL 有它的一页，标题翻译键 `item_group.ls_spooky_foods.spooky_foods`，物品顺序照 jar 里 `LsSpookyFoodsModTabs` 的先后。

#### Scenario: 模组列表里有它

- **WHEN** 带 `--mods ls_spooky_foods` 启动
- **THEN** 模组列表里有 id 是 `ls_spooky_foods`、版本是 `1.0.3` 的一项

#### Scenario: 14 个物品都查得到

- **WHEN** 启动完成
- **THEN** 上面 14 个名字（带 `ls_spooky_foods:` 前缀）都查得到物品，`ls_spooky_foods:` 命名空间下一共 14 个物品

#### Scenario: 最多叠多少

- **WHEN** 查 14 个物品最多叠多少
- **THEN** `creeper_cake`、`phantom_ghast_drink`、`skeleton_bone_broth`、`spider_eye_soup`、`spoiled_chicken_bowl` 是 1，`ender_egg` 是 16，其余 8 个是 64

#### Scenario: 创造模式物品页

- **WHEN** 打开创造模式物品栏
- **THEN** 有一页的标题翻译键是 `item_group.ls_spooky_foods.spooky_foods`，里面正好是这 14 个物品，前 7 个依次是 `spider_eye_soup`、`creeper_cake`、`rotten_apple`、`slimy_honeycomb`、`skeleton_bone_broth`、`ashen_apple`、`magma_cookie`

#### Scenario: 模型、贴图和名字从 jar 读

- **WHEN** `run/mods/` 里有 `ls_spooky_foods-1.0.3-neoforge-26.3.jar`，启动完成
- **THEN** 14 个物品各自的物品模型和贴图都读到了（没有一个显示成缺失贴图），`ls_spooky_foods:ashen_apple` 的英文名字和 jar 里 `en_us.json` 的 `item.ls_spooky_foods.ashen_apple` 相同
