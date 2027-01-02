//! `attribute`，照抄原版 26.3 `AttributeCommand`。属性表和改过的值在 `sim::attribute`。
//! 参考 Horizon 833aa39ae 的 `world_cmds/attribute.rs`、`execute.rs`（`crates/horizon-client/src/game/administration/commands` 下）。
//! 改动：用本项目的 `Ctx::beside` 查目标名字和读写属性，回命令源世界发反馈。

use super::Res;
use crate::attribute::Attribute;
use crate::commands::args::Ty;
use crate::commands::attribute_nbt::{Living, with_living};
use crate::commands::{err, err_with};
use crate::hooks::command::Text;
use crate::commands::exec::Ctx;
use crate::commands::nbt::java_float;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::mob::attributes::{AttributeModifier, ModifierOperation};
use world::Identifier;

pub fn node() -> Node {
    let get = lit("get").run(value).then(arg("scale", Ty::Double).run(value));
    let base = lit("base")
        .then(lit("set").then(arg("value", Ty::Double).run(set_base)))
        .then(lit("get").run(base_value).then(arg("scale", Ty::Double).run(base_value)))
        .then(lit("reset").run(reset_base));
    let amount = arg("value", Ty::Double)
        .then(lit("add_value").run(add))
        .then(lit("add_multiplied_base").run(add))
        .then(lit("add_multiplied_total").run(add));
    let modifier = lit("modifier")
        .then(lit("add").then(arg("id", Ty::Id).then(amount)))
        .then(lit("remove").then(arg("id", Ty::Id).run(remove)))
        .then(lit("value").then(lit("get").then(arg("id", Ty::Id).run(modifier_value).then(arg("scale", Ty::Double).run(modifier_value)))));
    lit("attribute").then(arg("target", Ty::ENTITY).then(arg("attribute", Ty::Attribute).then(get).then(base).then(modifier)))
}

/// 选中的实体、它的名字和属性的显示名。
struct Aim {
    who: crate::commands::entity::EntityId,
    a: Attribute,
    name: Text,
    /// 属性的名字（`attribute.name.…`）。
    title: Text,
}

/// 不是活物、没有这种属性的报错（`getEntityWithAttribute`）。
fn aim(c: &mut Ctx, s: &Source, args: &Args) -> Res<Aim> {
    let who = c.entity(s, args.target("target")?)?;
    let id = args.str("attribute")?;
    let a = Attribute::from_id(id).ok_or_else(|| err("argument.resource.not_found", &[id, "minecraft:attribute"]))?;
    let title = Text::key(format!("attribute.name.{}", id.strip_prefix("minecraft:").unwrap_or(id)));
    let (name, has) = c.beside(who, |c| Ok((c.name(who), with_living(c.host, who, |l| l.has(a)))))?;
    match has {
        None => Err(err_with("commands.attribute.failed.entity", vec![name])),
        Some(false) => Err(err_with("commands.attribute.failed.no_attribute", vec![name, title])),
        Some(true) => Ok(Aim { who, a, name, title }),
    }
}

impl Aim {
    /// 对着这个实体做一件事。[`aim`] 查过它是活物。
    fn on<R>(&self, c: &mut Ctx, f: impl FnOnce(&mut dyn Living) -> R) -> Res<R> {
        c.beside(self.who, |c| {
            with_living(c.host, self.who, f)
                .ok_or_else(|| err_with("commands.attribute.failed.entity", vec![self.name.clone()]))
        })
    }
}

fn scaled(v: f64, a: &Args) -> i32 {
    (v * a.opt_num("scale").unwrap_or(1.0)) as i32
}

fn id_of(a: &Args) -> Res<Identifier> {
    let id = a.str("id")?;
    Identifier::parse(id).map_err(|_| err("argument.id.invalid", &[]))
}

fn value(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let v = t.on(c, |l| l.value(t.a))?;
    c.success_with(s, "commands.attribute.value.get.success", texts![t.title, t.name, java_float(v)]);
    Ok(scaled(v, a))
}

fn base_value(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let v = t.on(c, |l| l.base(t.a))?;
    c.success_with(s, "commands.attribute.base_value.get.success", texts![t.title, t.name, java_float(v)]);
    Ok(scaled(v, a))
}

fn set_base(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let v = a.num("value")?;
    t.on(c, |l| l.set_base(t.a, Some(v)))?;
    c.success_with(s, "commands.attribute.base_value.set.success", texts![t.title, t.name, java_float(v)]);
    Ok(1)
}

fn reset_base(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let v = t.on(c, |l| {
        l.set_base(t.a, None);
        l.base(t.a)
    })?;
    c.success_with(s, "commands.attribute.base_value.reset.success", texts![t.title, t.name, java_float(v)]);
    Ok(1)
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let id = id_of(a)?;
    let op = [ModifierOperation::AddValue, ModifierOperation::AddMultipliedBase].into_iter().find(|o| a.has(o.name())).unwrap_or(ModifierOperation::AddMultipliedTotal);
    let modifier = AttributeModifier { id, amount: a.num("value")?, operation: op };
    if t.on(c, |l| l.modifier(t.a, id))?.is_some() {
        return Err(err_with("commands.attribute.failed.modifier_already_present", texts![id.to_string(), t.title, t.name]));
    }
    t.on(c, |l| l.add(t.a, modifier))?;
    c.success_with(s, "commands.attribute.modifier.add.success", texts![id.to_string(), t.title, t.name]);
    Ok(1)
}

fn remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let id = id_of(a)?;
    if !t.on(c, |l| l.remove(t.a, id))? {
        return Err(err_with("commands.attribute.failed.no_modifier", texts![t.title, t.name, id.to_string()]));
    }
    c.success_with(s, "commands.attribute.modifier.remove.success", texts![id.to_string(), t.title, t.name]);
    Ok(1)
}

fn modifier_value(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = aim(c, s, a)?;
    let id = id_of(a)?;
    let Some(m) = t.on(c, |l| l.modifier(t.a, id))? else {
        return Err(err_with("commands.attribute.failed.no_modifier", texts![t.title, t.name, id.to_string()]));
    };
    c.success_with(s, "commands.attribute.modifier.value.get.success", texts![id.to_string(), t.title, t.name, java_float(m.amount)]);
    Ok(scaled(m.amount, a))
}
