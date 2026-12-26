//! `/carryon`（openspec 变更 mod-config-commands，design.md D9）。
//!
//! 照抄 Carry On 2.12.4（carryon-neoforge-26.3-2.12.4.jar）的字节码 `tschipp/carryon/common/command/CommandCarryOn`。
//! 改动：`place` 到下一刻才放；`debug` 的 NBT 写内部数据的调试文字，模型替换和自定义条件没有实现，所以没有那两行；不写进日志。
//! 照搬的现象：`clear`、`place` 数的是目标玩家的人数，空着手也算。

use crate::data::{Carry, Data};
use modapi::{ArgumentType, CommandSource};
use modapi::{Cmd, CommandContext, CommandError, Effect, Holder, PermissionLevel, Registrar, Text, argument, literal, reg};

fn gamemaster(s: &CommandSource) -> bool {
    s.has_permission(PermissionLevel::Gamemasters)
}

/// `CommandCarryOn.register`
pub fn register(r: &mut Registrar, d: Data) {
    r.register_commands(move |disp| {
        disp.register(
            literal("carryon")
                .then(literal("debug").executes(move |c| debug(c, d)))
                .then(literal("clear").executes(move |c| clear(c, d, 1)))
                .then(literal("clear").then(argument("target", ArgumentType::Players).requires(gamemaster).executes(move |c| {
                    let n = c.get_players("target")?.len();
                    clear(c, d, n)
                })))
                .then(literal("place").requires(gamemaster).executes(move |c| place(c, d, 1)))
                .then(literal("place").then(argument("target", ArgumentType::Players).requires(gamemaster).executes(move |c| {
                    let n = c.get_players("target")?.len();
                    place(c, d, n)
                }))),
        );
    });
}

/// `Cleared 1 Item!`、`Cleared 2 Items!`
fn counted(verb: &str, n: usize) -> Text {
    Text::literal(if n == 1 { format!("{verb} 1 Item!") } else { format!("{verb} {n} Items!") })
}

/// `handleClear`：搬着的东西直接没了；缓慢只在搬着东西时去掉。单人游戏里目标玩家就是执行者。
fn clear(c: &mut CommandContext, d: Data, n: usize) -> Result<i32, CommandError> {
    if !c.ctx.data(Holder::Player, d.carry).is_none() {
        c.ctx.cmd(Cmd::RemoveEffect(Effect::Slowness));
    }
    c.ctx.cmd(d.set_carry(Carry::None));
    c.send_success(counted("Cleared", n));
    Ok(1)
}

/// `handlePlace`、`PlacementHandler.placeCarried`：缓慢总是去掉。
fn place(c: &mut CommandContext, d: Data, n: usize) -> Result<i32, CommandError> {
    let s = c.ctx.data(Holder::Player, d.state);
    c.ctx.cmd(d.set_state(crate::data::State { place: true, ..s }));
    c.ctx.cmd(Cmd::RemoveEffect(Effect::Slowness));
    c.send_success(counted("Placed", n));
    Ok(1)
}

/// `handleDebug`
fn debug(c: &mut CommandContext, d: Data) -> Result<i32, CommandError> {
    let lines = match c.ctx.data(Holder::Player, d.carry) {
        Carry::None => return Ok(0),
        Carry::Block(b) => {
            let full = reg().full_id(b.state);
            // `Block.toString` 是 Block{全名}，`BlockState.toString` 后面再接 [属性]
            let (name, props) = full.split_at(full.find('[').unwrap_or(full.len()));
            [format!("Block: Block{{{name}}}"), format!("BlockState: Block{{{name}}}{props}"), format!("NBT: {:?}", b.entity)]
        }
        Carry::Entity(m) => {
            let m = &m.0;
            let name = m.kind.spec().name;
            let key = name.split_once(':').map_or_else(|| format!("entity.minecraft.{name}"), |(ns, p)| format!("entity.{ns}.{p}"));
            [format!("Entity: {name}/{}", m.id), format!("Entity Name: {key}"), format!("NBT: {m:?}")]
        }
    };
    for l in lines {
        c.send_success(Text::literal(l));
    }
    Ok(1)
}
