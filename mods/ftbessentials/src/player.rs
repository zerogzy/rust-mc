//! 改玩家状态的指令、随身界面、帽子。
//! 照 commands/groups/{CheatCommands,MiscCommands}.java、commands/impl/cheat/{SpeedCommand,VirtualInventoryCommand}.java。

use crate::data::Keys;
use crate::gamemaster;
use modapi::{Abilities, Actor, ArgumentType, Cmd, CommandContext, CommandDispatcher, CommandError, Ctx, GameMode, Identifier, Text, VanillaMenu, argument, literal};

/// `FTBEssentials.essentialsId("speed_boost")`
fn speed_id() -> Identifier {
    Identifier::of("ftbessentials", "speed_boost").expect("名字合法")
}

pub fn register(d: &mut CommandDispatcher, k: Keys) {
    // SimpleCommandPlayer：自己，或者指定的玩家
    type Action = fn(&mut CommandContext, Keys) -> Result<i32, CommandError>;
    let on_player: [(&str, Action); 5] = [("heal", heal), ("feed", feed), ("extinguish", extinguish), ("fly", fly), ("god", god)];
    for (name, action) in on_player {
        let target = argument("target", ArgumentType::Player).executes_on("target", move |c| action(c, k));
        d.register(literal(name).requires(gamemaster).then(target).executes(move |c| action(c, k)));
    }
    d.register(literal("enderchest").executes(ender_chest).then(argument("target", ArgumentType::Player).requires(gamemaster).executes(|c| {
        // 看别人的末影箱还不行；控制台先报下面这句
        if c.source.actor.is_some() {
            c.get_player("target")?;
        }
        ender_chest(c)
    })));

    let player = argument("player", ArgumentType::Player).executes_on("player", move |c| set_speed(c, k));
    let percent = argument("boost_percent", ArgumentType::Integer { min: -100, max: 2000 }).requires(gamemaster).executes(move |c| set_speed(c, k)).then(player);
    d.register(literal("speed").then(percent).executes(move |c| {
        c.source.player()?;
        let now = k.speed(c.ctx);
        Ok(show_speed(c, now))
    }));

    d.register(
        literal("open")
            .requires(gamemaster)
            .then(literal("anvil").executes(|c| open(c, VanillaMenu::Anvil, "block.minecraft.anvil")))
            .then(literal("crafting").executes(|c| open(c, VanillaMenu::Crafting, "block.minecraft.crafting_table")))
            .then(literal("stonecutter").executes(|c| open(c, VanillaMenu::Stonecutter, "block.minecraft.stonecutter"))),
    );
    d.register(literal("trashcan").executes(|c| open(c, VanillaMenu::Generic9x4, "sidebar_button.ftbessentials.trash_can")));
    d.register(literal("hat").requires(gamemaster).executes(|c| {
        c.source.player()?;
        // Cmd::SetInventorySlot 的编号：39 是头
        const HEAD: usize = 39;
        let s = c.source.server;
        let (hand, held, head) = (s.selected(), s.item(s.selected()), s.item(HEAD));
        c.ctx.cmd(Cmd::SetInventorySlot { slot: HEAD, stack: held });
        c.ctx.cmd(Cmd::SetInventorySlot { slot: hand, stack: head });
        Ok(1)
    }));
}

fn open(c: &mut CommandContext, menu: VanillaMenu, title: &'static str) -> Result<i32, CommandError> {
    c.source.player()?;
    c.ctx.cmd(Cmd::OpenMenu { menu, title: Some(Text::translatable(title, &[])) });
    Ok(1)
}

/// `CheatCommands.enderChest`：控制台发的说打不开。
fn ender_chest(c: &mut CommandContext) -> Result<i32, CommandError> {
    if c.source.actor.is_none() {
        c.send_failure(Text::translatable("ftbessentials.enderchest.unable", &[]));
        return Ok(0);
    }
    open(c, VanillaMenu::EnderChest, "container.enderchest")
}

fn heal(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    c.source.player()?;
    c.ctx.cmd(Cmd::SetHealth(f32::MAX));
    feed(c, k)?;
    extinguish(c, k)?;
    c.ctx.cmd(Cmd::RemoveAllEffects);
    Ok(1)
}

fn feed(c: &mut CommandContext, _: Keys) -> Result<i32, CommandError> {
    c.source.player()?;
    c.ctx.cmd(Cmd::Eat { food: 40, saturation: 40.0 });
    Ok(1)
}

fn extinguish(c: &mut CommandContext, _: Keys) -> Result<i32, CommandError> {
    c.source.player()?;
    c.ctx.cmd(Cmd::ClearFire);
    Ok(1)
}

fn fly(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    let me = c.source.player()?.player;
    let mut data = k.player(c.ctx);
    data.fly = !data.fly;
    // 关掉时只有生存模式马上停飞；创造、旁观的飞行不归这个开关管
    let land = !data.fly && me.mode == GameMode::Survival;
    c.ctx.cmd(Cmd::SetAbilities(Abilities { may_fly: Some(data.fly), flying: land.then_some(false), ..Default::default() }));
    c.ctx.cmd(Cmd::Overlay(Text::translatable(if data.fly { "ftbessentials.flight.enabled" } else { "ftbessentials.flight.disabled" }, &[])));
    c.ctx.cmd(k.save_player(data));
    Ok(1)
}

fn god(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    c.source.player()?;
    let mut data = k.player(c.ctx);
    data.god = !data.god;
    c.ctx.cmd(Cmd::SetAbilities(Abilities { invulnerable: Some(data.god), ..Default::default() }));
    c.ctx.cmd(Cmd::Overlay(Text::translatable(if data.god { "ftbessentials.god_mode.enabled" } else { "ftbessentials.god_mode.disabled" }, &[])));
    c.ctx.cmd(k.save_player(data));
    Ok(1)
}

fn set_speed(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    c.source.player()?;
    let amount = Some(c.get_integer("boost_percent") as f32 / 100.0).filter(|m| *m != 0.0);
    c.ctx.cmd(Cmd::SetSpeedModifier { id: speed_id(), amount });
    c.ctx.cmd(k.save_speed(amount));
    Ok(show_speed(c, amount))
}

/// `SpeedCommand.showSpeed`
fn show_speed(c: &mut CommandContext, amount: Option<f32>) -> i32 {
    let name = Text::literal(c.source.name);
    c.send_success(match amount {
        Some(m) => {
            // 原件先变成 double 再乘 100、去掉小数：29% 显示 28
            let percent = (f64::from(m) * 100.0) as i32;
            let args = vec![name, Text::translatable("attribute.name.movement_speed", &[]), Text::Literal(percent.to_string())];
            Text::with("ftbessentials.speed_boost", args)
        }
        None => Text::with("ftbessentials.speed_boost.none", vec![name]),
    });
    1
}

/// `FTBEEventHandler.playerTickPost`：该有的飞行、无敌、速度没有时补上（读档、重生以后）。
pub fn keep_abilities(actor: &Actor, ctx: &mut Ctx, k: Keys) {
    let (data, p) = (k.player(ctx), actor.player);
    if data.fly && !p.wings || data.god && !p.god {
        ctx.cmd(Cmd::SetAbilities(Abilities { may_fly: data.fly.then_some(true), invulnerable: data.god.then_some(true), flying: None }));
    }
    if let Some(m) = k.speed(ctx)
        && !p.speed_modifiers.iter().any(|(id, _)| *id == speed_id())
    {
        ctx.cmd(Cmd::SetSpeedModifier { id: speed_id(), amount: Some(m) });
    }
}
