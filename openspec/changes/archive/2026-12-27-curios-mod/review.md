# 自查：curios-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| player-extra-slots / 模组能给玩家加格子 | 没有模组登记 | `game` `extra_slots`、`client` `scenario_curios` `nothing_when_not_installed` |
| | 登记重复 | `sim` `hooks::slots` `same_id_twice_fails` |
| player-extra-slots / 别的模组能往格子里加东西 | 加了放得进的东西 | `game` `extra_slots` |
| | 格子没有登记 | `sim` `hooks::slots` `other_mods_add_items` |
| player-extra-slots / 额外格子里的东西跟着玩家走 | 存档往返 | `client` `save` `extra_slots_round_trip`（连格号错位、模组没装） |
| | 死亡掉落、权威不收格子以外的点击 | `game` `extra_slots` |
| curios / 饰品栏是可选的模组 | 默认不装 | `modlist` `mod_loading`、`client` `scenario_curios`、`curio` `slots_and_wings` |
| curios / 饰品栏的格子 | 背上的鞘翅能飞、背着枪 | `client` `curio` `slots_and_wings` |
| | 护符格放不进别的 | `curios` `slots_and_what_fits` |
| curios / 饰品栏的面板 | 打开和关上 | `curios` `g_opens_only_in_world`、`client` `scenario_curios` |
| | 小圆点 | `curios` `dots_toggle_their_slot`、`client` `scenario_curios` `dot_hides_the_back` |
| curios / 护符直接显示在左上角 | 戴着时钟、关掉显示 | `curios` `clock_and_compass_show`、`hidden_charm_not_shown` |

## 看过的

- 引擎里不再有写死的饰品格：格号都从登记的表里来，枪、背包、WarBorn 按格子的 id 找，没有那一格就是没有。
- 客户端点的格号、`UiAct::Hidden` 的编号超出表时权威一侧不理。

## 变异检查

挑的是规格核心要求的三处，每处一次只改坏一处：

- 什么东西都放得进护符格：`slots_and_what_fits`、`tooltip_names_each_kind_once` 失败。
- 死的时候额外格子里的东西不掉：`game` 的 `死亡掉落` 失败。
- 读存档时不看格子的 id、只看第几个：`extra_slots_round_trip` 失败。

## 单项测试查出来的

存档对照测试（`旧存档读进来再存不变`）失败：样本里空着的 `curios`、`hidden` 两项不再写。这是提案里写明的格式变化，规格「存档不变」加了例外，测试先断言样本里这两项全空、再比其余每一项。

## 视图

调试客户端：装上时生存、创造的物品栏旁边有饰品格，背上的步枪、鞘翅画在人身上，左上角有小地图、指南针、时钟；不装时是原版的物品栏，没有饰品按钮。
