# mod-entities 欠下的事

冲刺规矩（`docs/冲刺.md`）下做的，砍掉的、没做的记在这里。冲刺结束后并进 `docs/待办.md`。

## 砍掉的组

- 第 13 组（按名字换贴图、给生物起名）整组砍掉：用户定了命名牌进待办、冲刺里不做（`docs/待办.md` §11）。规格里拿掉了 `entity-types`「给生物起名」、`waddles`「按名字换贴图」两条需求（`8bf28d9`）。`PenguinRenderer` 里按名字选贴图的代码照字节码留着，渲染状态的 `custom_name` 永远是 None。以后做：加原版物品 `name_tag`（先查清存档里物品按名字还是编号存）、`Mob` 加名字并随存档保存、`touch.rs` 照 `NameTagItem.interactLivingEntity` 起名，再把两条需求加回来（design.md D12、D7）。
