//! Native application lifecycle adapter for confirmed-peer library handoff.
use super::{Result, err, mesh_connection, text};
use crate::{
    ServerAddress,
    device_link::Peer,
    library_link::{LibraryAvailabilityNotice, LibraryRoute, PeerLibraryRoutes, Registration},
    native::{DeviceIdentity, library_link::LibraryLinkHost},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};

struct Host {
    host: LibraryLinkHost,
    relays: Vec<String>,
}
static HOSTS: OnceLock<Mutex<BTreeMap<[u8; 32], Host>>> = OnceLock::new();
fn hosts() -> &'static Mutex<BTreeMap<[u8; 32], Host>> {
    HOSTS.get_or_init(|| Mutex::new(BTreeMap::new()))
}
pub(super) fn network_for(
    target: &ServerAddress,
    enrollment: Option<[u8; 32]>,
) -> Option<crate::native::library_link::LibraryNetwork> {
    if target.service != "bluefin/connect/1" {
        return None;
    }
    let hosts = hosts().lock().ok()?;
    let mut networks = hosts
        .values()
        .map(|entry| entry.host.network())
        .filter(|n| n.knows(target) || enrollment.is_some_and(|key| n.offered_to(target, key)));
    let first = networks.next()?;
    // Never mix independent signed-in profiles on a shared process.
    networks.next().is_none().then_some(first)
}
fn invalid() -> String {
    err("The paired library connection is invalid.")
}
fn identity(v: &Value) -> Result<DeviceIdentity> {
    DeviceIdentity::from_seed(mesh_connection::bytes32(text(v, "pairingSeed")?)?)
        .map_err(|_| invalid())
}
fn relays(v: &Value) -> Result<Vec<String>> {
    mesh_connection::policy(v)?;
    match v.get("relayAllowlist") {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| value.as_str().map(str::to_owned).ok_or_else(invalid))
            .collect(),
        _ => Err(invalid()),
    }
}
fn list<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Result<Vec<T>> {
    if v.get(key).is_none() {
        return Ok(vec![]);
    }
    serde_json::from_value(v[key].clone()).map_err(|_| invalid())
}

pub(super) fn close_resources() -> Result<()> {
    let saved = std::mem::take(&mut *hosts().lock().map_err(|_| invalid())?);
    mesh_connection::runtime()?.block_on(async {
        for (_, host) in saved {
            host.host.retire().await;
        }
    });
    Ok(())
}

pub(super) fn call(v: &Value, operation: &str) -> Result<Value> {
    if operation == "meshLibraryLinkRoute" {
        // Route publication may only come from the current protected account.
        let config = mesh_connection::Config::from_request(v)?;
        let user = text(&v["mesh"], "userId")
            .or_else(|_| text(v, "userId"))?
            .to_owned();
        let label = v
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("Library")
            .to_owned();
        return serde_json::to_value(
            LibraryRoute::new(config.server, user, label).map_err(|_| invalid())?,
        )
        .map_err(|_| invalid());
    }
    let pairing = identity(v)?;
    let endpoint_id = pairing.listener_endpoint_id().map_err(|_| invalid())?;
    if operation == "meshLibraryLinkExchange" {
        let peer: Peer = serde_json::from_value(v["peer"].clone()).map_err(|_| invalid())?;
        let address: ServerAddress =
            serde_json::from_value(v["peerAddress"].clone()).map_err(|_| invalid())?;
        let registrations: Vec<Registration> = list(v, "registrations")?;
        let enrollment = mesh_connection::identity(v)?;
        let network = hosts()
            .lock()
            .map_err(|_| invalid())?
            .get(&endpoint_id)
            .map(|h| h.host.neighborhood());
        let result = mesh_connection::runtime()?
            .block_on(crate::native::library_link::exchange_in_network(
                &pairing,
                &enrollment,
                mesh_connection::policy(v)?,
                peer,
                address,
                registrations,
                list(v, "availableRoutes")?,
                network,
            ))
            .map_err(|error| error.to_string())?;
        return serde_json::to_value(result).map_err(|_| invalid());
    }
    let mut hosts = hosts().lock().map_err(|_| invalid())?;
    match operation {
        "meshLibraryLinkListen" => {
            let _entered = mesh_connection::runtime()?.enter();
            let peers: Vec<Peer> = list(v, "peers")?;
            let confirmed: Vec<Peer> = list(v, "confirmedPeers")?;
            let routes: Vec<LibraryRoute> = list(v, "routes")?;
            let transit: Vec<LibraryRoute> = list(v, "routingLibraries")?;
            let offers: Option<Vec<PeerLibraryRoutes>> =
                v.get("offers").map(|_| list(v, "offers")).transpose()?;
            if offers.is_some() && !routes.is_empty() {
                return Err(invalid());
            }
            let relays = relays(v)?;
            // New policy retires the original listener before reacquisition.
            if hosts
                .get(&endpoint_id)
                .is_some_and(|host| host.relays != relays)
            {
                if let Some(prior) = hosts.remove(&endpoint_id) {
                    mesh_connection::runtime()?.block_on(prior.host.retire());
                }
            }
            if let Some(host) = hosts.get(&endpoint_id) {
                match offers {
                    Some(offers) => host.host.configure_scoped(peers, offers),
                    None => host.host.configure(peers, routes),
                }
                .map_err(|error| error.to_string())?;
                host.host
                    .routing_libraries(transit)
                    .map_err(|_| invalid())?;
                host.host
                    .confirmed_devices(&confirmed)
                    .map_err(|e| e.to_string())?;
                return Ok(json!({"listening":true,"address":host.host.address()}));
            }
            if hosts.len() >= 4 {
                return Err(err("Too many active connection identities."));
            }
            let bind = "0.0.0.0:0".parse().map_err(|_| invalid())?;
            let host = mesh_connection::runtime()?
                .block_on(async {
                    match offers {
                        Some(offers) => {
                            LibraryLinkHost::start_scoped(
                                &pairing,
                                bind,
                                relays.clone(),
                                peers,
                                offers,
                            )
                            .await
                        }
                        None => {
                            LibraryLinkHost::start(&pairing, bind, relays.clone(), peers, routes)
                                .await
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
            host.routing_libraries(transit).map_err(|_| invalid())?;
            host.confirmed_devices(&confirmed)
                .map_err(|e| e.to_string())?;
            let response = json!({"listening":true,"address":host.address()});
            hosts.insert(endpoint_id, Host { host, relays });
            Ok(response)
        }
        "meshLibraryLinkStatus" => {
            let notices = match hosts.get(&endpoint_id) {
                Some(host) => host.host.notices().map_err(|error| error.to_string())?,
                None => vec![],
            };
            let available = match hosts.get(&endpoint_id) {
                Some(host) => host.host.available().map_err(|error| error.to_string())?,
                None => vec![],
            };
            let host = hosts.get(&endpoint_id);
            let contacts: Vec<_> = host
                .into_iter()
                .flat_map(|h| h.host.verified_neighbors())
                .map(|(peer, via)| json!({"peer":peer,"via":via}))
                .collect();
            let recent = host.map_or(0, |h| h.host.recent_direct_contacts());
            Ok(
                json!({"notices":notices,"available":available,"reachable":contacts.len(),
                      "recent":recent,"contacts":contacts}),
            )
        }
        "meshLibraryLinkAcknowledge" => {
            let ids: Vec<String> = list(v, "registrationIds")?;
            if let Some(host) = hosts.get(&endpoint_id) {
                host.host
                    .acknowledge(&ids)
                    .map_err(|error| error.to_string())?;
            }
            Ok(json!({"acknowledged":true}))
        }
        "meshLibraryLinkAcknowledgeAvailability" => {
            let notices: Vec<LibraryAvailabilityNotice> = list(v, "notices")?;
            if let Some(host) = hosts.get(&endpoint_id) {
                host.host
                    .acknowledge_available(&notices)
                    .map_err(|error| error.to_string())?;
            }
            Ok(json!({"acknowledged":true}))
        }
        "meshLibraryLinkStop" => {
            if let Some(host) = hosts.remove(&endpoint_id) {
                mesh_connection::runtime()?.block_on(host.host.retire());
            }
            Ok(json!({"stopped":true}))
        }
        _ => Err(invalid()),
    }
}
