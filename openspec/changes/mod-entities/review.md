# 审查记录

冲刺里不派审查子代理（`docs/冲刺.md` 例外 2），这里记准备时的核对、收尾时的场景对照表和自查。

## 1.6 design.md「Context」和合进来以后的代码

对着 `b6a5338`（合了 origin/main 5678848 和 `change/mod-client-ui` c43c0ee）看：

- `kind.rs`：`Kind` 是 `#[repr(u8)]` 枚举 23 项，`SPECS: [Spec; 23]` 按 `as usize` 取，`is_last` 穷举 —— 对得上。
- `mob/mod.rs`：`spawn_egg`（487 行）、`loot_table`（782 行，穷举 `match`）、`group`（1407 行）、`count_alive`（1482 行，`kind::ALL.len()` 和 `as usize`）—— 对得上。
- `brain.rs`：`think` 受惊逃取 `spec.panic.max(1.2)`（108 行）、`mate` 走向配偶 `self.go(.., 1.0, ..)`（391 行）—— 对得上。
- `touch.rs`：`interact` 开头按名字 `strip_suffix("_spawn_egg") == Some(spec.name)` 判断蛋点在同类身上 —— 对得上。
- `client/src/mobs.rs`：`look`（489 行）、`animate`（554 行）两个穷举 `match` —— 对得上。
- 另外找到 design 没列的：`crates/sim/src/hooks/mod.rs` 的 `World::count`（`k as usize`）、`crates/client/src/main.rs` 的坐骑试玩视图（`k as u8`）。都是机械替换，不改要求，第 2 组一起改了。

## 1.7 扩展槽

main 上还没有；`change/mod-client-ui` 分支上有（c43c0ee：`Registrar::ext`、`crates/sim/src/hooks/ext.rs`、`crates/modapi/src/client.rs`）。已经 `git merge change/mod-client-ui`（b6a5338）。所以 14.4 起要等 `mod-client-ui` 合回 main。

## 2.1 要改的地方

- 穷举 `match`：`crates/sim/src/mob/kind.rs` `is_last`（删掉，换成 `ALL[i].index() == i` 的编译期断言）；`crates/sim/src/mob/mod.rs:804` `loot_table`；`crates/client/src/mobs.rs:494` `look`、`:573` `animate`（加通配分支）。
- `as usize` / `as u8`：`crates/sim/src/mob/kind.rs` `spec()`；`crates/sim/src/mob/mod.rs:1486` `count_alive`；`crates/sim/src/hooks/mod.rs:626` `World::count`；`mods/incontrol/src/rules.rs:714`（测试）；`crates/client/src/main.rs:1065`（`k as u8`）。
- `use Kind::*`：`crates/sim/src/mob/kind.rs:34`、`crates/sim/src/food/kc.rs:1235`（换成 `names::*`）。`crates/sim/src/level.rs:94`、`crates/world/src/flora.rs:166` 的 `use Kind::*` 是别的 `Kind`，不动。
- `kind::ALL.len()` 当计数表长度：`crates/sim/src/mob/mod.rs:1484`、`mods/incontrol/src/rules.rs:713`（换成 `Kind::count()`）。
- `kind::ALL` 其余用处（`client/src/main.rs:983`、`:1064`，`client/src/mobs.rs:829` `every_look_exists`，`sim/src/mob/tests.rs:45`、`:166` 的 `% 23`）：含义就是"原有 23 种"，不改。
- 编译输出：改完没有新增 `unreachable pattern`、`unused variable`；新增的只有 `constant in pattern … should have an upper case name`（说明裸名字解析成了常量、不是绑定），在 `kind.rs` 和 `kc.rs::mill_speed` 上 `allow` 掉。

## 11.1 寒冷带的地表

在真实地图上实测（`earth::Earth::cells`，scale 5，以出生点为中心 1024×1024 格、每 64 格取一点，只看柯本 ET/EF 的干地；临时探测程序 `crates/earth/examples/rmc_test_cold_probe.rs`，测完删掉没提交）：

| 地点 | 寒冷带干地点数 | 地表 |
|---|---|---|
| 阿拉斯加北坡（70.2, −150.5） | 235 | 草 231、砾石 3、沙 1 |
| 斯瓦尔巴（78.2, 15.6） | 246 | 草 124、砾石 107、雪块 15 |
| 芬马克（70.0, 25.5） | 2 | 草 2（这一片主要是 Dfc，不在寒冷带） |

取的前 20 点（北坡）：(−480,66,−480)、(−416,66,−480)、(−352,66,−480)、(−288,66,−480)、(96,66,−480)、(160,66,−480)、(224,67,−480)、(288,66,−480)、(352,66,−480)、(416,66,−480)、(480,66,−480)、(−480,66,−416)、(−416,66,−416)、(−352,66,−416)、(−288,66,−416)、(96,67,−416)、(160,67,−416)、(224,67,−416)、(288,67,−416) 是草，(32,66,−480) 是砾石。苔原的覆盖多是湿地 90、苔藓 100、灌木 20，`earth::surface` 都落到草；只有覆盖是冰雪 70 或没数据才铺雪块。世界生成不铺雪层（`terrain_gen.rs` 没有 `snow`），`roof` 下面那一格就是地表方块。

结论：寒冷带有大片草方块，企鹅刷得出来，第 11 组往下做。
