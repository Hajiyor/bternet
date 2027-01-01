//! Exact verbatim SVG icons & country flags transcribed from `icons.tsx` & `Flag.tsx`.

use iced::widget::svg;
use iced::{Color, Length};

use crate::theme::s;

pub fn icon<'a>(data: &'static [u8], size: f32, color: Color) -> svg::Svg<'a> {
    svg(svg::Handle::from_memory(data))
        .width(Length::Fixed(s(size)))
        .height(Length::Fixed(s(size)))
        .style(move |_theme, _status| svg::Style { color: Some(color) })
}

pub fn flag<'a>(cc: &str, width: f32, height: f32) -> svg::Svg<'a> {
    let data = match cc {
        "IR" => FLAG_IR,
        "DE" => FLAG_DE,
        "NL" => FLAG_NL,
        "FR" => FLAG_FR,
        "US" => FLAG_US,
        "TR" => FLAG_TR,
        "JP" => FLAG_JP,
        "CA" => FLAG_CA,
        "GB" => FLAG_GB,
        "FI" => FLAG_FI,
        "SE" => FLAG_SE,
        "CH" => FLAG_CH,
        "PL" => FLAG_PL,
        "IT" => FLAG_IT,
        "ES" => FLAG_ES,
        "AT" => FLAG_AT,
        "AE" => FLAG_AE,
        "RU" => FLAG_RU,
        "SG" => FLAG_SG,
        "HK" => FLAG_HK,
        "KR" => FLAG_KR,
        "AU" => FLAG_AU,
        "IE" => FLAG_IE,
        "UA" => FLAG_UA,
        "RO" => FLAG_RO,
        "BE" => FLAG_BE,
        "BG" => FLAG_BG,
        "NO" => FLAG_NO,
        "IN" => FLAG_IN,
        "BR" => FLAG_BR,
        _ => FLAG_GLOBE,
    };
    svg(svg::Handle::from_memory(data))
        .width(Length::Fixed(s(width)))
        .height(Length::Fixed(s(height)))
        .content_fit(iced::ContentFit::Contain)
}

// --- Flags ---

pub const FLAG_IR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#239F40"/><rect width="18" height="4" y="4" fill="#FFFFFF"/><rect width="18" height="4" y="8" fill="#DA0000"/></g></svg>"##;

pub const BROWSER_EXT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.8"/><path d="M3.6 9h16.8M3.6 15h16.8M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const FLAG_DE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#000000"/><rect width="18" height="4" y="4" fill="#DD0000"/><rect width="18" height="4" y="8" fill="#FFCE00"/></g></svg>"##;

pub const FLAG_NL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#AE1C28"/><rect width="18" height="4" y="4" fill="#FFFFFF"/><rect width="18" height="4" y="8" fill="#21468B"/></g></svg>"##;

pub const FLAG_FR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="6" height="12" x="0" fill="#002395"/><rect width="6" height="12" x="6" fill="#FFFFFF"/><rect width="6" height="12" x="12" fill="#ED2939"/></g></svg>"##;

pub const FLAG_US: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#FFFFFF"/><rect y="0" width="18" height="1.7" fill="#B22234"/><rect y="3.4" width="18" height="1.7" fill="#B22234"/><rect y="6.8" width="18" height="1.7" fill="#B22234"/><rect y="10.2" width="18" height="1.8" fill="#B22234"/><rect width="8" height="6.8" fill="#3C3B6E"/></g></svg>"##;

pub const FLAG_TR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#E30A17"/><circle cx="7" cy="6" r="3" fill="#FFFFFF"/><circle cx="8.1" cy="6" r="2.3" fill="#E30A17"/></g></svg>"##;

pub const FLAG_JP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#FFFFFF"/><circle cx="9" cy="6" r="3.4" fill="#BC002D"/></g></svg>"##;

pub const FLAG_CA: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="4.5" height="12" x="0" fill="#D80621"/><rect width="9" height="12" x="4.5" fill="#FFFFFF"/><rect width="4.5" height="12" x="13.5" fill="#D80621"/><path d="M9 2.6l.8 2 1.7-.5-.6 1.6 1.2.6-1.4.8.2 1.2-1.4-.3v1.6h-1V8l-1.4.3.2-1.2-1.4-.8 1.2-.6-.6-1.6 1.7.5z" fill="#D80621"/></g></svg>"##;

pub const FLAG_GB: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#012169"/><path d="M0 0l18 12M18 0L0 12" stroke="#FFFFFF" stroke-width="2.2"/><path d="M0 0l18 12M18 0L0 12" stroke="#C8102E" stroke-width="1.1"/><path d="M9 0v12M0 6h18" stroke="#FFFFFF" stroke-width="3.2"/><path d="M9 0v12M0 6h18" stroke="#C8102E" stroke-width="1.8"/></g></svg>"##;

pub const FLAG_FI: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#FFFFFF"/><rect x="5" width="3" height="12" fill="#003580"/><rect y="4.5" width="18" height="3" fill="#003580"/></g></svg>"##;

pub const FLAG_SE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#006AA7"/><rect x="5" width="2.6" height="12" fill="#FECC00"/><rect y="4.7" width="18" height="2.6" fill="#FECC00"/></g></svg>"##;

pub const FLAG_CH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#D52B1E"/><rect x="7.8" y="2.5" width="2.4" height="7" fill="#FFFFFF"/><rect x="5.5" y="4.8" width="7" height="2.4" fill="#FFFFFF"/></g></svg>"##;

pub const FLAG_PL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="6" y="0" fill="#FFFFFF"/><rect width="18" height="6" y="6" fill="#DC143C"/></g></svg>"##;

pub const FLAG_IT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="6" height="12" x="0" fill="#009246"/><rect width="6" height="12" x="6" fill="#FFFFFF"/><rect width="6" height="12" x="12" fill="#CE2B37"/></g></svg>"##;

pub const FLAG_ES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="3" y="0" fill="#AA151B"/><rect width="18" height="6" y="3" fill="#F1BF00"/><rect width="18" height="3" y="9" fill="#AA151B"/></g></svg>"##;

pub const FLAG_AT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#ED2939"/><rect width="18" height="4" y="4" fill="#FFFFFF"/><rect width="18" height="4" y="8" fill="#ED2939"/></g></svg>"##;

pub const FLAG_AE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#00732F"/><rect width="18" height="4" y="4" fill="#FFFFFF"/><rect width="18" height="4" y="8" fill="#000000"/><rect width="4.5" height="12" x="0" fill="#FF0000"/></g></svg>"##;

pub const FLAG_RU: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#FFFFFF"/><rect width="18" height="4" y="4" fill="#0039A6"/><rect width="18" height="4" y="8" fill="#D52B1E"/></g></svg>"##;

pub const FLAG_SG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="6" y="0" fill="#EF3340"/><rect width="18" height="6" y="6" fill="#FFFFFF"/><circle cx="4.5" cy="3" r="1.9" fill="#FFFFFF"/><circle cx="5.2" cy="3" r="1.5" fill="#EF3340"/></g></svg>"##;

pub const FLAG_HK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#DE2910"/><circle cx="9" cy="6" r="2.6" fill="#FFFFFF"/></g></svg>"##;

pub const FLAG_KR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#FFFFFF"/><circle cx="9" cy="6" r="3" fill="#CD2E3A"/><path d="M6 6a3 3 0 0 0 6 0z" fill="#0047A0"/></g></svg>"##;

pub const FLAG_AU: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#012169"/><rect width="8" height="5.5" fill="#012169"/><path d="M4 0v5.5M0 2.75h8" stroke="#FFFFFF" stroke-width="1.6"/><path d="M4 0v5.5M0 2.75h8" stroke="#C8102E" stroke-width="0.9"/><circle cx="13.5" cy="7.5" r="1.1" fill="#FFFFFF"/></g></svg>"##;

pub const FLAG_IE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="6" height="12" x="0" fill="#169B62"/><rect width="6" height="12" x="6" fill="#FFFFFF"/><rect width="6" height="12" x="12" fill="#FF883E"/></g></svg>"##;

pub const FLAG_UA: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="6" y="0" fill="#005BBB"/><rect width="18" height="6" y="6" fill="#FFD500"/></g></svg>"##;

pub const FLAG_RO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="6" height="12" x="0" fill="#002B7F"/><rect width="6" height="12" x="6" fill="#FCD116"/><rect width="6" height="12" x="12" fill="#CE1126"/></g></svg>"##;

pub const FLAG_BE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="6" height="12" x="0" fill="#000000"/><rect width="6" height="12" x="6" fill="#FDDA24"/><rect width="6" height="12" x="12" fill="#EF3340"/></g></svg>"##;

pub const FLAG_BG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#FFFFFF"/><rect width="18" height="4" y="4" fill="#00966E"/><rect width="18" height="4" y="8" fill="#D62612"/></g></svg>"##;

pub const FLAG_NO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#BA0C2F"/><rect x="5" width="3" height="12" fill="#FFFFFF"/><rect y="4.5" width="18" height="3" fill="#FFFFFF"/><rect x="5.7" width="1.6" height="12" fill="#00205B"/><rect y="5.2" width="18" height="1.6" fill="#00205B"/></g></svg>"##;

pub const FLAG_IN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="4" y="0" fill="#FF9933"/><rect width="18" height="4" y="4" fill="#FFFFFF"/><rect width="18" height="4" y="8" fill="#138808"/><circle cx="9" cy="6" r="1.4" fill="none" stroke="#000080" stroke-width="0.6"/></g></svg>"##;

pub const FLAG_BR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12"><clipPath id="r"><rect width="18" height="12" rx="3"/></clipPath><g clip-path="url(#r)"><rect width="18" height="12" fill="#009C3B"/><polygon points="9,1.8 16,6 9,10.2 2,6" fill="#FFDF00"/><circle cx="9" cy="6" r="2.2" fill="#002776"/></g></svg>"##;

pub const FLAG_GLOBE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 12" fill="none"><rect x="0.6" y="0.6" width="16.8" height="10.8" rx="2.6" stroke="#7CAE92" stroke-opacity="0.35" stroke-width="0.9"/><circle cx="9" cy="6" r="4.1" stroke="#7CAE92" stroke-width="1.1"/><path d="M4.9 6h8.2M9 1.9a6.5 6.5 0 0 1 0 8.2 6.5 6.5 0 0 1 0-8.2z" stroke="#7CAE92" stroke-width="1.0"/></svg>"##;

pub const MORE_VERT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="5.5" r="1.6" fill="currentColor"/><circle cx="12" cy="12" r="1.6" fill="currentColor"/><circle cx="12" cy="18.5" r="1.6" fill="currentColor"/></svg>"#;

pub const SIGNAL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M4.5 19v-3.5M9.5 19v-7M14.5 19V8.5M19.5 19V5" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/></svg>"#;

pub const PING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M2.5 12h4l2.3-6.5 4.4 13 2.3-6.5h6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

// --- Title bar ---

pub const MINIMIZE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none"><path d="M1.5 6h9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>"#;

pub const CLOSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none"><path d="M2 2l8 8M10 2L2 10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"#;

// --- Home & common ---

pub const POWER: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M12 3v8.5" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/><path d="M6.4 6.6a8 8 0 1 0 11.2 0" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></svg>"#;

pub const SHIELD: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M12 3l7 3.2v5.3c0 4.5-3 8.1-7 9.5-4-1.4-7-5-7-9.5V6.2L12 3z" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const LOGS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M8.5 6.5h11M8.5 12h11M8.5 17.5h7.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="4.5" cy="6.5" r="1.2" fill="currentColor"/><circle cx="4.5" cy="12" r="1.2" fill="currentColor"/><circle cx="4.5" cy="17.5" r="1.2" fill="currentColor"/></svg>"#;

pub const CHEVRON_DOWN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M6 9l6 6 6-6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const CHEVRON_UP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M18 15l-6-6-6 6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const CHEVRON_LEFT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M15 6l-6 6 6 6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const CHEVRON_RIGHT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M9 6l6 6-6 6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const ARROW_DOWN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M12 5v14M6.5 13.5L12 19l5.5-5.5" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const ARROW_UP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M12 19V5M6.5 10.5L12 5l5.5 5.5" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const SPEED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M4.6 18.4a9.2 9.2 0 1 1 14.8 0" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/><path d="M12 14.2l4.4-4.4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/><circle cx="12" cy="14.5" r="1.6" fill="currentColor"/><path d="M6.2 13.5h1.5M16.3 13.5h1.5M12 6.8v1.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>"#;

pub const BOLT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M13 2.5L5.5 13h5.5l-1 8.5L18.5 11H13l0-8.5z" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const CHART: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M3.5 3.5v17h17" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/><path d="M7.5 15l3.5-4 3 2.8 4.5-6.3" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const PLUS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/></svg>"#;

pub const TRASH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M4.5 7h15M9.5 7V5a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v2M6.5 7l1 12.5a1.5 1.5 0 0 0 1.5 1.5h6a1.5 1.5 0 0 0 1.5-1.5L17.5 7" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const REFRESH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M20 12a8 8 0 1 1-2.3-5.6L20 8.5" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/><path d="M20 4v4.5h-4.5" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const CHECK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M5 12.5l4.5 4.5L19 7.5" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const COPY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><rect x="9" y="9" width="11" height="11" rx="2" stroke="currentColor" stroke-width="1.8"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>"#;

pub const QR_CODE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><rect x="3.5" y="3.5" width="6.5" height="6.5" rx="1.2" stroke="currentColor" stroke-width="1.8"/><rect x="14" y="3.5" width="6.5" height="6.5" rx="1.2" stroke="currentColor" stroke-width="1.8"/><rect x="3.5" y="14" width="6.5" height="6.5" rx="1.2" stroke="currentColor" stroke-width="1.8"/><rect x="5.8" y="5.8" width="1.9" height="1.9" fill="currentColor"/><rect x="16.3" y="5.8" width="1.9" height="1.9" fill="currentColor"/><rect x="5.8" y="16.3" width="1.9" height="1.9" fill="currentColor"/><path d="M14 14h2.5v2.5H14zM18 14h2.5v2.5H18zM14 18h2.5v2.5H14zM18 18h2.5v2.5H18z" fill="currentColor"/></svg>"#;

pub const SEARCH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="11" cy="11" r="6.8" stroke="currentColor" stroke-width="1.9"/><path d="M19.8 19.8l-3.8-3.8" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/></svg>"#;

pub const THEME: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="4" stroke="currentColor" stroke-width="1.8"/><path d="M12 2.8v2M12 19.2v2M2.8 12h2M19.2 12h2M5.5 5.5l1.4 1.4M17.1 17.1l1.4 1.4M18.5 5.5l-1.4 1.4M6.9 17.1l-1.4 1.4" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>"#;

pub const DNS_LINES: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><rect x="3.5" y="4" width="17" height="6.2" rx="2" stroke="currentColor" stroke-width="1.8"/><rect x="3.5" y="13.8" width="17" height="6.2" rx="2" stroke="currentColor" stroke-width="1.8"/><circle cx="7.2" cy="7.1" r="1.1" fill="currentColor"/><circle cx="7.2" cy="16.9" r="1.1" fill="currentColor"/><path d="M11.5 7.1h5.5M11.5 16.9h5.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>"#;

// --- Bottom navigation ---

pub const NAV_HOME: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M3.5 10.8L12 3.5l8.5 7.3v8.7a1.5 1.5 0 0 1-1.5 1.5h-4.5v-5.5a1 1 0 0 0-1-1h-3a1 1 0 0 0-1 1V21H5a1.5 1.5 0 0 1-1.5-1.5v-8.7z" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const NAV_CONFIGS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M4 6.5h16M4 12h16M4 17.5h10" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="17.5" cy="17.5" r="2.5" stroke="currentColor" stroke-width="1.8"/></svg>"#;

pub const NAV_PROTOCOLS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="8.5" stroke="currentColor" stroke-width="1.8"/><path d="M3.8 12h16.4M12 3.5c2.5 2.4 3.8 5.3 3.8 8.5s-1.3 6.1-3.8 8.5c-2.5-2.4-3.8-5.3-3.8-8.5S9.5 5.9 12 3.5z" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;

pub const NAV_SETTINGS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="3" stroke="currentColor" stroke-width="1.8"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"#;
