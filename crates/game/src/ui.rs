//! 还没有逐个设计包的老界面要做的事（openspec 变更 menu-actions D5）。

use crate::inventory::Inventory;
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use sim::level::{Kind, kind};
use sim::place::Edits;
use sim::tech::machine::{Mb, mb_of};
use sim::tech::{Tk, logic, mek, mif, tk};
use world::BlockId;
use world::blocks::reg;

/// 界面上点了什么，要对世界做的事。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Do {
    /// 电器的总开关。
    Toggle(IVec3),
    /// 工作站：选第几条配方（+1）；只用不用旁边箱子里的材料；做一份 / 一直做到放不下。
    Pick(IVec3, u16),
    Alone(IVec3),
    Make(IVec3, bool),
    /// 邮筒、寄给谁、留言。
    Mail(IVec3, IVec3, String),
    Name(IVec3, String),
    /// 森罗酒馆黑板、立牌：写的字、对齐（0 左 1 中 2 右）。
    Text(IVec3, String, u8),
    Paint(IVec3, Vec<u8>),
    /// 森罗烧烤高级厨具架：回收按钮；忘掉空格子的过滤。
    RackDeposit(IVec3),
    RackForget(IVec3, usize),
    /// 快捷界面上选了第几格：换到手上。
    RackSwap(IVec3, usize),
    /// 沉浸工程螺丝刀界面：新的方块状态、探针的阈值。
    IeRs(IVec3, BlockId, Option<(usize, i32)>),
    /// 机器接口：第几条设置改成（None = 删掉）、换输入颜色。
    IeMif(IVec3, usize, Option<i32>),
    IeMifInput(IVec3, usize),
    /// 配线盘：某个输出接上（输入, 反相）或拔掉
    IeBoard(IVec3, usize, Option<(usize, bool)>),
    /// 搅拌机：全部输出（true）/ 只输出最上面一种。
    IeMixer(IVec3, bool),
    IeArcDistribute(IVec3),
    /// 装配机：清第 i 个配方（0..3）/ 切换递归（3）。
    IeAssembler(IVec3, usize),
    /// 工程师工作台：拿蓝图第几个产物（true = Shift，一直做到放不下）。
    IeBlueprint(IVec3, usize, bool),
    /// 电路台：选的指令、起的名字
    IeCircuit(IVec3, Option<sim::tech::logic::Instr>, String),
    /// 自动工作台：点第几个配方。
    IeAutoWorkbench(IVec3, usize),
    /// 区块加载器：从水晶往这些方块放振动粒子（只在这边画）。
    IeVibrate(glam::DVec3, Vec<IVec3>),
    /// 无线电塔：设频率；把当前频率存到第几个颜色。
    IeRadioFreq(IVec3, i32),
    /// 分拣器某面的过滤设置、某格的标签、流体分拣器某格的流体。
    IeSorterCfg(IVec3, usize, i32),
    IeSorterTag(IVec3, usize, String),
    IeFluidFilter(IVec3, usize, usize, u16),
    /// 计量分配器：模式（true = 哪格满足送哪格）、某格的红石颜色。
    IeBatcherMode(IVec3, bool),
    IeBatcherColor(IVec3, usize, i32),
    IeRadioSave(IVec3, usize),
    /// 沉浸原油钻井架：管道布置（格子编号, 管子种类）。
    DerrickGrid(IVec3, Vec<(i32, u8)>),
    /// 通用机械的界面按钮。
    Mek(IVec3, sim::tech::mek::io::GuiAct),
}

impl Do {
    /// 对着哪一格；只在本地画的没有。
    pub fn pos(&self) -> Option<IVec3> {
        use Do::*;
        Some(match *self {
            Toggle(p) | Pick(p, _) | Alone(p) | Make(p, _) | Mail(p, ..) | Name(p, _) | Text(p, ..) | Paint(p, _) => p,
            RackDeposit(p) | RackForget(p, _) | RackSwap(p, _) => p,
            IeRs(p, ..) | IeMif(p, ..) | IeMifInput(p, _) | IeBoard(p, ..) | IeMixer(p, _) | IeArcDistribute(p) | IeAssembler(p, _) => p,
            IeBlueprint(p, ..) | IeCircuit(p, ..) | IeAutoWorkbench(p, _) | IeRadioFreq(p, _) | IeRadioSave(p, _) => p,
            IeSorterCfg(p, ..) | IeSorterTag(p, ..) | IeFluidFilter(p, ..) | IeBatcherMode(p, _) | IeBatcherColor(p, ..) => p,
            DerrickGrid(p, _) | Mek(p, _) => p,
            IeVibrate(..) => return None,
        })
    }
}

/// 最长的标签名；原版没有限制，这里只防乱写。
const MAX_TAG: usize = 256;
/// 按编号选的那几种（蓝图的产物、自动工作台的配方、机器接口的设置）最多到几。
const MAX_PICK: usize = 1024;

/// 这个动作能不能对 `id` 这种方块做，里面的编号有没有越界。别人发来的先问它：下面各个函数原来只有
/// 自己的界面调，不少不查（openspec 变更 net-screens D3）。
pub fn fits(d: &Do, id: BlockId) -> bool {
    let k = kind(id);
    match d {
        Do::Toggle(_) => sim::furniture::node(k) != 0,
        Do::Pick(..) | Do::Alone(_) | Do::Make(..) => k == Kind::Workbench,
        Do::Mail(..) => k == Kind::PostBox,
        Do::Name(..) => matches!(k, Kind::MailBox | Kind::Doorbell),
        Do::Text(..) => matches!(k, Kind::KtChalk | Kind::KtSandwich),
        Do::Paint(..) => k == Kind::Mat,
        Do::RackDeposit(_) => k == Kind::KgRack,
        Do::RackForget(_, i) | Do::RackSwap(_, i) => k == Kind::KgRack && *i < sim::food::kg::RACK,
        Do::IeRs(_, to, _) => matches!(tk(id), Tk::Rs(_)) && (*to as usize) < reg().states.len(),
        Do::IeMif(_, i, _) => tk(id) == Tk::MachineInterface && *i < MAX_PICK,
        Do::IeMifInput(_, c) => tk(id) == Tk::MachineInterface && *c < mif::OUTS,
        Do::IeBoard(_, o, set) => tk(id) == Tk::Rs(sim::tech::Rs::Board) && *o < 16 && set.is_none_or(|s| s.0 < 16),
        Do::IeMixer(..) => mb_of(id) == Some(Mb::Mixer),
        Do::IeArcDistribute(_) => mb_of(id) == Some(Mb::ArcFurnace),
        Do::IeAssembler(_, i) => mb_of(id) == Some(Mb::Assembler) && *i <= 3,
        Do::IeBlueprint(_, i, _) => matches!(tk(id), Tk::Desk | Tk::CircuitTable | Tk::CraftTable) && *i < MAX_PICK,
        Do::IeCircuit(_, i, _) => {
            let known = |i: &logic::Instr| logic::Instr::new(i.op.into(), i.out.into(), &i.ins.iter().map(|&r| r.into()).collect::<Vec<_>>()).is_some();
            tk(id) == Tk::CircuitTable && i.as_ref().is_none_or(known)
        }
        Do::IeAutoWorkbench(_, i) => mb_of(id) == Some(Mb::AutoWorkbench) && *i < MAX_PICK,
        // 粒子只在自己那边画，不该发来
        Do::IeVibrate(..) => false,
        Do::IeRadioFreq(..) => mb_of(id) == Some(Mb::RadioTower),
        Do::IeRadioSave(_, i) => mb_of(id) == Some(Mb::RadioTower) && *i < 16,
        Do::IeSorterCfg(_, side, _) => matches!(tk(id), Tk::Sorter | Tk::FluidSorter) && *side < 6,
        Do::IeSorterTag(_, _, tag) => tk(id) == Tk::Sorter && tag.chars().count() <= MAX_TAG,
        // 没有这种流体的编号名字是空的
        Do::IeFluidFilter(_, side, i, f) => tk(id) == Tk::FluidSorter && *side < 6 && *i < 8 && (*f == 0 || !sim::tech::fluid::fluid_name(*f).is_empty()),
        Do::IeBatcherMode(..) | Do::IeBatcherColor(..) => tk(id) == Tk::Batcher,
        Do::DerrickGrid(..) => mb_of(id) == Some(Mb::Derrick),
        Do::Mek(..) => mek::kind(id).is_some(),
    }
}

/// 家具和机器的界面上点了什么，照着做。`at` = 玩家在哪，`sender` = 寄包裹时写的名字，`say` = 要显示的提示。寄包裹时返回成没成。
pub fn home_do(d: Do, e: &mut Edits, inv: &mut Inventory, at: DVec3, sender: &str, say: &mut Option<&'static str>) -> Result<(), &'static str> {
    match d {
        Do::RackDeposit(p) => {
            if !e.rack_deposit(p, &mut inv.items, &mut inv.rack) {
                *say = Some("message.kaleidoscope_grilling.rack_nothing_to_deposit");
            }
        }
        Do::RackForget(p, k) => e.rack_forget(p, k),
        Do::RackSwap(p, k) => {
            if !e.rack_swap(p, k, &mut inv.items, inv.selected, &mut inv.rack, at) {
                *say = Some("message.kaleidoscope_grilling.rack_swap_failed");
            }
        }
        Do::Toggle(p) => e.toggle_power(p),
        Do::Pick(p, r) => e.pick_recipe(p, r),
        Do::Alone(p) => e.toggle_alone(p),
        Do::Name(p, s) => e.name_home(p, &s),
        Do::Text(p, s, a) => e.write_text(p, &s, a, at),
        Do::IeRs(p, s, t) => e.ie_configure_rs(p, s, t),
        Do::IeMif(p, i, c) => e.mif_config(p, i, c.map(sim::tech::mif::Config::unpack)),
        Do::IeMifInput(p, c) => e.mif_input_color(p, c),
        Do::IeBoard(p, o, s) => e.ie_switchboard(p, o, s),
        Do::IeMixer(p, all) => e.mixer_set_output_all(p, all),
        Do::Mek(p, a) => e.mek_gui(p, a),
        Do::IeArcDistribute(p) => e.arc_distribute(p),
        Do::IeAssembler(p, b) => e.assembler_button(p, b),
        Do::IeAutoWorkbench(p, i) => e.auto_workbench_select(p, i),
        Do::IeVibrate(..) => {}
        Do::IeRadioFreq(p, f) => e.radio_set_frequency(p, f),
        Do::IeSorterCfg(p, o, b) => e.sorter_set_cfg(p, o, b),
        Do::IeSorterTag(p, k, t) => e.sorter_set_tag(p, k, &t),
        Do::IeFluidFilter(p, o, i, f) => e.fsorter_set(p, o, i, f),
        Do::IeBatcherMode(p, single) => e.batcher_set_mode(p, single),
        Do::DerrickGrid(p, cells) => e.derrick_set_grid(p, &cells),
        Do::IeBatcherColor(p, i, c) => e.batcher_set_color(p, i, c),
        Do::IeRadioSave(p, i) => e.radio_save(p, i),
        // ModWorkbenchContainer：点 = 拿到手上（叠得上才拿）；Shift = 一直做，塞进背包直到放不下
        Do::IeCircuit(p, i, n) => e.table_set(p, i, &n),
        // 电路台的产物格（IESlot.NewOutput）：同样拿走才扣料
        // 沉浸工程工作台（CraftingTableMenu）：拿走产物才扣合成格；Shift = quickMoveStack 进格子 10..46（反着找：背包上两排、再存的 18 格），同样的一直做
        Do::IeBlueprint(p, _, all) if sim::tech::tk(e.get(p)) == sim::tech::Tk::CraftTable => {
            let first = e.lv.entities.get(&p).and_then(|b| b.items.get(sim::tech::craftingtable::OUT).copied().flatten());
            loop {
                let Some(o) = e.lv.entities.get(&p).and_then(|b| b.items.get(sim::tech::craftingtable::OUT).copied().flatten()) else { break };
                if !first.is_some_and(|f| f.same(&o)) {
                    break;
                }
                if all {
                    let mut storage: Vec<Option<sim::item::Stack>> = e.lv.entities.get(&p).map_or_else(Vec::new, |b| b.items[..sim::tech::craftingtable::STORAGE].to_vec());
                    let mut items = inv.items;
                    if !craft_table_move(&mut items, &mut storage, o) {
                        break;
                    }
                    let Some((_, spill)) = e.craft_table_take(p) else { break };
                    inv.items = items;
                    e.entity(p).items[..sim::tech::craftingtable::STORAGE].copy_from_slice(&storage);
                    for r in spill {
                        let left = inv.add(r, false);
                        if let Some(r) = r.with(left) {
                            e.lv.events.push(sim::level::Event::Pop { pos: at.floor().as_ivec3(), stack: r });
                        }
                    }
                } else {
                    let have = inv.carried.map_or(0, |c| c.count);
                    if inv.carried.is_none_or(|c| c.same(&o) && have + o.count <= o.max())
                        && let Some((_, spill)) = e.craft_table_take(p)
                    {
                        inv.carried = o.with(have + o.count);
                        for r in spill {
                            let left = inv.add(r, false);
                            if let Some(r) = r.with(left) {
                                e.lv.events.push(sim::level::Event::Pop { pos: at.floor().as_ivec3(), stack: r });
                            }
                        }
                    }
                    break;
                }
            }
        }
        Do::IeBlueprint(p, k, all) => loop {
            let circuit = sim::tech::tk(e.get(p)) == sim::tech::Tk::CircuitTable;
            let idx = if circuit { sim::tech::logic::TABLE_OUT } else { sim::tech::workbench::OUT0 + k };
            let Some(o) = e.lv.entities.get(&p).and_then(|b| b.items.get(idx).copied().flatten()) else { break };
            let take = |e: &mut sim::place::Edits| if circuit { e.table_take(p) } else { e.desk_take(p, k) };
            if all {
                if inv.clone().add(o, false) > 0 {
                    break;
                }
                if take(e).is_none() {
                    break;
                }
                inv.add(o, false);
                if circuit {
                    break;
                }
            } else {
                let have = inv.carried.map_or(0, |c| c.count);
                if inv.carried.is_none_or(|c| c.same(&o) && have + o.count <= o.max()) && take(e).is_some() {
                    inv.carried = o.with(have + o.count);
                }
                break;
            }
        },
        Do::Paint(p, i) => e.paint_mat(p, &i),
        Do::Mail(p, to, note) => return e.send_mail(p, to, sender, &note),
        Do::Make(p, all) => {
            let first = e.bench_result(p, &inv.items);
            while let Some(o) = e.bench_result(p, &inv.items).filter(|o| first.is_some_and(|f| f.same(o))) {
                if all {
                    // 先扣材料腾出的格子也算数：在副本上试
                    if inv.clone().add(o, false) > 0 {
                        break;
                    }
                    e.bench_make(p, &mut inv.items);
                    inv.add(o, false);
                } else {
                    let have = inv.carried.map_or(0, |c| c.count);
                    if inv.carried.is_none_or(|c| c.same(&o) && have + o.count <= o.max()) {
                        e.bench_make(p, &mut inv.items);
                        inv.carried = o.with(have + o.count);
                    }
                    break;
                }
            }
        }
    }
    Ok(())
}

/// CraftingTableMenu.quickMoveStack(0)：moveItemStackTo(10, 46, true) —— 菜单格 45..10 反着：背包 26..9、存的 17..0；
/// 先并进一样的，再放空格。放不完就不动（返回 false）。
fn craft_table_move(items: &mut [Option<sim::item::Stack>; 36], storage: &mut [Option<sim::item::Stack>], o: sim::item::Stack) -> bool {
    let mut left = o.count;
    let max = o.max();
    let order: Vec<(bool, usize)> = (9..27).rev().map(|i| (true, i)).chain((0..storage.len()).rev().map(|i| (false, i))).collect();
    for pass in 0..2 {
        for &(player, i) in &order {
            if left == 0 {
                break;
            }
            let slot = if player { &mut items[i] } else { &mut storage[i] };
            match slot {
                Some(s) if pass == 0 && s.same(&o) && s.count < max => {
                    let n = left.min(max - s.count);
                    s.count += n;
                    left -= n;
                }
                None if pass == 1 => {
                    *slot = Some(o.with(left).unwrap_or(o));
                    left = 0;
                }
                _ => {}
            }
        }
    }
    left == 0
}
