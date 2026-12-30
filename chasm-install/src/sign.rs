//! Signing a build for Secure Boot with one's own key, as `sbsign` and
//! `sbctl` do: an Authenticode signature in the program's certificate table.

use std::path::{Path, PathBuf};

use authenticode::{PeTrait, authenticode_digest};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{
    CertificateSet, DigestAlgorithmIdentifiers, EncapsulatedContentInfo, SignedData, SignerInfo,
    SignerInfos,
};
use der::asn1::{Any, ObjectIdentifier, OctetString, OctetStringRef, SetOfVec};
use der::{Decode, DecodePem, Encode};
use object::read::pe::PeFile64;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::{Pkcs1v15Sign, PrivateKey, PublicKey};
use sha2::{Digest, Sha256};
use x509_cert::Certificate;
use x509_cert::attr::{Attribute, Attributes};
use x509_cert::spki::AlgorithmIdentifierOwned;

use crate::trust::{self, MESSAGE_DIGEST, SHA256};
use crate::{Error, Result, error};

const SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
const RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const SPC_INDIRECT_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.311.2.1.4");
const SPC_PE_IMAGE_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.4.1.311.2.1.15");
/// `SpcPeImageData` as every signer writes it: no flags, and the file name
/// "<<<Obsolete>>>".
const PE_IMAGE_DATA: &[u8] = b"\x30\x25\x03\x01\x00\xa0\x20\xa2\x1e\x80\x1c\
    \0<\0<\0<\0O\0b\0s\0o\0l\0e\0t\0e\0>\0>\0>";

/// A private key and its certificate.
pub struct Signer {
    key: PrivateKey,
    certificate: Certificate,
}

impl Signer {
    /// From `files`: a private key (PEM) and its certificate (PEM or DER), in
    /// any order. The certificate may be left out when it is next to the
    /// key under the same name, as sbctl keeps them.
    ///
    /// # Errors
    /// If either is missing or unreadable, or they don't belong together.
    pub fn read(files: &[PathBuf]) -> Result<Self> {
        let (mut key, mut certificate) = (None, None);
        for path in files {
            let bytes = read(path)?;
            if let Some(found) = private_key(&bytes, path)? {
                key = Some((found, path));
            }
            certificate = certificate.or_else(|| parse_certificate(&bytes));
        }
        let Some((key, path)) = key else {
            return error("choose the private key too (sbctl calls it db.key)");
        };
        let certificate = certificate.or_else(|| {
            ["pem", "crt", "cer", "der"]
                .iter()
                .filter_map(|e| std::fs::read(path.with_extension(e)).ok())
                .find_map(|bytes| parse_certificate(&bytes))
        });
        let Some(certificate) = certificate else {
            return error("choose the key's certificate too (sbctl calls it db.pem)");
        };
        if trust::public_key(&certificate) != Some(PublicKey::from(&key)) {
            return error("that certificate belongs to another key");
        }
        Ok(Self { key, certificate })
    }

    /// Whom the certificate names.
    #[must_use]
    pub fn name(&self) -> String {
        self.certificate.tbs_certificate.subject.to_string()
    }

    /// `build` with this key's signature after any it has; as it is when it
    /// already carries one.
    ///
    /// # Errors
    /// If `build` isn't an EFI program, or signing fails.
    pub fn sign(&self, build: &[u8]) -> Result<Vec<u8>> {
        if trust::is_signed_by(build, &self.certificate) {
            return Ok(build.to_vec());
        }
        let damaged = || Error("the program's certificate table is damaged".into());
        let mut signed = build.to_vec();
        let (directory, table) = {
            let pe = parse(build)?;
            let offsets = pe.offsets().map_err(|e| Error(e.to_string()))?;
            let table = pe
                .certificate_table_range()
                .map_err(|e| Error(e.to_string()))?;
            (offsets.security_data_dir, table)
        };
        // The table is the end of the file, on an 8-byte boundary.
        let start = match table.filter(|t| !t.is_empty()) {
            Some(t) if t.end == build.len() => t.start,
            Some(_) => return Err(damaged()),
            None => {
                signed.resize(build.len().next_multiple_of(8), 0);
                signed.len()
            }
        };
        let mut hasher = Sha256::new();
        authenticode_digest(&parse(&signed)?, &mut hasher).map_err(|e| Error(e.to_string()))?;
        let signature = self
            .signed_data(&hasher.finalize())
            .map_err(|e| Error(format!("signing: {e}")))?;

        // WIN_CERTIFICATE: length, revision 2.0, PKCS #7.
        signed.resize(signed.len().next_multiple_of(8), 0);
        let length = u32::try_from(8 + signature.len()).map_err(|_| damaged())?;
        signed.extend(length.to_le_bytes());
        signed.extend([0x00, 0x02, 0x02, 0x00]);
        signed.extend(signature);
        signed.resize(signed.len().next_multiple_of(8), 0);

        let size = u32::try_from(signed.len() - start).map_err(|_| damaged())?;
        let start = u32::try_from(start).map_err(|_| damaged())?;
        let entry = signed
            .get_mut(directory..directory + 8)
            .ok_or_else(damaged)?;
        entry[..4].copy_from_slice(&start.to_le_bytes());
        entry[4..].copy_from_slice(&size.to_le_bytes());
        Ok(signed)
    }

    /// The PKCS #7 message that signs a program with this Authenticode hash.
    fn signed_data(&self, hash: &[u8]) -> std::result::Result<Vec<u8>, Box<dyn std::error::Error>> {
        let algorithm = |oid| AlgorithmIdentifierOwned {
            oid,
            parameters: Some(Any::null()),
        };
        let content = authenticode::SpcIndirectDataContent {
            data: authenticode::SpcAttributeTypeAndOptionalValue {
                value_type: SPC_PE_IMAGE_DATA,
                value: Any::from_der(PE_IMAGE_DATA)?,
            },
            message_digest: authenticode::DigestInfo {
                digest_algorithm: algorithm(SHA256),
                digest: OctetString::new(hash)?,
            },
        };
        let content = Any::encode_from(&content)?;
        let digest = Sha256::digest(content.value());
        let attribute = |oid, value| {
            Ok::<_, der::Error>(Attribute {
                oid,
                values: SetOfVec::try_from(vec![value])?,
            })
        };
        let attributes: Attributes = SetOfVec::try_from(vec![
            attribute(CONTENT_TYPE, Any::encode_from(&SPC_INDIRECT_DATA)?)?,
            attribute(
                MESSAGE_DIGEST,
                Any::encode_from(&OctetStringRef::new(&digest)?)?,
            )?,
        ])?;
        let signature = self.key.sign(
            Pkcs1v15Sign::new::<Sha256>(),
            &Sha256::digest(attributes.to_der()?),
        )?;
        let certificate = &self.certificate.tbs_certificate;
        let signer = SignerInfo {
            version: CmsVersion::V1,
            sid: cms::signed_data::SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
                issuer: certificate.issuer.clone(),
                serial_number: certificate.serial_number.clone(),
            }),
            digest_alg: algorithm(SHA256),
            signed_attrs: Some(attributes),
            signature_algorithm: algorithm(RSA),
            signature: OctetString::new(signature)?,
            unsigned_attrs: None,
        };
        let data = SignedData {
            version: CmsVersion::V1,
            digest_algorithms: DigestAlgorithmIdentifiers::try_from(vec![algorithm(SHA256)])?,
            encap_content_info: EncapsulatedContentInfo {
                econtent_type: SPC_INDIRECT_DATA,
                econtent: Some(content),
            },
            certificates: Some(CertificateSet(SetOfVec::try_from(vec![
                CertificateChoices::Certificate(self.certificate.clone()),
            ])?)),
            crls: None,
            signer_infos: SignerInfos(SetOfVec::try_from(vec![signer])?),
        };
        Ok(ContentInfo {
            content_type: SIGNED_DATA,
            content: Any::encode_from(&data)?,
        }
        .to_der()?)
    }
}

fn parse(build: &[u8]) -> Result<PeFile64<'_>> {
    PeFile64::parse(build).map_err(|e| Error(format!("not an EFI program: {e}")))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| Error(format!("{}: {e}", path.display())))
}

/// The private key in `bytes`, if there is one.
fn private_key(bytes: &[u8], path: &Path) -> Result<Option<PrivateKey>> {
    let Some(text) = std::str::from_utf8(bytes)
        .ok()
        .filter(|t| t.contains("PRIVATE KEY-----"))
    else {
        return Ok(None);
    };
    if text.contains("ENCRYPTED") {
        return error(format!(
            "{} has a passphrase; only keys without one can be used",
            path.display()
        ));
    }
    PrivateKey::from_pkcs8_pem(text)
        .ok()
        .or_else(|| PrivateKey::from_pkcs1_pem(text).ok())
        .map(Some)
        .ok_or_else(|| Error(format!("{} is not an RSA private key", path.display())))
}

fn parse_certificate(bytes: &[u8]) -> Option<Certificate> {
    Certificate::from_der(bytes)
        .or_else(|_| Certificate::from_pem(bytes))
        .ok()
}
