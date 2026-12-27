//! client 层的受伤、重生事件场景测试（openspec 变更 mod-interaction-events，
//! 规格 `specs/interaction-events/spec.md`「玩家受伤事件」「玩家重生事件」，design.md D1、D2、D6、D14）。
//!
//! 覆盖：「玩家受伤事件 / 命令扣的血也触发」，「玩家重生事件」的 3 个场景。
//!
//! 约定：
//! - 用 `camera::Controller` 的玩家、物品栏、`Level` 和 `Life`，借它的 `respawn`（死亡界面的"重生"）；
//! - "世界推进一刻"照 client 每刻的先后：先 `hooks::life_tick`（受伤、死亡、重生的分发），再 `hooks::player_tick`；
//! - 测试模组写在本文件里，每个测试一张只含一个模组的列表（id 用 `rmc_test_a`，不和 `modtest` 的测试模组同装）；
//! - cargo 的测试多线程并行跑：处理器的记录放 `thread_local!`，每个测试开头清空；
//! - 期望值一律来自规格。

use crate::camera::Controller;
use crate::hooks;
use crate::testkit::Flat;
use glam::DVec3;
use sim::hooks::{AttachmentType, Cmd, Env, Holder, LivingDamagePost, ModDef, PlayerClone, PlayerTick, Prio, Registrar, build};
use sim::player::GameMode;
use sim::vitals::Cause;
use std::cell::RefCell;
use std::sync::Arc;

// ---------------- 记录 ----------------

/// 重生事件里看到的东西。
#[derive(Clone, Debug, PartialEq)]
struct Reborn {
    original_pos: DVec3,
    was_death: bool,
    /// 旧玩家附件里的 `rmc_test_a:counter`（没有时 None）。
    old_counter: Option<i32>,
    /// 新玩家（`ev.actor.player`）身上的 `rmc_test_a:counter`，没有时取默认值。
    new_counter: i32,
    /// 从上下文读新玩家（`ctx.data(Holder::Player, _)`）的 `rmc_test_a:counter`。
    new_counter_ctx: i32,
}

thread_local! {
    /// 受伤事件：(原因, 扣掉的血量)。
    static DAMAGES: RefCell<Vec<(Cause, f32)>> = const { RefCell::new(Vec::new()) };
    /// 玩家每刻事件里交过扣血命令没有。
    static DAMAGE_SENT: RefCell<bool> = const { RefCell::new(false) };
    /// 重生事件。
    static CLONES: RefCell<Vec<Reborn>> = const { RefCell::new(Vec::new()) };
}

fn clear_all() {
    DAMAGES.with(|l| l.borrow_mut().clear());
    DAMAGE_SENT.with(|s| *s.borrow_mut() = false);
    CLONES.with(|l| l.borrow_mut().clear());
}

fn damages() -> Vec<(Cause, f32)> {
    DAMAGES.with(|l| l.borrow().clone())
}

fn clones() -> Vec<Reborn> {
    CLONES.with(|l| l.borrow().clone())
}

// ---------------- 测试模组 ----------------

/// 在玩家每刻事件里只交一次"扣玩家 2 点血"，另一个处理器记下受伤事件。
fn init_damage(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| {
        let first = DAMAGE_SENT.with(|s| !std::mem::replace(&mut *s.borrow_mut(), true));
        if first {
            ctx.cmd(Cmd::Damage(2.0));
        }
    });
    r.on::<LivingDamagePost>(Prio::Normal, |ev, _| DAMAGES.with(|l| l.borrow_mut().push((ev.source, ev.new_damage))));
}
const DAMAGE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_damage };

/// 注册玩家附件 `rmc_test_a:counter`（整数，默认 0，随存档，不标死后保留），订阅重生事件并记下来。
fn init_clone_record(r: &mut Registrar) {
    let k = r.attachment::<i32>("counter", AttachmentType::builder(|| 0i32).serialize().build());
    r.on::<PlayerClone>(Prio::Normal, move |ev, ctx| {
        let seen = Reborn {
            original_pos: ev.original_pos,
            was_death: ev.was_death,
            old_counter: ev.original.get(k).copied(),
            new_counter: ev.actor.player.attachments.get(k).copied().unwrap_or(0),
            new_counter_ctx: ctx.data(Holder::Player, k),
        };
        CLONES.with(|l| l.borrow_mut().push(seen));
    });
}
const CLONE_RECORD: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_clone_record };

/// 同上的附件；重生事件里把旧附件里的值用"改附件"命令写到新玩家身上。
fn init_clone_carry(r: &mut Registrar) {
    let k = r.attachment::<i32>("counter", AttachmentType::builder(|| 0i32).serialize().build());
    r.on::<PlayerClone>(Prio::Normal, move |ev, ctx| {
        let v = ev.original.get(k).copied().unwrap_or(0);
        ctx.cmd(Cmd::set_data(Holder::Player, k, v));
    });
}
const CLONE_CARRY: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_clone_carry };

// ---------------- 测试环境 ----------------

/// 一个生存模式的 `Controller`（玩家在 `pos`）、测试世界，`Level` 装上只含 `m` 的事件总线；游戏刻从 0 数。
struct Rig {
    c: Controller,
    w: Flat,
    note: Option<sim::text::Text>,
    n: u64,
}

impl Rig {
    fn new(m: &ModDef, pos: DVec3) -> Self {
        let mut c = Controller::new(pos, GameMode::Survival);
        c.game.lv.set_hooks(Arc::new(build(&[m], &Env::default()).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}"))));
        Self { c, w: Flat::default(), note: None, n: 0 }
    }

    /// 世界推进一刻：先受伤、死亡、重生的分发，再玩家每刻事件（client 每刻的先后）。
    fn tick(&mut self) {
        let c = &mut self.c;
        hooks::life_tick(&mut c.game.life, &mut c.game.player, &mut c.game.inv, &mut self.w, &mut c.game.lv, &mut self.note);
        hooks::player_tick(self.n, &mut c.game.player, &mut c.game.inv, &mut self.w, &mut c.game.lv, &mut self.note);
        self.n += 1;
    }

    /// 已推进过 1 刻（活着时被看过）以后，玩家受魔法伤害致死，推进 1 刻（死亡被看到），点重生，再推进 1 刻。
    fn die_and_respawn(&mut self) {
        self.tick();
        self.c.game.player.hurt(Cause::Magic, f32::MAX);
        assert!(!self.c.game.player.alive(), "前提：玩家已死");
        self.tick();
        self.c.respawn();
        assert!(self.c.game.player.alive(), "前提：重生后玩家活着");
        self.tick();
    }
}

/// 规格里玩家死亡的位置。
const DEATH_POS: DVec3 = DVec3::new(10.5, 70.0, 10.5);

/// 用 `m` 建一个站在 `DEATH_POS` 的玩家。
fn at_death_pos(m: &ModDef) -> Rig {
    let mut r = Rig::new(m, DEATH_POS);
    r.c.game.player.pos = DEATH_POS;
    r.c.game.player.old_pos = DEATH_POS;
    r
}

// ---------------- 玩家受伤事件 ----------------

// interaction-events / 玩家受伤事件 / 命令扣的血也触发
#[test]
fn 命令扣的血也触发() {
    clear_all();
    let mut r = Rig::new(&DAMAGE, DVec3::new(0.5, 64.0, 0.5));
    r.tick();
    r.tick();
    assert!(DAMAGE_SENT.with(|s| *s.borrow()), "前提：玩家每刻事件里交过扣血命令");
    let got = damages();
    assert_eq!(got.len(), 1, "受伤事件应收到 1 次：{got:?}");
    assert_eq!(got[0].0, Cause::Magic, "原因应是魔法：{got:?}");
    assert_eq!(got[0].1, 2.0, "扣掉的血量应是 2：{got:?}");
}

// ---------------- 玩家重生事件 ----------------

// interaction-events / 玩家重生事件 / 带着旧位置
#[test]
fn 带着旧位置() {
    clear_all();
    let mut r = at_death_pos(&CLONE_RECORD);
    r.die_and_respawn();
    let got = clones();
    assert_eq!(got.len(), 1, "重生事件应一共收到 1 次：{got:?}");
    assert_eq!(got[0].original_pos, DEATH_POS, "旧位置应是 (10.5, 70, 10.5)：{got:?}");
    assert!(got[0].was_death, "\"因为死亡\"应是真：{got:?}");
}

// interaction-events / 玩家重生事件 / 读得到没保留的旧附件
#[test]
fn 读得到没保留的旧附件() {
    clear_all();
    let mut r = at_death_pos(&CLONE_RECORD);
    let k = r.c.game.lv.hooks.attachment::<i32>("rmc_test_a:counter").expect("事件总线里应有 rmc_test_a:counter");
    r.c.game.player.attachments.set_data(k, 5);
    r.die_and_respawn();
    let got = clones();
    assert_eq!(got.len(), 1, "重生事件应收到 1 次：{got:?}");
    assert_eq!(got[0].old_counter, Some(5), "从旧玩家的附件里应读到 5：{got:?}");
    assert_eq!(got[0].new_counter, 0, "从新玩家身上（ev.actor）应读到 0：{got:?}");
    assert_eq!(got[0].new_counter_ctx, 0, "从新玩家身上（ctx.data）应读到 0：{got:?}");
}

// interaction-events / 玩家重生事件 / 用命令把数据带到新玩家身上
#[test]
fn 用命令把数据带到新玩家身上() {
    clear_all();
    let mut r = at_death_pos(&CLONE_CARRY);
    let k = r.c.game.lv.hooks.attachment::<i32>("rmc_test_a:counter").expect("事件总线里应有 rmc_test_a:counter");
    r.c.game.player.attachments.set_data(k, 5);
    r.die_and_respawn();
    assert_eq!(r.c.game.player.attachments.get(k).copied(), Some(5), "重生并推进 1 刻以后，玩家的 rmc_test_a:counter 应是 5");
}
