//! 协商两端的模组消息，照 NeoForge `NetworkComponentNegotiator.negotiate`。

use std::collections::HashMap;

use crate::component::Component;
use crate::info::PacketFlow;

/// 一个模组：编号、给人看的名字、版本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModInfo {
    pub id: String,
    pub name: String,
    pub version: String,
}

/// 两端模组清单的差别。只用来说明，不同本身不断开。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModDifference {
    pub missing_on_client: Vec<ModInfo>,
    pub missing_on_server: Vec<ModInfo>,
    /// 服务端的模组，和客户端的版本。
    pub different_version: Vec<(ModInfo, String)>,
}

impl ModDifference {
    pub(crate) fn between(server: &[ModInfo], client: &[ModInfo]) -> ModDifference {
        let find = |list: &[ModInfo], id: &str| list.iter().find(|m| m.id == id).cloned();
        ModDifference {
            missing_on_client: server.iter().filter(|m| find(client, &m.id).is_none()).cloned().collect(),
            missing_on_server: client.iter().filter(|m| find(server, &m.id).is_none()).cloned().collect(),
            different_version: server
                .iter()
                .filter_map(|m| Some((m.clone(), find(client, &m.id)?.version)))
                .filter(|(m, version)| m.version != *version)
                .collect(),
        }
    }
}

/// 协商为什么没成。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NegotiationFailure {
    /// 每种消息的原因。
    pub channels: Vec<(String, Component)>,
    pub mods: ModDifference,
}

/// 照 `NegotiableNetworkComponent`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NegotiableNetworkComponent {
    pub id: String,
    pub version: String,
    /// 没有就是两个方向都行。
    pub flow: Option<PacketFlow>,
    pub optional: bool,
}

/// 成功时给出每种消息用的版本，失败时给出每种的原因，都按服务端（或只有客户端有的那些按客户端）的次序。
pub fn negotiate(
    server: &[NegotiableNetworkComponent],
    client: &[NegotiableNetworkComponent],
) -> Result<Vec<(String, String)>, Vec<(String, Component)>> {
    let by_id = |list: &[NegotiableNetworkComponent]| -> HashMap<String, NegotiableNetworkComponent> {
        list.iter().map(|c| (c.id.clone(), c.clone())).collect()
    };
    let (on_server, on_client) = (by_id(server), by_id(client));
    // 只有一边有、而且不是可选的
    let missing = |mine: &[NegotiableNetworkComponent], theirs: &HashMap<String, _>, key: &'static str| {
        mine.iter()
            .filter(|c| !c.optional && !theirs.contains_key(&c.id))
            .map(|c| (c.id.clone(), Component::translatable(key)))
            .collect::<Vec<_>>()
    };
    let failures = missing(client, &on_server, "neoforge.network.negotiation.failure.missing.client.server");
    if !failures.is_empty() {
        return Err(failures);
    }
    let failures = missing(server, &on_client, "neoforge.network.negotiation.failure.missing.server.client");
    if !failures.is_empty() {
        return Err(failures);
    }

    let mut agreed = Vec::new();
    let mut failures = Vec::new();
    for s in server {
        let Some(c) = on_client.get(&s.id) else { continue };
        // 两个方向各查一遍，第一个不过的算数
        match validate(s, c, "client").and_then(|()| validate(c, s, "server")) {
            Ok(()) => agreed.push((s.id.clone(), s.version.clone())),
            Err(reason) => failures.push((s.id.clone(), reason)),
        }
    }
    if failures.is_empty() { Ok(agreed) } else { Err(failures) }
}

/// 照 `NetworkComponentNegotiator.validateComponent`。`side` 是 `right` 那一边。
fn validate(
    left: &NegotiableNetworkComponent,
    right: &NegotiableNetworkComponent,
    side: &str,
) -> Result<(), Component> {
    let fail = |what: &str, args: &[&str]| {
        let key = format!("neoforge.network.negotiation.failure.{what}");
        Err(Component::Translatable { key: key.into(), args: args.iter().map(|&a| a.into()).collect() })
    };
    // 和 Java 枚举的 toString 一样是大写
    let name = |f: PacketFlow| f.id().to_uppercase();
    match (left.flow, right.flow) {
        (Some(l), None) => return fail(&format!("flow.{side}.missing"), &[&name(l)]),
        (Some(l), Some(r)) if l != r => return fail(&format!("flow.{side}.mismatch"), &[&name(l), &name(r)]),
        _ => {}
    }
    if left.version != right.version {
        let (client, server) = if side == "client" { (right, left) } else { (left, right) };
        return fail("version.mismatch", &[&client.version, &server.version]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use PacketFlow::{Clientbound, Serverbound};

    use super::*;

    fn c(id: &str, version: &str, flow: Option<PacketFlow>, optional: bool) -> NegotiableNetworkComponent {
        NegotiableNetworkComponent { id: id.into(), version: version.into(), flow, optional }
    }

    /// 第一个失败的键和参数。
    fn failure(server: &[NegotiableNetworkComponent], client: &[NegotiableNetworkComponent]) -> (String, Vec<String>) {
        let (_, reason) = negotiate(server, client).unwrap_err().remove(0);
        let key = reason.key().unwrap().strip_prefix("neoforge.network.negotiation.failure.").unwrap().to_owned();
        (key, reason.args().iter().map(|a| a.to_string()).collect())
    }

    #[test]
    fn missing_components() {
        let (required, optional) = (c("a", "1", None, false), c("a", "1", None, true));
        assert_eq!(failure(&[], &[required.clone()]).0, "missing.client.server");
        assert_eq!(failure(&[required.clone()], &[]).0, "missing.server.client");
        assert_eq!(negotiate(&[optional.clone()], &[]), Ok(vec![]));
        assert_eq!(negotiate(&[], &[optional.clone()]), Ok(vec![]));
        // 一边可选、两边都有：照样能用
        assert_eq!(negotiate(&[required], &[optional]), Ok(vec![("a".into(), "1".into())]));
    }

    /// 客户端缺的和服务端缺的同时有时，只报服务端缺的。
    #[test]
    fn client_side_extras_are_reported_first() {
        let r = negotiate(&[c("s", "1", None, false)], &[c("c", "1", None, false)]).unwrap_err();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, "c");
    }

    #[test]
    fn flow_and_version() {
        let with = |f, v| [c("a", v, f, false)];
        let f = failure(&with(Some(Clientbound), "1"), &with(None, "1"));
        assert_eq!(f, ("flow.client.missing".into(), vec!["CLIENTBOUND".into()]));
        let f = failure(&with(None, "1"), &with(Some(Clientbound), "1"));
        assert_eq!(f, ("flow.server.missing".into(), vec!["CLIENTBOUND".into()]));
        let f = failure(&with(Some(Serverbound), "1"), &with(Some(Clientbound), "1"));
        assert_eq!(f, ("flow.client.mismatch".into(), vec!["SERVERBOUND".into(), "CLIENTBOUND".into()]));
        // 参数次序是客户端的版本在前
        let f = failure(&with(None, "server"), &with(None, "client"));
        assert_eq!(f, ("version.mismatch".into(), vec!["client".into(), "server".into()]));
    }
}
