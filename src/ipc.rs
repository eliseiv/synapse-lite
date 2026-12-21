//! Commands from other programs: `synapse-lite.exe --cmd <command> [args]`.
//!
//! The running tray listens on the named pipe `\\.\pipe\SynapseLite` (one
//! text line in, one line out: `ok …` or `error …`), so commands take effect
//! at once and go through the same code as the tray menu and the fan loop.
//! The `--cmd` client prints the reply and exits 0 on `ok`, 1 otherwise.
//! Only the current user can open the pipe (default security of a pipe made
//! by a normal user process).

use std::io::{Read, Write};
use std::time::Duration;

pub const PIPE: &str = r"\\.\pipe\SynapseLite";

pub const HELP: &str = "commands: \
lights off|on|<0-100> · \
pad-fan <500-3200> · pad-preset quiet|balanced|performance · pad-fixed low|medium|high · pad-off · \
perf silent|balanced|turbo|custom · blade-fan auto|max|<3300-5400> · status";

/// `--cmd …`: send to the tray, print the answer, exit code 0 on success.
pub fn client() -> i32 {
    // A GUI-subsystem exe: show the answer in the console it was started from
    // (redirected output, as with subprocess, works without this).
    unsafe { windows_sys::Win32::System::Console::AttachConsole(u32::MAX) };
    let line: Vec<String> = std::env::args().skip(2).collect();
    let line = line.join(" ");
    if line.trim().is_empty() || line.trim() == "help" {
        println!("{HELP}");
        return if line.trim() == "help" { 0 } else { 2 };
    }
    // The pipe may be busy with another client for a moment.
    let mut last = String::new();
    for _ in 0..20 {
        match std::fs::OpenOptions::new().read(true).write(true).open(PIPE) {
            Ok(mut p) => {
                if let Err(e) = p.write_all(format!("{line}\n").as_bytes()) {
                    last = format!("error pipe: {e}");
                    break;
                }
                // One line back; the tray then closes the pipe (read error, not EOF).
                let mut bytes = Vec::new();
                let mut buf = [0u8; 1024];
                while !bytes.contains(&b'\n') {
                    match p.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => bytes.extend_from_slice(&buf[..n]),
                    }
                }
                let reply = String::from_utf8_lossy(&bytes).trim().to_string();
                if reply.is_empty() {
                    last = "error no answer from the tray".into();
                    break;
                }
                let ok = reply.starts_with("ok");
                if ok {
                    println!("{reply}");
                } else {
                    eprintln!("{reply}");
                }
                return if ok { 0 } else { 1 };
            }
            // Busy with another client, or between two clients: try again.
            Err(e) => {
                last = if e.raw_os_error() == Some(231) {
                    "error tray busy".into()
                } else {
                    "error Synapse Lite is not running (start synapse-lite.exe)".into()
                };
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    eprintln!("{last}");
    1
}

/// Tray side: accept connections forever; `handle` answers one line.
pub fn serve(handle: impl Fn(String) -> String + Send + 'static) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    let name: Vec<u16> = PIPE.encode_utf16().chain([0]).collect();
    std::thread::spawn(move || loop {
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }
        unsafe {
            // Fails with ERROR_PIPE_CONNECTED when the client came first: fine.
            ConnectNamedPipe(h, std::ptr::null_mut());
            let mut buf = [0u8; 1024];
            let mut line = Vec::new();
            loop {
                let mut n = 0u32;
                if ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) == 0 || n == 0 {
                    break;
                }
                line.extend_from_slice(&buf[..n as usize]);
                if line.contains(&b'\n') || line.len() > 4096 {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&line).lines().next().unwrap_or("").trim().to_string();
            let reply = format!("{}\n", handle(text));
            let mut n = 0u32;
            WriteFile(h, reply.as_ptr(), reply.len() as u32, &mut n, std::ptr::null_mut());
            FlushFileBuffers(h);
            DisconnectNamedPipe(h);
            CloseHandle(h);
        }
    });
}
