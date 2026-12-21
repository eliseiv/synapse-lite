//! CPU/GPU telemetry without admin rights or kernel drivers:
//! PDH counters for the CPU, the NVIDIA driver's own nvml.dll for the GPU.
use std::ffi::{CStr, c_char, c_void};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, FreeLibrary, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

/// Every field is `None` when the machine does not expose that sensor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    pub temp: Option<f32>,
    pub load: Option<f32>,
    pub mhz: Option<f32>,
    pub watts: Option<f32>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// --------------------------------------------------------------------- CPU

type Handle = *mut c_void;

pub struct Cpu {
    query: Handle,
    load: Option<Handle>,
    mhz: Option<Handle>,
    power: Option<Handle>,
}

impl Cpu {
    pub fn new() -> Option<Cpu> {
        let mut query: Handle = std::ptr::null_mut();
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let add = |path: &str| {
            let mut c: Handle = std::ptr::null_mut();
            let r = unsafe { PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut c) };
            (r == 0).then_some(c)
        };
        let cpu = Cpu {
            query,
            load: add(r"\Processor Information(_Total)\% Processor Time"),
            mhz: add(r"\Processor Information(_Total)\Actual Frequency"),
            power: add(r"\Energy Meter(RAPL_Package0_PKG)\Power"),
        };
        unsafe { PdhCollectQueryData(query) }; // rate counters need a baseline
        Some(cpu)
    }

    pub fn read(&self) -> Reading {
        unsafe { PdhCollectQueryData(self.query) };
        let get = |c: Option<Handle>| {
            let mut v: PDH_FMT_COUNTERVALUE = unsafe { std::mem::zeroed() };
            let r = unsafe {
                PdhGetFormattedCounterValue(c?, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v)
            };
            (r == 0).then(|| unsafe { v.Anonymous.doubleValue } as f32)
        };
        Reading {
            // Not from the ACPI zones: on this Blade they are constants (45.05 C
            // through a 100 % all-core load) and must never drive a fan.
            temp: cpu_temp(),
            load: get(self.load).map(|v| v.clamp(0.0, 100.0)),
            mhz: get(self.mhz).filter(|v| *v > 0.0),
            watts: get(self.power).map(|mw| mw / 1000.0).filter(|w| *w > 0.0),
        }
    }
}

impl Drop for Cpu {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

pub fn cpu_name() -> String {
    let (k, n) = (wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"), wide("ProcessorNameString"));
    let mut buf = [0u16; 128];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ,
            std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
    };
    if r != 0 {
        return "CPU".into();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).replace("(R)", "").replace("(TM)", "").trim().to_string()
}

// ---------------------------------------------------------- CPU temperature

/// Written by the `synapse-sensor` service. "Global" needs a privileged
/// creator, so an ordinary program cannot fake the sensor.
pub const CPU_TEMP_MAP: &str = r"Global\SynapseLite.CpuTemp";
/// Older readings mean the service died.
const STALE_MS: u64 = 5000;

/// One atomic word: low 16 bits = temperature in 0.1 C, the rest = tick count.
type Slot = std::sync::atomic::AtomicU64;

pub struct TempPublisher {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl TempPublisher {
    pub fn new(name: &str) -> Option<Self> {
        unsafe {
            // SYSTEM and admins: full access, everyone signed in: read only.
            let mut sd = std::ptr::null_mut();
            let sddl = wide("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)(A;;GR;;;AU)");
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
                return None;
            }
            let sa = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };
            let map = CreateFileMappingW(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 8, wide(name).as_ptr());
            let err = GetLastError();
            LocalFree(sd);
            if map.is_null() {
                return None;
            }
            let view = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8);
            if err == ERROR_ALREADY_EXISTS || view.Value.is_null() {
                CloseHandle(map);
                return None;
            }
            Some(TempPublisher { map, view })
        }
    }

    pub fn set(&self, temp: f32) {
        let v = (unsafe { GetTickCount64() } << 16) | (temp.max(0.0) * 10.0) as u64 & 0xFFFF;
        unsafe { &*(self.view.Value as *const Slot) }.store(v, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Drop for TempPublisher {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.map);
        }
    }
}

/// CPU package temperature from the sensor service, if it is running.
pub fn cpu_temp() -> Option<f32> {
    read_temp(CPU_TEMP_MAP)
}

fn read_temp(name: &str) -> Option<f32> {
    unsafe {
        let map = OpenFileMappingW(FILE_MAP_READ, 0, wide(name).as_ptr());
        if map.is_null() {
            return None;
        }
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 8);
        CloseHandle(map);
        if view.Value.is_null() {
            return None;
        }
        let v = (*(view.Value as *const Slot)).load(std::sync::atomic::Ordering::Relaxed);
        UnmapViewOfFile(view);
        decode(v, GetTickCount64())
    }
}

fn decode(v: u64, now: u64) -> Option<f32> {
    let temp = (v & 0xFFFF) as f32 / 10.0;
    (now.saturating_sub(v >> 16) < STALE_MS && (1.0..126.0).contains(&temp)).then_some(temp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publishes_to_reader() {
        let name = r"Local\SynapseLite.Test";
        assert_eq!(read_temp(name), None);
        let p = TempPublisher::new(name).unwrap();
        assert_eq!(read_temp(name), None); // nothing written yet
        p.set(66.0);
        assert_eq!(read_temp(name), Some(66.0));
        drop(p);
        assert_eq!(read_temp(name), None);
    }

    #[test]
    fn stale_reading_is_rejected() {
        let v = (10_000u64 << 16) | 660;
        assert_eq!(decode(v, 12_000), Some(66.0));
        assert_eq!(decode(v, 16_000), None);
    }
}

// --------------------------------------------------------------------- GPU

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

type Dev = *mut c_void;
type FnVoid = unsafe extern "C" fn() -> i32;
type FnByIndex = unsafe extern "C" fn(u32, *mut Dev) -> i32;
type FnName = unsafe extern "C" fn(Dev, *mut c_char, u32) -> i32;
type FnSel = unsafe extern "C" fn(Dev, u32, *mut u32) -> i32;
type FnU32 = unsafe extern "C" fn(Dev, *mut u32) -> i32;
type FnUtil = unsafe extern "C" fn(Dev, *mut Utilization) -> i32;

/// NOTE: polling NVML keeps the discrete GPU awake, so only hold a `Gpu`
/// while its data is actually needed.
pub struct Gpu {
    lib: Handle,
    shutdown: FnVoid,
    dev: Dev,
    temp: FnSel,
    clock: FnSel,
    power: FnU32,
    util: FnUtil,
    pub name: String,
}

impl Gpu {
    pub fn new() -> Option<Gpu> {
        unsafe {
            let lib = LoadLibraryExW(
                wide("nvml.dll").as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if lib.is_null() {
                return None;
            }
            let gpu = Self::init(lib);
            if gpu.is_none() {
                FreeLibrary(lib);
            }
            gpu
        }
    }

    unsafe fn init(lib: Handle) -> Option<Gpu> {
        unsafe {
            macro_rules! sym {
                ($name:literal, $t:ty) => {
                    std::mem::transmute::<_, $t>(GetProcAddress(lib, $name.as_ptr().cast())?)
                };
            }
            let init = sym!(c"nvmlInit_v2", FnVoid);
            let shutdown = sym!(c"nvmlShutdown", FnVoid);
            let by_index = sym!(c"nvmlDeviceGetHandleByIndex_v2", FnByIndex);
            let get_name = sym!(c"nvmlDeviceGetName", FnName);
            let temp = sym!(c"nvmlDeviceGetTemperature", FnSel);
            let clock = sym!(c"nvmlDeviceGetClockInfo", FnSel);
            let power = sym!(c"nvmlDeviceGetPowerUsage", FnU32);
            let util = sym!(c"nvmlDeviceGetUtilizationRates", FnUtil);
            if init() != 0 {
                return None;
            }
            let mut dev: Dev = std::ptr::null_mut();
            if by_index(0, &mut dev) != 0 {
                shutdown();
                return None;
            }
            let mut buf = [0 as c_char; 96];
            let name = if get_name(dev, buf.as_mut_ptr(), 96) == 0 {
                CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
            } else {
                "GPU".into()
            };
            Some(Gpu { lib, shutdown, dev, temp, clock, power, util, name })
        }
    }

    pub fn read(&self) -> Reading {
        let mut v = 0u32;
        let mut u = Utilization::default();
        unsafe {
            Reading {
                temp: ((self.temp)(self.dev, 0, &mut v) == 0).then_some(v as f32),
                mhz: ((self.clock)(self.dev, 0, &mut v) == 0).then_some(v as f32),
                watts: ((self.power)(self.dev, &mut v) == 0).then_some(v as f32 / 1000.0),
                load: ((self.util)(self.dev, &mut u) == 0).then_some(u.gpu as f32),
            }
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            (self.shutdown)();
            FreeLibrary(self.lib);
        }
    }
}
