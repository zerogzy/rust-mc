# 原版的别的结构，第一批

## Why

装了 `vanilla_extra` 的世界现在只有村庄。探险地图指的结构、海里和沙滩上的沉船和宝藏都还没有，用户要的是装上就是完整的原版。

找结构也贵：`/locate` 和探险地图每看一个候选区块就拼一整座结构，什么都找不到时 5、10、20 圈要 1.0、3.3、12.1 秒（`docs/待办.md` 第二十九节）。启用的结构集越多越慢，得和这一批一起改。

## What Changes

- 找结构只算起点的位置和群系，不拼片；找到的和原来一样。
- 引擎支持原版写死在代码里的两种结构：沉船（`minecraft:shipwreck`）、埋藏的宝藏（`minecraft:buried_treasure`）。别的写死的结构以后照同样的办法加。
- `vanilla_extra` 启用五个官方结构集：`abandoned_camp`、`ancient_cities`、`shipwrecks`、`buried_treasures` 和已有的 `villages`。
- `vanilla_extra` 登记远古城市要的四种方块：`soul_fire`、`soul_lantern`、`polished_basalt`、`magma_block`。灵魂沙、灵魂土上点火出灵魂火。

不在这一批里：

- 试炼密室和古迹废墟：它们要饰纹陶罐、可疑的沙砾和刷子，和考古一起做，排在下一批；先启用的话，去过的地方以后补不上这些方块。
- 废弃矿井、要塞、海底废墟、海底神殿、林地府邸、沙漠和丛林神殿、沼泽小屋、雪屋、废弃传送门：各自是写死的代码，排在后面的变更。
- 监守者、幽匿尖啸体叫出监守者、坐垫实体、岩浆块上的气泡柱：记进 `debt.md`。

## Capabilities

### New Capabilities

- `vanilla-coded-structures`：引擎里写死在代码里的结构（沉船、埋藏的宝藏）怎么算起点、怎么放；找结构不拼片。
- `vanilla-extra-structures`：`vanilla_extra` 启用哪些结构集，远古城市用的四种方块。

### Modified Capabilities

- `vanilla-extra-villages`：「装上就有村庄」核对启用的全部五个结构集，五个集同时启用时仍按种子 12345 核对村庄起点、各片、方块和容器种子。

- `vanilla-structures`：「读数据包和模组 jar 里的结构」里，沉船和埋藏的宝藏也有起点了，别的非拼图式结构仍然没有。

## Impact

- `crates/structure`：结构的种类、写死的片、只查起点的入口。
- `crates/levelgen`：把地物模板的写方块、按邻居更新的一段开放出来给沉船用。
- `crates/world`：`vanilla/structures.rs`（找结构、放片）、`vanilla/decor.rs`（宝藏在装饰时放）。
- `crates/sim`：灵魂火（玩家受的伤、点火点出哪一种）、岩浆块烫脚。
- `mods/vanilla_extra`：四种方块、启用的结构集。
- 去过的区块不补新结构。深暗之域按现行规则重算装饰，已有世界里玩家没改过的地方也会长出幽匿，保存的玩家修改优先。不改协议编码、不改存档格式。
