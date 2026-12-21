//! 逻辑单元、电路台、逻辑电路板（LogicUnitBlockEntity、CircuitTableBlockEntity、LogicCircuitHandler）。
//!
//! 逻辑单元：10 格电路板，每块一条指令（运算、输出寄存器、输入寄存器）；寄存器 0..16 = 16 个颜色（读 = 各面捆绑接线器
//! 送来的合起来，写 = 往外送 15），16..24 = R0..R7（每次从头算，先清零）。
//! 方块实体：v[0..6] 各面送进来的（16 位一面），v[6] 输出（16 位）。
//!
//! 电路台：两格宽的桌子（和工程师工作台一样放）；items 0 电路板、1 电子管、2 焊料（铜线 / 铅线）、3 改写的电路板、4 产物（只是显示，拿走才扣料）。
//! 存 32000 电，做一块 5000；界面选的指令存在 v（0 = 运算 + 1、1 输出、2 3 输入），名字在 names[0]。

use glam::IVec3;
use serde::{Deserialize, Serialize};
use world::BlockId;
use world::blocks::reg;

use super::{ItemData, Tk, data_tag, item_data, tk};
use crate::item::Stack;
use crate::place::{Edits, vec};

/// LogicCircuitOperator：名字、几个输入、复杂度（电子管用量）。
pub const OPS: [(&str, usize, i32); 10] = [
    ("SET", 1, 0),
    ("NOT", 1, 1),
    ("OR", 2, 3),
    ("AND", 2, 2),
    ("XOR", 2, 4),
    ("NOR", 2, 4),
    ("NAND", 2, 1),
    ("XNOR", 2, 5),
    ("IMPLY", 2, 2),
    ("NIMPLY", 2, 3),
];

/// 寄存器个数（16 色 + R0..R7）。
pub const REGISTERS: usize = 24;
pub const UNIT_SLOTS: usize = 10;
pub const TABLE_SLOTS: usize = 5;
pub const TABLE_OUT: usize = 4;
pub const TABLE_ENERGY: i64 = 32000;
pub const ASSEMBLY_ENERGY: i64 = 5000;

/// 一条指令（LogicCircuitInstruction）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instr {
    pub op: u8,
    pub out: u8,
    pub ins: Vec<u8>,
}

impl Instr {
    pub fn new(op: usize, out: usize, ins: &[usize]) -> Option<Self> {
        (op < OPS.len() && out < REGISTERS && ins.len() == OPS[op].1 && ins.iter().all(|&i| i < REGISTERS)).then(|| Instr { op: op as u8, out: out as u8, ins: ins.iter().map(|&i| i as u8).collect() })
    }

    fn apply(&self, a: &[bool]) -> bool {
        match self.op {
            0 => a[0],
            1 => !a[0],
            2 => a[0] | a[1],
            3 => a[0] & a[1],
            4 => a[0] ^ a[1],
            5 => !(a[0] | a[1]),
            6 => !(a[0] & a[1]),
            7 => a[0] == a[1],
            8 => !a[0] | a[1],
            _ => a[0] & !a[1],
        }
    }

    fn complexity(&self) -> i32 {
        OPS[self.op as usize].2
    }

    /// CircuitTableBlockEntity.getIngredientAmount：电路板 1、电子管 = 复杂度、焊料 = ceil((复杂度 + 输入数 + 1) / 2)。
    pub fn cost(&self, slot: usize) -> i32 {
        match slot {
            0 => 1,
            1 => self.complexity(),
            _ => (self.complexity() + self.ins.len() as i32 + 1 + 1) / 2,
        }
    }
}

/// 电路板上的指令。
pub fn instr_of(s: &Stack) -> Option<&'static Instr> {
    match item_data(s.tag)? {
        ItemData::Circuit(i) => Some(i),
        _ => None,
    }
}

/// LogicCircuitBoardItem.buildCircuitBoard（名字 = CUSTOM_NAME，走物品自己的名字）。
pub fn circuit_board(i: &Instr, name: &str) -> Option<Stack> {
    let s = Stack::named("logic_circuit", 1)?;
    let title = if name.is_empty() { 0 } else { crate::item::title_id(name) };
    Some(Stack { tag: data_tag(&ItemData::Circuit(i.clone())), title, ..s })
}

/// IETags.circuitSolder：铜线、铅线。
pub fn is_solder(s: &Stack) -> bool {
    matches!(s.name(), "wire_copper" | "wire_lead")
}

fn bits(x: i32) -> [bool; 16] {
    std::array::from_fn(|i| x >> i & 1 != 0)
}

impl Edits<'_> {
    fn logic_instrs(&self, p: IVec3) -> Vec<&'static Instr> {
        self.lv.entities.get(&p).map_or_else(Vec::new, |b| b.items.iter().flatten().filter_map(instr_of).collect())
    }

    /// updateOutputs：寄存器清零，按顺序跑一遍；输出变了就让贴着的捆绑接线器重算。
    pub(crate) fn logic_update(&mut self, p: IVec3) {
        let instrs = self.logic_instrs(p);
        let v = self.tech(p).v;
        let inputs = v[..6].iter().fold(0, |a, &b| a | b);
        let mut reg = [false; REGISTERS];
        let mut outs = [false; 16];
        let inp = bits(inputs);
        for i in instrs {
            let args: Vec<bool> = i.ins.iter().map(|&r| if r < 16 { inp[r as usize] } else { reg[r as usize] }).collect();
            let x = i.apply(&args);
            if i.out < 16 { outs[i.out as usize] = x } else { reg[i.out as usize] = x }
        }
        let out = outs.iter().enumerate().fold(0, |a, (k, &o)| a | (o as i32) << k);
        if out != v[6] {
            self.tech(p).v[6] = out;
            // markConnectorsDirty
            for d in 0..6 {
                self.rs_refresh(p + vec(d));
            }
        }
    }

    /// RedstoneBundleConnection.updateInput：亮着的输出送 15。
    pub(crate) fn logic_bundle(&self, p: IVec3) -> [u8; 16] {
        let o = self.tech_ref(p).map_or(0, |t| t.v[6]);
        std::array::from_fn(|i| if o >> i & 1 != 0 { 15 } else { 0 })
    }

    /// RedstoneBundleConnection.onChange：这一面送进来的变了就重算。
    pub(crate) fn logic_change(&mut self, p: IVec3, side: usize, values: [u8; 16]) {
        let now = values.iter().enumerate().fold(0, |a, (k, &x)| a | ((x > 0) as i32) << k);
        if self.tech(p).v[side] != now {
            self.tech(p).v[side] = now;
            self.logic_update(p);
        }
    }

    /// 界面里换了电路板（doGraphicalUpdates）。
    pub fn logic_changed(&mut self, p: IVec3) {
        if tk(self.get(p)) == Tk::LogicUnit {
            self.logic_update(p);
        }
    }

    /// getBlockEntityDrop：电路板的指令记在方块物品上（格子里的板不单掉）。
    pub(crate) fn logic_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let s = Stack::named(reg().block(id).name, 1)?;
        let list: Vec<Instr> = self.logic_instrs(p).into_iter().cloned().collect();
        if let Some(b) = self.lv.entities.get_mut(&p) {
            b.items.clear();
        }
        Some(vec![if list.is_empty() { s } else { Stack { tag: data_tag(&ItemData::Circuits(list)), ..s } }])
    }

    /// onBEPlaced：照记下的指令做好电路板放回去。
    pub(crate) fn logic_placed(&mut self, p: IVec3, item: Stack) {
        let Some(ItemData::Circuits(list)) = item_data(item.tag) else { return };
        let boards: Vec<Option<Stack>> = list.iter().map(|i| circuit_board(i, "")).collect();
        let be = self.entity(p);
        be.items.resize(UNIT_SLOTS, None);
        for (k, b) in boards.into_iter().enumerate().take(UNIT_SLOTS) {
            be.items[k] = b;
        }
        self.logic_update(p);
    }

    // ---------------- 电路台 ----------------

    /// 界面选的指令（CircuitTableMenu.instruction）；改写电路板时用那块板上的运算。
    fn table_instr(&self, m: IVec3) -> Option<Instr> {
        let v = self.tech_ref(m)?.v;
        let op = (v[0] - 1) as usize;
        let edit = self.lv.entities.get(&m).and_then(|b| b.items.get(3).copied().flatten()).as_ref().and_then(instr_of).map(|i| i.op as usize);
        let op = edit.unwrap_or(op);
        let n = OPS.get(op)?.1;
        Instr::new(op, v[1] as usize, &[v[2] as usize, v[3] as usize][..n])
    }

    /// 改写：第 3 格放着电路板。
    fn table_editing(&self, m: IVec3) -> bool {
        self.lv.entities.get(&m).and_then(|b| b.items.get(3).copied().flatten()).is_some_and(|s| instr_of(&s).is_some())
    }

    /// canAssemble：电够 5000；改写只要有板，新做要三样料都够。
    fn table_can(&self, m: IVec3, i: &Instr) -> bool {
        if self.tech_ref(m).map_or(0, |t| t.energy) < ASSEMBLY_ENERGY {
            return false;
        }
        let items = self.lv.entities.get(&m).map_or(&[][..], |b| &b.items[..]);
        if self.table_editing(m) {
            return true;
        }
        (0..3).all(|k| items.get(k).copied().flatten().map_or(0, |s| s.count as i32) >= i.cost(k))
    }

    /// updateOutput：产物格显示做得出来的那块。
    pub(crate) fn table_tick(&mut self, m: IVec3) {
        let be = self.entity(m);
        if be.items.len() < TABLE_SLOTS {
            be.items.resize(TABLE_SLOTS, None);
        }
        // 改写格放进一块板（slotClicked → updateButtons → 发指令）：按板上的设好，名字用板的名字
        let edit = be.items[3].filter(|s| instr_of(s).is_some());
        let key = edit.as_ref().and_then(instr_of).map_or(0, |i| 1 + i.op as i32 + ((i.out as i32) << 4) + i.ins.iter().enumerate().fold(0, |a, (k, &r)| a | (r as i32) << (9 + 5 * k)));
        if self.tech(m).v[4] != key {
            self.tech(m).v[4] = key;
            if let Some(s) = edit {
                let i = instr_of(&s).cloned();
                let name = if s.title != 0 { crate::item::title_text(s.title).to_string() } else { String::new() };
                self.table_set(m, i, &name);
                return;
            }
        }
        let name = self.tech_ref(m).and_then(|t| t.names.first().cloned()).unwrap_or_default();
        let out = self.table_instr(m).filter(|i| self.table_can(m, i)).and_then(|i| circuit_board(&i, &name));
        let be = self.entity(m);
        if be.items[TABLE_OUT] != out {
            be.items[TABLE_OUT] = out;
            self.lv.mark(m);
        }
    }

    /// 界面：选了指令（None = 还没选全）、起的名字。
    pub fn table_set(&mut self, m: IVec3, i: Option<Instr>, name: &str) {
        if tk(self.get(m)) != Tk::CircuitTable {
            return;
        }
        let t = self.tech(m);
        match i {
            Some(i) => {
                t.v[0] = i.op as i32 + 1;
                t.v[1] = i.out as i32;
                t.v[2] = i.ins.first().copied().unwrap_or(0) as i32;
                t.v[3] = i.ins.get(1).copied().unwrap_or(0) as i32;
            }
            None => t.v[0] = 0,
        }
        t.names = if name.is_empty() { Vec::new() } else { vec![name.chars().take(50).collect()] };
        self.table_tick(m);
    }

    /// 拿走产物（NewOutput.onTake → consumeInputs）：扣电、扣料（改写只扣那块旧板）。
    pub fn table_take(&mut self, m: IVec3) -> Option<Stack> {
        self.table_tick(m);
        let out = self.lv.entities.get(&m)?.items.get(TABLE_OUT).copied().flatten()?;
        let i = self.table_instr(m)?;
        let edit = self.table_editing(m);
        self.tech(m).energy -= ASSEMBLY_ENERGY;
        let be = self.entity(m);
        let take: Vec<(usize, i32)> = if edit { vec![(3, 1)] } else { (0..3).map(|k| (k, i.cost(k))).collect() };
        for (k, n) in take {
            if let Some(s) = be.items[k] {
                let left = s.count as i32 - n;
                be.items[k] = if left > 0 { s.with(left as u8) } else { None };
            }
        }
        self.table_tick(m);
        self.lv.mark(m);
        Some(out)
    }

    /// 电路台的电（makeEnergyInput：占位那一半每面都能进）。
    pub(crate) fn table_receive(&mut self, p: IVec3, amount: i32, simulate: bool) -> i32 {
        let id = self.get(p);
        let m = Self::desk_master(id, p);
        let t = self.tech(m);
        let got = (TABLE_ENERGY - t.energy).min(amount as i64).max(0);
        if !simulate {
            t.energy += got;
        }
        got as i32
    }
}
