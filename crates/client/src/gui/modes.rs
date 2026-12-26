//! 切模式的界面（原版 GameModeSwitcherScreen）：按住 F3 按 F4 打开，再按 F4 选下一个，松开 F3 切过去。
//! 引擎没有冒险模式，所以只有三格。

use super::Gui;
use super::canvas::Canvas;
use sim::hooks::command::PermissionLevel;
use sim::player::{GameMode, Player};

/// 图标的次序也是按 F4 往下选的次序：(模式, 名字, 图标)。
const ICONS: [(GameMode, &str, &str); 3] = [
    (GameMode::Creative, "gameMode.creative", "grass_block"),
    (GameMode::Survival, "gameMode.survival", "iron_sword"),
    (GameMode::Spectator, "gameMode.spectator", "ender_eye"),
];
/// 一格 26，隔 5。
const STEP: f32 = 31.0;

pub struct Modes {
    at: usize,
    /// 打开（或者上次按 F4）时鼠标在哪：没动过就不算指着。
    first: Option<(i32, i32)>,
}

impl Modes {
    /// 打开；没有 `gamemode` 命令的权限时返回 None。
    pub fn open(p: &Player, level: PermissionLevel) -> Option<Self> {
        (level >= PermissionLevel::Gamemasters).then(|| Self::new(p.mode, p.previous_mode))
    }

    /// 先选上一个模式；没换过的话，创造选生存，别的选创造。
    pub fn new(now: GameMode, previous: Option<GameMode>) -> Self {
        let to = previous.unwrap_or(if now == GameMode::Creative { GameMode::Survival } else { GameMode::Creative });
        Self { at: ICONS.iter().position(|i| i.0 == to).unwrap(), first: None }
    }

    pub fn selected(&self) -> GameMode {
        ICONS[self.at].0
    }

    pub fn next(&mut self) {
        self.at = (self.at + 1) % ICONS.len();
        self.first = None;
    }

    /// 第 i 格的左上角。
    fn slot((w, h): (f32, f32), i: usize) -> (f32, f32) {
        let all = ICONS.len() as f32 * STEP - 5.0;
        ((w / 2.0).floor() - (all / 2.0).floor() + i as f32 * STEP, (h / 2.0).floor() - 31.0)
    }

    /// 鼠标动过以后指着哪格就选哪格。
    fn hover(&mut self, size: (f32, f32), mouse: (f32, f32)) {
        let at = (mouse.0.floor() as i32, mouse.1.floor() as i32);
        if *self.first.get_or_insert(at) == at {
            return;
        }
        let over = |i: &usize| {
            let (x, y) = Self::slot(size, *i);
            (x..x + 26.0).contains(&mouse.0) && (y..y + 26.0).contains(&mouse.1)
        };
        self.at = (0..ICONS.len()).find(over).unwrap_or(self.at);
    }

    /// `key` = 切模式那个键的名字（写在下面的提示里）。
    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, key: &str) {
        self.hover(g.size, g.mouse);
        let (cx, cy) = ((g.size.0 / 2.0).floor(), (g.size.1 / 2.0).floor());
        if let Some(r) = g.tex("gui/container/gamemode_switcher") {
            cv.blit_sub(r, cx - 62.0, cy - 58.0, 125.0, 75.0, 0.0, 0.0, 125.0, 75.0, 0xFFFF_FFFF);
        }
        let mut center = |g: &mut Gui, s: &str, y: f32| {
            let w = g.font.width_fmt(s, &mut g.atlas, false);
            g.font.draw_fmt(cv, &mut g.atlas, s, cx - (w / 2.0).floor(), y, 0xFFFF_FFFF, true, false);
        };
        let name = g.tr(ICONS[self.at].1);
        center(g, &name, cy - 51.0);
        let tip = g.tr("debug.gamemodes.select_next").replace("%s", &format!("§b{key}§r"));
        center(g, &tip, cy + 5.0);
        for (i, (_, _, icon)) in ICONS.iter().enumerate() {
            let (x, y) = Self::slot(g.size, i);
            if let Some(r) = g.sprite("gamemode_switcher/slot") {
                cv.blit(r, x, y, 26.0, 26.0);
            }
            if i == self.at
                && let Some(r) = g.sprite("gamemode_switcher/selection")
            {
                cv.blit(r, x, y, 26.0, 26.0);
            }
            match sim::item::Stack::named(icon, 1) {
                Some(s) => g.item(cv, s, x + 5.0, y + 5.0, 0.0),
                // 末影之眼不在游戏里，直接画它的贴图
                None => {
                    if let Some(r) = g.tex(&format!("item/{icon}")) {
                        cv.blit(r, x + 5.0, y + 5.0, 16.0, 16.0);
                    }
                }
            }
        }
    }
}

/// `gamemode` 命令里的写法。
pub fn word(m: GameMode) -> &'static str {
    match m {
        GameMode::Survival => "survival",
        GameMode::Creative => "creative",
        GameMode::Spectator => "spectator",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GameMode::*;

    #[test]
    fn starts_from_the_previous_mode() {
        assert_eq!(Modes::new(Creative, None).selected(), Survival);
        assert_eq!(Modes::new(Survival, None).selected(), Creative);
        assert_eq!(Modes::new(Spectator, None).selected(), Creative);
        assert_eq!(Modes::new(Creative, Some(Spectator)).selected(), Spectator);
    }

    /// 换过模式以后先选中换之前的；不允许作弊的世界打不开。
    #[test]
    fn opens_with_permission_only() {
        let mut p = Player::new(glam::DVec3::ZERO, Spectator);
        p.set_mode(Creative);
        p.set_mode(Creative);
        let open = |allow| {
            let mut g = game::Game::new(glam::DVec3::ZERO, Creative);
            g.allow_commands = allow;
            Modes::open(&p, g.command_level()).map(|m| m.selected())
        };
        assert_eq!(open(true), Some(Spectator));
        assert_eq!(open(false), None);
    }

    #[test]
    fn f4_goes_around() {
        let mut m = Modes::new(Survival, None);
        let mut seen = vec![m.selected()];
        for _ in 0..3 {
            m.next();
            seen.push(m.selected());
        }
        assert_eq!(seen, [Creative, Survival, Spectator, Creative]);
    }

    #[test]
    fn mouse_selects_only_after_it_moved() {
        let size = (400.0, 240.0);
        let at = |i| {
            let (x, y) = Modes::slot(size, i);
            (x + 13.0, y + 13.0)
        };
        let mut m = Modes::new(Survival, None);
        m.hover(size, at(2));
        assert_eq!(m.selected(), Creative, "打开时鼠标就在那里，不算指着");
        m.hover(size, at(1));
        assert_eq!(m.selected(), Survival);
        m.hover(size, (0.0, 0.0));
        assert_eq!(m.selected(), Survival, "移开以后还是刚才那格");
        m.next();
        m.hover(size, at(1));
        assert_eq!(m.selected(), Spectator, "按 F4 以后鼠标要再动才算");
    }
}
