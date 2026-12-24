//! json 里的一个值，带着所在的文件，报错用。

use serde_json::Value;
use structure::{BlockPos, Direction};

use super::blocks::{BlockId, State};
use crate::Error;

#[derive(Clone, Copy)]
pub(crate) struct Node<'a> {
    pub value: &'a Value,
    /// 所在的文件，如 `data/minecraft/worldgen/feature/oak.json`。
    pub path: &'a str,
}

/// 补上默认的命名空间。
pub(crate) fn full_name(name: &str) -> String {
    if name.contains(':') { name.into() } else { format!("minecraft:{name}") }
}

impl<'a> Node<'a> {
    pub fn error(&self, message: impl std::fmt::Display) -> Error {
        Error(format!("{}：{message}", self.path))
    }

    pub fn with(&self, value: &'a Value) -> Self {
        Self { value, path: self.path }
    }

    pub fn get(&self, name: &str) -> Option<Self> {
        self.value.get(name).map(|v| self.with(v))
    }

    pub fn field(&self, name: &str) -> Result<Self, Error> {
        self.get(name).ok_or_else(|| self.error(format!("缺字段 {name}")))
    }

    pub fn list(&self) -> Result<impl ExactSizeIterator<Item = Self> + use<'a>, Error> {
        let (list, node) = (self.value.as_array().ok_or_else(|| self.wrong("数组"))?, *self);
        Ok(list.iter().map(move |v| node.with(v)))
    }

    pub fn wrong(&self, want: &str) -> Error {
        self.error(format!("应该是{want}：{}", self.value.to_string().chars().take(80).collect::<String>()))
    }

    pub fn str(&self) -> Result<&'a str, Error> {
        self.value.as_str().ok_or_else(|| self.wrong("字符串"))
    }

    pub fn bool(&self) -> Result<bool, Error> {
        self.value.as_bool().ok_or_else(|| self.wrong("真假值"))
    }

    pub fn double(&self) -> Result<f64, Error> {
        self.value.as_f64().ok_or_else(|| self.wrong("数字"))
    }

    pub fn float(&self) -> Result<f32, Error> {
        Ok(self.double()? as f32)
    }

    pub fn long(&self) -> Result<i64, Error> {
        self.value.as_i64().or_else(|| self.value.as_f64().filter(|v| v.fract() == 0.0).map(|v| v as i64)).ok_or_else(|| self.wrong("整数"))
    }

    pub fn int(&self) -> Result<i32, Error> {
        self.long().ok().and_then(|v| i32::try_from(v).ok()).ok_or_else(|| self.wrong("整数"))
    }

    pub fn int_or(&self, name: &str, default: i32) -> Result<i32, Error> {
        self.get(name).map_or(Ok(default), |n| n.int())
    }

    /// 范围里的整数，两头都含。
    pub fn int_in(&self, low: i32, high: i32) -> Result<i32, Error> {
        self.int().ok().filter(|v| (low..=high).contains(v)).ok_or_else(|| self.wrong(&format!("{low} 到 {high} 的整数")))
    }

    /// `type` 字段，去掉 `minecraft:`。
    pub fn kind(&self) -> Result<&'a str, Error> {
        let kind = self.field("type")?.str()?;
        Ok(kind.strip_prefix("minecraft:").unwrap_or(kind))
    }

    pub fn unknown(&self, what: &str) -> Error {
        self.error(format!("不认识的{what}类型 {}", self.value["type"].as_str().unwrap_or("?")))
    }

    pub fn block(&self) -> Result<BlockId, Error> {
        let name = self.str()?;
        BlockId::by_name(&full_name(name)).ok_or_else(|| self.error(format!("没有方块 {name}")))
    }

    /// 方块状态：名字，或者 `{"id", "properties"}`。
    pub fn state(&self) -> Result<State, Error> {
        if self.value.is_string() {
            return Ok(self.block()?.default_state());
        }
        let mut state = self.field("id")?.block()?.default_state();
        if let Some(properties) = self.get("properties") {
            for (name, value) in properties.value.as_object().ok_or_else(|| properties.wrong("对象"))? {
                let value = self.with(value).str()?;
                state = state.try_with(name, value).ok_or_else(|| self.error(format!("{} 没有属性 {name}={value}", state.block().name())))?;
            }
        }
        Ok(state)
    }

    pub fn states(&self) -> Result<Vec<State>, Error> {
        let states = self.list()?.map(|n| n.state()).collect::<Result<Vec<_>, _>>()?;
        if states.is_empty() { Err(self.error("状态清单是空的")) } else { Ok(states) }
    }

    pub fn direction(&self) -> Result<Direction, Error> {
        Direction::by_name(self.str()?).ok_or_else(|| self.wrong("方向"))
    }

    pub fn directions(&self) -> Result<Vec<Direction>, Error> {
        self.list()?.map(|n| n.direction()).collect()
    }

    /// `[x, y, z]`。
    pub fn pos(&self) -> Result<BlockPos, Error> {
        let v = self.list()?.map(|n| n.int()).collect::<Result<Vec<_>, _>>()?;
        let [x, y, z] = v[..] else { return Err(self.wrong("三个整数")) };
        Ok(BlockPos::new(x, y, z))
    }

    pub fn offset(&self) -> Result<BlockPos, Error> {
        self.get("offset").map_or(Ok(BlockPos::ZERO), |n| n.pos())
    }
}
