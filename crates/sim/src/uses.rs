//! 右键方块有什么反应（各方块类的 useItemOn / useWithoutItem）、工具和物品点方块（Item.useOn）、桶，还有玩家挖掉方块。

use crate::item::{Slot, Stack};
use crate::level::{Kind, Sign, kind};
use crate::place::{DOWN, Edits, HORIZONTAL, UP, Use, base, cycle_num, face, facing_of, from_yaw, num, on, tag, vec, with, withb};
use crate::redstone::{sound_set, swing_sound};
use crate::rules::{can_harvest, rules};
use glam::{DVec3, IVec3};
use world::blocks::{DIR_NAMES, flag, opposite, reg};
use world::{AIR, BlockId};

/// 打开哪个界面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// 箱子、木桶、潜影盒（第二个 = 双箱子的另一半）。
    Chest(IVec3, Option<IVec3>),
    Ender(IVec3),
    Furnace(IVec3),
    Craft(IVec3),
    Cutter(IVec3),
    Hopper(IVec3),
    /// 发射器、投掷器。
    Dispenser(IVec3),
    Crafter(IVec3),
    Anvil(IVec3),
    /// 告示牌（反面？）。
    Sign(IVec3, bool),
    /// 老模组的机器（看那格是什么）。
    Device(IVec3),
    /// 沉浸工程用螺丝刀开的设置界面（红石接线器、红石探针）。
    Config(IVec3),
    /// 模组注册的菜单（mod-menus design.md D2）。
    Mod(IVec3, crate::menu::MenuKey),
    /// 对着一只生物的菜单（vanilla-extra-villagers design.md D9）：它的编号，哪一种。
    Entity(u32, crate::menu::MenuKey),
    /// 对着一格方块的合成菜单，原料在菜单自己的格子里（[`crate::block_menu`]）。最后一项是右键那一下点到的方块：
    /// 界面要到这一刻末尾才打开，到那时方块可能已经没了，不能照那时的样子记。
    Block(IVec3, crate::menu::MenuKey, BlockId),
}

/// 不对着方块的界面（指令开的 /crafting、对着生物的）没有位置，记成这个。
pub const HERE: IVec3 = IVec3::new(i32::MIN, i32::MIN, i32::MIN);

impl Menu {
    /// 对着哪个方块；不对着方块的是 [`HERE`]。
    pub fn pos(&self) -> IVec3 {
        match *self {
            Menu::Entity(..) => HERE,
            Menu::Chest(p, _) | Menu::Ender(p) | Menu::Furnace(p) | Menu::Craft(p) | Menu::Cutter(p) | Menu::Hopper(p) | Menu::Dispenser(p) | Menu::Crafter(p) | Menu::Anvil(p) | Menu::Sign(p, _) | Menu::Device(p) | Menu::Config(p) | Menu::Mod(p, _) | Menu::Block(p, ..) => p,
        }
    }

    /// 占着哪几格：双箱子是两格。
    pub fn boxes(&self) -> [Option<IVec3>; 2] {
        [Some(self.pos()), if let Menu::Chest(_, b) = *self { b } else { None }]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    /// 没反应，接着走下一步。
    Pass,
    Done,
    Open(Menu),
    /// 睡觉（床头的位置）。
    Bed(IVec3),
    /// 坐下：坐在 `pos` 这件家具上，屁股在 `at`，脸朝 `yaw`（None = 随便转）。
    Sit { pos: IVec3, at: DVec3, yaw: Option<f32> },
    /// 骑上模组自己管的实体（`Entity.startRiding`，compat-bridge-3 design.md D7）：右键的是 `pos`，实体在 `at`。
    Ride { entity: i32, pos: IVec3, at: DVec3 },
}

/// 拿着东西的那只手。
/// 提示里填的东西：物品（显示它的名字）或数。
#[derive(Clone, Debug)]
pub enum Arg {
    Item(BlockId),
    Num(i32),
    /// 带一位小数的数（Java float 的 %s：4.0、2.5），存的是十倍。
    Tenths(i32),
    /// 另一句翻译（森罗酒馆的“酿造等级”）。
    Key(&'static str),
    /// 原样的字（剩多久 mm:ss）。
    Text(String),
}

pub struct Hand<'a> {
    pub held: &'a mut Slot,
    pub creative: bool,
    /// 还吃得下（Player.canEat）。
    pub hungry: bool,
    /// 吃了方块（蛋糕）：(营养, 饱和系数)。
    pub ate: Option<crate::vitals::Food>,
    /// 玩家眼睛（告示牌分正反面）。
    pub eye: DVec3,
    /// 换出来的东西。
    pub give: Vec<Stack>,
    /// 快捷栏（通电的架子整排换；主手才有）。
    pub hotbar: Option<[Slot; 9]>,
    /// 坐着（坐着能吃盘子里的东西）；吃掉的那个。
    pub seated: bool,
    pub meal: Option<Stack>,
    /// 主背包 36 格（None = 拿不到）。现在没有方块用它。
    pub bag: Option<[Slot; 36]>,
    /// 潜行着（isSecondaryUseActive）。
    pub shift: bool,
    /// 快捷栏上面要显示的提示（翻译键 + 依次填进 %s / %d 的东西）。
    pub say: Option<(&'static str, Vec<Arg>)>,
    /// 碰伤了：原因和扣多少血（烫手 inFire、锯木机）。0 = 没事。
    pub hurt: (crate::vitals::Cause, f32),
    /// 主手是背包第几格（bag 里找料时跳过它；usize::MAX = 没有）。
    pub sel: usize,
    /// 玩家身上要加的效果（屠宰工艺：肉钩、屠宰台宰一刀沾上的）：(效果, 刻, 等级)。
    pub effects: Vec<(crate::vitals::Effect, i32, u8)>,
}

impl<'a> Hand<'a> {
    /// 只有手里的东西，别的都没有（副手的样子）。
    pub(crate) fn new(held: &'a mut Slot, creative: bool) -> Self {
        Hand { held, creative, hungry: true, ate: None, eye: DVec3::ZERO, give: Vec::new(), hotbar: None, seated: false, meal: None, bag: None, shift: false, say: None, hurt: (crate::vitals::Cause::InFire, 0.0), sel: usize::MAX, effects: Vec::new() }
    }
}

impl Hand<'_> {
    fn name(&self) -> &'static str {
        self.held.clone().map_or("", |s| s.name())
    }

    /// 用掉一个。
    pub fn spend(&mut self) {
        if !self.creative
            && let Some(s) = self.held.clone()
        {
            *self.held = s.with(s.count - 1);
        }
    }

    /// 工具磨损一点；用坏了返回 true。
    pub fn wear(&mut self, lv: &mut crate::level::Level) -> bool {
        if self.creative {
            return false;
        }
        let Some(s) = self.held.clone() else { return false };
        *self.held = lv.wear(s, 1);
        self.held.is_none()
    }

    /// ItemUtils.createFilledResult：用一个换一个。
    pub fn trade(&mut self, s: Slot) {
        let Some(s) = s else { return };
        if self.creative {
            return;
        }
        self.spend();
        if self.held.is_none() {
            *self.held = Some(s);
        } else {
            self.give.push(s);
        }
    }
}

pub const DYES: [&str; 16] =
    ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

/// 点在书架 / 架子正面的哪一格：(列, 行) 按 cols × rows 分。
fn hit_cell(u: &Use, id: BlockId, cols: i32, rows: i32) -> Option<usize> {
    if u.face != facing_of(id) {
        return None;
    }
    let q = u.point - u.pos.as_dvec3();
    let x = match DIR_NAMES[u.face] {
        "north" => 1.0 - q.x,
        "south" => q.x,
        "west" => q.z,
        _ => 1.0 - q.z,
    };
    let c = ((x * cols as f64) as i32).clamp(0, cols - 1);
    let r = (((1.0 - q.y) * rows as f64) as i32).clamp(0, rows - 1);
    Some((c + r * cols) as usize)
}

/// 门、活板门能不能用手开（`BlockSetType.canOpenByHand`）。
pub(crate) fn opens_by_hand(id: BlockId) -> bool {
    crate::behavior::door_set(id).map_or_else(|| !reg().block(id).name.starts_with("iron_"), |d| d.by_hand)
}

impl Edits<'_> {
    fn pitch(&mut self) -> f32 {
        self.float() * 0.1 + 0.9
    }

    /// 开、关这一格的门或活板门，带声音。
    fn swing(&mut self, p: IVec3, id: BlockId, open: bool) {
        let pitch = self.pitch();
        self.set(p, withb(id, "open", open));
        self.lv.sound(p, swing_sound(id, open), 1.0, pitch);
    }

    /// `DoorBlock.setOpen`：生物开、关一扇门；已经是这样、不是门的什么也不做。
    pub(crate) fn set_door(&mut self, p: IVec3, open: bool) {
        let id = self.get(p);
        if kind(id) == Kind::Door && on(id, "open") != open {
            self.swing(p, id, open);
            self.flush();
        }
    }

    /// 方块自己的反应。`off` = 副手。
    pub fn use_block(&mut self, u: &Use, h: &mut Hand) -> Did {
        let d = self.use_inner(u, h);
        self.flush();
        d
    }

    fn use_inner(&mut self, u: &Use, h: &mut Hand) -> Did {
        let p = u.pos;
        let id = self.get(p);
        if crate::behavior::overridden(id, crate::behavior::over::USE_ITEM_ON | crate::behavior::over::USE_WITHOUT_ITEM) {
            return self.mod_use(u, h, id);
        }
        self.use_vanilla(u, h)
    }

    /// [`Self::use_inner`] 按类派发的部分；模组子类的 `super.useWithoutItem` 也走这里。
    pub(crate) fn use_vanilla(&mut self, u: &Use, h: &mut Hand) -> Did {
        let r = reg();
        let p = u.pos;
        let id = self.get(p);
        let b = r.block(id);
        let held = h.name();
        match kind(id) {
            Kind::Mod => self.mod_use(u, h, id),
            Kind::Door | Kind::Trapdoor => {
                if !opens_by_hand(id) {
                    return Did::Pass;
                }
                self.swing(p, id, !on(id, "open"));
                Did::Done
            }
            Kind::Gate => {
                let now = !on(id, "open");
                let f = from_yaw(u.yaw);
                let s = if now && facing_of(id) == opposite(f) { face(id, f) } else { id };
                let pitch = self.pitch();
                self.set(p, withb(s, "open", now));
                self.lv.sound(p, swing_sound(id, now), 1.0, pitch);
                Did::Done
            }
            Kind::Lever => {
                self.pull_lever(p, id);
                Did::Done
            }
            Kind::Button => {
                if !on(id, "powered") {
                    self.press_button(p, id);
                } else {
                    // 读档时已经按着的
                    self.lv.schedule(p, 1, 0, false);
                }
                Did::Done
            }
            Kind::Pot => self.use_pot(p, id, h),
            Kind::IeCatwalk | Kind::IeCatwalkStairs if self.catwalk_dye(p, id, h.name()) => Did::Done,
            Kind::Cake => {
                if num(id, "bites") == 0
                    && let Some(cake) = held.ends_with("candle").then(|| r.default_of(&format!("{held}_cake"))).flatten()
                {
                    self.set(p, cake);
                    h.spend();
                    self.lv.sound(p, "block.cake.add_candle", 1.0, 1.0);
                    return Did::Done;
                }
                self.eat_cake(p, id, h)
            }
            Kind::CandleCake => {
                if matches!(held, "flint_and_steel" | "fire_charge") {
                    return Did::Pass;
                }
                if on(id, "lit") && u.point.y - p.y as f64 > 0.5 && h.held.is_none() {
                    self.snuff(p, id);
                    return Did::Done;
                }
                let did = self.eat_cake(p, base("cake"), h);
                if did == Did::Done
                    && let Some(c) = r.item(b.name.trim_end_matches("_cake"))
                {
                    self.pop(p, Stack::new(c, 1));
                }
                did
            }
            Kind::Candle if h.held.is_none() && on(id, "lit") => {
                self.snuff(p, id);
                Did::Done
            }
            Kind::Repeater => {
                self.set(p, cycle_num(id, "delay", 4, 1));
                Did::Done
            }
            Kind::Comparator => {
                let sub = r.is(id, "mode", "compare");
                self.set(p, with(id, "mode", if sub { "subtract" } else { "compare" }));
                self.lv.sound(p, "block.comparator.click", 0.3, if sub { 0.55 } else { 0.5 });
                self.lv.mark(p);
                Did::Done
            }
            Kind::Daylight => {
                self.set(p, withb(id, "inverted", !on(id, "inverted")));
                Did::Done
            }
            Kind::Wire => {
                let sides = HORIZONTAL.map(|d| !r.is(id, DIR_NAMES[d], "none"));
                let (cross, dot) = (sides == [true; 4], sides == [false; 4]);
                if cross || dot {
                    let keep = r.get(id, "power").unwrap_or("0");
                    let s = self.wire_state(if cross { with(base("redstone_wire"), "power", keep) } else { with(Self::wire_cross(), "power", keep) }, p);
                    if s != id {
                        self.set(p, s);
                        return Did::Done;
                    }
                }
                Did::Pass
            }
            Kind::Statue if h.held.is_none() => {
                const POSES: [&str; 4] = ["standing", "sitting", "running", "star"];
                let k = POSES.iter().position(|q| r.is(id, "copper_golem_pose", q)).unwrap_or(0);
                self.set(p, with(id, "copper_golem_pose", POSES[(k + 1) % 4]));
                self.lv.sound(p, "entity.copper_golem.become_statue", 1.0, 1.0);
                Did::Done
            }
            Kind::Note => {
                if u.face == UP && (held.ends_with("_head") || held.ends_with("_skull")) {
                    return Did::Pass;
                }
                let s = cycle_num(self.note_state(p, id), "note", 24, 0);
                self.set(p, s);
                self.play_note(p, s);
                Did::Done
            }
            Kind::Bell => {
                // 照抄 26.3 BellBlock.isProperHit
                let along = crate::place::axis(facing_of(id)) == crate::place::axis(u.face);
                let proper = match r.get(id, "attachment") {
                    Some("floor") => along,
                    Some("ceiling") => true,
                    _ => !along,
                };
                if u.face / 2 == 1 || u.point.y - p.y as f64 > 0.8124 || !proper {
                    return Did::Pass;
                }
                self.ring_bell(p, u.face, true);
                Did::Done
            }
            Kind::Chest | Kind::TrappedChest => {
                let (a, b) = self.chest_halves(p, id);
                let blocked = |q: IVec3| r.state(self.get(q + vec(UP))).flag(flag::CONDUCTOR);
                if blocked(a) || b.is_some_and(blocked) {
                    return Did::Done;
                }
                Did::Open(Menu::Chest(a, b))
            }
            Kind::Barrel => Did::Open(Menu::Chest(p, None)),
            Kind::Shulker => {
                // 盖子那边得有半格空
                let q = p + vec(facing_of(id));
                let n = self.get(q);
                if r.state(n).flag(flag::COLLISION_FULL) { Did::Done } else { Did::Open(Menu::Chest(p, None)) }
            }
            Kind::EnderChest => {
                if r.state(self.get(p + vec(UP))).flag(flag::CONDUCTOR) { Did::Done } else { Did::Open(Menu::Ender(p)) }
            }
            Kind::Furnace => Did::Open(Menu::Furnace(p)),
            Kind::CraftingTable => Did::Open(Menu::Craft(p)),
            Kind::Stonecutter => Did::Open(Menu::Cutter(p)),
            Kind::Hopper => Did::Open(Menu::Hopper(p)),
            Kind::Dispenser | Kind::Dropper => Did::Open(Menu::Dispenser(p)),
            Kind::Crafter => Did::Open(Menu::Crafter(p)),
            Kind::Anvil => Did::Open(Menu::Anvil(p)),
            Kind::Sign => self.use_sign(p, id, h),
            Kind::Bed => {
                let f = facing_of(id);
                let head = if r.is(id, "part", "head") { p } else { p + vec(f) };
                if !r.same_block(self.get(head), id) { Did::Done } else { Did::Bed(head) }
            }
            Kind::Campfire => {
                let Some((s, (_, time))) = h.held.clone().and_then(|s| Some((s.clone(), rules().campfire_cook(s.id)?))) else { return Did::Pass };
                let be = self.entity(p);
                let Some(i) = be.items.iter().position(|x| x.is_none()) else { return Did::Done };
                be.items[i] = Some(Stack { count: 1, ..s });
                (be.data[i], be.total[i]) = (0, time);
                h.spend();
                Did::Done
            }
            Kind::Books => {
                let Some(i) = hit_cell(u, id, 3, 2) else { return Did::Pass };
                let have = self.entity(p).items[i].clone();
                let book = h.held.clone().filter(|s| rules().tag("bookshelf_books").contains(&s.id));
                match (have, book) {
                    (None, Some(s)) => {
                        let be = self.entity(p);
                        be.items[i] = Some(Stack { count: 1, ..s });
                        be.data[0] = i as u16 + 1;
                        h.spend();
                        self.lv.sound(p, "block.chiseled_bookshelf.insert", 1.0, 1.0);
                    }
                    (Some(s), _) => {
                        let be = self.entity(p);
                        be.items[i] = None;
                        be.data[0] = i as u16 + 1;
                        h.give.push(s);
                        self.lv.sound(p, "block.chiseled_bookshelf.pickup", 1.0, 1.0);
                    }
                    _ => return Did::Done,
                }
                self.inventory_changed(p);
                Did::Done
            }
            Kind::Shelf => self.use_shelf(u, p, id, h),
            Kind::Composter => self.use_composter(p, id, h),
            Kind::Cauldron => self.use_cauldron(p, id, h),
            Kind::Berry => {
                let age = num(id, "age");
                if age < 2 || held == "bone_meal" && age < 3 {
                    return Did::Pass;
                }
                let n = 1 + self.int(2) as u8 + (age == 3) as u8;
                if let Some(s) = Stack::named("sweet_berries", n) {
                    self.pop(p, s);
                }
                let pitch = 0.8 + self.float() * 0.4;
                self.lv.sound(p, "block.sweet_berry_bush.pick_berries", 1.0, pitch);
                self.set(p, with(id, "age", "1"));
                Did::Done
            }
            Kind::CaveVines | Kind::CaveVinesBody if on(id, "berries") => {
                if let Some(s) = Stack::named("glow_berries", 1) {
                    self.pop(p, s);
                }
                let pitch = 0.8 + self.float() * 0.4;
                self.lv.sound(p, "block.cave_vines.pick_berries", 1.0, pitch);
                self.set(p, withb(id, "berries", false));
                Did::Done
            }
            Kind::Pumpkin if held == "shears" => {
                let f = if u.face / 2 == 1 { opposite(from_yaw(u.yaw)) } else { u.face };
                self.set(p, face(base("carved_pumpkin"), f));
                if let Some(s) = Stack::named("pumpkin_seeds", 4) {
                    self.pop(p, s);
                }
                self.lv.sound(p, "block.pumpkin.carve", 1.0, 1.0);
                h.wear(self.lv);
                Did::Done
            }
            Kind::Beehive if num(id, "honey_level") >= 5 && matches!(held, "shears" | "glass_bottle") => {
                if held == "shears" {
                    if let Some(s) = Stack::named("honeycomb", 3) {
                        self.pop(p, s);
                    }
                    h.wear(self.lv);
                } else {
                    h.trade(Stack::named("honey_bottle", 1));
                }
                self.lv.sound(p, if held == "shears" { "block.beehive.shear" } else { "item.bottle.fill" }, 1.0, 1.0);
                self.set(p, with(id, "honey_level", "0"));
                if !crate::mob::bee::smoky(|q| self.get(q), p) {
                    self.lv.events.push(crate::level::Event::Rouse { pos: p });
                }
                Did::Done
            }
            Kind::RedstoneOre => {
                self.glow_ore(p, id);
                Did::Pass
            }
            Kind::Tnt if matches!(held, "flint_and_steel" | "fire_charge") => {
                // TntBlock.useItemOn：规则 `tnt_explodes` 关着时点不着，提示一句，再交给手持物品自己的用法。
                if !self.ignite(p) {
                    h.say = Some(("block.minecraft.tnt.disabled", Vec::new()));
                    return Did::Pass;
                }
                if held == "fire_charge" {
                    // TNT 自己发出引燃声，这里不走 FireChargeItem.useOn 的音效。
                    h.spend();
                } else {
                    h.wear(self.lv);
                    self.lv.sound(p, "item.flintandsteel.use", 1.0, 1.0);
                }
                Did::Done
            }
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Desk => Did::Open(Menu::Device(self.desk_use(p, id))),
            // CircuitTableMenu.instruction 只在界面里：每回打开都是空的
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::CircuitTable => {
                let m = Self::desk_master(id, p);
                self.table_set(m, None, "");
                Did::Open(Menu::Device(m))
            }
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::LogicUnit => Did::Open(Menu::Device(p)),
            // IInteractionObjectIE.getGuiMaster：开主方块的界面
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Cloche => Did::Open(Menu::Device(self.cloche_master(p, id))),
            // MachineInterfaceBlockEntity.interact：开界面（不是容器）
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::MachineInterface => Did::Open(Menu::Config(p)),
            Kind::Tech if crate::tech::crates::is_crate(id) => self.crate_use(p, h),
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Toolbox => self.toolbox_use(p, h),
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::CraftTable => {
                self.craft_table_update(p);
                Did::Open(Menu::Device(p))
            }
            // IInteractionObjectIE：分拣器开界面
            Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Sorter | crate::tech::Tk::FluidSorter | crate::tech::Tk::Batcher) => Did::Open(Menu::Device(p)),
            Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Mek(_)) => self.mek_use(u, h),
            Kind::Tech => match self.ie_use(u, h) {
                Some(true) => Did::Done,
                _ => Did::Pass,
            },
            Kind::IeMultiblock => self.ie_mb_use(u, h).unwrap_or(Did::Pass),
            _ => Did::Pass,
        }
    }

    fn snuff(&mut self, p: IVec3, id: BlockId) {
        self.set(p, withb(id, "lit", false));
        self.lv.sound(p, "block.candle.extinguish", 1.0, 1.0);
    }

    fn eat_cake(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if !h.hungry {
            return Did::Pass;
        }
        h.ate = Some(crate::vitals::Food::plain(2, 0.1));
        let n = num(id, "bites");
        self.lv.sound(p, "entity.generic.eat", 0.5, 1.0);
        if n < 6 {
            self.set(p, with(id, "bites", &(n + 1).to_string()));
        } else {
            self.set(p, AIR);
        }
        Did::Done
    }

    pub fn glow_ore(&mut self, p: IVec3, id: BlockId) {
        if kind(id) == Kind::RedstoneOre && !on(id, "lit") {
            self.set(p, withb(id, "lit", true));
            self.flush();
        }
    }

    fn use_pot(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let r = reg();
        let content = |n: &str| match n {
            "azalea" => "potted_azalea_bush".to_string(),
            "flowering_azalea" => "potted_flowering_azalea_bush".to_string(),
            n => format!("potted_{n}"),
        };
        let name = r.block(id).name;
        // FlowerPotBlock 按物品放下去的方块找盆栽（大麻种子 → 大麻 → potted_hemp）
        let plant = |s: crate::item::Stack| r.item_of(s.id).and_then(|i| i.block).map_or(s.name(), |b| r.blocks[b as usize].name);
        let into = h.held.clone().and_then(|s| r.default_of(&content(plant(s))));
        match (into, name == "flower_pot") {
            (Some(s), true) => {
                self.set(p, s);
                h.spend();
            }
            (Some(_), false) | (None, true) => {}
            (None, false) => {
                let give = r.blocks.iter().find(|q| !q.name.starts_with("potted_") && content(q.name) == name).and_then(|q| r.item_id(q.base));
                if let Some(g) = give.filter(|_| !h.creative || h.held.is_none()) {
                    h.give.push(Stack::new(g, 1));
                }
                self.set(p, base("flower_pot"));
            }
        }
        Did::Done
    }

    fn use_sign(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let back = !self.sign_front(p, id, h.eye);
        let held = h.name();
        let side = back as usize;
        let sign = self.entity(p).sign.get_or_insert_with(|| new_sign(id));
        if sign.waxed {
            self.lv.sound(p, "block.sign.waxed_interact_fail", 1.0, 1.0);
            return if h.held.is_some() { Did::Pass } else { Did::Done };
        }
        let written = sign.text[side].iter().any(|l| !l.is_empty());
        let dye = held.strip_suffix("_dye").and_then(|c| DYES.iter().position(|d| *d == c)).map(|c| c as u8);
        let sound = match held {
            "honeycomb" => {
                sign.waxed = true;
                "item.honeycomb.wax_on"
            }
            "glow_ink_sac" if written && !sign.glow[side] => {
                sign.glow[side] = true;
                "item.glow_ink_sac.use"
            }
            "ink_sac" if written && sign.glow[side] => {
                sign.glow[side] = false;
                "item.ink_sac.use"
            }
            _ => match dye {
                Some(c) if written && sign.color[side] != c => {
                    sign.color[side] = c;
                    "item.dye.use"
                }
                _ => return Did::Open(Menu::Sign(p, back)),
            },
        };
        h.spend();
        self.lv.sound(p, sound, 1.0, 1.0);
        Did::Done
    }

    /// SignBlockEntity.isFacingFrontText。
    pub fn sign_front(&self, p: IVec3, id: BlockId, eye: DVec3) -> bool {
        let d = eye - (p.as_dvec3() + 0.5);
        let angle = d.z.atan2(d.x).to_degrees() as f32 - 90.0;
        let diff = (angle - sign_yaw(id)).rem_euclid(360.0);
        diff.min(360.0 - diff) <= 90.0
    }

    /// 写好告示牌。
    /// 铁砧用了一次：12% 的机会变旧，最旧的碎掉。
    pub fn wear_anvil(&mut self, p: IVec3, creative: bool) {
        let id = self.get(p);
        if kind(id) != Kind::Anvil {
            return;
        }
        if creative || self.float() >= 0.12 {
            self.lv.sound(p, "block.anvil.use", 1.0, 1.0);
            return;
        }
        let next = match reg().block(id).name {
            "anvil" => "chipped_anvil",
            "chipped_anvil" => "damaged_anvil",
            _ => "",
        };
        match reg().default_of(next) {
            Some(n) => {
                self.set(p, reg().copy_props(id, n));
                self.lv.sound(p, "block.anvil.use", 1.0, 1.0);
            }
            None => {
                self.set(p, AIR);
                self.lv.sound(p, "block.anvil.destroy", 1.0, 1.0);
            }
        }
    }

    /// 打开 / 关上一个界面：盖子的声音、木桶开合、陷阱箱的信号。
    pub fn view(&mut self, m: &Menu, open: bool) {
        let p = m.pos();
        let id = self.get(p);
        // 模组方块实体的开关回调（mod-item-blockentity design.md D8）；不带方块实体的模组方块下面也是什么都不做
        if kind(id) == Kind::Mod {
            if let (Menu::Chest(..) | Menu::Mod(..), Some(t)) = (m, crate::block_entity::of_state(id)) {
                self.mod_view(p, t, open);
            }
            return;
        }
        let (mut p, b) = match *m {
            Menu::Chest(a, b) => (a, b),
            Menu::Ender(p) => (p, None),
            _ => return,
        };
        let word = if open { "open" } else { "close" };
        let mut name = "block.ender_chest".to_string();
        // 头一个人打开、最后一个人关上时才出声、木桶才开合（`ContainerOpenersCounter`）
        let mut turned = false;
        if matches!(m, Menu::Ender(_)) {
            if reg().block(id).name != "ender_chest" {
                return; // 已经拆了
            }
            let busy = self.count_viewer(p, open, &mut turned);
            self.lv.events.push(crate::level::Event::Lid { pos: p, open: busy });
        } else {
            for q in [Some(p), b].into_iter().flatten() {
                let id = self.get(q);
                if crate::level::slots(kind(id)) == 0 {
                    continue; // 这一半已经拆了，剩下的一半照样少一个人
                }
                if !turned {
                    p = q; // 从还在的那一半出声
                }
                let busy = self.count_viewer(q, open, &mut turned);
                if kind(id) != Kind::Barrel {
                    self.lv.events.push(crate::level::Event::Lid { pos: q, open: busy });
                }
                let n = reg().block(id).name;
                name = match kind(id) {
                    Kind::Barrel => {
                        if on(id, "open") != busy {
                            self.set(q, withb(id, "open", busy));
                        }
                        "block.barrel".into()
                    }
                    Kind::Shulker => "block.shulker_box".into(),
                    _ if n.contains("copper_chest") => "block.copper_chest".into(),
                    _ => "block.chest".into(),
                };
                if kind(id) == Kind::TrappedChest {
                    for d in 0..6 {
                        self.lv.mark(q + vec(d));
                        (0..6).for_each(|e| self.lv.mark(q + vec(d) + vec(e)));
                    }
                }
            }
        }
        if turned {
            let pitch = self.lv.float() * 0.1 + 0.9;
            self.lv.sound(p, format!("{name}.{word}"), 0.5, pitch);
        }
    }

    /// `p` 多一个或者少一个人看着，返回还有没有人。从没人到有人、从有人到没人时 `turned` 变成 true。
    fn count_viewer(&mut self, p: IVec3, open: bool, turned: &mut bool) -> bool {
        let be = self.entity(p);
        let was = be.viewers;
        be.viewers = if open { was.saturating_add(1) } else { was.saturating_sub(1) };
        *turned |= (was > 0) != (be.viewers > 0);
        be.viewers > 0
    }

    pub fn write_sign(&mut self, p: IVec3, back: bool, lines: [String; 4]) {
        let id = self.get(p);
        if kind(id) == Kind::Sign {
            let s: &mut Sign = self.entity(p).sign.get_or_insert_with(|| new_sign(id));
            s.text[back as usize] = lines;
        }
    }

    fn use_shelf(&mut self, u: &Use, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let Some(i) = hit_cell(u, id, 3, 1) else { return Did::Pass };
        if !on(id, "powered") {
            let had = self.entity(p).items[i].clone();
            if had.is_none() && h.held.is_none() {
                return Did::Pass;
            }
            let put = h.held.clone();
            self.entity(p).items[i] = put.clone();
            *h.held = if h.creative && had.is_none() { put.clone() } else { had.clone() };
            self.lv.sound(p, if had.is_none() { "block.shelf.place_item" } else if put.is_none() { "block.shelf.take_item" } else { "block.shelf.single_swap" }, 1.0, 1.0);
            self.inventory_changed(p);
            return Did::Done;
        }
        // 通电：整排和快捷栏右边对齐着换
        let Some(mut bar) = h.hotbar.clone() else { return Did::Pass };
        let row = self.shelf_row(p, id);
        let start = 9 - row.len() * 3;
        for (k, &q) in row.iter().enumerate() {
            for j in 0..3 {
                let slot = &mut bar[start + k * 3 + j];
                std::mem::swap(slot, &mut self.entity(q).items[j]);
            }
            self.inventory_changed(q);
        }
        h.hotbar = Some(bar);
        self.lv.sound(p, "block.shelf.multi_swap", 1.0, 1.0);
        Did::Done
    }

    /// `LeverBlock.pull`
    pub(crate) fn pull_lever(&mut self, p: IVec3, id: BlockId) {
        let now = !on(id, "powered");
        self.set(p, withb(id, "powered", now));
        self.lv.sound(p, "block.lever.click", 0.3, if now { 0.6 } else { 0.5 });
    }

    /// `ButtonBlock.press`
    pub(crate) fn press_button(&mut self, p: IVec3, id: BlockId) {
        self.set(p, withb(id, "powered", true));
        self.lv.schedule(p, if reg().block(id).name.contains("stone") { 20 } else { 30 }, 0, false);
        self.lv.sound(p, format!("{}.click_on", sound_set(id)), 1.0, 1.0);
    }

    /// `p` 的钟响一下，往 `dir` 晃（`BellBlock.attemptToRing`）。`by_player`：是不是玩家敲的，写进 [`crate::hooks::BellRing`]。
    /// 不查 `p` 是不是钟。
    pub fn ring_bell(&mut self, p: IVec3, dir: usize, by_player: bool) {
        self.lv.sound(p, "block.bell.use", 2.0, 1.0);
        self.lv.events.push(crate::level::Event::Ring { pos: p, dir });
        // 客户端预测时不发，等服务端那一次（原版 `attemptToRing` 也只在服务端响）
        if !self.lv.client_side {
            self.fire::<crate::hooks::BellRing>(&mut crate::hooks::BellRing { pos: p, dir, by_player });
        }
    }

    /// `p` 那个堆满的堆肥桶出什么：骨粉，模组能换。
    pub(crate) fn composted(&mut self, p: IVec3) -> Option<Stack> {
        let mut ev = crate::hooks::ComposterExtract { pos: p, result: Stack::named("bone_meal", 1)? };
        self.fire::<crate::hooks::ComposterExtract>(&mut ev);
        Some(ev.result)
    }

    /// 漏斗从堆肥桶下面抽，不出声（`ComposterBlock.OutputContainer`）。
    pub(crate) fn pull_compost(&mut self, hopper: IVec3, q: IVec3) -> bool {
        let id = self.get(q);
        if kind(id) != Kind::Composter || num(id, "level") != 8 {
            return false;
        }
        let Some(s) = self.composted(q) else { return false };
        if crate::item::insert(&mut self.entity(hopper).items, s) != 0 {
            return false;
        }
        self.set(q, with(id, "level", "0"));
        true
    }

    /// 漏斗、投掷器往 `p` 的堆肥桶里放一个，`from` 是从桶的哪一面放（`ComposterBlock.InputContainer`）。返回放没放进去。
    pub(crate) fn push_compost(&mut self, p: IVec3, from: usize, s: &Stack) -> bool {
        if from != UP {
            return false;
        }
        let Some(up) = self.add_compost(p, s.id) else { return false };
        self.compost_effects(p, up);
        true
    }

    /// 往 `p` 的堆肥桶里放一个 `item`，看运气升一级（`ComposterBlock.addLayer`）。返回升没升；
    /// None = 不是堆肥桶、满了，或者这东西不能堆肥。
    fn add_compost(&mut self, p: IVec3, item: BlockId) -> Option<bool> {
        let id = self.get(p);
        if kind(id) != Kind::Composter {
            return None;
        }
        let n = num(id, "level");
        let chance = rules().compost(item).filter(|_| n < 7)?;
        let up = n == 0 || self.int(100) < chance as i32;
        if up {
            self.set(p, with(id, "level", &(n + 1).to_string()));
        }
        Some(up)
    }

    /// 往堆肥桶里放东西的声音和粒子（`levelEvent 1500`，`ComposterBlock.handleFill`），`up` 是升没升一级。
    pub fn compost_effects(&mut self, p: IVec3, up: bool) {
        // 客户端收到事件时方块还没改（改的方块这一刻最后才发），看的是升级以前的
        let n = num(self.get(p), "level").saturating_sub(up as u32);
        self.lv.sound(p, if up { "block.composter.fill_success" } else { "block.composter.fill" }, 1.0, 1.0);
        // 桶壁里面、从桶底往上 1/32 格到桶口，均匀地放（`ComposterBlock.SHAPES`：桶底在 max(1 + 2n, 2) 像素高）
        let low = (1 + 2 * n).max(2) as f64 / 16.0 + 0.03125;
        self.lv.puff("composter", p.as_dvec3() + DVec3::new(0.5, (low + 1.0) / 2.0, 0.5), DVec3::new(0.3125, (1.0 - low) / 2.0, 0.3125), 10);
    }

    /// 没有玩家也能往 `p` 的堆肥桶里放一个（`ComposterBlock.insertItem`）：放进去了 `s` 少一个，返回 true。
    /// 不出声、没有粒子，要的话再叫 [`Self::compost_effects`]。
    pub fn insert_compost(&mut self, p: IVec3, s: &mut Stack) -> bool {
        let used = s.count > 0 && self.add_compost(p, s.id).is_some();
        s.count -= used as u8;
        used
    }

    /// 拿出 `p` 那个堆满的堆肥桶里的骨粉，掉在桶口上面（`ComposterBlock.extractProduce`）。不是 8 级的返回 false。
    pub fn extract_compost(&mut self, p: IVec3) -> bool {
        let id = self.get(p);
        if kind(id) != Kind::Composter || num(id, "level") != 8 {
            return false;
        }
        // 客户端预测时不掉东西，也不发事件
        if !self.lv.client_side
            && let Some(stack) = self.composted(p)
        {
            let mut off = |k: f64| (self.lv.float() as f64 - 0.5) * k;
            let pos = p.as_dvec3() + DVec3::new(0.5 + off(0.7), 1.01, 0.5 + off(0.7));
            // `new ItemEntity(level, x, y, z, stack)` 的初速
            let vel = DVec3::new(off(0.2), 0.2, off(0.2));
            self.lv.events.push(crate::level::Event::Throw { pos, vel, stack });
        }
        self.set(p, with(id, "level", "0"));
        self.lv.sound(p, "block.composter.empty", 1.0, 1.0);
        true
    }

    fn use_composter(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if self.extract_compost(p) {
            return Did::Done;
        }
        let Some(s) = h.held.clone().filter(|s| rules().compost(s.id).is_some()) else { return Did::Pass };
        // 7 级的还没熟，放不进去，也算点过了。升不升级看运气，客户端不猜，等服务端（`level instanceof ServerLevel`）
        if num(id, "level") < 7
            && !self.lv.client_side
            && let Some(up) = self.add_compost(p, s.id)
        {
            h.spend();
            self.compost_effects(p, up);
        }
        Did::Done
    }

    /// 炼药锅少一级，没了就是空的（`LayeredCauldronBlock.lowerFillLevel`）。`id` 是少之前的样子。
    fn lower_cauldron(&mut self, p: IVec3, id: BlockId) {
        let level = num(id, "level");
        self.set(p, if level > 1 { with(id, "level", &(level - 1).to_string()) } else { base("cauldron") });
    }

    /// 烧着的在 `p` 的炼药锅里灭了火（`LayeredCauldronBlock.handleEntityOnFireInside`）：少一级，细雪化成水。
    pub fn douse_in_cauldron(&mut self, p: IVec3) {
        let id = self.get(p);
        match reg().block(id).name {
            "water_cauldron" => self.lower_cauldron(p, id),
            "powder_snow_cauldron" => self.lower_cauldron(p, with(base("water_cauldron"), "level", &num(id, "level").to_string())),
            _ => return,
        }
        self.flush();
    }

    fn use_cauldron(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let n = reg().block(id).name;
        let level = num(id, "level");
        let full = |name: &str| with(base(name), "level", "3");
        let held = h.name();
        let (state, back, sound) = match held {
            "water_bucket" => (full("water_cauldron"), "bucket", "item.bucket.empty"),
            "lava_bucket" => (base("lava_cauldron"), "bucket", "item.bucket.empty_lava"),
            "powder_snow_bucket" => (full("powder_snow_cauldron"), "bucket", "item.bucket.empty_powder_snow"),
            "bucket" => match n {
                "lava_cauldron" => (base("cauldron"), "lava_bucket", "item.bucket.fill_lava"),
                "water_cauldron" if level == 3 => (base("cauldron"), "water_bucket", "item.bucket.fill"),
                "powder_snow_cauldron" if level == 3 => (base("cauldron"), "powder_snow_bucket", "item.bucket.fill_powder_snow"),
                _ => return Did::Pass,
            },
            // 装水、倒水：空炼药锅只收水瓶，有水的只收水瓶、没满才收（CauldronInteractions）
            "glass_bottle" if n == "water_cauldron" => {
                let Some(full) = crate::item::water_bottle() else { return Did::Pass };
                h.trade(Some(full));
                self.lower_cauldron(p, id);
                self.lv.sound(p, "item.bottle.fill", 1.0, 1.0);
                return Did::Done;
            }
            _ if h.held.clone().is_some_and(|s| crate::item::is_water_bottle(&s)) => match n {
                "cauldron" => (with(base("water_cauldron"), "level", "1"), "glass_bottle", "item.bottle.empty"),
                "water_cauldron" if level < 3 => (with(id, "level", &(level + 1).to_string()), "glass_bottle", "item.bottle.empty"),
                _ => return Did::Pass,
            },
            _ => {
                // 洗掉潜影盒的颜色，不出声（`shulkerBoxInteraction`）
                if n == "water_cauldron"
                    && held.ends_with("_shulker_box")
                    && let Some(s) = h.held.clone()
                {
                    let clean = Stack { id: base("shulker_box"), count: 1, ..s };
                    // `createFilledResult(…, limitCreativeStackSize = false)`：创造模式手里的不少，洗好的照样给
                    if h.creative {
                        h.give.push(clean);
                    } else {
                        h.trade(Some(clean));
                    }
                    self.lower_cauldron(p, id);
                    return Did::Done;
                }
                return Did::Pass;
            }
        };
        h.trade(Stack::named(back, 1));
        self.set(p, state);
        self.lv.sound(p, sound, 1.0, 1.0);
        Did::Done
    }

    // ---------------- 物品点方块 ----------------

    /// Item.useOn：工具、骨粉、打火石、蜂巢。方块物品和桶另外走。
    pub fn use_item_on(&mut self, u: &Use, h: &mut Hand) -> Did {
        // ConnectorRedstoneBlockEntity / ConnectorProbeBlockEntity.screwdriverUseSide：开设置界面
        if h.name() == "ie_screwdriver" && crate::tech::ie::has_config(self.get(u.pos)) {
            return Did::Open(Menu::Config(u.pos));
        }
        let ok = self.item_inner(u, h);
        self.flush();
        if ok { Did::Done } else { Did::Pass }
    }

    fn item_inner(&mut self, u: &Use, h: &mut Hand) -> bool {
        let p = u.pos;
        let id = self.get(p);
        let name = reg().block(id).name;
        let held = h.name();
        let above = self.get(p + vec(UP));
        // HammerItem.onItemUseFirst：工程师锤先试成形多方块
        if held == "hammer" && (self.post_hammer(u) || self.catwalk_hammer(u) || self.ie_hammer(u) || self.ie_hammer_use(u, h)) {
            return true;
        }
        // 线圈接线（WireCoilItem.useOn）、剪线钳（WirecutterItem.useOn）、螺丝刀（IScrewdriverInteraction）
        if let Some(r) = self.ie_coil(u, h) {
            return r;
        }
        if held == "wirecutter"
            && let Some(r) = self.ie_cut(u, h, h.eye - DVec3::Y * 1.62)
        {
            return r;
        }
        if held == "ie_screwdriver" && self.ie_screwdriver(u, h) {
            return true;
        }
        // CoresampleItem.useOn：潜行放成岩芯样本方块
        if held == "coresample" && u.shift {
            return self.coresample_place(u, h);
        }
        // 沉浸原油 OilCanItem.useOn
        // 沉浸原油 ProjectorItem.useOn
        if held == "projector"
            && let Some(r) = self.projector_use_on(u, h)
        {
            return r;
        }
        if held == "oil_can" {
            return self.oil_can_use(u, h);
        }
        match held {
            "bone_meal" => {
                let ok = self.bone_meal(p, u.face);
                if ok {
                    h.spend();
                }
                return ok;
            }
            "flint_and_steel" | "fire_charge" => {
                let lights = matches!(kind(id), Kind::Campfire | Kind::Candle | Kind::CandleCake) && !on(id, "lit") && !on(id, "waterlogged");
                let q = if lights { p } else { p + vec(u.face) };
                if !lights && self.get(q) != AIR || !self.ignite(q) {
                    return false;
                }
                if held == "fire_charge" {
                    // FireChargeItem.playSound：两次随机数相减，音高集中在 1 附近。
                    let pitch = (self.float() - self.float()) * 0.2 + 1.0;
                    self.lv.sound(q, "item.firecharge.use", 1.0, pitch);
                    h.spend();
                } else {
                    let pitch = self.float() * 0.4 + 0.8;
                    self.lv.sound(q, "item.flintandsteel.use", 1.0, pitch);
                    h.wear(self.lv);
                }
                return true;
            }
            "honeycomb" => {
                let Some(to) = rules().wax(name) else { return false };
                self.swap_block(p, id, base(to));
                self.lv.sound(p, "item.honeycomb.wax_on", 1.0, 1.0);
                self.lv.puff("wax_on", p.as_dvec3() + 0.5, DVec3::splat(0.6), 15);
                h.spend();
                return true;
            }
            "shears" => {
                if !matches!(kind(id), Kind::Kelp | Kind::CaveVines) || num(id, "age") >= 25 {
                    return false;
                }
                self.set(p, with(id, "age", "25"));
                self.lv.sound(p, "block.growing_plant.crop", 1.0, 1.0);
                h.wear(self.lv);
                return true;
            }
            _ => {}
        }
        let Some((_, tool)) = held.split_once('_') else { return false };
        if h.held.clone().is_none_or(|s| s.durability() == 0) {
            return false;
        }
        match tool {
            "axe" => {
                let Some((to, sound)) = rules().axe(name) else { return false };
                self.swap_block(p, id, base(to));
                self.lv.sound(p, sound, 1.0, 1.0);
                if sound != "item.axe.strip" {
                    self.lv.puff(if sound.ends_with("scrape") { "scrape" } else { "wax_off" }, p.as_dvec3() + 0.5, DVec3::splat(0.6), 15);
                }
            }
            "shovel" => {
                if kind(id) == Kind::Campfire && on(id, "lit") {
                    self.set(p, withb(id, "lit", false));
                    self.lv.sound(p, "entity.generic.extinguish_fire", 0.5, 2.6);
                } else if u.face != DOWN && above == AIR && tag(id, "turns_into_dirt_path") {
                    self.set(p, base("dirt_path"));
                    self.lv.sound(p, "item.shovel.flatten", 1.0, 1.0);
                } else {
                    return false;
                }
            }
            "hoe" => {
                if name == "rooted_dirt" {
                    self.set(p, world::DIRT);
                    if let Some(s) = Stack::named("hanging_roots", 1) {
                        self.pop(p + vec(u.face), s);
                    }
                } else if u.face == DOWN || above != AIR {
                    return false;
                } else if name == "coarse_dirt" {
                    self.set(p, world::DIRT);
                } else if matches!(name, "grass_block" | "dirt_path" | "dirt") {
                    self.set(p, base("farmland"));
                } else {
                    return false;
                }
                self.lv.sound(p, "item.hoe.till", 1.0, 1.0);
            }
            _ => return false,
        }
        h.wear(self.lv);
        true
    }

    /// BucketItem.use。`hit` = 视线碰到的格子和那一面（空桶要算流体源头）。
    pub fn use_bucket(&mut self, hit: IVec3, normal: IVec3, h: &mut Hand) -> bool {
        let name = h.name();
        let ok = match name {
            "bucket" => {
                let got = self.scoop(hit);
                let ok = got.is_some();
                if ok {
                    h.trade(got);
                }
                ok
            }
            // 玻璃瓶从水里装一瓶（水不会少）
            "glass_bottle" => {
                // 没有药水、也没装农夫琐事2 时瓶子留着
                let full = crate::item::water_bottle();
                // 含水方块也行（BottleItem 看的是流体）
                let ok = full.is_some() && self.water_at(hit);
                if ok {
                    h.trade(full);
                    self.lv.sound(hit, "item.bottle.fill", 1.0, 1.0);
                }
                ok
            }
            "water_bucket" | "lava_bucket" => {
                let id = self.get(hit);
                // 含水方块：水直接灌进去
                let into = name == "water_bucket" && reg().block(id).has("waterlogged") && !on(id, "waterlogged") && !reg().is(id, "type", "double");
                let q = if into || kind(id) == Kind::Liquid { hit } else { hit + normal };
                let ok = self.pour(q, name) || into && self.pour(hit + normal, name);
                if ok {
                    h.trade(Stack::named("bucket", 1));
                }
                ok
            }
            // 模组流体的桶：不灌进含水方块（只有水能）
            _ if reg().mod_bucket(name).is_some() => {
                let q = if kind(self.get(hit)) == Kind::Liquid { hit } else { hit + normal };
                let ok = self.pour(q, name);
                if ok {
                    h.trade(Stack::named("bucket", 1));
                }
                ok
            }
            _ => false,
        };
        self.flush();
        ok
    }

    // ---------------- 挖 ----------------

    /// 左键敲一下（不管挖没挖掉）。
    pub fn attack(&mut self, p: IVec3) {
        let id = self.get(p);
        match kind(id) {
            Kind::Note => self.play_note(p, id),
            Kind::RedstoneOre => self.glow_ore(p, id),
            _ => {}
        }
        self.flush();
    }

    /// 玩家挖掉一格：先触发破坏方块事件，交出的命令不论取消没有马上执行（NeoForge `fireBlockBreak` 在 `destroyBlock`
    /// 开头）；被取消就到此为止，返回 false（client 不扣耐久、不加疲劳）。没取消、这一格被命令换掉或拆掉了时
    /// 走 [`Self::dig_replaced`]，否则照常挖（vanilla-parity design.md D7）。
    pub fn dig(&mut self, p: IVec3, who: &crate::hooks::Actor) -> bool {
        let id = self.get(p);
        if id == AIR {
            return false;
        }
        if self.lv.hooks.has::<crate::hooks::BreakBlock>() {
            let mut ev = crate::hooks::BreakBlock { pos: p, state: id, actor: who, cancel: false };
            let (cmds, layer) = self.fire_later::<crate::hooks::BreakBlock>(&mut ev);
            self.exec(cmds, layer);
            if ev.cancel {
                self.flush();
                return false;
            }
            if self.get(p) != id {
                self.dig_replaced(p, id, who);
                return true;
            }
        }
        self.dig_as(p, who.held.clone(), who.creative(), Some(who));
        true
    }

    /// 破坏方块事件的命令把这一格换掉或拆掉了：照 26.3 `ServerPlayerGameMode.destroyBlock` 事件之后的部分（NeoForge 补丁），
    /// 用事件前记下的状态 `id` 出粒子和声音、算能不能采集和掉落，把这一格现在的方块移除（`removeBlock`）。
    /// 这一格已经是空的（只剩流体）时 `removeBlock` 返回 false：不掉东西、不发掉落事件和方块被破坏事件。
    /// `dig_as` 里按方块种类的特殊处理都不做：那个方块已经不在了（vanilla-parity design.md D7）。
    #[inline(never)]
    fn dig_replaced(&mut self, p: IVec3, id: BlockId, who: &crate::hooks::Actor) {
        // playerWillDestroy：按记下的状态出粒子和声音（火不出，同 destroy_by）
        if kind(id) != Kind::Fire {
            self.lv.events.push(crate::level::Event::Broke { pos: p, id });
        }
        let now = self.get(p);
        // level.getFluidState(pos).createLegacyBlock()：液体本身就是它的流体方块
        let left = if kind(now) == Kind::Liquid { now } else { self.leftover(now) };
        if now == left {
            self.flush();
            return;
        }
        // 生存模式：采集判断和掉落列表用记下的状态，在移除之前算（读到的方块实体是这一格现在的）
        let survival = !who.creative();
        let (mut list, mut xp) = if survival && can_harvest(who.held.clone(), id) { (self.drops(p, id, who.held.clone()), self.block_xp(p, id, &who.held)) } else { (Vec::new(), 0) };
        let block_entity = self.extra_at(p);
        let keep = std::mem::replace(&mut self.set_flags, crate::behavior::UPDATE_ALL);
        self.set(p, left);
        self.set_flags = keep;
        if survival {
            if self.lv.hooks.has::<crate::hooks::BlockDrops>() {
                let mut ev = crate::hooks::BlockDrops { pos: p, state: id, drops: list, xp, actor: Some(who), block_entity };
                self.fire::<crate::hooks::BlockDrops>(&mut ev);
                (list, xp) = (ev.drops, ev.xp);
            }
            // Block.popResource：规则 `block_drops` 关着时不掉
            if self.lv.game_rules.on(crate::gamerules::Rule::BLOCK_DROPS) {
                for stack in list {
                    self.pop(p, stack);
                }
            }
            self.empty_hive(p, id, &who.held);
            self.pop_xp(p, xp);
        }
        self.fire::<crate::hooks::BlockBroken>(&mut crate::hooks::BlockBroken { pos: p, state: id, actor: Some(who) });
        self.flush();
    }

    /// `BeehiveBlock.playerDestroy`：生存模式挖掉了 `p` 的蜂巢（别的方块不管）。精准采集的带着蜜蜂搬走，不放它们出来，
    /// 附近的也不生气；别的工具当场全放出来，不等生物那边查到蜂巢没了，不然紧接着放回一个会把它们盖掉。
    fn empty_hive(&mut self, p: IVec3, id: BlockId, tool: &Slot) {
        if kind(id) != Kind::Beehive {
            return;
        }
        if !tool.as_ref().is_some_and(|t| crate::enchantment_helper::has_tag(t, &self.lv.enchantments, "minecraft:prevents_bee_spawns_when_mining")) {
            self.lv.events.push(crate::level::Event::Rouse { pos: p });
        } else if let Some(i) = self.lv.hives.iter().position(|h| h.0 == p) {
            self.lv.hives.swap_remove(i);
            self.lv.hives_taken.push(p);
        }
    }

    /// 不是玩家亲手挖的（建造工具、测试场景、连带拆掉的）：照玩家挖的规则拆，不触发破坏方块事件，掉落事件不带玩家。
    pub fn dig_quiet(&mut self, p: IVec3, tool: Slot, creative: bool) {
        self.dig_as(p, tool, creative, None);
    }

    pub(crate) fn dig_as(&mut self, p: IVec3, tool: Slot, creative: bool, who: Option<&crate::hooks::Actor>) {
        let id = self.get(p);
        if id == AIR {
            return;
        }
        let k = kind(id);
        if creative {
            self.quiet = Some(reg().state(id).block);
        }
        if (k == Kind::Mod || crate::behavior::overridden(id, crate::behavior::over::PLAYER_WILL_DESTROY))
            && let Some(b) = crate::behavior::of_state(id)
        {
            b.player_will_destroy(&mut crate::behavior::BlockCtx { e: self }, id, p, creative);
        }
        // 剪刀剪绊线：先解除再拆
        if k == Kind::Tripwire && tool.clone().is_some_and(|t| t.name() == "shears") {
            self.put(p, withb(id, "disarmed", true));
        }
        // 敲活塞头：底座一起没
        if k == Kind::PistonHead {
            let q = p + vec(opposite(facing_of(id)));
            let b = self.get(q);
            if kind(b) == Kind::Piston && on(b, "extended") {
                self.destroy(q, b, tool.clone(), !creative);
            }
        }
        let full = creative && k == Kind::Shulker && self.lv.entities.get(&p).is_some_and(|b| b.items.iter().any(|s| s.is_some()));
        let harvest = !creative && can_harvest(tool.clone(), id);
        if self.get(p) != AIR {
            // TurtleEggBlock.playerDestroy：照常掉一次东西，再少一个蛋；创造模式不走这里，整窝没
            if k == Kind::TurtleEgg && num(id, "eggs") > 1 && !creative {
                self.drop_by(p, id, tool, harvest, who);
                self.lv.events.push(crate::level::Event::Broke { pos: p, id });
                self.set(p, with(id, "eggs", &(num(id, "eggs") - 1).to_string()));
            } else {
                self.destroy_by(p, id, tool.clone(), harvest || full, who);
                if !creative {
                    self.empty_hive(p, id, &tool);
                }
                // IceBlock.playerDestroy：只有服务端做，客户端预测时先是空气
                if !creative && !self.lv.client_side && crate::level::is_ice(id) && !tool.is_some_and(|t| crate::enchantment_helper::has_tag(&t, &self.lv.enchantments, "minecraft:prevents_ice_melting")) && {
                    let below = self.get(p + vec(DOWN));
                    reg().state(below).flag(flag::BLOCKS_MOTION) || kind(below) == Kind::Liquid
                } {
                    self.set(p, base("water"));
                }
            }
        }
        self.flush();
        self.quiet = None;
    }
}

/// 告示牌正面朝哪（角度，跟玩家 yaw 一样的算法）。
pub fn sign_yaw(id: BlockId) -> f32 {
    if reg().block(id).has("rotation") {
        num(id, "rotation") as f32 * 22.5
    } else {
        match DIR_NAMES[facing_of(id)] {
            "south" => 0.0,
            "west" => 90.0,
            "north" => 180.0,
            _ => 270.0,
        }
    }
}

// ---------------- 床 ----------------

/// 从床上起来站哪（AbstractBedBlock.findStandUpPosition）。`get` = 世界，`fits(位置)` = 玩家站得下。
pub fn bed_exit(get: &dyn Fn(IVec3) -> BlockId, head: IVec3, yaw: f32, fits: &dyn Fn(DVec3) -> bool) -> Option<DVec3> {
    let f = facing_of(get(head));
    let fv = vec(f);
    let right = crate::place::cw(f);
    let rv = vec(right);
    // 面朝右边就从左边下
    let rad = yaw.to_radians();
    let side = if rv.x as f32 * -rad.sin() + rv.z as f32 * rad.cos() > 0.0 { -rv } else { rv };
    let around = [side, side - fv, side - fv * 2, -fv * 2, -side - fv * 2, -side - fv, -side, -side + fv, fv, side + fv];
    let floor = |q: IVec3| -> Option<DVec3> {
        // 脚下那格的顶面，高出 1 格以上不算
        let top = |id: BlockId| reg().collision(id).iter().map(|b| b[4]).fold(0.0f32, f32::max) as f64;
        let here = top(get(q));
        let y = if here > 0.0 { if here > 1.0 { return None } else { q.y as f64 + here } } else { q.y as f64 - 1.0 + top(get(q - IVec3::Y)) };
        if here <= 0.0 && top(get(q - IVec3::Y)) <= 0.0 {
            return None;
        }
        Some(DVec3::new(q.x as f64 + 0.5, y, q.z as f64 + 0.5))
    };
    let all = around.iter().copied().chain([IVec3::ZERO, -fv]);
    for o in all {
        for dy in [0, -1, 1] {
            let q = head + o + IVec3::Y * dy;
            if let Some(v) = floor(q).filter(|&v| fits(v)) {
                return Some(v);
            }
        }
    }
    None
}

/// 床头旁边一格有没有挡住（睡不下）。
pub fn bed_blocked(get: &dyn Fn(IVec3) -> BlockId, head: IVec3) -> bool {
    let f = facing_of(get(head));
    let solid = |q: IVec3| reg().state(get(q)).flag(flag::SUFFOCATING);
    solid(head + IVec3::Y) || solid(head - vec(f) + IVec3::Y)
}

/// 新告示牌的字：模组的牌子可以一开始就是别的颜色。
fn new_sign(id: BlockId) -> Box<Sign> {
    let mut s = Box::<Sign>::default();
    if let Some(style) = crate::behavior::sign_style(id) {
        s.color = style.color;
    }
    s
}
