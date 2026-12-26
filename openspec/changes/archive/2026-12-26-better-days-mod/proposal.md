# 睡觉改回原版，更好的日子搬成模组

## Why

用户要把不是原版 26.3 的内容和玩法移出底层。睡觉时时间飞快地过、醒来那句 “Tempus fugit!”、白天夜晚各自的快慢，都是模组「更好的日子」（`betterdays`）的，写死在 `crates/game`；原版是躺够 100 刻直接跳到早上。

## What Changes

- 底层睡觉照 26.3 `ServerLevel.tick`：躺着时时间照常走，够 100 刻直接到早上，人醒，正在下雨就重置天气，没有提示。
- 时间的快慢从设置里拿掉，底层固定每刻走 1（面板的倍速照旧）。
- 模组接口加一个登记时间快慢的口子。
- 新模组 `mods/betterdays`：睡觉加速、醒来提示、昼夜快慢搬进去，加进 `modlist::OPTIONAL`，默认不装（用户 2026-12-26 定）；快慢写在它的配置文件里。
- **BREAKING**：选项「白天速度」「夜晚速度」没有了，存过的值不读，改到 `betterdays-common.toml` 里设。

## Capabilities

### New Capabilities

- `time-service`：模组决定时间走多快、睡觉怎么过夜。
- `better-days`：更好的日子的玩法。

### Modified Capabilities

- `game-authority`：「世界时间按刻推进」里睡觉和快慢改成原版的，设置换成模组。

## Impact

`crates/game/src/{state,body,time}.rs`、`crates/client/src/{options,camera}.rs`、`gui/menu/pages.rs`、`crates/sim/src/hooks`、`crates/modapi`、`crates/modlist`。
