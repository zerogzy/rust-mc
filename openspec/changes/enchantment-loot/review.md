# 审查记录

## 场景对照

| 需求 | 场景 | 测试 |
|---|---|---|
| 附了魔的工具挖方块 | 精准采集 | `enchantment_loot_jar::精准采集` |
| 附了魔的工具挖方块 | 时运挖矿 | `enchantment_loot_jar::时运挖矿` |
| 附了魔的工具挖方块 | 时运挖红石和作物 | `enchantment_loot_jar::时运挖红石和作物` |
| 附了魔的工具挖方块 | 时运挖树叶和沙砾 | `enchantment_loot_jar::时运挖树叶和沙砾` |
| 附了魔的工具挖方块 | 精准采集和时运都有 | `enchantment_loot_jar::精准采集和时运都有` |
| 附了魔的工具挖方块 | 工具不对 | `enchantment_loot_jar::工具不对` |
| 附了魔的工具挖方块 | 没有附魔的不变 | `rules::plain_drops_stay_the_same` |
| 精准采集的别的作用 | 挖冰 | `enchantment_loot_jar::挖冰` |
| 精准采集的别的作用 | 联机时挖冰 | `client` 的 `scenario_block_prediction::联机时挖冰` |
| 精准采集的别的作用 | 挖一窝龟蛋 | `enchantment_loot_jar::挖一窝龟蛋` |
| 精准采集的别的作用 | 带着蜜蜂搬走 | `enchantment_loot_jar::带着蜜蜂搬走` |
| 抢夺 | 多掉东西 | `enchantment_loot_jar::多掉东西` |
| 抢夺 | 稀有掉落 | `enchantment_loot_jar::稀有掉落` |
| 抢夺 | 身上的装备 | `enchantment_loot_jar::身上的装备` |
| 抢夺 | 换成别的再打死 | `enchantment_loot_jar::换成别的再打死` |
| 抢夺 | 不是谁打死的 | `enchantment_loot_jar::不是谁打死的` |
| 火焰附加烤熟掉落 | 一下打死 | `enchantment_loot_jar::一下打死` |
| 火焰附加烤熟掉落 | 拿着剑射死 | `enchantment_loot_jar::拿着剑射死` |
| 生物生成时带附魔的装备 | 难度最高时 | `enchantment_spawn_jar::难度最高时` |
| 生物生成时带附魔的装备 | 难度低时 | `enchantment_spawn_jar::难度低时` |
| 生物生成时带附魔的装备 | 打死了掉下来 | `enchantment_spawn_jar::打死了掉下来` |
| 生物生成时带附魔的装备 | 数据包改了提供器 | `enchantment_spawn_jar::数据包改了提供器` |
| 生物生成时带附魔的装备 | 没有打开原版附魔 | `enchantment_spawn_jar::没有打开原版附魔` |
| 生物生成时带附魔的装备 | 和原版一样的挑法 | `enchantment_spawn_jar::和原版一样的挑法` |
| 函数和数值 | 双层台阶掉两个 | `scenario_mod_loot::double_slab_drops_two` |
| 函数和数值 | 均匀分布的数量 | `scenario_mod_loot::uniform_count` |
| 函数和数值 | 加数量再封顶 | `scenario_mod_loot::add_count_then_limit` |
| 函数和数值 | 三层的先后 | `scenario_mod_loot::entry_then_pool_then_table` |
| 函数和数值 | 烧过的 | `scenario_mod_loot::furnace_smelt_cooks_the_stack` |
| 函数和数值 | 没有附魔的加成 | `scenario_mod_loot::enchanted_bonus_is_level_zero` |
| 函数和数值 | 三种时运的算法 | `scenario_mod_loot::fortune_formulas` |
| 函数和数值 | 抢夺的加成和上限 | `scenario_mod_loot::looting_bonus_and_limit` |
| 条件 | 组合条件 | `scenario_mod_loot::combined_conditions` |
| 条件 | 爆炸里存活 | `scenario_mod_loot::survives_explosion_by_radius`、`scenario_mod_loot::decaying_explosion_drops_fewer_than_destroyed` |
| 条件 | 爆炸衰减 | `scenario_mod_loot::explosion_decay_by_radius` |
| 条件 | TNT 不衰减 | `scenario_mod_loot::tnt_does_not_decay` |
| 条件 | 不支持的函数 | `scenario_mod_loot::unsupported_function_drops_nothing` |
| 条件 | 要精准采集的模组方块 | `scenario_mod_loot::silk_touch_only` |
| 条件 | 按等级的概率 | `scenario_mod_loot::table_bonus_by_level` |

## 和 26.3 源码对照（任务 5.1）

只读子代理对照 `207662ced`，12 条不一样。下面「改了」的都带场景测试（`enchantment_loot_jar`），随后一次推到 CI 验。

| # | 不一样的地方 | 处理 |
|---|---|---|
| 1 | 精准采集挖一窝龟蛋只有最后一个掉 | 改了；创造模式也照原版整窝没 |
| 2 | 扔的伤害药水毒死的，火焰附加也烤熟 | 改了；`/damage` 的那种记进 `debt.md` |
| 3 | 拆了蜂巢紧接着在原处放一个，里面的蜜蜂丢了 | 改了：拆的当刻放出来 |
| 4 | 冻结着搬蜂巢再存盘，蜜蜂多一份或者少一份 | 改了：冻结的刻也对账；抢夺看的装备也跟着更新 |
| 5 | 破坏方块事件把蜂巢换掉时，物品里和世界里各有一份蜜蜂 | 改了：两条路用同一个 `empty_hive`（没有单独的测试） |
| 6 | 炸死的没有凶手 | 以前就有，记进 `debt.md` |
| 7 | 生物打死生物时，它手里的抢夺、火焰附加不算 | 改了 |
| 8 | `equipment_drops` 的「挨打的」那一半，26.3 看的其实是打死它的那个 | 改了，照搬 |
| 9 | 命令给的蜂巢里三只以上的蜜蜂丢了 | 改了 |
| 10 | 255 级抢夺打牛最多掉 64 个 | 改了，分成几叠 |
| 11 | 条件看 `this`、`attacker` 手里的附魔总不成立 | 改了（没有单独的测试） |
| 12 | 数据包改了 `#smelts_loot`，jar 的表不认 | 改了 |

另外顺手改了村民变僵尸时多掷一次「捡不捡东西」（26.3 变过来的不掷）。

## 统一审查（任务 5.4）

### 第 1 轮

两个只读子代理（功能、稳定性能）看从 main 分出来以后的全部改动。

| # | 来源 | 意见 | 处理 |
|---|---|---|---|
| 1 | 功能 | 本文件的场景对照表不是 UTF-8 | 采纳，重新写了 |
| 2 | 功能，可不改 | 附了魔的蜂巢，提示框里几只蜜蜂写在附魔下面；26.3 在上面 | 采纳，加了测试 |
| 3 | 功能，可不改 | 放下物品时照 `block_state` 还原对所有方块都算，规格、设计没写 | 采纳，写进 design.md D6；行为和 26.3 `BlockItem.updateBlockStateFromTag` 一样 |
| 4 | 功能，可不改 | 「读不到官方 jar」没有测试 | 采纳，加了测试 |
| 5 | 功能，可不改 | `loot.rs` 少一个空格 | 采纳 |
| 6 | 功能，以前就有 | 下界挖冰也留下水 | 不在这个变更改，记进 `debt.md` |
| 7 | 稳定 | 物品里的蜜蜂血量写 `1e300`，放下再存盘，存档读不回来 | 采纳，读的时候夹在 0～10 |
| 8 | 稳定 | 蜂巢里超过三只的，存盘再读只剩三只 | 采纳，读多少是多少 |
| 9 | 稳定 | 数据包的提供器写 `0..2147483647`，生成生物时崩 | 采纳，读的时候就拒绝 |
| 10 | 稳定 | 放下蜂巢、没等到下一刻就存盘退出，蜜蜂丢了 | 采纳，存盘前先对账 |
| 11 | 稳定，可不改 | `ticks_in_hive` 太大时每刻加一会溢出 | 采纳，和 7 一起改 |
| 12 | 稳定，可不改 | 生物打生物每下都复制一份 `Mob` | 不采纳：只有生物互相打时才有，一次一份，不在每刻都走的路上 |
| 13 | 稳定，可不改 | `lend_hives` 每刻多扫一遍记着的蜂巢 | 不采纳：`tick_hives` 本来就每刻扫一遍，多的这一遍只比距离；加索引不值得 |

### 第 2 轮

同样两个子代理，看第 1 轮的修改。第 1 轮采纳的都改对了，不采纳的理由都站得住，没有削弱测试。

| # | 来源 | 意见 | 处理 |
|---|---|---|---|
| 1 | 功能、稳定 | `ticks_in_hive` 正好是 int 上限时，过一刻还是溢出 | 采纳，每刻加一到上限停住，加单元测试 |

### 第 3 轮

稳定性能的子代理看第 2 轮的那一处修改，没有必须改的；功能的子代理第 2 轮时已经看过同一处修改，没有别的意见。

| # | 来源 | 意见 | 处理 |
|---|---|---|---|
| 1 | 稳定，可不改 | 手改存档把刻数写成 4294967295，加一会溢出 | 不采纳：只有手改存档才有，游戏自己写不出来 |

审查通过。

### 审查通过之后的修改

端到端截图（任务 5.3）看出联机时用精准采集挖冰会闪一下水，改了 `0de3f0420`（客户端预测不放水）。只读子代理看了这一处的功能和稳定性能：26.3 的客户端确实不放这格水，单人和服务端的路径不受影响，服务端的水在每种次序下都到得了挖的人那里，新测试去掉修改会失败。没有必须改的。

| # | 来源 | 意见 | 处理 |
|---|---|---|---|
| 1 | 可不改 | 新测试只用了木棍，没测精准采集 | 不采纳：改完以后客户端这一步不看工具，服务端的那一半由 `enchantment_loot_jar::挖冰` 测；截图里再看一遍 |
