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
use crate::site::{Entered, NewUser, Refusal, ResetLink, WebLogin};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/auth/login", get(login_page).post(login))
        .route("/auth/register", get(register_page).post(register))
        .route("/auth/logout", post(logout))
        .route("/auth/captcha", any(captcha_image))
        .route("/auth/bind", get(bind_page).post(bind))
        .route("/auth/forgot", get(forgot_page).post(forgot))
        .route("/auth/reset/{uid}", get(reset_page).post(reset))
        .route("/auth/verify/{uid}", get(verify_page).post(verify))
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
        let mut links = Vec::new();
        if s.can_mail() {
            links.push(("/auth/forgot", "front-end.auth.forgot-link"));
        }
        if s.option("allow_registration") == "true" {
            links.push(("/auth/register", "auth.register-link"));
        }
        page::small(s, &visit, "auth.login.title", "auth.login.message", form, &links)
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
            Ok(new) => {
                if let Some(user) = s.session_user(&new.session) {
                    s.greet(&user, visit.locale);
                }
                entered(s, &visit, &new, Done::new("auth.register.success"))
            }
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

async fn forgot_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        if !s.can_mail() {
            return visit.refused(s, &Refusal::new("auth.forgot.disabled"), None);
        }
        // 做成了留在原页，让人看见"邮件已发送"
        let mut form = Html::form("/auth/forgot", "", &visit);
        form.input(s, "email", "auth.email", "email", "email", true);
        form.captcha(s);
        form.submit(s, "front-end.auth.send");
        page::small(s, &visit, "auth.forgot.title", "auth.forgot.message", form, &[("/auth/login", "front-end.auth.forgot.login-link")])
    })
    .await
}

async fn forgot(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let result = visit.need("email").and_then(|email| {
            s.forgot_password(&email, answer_of(&visit).as_deref(), &visit.session, visit.caller.ip, visit.locale)
        });
        visit.answer(s, result.map(|()| Done::new("auth.forgot.success").redirect("/auth/login")))
    })
    .await
}

/// 网址里的签名和过期时间。
fn reset_link<'a>(visit: &Visit, signature: &'a str) -> Result<ResetLink<'a>, Refusal> {
    let expires = visit.text("expires").and_then(|e| e.parse().ok()).unwrap_or(0);
    Ok(ResetLink { uid: visit.id()?, expires, signature })
}

fn signature(visit: &Visit) -> String {
    visit.text("signature").unwrap_or_default()
}

async fn reset_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let signature = signature(&visit);
        let user = match reset_link(&visit, &signature).and_then(|link| s.reset_target(&link)) {
            Ok(user) => user,
            Err(why) => return visit.refused(s, &why, None),
        };
        let mut form = Html::form(&format!("/auth/reset/{}?{}", user.id, visit.query), "/auth/login", &visit);
        form.input(s, "password", "front-end.auth.password", "password", "new-password", true);
        form.input(s, "confirm", "front-end.auth.repeat-pwd", "password", "new-password", true);
        form.submit(s, "auth.reset.button");
        let message = s.tr(visit.locale, "auth.reset.message", &[("username", user.nickname)]);
        page::small_saying(s, &visit, "auth.reset.title", &message, form, &[])
    })
    .await
}

async fn reset(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let signature = signature(&visit);
        let result = (|| {
            let link = reset_link(&visit, &signature)?;
            s.reset_target(&link)?;
            let password = visit.need_len("password", 8, 32)?;
            // 没有 JS 时表单把它一起交上来
            if visit.text("confirm").is_some_and(|again| again != password) {
                return Err(invalid("validation.confirmed", "password"));
            }
            s.reset_password(&link, &password)
        })();
        visit.answer(s, result.map(|()| Done::new("auth.reset.success").redirect("/auth/login")))
    })
    .await
}

async fn verify_page(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let user = match visit.id().and_then(|uid| s.verify_target(uid, &signature(&visit))) {
            Ok(user) => user,
            Err(why) => return visit.refused(s, &why, None),
        };
        let mut form = Html::form(&format!("/auth/verify/{}?{}", user.id, visit.query), "/user", &visit);
        form.input(s, "email", "auth.email", "email", "email", true);
        form.submit(s, "auth.verify.title");
        page::small(s, &visit, "auth.verify.title", "site.verify-notice", form, &[])
    })
    .await
}

async fn verify(State(app): State<App>, visit: Visit) -> Answer {
    app.run(move |s| {
        let result = (|| {
            let (uid, signature) = (visit.id()?, signature(&visit));
            s.verify_target(uid, &signature)?;
            s.verify_email(uid, &signature, &visit.need("email")?)
        })();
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
