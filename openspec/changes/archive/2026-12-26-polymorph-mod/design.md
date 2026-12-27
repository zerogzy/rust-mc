# 设计

## Decisions

### D1 自带资源当成一个 jar

`modjar::ModJar` 的内容有两种来源：zip，或者编进程序的一张表 `&'static [(名字, 字节)]`，名字和 jar 里的条目一样（`assets/polymorph/textures/…`）。`Jars::add_bundled(id, 表)` 加进同一张表里，所以贴图、模型、语言、声音、标签、配方、战利品表都不用另写读法。

`modlist::resources(id)` 给出一个模组自带的表，`hooks::load` 装 jar 表之前把这次装的模组的加进去。`run/mods/` 里有同一个 id 的 jar 时用自带的（移植是照它写的），jar 不读，写一条警告。自带的没有文件路径，按路径找包的地方（结构）跳过它。

不放进 `ModDef`：jar 表要在 `init` 之前装好，而且 `ModDef` 的字面量遍布测试。

### D2 接口

- `ClientRegistrar::on_container_render`：照 NeoForge `ScreenEvent.Render.Post` 用在容器界面上的样子，整个界面画完以后调，带鼠标位置和合成结果。
- `CraftingResults`：结果格在屏幕上的位置、能合出来的几样、现在是哪一样。只有物品栏和工作台有；创造模式、被配方书盖住时没有。
- `ContainerScreen::crafting_results`、`select_crafting_result`：按下事件里用；选中发的还是原来的动作 `UiAct::Choose`。
- `GuiGraphics::item`（`renderItem` 加 `renderItemDecorations`）、`item_tooltip`（`renderTooltip(Font, ItemStack, …)`）。

引擎里 `craft_all`、`outs`、`chosen` 留着：配方书和 JEI 摆好以后要指定哪一样，原版 `CraftingMenu.finishPlacingRecipe` 也是这样。

### D3 模组

照 1.2.0 的 `AbstractRecipesWidget`、`SelectionWidget`、`OutputWidget`。和搬之前的差别，都是改回和原件一样：展开时下面格子的高亮和提示框照旧画；选择条和按钮盖在手上拿的物品上面；点按钮只收左键，点选项左右键都行。

## Risks

- 展开着时关掉界面，原件换界面时重建控件。这里结果少于两样就收起来：关界面时格子里的东西会退回背包，效果一样。
