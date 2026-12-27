//! 命令行 `--log <文件>`：标准输出和标准错误都写进文件（openspec 变更 launcher-support，design.md D9）。

use std::path::{Path, PathBuf};

/// `--log` 给的文件，没有这个参数时是 None。`args` 不含程序名；相对路径按 `cwd` 算。后面没有给文件时返回错误。
pub fn file(args: &[String], cwd: &Path) -> Result<Option<PathBuf>, String> {
    let Some(i) = args.iter().position(|a| a == "--log") else { return Ok(None) };
    // 后面跟的是别的参数，多半是漏写了文件
    match args.get(i + 1).filter(|f| !f.is_empty() && !f.starts_with("--")) {
        Some(f) => Ok(Some(cwd.join(f))),
        None => Err("--log 后面要跟文件（例如 --log D:\\游戏\\client.log）".into()),
    }
}

/// 启动时最先调，在写任何东西之前。
pub fn init() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().map_err(|e| format!("读不到当前目录：{e}"))?;
    file(&args, &cwd)?.map_or(Ok(()), |f| redirect(&f))
}

/// 从这以后写到标准输出、标准错误的都进 `path`，原来的内容清掉。
pub fn redirect(path: &Path) -> Result<(), String> {
    let open = || -> std::io::Result<std::fs::File> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::File::create(path)
    };
    let f = open().map_err(|e| format!("日志文件 {} 打不开：{e}", path.display()))?;
    install(f).map_err(|e| format!("日志写不进 {}：{e}", path.display()))
}

#[cfg(windows)]
fn install(f: std::fs::File) -> std::io::Result<()> {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    // 两个用同一个句柄，写的位置就是同一个，不会互相盖掉。句柄一直开到程序结束
    let h = f.into_raw_handle();
    for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: `h` 是刚打开的文件，没有别人会关它
        if unsafe { SetStdHandle(which, h) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn install(_: std::fs::File) -> std::io::Result<()> {
    world::log::warn("--log 只在 Windows 上有用，照旧写到标准输出");
    Ok(())
}
