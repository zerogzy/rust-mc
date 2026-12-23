# Design

## Context

动机见 proposal.md。这里只写影响做法的现状。

- 模组接口在 `sim::hooks`：`ModDef { id, deps, init }`，`init` 拿到 `Registrar`，建好的 `Hooks` 以 `Arc` 放在 `Level.hooks` 里。事件用 `Registrar::on::<E>` 订阅，处理器是 `Fn + Send + Sync`，只读世界、交命令。
- `crates/modapi` 是模组唯一依赖的门面，依赖 `sim`、`world`、`glam`，不依赖 `client`、`gfx`。
- `crates/client` 只有可执行程序，没有库。场景测试是它里面的模块（`mod scenario_xxx;`），用 `cargo test -p client --bins <模块名>` 跑。
- 按键：`options.rs` 里 `enum Act`（封闭）、`static KEYS: &[KeyDef]`、`Options.keys: BTreeMap<Act, Bind>`，整份 `Options` 用 serde 读写 `options.json`。按键设置页在 `gui/menu/pages.rs`。
- HUD：`main.rs` 调 `Gui::hud`（快捷栏、物品名）和 `gui/vitals.rs` 的 `draw_meters`。`draw_meters` 一个函数里依次画：效果图标、心、饥饿条、几个老模块的叠加（农夫乐事、ParCool 体力）、氧气；玩家不会受伤时画完效果图标就返回。心和饥饿条共用一个随机数序列（抖动）。
- 容器界面是 `gui::screen::Screen`，`main.rs` 收到窗口事件以后直接调它的 `mouse_down`、`mouse_move`、`mouse_up`、`wheel`。Mouse Tweaks 的老移植写在 `gui/screen.rs` 里（`tweakable`、`mine`、`tweak_put`、`tweak_drag`、`tweak_wheel`、`wheel_result`、`push_to`、`give`，字段 `tweak`，测试 `mouse_tweaks`）；`wheel` 一进来先调 `tweak_wheel`，再轮到界面自己的滚动。
- 提示框：`gui/screen.rs` 的 `tooltip(gui, cv, lines, mx, my, item)`，只有文字行。
- GUI 贴图：`Gui::tex(name)` 按名字从资源索引和原版 jar 找，进 GUI 图集；模组 jar 用 `modjar::get()` 按命名空间读（`mod-registry` 做的）。
- 玩家每刻事件在 `camera.rs` 每刻里调 `crate::hooks::player_tick` 触发。
- 这是冲刺变更，`docs/冲刺.md` 的临时例外适用：范围只做试点用到的，其余记 `debt.md`；审查一轮；性能只对照一次；全量测试过了直接归档合回 main。

对照的原件：NeoForge 26.3（`reference/NeoForge-26.3/src/client/java/net/neoforged/neoforge/client/`）、原版 26.3（`reference/原版源码-26.3/net/minecraft/client/`）、AppleSkin `appleskin-neoforge-mc26.3-3.0.10.jar`（sha1 `1eaf890236c4d0815a3bd0933fd55174ff6249cd`）、Mouse Tweaks `MouseTweaks-neoforge-mc26.3-2.31.jar`（sha1 `de224d4e3c270b749345c3a6703b51336a3ce5d3`）。两个 jar 放在本 worktree 的 `run/mods/`，不进仓库。

## Goals / Non-Goals

**Goals:**

- 模组只依赖 `modapi` 就能注册按键、HUD 层、容器界面鼠标处理器、提示框组件、客户端每刻处理器。
- 接口的名字和语义照 NeoForge 26.3 和原版 26.3，将来兼容桥能把 Java 侧的同名接口接到这里。
- AppleSkin 和 Mouse Tweaks 照 26.3 的 jar 移植，全部走新接口，`crates/client` 里不留它们的专用代码。
- 每个场景有自动化测试；HUD 和提示框另有真实渲染的截图。

**Non-Goals（实施时逐条抄进 `debt.md`，冲刺后并进 `docs/待办.md`）：**

- 世界里的渲染扩展点（手、实体渲染层、方块实体渲染）：下一段的变更做。
- `VanillaGuiLayers` 其余的层（准星、快捷栏、护甲、氧气、经验条、聊天等）当锚点；`RenderGuiLayerEvent`、`RenderGuiEvent`。
- `ScreenEvent` 的其余子类（`Init`、`Render`、`Opening`、`Closing`、键盘事件、`MouseButtonPressed.Post` 等）；容器界面以外的界面触发鼠标事件。
- 客户端事件的优先级（NeoForge 的事件都有优先级；这里只按模组列表顺序）。
- 模组自己的界面和控件；模组配置界面和配置文件（两个试点的配置固定为默认值）。
- 按键的修饰键、冲突上下文（`KeyModifier`、`IKeyConflictContext`）、绑到鼠标键上的默认值。
- `ClientTickEvent.Pre`；标题画面和暂停时的客户端每刻（见 D7）。
- 提示框的 `RenderTooltipEvent.Pre`、`Color`、`Texture`；容器界面以外的物品提示框（聊天里的物品、JEI 列表）触发收集事件。
- 模组精灵的 `.mcmeta`（九宫格、平铺）：整张拉伸。
- AppleSkin 的 F3 调试信息、配置、联机同步（单进程里饱和度和消耗度直接读得到）。
- Mouse Tweaks 的配置界面、`IMTModGuiContainer3Ex` 这类给别的模组用的接口。
- `crates/client` 拆成库和可执行程序（见 D1）。
- 性能验收（`docs/冲刺.md` 临时例外第 3 条）。

## Decisions

### D1 客户端接口的类型放 `modapi::client`，注册的内容放在 `Registrar` 的扩展槽里

- `crates/sim/src/hooks/mod.rs` 只加四个和客户端无关的小东西：
  - `Registrar::ext::<T: Default + Send + Sync + 'static>() -> &mut T`：按类型存一份扩展数据，第一次用时建默认值；
  - `Hooks::ext::<T: 'static>() -> Option<&T>`：建好以后只读地取；
  - `Registrar::mod_id() -> &'static str`；
  - `Registrar::error(String)`：记一条注册错误，`build` 最后一起报（现有的 `errors`）。
- `crates/modapi/src/client.rs`（新文件）放全部客户端接口：`ClientContent`（扩展槽里存的那份数据）、扩展 trait `ClientRegistrar`（给 `Registrar` 实现）、`KeyMapping`、`GuiGraphics`、`LayerCtx`、`LocalPlayer`、`ContainerScreen`、鼠标事件、`GatherTooltip`、`ClientTooltipComponent`、`ClientTick`。只有类型、trait 和纯逻辑（层的插入顺序、重名检查），不碰窗口和显卡。
- `ClientRegistrar` 的方法（名字照 NeoForge 的注册事件）：

  | 方法 | 照的原件 |
  |---|---|
  | `register_key_mapping(KeyMapping) -> KeyMapping` | `RegisterKeyMappingsEvent.register` |
  | `register_layer_above(other, id, layer)`、`register_layer_below(other, id, layer)` | `RegisterGuiLayersEvent.registerAbove`、`registerBelow` |
  | `on_mouse_pressed(f)`、`on_mouse_released(f)`、`on_mouse_dragged(f)` | `ScreenEvent.MouseButtonPressed.Pre`、`MouseButtonReleased.Pre`、`MouseDragged.Pre` |
  | `on_mouse_scrolled(f)` | `ScreenEvent.MouseScrolled.Post` |
  | `on_gather_tooltip(f)` | `RenderTooltipEvent.GatherComponents` |
  | `on_client_tick(f)` | `ClientTickEvent.Post` |

- 处理器都是 `Fn + Send + Sync + 'static`（`Hooks` 在 `Arc` 里共享）。模组自己的状态放 `Arc<Mutex<…>>`，在 `init` 里建、被几个闭包共用，不用全局静态量：同一个测试进程里可以建多份互不相干的 `Hooks`。
- 顺序：模组按列表顺序初始化，同一个模组按调用先后，所以各处理器表按追加的顺序就是规格要的顺序。
- 客户端在启动、建好 `Hooks` 以后用 `hooks.ext::<ClientContent>()` 取；没有模组注册时取到空，走原来的路径。
- 为什么不走 `Registrar::on::<E>`：这些事件带着对客户端活数据的可变借用（界面、物品栏、画布），处理器不是"只读世界、交命令"那一套；放进 sim 的事件枚举会让 sim 认识客户端的类型。
- 为什么不把 `client` 拆成库：原来想拆，是为了让模组能依赖客户端的类型；类型放进 `modapi` 以后模组不需要依赖 `client`。拆库要动 136 个文件的可见性，冲刺里不做，记进 `debt.md`。
- 不分客户端、服务器两套初始化（NeoForge 的 `Dist`）：现在只有单进程，注册了客户端内容的模组在没有界面的测试里照样能建 `Hooks`，没人取就没人用。

### D2 画图接口 `GuiGraphics`

- `modapi::client::GuiGraphics`（trait，名字照 26.3 `GuiGraphicsExtractor` 的方法）：
  - `gui_width()`、`gui_height()`；
  - `blit(texture, x, y, u, v, width, height, texture_width, texture_height, color)`：贴图文件的一块；
  - `blit_sprite(sprite, x, y, width, height, color)`：GUI 精灵；
  - `text(str, x, y, color, shadow)`、`text_width(str)`；
  - `fill(x0, y0, x1, y1, color)`。
- 坐标是界面缩放后的像素，整数；颜色是 ARGB（照原版 `ARGB`），透明度乘进去。
- 名字都是完整 id。贴图 `ns:path` 对应 jar 里的 `assets/<ns>/<path>`（例如 `appleskin:textures/icons.png`）；精灵 `ns:path` 对应 `assets/<ns>/textures/gui/sprites/<path>.png`。`minecraft` 走 `Gui::tex` 现在的路径，别的命名空间用 `modjar::get()` 读出来、解码、放进 GUI 图集，按名字缓存。找不到时不画，同一个名字只警告一次。
- 客户端的实现放新文件 `crates/client/src/gui/modgfx.rs`：包着 `&mut Gui` 和 `&mut Canvas`。
- 测试用的实现 `modtest::client::Recorded`：把每次调用按顺序记下来（种类、名字、位置、u/v、宽高、颜色），`text_width` 按每个字符 6 像素算。AppleSkin 的场景测试用它，不需要窗口和显卡。

### D3 按键

- `modapi::client::KeyMapping`：`KeyMapping::new(name, default_key, category)`。`default_key` 是 26.3 `InputConstants` 的键码，`-1` 是不绑。26.3 的键码不是 GLFW 的，是 USB HID 的用法码（和 SDL 的扫描码一样）：原版 `Options.java` 里 `key.forward` 是 26（W）、`key.inventory` 是 8（E）、`key.jump` 是 44（空格）、`key.sneak` 是 225（左 Shift）、`key.sprint` 是 224（左 Ctrl）、`key.hotbar.1` 是 30；Carry On 的 jar 里默认键也是 225。`category` 是一个 id（照 `KeyMapping.Category`，原版的是 `minecraft:movement` 这类），标题的语言键是 `key.category.<命名空间>.<路径>`（`Identifier.toLanguageKey("key.category")`）。里面是 `Arc`，带"记着的点击数"和"是不是按着"两个原子量；`register_key_mapping` 把它记进 `ClientContent` 并原样还给模组，模组留着这个句柄调 `consume_click()`、`is_down()`。
- 26.3 键码到 `Bind` 的对照表放新文件 `crates/client/src/modkeys.rs`（照 USB HID 键盘页的用法码：字母 4～29、数字 30～39、回车 40、Esc 41、退格 42、Tab 43、空格 44、F1～F12 是 58～69、方向键 79～82、左右 Ctrl / Shift / Alt 是 224～230 等；用原版 `Options.java` 的默认键逐个核对）；表里没有的键码当成不绑，警告含按键名字。
- `Options` 加一个字段 `mod_keys: BTreeMap<String, Bind>`（`#[serde(default)]`，旧文件能读），键是按键名字。启动时模组注册完以后：有记录的用记录，没有的用默认键；保存时只写已注册的名字（照原版 `Options` 只遍历 `keyMappings`）。
- 按键设置页：内置按键后面按分类列出模组按键，分类标题和按键名走语言文件（模组 jar 里的 `lang`），找不到时显示语言键。改绑走现有的流程，目标从 `Act` 扩成"内置的 `Act` 或模组按键的名字"。
- 记点击（照 `KeyboardHandler.keyPress`）：`main.rs` 处理键盘事件时，没有界面开着、不是长按重复，每个绑在这个键上的模组按键点击数加一、标成按着；松开时标成没按着。打开界面时所有模组按键标成没按着（照 `Minecraft.setScreen` 里的 `KeyMapping.releaseAll`）。
- 两个按键同名：`register_key_mapping` 里查出来，用 `Registrar::error` 报。

### D4 HUD 层

- 层的顺序表在 `ClientContent` 里，初始是 `minecraft:player_health`、`minecraft:food_level` 两项；`register_layer_above` 插在参照的后一位，`register_layer_below` 插在参照所在的位置（照 `RegisterGuiLayersEvent.register` 的 `index` 和 `index + 1`）。参照找不到、id 重复，用 `Registrar::error` 报，报错含那个名字。
- `gui/vitals.rs` 的 `draw_meters` 拆成四段：前段（效果图标）、血条、饥饿条、后段（老模块的叠加、氧气）。新的入口按顺序表走：轮到 `minecraft:player_health` 画血条，轮到 `minecraft:food_level` 画饥饿条，轮到模组的层就调它；前段在最前、后段在最后，位置不变。血条和饥饿条共用的随机数序列拆开以后要和现在逐次一致（现有的血条、饥饿条测试不改、照样通过）。
- 左右高度（照 `Hud.leftHeight`、`rightHeight`，`reference/NeoForge-26.3/patches/net/minecraft/client/gui/Hud.java.patch`）：每帧从 39 开始；血条画完 `left += (行数 − 1) × 行高 + 10`；饥饿条画完 `right += 10`；玩家不会受伤时两条都不画、都不加。原版的血条和饥饿条自己的位置不跟着这两个数走（现在没有东西会在它们之前改高度）。
- `LayerCtx`：`partial_tick`、`gui_ticks`（界面的刻数，照 `Gui.getGuiTicks`，就是 `draw_meters` 现在用的 `meters.tick`）、`player: &dyn LocalPlayer`、`left_height`、`right_height`。
- 隐藏界面时整个入口不调（现状就是不画 HUD）。旁观模式照现状。
- 没有模组注册层时，顺序表只有两项原版的，画出来和现在逐个绘制调用一样。

### D5 容器界面的鼠标事件和容器界面接口

- 触发点在 `main.rs` 把窗口事件交给 `Screen` 的地方（现在直接调 `sc.mouse_down` 等的那几行）：
  - 按下：先触发按下事件；没取消才调 `sc.mouse_down`。
  - 松开：先触发松开事件；没取消才调 `sc.mouse_up`。
  - 移动：有鼠标键按着时先触发拖动事件（键是最早按下、还没松开的那个，照 `MouseHandler` 的 `activeButton`）；没取消才调 `sc.mouse_move`。没有键按着时不触发，直接调 `sc.mouse_move`。
  - 滚轮：`sc.wheel` 改成返回"用掉了没有"（照 `Screen.mouseScrolled` 的返回值：面板、切石机配方列表、创造模式物品网格滚动了算用掉）；没用掉才触发滚轮事件。
- 事件：`MouseButtonEvent { x, y, button, shift }` 加 `cancel()`（照 `ICancellableEvent.setCanceled`）。`button` 照 26.3 的 `MouseButtonInfo`：1 左、2 中、3 右（26.3 不是 GLFW 的 0、1、2；原版 `AbstractContainerScreen` 里 `event.button() == 1` 是左键、`== 3` 是右键）。`click_slot` 的键是另一套编号，照 `AbstractContainerMenu.clicked` 的 `buttonNum`（0 左、1 右），原版用 `getContainerClickButton` 从前一套换过来；`MouseScrollEvent { x, y, scroll_y, shift }`。处理器的第二个参数是 `&mut dyn ContainerScreen`。
- `ContainerScreen`（trait，照 `AbstractContainerScreen`、`AbstractContainerMenu`、`Slot`，方法是 Mouse Tweaks 的 `IGuiScreenHandler` 用到的那些）：`slot_count()`、`slot_under_mouse(x, y)`、`stack(slot)`、`carried()`、`max_stack_size(slot, stack)`、`may_place(slot, stack)`、`is_player_inventory(slot)`、`is_crafting_output(slot)`、`is_ignored(slot)`、`click_slot(slot, button, shift)`、`disable_rmb_dragging()`。
- 客户端的实现放新文件 `crates/client/src/gui/modscreen.rs`：包着 `&mut Screen`、`&mut Inventory` 和点击要用的其余东西。`click_slot` 走玩家点一格时的同一段代码（原版 `slotClicked(slot, index, button, PICKUP 或 QUICK_MOVE)`），不经过拖动的状态机；`Screen` 里要把"点一格"从 `mouse_down` / `mouse_up` 里提出来单独成一个方法，两边共用。
- 只有 `Screen`（带格子的界面）触发；标题、暂停、设置这些界面不触发。JEI 面板、饰品栏这些盖在容器界面上的老模块，照现状先拿走它们自己的点击（`main.rs` 里 `mine` 为真时不交给 `Screen`，也不触发事件）。
- 行为变化（照 NeoForge 的 `Post` 语义）：界面自己能滚的地方，滚轮先归界面，手势拿不到。以前是手势先拿。

### D6 提示框组件

- `GatherTooltip { stack, shift, components }`，处理器用 `ev.add(Box<dyn ClientTooltipComponent>)` 在文字行后面追加。`ClientTooltipComponent`（trait，照原版同名接口）：`height()`、`width(&dyn GuiGraphics)`、`render(&mut dyn GuiGraphics, x, y)`。原版分"数据"（`TooltipComponent`）和"客户端组件"两层、中间用工厂转换；这里合成一层，工厂注册事件（`RegisterClientTooltipComponentFactoriesEvent`）不做。
- 排版照原版 `GuiGraphicsExtractor` 画提示框的算法和 `ClientTextTooltip`：每行文字高 10；总高是各项的高相加，只有一项时减 2；第一项后面多空 2；宽取各项最宽的。`gui/screen.rs` 的 `tooltip` 加一个组件列表参数，文字行和组件按同一套规则排，没有组件时结果和现在逐像素一样。
- `Screen` 画物品提示框的地方（鼠标指着格子里的物品）触发收集事件；别处的提示框不触发。

### D7 客户端每刻事件

- `crates/client/src/hooks.rs` 加 `client_tick`，在 `camera.rs` 每刻里紧跟 `player_tick` 后面调；处理器拿到 `ClientTick { player: &dyn LocalPlayer }`。
- 和 NeoForge 不一样的地方（记 `debt.md`）：NeoForge 在 `Minecraft.tick` 里触发，标题画面和暂停时也触发；这里只在世界走刻时触发。对 AppleSkin 的影响：暂停时闪烁不走（暂停菜单盖着，看不出来）。

### D8 只读的玩家数据 `LocalPlayer`

- trait，方法照原版 `Player`、`FoodData` 的名字：`food_level()`、`saturation()`、`exhaustion()`、`health()`、`max_health()`、`absorption()`、`main_hand()`、`off_hand()`（返回 `Option<Stack>`）、`can_hurt()`（照 `gameMode.canHurtPlayer`，就是现在的 `Player::mortal`）、`has_effect(Effect)`、`can_eat(always)`（照 `Player.canEat`）、`peaceful()`、`natural_regeneration()`。AppleSkin 的字节码还用到别的只读数据时照这个样子补。
- 客户端的实现包着 `&Player` 和 `&Inventory`，放 `crates/client/src/hooks.rs`。不拷贝、不分配。
- 食物的数据用 `modapi` 重新导出的 `sim::vitals::food(item)`（营养、饱和度系数、能不能一直吃）。

### D9 试点 AppleSkin（`mods/appleskin`）

- 照 jar 的字节码逐个类移植：`squeek.appleskin.client.HUDOverlayHandler`（含内部类 `Overlay` 及四个子类、`HeldFoodCache`）、`TooltipOverlayHandler`（含 `FoodTooltip`、`FoodTooltipRenderer`）、`squeek.appleskin.helpers.FoodHelper`、`squeek.appleskin.util.IntPoint`、`ModConfig` 的默认值。用 JDK 17 的 `javap -c -p -classpath <jar> <类名>` 读，只读不执行；反汇编结果不进仓库。每个 Rust 文件头写来源（CLAUDE.md「参考代码」的格式）。
- 配置固定为默认值：8 个开关全开，`maxHudOverlayFlashAlpha` 0.65，写成常量并注明来源。
- 状态（闪烁、手上食物的缓存、图标抖动的偏移）放一个 `Arc<Mutex<State>>`，每刻处理器和六个层共用。
- 资源从 jar 读：`r.resources_from_jar("3.0.10+mc26.3")`；贴图 `appleskin:textures/icons.png`、精灵 `appleskin:tooltip_hunger_outline`、语言文件。jar 不在时照 `mod-resources` 的规矩照常启动，层画不出贴图、各警告一次。
- **规格里的数字是照字节码算的。实施时发现规格和 jar 的实际行为对不上，以 jar 为准：先改规格（单独提交），在 `review.md` 记一笔，再写代码。**

### D10 试点 Mouse Tweaks（`mods/mousetweaks`）

- 照 jar 的字节码移植 `yalter.mousetweaks.Main`（`onMouseClicked`、`onMouseReleased`、`onMouseDrag`、`onMouseScrolled` 和它们用的辅助方法）、`handlers.GuiContainerHandler`（对应这里的 `ContainerScreen` 实现）、`Config` 的默认值（四种手势全开，滚轮方向和查找顺序取默认）。`gui/screen.rs` 里现有的老移植是照 1.21.1 的源码写的，可以对着看，但以 26.3 的 jar 为准；两边不一样的地方在代码里写注释。
- 模组的状态（上一格、这次拖动能不能做手势等）放 `Arc<Mutex<State>>`。
- 老写法从 `gui/screen.rs` 整块删掉（上面列的函数、字段 `tweak`、测试 `mouse_tweaks`），`Screen::wheel` 里不再调 `tweak_wheel`。删和加在同一组里完成：这一组要么整组做完，要么整组不做（见 tasks.md 开头的砍线）。
- Mouse Tweaks 没有资源要读，jar 只是移植时对照用；放进 `run/mods/` 是为了展示"原 jar 在 mods 目录里"。

### D11 模组列表

`crates/modlist` 的 `ALL` 在后面加 `&appleskin::MOD`、`&mousetweaks::MOD`。两个模组都没有依赖。

### D12 测试手段

- 纯逻辑（注册、层的顺序、报错、处理器先后）：`crates/modapi/tests/scenario_client_extensions.rs`，测试模组定义在测试文件里，用 `sim::hooks::build` 建，不需要客户端。
- 要客户端真实状态的（按键设置和保存、记点击、HUD 层的调用、画图接口、鼠标事件、容器界面接口、提示框排版、每刻事件）：`crates/client/src/scenario_client_extensions.rs`（`#[cfg(test)]` 模块），用 `testkit` 建界面和玩家；设置文件写到 `rmc-test-` 开头的临时目录；画图接口的场景要的测试 jar 在临时目录里用 `zip` 现场拼。测试模组不注册方块，每个测试自己建一份 `Hooks`。
- AppleSkin：`mods/appleskin/tests/scenario_appleskin.rs`，用 `modtest::client::Recorded` 和一个假的 `LocalPlayer`，不读本机文件，CI 上能跑。"图标图从 jar 读到"要读 `run/mods/` 的 jar，放 `crates/client/src/scenario_appleskin.rs`，并加进 `tools/ci/test.ps1` 的本机清单；jar 不在时测试失败，不许静默跳过。
- Mouse Tweaks：手势的结果取决于真实的点格子逻辑，场景测试放 `crates/client/src/scenario_mousetweaks.rs`，模组列表给 `[mousetweaks]`（"不装时"的场景给 `[incontrol]`），用合成的鼠标事件走 D5 的分发函数。为了能在测试里调，D5 的分发从 `main.rs` 的事件处理里提成一个不依赖窗口的函数。
- 两个模组"在模组列表里"：`crates/modlist/tests/scenario_mod_loading.rs` 同一个文件里加（只加测试，不改现行规格）。
- 端到端（release 客户端 `--offscreen`，带 `--preset 上次`）：加测试视图 `--ui-test appleskin:hud`（生存、饥饿 14、饱和度 5、消耗度 2、血量 10、主手面包）和 `--ui-test appleskin:tooltip`（开物品栏，鼠标指着面包）；`tools/` 里写一个截图检查脚本，检查饥饿条那一行有饱和度外框的黄色像素、提示框里有图标，拿不准时非 0 退出。Mouse Tweaks 和按键不做截图，靠场景测试。

### D13 `docs/总纲/计划.md` 第 10 节的路线

「路线」那一段的第 3、4、5 步改成下面这样（用户 2026-12-24 定的拆法和顺序），其余不动；「进度」里"模组接口"那一条补一句冲刺的事和 `docs/冲刺.md` 的位置。

```
  3. 客户端和内容的其余扩展点，拆成几个变更，两条线并行（2026-12-24 到 12-26 是三天冲刺，范围和临时例外见 `docs/冲刺.md`）：
     - 客户端线：界面这一半（按键、HUD 层、容器界面鼠标事件、提示框组件、客户端每刻，`mod-client-ui`，试点 AppleSkin 和 Mouse Tweaks）；世界里的渲染这一半（手、实体渲染层等，试点 Carry On）。客户端接口的类型放 `crates/modapi` 的 `client` 模块，`crates/client` 先不拆成库和可执行程序。
     - sim 线：物品行为、方块实体和带格子的界面（`mod-item-blockentity`），再往后是试点要用到的其余注册表和模组生物。
     - 和原版、NeoForge、InControl 原件对齐（`vanilla-parity`）。
  4. 兼容桥第 2 层：内嵌 JVM 跑模组的 Java 代码，用窗户的原 jar 和手工移植版对照验证；渲染扩展点做完就开始，和第 5 步并行；
  5. 每个变更迁一个老模块，迁完删掉 `Kind` 里对应的成员和 `match`。实在迁不动的，在文档里标明范围，注明"遗留写法，别照抄，用新接口"。
```

### D14 和 sim 线同时改的文件

两条线都会动 `crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/modlist/src/lib.rs`、`crates/client/src/main.rs`、`crates/client/src/gui/screen.rs`、`docs/总纲/计划.md`。本变更在前四个文件里只加最少的几行（扩展槽四个方法、`pub mod client;`、列表加两项、分发函数的调用），其余都放新文件。`gui/screen.rs` 冲突的可能最大：sim 线改箱子界面的排数和标题，本变更改提示框、提出"点一格"、删手势代码；合并时两边的改动都留着，删掉的手势代码照样删。谁后合回 main 谁在 merge 时解决冲突，解决完重跑受影响 crate 的单项测试再跑全量。计划第 10 节的路线由本变更改，sim 线不改那一段。

## Risks / Trade-offs

- [`main.rs` 七千多行，鼠标分发和 JEI、饰品栏的拦截缠在一起] → 分发提成一个函数，只在原来调 `sc.mouse_*` 的地方换成调它；老模块的拦截保持在它前面，不动。
- [把 Mouse Tweaks 从界面里搬出来可能改坏现有的拖放] → 放在最后一组，整组可砍；现有的界面测试不改、照样要通过；手势的每个场景有测试。
- [拆 `draw_meters` 可能改变抖动的随机序列] → 现有血条、饥饿条测试原样通过；加一个测试比较"没有模组层时"拆之前和拆之后的绘制调用序列。
- [规格里 AppleSkin 的数字算错] → D9 的"以 jar 为准"；先改规格再写代码。
- [GUI 图集放不下模组的 256×256 贴图] → 第 3 组第一件事就是把 `icons.png` 放进去试；放不下时给模组贴图单开一页，或者停下报告。
- [HUD 每帧多几次 `dyn` 调用和一次锁] → 层数是个位数；收尾和 main 对照一次，慢 1.5 倍以上才处理。
- [两条线改同一批文件] → D14。
- [时间不够] → tasks.md 开头的砍线：2026-12-24 14:00 第 8 组还没开始就整组不做，老写法留在 `gui/screen.rs` 里，行为和现在一样。

## Migration Plan

- 存档不动。`options.json` 多一个 `mod_keys` 字段，旧文件能读；旧程序读新文件时这个字段被忽略（serde 默认不拒绝多余字段，实施时确认）。
- 回退：整个变更是 main 上的一个合并提交，回退它即可；Mouse Tweaks 的老写法随回退回来。
