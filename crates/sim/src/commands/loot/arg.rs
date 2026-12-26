//! 命令参数里的战利品表、谓词、修饰器、槽来源：写 id，或者就地写一份（`ResourceOrIdArgument`、`SlotSourceArgument`）。

use super::read::P;
use super::{Cond, Func, Kind, Made, Table, cond, func};
use crate::commands::err;
use crate::commands::function::TagBook;
use crate::commands::slots::{self, SlotSource};
use crate::commands::snbt;
use crate::hooks::command::CommandError;
use crate::hooks::command::reader::Reader;
use std::fmt;
use std::sync::Arc;

type Res<T> = Result<T, CommandError>;

/// 读好的一份；写的是 id 时记着 id。
#[derive(Clone)]
pub(crate) struct LootArg {
    pub id: Option<String>,
    pub made: Made,
}

impl fmt::Debug for LootArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LootArg({})", self.id.as_deref().unwrap_or("…"))
    }
}

/// 树里写的种类和取的不一样：是写错了代码。
fn lost() -> CommandError {
    err("command.exception", &["参数的种类不对"])
}

impl LootArg {
    pub fn table(&self) -> Res<Arc<Table>> {
        if let Made::Table(t) = &self.made { Ok(t.clone()) } else { Err(lost()) }
    }

    pub fn func(&self) -> Res<Func> {
        if let Made::Func(f) = &self.made { Ok(f.clone()) } else { Err(lost()) }
    }

    pub fn cond(&self) -> Res<Cond> {
        if let Made::Cond(c) = &self.made { Ok(c.clone()) } else { Err(lost()) }
    }
}

/// `SlotSourceArgument.Result`：选哪些格子。
#[derive(Clone)]
pub(crate) struct SlotsArg {
    /// 报错时用的名字；就地写的没有。
    pub name: Option<String>,
    pub from: SlotSource,
}

impl fmt::Debug for SlotsArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SlotsArg({})", self.name.as_deref().unwrap_or("…"))
    }
}

/// `ResourceOrIdArgument.parse`
pub(crate) fn read(r: &mut Reader, kind: Kind, book: &TagBook) -> Res<LootArg> {
    // `Identifier.isAllowedInIdentifier`
    let by_id = r.peek().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | ':' | '/' | '.' | '-'));
    if by_id {
        let id = crate::commands::args::read_id(r)?;
        let Some(made) = book.loot.get(kind, &id, book) else {
            return Err(r.error("argument.resource_or_id.no_such_element", &[&id, &format!("minecraft:{}", kind.dir())]));
        };
        // 记着进了哪一份，绕回自己时查得出来
        let made = match made {
            Made::Cond(_) => Made::Cond(cond::follow(id.clone())),
            Made::Func(_) => Made::Func(func::follow(id.clone())),
            Made::Slots(_) => Made::Slots(slots::follow(id.clone())),
            m => m,
        };
        return Ok(LootArg { id: Some(id), made });
    }
    let t = snbt::read_tag(r)?;
    let p = P { book, old: false };
    let made = match kind {
        Kind::Table => p.table(&t, None).map(|t| Made::Table(Arc::new(t))),
        kind => p.make(kind, "", &t),
    };
    let made = made.map_err(|e| r.error("argument.resource_or_id.failed_to_parse", &[&e]))?;
    Ok(LootArg { id: None, made })
}

/// 读到空格为止。
fn word(r: &mut Reader) -> String {
    let w: String = r.text[r.cursor..].iter().take_while(|c| **c != ' ').collect();
    r.cursor += w.chars().count();
    w
}

/// `SlotSourceArgument.parse`
pub(crate) fn read_slots(r: &mut Reader, book: &TagBook) -> Res<SlotsArg> {
    let start = r.cursor;
    let name = word(r);
    if let Some(list) = slots::named(&name) {
        let from: SlotSource = Arc::new(move |e| e.p.container.map_or(Vec::new(), |p| slots::existing(e.c, p, &list)));
        return Ok(SlotsArg { name: Some(name), from });
    }
    r.cursor = start;
    let a = read(r, Kind::Slots, book)?;
    match a.made {
        Made::Slots(from) => Ok(SlotsArg { name: a.id, from }),
        _ => Err(lost()),
    }
}

/// `SlotArgument.parse`：正好一格。
pub(crate) fn read_slot(r: &mut Reader) -> Res<i32> {
    let name = word(r);
    match slots::named(&name).as_deref() {
        Some([one]) => Ok(*one),
        Some(_) => Err(r.error("slot.only_single_allowed", &[&name])),
        None => Err(r.error("slot.unknown", &[&name])),
    }
}
