//! 命令引擎里一人一份的东西（openspec 变更 multi-player、commands-online design.md D6）。引擎里总有一个人换在上面
//! （[`Commands::myself`]），别人的那一份在宿主手里；换谁上来就把谁的换进来。
//!
//! 标签、多出来的 NBT、谁骑着谁按实体编号记在共用的表里，换人时不动，人离开时才拿走：编号会给后来的人用。

use super::entity::EntityId;
use super::nbt::{Compound, Tag};
use super::{Commands, Host, Watching, advancement, criteria, snbt};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::mem::swap;
use std::sync::Arc;

/// 一个没轮到的人的那一份。
#[derive(Default)]
pub struct Own {
    watching: Option<Watching>,
    recipes: Arc<BTreeSet<String>>,
    seen: criteria::Seen,
    progress: advancement::Progress,
    watch: advancement::Watch,
    /// 他的进度是照第几次读的数据包听的。
    listening: u32,
    /// 他身上的后处理效果。
    effects: Vec<String>,
    /// 不在场时他的标签和多出来的 NBT；在场时是空的，在共用的表里。
    tags: BTreeSet<String>,
    extra: Compound,
}

impl Commands {
    /// 和 `o` 对换。`Own` 在这里穷举拆开：加了字段不换就编译不过。
    pub fn trade(&mut self, o: &mut Own) {
        let Own { watching, recipes, seen, progress, watch, listening, effects, tags: _, extra: _ } = o;
        swap(&mut self.watching, watching);
        swap(&mut self.recipes, recipes);
        swap(&mut self.seen, seen);
        swap(&mut self.progress, progress);
        swap(&mut self.watch, watch);
        swap(&mut self.listening, listening);
        swap(&mut self.display.effects, effects);
    }

    /// `id` 这个玩家进来了：把他带着的标签和 NBT 放进共用的表。
    pub fn meet(&mut self, id: u32, o: &mut Own) {
        let (id, tags, extra) = (EntityId::Player(id), std::mem::take(&mut o.tags), std::mem::take(&mut o.extra));
        if !tags.is_empty() {
            self.tags.insert(id, tags);
        }
        if !extra.is_empty() {
            self.extra.insert(id, extra);
        }
    }

    /// `id` 这个玩家走了：他的标签和 NBT 放进 `o` 带走，和他有关的骑乘散开。
    pub fn part(&mut self, id: u32, o: &mut Own) {
        let id = EntityId::Player(id);
        self.unlink(id);
        o.tags = self.tags.remove(&id).unwrap_or_default();
        o.extra = self.extra.remove(&id).unwrap_or_default();
    }

    /// 正换在上面的那个人要写进他自己存档的：标签、多出来的 NBT、学会的配方、进度、后处理效果。都没有是 None。
    pub fn save_own(&self) -> Option<Value> {
        let me = self.myself();
        let mut v = serde_json::Map::new();
        if let Some(t) = self.tags.get(&me).filter(|t| !t.is_empty()) {
            v.insert("tags".into(), json!(t));
        }
        if let Some(c) = self.extra.get(&me).filter(|c| !c.is_empty()) {
            v.insert("extra".into(), json!(Tag::Compound(c.clone()).to_string()));
        }
        if !self.recipes.is_empty() {
            v.insert("recipes".into(), json!(*self.recipes));
        }
        if !self.display.effects.is_empty() {
            v.insert("post_effects".into(), json!(self.display.effects));
        }
        v.extend(self.save_progress().map(|p| ("advancements".to_string(), p)));
        (!v.is_empty()).then_some(Value::Object(v))
    }

    /// 读 [`Self::save_own`] 存的，放回正换在上面的那个人身上。读不懂的当成没有，写日志。
    pub fn restore_own(&mut self, v: &Value) {
        let me = self.myself();
        let list = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string));
        let tags: BTreeSet<String> = list("tags").collect();
        if !tags.is_empty() {
            self.tags.insert(me, tags);
        }
        if let Some(s) = v["extra"].as_str() {
            match snbt::parse(s) {
                Ok(Tag::Compound(c)) => _ = self.extra.insert(me, c),
                _ => world::log::warn("玩家存档的命令数据里 extra 读不懂".to_string()),
            }
        }
        self.recipes = Arc::new(list("recipes").collect());
        self.display.effects = list("post_effects").collect();
        self.restore_progress(v.get("advancements"));
        self.seen = criteria::Seen::loaded();
    }

    /// 正换在上面的人刚做完一段：这一段里的击杀、进度算他的。
    pub fn settle_own(&mut self, host: &mut dyn Host) {
        self.track(host);
        self.settle(host);
    }

    /// 每刻一次，给 0 号位以外的人（0 号位的在 [`Commands::tick`] 里）。
    pub fn own_tick(&mut self, host: &mut dyn Host) {
        if self.listening != self.loads {
            self.relisten();
        }
        self.track(host);
        // 有谁在听就得记
        let on = host.level().notes.on;
        self.notice(host);
        host.level_mut().notes.on |= on;
    }
}
