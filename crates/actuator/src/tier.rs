use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Anti-cheat tier (A4). Ordered from least to most invasive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Safe,
    Overlay,
    Hook,
    Lab,
}

impl Tier {
    pub fn as_policy_tier(self) -> torque_policy::RequestingTier {
        match self {
            Self::Safe => torque_policy::RequestingTier::Safe,
            Self::Overlay => torque_policy::RequestingTier::Overlay,
            Self::Hook => torque_policy::RequestingTier::Hook,
            Self::Lab => torque_policy::RequestingTier::Lab,
        }
    }
}

/// Risk class (D2): R0 read-only .. R3 injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RiskClass {
    R0,
    R1,
    R2,
    R3,
}

/// Result of protected-title classification. `Unknown` is treated as protected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TitleProtection {
    Protected { evidence: String },
    NotProtected { evidence: String },
    Unknown,
}

impl TitleProtection {
    /// Fail closed: only a positive "not protected" classification counts.
    pub fn treat_as_protected(&self) -> bool {
        !matches!(self, Self::NotProtected { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleContext {
    pub title_key: String,
    pub protection: TitleProtection,
    /// Explicit per-title user opt-in for Overlay tier after the warning.
    pub overlay_opt_in: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum TierDenial {
    #[error("the Hook tier does not ship in v1 (owner decision C4.6)")]
    HookTierNotShipped,
    #[error(
        "overlay features are off for protected or unclassified titles unless the user opts in"
    )]
    OverlayNeedsOptIn,
    #[error("Lab features are off unless the user enables them")]
    LabNotEnabled,
}

/// Pure tier gate. The Hook tier is unconditionally denied: v1 contains no
/// injection code path at all, so there is nothing for a title check to unlock.
pub fn tier_permitted(
    tier: Tier,
    title: Option<&TitleContext>,
    lab_opt_in: bool,
) -> Result<(), TierDenial> {
    match tier {
        Tier::Safe => Ok(()),
        Tier::Overlay => match title {
            Some(t) if t.protection.treat_as_protected() && !t.overlay_opt_in => {
                Err(TierDenial::OverlayNeedsOptIn)
            }
            _ => Ok(()),
        },
        Tier::Hook => Err(TierDenial::HookTierNotShipped),
        Tier::Lab => {
            if lab_opt_in {
                Ok(())
            } else {
                Err(TierDenial::LabNotEnabled)
            }
        }
    }
}
