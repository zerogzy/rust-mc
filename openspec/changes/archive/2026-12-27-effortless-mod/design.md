# 设计

## D1 分工

模组分两半，和现在一样：`src/server.rs` 是权威一侧（扣物品、写世界、记历史），`src/client/` 是客户端（选点、预览、提示框、界面），`src/work/`（`shape`、`pattern`、`build`、`act`）是两边都用的算法。两边只经消息说话，不共用状态。

一次建造：客户端点够了 → `effortless:build`（要做的一批）→ 权威一侧查合不合理、在一条 `Cmd::Edit` 里做完、记历史。提示框、声音和复制客户端不等结果，按自己的预演来（原模组的 `BUILD_CLIENT`），所以单人和联机是同一条路；复制不发。撤销、重做也走 `effortless:build`，结果只有权威一侧知道，由 `effortless:reverted` 回一条。

撤销历史放在玩家的附件里，不存档、死后不留（和现在一样，换世界就没了）。

## D2 左右键的事件

`InteractionKeyMappingTriggered { attack, cancel }`，在世界里（没有开界面）按下攻击键或使用键时触发，早于引擎自己处理。取消了的这一下，引擎不挖、不打、不用，到松开为止都不算按着。手被别的模组占着（`Hands::busy`）和旁观时引擎照旧先挡掉，不触发。

轻松建造在处理器里只判断要不要接管，接管就取消、把这一下记下来，到这一刻的 `ClientTickPre` 再选点。选点要读世界，事件触发时不在刻里。

NeoForge 里按住使用键会每 4 刻再触发一次；这里只在按下时触发一次，轻松建造原来也只认按下的那一下。

## D3 每刻事件里读世界

`TickInfo` 加 `level: Option<&mut dyn LevelAccess>`（在世界里才有）：`rehearse(&mut self, f)` 给一份写了也不落地的 `Edits`，加上玩家、物品栏的快照（`PlayerItems`：36 格、副手、选中第几格）；试的时候冒出来的声音、粒子事件一起丢掉。`TickInfo::keys_down` 是攻击键、使用键按着没有。预览和真做走同一条 `build::run`，所以两边都要能拿到 `Edits` 和 `PlayerItems`。

## D4 `Cmd::Edit`

`Cmd::Edit(EditStep)`，里面是 `Arc<dyn Fn(&mut EditCx)>`；`EditCx` 有 `edits: &mut Edits`、`player: &Player`、`items: &mut PlayerItems`、`cmds: Vec<Cmd>`（做完接着执行的命令，附件用 `Cmd::set_data` 写）。和 `LevelStep` 一个做法：命令排队，到执行的时候才拿得到能写的世界。做完物品栏写回，发消息用模组手里的句柄。

不让处理器当场改世界：事件处理时世界是只读的，这条规矩不破。

## D5 服务端到客户端的消息

用 mod-payloads 的 `PayloadRegistrar`，编解码在 `src/net.rs`；两条都是可选的，一端没装照样能连。消息里带发出时的朝向：放出来的方块朝哪看它，不能等移动包。

## D6 提交几何

`SubmitCustomGeometry` 事件带相机位置、视线、`partial_tick`、查光照的方法和 `&mut dyn WorldGraphics`。`WorldGraphics` 加三个有默认实现（不画）的方法：`block_tinted`（方块模型乘上一个颜色）、`quad`（一个带颜色的四边形，不透明度小于 1 的进半透明那一遍）、`text`（世界里的一行字）。

## D7 界面

轮盘和设置界面实现 `modapi::client::screen::Screen`。原来的代码按 `Gui`、`Canvas` 两个引擎里的类型写，模组里放一层同名的薄壳（`ui.rs`），转到 `GuiGraphics` 上，画法照搬。`GuiGraphics` 补 `set_alpha`、`fill_quad`、`fill_gradient`、`split`。

轮盘按住键才在：`Screen::key_released` 已经有，收的动画放完以后自己关。轮盘开着时别的模组的游戏内按键不响应，和原模组一样（有界面时按键不触发）；搬之前引擎里给背包的按键留了特例，不再有。

截图自测的入口是客户端事件 `UiTest`：`--ui-test <模组 id>:<什么>` 交给那个模组自己摆。

## D8 设置和按键

22 个键用 `register_key_mapping`，默认键和类别照旧。设置存在模组配置目录的 `effortless.json`，由模组自己读写：里面有存下的结构和预设，不适合放进模组设置接口的那几种类型。读不懂的改名留着，用默认的。

## D9 不装时

引擎里没有任何轻松建造的代码，按键设置里没有它的键，左右键是原版的。
