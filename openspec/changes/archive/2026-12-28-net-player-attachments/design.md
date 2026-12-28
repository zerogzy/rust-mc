# 设计：net-player-attachments

照 NeoForge 26.3（`4dfee609`）`net.neoforged.neoforge.attachment` 的 `AttachmentSync`、`AttachmentSyncHandler`，和 `ServerEntity`、`PlayerList` 的补丁。

## D1 哪些变了，记在持有者上

NeoForge 一改就发。这边所有人的包在一刻末尾一起比，所以 `Attachments` 记下哪几种变了，`Server::compare` 开头取走。会记的就是 NeoForge 会发的那几处：`get_data` 建默认值、`set_data`、`set_any`（命令 `SetData`）、`remove_data`、`sync_data`（`syncData`，直接改了值以后模组自己调）。同一刻改几次只发最后的样子。拷贝出来的附件不带这份记录。

## D2 发给谁

- 刚看得见一个人（`ServerEntity.sendPairingData`）、自己进来（`placeNewPlayer`）：给全部，`initial_sync` 是真，什么也没写的那种跳过。
- 重生：NeoForge 是换了一个新实体，看得见他的人重新配对。这边编号和副本不换，所以 `on_death` 记一笔"换了身体"，包里带 `fresh`，客户端先把旧的全丢掉。
- 之后的变化：每种只写一次，`initial_sync` 是假，发给自己和看得见他的人；没有值就是去掉。
- 三处都先问 `send_to_player`。

共用一个 `Game` 的单人，自己那份画面直接读，不发。补跑的一刻不取记录，免得局域网来的人漏掉。

## D3 `tick_count`

Carry On 的条件看 `tickCount`：NeoForge 进来、重生时给全部是在第一刻以前，那时是 0。这边发的时候已经走过一刻，所以刻数由服务端另数：进来、重生那一次算 0，之后每刻加一。

## D4 客户端

自己的由 `Own::apply` 写进影子的 `Player::attachments`，别人的写进副本的，用客户端自己那份 `Hooks` 按名字认，所以模组照旧从 `Player::attachments` 读。认不得的写一条警告、跳过。读的函数拿到上一次的值，返回 None 就去掉。

影子每刻也触发玩家每刻事件。Carry On 在死了的时候把东西放在旁边，客户端做一遍会多出一个假方块，所以加 `Ctx::is_client_side`，它的每刻处理只在服务端做（原模组就是 `ServerTickEvent`）。

## D5 Carry On

原件一份数据全发。这边只发 `carry`（搬着什么），`state` 里的是服务端自己用的。写成存档那种 JSON，方块、物品都是名字，两边编号不同也对得上。

条件照 `CarryOnDataSyncHandler.sendToPlayer`：两个人都活着、都走过至少一刻。因此进来那一次不发，要等下一次设值，原件里是按一下搬运键（`ServerboundCarryKeyPressedPacket` 整份重设一遍）。这是原件的样子，照搬：搬着东西退出再进来，按一下搬运键才看得见。
