//! 每个页面摆什么、摆在哪（坐标照原版各 Screen 类，见 reference/原版源码-26.3/net/minecraft/client/gui/screens）。

use super::*;
use account::Status;

use super::servers::{ROW, row_left, valid};
use crate::multiplayer::Link;

use crate::options::{CAPE, MODEL_PARTS, Opt, SOUND_CATEGORIES, bind_name, format};

/// 往页面上摆控件。
pub(super) struct B<'a> {
    pub(super) w: f32,
    pub(super) h: f32,
    out: Vec<Widget>,
    pub(super) list: Option<List>,
    pub(super) tr: &'a dyn Fn(&str) -> String,
    o: &'a Options,
}

pub(super) const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFA0_A0A0;

impl B<'_> {
    pub(super) fn add(&mut self, id: Do, kind: Kind, label: String, x: f32, y: f32, w: f32, h: f32) -> &mut Widget {
        self.out.push(Widget { id, kind, label, lines: Vec::new(), r: [x.floor(), y.floor(), w, h], active: true, tip: None, list: self.list.is_some(), value: 0.0, aux: String::new(), ink: None });
        self.out.last_mut().unwrap()
    }

    /// 按钮，文字是语言键。
    pub(super) fn button(&mut self, id: Do, key: &str, x: f32, y: f32, w: f32) -> &mut Widget {
        let t = (self.tr)(key);
        self.add(id, Kind::Button, t, x, y, w, 20.0)
    }

    fn icon(&mut self, sprite: &'static str, id: Do, tip: &str, x: f32, y: f32) -> &mut Widget {
        let t = (self.tr)(tip);
        let w = self.add(id, Kind::Icon(sprite), String::new(), x, y, 20.0, 20.0);
        w.tip = Some(t);
        w
    }

    pub(super) fn opt(&mut self, o: Opt, x: f32, y: f32, w: f32) {
        let (label, tip) = (self.o.label(o, self.tr), self.o.tooltip(o).map(self.tr));
        let kind = if self.o.slider(o).is_some() { Kind::Slider(o) } else { Kind::Button };
        let value = self.o.slider(o).unwrap_or(0.0);
        let wd = self.add(Do::Opt(o), kind, label, x, y, w, 20.0);
        (wd.tip, wd.value) = (tip, value);
    }

    /// 一行字；x 按 align 是左边或中心。
    pub(super) fn text(&mut self, s: String, x: f32, y: f32, color: u32, align: Align) {
        self.add(Do::None, Kind::Text(color, align), s, x, y, 0.0, 9.0);
    }

    /// 页眉标题 + 页脚“完成”。
    pub(super) fn frame(&mut self, title: &str) {
        let t = (self.tr)(title);
        self.text(t, self.w / 2.0, 12.0, WHITE, Align::Center);
        self.button(Do::Back, "gui.done", self.w / 2.0 - 100.0, self.h - 27.0, 200.0);
    }

    pub(super) fn begin_list(&mut self, top: f32, bottom: f32, row_width: f32, rate: f32) {
        self.list = Some(List { y0: top, y1: self.h - bottom, right: (self.w / 2.0 + row_width / 2.0).floor(), content: 0.0, rate, plain: false });
    }

    /// 选项列表（OptionsList）：一项占一半宽，Big 占整行，Header 是小标题。
    fn options(&mut self, rows: &[Row]) {
        self.begin_list(33.0, 33.0, 310.0, 12.5);
        let cx = (self.w / 2.0).floor();
        let mut y = 35.0;
        for (i, r) in rows.iter().enumerate() {
            match *r {
                Row::Header(k) => {
                    let pad = if i == 0 { 0.0 } else { 18.0 };
                    let t = (self.tr)(k);
                    self.add(Do::None, Kind::Header, t, cx, y + pad + 2.0, 0.0, 9.0);
                    y += pad + 18.0;
                }
                Row::Big(o) => {
                    self.opt(o, cx - 155.0, y + 2.0, 310.0);
                    y += 25.0;
                }
                Row::Small(list) => {
                    for (k, o) in list.iter().enumerate() {
                        self.opt(*o, if k % 2 == 0 { cx - 155.0 } else { cx + 5.0 }, y + 2.0 + (k / 2) as f32 * 25.0, 150.0);
                    }
                    y += list.len().div_ceil(2) as f32 * 25.0;
                }
                Row::Pack(ready) => {
                    // 「光影包」让出右边一块给「选项」（shaderpack-options 的 design.md D4）
                    self.opt(Opt::ShaderPack, cx - 155.0, y + 2.0, 232.0);
                    let b = self.add(Do::Open(Page::PackOptions), Kind::Button, "选项…".into(), cx + 82.0, y + 2.0, 73.0, 20.0);
                    (b.active, b.tip) = (ready.is_ok(), ready.err().map(str::to_string));
                    y += 25.0;
                }
                Row::Buttons(list) => {
                    for (k, &(id, key, active)) in list.iter().enumerate() {
                        let w = if list.len() == 1 { 310.0 } else { 150.0 };
                        self.button(id, key, if k == 0 { cx - 155.0 } else { cx + 5.0 }, y + 2.0, w).active = active;
                    }
                    y += 25.0;
                }
            }
        }
        self.end_list(y);
    }

    /// 列表内容到 y 为止。
    pub(super) fn end_list(&mut self, y: f32) {
        if let Some(l) = &mut self.list {
            l.content = y - l.y0 - 2.0 + 4.0;
        }
    }
}

enum Row<'a> {
    Header(&'static str),
    Big(Opt),
    Small(&'a [Opt]),
    Buttons(&'a [(Do, &'static str, bool)]),
    /// 「光影包」和旁边的「选项」；不能点时是原因。
    Pack(Result<(), &'static str>),
}

/// 光影包的「选项」现在能不能点。
fn pack_ready(o: &Options) -> Result<(), &'static str> {
    match (crate::shaderpacks::current(), &o.shader_pack) {
        (Some(p), _) if p.options.defs.is_empty() => Err("这个光影包没有选项。"),
        (Some(_), _) => Ok(()),
        (None, Some(_)) => Err("光影包还没读好。"),
        (None, None) => Err("先选一个光影包。"),
    }
}

impl Menu {
    /// 摆好当前页面的所有控件（每次处理输入、每帧画之前都重摆一次，所以改了什么马上就对）。
    pub(super) fn layout(&mut self, g: &mut Gui, o: &Options) {
        let (w, h) = g.size;
        let server_tip = self.server_tip(g, w);
        self.follow_link(g, o);
        self.poll_pack_files();
        let page = self.page();
        if let Some((out, list)) = self.dialog_layout(g) {
            (self.widgets, self.list, self.popup, self.under) = (out, list, None, 0);
            self.clamp_scroll();
            return;
        }
        // 确认 / 提示页的正文（折行要量字宽，先算好）
        let (body_title, body) = match page {
            Page::Delete => {
                let name = self.selected.and_then(|i| self.worlds.get(i)).map_or("", |w| w.name.as_str());
                (g.tr("selectWorld.deleteQuestion"), format(&g.tr("selectWorld.deleteWarning"), &[name]))
            }
            Page::Message | Page::Confirm => self.message.clone(),
            Page::DeleteServer => {
                let servers = g.multiplayer.as_ref().map_or(&[][..], |mp| mp.list.servers());
                let name = self.server.and_then(|i| servers.get(i)).map_or("", |s| s.name.as_str());
                (g.tr("selectServer.deleteQuestion"), format(&g.tr("selectServer.deleteWarning"), &[name]))
            }
            Page::Disconnected => match g.multiplayer.as_ref().map(|mp| &mp.link) {
                Some(Link::Failed(f)) => (g.tr(f.title), crate::multiplayer::text(&f.reason, &|k| g.tr(k))),
                _ => Default::default(),
            },
            Page::DiscardRules => (g.tr("editGamerule.inGame.discardChanges.title"), g.tr("editGamerule.inGame.discardChanges.message")),
            _ => Default::default(),
        };
        let (lock_title, lock_ask) = self.world_prepare(g);
        let (mut popup, mut under) = (None, 0);
        if page == Page::ResourcePacks
            && let Some(c) = self.choosing.as_mut()
        {
            c.resize((w, h));
            c.search = self.pack_search.text();
        }
        let body = if body.is_empty() { Vec::new() } else { g.wrap(&body, w - 50.0) };
        // 登录页：红字，和两个按钮能不能点
        let (mut notes, mut ready, mut site) = (Vec::new(), false, false);
        if page == Page::Account {
            if g.login.as_ref().is_some_and(|l| l.account().is_some()) {
                self.password = Edit::secret(PASSWORD_MAX);
            }
            ready = [&self.address, &self.email, &self.password].iter().all(|e| !e.text().trim().is_empty());
            site = self.account_site(g).is_some();
            let mut say = Vec::new();
            if account::Api::at_root(&self.address.text()).is_ok_and(|a| a.is_insecure()) {
                let warn = if o.language.starts_with("zh") { "这个地址不加密，密码会明文发出去" } else { "This address is not encrypted: your password will be sent in plain text" };
                say.push((warn.to_owned(), 0xFFFF_AA00));
            }
            if let Some(p) = g.login.as_ref().and_then(|l| l.problem.as_ref()) {
                say.push((p.to_string(), 0xFFFF_5555));
            }
            for (s, color) in say {
                notes.extend(g.wrap(&s, w - 50.0).into_iter().map(|l| (l, color)));
            }
        }
        let g_ref: &Gui = g;
        let tr = |k: &str| g_ref.tr(k);
        // 原版没有的文字
        let both = |zh: &'static str, en: &'static str| if o.language.starts_with("zh") { zh } else { en };
        let mut b = B { w, h, out: Vec::new(), list: None, tr: &tr, o };
        let cx = (w / 2.0).floor();
                match page {
            Page::Title => {
                let y = (h / 4.0).floor() + 48.0;
                b.button(Do::Open(Page::Worlds), "menu.singleplayer", cx - 100.0, y, 200.0);
                b.button(Do::Open(Page::Servers), "menu.multiplayer", cx - 100.0, y + 24.0, 200.0).active = g_ref.multiplayer.is_some();
                b.button(Do::None, "options.online.title", cx - 100.0, y + 48.0, 200.0).active = false;
                let iy = y + 72.0;
                // NeoForge TitleScreen 的补丁：最前面加“模组”，四个一行（图标是 NeoForge 自己的，这里写字）
                b.add(Do::Open(Page::Mods), Kind::Button, "模".into(), cx - 46.0, iy, 20.0, 20.0).tip = Some("模组".into());
                b.icon("friends/friends", Do::None, "options.online.friends.header", cx - 22.0, iy).active = false;
                b.icon("icon/language", Do::Open(Page::Language), "options.language.tooltip", cx + 2.0, iy);
                b.icon("icon/accessibility", Do::Open(Page::Access), "options.accessibility.tooltip", cx + 26.0, iy);
                b.button(Do::Open(Page::Options), "menu.options", cx - 100.0, iy + 24.0, 98.0);
                b.button(Do::Quit, "menu.quit", cx + 2.0, iy + 24.0, 98.0);
                b.text(format!("引擎 {}", env!("CARGO_PKG_VERSION")), 2.0, h - 10.0, WHITE, Align::Left);
                if let Some(l) = &g_ref.login {
                    let name = l.account().map_or_else(|| both("登录账号", "Log in").to_owned(), |a| a.profile.name.clone());
                    b.add(Do::Open(Page::Account), Kind::Button, name, w - 104.0, 4.0, 100.0, 20.0).tip = Some(both("账号", "Account").into());
                }
            }
            Page::Pause => {
                let t = tr("menu.game");
                b.text(t, cx, 40.0, WHITE, Align::Center);
                // 数据包加的按钮在“选项”上面单独一行
                let added = self.library.pause_additions();
                let more = if added.is_some() { 24.0 } else { 0.0 };
                // 网格 212 × (50+20)+24·4，对齐到 (0.5, 0.25)
                let y = ((h - 166.0 - more) * 0.25).floor() + 50.0;
                b.button(Do::Resume, "menu.returnToGame", cx - 102.0, y, 204.0);
                b.button(Do::None, "gui.advancements", cx - 102.0, y + 24.0, 98.0).active = false;
                b.button(Do::None, "gui.stats", cx + 4.0, y + 24.0, 98.0).active = false;
                for (i, (s, t)) in [
                    ("pause_menu/bug", "menu.reportBugs"),
                    ("pause_menu/social_interactions", "gui.socialInteractions.title"),
                    ("friends/friends", "options.online.friends.header"),
                    ("pause_menu/player_reporting", "menu.playerReporting"),
                ]
                .into_iter()
                .enumerate()
                {
                    b.icon(s, Do::None, t, cx - 34.0 + i as f32 * 24.0, y + 48.0).active = false;
                }
                // NeoForge PauseScreen 的补丁：这一行最前面加“模组”
                b.add(Do::Open(Page::Mods), Kind::Button, "模".into(), cx - 58.0, y + 48.0, 20.0, 20.0).tip = Some("模组".into());
                if let Some(d) = added {
                    let label = dialog::say(g_ref, d.outside_title());
                    let t = tr("menu.custom_options.tooltip");
                    let wd = b.add(Do::PauseDialog, Kind::Button, label.to_string(), cx - 102.0, y + 72.0, 204.0, 20.0);
                    (wd.lines, wd.tip) = (vec![label], Some(t));
                }
                let y = y + more;
                b.button(Do::Open(Page::Options), "menu.options", cx - 102.0, y + 72.0, 98.0);
                // 服务器的世界选项还没有接上（难度、规则由服务器的命令改）
                let playing = g_ref.multiplayer.as_ref().is_some_and(|mp| mp.playing);
                b.button(Do::Open(Page::World), "options.worldOptions.button", cx + 4.0, y + 72.0, 98.0).active = !playing;
                b.button(Do::QuitToTitle, if playing { "menu.disconnect" } else { "menu.returnToMenu" }, cx - 102.0, y + 96.0, 204.0);
            }
            Page::Options => {
                let t = tr("options.title");
                b.text(t, cx, 12.0, WHITE, Align::Center);
                b.opt(Opt::Fov, cx - 154.0, 29.0, 150.0);
                b.button(Do::None, "options.online", cx + 4.0, 29.0, 150.0).active = false;
                let y = 91f32.min(h - 33.0 - 120.0);
                let list: [(Do, &str); 10] = [
                    (Do::Open(Page::Skin), "options.skinCustomisation"),
                    (Do::Open(Page::Sound), "options.sounds"),
                    (Do::Open(Page::Video), "options.video"),
                    (Do::Open(Page::Controls), "options.controls"),
                    (Do::Open(Page::Language), "options.language"),
                    (Do::None, "options.chat"),
                    (Do::Open(Page::ResourcePacks), "options.resourcepack"),
                    (Do::Open(Page::Access), "options.accessibility"),
                    (Do::None, "options.telemetry"),
                    (Do::None, "options.credits_and_attribution"),
                ];
                for (i, (id, k)) in list.into_iter().enumerate() {
                    let x = if i % 2 == 0 { cx - 154.0 } else { cx + 4.0 };
                    b.button(id, k, x, y + (i / 2) as f32 * 24.0, 150.0).active = id != Do::None;
                }
                b.button(Do::Back, "gui.done", cx - 100.0, h - 27.0, 200.0);
            }
            Page::Video => {
                b.frame("options.videoTitle");
                use Opt::*;
                b.options(&[
                    Row::Small(&[BuiltinShaders]),
                    Row::Buttons(&[(Do::ShaderPanel, "光影设置…", self.in_world && o.builtin_shaders)]),
                    Row::Pack(pack_ready(o)),
                    Row::Header("options.video.display.header"),
                    Row::Small(&[FramerateLimit, Vsync, InactivityFps, GuiScale, Fullscreen, Gamma]),
                    Row::Header("options.video.quality.header"),
                    Row::Small(&[RenderDistance, Clouds, Blur, CloudRange, FarView, LodLevels]),
                    Row::Header("options.video.preferences.header"),
                    Row::Small(&[BobView]),
                ]);
                if let Some(b) = b.out.iter_mut().find(|b| b.id == Do::ShaderPanel && !b.active) {
                    b.tip = Some(if o.builtin_shaders { "进入世界后才能调光影。" } else { "先打开内置光影。" }.into());
                }
                if let Some(b) = b.out.iter_mut().find(|b| b.id == Do::Opt(LodLevels)) {
                    b.active = o.far_view;
                }
            }
            Page::PackOptions => {
                use shaderpack::menu::{Cell, Control};
                b.text("光影包选项".into(), cx, 12.0, WHITE, Align::Center);
                if let Some(n) = self.pack_files.notice(std::time::Instant::now()) {
                    b.text(n.into(), cx, 22.0, WHITE, Align::Center);
                }
                // 页脚要在开始列表之前摆，不然会算成列表里的、跟着滚
                b.button(Do::Back, "gui.done", cx - 154.0, h - 27.0, 100.0);
                b.add(Do::PackApply, Kind::Button, "应用".into(), cx - 50.0, h - 27.0, 100.0, 20.0).active = !self.pack_edits.is_empty();
                b.button(Do::PackCancel, "gui.cancel", cx + 54.0, h - 27.0, 100.0);
                // 行宽、格子的位置照 Iris ShaderPackOptionList.getRowWidth、ElementRowEntry.extractContent
                let rw = 400f32.min(w - 12.0);
                let x0 = (cx - rw / 2.0).floor();
                b.begin_list(33.0, 33.0, rw, 12.0);
                let mut y = 37.0;
                match self.pack_view(o) {
                    None => {
                        b.text("没有正在用的光影包。".into(), cx, y + 6.0, GRAY, Align::Center);
                        y += 24.0;
                    }
                    Some((_, view)) => {
                        // 标题栏：返回、这一屏的名字、导入、导出、重置（HeaderEntry）
                        if view.back {
                            b.add(Do::PackBack, Kind::Button, "< 返回".into(), x0, y, 50.0, 16.0);
                        }
                        // 两边让开按钮，放不下就来回滚
                        b.add(Do::None, Kind::Text(WHITE, Align::Center), view.title.clone(), x0 + 80.0, y + 4.0, rw - 160.0, 9.0);
                        b.add(Do::PackImport, Kind::PackFile(false), String::new(), x0 + rw - 77.0, y, 15.0, 16.0).tip = Some("从文件导入设置".into());
                        b.add(Do::PackExport, Kind::PackFile(true), String::new(), x0 + rw - 61.0, y, 15.0, 16.0).tip = Some("将应用的设置导出至文件".into());
                        b.add(Do::PackReset, Kind::Button, "重置".into(), x0 + rw - 45.0, y, 42.0, 16.0).tip = Some("按住 Shift 点：这个光影包的全部选项回到默认值。".into());
                        y += 24.0;
                        let n = view.columns as usize;
                        let cw = (rw - 2.0 * (n as f32 - 1.0) - 3.0) / n as f32;
                        const WHITE_TEXT: u32 = 0xFFFF_FFFF;
                        for (k, cell) in view.cells.iter().enumerate() {
                            let (x, cy) = (x0 + ((cw + 2.0) * (k % n) as f32).floor(), y + (k / n) as f32 * 24.0);
                            let plain = PackLook { name: WHITE_TEXT, value: WHITE_TEXT, min: 0.0, slider: false, knob: -1.0, link: false };
                            let (label, aux, look) = match cell {
                                Cell::Empty => continue,
                                Cell::Link { label, .. } => (label.clone(), String::new(), PackLook { link: true, ..plain }),
                                Cell::Profile { label, .. } => {
                                    let look = PackLook { value: if label.is_some() { WHITE_TEXT } else { 0xFFFF_FF55 }, min: -1.0, ..plain };
                                    ("预设: ".into(), label.clone().unwrap_or_else(|| "自定义".into()), look)
                                }
                                Cell::Option(c) => {
                                    // 改了没应用的名字标成橙色；开关不是默认值时开绿关红；取值是蓝的（Iris 的颜色）
                                    let name = if c.modified { 0xFFFF_C94A } else { WHITE_TEXT };
                                    let (aux, look) = match &c.control {
                                        Control::Bool(on) => {
                                            let value = match (c.default, on) {
                                                (true, _) => WHITE_TEXT,
                                                (_, true) => 0xFF55_FF55,
                                                (_, false) => 0xFFFF_5555,
                                            };
                                            (if *on { "开" } else { "关" }.to_string(), PackLook { name, value, min: 28.0, ..plain })
                                        }
                                        Control::List { text } => (text.clone(), PackLook { name, value: 0xFF66_88FF, ..plain }),
                                        Control::Slider { text, index, count } => {
                                            let knob = index.map_or(-1.0, |i| i as f32 / (*count as f32 - 1.0).max(1.0));
                                            (text.clone(), PackLook { name, value: 0xFF66_88FF, min: 35.0, slider: true, knob, ..plain })
                                        }
                                    };
                                    (format!("{}: ", c.label), aux, look)
                                }
                            };
                            b.add(Do::PackCell(k as u16), Kind::Pack(look), label, x, cy, cw.floor(), 20.0).aux = aux;
                        }
                        y += view.rows().count() as f32 * 24.0;
                    }
                }
                b.end_list(y);
            }
            Page::Mods => {
                b.frame("模组");
                let hooks = g_ref.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
                let configs = modapi::client::event::ClientBus::of(&hooks).configs();
                b.begin_list(33.0, 33.0, 310.0, 12.5);
                let mut y = 37.0;
                for id in hooks.mod_ids() {
                    let at = configs.iter().position(|c| c.mod_id == *id);
                    b.add(at.map_or(Do::None, |i| Do::ModConfig(i as u16)), Kind::Button, (*id).to_owned(), cx - 155.0, y, 310.0, 20.0).active = at.is_some();
                    y += 25.0;
                }
                b.end_list(y);
            }
            Page::World => self.world_page(&mut b),
            Page::LockDifficulty => {
                self.world_page(&mut b);
                under = b.out.len();
                let list = b.list.take();
                popup = Some(self.lock_popup(&mut b, lock_title, lock_ask));
                b.list = list;
            }
            Page::GameRules => self.rules_page(&mut b),
            Page::Debug => self.debug_page(&mut b, &g_ref.f3),
            Page::Restrictions => self.restrictions_page(&mut b),
            Page::Sound => {
                b.frame("options.sounds.title");
                let cats: Vec<Opt> = (1..SOUND_CATEGORIES.len()).map(Opt::Volume).collect();
                b.options(&[Row::Big(Opt::Volume(0)), Row::Small(&cats), Row::Big(Opt::SoundDevice), Row::Small(&[Opt::MusicFrequency])]);
            }
            Page::Controls => {
                b.frame("controls.title");
                use Opt::*;
                b.options(&[
                    Row::Buttons(&[(Do::Open(Page::Mouse), "options.mouse_settings", true), (Do::Open(Page::Keys), "controls.keybinds", true)]),
                    Row::Small(&[ToggleSneak, ToggleSprint, ToggleAttack, ToggleUse, AutoJump, SprintWindow]),
                ]);
            }
            Page::Mouse => {
                b.frame("options.mouse_settings.title");
                use Opt::*;
                b.options(&[Row::Small(&[Sensitivity, WheelSensitivity, DiscreteScroll, CursorChanges, InvertX, InvertY])]);
            }
            Page::Access => {
                b.frame("options.accessibility.title");
                use Opt::*;
                b.options(&[Row::Small(&[Blur, BobView, FovEffect, PanoramaSpeed, HideSplash])]);
            }
            Page::Account => {
                b.text(both("账号", "Account").into(), cx, 12.0, WHITE, Align::Center);
                let status = g_ref.login.as_ref().map_or(Status::SignedOut, |l| l.status());
                let x = cx - 100.0;
                match &status {
                    Status::SignedIn => {
                        let a = g_ref.login.as_ref().and_then(|l| l.account()).expect("登录着");
                        b.text(a.profile.name.clone(), cx, 60.0, WHITE, Align::Center);
                        let server = if a.server_name.is_empty() { a.root() } else { &a.server_name };
                        b.text(server.to_owned(), cx, 74.0, GRAY, Align::Center);
                        b.add(Do::AccountSite, Kind::Button, both("打开账号站", "Open account site").into(), x, 96.0, 200.0, 20.0);
                        b.add(Do::SignOut, Kind::Button, both("退出登录", "Log out").into(), x, 120.0, 200.0, 20.0);
                        b.button(Do::Back, "gui.done", x, h - 27.0, 200.0);
                    }
                    Status::Choosing(list) => {
                        b.button(Do::CancelSignIn, "gui.cancel", x, h - 27.0, 200.0);
                        b.begin_list(33.0, 33.0, 200.0, 12.0);
                        b.add(Do::None, Kind::Header, both("选择角色", "Choose a profile").into(), cx, 37.0, 0.0, 9.0);
                        let mut y = 53.0;
                        for (i, p) in list.iter().enumerate() {
                            b.add(Do::Profile(i), Kind::Button, p.name.clone(), x, y, 200.0, 20.0);
                            y += 24.0;
                        }
                        b.end_list(y);
                    }
                    Status::SignedOut | Status::Busy => {
                        let busy = status == Status::Busy;
                        let fields = [
                            (Field::Address, both("账号服务器地址", "Account server address")),
                            (Field::Email, both("邮箱", "Email")),
                            (Field::Password, both("密码", "Password")),
                        ];
                        let mut y = 32.0;
                        for (f, name) in fields {
                            b.text(name.into(), x, y, GRAY, Align::Left);
                            b.add(Do::Field(f), Kind::Edit(f), String::new(), x, y + 11.0, 200.0, 20.0).active = !busy;
                            y += 36.0;
                        }
                        y += 2.0;
                        for (line, color) in &notes {
                            b.text(line.clone(), cx, y, *color, Align::Center);
                            y += 10.0;
                        }
                        let label = if busy { both("正在登录……", "Logging in...") } else { both("登录", "Log in") };
                        b.add(Do::SignIn, Kind::Button, label.into(), x, h - 51.0, 98.0, 20.0).active = !busy && ready;
                        b.add(Do::AccountSite, Kind::Button, both("打开账号站", "Open account site").into(), cx + 2.0, h - 51.0, 98.0, 20.0).active = site;
                        if busy {
                            b.button(Do::CancelSignIn, "gui.cancel", x, h - 27.0, 200.0);
                        } else {
                            b.button(Do::Back, "gui.done", x, h - 27.0, 200.0);
                        }
                    }
                }
            }
            Page::Skin => {
                b.frame("options.skinCustomisation.title");
                // 原版披风排第一
                let parts: Vec<Opt> = std::iter::once(CAPE).chain((0..MODEL_PARTS.len()).filter(|&i| i != CAPE)).map(Opt::ModelPart).collect();
                b.options(&[Row::Small(&parts)]);
            }
            Page::Keys => {
                let t = tr("controls.keybinds.title");
                b.text(t, cx, 12.0, WHITE, Align::Center);
                b.button(Do::ResetAllKeys, "controls.resetAll", cx - 154.0, h - 27.0, 150.0).active = !o.keys.is_empty() || !o.mod_keys.is_empty();
                b.button(Do::Back, "gui.done", cx + 4.0, h - 27.0, 150.0);
                b.begin_list(33.0, 33.0, 340.0, 10.0);
                let mut y = 35.0;
                let mut cat = "";
                // 表里已经按分类排好；分类里面按译名排（KeyMapping.compareTo）
                let mut keys: Vec<(usize, String, &crate::options::KeyDef)> = Vec::new();
                let mut n = 0;
                for k in crate::options::keys() {
                    if k.category != cat {
                        (cat, n) = (k.category, n + 1);
                    }
                    keys.push((n, tr(k.name), k));
                }
                keys.sort_by(|a, b| (a.0, &a.1, a.2.act).cmp(&(b.0, &b.1, b.2.act)));
                n = 0;
                for (c, name, k) in keys {
                    if c != n {
                        n = c;
                        let t = tr(k.category);
                        b.add(Do::None, Kind::Header, t, cx, y + 5.0, 0.0, 9.0);
                        y += 20.0;
                    }
                    b.text(name, cx - 168.0, y + 6.0, WHITE, Align::Left);
                    let bind = o.bind(k.act);
                    let others: Vec<String> = o.acts(bind).into_iter().filter(|&a| a != k.act).map(|a| tr(a.def().name)).collect();
                    let t = bind_name(bind, &tr);
                    let kind = match (self.capture == Some(k.act), others.is_empty()) {
                        (true, _) => Kind::Key(KeyLook::Capturing),
                        (_, false) => Kind::Key(KeyLook::Clash),
                        _ => Kind::Key(KeyLook::Plain),
                    };
                    let tip = (!others.is_empty()).then(|| format(&tr("controls.keybinds.duplicateKeybinds"), &[&others.join(", ")]));
                    b.add(Do::Bind(k.act), kind, t, cx + 38.0, y, 75.0, 20.0).tip = tip;
                    b.button(Do::ResetBind(k.act), "controls.reset", cx + 118.0, y, 50.0).active = !o.is_default(k.act);
                    y += 20.0;
                }
                y = mod_key_rows(&mut b, g_ref, self.capture_mod, cx, y);
                b.end_list(y);
            }
            Page::Language => {
                let t = tr("options.language.title");
                b.text(t, cx, 4.0, WHITE, Align::Center);
                let hint = tr("gui.language.search");
                b.add(Do::Field(Field::LangSearch), Kind::Edit(Field::LangSearch), hint, cx - 100.0, 17.0, 200.0, 15.0);
                let t = format(&tr("options.languageAccuracyWarning"), &[]);
                b.text(t, cx, h - 46.0, 0xFFBA_BABA, Align::Center);
                b.button(Do::ApplyLang, "gui.done", cx - 100.0, h - 29.0, 200.0);
                b.begin_list(36.0, 53.0, 270.0, 9.0);
                let q = self.lang_search.text().to_lowercase();
                let mut y = 38.0;
                for (i, l) in self.langs.iter().enumerate() {
                    if q.is_empty() || l.1.to_lowercase().contains(&q) || l.0.contains(&q) {
                        b.add(Do::Lang(i), Kind::Lang, l.1.clone(), cx - 135.0, y, 270.0, 18.0);
                        y += 18.0;
                    }
                }
                b.end_list(y);
            }
            Page::Worlds => {
                let t = tr("selectWorld.title");
                b.text(t, cx, 8.0, WHITE, Align::Center);
                let hint = tr("gui.selectWorld.search");
                b.add(Do::Field(Field::Search), Kind::Edit(Field::Search), hint, cx - 100.0, 25.0, 200.0, 20.0);
                let sel = self.selected.and_then(|i| self.worlds.get(i));
                let ok = sel.is_some_and(|w| w.broken.is_none());
                let any = sel.is_some();
                let y = h - 52.0;
                b.button(Do::Play, "selectWorld.select", cx - 154.0, y, 150.0).active = ok;
                b.button(Do::NewWorld, "selectWorld.create", cx + 4.0, y, 150.0);
                b.button(Do::EditWorld, "selectWorld.edit", cx - 154.0, y + 24.0, 71.0).active = ok;
                b.button(Do::AskDelete, "selectWorld.delete", cx - 75.0, y + 24.0, 71.0).active = any;
                b.button(Do::Recreate, "selectWorld.recreate", cx + 4.0, y + 24.0, 71.0).active = ok;
                b.button(Do::Back, "gui.back", cx + 83.0, y + 24.0, 71.0);
                b.begin_list(49.0, 60.0, 270.0, 18.0);
                let q = self.search.text().to_lowercase();
                let mut y = 51.0;
                for (i, w) in self.worlds.iter().enumerate() {
                    if q.is_empty() || w.name.to_lowercase().contains(&q) || w.dir.to_lowercase().contains(&q) {
                        b.add(Do::World(i), Kind::World(i), w.name.clone(), cx - 135.0, y, 270.0, 36.0);
                        y += 36.0;
                    }
                }
                b.end_list(y);
            }
            Page::Servers => {
                b.text(tr("multiplayer.title"), cx, 12.0, WHITE, Align::Center);
                let servers = g_ref.multiplayer.as_ref().map_or(&[][..], |mp| mp.list.servers());
                let any = self.server.is_some_and(|i| i < servers.len());
                let y = h - 52.0;
                let lan = g_ref.multiplayer.as_ref().map_or(&[][..], |mp| &mp.lan);
                b.button(Do::JoinServer, "selectServer.select", cx - 154.0, y, 100.0).active = any || self.lan.is_some_and(|i| i < lan.len());
                b.button(Do::Open(Page::Direct), "selectServer.direct", cx - 50.0, y, 100.0);
                b.button(Do::Open(Page::AddServer), "selectServer.add", cx + 54.0, y, 100.0);
                b.button(Do::Open(Page::EditServer), "selectServer.edit", cx - 154.0, y + 24.0, 74.0).active = any;
                b.button(Do::Open(Page::DeleteServer), "selectServer.delete", cx - 76.0, y + 24.0, 74.0).active = any;
                b.button(Do::RefreshServers, "selectServer.refresh", cx + 2.0, y + 24.0, 74.0);
                b.button(Do::Back, "gui.back", cx + 80.0, y + 24.0, 74.0);
                b.begin_list(33.0, 60.0, ROW, 18.0);
                let mut y = 35.0;
                for (i, s) in servers.iter().enumerate() {
                    let tip = server_tip.as_ref().filter(|t| t.0 == i).map(|t| t.1.clone());
                    b.add(Do::Server(i), Kind::Server(i), s.name.clone(), row_left(w), y, ROW, 36.0).tip = tip;
                    y += 36.0;
                }
                b.add(Do::None, Kind::LanHeader, tr("lanServer.scanning"), row_left(w), y, ROW, 36.0).active = false;
                y += 36.0;
                for (i, s) in lan.iter().enumerate() {
                    b.add(Do::Lan(i), Kind::Lan(i), s.motd.clone(), row_left(w), y, ROW, 36.0);
                    y += 36.0;
                }
                b.end_list(y);
            }
            Page::Direct => {
                b.text(tr("selectServer.direct"), cx, 20.0, WHITE, Align::Center);
                b.text(tr("manageServer.enterIp"), cx - 99.0, 100.0, GRAY, Align::Left);
                b.add(Do::Field(Field::ServerIp), Kind::Edit(Field::ServerIp), String::new(), cx - 100.0, 116.0, 200.0, 20.0);
                let y = (h / 4.0).floor() + 108.0;
                b.button(Do::DirectJoin, "selectServer.select", cx - 100.0, y, 200.0).active = valid(&self.server_ip.text());
                b.button(Do::Back, "gui.cancel", cx - 100.0, y + 24.0, 200.0);
            }
            Page::AddServer | Page::EditServer => {
                let title = if page == Page::AddServer { "manageServer.add.title" } else { "manageServer.edit.title" };
                b.text(tr(title), cx, 17.0, WHITE, Align::Center);
                b.text(tr("manageServer.enterName"), cx - 99.0, 53.0, GRAY, Align::Left);
                let hint = tr("selectServer.defaultName");
                b.add(Do::Field(Field::ServerName), Kind::Edit(Field::ServerName), hint, cx - 100.0, 66.0, 200.0, 20.0);
                b.text(tr("manageServer.enterIp"), cx - 99.0, 94.0, GRAY, Align::Left);
                b.add(Do::Field(Field::ServerIp), Kind::Edit(Field::ServerIp), String::new(), cx - 100.0, 106.0, 200.0, 20.0);
                let y = (h / 4.0).floor() + 72.0;
                let t = format(&tr("options.generic_value"), &[&tr("manageServer.resourcePack"), &tr(self.server_packs.key())]);
                b.add(Do::ServerPacks, Kind::Button, t, cx - 100.0, y, 200.0, 20.0);
                let y = (h / 4.0).floor() + 114.0;
                b.button(Do::SaveServer, "gui.done", cx - 100.0, y, 200.0).active = valid(&self.server_ip.text());
                b.button(Do::Back, "gui.cancel", cx - 100.0, y + 24.0, 200.0);
            }
            Page::Connecting => {
                let step = match g_ref.multiplayer.as_ref().map(|mp| &mp.link) {
                    Some(Link::Connecting(_, step)) => step.key(),
                    _ => "connect.connecting",
                };
                b.text(tr(step), cx, (h / 2.0).floor() - 50.0, WHITE, Align::Center);
                // 原版在右上角弹提示
                if let Some((got, total)) = g_ref.multiplayer.as_ref().and_then(|mp| mp.pack_progress()) {
                    let t = match total {
                        Some(n) => format(&tr("download.pack.progress.percent"), &[&(got * 100 / n).to_string()]),
                        None => format(&tr("download.pack.progress.bytes"), &[&format!("{:.1} MB", got as f64 / 1e6)]),
                    };
                    b.text(format(&tr("download.pack.title"), &["1", "1"]), cx, (h / 2.0).floor() - 30.0, WHITE, Align::Center);
                    b.text(t, cx, (h / 2.0).floor() - 18.0, GRAY, Align::Center);
                }
                b.button(Do::LeaveServer, "gui.cancel", cx - 100.0, (h / 4.0).floor() + 132.0, 200.0);
            }
            // 没有控件，画在 `loading.rs`
            Page::Loading => {}
            Page::Joined => {
                let y = (h / 2.0).floor() - 50.0;
                b.text(tr("multiplayer.downloadingTerrain"), cx, y, WHITE, Align::Center);
                b.button(Do::LeaveServer, "menu.disconnect", cx - 100.0, (h / 4.0).floor() + 132.0, 200.0);
            }
            Page::Disconnected => {
                let changed = matches!(g_ref.multiplayer.as_ref().map(|mp| &mp.link), Some(Link::Failed(f)) if f.changed_certificate.is_some());
                let buttons = if changed { 48.0 } else { 24.0 };
                let mut y = ((h - 49.0 - 9.0 * body.len() as f32 - buttons) / 2.0).floor() + 10.0;
                b.text(body_title, cx, y, WHITE, Align::Center);
                y += 29.0;
                for line in body {
                    b.text(line, cx, y, WHITE, Align::Center);
                    y += 9.0;
                }
                y += 12.0;
                if changed {
                    b.add(Do::ForgetCertificate, Kind::Button, both("忘掉旧指纹", "Forget Old Fingerprint").into(), cx - 100.0, y, 200.0, 20.0);
                    y += 24.0;
                }
                b.button(Do::LeaveServer, "gui.toMenu", cx - 100.0, y, 200.0);
            }
            Page::Create => {
                let tw = ((400f32.min(w) - 28.0) / 2.0 / 2.0).ceil() * 2.0;
                let x0 = ((w - tw * 2.0) / 2.0 / 2.0).round() * 2.0;
                for (i, k) in ["createWorld.tab.game.title", "createWorld.tab.world.title"].into_iter().enumerate() {
                    let t = tr(k);
                    b.add(Do::Tab(i as u8), Kind::Tab(self.tab == i as u8), t, x0 + tw * i as f32, 0.0, tw, 24.0);
                }
                b.button(Do::Create, "selectWorld.create", cx - 154.0, h - 27.0, 150.0);
                b.button(Do::Back, "gui.cancel", cx + 4.0, h - 27.0, 150.0);
                // 放在中间那块的六分之一处（GridLayoutTab.doLayout）；游戏页的内容高 117
                let content = if self.tab == 0 { 117.0 } else { 61.0 };
                let y = 24.0 + ((h - 57.0 - content) / 6.0).max(0.0).floor();
                if self.tab == 0 {
                    let t = tr("selectWorld.enterName");
                    b.text(t, cx - 104.0, y, WHITE, Align::Left);
                    b.add(Do::Field(Field::Name), Kind::Edit(Field::Name), String::new(), cx - 104.0, y + 13.0, 208.0, 20.0);
                    let m = if self.creative { "creative" } else { "survival" };
                    let t = format(&tr("options.generic_value"), &[&tr("selectWorld.gameMode"), &tr(&format!("selectWorld.gameMode.{m}"))]);
                    b.add(Do::GameMode, Kind::Button, t, cx - 105.0, y + 41.0, 210.0, 20.0).tip = Some(tr(&format!("selectWorld.gameMode.{m}.info")));
                    let d = self.difficulty.key();
                    let t = format(&tr("options.generic_value"), &[&tr("options.difficulty"), &tr(d)]);
                    b.add(Do::Difficulty, Kind::Button, t, cx - 105.0, y + 69.0, 210.0, 20.0).tip = Some(tr(&format!("{d}.info")));
                    let on = tr(if self.allow_commands() { "options.on" } else { "options.off" });
                    let t = format(&tr("options.generic_value"), &[&tr("selectWorld.allowCommands"), &on]);
                    b.add(Do::Cheats, Kind::Button, t, cx - 105.0, y + 97.0, 210.0, 20.0).tip = Some(tr("selectWorld.allowCommands.info"));
                } else {
                    let kind = tr(&self.preset().name);
                    let t = format(&tr("options.generic_value"), &[&tr("selectWorld.mapType"), &kind]);
                    b.add(Do::MapType, Kind::Button, t, cx - 155.0, y, 150.0, 20.0);
                    if let Some(f) = self.form() {
                        for wd in f.screen.widgets() {
                            match wd {
                                EditWidget::Button { id, text, x, y: dy, width } => {
                                    b.add(Do::Preset(id), Kind::Button, text, cx + x, y + dy, width, 20.0);
                                }
                                EditWidget::EditBox { id, hint, x, y: dy, width, .. } => {
                                    let f = Field::Preset(id);
                                    b.add(Do::Field(f), Kind::Edit(f), hint, cx + x, y + dy, width, 20.0);
                                }
                                EditWidget::Text { text, error, x, y: dy } => b.text(text, cx + x, y + dy, if error { 0xFFFF_5555 } else { GRAY }, Align::Left),
                            }
                        }
                    } else {
                    b.button(Do::None, "selectWorld.customizeType", cx + 5.0, y, 150.0).active = false;
                    let t = tr("selectWorld.enterSeed");
                    b.text(t, cx - 155.0, y + 28.0, GRAY, Align::Left);
                    let hint = tr("selectWorld.seedInfo");
                    b.add(Do::Field(Field::Seed), Kind::Edit(Field::Seed), hint, cx - 154.0, y + 41.0, 308.0, 20.0);
                    }
                }
            }
            Page::Edit => {
                let has_icon = self.selected.and_then(|i| self.icons.get(i)).is_some_and(Option::is_some);
                let t = tr("selectWorld.edit.title");
                b.text(t, cx, 15.0, WHITE, Align::Center);
                let mut y = ((h - 234.0) / 2.0).floor() + 25.0;
                let t = tr("selectWorld.enterName");
                b.text(t, cx - 100.0, y, GRAY, Align::Left);
                b.add(Do::Field(Field::Name), Kind::Edit(Field::Name), String::new(), cx - 100.0, y + 14.0, 200.0, 20.0);
                y += 39.0;
                for (id, k) in [
                    (Do::ResetIcon, "selectWorld.edit.resetIcon"),
                    (Do::OpenFolder, "selectWorld.edit.openFolder"),
                    (Do::Backup, "selectWorld.edit.backup"),
                    (Do::BackupFolder, "selectWorld.edit.backupFolder"),
                    (Do::None, "selectWorld.edit.optimize"),
                ] {
                    b.button(id, k, cx - 100.0, y, 200.0).active = match id {
                        Do::None => false,
                        // 有图标才能重置
                        Do::ResetIcon => has_icon,
                        _ => true,
                    };
                    y += 25.0;
                }
                y += 25.0;
                b.button(Do::SaveName, "selectWorld.edit.save", cx - 100.0, y, 98.0).active = !self.name.text().trim().is_empty();
                b.button(Do::Back, "gui.cancel", cx + 2.0, y, 98.0);
            }
            Page::ResourcePacks => {
                let t = tr("resourcePack.title");
                b.text(t, cx, 4.0, WHITE, Align::Center);
                let t = tr("pack.dropInfo");
                b.text(t, cx, 17.0, 0xFFAA_AAAA, Align::Center);
                let hint = tr("gui.packSelection.search");
                b.add(Do::Field(Field::PackSearch), Kind::Edit(Field::PackSearch), hint, cx - 100.0, 30.0, 200.0, 15.0);
                let tip = tr("pack.folderInfo");
                b.button(Do::PackFolder, "pack.openFolder", cx - 154.0, h - 27.0, 150.0).tip = Some(tip);
                b.button(Do::Back, "gui.done", cx + 4.0, h - 27.0, 150.0);
            }
            // 上面摆过了
            Page::Dialog | Page::DialogWarning | Page::DialogAsk | Page::ServerPack | Page::Waiting(_) => {}
            Page::Delete | Page::DeleteServer | Page::Message | Page::Confirm | Page::DiscardRules => {
                let total = 9.0 + 8.0 + body.len() as f32 * 9.0 + 8.0 + 16.0 + 20.0;
                let mut y = ((h - total) / 2.0).floor();
                b.text(body_title, cx, y, WHITE, Align::Center);
                y += 17.0;
                for l in body {
                    b.text(l, cx, y, WHITE, Align::Center);
                    y += 9.0;
                }
                y += 24.0;
                if page == Page::Delete {
                    b.button(Do::Delete, "selectWorld.deleteButton", cx - 152.0, y, 150.0);
                    b.button(Do::Back, "gui.cancel", cx + 2.0, y, 150.0);
                } else if page == Page::DeleteServer {
                    b.button(Do::DeleteServer, "selectServer.deleteButton", cx - 152.0, y, 150.0);
                    b.button(Do::Back, "gui.cancel", cx + 2.0, y, 150.0);
                } else if page == Page::DiscardRules {
                    b.button(Do::DiscardYes, "gui.yes", cx - 152.0, y, 150.0);
                    b.button(Do::Back, "gui.no", cx + 2.0, y, 150.0);
                } else if page == Page::Confirm {
                    b.button(Do::Yes, "gui.yes", cx - 152.0, y, 150.0);
                    b.button(Do::Back, "gui.no", cx + 2.0, y, 150.0);
                } else {
                    b.button(Do::Back, "gui.back", cx - 75.0, y, 150.0);
                }
            }
        }
        let B { out, list, .. } = b;
        self.widgets = out;
        self.list = list;
        (self.popup, self.under) = (popup, under);
        self.clamp_scroll();
    }
}

/// 图标按钮的小图是 15×15。
pub const ICON: f32 = 15.0;

/// 按键设置页里内置按键后面的模组按键（mod-client-ui D3）：按分类第一次出现的先后分组，分类标题是
/// `key.category.<命名空间>.<路径>`，分类里面按译名排（`KeyMapping.compareTo`）；返回下一行的 y。
fn mod_key_rows(b: &mut B, g: &Gui, capture: Option<u16>, cx: f32, mut y: f32) -> f32 {
    let hooks = g.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
    let keys = modapi::client::ClientContent::of(&hooks).keys();
    let (tr, o) = (b.tr, b.o);
    let mut cats: Vec<&str> = Vec::new();
    for k in keys {
        if !cats.contains(&k.category()) {
            cats.push(k.category());
        }
    }
    for cat in cats {
        let mut rows: Vec<(String, usize)> = keys.iter().enumerate().filter(|(_, k)| k.category() == cat).map(|(i, k)| (tr(k.name()), i)).collect();
        rows.sort();
        let title = tr(&keys[rows[0].1].category_title_key());
        b.add(Do::None, Kind::Header, title, cx, y + 5.0, 0.0, 9.0);
        y += 20.0;
        for (name, i) in rows {
            let k = &keys[i];
            b.text(name, cx - 168.0, y + 6.0, WHITE, Align::Left);
            let bind = crate::modkeys::bind_of(o, k);
            // 内置动作算“只在游戏里”、不带修饰键
            let of = |x: &modapi::client::KeyMapping| (crate::modkeys::bind_of(o, x), crate::modkeys::modifier_of(o, x), x.conflict_context());
            let acts = crate::options::keys().filter(|a| crate::modkeys::clash(of(k), (o.bind(a.act), KeyModifier::None, KeyConflictContext::InGame)));
            let mut others: Vec<String> = acts.map(|a| tr(a.name)).collect();
            others.extend(keys.iter().filter(|x| !x.same(k) && crate::modkeys::clash(of(k), of(x))).map(|x| tr(x.name())));
            let kind = match (capture == Some(i as u16), others.is_empty()) {
                (true, _) => Kind::Key(KeyLook::Capturing),
                (_, false) => Kind::Key(KeyLook::Clash),
                _ => Kind::Key(KeyLook::Plain),
            };
            let tip = (!others.is_empty()).then(|| format(&tr("controls.keybinds.duplicateKeybinds"), &[&others.join(", ")]));
            b.add(Do::BindMod(i as u16), kind, crate::modkeys::bind_label(o, k, &tr), cx + 38.0, y, 75.0, 20.0).tip = tip;
            b.button(Do::ResetBindMod(i as u16), "controls.reset", cx + 118.0, y, 50.0).active = (bind, crate::modkeys::modifier_of(o, k)) != (crate::modkeys::default_bind(k), k.default_modifier());
            y += 20.0;
        }
    }
    y
}
