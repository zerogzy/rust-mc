//! 背包（方块、物品）和升级卡。

use crate::defs::{self, TIERS, UPGRADES};
use crate::packs::{self as bp, Kind};
use crate::server::Host;
use crate::work::Where;
use modapi::building::sim::item::name;
use modapi::building::sim::place::Use;
use modapi::{
    AIR, Actor, BlockBehaviour, BlockCtx, BlockEntityType, BlockId, BlockProps, Box6, Cmd, CreativeTab, FluidState, GRAY, Hit, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemKey, ItemProps, ItemUse, Level,
    PlaceCtx, Property, Push, Registrar, Slot, SoundType, Stack, StateView, reg,
};

/// 放在地上的背包（BackpackBlock）。
struct Backpack(Host);

/// 引擎的方向编号对应的名字。
const DIRS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

impl BlockBehaviour for Backpack {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let id = reg().with(c.default, "facing", DIRS[c.horizontal_direction() ^ 1]);
        let here = reg().state(c.view.get(c.pos));
        Some(reg().with_bool(id, "waterlogged", here.water() && here.fluid_amount() == 8))
    }

    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.bool("waterlogged") { FluidState::Water } else { FluidState::Empty }
    }

    fn shape(&self, s: &StateView) -> Vec<Box6> {
        defs::shape(s.get("facing").unwrap_or("north"))
    }

    /// 潜行空手收回手上，不然打开。
    fn use_without_item(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, player: &modapi::Player, _: Hit) -> InteractionResult {
        if player.crouching {
            let Some((_, None)) = c.held() else { return InteractionResult::Pass };
            let s = c.items(pos).first().cloned().flatten();
            c.set_item(pos, 0, None);
            c.set(pos, if reg().is(state, "waterlogged", "true") { modapi::id_of("water").unwrap_or(AIR) } else { AIR });
            c.set_held(s);
            return InteractionResult::Success;
        }
        let h = self.0.clone();
        c.cmd(Cmd::edit(move |cx| h.open(Where::Block(pos), cx)));
        InteractionResult::Success
    }
}

/// 背包物品（BackpackItem）。不是方块物品：潜行才放下。
struct BackpackItem(Host);

impl ItemBehaviour for BackpackItem {
    /// 潜行时先对着箱子存取（存放、补货升级），不然放下。
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        if !u.sneaking() {
            return InteractionResult::Pass;
        }
        let Some(mut s) = u.stack() else { return InteractionResult::Pass };
        let store = c.server_data(self.0.store).clone();
        let mut lv = store.lock();
        if let Some((key, n)) = lv.interact(c.edits(), hit.pos, hit.face, &mut s) {
            u.set_stack(Some(s));
            self.0.say(key, if n > 0 { vec![n.to_string()] } else { vec![] });
            return InteractionResult::Success;
        }
        let Some(block) = reg().default_of(name(s.id)) else { return InteractionResult::Fail };
        let p = u.player();
        let how = Use { pos: hit.pos, face: hit.face, point: hit.point, inside: hit.inside, yaw: p.y_rot, pitch: p.x_rot, shift: true };
        let Some((pos, _)) = c.edits().place_as(block, how, &Actor::new(p, Some(s.clone()))) else { return InteractionResult::Fail };
        // 创造模式手上的不少：放下的是复制的一份（getBackpackCopy）
        if u.creative() {
            lv.copy_pack(&mut s);
        }
        c.set_item(pos, 0, Some(Stack { count: 1, ..s }));
        c.sound_at(pos.as_dvec3() + 0.5, SoundType::WOOL.place, 1.0, 0.8);
        u.consume(1);
        InteractionResult::Success
    }

    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let (h, off) = (self.0.clone(), u.offhand());
        u.cmd(Cmd::edit(move |cx| {
            let at = if off { Where::Off } else { Where::Main(cx.items.selected) };
            h.open(at, cx);
        }));
        InteractionResult::Success
    }

    fn entity_lifespan(&self, s: &Stack, lv: &Level) -> i32 {
        let forever = |i: usize| lv.shared.attachments.get(self.0.store).is_some_and(|p| p.lock().looks.get(i).is_some_and(|l| l.forever));
        if bp::pack_index(s.tag).is_some_and(forever) { i32::MAX } else { 6000 }
    }

    fn can_equip(&self, slot: usize) -> bool {
        slot == crate::work::CHEST
    }

    fn worn_on_back(&self) -> bool {
        true
    }

    fn should_cause_reequip_animation(&self, _: &Stack, _: &Stack, slot_changed: bool) -> bool {
        slot_changed
    }

    fn duplicated(&self, c: &mut BlockCtx, s: &mut Stack) {
        let store = c.server_data(self.0.store).clone();
        store.lock().copy_pack(s);
    }

    /// 升一档：里面的东西、颜色、名字跟着走（BackpackUpgradeRecipe）。
    fn assembled(&self, out: &mut Stack, grid: &[Slot]) {
        keep(out, grid, |s| bp::is_backpack(s.id));
    }

    /// 背包加染料（BackpackDyeRecipe）。
    fn craft_special(&self, grid: &[Slot], w: usize) -> Slot {
        bp::dye(grid, w)
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        t.translatable(&format!("item.sophisticatedbackpacks.{}.tooltip", defs::short(s.id)), GRAY);
    }
}

/// 产物接着用原料里那件的内容。
fn keep(out: &mut Stack, grid: &[Slot], from: impl Fn(&Stack) -> bool) {
    if let Some(g) = grid.iter().flatten().find(|g| from(g)) {
        (out.tag, out.title, out.comps) = (g.tag, g.title.clone(), g.comps.clone());
    }
}

/// 升级卡。
struct Card {
    /// 从基础版、低一档的合出来：设置跟着走（UpgradeNextTierRecipe）。
    next: bool,
}

impl ItemBehaviour for Card {
    fn assembled(&self, out: &mut Stack, grid: &[Slot]) {
        if self.next {
            keep(out, grid, |s| bp::upgrade_info(s.id).is_some_and(|i| i.kind != Kind::Stack));
        }
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        t.translatable(&format!("item.sophisticatedbackpacks.{}.tooltip", defs::short(s.id)), GRAY);
    }
}

/// 登记全部；返回五档背包。
pub fn register(r: &mut Registrar, host: &Host) -> Vec<ItemKey> {
    let mut blocks = Vec::new();
    let mut packs = Vec::new();
    for (name, ..) in TIERS {
        let p = BlockProps::of()
            .prop(Property::of("facing", &["north", "south", "west", "east"]))
            .prop(Property::bool("waterlogged"))
            .default_value("waterlogged", "false")
            .strength(0.8, 0.8)
            .sound(SoundType::WOOL)
            .no_occlusion()
            .push_reaction(Push::Pop);
        blocks.push(r.block(name, p, Backpack(host.clone())));
        packs.push(r.item_with(name, ItemProps::of().stacks_to(1), BackpackItem(host.clone())));
    }
    // 引擎的方块实体最少 9 格，只用第一格放那件背包；拆掉时它自己掉出来。照它画，所以给客户端（`getUpdateTag`）
    r.block_entity("backpack", BlockEntityType::new(blocks, 9, "item.sophisticatedbackpacks.backpack").not_container().synced());

    let mut all: Vec<BlockId> = packs.iter().map(|p| p.item).collect();
    for &(name, max) in UPGRADES {
        let next = name.starts_with("advanced_") || matches!(name, "magnet_upgrade" | "auto_smelting_upgrade");
        all.push(r.item_with(name, ItemProps::of().stacks_to(max), Card { next }).item);
    }
    r.creative_tab("sophisticatedbackpacks", CreativeTab { title: "itemGroup.sophisticatedbackpacks".into(), icon: all[0], items: all });
    r.slot_items(crate::work::BACK, bp::is_backpack);
    packs
}
