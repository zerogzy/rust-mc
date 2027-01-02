//! 会恼怒一阵的生物。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/NeutralMob.java、world/entity/ai/goal/target/ResetUniversalAngerTargetGoal.java
//! 改动：恼怒记还剩几刻，不记到哪一刻为止。

use modapi::serde_json::{Map, Value};
use modapi::{EntityRef, GoalBehaviour, GoalCtx};

/// 还要恼怒几刻，对谁（`persistentAngerEndTime`、`persistentAngerTarget`）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Anger {
    pub time: i32,
    pub at: Option<EntityRef>,
    /// `at` 是玩家时他的 UUID（原版记的就是它）：他退出以后，编号会给下一个进来的人。
    pub who: Option<[i32; 4]>,
}

impl Anger {
    pub fn save(&self, out: &mut Map<String, Value>) {
        out.insert("AngerTime".into(), self.time.into());
    }

    pub fn read(&mut self, input: &Map<String, Value>) {
        self.time = input.get("AngerTime").and_then(Value::as_i64).unwrap_or(0).clamp(0, i32::MAX as i64) as i32;
    }

    /// 恨的那个现在是谁；是玩家、不在场时是 None。
    fn target(&self, c: &GoalCtx) -> Option<EntityRef> {
        match self.who {
            Some(who) => c.player_by_uuid(who),
            None => self.at,
        }
    }
}

/// `NeutralMob`：字段里带着恼怒的。
pub trait NeutralMob: 'static {
    fn anger(&self) -> &Anger;
    fn anger_mut(&mut self) -> &mut Anger;
}

fn get<T: NeutralMob>(c: &GoalCtx) -> Anger {
    c.data::<T>().map(|d| *d.anger()).unwrap_or_default()
}

fn set<T: NeutralMob>(c: &mut GoalCtx, f: impl FnOnce(&mut Anger)) {
    if let Some(d) = c.data_mut::<T>() {
        f(d.anger_mut());
    }
}

/// `isAngryAt`
pub fn is_angry_at<T: NeutralMob>(c: &GoalCtx, e: EntityRef) -> bool {
    let anger = get::<T>(c);
    c.can_attack(e) && (anger.target(c) == Some(e) || e.is_player() && anger.at.is_none() && anger.time > 0 && c.universal_anger())
}

/// `startPersistentAngerTimer`：20 到 39 秒。
fn start_anger<T: NeutralMob>(c: &mut GoalCtx) {
    let n = 400 + c.random_int(381);
    set::<T>(c, |a| a.time = n);
}

/// `stopBeingAngry`
fn stop_being_angry<T: NeutralMob>(c: &mut GoalCtx) {
    c.forget_last_hurt_by();
    set::<T>(c, |a| *a = Anger::default());
    c.set_target(None);
}

/// `updatePersistentAnger(level, true)`
pub fn update<T: NeutralMob>(c: &mut GoalCtx) {
    set::<T>(c, |a| a.time = (a.time - 1).max(0));
    let anger = get::<T>(c);
    let was = anger.target(c);
    let target = c.target();
    if let Some(e) = was
        && !e.is_player()
        && c.entity(e).is_none()
    {
        return stop_being_angry::<T>(c);
    }
    if let Some(t) = target {
        let who = c.player_uuid(t);
        set::<T>(c, |a| (a.at, a.who) = (Some(t), who));
        start_anger::<T>(c);
    }
    if anger.at.is_none() {
        return;
    }
    let calm = get::<T>(c).time == 0 && target.is_none();
    if calm || was.is_some_and(|e| c.forgives(e) || e.is_player() && c.entity(e).is_some() && !c.can_attack(e)) {
        stop_being_angry::<T>(c);
    }
}

/// `ResetUniversalAngerTargetGoal(this, false)`：规则 `universal_anger` 开着时，被玩家打了就对所有玩家恼怒。
pub struct ResetUniversalAnger<T>(Option<u32>, std::marker::PhantomData<fn(T)>);

impl<T> Default for ResetUniversalAnger<T> {
    fn default() -> Self {
        Self(None, std::marker::PhantomData)
    }
}

impl<T: NeutralMob> GoalBehaviour for ResetUniversalAnger<T> {
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        c.universal_anger() && c.last_hurt_by().is_some_and(|(e, at)| e.is_player() && self.0.is_none_or(|t| at > t))
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.0 = c.last_hurt_by().map(|h| h.1);
        stop_being_angry::<T>(c);
        start_anger::<T>(c);
    }
}
