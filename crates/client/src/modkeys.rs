//! 模组按键（openspec 变更 mod-client-ui，design.md D3）：26.3 键码（USB HID 用法码，照 `InputConstants`）到 [`Bind`] 的对照表、
//! 启动时套用设置文件里的绑定、记点击（照 `KeyboardHandler.keyPress`、`KeyMapping.click`）、打开界面时全部松开（`KeyMapping.releaseAll`）。

use crate::options::{Bind, Options};
use modapi::client::key::{KeyConflictContext, KeyModifier, Mods};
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

/// [`hid_key`] 反过来：键对应的 26.3 键码，表里没有的是 -1。
pub fn hid_code(key: KeyCode) -> i32 {
    static TABLE: std::sync::LazyLock<std::collections::HashMap<KeyCode, i32>> = std::sync::LazyLock::new(|| (4..=231).filter_map(|c| hid_key(c).map(|k| (k, c))).collect());
    TABLE.get(&key).copied().unwrap_or(modapi::client::KEY_UNBOUND)
}

/// 按键的默认绑定：键码对照表里没有的（含 `-1`）是不绑。
pub fn default_bind(k: &KeyMapping) -> Bind {
    match k.default_mouse() {
        Some(1) => Bind::Mouse(0),
        Some(2) => Bind::Mouse(2),
        Some(3) => Bind::Mouse(1),
        Some(n) => Bind::Mouse(n as u16 - 1),
        None => hid_key(k.default_key()).map_or(Bind::None, Bind::Key),
    }
}

/// 键本身是哪个修饰键（照 `KeyModifier.getKeyModifier`）。
pub fn modifier_of_key(b: Bind) -> KeyModifier {
    if let Bind::Key(c) = b { KeyModifier::of_key(hid_code(c)) } else { KeyModifier::None }
}

/// 按键现在带的修饰键。绑的就是那个修饰键本身时不算带（照 `setKeyModifierAndCode`）。
pub fn modifier_of(o: &Options, k: &KeyMapping) -> KeyModifier {
    let m = if o.mod_keys.contains_key(k.name()) {
        match o.mod_key_modifiers.get(k.name()).map(String::as_str) {
            Some("SHIFT") => KeyModifier::Shift,
            Some("CONTROL") => KeyModifier::Control,
            Some("ALT") => KeyModifier::Alt,
            _ => KeyModifier::None,
        }
    } else {
        k.default_modifier()
    };
    if m == modifier_of_key(bind_of(o, k)) { KeyModifier::None } else { m }
}

/// 改绑成键加修饰键；和默认一样时去掉记录。
pub fn set_binding(o: &mut Options, k: &KeyMapping, b: Bind, m: KeyModifier) {
    let name = k.name().to_owned();
    o.mod_keys.remove(&name);
    o.mod_key_modifiers.remove(&name);
    if (b, m) != (default_bind(k), modifier_of(o, k)) {
        let m = match m {
            KeyModifier::None => None,
            KeyModifier::Shift => Some("SHIFT"),
            KeyModifier::Control => Some("CONTROL"),
            KeyModifier::Alt => Some("ALT"),
        };
        o.mod_key_modifiers.extend(m.map(|m| (name.clone(), m.to_owned())));
        o.mod_keys.insert(name, b);
    }
    sync_one(o, k);
}

/// 恢复默认的键和修饰键（照 `setToDefault`）。
pub fn reset_bind(o: &mut Options, k: &KeyMapping) {
    o.mod_keys.remove(k.name());
    o.mod_key_modifiers.remove(k.name());
    sync_one(o, k);
}

fn sync_one(o: &Options, k: &KeyMapping) {
    let code = if let Bind::Key(c) = bind_of(o, k) { hid_code(c) } else { modapi::client::KEY_UNBOUND };
    k.set_bound(code, modifier_of(o, k));
}

/// 告诉每个按键现在绑着什么，`KeyMapping::matches` 用。界面收到按键之前调。
pub fn sync(o: &Options, content: &ClientContent) {
    for k in content.keys() {
        sync_one(o, k);
    }
}

/// 按钮上的字，例如 `SHIFT + G`。
pub fn bind_label(o: &Options, k: &KeyMapping, tr: &dyn Fn(&str) -> String) -> String {
    modifier_of(o, k).combined_name(&crate::options::bind_name(bind_of(o, k), tr))
}

/// 两个绑定算不算重复：(键, 修饰键, 上下文)，照 NeoForge 的 `KeyMapping.same` 和 `hasKeyModifierConflict`。
/// 上下文不重叠时 `same` 落到最后一行，只比键（vanilla-parity-2 D1）。
pub fn clash(a: (Bind, KeyModifier, KeyConflictContext), b: (Bind, KeyModifier, KeyConflictContext)) -> bool {
    use KeyModifier::None;
    if a.0 == Bind::None || b.0 == Bind::None {
        return false;
    }
    if !a.2.conflicts(b.2) {
        return a.0 == b.0;
    }
    if a.1 != None && a.1 == modifier_of_key(b.0) || b.1 != None && b.1 == modifier_of_key(a.0) {
        return true;
    }
    a.0 == b.0 && (a.1 == b.1 || a.2.conflicts(KeyConflictContext::InGame) && (a.1 == None || b.1 == None))
}

/// 启动时模组注册完以后：设置里有记录的用记录，没有的用默认键；没注册的名字去掉（保存时只写已注册的，照原版 `Options`）。
/// 默认键不认识（不是 `-1` 又不在对照表里）的写一条警告，含按键名字。
pub fn apply(o: &mut Options, content: &ClientContent) {
    let keys = content.keys();
    o.mod_keys.retain(|name, _| keys.iter().any(|k| k.name() == name));
    o.mod_key_modifiers.retain(|name, _| keys.iter().any(|k| k.name() == name));
    sync(o, content);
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

/// 改绑成不带修饰键的：改回默认键时去掉记录。
#[cfg(test)]
pub fn set_bind(o: &mut Options, k: &KeyMapping, b: Bind) {
    set_binding(o, k, b, KeyModifier::None);
}

/// 全部恢复默认键（按键设置页的"全部重置"）。
pub fn reset_all(o: &mut Options) {
    o.mod_keys.clear();
    o.mod_key_modifiers.clear();
}

/// 一次按键或鼠标键的按下、松开（照 `KeyboardHandler.keyPress`）：没有界面开着、不是长按重复时，绑在这个键上的模组按键
/// 记一次点击、标成按着；松开时标成没按着（界面开着也松开）。没有按着修饰键的 [`on_input_with`]。
#[cfg(test)]
pub fn on_input(o: &Options, content: &ClientContent, b: Bind, down: bool, repeat: bool, screen_open: bool) {
    on_input_with(o, content, b, down, repeat, screen_open, Mods::default());
}

/// 一次按键或鼠标键的按下、松开，`mods` 是按着的修饰键（照 NeoForge `KeyMappingLookup.getAll`）：
/// 有修饰键按着、对得上的绑定时只有它们算，没有才轮到不带修饰键的；松开修饰键时，带着它的都松开。
/// 返回这次按下是不是被带修饰键的绑定拿走了（拿走了就不做内置动作）。
#[allow(clippy::too_many_arguments)]
pub fn on_input_with(o: &Options, content: &ClientContent, b: Bind, down: bool, repeat: bool, screen_open: bool, mods: Mods) -> bool {
    if b == Bind::None {
        return false;
    }
    let own = modifier_of_key(b);
    if !down {
        for k in content.keys() {
            if bind_of(o, k) == b || own != KeyModifier::None && modifier_of(o, k) == own {
                k.release();
            }
        }
        return false;
    }
    let on = |want: bool| {
        content.keys().iter().filter(move |k| {
            let m = modifier_of(o, k);
            bind_of(o, k) == b && (m != KeyModifier::None) == want && k.conflict_context().is_active(screen_open) && k.conflict_context().accepts(m, mods)
        })
    };
    let taken = on(true).next().is_some();
    if !repeat && !screen_open {
        on(taken).for_each(KeyMapping::press);
    }
    taken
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
