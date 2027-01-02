# 按组核对

## 1 攻击指示器

只读核对 6f8a30def..cebd6f619。Horizon 的 hud_layout.rs、game/interface/hud.rs 与 26.3 Hud、AttackRange、Player、VideoSettingsScreen。

- 采纳：满蓄力要按活跃手的攻击距离组件检查拾取点，绘制前重查目标存活。用现有拾取记录交点，只有候选满蓄力才读组件。active_item_range 覆盖创造和生存、两端和边距。
- 采纳：预测攻击重置移到成功取得网络编号之后，没发包不能扣进度。
- 采纳：选项按有符号编号循环解码，坏值只回退该项。invalid_id_keeps_other_options 检查其他设置没丢。
- 采纳：扩散准星也画攻击提示，偏移量不读取扩散半径，裁切区留足高度。
- 旧限制：旁观者指向可交互目标也隐藏普通准星。攻击计时初值为 100，换物沿用物品编号比较。此次不改通用准星规则、攻击判定或计时初值。

## 2 晕影与保存提示

入口为 Gui::screen_effects、walk_hud 相机层、Save 写线程、IntegratedServer 与 Beside。测试沿用视频控件清单和 video_defaults_and_reopen，加明暗边界、单人与专服场景。固定输入用明暗极值、边界全警告和保存启停。沿用配置缺省，不修改存档和网络。
