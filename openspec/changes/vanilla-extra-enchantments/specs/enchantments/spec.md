## Purpose

附魔有哪些、怎么登记和同步给客户端，附在物品上怎么存、提示框里怎么写，以及附魔书这件物品。数值和次序照原版 26.3 的 jar。

## ADDED Requirements

### Requirement: 登记原版的附魔

官方 jar 里的附魔 SHALL 只在有模组打开时才算登记；`vanilla_extra` SHALL 打开它。登记的内容（说明、最高等级、花费、权重、铁砧花费、能附在什么上、互斥、作用的格子）SHALL 从 jar 的 `data/minecraft/enchantment/` 和标签读，数据包能盖掉。模组 jar 和数据包自己的附魔不受开关影响。

#### Scenario: 装着模组

- **WHEN** 装着 `vanilla_extra`，读官方 26.3 jar
- **THEN** 登记了 43 种；锋利最高 5 级、权重 10、铁砧花费 1；锋利和亡灵杀手互斥，和抢夺不互斥

#### Scenario: 没装模组

- **WHEN** 没有模组打开原版附魔，读同一个 jar
- **THEN** 一种都没登记

#### Scenario: 数据包盖掉

- **WHEN** 装着 `vanilla_extra`，数据包里有 `data/minecraft/enchantment/sharpness.json`，最高等级写 7
- **THEN** `enchant @s sharpness 7` 附得上

#### Scenario: 没有官方 jar

- **WHEN** 装着 `vanilla_extra`，没有给官方 jar
- **THEN** 一种都没登记，不报错、不崩

### Requirement: 同步给客户端

服务端 SHALL 在玩家进来之前把登记了的附魔和 `minecraft:curse`、`minecraft:tooltip_order` 等附魔标签告诉客户端，`reload` 以后内容变了 SHALL 再告诉在线的每个人一次，没变 MUST NOT 发。客户端 SHALL 用服务端给的，MUST NOT 用自己的 jar 代替。读不懂的那一条 SHALL 跳过并写日志，别的照用。

#### Scenario: 进服务器

- **WHEN** 服务端装着 `vanilla_extra`，数据包把锋利的最高等级改成 7，客户端进来
- **THEN** 客户端的注册表里有 43 种，锋利最高 7 级，诅咒是绑定诅咒和消失诅咒

#### Scenario: 重新读数据包

- **WHEN** 玩家在线时数据包加了一种附魔 `t:zap`，服务端执行 `reload`，然后再执行一次
- **THEN** 第一次以后客户端认得 `t:zap`；第二次不发附魔的包

#### Scenario: 坏的一条

- **WHEN** 客户端收到的一条附魔内容不是合法的写法
- **THEN** 这一条没有，其余的都在，连接不断

### Requirement: 存在物品上

附魔 SHALL 存在物品的 `minecraft:enchantments` 组件里，附魔书存在 `minecraft:stored_enchantments` 里，等级 1～255；随存档存取、随物品同步。附魔不同的两叠 MUST NOT 叠在一起。

#### Scenario: 存了再读

- **WHEN** 箱子里放一把锋利 5、耐久 3 的铁剑，世界存盘再读
- **THEN** 铁剑的 `minecraft:enchantments` 是 `{"minecraft:sharpness":5,"minecraft:unbreaking":3}`

#### Scenario: 另一个客户端看得到

- **WHEN** 甲手拿锋利 5 的铁剑，乙连着同一个服务器
- **THEN** 乙的客户端里甲手上那叠铁剑带着锋利 5

### Requirement: 提示框里的附魔

提示框 SHALL 在物品名下面、说明（lore）上面写出附魔，一种一行：先按标签 `minecraft:tooltip_order` 的先后，不在标签里的排在后面；诅咒是红的，别的是灰的；等级是 1 而且最高只有 1 级的不写等级，其余写 `enchantment.level.<等级>`。`minecraft:tooltip_display` 的 `hidden_components` 里写了这个组件的 SHALL 不写。客户端不认得的附魔不写。

#### Scenario: 先后、颜色、等级

- **WHEN** 看一把 `enchantments={mending:1,unbreaking:3,sharpness:5,vanishing_curse:1}` 的铁剑
- **THEN** 名字下面依次是「消失诅咒」（0xFF5555）、「锋利 V」「耐久 III」「经验修补」（都是 0xAAAAAA）

#### Scenario: 附魔书

- **WHEN** 看一本 `stored_enchantments={protection:1}` 的附魔书
- **THEN** 名字下面是一行「保护 I」

#### Scenario: 藏起来

- **WHEN** 看一把 `[enchantments={sharpness:5},tooltip_display={hidden_components:["minecraft:enchantments"]}]` 的铁剑
- **THEN** 没有附魔那一行

### Requirement: 附魔书

装着 `vanilla_extra` 时 SHALL 有 `minecraft:enchanted_book`，最多叠 1 本，名字是稀有的青色，没附魔时是空的。创造模式材料页 SHALL 照注册表的先后每种附魔放一本最高级的；搜索页 SHALL 每种附魔从 1 级到最高级各一本。

#### Scenario: 材料页

- **WHEN** 装着 `vanilla_extra` 打开创造模式的材料页
- **THEN** 有 43 本附魔书，每种附魔一本，锋利那本是 5 级

#### Scenario: 搜索页

- **WHEN** 在搜索页搜附魔书
- **THEN** 本数等于各种附魔最高等级之和，锋利的有 1～5 级五本

#### Scenario: 换名字

- **WHEN** 看一本锋利 5 的附魔书的名字
- **THEN** 颜色是 0x55FFFF

### Requirement: 战利品里的附魔

战利品函数 `enchant_randomly`、`enchant_with_levels`、`set_enchantments` SHALL 照原版 26.3 用同样的随机数、同样的先后：同一个种子掷出的附魔和等级 SHALL 和原版一样。普通书被附魔时 SHALL 变成附魔书。

#### Scenario: 箱子的表

- **WHEN** 用 `crates/sim/tests/data/loot_rolls.tsv` 里的种子掷原版会出附魔物品的表
- **THEN** 物品、附魔、等级和原版导出的一样

#### Scenario: 书

- **WHEN** 对一本书做 `enchant_randomly`，只给锋利
- **THEN** 得到附魔书，`stored_enchantments` 里只有锋利，没有 `enchantments`
