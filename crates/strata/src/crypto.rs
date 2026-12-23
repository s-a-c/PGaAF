#![forbid(unsafe_code)]

use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload, rand_core::RngCore};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use pgaaf_core_axioms::{AppInstanceId, TenantId, Uuid};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::env;
use std::fmt;
use zeroize::Zeroizing;

/// Environment variable holding a 64-hex-character (32-byte) master KEK (`ADR-067`).
pub const PGAAF_TENANT_KEK_HEX_ENV: &str = "PGAAF_TENANT_KEK_HEX";

const ENVELOPE_VERSION: &str = "v1";
const NONCE_LEN: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    InvalidKeyMaterial(String),
    InvalidEnvelope(String),
    EncryptFailed,
    DecryptFailed,
    KeyIdMismatch { expected: String, actual: String },
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKeyMaterial(msg) => write!(f, "invalid key material: {msg}"),
            Self::InvalidEnvelope(msg) => write!(f, "invalid encrypted envelope: {msg}"),
            Self::EncryptFailed => write!(f, "AEAD encryption failed"),
            Self::DecryptFailed => write!(f, "AEAD decryption failed"),
            Self::KeyIdMismatch { expected, actual } => {
                write!(f, "envelope kid mismatch: expected {expected}, got {actual}")
            }
        }
    }
}

impl std::error::Error for CryptoError {}

/// External master Key Encryption Key (KEK) held strictly outside PostgreSQL 19 inside
/// `Zeroizing<[u8; 32]>` memory (`ADR-067`).
#[derive(Clone)]
pub struct MasterKek {
    version: i16,
    bytes: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for MasterKek {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MasterKek")
            .field("version", &self.version)
            .field("bytes", &"<redacted>")
            .finish()
    }
}

impl MasterKek {
    pub fn from_bytes(version: i16, raw: [u8; 32]) -> Result<Self, CryptoError> {
        if version < 1 {
            return Err(CryptoError::InvalidKeyMaterial(
                "kek_version must be >= 1".to_string(),
            ));
        }
        Ok(Self {
            version,
            bytes: Zeroizing::new(raw),
        })
    }

    pub fn from_hex(version: i16, hex_str: &str) -> Result<Self, CryptoError> {
        let trimmed = hex_str.trim();
        if trimmed.len() != 64 {
            return Err(CryptoError::InvalidKeyMaterial(format!(
                "expected 64 hex chars for 32-byte KEK, got {}",
                trimmed.len()
            )));
        }
        let mut raw = Zeroizing::new([0u8; 32]);
        for (idx, chunk) in trimmed.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let hi = decode_hex_nibble(chunk[0])?;
            let lo = decode_hex_nibble(chunk[1])?;
            raw[idx] = (hi << 4) | lo;
        }
        Self::from_bytes(version, *raw)
    }

    /// Loads `MasterKek` from `PGAAF_TENANT_KEK_HEX` if set; returns `Ok(None)` when unset.
    pub fn from_env() -> Result<Option<Self>, CryptoError> {
        match env::var(PGAAF_TENANT_KEK_HEX_ENV) {
            Ok(val) if !val.trim().is_empty() => Self::from_hex(1, &val).map(Some),
            _ => Ok(None),
        }
    }

    pub const fn version(&self) -> i16 {
        self.version
    }

    /// Derives a tenant-scoped wrapping key via HKDF-SHA256.
    fn derive_tenant_wrapping_key(
        &self,
        tenant_id: TenantId,
    ) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
        let hk = Hkdf::<Sha256>::new(Some(b"pgaaf-v3-tenant-kek-salt"), self.bytes.as_ref());
        let mut info = Vec::with_capacity(48);
        info.extend_from_slice(b"pgaaf:v1:tenant-kek:");
        info.extend_from_slice(tenant_id.0.as_bytes());
        info.extend_from_slice(&self.version.to_be_bytes());
        let mut out = Zeroizing::new([0u8; 32]);
        hk.expand(&info, out.as_mut())
            .map_err(|_| CryptoError::InvalidKeyMaterial("hkdf expand failed".to_string()))?;
        Ok(out)
    }
}

/// Per-tenant 256-bit Data Encryption Key (DEK) held in zeroizing memory (`ADR-067`).
#[derive(Clone)]
pub struct TenantDek {
    kid: Uuid,
    bytes: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for TenantDek {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TenantDek")
            .field("kid", &self.kid)
            .field("bytes", &"<redacted>")
            .finish()
    }
}

impl TenantDek {
    /// Generates a fresh random 256-bit tenant DEK with a UUIDv7 `kid`.
    pub fn generate() -> Self {
        let mut raw = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(raw.as_mut());
        Self {
            kid: Uuid::now_v7(),
            bytes: raw,
        }
    }

    pub const fn kid(&self) -> Uuid {
        self.kid
    }

    /// SHA-256 hex digest of the DEK material for verifiable `OffboardingCertificate` proofs.
    pub fn digest_sha256_hex(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.bytes.as_ref());
        format!("{:x}", hasher.finalize())
    }

    /// Wraps this DEK with the tenant-derived KEK using AES-256-GCM.
    /// Output format: `12-byte nonce || ciphertext || 16-byte tag`.
    pub fn wrap(&self, kek: &MasterKek, tenant_id: TenantId) -> Result<Vec<u8>, CryptoError> {
        let wrapping_key = kek.derive_tenant_wrapping_key(tenant_id)?;
        let cipher = Aes256Gcm::new_from_slice(wrapping_key.as_ref())
            .map_err(|_| CryptoError::EncryptFailed)?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let aad = format!("pgaaf:v1:dek:{}:{}:{}", tenant_id.0, self.kid, kek.version());
        let ct = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: self.bytes.as_ref(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| CryptoError::EncryptFailed)?;
        let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ct);
        Ok(out)
    }

    /// Unwraps a stored `runtime.tenant_keys.wrapped_dek` blob back into a `Zeroizing` `TenantDek`.
    pub fn unwrap(
        wrapped: &[u8],
        kek: &MasterKek,
        tenant_id: TenantId,
        kid: Uuid,
    ) -> Result<Self, CryptoError> {
        if wrapped.len() <= NONCE_LEN {
            return Err(CryptoError::DecryptFailed);
        }
        let (nonce_bytes, ct) = wrapped.split_at(NONCE_LEN);
        let wrapping_key = kek.derive_tenant_wrapping_key(tenant_id)?;
        let cipher = Aes256Gcm::new_from_slice(wrapping_key.as_ref())
            .map_err(|_| CryptoError::DecryptFailed)?;
        let nonce = Nonce::from_slice(nonce_bytes);
        let aad = format!("pgaaf:v1:dek:{}:{}:{}", tenant_id.0, kid, kek.version());
        let pt = Zeroizing::new(
            cipher
                .decrypt(
                    nonce,
                    Payload {
                        msg: ct,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| CryptoError::DecryptFailed)?,
        );
        let raw: [u8; 32] = pt
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::DecryptFailed)?;
        Ok(Self {
            kid,
            bytes: Zeroizing::new(raw),
        })
    }
}

/// Authenticated Additional Data (AAD) binding every encrypted fact field to its exact
/// `(tenant_id, app_instance_id, fact_table, kid)` context (`ADR-067`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnvelopeAad<'a> {
    pub tenant_id: TenantId,
    pub app_instance_id: AppInstanceId,
    pub fact_table: &'a str,
    pub kid: Uuid,
}

impl EnvelopeAad<'_> {
    pub fn to_bytes(&self) -> Vec<u8> {
        format!(
            "pgaaf:v1:fact:{}:{}:{}:{}",
            self.tenant_id.0, self.app_instance_id.0, self.fact_table, self.kid
        )
        .into_bytes()
    }
}

/// Decoded result of reading a field from an `A3` Fact Ledger payload (`ADR-067`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodedField {
    Plaintext(Value),
    RedactedPii { kid: String, reason: String },
}

/// Returns `true` when `value` is a typed PGaAF `v1` crypto-shredding JSON envelope.
pub fn is_encrypted_envelope(value: &Value) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.get("_enc").and_then(Value::as_str) == Some(ENVELOPE_VERSION))
}

/// Encrypts a JSON value into a `no_null_jsonb_object`-compliant typed envelope:
/// `{"_enc":"v1","kid":"<uuid>","nonce":"<b64url>","ct":"<b64url>"}`.
pub fn encrypt_field(
    dek: &TenantDek,
    aad: &EnvelopeAad<'_>,
    plaintext: &Value,
) -> Result<Value, CryptoError> {
    if dek.kid() != aad.kid {
        return Err(CryptoError::KeyIdMismatch {
            expected: aad.kid.to_string(),
            actual: dek.kid().to_string(),
        });
    }
    let pt_bytes =
        serde_json::to_vec(plaintext).map_err(|_| CryptoError::EncryptFailed)?;
    let cipher =
        Aes256Gcm::new_from_slice(dek.bytes.as_ref()).map_err(|_| CryptoError::EncryptFailed)?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let aad_bytes = aad.to_bytes();
    let ct = cipher
        .encrypt(
            nonce,
            Payload {
                msg: &pt_bytes,
                aad: &aad_bytes,
            },
        )
        .map_err(|_| CryptoError::EncryptFailed)?;

    Ok(json!({
        "_enc": ENVELOPE_VERSION,
        "kid": dek.kid().to_string(),
        "nonce": URL_SAFE_NO_PAD.encode(nonce_bytes),
        "ct": URL_SAFE_NO_PAD.encode(ct),
    }))
}

/// Decrypts a single field from an `A3` Fact Ledger payload.
///
/// - Non-envelope values pass through as [`DecodedField::Plaintext`].
/// - Envelope values with `dek == None` (shredded tenant key) decode deterministically as
///   [`DecodedField::RedactedPii`].
/// - Envelope values with an active `dek` verify AAD + GCM tag and return plaintext JSON.
pub fn decrypt_field(
    dek: Option<&TenantDek>,
    aad: &EnvelopeAad<'_>,
    value: &Value,
) -> Result<DecodedField, CryptoError> {
    let Some(obj) = value.as_object() else {
        return Ok(DecodedField::Plaintext(value.clone()));
    };
    if obj.get("_enc").and_then(Value::as_str) != Some(ENVELOPE_VERSION) {
        return Ok(DecodedField::Plaintext(value.clone()));
    }
    let kid_str = obj
        .get("kid")
        .and_then(Value::as_str)
        .ok_or_else(|| CryptoError::InvalidEnvelope("missing kid".to_string()))?;

    let Some(active_dek) = dek else {
        return Ok(DecodedField::RedactedPii {
            kid: kid_str.to_string(),
            reason: "tenant_key_shredded".to_string(),
        });
    };

    let kid_uuid = Uuid::parse_str(kid_str)
        .map_err(|e| CryptoError::InvalidEnvelope(format!("invalid kid uuid: {e}")))?;
    if active_dek.kid() != kid_uuid {
        return Err(CryptoError::KeyIdMismatch {
            expected: kid_str.to_string(),
            actual: active_dek.kid().to_string(),
        });
    }

    let nonce_b64 = obj
        .get("nonce")
        .and_then(Value::as_str)
        .ok_or_else(|| CryptoError::InvalidEnvelope("missing nonce".to_string()))?;
    let ct_b64 = obj
        .get("ct")
        .and_then(Value::as_str)
        .ok_or_else(|| CryptoError::InvalidEnvelope("missing ct".to_string()))?;

    let nonce_bytes = URL_SAFE_NO_PAD
        .decode(nonce_b64)
        .map_err(|_| CryptoError::InvalidEnvelope("invalid nonce base64url".to_string()))?;
    if nonce_bytes.len() != NONCE_LEN {
        return Err(CryptoError::InvalidEnvelope("invalid nonce length".to_string()));
    }
    let ct_bytes = URL_SAFE_NO_PAD
        .decode(ct_b64)
        .map_err(|_| CryptoError::InvalidEnvelope("invalid ct base64url".to_string()))?;

    let cipher =
        Aes256Gcm::new_from_slice(active_dek.bytes.as_ref()).map_err(|_| CryptoError::DecryptFailed)?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let aad_bytes = EnvelopeAad {
        tenant_id: aad.tenant_id,
        app_instance_id: aad.app_instance_id,
        fact_table: aad.fact_table,
        kid: kid_uuid,
    }
    .to_bytes();
    let pt = cipher
        .decrypt(
            nonce,
            Payload {
                msg: &ct_bytes,
                aad: &aad_bytes,
            },
        )
        .map_err(|_| CryptoError::DecryptFailed)?;
    let decoded: Value =
        serde_json::from_slice(&pt).map_err(|_| CryptoError::DecryptFailed)?;
    Ok(DecodedField::Plaintext(decoded))
}

/// Wraps the specified top-level PII keys in a JSON object payload using AES-256-GCM envelopes.
pub fn wrap_pii_fields_in_payload(
    dek: &TenantDek,
    aad: &EnvelopeAad<'_>,
    payload: &Value,
    pii_keys: &[&str],
) -> Result<Value, CryptoError> {
    let Some(obj) = payload.as_object() else {
        return Err(CryptoError::InvalidEnvelope(
            "fact payload must be a JSON object".to_string(),
        ));
    };
    let mut out = Map::with_capacity(obj.len());
    for (k, v) in obj {
        if pii_keys.contains(&k.as_str()) {
            out.insert(k.clone(), encrypt_field(dek, aad, v)?);
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(out))
}

/// Decodes every top-level field in an `A3` Fact Ledger JSON payload into typed [`DecodedField`]s.
pub fn decode_payload_fields(
    dek: Option<&TenantDek>,
    aad: &EnvelopeAad<'_>,
    payload: &Value,
) -> Result<std::collections::BTreeMap<String, DecodedField>, CryptoError> {
    let Some(obj) = payload.as_object() else {
        return Err(CryptoError::InvalidEnvelope(
            "fact payload must be a JSON object".to_string(),
        ));
    };
    let mut decoded = std::collections::BTreeMap::new();
    for (k, v) in obj {
        decoded.insert(k.clone(), decrypt_field(dek, aad, v)?);
    }
    Ok(decoded)
}

/// Unwraps encrypted PII fields in a JSON payload, substituting shredded fields with a structured
/// `RedactedPii` tombstone object (`{"_redacted":"RedactedPii","kid":...,"reason":...}`).
pub fn unwrap_pii_fields_in_payload(
    dek: Option<&TenantDek>,
    aad: &EnvelopeAad<'_>,
    payload: &Value,
) -> Result<Value, CryptoError> {
    let fields = decode_payload_fields(dek, aad, payload)?;
    let mut out = Map::with_capacity(fields.len());
    for (k, v) in fields {
        match v {
            DecodedField::Plaintext(pt) => {
                out.insert(k, pt);
            }
            DecodedField::RedactedPii { kid, reason } => {
                out.insert(
                    k,
                    json!({
                        "_redacted": "RedactedPii",
                        "kid": kid,
                        "reason": reason,
                    }),
                );
            }
        }
    }
    Ok(Value::Object(out))
}

fn decode_hex_nibble(b: u8) -> Result<u8, CryptoError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(CryptoError::InvalidKeyMaterial(
            "non-hex character in KEK".to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgaaf_core_axioms::validate_jsonb_payload;

    #[test]
    fn dek_wrap_unwrap_and_field_envelope_round_trip() {
        let kek = MasterKek::from_hex(
            1,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .expect("valid kek");
        let tenant = TenantId(Uuid::now_v7());
        let instance = AppInstanceId(Uuid::now_v7());
        let dek = TenantDek::generate();
        let wrapped = dek.wrap(&kek, tenant).expect("wrap dek");
        let unwrapped = TenantDek::unwrap(&wrapped, &kek, tenant, dek.kid()).expect("unwrap dek");
        assert_eq!(dek.digest_sha256_hex(), unwrapped.digest_sha256_hex());

        let aad = EnvelopeAad {
            tenant_id: tenant,
            app_instance_id: instance,
            fact_table: "desk.work_item_fact",
            kid: dek.kid(),
        };
        let payload = json!({
            "title": "Confidential customer PII",
            "priority": 1,
            "actor": Uuid::now_v7()
        });
        let encrypted = wrap_pii_fields_in_payload(&unwrapped, &aad, &payload, &["title"])
            .expect("wrap pii");
        assert!(is_encrypted_envelope(&encrypted["title"]));
        validate_jsonb_payload(&encrypted).expect("envelope satisfies no_null_jsonb_object");

        // Active key decrypts back to exact plaintext
        let active =
            unwrap_pii_fields_in_payload(Some(&unwrapped), &aad, &encrypted).expect("unwrap");
        assert_eq!(active["title"], "Confidential customer PII");
        assert_eq!(active["priority"], 1);

        // Shredded key (None) decodes deterministically as RedactedPii tombstone
        let shredded_fields = decode_payload_fields(None, &aad, &encrypted).expect("redacted");
        assert!(matches!(
            shredded_fields.get("title"),
            Some(DecodedField::RedactedPii { .. })
        ));
        let shredded_json = unwrap_pii_fields_in_payload(None, &aad, &encrypted).expect("tombstone");
        assert_eq!(shredded_json["title"]["_redacted"], "RedactedPii");
        assert_eq!(shredded_json["priority"], 1);

        // Tampered AAD (different tenant) fails closed
        let wrong_aad = EnvelopeAad {
            tenant_id: TenantId(Uuid::now_v7()),
            ..aad
        };
        assert!(decrypt_field(Some(&unwrapped), &wrong_aad, &encrypted["title"]).is_err());
    }
}
