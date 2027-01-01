use super::identity::{DeviceIdentity, verify_signature};
use crate::{Error, Result};
use rustls::{
    CipherSuite, ClientConfig, CommonState, DigitallySignedStruct, DistinguishedName, NamedGroup,
    ProtocolVersion, RootCertStore, ServerConfig, SignatureScheme,
    client::{
        ResolvesClientCert, WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
    server::{
        ClientHello, ResolvesServerCert, WebPkiClientVerifier,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
    sign::CertifiedKey,
};
use sha2::{Digest, Sha256};
use std::sync::{Arc, OnceLock};

pub(crate) const SERVER_NAME: &str = "mesh-connect.invalid";
pub(crate) const EXPORTER_LABEL: &[u8] = b"mesh-connect/device-binding/v1";
const ML_DSA_65_OID: &str = "2.16.840.1.101.3.4.3.18";
const MAX_CERTIFICATE: usize = 16 * 1024;

// External HTTPS compatibility only. Neither Connect nor Iroh uses this fallback.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn web_provider() -> CryptoProvider {
    let mut p = iroh::tls::default_provider().as_ref().clone();
    let hybrid = rustls_provider_rustcrypto_pq::provider()
        .kx_groups
        .into_iter()
        .find(|group| group.name() == NamedGroup::X25519MLKEM768)
        .expect("the pinned provider must include X25519MLKEM768");
    p.kx_groups.retain(|g| g.name() != hybrid.name());
    p.kx_groups.insert(0, hybrid);
    p
}

/// Install at native application startup, before building a reqwest client.
/// A host's existing global provider remains under its control.
#[cfg(not(target_arch = "wasm32"))]
pub fn prefer_hybrid_https() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        if CryptoProvider::get_default().is_none() {
            let _ = web_provider().install_default();
        }
    });
}

pub(crate) fn provider() -> Result<Arc<CryptoProvider>> {
    static STRICT: OnceLock<std::result::Result<Arc<CryptoProvider>, ()>> = OnceLock::new();
    STRICT
        .get_or_init(|| {
            let mut p = rustls_provider_rustcrypto_pq::provider();
            p.cipher_suites
                .retain(|suite| suite.suite() == CipherSuite::TLS13_AES_256_GCM_SHA384);
            p.kx_groups
                .retain(|group| group.name() == NamedGroup::X25519MLKEM768);
            let selected = *p
                .signature_verification_algorithms
                .mapping
                .iter()
                .find(|(scheme, _)| *scheme == SignatureScheme::ML_DSA_65)
                .ok_or(())?;
            if p.cipher_suites.len() != 1 || p.kx_groups.len() != 1 || selected.1.is_empty() {
                return Err(());
            }
            // The one retained immutable mapping lives for the process, like the
            // provider's original static algorithm tables. OnceLock bounds it.
            p.signature_verification_algorithms = WebPkiSupportedAlgorithms {
                all: selected.1,
                mapping: Box::leak(vec![selected].into_boxed_slice()),
            };
            Ok(Arc::new(p))
        })
        .as_ref()
        .cloned()
        .map_err(|_| Error::Crypto)
}
fn invalid_cert() -> rustls::Error {
    rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure)
}
pub(crate) fn certificate_key(
    cert: &CertificateDer<'_>,
) -> std::result::Result<Vec<u8>, rustls::Error> {
    if cert.is_empty() || cert.len() > MAX_CERTIFICATE {
        return Err(invalid_cert());
    }
    let (remaining, parsed) =
        x509_parser::parse_x509_certificate(cert.as_ref()).map_err(|_| invalid_cert())?;
    let key = &parsed.tbs_certificate.subject_pki;
    if !remaining.is_empty()
        || key.algorithm.algorithm.to_id_string() != ML_DSA_65_OID
        || key.algorithm.parameters.is_some()
        || key.subject_public_key.unused_bits != 0
        || key.subject_public_key.data.len() != crate::protocol::ML_DSA_65_PUBLIC_KEY_BYTES
        || parsed.signature_algorithm.algorithm.to_id_string() != ML_DSA_65_OID
        || parsed.signature_algorithm.parameters.is_some()
        || parsed.tbs_certificate.signature.algorithm.to_id_string() != ML_DSA_65_OID
        || parsed.tbs_certificate.signature.parameters.is_some()
        || parsed.signature_value.unused_bits != 0
        || parsed.tbs_certificate.subject != parsed.tbs_certificate.issuer
    {
        return Err(invalid_cert());
    }
    let bytes = key.subject_public_key.data.to_vec();
    verify_signature(
        &bytes,
        parsed.tbs_certificate.as_ref(),
        parsed.signature_value.data.as_ref(),
    )
    .map_err(|_| invalid_cert())?;
    Ok(bytes)
}
fn roots(cert: &CertificateDer<'_>) -> std::result::Result<Arc<RootCertStore>, rustls::Error> {
    let mut roots = RootCertStore::empty();
    roots.add(cert.clone().into_owned())?;
    Ok(Arc::new(roots))
}
fn tls13(
    message: &[u8],
    cert: &CertificateDer<'_>,
    sig: &DigitallySignedStruct,
    p: &CryptoProvider,
) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
    if sig.scheme != SignatureScheme::ML_DSA_65 {
        return Err(invalid_cert());
    }
    verify_tls13_signature(message, cert, sig, &p.signature_verification_algorithms)
}
#[derive(Debug)]
struct PinnedServer {
    pin: [u8; 32],
    provider: Arc<CryptoProvider>,
}
impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        if !intermediates.is_empty()
            || <[u8; 32]>::from(Sha256::digest(end_entity.as_ref())) != self.pin
        {
            return Err(invalid_cert());
        }
        certificate_key(end_entity)?;
        WebPkiServerVerifier::builder_with_provider(roots(end_entity)?, self.provider.clone())
            .build()
            .map_err(|_| invalid_cert())?
            .verify_server_cert(end_entity, &[], server_name, ocsp, now)
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(invalid_cert())
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        tls13(m, c, s, &self.provider)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ML_DSA_65]
    }
}
/// Accepting this certificate establishes key possession only. The account
/// owner must separately authorize that key with the invitation and passkey.
#[derive(Debug)]
struct PossessionOnlyDevice {
    provider: Arc<CryptoProvider>,
}
impl ClientCertVerifier for PossessionOnlyDevice {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn client_auth_mandatory(&self) -> bool {
        true
    }
    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> std::result::Result<ClientCertVerified, rustls::Error> {
        if !intermediates.is_empty() {
            return Err(invalid_cert());
        }
        certificate_key(end_entity)?;
        WebPkiClientVerifier::builder_with_provider(roots(end_entity)?, self.provider.clone())
            .build()
            .map_err(|_| invalid_cert())?
            .verify_client_cert(end_entity, &[], now)
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(invalid_cert())
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        s: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        tls13(m, c, s, &self.provider)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ML_DSA_65]
    }
}
#[derive(Debug)]
struct FixedIdentity(Arc<CertifiedKey>);
impl ResolvesClientCert for FixedIdentity {
    fn resolve(&self, _: &[&[u8]], schemes: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        schemes
            .contains(&SignatureScheme::ML_DSA_65)
            .then(|| self.0.clone())
    }
    fn has_certs(&self) -> bool {
        true
    }
}
impl ResolvesServerCert for FixedIdentity {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        hello
            .signature_schemes()
            .contains(&SignatureScheme::ML_DSA_65)
            .then(|| self.0.clone())
    }
}
pub(crate) fn client(
    identity: &DeviceIdentity,
    pin: [u8; 32],
    service: &str,
) -> Result<Arc<ClientConfig>> {
    let p = provider()?;
    let mut cfg = ClientConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| Error::Crypto)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedServer { pin, provider: p }))
        .with_client_cert_resolver(Arc::new(FixedIdentity(identity.certified_key())));
    cfg.alpn_protocols = vec![service.as_bytes().to_vec()];
    cfg.enable_early_data = false;
    cfg.resumption = rustls::client::Resumption::disabled();
    Ok(Arc::new(cfg))
}
pub(crate) fn server(identity: &DeviceIdentity, service: &str) -> Result<Arc<ServerConfig>> {
    let p = provider()?;
    let mut cfg = ServerConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| Error::Crypto)?
        .with_client_cert_verifier(Arc::new(PossessionOnlyDevice { provider: p }))
        .with_cert_resolver(Arc::new(FixedIdentity(identity.certified_key())));
    cfg.alpn_protocols = vec![service.as_bytes().to_vec()];
    cfg.max_early_data_size = 0;
    cfg.send_tls13_tickets = 0;
    cfg.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
    Ok(Arc::new(cfg))
}
pub(crate) fn check_negotiated(state: &CommonState, service: &str) -> Result<()> {
    if state.is_handshaking()
        || state.protocol_version() != Some(ProtocolVersion::TLSv1_3)
        || state.alpn_protocol() != Some(service.as_bytes())
        || state.negotiated_cipher_suite().map(|s| s.suite())
            != Some(CipherSuite::TLS13_AES_256_GCM_SHA384)
        || state.negotiated_key_exchange_group().map(|g| g.name())
            != Some(NamedGroup::X25519MLKEM768)
        || state.handshake_kind() == Some(rustls::HandshakeKind::Resumed)
    {
        return Err(Error::Authentication);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_clients_offer_hybrid_first_without_weakening_connect() {
        let p = web_provider();
        assert_eq!(p.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
        assert!(
            p.kx_groups
                .iter()
                .any(|group| group.name() == NamedGroup::X25519)
        );
        assert_eq!(provider().unwrap().kx_groups.len(), 1);
    }

    #[test]
    fn connect_rejects_classical_only_client_hello() {
        let service = "bluefin-test";
        let b = DeviceIdentity::generate().unwrap();
        let mut classical = web_provider();
        classical
            .kx_groups
            .retain(|g| g.name() == NamedGroup::X25519);
        let config = ClientConfig::builder_with_provider(Arc::new(classical))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
        let mut config = config;
        config.alpn_protocols = vec![service.as_bytes().to_vec()];
        let mut sender =
            rustls::ClientConnection::new(Arc::new(config), SERVER_NAME.try_into().unwrap())
                .unwrap();
        let mut receiver = rustls::ServerConnection::new(server(&b, service).unwrap()).unwrap();
        let mut hello = Vec::new();
        sender.write_tls(&mut hello).unwrap();
        receiver.read_tls(&mut hello.as_slice()).unwrap();
        assert!(receiver.process_new_packets().is_err());
        assert!(check_negotiated(&receiver, service).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    // Exercise the same Tokio TLS APIs used by browser.rs without an outer QUIC channel.
    #[tokio::test]
    async fn inner_tls_reconnect_requires_a_fresh_hybrid_handshake() {
        let service = "bluefin/connect/1";
        let a = DeviceIdentity::generate().unwrap();
        let b = DeviceIdentity::generate().unwrap();
        let dial =
            tokio_rustls::TlsConnector::from(client(&a, b.certificate_sha256(), service).unwrap());
        let accept = tokio_rustls::TlsAcceptor::from(server(&b, service).unwrap());
        let mut previous = None;
        for _ in 0..2 {
            let (left, right) = tokio::io::duplex(64 * 1024);
            let (client, server) = tokio::try_join!(
                dial.connect(SERVER_NAME.try_into().unwrap(), left),
                accept.accept(right)
            )
            .unwrap();
            let client = client.get_ref().1;
            let server = server.get_ref().1;
            let states: [&CommonState; 2] = [client, server];
            for state in states {
                check_negotiated(state, service).unwrap();
                assert_eq!(state.handshake_kind(), Some(rustls::HandshakeKind::Full));
                assert_eq!(
                    state.negotiated_key_exchange_group().map(|kx| kx.name()),
                    Some(NamedGroup::X25519MLKEM768)
                );
            }
            let binding = client
                .export_keying_material([0u8; 32], EXPORTER_LABEL, Some(service.as_bytes()))
                .unwrap();
            let peer = server
                .export_keying_material([0u8; 32], EXPORTER_LABEL, Some(service.as_bytes()))
                .unwrap();
            assert!(binding == peer && previous != Some(binding));
            previous = Some(binding);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn reconnect_rejects_incompatible_peers_and_keeps_the_pinned_profile() {
        use super::super::handshake_error;
        use rustls::CipherSuite::{TLS13_AES_128_GCM_SHA256, TLS13_AES_256_GCM_SHA384};
        use rustls::NamedGroup::{X25519, X25519MLKEM768};
        use tokio_rustls::{TlsAcceptor, TlsConnector};

        let service = "bluefin-test";
        let a = DeviceIdentity::generate().unwrap();
        let b = DeviceIdentity::generate().unwrap();
        let connector = TlsConnector::from(client(&a, b.certificate_sha256(), service).unwrap());
        let strict = server(&b, service).unwrap();

        // Reuse the real Connect client and pin. Only the test peer's offered
        // group or cipher changes between attempts, including the controls.
        let attempt = async |group, suite| {
            let mut peer = rustls_provider_rustcrypto_pq::provider();
            peer.kx_groups.retain(|g| g.name() == group);
            peer.cipher_suites.retain(|s| s.suite() == suite);
            let mut config = ServerConfig::builder_with_provider(Arc::new(peer))
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .with_client_cert_verifier(Arc::new(PossessionOnlyDevice {
                    provider: provider().unwrap(),
                }))
                .with_cert_resolver(strict.cert_resolver.clone());
            config.alpn_protocols = strict.alpn_protocols.clone();
            let acceptor = TlsAcceptor::from(Arc::new(config));
            let (outgoing, incoming) = tokio::io::duplex(64 * 1024);
            let (client, server) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::join!(
                    connector.connect(SERVER_NAME.try_into().unwrap(), outgoing),
                    acceptor.accept(incoming)
                )
            })
            .await
            .expect("in-memory handshake must complete or explicitly fail");
            (
                client.map_err(handshake_error),
                server.map_err(handshake_error),
            )
        };
        let full_session = async || {
            let (client, server) = attempt(X25519MLKEM768, TLS13_AES_256_GCM_SHA384).await;
            let (client, server) = (client.unwrap(), server.unwrap());
            check_negotiated(client.get_ref().1, service).unwrap();
            check_negotiated(server.get_ref().1, service).unwrap();
            client
                .get_ref()
                .1
                .export_keying_material([0; 32], EXPORTER_LABEL, Some(service.as_bytes()))
                .unwrap()
        };

        let first = full_session().await;
        for (group, suite) in [
            (X25519, TLS13_AES_256_GCM_SHA384),
            (X25519MLKEM768, TLS13_AES_128_GCM_SHA256),
        ] {
            let (client, server) = attempt(group, suite).await;
            assert!(
                matches!(client, Err(Error::Authentication)),
                "client: {group:?} {suite:?}"
            );
            assert!(
                matches!(server, Err(Error::Authentication)),
                "server: {group:?} {suite:?}"
            );
        }
        assert!(
            first != full_session().await,
            "reconnect reused a channel binding"
        );
    }

    /// Exercise the actual inner TLS configs, independent of Iroh's outer
    /// transport or a machine-wide default crypto provider.
    #[test]
    fn connect_negotiates_only_the_pinned_hybrid_profile() {
        let service = "bluefin-test";
        let a = DeviceIdentity::generate().unwrap();
        let b = DeviceIdentity::generate().unwrap();
        let config = client(&a, b.certificate_sha256(), service).unwrap();
        let server_config = server(&b, service).unwrap();
        for profile in [config.crypto_provider(), server_config.crypto_provider()] {
            assert_eq!(profile.kx_groups.len(), 1);
            assert_eq!(profile.kx_groups[0].name(), NamedGroup::X25519MLKEM768);
            assert_eq!(
                profile
                    .signature_verification_algorithms
                    .supported_schemes(),
                [SignatureScheme::ML_DSA_65]
            );
        }
        let mut sender =
            rustls::ClientConnection::new(config, SERVER_NAME.try_into().unwrap()).unwrap();
        let mut receiver = rustls::ServerConnection::new(server_config).unwrap();
        assert!(check_negotiated(&sender, service).is_err());
        for _ in 0..10 {
            let mut request = Vec::new();
            sender.write_tls(&mut request).unwrap();
            let mut incoming = request.as_slice();
            while !incoming.is_empty() {
                assert!(receiver.read_tls(&mut incoming).unwrap() > 0);
                receiver.process_new_packets().unwrap();
            }
            let mut response = Vec::new();
            receiver.write_tls(&mut response).unwrap();
            let mut incoming = response.as_slice();
            while !incoming.is_empty() {
                assert!(sender.read_tls(&mut incoming).unwrap() > 0);
                sender.process_new_packets().unwrap();
            }
            if !sender.is_handshaking() && !receiver.is_handshaking() {
                break;
            }
        }
        check_negotiated(&sender, service).unwrap();
        check_negotiated(&receiver, service).unwrap();
        assert!(check_negotiated(&receiver, "different-service").is_err());
        assert_eq!(
            sender.peer_certificates().unwrap()[0].as_ref(),
            b.certificate_der()
        );
        assert_eq!(
            receiver.peer_certificates().unwrap()[0].as_ref(),
            a.certificate_der()
        );
    }
}
