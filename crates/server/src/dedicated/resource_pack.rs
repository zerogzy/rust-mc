//! 要玩家装的资源包，照 `DedicatedServerProperties.getServerPackInfo`（openspec 变更 server-resource-pack）。

use protocol::{Component, ResourcePackPush, Uuid};

use crate::properties::DedicatedServerProperties;

/// 配置里写的包，和要记进日志的警告。没写网址、UUID 写错的没有。
pub(super) fn info(p: &DedicatedServerProperties) -> (Option<ResourcePackPush>, Vec<String>) {
    let mut warnings = Vec::new();
    if p.resource_pack.is_empty() {
        return (None, warnings);
    }
    let old = p.resource_pack_hash.as_deref().filter(|h| !h.is_empty());
    let hash = match old {
        Some(_) if !p.resource_pack_sha1.is_empty() => {
            warnings.push("resource-pack-hash 是旧写法，已经写了 resource-pack-sha1，不看它".into());
            &p.resource_pack_sha1
        }
        Some(old) => {
            warnings.push("resource-pack-hash 是旧写法，请改用 resource-pack-sha1".into());
            old
        }
        None => &p.resource_pack_sha1,
    };
    let valid = hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    if hash.is_empty() {
        warnings.push("写了资源包，没写 resource-pack-sha1：包换了内容，网址不变的话，查不出下载的对不对".into());
    } else if !valid {
        warnings.push("resource-pack-sha1 不是 40 位十六进制，当成没写".into());
    }
    let id = if p.resource_pack_id.is_empty() {
        Uuid::name_from_bytes(p.resource_pack.as_bytes())
    } else {
        match p.resource_pack_id.parse() {
            Ok(id) => id,
            Err(e) => {
                warnings.push(format!("resource-pack-id {e}，不推资源包"));
                return (None, warnings);
            }
        }
    };
    let push = ResourcePackPush {
        id,
        url: p.resource_pack.clone(),
        hash: if valid { hash.to_ascii_lowercase() } else { String::new() },
        required: p.require_resource_pack,
        prompt: prompt(&p.resource_pack_prompt, &mut warnings),
    };
    (Some(push), warnings)
}

fn prompt(json: &str, warnings: &mut Vec<String>) -> Option<Component> {
    if json.is_empty() {
        return None;
    }
    match serde_json::from_str(json) {
        Ok(v) => Some(crate::chat::component(&sim::text::Text::of_json(&v))),
        Err(e) => {
            warnings.push(format!("resource-pack-prompt 不是 JSON：{e}"));
            None
        }
    }
}
