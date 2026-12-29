//! 菜单：标题画面、暂停、设置、按键绑定、世界列表……（布局、贴图、操作照原版 26.3 的 Screen / AbstractWidget / AbstractSelectionList）。
//!
//! 做法：页面是一个栈；当前页面的控件每次用之前按设置重新摆一遍（pages.rs），不留旧状态。
//! 菜单自己只改 Options 和自己的输入框，其余的事（开世界、换窗口模式、放声音）以 Cmd 交给 main。

pub mod area;
mod debug;
pub mod dialog;
pub mod edit;
pub mod packs;
mod pack_files;
mod pages;
mod servers;
pub mod world_opts;

use std::path::Path;
use std::time::Instant;

use winit::keyboard::KeyCode;
use winit::window::CursorIcon;

use super::Gui;
use super::canvas::Canvas;
use crate::options::{Act, Bind, Opt, Options};
use crate::save;
use edit::{Edit, Reply};
use modapi::client::key::{KeyConflictContext, KeyModifier};
use modapi::client::preset_editor::{EditScreen, EditWidget};
use serde_json::Value;
use sim::commands::Line;
use sim::commands::dialog::{After, Dialogs};
use sim::gamerules::{Difficulty, Rule};
use std::collections::HashMap;
use std::sync::Arc;
use ::game::world_options::WorldEdits;
use world_opts::WorldOpt;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Title,
    Pause,
    Options,
    Video,
    Sound,
    Controls,
    Mouse,
    Keys,
    Access,
    Language,
    Skin,
    /// 世界选项和它的弹窗、子页面（world-options）。
    World,
    LockDifficulty,
    GameRules,
    DiscardRules,
    Restrictions,
    Worlds,
    Create,
    Edit,
    Delete,
    Message,
    /// 装着的模组和它们的设置界面（mod-client-events）。
    Mods,
    /// 光影包的选项（shaderpack-options）。
    PackOptions,
    /// 选资源包（texture-packs-out，见 `packs.rs`）。
    ResourcePacks,
    /// 问一句，是或否（ConfirmScreen）。
    Confirm,
    /// 登录、选角色、退出（account-client）。
    Account,
    /// 多人游戏的几页（multiplayer-screens）。
    Servers,
    Direct,
    AddServer,
    EditServer,
    DeleteServer,
    Connecting,
    /// 问要不要装服务器的资源包（server-resource-pack）。
    ServerPack,
    /// 连上了，还没有接上世界。
    Joined,
    /// 正在打开单人的世界（见 `loading.rs`）。
    Loading,
    /// F3 + F6（见 `debug.rs`）。
    Debug,
    Disconnected,
    /// 对话框、它的提醒、要先问一句的、等回应的（开了多少刻），见 `dialog.rs`。
    Dialog,
    DialogWarning,
    DialogAsk,
    Waiting(u8),
}

/// 确认界面问的是什么。
#[derive(Clone, PartialEq, Debug)]
enum Asking {
    /// 选不兼容的资源包。
    Select(String),
    /// 把拖进来的文件复制进资源包文件夹。
    Drop(Vec<std::path::PathBuf>),
}

impl Page {
    /// 界面事件里的名字（mod-client-events）。
    pub fn id(self) -> &'static str {
        use Page::*;
        match self {
            Title => "minecraft:menu/title",
            Pause => "minecraft:menu/pause",
            Options => "minecraft:menu/options",
            Video => "minecraft:menu/video",
            Sound => "minecraft:menu/sound",
            Controls => "minecraft:menu/controls",
            Mouse => "minecraft:menu/mouse",
            Keys => "minecraft:menu/keys",
            Access => "minecraft:menu/access",
            Language => "minecraft:menu/language",
            Skin => "minecraft:menu/skin",
            World => "minecraft:menu/world",
            LockDifficulty => "minecraft:menu/lock_difficulty",
            GameRules => "minecraft:menu/game_rules",
            DiscardRules => "minecraft:menu/discard_game_rules",
            Restrictions => "minecraft:menu/restrictions",
            Worlds => "minecraft:menu/worlds",
            Create => "minecraft:menu/create",
            Edit => "minecraft:menu/edit",
            Delete => "minecraft:menu/delete",
            Message => "minecraft:menu/message",
            Mods => "minecraft:menu/mods",
            PackOptions => "minecraft:menu/shaderpack_options",
            ResourcePacks => "minecraft:menu/resource_packs",
            Confirm => "minecraft:menu/confirm",
            Account => "minecraft:menu/account",
            Servers => "minecraft:menu/join_multiplayer",
            Direct => "minecraft:menu/direct_join_server",
            AddServer | EditServer => "minecraft:menu/manage_server",
            DeleteServer => "minecraft:menu/delete_server",
            Connecting | Joined => "minecraft:menu/connect",
            Loading => "minecraft:menu/level_loading",
            Debug => "minecraft:menu/debug_options",
            ServerPack => "minecraft:menu/server_resource_pack",
            Disconnected => "minecraft:menu/disconnected",
            Dialog => "minecraft:menu/dialog",
            DialogWarning => "minecraft:menu/dialog_warning",
            DialogAsk => "minecraft:menu/dialog_confirm",
            Waiting(_) => "minecraft:menu/waiting_for_response",
        }
    }

    /// --ui-test 用的名字。
    pub fn parse(s: &str) -> Option<Self> {
        use Page::*;
        let all = [
            Title, Pause, Options, Video, Sound, Controls, Mouse, Keys, Access, Language, Skin, World, GameRules, Restrictions, Worlds, Create, Edit, Delete, Mods, PackOptions, ResourcePacks, Account, Servers,
            Direct, AddServer, Debug,
        ];
        all.into_iter().find(|p| format!("{p:?}").eq_ignore_ascii_case(s))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Field {
    Search,
    Name,
    Seed,
    /// 预设自己的选项里的输入框（编号由编辑器定，earth-mod D4）。
    Preset(u8),
    LangSearch,
    /// 游戏规则页的搜索框、一条整数规则的框。
    RuleSearch,
    DebugSearch,
Rule(Rule),
    PackSearch,
    /// 登录页的三个框。
    Address,
    Email,
    Password,
    /// 服务器的名字、地址。
    ServerName,
    ServerIp,
    /// 对局域网开放的端口。
    Port,
    /// 对话框的第几个输入。
    Dialog(u16),
}

/// 控件做什么；也当控件的身份用（焦点、悬停）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do {
    None,
    Open(Page),
    Back,
    Resume,
    QuitToTitle,
    Quit,
    ShaderPanel,
    Opt(Opt),
    Field(Field),
    Bind(Act),
    ResetBind(Act),
    /// 模组按键（下标是 `ClientContent::keys` 里的位置，mod-client-ui D3）。
    BindMod(u16),
    ResetBindMod(u16),
    ResetAllKeys,
    Lang(usize),
    ApplyLang,
    World(usize),
    Play,
    NewWorld,
    Recreate,
    EditWorld,
    AskDelete,
    Delete,
    Tab(u8),
    GameMode,
    /// 新世界的难度。
    Difficulty,
    /// “允许作弊”开关。
    Cheats,
    MapType,
    /// 预设自己的选项里的按钮（编号由编辑器定，earth-mod D4）。
    Preset(u8),
    Create,
    SaveName,
    ResetIcon,
    OpenFolder,
    Backup,
    BackupFolder,
    /// 打开第几个登记的设置界面（mod-client-events）。
    ModConfig(u16),
    /// 光影包选项界面这一屏的第几格。
    PackCell(u16),
    /// 从子屏回上一屏。
    PackBack,
    PackImport,
    PackExport,
    PackReset,
    PackApply,
    PackCancel,
    /// 世界选项页上换一项的值。
    WorldOpt(WorldOpt),
    /// "应用更改"；锁难度的弹窗里点"是"。
    WorldApply,
    LockYes,
    /// 翻一条布尔规则；"完成"；确认丢掉改动。
    Rule(Rule),
    RulesDone,
    DiscardYes,
    /// 打开资源包文件夹。
    PackFolder,
    /// 确认界面的"是"。
    Yes,
    SignIn,
    /// 不等了。
    CancelSignIn,
    /// 选第几个角色。
    Profile(usize),
    SignOut,
    /// 用浏览器打开账号站。
    AccountSite,
    /// 对话框的第几个按钮、输入、正文里的文字和物品；标题旁边的提醒按钮。
    Dialog(u16),
    DialogInput(u16),
    DialogText(u16),
    DialogItem(u16),
    DialogInfo,
    /// 对话框带出来的确认页上的回答。
    Answer(dialog::Answer),
    /// 不等回应了。
    Waited,
    /// 暂停界面上数据包加的按钮。
    PauseDialog,
    /// 选中服务器列表的第几个。
    Server(usize),
    /// 选中局域网里的第几个（openspec 变更 open-to-lan）。
    Lan(usize),
    JoinServer,
    DirectJoin,
    SaveServer,
    /// 换一种对待服务器资源包的办法。
    ServerPacks,
    DeleteServer,
    RefreshServers,
    /// 取消连接、断开、看完断开的原因。
    LeaveServer,
    ForgetCertificate,
    /// F3 里的一项换成什么；换成现成的一套。
    DebugEntry(&'static str, crate::f3::Status),
    DebugProfile(crate::f3::Profile),
}

/// 光影包选项的一格怎么画（Iris BaseOptionElementWidget、LinkElementWidget）。
#[derive(Clone, Copy, PartialEq)]
struct PackLook {
    /// 名字、值的颜色
    name: u32,
    value: u32,
    /// 放值的那一块最少多宽；负数：整格去掉名字以后都给它（预设）
    min: f32,
    slider: bool,
    /// 滑块的位置 0 到 1；负数是不画
    knob: f32,
    /// 进子屏的按钮
    link: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
}

#[derive(Clone, Copy, PartialEq)]
enum KeyLook {
    Plain,
    /// 正在等按键。
    Capturing,
    /// 和别的键重了。
    Clash,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text(u32, Align),
    Header,
    Button,
    Icon(&'static str),
    Slider(Opt),
    Key(KeyLook),
    Edit(Field),
    Tab(bool),
    Lang,
    World(usize),
    Server(usize),
    Lan(usize),
    /// 「正在扫描」那一行。
    LanHeader,
    Pack(PackLook),
    /// 光影包选项的导入（假）、导出（真）
    PackFile(bool),
    /// 难度的锁（`LockIconButton`）：锁着没有。
    Lock(bool),
    /// 什么也不画，只为了整行都有提示。
    Row,
    /// 对话框的（`dialog.rs`）：居中的几行带颜色的字（是不是带内边距、能选中的框）、提醒按钮、物品、勾选框、滑条、多行输入框。
    Words(bool),
    Info,
    Item,
    Check(bool),
    Slide,
    Area,
}

struct Widget {
    id: Do,
    kind: Kind,
    label: String,
    /// 带颜色的字；空的用 `label`。
    lines: Vec<Line>,
    /// 光影包选项那一格的值
    aux: String,
    /// x y w h；列表里的是没滚动时的位置。
    r: [f32; 4],
    active: bool,
    /// 带 § 格式码的是已经折好行的，照画。
    tip: Option<String>,
    list: bool,
    /// 滑块位置。
    value: f32,
    /// 按钮上的字换个颜色；None 照平常的（能点白、不能点灰）。
    ink: Option<u32>,
}

/// 测试里看一个控件（[`Menu::test_detail`]）。
#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub struct TestWidget {
    pub id: String,
    pub active: bool,
    pub label: String,
    pub aux: String,
    pub tip: Option<String>,
    pub r: [f32; 4],
}

impl Widget {
    fn usable(&self) -> bool {
        self.active && !self.inert()
    }

    /// 只是字，点不着。
    fn inert(&self) -> bool {
        matches!(self.kind, Kind::Text(..) | Kind::Header | Kind::LanHeader | Kind::Words(false))
    }
}

/// 滚动列表（AbstractSelectionList）。
struct List {
    y0: f32,
    y1: f32,
    /// 行的右边；滚动条在它右边 8 像素。
    right: f32,
    content: f32,
    rate: f32,
    /// 不画底和两条分隔线（ScrollableLayout）。
    plain: bool,
}

impl List {
    fn max_scroll(&self) -> f32 {
        (self.content - (self.y1 - self.y0)).max(0.0)
    }

    fn thumb(&self) -> f32 {
        let h = self.y1 - self.y0;
        (h * h / self.content).floor().clamp(32.0, (h - 8.0).max(32.0))
    }
}

pub struct NewWorld {
    pub name: String,
    pub seed: i64,
    pub creative: bool,
    /// 允许作弊（`LevelSettings.allowCommands`）。
    pub allow_commands: bool,
    pub difficulty: Difficulty,
    /// 世界预设的 id。
    pub preset: String,
    /// 生成器的设置（预设自己的选项填的，earth-mod D4）；None = 用预设里的。
    pub settings: Option<Value>,
}

/// 一个预设自己的选项：编辑器和它的输入框（编号，内容）。
struct Form {
    screen: Box<dyn EditScreen>,
    boxes: Vec<(u8, Edit)>,
}

impl Form {
    fn new(screen: Box<dyn EditScreen>) -> Self {
        let mut f = Self { screen, boxes: Vec::new() };
        f.fill();
        f
    }

    /// 按编辑器说的重新填输入框。
    fn fill(&mut self) {
        let boxes = self.screen.widgets().into_iter().filter_map(|w| match w {
            EditWidget::EditBox { id, max, .. } => Some((id, Edit::new(&self.screen.text(id), max))),
            _ => None,
        });
        self.boxes = boxes.collect();
    }
}

/// 交给 main 做的事。
pub enum Cmd {
    Click,
    Resume,
    QuitToTitle,
    Quit,
    ShaderPanel,
    /// 打开世界（目录名）；new = 新建。
    Open { dir: String, new: Option<NewWorld> },
    /// 设置改了，马上生效。
    Changed(Opt),
    /// 存设置文件。
    Save,
    /// 换了语言。
    Language,
    Copy(String),
    /// 光影包选项点了应用：攒着的改动；`reset` 是全部回默认。
    PackOptions { edits: shaderpack::menu::Edits, reset: bool },
    /// 世界选项点了应用。
    World(WorldEdits),
    /// 游戏规则点了完成：改了的几条。
    GameRules(Vec<(Rule, i32)>),
    /// 资源包选好了：编号，最上面的在最前（有没有变由 main 看）。
    ResourcePacks(Vec<String>),
    /// 对话框的按钮要执行一行命令（不带 `/`）：查一查，结果交给 [`Menu::command_checked`]。
    Check { line: String, after: After },
    /// 执行一行命令（不带 `/`）。
    Run(String),
    /// 打开聊天框，填上这些字。
    Suggest(String),
    /// 用浏览器打开。
    OpenUrl(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Slider(Opt),
    Scroll,
    Select(Field),
    /// 光影包选项里第几格的滑条
    PackSlider(u16),
    /// 对话框的第几个输入：滑条，多行输入框里选字。
    DialogSlide(u16),
    DialogArea(u16),
}

/// 账号服务器的地址、密码最长多少字。
const ADDRESS_MAX: usize = 256;
const PASSWORD_MAX: usize = 256;

pub struct Menu {
    pub in_world: bool,
    pages: Vec<(Page, f32)>,
    widgets: Vec<Widget>,
    list: Option<List>,
    focus: Option<Do>,
    /// 键盘选中滑块后按回车才能用方向键调（AbstractSliderButton.canChangeValue）。
    slider_edit: bool,
    drag: Option<Drag>,
    /// 等着绑的键。
    capture: Option<Act>,
    /// 等着绑的模组按键。
    capture_mod: Option<u16>,
    /// 等模组按键的绑定时先按下的修饰键。
    capture_held: Option<KeyCode>,
    last_click: Option<(Do, Instant)>,
    opened: Instant,
    pub cmds: Vec<Cmd>,
    devices: Vec<String>,
    packs: Vec<String>,
    /// 视距这类拖动时不马上生效，松手才算。
    pending: Option<Opt>,
    /// 光影包选项：攒着没应用的改动，和一路点进来的子屏。
    pack_edits: shaderpack::menu::Edits,
    pack_nav: Vec<String>,
    pack_files: pack_files::PackFiles,
    /// 资源包选择界面；开着那一页才有。
    choosing: Option<Box<packs::Packs>>,
    pack_search: Edit,
    asking: Option<Asking>,

    worlds: Vec<save::Info>,
    /// 和 `worlds` 一一对应的图标（PNG）；没有的画默认的。
    icons: Vec<Option<Vec<u8>>>,
    selected: Option<usize>,
    search: Edit,
    name: Edit,
    seed: Edit,
    /// 地图类型：登记的世界预设里的第几个。
    preset: usize,
    /// 选过的预设自己的选项（有编辑器的才有）；换走再换回来，填的还在。
    forms: HashMap<usize, Form>,
    creative: bool,
    /// 新世界的难度。
    difficulty: Difficulty,
/// “允许作弊”开关；None = 没动过，跟着游戏模式（`WorldCreationUiState.isAllowCommands`）。
    cheats: Option<bool>,
    tab: u8,
    langs: Vec<(String, String)>,
    lang: usize,
    lang_search: Edit,
    debug_search: Edit,
    address: Edit,
    email: Edit,
    password: Edit,
    server_name: Edit,
    server_ip: Edit,
    /// 添加、编辑页上选的。
    server_packs: crate::multiplayer::list::PackStatus,
    /// 选中服务器列表的第几个。
    server: Option<usize>,
    /// 选中局域网里的第几个；和 `server` 最多有一个。
    lan: Option<usize>,
    /// 世界选项页的端口框。
    port: Edit,
    /// 端口框里写的能不能用。
    port_state: world_opts::PortState,
    /// 刚打开、还没准备好的页（`open` 拿不到可变的 `Gui`，下次重摆时准备）。
    opening: Option<Page>,
    message: (String, String),
    splash: String,
    /// 游戏标题大字。
    logo: String,

    /// 世界现在的样子，处理输入前由 main 填；不在世界里是 None。
    /// 加载画面上的东西，main 每帧换。
    pub loading: crate::loading::Screen,
    pub world: Option<::game::world_options::WorldOptions>,
    /// 世界选项页上攒着的改动。
    edits: Option<WorldEdits>,
    /// 游戏规则页。
    rules: Option<world_opts::Rules>,
    /// 弹窗的底板；前 `under` 个控件是弹窗下面那一页的，只画，点不到。
    popup: Option<[f32; 4]>,
    under: usize,

    /// 载入了的对话框，main 每刻换成最新的。
    pub library: Arc<Dialogs>,
    /// 页栈里的对话框、确认页，和栈里的次序一样。
    shown: Vec<dialog::Open>,
    asks: Vec<dialog::Ask>,}

impl Menu {
    /// 标题画面；fade = 控件淡入（只有启动后第一次）。
    pub fn title(g: &mut Gui, o: &Options, fade: bool) -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as usize / 1000);
        let s = g.splashes();
        let mut m = Self::new(Page::Title, false);
        m.splash = if o.hide_splash || s.is_empty() { String::new() } else { s[t % s.len()].clone() };
        m.logo = o.game_title.clone();
        if !fade && let Some(t) = m.opened.checked_sub(std::time::Duration::from_secs(5)) {
            m.opened = t;
        }
        m
    }

    /// 从服务器的世界回来：服务器列表；断开的、正在换服务器的还盖着那一页（它关掉时列表自己接着查）。
    pub fn left_server(g: &mut Gui, o: &Options) -> Self {
        use crate::multiplayer::Link;
        let mut m = Self::title(g, o, false);
        m.pages.push((Page::Servers, 0.0));
        match g.multiplayer.as_ref().map(|mp| &mp.link) {
            Some(Link::Failed(_)) => m.pages.push((Page::Disconnected, 0.0)),
            Some(Link::Connecting(..)) => m.pages.push((Page::Connecting, 0.0)),
            _ => m.opening = Some(Page::Servers),
        }
        m
    }

    /// 正在玩的服务器叫换到这里去：开始连，然后由调用方关世界。
    pub fn transfer(g: &mut Gui, o: &Options, host: &str, port: u16) {
        let options = servers::client_options(g, o);
        if let Some(mp) = &mut g.multiplayer {
            mp.transfer(host, port, options);
        }
    }

    pub fn pause() -> Self {
        Self::new(Page::Pause, true)
    }

    fn new(page: Page, in_world: bool) -> Self {
        Self {
            in_world,
            pages: vec![(page, 0.0)],
            widgets: Vec::new(),
            list: None,
            focus: None,
            slider_edit: false,
            drag: None,
            capture: None,
            capture_mod: None,
            capture_held: None,
            last_click: None,
            opened: Instant::now(),
            cmds: Vec::new(),
            devices: Vec::new(),
            packs: Vec::new(),
            pending: None,
            pack_edits: Default::default(),
            pack_files: Default::default(),
            pack_nav: Vec::new(),
            choosing: None,
            pack_search: Edit::new("", 32),
            asking: None,
            worlds: Vec::new(),
            icons: Vec::new(),
            selected: None,
            search: Edit::new("", 100),
            name: Edit::new("", 32),
            seed: Edit::new("", 32),
            preset: 0,
            forms: HashMap::new(),
            creative: false,
            difficulty: Difficulty::default(),
            cheats: None,
            tab: 0,
            langs: Vec::new(),
            lang: 0,
            lang_search: Edit::new("", 50),
            debug_search: Edit::new("", 32),
            address: Edit::new("", ADDRESS_MAX),
            email: Edit::new("", 100),
            password: Edit::secret(PASSWORD_MAX),
            server_name: Edit::new("", servers::SERVER_NAME_MAX),
            server_ip: Edit::new("", servers::IP_MAX),
            server_packs: Default::default(),
            server: None,
            lan: None,
            port: Edit::new("", 32),
            port_state: Default::default(),
            opening: None,
            message: Default::default(),
            splash: String::new(),
            logo: String::new(),
            loading: Default::default(),
            world: None,
            edits: None,
            rules: None,
            popup: None,
            under: 0,
            library: Default::default(),
            shown: Vec::new(),
            asks: Vec::new(),        }
    }

    pub fn page(&self) -> Page {
        self.pages.last().map_or(Page::Title, |p| p.0)
    }

    /// 页栈有几层。
    pub fn depth(&self) -> usize {
        self.pages.len()
    }

    /// 鼠标是不是在一个能用的控件或滚动条上（按上次摆的位置）。
    pub fn pointing(&self, g: &Gui) -> bool {
        let (mx, my) = g.mouse;
        self.on_scrollbar(mx, my) || self.hit(mx, my).is_some_and(|i| self.widgets[i].active) || self.on_pack()
    }

    /// 鼠标在资源包图标上能点的地方。
    fn on_pack(&self) -> bool {
        self.page() == Page::ResourcePacks && self.choosing.as_ref().is_some_and(|p| p.pointing())
    }

    /// 弹出确认界面。
    fn ask(&mut self, title: String, body: String, what: Asking) {
        self.message = (title, body);
        self.asking = Some(what);
        self.pages.push((Page::Confirm, 0.0));
        (self.focus, self.drag) = (None, None);
    }

    /// 资源包那一页要先问的事。
    fn pack_ask(&mut self, g: &Gui, ask: packs::Ask) {
        let packs::Ask::Confirm(id) = ask;
        let why = self.choosing.as_ref().and_then(|c| c.choice.pack(&id)).and_then(|p| p.compat.key()).unwrap_or("unknown");
        self.ask(g.tr("pack.incompatible.confirm.title"), g.tr(&format!("pack.incompatible.confirm.{why}")), Asking::Select(id));
    }

    /// 文件拖进了窗口（一次拖几个就来几次）。只有资源包那一页认（`PackSelectionScreen.onFilesDrop`）。
    pub fn drop_file(&mut self, g: &Gui, file: std::path::PathBuf) {
        match (self.page(), &mut self.asking) {
            (Page::Confirm, Some(Asking::Drop(files))) => {
                files.push(file);
                self.message.1 = packs::names(files);
            }
            (Page::PackOptions, _) => self.pack_files.drop_file(file),
            (Page::ResourcePacks, _) => self.ask(g.tr("pack.dropConfirm"), packs::names(std::slice::from_ref(&file)), Asking::Drop(vec![file])),
            _ => {}
        }
    }

    /// 确认界面点了"是"。
    fn agreed(&mut self, g: &Gui) {
        self.pages.pop();
        self.focus = None;
        let (Some(what), Some(c)) = (self.asking.take(), self.choosing.as_mut()) else { return };
        match what {
            Asking::Select(id) => c.choice.select(&id),
            Asking::Drop(files) => {
                let (good, bad) = packs::sort_drop(files);
                let failed = packs::copy_in(&good, c.dir());
                let dir = c.dir().display().to_string();
                c.reload();
                if !failed.is_empty() {
                    self.say(g.tr("pack.copyFailure"), dir);
                }
                if !bad.is_empty() {
                    self.say(g.tr("pack.dropRejected.title"), crate::options::format(&g.tr("pack.dropRejected.message"), &[&packs::names(&bad)]));
                }
            }
        }
    }

    /// 打开一个子页面。
    pub fn open(&mut self, p: Page, g: &Gui, o: &Options) {
        self.pages.push((p, 0.0));
        (self.focus, self.slider_edit, self.drag, self.last_click) = (None, false, None, None);
        match p {
            Page::Worlds => {
                self.reload_worlds();
                self.focus = Some(Do::Field(Field::Search));
                if self.worlds.is_empty() {
                    // 一个世界都没有：直接去新建（取消就回标题画面）
                    self.pages.pop();
                    self.new_world(g, o);
                }
            }
            Page::Create => {
                if self.name.text().is_empty() {
                    self.name = Edit::new(&g.tr("selectWorld.newWorld"), 32);
                }
                self.need_form(g, None);
                self.tab = 0;
                self.focus = Some(Do::Field(Field::Name));
            }
            Page::Edit => {
                let n = self.selected.and_then(|i| self.worlds.get(i)).map_or("", |w| w.name.as_str());
                self.name = Edit::new(n, 32);
                self.focus = Some(Do::Field(Field::Name));
            }
            Page::Video => self.packs = crate::shaderpacks::list(),
            Page::PackOptions => {
                (self.pack_edits, self.pack_nav) = Default::default();
                self.pack_files.reopen();
            }
            Page::World => self.open_world_options(),
            Page::GameRules => self.open_rules(),
            Page::ResourcePacks => {
                self.choosing = Some(Box::new(packs::Packs::open(crate::packswap::dir(), crate::packswap::top_first(o))));
                self.pack_search = Edit::new("", 32);
                self.focus = Some(Do::Field(Field::PackSearch));
            }
            Page::Sound => self.devices = audio::Audio::devices(),
            Page::Servers | Page::Direct | Page::AddServer | Page::EditServer => self.opening = Some(p),
            Page::Account => {
                let (address, email) = g.login.as_ref().map_or(("", ""), |l| (l.address.as_str(), l.username.as_str()));
                (self.address, self.email) = (Edit::new(address, ADDRESS_MAX), Edit::new(email, 100));
                self.password = Edit::secret(PASSWORD_MAX);
                self.focus = Some(Do::Field(if address.is_empty() { Field::Address } else { Field::Password }));
            }
            Page::Language => {
                self.langs = g.languages();
                self.lang = self.langs.iter().position(|l| l.0 == o.language).unwrap_or(0);
                self.lang_search = Edit::new("", 50);
                self.focus = Some(Do::Field(Field::LangSearch));
                self.show_row(self.lang, 18.0, g.size.1 - 89.0);
            }
            _ => {}
        }
    }

    /// 账号站的网页：登录着的是它自己说的首页，没登录是填的地址。只认网址，别的不交给系统打开。
    fn account_site(&self, g: &Gui) -> Option<String> {
        let l = g.login.as_ref()?;
        let typed = || account::Api::at_root(&self.address.text()).ok().map(|a| a.root().to_owned());
        let site = match l.server().filter(|_| l.account().is_some()) {
            Some(s) => s.1.homepage.clone().unwrap_or_else(|| s.0.root().to_owned()),
            None => l.account().map(|a| a.root().to_owned()).or_else(typed)?,
        };
        let known = site.starts_with("https://") || site.starts_with("http://");
        (known && !site.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"')).then_some(site)
    }

    fn new_world(&mut self, g: &Gui, o: &Options) {
        self.name = Edit::new("", 32);
        self.seed = Edit::new("", 32);
        self.preset = 0;
        self.forms.clear();
        (self.creative, self.cheats, self.difficulty) = (false, None, Difficulty::default());
        self.open(Page::Create, g, o);
    }

    /// 新世界允不允许作弊：没动过开关时创造是真，其余是假。
    fn allow_commands(&self) -> bool {
        self.cheats.unwrap_or(self.creative)
    }

    /// 选的世界预设。
    pub(crate) fn preset(&self) -> world::generator::WorldPreset {
        let r = world::generator::installed();
        r.presets()[self.preset % r.presets().len()].clone()
    }

    /// 选的预设自己的选项；没有编辑器的是 None。
    fn form(&self) -> Option<&Form> {
        self.forms.get(&self.preset)
    }

    /// 选的预设有编辑器、还没有打开过就打开。`settings` 没给用预设里的。
    fn need_form(&mut self, g: &Gui, settings: Option<&Value>) {
        if self.forms.contains_key(&self.preset) {
            return;
        }
        let p = self.preset();
        let hooks = g.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
        if let Some(e) = modapi::client::ClientContent::of(&hooks).preset_editors().get(p.id) {
            self.forms.insert(self.preset, Form::new(e.create_edit_screen(settings.unwrap_or(&p.overworld.settings))));
        }
    }

    fn list_worlds(&mut self, root: &Path) {
        self.worlds = save::list(root);
        self.icons = self.worlds.iter().map(|w| crate::world_icon::read(&root.join(&w.dir))).collect();
    }

    fn reload_worlds(&mut self) {
        let keep = self.selected.and_then(|i| self.worlds.get(i)).map(|w| w.dir.clone());
        self.list_worlds(&crate::paths::saves());
        self.selected = keep.and_then(|d| self.worlds.iter().position(|w| w.dir == d));
    }

    /// 滚到第 i 行在中间。
    fn show_row(&mut self, i: usize, row: f32, view: f32) {
        if let Some(p) = self.pages.last_mut() {
            p.1 = (i as f32 * row + row / 2.0 - view / 2.0).max(0.0);
        }
    }

    /// 换成加载画面。
    pub fn start_loading(&mut self) {
        self.loading = Default::default();
        self.pages.push((Page::Loading, 0.0));
        (self.focus, self.drag) = (None, None);
    }

    /// 世界打不开：从加载画面退回原来那一页，说明原因。
    pub fn failed_loading(&mut self, title: String, body: String) {
        self.pages.retain(|p| p.0 != Page::Loading);
        self.say(title, body);
    }

    /// 弹一页提示（打不开世界之类）。
    pub fn say(&mut self, title: String, body: String) {
        self.message = (title, body);
        self.pages.push((Page::Message, 0.0));
        (self.focus, self.drag) = (None, None);
    }

    fn scroll(&self) -> f32 {
        self.pages.last().map_or(0.0, |p| p.1)
    }

    fn set_scroll(&mut self, s: f32) {
        let max = self.list.as_ref().map_or(0.0, |l| l.max_scroll());
        if let Some(p) = self.pages.last_mut() {
            p.1 = s.clamp(0.0, max);
        }
    }

    fn clamp_scroll(&mut self) {
        // 界面还没有大小时先别动（打开页面时就定好的滚动位置会丢）
        if self.list.as_ref().is_some_and(|l| l.y1 > l.y0) {
            self.set_scroll(self.scroll());
        }
    }

    /// 控件现在在屏幕上的位置。
    fn rect(&self, w: &Widget) -> [f32; 4] {
        let s = if w.list { self.scroll().floor() } else { 0.0 };
        [w.r[0], w.r[1] - s, w.r[2], w.r[3]]
    }

    fn hit(&self, mx: f32, my: f32) -> Option<usize> {
        let i = self.widgets[self.under..].iter().position(|w| {
            let [x, y, ww, h] = self.rect(w);
            let seen = !w.list || self.list.as_ref().is_some_and(|l| my >= l.y0 && my < l.y1);
            seen && !w.inert() && mx >= x && mx < x + ww && my >= y && my < y + h
        })?;
        Some(i + self.under)
    }

    fn on_scrollbar(&self, mx: f32, my: f32) -> bool {
        self.popup.is_none() && self.list.as_ref().is_some_and(|l| l.max_scroll() > 0.0 && mx >= l.right + 8.0 && mx < l.right + 14.0 && my >= l.y0 && my < l.y1)
    }

    fn edit(&mut self, f: Field) -> &mut Edit {
        match f {
            Field::Search => &mut self.search,
            Field::Name => &mut self.name,
            Field::Seed => &mut self.seed,
            Field::Preset(id) => {
                let boxes = self.forms.get_mut(&self.preset).map(|f| &mut f.boxes);
                boxes.and_then(|b| b.iter_mut().find(|b| b.0 == id)).map(|b| &mut b.1).expect("这个输入框是按编辑器的控件摆的")
            }
            Field::LangSearch => &mut self.lang_search,
            Field::DebugSearch => &mut self.debug_search,
            Field::RuleSearch => &mut self.rules.as_mut().expect("规则页开着").search,
            Field::Rule(r) => self.rules.as_mut().and_then(|p| p.edit(r)).expect("每条整数规则都有框"),
            Field::PackSearch => &mut self.pack_search,
            Field::Address => &mut self.address,
            Field::Email => &mut self.email,
            Field::Password => &mut self.password,
            Field::ServerName => &mut self.server_name,
            Field::ServerIp => &mut self.server_ip,
            Field::Port => &mut self.port,
            Field::Dialog(i) => self.dialog_edit(i),
        }
    }

    fn focused_field(&self) -> Option<Field> {
        match self.focus {
            Some(Do::Field(f)) => Some(f),
            _ => None,
        }
    }

    /// 正在打字（要开输入法，快捷键先别抢）。
    pub fn typing(&self) -> bool {
        self.focused_field().is_some() || self.widgets.iter().any(|w| w.kind == Kind::Area && Some(w.id) == self.focus)
    }

    /// 正在打字的框（输入法候选框放旁边）。
    pub fn field_rect(&self) -> Option<[f32; 4]> {
        self.widgets.iter().find(|w| matches!(w.kind, Kind::Edit(_) | Kind::Area) && Some(w.id) == self.focus).map(|w| self.rect(w))
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some() || self.capture_mod.is_some()
    }

    /// 测试用：排好版以后的控件，按画的先后：(id 的 Debug 写法，例如 `Bind(Forward)`、`BindMod(0)`；是不是分类标题；文字)。
    #[cfg(test)]
    pub fn test_widgets(&mut self, g: &mut Gui, o: &Options) -> Vec<(String, bool, String)> {
        self.layout(g, o);
        self.widgets.iter().map(|w| (format!("{:?}", w.id), matches!(w.kind, Kind::Header), w.label.clone())).collect()
    }

    /// 测试用：这一页的控件 (id 的 Debug 写法, 能不能用, 字)。
    #[cfg(test)]
    pub fn test_active(&mut self, g: &mut Gui, o: &Options) -> Vec<(String, bool, String)> {
        self.layout(g, o);
        self.widgets.iter().map(|w| (format!("{:?}", w.id), w.active, w.label.clone())).collect()
    }

    /// 测试用：这一页的控件，连提示、位置（没算滚动）、值。
    #[cfg(test)]
    pub fn test_detail(&mut self, g: &mut Gui, o: &Options) -> Vec<TestWidget> {
        self.layout(g, o);
        let one = |w: &Widget| TestWidget { id: format!("{:?}", w.id), active: w.active, label: w.label.clone(), aux: w.aux.clone(), tip: w.tip.clone(), r: w.r };
        self.widgets.iter().map(one).collect()
    }

    /// 测试用：id 的 Debug 写法是 `id` 的控件的中心。
    #[cfg(test)]
    pub fn test_center(&mut self, g: &mut Gui, o: &Options, id: &str) -> (f32, f32) {
        self.layout(g, o);
        let id = self.widgets.iter().find(|w| format!("{:?}", w.id) == id).expect("没有这个控件").id;
        self.center_of(g, o, id).expect("刚找到的")
    }

    /// 控件中心在屏幕上的位置（界面像素），算上列表滚了多少。试玩视图点它用。
    pub fn center_of(&mut self, g: &mut Gui, o: &Options, id: Do) -> Option<(f32, f32)> {
        self.layout(g, o);
        let w = self.widgets.iter().find(|w| w.id == id)?;
        let [x, y, ww, h] = self.rect(w);
        Some((x + ww / 2.0, y + h / 2.0))
    }

    /// 测试用：打开某一页（见 [`Page::parse`] 的名字，例如 `keys`）。
    #[cfg(test)]
    pub fn test_open(&mut self, g: &mut Gui, o: &Options, page: &str) {
        self.open(Page::parse(page).expect("页面名"), g, o);
    }

    /// 测试用：输入框（id 的 Debug 写法，例如 `Field(Name)`）里现在的字。
    #[cfg(test)]
    pub fn test_field(&mut self, id: &str) -> String {
        let f = self.widgets.iter().find_map(|w| match w.kind {
            Kind::Edit(f) if format!("{:?}", w.id) == id => Some(f),
            _ => None,
        });
        self.edit(f.expect("没有这个输入框")).text()
    }

    /// 测试用：打开世界列表，列的是 `root` 里的世界（不读用户的存档），选中目录名是 `dir` 的那个。
    #[cfg(test)]
    pub fn test_worlds(&mut self, root: &Path, dir: &str) {
        self.list_worlds(root);
        self.selected = Some(self.worlds.iter().position(|w| w.dir == dir).expect("列表里没有这个世界"));
        self.pages.push((Page::Worlds, 0.0));
        self.focus = None;
    }

    /// 资源包选择界面（试玩视图、测试用）。
    pub fn packs(&mut self) -> Option<&mut packs::Packs> {
        self.choosing.as_deref_mut()
    }

    /// 测试用：在资源包页上点一个包的 `select`、`unselect`、`up`、`down`，不兼容的弹确认界面。
    #[cfg(test)]
    pub fn test_pack(&mut self, g: &mut Gui, o: &Options, id: &str, part: &str) {
        self.layout(g, o);
        if let Some(a) = self.choosing.as_mut().expect("没开资源包页").test_press(id, part) {
            self.pack_ask(g, a);
        }
    }

    /// 测试用：点一下 id 的 Debug 写法是 `id` 的控件，或者在等绑定时按一个键。
    #[cfg(test)]
    pub fn test_click(&mut self, g: &mut Gui, o: &mut Options, id: &str) {
        self.layout(g, o);
        let d = self.widgets.iter().find(|w| format!("{:?}", w.id) == id).map(|w| w.id).expect("没有这个控件");
        self.activate(g, o, d, false);
    }

    #[cfg(test)]
    pub fn test_key(&mut self, g: &mut Gui, o: &mut Options, code: KeyCode) {
        self.key(g, o, code, None, false, false, false, &mut || None);
    }

    /// 鼠标指针的样子。
    pub fn cursor(&self, g: &Gui) -> CursorIcon {
        let (mx, my) = g.mouse;
        if self.drag == Some(Drag::Scroll) || (self.drag.is_none() && self.on_scrollbar(mx, my)) {
            return CursorIcon::NsResize;
        }
        if matches!(self.drag, Some(Drag::Slider(_) | Drag::PackSlider(_) | Drag::DialogSlide(_))) {
            return CursorIcon::EwResize;
        }
        match self.hit(mx, my).map(|i| &self.widgets[i]) {
            Some(w) if w.kind == Kind::Row => CursorIcon::Default,
            Some(w) if !w.active => CursorIcon::NotAllowed,
            Some(w) => match w.kind {
                Kind::Edit(_) | Kind::Area => CursorIcon::Text,
                Kind::Server(i) if self.on_server_icon(i, g.mouse, self.rect(w)) => CursorIcon::Pointer,
                Kind::Lang | Kind::World(_) | Kind::Server(_) | Kind::Lan(_) | Kind::Words(_) | Kind::Item => CursorIcon::Default,
                _ => CursorIcon::Pointer,
            },
            None if self.on_pack() => CursorIcon::Pointer,
            None => CursorIcon::Default,
        }
    }

    // ---------- 输入 ----------

    pub fn mouse_down(&mut self, g: &mut Gui, o: &mut Options, button: u16, shift: bool) {
        self.layout(g, o);
        if let Some(a) = self.capture.take() {
            self.bind(o, a, Bind::Mouse(button));
            return;
        }
        if let Some(i) = self.capture_mod.take() {
            // 按着修饰键点鼠标也绑成组合；没按过修饰键的照旧只绑鼠标键
            let b = self.captured(Bind::Mouse(button), false, false);
            self.capture_held = None;
            self.bind_mod(g, o, i, b);
            return;
        }
        let (mx, my) = g.mouse;
        if button == 1 {
            // 右键只有光影包选项的格子认：上一个值（BaseOptionElementWidget.mouseClicked）
            if let Some(i) = self.hit(mx, my).filter(|&i| self.widgets[i].active)
                && let (Do::PackCell(cell), Kind::Pack(_)) = (self.widgets[i].id, self.widgets[i].kind)
            {
                self.focus = Some(self.widgets[i].id);
                self.cmds.push(Cmd::Click);
                self.pack_click(o, cell, -1, shift);
            }
            return;
        }
        if button != 0 {
            return;
        }
        if self.on_scrollbar(mx, my) {
            self.drag = Some(Drag::Scroll);
            return;
        }
        if self.page() == Page::ResourcePacks
            && let Some((true, ask)) = self.choosing.as_mut().map(|c| c.click(g))
        {
            self.focus = None;
            if let Some(a) = ask {
                self.pack_ask(g, a);
            }
            return;
        }
        let Some(i) = self.hit(mx, my).filter(|&i| self.widgets[i].active) else {
            self.focus = None;
            return;
        };
        let [x, y, ww, _] = self.rect(&self.widgets[i]);
        let (id, kind) = (self.widgets[i].id, self.widgets[i].kind);
        self.focus = Some(id);
        // 点过的、Tab 选中的滑条马上能用左右键调（`AbstractSliderButton.setFocused`）
        self.slider_edit = self.on_slider();
        let double = self.last_click.is_some_and(|(d, t)| d == id && t.elapsed().as_millis() < 250);
        self.last_click = Some((id, Instant::now()));
        match kind {
            Kind::Slider(op) => {
                self.drag = Some(Drag::Slider(op));
                self.slide(o, op, (mx - x - 4.0) / (ww - 8.0));
            }
            Kind::Edit(f) => {
                self.edit(f).click(g, mx - x - 4.0, shift);
                self.drag = Some(Drag::Select(f));
            }
            Kind::Slide => {
                let Do::DialogInput(n) = id else { return };
                self.drag = Some(Drag::DialogSlide(n));
                self.dialog_slide(n, (mx - x - 4.0) / (ww - 8.0));
            }
            Kind::Area => {
                let Do::DialogInput(n) = id else { return };
                let Some(a) = self.area(n) else { return };
                a.focus();
                if double {
                    a.select_word();
                } else {
                    a.click(g, mx - x, my - y, shift);
                }
                self.drag = Some(Drag::DialogArea(n));
            }
            Kind::Words(_) => {
                if let Do::DialogText(n) = id {
                    self.dialog_text(g, n, Some((mx - x, my - y)));
                }
            }
            Kind::Item => {}
            Kind::Pack(look) => {
                self.cmds.push(Cmd::Click);
                let Do::PackCell(cell) = id else { return };
                if look.slider && !shift {
                    // 按住拖；松手响一声（SliderElementWidget）
                    self.drag = Some(Drag::PackSlider(cell));
                    self.pack_slide(o, cell, (mx - x - 4.0) / (ww - 8.0));
                } else {
                    // 鼠标点的时候按着 Shift 是回默认值
                    self.pack_click(o, cell, 1, shift);
                }
            }
            Kind::World(_) => {
                self.activate(g, o, id, shift);
                if double || mx < x + 2.0 + 32.0 {
                    self.cmds.push(Cmd::Click);
                    self.activate(g, o, Do::Play, false);
                }
            }
            Kind::Server(i) => {
                let [_, y, ..] = self.rect(&self.widgets[self.hit(mx, my).expect("刚点中的")]);
                self.click_server(g, o, i, mx - x - 2.0, my - y - 2.0, double);
            }
            Kind::Lan(_) => {
                self.activate(g, o, id, shift);
                if double {
                    self.press(g, o, Do::JoinServer);
                }
            }
            Kind::Lang => {
                self.activate(g, o, id, shift);
                if double {
                    self.cmds.push(Cmd::Click);
                    self.activate(g, o, Do::ApplyLang, false);
                }
            }
            _ => {
                self.cmds.push(Cmd::Click);
                self.activate(g, o, id, shift);
            }
        }
    }

    pub fn mouse_move(&mut self, g: &mut Gui, o: &mut Options, dy: f32) {
        let (mx, my) = g.mouse;
        if let Some(c) = self.choosing.as_mut() {
            c.drag(g, dy);
        }
        match self.drag {
            Some(Drag::Slider(op)) => {
                if let Some(w) = self.widgets.iter().find(|w| w.id == Do::Opt(op)) {
                    let s = (mx - w.r[0] - 4.0) / (w.r[2] - 8.0);
                    self.slide(o, op, s);
                }
            }
            Some(Drag::PackSlider(cell)) => {
                if let Some(w) = self.widgets.iter().find(|w| w.id == Do::PackCell(cell)) {
                    let s = (mx - w.r[0] - 4.0) / (w.r[2] - 8.0);
                    self.pack_slide(o, cell, s);
                }
            }
            Some(Drag::Scroll) => {
                if let Some(l) = &self.list {
                    let k = (l.max_scroll() / (l.y1 - l.y0 - l.thumb()).max(1.0)).max(1.0);
                    self.set_scroll(self.scroll() + dy * k);
                }
            }
            Some(Drag::Select(f)) => {
                if let Some(x) = self.widgets.iter().find(|w| w.id == Do::Field(f)).map(|w| w.r[0]) {
                    self.edit(f).click(g, mx - x - 4.0, true);
                }
            }
            Some(Drag::DialogSlide(n)) => {
                if let Some([x, _, ww, _]) = self.widgets.iter().find(|w| w.id == Do::DialogInput(n)).map(|w| w.r) {
                    self.dialog_slide(n, (mx - x - 4.0) / (ww - 8.0));
                }
            }
            Some(Drag::DialogArea(n)) => {
                if let Some([x, y, ..]) = self.widgets.iter().find(|w| w.id == Do::DialogInput(n)).map(|w| self.rect(w))
                    && let Some(a) = self.area(n)
                {
                    a.click(g, mx - x, my - y, true);
                }
            }
            None => {}
        }
    }

    pub fn mouse_up(&mut self) {
        if let Some(c) = self.choosing.as_mut() {
            c.release();
        }
        match self.drag.take() {
            Some(Drag::Slider(_)) => {
                self.cmds.push(Cmd::Click);
                self.commit();
            }
            Some(Drag::PackSlider(_) | Drag::DialogSlide(_)) => self.cmds.push(Cmd::Click),
            _ => {}
        }
    }

    /// 光影包选项这一屏的内容；没有能调的包时没有。
    fn pack_view(&self, o: &Options) -> Option<(std::sync::Arc<shaderpack::Pack>, shaderpack::menu::View)> {
        let pack = crate::shaderpacks::current()?;
        let view = shaderpack::menu::view(&pack, self.pack_nav.last().map(String::as_str), &self.pack_edits, &o.language);
        Some((pack, view))
    }

    /// 点了第 `cell` 格：`dir` 是下一个（1）、上一个（−1），`default` 是回默认值（design.md D2）。
    fn pack_click(&mut self, o: &Options, cell: u16, dir: i32, default: bool) {
        use shaderpack::menu::{self, Cell};
        let Some((pack, view)) = self.pack_view(o) else { return };
        match view.cells.get(cell as usize) {
            Some(Cell::Link { screen, .. }) => {
                self.pack_nav.push(screen.clone());
                self.pack_top();
            }
            // 预设没有"默认"：重置才回到默认的预设（ProfileElementWidget.applyOriginalValue）
            Some(Cell::Profile { .. }) => drop(menu::profile(&pack, &mut self.pack_edits, dir)),
            Some(Cell::Option(c)) if default => menu::reset(&pack, &mut self.pack_edits, &c.name),
            Some(Cell::Option(c)) => menu::step(&pack, &mut self.pack_edits, &c.name, dir),
            Some(Cell::Empty) | None => {}
        }
    }

    fn pack_slide(&mut self, o: &Options, cell: u16, at: f32) {
        use shaderpack::menu::{self, Cell};
        if let Some((pack, view)) = self.pack_view(o)
            && let Some(Cell::Option(c)) = view.cells.get(cell as usize)
        {
            menu::slide(&pack, &mut self.pack_edits, &c.name, at);
        }
    }

    /// 换了一屏：滚回最上面，选中的也不算了（ShaderPackOptionList.rebuild）。
    fn pack_top(&mut self) {
        if let Some(p) = self.pages.last_mut() {
            p.1 = 0.0;
        }
        self.focus = None;
    }

    /// 应用：有改动才交给 main。
    fn pack_apply(&mut self) {
        if !self.pack_edits.is_empty() {
            let edits = std::mem::take(&mut self.pack_edits);
            self.cmds.push(Cmd::PackOptions { edits, reset: false });
        }
    }

    /// 这一页的列表能不能滚（滚轮算不算用掉，照 `AbstractScrollArea.mouseScrolled`）。
    pub fn scrolls(&self) -> bool {
        self.list.as_ref().is_some_and(|l| l.max_scroll() > 0.0) || self.page() == Page::ResourcePacks && self.choosing.as_ref().is_some_and(|c| c.scrolls())
    }

    pub fn wheel(&mut self, dy: f32) {
        if self.page() == Page::ResourcePacks
            && let Some(c) = self.choosing.as_mut()
        {
            c.wheel(dy);
        }
        if let Some(l) = self.list.as_ref().filter(|_| self.popup.is_none()) {
            let s = self.scroll() - dy * l.rate;
            self.set_scroll(s);
        }
    }

    /// 正在多行输入框里打字就归它，返回 true。
    pub fn ime_area(&mut self, g: &mut Gui, t: &str) -> bool {
        self.focused_area().map(|a| a.insert(g, t)).is_some()
    }

    pub fn ime(&mut self, t: &str) {
        if let Some(f) = self.focused_field() {
            self.edit(f).insert(t);
            self.edited(f);
        }
    }

    /// 输入法还没选定的字（拼音），先显示在光标处。
    pub fn preedit(&mut self, t: &str) {
        if let Some(a) = self.focused_area() {
            a.preedit = t.into();
        } else if let Some(f) = self.focused_field() {
            self.edit(f).preedit = t.into();
        }
    }

    /// 输入框内容变了。
    fn edited(&mut self, f: Field) {
        if matches!(f, Field::Search | Field::LangSearch | Field::RuleSearch | Field::DebugSearch) {
            self.set_scroll(0.0);
        }
        match (f, &mut self.rules) {
            // 列表重新建过，框也是新的
            (Field::RuleSearch, Some(p)) => p.fill(),
            (Field::Rule(r), Some(p)) => p.typed(r),
            (Field::Port, _) => self.port_typed(),
            _ => {}
        }
        if let Field::Preset(id) = f {
            let text = self.edit(f).text();
            if let Some(f) = self.forms.get_mut(&self.preset) {
                f.screen.changed(id, &text);
            }
        }
    }

    /// 视距这类要重新加载地形的，松手才生效。
    fn slide(&mut self, o: &mut Options, op: Opt, s: f32) {
        if o.set_slider(op, s) {
            match op {
                Opt::RenderDistance | Opt::LodLevels => self.pending = Some(op),
                _ => self.cmds.push(Cmd::Changed(op)),
            }
        }
    }

    fn commit(&mut self) {
        if let Some(op) = self.pending.take() {
            self.cmds.push(Cmd::Changed(op));
        }
        self.cmds.push(Cmd::Save);
    }

    fn bind(&mut self, o: &mut Options, a: Act, b: Bind) {
        o.set_bind(a, b);
        self.cmds.push(Cmd::Save);
    }

    /// 改绑第 i 个模组按键；`None` 是恢复默认键。
    fn bind_mod(&mut self, g: &Gui, o: &mut Options, i: u16, b: Option<(Bind, KeyModifier)>) {
        let hooks = g.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
        if let Some(k) = modapi::client::ClientContent::of(&hooks).keys().get(i as usize) {
            match b {
                Some((b, m)) => crate::modkeys::set_binding(o, k, b, m),
                None => crate::modkeys::reset_bind(o, k),
            }
            self.cmds.push(Cmd::Save);
        }
    }

    /// 正在等模组按键的绑定时按下一个键：修饰键先记着，等别的键（组合）或者松开（就绑它自己）；
    /// 返回定下来的绑定（照 NeoForge `KeyBindsScreen`，差别见 mod-client-events D7）。
    fn captured(&mut self, b: Bind, shift: bool, ctrl: bool) -> Option<(Bind, KeyModifier)> {
        if b == Bind::Key(KeyCode::Escape) {
            return Some((Bind::None, KeyModifier::None));
        }
        let held = self.capture_held.map_or(KeyModifier::None, |c| crate::modkeys::modifier_of_key(Bind::Key(c)));
        if let Bind::Key(c) = b
            && held == KeyModifier::None
            && crate::modkeys::modifier_of_key(b) != KeyModifier::None
        {
            self.capture_held = Some(c);
            return None;
        }
        let m = match held {
            KeyModifier::None if shift => KeyModifier::Shift,
            KeyModifier::None if ctrl => KeyModifier::Control,
            m => m,
        };
        Some((b, m))
    }

    /// 松开一个键：等绑定时只按了修饰键，松开就绑成它。
    pub fn key_up(&mut self, g: &Gui, o: &mut Options, code: KeyCode) {
        if self.capture_mod.is_some()
            && self.capture_held == Some(code)
            && let Some(i) = self.capture_mod.take()
        {
            self.capture_held = None;
            self.bind_mod(g, o, i, Some((Bind::Key(code), KeyModifier::None)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn key(&mut self, g: &mut Gui, o: &mut Options, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, repeat: bool, paste: &mut dyn FnMut() -> Option<String>) {
        self.layout(g, o);
        if let Some(a) = self.capture {
            if !repeat {
                self.capture = None;
                self.bind(o, a, if code == KeyCode::Escape { Bind::None } else { Bind::Key(code) });
            }
            return;
        }
        if let Some(i) = self.capture_mod {
            if !repeat && let Some(b) = self.captured(Bind::Key(code), shift, ctrl) {
                (self.capture_mod, self.capture_held) = (None, None);
                self.bind_mod(g, o, i, Some(b));
            }
            return;
        }
        if code == KeyCode::Escape {
            if !repeat && !self.dialog_escape(g) {
                self.leave_direct(o);
                self.back();
            }
            return;
        }
        if let Some(a) = self.focused_area() {
            match a.key(g, code, text, shift, ctrl, paste) {
                Reply::Ignored => {}
                Reply::Moved | Reply::Changed => return,
                Reply::Copy(s) | Reply::Cut(s) => return self.cmds.push(Cmd::Copy(s)),
            }
        }
        if let Some(f) = self.focused_field() {
            match self.edit(f).key(code, text, shift, ctrl, paste) {
                Reply::Ignored => {}
                Reply::Moved => return,
                Reply::Changed => return self.edited(f),
                Reply::Copy(s) => return self.cmds.push(Cmd::Copy(s)),
                Reply::Cut(s) => {
                    self.cmds.push(Cmd::Copy(s));
                    return self.edited(f);
                }
            }
        }
        if self.page() == Page::ResourcePacks
            && self.focus.is_none()
            && !repeat
            && let Some((true, ask)) = self.choosing.as_mut().map(|c| c.key(g, code, shift))
        {
            if let Some(a) = ask {
                self.pack_ask(g, a);
            }
            return;
        }
        match code {
            KeyCode::Tab => {
                self.step_focus(if shift { -1 } else { 1 });
                self.slider_edit = self.on_slider();
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight if self.slider_edit => {
                if let Some(Do::DialogInput(n)) = self.focus {
                    self.dialog_nudge(n, if code == KeyCode::ArrowLeft { -1.0 } else { 1.0 });
                }
                if let Some(Do::Opt(op)) = self.focus {
                    let w = self.widgets.iter().find(|w| w.id == Do::Opt(op)).map_or(150.0, |w| w.r[2]);
                    if o.nudge(op, if code == KeyCode::ArrowLeft { -1 } else { 1 }, w) {
                        self.cmds.push(Cmd::Changed(op));
                        self.cmds.push(Cmd::Save);
                    }
                }
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown if shift && self.shift_server(g, code == KeyCode::ArrowUp) => {}
            KeyCode::F5 if self.page() == Page::Servers => self.press(g, o, Do::RefreshServers),
            KeyCode::ArrowUp => self.move_focus(g, o, 0.0, -1.0),
            KeyCode::ArrowDown => self.move_focus(g, o, 0.0, 1.0),
            KeyCode::ArrowLeft => self.move_focus(g, o, -1.0, 0.0),
            KeyCode::ArrowRight => self.move_focus(g, o, 1.0, 0.0),
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space if !repeat => {
                let Some(w) = self.focus.and_then(|f| self.widgets.iter().find(|w| w.id == f && w.usable())) else {
                    return;
                };
                let (id, kind) = (w.id, w.kind);
                match kind {
                    Kind::Slider(_) | Kind::Slide => self.slider_edit = !self.slider_edit,
                    Kind::Words(_) => {
                        if let Do::DialogText(n) = id {
                            self.dialog_text(g, n, None);
                        }
                    }
                    Kind::Item => {}
                    // 搜索框里按回车没事做；起名字时回车 = 确定
                    Kind::Edit(Field::Name) if self.page() == Page::Create => self.press(g, o, Do::Create),
                    Kind::Edit(Field::Name) if !self.name.text().trim().is_empty() => self.press(g, o, Do::SaveName),
                    Kind::Edit(Field::Address | Field::Email | Field::Password) => {
                        if self.widgets.iter().any(|w| w.id == Do::SignIn && w.active) {
                            self.press(g, o, Do::SignIn);
                        }
                    }
                    Kind::Edit(Field::ServerIp) => {
                        if let Some(id) = self.server_enter() {
                            self.press(g, o, id);
                        }
                    }
                    Kind::Edit(_) => {}
                    Kind::World(_) => self.press(g, o, Do::Play),
                    Kind::Server(_) | Kind::Lan(_) => {
                        self.activate(g, o, id, shift);
                        self.press(g, o, Do::JoinServer);
                    }
                    Kind::Lang => self.press(g, o, Do::ApplyLang),
                    _ => {
                        self.cmds.push(Cmd::Click);
                        self.activate(g, o, id, shift);
                    }
                }
            }
            _ => {}
        }
    }

    fn press(&mut self, g: &mut Gui, o: &mut Options, id: Do) {
        self.cmds.push(Cmd::Click);
        self.activate(g, o, id, false);
    }

    /// Tab：按顺序走。
    fn step_focus(&mut self, dir: i32) {
        let ids: Vec<Do> = self.widgets[self.under..].iter().filter(|w| w.usable()).map(|w| w.id).collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len() as i32;
        let at = self.focus.and_then(|f| ids.iter().position(|&d| d == f)).map(|i| i as i32);
        let i = at.map_or(if dir > 0 { 0 } else { n - 1 }, |i| (i + dir).rem_euclid(n));
        self.set_focus(ids[i as usize]);
    }

    /// 方向键：往那个方向找最近的。
    fn move_focus(&mut self, g: &mut Gui, o: &mut Options, dx: f32, dy: f32) {
        let center = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let cur = self.focus.and_then(|f| self.widgets.iter().find(|w| w.id == f)).map(|w| self.rect(w));
        let Some(cur) = cur else { return self.step_focus(1) };
        let (cx, cy) = center(cur);
        let mut best: Option<(f32, Do)> = None;
        for w in self.widgets[self.under..].iter().filter(|w| w.usable() && Some(w.id) != self.focus) {
            let r = self.rect(w);
            let (x, y) = center(r);
            let along = (x - cx) * dx + (y - cy) * dy;
            let across = if dx != 0.0 { (y - cy).abs() } else { (x - cx).abs() };
            // 左右走只在同一行里找
            if along <= 1.0 || (dx != 0.0 && across > cur[3]) {
                continue;
            }
            let score = along * 4.0 + across;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, w.id));
            }
        }
        if let Some((_, id)) = best {
            self.set_focus(id);
            if matches!(id, Do::World(_) | Do::Lang(_) | Do::Server(_) | Do::Lan(_)) {
                self.activate(g, o, id, false);
            }
        }
    }

    fn on_slider(&self) -> bool {
        self.widgets.iter().any(|w| Some(w.id) == self.focus && matches!(w.kind, Kind::Slider(_) | Kind::Slide))
    }

    fn set_focus(&mut self, id: Do) {
        self.focus = Some(id);
        self.slider_edit = false;
        if let Do::Field(f) = id {
            self.edit(f).focus();
        } else if let Some(a) = self.focused_area() {
            a.focus();
        }
        // 列表里的滚到看得见
        if let (Some(l), Some(w)) = (&self.list, self.widgets.iter().find(|w| w.id == id && w.list)) {
            let (top, bottom, s) = (w.r[1] - l.y0 - 4.0, w.r[1] + w.r[3] - l.y1 + 4.0, self.scroll());
            let s = if s > top { top } else { s.max(bottom) };
            self.set_scroll(s);
        }
    }

    pub fn back(&mut self) {
        self.capture = None;
        self.capture_mod = None;
        match self.page() {
            // 这几页 Esc 关不掉，照原版的 `shouldCloseOnEsc`；它们照连接的状态自己换页
            Page::Title | Page::Connecting | Page::ServerPack | Page::Joined | Page::Loading | Page::Disconnected => {}
            // F3 + F6 是从游戏里直接打开的
            Page::Pause | Page::Debug => self.cmds.push(Cmd::Resume),
            // 有没交的改动先问要不要丢（InWorldGameRulesScreen.onClose）
            Page::GameRules if self.rules_changed() => {
                self.pages.push((Page::DiscardRules, 0.0));
                (self.focus, self.drag) = (None, None);
            }
            page => {
                // 完成、Esc：有改动先应用再走（Iris ShaderPackScreen.onClose）
                if page == Page::PackOptions {
                    self.pack_apply();
                }
                match page {
                    // 完成、Esc 都算选好了（PackSelectionScreen.onClose）
                    Page::ResourcePacks => {
                        if let Some(c) = self.choosing.take() {
                            self.cmds.push(Cmd::ResourcePacks(c.choice.selected));
                        }
                    }
                    Page::Confirm => self.asking = None,
                    Page::Account => self.password = Edit::secret(PASSWORD_MAX),
                    _ => {}
                }
                self.pages.pop();
                (self.focus, self.slider_edit, self.drag) = (None, false, None);
                self.commit();
            }
        }
    }

    fn activate(&mut self, g: &mut Gui, o: &mut Options, id: Do, shift: bool) {
        if self.dialog_press(g, id, shift) {
            return;
        }
        let root = &crate::paths::saves();
        let chosen = self.selected.and_then(|i| self.worlds.get(i)).filter(|w| w.broken.is_none()).map(|w| w.dir.clone());
        match id {
            Do::None | Do::Field(_) => {}
            // `dialog_press` 接走了
            Do::Dialog(_) | Do::DialogInput(_) | Do::DialogText(_) | Do::DialogItem(_) | Do::DialogInfo | Do::Answer(_) | Do::Waited | Do::PauseDialog => {}
            Do::ModConfig(i) => {
                // 排进界面命令的队列，`screens.rs` 在这次输入之后打开
                let hooks = g.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
                let bus = modapi::client::event::ClientBus::of(&hooks);
                if let Some(c) = bus.configs().get(i as usize) {
                    bus.screens().open((c.factory)());
                }
            }
            Do::Open(p) => self.open(p, g, o),
            Do::Back => {
                self.leave_direct(o);
                self.back();
            }
            // 键盘（回车）点的：按着 Shift 是上一个值（BaseOptionElementWidget.keyPressed）
            Do::PackCell(cell) => self.pack_click(o, cell, if shift { -1 } else { 1 }, false),
            Do::PackBack => {
                self.pack_nav.pop();
                self.pack_top();
            }
            Do::PackImport | Do::PackExport => {
                if let Some(name) = o.shader_pack.clone().filter(|_| crate::shaderpacks::current().is_some()) {
                    self.pack_files.press(id == Do::PackExport, &name, o.fullscreen);
                }
            }
            // 不按 Shift 没反应（HeaderEntry.resetButtonClicked）；攒着的改动一起丢掉
            Do::PackReset if shift => {
                self.pack_edits.clear();
                self.cmds.push(Cmd::PackOptions { edits: Default::default(), reset: true });
            }
            Do::PackReset => {}
            Do::WorldOpt(x) => self.world_opt(x, shift),
            Do::WorldApply => self.world_apply(),
            Do::LockYes => self.world_done(),
            Do::Rule(r) => self.toggle_rule(r),
            Do::RulesDone => self.rules_done(true),
            Do::DiscardYes => self.rules_done(false),
            Do::PackApply => self.pack_apply(),
            Do::PackCancel => {
                self.pack_edits.clear();
                self.back();
            }
            Do::PackFolder => {
                if let Some(c) = &self.choosing {
                    open_folder(c.dir());
                }
            }
            Do::Yes => self.agreed(g),
            Do::SignIn => {
                let password = account::Secret::new(self.password.text());
                if let Some(l) = &mut g.login {
                    l.sign_in(&self.address.text(), &self.email.text(), password);
                }
            }
            Do::CancelSignIn => {
                if let Some(l) = &mut g.login {
                    l.cancel();
                }
            }
            Do::Profile(i) => {
                if let Some(l) = &mut g.login {
                    l.choose(i);
                }
            }
            Do::SignOut => {
                if let Some(l) = &mut g.login {
                    l.sign_out();
                }
                (self.address, self.email) = (Edit::new("", ADDRESS_MAX), Edit::new("", 100));
                self.focus = Some(Do::Field(Field::Address));
            }
            Do::AccountSite => {
                if let Some(url) = self.account_site(g) {
                    self.cmds.push(Cmd::OpenUrl(url));
                }
            }
            Do::Server(_)
            | Do::Lan(_)
            | Do::JoinServer
            | Do::DirectJoin
            | Do::SaveServer
            | Do::ServerPacks
            | Do::DeleteServer
            | Do::RefreshServers
            | Do::LeaveServer
            | Do::ForgetCertificate => self.activate_server(g, o, id),
            Do::Resume => self.cmds.push(Cmd::Resume),
            Do::QuitToTitle => self.cmds.push(Cmd::QuitToTitle),
            Do::Quit => self.cmds.push(Cmd::Quit),
            Do::ShaderPanel => self.cmds.push(Cmd::ShaderPanel),
            Do::Opt(op) => {
                let max = super::canvas::gui_scale(0, (g.size.0 * g.scale as f32) as u32, (g.size.1 * g.scale as f32) as u32);
                o.cycle(op, if shift { -1 } else { 1 }, max, if op == Opt::ShaderPack { &self.packs } else { &self.devices });
                self.cmds.push(Cmd::Changed(op));
                self.cmds.push(Cmd::Save);
            }
            Do::DebugEntry(e, s) => g.f3.set(e, s),
            Do::DebugProfile(p) => g.f3.choose(p),
            Do::Bind(a) => self.capture = Some(a),
            Do::ResetBind(a) => self.bind(o, a, a.def().default),
            Do::BindMod(i) => (self.capture_mod, self.capture_held) = (Some(i), None),
            Do::ResetBindMod(i) => self.bind_mod(g, o, i, None),
            Do::ResetAllKeys => {
                o.keys.clear();
                crate::modkeys::reset_all(o);
                self.cmds.push(Cmd::Save);
            }
            Do::Lang(i) => self.lang = i,
            Do::ApplyLang => {
                if let Some(l) = self.langs.get(self.lang)
                    && l.0 != o.language
                {
                    o.language = l.0.clone();
                    self.cmds.push(Cmd::Language);
                }
                self.back();
            }
            Do::World(i) => self.selected = Some(i),
            Do::Play => {
                if let Some(dir) = chosen {
                    self.cmds.push(Cmd::Open { dir, new: None });
                }
            }
            Do::NewWorld => self.new_world(g, o),
            Do::Recreate => {
                if let Some(w) = self.selected.and_then(|i| self.worlds.get(i)) {
                    self.name = Edit::new(&w.name, 32);
                    self.seed = Edit::new(&w.seed.to_string(), 32);
                    self.creative = w.mode != "survival";
                    self.cheats = Some(w.allow_commands);
                    self.difficulty = w.difficulty;
                    self.preset = world::generator::installed().presets().iter().position(|p| p.id.as_str() == w.preset).unwrap_or(0);
                    let settings = w.settings.clone();
                    self.forms.clear();
                    self.need_form(g, settings.as_ref());
                    self.open(Page::Create, g, o);
                }
            }
            Do::EditWorld => self.open(Page::Edit, g, o),
            Do::AskDelete => self.open(Page::Delete, g, o),
            Do::Delete => {
                let dir = self.selected.and_then(|i| self.worlds.get(i)).map(|w| w.dir.clone());
                self.pages.pop();
                self.focus = None;
                if let Some(Err(e)) = dir.map(|d| save::delete(root, &d)) {
                    self.say(g.tr("selectWorld.delete_failure"), e);
                }
                self.selected = None;
                self.reload_worlds();
            }
            Do::Tab(t) => {
                self.tab = t;
                self.focus = Some(id);
            }
            Do::GameMode => self.creative = !self.creative,
            // 按着 Shift 往回换（CycleButton.onPress）
            Do::Difficulty => self.difficulty = world_opts::step(&Difficulty::ALL, self.difficulty, shift),
            Do::Cheats => self.cheats = Some(!self.allow_commands()),
            Do::MapType => {
                self.preset = (self.preset + 1) % world::generator::installed().presets().len();
                self.need_form(g, None);
            }
            Do::Preset(id) => {
                if let Some(f) = self.forms.get_mut(&self.preset) {
                    f.screen.pressed(id);
                    f.fill();
                }
            }
            Do::Create if self.form().is_some_and(|f| f.screen.settings().is_none()) => self.tab = 1, // 选项没填对
            Do::Create => {
                let typed = self.name.text().trim().to_string();
                let name = if typed.is_empty() { g.tr("selectWorld.newWorld") } else { typed };
                let dir = save::free_dir(root, &name);
                let settings = self.form().and_then(|f| f.screen.settings());
                self.cmds.push(Cmd::Open { dir, new: Some(NewWorld { name, seed: save::seed_of(&self.seed.text()), creative: self.creative, allow_commands: self.allow_commands(), difficulty: self.difficulty, preset: self.preset().id.as_str().into(), settings }) });
            }
            Do::SaveName => {
                if let Some(dir) = chosen {
                    let r = save::rename(root, &dir, &self.name.text());
                    self.pages.pop();
                    self.focus = None;
                    self.reload_worlds();
                    if let Err(e) = r {
                        self.say("改名失败".into(), e);
                    }
                }
            }
            // 删掉，下次进这个世界再自动截（EditWorldScreen）
            Do::ResetIcon => {
                if let Some(dir) = chosen {
                    let _ = std::fs::remove_file(crate::world_icon::path(&root.join(dir)));
                    self.reload_worlds();
                }
            }
            Do::OpenFolder => {
                if let Some(dir) = chosen {
                    open_folder(&root.join(dir));
                }
            }
            Do::Backup => {
                if let Some(dir) = chosen {
                    let fmt = crate::options::format;
                    match save::backup(root, &crate::paths::backups(), &dir) {
                        Ok((name, n)) => {
                            let size = format!("{:.2}", n as f64 / 1048576.0);
                            self.say(fmt(&g.tr("selectWorld.edit.backupCreated"), &[&name]), fmt(&g.tr("selectWorld.edit.backupSize"), &[&size]));
                        }
                        Err(e) => self.say(g.tr("selectWorld.edit.backupFailed"), e),
                    }
                }
            }
            Do::BackupFolder => {
                let _ = std::fs::create_dir_all(crate::paths::backups());
                open_folder(&crate::paths::backups());
            }
        }
    }

    // ---------- 画 ----------

    /// 画在模糊层下面的（标题画面的全景图暗角）。
    pub fn draw_behind(&self, g: &mut Gui, cv: &mut Canvas) {
        if !self.in_world
            && let Some(r) = g.tex("gui/title/background/panorama_overlay")
        {
            cv.blit(r, 0.0, 0.0, g.size.0, g.size.1);
        }
    }

    /// 标题画面本身不模糊。
    pub fn blurred(&self) -> bool {
        self.page() != Page::Title
    }

    fn tex(&self, g: &mut Gui, name: &str) -> Option<super::atlas::Rect> {
        g.tex(&format!("gui/{}{name}", if self.in_world { "inworld_" } else { "" }))
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, o: &Options) {
        self.layout(g, o);
        let (w, h) = g.size;
        let page = self.page();
        if page == Page::Title {
            self.draw_title(g, cv);
            let ms = self.opened.elapsed().as_secs_f32() / 2.0;
            cv.alpha = ((ms - 0.5) * 2.0).clamp(0.0, 1.0);
        } else if let Some(r) = self.tex(g, "menu_background") {
            cv.tile(r, 0.0, 0.0, w, h, 32.0, 32.0, 0.0);
        }
        if page == Page::Loading {
            self.loading.draw(g, cv);
        }
        if page == Page::Create {
            self.draw_tab_bar(g, cv);
        }
        if page == Page::ResourcePacks
            && let Some(c) = self.choosing.as_mut()
        {
            c.draw(g, cv, self.in_world);
        }
        let scroll = self.scroll().floor();
        let hover = if self.drag.is_none() { self.hit(g.mouse.0, g.mouse.1) } else { None };
        let widgets = std::mem::take(&mut self.widgets);
        let list = self.list.take();
        if let Some(l) = &list {
            if let Some(r) = self.tex(g, "menu_list_background").filter(|_| !l.plain) {
                cv.tile(r, 0.0, l.y0, w, l.y1 - l.y0, 32.0, 32.0, scroll);
            }
            let old = cv.clip(0.0, l.y0, w, l.y1);
            for (i, wd) in widgets.iter().enumerate().filter(|(_, wd)| wd.list) {
                let y = wd.r[1] - scroll;
                if y + wd.r[3].max(40.0) > l.y0 && y - 20.0 < l.y1 {
                    self.draw_widget(g, cv, wd, [wd.r[0], y, wd.r[2], wd.r[3]], hover == Some(i));
                }
            }
            cv.unclip(old);
            for (n, y) in [("header_separator", l.y0 - 2.0), ("footer_separator", l.y1)] {
                if let Some(r) = self.tex(g, n).filter(|_| !l.plain) {
                    cv.tile(r, 0.0, y, w, 2.0, 32.0, 2.0, 0.0);
                }
            }
            if l.max_scroll() > 0.0 {
                let (x, t) = (l.right + 8.0, l.thumb());
                if let Some(r) = g.sprite("widget/scroller_background") {
                    cv.nine_slice(r, x, l.y0, 6.0, l.y1 - l.y0, [1.0; 4], 0xFFFF_FFFF, false);
                }
                let y = l.y0 + (self.scroll() * (l.y1 - l.y0 - t) / l.max_scroll()).floor();
                if let Some(r) = g.sprite("widget/scroller") {
                    cv.nine_slice(r, x, y, 6.0, t, [1.0; 4], 0xFFFF_FFFF, false);
                }
            }
        }
        self.list = list;
        for (i, wd) in widgets.iter().enumerate().filter(|(_, wd)| !wd.list) {
            if let Some([x, y, pw, ph]) = self.popup.filter(|_| i == self.under) {
                // 下面那一页画完了：蒙一层，再画底板（PopupScreen.extractBackground）
                cv.gradient(0.0, 0.0, w, h, 0xC010_1010, 0xD010_1010);
                if let Some(s) = g.sprite("popup/background") {
                    cv.nine_slice(s, x, y, pw, ph, [6.0; 4], 0xFFFF_FFFF, false);
                }
            }
            self.draw_widget(g, cv, wd, wd.r, hover == Some(i));
        }
        cv.alpha = 1.0;
        // 光影包选项的说明不跟着鼠标，在底部的面板里
        if page == Page::PackOptions
            && let Some(p) = self.pack_panel(g, o, hover.map(|i| widgets[i].id), Instant::now())
        {
            pack_files::draw_panel(g, cv, &p);
        }
        // 提示框：鼠标下面的；没有就看键盘选中的
        let tip = hover.map(|i| (&widgets[i], g.mouse)).filter(|t| t.0.tip.is_some()).or_else(|| {
            let wd = widgets.iter().find(|wd| Some(wd.id) == self.focus && self.slider_edit)?;
            let y = wd.r[1] - if wd.list { scroll } else { 0.0 };
            Some((wd, (wd.r[0], y + 36.0)))
        });
        if let Some((wd, (mx, my))) = tip
            && let Some(t) = &wd.tip
        {
            let lines = if t.contains('§') { t.split('\n').map(str::to_string).collect() } else { g.wrap(t, 170.0) };
            let lines: Vec<(String, u32)> = lines.into_iter().map(|l| (l, 0xFFFF_FFFF)).collect();
            super::screen::tooltip(g, cv, &lines, mx, my, false);
        }
        if let Some(i) = hover {
            self.dialog_tip(g, cv, widgets[i].id);
        }
        self.widgets = widgets;
    }

    /// 标题大字 + 歪着的标语（LogoRenderer / SplashRenderer 的位置和动作）。
    fn draw_title(&self, g: &mut Gui, cv: &mut Canvas) {
        use glam::{Affine2, Vec2};
        let s = cv.scale;
        let cx = (g.size.0 / 2.0).floor();
        // 叫 Minecraft 就画原版大字（从用户自己的 jar 读，LogoRenderer：256×44，顶边 30）；别的名字用字体写
        let image = if self.logo == "Minecraft" { g.tex("gui/title/minecraft") } else { None };
        let half = if let Some(r) = image {
            let (w, h) = (r.w as f32, r.h as f32);
            cv.blit_sub(r, cx - 128.0, 30.0, 256.0, 44.0, 0.0, 0.0, w, h * 44.0 / 64.0, 0xFFFF_FFFF);
            0.0
        } else {
            let tw = g.text_width(&self.logo).max(1.0);
            let k = 4f32.min(256.0 / tw).min((g.size.0 - 20.0) / tw);
            cv.xf = Some(Affine2::from_scale_angle_translation(Vec2::splat(k), 0.0, Vec2::new((cx - tw * k / 2.0) * s, (52.0 - 4.0 * k) * s)));
            g.text(cv, &self.logo, 0.0, 0.0, 0xFFFF_FFFF, true);
            tw * k / 2.0
        };
        if !self.splash.is_empty() {
            let w = g.text_width(&self.splash);
            let ms = (self.opened.elapsed().as_millis() % 1000) as f32 / 1000.0;
            let k = (1.8 - ((ms * std::f32::consts::TAU).sin() * 0.1).abs()) * 100.0 / (w + 32.0);
            let at = Vec2::new((cx + 123f32.max(half + 24.0)) * s, 69.0 * s);
            cv.xf = Some(Affine2::from_scale_angle_translation(Vec2::splat(k), -20f32.to_radians(), at));
            g.text(cv, &self.splash, -(w / 2.0).floor(), -8.0, 0xFFFF_FF00, true);
        }
        cv.xf = None;
    }

    /// 新建世界的页签条背景和两边的分隔线（MenuTabBar）。
    fn draw_tab_bar(&self, g: &mut Gui, cv: &mut Canvas) {
        let w = g.size.0;
        if let Some(r) = g.tex("gui/tab_header_background") {
            cv.tile(r, 0.0, 0.0, w, 24.0, 16.0, 16.0, 0.0);
        }
        let x = |f: fn(f32, f32) -> f32, z: f32, right: bool| self.widgets.iter().filter(|t| matches!(t.kind, Kind::Tab(_))).map(|t| t.r[0] + if right { t.r[2] } else { 0.0 }).fold(z, f);
        let (x0, x1) = (x(f32::min, w, false), x(f32::max, 0.0, true));
        if let Some(r) = g.tex("gui/header_separator") {
            cv.tile(r, 0.0, 22.0, x0, 2.0, 32.0, 2.0, 0.0);
            cv.tile(r, x1, 22.0, w - x1, 2.0, 32.0, 2.0, 0.0);
        }
        if let Some(r) = g.tex("gui/footer_separator") {
            cv.tile(r, 0.0, g.size.1 - 35.0, w, 2.0, 32.0, 2.0, 0.0);
        }
    }

    /// 居中的文字；放不下就来回滚（ActiveTextCollector.defaultScrollingHelper）。
    fn label(&self, g: &mut Gui, cv: &mut Canvas, s: &str, x0: f32, x1: f32, y: f32, color: u32) {
        scrolling_text(g, cv, s, x0, x1, y, color, self.opened.elapsed().as_secs_f64());
    }

    fn draw_widget(&mut self, g: &mut Gui, cv: &mut Canvas, wd: &Widget, r: [f32; 4], hover: bool) {
        let [x, y, w, h] = r;
        let focused = self.focus == Some(wd.id) && wd.id != Do::None;
        let lit = hover || focused;
        let ty = y + ((h - 9.0) / 2.0).floor() + 1.0;
        let color = wd.ink.unwrap_or(if wd.active { 0xFFFF_FFFF } else { 0xFFA0_A0A0 });
        let button = |g: &mut Gui, cv: &mut Canvas| {
            let n = match (wd.active, lit) {
                (false, _) => "widget/button_disabled",
                (_, true) => "widget/button_highlighted",
                _ => "widget/button",
            };
            if let Some(s) = g.sprite(n) {
                cv.nine_slice(s, x, y, w, h, [3.0; 4], 0xFFFF_FFFF, false);
            }
        };
        match wd.kind {
            // 有宽度的：在这么宽里居中，放不下就滚（光影包选项的标题）
            Kind::Text(c, _) if w > 0.0 => fmt_scrolling(g, cv, &wd.label, x, x + w, y, c, self.opened.elapsed().as_secs_f64()),
            // 光影包选项的子屏名字可能带 § 格式码
            Kind::Text(c, a) if wd.label.contains('§') => {
                let x = if a == Align::Center { x - (fmt_width(g, &wd.label) / 2.0).floor() } else { x };
                fmt_draw(g, cv, &wd.label, x, y, c);
            }
            Kind::Text(c, a) => {
                let x = if a == Align::Center { x - (g.text_width(&wd.label) / 2.0).floor() } else { x };
                g.text(cv, &wd.label, x, y, c, true);
            }
            Kind::Header => {
                let Gui { font, atlas, .. } = g;
                font.draw_header(cv, atlas, &wd.label, x, y, 0xFFFF_FFFF);
            }
            Kind::Button if wd.active && !wd.lines.is_empty() => {
                button(g, cv);
                dialog::caption(g, cv, &wd.lines[0], [x + 2.0, x + w - 2.0], ty, self.opened.elapsed().as_secs_f64());
            }
            Kind::Words(_) | Kind::Info | Kind::Item | Kind::Check(_) | Kind::Slide | Kind::Area => self.draw_dialog(g, cv, wd, r, hover, focused),
            Kind::Button => {
                button(g, cv);
                self.label(g, cv, &wd.label, x + 2.0, x + w - 2.0, ty, color);
            }
            Kind::Icon(s) => {
                button(g, cv);
                if let Some(s) = g.sprite(s) {
                    let o = ((20.0 - pages::ICON) / 2.0).floor();
                    cv.blit_c(s, x + o, y + o, pages::ICON, pages::ICON, if wd.active { 0xFFFF_FFFF } else { 0x80FF_FFFF });
                }
            }
            Kind::PackFile(export) => {
                button(g, cv);
                pack_files::draw_icon(cv, x + ((w - 7.0) / 2.0).floor(), y + ((h - 8.0) / 2.0).floor(), export, lit);
            }
            Kind::Row => {}
            Kind::Lock(on) => {
                let state = match (wd.active, lit) {
                    (false, _) => "_disabled",
                    (_, true) => "_highlighted",
                    _ => "",
                };
                if let Some(s) = g.sprite(&format!("widget/{}{state}", if on { "locked_button" } else { "unlocked_button" })) {
                    cv.blit(s, x, y, w, h);
                }
            }
            Kind::Key(look) => {
                button(g, cv);
                let (s, c) = match look {
                    KeyLook::Plain => (wd.label.clone(), color),
                    KeyLook::Capturing => (format!("> {} <", wd.label), 0xFFFF_FF55),
                    KeyLook::Clash => {
                        cv.fill(x - 6.0, y - 1.0, x - 3.0, y + h, 0xFFFF_FF55);
                        (format!("[ {} ]", wd.label), 0xFFFF_FF55)
                    }
                };
                self.label(g, cv, &s, x + 2.0, x + w - 2.0, ty, c);
            }
            Kind::Slider(op) => {
                let v = wd.value;
                let edit = self.drag == Some(Drag::Slider(op)) || (focused && self.slider_edit);
                if let Some(s) = g.sprite(if focused && !edit { "widget/slider_highlighted" } else { "widget/slider" }) {
                    cv.nine_slice(s, x, y, w, h, [1.0; 4], 0xFFFF_FFFF, false);
                }
                if let Some(s) = g.sprite(if hover || edit { "widget/slider_handle_highlighted" } else { "widget/slider_handle" }) {
                    cv.nine_slice(s, x + (v * (w - 8.0)).floor(), y, 8.0, h, [2.0, 2.0, 2.0, 3.0], 0xFFFF_FFFF, false);
                }
                self.label(g, cv, &wd.label, x + 2.0, x + w - 2.0, ty, color);
            }
            Kind::Edit(f) => self.edit(f).draw(g, cv, r, focused, &wd.label),
            Kind::Tab(sel) => {
                let n = match (sel, lit) {
                    (true, true) => "widget/tab_selected_highlighted",
                    (true, _) => "widget/tab_selected",
                    (_, true) => "widget/tab_highlighted",
                    _ => "widget/tab",
                };
                if let Some(s) = g.sprite(n) {
                    cv.nine_slice(s, x, y, w, h, [2.0, 2.0, 2.0, 0.0], 0xFFFF_FFFF, false);
                }
                if sel {
                    if let Some(s) = g.tex("gui/menu_background") {
                        cv.tile(s, x + 2.0, y + 2.0, w - 4.0, h - 2.0, 32.0, 32.0, 0.0);
                    }
                    let lw = g.text_width(&wd.label).min(w - 4.0);
                    let lx = x + ((w - lw) / 2.0).floor();
                    cv.fill(lx, y + h - 2.0, lx + lw, y + h - 1.0, 0xFFFF_FFFF);
                }
                let top = if sel { 0.0 } else { 3.0 };
                let ty = y + ((top + h - 9.0) / 2.0).floor() + 1.0;
                self.label(g, cv, &wd.label, x + 1.0, x + w - 1.0, ty, 0xFFFF_FFFF);
            }
            Kind::Lang => {
                if wd.id == Do::Lang(self.lang) {
                    outline(cv, r, focused);
                }
                let tw = g.text_width(&wd.label);
                g.text(cv, &wd.label, (x + w / 2.0 - tw / 2.0).floor(), y + 5.0, 0xFFFF_FFFF, true);
            }
            Kind::World(i) => self.draw_world(g, cv, r, i, hover, focused),
            Kind::Server(i) => self.draw_server(g, cv, r, i, hover, focused),
            Kind::Lan(i) => self.draw_lan(g, cv, r, i, focused),
            Kind::LanHeader => servers::draw_lan_header(g, cv, r, &wd.label),
            Kind::Pack(look) => {
                button(g, cv);
                // 凹下去的一块、滑块：Iris 用自己的贴图，这里用原版滑条的
                let inset = |g: &mut Gui, cv: &mut Canvas, x: f32, w: f32| {
                    if let Some(s) = g.sprite("widget/slider") {
                        cv.nine_slice(s, x, y + 2.0, w, h - 4.0, [1.0; 4], 0xFFFF_FFFF, false);
                    }
                };
                let knob = |g: &mut Gui, cv: &mut Canvas, x: f32, w: f32, lit: bool| {
                    if let Some(s) = g.sprite(if lit { "widget/slider_handle_highlighted" } else { "widget/slider_handle" }) {
                        cv.nine_slice(s, x.floor(), y + 4.0, w, h - 8.0, [2.0, 2.0, 2.0, 3.0], 0xFFFF_FFFF, false);
                    }
                };
                // 包的语言文件里常带 § 格式码（颜色、粗体），照原版的字体那样认
                let t = self.opened.elapsed().as_secs_f64();
                let vw = fmt_width(g, &wd.aux);
                if look.link {
                    fmt_scrolling(g, cv, &wd.label, x + 2.0, x + w - 11.0, ty, color, t);
                    g.text(cv, ">", x + w - 9.0, ty, color, true);
                } else if look.slider && (lit || self.drag == Some(Drag::PackSlider(match wd.id { Do::PackCell(i) => i, _ => u16::MAX }))) {
                    // 指着、拖着的时候整格是滑条（SliderElementWidget.renderSlider）
                    inset(g, cv, x + 2.0, w - 4.0);
                    knob(g, cv, x + 4.0 + look.knob.max(0.0) * (w - 8.0 - 6.0), 6.0, self.drag.is_some());
                    fmt_draw(g, cv, &wd.aux, (x + w / 2.0 - vw / 2.0).floor(), ty, look.value);
                } else {
                    let name = fmt_width(g, &wd.label);
                    let min = if look.min < 0.0 { w - name - 16.0 } else { look.min };
                    let section = min.max(vw + 8.0).min(w - 8.0);
                    let sx = x + w - section - 2.0;
                    inset(g, cv, sx, section);
                    if look.slider && look.knob >= 0.0 {
                        knob(g, cv, sx + 2.0 + look.knob * (section - 4.0 - 4.0), 4.0, false);
                    }
                    // 名字靠左，放不下就滚
                    if name <= sx - x - 8.0 {
                        fmt_draw(g, cv, &wd.label, x + 6.0, ty, look.name);
                    } else {
                        fmt_scrolling(g, cv, &wd.label, x + 4.0, sx - 2.0, ty, look.name, t);
                    }
                    fmt_draw(g, cv, &wd.aux, (sx + section / 2.0 - vw / 2.0).floor(), ty, look.value);
                }
            }
        }
    }

    /// 世界列表的一行（WorldSelectionList.WorldListEntry）。
    fn draw_world(&self, g: &mut Gui, cv: &mut Canvas, r: [f32; 4], i: usize, hover: bool, focused: bool) {
        let [x, y, w, _] = r;
        let Some(info) = self.worlds.get(i) else { return };
        if self.selected == Some(i) {
            outline(cv, r, focused);
        }
        let (cx, cy) = (x + 2.0, y + 2.0);
        let icon = self.icons.get(i).and_then(|i| i.as_deref()).and_then(|png| g.server_icon(png));
        if let Some(s) = icon.or_else(|| g.tex("misc/unknown_server")) {
            cv.blit(s, cx, cy, 32.0, 32.0);
        }
        let t = save::local_time(info.played);
        let date = format!("{} ({}/{}/{} {:02}:{:02})", info.dir, t[0], t[1], t[2], t[3], t[4]);
        let (line, c) = match &info.broken {
            Some(e) => (format!("{}：{e}", g.tr("selectWorld.unable_to_load")), 0xFFFF_5555),
            None => (world_line(info, &|k| g.tr(k)), 0xFF80_8080),
        };
        let old = cv.clip(x, y, x + w - 2.0, y + 36.0);
        g.text(cv, &info.name, cx + 35.0, cy + 1.0, 0xFFFF_FFFF, true);
        g.text(cv, &date, cx + 35.0, cy + 12.0, 0xFF80_8080, true);
        g.text(cv, &line, cx + 35.0, cy + 21.0, c, true);
        cv.unclip(old);
        if hover {
            cv.fill(cx, cy, cx + 32.0, cy + 32.0, 0xA090_9090);
            let n = match (info.broken.is_some(), g.mouse.0 < cx + 32.0) {
                (true, true) => "world_list/error_highlighted",
                (true, false) => "world_list/error",
                (_, true) => "world_list/join_highlighted",
                _ => "world_list/join",
            };
            if let Some(s) = g.sprite(n) {
                cv.blit(s, cx, cy, 32.0, 32.0);
            }
        }
    }
}

/// 居中的文字；放不下就来回滚，`t` 是过了几秒。模组界面的按钮也用（`gui/modui.rs`）。
#[allow(clippy::too_many_arguments)]
pub fn scrolling_text(g: &mut Gui, cv: &mut Canvas, s: &str, x0: f32, x1: f32, y: f32, color: u32, t: f64) {
    let w = g.text_width(s);
    let room = x1 - x0;
    if w <= room {
        let x = (x0 + x1) / 2.0 - w / 2.0;
        g.text(cv, s, x.floor(), y, color, true);
        return;
    }
    let old = cv.clip(x0, y - 4.0, x1, y + 14.0);
    g.text(cv, s, x0 - scrolled(w - room, t), y, color, true);
    cv.unclip(old);
}

/// 多出来 `over` 这么宽的字来回滚，过了 `t` 秒滚到哪。
fn scrolled(over: f32, t: f64) -> f32 {
    let period = (over * 0.5).max(3.0) as f64;
    let k = (std::f64::consts::FRAC_PI_2 * (std::f64::consts::TAU * t / period).cos()).sin() / 2.0 + 0.5;
    (k * over as f64) as f32
}

/// 带 § 格式码的字有多宽（格式码不占宽）。
fn fmt_width(g: &mut Gui, s: &str) -> f32 {
    g.font.width_fmt(s, &mut g.atlas, false)
}

/// 画带 § 格式码的字，带阴影。
fn fmt_draw(g: &mut Gui, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32) {
    g.font.draw_fmt(cv, &mut g.atlas, s, x, y, color, true, false);
}

/// [`scrolling_text`] 的带 § 格式码的写法。
#[allow(clippy::too_many_arguments)]
fn fmt_scrolling(g: &mut Gui, cv: &mut Canvas, s: &str, x0: f32, x1: f32, y: f32, color: u32, t: f64) {
    let w = fmt_width(g, s);
    let room = x1 - x0;
    if w <= room {
        fmt_draw(g, cv, s, ((x0 + x1) / 2.0 - w / 2.0).floor(), y, color);
        return;
    }
    let old = cv.clip(x0, y - 4.0, x1, y + 14.0);
    fmt_draw(g, cv, s, x0 - scrolled(w - room, t), y, color);
    cv.unclip(old);
}

/// 选中的行：外框 + 黑底（AbstractSelectionList.extractSelection）。
fn outline(cv: &mut Canvas, [x, y, w, h]: [f32; 4], focused: bool) {
    cv.fill(x, y, x + w, y + h, if focused { 0xFFFF_FFFF } else { 0xFF80_8080 });
    cv.fill(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0, 0xFF00_0000);
}

/// 用浏览器打开网址；调用的地方查过它是 http 或 https。
pub fn open_url(url: &str) {
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

fn open_folder(p: &Path) {
    let Ok(p) = std::path::absolute(p) else { return };
    let cmd = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(cmd).arg(p).spawn() {
        eprintln!("打不开文件夹：{e}");
    }
}

/// 世界列表第三行：游戏模式，允许作弊的后面加上（`LevelSummary.createInfo`）。
pub(crate) fn world_line(info: &save::Info, tr: &dyn Fn(&str) -> String) -> String {
    let mode = tr(&format!("gameMode.{}", info.mode));
    if info.allow_commands { format!("{mode}, {}", tr("selectWorld.commands")) } else { mode }
}

#[cfg(test)]
mod scenario_multiplayer_screens;
#[cfg(test)]
mod scenario_open_to_lan;
#[cfg(test)]
mod scenario_resource_packs;

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn setup() -> (Gui, Options, Menu) {
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        let o = Options::default();
        let m = Menu::title(&mut g, &o, false);
        (g, o, m)
    }

    fn find(m: &Menu, id: Do) -> [f32; 4] {
        m.widgets.iter().find(|w| w.id == id).map(|w| m.rect(w)).unwrap()
    }

    fn click(g: &mut Gui, o: &mut Options, m: &mut Menu, id: Do) {
        m.layout(g, o);
        let r = find(m, id);
        g.mouse = (r[0] + r[2] - 5.0, r[1] + r[3] / 2.0);
        m.mouse_down(g, o, 0, false);
        m.mouse_up();
    }

    #[test]
    fn walk_through_pages() {
        let (mut g, mut o, mut m) = setup();
        click(&mut g, &mut o, &mut m, Do::Open(Page::Options));
        click(&mut g, &mut o, &mut m, Do::Opt(Opt::Fov));
        assert!(o.fov > 100);
        assert!(m.cmds.iter().any(|c| matches!(c, Cmd::Changed(Opt::Fov))));
        click(&mut g, &mut o, &mut m, Do::Open(Page::Controls));
        click(&mut g, &mut o, &mut m, Do::Open(Page::Keys));
        click(&mut g, &mut o, &mut m, Do::Bind(Act::Forward));
        m.key(&mut g, &mut o, KeyCode::ArrowUp, None, false, false, false, &mut || None);
        assert_eq!(o.bind(Act::Forward), Bind::Key(KeyCode::ArrowUp));
        click(&mut g, &mut o, &mut m, Do::ResetAllKeys);
        assert!(o.is_default(Act::Forward));
        for _ in 0..5 {
            m.key(&mut g, &mut o, KeyCode::Escape, None, false, false, false, &mut || None);
        }
        assert_eq!(m.page(), Page::Title);
    }

    // world-icon / 列表里的图标 / 重置图标
    #[test]
    fn reset_icon_needs_an_icon() {
        let root = std::env::temp_dir().join(format!("rmc-test-{}-icon-list", std::process::id()));
        let world = root.join("w");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("world.json"), "{}").unwrap();
        let shot = gfx::Shot { width: 100, height: 100, rgb: vec![9; 100 * 100 * 3] };
        crate::world_icon::write(&world, &shot).unwrap();
        for has in [true, false] {
            let (mut g, o, mut m) = setup();
            m.test_worlds(&root, "w");
            assert_eq!(m.icons.iter().map(Option::is_some).collect::<Vec<_>>(), [has]);
            m.pages.push((Page::Edit, 0.0));
            m.layout(&mut g, &o);
            let button = m.widgets.iter().find(|w| w.id == Do::ResetIcon).expect("编辑页应有重置图标");
            assert_eq!(button.active, has);
            let _ = std::fs::remove_file(crate::world_icon::path(&world));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 规格 far-view：远景没开时调不了多远；点开关当场报改动。
    #[test]
    fn far_distance_needs_far_view() {
        let (mut g, mut o, mut m) = setup();
        g.max_scale = 1; // 全部选项都看得见
        g.resize(1280, 720);
        m.open(Page::Video, &g, &o);
        let slider = |m: &mut Menu, g: &mut Gui, o: &Options| {
            let id = format!("{:?}", Do::Opt(Opt::LodLevels));
            m.test_active(g, o).into_iter().find(|w| w.0 == id).expect("没有远景距离").1
        };
        assert!(!slider(&mut m, &mut g, &o));
        click(&mut g, &mut o, &mut m, Do::Opt(Opt::FarView));
        assert_eq!(o.levels(), 7);
        assert!(m.cmds.iter().any(|c| matches!(c, Cmd::Changed(Opt::FarView))));
        assert!(slider(&mut m, &mut g, &o));
    }

    #[test]
    fn view_distance_waits_for_release() {
        let (mut g, mut o, mut m) = setup();
        g.max_scale = 1; // 全部选项都看得见
        g.resize(1280, 720);
        m.open(Page::Video, &g, &o);
        m.layout(&mut g, &o);
        let r = find(&m, Do::Opt(Opt::RenderDistance));
        g.mouse = (r[0] + 4.0, r[1] + 5.0);
        m.mouse_down(&mut g, &mut o, 0, false);
        assert_eq!(o.render_distance, 2);
        assert!(!m.cmds.iter().any(|c| matches!(c, Cmd::Changed(_))));
        m.mouse_up();
        assert!(m.cmds.iter().any(|c| matches!(c, Cmd::Changed(Opt::RenderDistance))));
    }

    #[test]
    fn every_page_lays_out_at_minimum_size() {
        let (mut g, o, mut m) = setup();
        g.resize(320, 240);
        for p in ["pause", "options", "video", "sound", "controls", "mouse", "keys", "access", "skin", "create", "edit", "delete"] {
            m.open(Page::parse(p).unwrap(), &g, &o);
            m.layout(&mut g, &o);
            for w in m.widgets.iter().filter(|w| !w.list && w.r[2] > 0.0) {
                let r = w.r;
                assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= 320.0 && r[1] + r[3] <= 240.0, "{p}: {:?} {r:?}", w.id);
            }
        }
    }
}
