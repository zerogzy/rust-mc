# 自查

照冲刺的做法由主代理自查，没有另开审查子代理。写测试的子代理提了两处，都采纳：

- `sendToPlayersTrackingEntity(别人)` 的中心会是 (0,0,0)：换人时带上位置，没轮到的人的位置向引擎问。
- 方块回调里读不到玩家位置是原来就有的限制：规格的措辞改准。

自查时补的：两个人开着同一个柜子、换人以后先关的那个收不到 `removed`，引擎的方块实体加了「有人关上、还有别人开着」的回调。

测试（`87dd29f1`）：`scenario_compat_bridge_players` 14 条过；jvmbridge、game、server、client、modload、modtest 整套 0 败；CI 的 test 一半过，release 一半的结果见留言板。

变异检查 1 处：换人时菜单不换（`Menus.turn` 直接返回），14 条里 4 条失败，抓到。

总验收（debug，`87dd29f1`）：`mods`、`lan` 两轮，不对的 0 处。
