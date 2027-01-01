//! Where a worker may reach this workspace (`homeAddresses`, packages/runtime/src/api/workerWorkspace/authority.ts), best first:
//! this computer's addresses on its networks, a private one such as Tailscale's among them, then its own names. A worker tries
//! each in turn and keeps the first that answers.

use std::net::IpAddr;

use althar_kit::machine::name::name;

/// The most a worker is told of.
const MOST: usize = 12;

/// The addresses, `host:port`, as this computer stands now.
pub fn home_addresses(port: u16) -> Vec<String> {
    let found = if_addrs::get_if_addrs().unwrap_or_default();
    let found = found.into_iter().filter(is_reached);
    // An IPv6 address good on one link alone names no way here from anywhere else.
    let found = found.map(|one| one.ip()).filter(|ip| !is_of_a_link(ip));
    ordered(&found.collect::<Vec<_>>(), &name(), port)
}

/// Whether another computer may reach this one by an interface: not its loopback, nor one with nothing at its other end, such as
/// Docker's bridge while no container runs, which Node lists neither.
pub fn is_reached(interface: &if_addrs::Interface) -> bool {
    !interface.is_loopback() && interface.is_oper_up()
}

fn is_of_a_link(ip: &IpAddr) -> bool {
    matches!(ip, IpAddr::V6(ip) if ip.is_unicast_link_local())
}

/// IPv4 first, as a worker on the same network reaches it more often than an IPv6 one, each once.
fn ordered(found: &[IpAddr], name: &str, port: u16) -> Vec<String> {
    let four = found
        .iter()
        .filter(|ip| ip.is_ipv4())
        .map(IpAddr::to_string);
    let six = found.iter().filter(|ip| ip.is_ipv6());
    let names = match name {
        "" => Vec::new(),
        name if name.contains('.') => vec![name.to_owned()],
        name => vec![format!("{name}.local"), name.to_owned()],
    };
    let all = four.chain(names).chain(six.map(|ip| format!("[{ip}]")));
    let mut once: Vec<String> = Vec::new();
    for host in all {
        if !once.contains(&host) {
            once.push(host);
        }
    }
    once.truncate(MOST);
    once.iter().map(|host| format!("{host}:{port}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interface_with_nothing_at_its_other_end_is_passed_over() {
        use if_addrs::{IfAddr, IfOperStatus, Ifv4Addr, Interface};
        let on = |ip: [u8; 4], oper_status| Interface {
            name: "docker0".to_owned(),
            addr: IfAddr::V4(Ifv4Addr {
                ip: ip.into(),
                netmask: [255, 255, 0, 0].into(),
                prefixlen: 16,
                broadcast: None,
            }),
            index: None,
            oper_status,
            is_p2p: false,
            mac_addr: None,
            #[cfg(windows)]
            adapter_name: String::new(),
        };
        assert!(is_reached(&on([172, 17, 0, 1], IfOperStatus::Up)));
        assert!(!is_reached(&on([172, 17, 0, 1], IfOperStatus::Down)));
        assert!(!is_reached(&on([127, 0, 0, 1], IfOperStatus::Up)));
    }

    #[test]
    fn ipv4_comes_first_then_its_names_then_ipv6_each_once() {
        let found = ["fd7a::1", "192.168.1.4", "100.64.0.2", "192.168.1.4"];
        let found = found.map(|ip| ip.parse().unwrap());
        let expected = [
            "192.168.1.4:7",
            "100.64.0.2:7",
            "mac.local:7",
            "mac:7",
            "[fd7a::1]:7",
        ];
        assert_eq!(ordered(&found, "mac", 7), expected);
        assert_eq!(ordered(&[], "mac.example.com", 7), ["mac.example.com:7"]);
        assert!(ordered(&[], "", 7).is_empty());
        let many: Vec<IpAddr> = (0..20).map(|last| IpAddr::from([10, 0, 0, last])).collect();
        assert_eq!(ordered(&many, "mac", 7).len(), MOST);
    }
}
