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
