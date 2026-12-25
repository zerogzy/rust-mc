# 光影包的选项界面

## Why

光影包的亮度、阴影精度、水面样式这些都做成了选项，一个包几十到几百个。现在引擎读得懂选项，也认 `run/shaderpacks/<包名>.txt`，但只能手改这个文件再重选一次包。要一个界面：照包自己排的版面列出选项，改完在后台重编，编好了换上。

## What Changes

- 视频设置里「光影包」旁边加「选项」，打开正在用的包的选项界面。
- 界面照 Iris：`screen`、`screen.<名字>`、`screen.columns`、`sliders`、`profile.<名字>`，`[子页面]`、`<profile>`、`<empty>`、`*`；开关、取值列表、滑条三种控件；预设；重置、应用、取消。
- 显示的文字从包的语言文件取：游戏语言的，没有用 `en_us` 的，再没有用选项自己的名字。
- 应用以后选项写回 `run/shaderpacks/<包名>.txt`（格式照 Iris），在后台重编，旧画面照画，编好再换。
- 翻译缓存超过上限时删最久没用的。
- 视图 `shaderpack:options`。

不做：导入、导出选项文件的按钮；`RealtimeSettings`（拖滑条时不重编就生效）；Iris 的说明面板（改成鼠标停住时的提示框）。

## Capabilities

### New Capabilities

- `shaderpack-options`: 光影包的选项界面、应用和重编、选项文件写回、翻译缓存的清理。

### Modified Capabilities

（无）

## Impact

- `crates/shaderpack`：新文件 `menu.rs`（界面的内容，不碰显卡）；`options.rs` 加预设的前后一个；`cache.rs` 加清理。
- `crates/client`：`gui/menu` 加一页和三种控件；`shaderpacks.rs` 留着读好的包、加「应用选项」；`shader_view.rs` 加视图；`options.rs` 的「光影包」那一行让出位置。
- 测试包（`crates/shaderpack/tests/data/测试包`）加选项、版面、语言文件；默认值下画面不变。
- 没选光影包时不走到新代码。
