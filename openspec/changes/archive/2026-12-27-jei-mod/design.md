# 设计

## Decisions

### D1 盖在容器界面上的一层 `ContainerOverlay`

NeoForge 里 JEI 自己接 `ScreenEvent` 的一串事件（`Render`、`MouseButtonPressed`、`KeyPressed`、`CharacterTyped`……），界面里的东西靠 `IGuiContainerHandler` 和 Mixin 去读。现有的容器鼠标事件（mod-client-ui）没有键盘、输入法、每帧排版，也没有"整个盖住"。这里合成一个 trait，逐条对应引擎以前调 JEI 的地方，行为不变：

- 每帧：`layout` → `render` →（盖住时到此为止）容器界面 → `render_tooltip`。
- 输入：先问它，用掉了容器界面和别的模组都收不到。`mouse_pressed`、`mouse_released`、`mouse_scrolled`、`key_pressed`、`text_input`。
- 关界面：`removed`。

客户端把容器界面整理成 `ContainerView`（左右边界、鼠标、能摆哪种配方、进度箭头、手上的东西、鼠标下的那格）；能让界面做的只有三件：摆配方、添燃料、创造模式换鼠标上的东西，都走原来的动作通道。放声音、写剪贴板用已有的 `Screens`。

没有模组登记时客户端什么都不做。

### D2 配方资料

配方表 `rules()` 模组直接读得到（`BookRecipe`）。读不到的由客户端的 `RecipeSource` 给：创造栏的物品先后、代码合成的（烟火、地图）、铁砧、够不够合。

一类配方怎么摆写成数据（`recipe_view`：哪格放什么、画哪些箭头和火），照 JEI 的 `IRecipeCategory`。家具和武器打印机还没搬，它们的分类由客户端交现成的（`RecipeSource::categories`），贴图写完整的名字；搬走时改成自己登记，这个方法就删掉。

### D3 设置

开关和书签存在配置目录的 `jei.json`，关界面时改过才写；读不懂时用默认的，原文件改名留着。书签里的旧物品名照旧按别名换成全名。`options.json` 里的旧设置不搬（开发阶段，用户 2026-12-25 定过存档和设置可以不兼容）。

### D4 键

R、U、A、Ctrl+O、Ctrl+F 照搬，还是写死的（换成 USB HID 键码），不进按键设置，见 debt.md。

## Risks

- 坐标从小数变成整数像素（画图接口照原版是整数）：按下时挪半像素的图标走 `pose_translate`，别的本来就是整数。
- 搜索框换成接口里的 `EditBox`，没有双击选词、Shift 点选。
