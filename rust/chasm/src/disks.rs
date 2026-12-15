//! The filesystems the firmware can read, described for `volumes::pick_volume`.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use chasm_core::volumes::Volume;
use uefi::Handle;
use uefi::boot;
use uefi::proto::device_path::media::PartitionSignature;
use uefi::proto::device_path::{DevicePath, DevicePathNodeEnum};
use uefi::proto::media::file::{File, FileSystemVolumeLabel};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::proto::media::partition::PartitionInfo;

pub struct Disk {
    pub handle: Handle,
    pub volume: Volume,
}

/// Every handle with a filesystem, with what is known about its partition.
pub fn list() -> Vec<Disk> {
    let Ok(handles) = boot::find_handles::<SimpleFileSystem>() else {
        return Vec::new();
    };
    handles
        .into_iter()
        .map(|handle| Disk {
            handle,
            volume: Volume {
                part_guid: part_guid(handle),
                fs_label: fs_label(handle),
                part_name: part_name(handle),
            },
        })
        .collect()
}

pub fn part_guid(handle: Handle) -> Option<String> {
    let path = boot::open_protocol_exclusive::<DevicePath>(handle).ok()?;
    path.node_iter().find_map(|node| match node.as_enum() {
        Ok(DevicePathNodeEnum::MediaHardDrive(hd)) => match hd.partition_signature() {
            PartitionSignature::Guid(g) => Some(g.to_string()),
            _ => None,
        },
        _ => None,
    })
}

fn fs_label(handle: Handle) -> Option<String> {
    let mut fs = boot::open_protocol_exclusive::<SimpleFileSystem>(handle).ok()?;
    let mut root = fs.open_volume().ok()?;
    let label = root.get_boxed_info::<FileSystemVolumeLabel>().ok()?;
    let label = label.volume_label().to_string();
    (!label.is_empty()).then_some(label)
}

fn part_name(handle: Handle) -> Option<String> {
    let info = boot::open_protocol_exclusive::<PartitionInfo>(handle).ok()?;
    let entry = info.gpt_partition_entry()?;
    // A copy: the GPT entry is packed, so its fields cannot be borrowed.
    let raw = entry.partition_name;
    let units: Vec<u16> = raw.iter().copied().take_while(|&u| u != 0).collect();
    let name = String::from_utf16(&units).ok()?;
    (!name.is_empty()).then_some(name)
}
