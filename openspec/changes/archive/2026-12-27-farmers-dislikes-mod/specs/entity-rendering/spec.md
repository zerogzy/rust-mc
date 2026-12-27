## MODIFIED Requirements

### Requirement: 贴图从模组 jar 读

渲染器 SHALL 声明它会用到的贴图（`命名空间:textures/….png`）。客户端加载时从这个命名空间的模组 jar 把它们读进生物图集，和原版动物的贴图拼在一起，互不重叠。每帧用哪一张由渲染器照 `getTextureLocation(渲染状态)` 回答。读不到的贴图（jar 不在、文件不在、解不开）SHALL 写一条含贴图名的警告，用紫黑格子代替，照常启动。回答了没声明过的贴图时，用声明的第一张，同一个名字只警告一次。

#### Scenario: 贴图进了图集

- **WHEN** 测试 jar 里的 `assets/rmc_test_e/textures/entity/critter.png` 是 32×32 的纯红图，渲染器声明并使用它；加载，画一帧有一只 `critter`
- **THEN** 图集宽还是 1024，这个实例用的皮在图集里那 32×32 的像素全是红的，和别的贴图都不重叠

#### Scenario: 按状态换贴图

- **WHEN** 渲染器声明了红、蓝两张贴图，成体回答红的、幼体回答蓝的；画一帧，有一只成体和一只幼体
- **THEN** 成体的实例指向红的那块，幼体的实例指向蓝的那块

#### Scenario: 读不到的贴图

- **WHEN** 渲染器声明了 `rmc_test_e:textures/entity/missing.png`，测试 jar 里没有这个文件
- **THEN** 加载成功，日志里有一条警告，里面有 `rmc_test_e:textures/entity/missing.png`；用它的实例指向一块紫黑格子

#### Scenario: 回答了没声明的贴图

- **WHEN** 渲染器只声明了红的那张，每帧却回答 `rmc_test_e:textures/entity/other.png`，连着画 3 帧
- **THEN** 3 帧的实例都指向红的那块；日志里含 `other.png` 的警告只有 1 条
