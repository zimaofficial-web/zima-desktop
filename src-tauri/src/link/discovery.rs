//! Finding Zima devices on the local network: each one announces `_zima-link._tcp` over mDNS with its id,
//! name, kind and the protocol versions it speaks, and listens for the others. Paired devices are also
//! reached at their last known address, so mDNS being blocked only hides new devices, it never unpairs anyone.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};

use super::core::{Link, Nearby};
use super::wire;

pub const SERVICE: &str = "_zima-link._tcp.local.";

/// Keeps the announcement and the browser alive; dropping it stops both.
pub struct Discovery {
    daemon: ServiceDaemon,
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

/// mDNS host names may only hold letters, digits and hyphens.
fn host_label(name: &str, id: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let clean = clean.trim_matches('-');
    let short = &id[..id.len().min(6)];
    format!("{}-{short}.local.", if clean.is_empty() { "zima" } else { &clean[..clean.len().min(40)] })
}

pub fn start(link: &Arc<Link>) -> Result<Discovery, String> {
    let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
    let me = link.me();
    let props = [
        ("id", me.id.as_str()),
        ("name", me.name.as_str()),
        ("kind", me.kind.as_str()),
        ("v", &wire::VERSION.to_string()),
        ("vmin", &wire::MIN_VERSION.to_string()),
    ];
    let props: Vec<(&str, String)> = props.iter().map(|(k, v)| (*k, v.to_string())).collect();
    // The instance name is the device id: unique, and the same on every network for the device's whole life.
    let info = ServiceInfo::new(SERVICE, &me.id, &host_label(&me.name, &me.id), "", link.port(), &props[..])
        .map_err(|e| e.to_string())?
        .enable_addr_auto();
    daemon.register(info).map_err(|e| e.to_string())?;

    let events = daemon.browse(SERVICE).map_err(|e| e.to_string())?;
    let weak = Arc::downgrade(link);
    std::thread::Builder::new()
        .name("zima-link-mdns".into())
        .spawn(move || {
            while let Ok(event) = events.recv() {
                let Some(link) = weak.upgrade() else { break };
                match event {
                    ServiceEvent::ServiceResolved(service) => {
                        let prop = |k: &str| service.get_property_val_str(k).unwrap_or_default().to_string();
                        let id = prop("id");
                        if id.is_empty() {
                            continue;
                        }
                        let mut ips: Vec<IpAddr> = service.get_addresses().iter().filter(|ip| !ip.is_loopback()).map(|ip| ip.to_ip_addr()).collect();
                        // IPv4 first: link-local IPv6 needs a scope id that a plain address loses.
                        ips.sort_by_key(|ip| !ip.is_ipv4());
                        let addrs: Vec<SocketAddr> = ips.into_iter().map(|ip| SocketAddr::new(ip, service.get_port())).collect();
                        let paired = link.devices().iter().any(|d| d.id == id);
                        let nearby = Nearby {
                            id,
                            name: prop("name"),
                            kind: prop("kind"),
                            addresses: addrs.iter().map(|a| a.to_string()).collect(),
                            paired,
                        };
                        link.set_nearby(nearby, addrs);
                    }
                    ServiceEvent::ServiceRemoved(_, fullname) => {
                        let id = fullname.split('.').next().unwrap_or_default();
                        link.remove_nearby(id);
                    }
                    _ => {}
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Discovery { daemon })
}

#[cfg(test)]
mod tests {
    #[test]
    fn host_labels_are_dns_safe() {
        assert_eq!(super::host_label("Ana's MacBook Pro", "0123456789"), "ana-s-macbook-pro-012345.local.");
        assert_eq!(super::host_label("ÉÉ", "ab"), "zima-ab.local.");
    }
}
