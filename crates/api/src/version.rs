use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ApiVersion {
    pub major: u16,
    pub minor: u16,
}

pub const SERVER_API_VERSION: ApiVersion = ApiVersion { major: 1, minor: 0 };

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Negotiation {
    Accepted { server: ApiVersion },
    Rejected { server: ApiVersion, reason: String },
}

/// Same major; the server's minor must be at least the client's (minor
/// versions only add optional fields, methods and event kinds).
pub fn negotiate(client: ApiVersion, server: ApiVersion) -> Negotiation {
    if client.major != server.major {
        Negotiation::Rejected {
            server,
            reason: format!("major version {} unsupported", client.major),
        }
    } else if client.minor > server.minor {
        Negotiation::Rejected {
            server,
            reason: format!(
                "client needs minor {} but server has {}",
                client.minor, server.minor
            ),
        }
    } else {
        Negotiation::Accepted { server }
    }
}
