//! 跑酷的按键（KeyBindings.java）：名字和默认的键照原件。

use modapi::Registrar;
use modapi::client::{ClientRegistrar, KEY_UNBOUND, KeyMapping, MOUSE_RIGHT};
use std::sync::Arc;

/// 这一刻按着哪些。
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub crawl: bool,
    pub cling: bool,
    pub breakfall: bool,
    pub fast_run: bool,
    pub flip: bool,
    pub vault: bool,
    pub dodge: bool,
    pub wall_jump: bool,
    pub hang: bool,
    pub wall_slide: bool,
    pub hide: bool,
    pub hwall: bool,
    pub quick_turn: bool,
}

/// 登记好的按键，顺序照 [`register`]；`None` 是没登记（测试里）。
pub type Bound = Option<Arc<[KeyMapping; 13]>>;

const CATEGORY: &str = "parcool:parcool";

// USB HID 用法码
const C: i32 = 6;
const R: i32 = 21;
const SPACE: i32 = 44;
const LEFT_CTRL: i32 = 224;

pub fn register(r: &mut Registrar) -> Bound {
    let key = |name: &str, code: i32| KeyMapping::new(&format!("key.parcool.{name}"), code, CATEGORY);
    let right = |name: &str| KeyMapping::mouse(&format!("key.parcool.{name}"), MOUSE_RIGHT, CATEGORY);
    let all = [
        key("Crawl", C),
        right("ClingToCliff"),
        key("Breakfall", R),
        key("FastRun", LEFT_CTRL),
        key("Flipping", KEY_UNBOUND),
        right("Vault"),
        key("Dodge", R),
        key("WallJump", SPACE),
        right("HangDown"),
        right("WallSlide"),
        key("HideInBlock", C),
        key("HorizontalWallRun", R),
        key("QuickTurn", KEY_UNBOUND),
    ];
    Some(Arc::new(all.map(|k| r.register_key_mapping(k))))
}

pub fn held(b: &Bound) -> Held {
    let Some(b) = b else { return Held::default() };
    let [crawl, cling, breakfall, fast_run, flip, vault, dodge, wall_jump, hang, wall_slide, hide, hwall, quick_turn] = std::array::from_fn(|i| b[i].is_down());
    Held { crawl, cling, breakfall, fast_run, flip, vault, dodge, wall_jump, hang, wall_slide, hide, hwall, quick_turn }
}
