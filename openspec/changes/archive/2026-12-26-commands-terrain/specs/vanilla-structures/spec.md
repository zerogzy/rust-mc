## MODIFIED Requirements

### Requirement: 放结构的命令

`/place structure <结构> [位置]`、`/place jigsaw <池> <目标> <深度> [位置]`、`/place template <模板> [位置] [旋转] [镜像] [完整度] [种子] [strict]` SHALL 照原版 `PlaceCommand`：参数的范围和默认值、要求盖到的列已加载（否则 `argument.pos.unloaded`）、成功和失败的翻译键照原版。`/place structure` 不看群系。模板先镜像、再旋转，轴心是给的位置。

#### Scenario: 放一个结构

- **WHEN** 执行 `/place structure ws:twice <位置>`
- **THEN** 成功 `commands.place.structure.success`；位置所在区块为起点生成的每一片，包围盒里都有模板的方块；模板里的猫放下了

#### Scenario: 从模板池拼

- **WHEN** 执行 `/place jigsaw ws:hut ws:hut_door 3 <位置>`，和深度写 0、21
- **THEN** 前一个成功，放下的方块不少于起始模板的方块数；后两个是语法错误

#### Scenario: 放模板

- **WHEN** 执行 `/place template ws:hut <位置> clockwise_90`，和 `/place template ws:hut <位置> none none 0.5 7`
- **THEN** 第一个放下的每一格等于模板顺时针转 90° 后的方块；第二个放下的格子数在模板方块数的 30% 到 70% 之间，同样的种子再放一次结果相同

#### Scenario: 镜像放模板

- **WHEN** 执行 `/place template ws:hut <位置> none left_right`、`… none front_back`、`… clockwise_90 front_back`
- **THEN** 前两个分别是模板沿 z、沿 x 翻过来的样子，第三个是先沿 x 翻、再顺时针转 90° 的样子；有朝向的方块朝向跟着翻

#### Scenario: 没加载和不存在

- **WHEN** 位置在没加载的列里；模板 id 不存在
- **THEN** 分别失败 `argument.pos.unloaded`、`commands.place.template.invalid`
