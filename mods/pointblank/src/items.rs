//! 物品、方块、创造模式物品页和说明文字。

use modapi::{
    BlockBehaviour, BlockCtx, BlockEntityType, BlockId, BlockProps, Cmd, CreativeTab, Hit, Holder, HoverArg, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemProps, PlaceCtx, Player, Property, Push, Registrar, SoundType,
    Stack, reg,
};

use super::act::{BACK, BELT, Host, is_gun, small_gun};
use super::bench::stands;
use super::data::{Cond, Def, data, def, full, named};
use super::net::Tell;
use super::stack;

pub const PRINTER: &str = "pointblank:printer";
pub const WORKSTATION: &str = "pointblank:workstation";

const FACING: &[&str] = &["north", "south", "west", "east"];

/// 工作台只是个摆设，打印机右键打开。
struct Machine {
    host: Option<Host>,
}

impl BlockBehaviour for Machine {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        // 正面朝着人
        let to = ["east", "west", "up", "down", "south", "north"][c.horizontal_direction() ^ 1];
        Some(reg().with(c.default, "facing", to))
    }
    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: &Player, _: Hit) -> InteractionResult {
        let Some(host) = self.host.clone() else { return InteractionResult::Pass };
        c.cmd(Cmd::set_data(Holder::Player, host.open, Some(pos.to_array())));
        c.cmd(Cmd::edit(move |_| host.tell.reply(Tell::Open(pos.to_array()))));
        InteractionResult::Success
    }
}

struct Item;

impl ItemBehaviour for Item {
    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        lines(s, t);
    }
}

/// 登记，返回带说明、带立体模型的那些。
pub fn register(r: &mut Registrar, host: Host) -> Vec<(&'static str, BlockId)> {
    let mut items = Vec::new();
    for &(name, max) in super::table::ITEMS {
        items.push((name, r.item_with(name, ItemProps::of().stacks_to(max), Item).item));
    }
    let mut blocks = Vec::new();
    for (name, hardness, sound, host) in [("workstation", 2.0, SoundType::STONE, None), ("printer", 1.0, SoundType::METAL, Some(host))] {
        let p = BlockProps::of().prop(Property::of("facing", FACING)).strength(hardness, hardness).sound(sound).no_occlusion().push_reaction(Push::Block);
        let b = r.block(name, p, Machine { host });
        items.push((name, r.block_item(b, ItemProps::of()).item));
        blocks.push(b);
    }
    // 引擎的方块实体最少 9 格，不当容器用；画面靠它找到附近的机器
    r.block_entity("printer", BlockEntityType::new(blocks, 9, "block.pointblank.printer").not_container());
    let icon = items.iter().find(|i| i.0 == "ak47").map_or(items[0].1, |i| i.1);
    r.creative_tab("items", CreativeTab { title: "itemGroup.pointblank.items".into(), icon, items: items.iter().map(|i| i.1).collect() });
    r.slot_items(BACK, is_gun);
    r.slot_items(BELT, small_gun);
    items
}

const GOLD: u32 = 0xFFFF_AA00;
const AQUA: u32 = 0xFF00_AAAA;
const RED: u32 = 0xFFFF_5555;
const GRAY: u32 = 0xFFAA_AAAA;
const GREEN: u32 = 0xFF55_FF55;

fn key(k: &str) -> HoverArg {
    HoverArg::Key { before: String::new(), key: k.into(), after: String::new() }
}

fn name(d: &Def) -> HoverArg {
    key(&format!("item.pointblank.{}", d.name))
}

/// 现成的字：参数里只能放翻译键，字写在它前面。
fn text(s: String) -> HoverArg {
    HoverArg::Key { before: s, key: "tooltip.pointblank.none".into(), after: String::new() }
}

/// 物品说明（GunItem / AttachmentItem 的 appendHoverText）。
fn lines(s: &Stack, t: &mut HoverText) {
    let Some(d) = def(s.id) else { return };
    let pair = |t: &mut HoverText, k: &str, v: String| t.translatable_with("tooltip.pointblank.pair", vec![key(k), text(v)], GRAY);
    if let Some(gun) = &d.gun {
        let b = stack::build(s);
        if let Some(m) = b.mode() {
            let dmg = b.shot().map_or(m.damage, |(_, s)| s.power as f64);
            pair(t, "label.pointblank.damage", format!("{dmg:.2}"));
            pair(t, "label.pointblank.rpm", format!("{:.0}", m.rpm));
        }
        pair(t, "label.pointblank.ammo", String::new());
        for a in b.rounds().into_iter().filter_map(named) {
            t.translatable_with("tooltip.pointblank.round", vec![name(a)], RED);
        }
        if gun.dual {
            t.translatable_with("tooltip.pointblank.italic", vec![key("label.pointblank.akimbo")], GOLD);
            t.translatable_with("tooltip.pointblank.italic", vec![key("label.pointblank.offhandCapable")], AQUA);
        }
    }
    if let Some(p) = &d.part {
        if let Some(a) = &p.about {
            t.translatable(a, GRAY);
        }
        features(d, t);
    }
    if stands(s) {
        if t.shift() {
            let b = stack::build(s);
            let fit: Vec<&Def> = data().defs.iter().filter(|d| b.fits(d)).collect();
            t.translatable_with("tooltip.pointblank.title", vec![key("label.pointblank.compatibleAttachments")], AQUA);
            // 太多就几个一行，最多四个
            for l in fit.chunks(fit.len().div_ceil(14).clamp(1, 4)) {
                t.translatable_with(&format!("tooltip.pointblank.list{}", l.len()), l.iter().map(|d| name(d)).collect(), GRAY);
            }
        } else {
            t.translatable_with("tooltip.pointblank.italic", vec![key("message.pointblank.holdShiftForCompatibleAttachments")], AQUA);
        }
    }
}

fn features(d: &Def, t: &mut HoverText) {
    let f = &d.feats;
    let mut add = |k: &str, rest: String| t.translatable_with("tooltip.pointblank.feature", vec![key(&format!("description.pointblank.{k}")), text(rest)], GREEN);
    if let Some(p) = &f.pip {
        add("enablesPipWithZoom", format!("{:.0}%", p.zoom * 100.0));
    } else if let Some((_, a)) = &f.aiming {
        add("enablesAimingWithZoom", format!("{:.0}%", a.0 * 100.0));
    }
    let percent = |v: f64| format!("{:.0}%", (v - 1.0).abs() * 100.0);
    let of = |x: &Option<(Cond, f64)>| x.as_ref().map(|x| x.1).filter(|v| (v - 1.0).abs() > 1e-6);
    if let Some(v) = of(&f.recoil) {
        add(if v < 1.0 { "reducesRecoil" } else { "increasesRecoil" }, percent(v));
    }
    if let Some(v) = of(&f.accuracy) {
        add(if v < 1.0 { "reducesAccuracy" } else { "increasesAccuracy" }, percent(v));
    }
}

/// 物品的编号（登记以后）。
pub fn id(name: &str) -> Option<BlockId> {
    reg().item(&full(name))
}
