//! client 测试共用的测试世界（只在测试时编译）。从 interact.rs 的测试里抽出来，场景测试也用。

use crate::interact::{Beasts, EditWorld};
use glam::DVec3;
use sim::Blocks;
use std::collections::HashMap;
use world::{AIR, BlockId};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
pub struct Flat(pub HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { world::STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 原点附近没有骑着东西的玩家；动物用传进来的这群。
pub fn nobody(mobs: &mut sim::mob::Mobs) -> Beasts<'_> {
    let env = sim::mob::Env { pos: DVec3::ZERO, eye: DVec3::ZERO, bbox: sim::Aabb::at_feet(DVec3::ZERO, 0.6, 1.8), seen: true, prey: true, sneaking: false, held: None, off: None, worn: [None; 4], staff: false, day: 6000.0, radius: 8, rain: false, thunder: false, clock: 6000 };
    Beasts { mobs, env, ride: None }
}

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_WITH_MODS";

/// 要用测试模组（`modtest` 的 `rmc_test_a`、`rmc_test_b`）的测试这样写（design.md D13）：
///
/// ```ignore
/// #[test]
/// fn 计划刻随存档() {
///     with_test_mods(concat!(module_path!(), "::计划刻随存档"), || { /* 测试本体 */ });
/// }
/// ```
///
/// 父进程（平常跑测试时）把同一个测试二进制当子进程再跑一遍，只跑 `test` 这一个测试，等它结束，退出码不是 0 就 panic
/// （子进程的输出照样打出来）；子进程里最先装上测试模组，再跑 `body`。别的测试先碰了注册表也不影响子进程。
/// `test` 写 `module_path!()` 加 `::` 加测试函数名。
pub fn with_test_mods(test: &str, body: impl FnOnce()) {
    in_child_with(test, modtest::install_test_mods, body);
}

/// 和 `with_test_mods` 一样在子进程里跑 `body`，但不装测试模组：只要一个干净的进程（比如先 `install_item_visuals`）。
pub fn in_child(test: &str, body: impl FnOnce()) {
    in_child_with(test, || {}, body);
}

fn in_child_with(test: &str, setup: impl FnOnce(), body: impl FnOnce()) {
    // 测试二进制里的测试名不带 crate 名
    let name = test.split_once("::").map_or(test, |(_, rest)| rest);
    if std::env::var(CHILD).as_deref() == Ok(name) {
        setup();
        body();
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, name)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    print!("{}", text(&out.stdout));
    eprint!("{}", text(&out.stderr));
    let ran = text(&out.stdout).contains("1 passed") || text(&out.stdout).contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {name}");
    assert!(out.status.success(), "测试 {name} 在子进程里失败了（输出见上）");
}

/// 有物品模型的物品：石头、熔炉、箱子。
pub const ITEM_MODELS: [&str; 3] = ["stone", "furnace", "chest"];

/// 后备的样子（`world::visual::fallback`，没有 jar 时用的）里物品没有模型，画物品模型的测试什么也画不出来。
/// 这里在后备之上给 `ITEM_MODELS` 里的物品各配一个整格立方体模型：0 到 1 的 6 个面，贴图层 0，不染色。
/// 只能在进程里第一次用到样子之前调（样子只能设一次），所以放在 `in_child` / `with_test_mods` 的本体开头；
/// 已经设过别的样子时 panic。
pub fn install_item_visuals() {
    use world::visual::{Quad, qflag};
    let mut v = world::visual::fallback();
    let r = world::blocks::reg();
    let base = v.quads.len() as u32;
    // 6 个面：下、上、北、南、西、东（DIR_VEC 的顺序），每面 4 个角逆时针
    let faces: [[[f32; 3]; 4]; 6] = [
        [[0.0, 0.0, 1.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0]],
        [[0.0, 1.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0]],
        [[1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[0.0, 1.0, 1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0]],
        [[0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0]],
        [[1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
    ];
    for (dir, pos) in faces.into_iter().enumerate() {
        let d = dir as u32;
        v.quads.push(Quad { pos, uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], layer: 0, flags: d | d << qflag::SHADE, tint: 0xFF_FFFF, pad: 0 });
    }
    for name in ITEM_MODELS {
        let id = sim::item::Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}")).id;
        let it = r.item_of(id).unwrap_or_else(|| panic!("{name} 不是物品"));
        let i = (it as *const _ as usize - r.items.as_ptr() as usize) / std::mem::size_of::<world::blocks::Item>();
        v.items[i].quads = (base..base + 6).collect();
    }
    world::visual::set(v);
    let stone = sim::item::Stack::named("stone", 1).unwrap().id;
    assert!(world::visual::visuals().item(stone).is_some_and(|l| l.quads.len() == 6), "样子已经设过了，install_item_visuals 要在进程里最先调");
}

#[cfg(test)]
mod with_mods_tests {
    use super::*;

    /// 子进程里装上了测试模组；父进程里不跑本体。
    #[test]
    fn child_has_test_mods() {
        with_test_mods(concat!(module_path!(), "::child_has_test_mods"), || {
            assert!(std::env::var(CHILD).is_ok());
            assert!(world::blocks::reg().find("rmc_test_a:toggle").is_some());
        });
    }

    /// 子进程里装上物品模型以后，熔炉的物品模型画出 6 个面（36 个顶点）。
    #[test]
    fn item_visuals_in_child() {
        in_child(concat!(module_path!(), "::item_visuals_in_child"), || {
            install_item_visuals();
            let id = sim::item::Stack::named("furnace", 1).unwrap().id;
            let look = crate::blockitem::paint_at(id, 0, false, crate::blockitem::At::Hand).unwrap();
            let mut v = crate::blockitem::Verts::default();
            crate::blockitem::emit_paint(&mut v, &look, &glam::Mat4::IDENTITY, &glam::Mat4::IDENTITY, [1.0, 0.0], false);
            assert_eq!(v.solid.len() + v.glass.len(), 36);
        });
    }
}