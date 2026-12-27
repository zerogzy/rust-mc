//! 各处都用的：方向、读写方块状态、按名字拿东西。

use modapi::{BlockId, IVec3, Slot, Stack, Support, reg};

/// 方向编号（同 `Hit::face`）：东 0、西 1、上 2、下 3、南 4、北 5。
pub const E: usize = 0;
pub const W: usize = 1;
pub const UP: usize = 2;
pub const DOWN: usize = 3;
pub const S: usize = 4;
pub const N: usize = 5;

const NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

pub fn vec(d: usize) -> IVec3 {
    [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z][d]
}

pub fn opposite(d: usize) -> usize {
    d ^ 1
}

/// 从上往下看顺时针转一下（`Direction.getClockWise`）。
pub fn cw(d: usize) -> usize {
    match d {
        N => E,
        E => S,
        S => W,
        W => N,
        d => d,
    }
}

pub fn facing(id: BlockId) -> usize {
    reg().get(id, "facing").and_then(|f| NAMES.iter().position(|n| *n == f)).unwrap_or(N)
}

pub fn dir_name(d: usize) -> &'static str {
    NAMES[d]
}

pub fn num(id: BlockId, prop: &str) -> u32 {
    reg().get(id, prop).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn set_num(id: BlockId, prop: &str, n: u32) -> BlockId {
    reg().with(id, prop, &n.to_string())
}

/// 这个状态是不是方块 `name`（原版写路径，自己的写完整 id）。
pub fn is(id: BlockId, name: &str) -> bool {
    reg().block(id).name == name
}

pub fn base(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or(modapi::AIR)
}

/// `Block.canSupportCenter(level, pos, 上面)`。
pub fn center_up(id: BlockId) -> bool {
    reg().state(id).sturdy(UP, Support::Center)
}

/// 放东西能直接替换掉它，里面也没有水。
pub fn free(id: BlockId) -> bool {
    let s = reg().state(id);
    id == modapi::AIR || s.flag(modapi::building::world::blocks::flag::REPLACEABLE) && s.fluid == 0
}

pub fn one(name: &str) -> Slot {
    Stack::named(name, 1)
}
