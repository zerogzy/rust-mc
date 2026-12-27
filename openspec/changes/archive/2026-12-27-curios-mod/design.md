# 设计

## 现状

- `Inventory.curios` 是 `[Slot; 10]` 加 `[bool; 10]`，格号写死；枪认 0（背）、1（腰），背包认 0，WarBorn 认 0 和 5～9。
- 能放什么由 `game::curio::fits` 一个函数按格号判，里面同时查鞘翅、枪、背包、WarBorn。
- 界面写在 `gui/screen.rs`：按钮、格子位置、背板、空格图标、小圆点、两种提示、点在面板上不算点在外面。

## 决定

**D1 格子由登记的表决定。** `Registrar::player_slots(SlotType)`，`SlotType` 有 `path`、`count`、`wings`、`fits`，id 是 `<模组 id>:<path>`，同一个 id 登记两次启动失败。全部登记完排成一张 `SlotTable`，格号就是在表里的先后。`Inventory.extra`（`ExtraSlots`）带着这张表的 `Arc`、一排 `Slot`、一排"藏起来"；没有模组登记时是空的。不用全局变量，测试能各装各的。
存档按"格子 id + 第几个"写，读的时候按 id 找，找不到的（模组没装）丢掉、记一条警告，和没装模组的物品一样。

**D2 别的模组往格子里加东西。** 照 Curios 的物品标签 `curios:<格子>`，这里是 `Registrar::slot_items("curios:back", 判断)`。格子没登记时不算错，留着没用。
枪、背包、WarBorn 还在引擎里，它们的判断收在 `game::extra` 的 `old` 一处，按格子 id 问；哪个模组搬走，就把它那几行换成 `slot_items`。

**D3 引擎里找格子按 id。** `SlotTable::index("curios:back")` 返回 `Option`。枪的拔出收起、背包的 `Where::Back`、WarBorn 的穿戴都走它；`None` 就是没有这一格。鞘翅看 `SlotType::wings`，不认 id。

**D4 面板。** `modapi::client::side_panel::SidePanel`，坐标都相对界面左上角：
- `button(creative)` 按钮在哪，`area` 面板占的地方，`slot_at(k)` 格子在哪；
- `render`（格子和物品之前）、`render_slot_icon`、`render_over`（物品之后）、`tooltip`；
- `mouse_pressed` 返回 `Toggle`、`ToggleVisible(k)` 或不管；
- `item_lines` 是物品提示里加的几行（"栏位: 背饰"）。
开着面板时创造物品栏翻到生存那面、配方书收起来，这些是容器界面自己的事，留在引擎里。只支持一块面板：登记第二块启动失败，等真有两个模组要用再说。

**D5 打开面板的键。** 模组登记 G 键（类别 Curios）。`Screens` 加 `open_side_panel()`；面板开着时再按 G 关界面，经 `SidePanel::closes(key)` 问。

**D6 左上角的显示。** 用现有的 HUD 层（F1 隐藏界面、开着瞄准镜时不画，归引擎管）。`LocalPlayer` 补 `extra_slots()`、`position()`、`is_spectator()`、`level()`；`level()` 给 `ClientLevel`：时刻、出生点、地图的数据。`GuiGraphics` 补 `map`，照原版 `GuiGraphics.map` 画地图和玩家的箭头。

**D7 权威。** 摆放、藏起来仍走原来的 `UiAct`，由权威那边按同一张表判断能不能放；客户端只发格号。格号超出表的范围时不理。

## 和原来不一样的

- 面板最左边原来按一列算（-33），实际画了两列（-51），点最左那 18 像素的边框会把手上的东西丢出去。现在按真正画的宽度算。
- 左上角的显示从 y = 14 起，让开帧率那行字；原来没开帧率时是 4。
- 旧存档里的饰品读不出来（开发阶段允许）。

## 风险

- 联机的几个会话也在改 `crates/game` 的菜单。这里只动 `SlotRef::Curio`（改名 `Extra`）和它的几处判断，合回时冲突小。
