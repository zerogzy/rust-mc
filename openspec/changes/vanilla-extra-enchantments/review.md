# 审查记录：vanilla-extra-enchantments

## 源码对照（任务 1.5、2.4，只读子代理）

对照的是 design.md 列的源文件。一样的：编解码的必填项和范围、花费公式、`select` 的抽法和次数、互斥两边都看、`enchant_randomly` 的次序、附魔书和普通物品各写哪个组件、等级上限、`enchant` 对几个目标的处理、`tooltip_order`、创造模式页的本数和次序。

| 不一样的 | 处理 |
|---|---|
| 附了魔的物品名字没有高一档的颜色 | 改了，连快捷栏上方的名字和命令反馈一起 |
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
