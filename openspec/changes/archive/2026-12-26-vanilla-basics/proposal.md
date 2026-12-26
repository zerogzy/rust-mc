# 提案：vanilla-basics

## Why

用户 2026-12-26 10:40 定：底层里项目自己改过的几处玩法改回原版 26.3 的样子（清单见规划会话的「搬出底层清单」）。这个变更做其中四件小的：鞘翅、创造模式砍树、切模式的按键、合成配方。

## What Changes

- 鞘翅照原版 `LivingEntity.updateFallFlyingMovement`：有空气阻力、按潜行不刹车、几支火箭各推各的而不是一直加、靠近没加载的地方不减速（到了边上照旧停住等）。
- 创造模式挖原木、树叶不掉东西。
- F3 + F4 切模式：按住 F3 按 F4 打开选择界面，再按 F4 选下一个，松开 F3 切过去，要有 `gamemode` 命令的权限。去掉 F4 直接轮换、P 停时间、J 开关自动跳跃这三个快捷键（自动跳跃在设置里照旧能开关）。F3 改成松开时才切帧率显示。
- 去掉原版没有的配方：鞘翅、火药、羊毛拆线；去掉拿紫水晶碎片、火把、线顶替石英、荧石、弓、烈焰棒、末影之眼的配方，游戏里缺原料的 17 条配方因此做不了。烟火之星的大球、闪烁改用原版的火焰弹、荧石粉，补上头颅对应的苦力怕形。铁砧修鞘翅用幻翼膜。

## Capabilities

### New Capabilities

- `elytra-flight`：鞘翅飞行。
- `creative-breaking`：创造模式挖东西不掉落。
- `game-mode-switcher`：F3 + F4 切模式的界面。
- `vanilla-crafting`：合成配方照原版，缺料不顶替。

### Modified Capabilities

无。这几处以前没有写成规格。

## Impact

- `crates/sim`（`player.rs`、`uses.rs`、`rules.rs`、`data/`）、`crates/game`（`menu/recipe.rs`、`body.rs`）、`crates/client`（`options.rs`、`main.rs`、新文件 `gui/modes.rs`、`modeswitch.rs`）、`tools/方块导出/rules.py`。
- 生存里暂时做不出比较器、侦测器、发射器、红石灯、铜灯、末影箱、末地烛、阳光探测器、闪长岩、花岗岩，等原料进了游戏再说；创造模式照拿。
- 旧的设置文件里存过去掉的快捷键时跳过那几项，别的设置不受影响。
- 不做：冒险模式（引擎没有）、F3 的别的组合键、超平坦的层（单独一个变更）。
