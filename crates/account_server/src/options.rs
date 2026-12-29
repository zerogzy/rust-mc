//! 站点设置：能在运行时改的，值都是字符串。名字和默认值照 blessing-skin 的 `config/options.php`
//! 和 `yggdrasil-api` 插件的 `callbacks.php`；不一样的在旁边写明。

use crate::db::Data;
use crate::lang::LOCALES;
use crate::model::OptionRow;
use crate::site::Refusal;

pub const DEFAULTS: &[(&str, &str)] = &[
    ("site_url", ""),
    ("site_name", "rust-mc"),
    ("site_description", ""),
    ("register_with_player_name", "true"),
    ("require_verification", "false"),
    ("announcement", ""),
    ("content_policy", ""),
    ("home_pic_url", ""),
    ("favicon_url", ""),
    ("transparent_navbar", "false"),
    ("hide_intro", "false"),
    ("fixed_bg", "false"),
    ("copyright_text", "Copyright © {year} {site_name}."),
    ("custom_css", ""),
    ("custom_js", ""),
    ("navbar_color", "cyan"),
    ("sidebar_color", "dark-maroon"),
    ("meta_keywords", ""),
    ("meta_description", ""),
    ("meta_extras", ""),
    ("recaptcha_sitekey", ""),
    ("recaptcha_secretkey", ""),
    ("recaptcha_invisible", "false"),
    ("sign_score", "10,100"),
    ("sign_gap_time", "24"),
    ("sign_after_zero", "false"),
    ("take_back_scores_after_deletion", "true"),
    ("score_award_per_like", "0"),
    ("reporter_score_modification", "0"),
    ("reporter_reward_score", "0"),
    ("texture_name_regexp", ""),
    ("auto_del_invalid_texture", "false"),
    ("status_code_for_private", "403"),
    ("force_ssl", "false"),
    ("auto_detect_asset_url", "true"),
    ("cdn_address", ""),
    ("enable_avatar_cache", "true"),
    ("enable_preview_cache", "true"),
    // 插件 `disable-registration` 做的事
    ("allow_registration", "true"),
    ("regs_per_ip", "3"),
    ("player_name_rule", "game"),
    ("custom_player_name_regexp", ""),
    // 原来是 3，两个字的中文名建不了
    ("player_name_length_min", "1"),
    ("player_name_length_max", "16"),
    ("user_initial_score", "1000"),
    ("score_per_storage", "1"),
    ("private_score_per_storage", "10"),
    ("score_per_player", "100"),
    ("score_per_closet_item", "0"),
    ("score_award_per_texture", "0"),
    ("return_score", "true"),
    ("max_upload_file_size", "1024"),
    ("max_texture_width", "8192"),
    ("allow_downloading_texture", "true"),
    ("cache_expire_time", "31536000"),
    ("ygg_uuid_algorithm", "v3"),
    ("ygg_token_expire_1", "259200"),
    ("ygg_token_expire_2", "604800"),
    ("ygg_tokens_limit", "10"),
    // 代替插件的 `ygg_rate_limit`：只数失败（design.md D5）
    ("ygg_login_fails", "5"),
    ("ygg_login_lock", "60"),
    ("ygg_skin_domain", ""),
    ("ygg_search_profile_max", "5"),
    ("ygg_enable_ali", "true"),
    ("ygg_enable_profile_key", "false"),
];

/// 必须是整数的，和允许的范围。
const NUMBERS: &[(&str, i64, i64)] = &[
    ("regs_per_ip", 0, i64::MAX),
    ("player_name_length_min", 1, 255),
    ("player_name_length_max", 1, 255),
    ("user_initial_score", 0, 1 << 40),
    ("score_per_storage", 0, 1 << 30),
    ("private_score_per_storage", 0, 1 << 30),
    ("score_per_player", 0, 1 << 30),
    ("score_per_closet_item", 0, 1 << 30),
    ("score_award_per_texture", 0, 1 << 30),
    ("max_upload_file_size", 1, 64 * 1024),
    ("max_texture_width", 64, 8192),
    ("cache_expire_time", 0, i64::MAX),
    ("ygg_token_expire_1", 1, 1 << 32),
    ("ygg_token_expire_2", 1, 1 << 32),
    ("ygg_tokens_limit", 1, 1000),
    ("ygg_login_fails", 1, 1000),
    ("ygg_login_lock", 0, 1 << 32),
    ("ygg_search_profile_max", 2, 1000),
    ("sign_gap_time", 0, 24 * 365),
    ("score_award_per_like", 0, 1 << 30),
    ("reporter_score_modification", -(1 << 30), 1 << 30),
    ("reporter_reward_score", 0, 1 << 30),
];

/// 每种语言各存一份的，名字后面加 `_语言`。
pub const LOCALIZED: [&str; 5] = ["site_name", "site_description", "announcement", "content_policy", "copyright_text"];

fn default(name: &str) -> Option<&'static str> {
    let base = LOCALES
        .iter()
        .find_map(|l| name.strip_suffix(l)?.strip_suffix('_'))
        .filter(|base| LOCALIZED.contains(base));
    let name = base.unwrap_or(name);
    DEFAULTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// 有没有这个站点设置。
pub fn known(name: &str) -> bool {
    default(name).is_some()
}

impl Data {
    /// 站点设置的值。名字写错是程序的错，直接 panic。
    pub fn opt(&self, name: &str) -> &str {
        match self.options.one(&name.to_owned()) {
            Some(row) => &row.value,
            None => default(name).unwrap_or_else(|| panic!("没有这个站点设置：{name}")),
        }
    }

    /// 按语言分的设置：这个语言没单独设过就用不分语言的那份。
    pub fn opt_localized(&self, name: &str, locale: &str) -> &str {
        match self.options.one(&format!("{name}_{locale}")) {
            Some(row) => &row.value,
            None => self.opt(name),
        }
    }

    /// 签到得多少积分，最少和最多。
    pub fn sign_score(&self) -> (i64, i64) {
        sign_range(self.opt("sign_score")).expect("存进来时查过")
    }

    pub fn opt_int(&self, name: &str) -> i64 {
        self.opt(name).parse().unwrap_or_else(|_| panic!("站点设置 {name} 不是整数"))
    }

    pub fn opt_bool(&self, name: &str) -> bool {
        self.opt(name) == "true"
    }

    pub fn set_opt(&mut self, name: &str, value: &str) -> Result<(), Refusal> {
        let value = check(name, value)?;
        match self.options.one(&name.to_owned()).map(|row| row.id) {
            Some(id) => {
                self.options.update(id, |row| row.value = value);
            }
            None => {
                self.options.insert(OptionRow { id: 0, name: name.into(), value });
            }
        }
        Ok(())
    }
}

fn check(name: &str, value: &str) -> Result<String, Refusal> {
    let bad = |key| Err(Refusal::new(key).arg("attribute", name).status(422));
    let Some(old) = default(name) else { return bad("validation.exists") };
    let value = value.trim();
    if let Some((_, min, max)) = NUMBERS.iter().find(|(n, ..)| *n == name) {
        return match value.parse::<i64>() {
            Ok(n) if (*min..=*max).contains(&n) => Ok(n.to_string()),
            _ => bad("validation.between.numeric").map_err(|e: Refusal| e.arg("min", min).arg("max", max)),
        };
    }
    if matches!(old, "true" | "false") && !matches!(value, "true" | "false") {
        return bad("validation.boolean");
    }
    match name {
        "ygg_uuid_algorithm" if !matches!(value, "v3" | "v4") => bad("validation.in"),
        "player_name_rule" if !matches!(value, "game" | "official" | "cjk" | "utf8" | "custom") => bad("validation.in"),
        "status_code_for_private" if !matches!(value, "403" | "404") => bad("validation.in"),
        "sign_score" => match sign_range(value) {
            Some((min, max)) => Ok(format!("{min},{max}")),
            None => bad("validation.regex"),
        },
        "custom_player_name_regexp" | "texture_name_regexp" if !value.is_empty() && php_regex(value).is_none() => bad("validation.regex"),
        "site_url" | "cdn_address" => {
            // 照 OptionsController：去掉末尾的斜杠
            let url = value.trim_end_matches('/');
            if !url.is_empty() && host_of(url).is_none() {
                return bad("validation.url");
            }
            Ok(url.into())
        }
        _ => Ok(value.into()),
    }
}

fn sign_range(text: &str) -> Option<(i64, i64)> {
    let (min, max) = text.split_once(',')?;
    let (min, max) = (min.trim().parse().ok()?, max.trim().parse().ok()?);
    (0 <= min && min <= max && max <= 1 << 30).then_some((min, max))
}

/// `http://主机[:端口]/…` 里的主机名，不带端口。
pub fn host_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority_host(authority);
    (!host.is_empty() && !authority.contains(['@', ' '])).then_some(host)
}

/// 从 `主机[:端口]` 去掉端口；IPv6 留着方括号里的地址。
pub fn authority_host(authority: &str) -> &str {
    if let Some(v6) = authority.strip_prefix('[') {
        return v6.split(']').next().unwrap_or(v6);
    }
    authority.rsplit_once(':').map_or(authority, |(host, _)| host)
}

/// 读 PHP 写法的正则（`/…/iu` 这种带分隔符的）；没有分隔符的当整个就是正则。
pub fn php_regex(text: &str) -> Option<regex::Regex> {
    let mut body = text;
    let mut ignore_case = false;
    if let Some(rest) = text.strip_prefix('/')
        && let Some((pattern, flags)) = rest.rsplit_once('/')
        && flags.chars().all(|c| matches!(c, 'i' | 'u' | 'm' | 's' | 'x' | 'D'))
    {
        body = pattern;
        ignore_case = flags.contains('i');
    }
    regex::RegexBuilder::new(body).case_insensitive(ignore_case).size_limit(1 << 20).build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(host_of("https://skin.example.com:8443/a"), Some("skin.example.com"));
        assert_eq!(host_of("http://[::1]:80"), Some("::1"));
        assert_eq!(host_of("ftp://x"), None);
        assert_eq!(host_of("https://"), None);
    }

    #[test]
    fn values_are_checked() {
        assert_eq!(check("site_url", "https://a.example/ ").unwrap(), "https://a.example");
        assert_eq!(check("ygg_tokens_limit", " 7 ").unwrap(), "7");
        for (name, value) in [
            ("nosuch", "1"),
            ("ygg_tokens_limit", "0"),
            ("ygg_tokens_limit", "a"),
            ("return_score", "1"),
            ("ygg_uuid_algorithm", "v5"),
            ("site_url", "skin.example.com"),
            ("custom_player_name_regexp", "/(/"),
            ("texture_name_regexp", "/(/"),
            ("status_code_for_private", "500"),
            ("sign_score", "10"),
            ("sign_score", "20,10"),
            ("regs_per_ip_en", "3"),
            ("site_name_fr", "x"),
        ] {
            assert!(check(name, value).is_err(), "{name}={value}");
        }
    }

    #[test]
    fn localized_values_fall_back() {
        let mut d = Data::default();
        d.set_opt("site_name", "总名").unwrap();
        d.set_opt("site_name_en", "Name").unwrap();
        assert_eq!(d.opt_localized("site_name", "en"), "Name");
        assert_eq!(d.opt_localized("site_name", "zh_CN"), "总名");
        assert_eq!(d.opt_localized("copyright_text", "zh_CN"), default("copyright_text").unwrap());
        assert_eq!(d.sign_score(), (10, 100));
    }

    #[test]
    fn defaults_pass_their_own_check() {
        for (name, value) in DEFAULTS {
            assert_eq!(check(name, value).unwrap(), *value, "{name}");
        }
    }

    #[test]
    fn php_regexes() {
        assert!(php_regex("/^[a-z]+$/i").unwrap().is_match("ABC"));
        assert!(php_regex("^[a-z]+$").unwrap().is_match("abc"));
        assert!(!php_regex("/^[a-z]+$/").unwrap().is_match("ABC"));
    }
}
