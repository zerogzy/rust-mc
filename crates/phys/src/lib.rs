//! 物理内核：方块搭成的刚体（船、车、飞机），替代 Sable。设计见 `rust-mc\docs\物理\物理引擎设计.md`。
//!
//! 只做计算，不碰图形，客户端和服务器共用。坐标一律双精度；一个物体内部用整数格子的局部坐标。
//!
//! 坐标约定：
//! - 物体的方块存在局部格子里，格子 (x,y,z) 占 [x,x+1)×[y,y+1)×[z,z+1)。
//! - 位姿 = 重心的世界位置 `pos` + 朝向 `rot`。局部点 p 的世界位置 = pos + rot·(p − com)，com 是局部坐标里的重心。
//!
//! 现在有：物体、质量属性（增量）、积分、重力、阻尼、休眠、物理线程、随机船、基准程序（P1）；
//! 方块形状、碰撞位图、地形缓存、船对地形的接触检测与软约束求解、摩擦、弹性（P2）；
//! 宽相（64 格网格）、船对船的接触检测、岛（互相压着的一群物体一起解、一起睡）、岛并行（P3）。

pub mod body;
pub mod broad;
pub mod contact;
pub mod grid;
pub mod hydro;
pub mod island;
pub mod light;
pub mod mass;
pub mod pair;
pub mod props;
pub mod runner;
pub mod shape;
pub mod shipgen;
pub mod solver;
pub mod terrain;
pub mod voxel;
pub mod world;

pub use body::{BodyId, State};
pub use world::World;

/// 每秒物理步数（用户定的 60 Hz，一个游戏刻 3 步）。
pub const HZ: f64 = 60.0;
/// 一步的时长（秒）。
pub const DT: f64 = 1.0 / HZ;
/// 重力（格/秒²），和 Sable 默认一样。
pub const GRAVITY: f64 = -11.0;
/// 通用阻尼（每秒），和 Sable 的 universal_drag 默认值一样。P4 换成按迎风面积算的空气阻力后再调。
pub const UNIVERSAL_DRAG: f64 = 0.09;
