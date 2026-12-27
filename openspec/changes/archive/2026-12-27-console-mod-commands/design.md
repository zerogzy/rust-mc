# 设计

## D1 执行者可以没有玩家

`CommandSource.actor` 是 `Option`。`CommandSource::player()` 对着 `getPlayerOrException`，没有时返回 `permissions.requires.player`。控制台的名字是 `Server`，4 级。没有玩家时 `Holder::Player` 的附件都是默认值，指令不许交出改玩家的命令：每个改玩家的执行函数开头先调 `player()?`，和原件调 `getPlayerOrException` 的地方一致。

## D2 对选到的玩家做

`CommandBuilder::executes_on(参数名, f)`。宿主先问 `CommandDispatcher::targets` 这一行写的是谁（`Who`：名字、`@p`、`@a`、`@r`、`@s`），到在场的人里找，逐个 `Game::as_player` 换上来跑 `f`。`f` 里的执行者就是他，所以现有的执行函数不用改；权限还是发命令的人的。

- 解析、条件、报错都照原来的走：写错了的 `targets` 返回 None，交给 `execute` 报。
- 一个都没选到：不跑，报 `argument.entity.notfound.player`。
- 只有 `@a` 选得到死着的（`EntitySelectorParser`）；控制台的 `@p` 从世界出生点量，`@s` 选不到人。
- 有一个人出错就停下，前面做了的留着，错误只报一次。
- 每人一份反馈，都给发命令的人。原件把几个人合成一句的（`kit give`、`carryon clear`）这里一人一句。

没采用"把目标玩家交给执行函数"：执行函数交出的命令（`Cmd`）没有写给谁，全都要改形状，而按人换上来跑是命令引擎已经在用的办法。

## D3 控制台

`Game::execute_console` 先看第一个词是不是模组注册的，是就走 `run_mod`，返回和原版命令一样的 `Outcome`，显示、报错写成一行都不用另写。
