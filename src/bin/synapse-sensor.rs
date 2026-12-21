//! Tiny Windows service: reads the CPU package temperature through the signed
//! PawnIO driver (admin-only) and publishes it in read-only shared memory, so
//! the main program needs no admin rights. It only ever reads two registers.
//!
//! `synapse-sensor install | uninstall | once` must be run elevated.
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::Relaxed};
use std::time::Duration;

use synapse_lite::sensors::{CPU_TEMP_MAP, TempPublisher};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerW, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_STATUS,
    SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS, SetServiceStatus,
    StartServiceCtrlDispatcherW,
};

const SERVICE: &str = "SynapseLiteSensor";
/// Signed module from github.com/namazso/PawnIO.Modules 0.2.12 (LGPL-2.1).
static MODULE: &[u8] = include_bytes!("../../assets/pawnio/IntelMSR.bin");
const MSR_TEMPERATURE_TARGET: u64 = 0x1A2;
const MSR_PACKAGE_THERM_STATUS: u64 = 0x1B1;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// ------------------------------------------------------------------- PawnIO

type Open = unsafe extern "system" fn(*mut *mut c_void) -> i32;
type Load = unsafe extern "system" fn(*mut c_void, *const u8, usize) -> i32;
type Execute = unsafe extern "system" fn(
    *mut c_void, *const u8, *const u64, usize, *mut u64, usize, *mut usize) -> i32;

struct Msr {
    handle: *mut c_void,
    execute: Execute,
    tj_max: f32,
}

impl Msr {
    fn open() -> Result<Msr, String> {
        let dll = r"C:\Program Files\PawnIO\PawnIOLib.dll";
        unsafe {
            let lib = LoadLibraryExW(
                wide(dll).as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if lib.is_null() {
                return Err(format!("{dll}: not found"));
            }
            let sym = |n: &'static std::ffi::CStr| {
                GetProcAddress(lib, n.as_ptr().cast()).ok_or("PawnIOLib: missing export")
            };
            let open: Open = std::mem::transmute(sym(c"pawnio_open")?);
            let load: Load = std::mem::transmute(sym(c"pawnio_load")?);
            let execute: Execute = std::mem::transmute(sym(c"pawnio_execute")?);
            let mut handle = std::ptr::null_mut();
            let r = open(&mut handle);
            if r < 0 {
                return Err(format!("pawnio_open: {r:#x}"));
            }
            let r = load(handle, MODULE.as_ptr(), MODULE.len());
            if r < 0 {
                return Err(format!("pawnio_load: {r:#x}"));
            }
            let mut m = Msr { handle, execute, tj_max: 100.0 };
            let target = m.read(MSR_TEMPERATURE_TARGET).ok_or("cannot read TjMax")?;
            let tj = (target >> 16) & 0xFF;
            if !(70..=125).contains(&tj) {
                return Err(format!("implausible TjMax {tj}"));
            }
            m.tj_max = tj as f32;
            Ok(m)
        }
    }

    fn read(&self, msr: u64) -> Option<u64> {
        let (mut out, mut n) = (0u64, 0usize);
        let r = unsafe {
            (self.execute)(self.handle, c"ioctl_read_msr".as_ptr().cast(), &msr, 1, &mut out, 1, &mut n)
        };
        (r >= 0 && n == 1).then_some(out)
    }

    /// Package temperature: degrees below TjMax in bits 22:16.
    fn temp(&self) -> Option<f32> {
        let v = self.read(MSR_PACKAGE_THERM_STATUS)?;
        Some(self.tj_max - ((v >> 16) & 0x7F) as f32)
    }
}

// ------------------------------------------------------------------ service

static STOP: AtomicBool = AtomicBool::new(false);
static STATUS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

fn report(state: u32, exit: u32) {
    let s = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
        dwWin32ExitCode: exit,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: 0,
    };
    unsafe { SetServiceStatus(STATUS.load(Relaxed), &s) };
}

unsafe extern "system" fn control(code: u32) {
    if code == SERVICE_CONTROL_STOP || code == SERVICE_CONTROL_SHUTDOWN {
        STOP.store(true, Relaxed);
    }
}

unsafe extern "system" fn service_main(_: u32, _: *mut *mut u16) {
    let h = unsafe { RegisterServiceCtrlHandlerW(wide(SERVICE).as_ptr(), Some(control)) };
    STATUS.store(h as _, Relaxed);
    report(SERVICE_RUNNING, 0);
    let ok = publish().is_ok();
    report(SERVICE_STOPPED, if ok { 0 } else { 1 });
}

fn publish() -> Result<(), String> {
    let msr = Msr::open()?;
    let out = TempPublisher::new(CPU_TEMP_MAP).ok_or("shared memory")?;
    while !STOP.load(Relaxed) {
        if let Some(t) = msr.temp() {
            out.set(t);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Ok(())
}

// ------------------------------------------------------------------ install

fn install_dir() -> PathBuf {
    PathBuf::from(r"C:\Program Files\Synapse Lite")
}

/// Full path: this runs elevated, so never search PATH.
fn sc(args: &[&str]) -> bool {
    Command::new(r"C:\Windows\System32\sc.exe").args(args).status().is_ok_and(|s| s.success())
}

fn uninstall() {
    sc(&["stop", SERVICE]);
    std::thread::sleep(Duration::from_millis(1500));
    sc(&["delete", SERVICE]);
}

fn install() -> Result<(), String> {
    Msr::open()?; // do not install a service that cannot work
    uninstall();
    // A service binary must not live where an unprivileged program can replace it.
    let dir = install_dir();
    let exe = dir.join("synapse-sensor.exe");
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if !same(&me, &exe) {
        std::fs::copy(&me, &exe).map_err(|e| e.to_string())?;
    }
    let path = format!("\"{}\"", exe.display());
    if !sc(&["create", SERVICE, "binPath=", &path, "start=", "auto", "DisplayName=", "Synapse Lite Sensor"]) {
        return Err("sc create failed".into());
    }
    sc(&["failure", SERVICE, "reset=", "3600", "actions=", "restart/5000/restart/30000//"]);
    if sc(&["start", SERVICE]) { Ok(()) } else { Err("sc start failed".into()) }
}

fn same(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn main() {
    let r = match std::env::args().nth(1).as_deref() {
        Some("install") => install(),
        Some("uninstall") => {
            uninstall();
            Ok(())
        }
        Some("once") => Msr::open().map(|m| println!("TjMax {} C, package {:?} C", m.tj_max, m.temp())),
        _ => {
            let mut name = wide(SERVICE);
            let table = [
                SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(service_main) },
                SERVICE_TABLE_ENTRYW { lpServiceName: std::ptr::null_mut(), lpServiceProc: None },
            ];
            if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
                Err("run as: synapse-sensor install | uninstall | once".into())
            } else {
                Ok(())
            }
        }
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
