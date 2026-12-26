## Context

照原版 26.3 `Player.giveExperiencePoints`、`giveExperienceLevels`、`getXpNeededForNextLevel`，`ServerPlayer.setExperiencePoints`、`restoreFrom`，`ExperienceCommand`，`ExperienceBar`、`ContextualBar`。

## Goals / Non-Goals

**Goals:** 数值和原版逐位一样；看得见；进度、记分板、NBT 用同一份数。

**Non-Goals:** 经验球；定位栏（`commands-display` 在做，同一个位置）。

## Decisions

### D1 数据

`sim/src/experience.rs`：`Xp { level: i32, progress: f32, total: i32, score: i32 }`，放在 `Player` 上，不放 `Vitals`（死了那一刻还要显示，重生才清）。加点数、加等级照原版一步步写，单精度。上一次升级声的刻数也在里面，不进存档。

`XpSeed` 只给附魔台用，读写 NBT 时固定写 0，不存。

### D2 命令

`set points` 要小于这一级需要的点数，不然报 `commands.experience.set.points.invalid`；`query points` 是进度乘需要的点数去掉小数。只有一个玩家时用 `.single` 的键。

### D3 画面

`hud/experience_bar_background`、`hud/experience_bar_progress` 画在 (宽/2 − 91, 高 − 29)，182×5，进度截到 `(int)(进度 × 183)` 个像素。等级大于 0 时数字居中在高 − 35，四面黑边、颜色 `0x80FF20`。生存模式才画。骑着能跳的坐骑时原版画跳跃条，引擎现在画什么就还画什么。

图层名用已经登记着的 `minecraft:contextual_info_bar`、`minecraft:contextual_info_bar_background`、`minecraft:experience_level`。定位栏合进来以后照 `Hud.nextContextualInfoState` 决定画哪一个。

### D4 奖励、准则

进度的 `experience` 走 `give_points`。准则 `xp` 是总数、`level` 是等级，和别的一样变了才写。

## Risks / Trade-offs

- [联机时服务端要把经验发给客户端] → 协议里已经有 `set_experience`；谁发归联机，记 `debt.md`。
- [和 `commands-display` 改同一处 HUD] → 后合的照 `nextContextualInfoState` 接起来。
