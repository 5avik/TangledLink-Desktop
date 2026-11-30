use serde_json::{Value, json};
use std::net::IpAddr;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub concurrency: u8,
    pub fragment: bool,
    pub proxy_only: bool,
    pub split_apps: bool,
    pub ipv6: bool,
    pub domains: Vec<String>,
    pub ips: Vec<String>,
    pub use_google_dns: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            concurrency: 8,
            fragment: false,
            proxy_only: false,
            split_apps: false,
            ipv6: false,
            domains: Vec::new(),
            ips: Vec::new(),
            use_google_dns: false,
        }
    }
}

impl Options {
    pub fn uses_geofiles(&self) -> bool {
        self.domains
            .iter()
            .any(|domain| domain.starts_with("geosite:"))
            || self.ips.iter().any(|ip| ip.starts_with("geoip:"))
    }

    pub fn valid(&self) -> bool {
        !(self.proxy_only && self.split_apps)
            && (1..=128).contains(&self.concurrency)
            && self.domains.len() <= 64
            && self.ips.len() <= 64
            && self.domains.iter().all(|value| {
                let name = value.strip_prefix("geosite:").unwrap_or(value);
                !name.is_empty()
                    && name.len() <= 253
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
            })
            && self.ips.iter().all(|value| {
                if let Some(code) = value.strip_prefix("geoip:") {
                    return !code.is_empty()
                        && code.len() <= 24
                        && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
                }
                if let Some((ip, prefix)) = value.split_once('/') {
                    return ip
                        .parse::<IpAddr>()
                        .ok()
                        .zip(prefix.parse::<u8>().ok())
                        .is_some_and(|(ip, prefix)| prefix <= if ip.is_ipv4() { 32 } else { 128 });
                }
                value.parse::<IpAddr>().is_ok()
            })
    }
}

pub(crate) fn tune_outbound(outbound: &mut Value, mux: bool, options: &Options) {
    let network = outbound["streamSettings"]["network"].as_str();
    let vision = outbound["settings"]["vnext"][0]["users"][0]["flow"]
        .as_str()
        .is_some_and(|flow| flow.starts_with("xtls-rprx-vision"));
    if mux && network == Some("raw") && !vision {
        outbound["mux"] = json!({"enabled": true, "concurrency": options.concurrency});
    }
    let fragment = options.fragment && outbound["streamSettings"]["network"] == "raw";
    if fragment {
        outbound["streamSettings"]["finalmask"]["tcp"] = json!([{
            "type": "fragment",
            "settings": {"packets":"tlshello","length":"100-200","interval":"10-20"}
        }]);
    }
}

pub(crate) fn append_direct_rules(rules: &mut Vec<Value>, options: &Options) -> Vec<String> {
    let domains: Vec<_> = options
        .domains
        .iter()
        .map(|name| {
            if name.starts_with("geosite:") {
                name.clone()
            } else {
                format!("domain:{name}")
            }
        })
        .collect();
    if !domains.is_empty() {
        rules.push(json!({"inboundTag":["tun"], "domain": domains, "outboundTag":"local-direct"}));
    }
    if !options.ips.is_empty() {
        rules.push(json!({"inboundTag":["tun"], "ip": options.ips, "outboundTag":"local-direct"}));
    }
    domains
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_config_applies_split_rules_after_direct_exceptions() {
        let options = Options {
            split_apps: true,
            domains: vec!["geosite:category-ru".into()],
            ips: vec!["geoip:ru".into()],
            use_google_dns: true,
            concurrency: 16,
            fragment: true,
            ..Default::default()
        };
        let config = crate::windows_config(
            json!({"streamSettings":{"network":"raw"}}),
            1400,
            true,
            true,
            &options,
            &["C:/Tools/browser.exe".into()],
        );
        assert_eq!(config["inbounds"][0]["settings"]["mtu"], 1400);
        assert_eq!(
            config["inbounds"][0]["settings"]["gateway"],
            json!(["172.30.254.1/30"])
        );
        assert_eq!(config["dns"]["servers"][0], "https://8.8.8.8/dns-query");
        let rules = config["routing"]["rules"].as_array().unwrap();
        assert_eq!(rules[2]["domain"], json!(["geosite:category-ru"]));
        assert_eq!(rules[3]["ip"], json!(["geoip:ru"]));
        assert_eq!(rules[4]["process"], json!(["C:/Tools/browser.exe"]));
        assert_eq!(rules[4]["outboundTag"], "proxy");
        assert_eq!(rules[5]["outboundTag"], "local-direct");
        assert_eq!(config["outbounds"][0]["mux"]["concurrency"], 16);
        assert_eq!(
            config["outbounds"][0]["streamSettings"]["finalmask"]["tcp"][0]["type"],
            "fragment"
        );
    }

    #[test]
    fn windows_socks_only_listens_locally_and_does_not_configure_the_adapter() {
        let options = Options {
            proxy_only: true,
            ..Default::default()
        };
        let config = crate::windows_config(json!({}), 1500, true, false, &options, &[]);
        let inbound = &config["inbounds"][0];
        assert_eq!(inbound["protocol"], "socks");
        assert_eq!(inbound["listen"], "127.0.0.1");
        assert!(inbound["settings"].get("autoSystemRoutingTable").is_none());
    }
}
