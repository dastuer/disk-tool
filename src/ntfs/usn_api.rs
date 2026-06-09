use anyhow::{anyhow, Result};
use std::mem;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_NO_BUFFERING, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;

// ── NTFS USN constants ──────────────────────────────────────────────────────
const FILE_DEVICE_FILE_SYSTEM: u32 = 0x00000009;
const METHOD_BUFFERED: u32 = 0;
const FILE_ANY_ACCESS: u32 = 0;

const fn ctl_code(device_type: u32, function: u32, method: u32, access: u32) -> u32 {
    (device_type << 16) | (access << 14) | (function << 2) | method
}

const FSCTL_QUERY_USN_JOURNAL: u32 = ctl_code(FILE_DEVICE_FILE_SYSTEM, 0x0061, METHOD_BUFFERED, FILE_ANY_ACCESS);
const FSCTL_ENUM_USN_DATA: u32 = ctl_code(FILE_DEVICE_FILE_SYSTEM, 0x000b, METHOD_BUFFERED, FILE_ANY_ACCESS);

/// File attribute flag: this entry is a directory.
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

// ── Raw Win32 structures ────────────────────────────────────────────────────

#[repr(C)]
struct UsnJournalDataV0 {
    usn_journal_id: u64,
    first_usn: i64,
    next_usn: i64,
    lowest_valid_usn: i64,
    max_usn: i64,
    maximum_size: u64,
    allocation_delta: u64,
}

#[repr(C)]
struct MftEnumDataV0 {
    start_file_reference_number: u64,
    low_usn: i64,
    high_usn: i64,
}

#[repr(C)]
pub struct UsnRecordV2 {
    pub record_length: u32,
    pub major_version: u16,
    pub minor_version: u16,
    pub file_reference_number: u64,
    pub parent_file_reference_number: u64,
    pub usn: i64,
    pub timestamp: i64,
    pub reason: u32,
    pub source_info: u32,
    pub security_id: u32,
    pub file_attributes: u32,
    pub file_name_length: u16,
    pub file_name_offset: u16,
}

/// Parsed USN record with owned filename.
#[derive(Debug, Clone)]
pub struct UsnRecord {
    pub file_ref: u64,
    pub parent_ref: u64,
    pub name: String,
    pub is_dir: bool,
}

/// Handle to an opened NTFS volume for USN Journal operations.
pub struct UsnVolume {
    handle: HANDLE,
    next_usn: i64,
}

impl UsnVolume {
    /// Open a volume by drive letter (e.g. `'C'`).
    /// Requires administrator privileges.
    pub fn open(drive: char) -> Result<Self> {
        let path = format!("\\\\.\\{}:", drive);
        let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

        let handle = unsafe {
            CreateFileW(
                windows::core::PCWSTR(path_w.as_ptr()),
                0x80000000, // GENERIC_READ
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_NO_BUFFERING | FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .map_err(|e| anyhow!("Failed to open volume {}: {}", path, e))?;

        if handle == INVALID_HANDLE_VALUE {
            return Err(anyhow!("Invalid handle for volume {}", path));
        }

        // Query the USN journal to get NextUsn
        let mut journal: UsnJournalDataV0 = unsafe { mem::zeroed() };
        let mut bytes_returned: u32 = 0;

        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some(&mut journal as *mut _ as *mut std::ffi::c_void),
                mem::size_of::<UsnJournalDataV0>() as u32,
                Some(&mut bytes_returned),
                None,
            )
        };

        if ok.is_err() {
            unsafe { let _ = CloseHandle(handle); }
            return Err(anyhow!(
                "FSCTL_QUERY_USN_JOURNAL failed. Is the volume NTFS? Do you have admin rights?"
            ));
        }

        Ok(Self {
            handle,
            next_usn: journal.next_usn,
        })
    }

    /// Enumerate all MFT entries via USN Journal.
    /// Returns a flat list of (file_ref, parent_ref, name, is_dir).
    pub fn enumerate(&self) -> Result<Vec<UsnRecord>> {
        let mut enum_data = MftEnumDataV0 {
            start_file_reference_number: 0,
            low_usn: 0,
            high_usn: self.next_usn,
        };

        let mut records = Vec::new();
        // 64 KB buffer for each DeviceIoControl call
        let mut buffer = vec![0u8; 64 * 1024];
        let mut bytes_returned: u32 = 0;

        loop {
            let ok = unsafe {
                DeviceIoControl(
                    self.handle,
                    FSCTL_ENUM_USN_DATA,
                    Some(&enum_data as *const _ as *const std::ffi::c_void),
                    mem::size_of::<MftEnumDataV0>() as u32,
                    Some(buffer.as_mut_ptr() as *mut std::ffi::c_void),
                    buffer.len() as u32,
                    Some(&mut bytes_returned),
                    None,
                )
            };

            if ok.is_err() {
                let err = unsafe { windows::Win32::Foundation::GetLastError() };
                // ERROR_NO_MORE_FILES (38) = normal end of enumeration
                if err == windows::Win32::Foundation::WIN32_ERROR(38) {
                    break;
                }
                return Err(anyhow!("FSCTL_ENUM_USN_DATA failed: {:?}", err));
            }

            if bytes_returned <= 8 {
                break;
            }

            // First 8 bytes = next StartFileReferenceNumber
            let next_start = u64::from_ne_bytes(buffer[0..8].try_into().unwrap());

            // Parse records starting after the 8-byte header
            let mut offset = 8usize;
            while offset + mem::size_of::<UsnRecordV2>() <= bytes_returned as usize {
                let header = unsafe { &*(buffer.as_ptr().add(offset) as *const UsnRecordV2) };
                let rec_len = header.record_length as usize;

                if rec_len < mem::size_of::<UsnRecordV2>() || offset + rec_len > bytes_returned as usize {
                    break;
                }

                // Extract UTF-16 filename
                let name_bytes = header.file_name_length as usize;
                let name_start = offset + header.file_name_offset as usize;
                let name_end = name_start + name_bytes;

                if name_end <= bytes_returned as usize && name_bytes >= 2 {
                    let name_u16: &[u16] = unsafe {
                        std::slice::from_raw_parts(
                            buffer.as_ptr().add(name_start) as *const u16,
                            name_bytes / 2,
                        )
                    };
                    let name = String::from_utf16_lossy(name_u16);

                    // Skip system metadata entries (names starting with '$')
                    if !name.starts_with('$') {
                        records.push(UsnRecord {
                            file_ref: header.file_reference_number,
                            parent_ref: header.parent_file_reference_number,
                            name,
                            is_dir: (header.file_attributes & FILE_ATTRIBUTE_DIRECTORY) != 0,
                        });
                    }
                }

                offset += rec_len;
            }

            // Update start for next iteration
            enum_data.start_file_reference_number = next_start;
            if next_start == 0 {
                break;
            }
        }

        Ok(records)
    }
}

impl Drop for UsnVolume {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}
