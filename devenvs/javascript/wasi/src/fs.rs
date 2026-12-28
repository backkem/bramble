//! `wasi:filesystem` 0.2 with no preopens: no descriptor is ever made, so every call on one
//! fails.

use crate::Wasi;
use crate::bindings::exports::wasi::filesystem::types::{
    self, Advice, DescriptorFlags, DescriptorStat, DescriptorType, DirectoryEntry, ErrorCode,
    Filesize, MetadataHashValue, NewTimestamp, OpenFlags, PathFlags,
};
use crate::bindings::exports::wasi::io::streams;

type R<T> = Result<T, ErrorCode>;

const NONE: ErrorCode = ErrorCode::BadDescriptor;

/// A descriptor: never made.
pub struct Descriptor;

impl types::GuestDescriptor for Descriptor {
    fn read_via_stream(&self, _: Filesize) -> R<streams::InputStream> {
        Err(NONE)
    }
    fn write_via_stream(&self, _: Filesize) -> R<streams::OutputStream> {
        Err(NONE)
    }
    fn append_via_stream(&self) -> R<streams::OutputStream> {
        Err(NONE)
    }
    fn advise(&self, _: Filesize, _: Filesize, _: Advice) -> R<()> {
        Err(NONE)
    }
    fn sync_data(&self) -> R<()> {
        Err(NONE)
    }
    fn get_flags(&self) -> R<DescriptorFlags> {
        Err(NONE)
    }
    fn get_type(&self) -> R<DescriptorType> {
        Err(NONE)
    }
    fn set_size(&self, _: Filesize) -> R<()> {
        Err(NONE)
    }
    fn set_times(&self, _: NewTimestamp, _: NewTimestamp) -> R<()> {
        Err(NONE)
    }
    fn read(&self, _: Filesize, _: Filesize) -> R<(Vec<u8>, bool)> {
        Err(NONE)
    }
    fn write(&self, _: Vec<u8>, _: Filesize) -> R<Filesize> {
        Err(NONE)
    }
    fn read_directory(&self) -> R<types::DirectoryEntryStream> {
        Err(NONE)
    }
    fn sync(&self) -> R<()> {
        Err(NONE)
    }
    fn create_directory_at(&self, _: String) -> R<()> {
        Err(NONE)
    }
    fn stat(&self) -> R<DescriptorStat> {
        Err(NONE)
    }
    fn stat_at(&self, _: PathFlags, _: String) -> R<DescriptorStat> {
        Err(NONE)
    }
    fn set_times_at(&self, _: PathFlags, _: String, _: NewTimestamp, _: NewTimestamp) -> R<()> {
        Err(NONE)
    }
    fn link_at(&self, _: PathFlags, _: String, _: types::DescriptorBorrow<'_>, _: String) -> R<()> {
        Err(NONE)
    }
    fn open_at(
        &self,
        _: PathFlags,
        _: String,
        _: OpenFlags,
        _: DescriptorFlags,
    ) -> R<types::Descriptor> {
        Err(NONE)
    }
    fn readlink_at(&self, _: String) -> R<String> {
        Err(NONE)
    }
    fn remove_directory_at(&self, _: String) -> R<()> {
        Err(NONE)
    }
    fn rename_at(&self, _: String, _: types::DescriptorBorrow<'_>, _: String) -> R<()> {
        Err(NONE)
    }
    fn symlink_at(&self, _: String, _: String) -> R<()> {
        Err(NONE)
    }
    fn unlink_file_at(&self, _: String) -> R<()> {
        Err(NONE)
    }
    fn is_same_object(&self, _: types::DescriptorBorrow<'_>) -> bool {
        false
    }
    fn metadata_hash(&self) -> R<MetadataHashValue> {
        Err(NONE)
    }
    fn metadata_hash_at(&self, _: PathFlags, _: String) -> R<MetadataHashValue> {
        Err(NONE)
    }
}

/// A directory listing: never made.
pub struct Entries;

impl types::GuestDirectoryEntryStream for Entries {
    fn read_directory_entry(&self) -> R<Option<DirectoryEntry>> {
        Err(NONE)
    }
}

impl types::Guest for Wasi {
    type Descriptor = Descriptor;
    type DirectoryEntryStream = Entries;

    fn filesystem_error_code(_: types::ErrorBorrow<'_>) -> Option<ErrorCode> {
        None
    }
}
