//! 客户端和服务器共用的模拟代码（移动物理、碰撞、方块更新、红石、流体、生长）。两边必须用同一份，联机时预测才对得上。
//!
//! 全部照原版 26.3 的源码写（反编译源码在 `rust-mc\reference\原版源码-26.3\`），
//! 每个函数注释里写了对应的原版方法。

// 排在最前面：里面的宏 `texts!` 后面的模块要用
#[macro_use]
pub mod text;
pub mod alchemy;
pub mod anvil;
pub mod armor;
pub mod attach;
pub mod attribute;
pub mod behavior;
pub mod block_entity;
pub mod block_menu;
pub mod blocking;
pub mod border;
pub mod cloud;
pub mod collide;
pub mod commands;
pub(crate) mod crumble;
pub mod components;
pub mod cooldown;
pub mod damage_type;
pub mod effect;
pub mod enchantment;
pub mod enchantment_ground;
pub mod enchantment_helper;
pub mod enchantment_provider;
pub mod entity_inside;
pub mod entity_menu;
pub mod experience;
pub mod firework;
pub mod fluid;
pub mod gamerules;
pub mod grow;
mod grower;
pub mod hooks;
pub mod ids;
mod foil;
pub mod item;
pub mod item_behavior;
pub mod item_modifiers;
pub mod item_use;
pub mod level;
pub mod loot;
pub mod map;
pub mod menu;
pub mod capability;
pub mod mob;
pub mod object;
pub mod orb;
pub mod particle;
pub mod piston;
pub mod place;
pub mod player;
pub mod recipes;
pub mod redstone;
mod relocate;
pub mod rules;
mod shared;
pub mod sweep;
pub mod tech;
pub mod things;
pub mod tickrate;
pub mod thrown;
pub mod timber;
pub mod trading;
pub mod tree;
pub mod turn;
pub(crate) mod updates;
pub mod uses;
pub mod vitals;
pub mod weather;
pub mod wind;

pub use collide::{Aabb, Blocks};
