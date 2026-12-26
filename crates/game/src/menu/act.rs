//! 界面发来的动作怎么办，和界面手里的口子（openspec 变更 menu-actions D2、D3、D5）。

use super::pack::{self, PackAct, PackMenu};
use super::{Container, Fx, HERE, SlotRef};
use crate::access::{Any, EditWorld, Sight, edit};
use crate::action::{Action, Outcome, PlayerAct};
use crate::inventory::{Inventory, Slot, Stack};
use crate::ui::Do;
use crate::{Game, bus};
use crate::pack_work::{self, Where};
use glam::{DVec3, IVec3};
use sim::backpack::Refusal;
use sim::level::{BlockEntity, Level};
use sim::place::Edits;
use sim::player::GameMode;
use sim::tech::toolbox::{self, HAND};
use sim::uses::Menu;
use world::BlockId;

/// 还没有逐个设计包的老界面的动作。每样以后换成什么见 design.md D5。
#[derive(Clone, Debug)]
pub enum UiAct {
    /// 家具、沉浸工程、通用机械的面板和整页界面。
    Home(Do),
    /// 精妙背包的界面。
    Pack(PackAct),
    /// 身上的背包对着这个方块存取（精妙背包的 InventoryInteractionPayload）。
    PackInteract { pos: IVec3, face: usize },
    /// 照这个方块从背包里换合用的工具。
    PackSwap(IVec3),
    /// 开关身上第一个背包的第几张升级卡（UpgradeTogglePayload）。
    PackSwitch(usize),
    /// 写好的告示牌（ServerboundSignUpdatePacket）。
    Sign { pos: IVec3, back: bool, lines: [String; 4] },
    /// 界面说了算：把这几格换成这样。只给规则还在 `client` 的老界面用（枪、打印机、投影仪、夜视仪和护甲开关）。
    Slots(Vec<(Place, Slot)>),
    /// 打印机吐出来、物品栏放不下的，掉在它上面。
    Spill(IVec3, Stack),
    /// 手上拿着的放回物品栏，放不下的丢出去。
    PutBack,
    /// 创造模式的物品页：手上换成什么。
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
    /// 按着 Caps Lock 把手上的热食并到这一格上（HotFoodMerge）。
    HotMerge(i16),
}

/// 物品栏里的一格（[`UiAct::Slots`] 用）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Item(usize),
    Armor(usize),
    Curio(usize),
    Offhand,
    Carried,
}

/// 两份物品栏哪几格不一样，换成了什么。
fn changes(old: &Inventory, new: &Inventory) -> Vec<(Place, Slot)> {
    let list = |i: &Inventory| -> Vec<(Place, Slot)> {
        let all = i.items.iter().enumerate().map(|(k, s)| (Place::Item(k), *s));
        let all = all.chain(i.armor.iter().enumerate().map(|(k, s)| (Place::Armor(k), *s))).chain(i.curios.slots.iter().enumerate().map(|(k, s)| (Place::Curio(k), *s)));
        all.chain([(Place::Offhand, i.offhand), (Place::Carried, i.carried)]).collect()
    };
    list(new).into_iter().zip(list(old)).filter(|(n, o)| n != o).map(|(n, _)| n).collect()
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
    /// 寄包裹成没成。
    Mail(Result<(), &'static str>),
    /// 换升级卡：成了，或者为什么不让换（离不开堆叠升级、装不下……）。
    Upgrade(Result<(), Refusal>),
    /// 挥一下手。
    Swing,
    /// 背包的这张升级卡开了、关了：提示的语言键，哪张卡。
    Switched(&'static str, Stack),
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

    /// 规则还在 `client` 的老界面用：拿一份物品栏的副本去改，改了的格子当场发过去（[`UiAct::Slots`]）。
    pub fn slots<R>(&mut self, f: impl FnOnce(&mut Inventory) -> R) -> R {
        let mut inv = self.game.inv.clone();
        let r = f(&mut inv);
        let list = changes(&self.game.inv, &inv);
        if !list.is_empty() {
            self.ui(UiAct::Slots(list));
        }
        r
    }

    /// 见 [`Game::menu_still_valid`]。
    pub fn menu_still_valid(&mut self) -> bool {
        self.game.menu_still_valid(&mut self.world)
    }

    /// 见 [`Game::pack_frame`]。
    pub fn pack_frame(&mut self) -> bool {
        self.game.pack_frame()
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
        let learned = self.menu.learned.take();
        self.menu = Container { learned, ..Container::own(self.player.mode == GameMode::Creative, self.guns) };
        self.menu.calc(&self.inv);
    }

    /// 打开方块的界面（ServerPlayer.openMenu）。`state` = 那个方块；随身界面（位置是 [`HERE`]）= 它像哪个方块。
    pub fn open_menu(&mut self, menu: Menu, state: BlockId, w: &mut impl EditWorld) {
        self.menu_id = self.menu_id % 100 + 1;
        // 第一次打开战利品箱：先掷表（`RandomizableContainerBlockEntity.createMenu`）
        let boxes = if let Menu::Chest(a, b) = menu { [Some(a), b] } else { [Some(menu.pos()), None] };
        for p in boxes.into_iter().flatten() {
            self.unpack_loot(p, w);
        }
        let hooks = self.lv.hooks.clone();
        let mut c = Container::block(self.menu_id, menu, state, &hooks, self.guns);
        c.viewed = menu.pos() != HERE;
        c.learned = self.menu.learned.clone();
        edit(w, &mut self.lv, |e| {
            c.refresh(e, &self.inv);
            if c.viewed {
                e.view(&menu, true);
            }
        });
        c.ensure(&mut self.lv, state);
        self.menu = c;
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
        let held = slot.map_or(self.inv.offhand, |i| self.inv.items[i]);
        let (Some(s), Some(id)) = (held, world::id_of("toolbox_block")) else { return false };
        let items = toolbox::contents(&self.lv.packs, &s);
        self.lv.entities.insert(HAND, BlockEntity { items, title: s.title, ..Default::default() });
        self.open_menu(Menu::Device(HAND), id, w);
        (self.menu.viewed, self.menu.hand, self.menu.held) = (false, slot, Some(self.inv.selected));
        true
    }

    /// 打开背包：没编过号的现在编上。返回第几个背包和那个物品，不在那儿时 None。
    pub fn open_pack(&mut self, at: Where) -> Option<(usize, Stack)> {
        let mut s = match at {
            Where::Block(p) => self.lv.backpack_block(p),
            w => w.get(&self.inv),
        }?;
        let pack = self.lv.pack_of(&mut s)?;
        match at {
            Where::Block(p) => {
                if let Some(e) = self.lv.entities.get_mut(&p) {
                    e.items = vec![Some(s)];
                }
            }
            w => {
                if let Some(slot) = w.slot(&mut self.inv) {
                    *slot = Some(s);
                }
            }
        }
        pack::prepare(&mut self.lv, pack);
        self.pack = Some(PackMenu::new(at, pack));
        Some((pack, s))
    }

    /// 每帧：开着的背包还在原处的话，新装上的卡补上设置、正面展示的东西跟着格子变
    /// （ItemDisplaySettingsCategory.itemChanged）。不在了返回 false，界面该关掉。
    pub fn pack_frame(&mut self) -> bool {
        let Some(p) = self.pack.as_ref() else { return false };
        if !p.still_there(&self.inv, &self.lv) {
            return false;
        }
        pack::prepare(&mut self.lv, p.pack);
        self.lv.refresh_look(p.pack);
        true
    }

    /// 容器和界面的动作。
    pub(crate) fn menu_action(&mut self, a: Action, w: &mut impl EditWorld) {
        let creative = self.player.mode == GameMode::Creative;
        let id = self.menu.id;
        match a {
            Action::ContainerClick { container_id, slot_num, button_num, input } if container_id == id => {
                self.menu_do(w, |c, inv, lv| c.clicked(inv, lv, slot_num, button_num, input));
            }
            Action::ContainerClose { container_id } if container_id == id => self.close_menu(w),
            Action::ContainerButtonClick { container_id, button_id } if container_id == id => self.menu_do(w, |c, inv, _| match c.menu {
                Some(Menu::Cutter(_)) if inv.craft[0].is_some_and(|s| (button_id as usize) < sim::rules::rules().cut(s.id).len()) => c.pick = Some(button_id as usize),
                // 货架翻面：1 = 看背面
                Some(Menu::Device(_)) => {
                    if let Some(d) = c.device.as_mut().filter(|d| d.shelf.is_some()) {
                        d.backside = button_id == 1;
                    }
                }
                _ => {}
            }),
            Action::PlaceRecipe { container_id, recipe, use_max_items } if container_id == id => {
                self.menu_do(w, |c, inv, _| c.place_recipe(inv, recipe, use_max_items, creative));
            }
            Action::RenameItem { name } => {
                let name: String = name.chars().take(50).collect();
                if let Some(Menu::Device(p)) = self.menu.menu.filter(|_| sim::tech::crates::is_crate(self.menu.state)) {
                    // 木箱改名（CrateMenu.receiveMessageFromScreen）
                    let t = sim::item::title_id(&name);
                    if let Some(b) = self.lv.entities.get_mut(&p).filter(|b| b.title != t) {
                        b.title = t;
                        edit(w, &mut self.lv, |e| e.inventory_changed(p));
                    }
                }
                self.menu_do(w, |c, _, _| {
                    if matches!(c.menu, Some(Menu::Anvil(_))) {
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
                    let r = Container::own(true, self.guns).slots[slot_num as usize];
                    self.menu_do(w, |c, inv, _| c.set(inv, r, item));
                }
            }
            Action::SetCarriedItem { slot } if (0..9).contains(&slot) => self.inv.selected = slot as usize,
            Action::PlayerAction { action: act @ (PlayerAct::DropItem | PlayerAct::DropAllItems), .. } => {
                let n = if act == PlayerAct::DropAllItems { u8::MAX } else { 1 };
                bus::drop_held(&mut self.drops, &mut self.lv, w, &self.player, &mut self.inv, n);
            }
            Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, .. } => {
                let k = self.inv.selected;
                std::mem::swap(&mut self.inv.items[k], &mut self.inv.offhand);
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
            UiAct::Pack(a) => {
                let Some(mut p) = self.pack.take() else { return };
                let close = a == PackAct::Close;
                p.act(a, creative, &mut self.inv, &mut self.lv);
                self.menu_effects(std::mem::take(&mut p.fx), w);
                self.pack = Some(p).filter(|_| !close);
            }
            UiAct::PackInteract { pos, face } => {
                let mut any = false;
                for at in pack_work::worn(&self.inv) {
                    let Some(mut s) = at.get(&self.inv) else { continue };
                    any |= edit(w, &mut self.lv, |e| e.pack_interact(pos, face, &mut s));
                    if let Some(slot) = at.slot(&mut self.inv) {
                        *slot = Some(s);
                    }
                }
                self.ui_out.extend(any.then_some(UiOut::Swing));
            }
            UiAct::PackSwap(p) => {
                let id = w.block(p.x, p.y, p.z);
                if pack_work::swap_key(&mut self.inv, &mut self.lv, id) {
                    self.ui_out.push(UiOut::Swing);
                }
            }
            UiAct::PackSwitch(k) => {
                if let Some((key, s)) = pack_work::toggle(&self.inv, &mut self.lv, k) {
                    self.ui_out.push(UiOut::Switched(key, s));
                }
            }
            UiAct::Sign { pos, back, lines } => edit(w, &mut self.lv, |e| e.write_sign(pos, back, lines)),
            UiAct::Slots(list) => {
                for (at, s) in list {
                    let inv = &mut self.inv;
                    let slot = match at {
                        Place::Item(k) => inv.items.get_mut(k),
                        Place::Armor(k) => inv.armor.get_mut(k),
                        Place::Curio(k) => inv.curios.slots.get_mut(k),
                        Place::Offhand => Some(&mut inv.offhand),
                        Place::Carried => Some(&mut inv.carried),
                    };
                    if let Some(slot) = slot {
                        *slot = s;
                    }
                }
            }
            UiAct::Spill(p, s) => self.drops.spawn_item(p.as_dvec3() + DVec3::new(0.5, 1.25, 0.5), DVec3::ZERO, s, 10),
            UiAct::PutBack => {
                if let Some(s) = self.inv.carried.take() {
                    let left = self.inv.add(s, false);
                    self.menu_effects(s.with(left).map(Fx::Throw).into_iter().collect(), w);
                }
            }
            UiAct::CreativeCarried(s) if creative => self.inv.carried = s.filter(|s| s.count > 0),
            UiAct::CreativeClear if creative => self.inv = Inventory { selected: self.inv.selected, ..Default::default() },
            UiAct::View { creative: view, worn } => self.menu_do(w, |c, _, _| (c.creative, c.worn) = (view && creative, worn)),
            UiAct::Hidden(k) => {
                if let Some(h) = self.inv.curios.hidden.get_mut(k) {
                    *h ^= true;
                }
            }
            UiAct::Choose(id) => self.menu_do(w, |c, _, _| c.chosen = Some(id)),
            UiAct::Fuel { item, max } => self.menu_do(w, |c, inv, _| c.add_fuel(inv, item, max)),
            UiAct::HotMerge(k) => self.menu_do(w, |c, inv, lv| {
                if let Some(&r @ (SlotRef::Inv(_) | SlotRef::Box(_))) = c.slots.get(k as usize) {
                    c.hot_merge(inv, lv, r);
                }
            }),
            _ => {}
        }
    }

    fn home_do(&mut self, d: Do, w: &mut impl EditWorld) {
        let mail = matches!(d, Do::Mail(..));
        let (inv, at, who) = (&mut self.inv, self.player.pos, &self.who);
        let mut say = None;
        let r = edit(w, &mut self.lv, |e| crate::ui::home_do(d, e, inv, at, who, &mut say));
        if mail {
            self.ui_out.push(UiOut::Mail(r));
        }
        self.ui_out.extend(say.map(UiOut::Say));
    }

    /// 照现在的样子抄一份，动一动，把变了的格子写回去，再办要办的事。
    fn menu_do(&mut self, w: &mut impl EditWorld, f: impl FnOnce(&mut Container, &mut Inventory, &mut Level)) {
        let mut c = std::mem::replace(&mut self.menu, Container::own(false, self.guns));
        let block = edit(w, &mut self.lv, |e| {
            c.refresh(e, &self.inv);
            c.menu.map_or(world::AIR, |m| if m.pos() == HAND { c.state } else { e.get(m.pos()) })
        });
        let (was, mask) = (c.bag.clone(), c.data[0]);
        f(&mut c, &mut self.inv, &mut self.lv);
        let mut changed = c.store(&was, mask, &mut self.lv, block);
        if changed.contains(&HAND) {
            changed.retain(|&p| p != HAND);
            self.toolbox_writeback(c.hand);
        }
        if !changed.is_empty() {
            edit(w, &mut self.lv, |e| changed.iter().for_each(|&p| e.inventory_changed(p)));
        }
        self.menu_effects(std::mem::take(&mut c.fx), w);
        edit(w, &mut self.lv, |e| c.refresh(e, &self.inv));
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
            }
        }
    }

    /// 手上工具箱界面里的东西写回物品（ComponentItemHandler 直接改物品的 GENERIC_ITEMS）。
    fn toolbox_writeback(&mut self, hand: Option<usize>) {
        let items = self.lv.entities.get(&HAND).map_or_else(Vec::new, |b| b.items.clone());
        let tag = self.lv.pack(items);
        let s = match hand {
            Some(i) => &mut self.inv.items[i],
            None => &mut self.inv.offhand,
        };
        if let Some(st) = s.as_mut().filter(|x| x.name() == "toolbox") {
            st.tag = tag;
        }
    }

    /// 关掉开着的界面，回到自己的物品栏。
    /// 关掉开着的容器：手上的、合成格里的还给玩家，方块那边记下没人看了。
    pub(crate) fn close_container(&mut self, w: &mut impl EditWorld) {
        self.close_menu(w)
    }

    fn close_menu(&mut self, w: &mut impl EditWorld) {
        let mut c = std::mem::replace(&mut self.menu, Container::own(false, self.guns));
        self.menu.learned = c.learned.take();
        c.removed(&mut self.inv);
        if c.menu.is_some_and(|m| m.pos() == HAND) {
            self.lv.entities.remove(&HAND);
        } else if let Some(m) = c.menu.filter(|_| c.viewed) {
            edit(w, &mut self.lv, |e| e.view(&m, false));
        }
        self.menu_effects(std::mem::take(&mut c.fx), w);
        self.menu.calc(&self.inv);
    }
}
