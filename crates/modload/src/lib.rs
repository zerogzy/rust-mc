//! 启动时装模组：模组目录里的模组文件（[`files`]），加上 jar。客户端和专用服务器走同一条路，两端的方块表、物品表才对得上
//! （openspec 变更 server-mods）。装哪些由模组目录里有什么定（openspec 变更 mods-folder-toggle、mod-dll）。

pub mod files;
pub mod old;

use files::{EXT, ModFile};
pub use jvmbridge::Options as Java;
use modapi::plugin::Plugin;
use modjar::Jars;
use sim::hooks::{Env, Hooks, ModDef};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 开关文件的后缀：模组目录里有 `<id>.rmcmod` 就装 `<id>`，内容不看。只管还写在引擎里的那几个（[`old`]）。
pub const MARKER: &str = "rmcmod";

/// `mods/` 下的全部模组，装的先后照这个：初始化、方块物品的编号、同一优先级里处理器的先后都跟着它。不在里面的排在最后，按 id。
/// 加一个模组就在这里加一行。还写在引擎里的几个在 `curios` 后面（[`rank`]）。
pub static KNOWN: &[&str] = &[
    "curios",
    "immersiveengineering", "immersivepetroleum", "mekanism", "mekanismgenerators",
    "incontrol", "mcwwindows", "ls_spooky_foods", "mcwfurnitures", "appleskin", "mousetweaks", "waddles", "carryon", "trees", "real_earth", "passablefoliage", "betterdays", "ftbessentials", "polymorph", "realcamera", "parcool", "diorama",
    "betteranimalmodels", "jei", "betteranimalsplus", "effortless", "farmers_dislikes", "sophisticatedbackpacks", "warbornrenewed", "pointblank", "refurbished_furniture", "butchercraft", "kaleidoscope_tavern", "kaleidoscope_cookery", "kaleidoscope_grilling", "farmersdelight", "corn_delight", "physics_structures", "cc_system_devices", "vanilla_extra",
];

/// 照 jar 移植的模组。
pub static PORTS: &[&str] = &["incontrol", "mcwwindows", "ls_spooky_foods", "mcwfurnitures", "appleskin", "mousetweaks", "waddles", "carryon"];

/// 原 jar 的 modId 和移植版的 id 不同的：(jar 的 modId, 移植版的 id)。别的都相同（2026-12-29 逐个读过本机的 jar）。
pub static JAR_IDS: &[(&str, &str)] = &[("cc_sable_control", "cc_system_devices")];

/// modId 是 `jar_id` 的 jar 有没有移植版，有就是它的 id。
pub fn port_of(jar_id: &str) -> Option<&'static str> {
    let id = JAR_IDS.iter().find(|p| p.0 == jar_id).map_or(jar_id, |p| p.1);
    KNOWN.iter().find(|k| **k == id).copied()
}

fn rank(id: &str) -> usize {
    KNOWN.iter().position(|k| *k == id).unwrap_or(KNOWN.len())
}

/// `--mods` 后面的模组 id 列表（逗号分隔）。一个 id 都没有（参数在命令行末尾、写成 `--mods ""`）时报错：
/// 什么都不装又不提示，跑分对照时容易测错对象。
pub fn parse_mods(s: &str) -> Result<Vec<&str>, String> {
    let v: Vec<&str> = s.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if v.is_empty() {
        return Err("--mods 后面要跟模组 id，用逗号分隔（例如 --mods incontrol）".into());
    }
    Ok(v)
}

/// 静态连在程序里的模组（[`link`]）。
static LINKED: OnceLock<&'static [Plugin]> = OnceLock::new();

/// 测试程序用：模组和引擎都静态连在里面，装不了模组文件（那会带进第二份引擎），改从 `mods` 里拿。
/// 模组目录里照旧要有那个 id 的模组文件才算放了，只是不真的装它；`--mods` 直接在 `mods` 里找。游戏里不调。
pub fn link(mods: &'static [Plugin]) {
    let _ = LINKED.set(mods);
}

fn linked(id: &str) -> Option<&'static Plugin> {
    LINKED.get()?.iter().find(|m| m.def.id == id)
}

/// 从哪里拿。
enum From {
    /// 代码在引擎里（[`old`]）。
    Engine(&'static ModDef),
    File(ModFile),
    Linked(&'static Plugin),
}

/// 这次要装的一个模组。
pub struct Choice {
    from: From,
    id: String,
    deps: Vec<String>,
}

impl Choice {
    fn new(from: From) -> Self {
        let own = |d: &ModDef| (d.id.to_owned(), d.deps.iter().map(|d| (*d).to_owned()).collect());
        let (id, deps) = match &from {
            From::Engine(d) => own(d),
            From::Linked(p) => own(p.def),
            From::File(f) => (f.id.clone(), f.deps.clone()),
        };
        Self { from, id, deps }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    fn open(&self) -> Result<Plugin, String> {
        match &self.from {
            From::Engine(def) => Ok(Plugin { def, resources: &[] }),
            From::Linked(p) => Ok(**p),
            From::File(f) => match linked(&f.id) {
                Some(p) => Ok(*p),
                None => files::open(f).map_err(|e| format!("模组文件 {} 装不进来：{e}", f.path.display())),
            },
        }
    }
}

/// 扫 `dir` 里的模组文件和 jar 并装进全局，建好事件总线和注册表（冻结）。必须是进程里第一件碰注册表的事。
///
/// 装哪些见 [`pick`]。这次没有装移植版的 jar 交给兼容桥跑（compat-bridge design.md D2、compat-bridge-2 design.md D10）；
/// 有移植版而桥又跑不了的，写一条警告说要放哪个模组文件。`extra` 接在最后。
pub fn load(dir: &Path, rules: &Path, only: Option<&[&str]>, java: &Java, extra: &[&'static ModDef]) -> Result<Hooks, String> {
    let (mut jars, picked) = pick(dir, only)?;
    let mut on: Vec<Plugin> = Vec::new();
    for c in &picked {
        // 依赖排在前面；它要是没装进来，这个也不装
        let lost = c.deps.iter().find(|d| !on.iter().any(|m| m.def.id == **d));
        let got = match lost {
            Some(d) => Err(format!("模组 {} 没有装：它要的 {d} 没装进来", c.id)),
            None => c.open(),
        };
        match got {
            Ok(m) => on.push(m),
            Err(e) if only.is_some() => return Err(e),
            Err(e) => world::log::warn(e),
        }
    }
    let ids: Vec<&'static str> = on.iter().map(|m| m.def.id).collect();
    if !ids.is_empty() {
        println!("装上 {} 个模组：{}", ids.len(), ids.join("、"));
    }
    // 有移植版、模组文件没放进来的 jar：（文件名，modId，移植版的 id）。带 `--mods` 的是有意不装，不说
    let left: Vec<(String, String, &str)> = match only {
        Some(_) => Vec::new(),
        None => jars.jars.iter().filter_map(|j| Some((j.file_name.clone(), j.mod_id.clone(), port_of(&j.mod_id).filter(|id| !ids.contains(id))?))).collect(),
    };
    let mut mods = jvmbridge::load(&mut jars, &ids, java);
    for (file, jar_id, id) in left {
        if !mods.iter().any(|m| m.id == jar_id) {
            world::log::warn(format!("模组 jar {file} 没有装：兼容桥跑不了它，把它的移植版 {} 放进 {} 就能用", switch(id), dir.display()));
        }
    }
    let all: Vec<&str> = ids.iter().copied().chain(mods.iter().map(|m| m.id)).collect();
    jars.check(&all, &[]);
    for m in on.iter().filter(|m| !m.resources.is_empty()) {
        jars.add_bundled(m.def.id, m.resources);
    }
    // 建注册表时要合并 jar 里的标签
    modjar::install(jars)?;
    mods.splice(0..0, on.iter().map(|m| m.def));
    mods.extend_from_slice(extra);
    let hooks = start(&mods, &Env { rules_dir: rules.to_path_buf() })?;
    modjar::get().warn_wanted(hooks.jar_resources());
    // 规则表第一次用到才建，要读官方 jar；现在就建，不等到哪一刻里
    sim::rules::rules();
    Ok(hooks)
}

/// 初始化 `mods`、建事件总线和注册表 → 装上注册表（冻结）。必须是进程里第一件碰注册表的事（mod-event-bus design.md D3）；
/// 之前有代码碰过时报错，报错里有那次取用的调用栈。
pub fn start(mods: &[&'static ModDef], env: &Env) -> Result<Hooks, String> {
    // 还写在引擎里的：没选中的不进注册表，所以要在建表之前定
    world::old::choose(&mods.iter().map(|m| m.id).collect::<Vec<_>>())?;
    sim::hooks::build_all(mods, env)?.install()
}

/// 扫模组目录 `dir`，定这次装哪些，按装的先后排好（[`KNOWN`]，依赖在前），不碰注册表。
///
/// - 没给 `only` 就看目录：有它的模组文件的；还写在引擎里的几个看原 jar（按 jar 里的 modId 认）和开关文件（[`MARKER`]）。
/// - 给了 `only`（`--mods`）就只装它列的。模组文件先在 `dir` 里找，再到可执行程序旁边找（cargo 编出来的、CI 传上来的在那里）。
///
/// 要装的模组少了依赖时返回错误，写明补什么。
pub fn pick(dir: &Path, only: Option<&[&str]>) -> Result<(Jars, Vec<Choice>), String> {
    // 先查命令行写得对不对，再去扫 jar
    let listed = only.map(|ids| ids.iter().map(|id| find(dir, id)).collect::<Result<Vec<_>, _>>()).transpose()?;
    let mut jars = Jars::scan(dir)?;
    let mut mods = match listed {
        Some(mods) => mods,
        None => {
            let mut on = markers(dir);
            on.extend(jars.jars.iter().flat_map(|j| j.all_mod_ids()).filter_map(|id| old::find(&id)));
            let files = files::scan(dir).into_iter().map(From::File);
            on.into_iter().map(From::Engine).chain(files).map(Choice::new).collect()
        }
    };
    if only.is_some() {
        // 按目录挑的，扫的时候已经比过；这里每个是单独找来的，可能一个在目录里、一个在可执行程序旁边
        let files: Vec<&ModFile> = mods.iter().filter_map(|m: &Choice| if let From::File(f) = &m.from { Some(f) } else { None }).collect();
        if let Some((f, id)) = files::mismatched(&files) {
            return Err(format!("--mods 里的模组 {}：{} 和 {id} 的模组文件不是同一次编译出来的", f.id, f.path.display()));
        }
    }
    mods.sort_by(|a, b| (rank(&a.id), &a.id).cmp(&(rank(&b.id), &b.id)));
    mods.dedup_by(|a, b| a.id == b.id);
    for m in &mods {
        if let Some(dep) = m.deps.iter().find(|d| !mods.iter().any(|m| m.id == **d)) {
            return Err(missing(&m.id, dep, only.is_none().then_some(dir)));
        }
    }
    let mods = deps_first(mods)?;
    // modId 和移植版的 id 不同的 jar，换成移植版的 id：后面挑走桥的、读资源都按 id 找
    for j in &mut jars.jars {
        if let Some(id) = port_of(&j.mod_id).filter(|id| *id != j.mod_id && mods.iter().any(|m| m.id == *id)) {
            std::sync::Arc::get_mut(j).ok_or("模组 jar 在改名前已共享")?.rename(id);
        }
    }
    Ok((jars, mods))
}

/// `--mods` 里的一个 id。
fn find(dir: &Path, id: &str) -> Result<Choice, String> {
    if let Some(def) = old::find(id) {
        return Ok(Choice::new(From::Engine(def)));
    }
    if let Some(p) = linked(id) {
        return Ok(Choice::new(From::Linked(p)));
    }
    if let Some(f) = files::list(dir).into_iter().find(|f| f.id == id) {
        return Ok(Choice::new(From::File(f)));
    }
    let beside = beside_exe(id);
    match files::read(&beside) {
        Ok(f) if f.id == id => Ok(Choice::new(From::File(f))),
        Err(e) if beside.is_file() => Err(format!("--mods 里的模组 {id}：{} 不能用：{e}", beside.display())),
        _ => Err(format!("--mods 里的模组 {id} 找不到：{} 里没有它的模组文件，{} 也不在（还写在游戏里的有 {}）", dir.display(), beside.display(), world::old::ALL.join("、"))),
    }
}

fn beside_exe(id: &str) -> PathBuf {
    let name = format!("{}{id}.{EXT}", std::env::consts::DLL_PREFIX);
    std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(&name))).unwrap_or_else(|| name.into())
}

/// 依赖挪到前面，别的保持原来的先后。依赖都在里面才能调；互相依赖时报错。
fn deps_first(mut rest: Vec<Choice>) -> Result<Vec<Choice>, String> {
    let mut out: Vec<Choice> = Vec::new();
    while !rest.is_empty() {
        let ready = rest.iter().position(|m| m.deps.iter().all(|d| out.iter().any(|o| o.id == *d)));
        let Some(i) = ready else {
            return Err(format!("这些模组互相依赖，装不了：{}", rest.iter().map(|m| m.id()).collect::<Vec<_>>().join("、")));
        };
        out.push(rest.remove(i));
    }
    Ok(out)
}

/// 目录里的开关文件写的模组。不认识的、要用模组文件装的，写警告、不算。
fn markers(dir: &Path) -> Vec<&'static ModDef> {
    let Ok(files) = std::fs::read_dir(dir) else { return Vec::new() };
    let marker = |p: &Path| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(MARKER));
    files
        .flatten()
        .map(|e| e.path())
        .filter(|p| marker(p))
        .filter_map(|p| {
            let id = p.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            let known = old::find(&id);
            if known.is_none() {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                world::log::warn(match KNOWN.contains(&id.as_str()) {
                    true => format!("开关文件 {name} 不管用了，跳过：装 {id} 要放它的模组文件 {}", switch(&id)),
                    false => format!("开关文件 {name} 写的模组 {id} 游戏里没有，跳过"),
                });
            }
            known
        })
        .collect()
}

/// 装 `id` 要往模组目录里放的文件。
fn switch(id: &str) -> String {
    match old::find(id) {
        Some(_) => format!("{id}.{MARKER}"),
        None => format!("{id}.{EXT}"),
    }
}

/// 模组 `id` 少了依赖 `dep` 的报错。`dir` = 按目录装的，写往哪里放什么；None = 按 `--mods` 装的。
fn missing(id: &str, dep: &str, dir: Option<&Path>) -> String {
    let Some(dir) = dir else { return format!("模组 {id} 要和 {dep} 一起装：在 --mods 里加上 {dep}") };
    let (dir, file) = (dir.display(), switch(dep));
    match old::find(dep) {
        Some(_) => format!("模组 {id} 要和 {dep} 一起装：把 {dep} 的 jar 放进 {dir}，没有 jar 就放一个空文件 {file}"),
        None => format!("模组 {id} 要和 {dep} 一起装：把 {file} 放进 {dir}"),
    }
}
