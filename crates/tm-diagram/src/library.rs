//! "Detailed" icon library: Material Design Icons by Pictogrammers (Apache-2.0),
//! see assets/icons/mdi/LICENSE. Monochrome SVGs, recoloured at render time.

use tm_model::Role;

pub struct LibIcon {
    pub name: &'static str,
    pub category: &'static str,
    pub role: Role,
    pub svg: &'static [u8],
}

pub const ICONS: &[LibIcon] = &[
    LibIcon { name: "mdi/router-network", category: "Routing", role: Role::Router, svg: include_bytes!("../../../assets/icons/mdi/router-network.svg") },
    LibIcon { name: "mdi/router", category: "Routing", role: Role::Router, svg: include_bytes!("../../../assets/icons/mdi/router.svg") },
    LibIcon { name: "mdi/router-wireless", category: "Wireless", role: Role::AccessPoint, svg: include_bytes!("../../../assets/icons/mdi/router-wireless.svg") },
    LibIcon { name: "mdi/switch", category: "Switching", role: Role::Switch, svg: include_bytes!("../../../assets/icons/mdi/switch.svg") },
    LibIcon { name: "mdi/server", category: "Compute & storage", role: Role::Server, svg: include_bytes!("../../../assets/icons/mdi/server.svg") },
    LibIcon { name: "mdi/server-network", category: "Compute & storage", role: Role::Server, svg: include_bytes!("../../../assets/icons/mdi/server-network.svg") },
    LibIcon { name: "mdi/wall-fire", category: "Security", role: Role::Firewall, svg: include_bytes!("../../../assets/icons/mdi/wall-fire.svg") },
    LibIcon { name: "mdi/lan", category: "Switching", role: Role::Switch, svg: include_bytes!("../../../assets/icons/mdi/lan.svg") },
    LibIcon { name: "mdi/access-point", category: "Wireless", role: Role::AccessPoint, svg: include_bytes!("../../../assets/icons/mdi/access-point.svg") },
    LibIcon { name: "mdi/access-point-network", category: "Wireless", role: Role::WirelessController, svg: include_bytes!("../../../assets/icons/mdi/access-point-network.svg") },
    LibIcon { name: "mdi/cloud-outline", category: "Cloud & WAN", role: Role::Internet, svg: include_bytes!("../../../assets/icons/mdi/cloud-outline.svg") },
    LibIcon { name: "mdi/desktop-tower-monitor", category: "Endpoints", role: Role::Host, svg: include_bytes!("../../../assets/icons/mdi/desktop-tower-monitor.svg") },
    LibIcon { name: "mdi/laptop", category: "Endpoints", role: Role::Host, svg: include_bytes!("../../../assets/icons/mdi/laptop.svg") },
    LibIcon { name: "mdi/shield-lock", category: "Security", role: Role::Firewall, svg: include_bytes!("../../../assets/icons/mdi/shield-lock.svg") },
    LibIcon { name: "mdi/scale-balance", category: "Security", role: Role::LoadBalancer, svg: include_bytes!("../../../assets/icons/mdi/scale-balance.svg") },
    LibIcon { name: "mdi/database", category: "Compute & storage", role: Role::Server, svg: include_bytes!("../../../assets/icons/mdi/database.svg") },
    LibIcon { name: "mdi/harddisk", category: "Compute & storage", role: Role::Server, svg: include_bytes!("../../../assets/icons/mdi/harddisk.svg") },
    LibIcon { name: "mdi/printer", category: "Endpoints", role: Role::Host, svg: include_bytes!("../../../assets/icons/mdi/printer.svg") },
    LibIcon { name: "mdi/phone-voip", category: "Endpoints", role: Role::Host, svg: include_bytes!("../../../assets/icons/mdi/phone-voip.svg") },
    LibIcon { name: "mdi/cellphone-link", category: "Endpoints", role: Role::Host, svg: include_bytes!("../../../assets/icons/mdi/cellphone-link.svg") },
    LibIcon { name: "mdi/web", category: "Cloud & WAN", role: Role::Internet, svg: include_bytes!("../../../assets/icons/mdi/web.svg") },
    LibIcon { name: "mdi/earth", category: "Cloud & WAN", role: Role::Internet, svg: include_bytes!("../../../assets/icons/mdi/earth.svg") },
    LibIcon { name: "mdi/ip-network", category: "Routing", role: Role::Router, svg: include_bytes!("../../../assets/icons/mdi/ip-network.svg") },
    LibIcon { name: "mdi/lan-connect", category: "Switching", role: Role::Switch, svg: include_bytes!("../../../assets/icons/mdi/lan-connect.svg") },
    LibIcon { name: "mdi/server-security", category: "Security", role: Role::Firewall, svg: include_bytes!("../../../assets/icons/mdi/server-security.svg") },
    LibIcon { name: "mdi/ethernet", category: "Switching", role: Role::Switch, svg: include_bytes!("../../../assets/icons/mdi/ethernet.svg") },
    LibIcon { name: "mdi/cctv", category: "Endpoints", role: Role::Host, svg: include_bytes!("../../../assets/icons/mdi/cctv.svg") },
];

pub fn get(name: &str) -> Option<&'static LibIcon> {
    ICONS.iter().find(|i| i.name == name)
}

/// Role a library icon stands for (used for glyph fallback and layout tiers).
pub fn role_for(name: &str) -> Role {
    get(name).map(|i| i.role).unwrap_or(Role::Unknown)
}

/// The icon SVG recoloured to a single fill colour (hex like "#d0dbe8").
pub fn colored_svg(name: &str, hex: &str) -> Option<String> {
    let i = get(name)?;
    let s = std::str::from_utf8(i.svg).ok()?;
    Some(s.replacen("<svg ", &format!("<svg fill=\"{hex}\" "), 1))
}
