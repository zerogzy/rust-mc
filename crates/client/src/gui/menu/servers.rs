//! 多人游戏的几页怎么点、怎么画，照 `JoinMultiplayerScreen`、`ServerSelectionList`、`ConnectScreen`、`DisconnectedScreen`
//! （openspec 变更 multiplayer-screens）。摆在哪见 `pages.rs`，状态在 `crate::multiplayer`。

use super::*;
use crate::multiplayer::pinger::Pinged;
use crate::multiplayer::{Link, Multiplayer, connect, list, text};

/// 地址最长多少字，照 `DirectJoinServerScreen`。
pub(super) const IP_MAX: usize = 128;
/// 名字最长多少字，照 `EditBox` 的默认值。
pub(super) const SERVER_NAME_MAX: usize = 32;
/// 一行多宽，照 `ServerSelectionList.getRowWidth`。
pub(super) const ROW: f32 = 305.0;

const GRAY: u32 = 0xFF80_8080;
const RED: u32 = 0xFFFF_0000;

/// 能不能拿去连。
pub(super) fn valid(ip: &str) -> bool {
    connect::addresses(ip).is_ok()
}

/// 状态图标和指着它时的字。
fn status_icon(status: Option<&Pinged>, i: usize, ms: u128, tr: &dyn Fn(&str) -> String) -> (String, String) {
    let (icon, tip) = match status {
        None => {
            let n = ((ms / 100) as usize + i * 2) & 7;
            return (format!("server_list/pinging_{}", if n > 4 { 8 - n } else { n } + 1), tr("multiplayer.status.pinging"));
        }
        Some(Pinged::Successful { ping, .. }) => {
            let ping = ping.as_millis();
            let bars = [150, 300, 600, 1000].iter().position(|&n| ping < n).map_or(1, |k| 5 - k);
            return (format!("server_list/ping_{bars}"), crate::options::format(&tr("multiplayer.status.ping"), &[&ping.to_string()]));
        }
        Some(Pinged::Incompatible { .. }) => ("incompatible", "multiplayer.status.incompatible"),
        Some(Pinged::Unreachable(_)) => ("unreachable", "multiplayer.status.no_connection"),
    };
    (format!("server_list/{icon}"), tr(tip))
}

/// 右上角的字：在线人数，或者不兼容时服务器的版本。
fn status_text(status: Option<&Pinged>) -> (String, u32) {
    match status {
        Some(Pinged::Successful { status, .. }) => {
            (status.players.as_ref().map_or_else(|| "???".into(), |p| format!("{}/{}", p.online, p.max)), GRAY)
        }
        Some(Pinged::Incompatible { version, status: Some(_) }) => (version.clone(), RED),
        _ => (String::new(), GRAY),
    }
}

fn millis() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

impl Menu {
    /// 照连接的状态换页，列表页都关了就停掉查询。每次重摆之前调。
    pub(super) fn follow_link(&mut self, g: &mut Gui, o: &Options) {
        if let Some(p) = self.opening.take() {
            self.open_server_page(p, g, o);
        }
        let Some(mp) = &mut g.multiplayer else { return };
        if let Some((page @ (Page::Connecting | Page::ServerPack | Page::Joined | Page::Disconnected), _)) = self.pages.last_mut() {
            let to = match &mp.link {
                Link::Connecting(..) if mp.asked_pack().is_some() => Page::ServerPack,
                Link::Connecting(..) => Page::Connecting,
                Link::Joined(_) => Page::Joined,
                Link::Failed(_) => Page::Disconnected,
                // 取消了、看完了：回列表页，还是原来那些，没查完的接着查
                Link::None => {
                    self.pages.pop();
                    self.focus = None;
                    if self.page() == Page::Servers {
                        mp.resume();
                    }
                    return;
                }
            };
            if *page != to {
                (*page, self.focus) = (to, None);
            }
        }
        if !self.pages.iter().any(|p| p.0 == Page::Servers) {
            mp.close();
        }
    }

    /// 打开这几页时要准备的。
    fn open_server_page(&mut self, p: Page, g: &mut Gui, o: &Options) {
        let Some(mp) = &mut g.multiplayer else { return };
        match p {
            Page::Servers => {
                (self.server, self.lan) = (None, None);
                mp.refresh();
            }
            Page::Direct => {
                self.server_ip = Edit::new(&o.last_mp_ip, IP_MAX);
                self.focus = Some(Do::Field(Field::ServerIp));
            }
            Page::AddServer => {
                (self.server_name, self.server_ip) = (Edit::new("", SERVER_NAME_MAX), Edit::new("", IP_MAX));
                self.server_packs = Default::default();
                self.focus = Some(Do::Field(Field::ServerName));
            }
            Page::EditServer => {
                let s = self.server.and_then(|i| mp.list.servers().get(i)).cloned().unwrap_or_default();
                (self.server_name, self.server_ip) = (Edit::new(&s.name, SERVER_NAME_MAX), Edit::new(&s.ip, IP_MAX));
                self.server_packs = s.packs;
                self.focus = Some(Do::Field(Field::ServerName));
            }
            _ => {}
        }
    }

    /// 输入框里按回车点哪个。
    pub(super) fn server_enter(&self) -> Option<Do> {
        let id = match self.page() {
            Page::Direct => Do::DirectJoin,
            _ => return None,
        };
        self.widgets.iter().any(|w| w.id == id && w.active).then_some(id)
    }

    pub(super) fn activate_server(&mut self, g: &mut Gui, o: &mut Options, id: Do) {
        let options = client_options(g, o);
        let default_name = g.tr("selectServer.defaultName");
        let Some(mp) = &mut g.multiplayer else { return };
        let go = |m: &mut Menu, mp: &mut Multiplayer, to: Option<To>| {
            match to {
                None => return,
                Some(To::Address(ip)) if m.page() == Page::Direct => mp.direct(default_name.clone(), &ip, options),
                Some(To::Address(ip)) => mp.join(&ip, options),
                Some(To::Lan(i)) => mp.join_lan(i, options),
            }
            mp.pause();
            // 直接连接页让位：看完断开的原因回到列表页
            m.pages.truncate(m.pages.iter().position(|p| p.0 == Page::Servers).map_or(m.pages.len(), |i| i + 1));
            m.pages.push((Page::Connecting, 0.0));
            m.focus = None;
        };
        match id {
            Do::Server(i) => (self.server, self.lan) = (Some(i), None),
            Do::Lan(i) => (self.server, self.lan) = (None, Some(i)),
            Do::JoinServer => {
                let to = match self.lan {
                    Some(i) => Some(To::Lan(i)).filter(|_| i < mp.lan.len()),
                    None => self.server.and_then(|i| mp.list.servers().get(i)).map(|s| To::Address(s.ip.clone())),
                };
                go(self, mp, to);
            }
            Do::DirectJoin => {
                self.leave_direct(o);
                go(self, mp, Some(To::Address(o.last_mp_ip.clone())));
            }
            // 原版是新开一页，选中的、滚到哪都不留
            Do::RefreshServers => {
                (self.server, self.lan, self.focus) = (None, None, None);
                self.set_scroll(0.0);
                mp.refresh();
            }
            Do::SaveServer => {
                let (mut name, ip) = (self.server_name.text(), self.server_ip.text());
                if name.is_empty() {
                    name = default_name;
                }
                if self.page() == Page::AddServer {
                    mp.add(list::ServerData { packs: self.server_packs, ..list::ServerData::new(name, ip) });
                    (self.server, self.lan) = (None, None);
                } else if let Some(i) = self.server {
                    mp.set_packs(i, self.server_packs);
                    mp.edit(i, name, ip);
                }
                self.back();
            }
            Do::DeleteServer => {
                if let Some(i) = self.server.take() {
                    mp.remove(i);
                }
                self.back();
            }
            Do::ServerPacks => self.server_packs = self.server_packs.next(),
            Do::LeaveServer => mp.leave(),
            Do::ForgetCertificate => mp.forget_certificate(),
            _ => {}
        }
    }

    /// 点了第 `i` 行；`x`、`y` 是相对图标左上角的。返回真是已经处理完。
    pub(super) fn click_server(&mut self, g: &mut Gui, o: &mut Options, i: usize, x: f32, y: f32, double: bool) {
        let icon = (0.0..32.0).contains(&x) && (0.0..32.0).contains(&y);
        let count = g.multiplayer.as_ref().map_or(0, |mp| mp.list.servers().len());
        let up = icon && x < 16.0 && y < 16.0 && i > 0;
        let down = icon && x < 16.0 && y >= 16.0 && i + 1 < count;
        if up || down {
            self.move_server(g, i, if up { i - 1 } else { i + 1 });
            return;
        }
        (self.server, self.lan) = (Some(i), None);
        if double || (icon && x >= 16.0) {
            self.press(g, o, Do::JoinServer);
        }
    }

    /// 把第 `from` 个挪到 `to`，选中它、滚到看得见。
    fn move_server(&mut self, g: &mut Gui, from: usize, to: usize) {
        if let Some(mp) = &mut g.multiplayer {
            mp.swap(from, to);
            (self.server, self.lan) = (Some(to), None);
            self.set_focus(Do::Server(to));
        }
    }

    /// 离开直接连接页：填的地址记下来，照 `DirectJoinServerScreen.removed`。
    pub(super) fn leave_direct(&mut self, o: &mut Options) {
        if self.page() == Page::Direct {
            o.last_mp_ip = self.server_ip.text();
            self.cmds.push(Cmd::Save);
        }
    }

    /// 鼠标在第 `i` 行图标上能点的地方。
    pub(super) fn on_server_icon(&self, i: usize, mouse: (f32, f32), [x, y, ..]: [f32; 4]) -> bool {
        let (x, y) = (mouse.0 - x - 2.0, mouse.1 - y - 2.0);
        let last = !self.widgets.iter().any(|w| w.id == Do::Server(i + 1));
        (0.0..32.0).contains(&x) && (0.0..32.0).contains(&y) && (x >= 16.0 || if y < 16.0 { i > 0 } else { !last })
    }

    /// 选中一行时按 Shift+上下；到头了是普通的方向键。
    pub(super) fn shift_server(&mut self, g: &mut Gui, up: bool) -> bool {
        let (Some(Do::Server(i)), Some(mp)) = (self.focus, &g.multiplayer) else { return false };
        let to = if up { i.checked_sub(1) } else { Some(i + 1).filter(|&n| n < mp.list.servers().len()) };
        if let Some(to) = to {
            self.move_server(g, i, to);
        }
        to.is_some()
    }

    /// 鼠标指着第几行的状态图标或者人数时的提示。
    pub(super) fn server_tip(&self, g: &mut Gui, w: f32) -> Option<(usize, String)> {
        let list = self.list.as_ref()?;
        let (mx, my) = g.mouse;
        if self.page() != Page::Servers || my < list.y0 || my >= list.y1 {
            return None;
        }
        let y = my + self.scroll().floor() - (list.y0 + 2.0);
        let (i, y) = ((y / 36.0).floor(), y.rem_euclid(36.0) - 2.0);
        let i = (i >= 0.0).then_some(i as usize)?;
        let mp = g.multiplayer.as_ref()?;
        mp.list.servers().get(i)?;
        let status = mp.status(i);
        let icon = row_left(w) + ROW - 2.0 - 15.0;
        if (icon..=icon + 10.0).contains(&mx) && (0.0..=8.0).contains(&y) {
            return Some((i, status_icon(status, i, millis(), &|k| g.tr(k)).1));
        }
        let players = match status? {
            Pinged::Successful { status, .. } | Pinged::Incompatible { status: Some(status), .. } => status.players.clone()?,
            _ => return None,
        };
        let right = icon - 5.0;
        let left = right - g.text_width(&status_text(status).0);
        if players.sample.is_empty() || !(left..=right).contains(&mx) || !(0.0..=8.0).contains(&y) {
            return None;
        }
        let mut lines: Vec<String> = players.sample.iter().map(|p| p.name.clone()).collect();
        if lines.len() < players.online.max(0) as usize {
            let more = (players.online as usize - lines.len()).to_string();
            lines.push(crate::options::format(&g.tr("multiplayer.status.and_more"), &[&more]));
        }
        Some((i, lines.join("\n")))
    }

    /// 服务器列表的一行（`ServerSelectionList.OnlineServerEntry`）。
    pub(super) fn draw_server(&self, g: &mut Gui, cv: &mut Canvas, r: [f32; 4], i: usize, hover: bool, focused: bool) {
        let [x, y, w, _] = r;
        let Some(mp) = &g.multiplayer else { return };
        let Some(server) = mp.list.servers().get(i).cloned() else { return };
        let (status, count) = (mp.status(i).cloned(), mp.list.servers().len());
        if self.server == Some(i) {
            outline(cv, r, focused);
        }
        let (cx, cy) = (x + 2.0, y + 2.0);
        g.text(cv, &server.name, cx + 35.0, cy + 1.0, 0xFFFF_FFFF, true);
        let tr = |g: &Gui, c| text(c, &|k| g.tr(k));
        let (motd, color) = match &status {
            None => (String::new(), GRAY),
            Some(Pinged::Successful { status, .. } | Pinged::Incompatible { status: Some(status), .. }) => (tr(g, &status.description), GRAY),
            Some(Pinged::Incompatible { version, status: None }) => (version.clone(), GRAY),
            Some(Pinged::Unreachable(why)) => (tr(g, why), RED),
        };
        for (k, line) in g.wrap(&motd, w - 4.0 - 32.0 - 2.0).iter().take(2).enumerate() {
            g.text(cv, line, cx + 35.0, cy + 12.0 + 9.0 * k as f32, color, true);
        }
        let icon = server.icon.as_deref().and_then(|png| g.server_icon(png));
        if let Some(s) = icon.or_else(|| g.tex("misc/unknown_server")) {
            cv.blit(s, cx, cy, 32.0, 32.0);
        }
        let sx = x + w - 2.0 - 15.0;
        if let Some(s) = g.sprite(&status_icon(status.as_ref(), i, millis(), &|_| String::new()).0) {
            cv.blit(s, sx, cy, 10.0, 8.0);
        }
        let (t, c) = status_text(status.as_ref());
        let tw = g.text_width(&t);
        g.text(cv, &t, sx - tw - 5.0, cy + 1.0, c, true);
        if !hover {
            return;
        }
        cv.fill(cx, cy, cx + 32.0, cy + 32.0, 0xA090_9090);
        let (mx, my) = (g.mouse.0 - cx, g.mouse.1 - cy);
        let on = |left: bool, top: Option<bool>| {
            (0.0..32.0).contains(&mx) && (0.0..32.0).contains(&my) && (mx < 16.0) == left && top.is_none_or(|t| (my < 16.0) == t)
        };
        let mut arrow = |name: &str, lit: bool| {
            if let Some(s) = g.sprite(&format!("server_list/{name}{}", if lit { "_highlighted" } else { "" })) {
                cv.blit(s, cx, cy, 32.0, 32.0);
            }
        };
        arrow("join", on(false, None));
        if i > 0 {
            arrow("move_up", on(true, Some(true)));
        }
        if i + 1 < count {
            arrow("move_down", on(true, Some(false)));
        }
    }
}

/// 连哪里。
enum To {
    Address(String),
    Lan(usize),
}

impl Menu {
    /// 局域网里的一个世界（`ServerSelectionList.NetworkServerEntry`）。
    pub(super) fn draw_lan(&self, g: &mut Gui, cv: &mut Canvas, r: [f32; 4], i: usize, focused: bool) {
        let Some(s) = g.multiplayer.as_ref().and_then(|mp| mp.lan.get(i)).cloned() else { return };
        if self.lan == Some(i) {
            outline(cv, r, focused);
        }
        let (x, y) = (r[0] + 2.0 + 32.0 + 3.0, r[1] + 2.0);
        let title = g.tr("lanServer.title");
        g.text(cv, &title, x, y + 1.0, 0xFFFF_FFFF, true);
        g.text(cv, &s.motd, x, y + 12.0, GRAY, true);
        g.text(cv, &s.address.to_string(), x, y + 23.0, GRAY, true);
    }
}

/// 「正在扫描」和跳动的点（`LANHeader`、`LoadingDotsWidget`）。
pub(super) fn draw_lan_header(g: &mut Gui, cv: &mut Canvas, [x, y, w, _]: [f32; 4], label: &str) {
    // `LoadingDotsText`：300 毫秒一帧
    let dots = ["O o o", "o O o", "o o O", "o O o"][(millis() / 300 % 4) as usize];
    let mut line = |t: &str, y: f32, color: u32| {
        let left = (x + w / 2.0 - g.text_width(t) / 2.0).floor();
        g.text(cv, t, left, y, color, true);
    };
    line(label, y + 2.0 + 2.0, 0xFFFF_FFFF);
    line(dots, y + 2.0 + 17.0, GRAY);
}

/// 一行的左边。
pub(super) fn row_left(w: f32) -> f32 {
    (w / 2.0).floor() - (ROW / 2.0).floor()
}

/// 报给服务器的名字和设置；登录了账号的带上账号。
pub(super) fn client_options(g: &Gui, o: &Options) -> protocol::ClientOptions {
    let me = g.login.as_ref().map_or_else(|| protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME), crate::who);
    let signed_in = g.login.as_ref().is_some_and(|l| l.account().is_some());
    let given = g.multiplayer.as_ref().and_then(|mp| mp.name.as_ref()).filter(|_| !signed_in);
    let mut c = protocol::ClientOptions::new(given.unwrap_or(&me.name));
    if signed_in {
        c.id = me.id;
    }
    c.joiner = g.login.as_ref().and_then(|l| l.joiner()).map(|j| std::sync::Arc::new(j) as _);
    c.information.language = o.language.clone();
    // 服务器按它和自己的视距里小的那个给区块
    c.information.view_distance = o.render_distance as u8;
    // 照原版设置 `allowServerListings` 的默认值
    c.information.allows_listing = true;
    c
}
