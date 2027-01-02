//! 界面发来的动作怎么办，和界面手里的口子（openspec 变更 menu-actions D2、D3、D5）。

use super::{Container, Fx, HERE, Rule};
use crate::access::{Any, EditWorld, Sight, edit};
use crate::action::{Action, Outcome, PlayerAct};
use crate::inventory::{Inventory, Slot};
use crate::ui::Do;
use crate::{Game, bus};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use sim::entity_menu::{EntityMenu, EntityMenuCtx, MenuItems};
use sim::level::{BlockEntity, Level};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::GameMode;
use sim::tech::toolbox::{self, in_hand};
use sim::uses::Menu;
use world::BlockId;

/// 离生物、方块比交互距离再远多少，对着它的菜单还开着（`isWithinEntityInteractionRange(entity, 4.0)`、
/// `isWithinBlockInteractionRange(pos, 4.0)`）。
const MENU_SLACK: f64 = 4.0;

/// 还没有逐个设计包的老界面的动作。每样以后换成什么见 design.md D5。
///
/// 联机时整个写成 JSON（openspec 变更 net-screens D2）；标着 `skip` 的写不进去，也读不出来。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum UiAct {
    /// 家具、沉浸工程、通用机械的面板和整页界面。
    Home(Do),
    /// 写好的告示牌（ServerboundSignUpdatePacket）。
    Sign { pos: IVec3, back: bool, lines: [String; 4] },
    /// 投影仪的设置（沉浸原油的 MessageProjectorSync）。
    Projector { off: bool, settings: sim::tech::projector::Settings },
    /// 手上拿着的放回物品栏，放不下的丢出去。
    PutBack,
    /// 创造模式的物品页：手上换成什么。物品的编号两端不一样，另有一种消息。
    #[serde(skip)]
    CreativeCarried(Slot),
    /// 创造模式按着 Shift 点摧毁格：物品栏全清空。
    CreativeClear,
    /// 自己的物品栏看的是哪一面：创造模式的、开着饰品栏的（Curios 的打开饰品栏包）。
    View { creative: bool, worn: bool },
    /// 饰品栏的眼睛按钮：第几格显不显示。
    Hidden(usize),
    /// 一种摆法合得出好几样时挑一样（Polymorph）。
    Choose(BlockId),
    /// JEI 的 “+”：往炉子里添燃料。
    Fuel { item: BlockId, max: bool },
    /// 整页的界面关了。只有联机时发，服务端记着的那一页跟着清掉。
    ClosePage,
}

/// 动作处理完，要界面一侧做的。
#[derive(Clone, Debug, PartialEq)]
pub enum UiOut {
    /// `vary` = 音调随机一点。
    Sound { name: &'static str, volume: f32, vary: bool },
    /// 原料不够：显示这个配方的红色虚影（ClientboundPlaceGhostRecipePacket）。
    Ghost(u32),
    /// 快捷栏上方的提示。
    Say(&'static str),
    /// 挥一下手。
    Swing,
}

/// 界面手里的口子：看随便看，改只能发动作。
pub struct Port<'a> {
    game: &'a mut Game,
    world: Any<'a>,
}

impl<'a> Port<'a> {
    pub fn new(game: &'a mut Game, world: &'a mut dyn EditWorld) -> Self {
        Self { game, world: Any(world) }
    }

    pub fn game(&self) -> &Game {
        self.game
    }

    pub fn inv(&self) -> &Inventory {
        &self.game.inv
    }

    pub fn send(&mut self, a: Action) -> Outcome {
        self.game.act(a, &mut self.world)
    }

    pub fn ui(&mut self, a: UiAct) {
        self.send(Action::Ui(a));
    }

    /// 见 [`Game::menu_still_valid`]。
    pub fn menu_still_valid(&mut self) -> bool {
        self.game.menu_still_valid(&mut self.world)
    }

    /// 玩家身上响一声。
    pub fn player_sound(&mut self, name: &'static str, volume: f32, pitch: f32, vary: f32) {
        self.game.player.sound(name, volume, pitch, vary);
    }

    /// 对着世界看一眼。
    pub fn look<R>(&mut self, f: impl FnOnce(&Edits, &Inventory) -> R) -> R {
        let v = Sight(&self.world);
        f(&Edits::new(&v, &mut self.game.lv), &self.game.inv)
    }

    /// 取走要界面一侧做的。
    pub fn take_out(&mut self) -> Vec<UiOut> {
        std::mem::take(&mut self.game.ui_out)
    }
}

impl Game {
    /// 打开自己的物品栏。
    pub fn open_own(&mut self) {
        let (learned, enchantments) = (self.menu.learned.take(), self.lv.enchantments.clone());
        self.menu = Container { learned, enchantments, ..Container::own(self.player.mode == GameMode::Creative, self.inv.extra.table()) };
        self.menu.calc(&self.inv);
    }

    /// 打开方块的界面（ServerPlayer.openMenu）。`state` = 那个方块；随身界面（位置是 [`HERE`]）= 它像哪个方块。
    pub fn open_menu(&mut self, menu: Menu, state: BlockId, w: &mut impl EditWorld) {
        // 开着别的先关掉，不然那个箱子一直算有人在看、对着的生物一直以为有人
        if self.menu.id != 0 {
            self.close_container(w);
        }
        self.menu_id = self.menu_id % 100 + 1;
        // 对着方块的合成菜单记右键那一下点到的方块：已经没了的，下一刻 `block_menu_fits` 就关掉
        let state = if let Menu::Block(.., clicked) = menu { clicked } else { state };
        // 第一次打开战利品箱：先掷表（`RandomizableContainerBlockEntity.createMenu`）
        for p in menu.boxes().into_iter().flatten() {
            self.unpack_loot(p, w);
        }
        let hooks = self.lv.hooks.clone();
        let mut c = Container::block(self.menu_id, menu, state, &hooks);
        if let Menu::Entity(id, key) = menu {
            // 右键时才要的交易，菜单看它之前掷好
            let asked = std::mem::take(&mut self.mobs.out.offers);
            self.roll_offers(asked, w);
            // 生物没了、没登记过这种菜单的，不打开
            let rule = c.mod_type().and(self.mobs.get(id)).and_then(|m| sim::entity_menu::open(m, key));
            let Some(rule) = rule else { return };
            // 起过名字的用名字（`getDisplayName`）
            let name = self.cmd.engine.named_as(sim::commands::EntityId::Mob(id));
            (c.label, c.rule) = (name.or_else(|| rule.title()), Rule::Mob(rule));
            Self::look_at_mob(&self.mobs, &mut c);
        }
        if let Menu::Block(..) = menu {
            // 界面那一侧和权威一侧都从这里打开；没登记过这种菜单的不打开
            let Some(rule) = c.mod_type().and_then(|t| t.block_rule).map(|new| new()) else { return };
            (c.label, c.rule) = (rule.title(), Rule::Block(rule));
        }
        c.viewed = menu.pos() != HERE;
        (c.learned, c.enchantments) = (self.menu.learned.clone(), self.lv.enchantments.clone());
        edit(w, &mut self.lv, |e| {
            c.refresh(e, &self.inv);
            if c.viewed {
                e.view(&menu, true);
            }
        });
        c.ensure(&mut self.lv, state);
        c.opened = menu.boxes().map(|p| p.map_or(0, |p| self.lv.serial(p)));
        self.menu = c;
    }

    /// 对着生物的菜单：规则照它现在的样子抄一份，多发给客户端的数据跟着变。
    pub(crate) fn look_at_mob(mobs: &Mobs, c: &mut Container) {
        if let (Some(Menu::Entity(id, _)), Rule::Mob(rule)) = (c.menu, &mut c.rule)
            && let Some(m) = mobs.get(id)
        {
            rule.refresh(m);
            c.payload = rule.extra();
        }
    }

    /// 对着生物的菜单还开得住吗（`AbstractVillager.stillValid`）：生物活着，离它不超过交互距离加 4，它自己也说行。
    pub(crate) fn mob_menu_fits(&self, id: u32) -> bool {
        let p = &self.player;
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        self.mobs.get(id).filter(|m| m.alive()).is_some_and(|m| {
            let b = m.bbox();
            let near = eye.clamp(b.min, b.max).distance(eye) < p.entity_range() + MENU_SLACK;
            near && matches!(&self.menu.rule, Rule::Mob(r) if r.still_valid(m, self.id))
        })
    }

    /// 对着方块的合成菜单还开得住吗（`AbstractContainerMenu.stillValid`）：那一格还是那种方块（状态变了也算），
    /// 离它不超过交互距离加 4。
    pub(crate) fn block_menu_fits(&self, at: IVec3, w: &impl EditWorld) -> bool {
        let p = &self.player;
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        let (low, reg) = (at.as_dvec3(), world::blocks::reg());
        let same = reg.state(w.block(at.x, at.y, at.z)).block == reg.state(self.menu.state).block;
        same && eye.clamp(low, low + 1.0).distance(eye) < p.block_range() + MENU_SLACK
    }

    /// 让规则办一件要改生物的事。
    fn with_mob_menu(&mut self, c: &mut Container, f: impl FnOnce(&mut dyn EntityMenu, &mut EntityMenuCtx)) {
        if let (Some(Menu::Entity(mob, _)), Rule::Mob(rule)) = (c.menu, &mut c.rule) {
            f(&mut **rule, &mut EntityMenuCtx { mobs: &mut self.mobs, mob, player: self.id });
        }
    }

    /// 开着的是规则现算的模组菜单（`MenuLogic`）时，问它还能不能开着（`AbstractContainerMenu.stillValid`，
    /// 界面开着时每刻问一次）。别的菜单都算能。
    pub fn menu_still_valid(&mut self, w: &mut impl EditWorld) -> bool {
        let Some(l) = self.menu.logic() else { return true };
        let p = &self.player;
        let (eye, creative) = (p.pos + DVec3::Y * p.eye_height_target() as f64, p.mode == sim::player::GameMode::Creative);
        edit(w, &mut self.lv, |e| e.menu_still_valid(&*l, eye, creative))
    }

    /// 打开手上的工具箱（`slot` = 快捷栏第几格，None = 副手）：东西先摊到一个临时的方块实体里。不是工具箱时返回 false。
    pub fn open_toolbox(&mut self, slot: Option<usize>, w: &mut impl EditWorld) -> bool {
        let held = slot.map_or(self.inv.offhand.clone(), |i| self.inv.items[i].clone());
        let (Some(s), Some(id)) = (held, world::id_of("toolbox_block")) else { return false };
        // 先关掉开着的：开着的也是手上的工具箱时，关掉会拆那个临时的方块实体
        if self.menu.id != 0 {
            self.close_container(w);
        }
        let items = s.contents_sized(toolbox::SLOTS);
        let at = toolbox::hand(self.id);
        self.lv.entities.insert(at, BlockEntity { items, title: s.title().clone(), ..Default::default() });
        self.open_menu(Menu::Device(at), id, w);
        (self.menu.viewed, self.menu.hand, self.menu.held) = (false, slot, Some(self.inv.selected));
        true
    }

    /// 开着的那只工具箱还在手上：里面的东西每次改完都写回物品，所以两边一样。丢掉了、换成了别的还接着拿的话，
    /// 东西会变成两份。
    pub(crate) fn toolbox_there(&self) -> bool {
        let held = self.menu.hand.map_or(self.inv.offhand.clone(), |i| self.inv.items[i].clone()).filter(|s| s.name() == "toolbox");
        let open = self.lv.entities.get(&toolbox::hand(self.id));
        held.zip(open).is_some_and(|(s, b)| s.contents_sized(toolbox::SLOTS) == b.items)
    }

    /// 容器和界面的动作。
    pub(crate) fn menu_action(&mut self, a: Action, w: &mut impl EditWorld) {
        let creative = self.player.mode == GameMode::Creative;
        let id = self.menu.id;
        match a {
            Action::ContainerClick { container_id, slot_num, button_num, input } if container_id == id => {
                self.menu_do(w, |c, inv, lv| c.clicked(inv, lv, slot_num, button_num, input, creative));
            }
            Action::ContainerClose { container_id } if container_id == id => self.close_menu(w),
            Action::ContainerButtonClick { container_id, button_id } if container_id == id => self.menu_do(w, |c, inv, _| match c.menu {
                Some(Menu::Cutter(_)) if inv.craft[0].clone().is_some_and(|s| (button_id as usize) < sim::rules::rules().cut(s.id).len()) => c.pick = Some(button_id as usize),
                // 货架翻面：1 = 看背面
                Some(Menu::Device(_)) => {
                    if let Some(d) = c.device.as_mut().filter(|d| d.shelf.is_some()) {
                        d.backside = button_id == 1;
                    }
                }
                Some(Menu::Entity(..) | Menu::Block(..)) => {
                    let n = c.inputs();
                    c.rule.button(button_id, &mut MenuItems { inputs: &mut inv.craft[..n], inventory: &mut inv.items });
                }
                _ => {}
            }),
            Action::PlaceRecipe { container_id, recipe, use_max_items } if container_id == id => {
                self.menu_do(w, |c, inv, _| c.place_recipe(inv, recipe, use_max_items, creative));
            }
            Action::RenameItem { name } => {
                if let Some(Menu::Device(p)) = self.menu.menu.filter(|_| sim::tech::crates::is_crate(self.menu.state)) {
                    // 木箱改名（CrateMenu.receiveMessageFromScreen）
                    let t = sim::item::Name::new(&name.chars().take(50).collect::<String>());
                    if let Some(b) = self.lv.entities.get_mut(&p).filter(|b| b.title != t) {
                        b.title = t;
                        edit(w, &mut self.lv, |e| e.inventory_changed(p));
                    }
                }
                self.menu_do(w, |c, _, _| {
                    if matches!(c.menu, Some(Menu::Anvil(_)))
                        && let Some(name) = sim::anvil::typed_name(&name)
                    {
                        c.name = name;
                    }
                });
            }
            Action::ContainerSlotStateChanged { slot_id, container_id, new_state } if container_id == id => self.menu_do(w, |c, _, _| {
                if matches!(c.menu, Some(Menu::Crafter(_))) && c.bag.get(slot_id as usize).is_some_and(|s| s.is_none()) && slot_id < 9 {
                    let bit = 1 << slot_id;
                    c.data[0] = if new_state { c.data[0] & !bit } else { c.data[0] | bit };
                }
            }),
            // 点在外面（负数）= 丢出去
            Action::SetCreativeModeSlot { slot_num, item } if creative => {
                if slot_num < 0 {
                    if let Some(s) = item {
                        bus::toss(&mut self.drops, &mut self.lv, w, &self.player, &self.inv, s);
                    }
                } else if (1..46).contains(&slot_num) {
                    let r = Container::own(true, self.inv.extra.table()).slots[slot_num as usize];
                    self.menu_do(w, |c, inv, _| c.set(inv, r, item));
                }
            }
            Action::SetCarriedItem { slot } if (0..9).contains(&slot) => {
                // 主手正用着的当场停下，这一刻后面挨的打就挡不住了
                if slot as usize != self.inv.selected && self.player.holding == 1 {
                    self.player.holding = 0;
                }
                self.inv.selected = slot as usize;
            }
            Action::PlayerAction { action: act @ (PlayerAct::DropItem | PlayerAct::DropAllItems), .. } => {
                let n = if act == PlayerAct::DropAllItems { u8::MAX } else { 1 };
                bus::drop_held(&mut self.drops, &mut self.lv, w, &self.player, &mut self.inv, n);
            }
            Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, .. } => {
                let k = self.inv.selected;
                std::mem::swap(&mut self.inv.items[k], &mut self.inv.offhand);
                // 正用着的停下（`stopUsingItem`）
                self.hands_on.stop_eating(&mut self.player);
                self.player.holding = 0;
            }
            Action::Ui(a) => self.ui_action(a, w),
            _ => {}
        }
    }

    fn ui_action(&mut self, a: UiAct, w: &mut impl EditWorld) {
        let creative = self.player.mode == GameMode::Creative;
        match a {
            UiAct::Home(d) => {
                self.home_do(d, w);
                self.menu_do(w, |_, _, _| {});
            }
            UiAct::ClosePage => {}
            UiAct::Sign { pos, back, lines } => edit(w, &mut self.lv, |e| e.write_sign(pos, back, lines)),
            UiAct::Projector { off, settings } => self.set_projector(off, settings),
            UiAct::PutBack => {
                if let Some(s) = self.inv.carried.take() {
                    let left = self.inv.add(s.clone(), false);
                    self.menu_effects(s.with(left).map(Fx::Throw).into_iter().collect(), w);
                }
            }
            UiAct::CreativeCarried(s) if creative => self.inv.carried = s.filter(|s| s.count > 0),
            UiAct::CreativeClear if creative => {
                self.inv.extra.clear();
                self.inv = Inventory { selected: self.inv.selected, extra: self.inv.extra.clone(), ..Default::default() };
            }
            UiAct::View { creative: view, worn } => self.menu_do(w, |c, _, _| (c.creative, c.worn) = (view && creative, worn)),
            UiAct::Hidden(k) => {
                if let Some(h) = self.inv.extra.hidden.get_mut(k) {
                    *h ^= true;
                }
            }
            UiAct::Choose(id) => self.menu_do(w, |c, _, _| c.chosen = Some(id)),
            UiAct::Fuel { item, max } => self.menu_do(w, |c, inv, _| c.add_fuel(inv, item, max)),
            _ => {}
        }
    }

    fn home_do(&mut self, d: Do, w: &mut impl EditWorld) {
        if !d.pos().is_some_and(|p| crate::ui::fits(&d, w.block(p.x, p.y, p.z))) {
            return;
        }
        let (inv, at) = (&mut self.inv, self.player.pos);
        edit(w, &mut self.lv, |e| crate::ui::home_do(d, e, inv, at));
    }

    /// 照现在的样子抄一份，动一动，把变了的格子写回去，再办要办的事。
    fn menu_do(&mut self, w: &mut impl EditWorld, f: impl FnOnce(&mut Container, &mut Inventory, &mut Level)) {
        // 同一刻里先丢掉工具箱再点它的格子：还没轮到 `menu_fits` 关掉
        if self.menu.menu.is_some_and(|m| in_hand(m.pos())) && !self.toolbox_there() {
            return;
        }
        // 生物这一刻里死了、走远了，还没轮到关掉：不算（`handleContainerClick` 先问 `stillValid`）
        if let Some(Menu::Entity(id, _)) = self.menu.menu
            && !self.mob_menu_fits(id)
        {
            return;
        }
        if let Some(Menu::Block(p, ..)) = self.menu.menu
            && !self.block_menu_fits(p, w)
        {
            return;
        }
        let mut c = std::mem::replace(&mut self.menu, Container::own(false, self.inv.extra.table()));
        Self::look_at_mob(&self.mobs, &mut c);
        let block = edit(w, &mut self.lv, |e| {
            c.refresh(e, &self.inv);
            c.menu.map_or(world::AIR, |m| if in_hand(m.pos()) { c.state } else { e.get(m.pos()) })
        });
        let (was, mask) = (c.bag.clone(), c.data[0]);
        f(&mut c, &mut self.inv, &mut self.lv);
        let mut changed = c.store(&was, mask, &mut self.lv, block);
        if changed.iter().any(|&p| in_hand(p)) {
            changed.retain(|&p| !in_hand(p));
            self.toolbox_writeback(c.hand);
        }
        if !changed.is_empty() {
            edit(w, &mut self.lv, |e| changed.iter().for_each(|&p| e.inventory_changed(p)));
        }
        self.menu_effects(std::mem::take(&mut c.fx), w);
        // 直接往格子里放东西的，这时才重算结果：规则要在办到生物身上之前知道
        if let Some(Menu::Entity(..)) = c.menu {
            edit(w, &mut self.lv, |e| c.refresh(e, &self.inv));
        }
        let before = self.mobs.out.done.len();
        self.with_mob_menu(&mut c, |r, ctx| r.commit(ctx));
        // 做成的交易算点的这个人的：留到走刻才结的话分不清是谁
        for (t, d) in self.mobs.out.done.split_off(before) {
            self.lv.notes.add(t, || d);
        }
        // 升了级添的交易当场掷好：等到村民下一刻，中间存盘就丢了
        let asked = std::mem::take(&mut self.mobs.out.offers);
        self.roll_offers(asked, w);
        Self::look_at_mob(&self.mobs, &mut c);
        edit(w, &mut self.lv, |e| {
            if let (Some(Menu::Block(p, ..)), Rule::Block(rule)) = (c.menu, &mut c.rule) {
                e.block_menu_commit(&mut **rule, p);
            }
            c.refresh(e, &self.inv);
        });
        self.menu = c;
    }

    fn menu_effects(&mut self, fx: Vec<Fx>, w: &mut impl EditWorld) {
        for x in fx {
            match x {
                Fx::Throw(s) => {
                    bus::toss(&mut self.drops, &mut self.lv, w, &self.player, &self.inv, s);
                }
                Fx::Out(o) => self.ui_out.push(o),
                // AnvilMenu.onTake：12% 变旧一级
                Fx::Forged(p) if p != HERE => {
                    let creative = self.player.mode == GameMode::Creative;
                    edit(w, &mut self.lv, |e| e.wear_anvil(p, creative));
                }
                Fx::Forged(_) => {}
                Fx::Crafted(out, grid) => sim::commands::crafted(&mut self.lv, out.name(), &grid),
                Fx::Do(d) => self.home_do(d, w),
                Fx::Took(f, s) => f(&mut self.lv, &s),
                Fx::Smelted(p) => self.award_smelted(p, w),
            }
        }
    }

    /// 炉子记着的配方在玩家脚下给经验，并让玩家学会，然后清空（`AbstractFurnaceBlockEntity.awardUsedRecipesAndPopExperience`）。
    fn award_smelted(&mut self, p: IVec3, w: &mut impl EditWorld) {
        let Some(be) = self.lv.entities.get_mut(&p).filter(|b| !b.used.is_empty()) else { return };
        let (used, items) = (std::mem::take(&mut be.used), be.items.clone());
        let mut recipes = Vec::new();
        for (id, n) in used {
            // 没有这条配方了（模组拿掉了）
            let Some(amount) = self.lv.smelt_xp(&id, n) else { continue };
            self.lv.award(w, self.player.pos, amount);
            recipes.push(sim::item::Name::new(&id));
        }
        sim::commands::smelted(&mut self.lv, recipes, &items);
    }

    /// 手上工具箱界面里的东西写回物品（ComponentItemHandler 直接改物品的 GENERIC_ITEMS）。
    fn toolbox_writeback(&mut self, hand: Option<usize>) {
        let Some(mut items) = self.lv.entities.get(&toolbox::hand(self.id)).map(|b| b.items.clone()) else { return };
        let s = match hand {
            Some(i) => &mut self.inv.items[i],
            None => &mut self.inv.offhand,
        };
        if let Some(st) = s.as_mut().filter(|x| x.name() == "toolbox") {
            items.extend_from_slice(st.contents().get(toolbox::SLOTS..).unwrap_or_default());
            st.set_contents(items);
        }
    }

    /// 关掉开着的界面，回到自己的物品栏。
    /// 关掉开着的容器：手上的、合成格里的还给玩家，方块那边记下没人看了。
    pub fn close_container(&mut self, w: &mut impl EditWorld) {
        self.close_menu(w)
    }

    fn close_menu(&mut self, w: &mut impl EditWorld) {
        let mut c = std::mem::replace(&mut self.menu, Container::own(false, self.inv.extra.table()));
        (self.menu.learned, self.menu.enchantments) = (c.learned.take(), self.lv.enchantments.clone());
        c.removed(&mut self.inv);
        self.with_mob_menu(&mut c, |r, ctx| r.closed(ctx));
        if let Some(m) = c.menu.filter(|m| in_hand(m.pos())) {
            self.lv.entities.remove(&m.pos());
        } else if let Some(m) = c.menu.filter(|_| c.viewed) {
            // 只告诉还在的那几格：换上来的没有被我们打开过
            let left = match (m, c.kept(&self.lv)) {
                (Menu::Chest(a, Some(_)), [true, false]) => Some(Menu::Chest(a, None)),
                (Menu::Chest(_, Some(b)), [false, true]) => Some(Menu::Chest(b, None)),
                (m, [first, _]) => first.then_some(m),
            };
            if let Some(m) = left {
                edit(w, &mut self.lv, |e| e.view(&m, false));
            }
        }
        self.menu_effects(std::mem::take(&mut c.fx), w);
        self.menu.calc(&self.inv);
    }
}
