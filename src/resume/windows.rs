//! Windows: what a pane's processes are, and how a report gets into its console.
//!
//! There is no terminal device to open. Only a process attached to a console can write to
//! it, and a process has one console, whose Ctrl+C and closing reach everything attached. So
//! the app starts itself once more for each report: that one joins the console, writes, ends.

use super::Process;
use std::collections::HashMap;
use std::io::{Error, ErrorKind, Read, Write};
use std::mem::{size_of, zeroed};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LocalFree, UNICODE_STRING};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::Console::{AttachConsole, ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, FreeConsole, GetConsoleMode, SetConsoleCtrlHandler};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{
    DETACHED_PROCESS, GetProcessTimes, IsWow64Process, OpenProcess, PEB, PROCESS_BASIC_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ, RTL_USER_PROCESS_PARAMETERS,
};
use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

/// The first argument that makes the app write a report and end.
pub const REPORT: &str = "__report";
/// The helper's answer when the console can't take a report now.
const BUSY: i32 = 3;
/// 1601, where Windows counts from, to 1970, in its 100 ns steps.
const TO_1970: u64 = 116_444_736_000_000_000;

/// Why a process can't be looked up.
#[derive(PartialEq)]
enum Missing {
    Over,
    /// Another person's, or raised above this app: no Claude of ours.
    Hidden,
    Unknown,
}

struct Stat {
    parent: u32,
    /// The process that is its console, 0 for none.
    console: u32,
    started: u64,
}

fn time(started: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_nanos(started.saturating_sub(TO_1970) * 100)
}

fn open(pid: u32, rights: u32) -> Result<OwnedHandle, Missing> {
    let raw = unsafe { OpenProcess(rights, 0, pid) };
    if !raw.is_null() {
        return Ok(unsafe { OwnedHandle::from_raw_handle(raw) });
    }
    Err(match Error::last_os_error().raw_os_error().map(|e| e as u32) {
        Some(ERROR_INVALID_PARAMETER) => Missing::Over,
        Some(ERROR_ACCESS_DENIED) => Missing::Hidden,
        _ => Missing::Unknown,
    })
}

fn basic(process: HANDLE) -> Result<PROCESS_BASIC_INFORMATION, Missing> {
    let mut info: PROCESS_BASIC_INFORMATION = unsafe { zeroed() };
    let size = size_of::<PROCESS_BASIC_INFORMATION>() as u32;
    let status = unsafe { NtQueryInformationProcess(process, ProcessBasicInformation, (&raw mut info).cast(), size, null_mut()) };
    if status == 0 { Ok(info) } else { Err(Missing::Unknown) }
}

fn stat(process: HANDLE) -> Result<Stat, Missing> {
    /// The console host's process id; its two low bits are flags.
    const CONSOLE_HOST: i32 = 49;
    let [mut start, mut exit, mut kernel, mut user]: [FILETIME; 4] = unsafe { zeroed() };
    if unsafe { GetProcessTimes(process, &mut start, &mut exit, &mut kernel, &mut user) } == 0 {
        return Err(Missing::Unknown);
    }
    if exit.dwLowDateTime != 0 || exit.dwHighDateTime != 0 {
        return Err(Missing::Over);
    }
    let mut host = 0usize;
    if unsafe { NtQueryInformationProcess(process, CONSOLE_HOST, (&raw mut host).cast(), size_of::<usize>() as u32, null_mut()) } != 0 {
        return Err(Missing::Unknown);
    }
    let parent = basic(process)?.InheritedFromUniqueProcessId as u32;
    Ok(Stat { parent, console: host as u32 & !3, started: u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime) })
}

fn look(pid: u32) -> Result<Stat, Missing> {
    stat(open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?.as_raw_handle())
}

pub fn gone(pid: u32, started: SystemTime) -> bool {
    look(pid).map_or_else(|why| why == Missing::Over, |s| time(s.started) != started)
}

pub fn process(pid: u32) -> Option<Process> {
    read(pid).ok()
}

fn read(pid: u32) -> Result<Process, Missing> {
    // While this is open no other process can get the id.
    let (process, readable) = match open(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ) {
        Err(Missing::Hidden) => (open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?, false),
        process => (process?, true),
    };
    let handle = process.as_raw_handle();
    let s = stat(handle)?;
    let (argv, env) = if readable { words(handle).ok_or(Missing::Unknown)? } else { Default::default() };
    // Windows keeps the id of a parent that ended, which another process may have by now.
    let parent = look(s.parent).ok().filter(|p| p.started <= s.started).map_or(0, |_| s.parent);
    Ok(Process { pid, parent, device: (s.console, 0), started: time(s.started), argv, env })
}

/// Its arguments and environment, from its memory. A 32-bit one's are elsewhere: Claude isn't one.
fn words(process: HANDLE) -> Option<(Vec<String>, HashMap<String, String>)> {
    const ENVIRONMENT: usize = 0x80;
    const ENVIRONMENT_SIZE: usize = 0x3f0;
    let mut wow64 = 0;
    if unsafe { IsWow64Process(process, &mut wow64) } == 0 {
        return None;
    }
    if wow64 != 0 {
        return Some(Default::default());
    }
    let copy = |at: *const u8, into: *mut u8, size: usize| {
        let mut read = 0;
        unsafe { ReadProcessMemory(process, at.cast(), into.cast(), size, &mut read) != 0 && read == size }
    };
    let text = |at: *const u8, size: usize| {
        let mut text = vec![0u16; size / 2];
        copy(at, text.as_mut_ptr().cast(), text.len() * 2).then_some(text)
    };
    let number = |at: *const u8| {
        let mut value = 0usize;
        copy(at, (&raw mut value).cast(), size_of::<usize>()).then_some(value)
    };
    let peb = basic(process).ok()?.PebBaseAddress.cast::<u8>();
    let params = number(peb.wrapping_add(std::mem::offset_of!(PEB, ProcessParameters)))? as *const u8;
    let mut line: UNICODE_STRING = unsafe { zeroed() };
    if !copy(params.wrapping_add(std::mem::offset_of!(RTL_USER_PROCESS_PARAMETERS, CommandLine)), (&raw mut line).cast(), size_of::<UNICODE_STRING>()) {
        return None;
    }
    let argv = split(text(line.Buffer.cast(), line.Length.into())?)?;
    let size = number(params.wrapping_add(ENVIRONMENT_SIZE))?.min(1 << 22);
    let env = text(number(params.wrapping_add(ENVIRONMENT))? as *const u8, size)?;
    Some((argv, pairs(&env)))
}

fn split(mut line: Vec<u16>) -> Option<Vec<String>> {
    // An empty one would be read as this app's own path.
    if line.iter().all(|c| *c == 0) {
        return Some(Vec::new());
    }
    line.push(0);
    let mut count = 0;
    let words = unsafe { CommandLineToArgvW(line.as_ptr(), &mut count) };
    if words.is_null() {
        return None;
    }
    let argv = (0..count as usize).map(|i| unsafe {
        let word = *words.add(i);
        String::from_utf16(std::slice::from_raw_parts(word, (0..).take_while(|n| *word.add(*n) != 0).count())).ok()
    }).collect();
    unsafe { LocalFree(words.cast()) };
    argv
}

/// Names in capitals: Windows doesn't tell them apart. The first characters may be `=C:`.
fn pairs(block: &[u16]) -> HashMap<String, String> {
    block.split(|c| *c == 0).take_while(|s| !s.is_empty()).filter_map(|s| {
        let s = String::from_utf16(s).ok()?;
        let (name, value) = s.split_once('=').filter(|(name, _)| !name.is_empty())?;
        Some((name.to_uppercase(), value.to_owned()))
    }).collect()
}

/// Every process of a console. None if one that is still there can't be read.
pub fn on((console, _): (u32, u32)) -> Option<Vec<Process>> {
    if console == 0 {
        return None;
    }
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let _snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..unsafe { zeroed() } };
    let (mut found, mut more) = (Vec::new(), unsafe { Process32FirstW(snapshot, &mut entry) });
    while more != 0 {
        let pid = entry.th32ProcessID;
        if look(pid).is_ok_and(|s| s.console == console) {
            match read(pid) {
                Ok(process) => found.push(process),
                Err(Missing::Over | Missing::Hidden) => {}
                Err(Missing::Unknown) if look(pid).is_err_and(|why| why == Missing::Over) => {}
                Err(Missing::Unknown) => return None,
            }
        }
        more = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    Some(found)
}

pub fn write(pid: u32, started: SystemTime, (console, _): (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
    let started = started.duration_since(UNIX_EPOCH).map_err(Error::other)?.as_nanos() as u64 / 100 + TO_1970;
    let args = [pid.to_string(), started.to_string(), console.to_string()];
    let mut helper = std::process::Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    helper.arg(REPORT).args(args);
    // The tests are another program: one of them is the helper there.
    #[cfg(test)]
    helper.args(["--exact", "resume::windows::the_helper", "--ignored"]).env(REPORT, args.join(" "));
    let mut child = helper
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .creation_flags(DETACHED_PROCESS)
        .spawn()?;
    // It fits in the pipe: this doesn't wait for the helper.
    child.stdin.take().ok_or(ErrorKind::BrokenPipe)?.write_all(bytes)?;
    let end = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ErrorKind::TimedOut.into());
            }
        }
    };
    match status.code() {
        Some(0) => Ok(()),
        Some(BUSY) => Err(ErrorKind::WouldBlock.into()),
        code => Err(Error::other(format!("its console took no report ({code:?})"))),
    }
}

/// `__report <pid> <started> <console>`, the report on stdin: the exit code.
pub fn helper(args: &[String]) -> i32 {
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<u64>().ok());
    let (Some(pid), Some(started), Some(console)) = (number(0).and_then(|n| u32::try_from(n).ok()), number(1), number(2)) else { return 2 };
    let mut bytes = Vec::new();
    if std::io::stdin().take(1 << 20).read_to_end(&mut bytes).is_err() || bytes.is_empty() {
        return 2;
    }
    // Held open, so the id stays this process's while its console is joined.
    let Ok(process) = open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return 4 };
    let right = |s: &Stat| u64::from(s.console) == console;
    if !stat(process.as_raw_handle()).is_ok_and(|s| s.started == started && right(&s)) {
        return 4;
    }
    unsafe extern "system" fn ignore(_: u32) -> i32 { 1 }
    unsafe {
        FreeConsole();
        SetConsoleCtrlHandler(Some(ignore), 1);
        if AttachConsole(pid) == 0 {
            return 5;
        }
    }
    // This process's own console now: the one asked for, or nothing is written.
    if !look(std::process::id()).is_ok_and(|s| right(&s)) {
        return 6;
    }
    let name: Vec<u16> = "CONOUT$\0".encode_utf16().collect();
    let out = unsafe { CreateFileW(name.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
    if out == INVALID_HANDLE_VALUE {
        return 7;
    }
    let mut out = unsafe { std::fs::File::from_raw_handle(out) };
    let mut mode = 0;
    const READS_REPORTS: u32 = ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
    // Otherwise it would be shown as text.
    if unsafe { GetConsoleMode(out.as_raw_handle(), &mut mode) } == 0 || mode & READS_REPORTS != READS_REPORTS {
        return BUSY;
    }
    // In one write, which the console takes whole, so nothing of Claude's lands inside it.
    match out.write(&bytes) {
        Ok(n) if n == bytes.len() => 0,
        _ => 8,
    }
}

#[cfg(test)]
#[test]
#[ignore = "what the other tests start to write a report"]
fn the_helper() {
    let args = std::env::var(REPORT).expect("started by `write`");
    std::process::exit(helper(&args.split(' ').map(str::to_owned).collect::<Vec<_>>()));
}
