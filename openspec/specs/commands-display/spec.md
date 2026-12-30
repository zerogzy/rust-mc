# commands-display Specification

## Purpose

管画面的五条原版命令（`/bossbar`、`/stopwatch`、`/waypoint`、`/dialog`、`/posteffect`），和它们背后的血条、秒表、定位栏、对话框、后处理效果怎么存、怎么画。行为照原版 26.3。

## Requirements

### Requirement: 血条命令
`/bossbar` SHALL 照 26.3 `BossBarCommands` 提供 `add`、`remove`、`list`、`set`、`get`。新建的血条是白色、不分段、最大 100、值 0、可见、没有玩家。改成和现在一样的值 SHALL 报原版对应的 `unchanged`。

#### Scenario: 新建
- **WHEN** 执行 `/bossbar add rmc:a "名字"`
- **THEN** 返回 1，`/bossbar list` 返回 1，`/bossbar get rmc:a max` 返回 100，`value` 返回 0

#### Scenario: 重名
- **WHEN** 已有 `rmc:a`，再 `/bossbar add rmc:a "别的"`
- **THEN** 报 `commands.bossbar.create.failed`，原来那条不变

#### Scenario: 没有这条
- **WHEN** 对没建过的 id 执行 `set`、`get` 或 `remove`
- **THEN** 报 `commands.bossbar.unknown`

#### Scenario: 改值和上限
- **WHEN** 执行 `/bossbar set rmc:a max 20`、`/bossbar set rmc:a value 5`
- **THEN** 分别返回 20、5，血条画四分之一长；再设一次 5 报 `commands.bossbar.set.value.unchanged`

#### Scenario: 改样子
- **WHEN** 依次改 `color`、`style`、`name`、`visible`
- **THEN** 每次返回 0；改成现在的样子时报各自的 `unchanged`

#### Scenario: 给谁看
- **WHEN** 执行 `/bossbar set rmc:a players @s`，再执行 `/bossbar set rmc:a players`
- **THEN** 第一次返回 1、玩家看得见；第二次返回 0、看不见；再执行一次报 `commands.bossbar.set.players.unchanged`

#### Scenario: 删掉
- **WHEN** 有两条，删掉一条
- **THEN** 返回剩下的 1

#### Scenario: 存进血条
- **WHEN** 执行 `execute store result bossbar rmc:a value run …`，里面的命令返回 7
- **THEN** 血条的值是 7；写成 `max` 时上限是 7

### Requirement: 画血条
玩家看得见的血条 SHALL 画在屏幕上方正中，每条宽 182、高 5，名字在它上面；从第 12 像素起每条往下 19 像素，超过屏幕高的三分之一就不再画。值变了 SHALL 在 100 毫秒内滑到新的长度。

#### Scenario: 藏起来
- **WHEN** 血条的 `visible` 是 false，或者玩家不在名单里
- **THEN** 不画

#### Scenario: 太多条
- **WHEN** 血条多到超过屏幕高的三分之一
- **THEN** 只画前面放得下的几条

### Requirement: 秒表命令
`/stopwatch` SHALL 照 26.3 `StopwatchCommand` 提供 `create`、`query`、`restart`、`remove`，按真实时间走，不受游戏刻和 `/tick` 影响。`execute if|unless stopwatch <id> <范围>` SHALL 按已走的秒数判断。

#### Scenario: 查询
- **WHEN** 建好秒表，过 2.5 秒执行 `/stopwatch query rmc:t` 和 `/stopwatch query rmc:t 1000`
- **THEN** 分别返回 2 和 2500

#### Scenario: 重来
- **WHEN** 走了 3 秒后执行 `/stopwatch restart rmc:t`
- **THEN** 从 0 重新走

#### Scenario: 重名和没有
- **WHEN** 建已有的秒表，或者对没有的执行 `query`、`restart`、`remove`
- **THEN** 分别报 `commands.stopwatch.already_exists`、`commands.stopwatch.does_not_exist`

#### Scenario: 判断
- **WHEN** 秒表走了 3 秒，执行 `execute if stopwatch rmc:t 2..4`、`execute if stopwatch rmc:t ..1`
- **THEN** 前者成立，后者不成立；没有这个秒表时报 `commands.stopwatch.does_not_exist`

### Requirement: 路标命令
`/waypoint` SHALL 照 26.3 `WaypointCommand`：`list` 列出正在发信号的活物并返回个数；`modify` 改一个活物图标的颜色和样式，返回 0。属性 `waypoint_transmit_range` 大于 0 的活物在发信号，玩家默认在发，别的默认不发。

#### Scenario: 列出
- **WHEN** 世界里只有玩家，执行 `/waypoint list`
- **THEN** 返回 1，写着玩家的名字

#### Scenario: 生物发信号
- **WHEN** 召唤一只带 `attributes:[{id:"minecraft:waypoint_transmit_range",base:100}]` 的猪
- **THEN** `/waypoint list` 返回 2；没带的猪不算

#### Scenario: 改颜色
- **WHEN** 执行 `modify <猪> color red`、`color hex 12AB34`、`color reset`
- **THEN** 图标依次是红色、`#12AB34`、没有自己的颜色，都返回 0

#### Scenario: 改样式
- **WHEN** 执行 `modify <猪> style set minecraft:bowtie`、`style reset`
- **THEN** 样式依次是 `minecraft:bowtie`、`minecraft:default`

#### Scenario: 不是活物
- **WHEN** `modify` 选中的是掉落物
- **THEN** 报错，什么也没改

### Requirement: 定位栏
规则 `locator_bar` 开着，且范围里有别的活物在发信号时，SHALL 在快捷栏上面画定位栏：前方左右各 60 度里的画成点，颜色依次取自己的、队伍的、按 UUID 算的；样式的贴图按距离选；高出或低于视野时 SHALL 画上下箭头。

#### Scenario: 正前方
- **WHEN** 发信号的猪在正前方
- **THEN** 点画在栏的正中

#### Scenario: 背后
- **WHEN** 猪在背后
- **THEN** 有栏，没有点

#### Scenario: 不发给玩家
- **WHEN** 规则 `locator_bar` 关着，或者猪比它的发送范围远，或者猪隐身
- **THEN** 不画它的点；一个都没有时不画栏

### Requirement: 对话框命令
`/dialog show` SHALL 给选中的玩家打开对话框，参数是数据包或原版的 id，或者写在命令里的内容；`/dialog clear` SHALL 关掉。对话框的写法照 26.3 `server/dialog`，写错 SHALL 解析时报错。

#### Scenario: 按 id 打开
- **WHEN** 数据包里有 `data/rmc/dialog/hi.json`，执行 `/dialog show @s rmc:hi`
- **THEN** 返回 1，屏幕上是那个对话框

#### Scenario: 写在命令里
- **WHEN** 执行 `/dialog show @s {type:"minecraft:notice",title:"你好"}`
- **THEN** 打开标题是"你好"、有一个"确定"按钮的对话框

#### Scenario: 没有这个 id
- **WHEN** 执行 `/dialog show @s rmc:none`
- **THEN** 报错，界面不变

#### Scenario: 写错了
- **WHEN** `type` 不认识，或者缺了标题，或者 `confirmation` 少了 `yes`
- **THEN** 报解析错误

#### Scenario: 关掉
- **WHEN** 开着对话框时执行 `/dialog clear @s`
- **THEN** 对话框关上，返回 1

#### Scenario: 重读数据包
- **WHEN** 开着世界时改了一个对话框的标题、删掉一个、加了一个，又改了 `quick_actions` 标签，执行 `/reload`
- **THEN** 对话框还是打开世界时的那些，内容不变，标签换成新的；重开世界以后对话框才换（`RegistryDataLoader.WORLD_REGISTRIES`）

### Requirement: 对话框界面
对话框 SHALL 支持 `notice`、`confirmation`、`multi_action`、`dialog_list`、`server_links` 五种，正文的文字和物品，输入的文字、开关、单选、数值，内容放不下时能滚动。按下按钮后 SHALL 先照 `after_action` 关掉、留着或等回应，再执行按钮的动作。

#### Scenario: 带输入的命令
- **WHEN** 有文字输入 `who`，按钮的动作是 `dynamic/run_command`，模板 `help $(who)`，填"list"后按下
- **THEN** 以玩家的身份执行 `help list`；模板是 `say $(who)` 这类要签名的，先问，答应了填进聊天框，由玩家自己发

#### Scenario: 权限不够
- **WHEN** 玩家没有命令权限，按钮要执行要权限的命令
- **THEN** 先弹出确认界面，选了执行以后命令也报错，什么也没改

#### Scenario: 要权限的命令先问
- **WHEN** 玩家有命令权限，按钮要执行 `/give`
- **THEN** 先弹出确认界面，选执行后才执行；选返回回到对话框

#### Scenario: 按 Esc
- **WHEN** `can_close_with_escape` 是 true 时按 Esc
- **THEN** 执行退出动作（没有就只是关掉）；是 false 时没有反应

#### Scenario: 不关
- **WHEN** `after_action` 是 `none`，按下按钮
- **THEN** 对话框还开着

#### Scenario: 开关的值
- **WHEN** 开关输入写了 `on_true:"yes"`、`on_false:"no"`，动作的模板用到它
- **THEN** 命令里换成 `yes` 或 `no`

### Requirement: 后处理效果命令
`/posteffect` SHALL 照 26.3 `PostEffectCommand` 改玩家身上的一串效果，重复加、删没有的、清空空的 SHALL 报原版的错。原版的效果 SHALL 按 `assets/minecraft/post_effect/*.json` 画在画面上，几个一起时按加的次序叠；准星和界面不受影响。

#### Scenario: 加和查
- **WHEN** 执行 `/posteffect add @s minecraft:invert`、`/posteffect list @s`
- **THEN** 都返回 1，画面反色

#### Scenario: 重复加
- **WHEN** 已有 `invert` 再加一次
- **THEN** 报 `commands.posteffect.add.failed`

#### Scenario: 删和清空
- **WHEN** 执行 `remove @s minecraft:invert`，再执行 `clear @s`
- **THEN** 第一条返回 1、画面恢复；第二条报 `commands.posteffect.clear.failed`

#### Scenario: 重生后还在
- **WHEN** 有效果的玩家死了再重生
- **THEN** 效果还在

#### Scenario: 不认识的效果
- **WHEN** 加一个资源里没有的 id
- **THEN** 命令成功，画面不变

### Requirement: 状态随存档
血条、秒表已走的时间、活物的图标、玩家的后处理效果 SHALL 随世界存档；没有时不多写东西。

#### Scenario: 存了再读
- **WHEN** 各设一样，存档再读
- **THEN** 血条的名字、值、上限、颜色、分段、可见、名单，秒表的时间，图标的颜色和样式，效果的次序都和存之前一样

#### Scenario: 秒表不算关着的时间
- **WHEN** 秒表走到 5 秒时存档退出，过一分钟再进
- **THEN** 从 5 秒接着走
