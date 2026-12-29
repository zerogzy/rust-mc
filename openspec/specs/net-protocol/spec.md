# net-protocol Specification

## Purpose

联机的协议框架，在 `net-transport` 上面：阶段、包表和编码、登录、配置阶段的注册表同步和协商、模组消息、保活和断开、不登录的状态查询。线上的字节自己定，不兼容原版，接口照 26.3 和 NeoForge。还没接进游戏。

## Requirements

### Requirement: 基本类型的编码
系统 SHALL 用和原版 26.3 `FriendlyByteBuf`、`ByteBufCodecs` 相同的字节编码基本类型：VarInt、VarLong、大端定长数、布尔、字符串、`Identifier`、UUID、字节数组、可空、列表、映射、二选一、方块坐标、区块坐标。解码遇到坏数据 MUST 返回错误，不得崩溃，也不得按对方声明的长度分配内存。

#### Scenario: 和原版的字节一样
- **WHEN** 编码 VarInt 的 0、127、128、25565、2147483647、-1，字符串 `石a`，`minecraft:stone`，空的可空值和列表 `[1, 300]`
- **THEN** VarInt 依次是 `00`、`7f`、`80 01`、`dd c7 01`、`ff ff ff ff 07`、`ff ff ff ff 0f`；其余和原版写法的字节逐个相同

#### Scenario: 编码再解码
- **WHEN** 每种基本类型各取边界值和随机值，编码后再解码
- **THEN** 得到原来的值，字节正好用完

#### Scenario: 坏数据
- **WHEN** 解码 6 个字节的 VarInt、长度为负或超过上限的字符串、不是 UTF-8 的字符串、声明 20 亿个元素的短列表、在任意位置截断的数据
- **THEN** 都返回错误，不崩溃

#### Scenario: 服务端不登记客户端编的名字
- **WHEN** 服务端方向解码一个程序里从没出现过的 `Identifier`
- **THEN** 返回错误，之后 `Identifier::get` 仍然查不到这个名字；客户端方向能解出来

### Requirement: 包表
系统 SHALL 为每个阶段的每个方向各建一张包表，包号按加入的顺序从 0 分配。每种包 MUST 登记名字、编码、走哪条通道、是不是终结包、值不值得压缩。

#### Scenario: 包号按顺序
- **WHEN** 向一张包表依次加入三种包
- **THEN** 包号是 0、1、2，名字按 `方向/命名空间:路径` 显示

#### Scenario: 重复加入
- **WHEN** 同一张包表里加入两个名字相同或类型相同的包
- **THEN** 建表时报错，信息里有这个包的名字

#### Scenario: 不认识的包
- **WHEN** 服务端收到包表里没有的包号，或者内容解完还剩字节的包
- **THEN** 断开这条连接，原因里写明包号或包名；别的连接不受影响

### Requirement: 成包
系统 SHALL 支持把几个包打成一个包发送，接收方一次性、按原来的顺序拿到全部子包。

#### Scenario: 一次到齐
- **WHEN** 发送一个含 3 个子包的成包，前后各发一个普通包
- **THEN** 接收方依次拿到普通包、含 3 个子包的一组、普通包

#### Scenario: 不合规的成包
- **WHEN** 打包 0 个或超过 4096 个子包、不同通道的子包，或者含终结包、另一个成包
- **THEN** 发送返回错误，什么也没发出，连接还能用

### Requirement: 连接的阶段
系统 SHALL 按登录、配置、游戏的顺序推进连接，两端各自记录入站和出站的阶段。终结包发出或收到后，这个方向 MUST 在切到下一张包表之前不能收发。不属于当前阶段的包 MUST 导致断开。

#### Scenario: 从连上到进游戏
- **WHEN** 客户端分别经内存通道、强制编码的内存通道、QUIC、WebSocket 连接，服务端给出模组通道、注册表、标签和配置
- **THEN** 两端都到游戏阶段，客户端拿到的注册表、标签、功能开关与服务端给的相同，网络连接还有同步配置（内存通道不发），之后双向的游戏包都能到

#### Scenario: 阶段对不上的包
- **WHEN** 客户端在登录阶段发游戏阶段的包，或者在登录阶段使用 1 号通道
- **THEN** 服务端断开这条连接，没有任何包交给调用方

#### Scenario: 重复的登录包
- **WHEN** 客户端发两次 `hello`
- **THEN** 服务端断开这条连接

#### Scenario: 没请求就确认
- **WHEN** 服务端没有要求回到配置阶段，客户端发来 `configuration_acknowledged`
- **THEN** 服务端断开这条连接

### Requirement: 阶段切换不乱序
系统 SHALL 保证栅栏包（含所有终结包）前后的消息不越过它：在它之前发的全部可靠消息先交给调用方，在它之后发的后交，不管走哪条通道。接收方等待期间 MUST 继续读全部通道。

#### Scenario: 栅栏前后
- **WHEN** 发送方在 1～6 号通道各发很多消息，发一个栅栏包，再在各通道发很多消息，QUIC 和 WebSocket 各测一遍，单条通道的数据超过传输层的队列上限
- **THEN** 栅栏包之前的消息都先交出，之后的都后交出，每条通道内顺序不变，不会卡住

#### Scenario: 切换时在路上的包
- **WHEN** 服务端刚发完一批游戏包就要求回到配置阶段，客户端同时也在发游戏包
- **THEN** 两边已经发出的可靠包都交给了对方的调用方（服务端在玩家离开之后、再次进入之前交出），没有断开，没有当成别的阶段的包

#### Scenario: 游戏包比配置结束先到
- **WHEN** 客户端发完配置结束马上在其他通道发游戏包
- **THEN** 服务端先报告玩家进入，再交出这些包

### Requirement: 通道分配
系统 SHALL 按包表的登记把包放到对应的通道：控制、区块、实体、玩家动作和容器、聊天和命令、世界杂项、模组消息各一条可靠通道，移动走不可靠通道。

#### Scenario: 区块不堵保活和聊天
- **WHEN** 在限速的 QUIC 连接上先发 4 MB 区块包，马上发一条聊天和一次 ping
- **THEN** 聊天和 ping 的回应在区块全部到达之前就到

#### Scenario: 移动包太大
- **WHEN** 登记在不可靠通道的包编码后超过传输层单条不可靠消息的上限
- **THEN** 它改走实体通道，仍然送达

#### Scenario: 发得比收得快
- **WHEN** 对端一直不读，调用方继续发送
- **THEN** 发送不阻塞，排队的字节数能查到；超过上限后连接断开，内存不再增长

### Requirement: 内存通道不编码
系统 SHALL 在内存通道上直接递包的对象，不调用编码。系统 SHALL 提供开关，让内存通道也编码再解码。

#### Scenario: 递的是同一个对象
- **WHEN** 经内存通道发一个编码函数必定失败的包
- **THEN** 对端拿到同一个对象，编码函数没有被调用

#### Scenario: 强制编码能查出问题
- **WHEN** 打开强制编码，经内存通道发同一个包
- **THEN** 连接断开，原因和走网络时一样，写明是哪种包编码失败

### Requirement: 发送出错
系统 SHALL 在包编码失败或超过单条上限时断开连接，原因写明是哪种包；登记为可跳过的包编码失败时 MUST 只丢这一个包。

#### Scenario: 包太大
- **WHEN** 经 QUIC、WebSocket、强制编码的内存通道发一个超过单条上限的包
- **THEN** 发送方断开，原因里有包名、大小和上限

#### Scenario: 可跳过的包
- **WHEN** 登记为可跳过的包编码失败，后面再发一个普通包
- **THEN** 普通包照样送到，连接没有断

### Requirement: 登录
系统 SHALL 按原版的规则处理登录：UUID 用原版的离线算法从名字算出；人数已满时拒绝；同名玩家已在游戏里时先断开旧的，等它离开后再放新的进来。

名字的规则有意和原版不同，用户 2026-12-29 同意：原版只许可见的 ASCII 字符，这里 SHALL 许中文等各种文字。长度照原版，1 到 16 个字符，按 UTF-16 算。空白、控制符、看不见的字符和 `§` MUST 拒绝；原版许的 ASCII 符号 SHALL 照样许。命令里填玩家的地方和选择器的 `name=` SHALL 认不加引号的这种名字。

#### Scenario: 离线 UUID
- **WHEN** 名字是 `Notch`、`jeb_`
- **THEN** UUID 等于 `OfflinePlayer:` 加名字的 MD5 第 3 版 UUID，`Notch` 是 `b50ad385-829d-3141-a216-7e7d7539ba7f`

#### Scenario: 名字不合法
- **WHEN** 名字是空的、有 17 个字符，或者含空格、零宽字符、`§`
- **THEN** 服务端断开这条连接，没有玩家进入

#### Scenario: 中文名字
- **WHEN** 名字是 `小明`，另一次是 16 个汉字，再一次是 `@"'\/:*?<>|`
- **THEN** 都进得去，名字不变，UUID 由名字算

#### Scenario: 命令里的中文名字
- **WHEN** 小明在场，执行 `tag 小明 add seen`、`execute if entity @a[name=小明]`、`scoreboard players get 小明 kills`；名字加上双引号再执行前两条
- **THEN** 都选到小明；`tag ` 后面的补全里有小明

#### Scenario: 人满
- **WHEN** 上限是 1，已有一人在游戏里，另一人登录
- **THEN** 后来的收到 `multiplayer.disconnect.server_full`，先来的不受影响

#### Scenario: 同时抢最后一个位置
- **WHEN** 上限是 1，两人都已在配置阶段，先后完成配置
- **THEN** 只有一人进入游戏，另一人收到 `multiplayer.disconnect.server_full`

#### Scenario: 重名
- **WHEN** 同名玩家已在游戏里，又有人用这个名字登录
- **THEN** 旧连接收到 `multiplayer.disconnect.duplicate_login`；调用方先收到旧玩家离开，再收到新玩家进入

#### Scenario: 调用方拒绝
- **WHEN** 调用方的登录检查返回一个原因
- **THEN** 客户端收到这个原因

#### Scenario: 登录太慢
- **WHEN** 客户端连上后一直不发 `hello`，超过登录时限
- **THEN** 服务端以 `multiplayer.disconnect.slow_login` 断开

### Requirement: 注册模组消息
系统 SHALL 提供和 NeoForge `PayloadRegistrar` 同名同义的注册接口，区分游戏、配置和两者通用，区分方向，能指定版本、可选和在哪个线程处理。注册阶段结束后 MUST 不能再改。

#### Scenario: 注册时就报错的情况
- **WHEN** 命名空间是 `minecraft`、版本是空白、同一阶段重复注册同一个名字，或者发往客户端的消息没有登记客户端处理器
- **THEN** 注册返回错误，信息里有消息的名字

#### Scenario: 设置只影响之后的注册
- **WHEN** 用 `optional()` 得到的副本注册一种消息，再用原来的注册另一种
- **THEN** 只有前一种是可选的

### Requirement: 协商模组消息通道
系统 SHALL 在配置阶段开头按 NeoForge 的规则协商两端的模组消息，配置和游戏阶段各一次：可选的缺了不要紧，其余的缺少、方向不符、版本不同都算失败。失败时客户端 MUST 能拿到每个通道的原因和两边模组清单的差别。

#### Scenario: 缺少模组
- **WHEN** 服务端有一个模组带必需的消息，客户端没装；或者反过来
- **THEN** 连接以 `multiplayer.disconnect.incompatible` 断开，客户端拿到的失败清单里有这个消息、缺在哪一边、模组名，模组清单差别里有这个模组

#### Scenario: 版本不同
- **WHEN** 同一种消息两边版本是 `1` 和 `2`
- **THEN** 连接断开，原因是 `neoforge.network.negotiation.failure.version.mismatch`，带两个版本；版本不同的模组列在差别里

#### Scenario: 方向不同
- **WHEN** 同一种消息一边登记为发往客户端，另一边登记为发往服务端
- **THEN** 连接断开，原因是方向不符

#### Scenario: 可选的缺了
- **WHEN** 只有一边有某种可选的消息，两边模组清单也不同
- **THEN** 照常进游戏；`has_channel` 查这种消息是否，直接发它返回错误，连接不断

### Requirement: 收发模组消息
系统 SHALL 把收到的模组消息交给登记的处理器。`Main` 处理器和 `enqueue_work` 交来的活 MUST 在游戏线程调用 `process` 时按到达顺序执行，并且能拿到调用方给的对象；`Network` 处理器在 `tick` 里执行。

#### Scenario: 一问一答
- **WHEN** 客户端发一条消息，服务端处理器用 `reply` 回一条，内存、强制编码、QUIC、WebSocket 各测一遍
- **THEN** 客户端的处理器收到回答，内容相同

#### Scenario: 在哪里执行
- **WHEN** 同时登记 `Main` 和 `Network` 处理器，`Network` 处理器里用 `enqueue_work` 交一件活
- **THEN** 只调 `tick` 时只有 `Network` 处理器执行；调 `process` 后其余的按到达顺序执行，并能改调用方给的对象

#### Scenario: 没协商过的消息
- **WHEN** 对端发来没有协商到的模组消息
- **THEN** 连接断开，原因里有消息的名字

#### Scenario: 处理器出错
- **WHEN** 一个玩家的消息让处理器 panic
- **THEN** 只有这个玩家断开，其他玩家照常收发

### Requirement: 内置注册表的编号对照
系统 SHALL 在网络连接上把服务端内置注册表的编号对照发给客户端。客户端 MUST 采用服务端的编号；服务端有而客户端没有的条目要列出来并断开。

#### Scenario: 编号不同
- **WHEN** 两边条目相同但编号不同，客户端还多几个条目
- **THEN** 进入游戏，客户端按服务端的编号解出同样的名字；多出来的条目没有编号

#### Scenario: 客户端缺条目
- **WHEN** 服务端有两个客户端没有的条目
- **THEN** 客户端以 `neoforge.network.registries.sync.server-with-unknown-keys` 断开，原因里列出这两个名字

#### Scenario: 客户端没有的注册表
- **WHEN** 服务端多一个注册表
- **THEN** 它是空的就照常进入；不是空的就断开，原因里有它的名字

### Requirement: 数据驱动的注册表
系统 SHALL 先核对两端已知的数据包，再同步数据驱动的注册表。已知数据包完全相同时 MUST 不重发来自这些包的内容，否则全部发送。

#### Scenario: 已知数据包相同
- **WHEN** 两端已知数据包相同
- **THEN** 来自这些包的条目只发名字，客户端从本机取到内容，结果和服务端相同

#### Scenario: 已知数据包不同
- **WHEN** 客户端少一个数据包
- **THEN** 全部内容都发，结果和服务端相同

#### Scenario: 不能为空的注册表
- **WHEN** 服务端发来的 `wolf_variant` 是空的
- **THEN** 客户端断开，原因里有这个注册表的名字

#### Scenario: 没问就答
- **WHEN** 服务端没有在核对数据包，客户端发来 `select_known_packs`
- **THEN** 服务端断开这条连接

### Requirement: 标签、功能开关和同步配置
系统 SHALL 在配置阶段同步标签、开启的功能和服务端的同步类配置。两边模组自定的功能开关不同时 MUST 断开。

#### Scenario: 标签
- **WHEN** 服务端有方块标签和一个数据驱动注册表的标签
- **THEN** 客户端查到的标签内容和服务端相同

#### Scenario: 标签里的编号不存在
- **WHEN** 标签里有超出注册表范围的编号
- **THEN** 客户端断开，原因里有标签的名字

#### Scenario: 功能开关不同
- **WHEN** 服务端有模组自定的功能开关，客户端没有
- **THEN** 以 `neoforge.network.feature_flags.entry_mismatch` 断开

#### Scenario: 同步配置
- **WHEN** 服务端有两个同步类配置文件
- **THEN** 网络连接的客户端在进入游戏之前收到它们的文件名和内容；内存通道不发

### Requirement: 配置任务
系统 SHALL 逐个执行配置任务，一个完成才开始下一个，模组能用事件加入自己的任务。

#### Scenario: 模组的任务
- **WHEN** 模组加入一个任务，任务发一条消息，客户端回答后处理器完成它
- **THEN** 在回答之前不进入游戏，回答之后进入；任务的先后是编号对照、注册表、同步配置、功能开关、模组任务

#### Scenario: 完成了别的任务
- **WHEN** 处理器完成一个不是当前任务的任务
- **THEN** 连接断开，原因里有两个任务的名字

#### Scenario: 任务出错
- **WHEN** 任务启动时返回错误
- **THEN** 以 `multiplayer.disconnect.configuration_error` 断开

#### Scenario: 等出生点
- **WHEN** 调用方说出生点还没准备好
- **THEN** 连接停在配置阶段、保活照常；准备好以后进入游戏

### Requirement: 回到配置阶段
系统 SHALL 能让游戏中的玩家回到配置阶段再进来，不断开连接。

#### Scenario: 重新配置
- **WHEN** 服务端换了标签和一个数据驱动注册表的内容，让玩家重新配置，内存、QUIC、WebSocket 各测一遍
- **THEN** 调用方先收到玩家离开世界，再收到玩家进入；客户端拿到新的内容；双向的包照常

### Requirement: 选择发给哪些玩家
系统 SHALL 提供和 NeoForge `PacketDistributor` 同名同义的发送方法，"谁在看"由调用方提供。

#### Scenario: 各种选法
- **WHEN** 几个玩家在不同维度和位置，分别按单人、维度、附近、全部、看着实体、看着实体加自己、看着区块发送
- **THEN** 每种恰好该收到的人收到；距离正好等于半径的人收不到，被排除的人收不到

#### Scenario: 有人没有这个通道
- **WHEN** 群发一种可选的消息，其中一个玩家没装这个模组
- **THEN** 其他人都收到，返回值里指出跳过了谁，没有人断开

#### Scenario: 一次发几条
- **WHEN** 一次给出三条消息，其中一条对方没有这个通道
- **THEN** 对方一次性收到另外两条

### Requirement: 保活和延迟
系统 SHALL 在网络连接上按原版的规则保活：服务端定时发，下一次到点还没有回应就断开，回应的编号不对也断开。内存通道 MUST 没有保活和超时。

#### Scenario: 正常
- **WHEN** 两端都在运行，经过几个保活周期
- **THEN** 连接不断，服务端能查到这个玩家的延迟

#### Scenario: 不回应
- **WHEN** 客户端的传输还通，但不再处理包
- **THEN** 服务端在两个周期左右以 `disconnect.timeout` 断开

#### Scenario: 乱回应
- **WHEN** 客户端发一个编号不对的保活回应
- **THEN** 服务端断开这条连接

#### Scenario: 单人停住
- **WHEN** 内存通道的一端很久不处理
- **THEN** 连接不断，恢复处理后照常

### Requirement: 断开
系统 SHALL 在断开时让对端知道原因，并且恰好向调用方报告一次离开。

#### Scenario: 带原因断开
- **WHEN** 服务端分别在登录、配置、游戏阶段带原因断开一个客户端，内存、QUIC、WebSocket 各测一遍
- **THEN** 客户端拿到同样的原因，含参数

#### Scenario: 中途断线
- **WHEN** 客户端在登录、配置、游戏阶段突然关闭连接
- **THEN** 服务端清掉这条连接；只有进过游戏的才报告玩家离开，并且只报告一次；名额空出来

### Requirement: 游戏阶段的包表

`Protocols::game` SHALL 建出带全部游戏阶段包的包表，两端用它建出的表一样。包的名字照原版 26.3（`minecraft:` 加 `GamePacketTypes`、`CommonPacketTypes` 里的名字）。`game::samples` SHALL 对每种在 `game` 模块里登记的包至少给一个例子。

#### Scenario: 两次建出的表一样

- **WHEN** 调两次 `Protocols::game`
- **THEN** 两个方向的包表列出的（包号、名字、通道、是否栅栏）逐项相同，同一方向里名字不重复

#### Scenario: 第一步必须的包都在

- **WHEN** 列出游戏阶段两个方向的包表
- **THEN** 下行有 `add_entity`、`block_entity_data`、`block_event`、`block_update`、`clear_titles`、`container_close`、`container_set_content`、`container_set_data`、`container_set_slot`、`damage_event`、`entity_event`、`entity_position_sync`、`explode`、`forget_level_chunk`、`game_event`、`hurt_animation`、`level_chunk_with_light`、`level_event`、`level_particles`、`login`、`map_item_data`、`move_entity_pos`、`move_entity_pos_rot`、`move_entity_rot`、`open_screen`、`open_sign_editor`、`player_abilities`、`player_combat_kill`、`player_position`、`remove_entities`、`remove_mob_effect`、`respawn`、`rotate_head`、`section_blocks_update`、`set_action_bar_text`、`set_chunk_cache_center`、`set_chunk_cache_radius`、`set_cursor_item`、`set_entity_data`、`set_entity_link`、`set_entity_motion`、`set_equipment`、`set_health`、`set_held_slot`、`set_passengers`、`set_player_inventory`、`set_subtitle_text`、`set_time`、`set_title_text`、`set_titles_animation`、`sound`、`system_chat`、`take_item_entity`、`teleport_entity`、`update_mob_effect`、`custom_payload`、`disconnect`
- **AND** 上行有 `accept_teleportation`、`attack`、`chat_command`、`chat`、`client_command`、`container_button_click`、`container_click`、`container_close`、`interact`、`move_player_pos`、`move_player_pos_rot`、`move_player_rot`、`move_player_status_only`、`move_vehicle`、`pick_item_from_block`、`pick_item_from_entity`、`place_recipe`、`player_abilities`、`player_action`、`player_command`、`player_input`、`rename_item`、`set_carried_item`、`set_creative_mode_slot`、`sign_update`、`use_item_on`、`use_item`、`client_information`、`custom_payload`

#### Scenario: 登记了的包都有例子

- **WHEN** 把 `game::samples` 的例子按方向编码，取出各自的包号
- **THEN** 游戏阶段包表里除了框架自己的包（成包、自定义负载、保活、断开、`ping`、`pong`、`start_configuration`、`configuration_acknowledged`、`client_information`、`neoforge:config_file`）以外，每个包号至少出现一次

### Requirement: 游戏包的编码

游戏阶段的每种包 SHALL 能编成字节再解回一样的值。坏数据 SHALL 报错而不是 panic，也不照着对端给的数量分配内存。

#### Scenario: 往返

- **WHEN** 把 `game::samples` 的每个例子用它那个方向的包表编码再解码
- **THEN** 解出的包和例子是同一种、内容相等

#### Scenario: 截短

- **WHEN** 把每个例子编码后的字节截到任何一个更短的长度再解码
- **THEN** 都报错

#### Scenario: 多出字节

- **WHEN** 在每个例子编码后的字节后面加一个字节再解码
- **THEN** 报错

#### Scenario: 改坏字节

- **WHEN** 把每个例子编码后的每一个字节依次改成 0、1、0x7f、0x80、0xff 再解码
- **THEN** 不 panic；解得出来的，再编码也不 panic

#### Scenario: 枚举越界

- **WHEN** 解一个 `client_command` 包，动作的编号是 3 或 -1
- **THEN** 报错

#### Scenario: 空物品只有一种写法

- **WHEN** 编码一个数量是 0、但物品编号和组件不为空的物品堆，再解码
- **THEN** 解出的是空物品堆（编号 0、没有组件）；数量是负数的字节解码报错

#### Scenario: 数量不照着分配

- **WHEN** 解一个 `login` 包，其中维度表的数量写成 0x7fffffff，后面没有内容
- **THEN** 报错，进程占的内存没有因此多出 1 MiB 以上

### Requirement: 游戏包的通道

游戏阶段的包 SHALL 按内容走对应的通道：换世界的包是栅栏包，可以被后一个盖掉的移动包走不可靠通道，纠正位置的包走可靠通道。

#### Scenario: 换世界的包是栅栏包

- **WHEN** 看下行包表里 `login`、`respawn` 的登记
- **THEN** 都在 `Control` 通道，都是栅栏包

#### Scenario: 移动走不可靠通道

- **WHEN** 看下行 `move_entity_pos`、`move_entity_pos_rot`、`move_entity_rot`、`rotate_head`、`set_entity_motion` 和上行 `move_player_pos`、`move_player_pos_rot`、`move_player_rot`、`move_player_status_only`、`move_vehicle`、`player_input` 的登记
- **THEN** 都在 `Unreliable` 通道

#### Scenario: 纠正位置走可靠通道

- **WHEN** 看下行 `player_position`、`teleport_entity`、`entity_position_sync` 和上行 `accept_teleportation` 的登记
- **THEN** 都不在 `Unreliable` 通道

#### Scenario: 一起用的包在同一条通道

- **WHEN** 看下行 `add_entity`、`set_entity_data`、`set_equipment`、`remove_entities`、`set_passengers` 的登记，和下行 `open_screen`、`container_set_content`、`container_set_slot`、`container_close` 的登记
- **THEN** 前一组都在 `Entity` 通道，后一组都在 `PlayerAction` 通道

#### Scenario: 区块给出大小

- **WHEN** 造一个带 100 KiB 数据的 `level_chunk_with_light`，问包表它大约多少字节
- **THEN** 给出的数不小于 100 KiB

### Requirement: 状态查询

客户端 SHALL 能在不登录的情况下问服务器的状态：说明文字、在线人数和上限、玩家样本、版本、服务器图标（PNG 的字节，可以没有）。服务端由调用方决定回不回答。照原版 `ServerStatusPacketListenerImpl`，只是放在登录阶段开头。

#### Scenario: 查到状态

- **WHEN** 服务端的 `ServerHooks::status` 返回一份状态（说明"你好"、上限 20、在线 2、样本两个档案），客户端连上后调 `status::query`
- **THEN** 得到同样内容的状态和一个往返时间，服务端没有产生 `PlayerJoined`，查完连接关闭

#### Scenario: 不回答

- **WHEN** `ServerHooks::status` 返回 `None`，客户端调 `status::query`
- **THEN** 查询失败（连接被关），没有收到状态

#### Scenario: 只答一次

- **WHEN** 客户端在同一条连接上发两次 `status_request`
- **THEN** 第一次得到回答，第二次连接被断开

#### Scenario: 登录以后不认

- **WHEN** 客户端发了 `hello` 以后再发 `status_request`
- **THEN** 连接被断开

#### Scenario: 查询的包往返

- **WHEN** 把 `status_request`、`ping_request`、`status_response`（带和不带玩家信息各一个）、`pong_response` 编码再解码
- **THEN** 内容相等；截短的字节解码报错

#### Scenario: 带图标

- **WHEN** `ServerHooks::status` 返回的状态带一万字节的图标，客户端调 `status::query`；另外把带图标的 `status_response`（带和不带玩家信息各一个）编码再解码
- **THEN** 查到的图标和给的每个字节都一样；编码往返内容相等，截短的字节解码报错

### Requirement: 已经压过的包

包的登记 SHALL 能标明内容已经压过，这样的包传输层不再压缩。

#### Scenario: 标了的不再压

- **WHEN** 登记两种内容相同的包，一种标了已经压过、一种没标，各发一个 1 MiB 的重复数据（QUIC）
- **THEN** 两个都收到、内容不变；标了的实际发出不少于 1 MiB，没标的不到 200 KB

### Requirement: 登录时验证账号

服务端配了验证时，系统 SHALL 照原版的次序验证网络连接：服务端发 `hello` 和挑战，客户端向账号服务器登记，服务端查到以后用账号服务器给的档案登录。登记用的字符串 MUST 由这条连接的会话密钥算出。验证在别的线程上做，不堵 `tick`。内存通道不验证。

#### Scenario: 验证通过

- **WHEN** 服务端配了验证，客户端带着能登记的账号分别从 QUIC、WebSocket 登录，账号服务器给出的档案 UUID 不是离线算法算的，带一条签名的 `textures` 属性
- **THEN** 两端登记和查询用的字符串相同，客户端和服务端看到的档案都是账号服务器给的那一份，含属性

#### Scenario: 没有登记

- **WHEN** 客户端回了 `key` 但账号服务器查不到这次登记
- **THEN** 客户端收到 `multiplayer.disconnect.unverified_username`，没有玩家进入

#### Scenario: 账号服务器连不上

- **WHEN** 服务端查询时账号服务器连不上
- **THEN** 客户端收到 `multiplayer.disconnect.authservers_down`，没有玩家进入

#### Scenario: 客户端没登录

- **WHEN** 服务端要验证，客户端没有账号
- **THEN** 客户端以 `disconnect.loginFailedInfo` 断开，参数是 `disconnect.loginFailedInfo.invalidSession`，没有玩家进入

#### Scenario: 转发别人的登录

- **WHEN** 玩家连到恶意服务器，它同时用玩家的名字去连正主，把正主的 `hello` 和挑战原样转给玩家，等玩家登记完再回 `key`
- **THEN** 正主查不到登记，断开它，原因是 `multiplayer.disconnect.unverified_username`

#### Scenario: 挑战不对

- **WHEN** 客户端回的 `key` 里挑战和服务端发的不同，或者没等到 `hello` 就发 `key`，或者验证的时候又发一次 `key`
- **THEN** 服务端断开这条连接，没有玩家进入

#### Scenario: 查询卡住

- **WHEN** 账号服务器一直不回答，超过登录时限
- **THEN** 这条连接以 `multiplayer.disconnect.slow_login` 断开；等的这段时间别的玩家照常收发

#### Scenario: 内存通道不验证

- **WHEN** 服务端配了验证，单人玩家从内存通道登录
- **THEN** 不经过账号服务器，直接进入游戏

### Requirement: 档案的属性

玩家档案 SHALL 带属性（名字、值、可以没有的签名），随登录完成和玩家列表发给客户端。最多 16 条，名字、值、签名各最多 64、32767、1024 个字符，超过的 MUST 是编码或解码错误。

#### Scenario: 往返

- **WHEN** 一份带两条属性（一条有签名、一条没有）的档案分别放进 `login_finished` 和 `player_info_update` 的 `ADD_PLAYER`，编码再解码
- **THEN** 和原来的相同

#### Scenario: 超过上限

- **WHEN** 档案有 17 条属性，或者值有 32768 个字符
- **THEN** 编码报错；手写出这样的字节去解码也报错，不 panic

### Requirement: 其余的游戏包

包表 SHALL 还有记分板、队伍、boss 条、世界边界、路径点、命令树和补全、难度、游戏规则、刻速、转服、对话框、配方书、进度、统计和其余实体、声音、光照的包，名字照原版 26.3。原版里"编号决定有哪些字段"的包，字段和编号对不上的字节 SHALL 报错。

#### Scenario: 这些包都在

- **WHEN** 列出游戏阶段两个方向的包表
- **THEN** 下行有 `animate`、`award_stats`、`block_destruction`、`boss_event`、`change_difficulty`、`chunks_biomes`、`command_suggestions`、`commands`、`cooldown`、`custom_chat_completions`、`debug_sample`、`disguised_chat`、`initialize_border`、`light_update`、`mount_screen_open`、`move_vehicle`、`place_ghost_recipe`、`game_rule_values`、`player_chat`、`player_combat_end`、`player_combat_enter`、`player_look_at`、`player_rotation`、`recipe_book_add`、`recipe_book_remove`、`recipe_book_settings`、`select_advancements_tab`、`server_data`、`set_border_center`、`set_border_lerp_size`、`set_border_size`、`set_border_warning_delay`、`set_border_warning_distance`、`set_camera`、`set_display_objective`、`set_experience`、`set_objective`、`set_player_team`、`set_score`、`reset_score`、`sound_entity`、`stop_sound`、`swing_animation`、`tab_list`、`ticking_state`、`ticking_step`、`update_advancements`、`update_attributes`、`update_recipes`、`update_tags`、`projectile_power`、`waypoint`、`transfer`、`show_dialog`、`clear_dialog`、`post_effects`
- **AND** 上行有 `change_difficulty`、`change_game_mode`、`command_suggestion`、`container_slot_state_changed`、`lock_difficulty`、`recipe_book_change_settings`、`recipe_book_seen_recipe`、`seen_advancements`、`set_game_rule`、`spectator_action`、`teleport_to_entity`、`custom_click_action`

#### Scenario: 编号越界

- **WHEN** 解 `boss_event`、`set_objective`、`set_player_team`、`waypoint`，其中的操作编号比最大的大 1
- **THEN** 都报错

#### Scenario: 命令树往返

- **WHEN** 编码一棵命令树再解码：根下有 `tp`（重定向到 `teleport`）和 `teleport`，`teleport` 下有一个能执行、带补全来源的参数
- **THEN** 解出来的树和原来相等

#### Scenario: 命令树的下标越界

- **WHEN** 解一棵命令树，根、子节点或重定向的下标等于节点的个数
- **THEN** 三种都报错

#### Scenario: 命令树成环

- **WHEN** 解一棵命令树，两个节点互为子节点，或者两个节点互相重定向
- **THEN** 两种都报错

#### Scenario: 命令树重定向回祖先

- **WHEN** 解一棵命令树，根下有 `execute`，`execute` 下有 `run`，`run` 重定向回根
- **THEN** 解得出来

#### Scenario: 命令树的根不是根节点

- **WHEN** 解一棵命令树，根的下标指着一个字面量节点
- **THEN** 报错

#### Scenario: 大命令树查得快

- **WHEN** 解一棵有 65536 个节点的命令树，每个节点是下一个节点的父亲
- **THEN** 解得出来，用时不到 1 秒

#### Scenario: 命令补全的长度

- **WHEN** 编码一个 `command_suggestion`，命令有 32500 个字符或者 32501 个字符
- **THEN** 前一个编得出来，后一个报错

#### Scenario: 大包给出大小

- **WHEN** 造一个带 100 KiB 数据的 `chunks_biomes` 和一个带 100 KiB 光照的 `light_update`，问它们大约多少字节
- **THEN** 给出的数都不小于 100 KiB

#### Scenario: 和实体有先后的走实体通道

- **WHEN** 看下行 `animate`、`swing_animation`、`update_attributes`、`projectile_power`、`set_camera`、`sound_entity` 的登记
- **THEN** 都在 `Entity` 通道
