//! 收到的话、标题和玩家列表（openspec 变更 net-commands，design.md D6、D7）。照 `ClientPacketListener` 的
//! `handleSystemChat`、`setTitleText` 等、`handlePlayerInfoUpdate`。

use game::command::Tr;
use protocol::game::chat::{ClientboundPlayerInfoRemove, ClientboundPlayerInfoUpdate, ClientboundSystemChat};
use protocol::game::hud::{ClientboundClearTitles, ClientboundSetActionBarText, ClientboundSetSubtitleText, ClientboundSetTitleText, ClientboundSetTitlesAnimation};
use protocol::{Component, Received, Uuid};
use sim::commands::TitleCmd;

/// 对标题做什么，文字还没翻译。
#[derive(Clone, Debug, PartialEq)]
pub enum Title {
    Title(Component),
    Subtitle(Component),
    /// 快捷栏上方的一行。
    Overlay(Component),
    Times(i32, i32, i32),
    Clear,
    Reset,
}

impl Title {
    pub fn shown(&self, tr: Tr) -> TitleCmd {
        let text = |c: &Component| {
            let (s, color) = crate::component::line(c, tr);
            (s, (color != game::command::WHITE || c.color().is_some()).then_some(color & 0xFF_FFFF))
        };
        match self {
            Title::Title(c) => {
                let (s, color) = text(c);
                TitleCmd::Title(s, color)
            }
            Title::Subtitle(c) => {
                let (s, color) = text(c);
                TitleCmd::Subtitle(s, color)
            }
            Title::Overlay(c) => {
                let (s, color) = text(c);
                TitleCmd::Actionbar(s, color)
            }
            Title::Times(a, b, c) => TitleCmd::Times(*a, *b, *c),
            Title::Clear => TitleCmd::Clear,
            Title::Reset => TitleCmd::Reset,
        }
    }
}

#[derive(Default)]
pub struct Chat {
    /// 收到还没进聊天栏的，由 `App` 取走。
    pub lines: Vec<Component>,
    /// 收到还没显示的标题，由 `App` 取走。
    pub titles: Vec<Title>,
    /// 在线的人，按进来的先后。
    pub players: Vec<(Uuid, String)>,
    /// 他们的档案，皮肤在里面。
    pub profiles: std::collections::HashMap<Uuid, protocol::GameProfile>,
}

impl Chat {
    /// 是这一类的包就收下。
    pub fn packet(&mut self, p: &Received) -> bool {
        if let Some(p) = p.get::<ClientboundSystemChat>() {
            match p.overlay {
                true => self.titles.push(Title::Overlay(p.content.clone())),
                false => self.lines.push(p.content.clone()),
            }
        } else if let Some(p) = p.get::<ClientboundSetTitleText>() {
            self.titles.push(Title::Title(p.text.clone()));
        } else if let Some(p) = p.get::<ClientboundSetSubtitleText>() {
            self.titles.push(Title::Subtitle(p.text.clone()));
        } else if let Some(p) = p.get::<ClientboundSetActionBarText>() {
            self.titles.push(Title::Overlay(p.text.clone()));
        } else if let Some(p) = p.get::<ClientboundSetTitlesAnimation>() {
            self.titles.push(Title::Times(p.fade_in, p.stay, p.fade_out));
        } else if let Some(p) = p.get::<ClientboundClearTitles>() {
            self.titles.push(if p.reset_times { Title::Reset } else { Title::Clear });
        } else if let Some(p) = p.get::<ClientboundPlayerInfoUpdate>() {
            for profile in p.new_entries().iter().filter_map(|e| e.profile.as_ref()) {
                self.profiles.insert(profile.id, profile.clone());
                if !self.players.iter().any(|p| p.0 == profile.id) {
                    self.players.push((profile.id, profile.name.clone()));
                }
            }
        } else if let Some(p) = p.get::<ClientboundPlayerInfoRemove>() {
            self.players.retain(|o| !p.profile_ids.contains(&o.0));
            self.profiles.retain(|id, _| !p.profile_ids.contains(id));
        } else {
            return false;
        }
        true
    }

    pub fn names(&self) -> Vec<String> {
        self.players.iter().map(|p| p.1.clone()).collect()
    }
}
