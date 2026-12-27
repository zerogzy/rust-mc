//! 光影包选项界面的说明面板、导入导出和标题下面的提示（openspec shader-option-files）。
//! 照 Iris 82c5f0ad net/irisshaders/iris/gui/{screen/ShaderPackScreen,element/ShaderPackOptionList,GuiUtil,FileDialogUtil}.java。
//! 改动：选文件窗口用系统的 comdlg32（Iris 用 SDL）；图标自己画（不带 Iris 的贴图）；提示用时刻算，不数刻。

use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// 停过 10 刻才出（`hoveredElementCommentTimer > 10`）。
const HOVER: Duration = Duration::from_millis(550);
/// 提示留 100 刻。
const NOTICE: Duration = Duration::from_secs(5);
const PANEL_WIDTH: f32 = 314.0;

/// 选好了路径要办的事；取消了不叫。
pub(super) type Chosen = Box<dyn FnOnce(PathBuf) + Send>;

pub(super) struct PackFiles {
    /// 光影包和选项文件在哪
    pub dir: PathBuf,
    /// 弹选文件窗口：存还是开、一开始指着哪个文件、选好了做什么。测试换成假的。
    pub ask: fn(bool, PathBuf, Chosen),
    /// 等着导入的文件；离开界面就不要了
    importing: Option<Receiver<PathBuf>>,
    /// 这一帧拖进来的
    dropped: Vec<PathBuf>,
    notice: Option<(String, Instant)>,
    /// 鼠标停在哪一格、从什么时候起
    hover: Option<(Do, Instant)>,
}

impl Default for PackFiles {
    fn default() -> Self {
        Self { dir: crate::shaderpacks::dir(), ask: ask_system, importing: None, dropped: Vec::new(), notice: None, hover: None }
    }
}

/// 说明面板：名字、折好行的说明、位置。
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Panel {
    pub title: String,
    pub body: Vec<String>,
    pub r: [f32; 4],
}

impl PackFiles {
    /// 重新打开界面：等着的导入、提示都不要了。
    pub fn reopen(&mut self) {
        (self.importing, self.notice, self.hover) = (None, None, None);
        self.dropped.clear();
    }

    pub fn drop_file(&mut self, file: PathBuf) {
        self.dropped.push(file);
    }

    pub fn notice(&self, now: Instant) -> Option<&str> {
        self.notice.as_ref().filter(|n| now.saturating_duration_since(n.1) < NOTICE).map(|n| n.0.as_str())
    }

    fn say(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), Instant::now()));
    }

    /// 选项文件：`<包名>.txt`。
    fn config(&self, pack: &str) -> PathBuf {
        self.dir.join(format!("{pack}.txt"))
    }

    /// 导入、导出按钮。
    pub fn press(&mut self, export: bool, pack: &str, fullscreen: bool) {
        // 全屏时弹窗口会出毛病（Iris issue 1258）
        if fullscreen {
            return self.say("§c§l请先禁用全屏！");
        }
        let config = self.config(pack);
        if export {
            let from = config.clone();
            (self.ask)(true, config, Box::new(move |to| {
                if let Err(e) = shaderpack::options::export_config(&from, &to) {
                    println!("导出光影设置：{e}");
                }
            }));
        } else {
            let (tx, rx) = channel();
            self.importing = Some(rx);
            (self.ask)(false, config, Box::new(move |p| drop(tx.send(p))));
        }
    }

    /// 选好了的、拖进来的文件：读出来的一张表。
    fn incoming(&mut self) -> Option<std::collections::BTreeMap<String, String>> {
        let mut files = std::mem::take(&mut self.dropped);
        files.extend(self.importing.as_ref().and_then(|r| r.try_recv().ok()));
        if files.len() > 1 {
            self.say("§c§o无法导入多个光影设置文件！");
            return None;
        }
        let file = files.pop()?;
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // 选好以后文件没了也算失败，不能当成空的
        match std::fs::metadata(&file).map_err(|e| e.to_string()).and_then(|_| shaderpack::options::read_config(&file).map_err(|e| e.0)) {
            Ok(v) => {
                self.say(format!("§e§o已从“{name}”导入光影设置"));
                Some(v)
            }
            Err(e) => {
                println!("导入光影设置 {}：{e}", file.display());
                self.say(format!("§c§o导入光影设置文件“{name}”失败"));
                None
            }
        }
    }

    /// 鼠标这时候停在 `cell` 上（不在格子上是 `None`）；返回要不要出它的说明。
    fn hovering(&mut self, cell: Option<Do>, now: Instant) -> bool {
        match (cell, self.hover) {
            (Some(c), Some((old, since))) if c == old => now.saturating_duration_since(since) >= HOVER,
            _ => {
                self.hover = cell.map(|c| (c, now));
                false
            }
        }
    }
}

impl Menu {
    /// 摆控件之前叫：选好了的文件读进来。
    pub(super) fn poll_pack_files(&mut self) {
        if self.page() == Page::PackOptions
            && let Some(file) = self.pack_files.incoming()
            && let Some(pack) = crate::shaderpacks::current()
        {
            self.pack_edits = shaderpack::menu::import(&pack, &file);
        }
    }

    /// 现在该出的说明面板；`cell` 是鼠标下面的控件。
    pub(super) fn pack_panel(&mut self, g: &mut Gui, o: &Options, cell: Option<Do>, now: Instant) -> Option<Panel> {
        use shaderpack::menu::Cell;
        let cell = cell.filter(|c| matches!(c, Do::PackCell(_)));
        let ripe = self.pack_files.hovering(cell, now);
        let Some(Do::PackCell(i)) = cell.filter(|_| ripe) else { return None };
        let (_, view) = self.pack_view(o)?;
        let (title, comment) = match view.cells.into_iter().nth(i as usize)? {
            Cell::Link { label, comment, .. } => (label, comment?),
            Cell::Profile { comment, .. } => ("预设".into(), comment?),
            Cell::Option(c) => (c.label, c.comment?),
            Cell::Empty => return None,
        };
        let body: Vec<String> = sentences(&comment).into_iter().flat_map(|s| wrap(g, s, PANEL_WIDTH - 8.0)).collect();
        if body.is_empty() {
            return None;
        }
        let h = (18.0 + body.len() as f32 * 10.0).max(50.0);
        Some(Panel { title, body, r: [(g.size.0 / 2.0).floor() - 157.0, g.size.1 - (h + 4.0), PANEL_WIDTH, h] })
    }
}

/// 一句一行：去掉末尾的一个句号，按「. 」断开。
fn sentences(s: &str) -> Vec<&str> {
    let s = s.strip_suffix('.').unwrap_or(s);
    let mut v: Vec<&str> = s.split(". ").map(|p| p.trim_start_matches(' ')).collect();
    while v.last().is_some_and(|p| p.is_empty()) {
        v.pop();
    }
    v
}

/// 带 § 格式码的折行：格式码不占宽，折到下一行的接着用原来的样子。
fn wrap(g: &mut Gui, s: &str, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in s.split('\n') {
        let (mut line, mut start) = (String::new(), 0);
        for c in para.chars() {
            line.push(c);
            if fmt_width(g, &line) <= width || line[start..].chars().count() < 2 {
                continue;
            }
            let cut = match line[start..].rfind(' ') {
                Some(i) if i > 0 && c != ' ' && c.is_ascii() => start + i,
                _ => line.len() - c.len_utf8(),
            };
            let style = style_at(&line[..cut]);
            let rest = format!("{style}{}", line[cut..].trim_start());
            line.truncate(cut);
            out.push(std::mem::replace(&mut line, rest));
            start = style.len();
        }
        out.push(line);
    }
    out
}

/// 写到这里还管着后面的格式码：颜色码和 §r 清掉前面的。
fn style_at(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '§' {
            continue;
        }
        match it.next() {
            Some('r' | 'R') => out.clear(),
            Some(k) if k.is_ascii_hexdigit() => out = format!("§{k}"),
            Some(k) => out.extend(['§', k]),
            None => {}
        }
    }
    out
}

pub(super) fn draw_panel(g: &mut Gui, cv: &mut Canvas, p: &Panel) {
    let [x, y, w, h] = p.r;
    const BORDER: u32 = 0xDEDE_DEDE;
    cv.fill(x, y, x + w, y + 1.0, BORDER);
    cv.fill(x, y + h - 1.0, x + w, y + h, BORDER);
    cv.fill(x, y + 1.0, x + 1.0, y + h - 1.0, BORDER);
    cv.fill(x + w - 1.0, y + 1.0, x + w, y + h - 1.0, BORDER);
    cv.fill(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0, 0xDE00_0000);
    fmt_draw(g, cv, &p.title, x + 4.0, y + 4.0, 0xFFFF_FFFF);
    for (i, l) in p.body.iter().enumerate() {
        fmt_draw(g, cv, l, x + 4.0, y + 16.0 + i as f32 * 10.0, 0xFFFF_FFFF);
    }
}

/// 导入（箭头朝下）、导出（朝上）的 7×8 小图标：箭头和下面的托盘。指着的时候导入蓝、导出橙（Iris 的提示字的颜色）。
pub(super) fn draw_icon(cv: &mut Canvas, x: f32, y: f32, export: bool, lit: bool) {
    const DOWN: [u8; 5] = [0b0001000, 0b0001000, 0b0111110, 0b0011100, 0b0001000];
    const TRAY: [u8; 3] = [0b1000001, 0b1000001, 0b1111111];
    let color = match (lit, export) {
        (false, _) => 0xFFFF_FFFF,
        (true, false) => 0xFF4D_A6FF,
        (true, true) => 0xFFFC_7D3D,
    };
    let arrow = |r: usize| if export { DOWN[4 - r] } else { DOWN[r] };
    for (row, bits) in (0..5).map(arrow).chain(TRAY).enumerate() {
        for col in (0..7).filter(|c| bits >> (6 - c) & 1 == 1) {
            let (px, py) = (x + col as f32, y + row as f32);
            cv.fill(px, py, px + 1.0, py + 1.0, color);
        }
    }
}

/// 弹系统的选文件窗口；窗口开着的时候再点不管。在另一个线程等，游戏照画。
fn ask_system(save: bool, start: PathBuf, done: Chosen) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::AcqRel) {
        return;
    }
    let run = move || {
        let path = choose_file(save, &start);
        OPEN.store(false, Ordering::Release);
        if let Some(p) = path {
            done(p);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("选文件".into()).spawn(run) {
        OPEN.store(false, Ordering::Release);
        println!("开不了选文件窗口：{e}");
    }
}

#[cfg(windows)]
fn choose_file(save: bool, start: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // 筛选：显示的字、式样各以 0 结尾，最后再一个 0
    let filter = wide("光影设置（.txt）\0*.txt\0");
    let title = wide(if save { "导出光影设置" } else { "导入光影设置" });
    let dir: Vec<u16> = start.parent()?.as_os_str().encode_wide().chain([0]).collect();
    let ext = wide("txt");
    let mut file: Vec<u16> = start.file_name()?.encode_wide().collect();
    file.resize(32768, 0);
    let flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
    let mut a = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrInitialDir: dir.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        Flags: flags,
        ..Default::default()
    };
    // SAFETY：指着的几块内存都活到调用返回，文件名那块够 nMaxFile 个字
    let ok = unsafe { if save { GetSaveFileNameW(&mut a) } else { GetOpenFileNameW(&mut a) } };
    if ok == 0 {
        // SAFETY：只读上一次调用留下的错误码
        let e = unsafe { CommDlgExtendedError() };
        if e != 0 {
            println!("选文件窗口出错：{e:#x}");
        }
        return None;
    }
    let n = file.iter().position(|&c| c == 0)?;
    Some(std::ffi::OsString::from_wide(&file[..n]).into())
}

#[cfg(not(windows))]
fn choose_file(_: bool, _: &Path) -> Option<PathBuf> {
    println!("这个系统上还没有选文件窗口");
    None
}

#[cfg(test)]
impl Menu {
    /// 测试用：选项文件在 `dir`，选文件窗口换成 `ask`。
    pub fn test_pack_files(&mut self, dir: &Path, ask: fn(bool, PathBuf, Box<dyn FnOnce(PathBuf) + Send>)) {
        (self.pack_files.dir, self.pack_files.ask) = (dir.into(), ask);
    }

    /// 测试用：鼠标在现在的位置上，`now` 那一刻面板上的名字、说明和位置。
    pub fn test_panel(&mut self, g: &mut Gui, o: &Options, now: Instant) -> Option<(String, Vec<String>, [f32; 4])> {
        self.layout(g, o);
        let cell = self.hit(g.mouse.0, g.mouse.1).map(|i| self.widgets[i].id);
        self.pack_panel(g, o, cell, now).map(|p| (p.title, p.body, p.r))
    }

    /// 测试用：`now` 那一刻标题下面的提示。
    pub fn test_notice(&mut self, g: &mut Gui, o: &Options, now: Instant) -> Option<String> {
        self.layout(g, o);
        self.pack_files.notice(now).map(str::to_string)
    }
}
