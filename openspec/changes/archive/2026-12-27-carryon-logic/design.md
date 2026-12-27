# 设计

## D1 上下文看得见生物

`Sources.mobs: Option<&Mobs>`。`Ctx::entities(&Aabb)` 照 `Level.getEntities`，`Ctx::entity(id)` 按编号。右键方块、右键实体、玩家每刻三处触发时给（`Level::fire_near`），别处没有就是空的。

`Ctx::save_block_entity(pos)` 照 `BlockEntity.saveWithId`：一份能带走的拷贝。蜂巢里的蜜蜂记在 `Mobs::hives`，拷贝时放进 `BlockEntity::hive`（平时是 None）。

## D2 拿走、摆回

`Cmd::RemoveBlock`、`Cmd::SetBlockEntity` 已有。补上动物认的那两种方块：拿走蜂箱、喂食器时把 `Mobs` 里的记录一起拿掉（不惹蜜蜂），摆回时放回去。`Edits` 手里没有 `Mobs`，照生物命令的做法进 `mob_cmds`（`Cmd::Homes`），下一次生物更新之前做。

## D3 放一块，分成败

`Cmd::PlaceBlock { pos, state, entity, hit, sneaking, then, or_else }`，玩家命令，照 `InventoryAdd` 的 `or_else`。放之前发放置事件（NeoForge `EntityPlaceEvent`），取消了走 `or_else`。放在哪、什么状态由模组用 `Ctx::placement` 先算好。

## D4 快照能存档

`MobSnap` 和新的 `BlockSnapshot { state, entity }`（照 NeoForge `BlockSnapshot`）能序列化。sim 不知道存档怎么写，照 `set_stack_codec` 由客户端装上换法。读档时附件里的附件要按总线认，换法拿启动时那份总线。

## D5 手被占着

`Registrar::hands_busy(fn(&Attachments) -> Hands)`，`Hands { busy, no_attack }`。原模组靠十来个 mixin 拦快捷栏、丢弃、换手、开背包；这里只开一个口子，引擎原来看 `inv.carry` 的地方改看 `inv.hands`。`inv.hands` 每刻、每次执行完命令时重算，不存档。没有 NeoForge 的对应，写在代码注释里。

## D6 模组这一侧

- 附件 `carryon:carry`（存档）：`None`、方块快照、生物快照。`carryon:state`（不存）：按键按着没有、要不要放下、现在减了多少速。
- 按键：每刻末尾看一眼，变了发 `carryon:carry_key`。解绑时看潜行。
- 右键：`UseItemOn`、`EntityInteract` 用 `Prio::First`。搬着时一律取消；没搬着、能搬起来才取消。对着空气、展示框这些搬着时引擎因为"手被占着"什么都不做。
- 每刻：死了或者要放下就 `place_carried`；速度变了才发修饰符。
- 摞动物：把快照的 `on`（原版的坐骑关系）设成最上面那只，`AddMob`。

## 不做

- 配置里引擎原来就没有效果的项照旧没有效果（清单在 mod-config-commands D5）。
