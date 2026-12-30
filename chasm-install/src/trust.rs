//! Whether Secure Boot would start a build: its Authenticode signature
//! checked against the firmware's `db` and `dbx`, as the firmware does.

use authenticode::{
    AttributeCertificateIterator, AuthenticodeSignature, PeTrait, authenticode_digest,
};
use cms::cert::CertificateChoices;
use cms::content_info::ContentInfo;
use cms::signed_data::{SignedData, SignerIdentifier};
use der::asn1::{ObjectIdentifier, OctetString};
use der::{Decode, Encode, SliceReader};
use object::pe::{IMAGE_FILE_MACHINE_AMD64, IMAGE_SUBSYSTEM_EFI_APPLICATION};
use object::read::pe::PeFile64;
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Sign, PublicKey};
use sha2::{Digest, Sha256, Sha384, Sha512};
use x509_cert::Certificate;

use crate::firmware::{Firmware, GLOBAL, SECURITY};
use crate::{Error, Result, error, guid_bytes};

const X509_LIST: &str = "a5c059a1-94e4-4aa7-87b5-ab155c2bf072";
const SHA256_LIST: &str = "c1c41626-504c-4092-aca9-41f936934328";
pub(crate) const SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
pub(crate) const MESSAGE_DIGEST: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
const SHA256_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const SHA384_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");
const SHA512_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");

/// Whether Secure Boot is on.
///
/// # Errors
/// If the variable can't be read.
pub fn secure_boot(firmware: &dyn Firmware) -> Result<bool> {
    Ok(firmware
        .get("SecureBoot", GLOBAL)?
        .is_some_and(|v| v == [1]))
}

/// Whether `bytes` is an x86-64 EFI application.
#[must_use]
pub fn is_efi_program(bytes: &[u8]) -> bool {
    PeFile64::parse(bytes).is_ok_and(|pe| {
        let headers = pe.nt_headers();
        headers.file_header.machine.get(object::LittleEndian) == IMAGE_FILE_MACHINE_AMD64
            && headers.optional_header.subsystem.get(object::LittleEndian)
                == IMAGE_SUBSYSTEM_EFI_APPLICATION
    })
}

/// What `db` or `dbx` lists.
#[derive(Default)]
struct Database {
    /// Certificates, in DER.
    certificates: Vec<Vec<u8>>,
    /// Authenticode SHA-256 hashes of programs.
    hashes: Vec<Vec<u8>>,
}

impl Database {
    /// Read the `EFI_SIGNATURE_LIST`s in `bytes`; a broken one ends it.
    fn parse(mut bytes: &[u8]) -> Self {
        let mut database = Self::default();
        let number = |b: &[u8], at: usize| {
            let four = b.get(at..at + 4)?.try_into().ok()?;
            usize::try_from(u32::from_le_bytes(four)).ok()
        };
        while let (Some(length), Some(header), Some(size)) =
            (number(bytes, 16), number(bytes, 20), number(bytes, 24))
        {
            let Some(entries) = header
                .checked_add(28)
                .filter(|_| size > 16)
                .and_then(|start| bytes.get(start..length))
            else {
                break;
            };
            let kind = &bytes[..16];
            // Each entry starts with its owner's GUID.
            let data = entries.chunks_exact(size).map(|e| e[16..].to_vec());
            if guid_bytes(X509_LIST).is_some_and(|g| g == kind) {
                database.certificates.extend(data);
            } else if guid_bytes(SHA256_LIST).is_some_and(|g| g == kind) {
                database.hashes.extend(data);
            }
            bytes = &bytes[length..];
        }
        database
    }

    fn read(firmware: &dyn Firmware, name: &str) -> Result<Self> {
        Ok(Self::parse(
            &firmware.get(name, SECURITY)?.unwrap_or_default(),
        ))
    }
}

/// Whether the firmware's Secure Boot databases let `build` start.
///
/// # Errors
/// If they don't (with the reason), or can't be read.
pub fn check(build: &[u8], firmware: &dyn Firmware) -> Result<()> {
    let db = Database::read(firmware, "db")?;
    let dbx = Database::read(firmware, "dbx")?;
    let pe = PeFile64::parse(build).map_err(|e| Error(format!("not an EFI program: {e}")))?;
    let mut hasher = Sha256::new();
    authenticode_digest(&pe, &mut hasher).map_err(|e| Error(e.to_string()))?;
    let hash = hasher.finalize().to_vec();
    if dbx.hashes.contains(&hash) {
        return error("the firmware has revoked it (dbx)");
    }
    if db.hashes.contains(&hash) {
        return Ok(());
    }
    let table =
        AttributeCertificateIterator::new(&pe as &dyn PeTrait).map_err(|e| Error(e.to_string()))?;
    let mut reason = "it is not signed".to_owned();
    for certificate in table.into_iter().flatten() {
        let result = certificate.map_err(|e| Error(e.to_string())).and_then(|c| {
            let signature = c
                .get_authenticode_signature()
                .map_err(|e| Error(e.to_string()))?;
            check_signature(c.data, &signature, &hash, &db, &dbx)
        });
        match result {
            Ok(()) => return Ok(()),
            Err(e) => reason = e.0,
        }
    }
    error(reason)
}

/// Whether `build` carries a good signature by `certificate`'s key.
pub(crate) fn is_signed_by(build: &[u8], certificate: &Certificate) -> bool {
    let Ok(pe) = PeFile64::parse(build) else {
        return false;
    };
    let mut hasher = Sha256::new();
    if authenticode_digest(&pe, &mut hasher).is_err() {
        return false;
    }
    let hash = hasher.finalize();
    let Ok(table) = AttributeCertificateIterator::new(&pe as &dyn PeTrait) else {
        return false;
    };
    table.into_iter().flatten().flatten().any(|c| {
        c.get_authenticode_signature().is_ok_and(|signature| {
            signer(c.data, &signature, &hash).is_ok_and(|(leaf, _)| leaf == *certificate)
        })
    })
}

fn check_signature(
    data: &[u8],
    signature: &AuthenticodeSignature,
    hash: &[u8],
    db: &Database,
    dbx: &Database,
) -> Result<()> {
    let (leaf, embedded) = signer(data, signature, hash)?;
    check_chain(&leaf, &embedded, db, dbx)
}

/// Whose good signature this is, and the certificates that came with it.
fn signer(
    data: &[u8],
    signature: &AuthenticodeSignature,
    hash: &[u8],
) -> Result<(Certificate, Vec<Certificate>)> {
    let info = signature.signer_info();
    if signature.digest_algorithm().oid != SHA256 || info.digest_alg.oid != SHA256 {
        return error("its signature doesn't use SHA-256");
    }
    if signature.digest() != hash {
        return error("it was changed after it was signed");
    }
    let content = signature
        .encapsulated_content()
        .ok_or_else(|| Error("its signature is empty".into()))?;
    let mut signed = Sha256::digest(content).to_vec();
    if let Some(attributes) = &info.signed_attrs {
        let stated = attributes
            .iter()
            .find(|a| a.oid == MESSAGE_DIGEST)
            .and_then(|a| a.values.get(0))
            .and_then(|v| v.decode_as::<OctetString>().ok());
        if stated.is_none_or(|d| d.as_bytes() != signed) {
            return error("its signature is damaged");
        }
        let attributes = attributes.to_der().map_err(|e| Error(e.to_string()))?;
        signed = Sha256::digest(attributes).to_vec();
    }

    let embedded = embedded_certificates(data);
    let SignerIdentifier::IssuerAndSerialNumber(id) = &info.sid else {
        return error("its signature doesn't name its certificate");
    };
    let leaf = embedded
        .iter()
        .find(|c| {
            c.tbs_certificate.issuer == id.issuer
                && c.tbs_certificate.serial_number == id.serial_number
        })
        .ok_or_else(|| Error("its signature lacks its certificate".into()))?;
    public_key(leaf)
        .and_then(|k| {
            k.verify(
                Pkcs1v15Sign::new::<Sha256>(),
                &signed,
                signature.signature(),
            )
            .ok()
        })
        .ok_or_else(|| Error("its signature is wrong".into()))?;
    Ok((leaf.clone(), embedded))
}

/// Follow `signer`'s issuers until one is in `db`.
fn check_chain(
    signer: &Certificate,
    embedded: &[Certificate],
    db: &Database,
    dbx: &Database,
) -> Result<()> {
    let trusted: Vec<Certificate> = db
        .certificates
        .iter()
        .filter_map(|c| Certificate::from_der(c).ok())
        .collect();
    let mut current = signer.clone();
    for _ in 0..8 {
        let der = current.to_der().map_err(|e| Error(e.to_string()))?;
        if dbx.certificates.contains(&der) {
            return error("the firmware has revoked its certificate (dbx)");
        }
        if db.certificates.contains(&der) {
            return Ok(());
        }
        if let Some(root) = trusted.iter().find(|c| issued(c, &current)) {
            let revoked = root.to_der().is_ok_and(|d| dbx.certificates.contains(&d));
            return if revoked {
                error("the firmware has revoked its certificate (dbx)")
            } else {
                Ok(())
            };
        }
        match embedded
            .iter()
            .find(|c| **c != current && issued(c, &current))
        {
            Some(next) => current = next.clone(),
            None => break,
        }
    }
    error(format!(
        "it is signed by \"{}\", which this PC's firmware doesn't trust (not in db)",
        signer.tbs_certificate.subject
    ))
}

fn embedded_certificates(data: &[u8]) -> Vec<Certificate> {
    // Not `from_der`: the table pads each signature.
    let read = || {
        let mut reader = SliceReader::new(data).ok()?;
        let info = ContentInfo::decode(&mut reader).ok()?;
        info.content.decode_as::<SignedData>().ok()?.certificates
    };
    let Some(set) = read() else {
        return Vec::new();
    };
    set.0
        .iter()
        .filter_map(|c| match c {
            CertificateChoices::Certificate(c) => Some(c.clone()),
            CertificateChoices::Other(_) => None,
        })
        .collect()
}

pub(crate) fn public_key(certificate: &Certificate) -> Option<PublicKey> {
    let key = certificate
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .ok()?;
    PublicKey::from_public_key_der(&key).ok()
}

/// Whether `issuer`'s key signed `certificate`.
fn issued(issuer: &Certificate, certificate: &Certificate) -> bool {
    if issuer.tbs_certificate.subject != certificate.tbs_certificate.issuer {
        return false;
    }
    let (Some(key), Ok(body), Some(signature)) = (
        public_key(issuer),
        certificate.tbs_certificate.to_der(),
        certificate.signature.as_bytes(),
    ) else {
        return false;
    };
    let (scheme, hash) = match certificate.signature_algorithm.oid {
        SHA256_RSA => (
            Pkcs1v15Sign::new::<Sha256>(),
            Sha256::digest(&body).to_vec(),
        ),
        SHA384_RSA => (
            Pkcs1v15Sign::new::<Sha384>(),
            Sha384::digest(&body).to_vec(),
        ),
        SHA512_RSA => (
            Pkcs1v15Sign::new::<Sha512>(),
            Sha512::digest(&body).to_vec(),
        ),
        _ => return false,
    };
    key.verify(scheme, &hash, signature).is_ok()
}
