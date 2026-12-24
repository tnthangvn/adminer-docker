use std::{
    io,
    net::{IpAddr, SocketAddr},
};

pub fn parse_host_name(name: &str) -> Result<String, String> {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_');
    if name.is_empty() || !name.bytes().all(is_allowed) {
        return Err(
            "give only the name, for example db.example.com, without http:// or a port".into(),
        );
    }
    Ok(name.to_ascii_lowercase())
}

pub fn reachable_addresses(listen: IpAddr, port: u16) -> io::Result<Vec<String>> {
    let addresses = if listen.is_unspecified() {
        if_addrs::get_if_addrs()?
            .into_iter()
            .filter(|interface| !is_container_bridge(&interface.name))
            .map(|interface| interface.ip())
            .filter(|address| is_reachable(*address, listen))
            .collect()
    } else if listen.is_loopback() {
        Vec::new()
    } else {
        vec![listen]
    };
    Ok(addresses
        .into_iter()
        .map(|address| format!("http://{}", SocketAddr::new(address, port)))
        .collect())
}

fn is_reachable(address: IpAddr, listen: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => !address.is_loopback() && !address.is_link_local(),
        IpAddr::V6(address) => {
            listen.is_ipv6() && !address.is_loopback() && !address.is_unicast_link_local()
        }
    }
}

fn is_container_bridge(name: &str) -> bool {
    let is_docker_id = |id: &str| id.len() == 12 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
    name == "docker0" || name.strip_prefix("br-").is_some_and(is_docker_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_names_have_no_scheme_or_port() {
        assert_eq!(parse_host_name("DB.example.com").unwrap(), "db.example.com");
        for name in ["", "http://db", "db:7432", "db/x", "*", "a b", "[::1]"] {
            assert!(parse_host_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn lists_only_addresses_other_machines_can_open() {
        let list = |listen: &str| reachable_addresses(listen.parse().unwrap(), 7432).unwrap();

        assert_eq!(list("192.0.2.7"), ["http://192.0.2.7:7432"]);
        assert_eq!(list("2001:db8::7"), ["http://[2001:db8::7]:7432"]);
        assert!(list("127.0.0.2").is_empty());
        for address in list("0.0.0.0") {
            assert!(!address.contains("127.0.0.1") && !address.contains('['));
        }

        let any = "::".parse().unwrap();
        for (address, reachable) in [
            ("127.0.0.1", false),
            ("169.254.1.1", false),
            ("192.0.2.7", true),
            ("::1", false),
            ("fe80::1", false),
            ("2001:db8::1", true),
        ] {
            assert_eq!(is_reachable(address.parse().unwrap(), any), reachable);
        }
        assert!(is_container_bridge("br-0123456789ab") && !is_container_bridge("br-lan"));
    }
}
