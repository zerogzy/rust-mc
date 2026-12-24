# mod-client-ui 欠下的

冲刺期间（`docs/冲刺.md`）的变更，归档后并进 `docs/待办.md`。每条写现在是什么样、以后要做什么。

## design.md 的 Non-Goals

- 世界里的渲染扩展点（手、实体渲染层、方块实体渲染）：现在没有；下一段的变更（试点 Carry On）做。
- `VanillaGuiLayers` 其余的层（准星、快捷栏、护甲、氧气、经验条、聊天等）当锚点，`RenderGuiLayerEvent`、`RenderGuiEvent`：现在只有血条、饥饿条一带的层能当参照；以后按要用的模组补。
- `ScreenEvent` 的其余子类（`Init`、`Render`、`Opening`、`Closing`、键盘事件、`MouseButtonPressed.Post` 等），容器界面以外的界面触发鼠标事件：现在只有容器界面的按下、松开、拖动（Pre）和滚轮（Post）；以后按要用的模组补。
- 客户端事件的优先级：现在同一种处理器只按模组列表顺序、同一模组按注册先后调；NeoForge 有 `EventPriority`，以后兼容桥要用时补。
- 模组自己的界面和控件、模组配置界面和配置文件：两个试点的配置固定为默认值（`mods/appleskin/src/config.rs`、`mods/mousetweaks/src/config.rs`）；以后做模组配置时改成读配置文件。
- 按键的修饰键、冲突上下文（`KeyModifier`、`IKeyConflictContext`）、绑到鼠标键上的默认值：现在模组按键只有键盘键、没有修饰键；以后按要用的模组补。
- `ClientTickEvent.Pre`，标题画面和暂停时的客户端每刻（D7）：现在只在世界里、每刻 `player_tick` 之后调一次 Post；以后要用时补。
- 提示框的 `RenderTooltipEvent.Pre`、`Color`、`Texture`，容器界面以外的物品提示框（聊天里的物品、JEI 列表）触发收集事件：现在只有容器界面里指着格子里的物品时收集组件；以后补。
- 模组精灵的 `.mcmeta`（九宫格、平铺）：现在整张拉伸；以后按 `.mcmeta` 画。
- AppleSkin 的 F3 调试信息、配置、联机同步：都没有（单进程直接读饱和度和消耗度）；做联机时补同步。
- Mouse Tweaks 的配置界面、`IMTModGuiContainer3Ex` 这类给别的模组用的接口：没有；以后有模组要用时补。
- `crates/client` 拆成库和可执行程序（D1）：没拆，客户端接口的类型都在 `modapi::client`；以后兼容桥需要时再拆。
- 性能验收（`docs/冲刺.md` 临时例外第 3 条）：只在收尾和记录比了一次（见 `bench.md`），没做同一次开机里交替跑的对照；冲刺后补。

## D7 写的和 NeoForge 不一样的地方

- 客户端每刻只在世界里跑、在 `player_tick` 之后；NeoForge 的 `ClientTickEvent.Post` 在标题画面、暂停时也触发。

## 实施中发现、没做的

- AppleSkin 血量预览的条件里，和平难度、自然回血按固定值算（本项目没有难度和 `naturalRegeneration` 规则的读法）；以后有了难度和游戏规则时照原件读。
- AppleSkin：本项目没有凋零效果，血量预览当作没有凋零；没有极限模式的心、没有骑乘时的血条（坐骑血条代替饥饿条时原件不画饥饿叠加）；以后有了这些再照原件补。
- AppleSkin 食物提示框超过 10 个图标时的 "x<n>" 文字，原件缩到 0.75 倍；画图接口没有缩放，按原大画在 (x+1, y+1)。原版食物都到不了 10 个图标；以后 `GuiGraphics` 加缩放（`pose().scale`）时改回。
- 模组 jar 里 lang 文件的按键名：按键设置页现在显示按键的翻译键（模组的 lang 没读进按键名）；以后把模组 jar 的 `assets/<命名空间>/lang/*.json` 并进翻译表。
- Mouse Tweaks 的 `isCraftingOutput`：原件认 `ResultSlot`、`FurnaceResultSlot`、`MerchantResultSlot`；这里的 `SlotRef` 只有 `Result`（合成结果）一种。熔炉、村民的结果格在本项目里怎么表示要先查清楚，再补进 `ModScreen::is_crafting_output`。
- Mouse Tweaks 的状态在界面换了时不清（原件 `updateScreen`）：`ContainerScreen` 没有界面身份。现在按下时照原件重设、容器界面关着时客户端清掉拖动键；关界面时还按着键、下次开界面先拖的极少情况下，左键手势可能沿用上次的"能拖"。以后 `ScreenEvent.Opening`/`Closing` 做了以后照原件清。
- Mouse Tweaks 的 `otherInventoryIsAbove` 比的是格子的 y；`ContainerScreen` 没有格子位置，这里恒为假，只影响默认不用的 `INVENTORY_POSITION_AWARE` 两种滚轮方向设置。
- 滚轮的先后（D5）：原件是 `MouseScrolled.Post`，界面先滚；这里界面用掉了滚动（面板、切石机列表、创造网格）就不发给模组。和原件一致，但老写法是手势优先，在创造模式物品页的快捷栏格子上滚动现在先滚网格。
- `Gui::mod_sprite` 每次调用都拼贴图名（`format!`），AppleSkin 画原版精灵时 HUD 每帧有几次小分配；以后按精灵名缓存。
- `options.json` 的 `mod_keys` 里有坏的值（不是键名）时，和别的坏字段一样整份设置改用默认、原文件改名为 `options.json.damaged`；以后考虑逐项跳过坏的模组按键。

## 砍掉的组

没有：第 8、9 组都在砍线（14:00、15:00）之前做完提交。

## 没采纳的审查意见

冲刺期间不派审查子代理，没有审查意见；自查（review.md 10.2）查出的两条不属于三类问题的记在上面。
