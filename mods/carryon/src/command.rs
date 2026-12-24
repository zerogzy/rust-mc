//! `/carryon`（openspec 变更 mod-config-commands，design.md D9）。
//!
//! 照抄 Carry On 2.12.4（carryon-neoforge-26.3-2.12.4.jar）的字节码 `tschipp/carryon/common/command/CommandCarryOn`。
//! 改动：搬着的东西还在引擎里，清掉和放下交给两个遗留命令；`debug` 的 NBT 写内部数据的调试文字，模型替换和自定义条件没有实现，
//! 所以没有那两行；不写进日志。
//! 照搬的现象：`clear`、`place` 数的是目标玩家的人数，空着手也算。

use modapi::client::render::Load;
use modapi::{Cmd, CommandContext, CommandError, Effect, PermissionLevel, Registrar, Text, argument, literal, reg};
use modapi::{ArgumentType, CommandSource};

fn gamemaster(s: &CommandSource) -> bool {
    s.has_permission(PermissionLevel::Gamemasters)
}

/// `CommandCarryOn.register`
pub fn register(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(
            literal("carryon")
                .then(literal("debug").executes(debug))
                .then(literal("clear").executes(|c| clear(c, 1)))
                .then(literal("clear").then(argument("target", ArgumentType::Players).requires(gamemaster).executes(|c| {
                    let n = c.get_players("target")?.len();
                    clear(c, n)
                })))
                .then(literal("place").requires(gamemaster).executes(|c| place(c, 1)))
                .then(literal("place").then(argument("target", ArgumentType::Players).requires(gamemaster).executes(|c| {
                    let n = c.get_players("target")?.len();
                    place(c, n)
                }))),
        );
    });
}

/// `Cleared 1 Item!`、`Cleared 2 Items!`
fn counted(verb: &str, n: usize) -> Text {
    Text::literal(if n == 1 { format!("{verb} 1 Item!") } else { format!("{verb} {n} Items!") })
}

/// `handleClear`：搬着的东西直接没了；缓慢只在搬着东西时去掉。单人游戏里目标玩家就是执行者。
fn clear(c: &mut CommandContext, n: usize) -> Result<i32, CommandError> {
    if c.legacy_carry.is_some() {
        c.ctx.cmd(Cmd::RemoveEffect(Effect::Slowness));
    }
    c.ctx.cmd(Cmd::LegacyCarryClear);
    c.send_success(counted("Cleared", n));
    Ok(1)
}

/// `handlePlace`、`PlacementHandler.placeCarried`：缓慢总是去掉。
fn place(c: &mut CommandContext, n: usize) -> Result<i32, CommandError> {
    c.ctx.cmd(Cmd::LegacyCarryPlace);
    c.ctx.cmd(Cmd::RemoveEffect(Effect::Slowness));
    c.send_success(counted("Placed", n));
    Ok(1)
}

/// `handleDebug`
fn debug(c: &mut CommandContext) -> Result<i32, CommandError> {
    let lines = match c.legacy_carry {
        None => return Ok(0),
        Some(Load::Block { id, inside, .. }) => {
            let full = reg().full_id(*id);
            // `Block.toString` 是 Block{全名}，`BlockState.toString` 后面再接 [属性]
            let (name, props) = full.split_at(full.find('[').unwrap_or(full.len()));
            [format!("Block: Block{{{name}}}"), format!("BlockState: Block{{{name}}}{props}"), format!("NBT: {inside:?}")]
        }
        Some(Load::Beast(m)) => {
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
