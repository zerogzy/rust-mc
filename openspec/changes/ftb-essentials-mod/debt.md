# 没做的和已知的差别

## 没注册的指令

单人用不上、或者引擎还没有对应的系统，装上模组以后也没有，报 `command.unknown.command`：

- 要第二个玩家的：`tpa`、`tpahere`、`tpaccept`、`tpdeny`、`mute`、`unmute`、`invsee`、`near`、`kickme`、`tp_offline`、`teleport_last`、`listhomes <player>`。联机能进第二个人以后再补。
- 要玩家显示名的：`nickname`、`nicknamefor`、`recording`、`streaming`。
- 要维度的：`tpx`。要统计的：`leaderboard`。
- `open smithing`：引擎没有不靠方块的锻造台菜单。

## 和 jar 的差别

- 配置用 jar 的默认值写在代码里，不读 `ftbessentials.snbt`（整合包里改过的数值不生效）。
- 列表里的名字点不了，也没有悬停说明：聊天栏没有点击和悬停事件。
- 一行里不同颜色的几段，只显示这一行自己的颜色：聊天栏一行一种颜色。
- `/rtp` 找地面时只有地形，不知道会不会长树、有没有建筑，也不看世界边界（引擎还没有世界边界，`commands-world` 做）。
- 物品栏满时，套件多出来的掉在脚下，隔 10 刻才能捡，谁都能捡；jar 是马上能捡、只有本人能捡。创造模式放不下的部分直接没了。
- jar 里关掉 `/god` 会让创造模式的玩家也能受伤；引擎的创造模式自带无敌，不会。
- `/jump` 会清掉玩家原来的速度。

## 别处

- `openspec/specs/vanilla-terrain/spec.md` 提到 `/spawn` 去世界出生点：装上模组以后照旧成立，那份规格没改。
- 命令补全和 `/help` 里，和原版重名的模组指令两条都列；引擎现有的模组没有重名的。
- `client` 的 `commands::Reply::Builtin` 已经用不到，好几份测试还在匹配它，没删。
