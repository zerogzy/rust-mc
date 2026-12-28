# 自查

- 搜过全部工作区成员里 `selected(None)`、`start(None`、`hooks::load(…, None)`、`modload::load(…, None`：剩下的都是要默认列表本身的（默认启动、FTB 没装、服务器装 Java 模组、`closed_input_does_not_stop_the_program` 两边都用默认的）。
- 试玩视图不带 `--mods` 时缺方块、缺物品，原来的检查会以退出码 1 退出，不会空着通过。
