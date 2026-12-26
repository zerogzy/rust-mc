//! 登录、注册、登出、补邮箱、安装。照 blessing-skin 的 `AuthController`、`SetupController`。

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use serde_json::json;

use super::page::{self, Html};
use super::{Answer, App, Done, Visit, captcha, invalid, redirect};
use crate::Site;
use crate::site::{Entered, NewUser, Refusal, WebLogin};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/auth/login", get(login_page).post(login))
        .route("/auth/register", get(register_page).post(register))
        .route("/auth/logout", post(logout))
        .route("/auth/captcha", any(captcha_image))
        .route("/auth/bind", get(bind_page).post(bind))
        .route("/setup", get(setup_page))
        .route("/setup/finish", post(setup))
}

/// 验证码的答案；没有 JS 时 reCAPTCHA 的框用它自己的字段名。
fn answer_of(visit: &Visit) -> Option<String> {
    visit.text("captcha").or_else(|| visit.text("g-recaptcha-response"))
}

/// 登录、注册成功：换上新的会话号。
fn entered(site: &Site, visit: &Visit, entered: &Entered, done: Done) -> Response {
    let mut response = visit.done(site, done);
    response.headers_mut().append(header::SET_COOKIE, visit.session_cookie(&entered.session, Some(entered.keep)));
    response
}

async fn login_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let mut form = Html::form("/auth/login", "/user", &visit);
        form.input(s, "identification", "front-end.auth.identification", "text", "username", true);
        form.input(s, "password", "front-end.auth.password", "password", "current-password", true);
        if s.needs_captcha(visit.caller.ip) {
            form.captcha(s);
        }
        form.checkbox(s, "keep", "front-end.auth.keep");
        form.submit(s, "auth.login.title");
        let open = s.option("allow_registration") == "true";
        let links: &[_] = if open { &[("/auth/register", "auth.register-link")] } else { &[] };
        page::small(s, &visit, "auth.login.title", "auth.login.message", form, links)
    })
    .await
}

async fn login(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let fields = visit
            .need("identification")
            .and_then(|name| visit.need_len("password", 6, 32).map(|password| (name, password)));
        let (name, password) = match fields {
            Ok(fields) => fields,
            Err(why) => return visit.refused(s, &why, None),
        };
        let captcha = answer_of(&visit);
        let result = s.web_login(&WebLogin {
            identification: &name,
            password: &password,
            keep: visit.flag("keep"),
            captcha: captcha.as_deref(),
            ip: visit.caller.ip,
            session: &visit.session,
        });
        match result {
            Ok(new) => {
                let to = new.last_path.clone().unwrap_or_else(|| "/user".into());
                let done = Done::new("auth.login.success").data(json!({ "redirectTo": to })).redirect(to);
                entered(s, &visit, &new, done)
            }
            Err((why, fails)) => visit.refused(s, &why, fails.map(|n| json!({ "login_fails": n }))),
        }
    })
    .await
}

async fn register_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        if s.option("allow_registration") != "true" {
            return visit.refused(s, &closed(), None);
        }
        let mut form = Html::form("/auth/register", "/user", &visit);
        form.input(s, "email", "auth.email", "email", "email", true);
        form.input(s, "password", "front-end.auth.password", "password", "new-password", true);
        if s.option("register_with_player_name") == "true" {
            form.input(s, "player_name", "front-end.auth.player-name", "text", "username", true);
        } else {
            form.input(s, "nickname", "front-end.auth.nickname", "text", "nickname", true);
        }
        form.captcha(s);
        form.submit(s, "auth.register.title");
        page::small(s, &visit, "auth.register.title", "auth.register.message", form, &[("/auth/login", "front-end.auth.login-link")])
    })
    .await
}

fn closed() -> Refusal {
    Refusal::new("site.registration-closed").status(403)
}

async fn register(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let by_player = s.option("register_with_player_name") == "true";
        let name_field = if by_player { "player_name" } else { "nickname" };
        let result = (|| {
            if s.option("allow_registration") != "true" {
                return Err(closed());
            }
            let email = visit.need("email")?;
            let password = visit.need_len("password", 8, 32)?;
            let name = visit.need_len(name_field, 1, 255)?;
            let captcha = answer_of(&visit);
            let player = by_player.then_some(name.as_str());
            let new = NewUser { email: &email, password: &password, nickname: &name, player, ip: Some(visit.caller.ip) };
            s.web_register(new, captcha.as_deref(), &visit.session)
        })();
        match result {
            Ok(new) => entered(s, &visit, &new, Done::new("auth.register.success")),
            Err(why) => visit.refused(s, &why, None),
        }
    })
    .await
}

async fn logout(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let result = s.web_logout(&visit.session).map(|()| Done::new("auth.logout.success").redirect("/"));
        let ok = result.is_ok();
        let mut response = visit.answer(s, result);
        if ok {
            response.headers_mut().append(header::SET_COOKIE, visit.session_cookie("", None));
        }
        response
    })
    .await
}

async fn captcha_image(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| match s.new_captcha(&visit.session) {
        Some(answer) => {
            let head = [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "no-store")];
            (head, captcha::draw(&answer)).into_response()
        }
        // 登录着的人用不着
        None => StatusCode::NOT_FOUND.into_response(),
    })
    .await
}

async fn bind_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        if !visit.user().email.is_empty() {
            return redirect("/user");
        }
        let mut form = Html::form("/auth/bind", "/user", &visit);
        form.input(s, "email", "auth.email", "email", "email", true);
        form.submit(s, "auth.bind.button");
        page::small(s, &visit, "auth.bind.title", "auth.bind.message", form, &[])
    })
    .await
}

async fn bind(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let result = visit.need("email").and_then(|email| s.fill_email(visit.user().id, &email));
        visit.answer(s, result.map(|()| Done::new("general.op-success").redirect("/user")))
    })
    .await
}

async fn setup_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let mut form = Html::form("/setup/finish", "/auth/login", &visit);
        form.input(s, "setup_code", "site.setup-code", "text", "off", true);
        form.input(s, "email", "setup.wizard.info.admin-email", "email", "email", true);
        form.input(s, "nickname", "setup.wizard.info.nickname", "text", "nickname", true);
        form.input(s, "password", "setup.wizard.info.password", "password", "new-password", true);
        form.input(s, "password_confirmation", "setup.wizard.info.confirm-pwd", "password", "new-password", true);
        form.input(s, "site_name", "setup.wizard.info.site-name", "text", "off", true);
        form.submit(s, "setup.wizard.info.button");
        page::small(s, &visit, "site.setup", "setup.wizard.info.text", form, &[])
    })
    .await
}

async fn setup(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let result = (|| {
            let code = visit.need("setup_code")?;
            let email = visit.need("email")?;
            let nickname = visit.need_len("nickname", 1, 255)?;
            let password = visit.need_len("password", 8, 32)?;
            let site_name = visit.need("site_name")?;
            if visit.text("password_confirmation").as_ref() != Some(&password) {
                return Err(invalid("validation.confirmed", "password"));
            }
            let admin =
                NewUser { email: &email, password: &password, nickname: &nickname, player: None, ip: Some(visit.caller.ip) };
            s.install(admin, &site_name, &code)
        })();
        visit.answer(s, result.map(|_| Done::new("setup.wizard.finish.title").redirect("/auth/login")))
    })
    .await
}
