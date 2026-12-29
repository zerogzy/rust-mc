# vanilla-extra-enderman Specification

## Purpose

原版扩展模组里的末影人：照 26.3 的中立和记仇、盯着眼睛看就惹怒、传送和躲箭、怕水、拿起放下方块、掉落和样子来；连同引擎为它补的眼睛对视、三格高的寻路和命令里写方块的接口。

## Requirements

### Requirement: 末影人

装着 `vanilla_extra` 时 SHALL 有 `minecraft:enderman`，照 26.3 `Enderman`：宽 0.6、高 2.9，40 血、攻击 7、速度 0.3、跟踪距离 64，和别的怪物一样在暗处生成。

#### Scenario: 名字和属性

- **WHEN** 放一只末影人
- **THEN** 查得到 `minecraft:enderman`，血、攻击、跟踪距离是 40、7、64；它不会传送进两格高的缝里

#### Scenario: 掉落

- **WHEN** 打死 300 只
- **THEN** 每只掉 0 或 1 颗末影珍珠，两种都有

#### Scenario: 样子

- **WHEN** 用官方 jar 画一只站着的、一只张着嘴的、一只抱着草方块的
- **THEN** 贴图都读得到，头顶到脚约 2.9 格；张嘴时头往上抬 5 像素；抱着方块时多画一个方块

### Requirement: 盯着它看

玩家盯着末影人的眼睛看、中间没有挡着、头上没戴雕刻南瓜时，它 SHALL 盯上这个玩家：张嘴、速度加 0.15、放一次盯人声。没人惹它时它 MUST NOT 攻击玩家。16 格以内被目标盯着时它 SHALL 站住不动。

#### Scenario: 盯它的眼睛

- **WHEN** 玩家在 12 格外一直看着它的眼睛
- **THEN** 60 刻内它盯上玩家，速度变成 0.45，盯人声响一次

#### Scenario: 不看它、戴着南瓜头

- **WHEN** 玩家不看它；或者戴着雕刻南瓜看它
- **THEN** 它不理玩家

### Requirement: 传送

末影人 SHALL 躲开所有弹射物：不受伤，传送到四面 32 格以内。泡水、淋雨 SHALL 每次受 1 点并多半传送走。传送 SHALL 在两头各放一次声音、撒一路粒子。

#### Scenario: 射它

- **WHEN** 对 20 只各射一箭
- **THEN** 都没掉血，至少 19 只换了地方，落在地面上

#### Scenario: 淋雨

- **WHEN** 它脚下是水
- **THEN** 受 1 点伤，不久就自己离开了水

### Requirement: 搬方块

规则 `mob_griefing` 开着时，末影人 SHALL 随手拿起身边 `#minecraft:enderman_holdable` 的方块，过一阵放到别处。抱着方块的 MUST NOT 因为离人远而消失，死了 SHALL 掉出那块方块，存盘再读还抱着。`/summon`、`/data` 用 26.3 的写法（`carriedBlockState:{Name, Properties}`）SHALL 能给它、换掉、拿走方块，这种方块没有的属性不算。

#### Scenario: 拿起来再放下

- **WHEN** 周围有一圈南瓜
- **THEN** 它拿走一个，那一格空了；存盘再读还抱着；打死掉一个南瓜；不打它，过一阵会放下

#### Scenario: 用命令给它方块

- **WHEN** 召唤一只抱着横放的橡木原木的，再用 `/data merge` 换成南瓜，再用 `/data remove` 去掉
- **THEN** 手里先是横放的原木，再是南瓜，最后空着

#### Scenario: 关了 mob_griefing

- **WHEN** 规则关着，站在草地上 2000 刻
- **THEN** 手里一直是空的
