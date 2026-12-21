//! Razer 90-byte feature-report protocol over Windows HID (see docs/protocol.md).
use std::ffi::CStr;
use std::fmt;
use std::thread::sleep;
use std::time::Duration;

use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HidD_FreePreparsedData, HidD_GetFeature, HidD_GetPreparsedData, HidD_SetFeature,
    HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

pub const VID_RAZER: u16 = 0x1532;
pub const PID_BLADE16_2024: u16 = 0x02B7;
pub const PID_MOUSE_DOCK_PRO: u16 = 0x00A4;
pub const PID_COOLING_PAD: u16 = 0x0F43;

pub const REPORT_LEN: usize = 90;
const BUF_LEN: usize = REPORT_LEN + 1; // + report id

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    New,
    Busy,
    Ok,
    Fail,
    Timeout,
    NotSupported,
    Unknown(u8),
}

impl From<u8> for Status {
    fn from(b: u8) -> Self {
        match b {
            0 => Status::New,
            1 => Status::Busy,
            2 => Status::Ok,
            3 => Status::Fail,
            4 => Status::Timeout,
            5 => Status::NotSupported,
            x => Status::Unknown(x),
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Open(String),
    SetFeature(u32),
    GetFeature(u32),
    Status(Status),
    Mismatch,
    Lamps(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Open(p) => write!(f, "cannot open {p}"),
            Error::SetFeature(e) => write!(f, "HidD_SetFeature failed (win32 error {e})"),
            Error::GetFeature(e) => write!(f, "HidD_GetFeature failed (win32 error {e})"),
            Error::Status(s) => write!(f, "device status {s:?}"),
            Error::Lamps(e) => write!(f, "keyboard lamps: {e}"),
            Error::Mismatch => write!(f, "reply does not match request (another app talking to device?)"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// One 90-byte Razer report.
#[derive(Clone)]
pub struct Report(pub [u8; REPORT_LEN]);

impl Report {
    pub fn new(tid: u8, class: u8, id: u8, data_size: u8, args: &[u8]) -> Self {
        let mut r = [0u8; REPORT_LEN];
        r[1] = tid;
        r[5] = data_size;
        r[6] = class;
        r[7] = id;
        r[8..8 + args.len()].copy_from_slice(args);
        r[88] = crc(&r);
        Report(r)
    }
    pub fn status(&self) -> Status {
        self.0[0].into()
    }
    pub fn class(&self) -> u8 {
        self.0[6]
    }
    pub fn id(&self) -> u8 {
        self.0[7]
    }
    pub fn args(&self) -> &[u8] {
        &self.0[8..88]
    }
}

impl fmt::Debug for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "[{:?} tid={:02X} {:02X}/{:02X} ds={}] {:02X?}",
            self.status(),
            self.0[1],
            self.class(),
            self.id(),
            self.0[5],
            &self.args()[..(self.0[5] as usize).clamp(4, 80)]
        )
    }
}

pub fn crc(r: &[u8; REPORT_LEN]) -> u8 {
    r[2..88].iter().fold(0, |a, b| a ^ b)
}

/// Open handle to a device's 91-byte control collection.
pub struct Device {
    handle: HANDLE,
    pub pid: u16,
    pub path: String,
}

unsafe impl Send for Device {}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

fn open_path(path: &CStr) -> Option<HANDLE> {
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    // Mouse/keyboard collections are opened exclusively by Windows; feature
    // IOCTLs still work on a handle with zero access rights.
    for access in [GENERIC_READ | GENERIC_WRITE, 0] {
        let h = unsafe {
            CreateFileW(
                wide.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if h != INVALID_HANDLE_VALUE {
            return Some(h);
        }
    }
    None
}

fn feature_len(h: HANDLE) -> u16 {
    unsafe {
        let mut pp: PHIDP_PREPARSED_DATA = std::mem::zeroed();
        if HidD_GetPreparsedData(h, &mut pp) == 0 {
            return 0;
        }
        let mut c: HIDP_CAPS = std::mem::zeroed();
        let ok = HidP_GetCaps(pp, &mut c) >= 0;
        HidD_FreePreparsedData(pp);
        if ok { c.FeatureReportByteLength } else { 0 }
    }
}

impl Device {
    /// Find the control collection (feature report length 91) of the given PID.
    pub fn open(api: &hidapi::HidApi, pid: u16) -> Option<Device> {
        api.device_list()
            .filter(|d| d.vendor_id() == VID_RAZER && d.product_id() == pid)
            .find_map(|d| {
                let h = open_path(d.path())?;
                if feature_len(h) as usize == BUF_LEN {
                    Some(Device { handle: h, pid, path: d.path().to_string_lossy().into_owned() })
                } else {
                    unsafe { CloseHandle(h) };
                    None
                }
            })
    }

    pub fn set_feature(&self, r: &Report) -> Result<()> {
        let mut buf = [0u8; BUF_LEN];
        buf[1..].copy_from_slice(&r.0);
        let ok = unsafe { HidD_SetFeature(self.handle, buf.as_mut_ptr().cast(), BUF_LEN as u32) };
        if ok == 0 {
            return Err(Error::SetFeature(last_error()));
        }
        Ok(())
    }

    pub fn get_feature(&self) -> Result<Report> {
        let mut buf = [0u8; BUF_LEN];
        let ok = unsafe { HidD_GetFeature(self.handle, buf.as_mut_ptr().cast(), BUF_LEN as u32) };
        if ok == 0 {
            return Err(Error::GetFeature(last_error()));
        }
        let mut r = [0u8; REPORT_LEN];
        r.copy_from_slice(&buf[1..]);
        Ok(Report(r))
    }

    /// Send a request without reading a reply (frames: Synapse never reads them).
    pub fn send(&self, req: &Report) -> Result<()> {
        let _bus = BusLock::acquire();
        self.set_feature(req)?;
        sleep(Duration::from_millis(2));
        Ok(())
    }

    /// Send a request and read the matching reply, retrying on busy / mismatch.
    pub fn transact(&self, req: &Report, wait: Duration) -> Result<Report> {
        let _bus = BusLock::acquire();
        let mut last = Error::Mismatch;
        for _ in 0..5 {
            self.set_feature(req)?;
            sleep(wait);
            let rep = self.get_feature()?;
            if rep.class() != req.class() || rep.id() != req.id() {
                last = Error::Mismatch;
            } else {
                match rep.status() {
                    Status::Ok => return Ok(rep),
                    Status::Busy | Status::New => last = Error::Status(rep.status()),
                    s => return Err(Error::Status(s)),
                }
            }
            sleep(Duration::from_millis(10));
        }
        Err(last)
    }
}

/// A device has a single reply buffer, so the tray and the settings window
/// (separate processes) must not interleave their SET/GET pairs.
struct BusLock(HANDLE);

impl BusLock {
    fn acquire() -> BusLock {
        let name: Vec<u16> = "Local\\SynapseLite.HID\0".encode_utf16().collect();
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if !h.is_null() {
                WaitForSingleObject(h, 2000);
            }
            BusLock(h)
        }
    }
}

impl Drop for BusLock {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ReleaseMutex(self.0);
                CloseHandle(self.0);
            }
        }
    }
}

fn last_error() -> u32 {
    unsafe { windows_sys::Win32::Foundation::GetLastError() }
}
