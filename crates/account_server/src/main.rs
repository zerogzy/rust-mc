//! 账号服务器程序。

use std::path::Path;
use std::process::ExitCode;

use account_server::{CommandError, Config, StartError, command_in, command_usage, needs_password, start};

fn main() -> ExitCode {
    let args: Vec<String> = match std::env::args_os().skip(1).map(|a| a.into_string()).collect() {
        Ok(args) => args,
        Err(_) => return usage(),
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["serve", dir] => serve(Path::new(dir)).map_err(|e| CommandError::Refused(e.to_string())),
        [name, dir, rest @ ..] => {
            let command: Vec<&str> = std::iter::once(*name).chain(rest.iter().copied()).collect();
            manage(Path::new(dir), &command)
        }
        _ => return usage(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(CommandError::Usage(_)) => usage(),
        Err(CommandError::Refused(why)) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("用法：account_server <命令> <目录> [参数…]");
    eprintln!("  serve <目录>  启动，数据和 config.json 都在这个目录里");
    eprint!("{}", command_usage("<目录> "));
    eprintln!("用户可以写编号、邮箱或角色名。install、register、password 从标准输入读一行密码。");
    eprintln!("服务器开着时照样能用，马上生效。");
    ExitCode::from(2)
}

fn manage(dir: &Path, command: &[&str]) -> Result<(), CommandError> {
    // 先看写法，写错了不去碰数据目录
    let password = if needs_password(command)? { Some(read_password()?) } else { None };
    if !matches!(command[0], "install" | "register") && !dir.is_dir() {
        return Err(CommandError::Refused(format!("没有这个目录：{}", dir.display())));
    }
    println!("{}", command_in(dir, command, password.as_deref())?);
    Ok(())
}

fn read_password() -> Result<String, CommandError> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(|e| CommandError::Refused(format!("读不到密码：{e}")))?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

fn serve(dir: &Path) -> Result<(), StartError> {
    let server = start(Config::load(dir)?)?;
    println!("账号服务器已启动：{}", server.site_root());
    println!("接口根地址：{}", server.api_root());
    let site_url = server.site().option("site_url");
    if site_url.is_empty() {
        println!("没有设置 site_url：材质网址跟着每次请求的地址走");
        if server.site().can_mail() {
            println!("配了发信但没有 site_url，不会发信：先在管理后台的站点设置里填站点地址");
        }
    } else {
        println!("对外地址：{site_url}");
    }
    if let Some(code) = server.setup_code() {
        println!("还没安装：打开 {}setup ，安装码 {code}", server.site_root());
    }
    // 一直跑到进程被结束；写库的每一步都断电安全
    loop {
        std::thread::park();
    }
}
