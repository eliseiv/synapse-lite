//! Host audio for the ЗВУК tab: the default playback endpoint (name, kind,
//! volume, mute, peak level), switching the default endpoint, and what can be
//! read of THX Spatial Audio.
//!
//! What Synapse's sound tab really drives on the Blade 16 (2024):
//! - «ГРОМКОСТЬ» is the Windows endpoint volume (IAudioEndpointVolume).
//! - THX Spatial Audio is an APO on the Realtek codec, the render endpoint
//!   «Speakers (Realtek(R) Audio Codec with THX Spatial Audio)». It is not a
//!   separate device: «Razer Clio Surround» (ROOT\THX_CAROL_VAD) is a virtual
//!   device for a USB product (1532:0570), not for the laptop.
//! - The header toggle, «НОРМАЛИЗАЦИЯ ЗВУКА» (THX DRC) and «ЧЕТКАЯ ПЕРЕДАЧА
//!   ГОЛОСА» (THX dialog enhancement) go through Razer's ThxV3Native.dll to the
//!   THX service VSSrv.exe (COM class CVSSrvTHXSettings), which feeds the APO
//!   and persists its state as JSON in HKCU\SOFTWARE\THX\SpatialAudio\UserState.
//!   On this machine VSSrv is disabled, so those settings can only be read.
//!
//! All functions block and may be called from any thread; COM is initialised
//! on the calling thread as needed (MTA, or whatever the thread already has).
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATEMASK_ALL, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    PKEY_AudioEndpoint_FormFactor, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::{BSTR, GUID, IUnknown, PCWSTR};

/// «Микшер громкости» link: the per-app volume page of Windows Settings.
pub const VOLUME_MIXER_URI: &str = "ms-settings:apps-volume";
/// Classic mixer, for systems without the Settings page.
pub const VOLUME_MIXER_EXE: &str = "sndvol.exe";
/// «Открыть свойства звука в Windows»: the classic Sound control panel.
pub const SOUND_PROPERTIES_CPL: &str = "mmsys.cpl";

/// Initialise COM once per thread. A thread that is already STA (the UI
/// thread, through OLE drag and drop) keeps its apartment; that is fine.
fn com() {
    thread_local!(static INIT: () = unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); });
    INIT.with(|_| {});
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    com();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()
}

fn default_device() -> Option<IMMDevice> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()
}

/// What the header strip shows for the output: «ДИНАМИК» or «ПОРТ ДЛЯ НАУШНИКОВ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Speakers,
    Headphones,
    Other,
}

impl OutputKind {
    /// From PKEY_AudioEndpoint_FormFactor (EndpointFormFactor values).
    pub fn from_form_factor(ff: u32) -> Self {
        match ff {
            1 => Self::Speakers,       // Speakers
            3 | 5 => Self::Headphones, // Headphones, Headset
            _ => Self::Other,
        }
    }
}

/// A render endpoint as Windows lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    /// MMDevice id, e.g. `{0.0.0.00000000}.{2671cac7-...}`.
    pub id: String,
    /// "Speakers (Realtek(R) Audio Codec with THX Spatial Audio)".
    pub name: String,
    /// DEVICE_STATE_* bits: 1 active, 2 disabled, 4 not present, 8 unplugged.
    pub state: u32,
    /// EndpointFormFactor: 1 speakers, 3 headphones, 5 headset, 9 digital...
    pub form_factor: u32,
}

impl Endpoint {
    pub fn kind(&self) -> OutputKind {
        OutputKind::from_form_factor(self.form_factor)
    }
    /// The codec endpoint carrying the THX Spatial Audio APO; Windows puts
    /// the driver's name, "... with THX Spatial Audio", into the friendly name.
    pub fn is_thx(&self) -> bool {
        self.name.contains("THX")
    }
}

fn describe(dev: &IMMDevice) -> Option<Endpoint> {
    unsafe {
        let p = dev.GetId().ok()?;
        let id = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        let state = dev.GetState().map(|s| s.0).unwrap_or(0);
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let get = |k: &PROPERTYKEY| store.GetValue(k).ok();
        let name = get(&PKEY_Device_FriendlyName)
            .and_then(|v| BSTR::try_from(&v).ok())
            .map(|b| String::from_utf16_lossy(&b))
            .unwrap_or_default();
        let form_factor = get(&PKEY_AudioEndpoint_FormFactor)
            .and_then(|v| u32::try_from(&v).ok())
            .unwrap_or(u32::MAX);
        Some(Endpoint { id, name, state, form_factor })
    }
}

/// Render endpoints: active only, or every one Windows remembers.
pub fn render_endpoints(all: bool) -> Vec<Endpoint> {
    let Some(e) = enumerator() else { return Vec::new() };
    let mask = if all { DEVICE_STATE(DEVICE_STATEMASK_ALL) } else { DEVICE_STATE_ACTIVE };
    let Ok(c) = (unsafe { e.EnumAudioEndpoints(eRender, mask) }) else { return Vec::new() };
    let n = unsafe { c.GetCount() }.unwrap_or(0);
    (0..n).filter_map(|i| describe(&unsafe { c.Item(i) }.ok()?)).collect()
}

/// The default playback endpoint (console role, what Windows Settings shows).
pub fn default_playback() -> Option<Endpoint> {
    describe(&default_device()?)
}

/// Header strip label for the current output.
pub fn output_kind() -> OutputKind {
    default_playback().map_or(OutputKind::Other, |e| e.kind())
}

fn endpoint_volume() -> Option<IAudioEndpointVolume> {
    unsafe { default_device()?.Activate(CLSCTX_ALL, None) }.ok()
}

/// Master volume of the default output, 0..=100.
pub fn volume() -> Option<u8> {
    let v = unsafe { endpoint_volume()?.GetMasterVolumeLevelScalar() }.ok()?;
    Some((v * 100.0).round().clamp(0.0, 100.0) as u8)
}

pub fn set_volume(level: u8) -> bool {
    let level = level.min(100) as f32 / 100.0;
    endpoint_volume().is_some_and(|v| unsafe { v.SetMasterVolumeLevelScalar(level, std::ptr::null()) }.is_ok())
}

pub fn muted() -> Option<bool> {
    unsafe { endpoint_volume()?.GetMute() }.ok().map(|b| b.as_bool())
}

pub fn set_muted(mute: bool) -> bool {
    endpoint_volume().is_some_and(|v| unsafe { v.SetMute(mute, std::ptr::null()) }.is_ok())
}

/// Peak level of what is playing, kept open for an audio-meter effect polled
/// at ~30 Hz. Bound to the default output at creation: recreate it when the
/// default device changes (peak() then returns 0). Use it on the thread that
/// made it.
pub struct PeakMeter(IAudioMeterInformation);

impl PeakMeter {
    pub fn new() -> Option<Self> {
        unsafe { default_device()?.Activate(CLSCTX_ALL, None) }.ok().map(Self)
    }

    /// 0.0..=1.0 across all channels; 0 on error (device gone).
    pub fn peak(&self) -> f32 {
        unsafe { self.0.GetPeakValue() }.unwrap_or(0.0)
    }
}

/// IPolicyConfig: undocumented but stable since Windows 7; this is how the
/// Sound control panel sets the default device. Only SetDefaultEndpoint is
/// used, the earlier slots just keep the vtable layout.
mod policy {
    #![allow(non_snake_case, dead_code)]
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::ERole;
    use windows::core::{HRESULT, IUnknown, PCWSTR, interface};

    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    unsafe trait IPolicyConfig: IUnknown {
        fn GetMixFormat(&self, id: PCWSTR, format: *mut *mut core::ffi::c_void) -> HRESULT;
        fn GetDeviceFormat(&self, id: PCWSTR, default: i32, format: *mut *mut core::ffi::c_void) -> HRESULT;
        fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(&self, id: PCWSTR, endpoint: *mut core::ffi::c_void, mix: *mut core::ffi::c_void) -> HRESULT;
        fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, def: *mut i64, min: *mut i64) -> HRESULT;
        fn SetProcessingPeriod(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
        fn GetShareMode(&self, id: PCWSTR, mode: *mut core::ffi::c_void) -> HRESULT;
        fn SetShareMode(&self, id: PCWSTR, mode: *mut core::ffi::c_void) -> HRESULT;
        fn GetPropertyValue(&self, id: PCWSTR, fx: i32, key: *const PROPERTYKEY, value: *mut core::ffi::c_void) -> HRESULT;
        fn SetPropertyValue(&self, id: PCWSTR, fx: i32, key: *const PROPERTYKEY, value: *mut core::ffi::c_void) -> HRESULT;
        fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
    }

    pub fn set_default(pc: &windows::core::IUnknown, id: PCWSTR, role: ERole) -> bool {
        use windows::core::Interface;
        pc.cast::<IPolicyConfig>().is_ok_and(|pc| unsafe { pc.SetDefaultEndpoint(id, role) }.is_ok())
    }
}

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Make `id` the default playback device for all three roles.
pub fn set_default_playback(id: &str) -> bool {
    com();
    let Ok(pc) = (unsafe { CoCreateInstance::<_, IUnknown>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) }) else {
        return false;
    };
    let w: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    [eConsole, eMultimedia, eCommunications]
        .into_iter()
        .all(|r| policy::set_default(&pc, PCWSTR(w.as_ptr()), r))
}

/// The active endpoint carrying THX Spatial Audio, preferring speakers.
pub fn thx_device() -> Option<String> {
    let mut v: Vec<_> = render_endpoints(false).into_iter().filter(Endpoint::is_thx).collect();
    v.sort_by_key(|e| e.kind() != OutputKind::Speakers);
    v.into_iter().next().map(|e| e.id)
}

/// Synapse's warning condition: THX effects only apply when the THX endpoint
/// is the default playback device.
pub fn thx_enabled() -> bool {
    default_playback().is_some_and(|e| e.is_thx())
}

/// The THX service VSSrv, which owns every THX setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Missing,
    Disabled,
    Stopped,
    Running,
}

pub fn thx_service() -> ServiceState {
    use windows_sys::Win32::System::Services::*;
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return ServiceState::Missing;
        }
        let name: Vec<u16> = "VSSrv".encode_utf16().chain(Some(0)).collect();
        let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG);
        let state = if svc.is_null() {
            ServiceState::Missing
        } else {
            let mut st: SERVICE_STATUS = std::mem::zeroed();
            let running = QueryServiceStatus(svc, &mut st) != 0 && st.dwCurrentState == SERVICE_RUNNING;
            let mut need = 0u32;
            let mut buf = vec![0u64; 1024]; // QUERY_SERVICE_CONFIGW + strings, aligned
            let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
            let disabled = QueryServiceConfigW(svc, cfg, 8192, &mut need) != 0
                && (*cfg).dwStartType == SERVICE_DISABLED;
            CloseServiceHandle(svc);
            match (running, disabled) {
                (true, _) => ServiceState::Running,
                (false, true) => ServiceState::Disabled,
                _ => ServiceState::Stopped,
            }
        };
        CloseServiceHandle(scm);
        state
    }
}

/// THX settings as the THX service last saved them. Read-only: the service
/// applies changes over COM, and editing its saved state behind its back has
/// no documented effect.
#[derive(Debug, Clone, PartialEq)]
pub struct ThxState {
    /// Header toggle: «THX SPATIAL AUDIO» on, «THX Стерео» off.
    pub spatial: bool,
    /// «НОРМАЛИЗАЦИЯ ЗВУКА» = THX dynamic range compression.
    pub normalization: bool,
    /// THX `drc_level`, raw (Synapse's 0-100 slider maps to it in Razer's DLL).
    pub normalization_level: f32,
    /// «ЧЕТКАЯ ПЕРЕДАЧА ГОЛОСА» = THX dialog enhancement.
    pub voice_clarity: bool,
    /// THX `dialog_enhancement`, raw.
    pub voice_clarity_level: f32,
}

/// Read the saved THX state (endpoint scope first, then user scope).
pub fn thx_state() -> Option<ThxState> {
    ["EndpointScope--VSOut", "UserScope"]
        .iter()
        .find_map(|v| reg_string(r"SOFTWARE\THX\SpatialAudio\UserState", v))
        .and_then(|j| parse_thx_state(&j))
}

fn parse_thx_state(json: &str) -> Option<ThxState> {
    Some(ThxState {
        spatial: json_field(json, "spatial_enabled")? == "true",
        normalization: json_field(json, "drc_enabled")? == "true",
        normalization_level: json_field(json, "drc_level")?.parse().ok()?,
        voice_clarity: json_field(json, "dialog_enhancement_enabled")? == "true",
        voice_clarity_level: json_field(json, "dialog_enhancement")?.parse().ok()?,
    })
}

/// Scalar value of a top-level `"key": value` pair; enough for THX's flat
/// JSON without a JSON dependency.
fn json_field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let rest = &json[json.find(&pat)? + pat.len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find([',', '\n', '\r', '}']).unwrap_or(rest.len());
    Some(rest[..end].trim().trim_matches('"'))
}

fn reg_string(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let k: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
    let n: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let mut size = 0u32;
    unsafe {
        let null = std::ptr::null_mut::<core::ffi::c_void>();
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), null, &mut size) != 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) != 0 {
            return None;
        }
        buf.truncate(buf.iter().position(|&c| c == 0).unwrap_or(buf.len()));
        Some(String::from_utf16_lossy(&buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(OutputKind::from_form_factor(1), OutputKind::Speakers);
        assert_eq!(OutputKind::from_form_factor(3), OutputKind::Headphones);
        assert_eq!(OutputKind::from_form_factor(5), OutputKind::Headphones);
        assert_eq!(OutputKind::from_form_factor(9), OutputKind::Other);
    }

    #[test]
    fn thx_json() {
        let j = "{\n \"sequence_number\": 6,\n \"spatial_enabled\": false,\n \"drc_enabled\": true,\n \"drc_level\": 20,\n \"emitter_positions\": {\n  \"L\": [\n   0\n  ]\n },\n \"dialog_enhancement_enabled\": false,\n \"dialog_enhancement\": 50,\n}";
        let s = parse_thx_state(j).unwrap();
        assert!(!s.spatial && s.normalization && !s.voice_clarity);
        assert_eq!((s.normalization_level, s.voice_clarity_level), (20.0, 50.0));
        // "dialog_enhancement" must not match "dialog_enhancement_enabled".
        assert_eq!(json_field(j, "dialog_enhancement"), Some("50"));
    }
}
