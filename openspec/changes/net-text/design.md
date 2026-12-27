# 设计

## 现状

- 引擎的文字是 `hooks::command::Text`，有语言键、参数、一种颜色；`server::chat::component` 把它变成 `Component`。只要一路是 `Text`，客户端就能自己翻译。
- 断在 `Host::translate`：命令拿名字、拼一行话时先翻译成 `String`，再塞进参数。`Host::message`、`TitleCmd`、`cmd.chat` 收的也是字和一种颜色。
- `commands::component::Line`（几段字，各一种颜色）是记分板、队伍、血条存的名字。
- 客户端的 `Font::draw_fmt` 已经会画 § 码：颜色、粗体、斜体、下划线、删除线。

## D1 `Text`

照 `Component` 加 `Style`：

- `Style { color, bold, italic, underlined, strikethrough, obfuscated }`，每项都可以没写（跟着外面的）。`Text::Styled` 带的是它，不再是 `ChatFormatting`。
- `Translatable`、`TranslatableWith` 的键改成 `Cow<'static, str>`：`tellraw` 的 `translate`、`entity.…` 是运行时才有的。
- `Text::OrElse { text, fallback }`：没有这个键时把 `fallback` 当译文，照样填参数（`TranslatableContents.fallback`）。

`Text::with(key, 参数)` 是新的构造办法，参数是 `Vec<Text>`；都是原文时得到的仍是 `Translatable`，原来看 `args()` 的地方不受影响。

## D2 协议的 `Component`

`Styled` 带同样的 `Style`，加 `OrElse`。编码：第 3 种是一个 16 位数，每种样式两位（没写、是、否），颜色也占两位，写了颜色的后面跟颜色；第 4 种是 `OrElse`。收的一方只认 16 层，服务端写到快满时把剩下的写成原文。协议版本换成 21（20 是 `gen-handshake`）。

## D3 引擎

- `Host::message`、`send_to`、`broadcast` 收 `Text`；`Titled`（标题的命令）里也是 `Text`；`cmd.chat` 存 `Text`。
- `entity::display_name`、`Ctx::name`、`stack_name`、`Source::name` 返回 `Text`。在队里的照 `PlayerTeam.getFormattedName`：前缀、名字、后缀，外面套队伍的颜色。原来不带颜色，现在同原版。
- `component::resolve` 返回 `Text`，每一段的样式、语言键都留着；`ComponentUtils.resolve` 就是这样，只算选择器、分数、NBT。
- `Host::translate` 只剩要在服务端得到字的地方：控制台、日志、跟踪文件、`debug` 的文件；选择器按 `name=` 比较的是名字本身（`getPlainTextName`），原版也用服务端的语言（英语）。

## D4 记分板、血条

`Objective::display`、`Team::{display,prefix,suffix}`、`Score::display`、`NumberFormat::Fixed`、`BossBar::name` 从 `Line` 换成 `Text`。`NumberFormat::Styled` 照旧只有颜色。存档写成文字组件的 JSON（`ComponentSerialization`），读的时候也认旧的两种写法：一个字符串，和 `[[字, 颜色]…]`。

`sync/scoreboard.rs` 用 `chat::component` 和它的反面 `chat::text`，不再自己转。客户端的副本里存 `Text`，画的时候翻译。

## D5 客户端

`component::line(c, tr)` 把 `Component` 变成带 § 码的一行和这一行的底色，交给 `Font::draw_fmt`。规则：

- 每段前面写全自己的样式（`§r` 加颜色加格式），没有样式的整行不写码，和原来一样。
- 参数自己有样式时，参数后面写回外面的样式。
- 原文里自己带 § 码的照画（`StringDecomposer.iterateFormatted`），后面同样写回去。

聊天栏、进度提示折行用 `Gui::wrap_coded`，断行的规矩同 `Gui::wrap`，接着的一行开头补上还没完的码。标题、快捷栏上方、侧边栏、血条都用 `draw_fmt`。

断开的原因、日志用的 `component::text` 不带码。

## D6 快捷栏上方的提示

权威一侧的 `Out::Say`、`Out::Note`、`hands_on.note` 现在只有单人的客户端自己取。连着网络的玩家由 `Server::chat` 取走，变成 `Text`，用 `overlay` 的系统消息发给他。单人照旧直接取，不经包。

`Say` 的参数有物品、数、语言键，`Note` 里 `@` 开头的参数是语言键，都能写成 `Text`。动手时的提示（`interact::Event::Say`，森罗菜谱的「缺少：」这类译文里没有占位符的也在里面）由客户端自己预测出来，联机时照样显示，不经服务端。

服务端开随身界面（`Out::Open`）不走这里，联机时按开容器的包来。

## 风险

- 改动点多，漏一处就还是服务端的语言。守法：场景测试里服务端的语言表填成「服务端:键」，跑每一条会说话的命令，收到的包里不许出现「服务端:」。
