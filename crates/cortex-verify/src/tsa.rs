//! RFC 3161 time stamps (06 §4.4): building `TimeStampReq` and checking a `TimeStampResp` fully
//! offline against pinned trust anchors.

use cms::cert::CertificateChoices;
use cms::content_info::ContentInfo;
use cms::signed_data::{SignedData, SignerIdentifier, SignerInfo};
use const_oid::ObjectIdentifier as Oid;
use der::asn1::{Int, OctetString};
use der::{Any, Decode, DecodePem, Encode, Tag, Tagged};
use sha2::{Digest, Sha256, Sha384, Sha512};
use thiserror::Error;
use x509_cert::ext::pkix::{BasicConstraints, ExtendedKeyUsage};
use x509_cert::spki::{AlgorithmIdentifier, AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
use x509_cert::Certificate;
use x509_tsp::{MessageImprint, TimeStampReq, TimeStampResp, TspVersion, TstInfo};

const ID_SHA1: Oid = Oid::new_unwrap("1.3.14.3.2.26");
const ID_SHA256: Oid = Oid::new_unwrap("2.16.840.1.101.3.4.2.1");
const ID_SHA384: Oid = Oid::new_unwrap("2.16.840.1.101.3.4.2.2");
const ID_SHA512: Oid = Oid::new_unwrap("2.16.840.1.101.3.4.2.3");
const RSA_ENCRYPTION: Oid = Oid::new_unwrap("1.2.840.113549.1.1.1");
const RSA_PSS: Oid = Oid::new_unwrap("1.2.840.113549.1.1.10");
const SHA256_RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.11");
const SHA384_RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.12");
const SHA512_RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.13");
const EC_PUBLIC_KEY: Oid = Oid::new_unwrap("1.2.840.10045.2.1");
const ECDSA_SHA256: Oid = Oid::new_unwrap("1.2.840.10045.4.3.2");
const ECDSA_SHA384: Oid = Oid::new_unwrap("1.2.840.10045.4.3.3");
const ECDSA_SHA512: Oid = Oid::new_unwrap("1.2.840.10045.4.3.4");
const SECP256R1: Oid = Oid::new_unwrap("1.2.840.10045.3.1.7");
const SECP384R1: Oid = Oid::new_unwrap("1.3.132.0.34");
const ID_SIGNED_DATA: Oid = Oid::new_unwrap("1.2.840.113549.1.7.2");
const ID_CT_TSTINFO: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.1.4");
const ATTR_CONTENT_TYPE: Oid = Oid::new_unwrap("1.2.840.113549.1.9.3");
const ATTR_MESSAGE_DIGEST: Oid = Oid::new_unwrap("1.2.840.113549.1.9.4");
const ATTR_SIGNING_CERT: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.2.12");
const ATTR_SIGNING_CERT_V2: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.2.47");
const EXT_EKU: Oid = Oid::new_unwrap("2.5.29.37");
const EXT_SKI: Oid = Oid::new_unwrap("2.5.29.14");
const EXT_BASIC_CONSTRAINTS: Oid = Oid::new_unwrap("2.5.29.19");
const KP_TIME_STAMPING: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.3.8");

/// Pinned anchors: service id, PEM, SHA-256 of the DER certificate (D-015).
const PINNED: &[(&str, &str, &str)] = &[
    (
        "freetsa",
        include_str!("../certs/freetsa-root.pem"),
        "a6379e7cecc05faa3cbf076013d745e327bbbaa38c0b9af22469d4701d18aabc",
    ),
    (
        "digicert",
        include_str!("../certs/digicert-root-g4.pem"),
        "552f7bdcf1a7af9e6ce672017f4f12abf77240c78e761ac203d1d9d20ac89988",
    ),
    (
        "sectigo",
        include_str!("../certs/sectigo-usertrust-rsa.pem"),
        "e793c9b02fd8aa13e21c31228accb08119643b749c898964b1746d46c3d4cbd2",
    ),
];

/// Known RFC 3161 services (06 §4.2).
pub const SERVICES: &[(&str, &str)] = &[
    ("digicert", "http://timestamp.digicert.com"),
    ("freetsa", "https://freetsa.org/tsr"),
    ("sectigo", "http://timestamp.sectigo.com"),
];

/// Why a time stamp does not hold.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TsaError {
    /// Bytes are not the expected structure.
    #[error("malformed: {0}")]
    Malformed(String),
    /// The TSA refused the request.
    #[error("rejected by the TSA (status {0})")]
    Rejected(u8),
    /// A check failed.
    #[error("{0}")]
    Invalid(String),
    /// Algorithm not supported (06 §4.4 point 4).
    #[error("unsupported algorithm {0}")]
    Unsupported(String),
}

fn bad(s: impl Into<String>) -> TsaError {
    TsaError::Invalid(s.into())
}

fn malformed(e: impl std::fmt::Display) -> TsaError {
    TsaError::Malformed(e.to_string())
}

/// A trust anchor and the service it belongs to.
#[derive(Debug, Clone)]
pub struct Anchor {
    /// Service id (`freetsa`, `digicert`, `sectigo`, or `custom`).
    pub service: String,
    /// Root certificate.
    pub cert: Certificate,
}

/// The pinned anchors shipped with the program. A PEM whose fingerprint does not match its pin is
/// left out (a test makes sure that never happens).
#[must_use]
pub fn pinned_anchors() -> Vec<Anchor> {
    PINNED
        .iter()
        .filter_map(|(service, pem, pin)| {
            let cert = Certificate::from_pem(pem.as_bytes()).ok()?;
            let der = cert.to_der().ok()?;
            (hex::encode(Sha256::digest(&der)) == *pin).then(|| Anchor {
                service: (*service).to_string(),
                cert,
            })
        })
        .collect()
}

/// Extra anchors from a PEM file (`cortex-verify --ca`, own service in Settings).
pub fn anchors_from_pem(pem: &str, service: &str) -> Result<Vec<Anchor>, TsaError> {
    let certs = Certificate::load_pem_chain(pem.as_bytes()).map_err(malformed)?;
    Ok(certs
        .into_iter()
        .map(|cert| Anchor {
            service: service.to_string(),
            cert,
        })
        .collect())
}

/// Minimal positive DER INTEGER bytes for a nonce.
#[must_use]
pub fn nonce_bytes(n: u64) -> Vec<u8> {
    let mut b = n.to_be_bytes().to_vec();
    while b.len() > 1 && b[0] == 0 && b[1] & 0x80 == 0 {
        b.remove(0);
    }
    if b[0] & 0x80 != 0 {
        b.insert(0, 0);
    }
    b
}

/// DER `TimeStampReq` for a SHA-256 digest with `certReq = TRUE` (TV-8 when `nonce` is `None`).
pub fn build_request(digest: &[u8; 32], nonce: Option<u64>) -> Result<Vec<u8>, TsaError> {
    let req = TimeStampReq {
        version: TspVersion::V1,
        message_imprint: MessageImprint {
            hash_algorithm: AlgorithmIdentifier {
                oid: ID_SHA256,
                parameters: Some(Any::null()),
            },
            hashed_message: OctetString::new(digest.to_vec()).map_err(malformed)?,
        },
        req_policy: None,
        nonce: match nonce {
            Some(n) => Some(Int::new(&nonce_bytes(n)).map_err(malformed)?),
            None => None,
        },
        cert_req: true,
        extensions: None,
    };
    req.to_der().map_err(malformed)
}

/// What a valid stamp asserts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TsaVerification {
    /// `genTime`, seconds since the epoch.
    pub gen_time: i64,
    /// `genTime` as RFC 3339 UTC.
    pub gen_time_rfc3339: String,
    /// TSA serial number, hex.
    pub serial: String,
    /// Policy OID.
    pub policy: String,
    /// Signer subject.
    pub signer: String,
    /// Anchor service the chain ends in.
    pub anchor_service: String,
    /// Signer and intermediates, PEM (for `tsa-<id>-chain.pem`).
    pub chain_pem: String,
}

/// Extract the token from a `TimeStampResp` (point 1).
pub fn token_from_response(resp_der: &[u8]) -> Result<Vec<u8>, TsaError> {
    let resp = TimeStampResp::from_der(resp_der).map_err(malformed)?;
    let status = resp.status.status as u8;
    if status > 1 {
        return Err(TsaError::Rejected(status));
    }
    let tok = resp
        .time_stamp_token
        .ok_or_else(|| bad("response carries no token"))?;
    tok.to_der().map_err(malformed)
}

/// Check a complete `TimeStampResp` (06 §4.4 points 1–7). `nonce` is checked when given (at
/// request time); a later verifier passes `None`.
pub fn verify_response(
    resp_der: &[u8],
    digest: &[u8; 32],
    nonce: Option<u64>,
    anchors: &[Anchor],
) -> Result<TsaVerification, TsaError> {
    let token = token_from_response(resp_der)?;
    verify_token(&token, digest, nonce, anchors)
}

fn digest_for(oid: &Oid, data: &[u8]) -> Result<Vec<u8>, TsaError> {
    Ok(match *oid {
        x if x == ID_SHA1 => sha1::Sha1::digest(data).to_vec(),
        x if x == ID_SHA256 => Sha256::digest(data).to_vec(),
        x if x == ID_SHA384 => Sha384::digest(data).to_vec(),
        x if x == ID_SHA512 => Sha512::digest(data).to_vec(),
        x => return Err(TsaError::Unsupported(format!("digest {x}"))),
    })
}

enum SigAlg {
    Pkcs1(Oid),
    Pss(Oid, usize),
    Ecdsa(Oid),
}

fn pss_params(params: Option<&Any>) -> Result<(Oid, usize), TsaError> {
    // RSASSA-PSS-params ::= SEQUENCE { [0] hashAlgorithm DEFAULT sha1, [1] maskGen, [2] saltLength DEFAULT 20, [3] trailer }
    let (mut hash, mut salt) = (ID_SHA1, 20usize);
    if let Some(p) = params {
        let items: Vec<Any> = p.decode_as().map_err(malformed)?;
        for it in items {
            match it.tag() {
                Tag::ContextSpecific { number, .. } if number.value() == 0 => {
                    let alg: AlgorithmIdentifierOwned = Any::from_der(it.value())
                        .and_then(|a| a.decode_as())
                        .map_err(malformed)?;
                    hash = alg.oid;
                }
                Tag::ContextSpecific { number, .. } if number.value() == 2 => {
                    let n: u32 = Any::from_der(it.value())
                        .and_then(|a| a.decode_as())
                        .map_err(malformed)?;
                    salt = n as usize;
                }
                _ => {}
            }
        }
    }
    Ok((hash, salt))
}

fn sig_alg(
    alg: &AlgorithmIdentifierOwned,
    digest_fallback: Option<&Oid>,
) -> Result<SigAlg, TsaError> {
    let fb = || {
        digest_fallback
            .copied()
            .ok_or_else(|| TsaError::Unsupported("signature without digest".into()))
    };
    Ok(match alg.oid {
        x if x == SHA256_RSA => SigAlg::Pkcs1(ID_SHA256),
        x if x == SHA384_RSA => SigAlg::Pkcs1(ID_SHA384),
        x if x == SHA512_RSA => SigAlg::Pkcs1(ID_SHA512),
        x if x == RSA_ENCRYPTION => SigAlg::Pkcs1(fb()?),
        x if x == RSA_PSS => {
            let (h, s) = pss_params(alg.parameters.as_ref())?;
            SigAlg::Pss(h, s)
        }
        x if x == ECDSA_SHA256 => SigAlg::Ecdsa(ID_SHA256),
        x if x == ECDSA_SHA384 => SigAlg::Ecdsa(ID_SHA384),
        x if x == ECDSA_SHA512 => SigAlg::Ecdsa(ID_SHA512),
        x if x == EC_PUBLIC_KEY => SigAlg::Ecdsa(fb()?),
        x => return Err(TsaError::Unsupported(format!("signature {x}"))),
    })
}

fn verify_sig(
    spki: &SubjectPublicKeyInfoOwned,
    alg: &SigAlg,
    msg: &[u8],
    sig: &[u8],
) -> Result<(), TsaError> {
    let key_bytes = spki.subject_public_key.raw_bytes();
    match alg {
        SigAlg::Pkcs1(d) | SigAlg::Pss(d, _) => {
            use rsa::pkcs1::DecodeRsaPublicKey;
            if spki.algorithm.oid != RSA_ENCRYPTION && spki.algorithm.oid != RSA_PSS {
                return Err(bad("RSA signature with a non-RSA key"));
            }
            let key = rsa::RsaPublicKey::from_pkcs1_der(key_bytes).map_err(malformed)?;
            let digest = digest_for(d, msg)?;
            let ok = match (alg, *d) {
                (SigAlg::Pkcs1(_), x) if x == ID_SHA256 => {
                    key.verify(rsa::Pkcs1v15Sign::new::<Sha256>(), &digest, sig)
                }
                (SigAlg::Pkcs1(_), x) if x == ID_SHA384 => {
                    key.verify(rsa::Pkcs1v15Sign::new::<Sha384>(), &digest, sig)
                }
                (SigAlg::Pkcs1(_), x) if x == ID_SHA512 => {
                    key.verify(rsa::Pkcs1v15Sign::new::<Sha512>(), &digest, sig)
                }
                (SigAlg::Pss(_, s), x) if x == ID_SHA256 => {
                    key.verify(rsa::Pss::new_with_salt::<Sha256>(*s), &digest, sig)
                }
                (SigAlg::Pss(_, s), x) if x == ID_SHA384 => {
                    key.verify(rsa::Pss::new_with_salt::<Sha384>(*s), &digest, sig)
                }
                (SigAlg::Pss(_, s), x) if x == ID_SHA512 => {
                    key.verify(rsa::Pss::new_with_salt::<Sha512>(*s), &digest, sig)
                }
                _ => return Err(TsaError::Unsupported(format!("RSA with digest {d}"))),
            };
            ok.map_err(|_| bad("RSA signature does not verify"))
        }
        SigAlg::Ecdsa(d) => {
            use p256::ecdsa::signature::hazmat::PrehashVerifier;
            if spki.algorithm.oid != EC_PUBLIC_KEY {
                return Err(bad("ECDSA signature with a non-EC key"));
            }
            let digest = digest_for(d, msg)?;
            let curve: Oid = spki
                .algorithm
                .parameters
                .as_ref()
                .ok_or_else(|| bad("EC key without curve"))?
                .decode_as()
                .map_err(malformed)?;
            if curve == SECP256R1 {
                let vk =
                    p256::ecdsa::VerifyingKey::from_sec1_bytes(key_bytes).map_err(malformed)?;
                let s = p256::ecdsa::Signature::from_der(sig).map_err(malformed)?;
                vk.verify_prehash(&digest, &s)
                    .map_err(|_| bad("ECDSA P-256 signature does not verify"))
            } else if curve == SECP384R1 {
                let vk =
                    p384::ecdsa::VerifyingKey::from_sec1_bytes(key_bytes).map_err(malformed)?;
                let s = p384::ecdsa::Signature::from_der(sig).map_err(malformed)?;
                vk.verify_prehash(&digest, &s)
                    .map_err(|_| bad("ECDSA P-384 signature does not verify"))
            } else {
                Err(TsaError::Unsupported(format!("curve {curve}")))
            }
        }
    }
}

fn cert_signed_by(cert: &Certificate, issuer: &Certificate) -> bool {
    let Ok(tbs) = cert.tbs_certificate.to_der() else {
        return false;
    };
    let Ok(alg) = sig_alg(&cert.signature_algorithm, None) else {
        return false;
    };
    verify_sig(
        &issuer.tbs_certificate.subject_public_key_info,
        &alg,
        &tbs,
        cert.signature.raw_bytes(),
    )
    .is_ok()
}

fn valid_at(cert: &Certificate, unix: u64) -> bool {
    let v = &cert.tbs_certificate.validity;
    v.not_before.to_unix_duration().as_secs() <= unix
        && unix <= v.not_after.to_unix_duration().as_secs()
}

fn ext<'a>(cert: &'a Certificate, oid: &Oid) -> Option<(&'a [u8], bool)> {
    cert.tbs_certificate
        .extensions
        .as_ref()?
        .iter()
        .find(|e| &e.extn_id == oid)
        .map(|e| (e.extn_value.as_bytes(), e.critical))
}

/// 06 §4.4 point 6: EKU present, critical, and only `id-kp-timeStamping`.
pub fn check_tsa_eku(cert: &Certificate) -> Result<(), TsaError> {
    let (bytes, critical) =
        ext(cert, &EXT_EKU).ok_or_else(|| bad("signer certificate has no extended key usage"))?;
    if !critical {
        return Err(bad("time-stamping key usage is not marked critical"));
    }
    let eku = ExtendedKeyUsage::from_der(bytes).map_err(malformed)?;
    if eku.0 != [KP_TIME_STAMPING] {
        return Err(bad(
            "signer certificate may be used for more than time stamping",
        ));
    }
    Ok(())
}

fn is_ca(cert: &Certificate) -> bool {
    ext(cert, &EXT_BASIC_CONSTRAINTS)
        .and_then(|(b, _)| BasicConstraints::from_der(b).ok())
        .is_some_and(|bc| bc.ca)
}

fn matches_sid(cert: &Certificate, sid: &SignerIdentifier) -> bool {
    match sid {
        SignerIdentifier::IssuerAndSerialNumber(ias) => {
            cert.tbs_certificate.issuer == ias.issuer
                && cert.tbs_certificate.serial_number == ias.serial_number
        }
        SignerIdentifier::SubjectKeyIdentifier(ski) => ext(cert, &EXT_SKI)
            .and_then(|(b, _)| OctetString::from_der(b).ok())
            .is_some_and(|o| o.as_bytes() == ski.0.as_bytes()),
    }
}

fn signed_attr<'a>(si: &'a SignerInfo, oid: &Oid) -> Option<&'a Any> {
    si.signed_attrs
        .as_ref()?
        .iter()
        .find(|a| &a.oid == oid)?
        .values
        .iter()
        .next()
}

/// Point 5: `ESSCertID` / `ESSCertIDv2` of the first certificate must hash to the signer certificate.
fn check_signing_cert(si: &SignerInfo, signer: &Certificate) -> Result<(), TsaError> {
    let der = signer.to_der().map_err(malformed)?;
    let first = |attr: &Any| -> Result<Vec<Any>, TsaError> {
        let outer: Vec<Any> = attr.decode_as().map_err(malformed)?;
        let certs: Vec<Any> = outer
            .first()
            .ok_or_else(|| bad("empty signing certificate"))?
            .decode_as()
            .map_err(malformed)?;
        certs
            .first()
            .ok_or_else(|| bad("empty signing certificate"))?
            .decode_as()
            .map_err(malformed)
    };
    if let Some(a) = signed_attr(si, &ATTR_SIGNING_CERT_V2) {
        let id = first(a)?;
        let (alg, hash) = match id.first().map(Tagged::tag) {
            Some(Tag::Sequence) => {
                let alg: AlgorithmIdentifierOwned = id[0].decode_as().map_err(malformed)?;
                (
                    alg.oid,
                    id.get(1).ok_or_else(|| bad("ESSCertIDv2 without hash"))?,
                )
            }
            _ => (
                ID_SHA256,
                id.first().ok_or_else(|| bad("ESSCertIDv2 without hash"))?,
            ),
        };
        let h: OctetString = hash.decode_as().map_err(malformed)?;
        if h.as_bytes() != digest_for(&alg, &der)?.as_slice() {
            return Err(bad(
                "signingCertificateV2 does not match the signer certificate",
            ));
        }
        return Ok(());
    }
    if let Some(a) = signed_attr(si, &ATTR_SIGNING_CERT) {
        let id = first(a)?;
        let h: OctetString = id
            .first()
            .ok_or_else(|| bad("ESSCertID without hash"))?
            .decode_as()
            .map_err(malformed)?;
        if h.as_bytes() != sha1::Sha1::digest(&der).as_slice() {
            return Err(bad(
                "signingCertificate does not match the signer certificate",
            ));
        }
        return Ok(());
    }
    Err(bad("token has no signingCertificate attribute"))
}

fn rfc3339(unix: i64) -> String {
    jiff::Timestamp::from_second(unix).map_or_else(|_| unix.to_string(), |t| t.to_string())
}

/// Check a `TimeStampToken` (`ContentInfo`) for a SHA-256 `digest` (points 2–7).
#[allow(
    clippy::too_many_lines,
    reason = "the checks follow 06 §4.4 point by point"
)]
pub fn verify_token(
    token_der: &[u8],
    digest: &[u8; 32],
    nonce: Option<u64>,
    anchors: &[Anchor],
) -> Result<TsaVerification, TsaError> {
    let ci = ContentInfo::from_der(token_der).map_err(malformed)?;
    if ci.content_type != ID_SIGNED_DATA {
        return Err(bad("token is not SignedData"));
    }
    let sd: SignedData = ci.content.decode_as().map_err(malformed)?;
    if sd.encap_content_info.econtent_type != ID_CT_TSTINFO {
        return Err(bad("token does not carry a TSTInfo"));
    }
    let econtent = sd
        .encap_content_info
        .econtent
        .as_ref()
        .ok_or_else(|| bad("token has no content"))?;
    let tst_der = econtent
        .decode_as::<OctetString>()
        .map_err(malformed)?
        .as_bytes()
        .to_vec();
    let tst = TstInfo::from_der(&tst_der).map_err(malformed)?;

    // 3. version, imprint, nonce
    if tst.version != TspVersion::V1 {
        return Err(bad("TSTInfo version is not 1"));
    }
    if tst.message_imprint.hash_algorithm.oid != ID_SHA256 {
        return Err(bad("imprint is not SHA-256"));
    }
    if tst.message_imprint.hashed_message.as_bytes() != digest {
        return Err(bad("the stamp is for a different value"));
    }
    if let Some(n) = nonce {
        let got = tst.nonce.as_ref().map(|i| i.as_bytes().to_vec());
        if got.as_deref() != Some(nonce_bytes(n).as_slice()) {
            return Err(bad("nonce does not match the request"));
        }
    }

    // 4. exactly one signer, signed attributes, signature
    let mut sis = sd.signer_infos.0.iter();
    let si = sis.next().ok_or_else(|| bad("token has no signer"))?;
    if sis.next().is_some() {
        return Err(bad("token has more than one signer"));
    }
    let attrs = si
        .signed_attrs
        .as_ref()
        .ok_or_else(|| bad("signer has no signed attributes"))?;
    let ct: Oid = signed_attr(si, &ATTR_CONTENT_TYPE)
        .ok_or_else(|| bad("no contentType attribute"))?
        .decode_as()
        .map_err(malformed)?;
    if ct != ID_CT_TSTINFO {
        return Err(bad("signed contentType is not TSTInfo"));
    }
    let md: OctetString = signed_attr(si, &ATTR_MESSAGE_DIGEST)
        .ok_or_else(|| bad("no messageDigest attribute"))?
        .decode_as()
        .map_err(malformed)?;
    if md.as_bytes() != digest_for(&si.digest_alg.oid, &tst_der)?.as_slice() {
        return Err(bad("messageDigest does not match the TSTInfo"));
    }
    let certs: Vec<Certificate> = sd
        .certificates
        .as_ref()
        .map(|cs| {
            cs.0.iter()
                .filter_map(|c| match c {
                    CertificateChoices::Certificate(c) => Some(c.clone()),
                    CertificateChoices::Other(_) => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let signer = certs
        .iter()
        .find(|c| matches_sid(c, &si.sid))
        .ok_or_else(|| bad("signer certificate is not in the token"))?
        .clone();
    let attrs_der = attrs.to_der().map_err(malformed)?;
    let alg = sig_alg(&si.signature_algorithm, Some(&si.digest_alg.oid))?;
    verify_sig(
        &signer.tbs_certificate.subject_public_key_info,
        &alg,
        &attrs_der,
        si.signature.as_bytes(),
    )
    .map_err(|e| bad(format!("signature over the token: {e}")))?;

    // 5. signingCertificate
    check_signing_cert(si, &signer)?;

    // 6. EKU + validity at genTime
    let gen = tst.gen_time.to_unix_duration().as_secs();
    check_tsa_eku(&signer)?;

    // 7. path to a pinned anchor at genTime; anchors from the token are never trusted
    let mut chain_pem = String::new();
    let mut current = signer.clone();
    let mut depth = 0;
    let anchor_service = loop {
        if !valid_at(&current, gen) {
            return Err(bad(format!(
                "certificate {} not valid at genTime",
                current.tbs_certificate.subject
            )));
        }
        if let Ok(pem) = der::EncodePem::to_pem(&current, der::pem::LineEnding::LF) {
            chain_pem.push_str(&pem);
        }
        if let Some(a) = anchors.iter().find(|a| {
            a.cert.tbs_certificate.subject == current.tbs_certificate.issuer
                && cert_signed_by(&current, &a.cert)
        }) {
            if !valid_at(&a.cert, gen) {
                return Err(bad("trust anchor not valid at genTime"));
            }
            break a.service.clone();
        }
        depth += 1;
        if depth > 5 {
            return Err(bad("certificate chain too long"));
        }
        let issuer = certs
            .iter()
            .find(|c| {
                c.tbs_certificate.subject == current.tbs_certificate.issuer
                    && *c != &current
                    && cert_signed_by(&current, c)
            })
            .ok_or_else(|| {
                bad(format!(
                    "no path to a trusted anchor from {}",
                    current.tbs_certificate.issuer
                ))
            })?;
        if !is_ca(issuer) {
            return Err(bad("issuer in the chain is not a CA"));
        }
        current = issuer.clone();
    };

    let gen_i = i64::try_from(gen).unwrap_or(i64::MAX);
    Ok(TsaVerification {
        gen_time: gen_i,
        gen_time_rfc3339: rfc3339(gen_i),
        serial: hex::encode(tst.serial_number.as_bytes()),
        policy: tst.policy.to_string(),
        signer: signer.tbs_certificate.subject.to_string(),
        anchor_service,
        chain_pem,
    })
}
