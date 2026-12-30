# 审查记录：vanilla-extra-enchantments

## 场景对照

简写：E = `mods/vanilla_extra/tests/scenario/enchantments.rs`，J = 同目录 `enchantments_jar.rs`（读 jar），I = `crates/sim/tests/scenario/commands_items.rs`，N = `crates/client/src/scenario_net_enchantments.rs`，D = `crates/server/tests/scenario/dedicated_server/enchantments.rs`，G = `crates/client/src/gui/screen/scenario_enchantments.rs`。N、G 里 `jar_` 开头的读 jar。

| 场景 | 测试 |
|---|---|
| commands-items：没有这个附魔 | I `enchant_unknown`、`enchant_registered` |
| 语法 | I `enchant_incomplete` |
| 附上原版的附魔 | E `enchant_applies`，J `enchant_applies_official` |
| 附不上 | E `enchant_refuses`，J `enchant_refuses_official` |
| 补全 | E `enchant_suggests_registered_ones` |
| 反馈的颜色 | E `feedback_shows_the_rarity` |
| 登记：装着模组 | J `official_enchantments_registered` |
| 没装模组 | J `without_the_mod_nothing_is_registered` |
| 数据包盖掉 | E `datapack_sharpness_goes_to_seven`，J `datapack_replaces_official_sharpness` |
| 重读数据包不换附魔 | E `reload_leaves_the_definitions` |
| 重读数据包换标签 | E `reload_changes_what_the_tags_say` |
| 别的世界的附魔 | E `other_worlds_do_not_know_it` |
| 没有官方 jar | E `no_jar_registers_nothing` |
| 写了没有的附魔 | J `missing_enchantments_break_what_names_them` |
| 同步：进服务器 | N `registry_is_there_on_join`、`jar_43_enchantments_on_join` |
| 重新读数据包 | D `reload_sends_only_when_changed`，N `reload_reaches_everyone_online`、`reload_in_singleplayer` |
| 坏的一条 | N `bad_entries_are_skipped` |
| 存了再读 | `crates/client/src/scenario_vanilla_commands.rs` `enchanted_sword_survives_reopen` |
| 另一个客户端看得到 | N `others_see_the_enchanted_sword` |
| 提示框：名字的颜色 | G `enchanted_names_go_up_a_rarity` |
| 说明自己写了样式 | G `tooltip_keeps_styles_of_the_description` |
| 先后、颜色、等级 | G `tooltip_order_color_level`、`tooltip_lore_untagged_and_unknown`、`jar_tooltip_order_color_level` |
| 附魔书 | G `tooltip_of_a_book` |
| 藏起来 | G `tooltip_hidden` |
| 附魔书：材料页 | G `ingredients_tab_has_best_books`、`jar_ingredients_tab_has_43_books` |
| 搜索页 | G `search_tab_has_every_level`、`jar_search_tab_has_every_level` |
| 换名字 | G `book_name_is_aqua` |
| 战利品：箱子的表 | J `same_seed_same_enchantments` |
| 书 | E `book_becomes_enchanted_book`，J `official_sharpness_on_a_book` |

## 源码对照（任务 1.5、2.4，只读子代理）

对照的是 design.md 列的源文件。一样的：编解码的必填项和范围、花费公式、`select` 的抽法和次数、互斥两边都看、`enchant_randomly` 的次序、附魔书和普通物品各写哪个组件、等级上限、`enchant` 对几个目标的处理、`tooltip_order`、创造模式页的本数和次序。

| 不一样的 | 处理 |
|---|---|
| 附了魔的物品名字没有变色 | 改了，连快捷栏上方的名字和命令反馈一起 |
| `enchant` 没有补全 | 改了 |
| `enchant` 的反馈里，等级没有跟着说明的样式；说明里的选择器会被解析 | 改了，和提示框用同一个函数 |
| 提示框把说明压成一种颜色 | 改了；粗体等画不出来，见 design.md D4 |
| `options`、`exclusive_set` 里没有的附魔照收 | 改了：有官方 jar 时整个文件读不出来 |
| 附魔的标签缺了必需的条目照收 | 改了：有官方 jar 时整个标签不要 |
| 花费特别大时四舍五入差 1、加法溢出 | 改了 |
| `reload` 会换掉附魔的定义，原版要重开世界 | 改了：规划会话定照原版。定义只在打开世界时读，标签照旧重读，见 design.md D3 |
| 报错里的名字带样式；创造模式搜索；`hide_tooltip`；`include_additional_cost_component`；没登记的附魔名照收；列表里的 `#标签` | 记进 `debt.md` |

## 测试查出来的

- 客户端解析附魔时，`supported_items` 只写一个 id、不写成列表的读不出来。服务端发的一直是列表，玩家碰不到；改成照 `HolderSetCodec` 收下。由 `scenario_net_enchantments::bad_entries_are_skipped` 查出。
- 数据包里的附魔名记在一张全局的表里，别的世界也认得。改成看各个世界自己的 `Loot`，全局的表去掉。由 CI 上 `global_state` 的「会变的全局量都在名单里」查出。

## 端到端（4.1）

CI 编的 release 客户端（`252e4288a`），屏幕外 1280×720，预设「上次」，中文，正午，只装 `vanilla_extra`。原版该显示什么先写在 `demo/enchants-shots/expected.md`，再看图；图和脚本在同一个目录（不进仓库）。没有会动的东西，每个画面一张。

- 单人（服务端自己一条线程）19 张（另有 1 张点错了格子，不算）：`solo-*`、`solo2-*`。
- 专用服务器（只听本机，数据包把锋利的最高等级改成 7）12 张：`net-*`。

| 查的 | 结果 |
|---|---|
| 锋利 5、耐久 3 的铁剑：名字青色，下面灰字「锋利 V」「耐久 III」 | 两边都对 |
| 两种诅咒：红字，不写等级 | 两边都对 |
| 快捷栏上方的名字：附了魔的青色，没附的白色，附魔书青色，起了名的青色斜体 | 对；专用服务器上看了附魔剑、铁剑、附魔书 |
| 命令反馈里的 `[铁剑]` `[附魔书]` 颜色一样 | 两边都对 |
| 材料页 43 本，每种一本最高级，次序照名字 | 两边都对 |
| 点一本拿起来放进快捷栏，附魔还在 | 对（专用服务器上，水下呼吸 III） |
| 客户端用服务端的数据 | 对：锋利的书是 VII，`enchant` 8 级报最高 7 级，7 级附得上 |
| 搜索页每级一本 | 画面上没有打字搜，由 `search_tab_has_every_level` 守着 |
| 附魔的光泽 | 没有，在后面的 `enchantment-glint` 做 |

看图时发现、早就有的两处，不是这次引入的，记进 `debt.md`：剑的提示框没有攻击伤害、攻击速度；开着创造模式物品栏时改成生存，界面不换。

## 统一审查

### 第 1 轮（`5489b2ceb..c8cd43a04`，功能、稳定性能两个只读子代理）

| 意见 | 处理 |
|---|---|
| 必须改：`check_kept` 用 `Identifier::try_parse`，会登记名字；命名空间超过 65535 个字时崩。物品包在查权限之前就读，谁都能让服务器崩，还能一直占内存 | 采纳：只查不登记，长度最多 32767。补丁本身照旧永远不释放，见第 2 轮的范围外 |
| 建议改：`minecraft:enchantable` 不是正数时 `select` 崩 | 采纳：写的时候拒绝，`select` 遇到旧存档里的当没有 |
| 建议改：存档里一条附魔写坏，整个组件没有了，不出声 | 采纳写警告。整个不要是照原版（编解码失败整个不要） |
| 建议改：服务器给客户端的附魔没有上限，几万种会卡死客户端 | 采纳：最多 1024 种，多的写警告 |
| 建议改：标签里一个可有可无的子标签坏了，会连累别处引用的同一个标签；坏过的第二次引用当成好的 | 采纳：每个标签各算各的 |
| 建议改：打开世界时读不出来的附魔，补上标签再 `reload` 会冒出来 | 采纳：记住，不许冒出来 |
| 可不改：重读时一种附魔整个用上一次的，不是一个标签一个标签地换 | 不改，记进 `debt.md` |
| 可不改：命令里物品的 NBT 也留着不认得的附魔 | 不改，`debt.md` 写上 |
| 可不改：没登记的官方附魔，重读以后能不能用要看之前用没用过 | 不改，记进 `debt.md` |
| 可不改：重读以后给每个玩家各编一遍注册表 | 不改：重读很少，对话框也是这样 |
| 可不改：design.md D2 和代码对不上 | 采纳，改文档 |
| `tasks.md` 前三组没打勾 | 采纳 |

范围外：`Identifier::intern` 遇到超长的命名空间会崩，别的拿不限长度的文字去 `try_parse` 的地方也有这个问题。告诉规划会话，不在这里改。

### 第 2 轮（`c8cd43a04..ffd8aa67d`，一个只读子代理，两类都查）

没有必须改的。

| 意见 | 处理 |
|---|---|
| 建议改：1024 种的上限挡不住每种 255 级的，搜索页会有 26 万本书 | 采纳：改成全部等级加起来最多 8192，写进 design.md D3 |
| 建议改：标签绕回自己的引用当成空的，原版当找不到 | 采纳：当找不到；断开过的结果不在别处接着用 |
| 建议改：新的标签测试里 `d`、`e` 去掉修复也会过 | 采纳：各加一个本来会留下的成员 |
| 可不改：重读以后才第一次解析的附魔也会被记成坏的 | 采纳：只在打开世界时记 |
| 可不改：`enchantable=5` 这样不写成对象的也收 | 采纳：照 `Enchantable.CODEC` 拒绝 |
| 可不改：测试开头和 design.md D6 还写着归本机跑 | 采纳；`tasks.md` 1.2 是当时的做法，不改 |
| 可不改：扔掉组件的警告没有测试 | 采纳：加 `dropped_components_are_logged` |

范围外：客户端发来的每一份不同的物品补丁都永远占着内存（`stack.rs` 的 `try_load` → `patch_id`），一份最大 256 KiB，早就这样。告诉规划会话。

### 第 3 轮（`ffd8aa67d..c2af40c88`，一个只读子代理，两类都查）

没有必须改的。

| 意见 | 处理 |
|---|---|
| 建议改：第 2 轮的改法让互相引用的标签每条路都走一遍，12 个互相引用就有上亿次，打开世界卡死 | 采纳：照 `DependencySorter` 重写，会连成环的引用不连，每个标签只算一次；测试加 12 个互相引用的 |
| 建议改：8192 级会挡住把 33 种以上都改成 255 级的正常数据包 | 采纳：改成 32768，原版 43 种全是 255 级也才 10965 |
| 可不改：存下的结果还是和从哪里问起有关 | 上面的重写一起解决，测试加 `w`、`z` |
| 可不改：「只在打开世界时记」没有测试 | 采纳：加 `first_used_while_a_tag_is_broken` |
| 可不改：`load("")` 那一行什么也没查 | 采纳：去掉 |
| 可不改：读不出来的也算一级没有测试 | 不采纳：要三万多条坏的才看得出来，不值得 |

范围外：`world::tag::build`（函数标签用）断开环以后也会记住结果，和名字的先后有关。早就这样，告诉规划会话。

### 第 4 轮（`c2af40c88..59984b67f`，一个只读子代理，两类都查）

没有必须改的，也没有建议改的。两条可不改，都不在这次改实现，记进 `debt.md`：

| 意见 | 处理 |
|---|---|
| 可不改：同一个引用写上万遍时连线很慢 | 只有故意写的数据包会这样；下一个变更改 |
| 可不改：内容不合格的标签文件应该留下空标签 | 早就这样；下一个变更改 |

## 全量测试

`cf6abea78`（合了 main `f1ac8084e`）：CI 52666587272 的 `release`、`test` 都过，6663 条；本机那一半 209 条全过。
本机前一次（`d2b6b149f`）jvmbridge 败了 36 条：worktree 里没有 `run/java-home.txt`，兼容桥编的时候没带 Java 那一半；补上、重编以后全过。
