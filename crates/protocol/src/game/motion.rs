//! 实体怎么动了，只说和上次差多少（openspec 变更 net-compact D2）。原版没有这个包：`move_entity_*` 走不可靠通道，丢一个就一直
//! 偏着（openspec 变更 entity-drift）；这个和 `add_entity`、`entity_position_sync` 走同一条可靠的通道，按次序到，差加在
//! 上次的上面就是现在的，一位也不差。
//!
//! 每个数挑最短的写法：没变不写；正好差整数个 1/4096 格（照 `VecDeltaCodec`）写两个字节；别的写两边 f64 的位哪里不一样。

use super::entity::*;
use super::testing::{Sample, s2c};
use super::types::Vec3;
use crate::codec::of;
use crate::{CodecError, StreamCodec};
use std::collections::HashMap;

/// 最多几步。多的发绝对的。
pub const MAX_STEPS: usize = 8;

/// 一个实体在哪、朝哪。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pos: Vec3,
    /// 身体、俯仰。
    pub turn: [f32; 2],
}

/// 位置的一个坐标差多少。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shift {
    Same,
    /// 几个 1/4096 格。
    Grid(i16),
    /// 两边的位不一样的地方，不是 0。
    Bits(u64),
}

const GRID: f64 = 4096.0;

impl Shift {
    pub fn between(old: f64, new: f64) -> Shift {
        let bits = old.to_bits() ^ new.to_bits();
        if bits == 0 {
            return Shift::Same;
        }
        let steps = ((new - old) * GRID).round();
        if steps.abs() <= i16::MAX as f64 && Shift::Grid(steps as i16).add(old).to_bits() == new.to_bits() {
            return Shift::Grid(steps as i16);
        }
        Shift::Bits(bits)
    }

    pub fn add(self, old: f64) -> f64 {
        match self {
            Shift::Same => old,
            Shift::Grid(n) => old + n as f64 / GRID,
            Shift::Bits(b) => f64::from_bits(old.to_bits() ^ b),
        }
    }
}

/// 朝向的一个角。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Same,
    /// 几个 1/256 圈（照 `Mth.packDegrees`）。
    Grid(i8),
    Exact(f32),
}

impl Turn {
    fn between(old: f32, new: f32) -> Turn {
        let steps = new / 360.0 * 256.0;
        if old.to_bits() == new.to_bits() {
            Turn::Same
        } else if (-128.0..=127.0).contains(&steps) && Turn::Grid(steps as i8).of(old).to_bits() == new.to_bits() {
            Turn::Grid(steps as i8)
        } else {
            Turn::Exact(new)
        }
    }

    fn of(self, old: f32) -> f32 {
        match self {
            Turn::Same => old,
            Turn::Grid(n) => n as f32 * 360.0 / 256.0,
            Turn::Exact(v) => v,
        }
    }
}

/// 从上一次发的样子，一刻一步走到现在。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundEntityMove {
    pub id: i32,
    /// 1 到 [`MAX_STEPS`] 步，一步在上一步的上面加。
    pub steps: Vec<[Shift; 3]>,
    pub turn: [Turn; 2],
    pub on_ground: bool,
}

impl ClientboundEntityMove {
    /// `path` = 一刻一步。步数不对的返回 None，要发绝对的。
    pub fn between(id: i32, from: Pose, path: &[PositionStep], turn: [f32; 2], on_ground: bool) -> Option<Self> {
        if path.is_empty() || path.len() > MAX_STEPS {
            return None;
        }
        let mut at = from.pos;
        let steps = path
            .iter()
            .map(|s| {
                let shift = std::array::from_fn(|k| Shift::between(at[k], s.position[k]));
                at = s.position;
                shift
            })
            .collect();
        Some(Self { id, steps, turn: std::array::from_fn(|k| Turn::between(from.turn[k], turn[k])), on_ground })
    }

    /// 加在上一次的上面，成了绝对的。
    pub fn from(&self, from: Pose) -> ClientboundEntityPositionSync {
        let mut at = from.pos;
        let mut steps: Vec<PositionStep> = Vec::with_capacity(self.steps.len());
        for (n, shift) in self.steps.iter().enumerate() {
            at = std::array::from_fn(|k| shift[k].add(at[k]));
            steps.push(PositionStep { position: at, tick_offset: n as i32 + 1 });
        }
        let [y_rot, x_rot] = std::array::from_fn(|k| self.turn[k].of(from.turn[k]));
        let position = if steps.len() == 1 { PositionPath::Linear(at) } else { PositionPath::Stepped(steps) };
        ClientboundEntityPositionSync { id: self.id, position, y_rot, x_rot, on_ground: self.on_ground }
    }
}

const SAME: u8 = 0;
const SHORT: u8 = 1;
const LONG: u8 = 2;

fn kind(byte: u8, n: usize) -> u8 {
    byte >> (n * 2) & 3
}

impl super::GamePacket for ClientboundEntityMove {
    const ID: &'static str = "rmc:entity_move";

    /// 编号；一个字节：两个角各用哪种写法（各 2 位）、站没站在地上、步数减一（3 位）；两个角；每一步一个字节说三个坐标
    /// 各用哪种写法，再是它们。
    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                if v.steps.is_empty() || v.steps.len() > MAX_STEPS {
                    return Err(CodecError(format!("{} 步，要 1 到 {MAX_STEPS}", v.steps.len())));
                }
                o.write_var_int(v.id);
                let mut head = (v.on_ground as u8) << 4 | (v.steps.len() as u8 - 1) << 5;
                for (k, t) in v.turn.iter().enumerate() {
                    let kind = match t {
                        Turn::Same => SAME,
                        Turn::Grid(_) => SHORT,
                        Turn::Exact(_) => LONG,
                    };
                    head |= kind << (k * 2);
                }
                o.write_byte(head);
                for t in v.turn {
                    match t {
                        Turn::Same => {}
                        Turn::Grid(n) => o.write_byte(n as u8),
                        Turn::Exact(v) => o.write_float(v),
                    }
                }
                for step in &v.steps {
                    let mut kinds = 0;
                    for (k, s) in step.iter().enumerate() {
                        let kind = match s {
                            Shift::Same => SAME,
                            Shift::Grid(_) => SHORT,
                            Shift::Bits(_) => LONG,
                        };
                        kinds |= kind << (k * 2);
                    }
                    o.write_byte(kinds);
                    for s in step {
                        match *s {
                            Shift::Same => {}
                            Shift::Grid(n) => o.write_short(n),
                            Shift::Bits(b) => {
                                let from = b.leading_zeros() as usize / 8;
                                let bytes = &b.to_be_bytes()[from.min(7)..];
                                o.write_byte(bytes.len() as u8);
                                o.write_bytes(bytes);
                            }
                        }
                    }
                }
                Ok(())
            },
            |i| {
                let wrong = |what: &str| CodecError(format!("实体怎么动了：{what}"));
                let id = i.read_var_int()?;
                let head = i.read_byte()?;
                let mut turn = [Turn::Same; 2];
                for (k, t) in turn.iter_mut().enumerate() {
                    *t = match kind(head, k) {
                        SAME => Turn::Same,
                        SHORT => Turn::Grid(i.read_byte()? as i8),
                        LONG => Turn::Exact(i.read_float()?),
                        _ => return Err(wrong("没有这种角的写法")),
                    };
                }
                let mut steps = Vec::with_capacity(MAX_STEPS);
                for _ in 0..=(head >> 5) {
                    let kinds = i.read_byte()?;
                    if kinds >> 6 != 0 {
                        return Err(wrong("多出来的位"));
                    }
                    let mut step = [Shift::Same; 3];
                    for (k, s) in step.iter_mut().enumerate() {
                        *s = match kind(kinds, k) {
                            SAME => Shift::Same,
                            SHORT => Shift::Grid(i.read_short()?),
                            LONG => {
                                let n = i.read_byte()? as usize;
                                if !(1..=8).contains(&n) {
                                    return Err(wrong("位的长度"));
                                }
                                let mut b = [0; 8];
                                b[8 - n..].copy_from_slice(i.read_bytes(n)?);
                                Shift::Bits(u64::from_be_bytes(b))
                            }
                            _ => return Err(wrong("没有这种坐标的写法")),
                        };
                    }
                    steps.push(step);
                }
                Ok(Self { id, steps, turn, on_ground: head & 16 != 0 })
            },
        )
    }
}

/// 收的那一端：每个实体上一次的样子。
#[derive(Default)]
pub struct Poses(HashMap<i32, Pose>);

impl Poses {
    /// 每个包都给它看。是 [`ClientboundEntityMove`] 的返回换成绝对的；不认识的实体没有上一次，不管。
    pub fn packet(&mut self, p: &crate::Received) -> Option<ClientboundEntityPositionSync> {
        if let Some(a) = p.get::<ClientboundAddEntity>() {
            self.0.insert(a.id, Pose { pos: a.pos, turn: [a.y_rot, a.x_rot] });
        } else if let Some(r) = p.get::<ClientboundRemoveEntities>() {
            r.entity_ids.iter().for_each(|id| _ = self.0.remove(id));
        } else if let Some(s) = p.get::<ClientboundEntityPositionSync>() {
            self.sync(s);
        } else if let Some(m) = p.get::<ClientboundEntityMove>() {
            let sync = m.from(*self.0.get(&m.id)?);
            self.sync(&sync);
            return Some(sync);
        }
        None
    }

    fn sync(&mut self, s: &ClientboundEntityPositionSync) {
        if let (Some(at), Some(pos)) = (self.0.get_mut(&s.id), s.position.end_position()) {
            *at = Pose { pos, turn: [s.y_rot, s.x_rot] };
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

pub(super) fn samples() -> Vec<Sample> {
    vec![
        s2c(ClientboundEntityMove {
            id: i32::MAX,
            steps: vec![[Shift::Same, Shift::Grid(-32768), Shift::Bits(u64::MAX)], [Shift::Bits(1), Shift::Same, Shift::Grid(1)]],
            turn: [Turn::Exact(-720.5), Turn::Grid(-128)],
            on_ground: true,
        }),
        s2c(ClientboundEntityMove { id: 0, steps: vec![[Shift::Same; 3]; MAX_STEPS], turn: [Turn::Same; 2], on_ground: false }),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::GamePacket;
    use super::*;
    use crate::{ByteReader, FriendlyByteBuf};

    /// 发过去再加回来，返回几个字节。
    fn there(from: Pose, path: &[Vec3], turn: [f32; 2]) -> usize {
        let path: Vec<_> = path.iter().enumerate().map(|(n, p)| PositionStep { position: *p, tick_offset: n as i32 + 1 }).collect();
        let m = ClientboundEntityMove::between(5, from, &path, turn, true).unwrap();
        let mut o = FriendlyByteBuf::new();
        ClientboundEntityMove::codec().encode(&mut o, &m).unwrap();
        let bytes = o.into_vec();
        let got = ClientboundEntityMove::codec().decode(&mut ByteReader::new(&bytes)).unwrap().from(from);
        let steps = match got.position {
            PositionPath::Linear(position) => vec![PositionStep { position, tick_offset: 1 }],
            PositionPath::Stepped(s) => s,
        };
        let bits = |s: &[PositionStep]| s.iter().map(|s| (s.position.map(f64::to_bits), s.tick_offset)).collect::<Vec<_>>();
        assert_eq!(bits(&steps), bits(&path));
        assert_eq!([got.y_rot, got.x_rot].map(f32::to_bits), turn.map(f32::to_bits));
        assert!(got.on_ground);
        bytes.len()
    }

    #[test]
    fn 一位也不差() {
        let odd = [0.0, -0.0, 0.1, -0.1, 1.0 / 4096.0, 7.999, 8.0, -8.0, 1e-300, 3e7, -3e7, f64::MAX, f64::MIN_POSITIVE, f64::INFINITY];
        let angles = [0.0, -0.0, 0.1, 90.0, -180.0, 178.59375, 180.0, 1.40625, 359.5, -720.0, f32::MAX];
        for a in odd {
            for b in odd {
                for (k, t) in angles.iter().enumerate() {
                    there(Pose { pos: [a, b, 0.3], turn: [*t, angles[(k + 3) % angles.len()]] }, &[[b, a, 0.3], [a, a, b]], [angles[(k + 1) % angles.len()], *t]);
                }
            }
        }
    }

    #[test]
    fn 走路时多长() {
        let from = Pose { pos: [100.3, 64.0, -20.7], turn: [90.0, 0.0] };
        // 平地上斜着走一步、转头：原来的一步 25 字节，朝向 8 字节
        assert!(there(from, &[[100.45, 64.0, -20.55]], [93.7, 1.2]) <= 26);
        // 落在 1/4096 上的
        let grid = |v: f64| (v * GRID).round() / GRID;
        let from = Pose { pos: from.pos.map(grid), turn: [90.0, 0.0] };
        assert_eq!(there(from, &[[grid(100.45), 64.0, grid(-20.55)]], [91.40625, 0.0]), 8);
    }

    #[test]
    fn 步数不对的不写() {
        let from = Pose { pos: [0.0; 3], turn: [0.0; 2] };
        let step = PositionStep { position: [1.0; 3], tick_offset: 1 };
        for n in [0, MAX_STEPS + 1] {
            assert_eq!(ClientboundEntityMove::between(1, from, &vec![step.clone(); n], [0.0; 2], true), None);
        }
    }
}
