//! 模组物品的使用（openspec 变更 mod-item-actions，design.md D1～D6）：右键方块、对空使用、右键生物、吃完、提示文字时
//! 物品行为（[`ItemBehaviour`](crate::item_behavior::ItemBehaviour)）拿到的东西，和 client 调的派发函数。

use crate::behavior::{BlockCtx, Hit, InteractionResult};
use crate::hooks::Cmd;
use crate::item::{Slot, Stack};
use crate::item_behavior;
use crate::level::{Event, Level};
use crate::mob::Mob;
use crate::place::{Edits, Use};
use crate::player::{GameMode, Player};

// ---------------- 使用（D1～D4） ----------------

/// `use_on`、`use_item`、`interact_living_entity` 被调用时拿到的玩家和手上这一叠。世界另给（`BlockCtx`）。
pub struct ItemUse<'a> {
    player: &'a Player,
    player_id: u32,
    stack: Slot,
    offhand: bool,
    sneaking: bool,
    /// 物品栏 36 格和副手，没给就是空的。
    items: Option<&'a crate::hooks::PlayerItems>,
    transform: Option<Slot>,
    eat: bool,
    hold: Option<u32>,
    broken: bool,
    cmds: Vec<Cmd>,
}

impl<'a> ItemUse<'a> {
    /// 测试和派发函数用。
    pub fn new(player: &'a Player, stack: Slot, offhand: bool, sneaking: bool) -> Self {
        Self { player, player_id: 0, stack, offhand, sneaking, items: None, transform: None, eat: false, hold: None, broken: false, cmds: Vec::new() }
    }

    /// 使用物品的玩家。
    pub fn player(&self) -> &'a Player {
        self.player
    }

    /// 使用物品的玩家的实体编号，只有对空使用时有，别的是 0。
    pub fn player_id(&self) -> u32 {
        self.player_id
    }

    /// `Player.getProjectile`：能当弹药的（`supported`）在哪一格，次序照原版。创造模式找不到时原版给一支箭，这里照样是 None。
    pub fn projectile(&self, supported: impl Fn(&Stack) -> bool) -> Option<usize> {
        self.items?.projectile(supported)
    }

    /// 创造模式（`hasInfiniteMaterials`）。
    pub fn creative(&self) -> bool {
        self.player.mode == GameMode::Creative
    }

    /// 按着潜行（`isSecondaryUseActive`）。
    pub fn sneaking(&self) -> bool {
        self.sneaking
    }

    /// 是副手。
    pub fn offhand(&self) -> bool {
        self.offhand
    }

    /// 手上这一叠现在的样子。
    pub fn stack(&self) -> Slot {
        self.stack.clone()
    }

    /// 直接改手上这一格（原版改 `ItemStack` 本身，或者 `setItemInHand`）。
    pub fn set_stack(&mut self, s: Slot) {
        self.stack = s;
    }

    /// `ItemStack.shrink`：减 n 个，创造模式也减。
    pub fn shrink(&mut self, n: u8) {
        self.stack = self.stack.clone().and_then(|s| s.with(s.count.saturating_sub(n)));
    }

    /// `ItemStack.consume`：减 n 个，创造模式不减。
    pub fn consume(&mut self, n: u8) {
        if !self.creative() {
            self.shrink(n);
        }
    }

    /// `InteractionResult.Success.heldItemTransformedTo`：用完以后手上换成它。只在返回 `Success`、`Consume` 时生效；
    /// 创造模式右键方块时不生效。
    pub fn transform_to(&mut self, s: Slot) {
        self.transform = Some(s);
    }

    /// `ItemStack.hurtAndBreak`：掉 n 点耐久，坏掉时这一叠少 1 个、在玩家位置放坏掉的声音。返回坏没坏。
    /// 没有耐久的物品、创造模式什么都不做。
    pub fn hurt_and_break(&mut self, n: u16) -> bool {
        let Some(s) = self.stack.clone().filter(|s| s.durability() > 0 && !self.creative()) else { return false };
        let damage = s.damage.saturating_add(n);
        if damage < s.durability() {
            self.stack = Some(Stack { damage, ..s });
            return false;
        }
        self.stack = Stack { damage: 0, ..s }.with(s.count.saturating_sub(1));
        self.broken = true;
        true
    }

    /// `ItemStack.hurtWithoutBreaking`：掉 n 点耐久，最多损坏到上限减 1。
    pub fn hurt_without_breaking(&mut self, n: u16) {
        if let Some(s) = self.stack.clone().filter(|s| s.durability() > 0 && !self.creative()) {
            self.stack = Some(Stack { damage: s.damage.saturating_add(n).min(s.durability() - 1), ..s });
        }
    }

    /// 食物的默认 `Item.use`（`Consumable.startConsuming`）：吃得下就开始吃、返回 `Consume`，吃不下返回 `Fail`；
    /// 不是食物返回 `Pass`。
    pub fn start_consuming(&mut self) -> InteractionResult {
        let Some(f) = self.stack.clone().and_then(|s| crate::vitals::food(s.name())) else { return InteractionResult::Pass };
        if !self.player.can_eat(f.always) {
            return InteractionResult::Fail;
        }
        self.eat = true;
        InteractionResult::Consume
    }

    /// `Player.startUsingItem`：开始按住用，最多 `ticks` 刻（`getUseDuration`）。每刻调 `on_use_tick`，松手或者用满了调
    /// `release_using`。返回 `Consume`。
    pub fn start_using(&mut self, ticks: u32) -> InteractionResult {
        self.hold = Some(ticks.max(1));
        InteractionResult::Consume
    }

    /// 交出一条命令，和事件处理器交出的走同一条执行路径。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }
}

/// `release_using` 被调用时拿到的东西。
pub struct ReleaseUse<'a> {
    player: &'a Player,
    /// 玩家的实体编号。
    who: u32,
    pub lv: &'a mut Level,
    stack: Slot,
    /// 用了几刻。
    used: u32,
    cmds: Vec<Cmd>,
}

impl ReleaseUse<'_> {
    pub fn player(&self) -> &Player {
        self.player
    }

    /// 玩家的实体编号（扔东西时写在 `by` 里）。
    pub fn player_id(&self) -> u32 {
        self.who
    }

    pub fn creative(&self) -> bool {
        self.player.mode == GameMode::Creative
    }

    /// 用了几刻（`getUseDuration` 减去原版参数里的 `remainingTime`）。
    pub fn used(&self) -> u32 {
        self.used
    }

    /// 手上这一叠现在的样子。
    pub fn stack(&self) -> Slot {
        self.stack.clone()
    }

    pub fn set_stack(&mut self, s: Slot) {
        self.stack = s;
    }

    /// `ItemStack.consume`：减 n 个，创造模式不减。
    pub fn consume(&mut self, n: u8) {
        if !self.creative() {
            self.stack = self.stack.clone().and_then(|s| s.with(s.count.saturating_sub(n)));
        }
    }

    /// 交出一条命令。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }
}

/// 松手（26.3 `ItemStack.releaseUsing`）：返回手上变成什么；命令放进 `lv.events`。
pub fn release(player: &Player, who: u32, lv: &mut Level, held: Stack, used: u32) -> Slot {
    let Some(b) = item_behavior::of(held.id) else { return Some(held) };
    let mut r = ReleaseUse { player, who, lv, stack: Some(held), used, cmds: Vec::new() };
    b.release_using(&mut r);
    let (stack, cmds) = (r.stack, r.cmds);
    lv.events.extend(cmds.into_iter().map(Event::Cmd));
    stack
}

/// 派发函数的结果，client 照它收尾。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Used {
    pub result: InteractionResult,
    /// 行为打开的界面（`BlockCtx::open_container`、`open_menu`）。
    pub open: Option<crate::uses::Menu>,
    /// 开始吃手上的东西。
    pub eat: bool,
    /// 开始按住用，最多这么多刻。
    pub hold: Option<u32>,
}

impl Edits<'_> {
    /// 右键方块（26.3 `ItemStack.useOn` 加 `performUseItemOn` 对返回值的处理，D2）。物品没带行为是 None。
    /// `held` 是手上这一格，照结果改好；命令放进 `lv.events`。
    pub fn mod_item_use_on(&mut self, u: &Use, held: &mut Slot, who: &Player, offhand: bool) -> Option<Used> {
        let b = item_behavior::of(held.as_ref()?.id)?;
        let hit = Hit { pos: u.pos, face: u.face, point: u.point, inside: u.inside };
        Some(self.use_mod_item(held, ItemUse::new(who, held.clone(), offhand, u.shift), Way::On, |c, x| b.use_on(c, x, hit)))
    }

    /// 对空使用（26.3 `ItemStack.use` 加 `ServerPlayerGameMode.useItem`，D2）。
    pub fn mod_item_use(&mut self, held: &mut Slot, who: &Player, offhand: bool, sneaking: bool) -> Option<Used> {
        self.mod_item_use_with(held, who, 0, offhand, sneaking, None)
    }

    /// 同上，行为还看得到玩家的实体编号 `id` 和物品栏（找弹药）。
    pub fn mod_item_use_with(&mut self, held: &mut Slot, who: &Player, id: u32, offhand: bool, sneaking: bool, items: Option<&crate::hooks::PlayerItems>) -> Option<Used> {
        let b = item_behavior::of(held.as_ref()?.id)?;
        let x = ItemUse { items, player_id: id, ..ItemUse::new(who, held.clone(), offhand, sneaking) };
        Some(self.use_mod_item(held, x, Way::Air, |c, x| b.use_item(c, x)))
    }

    /// 右键生物（26.3 `ItemStack.interactLivingEntity` 加 `Player.interactOn`，D3）。
    pub fn mod_item_interact(&mut self, held: &mut Slot, who: &Player, offhand: bool, sneaking: bool, target: &mut Mob) -> Option<Used> {
        let b = item_behavior::of(held.as_ref()?.id)?;
        Some(self.use_mod_item(held, ItemUse::new(who, held.clone(), offhand, sneaking), Way::Mob, |c, x| b.interact_living_entity(c, x, target)))
    }

    /// 三种用法共用的一段：调行为，照结果改手上这一格，放坏掉的声音，交出命令。
    fn use_mod_item(&mut self, held: &mut Slot, mut x: ItemUse, way: Way, f: impl FnOnce(&mut BlockCtx, &mut ItemUse) -> InteractionResult) -> Used {
        let before = held.clone();
        let creative = x.creative();
        // 行为没调 open_container 时，不能把之前别人留下的当成它开的
        self.open_menu = None;
        let result = f(&mut BlockCtx { e: self }, &mut x);
        self.flush();
        let open = self.open_menu.take();
        let done = result.consumes_action();
        *held = match (way, creative) {
            // Player.interactOn：创造模式给的是拷贝，改动丢掉
            (Way::Mob, true) => before,
            // performUseItemOn：创造模式数量还原，换成的物品不算
            (Way::On, true) => match (before, x.stack) {
                (Some(b), None) => Some(b),
                (Some(b), Some(s)) if s.id == b.id => Some(Stack { count: b.count, ..s }),
                (_, s) => s,
            },
            _ => x.transform.take().filter(|_| done && way != Way::Mob).unwrap_or(x.stack),
        };
        if x.broken {
            // LivingEntity.breakItem
            let pitch = 0.8 + self.lv.float() * 0.4;
            self.lv.sound_at(x.player.pos, "entity.item.break", 0.8, pitch);
        }
        self.lv.events.extend(x.cmds.into_iter().map(Event::Cmd));
        Used { result, open, eat: x.eat && done, hold: x.hold.filter(|_| done) }
    }
}

/// 哪种用法（对返回值的处理不一样）。
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// 右键方块。
    On,
    /// 对空使用。
    Air,
    /// 右键生物。
    Mob,
}

// ---------------- 吃完（D5） ----------------

/// 吃的结算（加饥饿值、饱和和食物效果），由调用方给：client 是带老模块效果的那一套，sim 的测试是 `Player::consume`。
pub type Eat<'a> = dyn FnMut(&mut Player, &mut Level, &Stack) + 'a;

/// `finish_using` 被调用时拿到的东西。
pub struct FinishUse<'a, 'e> {
    player: &'a mut Player,
    lv: &'a mut Level,
    stack: Slot,
    eat: &'a mut Eat<'e>,
    cmds: Vec<Cmd>,
}

impl FinishUse<'_, '_> {
    /// `FoodData.eat(food, modifier)`
    pub fn feed(&mut self, food: i32, modifier: f32) {
        self.player.feed(food, modifier);
    }

    /// 默认结算（`Consumable.onConsume`）：加饥饿值、饱和和食物效果，减 1 个（创造模式不减）。
    pub fn consume(&mut self) {
        let Some(s) = self.stack.clone() else { return };
        (self.eat)(self.player, self.lv, &s);
        if !self.creative() {
            self.stack = s.with(s.count - 1);
        }
    }

    /// 手上这一叠掉 `n` 点耐久（`ItemStack.hurtAndBreak`），创造模式不掉。
    pub fn hurt_and_break(&mut self, n: u16) {
        self.stack = self.stack.clone().and_then(|s| self.player.wear(s, n));
    }

    /// 顺带吃掉别的一个物品（装在容器里的，`ItemStack.finishUsingItem`）：走它自己的结算，返回吃完换成的容器。
    pub fn finish_other(&mut self, s: Stack) -> Slot {
        let one = Stack { count: 1, ..s.clone() };
        let (_, cmds) = finish(self.player, self.lv, one, self.eat);
        self.cmds.extend(cmds);
        self.cmds.extend(item_behavior::finish_using_stack(self.player, &s, self.lv));
        crate::vitals::food(s.name()).and_then(|f| f.left).and_then(|n| Stack::named(n, 1))
    }

    /// 手上这一叠现在的样子。
    pub fn stack(&self) -> Slot {
        self.stack.clone()
    }

    pub fn player(&self) -> &Player {
        self.player
    }

    pub fn creative(&self) -> bool {
        self.player.mode == GameMode::Creative
    }

    /// 直接改手上这一叠。
    pub fn set_stack(&mut self, s: Slot) {
        self.stack = s;
    }

    /// 玩家的饥饿值。
    pub fn food_level(&self) -> i32 {
        self.player.vitals.food
    }

    /// 世界走过的刻数（26.3 `getGameTime`）。
    pub fn game_time(&self) -> u64 {
        self.lv.time
    }

    /// 随机小数 0..1，取世界的随机数。
    pub fn random_float(&mut self) -> f32 {
        self.lv.float()
    }

    /// 随机数 0..n，取世界的随机数。
    pub fn random(&mut self, n: i32) -> i32 {
        self.lv.int(n)
    }

    /// 交出一条命令。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }
}

/// 吃完时调（26.3 `Item.finishUsingItem`）：返回吃完以后手上的物品（还没换成容器）和交出的命令。没带行为的物品做默认结算。
pub fn finish(player: &mut Player, lv: &mut Level, held: Stack, eat: &mut Eat) -> (Slot, Vec<Cmd>) {
    let mut f = FinishUse { player, lv, stack: Some(held.clone()), eat, cmds: Vec::new() };
    let out = match item_behavior::of(held.id) {
        Some(b) => b.finish_using(&mut f),
        None => {
            f.consume();
            f.stack
        }
    };
    (out, f.cmds)
}

/// `UseRemainder.convertIntoRemainder`：`before` 是吃之前的数量，`out` 是吃完返回的，`left` 是写在物品上的"吃完换成什么"。
/// 返回（手上的，另外给玩家的）。
pub fn remainder(before: u8, out: Slot, left: Slot, creative: bool) -> (Slot, Slot) {
    match &out {
        _ if creative || left.is_none() => (out, None),
        None => (left, None),
        Some(s) if s.count >= before => (out, None),
        Some(_) => (out, left),
    }
}

// ---------------- 提示文字（D6） ----------------

/// 提示文字的灰色（`ChatFormatting.GRAY`）。
pub const GRAY: u32 = 0xFFAA_AAAA;

/// 提示框里的一行。
#[derive(Clone, Debug, PartialEq)]
pub struct HoverLine {
    pub text: HoverString,
    /// ARGB。
    pub color: u32,
}

/// 一行的内容。
#[derive(Clone, Debug, PartialEq)]
pub enum HoverString {
    /// 翻译键和依次填进 `%s` 的参数（`Component.translatable`）。
    Translatable(String, Vec<String>),
    /// 现成的文字（`Component.literal`）。
    Literal(String),
    /// 同 [`Translatable`](Self::Translatable)，参数里还有要翻译的（warbornrenewed-mod）。
    With(String, Vec<HoverArg>),
}

/// 翻译键的参数，照 26.3 `Component.translatable` 里再放组件。`before`、`after` 是不翻译的文字，可以带 `§` 颜色。
#[derive(Clone, Debug, PartialEq)]
pub enum HoverArg {
    Key { before: String, key: String, after: String },
    /// 翻译键，填一个现成的参数。
    Nested(String, String),
    /// 翻译键，参数里还有要翻译的（`potion.withDuration` 里放 `potion.withAmplifier`）。
    With(String, Vec<HoverArg>),
    /// 几段连成一个参数（`MutableComponent.append`）。
    Joined(Vec<HoverArg>),
}

/// `append_hover_text` 往里加行。
#[derive(Default)]
pub struct HoverText {
    lines: Vec<HoverLine>,
    shift: bool,
}

impl HoverText {
    /// 按着 Shift（`hasShiftDown`）。
    pub fn shift(&self) -> bool {
        self.shift
    }

    pub fn translatable(&mut self, key: &str, color: u32) {
        self.translatable_args(key, &[], color);
    }

    pub fn translatable_args(&mut self, key: &str, args: &[&str], color: u32) {
        let args = args.iter().map(|a| a.to_string()).collect();
        self.lines.push(HoverLine { text: HoverString::Translatable(key.to_string(), args), color });
    }

    pub fn translatable_with(&mut self, key: &str, args: Vec<HoverArg>, color: u32) {
        self.lines.push(HoverLine { text: HoverString::With(key.to_string(), args), color });
    }

    pub fn literal(&mut self, text: &str, color: u32) {
        self.lines.push(HoverLine { text: HoverString::Literal(text.to_string()), color });
    }
}

/// 这一叠的提示文字（26.3 `Item.appendHoverText`）；没带行为是空的。
pub fn hover_text(s: &Stack, shift: bool) -> Vec<HoverLine> {
    let Some(b) = item_behavior::of(s.id) else { return Vec::new() };
    let mut t = HoverText { lines: Vec::new(), shift };
    b.append_hover_text(s, &mut t);
    t.lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照 26.3 `UseRemainder.convertIntoRemainder`：没少的不换，用光了手上就是容器，还有剩的容器另放，创造模式不换。
    #[test]
    fn remainder_rules() {
        let (bread, bowl) = (|n| Stack::named("bread", n), Stack::named("bowl", 1));
        assert!(bread(1).is_some() && bowl.is_some());
        assert_eq!(remainder(3, bread(3), bowl.clone(), false), (bread(3), None));
        assert_eq!(remainder(3, bread(2), bowl.clone(), false), (bread(2), bowl.clone()));
        assert_eq!(remainder(1, None, bowl.clone(), false), (bowl.clone(), None));
        assert_eq!(remainder(1, None, bowl, true), (None, None));
        assert_eq!(remainder(3, bread(2), None, false), (bread(2), None));
    }
}
