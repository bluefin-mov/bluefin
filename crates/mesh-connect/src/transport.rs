//! Mandatory first-party QUIC policy shared by Connect and the pinned HTTP
//! adapters. An external HTTPS origin uses a different compatibility policy.
use crate::{Error, Result};
use rustls::{NamedGroup, crypto::CryptoProvider};
use std::sync::Arc;

fn hybrid_only(mut provider: Arc<CryptoProvider>) -> Result<Arc<CryptoProvider>> {
    Arc::make_mut(&mut provider)
        .kx_groups
        .retain(|group| group.name() == NamedGroup::X25519MLKEM768);
    if provider.kx_groups.len() != 1 {
        return Err(Error::Crypto);
    }
    Ok(provider)
}

/// Start from Minimal (no public discovery) and pass an explicit provider to
/// Iroh. Never rely on feature unification or the process-wide HTTPS default.
pub fn endpoint_builder() -> Result<iroh::endpoint::Builder> {
    let provider = hybrid_only(iroh::tls::default_provider())?;
    Ok(iroh::Endpoint::builder(iroh::endpoint::presets::Minimal).crypto_provider(provider))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classical() -> Arc<CryptoProvider> {
        let mut p = iroh::tls::default_provider();
        Arc::make_mut(&mut p)
            .kx_groups
            .retain(|g| g.name() == NamedGroup::X25519);
        assert_eq!(p.kx_groups.len(), 1);
        p
    }

    #[test]
    fn requires_one_hybrid_group_and_never_repairs_an_incompatible_build() {
        let p = hybrid_only(iroh::tls::default_provider()).unwrap();
        assert_eq!(p.kx_groups.len(), 1);
        assert_eq!(p.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
        assert!(hybrid_only(classical()).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn quic_rejects_classical_only_in_both_directions() {
        use iroh::{Endpoint, EndpointAddr, RelayMode, endpoint::presets::Minimal};
        const ALPN: &[u8] = b"bluefin/policy-test/1";
        for (server_strict, client_strict) in [(true, true), (true, false), (false, true)] {
            let build = |strict| {
                if strict {
                    endpoint_builder().unwrap()
                } else {
                    Endpoint::builder(Minimal).crypto_provider(classical())
                }
                .relay_mode(RelayMode::Disabled)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .unwrap()
            };
            let server = build(server_strict)
                .alpns(vec![ALPN.to_vec()])
                .bind()
                .await
                .unwrap();
            let client = build(client_strict).bind().await.unwrap();
            let addr = EndpointAddr::new(server.id())
                .with_ip_addr(*server.addr().ip_addrs().next().unwrap());
            let (accepted, connected) =
                tokio::time::timeout(std::time::Duration::from_secs(10), async {
                    tokio::join!(
                        async { server.accept().await.unwrap().await },
                        client.connect(addr, ALPN)
                    )
                })
                .await
                .expect("handshake must finish, not time out");
            assert_eq!(accepted.is_ok(), server_strict && client_strict);
            assert_eq!(connected.is_ok(), server_strict && client_strict);
            drop((accepted, connected));
            tokio::join!(server.close(), client.close());
        }
    }
}
