//! 账号服务器程序。

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use account_server::{Config, NewUser, Site, StartError, start};

const USAGE: &str = "用法：
  account_server serve <目录>                       启动，数据和 config.json 都在这个目录里
  account_server register <目录> <邮箱> <角色名>    建一个账号和角色，密码从标准输入读一行";

fn main() -> ExitCode {
    let args: Vec<String> = match std::env::args_os().skip(1).map(|a| a.into_string()).collect() {
        Ok(args) => args,
        Err(_) => return usage(),
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["serve", dir] => serve(Path::new(dir)).map_err(|e| e.to_string()),
        ["register", dir, email, player] => register(Path::new(dir), email, player),
        _ => return usage(),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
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

fn register(dir: &Path, email: &str, player: &str) -> Result<(), String> {
    let mut password = String::new();
    std::io::stdin().read_line(&mut password).map_err(|e| format!("读不到密码：{e}"))?;
    let password = password.trim_end_matches(['\r', '\n']);
    let config = Config::load(PathBuf::from(dir)).map_err(|e| e.to_string())?;
    let site = Site::open(&config).map_err(|e| e.to_string())?;
    let new = NewUser { email, password, nickname: player, player: Some(player), ip: None };
    let uid = site.register(new).map_err(|e| e.to_string())?;
    println!("{uid}");
    Ok(())
}
