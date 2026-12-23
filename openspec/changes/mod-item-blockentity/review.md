# 审查记录

冲刺期间不派审查子代理（`docs/冲刺.md` 例外 2），收尾时主代理自查一次，场景对照表和自查结果由主会话在 6.1、6.2 写在本文件开头。下面是各组实施时记下的结论。

## 4.1 存档确认（帮手会话，2026-12-24）

读 `crates/client/src/save.rs` 里方块实体的存和读：

- 存：`LevelData::capture` 把 `lv.entities` 里有内容的每一格写成一条 `Inside`（位置、`items`、`data`、`total`、`sign`、`title`、`home`、`queue`、`tech`、`attachments`），不看这一格是什么方块。
- 读：`LevelData::restore` 按位置找到这一格的方块，`Inside::back` 还原成 `BlockEntity`，再 `Level::restore`。`back` 里 `items.resize(sim::level::slots(sim::level::kind(id)), None)` 按方块的类截格子数：模组方块的类是 `Kind::Mod`，`slots` 给 0，格子会被截没。

结论：记录的格式和方块是哪一类无关，模组方块实体不用改格式就存得进去，存档版本号仍是 3，不用停下问用户。要改的只有 `back` 里截格子数这一行（按方块查格子数，模组方块查方块实体类型表），是读档的代码，不改格式。

旧存档的固定数据：`crates/client/tests/data/save-v3-chest/`（`world.json` 2.8 KB、`regions/r.0.0.bin` 55 字节），(0, 64, 0) 一个原版箱子，格子 0 是 5 个圆石。在还没改任何存档相关代码时，用分支上当时的代码（`e05b5ed`）经 `save::testkit::write` 写出，生成用的临时测试没有提交。`save.rs` 从 `de98bc8` 到 `e05b5ed` 没有改动（`git diff --stat de98bc8 e05b5ed -- crates/client/src/save.rs` 为空），所以它和 main `de98bc8` 写出来的一样。里面的世界名是 `rmc-test`，没有用户名和本机路径。
