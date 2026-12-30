## ADDED Requirements

### Requirement: 床有没有人

有人躺下时，床的两半 SHALL 都是 `occupied=true`；起床、受伤惊醒、传送、重生、退出、关世界以后 SHALL 都是 `false`。床是 `occupied=true` 时，别人右键 SHALL 睡不下，提示 `block.minecraft.bed.occupied`。

#### Scenario: 躺下和起来

- **WHEN** 夜里玩家右键床脚睡下，再起来
- **THEN** 睡着时床头、床脚都是 `occupied=true`，起来以后都是 `false`

#### Scenario: 睡着时离开

- **WHEN** 玩家睡着时分别被传送走、死后重生、退出服务器、世界关闭再打开
- **THEN** 每一种之后床的两半都是 `occupied=false`

#### Scenario: 有人的床

- **WHEN** 床是 `occupied=true`，没有玩家躺在上面，另一个玩家夜里右键它
- **THEN** 他没有睡下，提示是 `block.minecraft.bed.occupied`

#### Scenario: 睡着时床没了

- **WHEN** 玩家睡着时床被拆掉
- **THEN** 玩家醒了，那两格是空气，没有床被写回来

### Requirement: 往堆肥桶里放

漏斗、投掷器朝下对着等级小于 7 的堆肥桶时 SHALL 放进一个能堆肥的物品，几率和手放一样；从侧面、从下面，或者放不能堆肥的 SHALL NOT 放进去。投掷器放不进去时 SHALL NOT 把东西扔出来。

#### Scenario: 漏斗从上面放

- **WHEN** 空堆肥桶上面有漏斗，里面有一个小麦种子和一块石头
- **THEN** 种子没了，堆肥桶是 1 级；石头还在漏斗里

#### Scenario: 侧面放不进

- **WHEN** 漏斗从侧面对着空堆肥桶，里面有小麦种子
- **THEN** 种子还在，堆肥桶是 0 级

#### Scenario: 投掷器

- **WHEN** 朝下的投掷器对着空堆肥桶，里面有小麦种子，触发一次；换成朝东对着堆肥桶，再触发一次
- **THEN** 第一次种子没了，堆肥桶是 1 级；第二次种子还在投掷器里，地上没有掉落物

### Requirement: 从堆肥桶里拿

8 级的堆肥桶，下面的漏斗 SHALL 抽走骨粉、不出声；右键 SHALL 让骨粉出现在桶口上面并出声。等级小于 8 时，下面的漏斗 SHALL 什么也不拿，桶里的掉落物也不吸。

#### Scenario: 漏斗抽骨粉

- **WHEN** 8 级的堆肥桶下面有空漏斗
- **THEN** 漏斗里有一个骨粉，堆肥桶是 0 级，没有 `block.composter.empty` 的声音

#### Scenario: 不吸桶里的掉落物

- **WHEN** 3 级的堆肥桶里躺着一个掉落物，下面有空漏斗，过 40 刻
- **THEN** 漏斗还是空的，掉落物还在

#### Scenario: 右键拿骨粉

- **WHEN** 右键 8 级的堆肥桶
- **THEN** 掉落物出现在桶底往上 1.01 格，水平离中心每个方向不超过 0.35 格；有一次 `block.composter.empty`

#### Scenario: 直接放 7 级

- **WHEN** 放下 `composter[level=7]`，过 20 刻
- **THEN** 堆肥桶是 8 级

### Requirement: 只看视线的朝向

木桶、发射器、投掷器、活塞、粘性活塞、合成器放下来 SHALL 朝着玩家看的方向的反面，侦测器朝着玩家看的方向；点到的是哪一面 SHALL NOT 影响。

#### Scenario: 点着地面平视

- **WHEN** 玩家朝南平视，点地面的顶面，各放一个木桶、发射器、投掷器、活塞、粘性活塞、侦测器、合成器
- **THEN** 侦测器朝南，别的都朝北

#### Scenario: 低头放

- **WHEN** 玩家低头看着地面，点一堵墙的侧面放木桶
- **THEN** 木桶朝上

### Requirement: 几个人开同一个箱子

箱子、末影箱、木桶、潜影盒 SHALL 只在头一个人打开、最后一个人关上时出声；木桶的 `open` SHALL 在有人开着时一直是 `true`。

#### Scenario: 两个人先后开关木桶

- **WHEN** 甲开、乙开、甲关、乙关同一个木桶
- **THEN** 声音依次只有一次打开、一次关上；乙关之前 `open` 一直是 `true`，之后是 `false`

#### Scenario: 两个人开箱子和末影箱

- **WHEN** 甲开、乙开、甲关、乙关同一个箱子；末影箱也这样来一遍
- **THEN** 每一种都只有一次打开、一次关上的声音，盖子在乙关的时候才合上

### Requirement: 给模组的方法

模组 SHALL 能敲响一口钟、往堆肥桶放一个物品、从堆肥桶拿出骨粉，结果和原版的做法一样。

#### Scenario: 拉绳子敲钟

- **WHEN** 装着农夫乐事，拉一根系在钟下面的绳子
- **THEN** 有一次 `block.bell.use`，发一次 `BellRing`，位置是钟的位置

#### Scenario: 模组放和拿

- **WHEN** 模组往空堆肥桶放一个小麦种子、放一块石头；把堆肥桶换成 8 级，再拿
- **THEN** 种子用掉一个、堆肥桶是 1 级，石头没有用掉；拿的时候桶上面掉出骨粉，堆肥桶是 0 级
