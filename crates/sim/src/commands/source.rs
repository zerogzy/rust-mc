//! 执行者（`CommandSourceStack`）和结果回调（`CommandResultCallback`），照原版 26.3（design.md D1、D4）。

use super::coords::{self, Anchor};
use super::entity::{self, Entity, EntityId};
use super::nbt::Tag;
use super::path::NbtPath;
use super::Host;
use crate::hooks::command::{PermissionLevel, Text};
use glam::DVec3;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct Source {
    /// 执行地点的维度，可能和执行者所在维度不同。
    pub dimension: world::Identifier,
    pub entity: Option<EntityId>,
    /// 函数移除执行者后，仍可用 @s 取得原来的位置和维度。
    pub executor: Option<Rc<Cell<(world::Identifier, Entity)>>>,
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub anchor: Anchor,
    pub level: PermissionLevel,
    /// 不显示反馈（`withSuppressedOutput`）。
    pub silent: bool,
    /// 给它的话写进 `debug function` 的跟踪文件（`withSource(tracer)`）。
    pub traced: bool,
    /// 服务器的控制台发的（`CommandSource` 是服务器自己）：反馈总是收，不看规则。
    pub console: bool,
    /// 远程控制台（`RconConsoleSource`）：别的和控制台一样，名字是 `Rcon`，要不要告诉管理员另有设置。
    pub rcon: bool,
    pub callbacks: Vec<Callback>,
}

impl Source {
    /// 正换在上面的玩家（`me`，[`super::Commands::myself`]）发的命令。
    pub fn player(host: &dyn Host, me: EntityId, level: PermissionLevel) -> Self {
        let p = host.player();
        Self { dimension: host.level().dimension, entity: Some(me), executor: None, pos: p.pos, yaw: p.y_rot, pitch: p.x_rot, anchor: Anchor::Feet, level, silent: false, traced: false, console: false, rcon: false, callbacks: Vec::new() }
    }

    /// 每刻函数、排期函数的执行者（`ServerFunctionManager.getGameLoopSender`）。
    pub fn server(host: &dyn Host) -> Self {
        Self {
            dimension: host.level().dimension,
            entity: None,
            executor: None,
            pos: host.spawn_point(),
            yaw: 0.0,
            pitch: 0.0,
            anchor: Anchor::Feet,
            level: PermissionLevel::Gamemasters,
            silent: true,
            traced: false,
            console: false,
            rcon: false,
            callbacks: Vec::new(),
        }
    }

    /// 控制台（`MinecraftServer.createCommandSourceStack`）。
    pub fn console(host: &dyn Host) -> Self {
        Self::server(host).with(|s| (s.level, s.silent, s.console) = (PermissionLevel::Owners, false, true))
    }

    /// `RconConsoleSource.createCommandSourceStack`
    pub fn rcon(host: &dyn Host) -> Self {
        Self::console(host).with(|s| s.rcon = true)
    }

    /// 不是玩家、实体发的时候叫什么。
    pub fn own_name(&self) -> &'static str {
        if self.rcon { "Rcon" } else { "Server" }
    }

    pub fn as_entity(&self, dim: world::Identifier, e: Entity) -> Self {
        // 26.3 CommandSourceStack.withEntity：同一执行者沿用原引用，外层函数也能看到移除时的位置。
        if self.entity == Some(e.id) && self.snapshot(e.id).is_some() {
            return self.clone();
        }
        self.with(|s| {
            s.entity = Some(e.id);
            s.executor = Some(Rc::new(Cell::new((dim, e))));
        })
    }

    pub fn snapshot(&self, id: EntityId) -> Option<(world::Identifier, Entity)> {
        self.executor.as_deref().map(Cell::get).filter(|(_, e)| e.id == id)
    }

    pub fn with(&self, f: impl FnOnce(&mut Self)) -> Self {
        let mut s = self.clone();
        f(&mut s);
        s
    }

    /// `Anchor.apply(source)`
    pub fn anchor_pos(&self, host: &dyn Host) -> DVec3 {
        let eye = if self.anchor == Anchor::Eyes { self.entity.map_or(0.0, |e| entity::eye(host, e)) } else { 0.0 };
        self.pos + DVec3::Y * eye
    }

    /// `facing(pos)`
    pub fn facing(&self, host: &dyn Host, to: DVec3) -> Self {
        let (yaw, pitch) = coords::look(self.anchor_pos(host), to);
        self.with(|s| (s.yaw, s.pitch) = (yaw, pitch))
    }

    /// `at`
    pub fn at(&self, e: &Entity) -> Self {
        self.with(|s| (s.pos, s.yaw, s.pitch) = (e.pos, e.yaw, e.pitch))
    }

    /// `getDisplayName`
    pub fn name(&self, c: &super::Commands, host: &dyn Host) -> Text {
        self.entity.map_or_else(|| self.own_name().into(), |e| entity::display_name(c, host, e))
    }
}

/// `execute store … <类型>`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Num {
    Int,
    Float,
    Short,
    Long,
    Double,
    Byte,
}

impl Num {
    /// Java 的窄化：先变成 int（饱和）再截断。
    pub fn tag(self, v: f64) -> Tag {
        match self {
            Num::Int => Tag::Int(v as i32),
            Num::Float => Tag::Float(v as f32),
            Num::Short => Tag::Short(v as i32 as i16),
            Num::Long => Tag::Long(v as i64),
            Num::Double => Tag::Double(v),
            Num::Byte => Tag::Byte(v as i32 as i8),
        }
    }
}

/// 命令、函数有了结果时做什么（`CommandResultCallback`）。原版是闭包，这里写成枚举，由执行队列来做。
#[derive(Clone)]
pub(crate) enum Callback {
    /// `store … score`；`result` 为假时存成败。
    Score { names: Rc<[String]>, objective: Rc<str>, result: bool },
    /// `store … storage`
    /// `execute store … entity|block|storage`
    Data { dimension: world::Identifier, place: Rc<super::cmd::data::Place>, path: Rc<NbtPath>, num: Num, scale: f64, result: bool },
    /// `execute store … bossbar`：存成上限还是值。
    Bar { id: Rc<str>, max: bool, result: bool },
    /// 记进 `Outcome::results`。
    Top,
    /// 几个函数的结果加起来（`FunctionCommand` 的 `Accumulator`）。
    Sum(Rc<Cell<Option<i32>>>),
    /// `execute if|unless function`：结果合适时把执行者放进通过的名单。
    Cond { expected: bool, source: Rc<Source>, out: Rc<RefCell<Vec<Source>>> },
    /// `commands.function.result` 的反馈：哪个函数、告诉谁。
    FunctionResult(Rc<str>, Rc<Source>),
}
