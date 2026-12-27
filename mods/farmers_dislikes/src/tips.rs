//! 屏幕下方的提示。原模组头一次遇到的事发到聊天栏、别的显示在快捷栏上方；这里都显示在快捷栏上方。

use modapi::command::Text;
use modapi::{AttachKey, AttachmentType, Cmd, Holder, Registrar};
use std::sync::OnceLock;

static TOLD: OnceLock<AttachKey<Vec<String>>> = OnceLock::new();

pub fn register(r: &mut Registrar) {
    let _ = TOLD.set(r.attachment("told", AttachmentType::builder(Vec::<String>::new).serialize().copy_on_death().build()));
}

/// 告诉玩家一句。
pub fn say(key: &'static str, args: &[&str]) -> Cmd {
    Cmd::Overlay(Text::translatable(key, args))
}

/// 参数本身也要翻译的一句。
pub fn say_with(key: &'static str, args: Vec<Text>) -> Cmd {
    Cmd::Overlay(Text::TranslatableWith { key: key.into(), args })
}

/// 每个玩家只说一次的。
pub fn first(key: &'static str) -> Cmd {
    Cmd::edit(move |cx| {
        let Some(&k) = TOLD.get() else { return };
        let mut told = cx.player.attachments.get(k).cloned().unwrap_or_default();
        if told.iter().any(|t| t == key) {
            return;
        }
        told.push(key.into());
        cx.cmds.push(Cmd::set_data(Holder::Player, k, told));
        cx.cmds.push(say(key, &[]));
    })
}
