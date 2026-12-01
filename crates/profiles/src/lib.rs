//! Profile packs: the only home for build-dependent data (A2.7).
//!
//! Load order is fixed: verify the Ed25519 signature over the exact payload
//! bytes, then parse, then validate, then check version monotonicity. Packs
//! are data only; nothing in a pack is ever executed.

mod pack;
mod signing;
mod store;
mod version;

pub use pack::{
    Applicability, BuildContext, BuildValue, Lookup, PackError, ProfileEntry, ProfilePack,
    Provenance, ProvenanceSource, PACK_SCHEMA_VERSION,
};
pub use signing::{
    signed_message, verify_and_parse, SignatureEnvelope, SignatureError, TrustedKeys, VerifiedPack,
    SIGNATURE_DOMAIN, SIGNATURE_FORMAT,
};
pub use store::{InstallOutcome, PackStore, StoreError};
pub use version::{DottedVersion, VersionError, VersionRange};
