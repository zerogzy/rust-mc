//! 套件。照 commands/impl/kit/{KitCommand,GiveMeKitCommand}.java、kit/{Kit,KitManager}.java、util/InventoryUtil.java。

use crate::data::{Keys, Kit, Kits, PlayerData, now};
use crate::places::focused_block;
use crate::{duration, gamemaster};
use modapi::{Actor, ArgumentType, ChatFormatting, Cmd, CommandBuilder, CommandContext, CommandDispatcher, CommandError, Ctx, Holder, SavedStacks, Slot, Text, argument, literal};

/// 看着的方块最远多远。
const REACH: f64 = 5.5;

pub fn register(d: &mut CommandDispatcher, k: Keys) {
    let word = || argument("name", ArgumentType::Word);
    let kit_name = move || word().suggests(move |s| s.level_data(k.kits).into_keys().collect());
    let cooldown = || argument("cooldown", ArgumentType::Greedy).suggests(|_| duration::suggestions());
    // 三种建法：名字，后面可以跟冷却
    type Create = fn(&mut CommandContext, Keys, i64) -> Result<i32, CommandError>;
    let create = move |name: &str, f: Create| -> CommandBuilder {
        literal(name).then(word().executes(move |c| f(c, k, 0)).then(cooldown().executes(move |c| {
            let secs = duration::seconds(c.get_string("cooldown"))?;
            f(c, k, secs)
        })))
    };
    d.register(
        literal("kit")
            .requires(gamemaster)
            .then(create("create_from_player_inv", |c, k, secs| create_from_player(c, k, secs, 36)))
            .then(create("create_from_player_hotbar", |c, k, secs| create_from_player(c, k, secs, 9)))
            .then(create("create_from_block_inv", create_from_block))
            .then(literal("delete").then(kit_name().executes(move |c| delete(c, k))))
            .then(literal("list").executes(move |c| list(c, k)))
            .then(literal("show").then(kit_name().executes(move |c| show(c, k))))
            .then(literal("give").then(argument("players", ArgumentType::Players).then(kit_name().executes(move |c| {
                c.get_players("players")?;
                give(c, k)
            }))))
            .then(literal("put_in_block_inv").then(kit_name().executes(move |c| put_in_block(c, k))))
            .then(literal("cooldown").then(kit_name().then(cooldown().executes(move |c| modify_cooldown(c, k)))))
            .then(literal("reset_cooldown").then(
                kit_name()
                    .executes(move |c| {
                        let name = reset_cooldown(c, k)?;
                        Ok(done(c, "ftbessentials.kit.cooldown_reset_all", &[&name]))
                    })
                    .then(argument("player", ArgumentType::Player).executes(move |c| {
                        c.get_player("player")?;
                        let name = reset_cooldown(c, k)?;
                        Ok(done(c, "ftbessentials.kit.cooldown_reset", &[&name, &c.source.uuid()]))
                    }))
                    .then(argument("id", ArgumentType::Uuid).executes(move |c| {
                        let id = c.get_string("id").to_string();
                        find(&kits(c.ctx, k), c.get_string("name"))?;
                        if id != c.source.uuid() {
                            return Err(error("ftbessentials.unknown_player_id", &[&id]));
                        }
                        let name = reset_cooldown(c, k)?;
                        Ok(done(c, "ftbessentials.kit.cooldown_reset", &[&name, &id]))
                    })),
            ))
            .then(literal("set_autogrant").then(kit_name().then(argument("grant", ArgumentType::Bool).executes(move |c| {
                let (name, grant) = (c.get_string("name").to_string(), c.get_bool("grant"));
                change(c, k, &name, |kit| kit.auto_grant = grant)?;
                Ok(done(c, "ftbessentials.kit.autogrant_modified", &[&name, &grant.to_string()]))
            })))),
    );
    // 单人里没有权限节点（ftbessentials.give_me_kit.<名字>），不到 2 级的都领不了
    let mine = word().suggests(move |s| if gamemaster(s) { s.level_data(k.kits).into_keys().collect() } else { Vec::new() });
    d.register(literal("give_me_kit").then(mine.executes(move |c| {
        if !gamemaster(c.source) {
            return Err(error("ftbessentials.kit.no_permission", &[c.get_string("name")]));
        }
        give(c, k)
    })));
}

fn kits(ctx: &Ctx, k: Keys) -> Kits {
    ctx.data(Holder::Level, k.kits)
}

fn error(key: &'static str, args: &[&str]) -> CommandError {
    CommandError::new(Text::translatable(key, args))
}

/// 一行黄字，返回 1。
fn done(c: &mut CommandContext, key: &'static str, args: &[&str]) -> i32 {
    c.send_success(Text::translatable(key, args).color(ChatFormatting::Yellow));
    1
}

fn find<'a>(kits: &'a Kits, name: &str) -> Result<&'a Kit, CommandError> {
    kits.get(name).ok_or_else(|| error("ftbessentials.kit.no_such_kit", &[name]))
}

/// 改一个套件（`KitManager.addKit(kit, true)`）。
fn change(c: &mut CommandContext, k: Keys, name: &str, f: impl FnOnce(&mut Kit)) -> Result<(), CommandError> {
    let mut kits = kits(c.ctx, k);
    find(&kits, name)?;
    f(kits.get_mut(name).expect("刚找到"));
    c.ctx.cmd(k.save_kits(kits));
    Ok(())
}

// ---------------- 建、删 ----------------

/// `KitManager.createKit`：先看有没有东西，再看重不重名。
fn create(kits: &mut Kits, name: &str, items: impl IntoIterator<Item = Slot>, cooldown: i64) -> Result<(), CommandError> {
    let items: Vec<_> = items.into_iter().flatten().collect();
    if items.is_empty() {
        return Err(error("ftbessentials.kit.no_items", &[]));
    }
    if kits.contains_key(name) {
        return Err(error("ftbessentials.kit.already_exists", &[name]));
    }
    kits.insert(name.to_string(), Kit { items: SavedStacks(items), cooldown, auto_grant: false });
    Ok(())
}

/// 物品栏的前 `slots` 格。
fn create_from_player(c: &mut CommandContext, k: Keys, secs: i64, slots: usize) -> Result<i32, CommandError> {
    let name = c.get_string("name").to_string();
    let mut kits = kits(c.ctx, k);
    create(&mut kits, &name, (0..slots).map(|i| c.source.server.item(i)), secs)?;
    c.ctx.cmd(k.save_kits(kits));
    Ok(done(c, "ftbessentials.kit.created", &[&name]))
}

/// 看着的容器。没有物品处理器的方块当成空的。
fn create_from_block(c: &mut CommandContext, k: Keys, secs: i64) -> Result<i32, CommandError> {
    let name = c.get_string("name").to_string();
    let (pos, face) = focused_block(c, REACH)?;
    c.with_level(move |l| {
        let mut kits = l.level_data(k.kits);
        create(&mut kits, &name, l.items(pos, face).unwrap_or_default(), secs)?;
        l.cmd(k.save_kits(kits));
        Ok(vec![Text::translatable("ftbessentials.kit.created", &[&name]).color(ChatFormatting::Yellow)])
    });
    Ok(1)
}

fn delete(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    // KitManager.deleteKit 连领取时间一起清
    let name = reset_cooldown(c, k)?;
    let mut kits = kits(c.ctx, k);
    kits.remove(&name);
    c.ctx.cmd(k.save_kits(kits));
    Ok(done(c, "ftbessentials.kit.deleted", &[&name]))
}

/// 清掉参数 `name` 这个套件的领取时间，返回它的名字；没有这个套件时报错。
fn reset_cooldown(c: &mut CommandContext, k: Keys) -> Result<String, CommandError> {
    let name = c.get_string("name").to_string();
    find(&kits(c.ctx, k), &name)?;
    let mut data = k.player(c.ctx);
    if data.kit_use_times.remove(&name).is_some() {
        c.ctx.cmd(k.save_player(data));
    }
    Ok(name)
}

fn modify_cooldown(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    let name = c.get_string("name").to_string();
    find(&kits(c.ctx, k), &name)?;
    let secs = duration::seconds(c.get_string("cooldown"))?;
    change(c, k, &name, |kit| kit.cooldown = secs)?;
    let time = if secs < 0 { Text::translatable("ftbessentials.kit.one_time", &[]) } else { Text::Literal(duration::pretty(secs)) };
    c.send_success(Text::TranslatableWith { key: "ftbessentials.kit.cooldown_modified", args: vec![Text::Literal(name), time] }.color(ChatFormatting::Yellow));
    Ok(1)
}

// ---------------- 看 ----------------

fn list(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    let kits = kits(c.ctx, k);
    c.send_success(Text::translatable("ftbessentials.kit.count", &[&kits.len().to_string()]).color(ChatFormatting::Aqua));
    for name in kits.keys() {
        c.send_success(Text::Literal(format!("• {name}")).color(ChatFormatting::Yellow));
    }
    Ok(1)
}

fn show(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    let name = c.get_string("name").to_string();
    let kits = kits(c.ctx, k);
    let kit = find(&kits, &name)?;
    let yellow = |s: String| Text::Literal(s).color(ChatFormatting::Yellow);
    c.send_success(Text::Literal("-".repeat(40)).color(ChatFormatting::Green));
    c.send_success(Text::TranslatableWith { key: "ftbessentials.kit_name", args: vec![yellow(name.clone())] }.color(ChatFormatting::Aqua));
    let mut lines = vec![match kit.cooldown {
        0 => Text::translatable("ftbessentials.kit.cooldown.none", &[]),
        1.. => Text::TranslatableWith { key: "ftbessentials.kit.cooldown", args: vec![yellow(duration::pretty(kit.cooldown))] },
        _ => Text::translatable("ftbessentials.kit.one_time", &[]),
    }];
    if kit.auto_grant {
        lines.push(Text::translatable("ftbessentials.kit.autogranted", &[]));
    }
    lines.push(Text::translatable("ftbessentials.kit.items", &[]));
    for line in lines {
        c.send_success(Text::Joined(vec![Text::literal("  "), line]).color(ChatFormatting::Aqua));
    }
    for s in &kit.items.0 {
        // ItemStack.getDisplayName 带方括号
        let parts = vec![Text::literal("  • "), Text::Literal(format!("{} x ", s.count)).color(ChatFormatting::White), Text::literal("["), Text::ItemName(*s), Text::literal("]")];
        c.send_success(Text::Joined(parts).color(ChatFormatting::Yellow));
    }
    Ok(1)
}

// ---------------- 给 ----------------

/// `Kit.checkForCooldown`：不能领时是报什么错。
fn on_cooldown(name: &str, kit: &Kit, data: &PlayerData, player: &str, now: i64) -> Option<CommandError> {
    if kit.cooldown == 0 {
        return None;
    }
    let last = data.kit_use_times.get(name).copied().unwrap_or(0);
    if kit.cooldown < 0 {
        return (last != 0).then(|| error("ftbessentials.kit.one_time_only", &[name, player]));
    }
    let left = kit.cooldown - (now - last) / 1000;
    (left > 0).then(|| error("ftbessentials.kit.on_cooldown", &[name, &duration::pretty(left)]))
}

/// `Kit.giveToPlayer`：物品交给玩家，放不下的掉在脚下，记下领取时间。
fn hand_out(name: &str, kit: &Kit, data: &mut PlayerData, ctx: &mut Ctx, now: i64) {
    for s in &kit.items.0 {
        ctx.cmd(Cmd::Give(*s));
    }
    if kit.cooldown != 0 {
        data.kit_use_times.insert(name.to_string(), now);
    }
}

fn give(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    let name = c.get_string("name").to_string();
    let kits = kits(c.ctx, k);
    let kit = find(&kits, &name)?;
    let (mut data, now) = (k.player(c.ctx), now());
    if let Some(e) = on_cooldown(&name, kit, &data, c.source.name, now) {
        return Err(e);
    }
    hand_out(&name, kit, &mut data, c.ctx, now);
    c.ctx.cmd(k.save_player(data));
    Ok(done(c, "ftbessentials.kit.gave_to_players", &[&name, "1"]))
}

/// `FTBEEventHandler.playerLoggedIn`：登录时发自动的，还在冷却的不出声。
pub fn auto_grant(_: &Actor, ctx: &mut Ctx, k: Keys) {
    let (mut data, now) = (k.player(ctx), now());
    let mut any = false;
    for (name, kit) in kits(ctx, k).iter().filter(|(_, kit)| kit.auto_grant) {
        if on_cooldown(name, kit, &data, "", now).is_none() {
            hand_out(name, kit, &mut data, ctx, now);
            any = true;
        }
    }
    if any {
        ctx.cmd(k.save_player(data));
    }
}

/// `InventoryUtil.putItemsInInventory`：放不下时停下报错，已经放进去的留着。
fn put_in_block(c: &mut CommandContext, k: Keys) -> Result<i32, CommandError> {
    let (pos, face) = focused_block(c, REACH)?;
    let name = c.get_string("name").to_string();
    let items = find(&kits(c.ctx, k), &name)?.items.0.clone();
    c.with_level(move |l| {
        if l.items(pos, face).is_none() {
            // 原件抛 IllegalArgumentException，原版接住后报这个
            return Err(error("command.failed", &[]));
        }
        for s in &items {
            if l.insert(pos, face, *s).is_some() {
                return Err(error("ftbessentials.kit.not_enough_space", &[]));
            }
        }
        Ok(vec![Text::translatable("ftbessentials.kit.added_items", &[&name]).color(ChatFormatting::Yellow)])
    });
    Ok(1)
}
