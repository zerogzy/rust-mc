//! 按键的修饰键、冲突上下文和一次按键（openspec 变更 mod-client-events，design.md D7），照 NeoForge 26.3 `KeyModifier`、`KeyConflictContext`、26.3 `KeyEvent`。

/// 修饰键（照 `KeyModifier`；`CONTROL_OR_COMMAND` 只有苹果系统不同，没有做）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyModifier {
    #[default]
    None,
    Shift,
    Control,
    Alt,
}

impl KeyModifier {
    /// 这个 26.3 键码是哪个修饰键（照 `getKeyModifier`）；不是修饰键的是 `None`。
    pub fn of_key(code: i32) -> Self {
        match code {
            225 | 229 => Self::Shift,
            224 | 228 => Self::Control,
            226 | 230 => Self::Alt,
            _ => Self::None,
        }
    }

    /// 组合键的写法（照 NeoForge 英文语言文件的 `neoforge.controlsgui.*`）。
    pub fn combined_name(self, key: &str) -> String {
        match self {
            Self::None => key.to_owned(),
            Self::Shift => format!("SHIFT + {key}"),
            Self::Control => format!("CTRL + {key}"),
            Self::Alt => format!("ALT + {key}"),
        }
    }
}

/// 现在按着哪些修饰键。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    /// 这个修饰键是不是按着；`KeyModifier::None` 总是真（照 `KeyModifier.NONE.isActive`，上下文和“只在游戏里”不冲突的除外，见 [`KeyConflictContext::accepts`]）。
    pub fn has(self, m: KeyModifier) -> bool {
        match m {
            KeyModifier::None => true,
            KeyModifier::Shift => self.shift,
            KeyModifier::Control => self.ctrl,
            KeyModifier::Alt => self.alt,
        }
    }

    pub fn any(self) -> bool {
        self.shift || self.ctrl || self.alt
    }
}

/// 按键用在哪里（照 `KeyConflictContext`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyConflictContext {
    /// 到处。
    #[default]
    Universal,
    /// 只在界面里。
    Gui,
    /// 只在游戏里。
    InGame,
}

impl KeyConflictContext {
    /// 界面开着（或没开）时用不用得上（照 `isActive`）。
    pub fn is_active(self, screen_open: bool) -> bool {
        match self {
            Self::Universal => true,
            Self::Gui => screen_open,
            Self::InGame => !screen_open,
        }
    }

    /// 两个上下文有没有重叠（照 `conflicts`）。
    pub fn conflicts(self, o: Self) -> bool {
        self == Self::Universal || o == Self::Universal || self == o
    }

    /// 绑定的修饰键是 `m`、现在按着 `mods` 时算不算对上（照 `KeyModifier.isActive(IKeyConflictContext)`）：
    /// 不带修饰键的“只在界面里”的按键，按着修饰键时不算。
    pub fn accepts(self, m: KeyModifier, mods: Mods) -> bool {
        if m == KeyModifier::None && !self.conflicts(Self::InGame) { !mods.any() } else { mods.has(m) }
    }
}

/// 一次按键（照 26.3 `KeyEvent`）。`key` 是 26.3 的键码（USB HID 用法码：W 26、K 14、Esc 41）；不认识的键是 -1。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub key: i32,
    pub mods: Mods,
    /// 长按重复出来的。
    pub repeat: bool,
}

impl Default for KeyInput {
    fn default() -> Self {
        Self { key: super::KEY_UNBOUND, mods: Mods::default(), repeat: false }
    }
}

impl KeyInput {
    pub fn new(key: i32, mods: Mods) -> Self {
        Self { key, mods, repeat: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contexts() {
        use KeyConflictContext::*;
        assert!(Universal.conflicts(Gui) && Gui.conflicts(Universal) && Gui.conflicts(Gui) && !Gui.conflicts(InGame));
        assert!(Gui.is_active(true) && !Gui.is_active(false) && !InGame.is_active(true) && InGame.is_active(false));
        let shift = Mods { shift: true, ..Default::default() };
        assert!(Universal.accepts(KeyModifier::None, shift) && InGame.accepts(KeyModifier::None, shift) && !Gui.accepts(KeyModifier::None, shift));
        assert!(Gui.accepts(KeyModifier::Shift, shift) && !Gui.accepts(KeyModifier::Alt, shift));
    }
}
