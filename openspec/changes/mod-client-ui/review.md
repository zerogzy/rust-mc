# mod-client-ui 自查记录

冲刺期间不派审查子代理（docs/冲刺.md），每组做完自查一次记在这里。只修三类问题（会崩或卡死、会坏存档或丢数据、展示时看得出来），其余记 debt.md。

## 10.1 场景对照表

三份规格共 84 个场景（`openspec show mod-client-ui --json --deltas-only` 数的），每个都有测试；两个场景由两个测试各管一半
（"没有模组注册时只有原版的"：层顺序在 modapi、按键设置页条目数在 client；"重名"：注册时报错在 modapi、按键设置页在 client），表里共 86 行。
没有砍掉的组（第 8、9 组都在砍线前做完）。"图标图从 jar 读到"读 `run/mods/` 的 jar，在 `tools/ci/test.ps1` 的本机清单里；
HUD 和提示框另有端到端截图（10.6）。

| 能力 | 需求 | 场景 | 测试文件 | 测试 |
|---|---|---|---|---|
| appleskin | AppleSkin 在模组列表里 | 列表里有 AppleSkin | `crates/modlist/tests/scenario_mod_loading.rs` | `list_has_appleskin` |
| appleskin | AppleSkin 在模组列表里 | 图标图从 jar 读到 | `crates/client/src/scenario_appleskin.rs` | `icons_from_jar` |
| appleskin | AppleSkin 的 HUD 层 | 层的顺序 | `mods/appleskin/tests/scenario_appleskin.rs` | `hud_layer_order` |
| appleskin | HUD 叠加的显示条件 | 创造模式不画 | `mods/appleskin/tests/scenario_appleskin.rs` | `overlay_creative_not_drawn` |
| appleskin | HUD 叠加的显示条件 | 生存模式画 | `mods/appleskin/tests/scenario_appleskin.rs` | `overlay_survival_drawn` |
| appleskin | 饱和度外框 | 饱和度 5.0 | `mods/appleskin/tests/scenario_appleskin.rs` | `saturation_5` |
| appleskin | 饱和度外框 | 饱和度 0 | `mods/appleskin/tests/scenario_appleskin.rs` | `saturation_0` |
| appleskin | 饱和度外框 | 饱和度 1.0 | `mods/appleskin/tests/scenario_appleskin.rs` | `saturation_1` |
| appleskin | 消耗度进度条 | 消耗度 2.0 | `mods/appleskin/tests/scenario_appleskin.rs` | `exhaustion_2` |
| appleskin | 消耗度进度条 | 消耗度超过上限 | `mods/appleskin/tests/scenario_appleskin.rs` | `exhaustion_over_max` |
| appleskin | 闪烁 | 一个周期里的几个点 | `mods/appleskin/tests/scenario_appleskin.rs` | `flash_cycle` |
| appleskin | 闪烁 | 没拿食物时清零 | `mods/appleskin/tests/scenario_appleskin.rs` | `flash_reset_without_food` |
| appleskin | 手上食物的饥饿和饱和度预览 | 饥饿值 14 拿着面包 | `mods/appleskin/tests/scenario_appleskin.rs` | `preview_hunger_14_bread` |
| appleskin | 手上食物的饥饿和饱和度预览 | 吃饱了不预览 | `mods/appleskin/tests/scenario_appleskin.rs` | `preview_full_not_drawn` |
| appleskin | 手上食物的饥饿和饱和度预览 | 随时能吃的食物 | `mods/appleskin/tests/scenario_appleskin.rs` | `preview_always_edible` |
| appleskin | 手上食物的饥饿和饱和度预览 | 主手不是食物时看副手 | `mods/appleskin/tests/scenario_appleskin.rs` | `preview_off_hand` |
| appleskin | 手上食物的饥饿和饱和度预览 | 带有害效果的食物 | `mods/appleskin/tests/scenario_appleskin.rs` | `preview_harmful_food` |
| appleskin | 血量预览 | 饥饿值 13 拿着面包 | `mods/appleskin/tests/scenario_appleskin.rs` | `health_preview_hunger_13_bread` |
| appleskin | 血量预览 | 吃完到不了 18 不预览 | `mods/appleskin/tests/scenario_appleskin.rs` | `health_preview_below_18_not_drawn` |
| appleskin | 血量预览 | 饥饿值已经 18 不预览 | `mods/appleskin/tests/scenario_appleskin.rs` | `health_preview_already_18_not_drawn` |
| appleskin | 血量预览 | 没受伤不预览 | `mods/appleskin/tests/scenario_appleskin.rs` | `health_preview_not_hurt_not_drawn` |
| appleskin | 食物提示框 | 面包 | `mods/appleskin/tests/scenario_appleskin.rs` | `tooltip_bread` |
| appleskin | 食物提示框 | 苹果 | `mods/appleskin/tests/scenario_appleskin.rs` | `tooltip_apple` |
| appleskin | 食物提示框 | 不是食物 | `mods/appleskin/tests/scenario_appleskin.rs` | `tooltip_not_food` |
| appleskin | 食物提示框 | 不用按 Shift | `mods/appleskin/tests/scenario_appleskin.rs` | `tooltip_without_shift` |
| client-extensions | 模组在初始化时注册客户端内容 | 注册的内容查得到 | `crates/modapi/tests/scenario_client_extensions.rs` | `registered_content_is_found` |
| client-extensions | 模组在初始化时注册客户端内容 | 处理器的先后 | `crates/modapi/tests/scenario_client_extensions.rs` | `handler_order` |
| client-extensions | 模组在初始化时注册客户端内容 | 没有模组注册时只有原版的（层顺序） | `crates/modapi/tests/scenario_client_extensions.rs` | `only_vanilla_without_mods` |
| client-extensions | 模组在初始化时注册客户端内容 | 没有模组注册时只有原版的（按键设置页的条目数） | `crates/client/src/scenario_client_extensions.rs` | `vanilla_only_keybinds_count` |
| client-extensions | 模组注册按键 | 出现在按键设置里 | `crates/client/src/scenario_client_extensions.rs` | `mod_key_in_keybinds_page` |
| client-extensions | 模组注册按键 | 改绑以后保存读回 | `crates/client/src/scenario_client_extensions.rs` | `mod_key_rebind_save_reload` |
| client-extensions | 模组注册按键 | 旧设置文件能读 | `crates/client/src/scenario_client_extensions.rs` | `mod_key_old_options_file` |
| client-extensions | 模组注册按键 | 没注册的名字不写回 | `crates/client/src/scenario_client_extensions.rs` | `mod_key_unregistered_not_written` |
| client-extensions | 模组注册按键 | 默认键不认识 | `crates/client/src/scenario_client_extensions.rs` | `mod_key_unknown_default` |
| client-extensions | 模组注册按键 | 重名（注册时报错） | `crates/modapi/tests/scenario_client_extensions.rs` | `key_duplicate_name` |
| client-extensions | 模组注册按键 | 重名（客户端） | `crates/client/src/scenario_client_extensions.rs` | `mod_key_duplicate_name` |
| client-extensions | 查询按键有没有按下 | 按一次消费一次 | `crates/client/src/scenario_client_extensions.rs` | `consume_click_once` |
| client-extensions | 查询按键有没有按下 | 一刻之内按了两次 | `crates/client/src/scenario_client_extensions.rs` | `consume_click_twice_in_one_tick` |
| client-extensions | 查询按键有没有按下 | 界面开着不记 | `crates/client/src/scenario_client_extensions.rs` | `no_click_while_screen_open` |
| client-extensions | 查询按键有没有按下 | 按着 | `crates/client/src/scenario_client_extensions.rs` | `is_down_while_held` |
| client-extensions | 模组注册 HUD 层 | 插入位置 | `crates/modapi/tests/scenario_client_extensions.rs` | `layer_insert_position` |
| client-extensions | 模组注册 HUD 层 | 参照模组自己的层 | `crates/modapi/tests/scenario_client_extensions.rs` | `layer_relative_to_own_layer` |
| client-extensions | 模组注册 HUD 层 | 不能当参照的原版层 | `crates/modapi/tests/scenario_client_extensions.rs` | `layer_bad_vanilla_reference` |
| client-extensions | 模组注册 HUD 层 | 层的 id 重复 | `crates/modapi/tests/scenario_client_extensions.rs` | `layer_duplicate_id` |
| client-extensions | HUD 层的调用 | 画在饥饿条上面 | `crates/client/src/scenario_client_extensions.rs` | `layer_above_food_level` |
| client-extensions | HUD 层的调用 | 画在血条下面 | `crates/client/src/scenario_client_extensions.rs` | `layer_below_player_health` |
| client-extensions | HUD 层的调用 | 隐藏界面时不调用 | `crates/client/src/scenario_client_extensions.rs` | `layer_not_called_when_hidden` |
| client-extensions | HUD 层的调用 | 创造模式照样调用 | `crates/client/src/scenario_client_extensions.rs` | `layer_called_in_creative` |
| client-extensions | HUD 层的调用 | 层拿到的高度 | `crates/client/src/scenario_client_extensions.rs` | `layer_heights` |
| client-extensions | HUD 层的调用 | 创造模式高度不加 | `crates/client/src/scenario_client_extensions.rs` | `creative_heights_unchanged` |
| client-extensions | 画图接口 | 模组贴图的一块 | `crates/client/src/scenario_client_extensions.rs` | `draw_mod_texture_region` |
| client-extensions | 画图接口 | 原版精灵 | `crates/client/src/scenario_client_extensions.rs` | `draw_vanilla_sprite` |
| client-extensions | 画图接口 | 找不到的贴图 | `crates/client/src/scenario_client_extensions.rs` | `missing_texture_warns_once` |
| client-extensions | 画图接口 | 文字宽度 | `crates/client/src/scenario_client_extensions.rs` | `text_width_matches_drawn` |
| client-extensions | 容器界面的鼠标事件 | 按下先到模组 | `crates/client/src/scenario_client_extensions.rs` | `mouse_press_reaches_mod_first` |
| client-extensions | 容器界面的鼠标事件 | 取消以后界面不处理 | `crates/client/src/scenario_client_extensions.rs` | `mouse_press_cancelled` |
| client-extensions | 容器界面的鼠标事件 | 拖动 | `crates/client/src/scenario_client_extensions.rs` | `mouse_drag_event` |
| client-extensions | 容器界面的鼠标事件 | 界面用掉的滚轮不触发 | `crates/client/src/scenario_client_extensions.rs` | `wheel_used_by_screen_not_fired` |
| client-extensions | 容器界面的鼠标事件 | 界面没用掉的滚轮触发 | `crates/client/src/scenario_client_extensions.rs` | `wheel_not_used_by_screen_fired` |
| client-extensions | 容器界面的鼠标事件 | 别的界面不触发 | `crates/client/src/scenario_client_extensions.rs` | `pause_menu_not_fired` |
| client-extensions | 容器界面接口 | 点一格等于鼠标点 | `crates/client/src/scenario_client_extensions.rs` | `container_click_slot_like_mouse` |
| client-extensions | 容器界面接口 | 按着 Shift 点一格 | `crates/client/src/scenario_client_extensions.rs` | `container_shift_click_slot` |
| client-extensions | 容器界面接口 | 查格子的种类 | `crates/client/src/scenario_client_extensions.rs` | `container_slot_kinds` |
| client-extensions | 容器界面接口 | 位置下面是哪一格 | `crates/client/src/scenario_client_extensions.rs` | `container_slot_under_mouse` |
| client-extensions | 容器界面接口 | 创造模式的物品网格不该碰 | `crates/client/src/scenario_client_extensions.rs` | `container_creative_grid_ignored` |
| client-extensions | 提示框组件 | 追加一个组件 | `crates/client/src/scenario_client_extensions.rs` | `tooltip_one_component` |
| client-extensions | 提示框组件 | 组件的先后 | `crates/client/src/scenario_client_extensions.rs` | `tooltip_component_order` |
| client-extensions | 提示框组件 | 没有追加时不变 | `crates/client/src/scenario_client_extensions.rs` | `tooltip_unchanged_without_components` |
| client-extensions | 提示框组件 | 处理器看得到物品和 Shift | `crates/client/src/scenario_client_extensions.rs` | `tooltip_sees_stack_and_shift` |
| client-extensions | 客户端每刻事件 | 每刻一次 | `crates/client/src/scenario_client_extensions.rs` | `client_tick_every_tick` |
| client-extensions | 客户端每刻事件 | 读到玩家数据 | `crates/client/src/scenario_client_extensions.rs` | `client_tick_reads_player` |
| client-extensions | 客户端每刻事件 | 在玩家每刻事件之后 | `crates/client/src/scenario_client_extensions.rs` | `client_tick_after_player_tick` |
| mousetweaks | Mouse Tweaks 在模组列表里 | 列表里有 Mouse Tweaks | `crates/modlist/tests/scenario_mod_loading.rs` | `list_has_mousetweaks` |
| mousetweaks | Mouse Tweaks 在模组列表里 | 没有 jar 也能启动 | `crates/client/src/scenario_mousetweaks.rs` | `starts_without_jar` |
| mousetweaks | 右键拖着放 | 划过三格再回头 | `crates/client/src/scenario_mousetweaks.rs` | `rmb_drag_three_and_back` |
| mousetweaks | 右键拖着放 | 没离开按下的那一格 | `crates/client/src/scenario_mousetweaks.rs` | `rmb_click_without_leaving` |
| mousetweaks | 右键拖着放 | 跳过放了别的物品的格子 | `crates/client/src/scenario_mousetweaks.rs` | `rmb_drag_skips_other_item` |
| mousetweaks | 左键拖着收和挪 | 把同一种的收到手上 | `crates/client/src/scenario_mousetweaks.rs` | `lmb_drag_collects_same` |
| mousetweaks | 左键拖着收和挪 | 不是同一种的不收 | `crates/client/src/scenario_mousetweaks.rs` | `lmb_drag_skips_other_item` |
| mousetweaks | 左键拖着收和挪 | 按着 Shift 划过的都挪走 | `crates/client/src/scenario_mousetweaks.rs` | `lmb_shift_drag_moves_all` |
| mousetweaks | 滚轮挪物品 | 往下推出去 | `crates/client/src/scenario_mousetweaks.rs` | `wheel_down_pushes_out` |
| mousetweaks | 滚轮挪物品 | 往上拉回来 | `crates/client/src/scenario_mousetweaks.rs` | `wheel_up_pulls_back` |
| mousetweaks | 滚轮挪物品 | 在结果格上滚 | `crates/client/src/scenario_mousetweaks.rs` | `wheel_down_on_result` |
| mousetweaks | 滚轮挪物品 | 另一边放不下就不推 | `crates/client/src/scenario_mousetweaks.rs` | `wheel_down_no_room` |
| mousetweaks | 不装时手势不生效 | 右键拖是原版的平分 | `crates/client/src/scenario_mousetweaks.rs` | `vanilla_rmb_drag_splits` |
| mousetweaks | 不装时手势不生效 | 滚轮不挪物品 | `crates/client/src/scenario_mousetweaks.rs` | `vanilla_wheel_moves_nothing` |

## 5.1 AppleSkin 字节码和规格核对

读了 AppleSkin 3.0.10+mc26.3 jar 里 `HUDOverlayHandler`（含 `Overlay` 和五个子类、`OffsetsCache`、`HeldFoodCache`）、`FoodHelper`、`ModConfig`、`TextureHelper` 的 javap 反汇编，和 `specs/appleskin` 的数字逐条核对：

- 六个层的注册顺序和参照层（上面或下面）对上。
- 叠加的 y = 界面高 − 两个 offset 层记下的左右高度；left = 宽÷2 − 91，right = 宽÷2 + 91：对上。
- 饱和度外框的 u（0、9、18、27 四档，阈值 >0.25、>0.5、≥1）对上。
- 消耗度条：宽 = floor(消耗度 ÷ 4 × 81)，u = 81 − 宽，v = 18，不透明度固定 0.75（参数没用到）：对上。
- 闪烁：每刻 ±0.125，到 1.5 往下、到 −0.5 往上，夹到 0～1 后乘 0.65：对上。
- 血量预览的条件（和平难度、饥饿 ≥ 18、中毒、生命恢复）：对上；凋零效果本项目没有，当作没有（记 debt）。
- `HeldFoodCache` 的结果总是最后一次查询的那个（主手不是食物时查副手），照搬。

没有要改规格的地方。

## 5.4、6.4 截图（自己看过）

- 5.4 写的是 debug 客户端，实际用 release：debug 客户端加载要 50 秒，截图固定在第 60 刻，加载完就过了，截不到。
- `appleskin:hud`：饥饿条右边 3 格有饱和度外框，后面有消耗度底条；面包在第 50 刻才放到手上（手上没食物时 AppleSkin
  每帧把闪烁清零），第 60 刻截图时闪烁最亮：左边 3 格半透明的饥饿预览、外框加长、血条上半透明的回血预览都看得到。
- `appleskin:tooltip`：面包的提示框文字下面有 3 个饥饿图标、3 个饱和度图标。
- 机器忙时（别的会话在编译）冷启动加载超过 3 秒，第 60 刻截图会错过、进程不退出；重跑一次就好。10.6 端到端照此处理。

## 6 自查

- 提示框：只有容器界面里指着格子里物品的那一处改走 `item_tooltip`，别的提示框照旧（D6）。没有组件时逐顶点和原来一样（单元测试和场景测试各比了一次）。
- 子代理写的 `assert_tip_hunger` 原来把同一位置 0.25 透明的那层（原件先画默认食物值）也数进去，和规格"各有一个不透明的"不符；改成只数不透明的，没放宽规格。
- AppleSkin 食物提示框：改过的食物属性恒等于默认的，外框（FoodOutline）不画；超过 10 个图标时的 "x<n>" 文字原件缩到 0.75 倍，画图接口没有缩放，按原大画（原版食物都到不了 10 个图标，记 debt）。

另外：AppleSkin jar 的 `neoforge.mods.toml` 写的是 `version="${file.jarVersion}"`，NeoForge 换成 MANIFEST.MF 的 `Implementation-Version`（`3.0.10+mc26.3`）。`modjar` 原来照字面读，启动时会误报"版本不同"；照 NeoForge 补了替换（单独提交，带单元测试）。

## 9.1 Mouse Tweaks 字节码和规格核对

读了 Mouse Tweaks 2.31（mc26.3 neoforge）jar 里 `Main`、`handlers.GuiContainerHandler`、`GuiContainerCreativeHandler`、
`Config`、`WheelSearchOrder`、`WheelScrollDirection`、`ScrollItemScaling`、`neoforge.MouseTweaksNeo` 的 javap 反汇编，
逐个场景按字节码推了一遍：

- 四种手势默认全开；滚轮查找顺序默认 `LAST_TO_FIRST`（`read()` 缺省 id 1），方向默认 `NORMAL`，滚动量 `PROPORTIONAL`（原样累加，满 1 格算一次）。
- 四个处理器都返回 false，`MouseTweaksNeo` 从不取消事件：原版的点击照常发生，手势是在原版之后（按下）或之前（拖动）补点格子。
- 按下（`onMouseClicked`，在原版点击之前看手上）：左键空手时允许左键手势；右键手上有东西时允许右键手势、记"还没离开原格"。
- 拖动（`onMouseDrag`）：格子没变不做事；右键第一次离开原格时取消原版"松手平分"（`setSkipNextRelease(true)`，在平分中且键是右键时停掉平分），再往原格放 1 个；
  进新格时右键放 1 个（跳过空手、结果格、不同种、已满的）；左键要格子里有东西：空手按 Shift 时 Shift 点；手上有东西时同种才做，按 Shift 时 Shift 点，否则加起来不超过一组时点两下（结果格只点一下）。
- 滚轮（`onMouseScrolled`，`MouseScrolled.Post`）：往下滚推、往上滚拉；推的目标照 `findPushSlots`（另一边、不是结果格，先没满的同种、再能放的空格，按格子顺序）；
  拉照 `findPullSlot`（另一边、同种、非空，默认从后往前）；结果格上往下滚先拿起一份，再分到 `findPushSlots(…, true)` 找到的格子（分不完就不做）。"另一边"按 `slot.container` 是不是玩家物品栏分，盔甲格、副手格算玩家物品栏。
- `isCraftingOutput` 原件是 `ResultSlot`、`FurnaceResultSlot`、`MerchantResultSlot`；这里的 `SlotRef` 只有 `Result` 一种结果格（熔炉、村民的结果格本项目的界面里怎么表示，记 debt）。
- 创造模式的 handler 把不是玩家物品栏的格子都当不该碰的（`isIgnored`）；这里是创造网格和摧毁格。

规格的 12 个场景按字节码推出来的结果都和规格写的一样，没有要改规格的地方。

和原件不一样、规格之外的：原件在界面换了时（`updateScreen`）清掉状态，`ContainerScreen` 没有界面身份；
这里改成按下时照原件重设、界面关着时由客户端清掉拖动键（`Gui.mod_mouse_held`），状态留到下次按下（记 debt）。

## 10.2 自查（只做一次，不派审查子代理）

对着 10.1 的对照表通读了 `git diff main...HEAD`，每个场景都有测试；现有的界面、血条、饥饿条、设置、提示框测试没有改断言
（第 9 组按 tasks 删了 `mouse_tweaks` 和只给它用的辅助 `at`；`assert_tip_hunger` 改成只数不透明的，见第 6 组记录，是对着规格改的不是放宽）。

- 拿锁以后再进同一把锁：AppleSkin 的层、每刻处理器各自只锁一次自己的 `State`，层里调的 `LocalPlayer`（`modclient.rs`）不拿锁；
  Mouse Tweaks 每个事件锁一次自己的 `State`，`click_slot` 不再触发鼠标事件；模组 jar 的 zip 锁只在 `read` 里拿、不嵌套。
  锁中毒时都用 `into_inner` 接着用，不会因为一次 panic 以后每帧再 panic。没问题。
- 模组贴图读不到、jar 是坏的：`Gui::mod_texture` 读不到或不是能读的 png 时返回 `None`、同一个名字只警告一次；
  `modjar` 读条目出错、解压后过大都返回 `None`；图集放不下时 `add_raw` 返回空的 `Rect`。不会崩。
- HUD 每帧分配：`Gui::mod_sprite` 每次调用拼一次贴图名（`format!`），AppleSkin 画原版精灵时每帧有几次小分配；
  不属于三类问题，记 debt。层的顺序表在注册时排好，每帧不重排。
- 鼠标分发丢松开事件：松开被 JEI 拿走、或者容器界面开着时按下、关掉以后才松开，原来 `Gui.mod_mouse_held` 会一直留着，
  之后每次移动都当成拖动发给模组（Mouse Tweaks 会在鼠标划过时点格子）。第 8 组提交前已改：JEI 拿走松开时、容器界面关着时清掉。
  Mouse Tweaks 自己的"能拖"标记照原件在下次按下时重设，极少的残留情况记 debt。
- `options.json` 旧文件、坏字段：`mod_keys` 带 `#[serde(default)]`，旧文件读得进（场景 `mod_key_old_options_file`、单元测试
  `old_options_file_reads`）。`mod_keys` 里有坏的值时和别的坏字段一样整份改用默认设置、原文件改名为 `options.json.damaged`
  （现有的做法，不丢原文件），记 debt。
- 数值抽查：AppleSkin 的外框档位、消耗度条宽、闪烁步长、提示框图标数在 5.1、6.3 对过字节码；Mouse Tweaks 的
  推、拉格子的顺序和结果格的处理在 9.1 对过，12 个场景按字节码推的结果和规格一致。

只改三类问题：本次没有新发现要改的（拖动键残留那条在第 8 组提交前已经改掉，见 `ad07962`）。

## 10.6 端到端（release，`a21b10d` 编的，07:54）

- `python -I tools\模组接口\appleskin截图检查.py <临时目录>`（本变更新写的 D12 检查脚本）：退出码 0。hud 底部右半边外框颜色像素 504 个、
  tooltip 提示框里 405 个，两张都没有品红色，输出里没有"找不到模组要画的贴图"。缺参数时退出码 1。
- 自己看了截图：hud 饥饿条右边 3 格有饱和度外框、左边是闪着的预览；tooltip 面包的提示框文字下面 3 个饥饿图标、3 个饱和度图标。没有用户名这类个人信息。
- 现有的 `tools\模组接口\窗户截图检查.py`：前两次各有一张超时（加载超过 3 秒，错过第 60 刻的截图，客户端一直不退出、到 180 秒被脚本结束），
  第三次通过（品红色 0，窗户那一带和对照差 35.7%）。超时是 main 上就有的截图时机问题（`main.rs` 里 `camera.ticks == 60` 判相等），和本变更无关，记 lessons。
