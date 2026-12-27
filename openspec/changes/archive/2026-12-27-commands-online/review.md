# 自查

照 `docs/冲刺.md`「续期」的放宽，没派审查子代理。场景测试由子代理照规格写，它没看过实现的思路，写的时候对着原版源码核。

## 场景对照

| 规格场景 | 测试 |
|---|---|
| 按名字找别人、按远近选、按每人自己的样子选 | `game` `commands_online` 的同名测试 |
| 没有人在场 | `server` `dedicated_world::没有人在场时选不到人` |
| 给每个人东西、只改别人的、经验、私聊 | `game` `commands_online` 的同名测试 |
| 每人对自己做、反馈给谁、替别人私聊 | `game` `commands_online` 的同名测试 |
| 离开再进来 | `game` `commands_online::离开再进来` |
| 存盘 | `server` `dedicated_world::标签配方进度存盘`（含没有 `commands` 项的旧存档） |
| compute：写进存储、算不出来 | `sim` `commands_data::compute_source_writes_int_and_float`、`compute_source_falls_back_to_zero` |
| compute：没加载的位置 | `game` `commands_online::没加载的位置` |
| kick：要看位置的条件 | `server` `commands_admin::kick_by_distance` |

## 写测试时查出来的，已改

- 分数的名字写 `*` 时，`tellraw`、`title` 里指收的那个人（`TellRawCommand`、`TitleCommand` 的 `withEntityOverride`），原来当成了普通名字。改了 `component::resolve_for`，测试 `星号是收的人自己`。
- `sendSystemMessage`、`sendChatMessage` 在执行者是玩家时直接发给执行者（`CommandSourceStack` 454～474 行），原来和规格都写成了发给发命令的人。规格、设计、实现一起改，加了场景「替别人私聊」。`fetchprofile` 的报错是 `sendFailure`，仍然给发命令的人。

## 自查查出来的，已改

- 对别人做的命令记下的触发事件会算到发命令的人头上：`Ctx::on_settled` 换之前、换回去之前各结算一次。没有单独的测试。

## 没测到的

- 玩家多出来的 NBT 不会漏给用了同一个编号的人：命令写不进玩家的 NBT，测不到；它和标签走同一处（`Commands::part`、`meet`）。

## 变异检查

1 处：`Commands::part` 离开时标签只抄不拿走。`离开再进来` 失败（用了同一个编号的新人有了前一个人的标签），已还原。
