# shaderpack-options Specification

## Purpose

游戏里调光影包的选项：界面照包的 `shaders.properties` 排（主屏、子屏、列数、预设），开关、取值列表、滑条三种控件，文字用包的语言文件；改动点应用才写进选项文件、在后台重编；翻译缓存超过上限从最久没用的清起。

## Requirements

### Requirement: 选项界面的入口

视频设置里「光影包」那一项旁边 SHALL 有「选项」，打开正在用的光影包的选项界面。没有包可调时它 SHALL 不能点。

#### Scenario: 打开

- **WHEN** 选了一个有选项的光影包并且已经换上，在视频设置里点「选项」
- **THEN** 打开选项界面的主屏，标题是包的名字

#### Scenario: 没有包可调

- **WHEN** 没选光影包，或者选的包还没读好
- **THEN** 「选项」不能点，提示里写了原因

### Requirement: 版面照包的写法

界面 SHALL 按包的 `shaders.properties` 排：`screen` 是主屏，`screen.<名字>` 是子屏，`screen.columns`、`screen.<名字>.columns` 是列数，一行排满换行；`[名字]` 是进子屏的按钮，`<profile>` 是预设，`<empty>` 是空位，`*` 是其余没出现过的选项。

#### Scenario: 主屏和子屏

- **WHEN** `screen = <profile> A [SUB] <empty> *`、`screen.SUB = D`，主屏两列
- **THEN** 主屏第一行是预设和 A，第二行是进 SUB 的按钮和一个空位，后面是其余选项；点 SUB 进子屏，标题是子屏的名字，里面只有 D；点返回回到主屏

#### Scenario: 列数

- **WHEN** `screen.columns = 3`，主屏有 7 格
- **THEN** 每行 3 格，一共 3 行，同一行的格子一样宽、从左到右排

### Requirement: 三种控件

开关、取值列表、滑条 SHALL 照 Iris 的操作：开关点一下反过来；取值列表左键下一个、右键上一个，到头绕回去；`sliders` 里的选项是滑条，拖到哪里取哪个值；按住 Shift 点回到默认值。值和正在用的不一样的选项 SHALL 标出来。

#### Scenario: 开关

- **WHEN** 开关 A 默认开，点一下
- **THEN** A 显示关，并且标成改过；再点一下显示开，不再标

#### Scenario: 取值列表

- **WHEN** D 可选 1、2、4，现在是 4，左键点一下，再右键点两下
- **THEN** 依次是 1、4、2

#### Scenario: 滑条

- **WHEN** 滑条 D 可选 1、2、4，拖到最右边，再拖到最左边
- **THEN** 依次是 4、1；拖的时候显示的值跟着变

#### Scenario: 回到默认值

- **WHEN** D 默认 2、现在是 4，按住 Shift 点它
- **THEN** D 是 2

### Requirement: 预设

预设那一格 SHALL 显示现在的值对上的预设，对不上时显示「自定义」。点它 SHALL 换到下一个预设（右键上一个）：预设里写了的选项都变成预设的值，没写的不动。

#### Scenario: 换预设

- **WHEN** `profile.LOW = !A D=1`、`profile.HIGH = A D=4`，现在是 LOW，另有选项 B 改成了开，点预设
- **THEN** 预设显示 HIGH，A 开、D 是 4，B 还是开

#### Scenario: 自定义

- **WHEN** 现在是 HIGH，把 D 改成 2
- **THEN** 预设显示「自定义」；这时点预设，换到排在最前面的预设

### Requirement: 显示的文字

选项、取值、子屏、预设的名字 SHALL 从包的语言文件取（`option.<名字>`、`value.<名字>.<值>`、`screen.<名字>`、`profile.<名字>`）：游戏语言的，没有就用 `en_us` 的，再没有用它本身的名字。取值前后 SHALL 加上 `prefix.<名字>`、`suffix.<名字>`。一格的说明 SHALL 是 `option.<名字>.comment`（子屏是 `screen.<名字>.comment`，预设是 `profile.comment`）。

#### Scenario: 语言回退

- **WHEN** 游戏语言是中文，`zh_cn.lang` 只有 `option.A`，`en_us.lang` 有 `option.A`、`option.B`、`value.D.4`，包里还有选项 E
- **THEN** A 显示中文的，B 显示英文的，E 显示 `E`；D 取 4 时显示英文的取值名，取 2 时显示 `2`

#### Scenario: 前后缀和说明

- **WHEN** `prefix.D=约`、`suffix.D=倍`、`option.D.comment=说明文字`，D 是 2
- **THEN** D 的值显示 `约2倍`；鼠标停在 D 上，说明里有 D 的名字和「说明文字」

### Requirement: 应用、取消、重置

改动 SHALL 先攒着，点「应用」才生效：写进选项文件，光影包在后台重编，编好之前画面照旧，编好了换上。「完成」SHALL 先应用再回上一页，「取消」SHALL 丢掉改动。「重置」SHALL 只在按住 Shift 时起作用，把这个包的全部选项改回默认。

#### Scenario: 应用才生效

- **WHEN** 改了一个选项，没点应用
- **THEN** 选项文件没变，正在用的包没有重编；点应用以后选项文件里有这一项，包开始重编

#### Scenario: 取消

- **WHEN** 改了一个选项，点取消，再打开界面
- **THEN** 这个选项是原来的值，选项文件没变

#### Scenario: 重置

- **WHEN** 选项文件里有两项，不按 Shift 点重置；然后按住 Shift 点重置
- **THEN** 第一次什么都没变；第二次选项文件被删掉，包用默认值重编

#### Scenario: 重编不卡画面

- **WHEN** 在世界里改一个看得出效果的选项并应用
- **THEN** 应用之后、换上之前画面还在用旧的值画；换上以后画面变了

#### Scenario: 新的值编不过

- **WHEN** 应用以后包读不进或者建不了管线
- **THEN** 画面回到内置的画法，日志里写了原因；选项界面还能打开，能把值改回去

### Requirement: 选项文件

选项 SHALL 写回 `run/shaderpacks/<包名>.txt`，格式是 Java properties，只写和默认不同的，全是默认时没有这个文件。手改过的文件 SHALL 照样读得进。

#### Scenario: 手改的文件

- **WHEN** 选项文件里有注释行、`D = 4`（等号两边有空格）、`A:false`、一个包里没有的名字 `X=1`
- **THEN** 读进来 D 是 4、A 关，X 被忽略；应用一次以后文件里只有 A 和 D

### Requirement: 翻译缓存的清理

`run/cache/shaderpack/` 里的翻译结果加起来超过上限时，引擎 SHALL 从最久没用的删起，直到不超过；刚存的和刚用过的 SHALL 留着。

#### Scenario: 超过上限

- **WHEN** 缓存目录里有三份翻译结果，加起来超过上限，存进第四份
- **THEN** 最久没用的被删掉，删到不超过上限为止，第四份还在

#### Scenario: 用过的算新的

- **WHEN** 最早存的那一份刚刚被命中过，再存进一份使总量超过上限
- **THEN** 被删的是别的，刚命中的那一份还在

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
