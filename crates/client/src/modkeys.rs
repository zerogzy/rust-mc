//! 模组按键（openspec 变更 mod-client-ui，design.md D3）：26.3 键码（USB HID 用法码，照 `InputConstants`）到 [`Bind`] 的对照表、
//! 启动时套用设置文件里的绑定、记点击（照 `KeyboardHandler.keyPress`、`KeyMapping.click`）、打开界面时全部松开（`KeyMapping.releaseAll`）。

use crate::options::{Bind, Options};
use modapi::client::{ClientContent, KeyMapping};
use winit::keyboard::KeyCode;

/// 26.3 键码（USB HID 键盘页的用法码）对应的键；表里没有的是 None。
pub fn hid_key(code: i32) -> Option<KeyCode> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ];
    const DIGITS: [KeyCode; 10] = [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0];
    const F: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    const PAD: [KeyCode; 10] = [Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9, Numpad0];
    Some(match code {
        4..=29 => LETTERS[(code - 4) as usize],
        30..=39 => DIGITS[(code - 30) as usize],
        40 => Enter,
        41 => Escape,
        42 => Backspace,
        43 => Tab,
        44 => Space,
        45 => Minus,
        46 => Equal,
        47 => BracketLeft,
        48 => BracketRight,
        49 => Backslash,
        51 => Semicolon,
        52 => Quote,
        53 => Backquote,
        54 => Comma,
        55 => Period,
        56 => Slash,
        57 => CapsLock,
        58..=69 => F[(code - 58) as usize],
        70 => PrintScreen,
        71 => ScrollLock,
        72 => Pause,
        73 => Insert,
        74 => Home,
        75 => PageUp,
        76 => Delete,
        77 => End,
        78 => PageDown,
        79 => ArrowRight,
        80 => ArrowLeft,
        81 => ArrowDown,
        82 => ArrowUp,
        83 => NumLock,
        84 => NumpadDivide,
        85 => NumpadMultiply,
        86 => NumpadSubtract,
        87 => NumpadAdd,
        88 => NumpadEnter,
        89..=98 => PAD[(code - 89) as usize],
        99 => NumpadDecimal,
        224 => ControlLeft,
        225 => ShiftLeft,
        226 => AltLeft,
        227 => SuperLeft,
        228 => ControlRight,
        229 => ShiftRight,
        230 => AltRight,
        231 => SuperRight,
        _ => return None,
    })
}

/// 按键的默认绑定：键码对照表里没有的（含 `-1`）是不绑。
pub fn default_bind(k: &KeyMapping) -> Bind {
    hid_key(k.default_key()).map_or(Bind::None, Bind::Key)
}

/// 启动时模组注册完以后：设置里有记录的用记录，没有的用默认键；没注册的名字去掉（保存时只写已注册的，照原版 `Options`）。
/// 默认键不认识（不是 `-1` 又不在对照表里）的写一条警告，含按键名字。
pub fn apply(o: &mut Options, content: &ClientContent) {
    let keys = content.keys();
    o.mod_keys.retain(|name, _| keys.iter().any(|k| k.name() == name));
    for k in keys {
        if k.default_key() != modapi::client::KEY_UNBOUND && hid_key(k.default_key()).is_none() {
            world::log::warn(format!("模组按键 {} 的默认键码 {} 不认识，当成不绑", k.name(), k.default_key()));
        }
    }
}

/// 按键现在的绑定（`Options.mod_keys` 只存改过的，没有记录就是默认键）。
pub fn bind_of(o: &Options, k: &KeyMapping) -> Bind {
    o.mod_keys.get(k.name()).copied().unwrap_or_else(|| default_bind(k))
}

/// 改绑（按键设置页用）：改回默认键时去掉记录。
pub fn set_bind(o: &mut Options, k: &KeyMapping, b: Bind) {
    if b == default_bind(k) {
        o.mod_keys.remove(k.name());
    } else {
        o.mod_keys.insert(k.name().to_owned(), b);
    }
}

/// 全部恢复默认键（按键设置页的"全部重置"）。
pub fn reset_all(o: &mut Options) {
    o.mod_keys.clear();
}

/// 一次按键或鼠标键的按下、松开（照 `KeyboardHandler.keyPress`）：没有界面开着、不是长按重复时，绑在这个键上的模组按键
/// 记一次点击、标成按着；松开时标成没按着（界面开着也松开）。
pub fn on_input(o: &Options, content: &ClientContent, b: Bind, down: bool, repeat: bool, screen_open: bool) {
    if b == Bind::None {
        return;
    }
    for k in content.keys().iter().filter(|k| bind_of(o, k) == b) {
        if !down {
            k.release();
        } else if !repeat && !screen_open {
            k.press();
        }
    }
}

/// 打开界面时所有模组按键标成没按着（照 `Minecraft.setScreen` 里的 `KeyMapping.releaseAll`）。
pub fn release_all(content: &ClientContent) {
    for k in content.keys() {
        k.release();
    }
}

/// 遗留：Carry On 的逻辑迁成模组以后删（openspec 变更 mod-client-render，design.md D7）。
/// Carry On 的按键（名字 `key.carry.desc`）绑着键时返回它按着没有；解绑了、或者没有这个按键时返回 None，
/// 搬起时改看玩家是不是在潜行（照 `CarryOnCommonClient#checkForKeybinds`：`isUnbound` 时看 `isShiftKeyDown`）。
/// 引擎按名字找一个模组的按键是反着依赖，只因为搬运的逻辑还没迁。
pub fn carry_key_down(o: &Options, content: &ClientContent) -> Option<bool> {
    let k = content.keys().iter().find(|k| k.name() == "key.carry.desc")?;
    (bind_of(o, k) != Bind::None).then(|| k.is_down())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 对照表和 26.3 `Options.java` 里的默认键逐个对上。
    #[test]
    fn vanilla_defaults() {
        use KeyCode::*;
        for (code, key) in [(26, KeyW), (4, KeyA), (22, KeyS), (7, KeyD), (8, KeyE), (44, Space), (225, ShiftLeft), (224, ControlLeft), (30, Digit1), (38, Digit9), (62, F5), (59, F2), (58, F1), (68, F11), (43, Tab), (56, Slash), (20, KeyQ), (9, KeyF), (23, KeyT), (14, KeyK)] {
            assert_eq!(hid_key(code), Some(key), "键码 {code}");
        }
        assert_eq!(hid_key(-1), None);
        assert_eq!(hid_key(99999), None);
    }

    /// 旧设置文件（没有 mod_keys）读得进，模组按键用默认键。
    #[test]
    fn old_options_file_reads() {
        let o = Options::parse(r#"{"fov":90,"keys":{"Jump":{"Key":"KeyF"}}}"#).unwrap();
        assert!(o.mod_keys.is_empty());
        assert_eq!(o.fov, 90);
        let k = KeyMapping::new("key.rmc_unit.ping", 14, "rmc_unit:main");
        assert_eq!(bind_of(&o, &k), Bind::Key(KeyCode::KeyK));
    }
}
