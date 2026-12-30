//! 对话框的写法，照抄原版 26.3 `server/dialog`（openspec 变更 commands-display design.md D5）。
//! 数据包的 `dialog/*.json` 和命令里的 SNBT 都先变成 NBT 再读。文字组件原样留着，画的时候才变成字。

use super::component;
use super::ids::{Registry, vanilla as listed_in};
use super::nbt::{Compound, Tag};
use super::numbers::tag_of;
use super::tree::Missing;
use crate::item::Stack;
use modjar::pack::Pack;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use world::Identifier;
use world::blocks::reg;

type Read<T> = Result<T, String>;

/// 另一个对话框：名字，或者直接写在这里（`Holder<Dialog>`）。
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Name(String),
    Inline(Arc<Dialog>),
}

/// 按钮按下以后（`DialogAction`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum After {
    Close,
    None,
    Wait,
}

/// `Dialog` 和 `CommonDialogData`
#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub title: Tag,
    /// 在别的对话框的按钮上叫什么。
    pub external_title: Option<Tag>,
    pub escape: bool,
    pub pause: bool,
    pub after: After,
    pub body: Vec<Body>,
    pub inputs: Vec<Input>,
    pub kind: Kind,
    /// 读进来时的原文，发给客户端的就是它（openspec 变更 net-dialogs-camera design.md D1）。
    source: Tag,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Notice(Button),
    Confirmation(Button, Button),
    /// 底下的退出按钮另放。
    MultiAction { actions: Vec<Button>, exit: Option<Button>, columns: usize },
    List { dialogs: Listed, exit: Option<Button>, columns: usize, width: i32 },
    ServerLinks { exit: Option<Button>, columns: usize, width: i32 },
}

/// `HolderSet<Dialog>`
#[derive(Clone, Debug, PartialEq)]
pub enum Listed {
    Tag(String),
    Links(Vec<Link>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: Tag,
    pub tooltip: Option<Tag>,
    pub width: i32,
    pub action: Option<Action>,
}

/// `Action`：点击事件，和按输入拼出来的两种。
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    OpenUrl(String),
    RunCommand(String),
    SuggestCommand(String),
    ShowDialog(Link),
    CopyToClipboard(String),
    /// 几段字，每段后面接哪个输入的值。
    Template(Vec<(String, Option<String>)>),
    /// 翻页、发给服务器的自定义动作：对话框里没有书，单人的服务器也不收。
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Message { text: Tag, width: i32 },
    /// 引擎没有的物品是 None，位置照留。
    Item { item: Option<Stack>, text: Option<(Tag, i32)>, count: bool, tooltip: bool, size: [i32; 2] },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub key: String,
    pub label: Tag,
    pub control: Control,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Text {
        width: i32,
        labelled: bool,
        initial: String,
        max: usize,
        /// 能写几行、框多高；不写是单行。
        lines: Option<(Option<i32>, Option<i32>)>,
    },
    Boolean { initial: bool, on_true: String, on_false: String },
    Options { width: i32, labelled: bool, entries: Vec<Choice>, initial: usize },
    Range(Range),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub display: Option<Tag>,
}

/// `NumberRangeInput`
#[derive(Clone, Debug, PartialEq)]
pub struct Range {
    pub width: i32,
    pub format: String,
    pub start: f32,
    pub end: f32,
    pub initial: Option<f32>,
    pub step: Option<f32>,
}

// ---------------- 读 ----------------

fn text(c: &Compound, k: &str) -> Read<Option<Tag>> {
    let Some(t) = c.get(k) else { return Ok(None) };
    component::check(t, &mut Missing::default()).map_err(|e| format!("{k}：{e}"))?;
    Ok(Some(t.clone()))
}

fn need<T>(v: Option<T>, k: &str) -> Read<T> {
    v.ok_or_else(|| format!("缺 {k}"))
}

fn string(c: &Compound, k: &str) -> Read<Option<String>> {
    c.get(k).map(|t| t.as_str().map(str::to_string).ok_or_else(|| format!("{k} 要是字符串"))).transpose()
}

fn flag(c: &Compound, k: &str, or: bool) -> Read<bool> {
    c.get(k).map_or(Ok(or), |t| t.as_f64().map(|v| v != 0.0).ok_or_else(|| format!("{k} 要是真假")))
}

fn number(c: &Compound, k: &str) -> Read<Option<f64>> {
    c.get(k).map(|t| t.as_f64().ok_or_else(|| format!("{k} 要是数"))).transpose()
}

fn ranged(c: &Compound, k: &str, max: i32) -> Read<Option<i32>> {
    let Some(v) = number(c, k)? else { return Ok(None) };
    let n = v as i32;
    if (1..=max).contains(&n) { Ok(Some(n)) } else { Err(format!("{k} 要在 1 到 {max} 之间：{v}")) }
}

/// `Dialog.WIDTH_CODEC`
fn width(c: &Compound, k: &str, or: i32) -> Read<i32> {
    Ok(ranged(c, k, 1024)?.unwrap_or(or))
}

fn compound<'a>(t: &'a Tag, what: &str) -> Read<&'a Compound> {
    t.as_compound().ok_or_else(|| format!("{what}要是一组键值：{t}"))
}

fn list<'a>(c: &'a Compound, k: &str) -> Read<Option<&'a [Tag]>> {
    match c.get(k) {
        None => Ok(None),
        Some(Tag::List(l)) => Ok(Some(l)),
        Some(_) => Err(format!("{k} 要是列表")),
    }
}

/// `type` 去掉 `minecraft:`。
fn kind(c: &Compound) -> Read<String> {
    kind_in(c, "type")
}

fn kind_in(c: &Compound, k: &str) -> Read<String> {
    let id = super::full_id(&need(string(c, k)?, k)?);
    Ok(id.strip_prefix("minecraft:").unwrap_or(&id).to_string())
}

fn is_key(s: &str) -> bool {
    s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn link(t: &Tag) -> Read<Link> {
    match t.as_str() {
        Some(id) => Ok(Link::Name(super::full_id(id))),
        None => Ok(Link::Inline(Arc::new(Dialog::read(t)?))),
    }
}

/// `ParsedTemplate`，一个变量也没有不行。
fn template(s: &str) -> Read<Vec<(String, Option<String>)>> {
    let mut parts = Vec::new();
    let (mut rest, mut from) = (s, 0);
    while let Some(i) = rest[from..].find('$').map(|i| i + from) {
        if !rest[i + 1..].starts_with('(') {
            from = i + 1;
            continue;
        }
        let end = rest[i..].find(')').ok_or_else(|| format!("模板“{s}”的变量没有写完"))? + i;
        let name = &rest[i + 2..end];
        if !is_key(name) {
            return Err(format!("模板“{s}”的变量名“{name}”不合法"));
        }
        parts.push((rest[..i].to_string(), Some(name.to_string())));
        (rest, from) = (&rest[end + 1..], 0);
    }
    if parts.is_empty() {
        return Err(format!("模板“{s}”里没有变量"));
    }
    parts.push((rest.to_string(), None));
    Ok(parts)
}

/// `ExtraCodecs.UNTRUSTED_URI`：http 或 https，写法过得了 `java.net.URI`。
fn is_url(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    let Some(rest) = low.strip_prefix("http://").or_else(|| low.strip_prefix("https://")) else { return false };
    let escaped = |i: usize| rest.as_bytes().get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
    let good = |(i, c): (usize, char)| match c {
        '%' => escaped(i),
        _ => !c.is_whitespace() && !c.is_control() && !"\"<>\\^`{|}".contains(c),
    };
    !rest.is_empty() && !rest.starts_with(['/', '?', '#']) && rest.char_indices().all(good)
}

/// `ExtraCodecs.CHAT_STRING`
fn chat_string(s: String) -> Read<String> {
    match s.chars().find(|&c| c == '§' || c < ' ' || c == '\u{7f}') {
        Some(c) => Err(format!("命令里不能有 {c:?}")),
        None => Ok(s),
    }
}

impl Action {
    fn read(t: &Tag) -> Read<Self> {
        Self::read_as(t, "type")
    }

    /// 文字组件的 `click_event`：哪一种写在 `action` 里，别的一样。
    pub(super) fn click(t: &Tag) -> Read<Self> {
        Self::read_as(t, "action")
    }

    fn read_as(t: &Tag, key: &str) -> Read<Self> {
        let c = compound(t, "动作")?;
        let get = |k: &str| need(string(c, k)?, k);
        Ok(match kind_in(c, key)?.as_str() {
            "open_url" => {
                let url = get("url")?;
                if !is_url(&url) {
                    return Err(format!("网址只能是 http 或 https：{url}"));
                }
                Action::OpenUrl(url)
            }
            "run_command" => Action::RunCommand(chat_string(get("command")?)?),
            "suggest_command" => Action::SuggestCommand(chat_string(get("command")?)?),
            "show_dialog" => Action::ShowDialog(link(need(c.get("dialog"), "dialog")?)?),
            "copy_to_clipboard" => Action::CopyToClipboard(get("value")?),
            "change_page" => {
                need(ranged(c, "page", i32::MAX)?, "page")?;
                Action::Nothing
            }
            "custom" | "dynamic/custom" => {
                let id = get("id")?;
                Identifier::try_parse(&id).ok_or_else(|| format!("id 不合法：{id}"))?;
                Action::Nothing
            }
            "dynamic/run_command" => Action::Template(template(&get("template")?)?),
            k => return Err(format!("没有 {k} 这种动作")),
        })
    }

    /// 模板代入输入的值，没有的是空的（`CommandTemplate.createAction`）；别的原样。
    pub fn fill(&self, value: &dyn Fn(&str) -> Option<String>) -> Action {
        let Action::Template(parts) = self else { return self.clone() };
        Action::RunCommand(parts.iter().map(|(s, v)| format!("{s}{}", v.as_deref().and_then(value).unwrap_or_default())).collect())
    }
}

impl Button {
    fn read(t: &Tag) -> Read<Self> {
        let c = compound(t, "按钮")?;
        Ok(Self {
            label: need(text(c, "label")?, "label")?,
            tooltip: text(c, "tooltip")?,
            width: width(c, "width", 150)?,
            action: c.get("action").map(Action::read).transpose()?,
        })
    }

    /// `NoticeDialog.DEFAULT_ACTION`
    fn ok() -> Self {
        let label = Tag::Compound(Compound::from([("translate".to_string(), Tag::String("gui.ok".into()))]));
        Self { label, tooltip: None, width: 150, action: None }
    }

    fn get(c: &Compound, k: &str) -> Read<Option<Self>> {
        c.get(k).map(|t| Self::read(t).map_err(|e| format!("{k}：{e}"))).transpose()
    }
}

/// `PlainMessage.CODEC`：一组键值，或者直接是文字组件。
fn message(t: &Tag) -> Read<(Tag, i32)> {
    if let Some(c) = t.as_compound().filter(|c| c.contains_key("contents")) {
        return Ok((need(text(c, "contents")?, "contents")?, width(c, "width", 200)?));
    }
    component::check(t, &mut Missing::default())?;
    Ok((t.clone(), 200))
}

/// `ItemStackTemplate.CODEC`：一组键值，或者只有 id。原版有、引擎没有的物品是 None。
fn item(t: &Tag) -> Read<Option<Stack>> {
    let whole;
    let c = match t.as_str() {
        Some(_) => {
            whole = Compound::from([("id".to_string(), t.clone())]);
            &whole
        }
        None => compound(t, "物品")?,
    };
    let id = super::full_id(&need(string(c, "id")?, "物品的 id")?);
    if id == "minecraft:air" || reg().item(&id).is_none() && !listed_in(Registry::Item, &id) {
        return Err(format!("没有物品 {id}"));
    }
    ranged(c, "count", 99)?;
    Ok(super::item_nbt::read(c))
}

fn body(t: &Tag) -> Read<Body> {
    let c = compound(t, "正文")?;
    match kind(c)?.as_str() {
        "plain_message" => {
            need(c.get("contents"), "contents")?;
            let (text, width) = message(t)?;
            Ok(Body::Message { text, width })
        }
        "item" => {
            Ok(Body::Item {
                item: item(need(c.get("item"), "item")?)?,
                text: c.get("description").map(message).transpose()?,
                count: flag(c, "show_decorations", true)?,
                tooltip: flag(c, "show_tooltip", true)?,
                size: [ranged(c, "width", 256)?.unwrap_or(16), ranged(c, "height", 256)?.unwrap_or(16)],
            })
        }
        k => Err(format!("没有 {k} 这种正文")),
    }
}

fn input(t: &Tag) -> Read<Input> {
    let c = compound(t, "输入")?;
    let key = need(string(c, "key")?, "key")?;
    if !is_key(&key) {
        return Err(format!("输入的名字“{key}”不合法"));
    }
    let label = need(text(c, "label")?, "label")?;
    let labelled = || flag(c, "label_visible", true);
    let control = match kind(c)?.as_str() {
        "text" => {
            let max = ranged(c, "max_length", i32::MAX)?.unwrap_or(32) as usize;
            let initial = string(c, "initial")?.unwrap_or_default();
            if initial.encode_utf16().count() > max {
                return Err("开头的字比最多能写的还长".into());
            }
            let lines = c.get("multiline").map(|t| {
                let m = compound(t, "multiline")?;
                Ok::<_, String>((ranged(m, "max_lines", i32::MAX)?, ranged(m, "height", 512)?))
            });
            Control::Text { width: width(c, "width", 200)?, labelled: labelled()?, initial, max, lines: lines.transpose()? }
        }
        "boolean" => Control::Boolean {
            initial: flag(c, "initial", false)?,
            on_true: string(c, "on_true")?.unwrap_or_else(|| "true".into()),
            on_false: string(c, "on_false")?.unwrap_or_else(|| "false".into()),
        },
        "single_option" => {
            let mut initial = None;
            let mut entries = Vec::new();
            for t in need(list(c, "options")?.filter(|l| !l.is_empty()), "options")? {
                if let Some(id) = t.as_str() {
                    entries.push(Choice { id: id.into(), display: None });
                    continue;
                }
                let o = compound(t, "选项")?;
                if flag(o, "initial", false)? && initial.replace(entries.len()).is_some() {
                    return Err("不止一个选项写了 initial".into());
                }
                entries.push(Choice { id: need(string(o, "id")?, "id")?, display: text(o, "display")? });
            }
            Control::Options { width: width(c, "width", 200)?, labelled: labelled()?, entries, initial: initial.unwrap_or(0) }
        }
        "number_range" => {
            let get = |k: &str| Ok::<_, String>(number(c, k)?.map(|v| v as f32));
            let r = Range {
                width: width(c, "width", 200)?,
                format: string(c, "label_format")?.unwrap_or_else(|| "options.generic_value".into()),
                start: need(get("start")?, "start")?,
                end: need(get("end")?, "end")?,
                initial: get("initial")?,
                step: get("step")?,
            };
            if r.initial.is_some_and(|v| v < r.start.min(r.end) || v > r.start.max(r.end)) {
                return Err("initial 不在范围里".into());
            }
            if r.step.is_some_and(|s| s.is_nan() || s <= 0.0) {
                return Err("step 要大于 0".into());
            }
            Control::Range(r)
        }
        k => return Err(format!("没有 {k} 这种输入")),
    };
    Ok(Input { key, label, control })
}

impl Dialog {
    pub(crate) fn read(t: &Tag) -> Read<Self> {
        let c = compound(t, "对话框")?;
        let exit = || Button::get(c, "exit_action");
        let columns = || Ok::<_, String>(ranged(c, "columns", i32::MAX)?.unwrap_or(2) as usize);
        let kind = match kind(c)?.as_str() {
            "notice" => Kind::Notice(Button::get(c, "action")?.unwrap_or_else(Button::ok)),
            "confirmation" => Kind::Confirmation(need(Button::get(c, "yes")?, "yes")?, need(Button::get(c, "no")?, "no")?),
            "multi_action" => {
                let actions = need(list(c, "actions")?.filter(|l| !l.is_empty()), "actions")?;
                Kind::MultiAction { actions: actions.iter().map(Button::read).collect::<Read<_>>()?, exit: exit()?, columns: columns()? }
            }
            "dialog_list" => {
                let dialogs = match need(c.get("dialogs"), "dialogs")? {
                    Tag::List(l) => Listed::Links(l.iter().map(link).collect::<Read<_>>()?),
                    t => match t.as_str().and_then(|s| s.strip_prefix('#')) {
                        Some(tag) => Listed::Tag(super::full_id(tag)),
                        None => Listed::Links(vec![link(t)?]),
                    },
                };
                Kind::List { dialogs, exit: exit()?, columns: columns()?, width: width(c, "button_width", 150)? }
            }
            "server_links" => Kind::ServerLinks { exit: exit()?, columns: columns()?, width: width(c, "button_width", 150)? },
            k => return Err(format!("没有 {k} 这种对话框")),
        };
        let after = match string(c, "after_action")?.as_deref() {
            None | Some("close") => After::Close,
            Some("none") => After::None,
            Some("wait_for_response") => After::Wait,
            Some(k) => return Err(format!("没有 {k} 这种 after_action")),
        };
        let pause = flag(c, "pause", true)?;
        if pause && after == After::None {
            return Err("会暂停游戏的对话框，after_action 不能是 none".into());
        }
        let bodies = match c.get("body") {
            None => Vec::new(),
            Some(Tag::List(l)) => l.iter().map(body).collect::<Read<_>>()?,
            Some(t) => vec![body(t)?],
        };
        Ok(Self {
            title: need(text(c, "title")?, "title")?,
            external_title: text(c, "external_title")?,
            escape: flag(c, "can_close_with_escape", true)?,
            pause,
            after,
            body: bodies,
            inputs: list(c, "inputs")?.unwrap_or_default().iter().map(input).collect::<Read<_>>()?,
            kind,
            source: t.clone(),
        })
    }

    /// 写成网络上的 NBT，[`Dialog::from_bytes`] 读得回来。
    pub fn to_bytes(&self) -> Vec<u8> {
        self.source.to_bytes()
    }

    pub fn from_bytes(data: &[u8]) -> Read<Self> {
        Self::read(&Tag::from_bytes(data)?)
    }

    /// 在别处的按钮上叫什么（`computeExternalTitle`）。
    pub fn outside_title(&self) -> &Tag {
        self.external_title.as_ref().unwrap_or(&self.title)
    }

    /// 按 Esc 时做什么（`onCancel`）。
    pub fn on_cancel(&self) -> Option<&Action> {
        match &self.kind {
            Kind::Notice(b) | Kind::Confirmation(_, b) => b.action.as_ref(),
            Kind::MultiAction { exit, .. } | Kind::List { exit, .. } | Kind::ServerLinks { exit, .. } => exit.as_ref()?.action.as_ref(),
        }
    }

    /// 里面提到的别的对话框。
    fn links<'a>(&'a self, out: &mut Vec<&'a Link>) {
        let mut buttons: Vec<&Button> = Vec::new();
        match &self.kind {
            Kind::Notice(b) => buttons.push(b),
            Kind::Confirmation(a, b) => buttons.extend([a, b]),
            Kind::MultiAction { actions, exit, .. } => buttons.extend(actions.iter().chain(exit)),
            Kind::List { dialogs, exit, .. } => {
                buttons.extend(exit);
                if let Listed::Links(l) = dialogs {
                    out.extend(l);
                }
            }
            Kind::ServerLinks { exit, .. } => buttons.extend(exit),
        }
        out.extend(buttons.into_iter().filter_map(|b| match &b.action {
            Some(Action::ShowDialog(l)) => Some(l),
            _ => None,
        }));
    }
}

impl Range {
    fn first(&self) -> f32 {
        self.initial.unwrap_or((self.start + self.end) / 2.0)
    }

    fn slider_of(&self, v: f32) -> f32 {
        if self.start == self.end { 0.5 } else { (v - self.start) / (self.end - self.start) }
    }

    /// 滑块开始时在哪，0 到 1。
    pub fn slider(&self) -> f32 {
        self.slider_of(self.first())
    }

    /// 滑块在这里时的值（`computeScaledValue`）：从开头的值起按步长走。
    pub fn value(&self, at: f32) -> f32 {
        let v = self.start + at * (self.end - self.start);
        let Some(step) = self.step else { return v };
        let first = self.first();
        // Math.round
        let n = ((v - first) / step + 0.5).floor();
        let out = first + n * step;
        if (0.0..=1.0).contains(&self.slider_of(out)) { out } else { first + (n - n.signum() * (n != 0.0) as i32 as f32) * step }
    }

    /// 写成字（`NumberRangeHandler`）：整数不带小数点。
    pub fn shown(&self, at: f32) -> String {
        let v = self.value(at);
        if v == v as i32 as f32 { (v as i32).to_string() } else { super::nbt::java_float(v) }
    }
}

// ---------------- 数据包 ----------------

/// 载入了的对话框和它们的标签。
#[derive(Clone, Debug, Default)]
pub struct Dialogs {
    all: BTreeMap<String, Arc<Dialog>>,
    tags: HashMap<String, Vec<String>>,
}

type Files = Arc<Vec<(String, Vec<u8>)>>;

fn files_of(p: &Pack) -> Vec<(String, Vec<u8>)> {
    p.data("dialog", ".json").filter_map(|(id, f)| Some((id, p.read(&f)?))).collect()
}

/// 官方 jar 里的，读一次记着。标签（`pause_screen_additions`、`quick_actions`）在那里都是空的。
fn vanilla(jar: &Path) -> Files {
    static READ: OnceLock<Mutex<HashMap<PathBuf, Files>>> = OnceLock::new();
    let mut read = READ.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    // 打不开时数值提供器那边已经写了日志
    read.entry(jar.to_path_buf()).or_insert_with(|| Arc::new(Pack::open(jar).map(|p| files_of(&p)).unwrap_or_default())).clone()
}

impl Dialogs {
    /// `before` 是重读之前的：对话框只在打开世界时读（`RegistryDataLoader.WORLD_REGISTRIES`），重读时接着用它的，只重读标签。
    /// `tags` 是合并好的标签：名字 → 成员。
    pub(super) fn load(
        jar: Option<&Path>,
        packs: &[Pack],
        before: Option<&Self>,
        tags: impl FnOnce(&BTreeMap<String, Arc<Dialog>>) -> HashMap<String, Vec<String>>,
    ) -> Self {
        let all = before.map_or_else(|| Self::open(jar, packs), |b| b.all.clone());
        let tags = tags(&all);
        Self { all, tags }
    }

    fn open(jar: Option<&Path>, packs: &[Pack]) -> BTreeMap<String, Arc<Dialog>> {
        let mut raw: BTreeMap<String, Vec<u8>> = jar.map(vanilla).unwrap_or_default().iter().cloned().collect();
        for p in packs {
            raw.extend(files_of(p));
        }
        let mut all = BTreeMap::new();
        for (id, bytes) in raw {
            let json = serde_json::from_slice(modjar::strip_bom(&bytes)).map_err(|e| e.to_string());
            match json.and_then(|j| Dialog::read(&tag_of(&j))) {
                Ok(d) => {
                    all.insert(id, Arc::new(d));
                }
                Err(e) => world::log::warn(format!("数据包的 dialog {id} 没有载入：{e}")),
            }
        }
        // 提到的对话框没有的也不要，去掉一个可能又让别的缺了
        loop {
            let lost: Vec<(String, String)> = all.iter().filter_map(|(id, d)| Some((id.clone(), missing(&all, d)?))).collect();
            if lost.is_empty() {
                break;
            }
            for (id, name) in lost {
                world::log::warn(format!("数据包的 dialog {id} 没有载入：提到的 {name} 没有"));
                all.remove(&id);
            }
        }
        all
    }

    /// 客户端照服务端给的拼一份：名字和内容、标签。
    pub fn received(all: BTreeMap<String, Arc<Dialog>>, tags: HashMap<String, Vec<String>>) -> Self {
        Self { all, tags }
    }

    /// 全部对话框，按名字排。
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<Dialog>)> {
        self.all.iter()
    }

    /// 标签的名字和成员。
    pub fn tags(&self) -> impl Iterator<Item = (&String, &Vec<String>)> {
        self.tags.iter()
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Dialog>> {
        self.all.get(id)
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.all.keys()
    }

    pub fn follow(&self, l: &Link) -> Option<Arc<Dialog>> {
        match l {
            Link::Name(id) => self.all.get(id).cloned(),
            Link::Inline(d) => Some(d.clone()),
        }
    }

    /// 标签里的，没有这个标签是空的。
    pub fn tagged(&self, tag: &str) -> Vec<Arc<Dialog>> {
        self.tags.get(tag).into_iter().flatten().filter_map(|id| self.all.get(id).cloned()).collect()
    }

    /// 暂停界面上多出来的按钮打开哪个（`PauseScreen.getCustomAdditions`）。
    pub fn pause_additions(&self) -> Option<Arc<Dialog>> {
        self.gathered("minecraft:pause_screen_additions", "minecraft:custom_options")
    }

    /// 快捷操作键打开哪个（`Minecraft.getQuickActionsDialog`）。
    pub fn quick_actions(&self) -> Option<Arc<Dialog>> {
        self.gathered("minecraft:quick_actions", "minecraft:quick_actions")
    }

    /// 标签里只有一个就是它，不止一个就用列出它们的那个。
    fn gathered(&self, tag: &str, list: &str) -> Option<Arc<Dialog>> {
        let mut all = self.tagged(tag);
        match all.len() {
            0 | 1 => all.pop(),
            _ => self.get(list).cloned(),
        }
    }

    /// 对话框列表里有哪些。
    pub fn listed(&self, l: &Listed) -> Vec<Arc<Dialog>> {
        match l {
            Listed::Tag(t) => self.tagged(t),
            Listed::Links(l) => l.iter().filter_map(|l| self.follow(l)).collect(),
        }
    }

    /// 读命令里写的（`ResourceOrIdArgument.dialog`）。
    pub(super) fn read(&self, t: &Tag) -> Read<Arc<Dialog>> {
        let d = Dialog::read(t)?;
        // 标签只在命令里查：数据包载入对话框的时候标签还没定
        match missing(&self.all, &d).or_else(|| self.missing_tag(&d)) {
            Some(id) => Err(format!("提到的 {id} 没有")),
            None => Ok(Arc::new(d)),
        }
    }

    fn missing_tag(&self, d: &Dialog) -> Option<String> {
        if let Kind::List { dialogs: Listed::Tag(t), .. } = &d.kind
            && !self.tags.contains_key(t)
        {
            return Some(format!("#{t}"));
        }
        let mut links = Vec::new();
        d.links(&mut links);
        links.into_iter().find_map(|l| match l {
            Link::Name(_) => None,
            Link::Inline(d) => self.missing_tag(d),
        })
    }
}

/// 提到的第一个没有的对话框，写在里面的也看。
fn missing(all: &BTreeMap<String, Arc<Dialog>>, d: &Dialog) -> Option<String> {
    let mut links = Vec::new();
    d.links(&mut links);
    links.into_iter().find_map(|l| match l {
        Link::Name(id) => (!all.contains_key(id)).then(|| id.clone()),
        Link::Inline(d) => missing(all, d),
    })
}

#[cfg(test)]
mod tests {
    use super::super::snbt;
    use super::*;

    fn read(s: &str) -> Read<Dialog> {
        Dialog::read(&snbt::parse(s).unwrap())
    }

    #[test]
    fn defaults_and_errors() {
        let d = read("{type:notice,title:a}").unwrap();
        assert_eq!((d.escape, d.pause, d.after, d.on_cancel()), (true, true, After::Close, None));
        for bad in [
            "{type:nope,title:a}",
            "{type:notice}",
            "{type:confirmation,title:a,yes:{label:y}}",
            "{type:multi_action,title:a,actions:[]}",
            "{type:notice,title:a,after_action:none}",
            "{type:notice,title:a,action:{label:x,width:0}}",
            "{type:notice,title:a,action:{label:x,action:{type:open_url,url:\"file:///c\"}}}",
            "{type:notice,title:a,action:{label:x,action:{type:\"dynamic/run_command\",template:\"say hi\"}}}",
            "{type:notice,title:a,inputs:[{key:\"a b\",label:x,type:boolean}]}",
            "{type:notice,title:a,inputs:[{key:a,label:x,type:text,max_length:2,initial:abc}]}",
            "{type:notice,title:a,inputs:[{key:a,label:x,type:number_range,start:0,end:1,initial:2}]}",
            "{type:notice,title:a,inputs:[{key:a,label:x,type:single_option,options:[{id:a,initial:1b},{id:b,initial:1b}]}]}",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn template_fills_inputs() {
        let a = Action::Template(template("say $(who) $5 $(none)!").unwrap());
        assert_eq!(a.fill(&|k| (k == "who").then(|| "甲".into())), Action::RunCommand("say 甲 $5 !".into()));
    }

    #[test]
    fn range_steps_from_initial() {
        let r = Range { width: 200, format: String::new(), start: 0.0, end: 10.0, initial: Some(5.0), step: Some(2.0) };
        assert_eq!((r.slider(), r.shown(0.5), r.shown(0.0), r.shown(1.0), r.shown(0.62)), (0.5, "5".into(), "1".into(), "9".into(), "7".into()));
        let free = Range { step: None, initial: None, end: 1.0, ..r };
        assert_eq!((free.shown(0.25), free.shown(1.0)), ("0.25".into(), "1".into()));
    }
}
