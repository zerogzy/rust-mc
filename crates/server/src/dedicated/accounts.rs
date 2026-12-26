//! 专用服务器里带着的账号服务器（openspec 变更 embedded-accounts）：`rmc-account-server=embedded`。
//! 特性 `embedded-accounts` 关着时（客户端用这个库的时候）没有它，写了 `embedded` 会起不来。

/// `rmc-account-server` 写这个就是自己带一个。
pub const EMBEDDED: &str = "embedded";

#[cfg(feature = "embedded-accounts")]
pub use with::Accounts;
#[cfg(not(feature = "embedded-accounts"))]
pub use without::Accounts;

/// 启动时要告诉服主的一句。
pub enum Note {
    Info(String),
    Warn(String),
}

/// 把命令的参数分开：按空格分，双引号里的算一个。引号没配对是错。
pub fn split(line: &str) -> Result<Vec<String>, String> {
    let (mut args, mut now, mut quoted) = (Vec::new(), None::<String>, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                now.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => args.extend(now.take()),
            c => now.get_or_insert_default().push(c),
        }
    }
    if quoted {
        return Err("双引号没有配对".into());
    }
    args.extend(now);
    Ok(args)
}

#[cfg(feature = "embedded-accounts")]
mod with {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;

    use account_server::{AccountServer, CommandError, Config, Site, command, command_usage, start};

    use super::Note;

    /// 配置和数据在服务器目录的哪里。
    const DIR: &str = "accounts";
    /// 关的时候最多等正在做的那条命令多久。
    const STOP_LINGER: Duration = Duration::from_secs(5);

    /// 丢掉就关。
    pub struct Accounts {
        // 先丢 worker 再丢 server，次序就是写的次序：它拿着数据
        worker: Worker,
        server: AccountServer,
    }

    impl Accounts {
        /// 第一次要生成私钥，几秒到十几秒。
        pub fn start(dir: &Path) -> Result<Accounts, String> {
            let server = Config::load(dir.join(DIR)).and_then(start).map_err(|e| e.to_string())?;
            let worker = Worker::start(server.site().clone()).map_err(|e| format!("起不了线程：{e}"))?;
            Ok(Accounts { worker, server })
        }

        /// 验证玩家时用的接口根地址。
        pub fn root(&self) -> String {
            let (api, site) = (self.server.api_root(), self.server.site_root());
            let url = self.server.site().option("site_url");
            // 证书上写的是对外的名字，用回环地址连会对不上
            if api.starts_with("https:") && !url.is_empty() {
                return format!("{}/{}", url.trim_end_matches('/'), &api[site.len()..]);
            }
            api
        }

        pub fn notes(&self) -> Vec<Note> {
            let site = self.server.site_root();
            let url = self.server.site().option("site_url");
            let (local, https) = (self.server.local_addr().ip().is_loopback(), site.starts_with("https:"));
            let mut out = vec![Note::Info(format!("带着账号服务器，网页在 {}", if url.is_empty() { &site } else { &url }))];
            if let Some(code) = self.server.setup_code() {
                out.push(Note::Info(format!("账号服务器还没安装：打开 {site}setup ，安装码 {code}；或者在这里输入 account install <邮箱> <昵称>")));
            }
            if local && url.is_empty() {
                out.push(Note::Warn(format!(
                    "账号服务器只听本机，别的电脑上的人登录不了：在 {DIR}/{} 里写 {{\"bind\": \"0.0.0.0:8180\"}} 再重启",
                    Config::FILE
                )));
            }
            if !local && !https && !url.starts_with("https:") {
                out.push(Note::Warn("账号服务器没有用 https，密码会明文过网：配上 tls，或者放在 https 的反向代理后面".into()));
            }
            if !local && url.is_empty() {
                let what = if https { "进服务器时验证不了，也看不到皮肤" } else { "别人看不到皮肤" };
                out.push(Note::Warn(format!("账号服务器没有设对外的地址，{what}：输入 account option site_url <网址> 再重启")));
            }
            out
        }

        /// 排上一条管理命令，回答以后从 [`Accounts::answers`] 取。
        pub fn command(&self, args: Vec<String>) {
            if let Some(ask) = &self.worker.ask {
                let _ = ask.send(args);
            }
        }

        /// 取做完的命令的回答，一项一行。
        pub fn answers(&self) -> Vec<String> {
            self.worker.answers.try_iter().collect()
        }

        /// 用法，一项一行。
        pub fn usage() -> Vec<String> {
            let mut out = vec!["用法：account <命令> [参数…]，参数里有空格就用双引号括起来".to_owned()];
            out.extend(command_usage("").lines().map(str::to_owned));
            out
        }
    }

    /// 命令可能要一秒以上（算密码哈希、发信），在自己的线程上按先后做。
    struct Worker {
        ask: Option<Sender<Vec<String>>>,
        answers: Receiver<String>,
        /// 线程结束时断开。
        ended: Receiver<()>,
        closing: Arc<AtomicBool>,
    }

    impl Worker {
        fn start(site: Arc<Site>) -> std::io::Result<Worker> {
            let (ask, asked) = channel::<Vec<String>>();
            let (answer, answers) = channel();
            let (end, ended) = channel::<()>();
            let closing = Arc::new(AtomicBool::new(false));
            let closed = closing.clone();
            std::thread::Builder::new().name("account commands".into()).spawn(move || {
                let _end = end;
                for args in asked {
                    let args: Vec<&str> = args.iter().map(String::as_str).collect();
                    let said = match command(&site, &args, None) {
                        Ok(said) | Err(CommandError::Refused(said) | CommandError::Usage(said)) => said,
                    };
                    for line in said.lines() {
                        let _ = answer.send(line.to_owned());
                    }
                    // 后面排着的不做了，好尽快放开数据。做完再看：刚发来、还没取到的那条也算正在做
                    if closed.load(Ordering::Relaxed) {
                        break;
                    }
                }
                drop(site);
            })?;
            Ok(Worker { ask: Some(ask), answers, ended, closing })
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            self.closing.store(true, Ordering::Relaxed);
            self.ask = None;
            let _ = self.ended.recv_timeout(STOP_LINGER);
        }
    }
}

#[cfg(not(feature = "embedded-accounts"))]
mod without {
    use std::convert::Infallible;
    use std::path::Path;

    use super::Note;

    /// 从来没有。
    pub struct Accounts(Infallible);

    impl Accounts {
        pub fn start(_: &Path) -> Result<Accounts, String> {
            Err("这个程序没有编进账号服务器（特性 embedded-accounts）".into())
        }

        pub fn root(&self) -> String {
            match self.0 {}
        }

        pub fn notes(&self) -> Vec<Note> {
            match self.0 {}
        }

        pub fn command(&self, _: Vec<String>) {
            match self.0 {}
        }

        pub fn answers(&self) -> Vec<String> {
            match self.0 {}
        }

        pub fn usage() -> Vec<String> {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn arguments() {
        let ok = |line: &str| split(line).unwrap();
        assert_eq!(ok(""), Vec::<String>::new());
        assert_eq!(ok("  list  "), ["list"]);
        assert_eq!(ok("option site_name \"我的 服务器\""), ["option", "site_name", "我的 服务器"]);
        assert_eq!(ok("option a \"\""), ["option", "a", ""]);
        assert_eq!(ok("a\"b c\"d"), ["ab cd"]);
        assert!(split("option \"a").is_err());
    }
}
