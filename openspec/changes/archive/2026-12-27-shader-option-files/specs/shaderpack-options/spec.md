## MODIFIED Requirements

### Requirement: 显示的文字

选项、取值、子屏、预设的名字 SHALL 从包的语言文件取（`option.<名字>`、`value.<名字>.<值>`、`screen.<名字>`、`profile.<名字>`）：游戏语言的，没有就用 `en_us` 的，再没有用它本身的名字。取值前后 SHALL 加上 `prefix.<名字>`、`suffix.<名字>`。一格的说明 SHALL 是 `option.<名字>.comment`（子屏是 `screen.<名字>.comment`，预设是 `profile.comment`）。

#### Scenario: 语言回退

- **WHEN** 游戏语言是中文，`zh_cn.lang` 只有 `option.A`，`en_us.lang` 有 `option.A`、`option.B`、`value.D.4`，包里还有选项 E
- **THEN** A 显示中文的，B 显示英文的，E 显示 `E`；D 取 4 时显示英文的取值名，取 2 时显示 `2`

#### Scenario: 前后缀和说明

- **WHEN** `prefix.D=约`、`suffix.D=倍`、`option.D.comment=说明文字`，D 是 2
- **THEN** D 的值显示 `约2倍`；鼠标停在 D 上，说明里有 D 的名字和「说明文字」

## ADDED Requirements

### Requirement: 说明面板

鼠标在有说明的一格上停过 10 刻 SHALL 在屏幕底部居中出说明面板：314 宽，第一行是这一格的名字，下面是说明，每句另起一行，太长的折行。换到别的格子 SHALL 重新计时；没有说明的格子 SHALL 不出面板。

#### Scenario: 停够了才出

- **WHEN** 鼠标停在一个有说明的选项上，先看 0.4 秒时，再看 0.6 秒时
- **THEN** 0.4 秒时没有面板；0.6 秒时底部居中有一块面板，第一行是选项的名字

#### Scenario: 换了格子重新计时

- **WHEN** 在一个有说明的选项上停了 0.6 秒，挪到另一个有说明的选项上
- **THEN** 面板先没了，在新的那一格上停够以后出新的说明

#### Scenario: 按句子断行

- **WHEN** 说明是 `First. Second sentence.`
- **THEN** 面板里名字下面是两行：`First`、`Second sentence`

### Requirement: 导入和导出

选项界面标题那一行右边 SHALL 有导入、导出两个小图标按钮，点了弹系统的选文件窗口，文件是 Java properties 的 `.txt`，和 Iris 的通用。导入 SHALL 把改过的选项先当成回到默认，再盖上文件里的值，攒着等应用；包里没有的名字、不合法的值不理。导出 SHALL 写已经应用的设置。把一个文件拖进界面 SHALL 等于导入它。全屏时两个按钮 SHALL 只提示先关掉全屏。

#### Scenario: 导入

- **WHEN** 现在 A 关、D 是 4 已经应用，默认是 A 开、D 2，导入写着 `D=1`、`X=9`（包里没有 X）的文件
- **THEN** 界面上 A 是开、D 是 1，选项文件没变；点应用以后选项文件里只有 `D=1`

#### Scenario: 导出

- **WHEN** 应用过 D 是 4，又把 A 改了没应用，导出到一个文件，再把它导入
- **THEN** 文件里只有 `D=4`；导入以后界面上 D 是 4，A 是默认值

#### Scenario: 读不了的文件

- **WHEN** 导入一个读不了的文件，或者一次拖进来两个
- **THEN** 标题下面用红字说导入失败，或者说不能导入多个，选项都没变，5 秒后字没了

#### Scenario: 全屏

- **WHEN** 全屏开着，点导入
- **THEN** 不弹选文件窗口，标题下面红字「请先禁用全屏！」
