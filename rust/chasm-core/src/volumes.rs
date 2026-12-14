//! Choosing the volume a stanza's `volume` line names.

use alloc::string::String;

/// What chasm knows about one filesystem the firmware can read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Volume {
    /// GPT unique partition GUID, as text.
    pub part_guid: Option<String>,
    /// Filesystem label.
    pub fs_label: Option<String>,
    /// GPT partition name.
    pub part_name: Option<String>,
}

/// The index of the first volume a word of `words` names, trying the words in
/// order: a GUID against partition GUIDs, anything else against labels and
/// partition names, ignoring case. `None` when nothing matches.
#[must_use]
pub fn pick_volume(words: &[String], volumes: &[Volume]) -> Option<usize> {
    words.iter().find_map(|word| {
        volumes.iter().position(|v| {
            let same =
                |s: &Option<String>| s.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(word));
            if is_guid(word) {
                same(&v.part_guid)
            } else {
                same(&v.fs_label) || same(&v.part_name)
            }
        })
    })
}

/// RefindPlus's `IsGuid`: 36 characters, hyphens at 8, 13, 18 and 23, hex
/// digits elsewhere.
fn is_guid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
