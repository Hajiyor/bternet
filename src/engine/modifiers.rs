//! Spec modifiers — the "freely combined" half of the multi-core design.
//!
//! `SNI Spoof` and `TLS Fragment` appear in the prototype as cards with toggles,
//! sitting right next to the engine cards. They look like engines but they are
//! not: neither spawns a process. Both are *transforms on another engine's
//! config* — Xray implements them as `outbounds[].streamSettings.tlsSettings`
//! and a `fragment` outbound respectively.
//!
//! Modelling them as engines would have been the obvious mistake. It would mean
//! "SNI Spoof + Fragment" needs two extra processes, and the design explicitly
//! wants them stacked on one core.
//!
//! So they get their own trait. A modifier runs *before* `build_config`, mutates
//! the spec's `params`, and disappears.

use serde::{Deserialize, Serialize};

use super::{EngineId, EngineSpec};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModifierId {
    SniSpoof,
    TlsFragment,
}

impl ModifierId {
    pub const fn slug(self) -> &'static str {
        match self {
            ModifierId::SniSpoof => "sniSpoof",
            ModifierId::TlsFragment => "tlsFragment",
        }
    }

    pub const ALL: [ModifierId; 2] = [ModifierId::SniSpoof, ModifierId::TlsFragment];
}

/// A modifier plus the settings the user typed into its card.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModifierSpec {
    pub id: ModifierId,
    pub params: serde_json::Value,
}

pub trait SpecModifier: Send + Sync {
    fn id(&self) -> ModifierId;

    /// Which engines understand this modifier. The supervisor checks this
    /// against `EngineCaps::accepts_modifiers` before applying anything, so a
    /// mismatch is caught at preflight rather than producing a config the core
    /// silently ignores.
    fn applies_to(&self, engine: EngineId) -> bool;

    /// Rewrite the spec in place.
    fn apply(&self, spec: &mut EngineSpec, params: &serde_json::Value) -> Result<()>;
}

// ---------------------------------------------------------------------------
// SNI Spoof
// ---------------------------------------------------------------------------

/// Card params: `sniHost` ("www.speedtest.net") and `fakeDomain`
/// ("cdn.jsdelivr.net") — the two mono value boxes in the prototype.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SniSpoofParams {
    /// The SNI actually put on the wire.
    pub sni_host: String,
    /// The Host header / fake domain presented above TLS.
    #[serde(default)]
    pub fake_domain: Option<String>,
}

pub struct SniSpoof;

impl SpecModifier for SniSpoof {
    fn id(&self) -> ModifierId {
        ModifierId::SniSpoof
    }

    fn applies_to(&self, engine: EngineId) -> bool {
        // Only TLS-bearing proxy cores. A DNS tunnel has no SNI to spoof.
        matches!(engine, EngineId::Xray | EngineId::SingBox | EngineId::Zurvan)
    }

    fn apply(&self, spec: &mut EngineSpec, params: &serde_json::Value) -> Result<()> {
        let p: SniSpoofParams =
            serde_json::from_value(params.clone()).map_err(|e| Error::BadParams {
                engine: spec.engine,
                reason: format!("sniSpoof: {e}"),
            })?;

        if p.sni_host.trim().is_empty() {
            return Err(Error::MissingParam {
                engine: spec.engine,
                field: "sniHost",
            });
        }

        // Overwrite the config's own SNI. The config builders read `sni` and
        // `host` out of params, so writing them here is all it takes.
        set(&mut spec.params, "sni", p.sni_host.clone().into());
        if let Some(fake) = p.fake_domain.filter(|s| !s.trim().is_empty()) {
            set(&mut spec.params, "host", fake.into());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// TLS Fragment
// ---------------------------------------------------------------------------

/// Card params: `packets` ("1-3"), `length` ("10-20"), `interval` ("10-20") —
/// the three mono value boxes in the prototype. Xray takes these as strings in
/// exactly this "min-max" form, so they are passed through unparsed; only their
/// shape is validated.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TlsFragmentParams {
    pub packets: String,
    pub length: String,
    pub interval: String,
}

pub struct TlsFragment;

impl SpecModifier for TlsFragment {
    fn id(&self) -> ModifierId {
        ModifierId::TlsFragment
    }

    fn applies_to(&self, engine: EngineId) -> bool {
        // Xray has a first-class `fragment` outbound. sing-box has no direct
        // equivalent, so the design's Fragment card is Xray-only.
        matches!(engine, EngineId::Xray)
    }

    fn apply(&self, spec: &mut EngineSpec, params: &serde_json::Value) -> Result<()> {
        let p: TlsFragmentParams =
            serde_json::from_value(params.clone()).map_err(|e| Error::BadParams {
                engine: spec.engine,
                reason: format!("tlsFragment: {e}"),
            })?;

        if !is_packets(&p.packets) {
            return Err(Error::BadParams {
                engine: spec.engine,
                reason: format!("tlsFragment.packets must be `tlshello` or a range like `1-3`, got `{}`", p.packets),
            });
        }
        for (field, value) in [
            ("length", &p.length),
            ("interval", &p.interval),
        ] {
            if !is_range(value) {
                return Err(Error::BadParams {
                    engine: spec.engine,
                    reason: format!("tlsFragment.{field} must look like `10-20`, got `{value}`"),
                });
            }
        }

        // `config::xray` looks for this key and emits the extra fragment
        // outbound plus the dialer chain that routes through it.
        set(
            &mut spec.params,
            "fragment",
            serde_json::json!({
                "packets": p.packets,
                "length": p.length,
                "interval": p.interval,
            }),
        );
        Ok(())
    }
}

/// `"tlshello"` or a numeric range like `"1-3"` / `"5"`.
fn is_packets(s: &str) -> bool {
    let s = s.trim();
    s.eq_ignore_ascii_case("tlshello") || is_range(s)
}

/// `"10-20"` or a bare `"5"`.
fn is_range(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    match s.split_once('-') {
        Some((a, b)) => {
            !a.is_empty()
                && !b.is_empty()
                && a.chars().all(|c| c.is_ascii_digit())
                && b.chars().all(|c| c.is_ascii_digit())
        }
        None => s.chars().all(|c| c.is_ascii_digit()),
    }
}

/// Insert a key into a spec's `params`, promoting a non-object to an object.
fn set(params: &mut serde_json::Value, key: &str, value: serde_json::Value) {
    if !params.is_object() {
        *params = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(map) = params.as_object_mut() {
        map.insert(key.to_string(), value);
    }
}

// ---------------------------------------------------------------------------
// Lookup
// ---------------------------------------------------------------------------

/// Resolve a `ModifierId` to its implementation.
pub fn get(id: ModifierId) -> Box<dyn SpecModifier> {
    match id {
        ModifierId::SniSpoof => Box::new(SniSpoof),
        ModifierId::TlsFragment => Box::new(TlsFragment),
    }
}

/// Apply every modifier attached to a spec, in order.
///
/// Called by the supervisor between preflight and `build_config`. Order matters
/// and is the user's: SNI Spoof then Fragment reads differently from Fragment
/// then SNI Spoof if both touch the same key (today they do not, but the
/// guarantee is cheap to keep).
pub fn apply_all(spec: &mut EngineSpec) -> Result<()> {
    let attached = std::mem::take(&mut spec.modifiers);
    let engine = spec.engine;

    for m in &attached {
        let modifier = get(m.id);
        if !modifier.applies_to(engine) {
            return Err(Error::ModifierNotApplicable {
                modifier: m.id,
                engine,
            });
        }
        modifier.apply(spec, &m.params)?;
    }

    spec.modifiers = attached;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Protocol;

    fn spec(engine: EngineId) -> EngineSpec {
        EngineSpec {
            engine,
            protocol: Protocol::Vless,
            params: serde_json::json!({}),
            modifiers: vec![],
            upstream: None,
        }
    }

    #[test]
    fn range_shapes() {
        assert!(is_range("10-20"));
        assert!(is_range("5"));
        assert!(!is_range("10-"));
        assert!(!is_range("a-b"));
        assert!(!is_range(""));
    }

    #[test]
    fn sni_spoof_writes_both_fields() {
        let mut s = spec(EngineId::Xray);
        SniSpoof
            .apply(
                &mut s,
                &serde_json::json!({ "sniHost": "www.speedtest.net", "fakeDomain": "cdn.jsdelivr.net" }),
            )
            .unwrap();
        assert_eq!(s.params["sni"], "www.speedtest.net");
        assert_eq!(s.params["host"], "cdn.jsdelivr.net");
    }

    #[test]
    fn fragment_rejects_bad_range() {
        let mut s = spec(EngineId::Xray);
        let err = TlsFragment.apply(
            &mut s,
            &serde_json::json!({ "packets": "1-3", "length": "oops", "interval": "10-20" }),
        );
        assert!(err.is_err());
    }

    /// The design's headline claim: "SNI Spoof + Fragment" stack on one core.
    #[test]
    fn both_modifiers_stack_on_xray() {
        let mut s = spec(EngineId::Xray);
        s.modifiers = vec![
            ModifierSpec {
                id: ModifierId::SniSpoof,
                params: serde_json::json!({ "sniHost": "www.speedtest.net" }),
            },
            ModifierSpec {
                id: ModifierId::TlsFragment,
                params: serde_json::json!({
                    "packets": "1-3", "length": "10-20", "interval": "10-20"
                }),
            },
        ];
        apply_all(&mut s).unwrap();
        assert_eq!(s.params["sni"], "www.speedtest.net");
        assert_eq!(s.params["fragment"]["packets"], "1-3");
        // Modifiers survive so the UI can still render them as attached.
        assert_eq!(s.modifiers.len(), 2);
    }

    #[test]
    fn fragment_refuses_non_xray() {
        let mut s = spec(EngineId::Dnstt);
        s.modifiers = vec![ModifierSpec {
            id: ModifierId::TlsFragment,
            params: serde_json::json!({
                "packets": "1-3", "length": "10-20", "interval": "10-20"
            }),
        }];
        assert!(matches!(
            apply_all(&mut s),
            Err(Error::ModifierNotApplicable { .. })
        ));
    }
}
