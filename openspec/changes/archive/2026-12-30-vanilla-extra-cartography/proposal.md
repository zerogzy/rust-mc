# 制图台的界面、锁住的地图、对着方块的合成菜单

## 为什么

用户 2026-12-30 定：村庄的全部功能都做，制图台的界面和探险地图归这条线。制图台的方块已经在（`vanilla-extra-workstations`），右键没有界面；地图也没有"锁住"。

制图台、织布机、砂轮是同一种菜单：原料放在菜单自己的格子里，出一个结果，拿走时用掉原料，关上时还给玩家。引擎里这种菜单只能对着生物开（`EntityMenu`），对着方块的只能显示方块实体的格子。

## 改什么

- 模组接口：菜单能对着一格方块打开，原料格、结果格、按钮、多发的数据和对着生物的菜单一样。织布机（旗帜那条线）、砂轮（附魔那条线）用同一个。
- 地图能锁住：锁住的不再画；存档、网络包带上。
- `vanilla_extra` 的制图台：放大（纸）、锁住（玻璃板）、复制（空地图），界面照 26.3 `CartographyTableScreen`。

## 不做

- 探险地图（各种结构地图的物品、标记、`exploration_map`）：下一个变更 `vanilla-extra-maps`。这里只留好"不能放大的地图"这个判断。
- 织布机、砂轮的界面：各自那条线。
- 统计 `interact_with_cartography_table`：引擎没有统计。

## 影响

- 规格：新建 `vanilla-extra-cartography`；改 `mod-menus`（加需求）、`map-sync`（加需求）、`vanilla-extra-workstations`（制图台从"没有界面的"里去掉；酿造台、织布机、砂轮那几条线也改这一条，谁后合谁照 main 的来改）。
- 代码：`crates/sim`（`map.rs`、菜单规则）、`crates/game`（菜单）、`crates/server`（存档、地图的包）、`crates/client`、`crates/modapi`、`mods/vanilla_extra`。
- 旧存档照样能开，里面的地图都算没锁。
