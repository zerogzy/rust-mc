# 自查：carryon-logic

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| carryon / Carry On 在模组列表里 | 列表里有、不放 jar 也能启动 | `client` `scenario_carryon` |
| carryon / 不装时没有搬运 | 不装时右键照常 | 同上 `without_carryon_sneak_click_does_not_lift` |
| carryon / 搬起和放下 | 搬箱子、放置被取消 | 同上 `moves_chest_with_contents`、`cancelled_place_keeps_chest_in_hand` |
| | 搬蜂箱 | `client` `scenario_carryon_hit` `hive_keeps_its_bees`；`sim` `relocate` 的单元测试 |
| carryon / 搬着东西时的限制 | 搬着时不能打 | `client` `scenario_carryon_config` `hit_while_carrying_hurts_sheep` 的对照、`interact` 单元测试 |
| | 死了放在旁边 | `client` `scenario_carryon_hit` `drops_chest_nearby_on_death` |
| carryon / 搬着的东西存进存档 | 搬着箱子存档再读 | `client` `save` `carried_things_keep_their_data` |
| interaction-events、mod-events | 搬起、搬着时右键，别的模组收不到 | `client` `scenario_interaction_events`、`scenario_mod_events` |

## 看过的

- 引擎里原来看 `inv.carry` 的地方逐个对过：挖打、丢东西、换手、换快捷栏、收枪、捡东西进主手格、背包自动换工具、轻松建造的点击，都改看 `inv.hands`，没有漏的。
- `crates` 里除了测试不再认得搬运：`haul.rs`、`LegacyCarry*` 命令、存档里的 `carry` 都删了。
- 不存档的附件一开始标了"死后保留"，NeoForge 不允许这样登记，启动就失败；改成死后重来，速度修饰符重生后本来也没有。

## 变异检查

挑的是规格核心要求的三处，每处一次只改坏一处：

- 对着方块搬起以后不取消那一下右键：`carry_on_lift_before_use_on`、`use_on_not_fired_when_carry_on_lifts` 失败（别的模组又收到了一次）。
- 搬着东西时照样能打：`hit_while_carrying_hurts_sheep`、`interact` 的 `carry_on` 失败。
- 放回箱子、蜂箱时不带里面的数据：`moves_chest_with_contents`、`hive_keeps_its_bees`、`interact` 的 `carry_on` 失败。

## 视图

调试客户端在平地上跑 `interaction-play:carry`：0 处出错，箱子搬走、放下，里面的圆石和铁剑都在；`carry:block` 手里捧着箱子。
