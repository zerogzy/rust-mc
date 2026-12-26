//! 世界选项、游戏规则、限制（openspec 变更 world-options）：照 26.3 `WorldOptionsScreen` 的「常规」一段、`InWorldGameRulesScreen`、
//! `RestrictionsScreen`。改动先攒在这里，点"应用更改""完成"才以 [`Cmd`] 交给 main。
//!
//! 「多人游戏」一段见 openspec 变更 open-to-lan。和原版的差别：没有在线好友开放；「昼夜」是本项目自己的设置，放在「常规」下面，照旧马上生效；引擎没有冒险模式和极限模式。

use super::pages::{B, WHITE};
use super::*;
use crate::options::format;
use ::game::world_options::{Values, WorldEdits};
use sim::gamerules::{Difficulty, GameRules, Kind as RuleKind, mode_name};
use sim::player::GameMode;
use std::collections::HashSet;
use std::net::{Ipv4Addr, UdpSocket};

/// 世界选项页上能换值的几项。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WorldOpt {
    DefaultMode,
    PersonalMode,
    AllowCommands,
    Difficulty,
    Lock,
    /// 对局域网开放（openspec 变更 open-to-lan）。
    Lan,
    GuestCommands,
    ForceMode,
}

/// 端口框（`WorldOptionsScreen.{port,portValid,initialPort}`）。
#[derive(Default)]
pub(super) struct PortState {
    /// 要用的端口；框空着时是找好的一个。
    port: u16,
    /// 打开页面时开放着的。
    initial: Option<u16>,
    /// 写错了的话是说明的语言键。
    error: Option<&'static str>,
    /// 打开以后动过一项没有：原版动过才算有没有改动，刚打开总是不能应用。
    touched: bool,
}

/// 找一个现在空着的端口（`HttpUtil.getAvailablePort`）。游戏走 QUIC，所以看的是 UDP。
fn free_port() -> u16 {
    let found = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| s.local_addr());
    found.map_or(crate::multiplayer::connect::DEFAULT_QUIC_PORT, |a| a.port())
}

fn available(port: u16) -> bool {
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok()
}

/// 游戏规则页的一行。
struct Row {
    rule: Rule,
    category: &'static str,
    label: Vec<String>,
    /// 带 § 格式码、折好了行。
    tip: String,
    /// 搜索时找的字：名字、译名、类别名、说明，小写，一样一行。
    hay: String,
}

/// 游戏规则页（`AbstractGameRulesScreen`）。
pub(super) struct Rules {
    from: GameRules,
    want: GameRules,
    pub(super) search: Edit,
    boxes: Vec<(Rule, Edit)>,
    /// 写错了的框（`invalidEntries`）。
    bad: HashSet<Rule>,
    /// 有框写错的时候改了搜索：框重新建过，原来的那个再也改不对，"完成"一直是灰的（原版就这样）。
    stuck: bool,
    /// 第一次摆的时候才填（折行要量字宽）。
    rows: Vec<Row>,
}

impl Rules {
    fn new(rules: &GameRules) -> Self {
        let mut r = Self { from: rules.clone(), want: rules.clone(), search: Edit::new("", 32), boxes: Vec::new(), bad: HashSet::new(), stuck: false, rows: Vec::new() };
        r.fill();
        r
    }

    /// 按现在的值重新建输入框（`RuleList.populateChildren`）。
    pub(super) fn fill(&mut self) {
        self.stuck |= !self.bad.is_empty();
        self.bad.clear();
        let ints = Rule::all().filter(|r| r.def().kind != RuleKind::Bool);
        self.boxes = ints.map(|r| (r, Edit::new(&r.text(self.want.get(r)), 32))).collect();
    }

    pub(super) fn edit(&mut self, r: Rule) -> Option<&mut Edit> {
        self.boxes.iter_mut().find(|b| b.0 == r).map(|b| &mut b.1)
    }

    /// 一条规则的框里的字变了。
    pub(super) fn typed(&mut self, r: Rule) {
        let Some(e) = self.edit(r) else { return };
        let v = r.parse(&e.text());
        e.color = if v.is_some() { 0xFFE0_E0E0 } else { 0xFFFF_0000 };
        match v {
            Some(v) => {
                self.bad.remove(&r);
                self.want.set(r, v);
            }
            None => _ = self.bad.insert(r),
        }
    }

    /// 改了的几条（改回原来的不算）。
    fn changed(&self) -> Vec<(Rule, i32)> {
        Rule::all().filter(|&r| self.want.get(r) != self.from.get(r)).map(|r| (r, self.want.get(r))).collect()
    }

    fn rows(g: &mut Gui) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        for rule in Rule::all() {
            let (d, category) = (rule.def(), rule.category());
            let key = format!("gamerule.minecraft.{}", d.id);
            let name = g.tr(&key);
            let text_key = format!("{key}.description");
            let text = Some(g.tr(&text_key)).filter(|t| *t != text_key);
            let hay = [d.id, &name, &g.tr(&category_key(category)), text.as_deref().unwrap_or("")].join("\n").to_lowercase();
            let mut tip = vec![format!("§e{}", d.id)];
            tip.extend(text.iter().flat_map(|t| g.wrap(t, 150.0)));
            tip.push(format!("§7{}", format(&g.tr("editGamerule.default"), &[&rule.text(d.default)])));
            rows.push(Row { rule, category, label: g.wrap(&name, 170.0), tip: tip.join("\n"), hay });
        }
        rows.sort_by_key(|r| (r.category, r.rule.def().id));
        rows
    }
}

fn category_key(c: &str) -> String {
    format!("gamerule.category.minecraft.{c}")
}

/// 下一个值；`back` 是上一个（`CycleButton.cycleValue`）。
fn step<T: Copy + PartialEq>(all: &[T], v: T, back: bool) -> T {
    let n = all.len();
    let i = all.iter().position(|x| *x == v).unwrap_or(0);
    all[(i + if back { n - 1 } else { 1 }) % n]
}

impl Menu {
    /// 打开世界选项：记下现在的值。
    pub(super) fn open_world_options(&mut self) {
        self.edits = self.world.as_ref().map(|w| WorldEdits { from: w.into(), want: w.into() });
        let initial = self.edits.and_then(|e| e.from.lan);
        self.port_state = PortState { port: initial.unwrap_or_else(free_port), initial, error: None, touched: false };
        self.port = Edit::new(&initial.map(|p| p.to_string()).unwrap_or_default(), 32);
        self.update_guest_options();
    }

    /// 局域网开关、允许命令变了，来客的两项跟着变（`updateGuestCommandAccessButton`、`updateForceGameModeButton`）。
    fn update_guest_options(&mut self) {
        let Some(WorldEdits { from, want }) = &mut self.edits else { return };
        want.guest_commands = want.lan.is_some() && want.allow_commands && from.guest_commands;
        self.update_force_mode();
    }

    fn update_force_mode(&mut self) {
        let Some(WorldEdits { from, want }) = &mut self.edits else { return };
        want.force_mode = want.lan.is_none() || !want.guest_commands && from.force_mode;
    }

    /// 端口框里的字变了（`tryParsePort`、`setPortError`）。
    pub(super) fn port_typed(&mut self) {
        let text = self.port.text();
        let s = &mut self.port_state;
        s.touched = true;
        s.error = match text.parse::<i32>() {
            _ if text.trim().is_empty() => {
                s.port = free_port();
                None
            }
            Ok(p) => match u16::try_from(p).ok().filter(|p| *p >= 1024) {
                None => Some("lanServer.port.invalid"),
                Some(p) if s.initial != Some(p) && !available(p) => Some("lanServer.port.unavailable"),
                Some(p) => {
                    s.port = p;
                    None
                }
            },
            Err(_) => {
                s.port = free_port();
                Some("lanServer.port.invalid")
            }
        };
        self.port.color = if s.error.is_some() { 0xFFDF_5050 } else { 0xFFE0_E0E0 };
        if let Some(lan) = self.edits.as_mut().and_then(|e| e.want.lan.as_mut()) {
            *lan = s.port;
        }
    }

    /// 能不能点"应用更改"（`hasChanges`）。
    fn world_changed(&self) -> bool {
        self.port_state.touched && self.edits.is_some_and(|e| e.want != e.from && (e.want.lan.is_none() || self.port_state.error.is_none()))
    }

    pub(super) fn open_rules(&mut self) {
        self.rules = self.world.as_ref().map(|w| Rules::new(&w.rules));
        self.focus = Some(Do::Field(Field::RuleSearch));
    }

    /// 换一项的值。
    pub(super) fn world_opt(&mut self, o: WorldOpt, back: bool) {
        const MODES: [GameMode; 3] = [GameMode::Survival, GameMode::Creative, GameMode::Spectator];
        let Some(WorldEdits { from, want }) = &mut self.edits else { return };
        self.port_state.touched = true;
        match o {
            WorldOpt::DefaultMode => want.default_mode = step(&MODES, want.default_mode, back),
            WorldOpt::PersonalMode => want.personal_mode = step(&MODES, want.personal_mode, back),
            WorldOpt::Difficulty => want.difficulty = step(&Difficulty::ALL, want.difficulty, back),
            WorldOpt::Lock => want.locked = !want.locked,
            WorldOpt::AllowCommands => {
                want.allow_commands = !want.allow_commands;
                if !want.allow_commands {
                    want.default_mode = from.default_mode;
                    want.personal_mode = from.default_mode;
                }
                self.update_guest_options();
            }
            WorldOpt::Lan => {
                want.lan = if want.lan.is_some() { None } else { Some(self.port_state.port) };
                // `updatePortControlsState`：关着是空的，打开时是原来开放的那个
                let text = self.port_state.initial.filter(|_| want.lan.is_some()).map(|p| p.to_string()).unwrap_or_default();
                if self.port.text() != text {
                    self.port = Edit::new(&text, 32);
                    self.port_typed();
                }
                self.update_guest_options();
            }
            WorldOpt::GuestCommands => {
                want.guest_commands = !want.guest_commands;
                self.update_force_mode();
            }
            WorldOpt::ForceMode => want.force_mode = !want.force_mode,
        }
    }

    /// "应用更改"：改了锁要先问。
    pub(super) fn world_apply(&mut self) {
        let Some(e) = self.edits else { return };
        if e.want.locked != e.from.locked {
            // 弹窗盖在这一页上，下面的照样滚在原来的地方
            self.pages.push((Page::LockDifficulty, self.scroll()));
            self.focus = None;
        } else {
            self.world_done();
        }
    }

    /// 应用，回暂停菜单。
    pub(super) fn world_done(&mut self) {
        self.cmds.extend(self.edits.take().map(Cmd::World));
        while matches!(self.page(), Page::LockDifficulty | Page::World) {
            self.pages.pop();
        }
        self.focus = None;
    }

    pub(super) fn toggle_rule(&mut self, r: Rule) {
        if let Some(p) = &mut self.rules {
            let v = p.want.on(r);
            p.want.set(r, !v as i32);
        }
    }

    /// 有没有没交的规则改动。
    pub(super) fn rules_changed(&self) -> bool {
        self.rules.as_ref().is_some_and(|r| !r.changed().is_empty())
    }

    /// 离开规则页；`send` 是把改了的交给世界。
    pub(super) fn rules_done(&mut self, send: bool) {
        let changed = self.rules.take().map(|r| r.changed()).unwrap_or_default();
        if send && !changed.is_empty() {
            self.cmds.push(Cmd::GameRules(changed));
        }
        while matches!(self.page(), Page::DiscardRules | Page::GameRules) {
            self.pages.pop();
        }
        self.focus = None;
    }

    /// 摆之前要量字宽的先算好：规则页的每一行，锁难度弹窗的标题和问题。
    pub(super) fn world_prepare(&mut self, g: &mut Gui) -> (Vec<String>, Vec<String>) {
        if let Some(r) = &mut self.rules
            && r.rows.is_empty()
        {
            r.rows = Rules::rows(g);
        }
        match (self.page(), self.edits) {
            (Page::LockDifficulty, Some(e)) => {
                let ask = format(&g.tr("difficulty.lock.question"), &[&g.tr(e.want.difficulty.key())]);
                (g.wrap(&g.tr("difficulty.lock.title"), 214.0), g.wrap(&ask, 214.0))
            }
            _ => Default::default(),
        }
    }

    /// 世界选项页（`WorldOptionsScreen.generalOptions`）。
    pub(super) fn world_page(&self, b: &mut B) {
        let (tr, cx) = (b.tr, (b.w / 2.0).floor());
        b.text(tr("options.worldOptions.title"), cx, 12.0, WHITE, Align::Center);
        let y = b.h - 27.0;
        b.button(Do::WorldApply, "menu.multiplayerOptions.applyChanges", cx - 154.0, y, 150.0).active = self.world_changed();
        b.button(Do::Back, "gui.cancel", cx + 4.0, y, 150.0);
        b.begin_list(33.0, 33.0, 316.0, 10.0);
        if let Some(l) = &mut b.list {
            l.plain = true;
        }
        let mut y = 41.0;
        if let (Some(WorldEdits { want, .. }), Some(now)) = (self.edits, &self.world) {
            let named = |k: &str, v: &str| format(&tr("options.generic_value"), &[&tr(k), &tr(v)]);
            b.add(Do::None, Kind::Header, tr("options.worldOptions.general.title"), cx, y, 0.0, 9.0);
            y += 13.0;
            for (o, k, m) in [(WorldOpt::DefaultMode, "options.worldOptions.game_mode", want.default_mode), (WorldOpt::PersonalMode, "options.worldOptions.personal_game_mode", want.personal_mode)] {
                let t = named(k, &format!("selectWorld.gameMode.{}", mode_name(m)));
                let wd = b.add(Do::WorldOpt(o), Kind::Button, t, cx - 154.0, y, 308.0, 20.0);
                wd.active = want.allow_commands;
                wd.tip = Some(if want.allow_commands { tr(&format!("{k}.tooltip")) } else { tr("options.worldOptions.game_mode.disabled.operator.tooltip") });
                y += 24.0;
            }
            let t = named("selectWorld.allowCommands", if want.allow_commands { "options.on" } else { "options.off" });
            b.add(Do::WorldOpt(WorldOpt::AllowCommands), Kind::Button, t, cx - 154.0, y, 150.0, 20.0).tip = Some(tr("options.worldOptions.allow_commands.tooltip"));
            let wd = b.add(Do::WorldOpt(WorldOpt::Difficulty), Kind::Button, named("options.difficulty", want.difficulty.key()), cx + 4.0, y, 130.0, 20.0);
            wd.active = !now.difficulty_locked;
            wd.tip = now.difficulty_locked.then(|| tr("options.worldOptions.difficulty.disabled.locked.tooltip"));
            b.add(Do::WorldOpt(WorldOpt::Lock), Kind::Lock(want.locked), String::new(), cx + 134.0, y, 20.0, 20.0).active = !now.difficulty_locked;
            y += 24.0;
            let wd = b.button(Do::Open(Page::GameRules), "editGamerule.inGame.button", cx - 154.0, y, 150.0);
            wd.active = now.gamemaster;
            wd.tip = (!now.gamemaster).then(|| tr("editGamerule.inGame.disabled.tooltip"));
            b.button(Do::Open(Page::Restrictions), "restrictions_screen.button", cx + 4.0, y, 150.0);
            y += 20.0 + 24.0;
            y = self.lan_options(b, want, cx, y);
        }
        b.add(Do::None, Kind::Header, "昼夜".into(), cx, y, 0.0, 9.0);
        y += 13.0;
        b.opt(Opt::DaySpeed(0), cx - 154.0, y, 150.0);
        b.opt(Opt::DaySpeed(1), cx + 4.0, y, 150.0);
        b.end_list(y + 20.0 + 6.0);
    }

    /// 「多人游戏」一段（`WorldOptionsScreen.multiplayerOptions`）；返回下一段从哪起。
    fn lan_options(&self, b: &mut B, want: Values, cx: f32, mut y: f32) -> f32 {
        let tr = b.tr;
        let on = want.lan.is_some();
        let switch = |k: &str, v: bool| format(&tr("options.generic_value"), &[&tr(k), &tr(if v { "options.on" } else { "options.off" })]);
        b.add(Do::None, Kind::Header, tr("options.worldOptions.multiplayer.title"), cx, y, 0.0, 9.0);
        y += 13.0;
        let wd = b.add(Do::WorldOpt(WorldOpt::Lan), Kind::Button, switch("menu.multiplayerOptions.lan", on), cx - 154.0, y, 150.0, 20.0);
        wd.tip = Some(tr(if on { "menu.multiplayerOptions.network.lan.tooltip" } else { "menu.multiplayerOptions.network.off.tooltip" }));
        let s = &self.port_state;
        let hint = if on { s.port.to_string() } else { tr("lanServer.port") };
        let wd = b.add(Do::Field(Field::Port), Kind::Edit(Field::Port), hint, cx + 4.0, y, 150.0, 20.0);
        (wd.active, wd.tip) = (on, Some(s.error.map_or_else(|| tr("lanServer.port"), |e| format(&tr(e), &["1024", "65535"]))));
        y += 24.0;
        let k = "options.worldOptions.guest.command_access";
        let wd = b.add(Do::WorldOpt(WorldOpt::GuestCommands), Kind::Button, switch(k, want.guest_commands), cx - 154.0, y, 150.0, 20.0);
        wd.active = on && want.allow_commands;
        wd.tip = Some(tr(&match (on, want.allow_commands) {
            (false, _) => format!("{k}.disabled.scope.tooltip"),
            (true, false) => format!("{k}.disabled.commands.tooltip"),
            (true, true) => format!("{k}.tooltip"),
        }));
        let k = "options.worldOptions.guest.force_game_mode";
        let wd = b.add(Do::WorldOpt(WorldOpt::ForceMode), Kind::Button, switch(k, want.force_mode), cx + 4.0, y, 150.0, 20.0);
        wd.active = on && !want.guest_commands;
        wd.tip = Some(tr(&match (on, want.guest_commands, want.force_mode) {
            (false, ..) => format!("{k}.off.scope.tooltip"),
            (true, true, _) => format!("{k}.off.commands.tooltip"),
            (true, false, true) => format!("{k}.on.tooltip"),
            (true, false, false) => format!("{k}.off.tooltip"),
        }));
        y + 20.0 + 24.0
    }

    /// 锁难度的弹窗（`PopupScreen`，宽 250）；返回底板的位置。
    pub(super) fn lock_popup(&self, b: &mut B, title: Vec<String>, ask: Vec<String>) -> [f32; 4] {
        let height = title.len() as f32 * 9.0 + 12.0 + ask.len() as f32 * 9.0 + 12.0 + 20.0;
        let (cx, x, top) = ((b.w / 2.0).floor(), ((b.w - 214.0) / 2.0).floor(), ((b.h - height) / 2.0).floor());
        let mut y = top;
        for l in title {
            b.text(format!("§l{l}"), cx, y, WHITE, Align::Center);
            y += 9.0;
        }
        y += 12.0;
        for l in ask {
            b.text(l, cx, y, WHITE, Align::Center);
            y += 9.0;
        }
        y += 12.0;
        b.button(Do::LockYes, "gui.yes", x, y, 104.0);
        b.button(Do::Back, "gui.no", x + 110.0, y, 104.0);
        [x - 18.0, top - 18.0, 214.0 + 36.0, height + 36.0]
    }

    /// 游戏规则页。
    pub(super) fn rules_page(&self, b: &mut B) {
        let Some(r) = &self.rules else { return };
        let (tr, cx) = (b.tr, (b.w / 2.0).floor());
        b.text(tr("editGamerule.title"), cx, 4.0, WHITE, Align::Center);
        b.add(Do::Field(Field::RuleSearch), Kind::Edit(Field::RuleSearch), tr("gui.game_rule.search"), cx - 100.0, 17.0, 200.0, 15.0);
        let y = b.h - 27.0;
        b.button(Do::RulesDone, "gui.done", cx - 154.0, y, 150.0).active = r.bad.is_empty() && !r.stuck;
        b.button(Do::Back, "gui.cancel", cx + 4.0, y, 150.0);
        b.begin_list(36.0, 33.0, 220.0, 12.0);
        let mut y = 38.0;
        let mut last = "";
        let find = r.search.text().to_lowercase();
        for row in r.rows.iter().filter(|row| row.hay.contains(&find)) {
            if row.category != last {
                last = row.category;
                b.text(format!("§e§l§n{}", tr(&category_key(last))), cx, y + 8.0, WHITE, Align::Center);
                y += 24.0;
            }
            let tip = Some(row.tip.clone());
            let id = row.rule;
            if row.rule.def().kind == RuleKind::Bool {
                let v = tr(if r.want.on(row.rule) { "options.on" } else { "options.off" });
                b.add(Do::Rule(id), Kind::Button, v, cx + 63.0, y + 2.0, 44.0, 20.0).tip = tip.clone();
            } else {
                b.add(Do::Field(Field::Rule(id)), Kind::Edit(Field::Rule(id)), String::new(), cx + 63.0, y + 2.0, 44.0, 20.0).tip = tip.clone();
            }
            match &row.label[..] {
                [one] => b.text(one.clone(), cx - 108.0, y + 7.0, WHITE, Align::Left),
                [one, two, ..] => {
                    b.text(one.clone(), cx - 108.0, y + 2.0, WHITE, Align::Left);
                    b.text(two.clone(), cx - 108.0, y + 12.0, WHITE, Align::Left);
                }
                [] => {}
            }
            // 整行都有提示
            let wd = b.add(Do::None, Kind::Row, String::new(), cx - 110.0, y, 220.0, 24.0);
            (wd.active, wd.tip) = (false, tip);
            y += 24.0;
        }
        b.end_list(y);
    }

    /// 限制页（`RestrictionsScreen`）：单人游戏里没有限制。
    pub(super) fn restrictions_page(&self, b: &mut B) {
        b.frame("restrictions_screen.title");
        let mut y = 67.0;
        for k in ["send_messages", "send_commands", "receive_system_messages", "receive_player_messages"] {
            let t = (b.tr)(&format!("restrictions_screen.permission.{k}.allowed"));
            b.text(t, (b.w / 2.0).floor(), y, 0xFF55_FF55, Align::Center);
            y += 9.0;
        }
    }
}
