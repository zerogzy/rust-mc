# 没做完的

- `tools/bench/bench.ps1 -World` 只看模板里有没有 `world.json`：旧格式的模板世界要重新建，不然打开时才报错。
- 主世界的维度类型存档里只记 id 和高度（`GeneratorData`）：数据包换掉主世界的类型、后来又拿掉时，别的字段退回主世界的默认值。
