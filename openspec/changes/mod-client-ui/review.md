# mod-client-ui 自查记录

冲刺期间不派审查子代理（docs/冲刺.md），每组做完自查一次记在这里。只修三类问题（会崩或卡死、会坏存档或丢数据、展示时看得出来），其余记 debt.md。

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
