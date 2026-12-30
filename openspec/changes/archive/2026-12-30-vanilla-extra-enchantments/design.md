# 设计

## Context

引擎已经有：物品组件的补丁（`Stack::comps`，随存档和物品同步）；`commands/loot/ench.rs` 照 26.3 读附魔的定义、挑附魔；`enchant` 命令；配置阶段同步数据驱动注册表的框架（对话框在用，`server/src/sync/dialog.rs`）。缺的是：原版的附魔算不算登记、客户端手里没有注册表、提示框不写、没有附魔书。

## Goals / Non-Goals

**Goals:** 一份服务端和客户端共用的附魔表，后面的变更（效果、附魔台、铁砧、光效）都从它取，不各读各的。

**Non-Goals:** 这次只读效果的 json、不解释；热路径不变，不测性能。

## Decisions

### D1 开关

模组接口加 `Registrar::vanilla_enchantments()`，记在 `Hooks` 的扩展里。`Loot` 建的时候看它，`registered` 改成"不是官方 jar 的，或者开着"。只管"登没登记"：战利品表里写了原版附魔的，没装模组时照旧掷得出来（和现在一样）。

不做成"模组自己带一份 json"：那是原版资源，不能进仓库。

### D2 共用的表 `sim::enchantment`

`Enchantments`：排好的一列（`Holder` 的编号就是下标，附魔台的提示要用）加标签。每一条是解析好的说明、最高等级、花费、权重、铁砧花费、能附的物品、互斥、格子，效果留着 json。由 `Commands` 在读完数据包时建一次，放在 `Arc` 里；客户端照收到的自己建一份。

`commands/loot/ench.rs` 里的 `Enchantment` 挪过来，战利品、命令、以后的附魔台用同一个解析函数和同一个 `select`（`EnchantmentHelper.selectEnchantment`）。

次序：原版是注册表的编号，数据包载入时按 `Identifier.compareTo` 登记（`ResourceManagerRegistryLoadTask.load` 里 `sorted(Entry.comparingByKey())`）：先比路径，再比命名空间，所以 `a:zap` 排在 `minecraft:sharpness` 后面。这里同样排；`enchant_randomly` 没写 `options` 时从全部里抽，也照这个次序。

### D3 同步

照对话框：配置阶段放进注册表 `minecraft:enchantment`（`SYNCHRONIZED_REGISTRIES` 里已经有它的位置）。原版发的是 `Enchantment.DIRECT_CODEC` 编出来的 NBT；这边内容对框架不透明，发 json 的字节，标签随注册表走。能附的物品、互斥已经展开成 id 再发，客户端不用查物品标签。

重新读数据包以后标签可能变了（原版发 `ClientboundUpdateTagsPacket`）：每个玩家记着给过的那一份，`Arc` 换了才比内容，内容变了才发 `ClientboundEnchantments`（整个换掉）。单人（服务端自己一条线程）走同一条路。

什么时候读：照原版，附魔属于 `RegistryDataLoader.WORLD_REGISTRIES`，只在打开世界时读，`reload` 不换（规划会话按「一切以原版为准」定的）。标签是另一回事：`reload` 重读，`HolderSet.Named` 重绑到新的成员，没有了的标签还留着原来的成员。所以 `Loot` 留的是打开世界时各个文件的内容（`Definitions`），每次重读照新的标签重新解析，解析不了的用上一次的；打开世界时就读不出来的，重读也不冒出来。对话框、伤害种类在原版里同样不重读，引擎现在会重读；那两样由规划会话另排修复，这里不动。

各端手里有什么、怎么查、失败怎样：

| 端 | 有什么 | 检查 | 失败 |
|---|---|---|---|
| 服务端 | 数据包、jar 的 json | 读包时解析 | 写警告，当作没有 |
| 客户端 | 服务端发的字节 | 解析同一个函数；单条长度由包的编解码限制，全部附魔的最高等级加起来最多 32768（原版没有上限，防坏的服务器把创造模式搜索页撑爆） | 这一条跳过，写日志；超过上限的，从那一条起不要 |

### D4 提示框

`sim::enchantment::tooltip` 给出附魔的几行，写在 `sim::components::tooltip` 的 lore 前面（26.3 `ItemStack.addDetailsToTooltip`：`STORED_ENCHANTMENTS`、`ENCHANTMENTS`、`DYED_COLOR`、`LORE`）。名字照 `Enchantment.getFullname`：说明自己写了颜色的照自己的（`mergeStyles` 只补没写的）。不在 `tooltip_order` 里的，原版按哈希表的次序，这边按 id 排：有意的偏差，原版那个次序本来就不固定。

名字拼成 `Text`（`Enchantments::full_name`），提示框和 `enchant` 的反馈用同一个：等级接在说明里面，所以跟着说明最外面的样式，说明里一段一段自己的颜色不动。提示框一行里只有整行的斜体画得出来，粗体、下划线、随机字不画：画提示框的地方本来就不认。

名字的颜色走 `components::rarity`（`ItemStack.getRarity`）：提示框、快捷栏上方的名字、命令反馈里的 `[物品]` 都用它。

### D5 附魔书

`vanilla_extra` 注册物品。创造模式页里放的是物品编号，附魔书和工程师蓝图一样在客户端展开成几本：材料页每种一本最高级、搜索页每级一本，次序照 D2。没有注册表时一本都不摆。

### D6 对照

`loot_rolls.tsv` 是从原版 26.3 导出的，里面已经有带附魔的表；先查哪些行有附魔，不够的用 `tools/` 里现成的导出脚本补。读 jar 的测试只读原版 jar，找不到就失败，CI 上由脚本下载；另外用手写的小数据包各写一份。

照着写的源文件：`world/item/enchantment/{Enchantment,EnchantmentHelper,ItemEnchantments}.java`、`world/item/ItemStack.java`（`addDetailsToTooltip`）、`world/item/CreativeModeTabs.java`（`generateEnchantmentBookTypes*`）、`server/commands/EnchantCommand.java`、`world/level/storage/loot/functions/{EnchantRandomly,EnchantWithLevels,SetEnchantments}Function.java`。

## Risks / Trade-offs

- [两端的附魔表不一样时，提示框会少写] → 客户端只用服务端给的，不混用自己的 jar。
- [别的线也在改 `vanilla_extra/src/lib.rs`] → 只加一行登记，附魔的代码放自己的文件。
