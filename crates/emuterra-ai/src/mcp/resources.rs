//! The **three resources** of the MCP server — as data.
//!
//! `emuterra://sessions`, `emuterra://hosts` and `emuterra://tunnels`. A
//! resource is a **read-only view** of the program, and the module is the
//! table of them — the URI, the name, the description, the media type and
//! **the tool whose permission guards the reading**.
//!
//! ## Why a resource names a tool
//!
//! The permission model is one function over a tool's **class**, and a
//! resource's answer is content that leaves the machine through the client —
//! exactly what a `Read` tool's answer is. So a resource names the tool whose
//! class it has: `emuterra://hosts` is guarded like `list_hosts` and
//! `emuterra://sessions` like `list_sessions`.
//!
//! Without that, a resource would be a **way around the gate**: the gate
//! would cover the tools and the resources would be the unguarded door next
//! to them.

use serde_json::{json, Value};

use crate::permission::Tool;

use super::tools::{Bridge, BridgeError, ToolError};

/// One **entry** of the resource table.
#[derive(Debug, Clone, Copy)]
pub struct ResourceSpec {
    /// The URI, as the client asks for it.
    pub uri: &'static str,
    /// The name, for a client that shows a list.
    pub name: &'static str,
    /// The description the client reads.
    pub description: &'static str,
    /// The media type of the answer.
    pub mime_type: &'static str,
    /// The tool whose **class** guards the reading.
    pub tool: Tool,
}

impl ResourceSpec {
    /// The **text** of the answer — the bridge's own words.
    ///
    /// The reading is the bridge's work and not this module's, so a resource
    /// that names a bridge that is not there is refused with the bridge's own
    /// sentence.
    pub fn read(&self, bridge: &dyn Bridge) -> Result<String, ToolError> {
        match self.tool {
            Tool::ListSessions => bridge.list_sessions().map_err(|error| ToolError::Refused {
                reason: error.to_string(),
            }),
            Tool::ListHosts => bridge.list_hosts().map_err(|error| ToolError::Refused {
                reason: error.to_string(),
            }),
            Tool::ListTunnels => bridge.list_tunnels().map_err(|error| ToolError::Refused {
                reason: error.to_string(),
            }),
            _ => Err(ToolError::Refused {
                reason: "this resource is not readable".to_string(),
            }),
        }
    }
}

/// The **three resources**, as data.
pub const RESOURCES: &[ResourceSpec] = &[
    ResourceSpec {
        uri: "emuterra://sessions",
        name: "sessions",
        description: "The sessions the window has open.",
        mime_type: "application/json",
        tool: Tool::ListSessions,
    },
    ResourceSpec {
        uri: "emuterra://hosts",
        name: "hosts",
        description: "The hosts the program knows.",
        mime_type: "application/json",
        tool: Tool::ListHosts,
    },
    ResourceSpec {
        uri: "emuterra://tunnels",
        name: "tunnels",
        description: "The tunnels the program has open.",
        mime_type: "application/json",
        tool: Tool::ListTunnels,
    },
];

/// The **entry** of a resource — `None` for a URI this build does not know.
pub fn spec_of(uri: &str) -> Option<&'static ResourceSpec> {
    RESOURCES.iter().find(|spec| spec.uri == uri)
}

/// The **URIs** of the three resources, in the table's order.
pub fn uris() -> Vec<&'static str> {
    RESOURCES.iter().map(|spec| spec.uri).collect()
}

/// The **`resources/list`** payload — the table, as the client is given it.
pub fn list_payload() -> Value {
    let resources: Vec<Value> = RESOURCES
        .iter()
        .map(|spec| {
            json!({
                "uri": spec.uri,
                "name": spec.name,
                "description": spec.description,
                "mimeType": spec.mime_type,
            })
        })
        .collect();
    json!({ "resources": resources })
}

/// The **`resources/read`** payload — the answer of one reading.
pub fn read_payload(spec: &ResourceSpec, text: &str) -> Value {
    json!({
        "contents": [{
            "uri": spec.uri,
            "mimeType": spec.mime_type,
            "text": text,
        }]
    })
}

/// The bridge's error, as a tool's error — the two sentences are one.
pub fn bridge_error(error: BridgeError) -> ToolError {
    ToolError::Refused {
        reason: error.to_string(),
    }
}
