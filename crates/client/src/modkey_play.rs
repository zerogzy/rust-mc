//! 截图视图：走真实输入按一个模组的按键（openspec 变更 parcool-mod）。
//!
//! `--ui-test modkey:<按键名>[:<先按住的动作>[:<按了几刻以后截>]]`，如 `modkey:key.parcool.Dodge:left:4`；动作是
//! `forward`、`left`、`back`、`right`、`sneak`、`none`（默认）。从背后看；没装这个模组时报错退出。
//! 刻数从按下去算起：加载慢的时候世界已经走了几百刻。

use crate::App;
use crate::camera::CameraType;
use crate::options::Act;

impl App {
    /// `modkey:` 后面那几段：按键名、先按住的动作、按了几刻以后截。
    fn modkey_args(&self) -> Option<(&str, Option<Act>, u64)> {
        let mut parts = self.args.ui_test.as_deref()?.strip_prefix("modkey:")?.split(':');
        let name = parts.next().unwrap_or_default();
        let hold = match parts.next() {
            Some("forward") => Some(Act::Forward),
            Some("left") => Some(Act::Left),
            Some("back") => Some(Act::Back),
            Some("right") => Some(Act::Right),
            Some("sneak") => Some(Act::Sneak),
            _ => None,
        };
        Some((name, hold, parts.next().and_then(|n| n.parse().ok()).unwrap_or(5)))
    }

    /// 第几刻截图；还没按下去时永远不截。不是这个视图时是 None。
    pub(crate) fn modkey_shot(&self) -> Option<u64> {
        let (_, _, wait) = self.modkey_args()?;
        Some(self.modkey_at.map_or(u64::MAX, |t| t + wait))
    }

    pub(crate) fn modkey_play(&mut self) {
        if self.load_done.is_none() || self.modkey_at.is_some() {
            return;
        }
        let Some((name, hold, _)) = self.modkey_args() else { return };
        let key = modapi::client::ClientContent::of(&self.camera.game.lv.hooks).keys().iter().find(|k| k.name() == name).map(|k| crate::modkeys::bind_of(&self.options, k));
        let Some(key) = key else { panic!("没有模组登记按键 {name}，--mods 里写上那个模组") };
        if self.camera.camera_type == CameraType::FirstPerson {
            self.camera.cycle_camera();
        }
        // 玩家落了地、镜头和界面都定下来再按
        if self.camera.game.ticks < 40 {
            return;
        }
        self.modkey_at = Some(self.camera.game.ticks);
        for b in hold.map(|a| self.options.bind(a)).into_iter().chain([key]) {
            self.bind_event(b, true, false);
        }
    }
}
