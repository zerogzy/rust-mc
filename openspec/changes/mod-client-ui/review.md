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

另外：AppleSkin jar 的 `neoforge.mods.toml` 写的是 `version="${file.jarVersion}"`，NeoForge 换成 MANIFEST.MF 的 `Implementation-Version`（`3.0.10+mc26.3`）。`modjar` 原来照字面读，启动时会误报"版本不同"；照 NeoForge 补了替换（单独提交，带单元测试）。
