use ipnet::Ipv4Net;
use std::net::Ipv4Addr;

#[derive(Debug, Clone)]
pub struct LocalSubnet {
    pub interface_name: String,
    pub local_ip: Ipv4Addr,
    pub network: Ipv4Net,
}

/// Enumerate active, non-loopback IPv4 local interfaces and their subnets.
pub fn enumerate_local_subnets() -> Vec<LocalSubnet> {
    let Ok(addrs) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut subnets = Vec::new();
    for iface in addrs {
        if iface.is_loopback() {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = iface.addr {
            if v4.ip.is_link_local() {
                continue;
            }
            let prefix = v4.netmask.to_bits().leading_ones() as u8;
            // Cap scanning prefix at /22 (1022 hosts) to avoid accidentally scanning huge enterprise /8s.
            let capped_prefix = prefix.max(22);
            if let Ok(net) = Ipv4Net::new(v4.ip, capped_prefix) {
                subnets.push(LocalSubnet {
                    interface_name: iface.name,
                    local_ip: v4.ip,
                    network: net.trunc(),
                });
            }
        }
    }
    subnets
}
