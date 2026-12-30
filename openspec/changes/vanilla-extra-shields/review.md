# 审查记录

## 第 1 组：物品冷却

场景测试由子代理照规格写（没看实现），另补了两个：联机的人、睡着和死了的人。

源码对照（只读子代理，对的是 `87cf82572`）：

| 意见 | 处理 |
| --- | --- |
| 必须改：自己在客户端走路的人走的是 `remote_tick`，冷却不走，专用服务器上永远不完 | 采纳。挪到 `Game::body_tick` 开头，每个玩家每刻一次；加「联机的人冷却也会完」 |
| 应该改：睡着时冷却停住 | 采纳，同一处改法；加「睡着和死了冷却照走」 |
| 盖层也画在成就提示、切石机选项、模式切换、配方虚影上，原版这些地方不画 | 不改，记 `debt.md`：耐久条本来就这样，要分开得给 `Gui::item` 的每个调用方分类 |
| 拖着分的那一叠没有盖层 | 不改，记 `debt.md`：那里连耐久条也没有 |
| 单人和房主那边收到的冷却包一直攒着 | 采纳。改成按组记，同一组只留最后一个 |
| 身边没加载好的人冷却不走 | 不改：引擎里没加载好的人整个不走刻，早就这样 |
| `use_cooldown.seconds` 用了以后不开始冷却（紫颂果 20 刻） | 不改，记 `debt.md`：规格只要盾牌这一处 |
| 模组画在格子上的东西在盖层下面 | 不改：手头没有 NeoForge 这段源码可以确认 |

## 第 2 组：盾牌物品和装饰

登记 `minecraft:shield` 以后，官方 jar 里会跟着活过来的地方（在 `loot_table`、`recipe`、`tags`、`advancement`、`villager_trade` 里搜的）：

- 配方 `shield`、`shield_decoration`（后一种写在物品行为里）。
- 标签 `enchantable/durability`：能附耐久、经验修补。
- 战利品表 `chests/trial_chambers/reward_rare`：试炼密室还没有，用不上。
- 村民交易 `armorer/3/emerald_shield`：盔甲匠三级卖盾牌。
- 进度 `story/deflect_arrow`（挡下箭）和配方解锁 `recipes/combat/shield`：挡伤害那一组要触发 `entity_hurt_player` 的 `blocked`。
