//! 机器的菜单：格子摆在哪、收什么、Shift 点了往哪搬。界面上另外的按钮走 [`crate::net`]。

use modapi::client::menu::{MenuScreen, MenuScreenRegistrar};
use modapi::{BlockCtx, Cmd, IVec3, MenuKey, MenuSlot, MenuType, MoveTo, Payload, Registrar, Stack, rules};
use std::sync::Arc;

use crate::blocks::may_place;
use crate::client::panel::Painter;
use crate::home::*;
use crate::net::{Page, Tell};
use crate::table::{bake, recipes};

/// 有菜单的机器：(名字, 哪一类)。
pub const MACHINES: [(&str, K); 7] = [
    ("electricity_generator", K::Generator),
    ("freezer", K::Freezer),
    ("microwave", K::Microwave),
    ("stove", K::Stove),
    ("recycle_bin", K::Recycle),
    ("workbench", K::Workbench),
    ("post_box", K::PostBox),
];

/// 界面宽、高，背包左上角。
pub fn size(k: K) -> (i32, i32, [i16; 2]) {
    match k {
        K::Recycle => (176, 193, [8, 111]),
        K::Workbench => (216, 229, [28, 147]),
        K::PostBox => (283, 172, [114, 90]),
        _ => (176, 166, [8, 84]),
    }
}

/// 自己的格子：在哪。
pub fn cells(k: K) -> Vec<[i16; 2]> {
    let grid = |n: i16, w: i16, x: i16, y: i16| (0..n).map(move |i| [x + i % w * 18, y + i / w * 18]);
    match k {
        K::Generator => vec![[26, 42]],
        K::Stove => grid(3, 3, 85, 18).chain(grid(3, 3, 85, 54)).collect(),
        K::Recycle => grid(3, 3, 26, 29).collect(),
        K::Workbench => grid(12, 2, 8, 18).collect(),
        K::PostBox => grid(6, 2, 235, 14).collect(),
        _ => vec![[48, 35], [108, 35]],
    }
}

/// 从背包 Shift 点的先往机器里的哪几格搬。
fn accepts(k: K, s: &Stack) -> Option<(usize, usize)> {
    let r = recipes();
    match k {
        K::Generator => (rules().fuel(s.id) > 0).then_some((0, 1)),
        K::Freezer => bake(&r.freeze, s.id).map(|_| (0, 1)),
        K::Microwave => bake(&r.microwave, s.id).map(|_| (0, 1)),
        K::Stove => bake(&r.oven, s.id).map(|_| (0, 3)),
        K::Recycle => Some((0, 3)),
        K::Workbench => Some((0, 12)),
        _ => (!is_own(s, "package")).then_some((0, 6)),
    }
}

/// 背包 27 格、快捷栏 9 格排在机器自己的 `n` 格后面。
fn quick(k: K, i: usize, s: &Stack) -> Vec<MoveTo> {
    let n = cells(k).len();
    let (bar, end) = (n + 27, n + 36);
    if i < n {
        // 成品从快捷栏往回放，别的从背包头上放
        let out = matches!((k, i), (K::Freezer | K::Microwave, 1) | (K::Stove, 3..));
        return vec![MoveTo::new(n, end, out)];
    }
    let own = accepts(k, s).map(|(a, b)| MoveTo::new(a, b, false));
    let other = if i < bar { MoveTo::new(bar, end, false) } else { MoveTo::new(n, bar, false) };
    own.into_iter().chain([other]).collect()
}

/// 每种机器一对普通函数：菜单类型里只放得下函数指针。
macro_rules! rules_of {
    ($k:expr) => {{
        fn quick_move(i: usize, s: &Stack) -> Vec<MoveTo> {
            quick($k, i, s)
        }
        let slots = cells($k).into_iter().enumerate().map(|(i, [x, y])| {
            // 收不收只看是哪一段：进料的、出成品的
            let takes: fn(&Stack) -> bool = if matches!(($k, i), (K::Freezer | K::Microwave, 1) | (K::Stove, 3..)) { |_| false } else { |s| may_place($k, 0, s) };
            MenuSlot::container(i as u8, x, y).may_place(takes)
        });
        MenuType::new(slots.collect(), quick_move)
    }};
}

fn menu(k: K) -> MenuType {
    match k {
        K::Generator => rules_of!(K::Generator),
        K::Freezer => rules_of!(K::Freezer),
        K::Microwave => rules_of!(K::Microwave),
        K::Stove => rules_of!(K::Stove),
        K::Recycle => rules_of!(K::Recycle),
        K::Workbench => rules_of!(K::Workbench),
        _ => rules_of!(K::PostBox),
    }
}

/// 打开界面要的句柄。
#[derive(Clone)]
pub struct Menus {
    keys: [MenuKey; 7],
    tell: Payload<Tell>,
}

impl Menus {
    pub fn of(&self, k: K) -> Option<MenuKey> {
        MACHINES.iter().position(|m| m.1 == k).map(|i| self.keys[i])
    }

    /// 让正在右键、正在放方块的人打开一个整页的界面。
    pub fn page(&self, c: &mut BlockCtx, page: Page, p: IVec3) {
        let tell = self.tell.clone();
        c.cmd(Cmd::edit(move |_| tell.reply(Tell::Open { page, pos: p.to_array() })));
    }
}

pub fn register(r: &mut Registrar, tell: Payload<Tell>, painter: impl Fn(K) -> Arc<Painter>) -> Menus {
    let keys = MACHINES.map(|(name, k)| {
        let [x, y] = size(k).2;
        let key = r.menu_type(name, menu(k).standard_inventory_slots(x, y));
        r.menu_screen(key, MenuScreen::painted(painter(k)));
        key
    });
    Menus { keys, tell }
}
