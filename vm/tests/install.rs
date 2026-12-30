//! Seam: chasm-install's Secure Boot check, against builds signed with
//! sbsign and signature databases in the firmware's format.

use std::path::Path;

use chasm_install::firmware::{Firmware, GLOBAL, SECURITY};
use chasm_install::sign::Signer;
use chasm_install::{Esp, Partition, Result, install};
use chasm_vm::{Scratch, efi, signed, signed_by_vendor, test_key, vendor_key};

#[test]
fn a_build_can_be_signed_with_ones_own_key() {
    let chasm = efi("chasm");
    let unsigned = std::fs::read(&chasm).unwrap();
    let (key, cert) = test_key();
    // The certificate is found next to its key.
    let signer = Signer::read(std::slice::from_ref(&key)).unwrap();
    let ours = signer.sign(&unsigned).unwrap();
    assert_eq!(signer.sign(&ours).unwrap(), ours, "one signature is enough");
    let second = signer
        .sign(&std::fs::read(signed_by_vendor(&chasm)).unwrap())
        .unwrap();
    let keys = Keys {
        db: list(&cert),
        dbx: Vec::new(),
    };
    let scratch = Scratch::new("sb-sign");
    for (name, build) in [("ours.efi", &ours), ("second.efi", &second)] {
        assert_eq!(plan(name, build, &keys), Ok(()));
        let file = scratch.path().join(name);
        std::fs::write(&file, build).unwrap();
        let out = std::process::Command::new("sbverify")
            .arg("--cert")
            .arg(&cert)
            .arg(&file)
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {out:?}");
    }
    assert!(Signer::read(&[key, vendor_key().1]).is_err());
}

/// Firmware with Secure Boot on and one certificate each in db and dbx.
struct Keys {
    db: Vec<u8>,
    dbx: Vec<u8>,
}

impl Firmware for Keys {
    fn get(&self, name: &str, vendor: &str) -> Result<Option<Vec<u8>>> {
        Ok(match (name, vendor) {
            ("SecureBoot", GLOBAL) => Some(vec![1]),
            ("db", SECURITY) => Some(self.db.clone()),
            ("dbx", SECURITY) => Some(self.dbx.clone()),
            _ => None,
        })
    }
    fn set(&mut self, _: &str, _: &[u8]) -> Result<()> {
        unreachable!("planning writes nothing")
    }
    fn delete(&mut self, _: &str) -> Result<()> {
        unreachable!("planning writes nothing")
    }
}

/// `cert` (PEM) as an `EFI_SIGNATURE_LIST`.
fn list(cert: &Path) -> Vec<u8> {
    let der = std::process::Command::new("openssl")
        .args(["x509", "-outform", "DER", "-in"])
        .arg(cert)
        .output()
        .unwrap()
        .stdout;
    assert_ne!(der, [] as [u8; 0]);
    let entry = u32::try_from(16 + der.len()).unwrap();
    // EFI_CERT_X509_GUID.
    let mut b = vec![
        0xa1, 0x59, 0xc0, 0xa5, 0xe4, 0x94, 0xa7, 0x4a, 0x87, 0xb5, 0xab, 0x15, 0x5c, 0x2b, 0xf0,
        0x72,
    ];
    b.extend((28 + entry).to_le_bytes());
    b.extend(0u32.to_le_bytes());
    b.extend(entry.to_le_bytes());
    b.extend([0; 16]);
    b.extend(der);
    b
}

fn plan(name: &str, build: &[u8], keys: &Keys) -> std::result::Result<(), String> {
    let scratch = Scratch::new(name);
    let esp = Esp {
        root: scratch.path().into(),
        partition: Partition {
            number: 1,
            start: 2048,
            size: 131_072,
            guid: "c4a5b007-0000-4000-8000-000000000002".into(),
        },
    };
    // Planned all the same, with a warning.
    let plan = install(&esp, keys, build, false).unwrap();
    assert_ne!(plan.steps.len(), 0);
    plan.warning.map_or(Ok(()), Err)
}

#[test]
fn secure_boot_takes_only_what_the_firmware_trusts() {
    let chasm = efi("chasm");
    let unsigned = std::fs::read(&chasm).unwrap();
    let ours = std::fs::read(signed(&chasm)).unwrap();
    let vendors = std::fs::read(signed_by_vendor(&chasm)).unwrap();
    let keys = Keys {
        db: list(&test_key().1),
        dbx: Vec::new(),
    };
    assert!(chasm_install::version(&unsigned).is_some());
    assert_eq!(plan("sb-ours", &ours, &keys), Ok(()));

    let e = plan("sb-unsigned", &unsigned, &keys).unwrap_err();
    assert!(e.contains("not signed"), "{e}");
    let e = plan("sb-vendor", &vendors, &keys).unwrap_err();
    assert!(e.contains("doesn't trust"), "{e}");

    // One changed byte in the program.
    let mut changed = ours.clone();
    let at = changed
        .windows(18)
        .position(|w| w == b"chasm.previous.log")
        .unwrap();
    changed[at + 40] ^= 1;
    let e = plan("sb-changed", &changed, &keys).unwrap_err();
    assert!(e.contains("changed after it was signed"), "{e}");

    let both = Keys {
        db: [list(&vendor_key().1), list(&test_key().1)].concat(),
        dbx: list(&test_key().1),
    };
    assert_eq!(plan("sb-second", &vendors, &both), Ok(()));
    let e = plan("sb-revoked", &ours, &both).unwrap_err();
    assert!(e.contains("revoked"), "{e}");
}
