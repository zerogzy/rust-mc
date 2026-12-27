## REMOVED Requirements

### Requirement: 计算着色器

**Reason**：用户定了计算着色器出错照 Iris 处理：整个包不用，不再是跳过那一个。
**Migration**：换成下面的「计算着色器照 Iris」，原有的三个场景原样搬过去。

## ADDED Requirements

### Requirement: 计算着色器照 Iris

包的计算着色器 SHALL 在同名的全屏程序之前跑，没后缀的在前，再按 `_a` 到 `_z`；组数照 `workGroups`、`workGroupsRender` 算；`colorimgN`、`shadowcolorimgN` SHALL 绑定正在读的那一张。有一个翻译不过、建不了的，这个包 SHALL 用不了：画面回到内置的画法，日志写是哪一个、为什么。

#### Scenario: 先后和组数

- **WHEN** `deferred2` 有 `.csh`、`_a.csh` 和片元着色器，组的大小是 8×8，`workGroupsRender` 是 0.5、0.5，画面 1601×900
- **THEN** 依次跑两个计算、一个全屏，每个计算是 101×57 组

#### Scenario: 写进去的读得到

- **WHEN** 测试包的计算着色器往 `colorimg` 里写一个颜色，后面的 `composite` 读同一个目标
- **THEN** 画面上是这个颜色

#### Scenario: Derivative 的 deferred4

- **WHEN** 加载 Derivative 的默认预设
- **THEN** `deferred4` 翻译成功，规划里有它，日志里没有跳过它

#### Scenario: 有一个编不过

- **WHEN** 包里一个计算着色器语法有错，别的程序都对
- **THEN** 包报错，写着这个计算着色器的名字和出错的位置；画面是内置的画法

### Requirement: 自定义图像和缓冲留到下一帧

`image.*` 的图像 SHALL 所有程序共用一份，写进去的后面的程序读得到。写了要清的 SHALL 每帧开头清成 0，不清的内容 SHALL 留到下一帧；`bufferObject.*` 一开始是 0，内容留到下一帧。相对尺寸的在窗口变了以后 SHALL 按新的画面重建。

#### Scenario: 体素图

- **WHEN** 测试包画阴影时把一种方块的位置写进三维图像，`shadowcomp` 按它往另一张写颜色，`final` 采样后一张
- **THEN** 画面上那种方块附近是写进去的颜色，拿走方块以后颜色没了

#### Scenario: 留到下一帧

- **WHEN** 计算着色器每帧把一张不清的图像和一个缓冲里的数各加一，另一张要清的也加一
- **THEN** 第 10 帧前两个是 10，要清的是 1
