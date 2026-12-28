//! 文件放在哪。和从哪个目录启动无关：
//! - 程序自带的数据（着色器、规则）：exe 旁边 `shaders\`、`rules\` 都有时用那里的（打包后），否则用编译时的源码目录；
//! - 游戏自己写的东西（存档、存档备份、设置、光影预设、截图、跑分）和玩家放进来的（模组、资源包、光影包）在游戏目录，
//!   默认是源码目录的 `run\`，命令行 `--game-dir` 能换。注释里写的 `run\…` 都指游戏目录里的同名位置。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 两个根目录，启动时定下来（openspec 变更 launcher-support，design.md D1）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dirs {
    /// 游戏目录。
    game: PathBuf,
    /// 放 `shaders\`、`rules\` 的目录。
    data: PathBuf,
}

impl Dirs {
    /// 只算，不建目录。`args` 不含程序名；`cwd` 用来算相对路径；`exe_dir` 是 exe 所在的目录；`root` 是源码的仓库根目录。
    /// `--game-dir` 后面没有给目录时返回错误。
    pub fn new(args: &[String], cwd: &Path, exe_dir: Option<&Path>, root: &Path) -> Result<Dirs, String> {
        let game = match args.iter().position(|a| a == "--game-dir") {
            None => root.join("run"),
            // 后面跟的是别的参数，多半是漏写了目录
            Some(i) => match args.get(i + 1).filter(|d| !d.is_empty() && !d.starts_with("--")) {
                Some(d) => cwd.join(d),
                None => return Err("--game-dir 后面要跟目录（例如 --game-dir D:\\游戏）".into()),
            },
        };
        // 两个一起看：打包漏了一个时不能一半新一半旧
        let packed = exe_dir.filter(|d| d.join("shaders").is_dir() && d.join("rules").is_dir());
        Ok(Dirs { game, data: packed.unwrap_or(root).to_path_buf() })
    }

    /// 建出游戏目录。
    pub fn create(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.game).map_err(|e| format!("建不了游戏目录 {}：{e}", self.game.display()))
    }

    /// 游戏目录。
    pub fn game(&self) -> PathBuf {
        self.game.clone()
    }

    /// 着色器（光影模块热重载从这里读，原版天空贴图也提取到这里的 `vanilla\`）。
    pub fn shaders(&self) -> PathBuf {
        self.data.join("shaders")
    }

    /// 规则（InControl）：`rules\*.json`。
    pub fn rules(&self) -> PathBuf {
        self.data.join("rules")
    }

    /// 测试视图用的、仓库里的测试数据，`rel` 是从仓库根目录算的路径。exe 旁边有 `shaders\`、`rules\` 时也在 exe 旁边找
    /// （CI 编的 exe，编译时的源码目录本机没有；`tools/ci/fetch-exe.ps1` 照原来的路径摆好）。
    pub fn test_data(&self, rel: &str) -> PathBuf {
        self.data.join(rel)
    }

    /// 模组 jar：`run\mods\*.jar`（自己放进来，不进 git；mod-resources）。不自动建目录，没有就当没有模组 jar。
    pub fn mods(&self) -> PathBuf {
        self.game.join("mods")
    }

    /// 模组配置：`run\config\`（不进 git；mod-config-commands）。第一次加载配置时建；命令行 `--config` 能换，见 [`crate::modconfig::dir`]。
    pub fn config(&self) -> PathBuf {
        self.game.join("config")
    }

    /// 资源包：`run\resourcepacks\`。
    pub fn resource_packs(&self) -> PathBuf {
        self.game.join("resourcepacks")
    }

    /// 光影包：`run\shaderpacks\`。
    pub fn shader_packs(&self) -> PathBuf {
        self.game.join("shaderpacks")
    }

    /// 能重新算出来或重新下载的东西：`run\cache\`。
    pub fn cache(&self) -> PathBuf {
        self.game.join("cache")
    }

    /// 登录的账号（令牌在里面，不进 git）。
    pub fn account(&self) -> PathBuf {
        self.game.join("account.json")
    }

    /// 服务器列表和认过的证书指纹放的目录（multiplayer-screens）。
    pub fn multiplayer(&self) -> PathBuf {
        self.game.clone()
    }

    /// 下载的皮肤、披风。
    pub fn skins(&self) -> PathBuf {
        self.cache().join("skins")
    }

    /// 存档：`run\saves\<世界名>\`。
    pub fn saves(&self) -> PathBuf {
        self.game.join("saves")
    }

    /// 存档备份：`run\backups\`。
    pub fn backups(&self) -> PathBuf {
        self.game.join("backups")
    }

    /// 设置：`run\options.json`。
    pub fn options(&self) -> PathBuf {
        self.game.join("options.json")
    }

    /// 光影预设：`run\presets\*.json`（“上次”退出时自动存）。
    pub fn presets(&self) -> PathBuf {
        self.game.join("presets")
    }

    /// 截图：`run\screenshots\`。
    pub fn screenshots(&self) -> PathBuf {
        self.game.join("screenshots")
    }

    /// 命令写的调试文件（`/debug function`、`/perf`）：`run\debug\`。
    pub fn debug(&self) -> PathBuf {
        self.game.join("debug")
    }

    /// 跑分报告：`run\bench-results\`。
    pub fn bench(&self) -> PathBuf {
        self.game.join("bench-results")
    }
}

static DIRS: OnceLock<Dirs> = OnceLock::new();

/// 源码的仓库根目录（本 crate 在 `crates\client`）。
fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录")
}

/// 启动时最先调，在读模组之前：按命令行定下目录，建出游戏目录。
pub fn init() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().map_err(|e| format!("读不到当前目录：{e}"))?;
    let exe = std::env::current_exe().ok();
    let dirs = Dirs::new(&args, &cwd, exe.as_deref().and_then(Path::parent), root())?;
    dirs.create()?;
    DIRS.set(dirs).map_err(|_| "游戏目录在 paths::init 之前就用过了".to_string())
}

/// 定下来的目录。没调过 [`init`]（测试、工具）时用默认的。
fn dirs() -> &'static Dirs {
    DIRS.get_or_init(|| {
        let d = Dirs { game: root().join("run"), data: root().to_path_buf() };
        let _ = d.create();
        d
    })
}

/// 游戏目录。
pub fn game() -> PathBuf {
    dirs().game()
}

/// 见 [`Dirs::shaders`]，下面的都一样。
pub fn shaders() -> PathBuf {
    dirs().shaders()
}

pub fn rules() -> PathBuf {
    dirs().rules()
}

pub fn test_data(rel: &str) -> PathBuf {
    dirs().test_data(rel)
}

pub fn mods() -> PathBuf {
    dirs().mods()
}

pub fn config() -> PathBuf {
    dirs().config()
}

pub fn resource_packs() -> PathBuf {
    dirs().resource_packs()
}

pub fn shader_packs() -> PathBuf {
    dirs().shader_packs()
}

pub fn cache() -> PathBuf {
    dirs().cache()
}

pub fn account() -> PathBuf {
    dirs().account()
}

pub fn multiplayer() -> PathBuf {
    dirs().multiplayer()
}

pub fn skins() -> PathBuf {
    dirs().skins()
}

pub fn backups() -> PathBuf {
    dirs().backups()
}

pub fn options() -> PathBuf {
    dirs().options()
}

pub fn presets() -> PathBuf {
    dirs().presets()
}

pub fn screenshots() -> PathBuf {
    dirs().screenshots()
}

pub fn debug() -> PathBuf {
    dirs().debug()
}

pub fn bench() -> PathBuf {
    dirs().bench()
}

/// 命令行 `--jar` 指定的官方 jar，启动时记一次。
static JAR: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn set_jar(p: Option<PathBuf>) {
    let _ = JAR.set(p);
}

/// 原版 26.3 的官方 jar；本机没有时是 None。
pub fn jar() -> Option<PathBuf> {
    assets::find_jar(JAR.get().and_then(|p| p.as_deref()))
}

static SAVES: OnceLock<PathBuf> = OnceLock::new();

/// 存档换个地方放（试玩视图用临时目录，不碰用户的存档），启动时设一次。
pub fn set_saves(p: PathBuf) {
    let _ = SAVES.set(p);
}

/// 存档：`run\saves\<世界名>\`。
pub fn saves() -> PathBuf {
    SAVES.get().cloned().unwrap_or_else(|| dirs().saves())
}
