# debug-overlay Specification

## Purpose

规定 F3 调试画面写哪些字、怎么排，以及 F3 + F6 选哪些项的界面，照原版 26.3，让玩家查坐标、朝向、帧率和看着的方块。

## Requirements

### Requirement: 按 F3
在世界里松开 F3 SHALL 开关调试画面；按着它用过别的键时 SHALL NOT 开关。默认 SHALL 照 26.3 的默认一套显示：帧率、版本、服务端一刻的耗时、内存、系统、坐标、区段里的坐标、影响性能的设置和三色准星。排法 SHALL 照 `DebugScreenOverlay`：最要紧的几行左右轮流放，其余的行和各组对半分到两边，最后左边一行写怎么打开选项界面。字 SHALL 画在界面下面。三色准星开着时 SHALL NOT 画普通准星。隐藏界面（F1）时 SHALL NOT 画，有界面开着时照画。

原版写 Java 堆的内存几行 SHALL 写进程在用的、整台机器的和向系统要的内存；没有对应内容的 Java 版本、分析图、帧率图、网络图、光照图 SHALL NOT 写。

#### Scenario: 默认的几行
- **WHEN** 站在 (-0.5, 70, 530.25)，朝西，按 F3
- **THEN** 左边有 `XYZ: -0.500 / 70.00000 / 530.250`、`Block: -1 70 530`、`Chunk: -1 4 33 [31 1 in r.-1.1.mca]`、`Facing: west (Towards negative X)`，右边有版本、一刻的耗时和系统

#### Scenario: 朝向
- **WHEN** 朝向是 0、90、180、-90 度
- **THEN** 分别写 south、west、north、east

### Requirement: 看着的方块
打开 `looking_at_block_state` 后 SHALL 写视线 20 格以内那个方块的坐标、id 和各属性，`true` 是绿的、`false` 是红的；`looking_at_fluid_state` SHALL 写流体的。没看着东西时 SHALL NOT 写。

#### Scenario: 属性
- **WHEN** 看着橡木楼梯
- **THEN** 有它的坐标、`minecraft:oak_stairs`，每个属性一行，`waterlogged: false` 的值是红的

### Requirement: 选哪些项
在世界里没有界面开着时按住 F3 按 F6 SHALL 打开调试选项界面，再按一次或按 Esc SHALL 关掉。每一项 SHALL 有「关」「F3 里显示」「总是显示」三个按钮，现在的那个点不了；搜索框 SHALL 按 id 筛；「默认」「性能」SHALL 换成原版的两套。改动 SHALL 马上生效并存进游戏目录的 `debug-profile.json`，读不懂的 SHALL 当成默认的一套。

#### Scenario: 三个按钮
- **WHEN** 把 `biome` 点成「F3 里显示」，再点「性能」
- **THEN** 先是只有按了 F3 才显示群系，「默认」变得能点；再是帧率总是显示、群系关掉

#### Scenario: 搜索
- **WHEN** 搜 `looking`
- **THEN** 只剩看着的方块和流体两项

#### Scenario: 存起来
- **WHEN** 改了一项，重新读文件
- **THEN** 各项和改完时一样；没改过时不写文件
