//! 专用服务器程序。用法：`server [目录]`，不给目录就用当前目录；配置、名单都在那个目录里。

use std::path::PathBuf;
use std::process::ExitCode;

use server::console::Console;
use server::{DedicatedServer, Tuning};

fn main() -> ExitCode {
    profile::init();
    let mut args = std::env::args_os().skip(1);
    let dir = args.next().map_or_else(|| PathBuf::from("."), PathBuf::from);
    if args.next().is_some() || dir.to_string_lossy().starts_with('-') {
        eprintln!("用法：server [目录]");
        return ExitCode::from(2);
    }
    if !dir.is_dir() {
        eprintln!("没有这个目录：{}", dir.display());
        return ExitCode::from(2);
    }
    let topo = jobs::topology();
    jobs::pin_current_thread(&topo, &topo.performance);
    match DedicatedServer::start(&dir, Tuning::default()) {
        Ok(mut server) => ExitCode::from(server.run(Some(Console::stdin())) as u8),
        Err(e) => {
            eprintln!("服务器起不来：{e}");
            ExitCode::FAILURE
        }
    }
}
