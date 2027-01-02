# 单包工具随模组交付

| 规格场景 | 测试文件 | 方法 |
|---|---|---|
| 独立维护的导出入口 | mods/test_export_tools.py | ExportToolsTest.test_export_tools |
| 在别处生成护甲表 | mods/warbornrenewed/tools/test_export.py | ArmorExportTest.test_export_from_another_directory |

## 验证记录

新场景在原布局分别因找不到入口和抽表脚本失败。a4c01d5c9 的 90 项均为 R100。调整后按 CI 的 Python 命令运行两场景均通过。

在 target 下隔离旧版和新版，各从本机资源库重导七份资源及农夫模型。地图用同一张测试图复制成 4096 格，打包的 5461 块 SHA-256 均为 39c36209b43ca32bb4916228cedf8f037ba2334d64e0d18189989fc259fedeef。两侧共各 9695 个输出，路径集合相同。逐文件 SHA-256 有 9693 个一致，另两个是农夫 models.txt、枪械 src/table.rs，逐行比对仅首行的生成脚本路径注释变化。未改真实游戏数据。
