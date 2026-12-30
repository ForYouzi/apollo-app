//! Windows: the variables of a pane's process, read from its memory.

use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, IsWow64Process, OpenProcess, PEB, PROCESS_BASIC_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};

/// Whether a process with this number runs. When nobody can say, it does.
pub fn runs(pid: u32) -> bool {
    const INVALID_PARAMETER: i32 = 87;
    const STILL_ACTIVE: u32 = 259;
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() { return std::io::Error::last_os_error().raw_os_error() != Some(INVALID_PARAMETER); }
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut code = 0;
    unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0 || code == STILL_ACTIVE }
}

/// None: it can't be read, as another person's or one raised above this app. Names are in
/// capitals: Windows doesn't tell them apart. A 32-bit one's are elsewhere: Claude isn't one.
pub fn environment(pid: u32) -> Option<HashMap<String, String>> {
    const PARAMETERS: usize = std::mem::offset_of!(PEB, ProcessParameters);
    const ENVIRONMENT: usize = 0x80;
    const ENVIRONMENT_SIZE: usize = 0x3f0;
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let owned = unsafe { OwnedHandle::from_raw_handle(raw) };
    let process = owned.as_raw_handle();
    let mut wow64 = 0;
    if unsafe { IsWow64Process(process, &mut wow64) } == 0 || wow64 != 0 {
        return None;
    }
    let mut info: PROCESS_BASIC_INFORMATION = unsafe { zeroed() };
    let size = size_of::<PROCESS_BASIC_INFORMATION>() as u32;
    if unsafe { NtQueryInformationProcess(process, ProcessBasicInformation, (&raw mut info).cast(), size, null_mut()) } != 0 {
        return None;
    }
    let copy = |at: *const u8, into: *mut u8, size: usize| {
        let mut read = 0;
        unsafe { ReadProcessMemory(process, at.cast(), into.cast(), size, &mut read) != 0 && read == size }
    };
    let number = |at: *const u8| {
        let mut value = 0usize;
        copy(at, (&raw mut value).cast(), size_of::<usize>()).then_some(value)
    };
    let params = number(info.PebBaseAddress.cast::<u8>().wrapping_add(PARAMETERS))? as *const u8;
    let mut block = vec![0u16; number(params.wrapping_add(ENVIRONMENT_SIZE))?.min(1 << 22) / 2];
    copy(number(params.wrapping_add(ENVIRONMENT))? as *const u8, block.as_mut_ptr().cast(), block.len() * 2).then(|| pairs(&block))
}

/// The first names may be `=C:`.
fn pairs(block: &[u16]) -> HashMap<String, String> {
    block.split(|c| *c == 0).take_while(|s| !s.is_empty()).filter_map(|s| {
        let s = String::from_utf16(s).ok()?;
        let (name, value) = s.split_once('=').filter(|(name, _)| !name.is_empty())?;
        Some((name.to_uppercase(), value.to_owned()))
    }).collect()
}
