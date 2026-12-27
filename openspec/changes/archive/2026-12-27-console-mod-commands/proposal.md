# console-mod-commands：控制台能用模组指令

## 为什么

`demo\联机剩下的.md` 第 29 条。专用服务器的控制台只认原版命令，模组的指令（FTB Essentials、Carry On）只能进游戏里打。模组指令还默认"选到的玩家就是执行者"：联机时 `/heal Bob` 报没有这个玩家。

## 改什么

- 控制台以 4 级执行模组指令，重名时模组的优先，同玩家发的。
- 模组指令的执行者可以没有玩家：只能由玩家做的（`/home`、`/fly`……）报 `permissions.requires.player`，同原版 `getPlayerOrException`；不用玩家的（`/kit list`、`/listwarps`……）照常执行。
- 指令写明"对选到的玩家做"：宿主到在线的人里找，逐个换成他执行。控制台和玩家都能 `heal Bob`、`kit give @a 名字`。

## 不做

- `/enderchest 别人`：要在自己的界面里打开别人的末影箱，现在的界面只认自己的。玩家发的照旧报没有这个玩家，控制台发的说打不开（同原件）。
- 选择器的条件 `[...]` 照旧不支持。

## 影响

- 规格：`mod-commands` 新增两条需求，已有的不动。
- 代码：`sim/src/hooks/command.rs`、`game/src/{mod_host,command}.rs`、`mods/ftbessentials`、`mods/carryon`。协议和存档不变。
