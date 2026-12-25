# Razer HID protocol reference (Blade 16 2024 / Mouse Dock Pro + Basilisk V3 Pro / Laptop Cooling Pad)

Tags: **[SRC]** read in the cited source · **[PR]** open OpenRazer PR (USB captures, not merged) · **[INF]** inferred — verify on hardware.

None of our PIDs is in OpenRazer master: Blade 16 2024 (0x02B7) only in PRs #2744/#2827; Dock Pro (0x00A4) lighting is in master, mouse relay only in PRs #2804/#2817/#2937; Cooling Pad (0x0F43) lighting in PR #2798, fan control from third-party projects.

## Control endpoints found on this machine (src/bin/probe.rs, HidP_GetCaps)

| Device | Interface | Usage page / usage | Feature len |
|---|---|---|---|
| Mouse Dock Pro 00A4 (mouse via relay) | MI_00 | 0x01 / 0x02 | 91 |
| Blade 16 02B7 | MI_02 | 0x01 / 0x02 | 91 |
| Cooling Pad 0F43 | MI_00 | 0x0C / 0x01 | 91 |

## 0. Transport

90-byte report, sent as 91 bytes on Windows (leading report id 0) via `HidD_SetFeature` → wait → `HidD_GetFeature`.

| off | field | notes |
|---|---|---|
| 0 | status | send 0; reply 01 busy, 02 ok, 03 fail, 04 timeout, 05 not supported |
| 1 | transaction_id | per device/command, see tables |
| 2-3 | remaining_packets | BE, 0 |
| 4 | protocol_type | 0 |
| 5 | data_size | # arg bytes (≤80) |
| 6 | command_class | |
| 7 | command_id | bit7 = get |
| 8-87 | args[80] | |
| 88 | crc | XOR of bytes 2..=87 |
| 89 | reserved | 0 |

Validate reply class/id match; retry up to 5× at 10 ms; status 01 (busy) is treated as ok by OpenRazer. [SRC razercommon.c]

Waits between SET and GET: Blade ~1 ms; dock own commands 600 µs; mouse via dock relay 31 ms; cooling pad ~1 ms (macOS tool: 50 ms between commands). Blade EC ignores packets sent too fast.

Common: firmware `00/81` ds 2 → args[0].args[1]; serial `00/82` ds 0x16; device mode set `00/04 [mode,0]` (0 normal, 3 driver), get `00/84`.

Extended matrix (class 0F): effect `0F/02` args `[varstore=01, led, effect, …]`:
none ds6 `[vs,led,00]`; static ds9 `[vs,led,01,00,00,01,R,G,B]`; breathing random ds6 `[vs,led,02]`, single ds9 `[vs,led,02,01,00,01,RGB]`, dual ds0C `[vs,led,02,02,00,02,RGB,RGB]`; spectrum ds6 `[vs,led,03]`; wave ds6 `[vs,led,04,dir,0x28]`; reactive ds9 `[vs,led,05,00,speed1-4,01,RGB]`; starlight `[vs,led,07,00,speed,…]`; custom apply ds0C `[00,00,08]`.
Brightness set `0F/04` ds3 `[vs,led,0-255]`, get `0F/84` → args[2]. Custom row `0F/03` `[00,00,row,start,stop,RGB…]`.
LED ids: ZERO 00, SCROLL_WHEEL 01, BATTERY 03, LOGO 04, BACKLIGHT 05.

## 1. Blade 16 2024 (RZ09-0510, 0x02B7)

transaction_id 0x1F (razer-laptop-control) or 0xFF (OpenRazer lighting) — both reportedly accepted [INF].

Power / fan (class 0D) [SRC razer-laptop-control device.rs, rnd-ash fancontrol.c, librazerblade]:

| fn | cmd | ds | args | reply |
|---|---|---|---|---|
| get power | 0D/82 | 4 | `[00,zone,00,00]` | args[2] mode, args[3] manual-fan flag |
| set power | 0D/02 | 4 | `[00,zone,mode,manual?1:0]` | |
| set fan rpm | 0D/01 | 3 | `[00,zone,rpm/100]` | |
| get fan | 0D/81 | 3 | `[00,zone,00]` | args[2]×100 (likely target, not tach) |
| get boost | 0D/87 | 3 | `[00,1=CPU/2=GPU,00]` | args[2] |
| set boost | 0D/07 | 3 | `[00,1/2,level]` | |

zone 1 and 2 (always write both). Modes: 0 Balanced, 1 Gaming, 2 Creator, 3 Silent, 4 Custom. CPU boost 0 Low,1 Med,2 High,3 Boost; GPU 0 Low,1 Med,2 High. Fan range (Blade 16 2023) 2200–5000 RPM.
Sequences: preset → set power zone1, zone2. Custom → power z1 mode 4, CPU boost, GPU boost, power z2 (no manual fan in custom). Manual fan → per zone: set power flag=1 then set rpm. Auto fan → set power flag=0.

Battery Health Optimizer: set `07/12` ds1 `[(en<<7)|threshold]` (50–80 step 5); get `07/92` → args[0].

Keyboard (6×16): brightness `0E/04 [01,v]` / get `0E/84 [01]`→args[1]; alt `03/03 [01,05,v]` / `03/83`→args[2].
Effects `03/0A`: none `[00]`, wave `[01,dir]`, reactive `[02,spd,RGB]`, breathing `[03,type,RGB,RGB]`, spectrum `[04]`, custom `[05,00]`, static `[06,RGB]`.
Custom row `03/0B` ds 0x46 `[FF,row,start,stop,RGB…]`, apply `03/0A [05,00]`.
**0x02B7 ignores static 03/0A** — Synapse paints a custom frame (6 rows × 16 cols, tid 0xFF) + apply; resend on busy. [PR #2827]
Logo: `03/00 [01,04,on]`, get `03/80`. Presence of logo LED on this model unknown.

## 2. Mouse Dock Pro (0x00A4) + Basilisk V3 Pro

Mouse PIDs: wired 0x00AA, dongle 0x00AB, BT 0x00AC. With dock only 0x00A4 enumerates.
Everything goes to dock MI_00; **transaction_id selects the target** [PR]:
- 0x1F — RF relay to the mouse (mouse command set, 31 ms wait)
- 0xFF — dock's own LEDs/system (lighting, device mode, fw, serial)
- 0x3F — dock system queries (slots 00/BF, unpair, scan)

Interface 1 input reports: `05 09 <03 up|02 down>` RF link; `05 02 xh xl yh yl` DPI after button press.

Slot query `00/BF` ds 0x1F tid 0x3F → args[0] count, then per slot `[avail, pidH, pidL]` (0xFFFF empty). E.g. `01 01 00 AB`.

Basilisk V3 Pro (tid 0x1F):

| fn | set | get | encoding |
|---|---|---|---|
| DPI | 04/05 ds7 `[01,Xh,Xl,Yh,Yl,0,0]` | 04/85 ds7 `[01]` → args[1..5] | BE, 100–30000 |
| DPI stages | 04/06 ds 0x26 `[01,active,count,(idx,Xh,Xl,Yh,Yl,0,0)×n]` | 04/86 ds 0x26 `[01]` | ≤5 stages; reply records from args[4], 7 bytes each |
| poll (HyperPolling, dock) | 00/40 ds2 `[00,code]` | 00/C0 ds1 → args[1] | 01=8000,02=4000,04=2000,08=1000,10=500,20=250,40=125 |
| poll (plain) | 00/05 ds1 `[01=1000/02=500/08=125]` | 00/85 → args[0] | fallback if 05 |
| battery | — | 07/80 ds2 → args[1] | ×100/255 % |
| charging | — | 07/84 ds2 → args[1] | 0/1 |
| idle timer | 07/03 ds2 `[Th,Tl]` | 07/83 → args[0..2] | BE seconds 60–900 |
| low battery | 07/01 ds1 `[raw]` | 07/81 → args[0] | raw=%×255/100, 0x0C–0x3F; **tid 0xFF** |

LEDs: ZERO 00, wheel 01, logo 04; underglow strip only via custom frame. Matrix 1×13 (col 0 wheel, 1 logo, 2–12 strip [INF]). Custom: `0F/03 [00,00,00,0,12,RGB×13]` then `0F/02 [00,00,08]`.

Dock LEDs: 1×8 (or 9), LED ZERO, tid 0xFF. Wave direction inverted (`dir^3`). Before hardware effects send device mode `00/04 [00,00]` (tid 0xFF per PR #2807). Static quirk: mode normal → static (0xFF) → `0F/02 ds6 [00,00,08]` (0x1F) → static again.

## 3. Laptop Cooling Pad (RC21-02300, 0x0F43)

Sources agree byte-for-byte: Benson5650/FanControl.RazerCoolingPadPlugin, hbmartin/razer-cooling-pad-mac, xylogg/razer-cooling-pad-linux.

| fn | tid | cmd | ds | args |
|---|---|---|---|---|
| set fan | 0x02 | 0D/01 | 3 | `[01,05,rpm/50,00]` — 500–3200 rpm, 50 rpm steps |
| fan off | 0x02 | 0D/10 | 3 | `[00,06,00,00]` |
| read fan | — | plain GetFeature | — | buffer[11..13] LE ×50 (commanded value) |
| lighting | 0x1F | extended matrix, LED ZERO | | 18-LED strip |
| brightness | 0x1F | 0F/04 / 0F/84 | 3 | `[01,00,v]` (brightness may persist at 0 — set first) |

## 4. Coexistence with Synapse

Feature reports generally work while Synapse runs [INF]. Races: Synapse polling between our SET and GET → always validate class/id and retry. Synapse re-applies its profiles (e.g. on AC change) and will override us. Do not run dock pairing scans while Synapse is active.

## Sources
- OpenRazer driver/daemon: github.com/openrazer/openrazer (razercommon.*, razerchromacommon.c, razerkbd/mouse/accessory_driver.*); PRs #2744 #2827 #2798 #2804 #2807 #2817 #2937
- github.com/Razer-Linux/razer-laptop-control-no-dkms (device.rs, cli.rs, laptops.json)
- github.com/rnd-ash/razer-laptop-control, github.com/Meetem/librazerblade
- OpenRGB Controllers/RazerController
- github.com/xylogg/razer-cooling-pad-linux, github.com/hbmartin/razer-cooling-pad-mac, github.com/Benson5650/FanControl.RazerCoolingPadPlugin

## 5. Temperatures (verified on this machine, 2026-12-15)

- ACPI zones `TZRZ` and `TZ00` are constants: 45.05 C through a 12 s 100 % all-core load. Do not use them.
- GPU: `nvml.dll`, no admin. Polling keeps the discrete GPU awake and costs ~20 MB in the process.
- CPU: MSR 0x1B1 (bits 22:16 = degrees below TjMax), TjMax = MSR 0x1A2 bits 23:16, read through the
  PawnIO driver (SYSTEM/admin only) by the `synapse-sensor` service, published in `Global\SynapseLite.CpuTemp`.
  Verified 2026-12-15: 61-71 C live readings, Synapse showed 66 C.
- `assets/pawnio/IntelMSR.bin`: PawnIO.Modules 0.2.12, LGPL-2.1 (see COPYING).
- Fan curve written live to the pad: `0D/01` accepted (48 C -> 1200 rpm) while Synapse was running.

## 6. Lighting (2026-12-15)

- Every device reports its effect: `0F/82` ds 9 `[01,led]` -> same layout as the set command.
- Read-back is NOT proof of what is shown. Blade 16: firmware static (`03/0A 06`, `0F/02`) always shows green
  but reports the requested colour (OpenRazer PR #2827, same model).
- Blade 16 static colour, confirmed by eye on 2026-12-15: HID LampArray, MI_03, usage page 0x59, 79 lamps,
  51-byte feature reports: `06 00` (host control), `05 01 0000 4E00 R G B FF` (range update). Survives typing,
  Fn keys work. `06 01` returns control to the firmware effects. Test tool: `lamp fill R G B`, `lamp auto`.
- LampArray attributes (src/lamps.rs, `lamp geo`, 2026-12-17): 79 lamps, kind 1 (keyboard), bounding box
  287 x 110 x 15 mm, min update interval 33333 us; every lamp: purpose control, 255 levels per channel,
  programmable, update latency 1000 us, input binding = HID key usage. Lamp centres x 10..276 mm, y 10..103 mm
  in 6 rows (ids 0-14 Esc..F12/Del, 15-28, 29-42, 43-55, 56-67, 68-78); no lamp for the space bar.
  LampMultiUpdate (report 4, 8 lamps each, last one flagged complete): a 79-lamp frame is 10 reports, ~6.7 ms.
- Rejected: Razer custom frame (`03/0B` rows + `03/0A [05,00]`). It needs device mode 3 to show; after returning
  to mode 0 a key press turns the keys white, and staying in mode 3 disables several Fn keys.
- Dock LED id is 0F. Writes to LED 00 work, but `0F/84` for LED 00 always reads 0 (not "off").
- Mouse: `0F/84` fails for LED 00; read zones 01, 04 or 0A.
- Dock: do not send the OpenRazer `0F/02 [00,00,08]` step with tid 0x1F, that goes to the mouse.

## 7. Blade performance modes (Synapse logs + read-back, 2026-12-15)

Synapse sends `0D/02 [00, zone, mode, manual]` for zones 1 and 2 with mode values Balanced 0, Turbo 1,
Custom 4, Silent 5 (HyperBoost 7 needs the cooling pad). Mode 2 (Creator) and 3 are not used by Synapse on
this model. Verified: 5, 1, 0 each read back from both zones. Fan range in Synapse: 3300-5400 rpm, default 4300.
Not yet known (need a USB capture of Synapse): GPU MUX mode, native display mode, local dimming, trackpad
on/off, max-fan mode, Fn primary key, THX audio settings.

## 8. USB capture of Synapse (2026-12-17, USBPcap, tools/usb-capture.ps1 + tools/pcap_razer.py)

Blade 16 (bus device 3):
- Performance: `0D/02 [01, zone, mode, manual]`, `0D/07 [01, 1=CPU|2=GPU, level]` — first byte 01.
- «Режим максимальной скорости вращения вентиляторов»: get `07/8F` -> `08`; set `07/0F [0A]` on, `[08]` off
  (bit 0x02).
- `00/58 [01 01 0F 43]`: the laptop is told the cooling pad (PID 0F43) is present (HyperBoost link).
- Not USB at all: Fn primary key (software remap of F1-F12), trackpad on/off (I2C touchpad; Windows
  toggle, state in HKCU\...\PrecisionTouchPad\Status Enabled), GPU mode (this Advanced Optimus SKU only links to
  the NVIDIA Control Panel), THX audio (ThxV3Native.dll, host APO).
- Synapse background traffic: keyboard custom frame `03/0B` rows every 5 s; cooling pad `0D/01` every 1 s
  (its own fan curve); dock/mouse `0F/03` frames.

## 9. Mouse through the dock: second capture (2026-12-17) and live checks

All relayed to the mouse (dock tid < 0x80; we use 0x1F):
- Low-power threshold: `07/01 [raw]`, raw = round(% x 2.55) (50 % = 0x80, 30 % = 0x4D); read `07/81`.
  Accepts 5-100 % (checked: 50, 100, 5 read back). Earlier code sent it with tid 0xFF, i.e. to the dock.
- Polling: `00/40 [01, code]`, read `00/C0 [01]` -> args[1]. Synapse sends first byte 01.
- Smart tracking: `0B/03 [00 04 01]` first, then symmetric `0B/0B [00 04 01 d]` (d 0/1/2 = НИЗКАЯ/Средняя/ВЫСОКАЯ)
  or asymmetric `0B/0B [00 04 04 00]` + `0B/05 ds10 [00 04 lift-1 land-1]`. Read mode/distance with `0B/8B [00 04]`;
  lift-off/landing cannot be read back (`0B/85` always returns `00 04 01 00`).
- Pairing scan: `00/46 [01]` over the relay; the paired mouse drops off, the dock reports on interface 1
  `05 37 status count {pidH pidL edH edL}*` (status 1 start, 2 end ~10 s later), then the paired mouse reconnects.
  Checked with our code: found 00AB, mouse back. Synapse's «ОТМЕНИТЬ СОПРЯЖЕНИЕ» sent nothing in this capture;
  our unpair (00/42, OpenRazer PR #2807) and pair sequence remain untested.

## 10. Third capture (2026-12-17, evening): keyboard colour, mouse buttons, fan speed

**Keyboard static colour (Blade 16, PID 02B7).** Synapse never touches the HID
LampArray. It sends one legacy frame per key row, `03/0B ds=52
[FF, row 0..5, 00, 0F, 16 x RGB]` (column 0 has no keys and stays black), then
`03/0A [05 00]` (custom mode), and repeats the frames every 5 s. A colour change is
animated (several frames 30 ms apart). Frames follow the brightness command `03/03`.
While the LampArray is in host control (`06 00`), the keyboard ignores everything:
LampArray updates, `0F/02` effects and frames alike stay white; brightness still
works. Give it back with `06 01`. Synapse could not colour the keyboard either while
our tray held host control.

**Mouse buttons that the host carries out.** The Basilisk V3 Pro reports DPI
up/down and scroll-mode presses on the dock's interface 1 (report 04): `04 52`
(DPI up), `04 54` (wheel mode), and `04 00` on release. `04 53` (DPI down) is
assumed. Synapse answers with `04/06` (stages, new active stage, cycling round the
end) or `02/14 [01, free_spin]`. The mouse then confirms the wheel mode with
`05 39 <mode>`. Without a host program these buttons do nothing.

**Fan speed in the pad's CPU/GPU cards.** Synapse's `SystemStats.fanSpeed` values
are uneven numbers (1484, 1699, …). This is the cooling pad's target speed,
interpolated on the active curve. The pad is only ever sent `0D/01` (set) and never
read. The laptop's own fan queries (`0D/81`, `0D/88`, …) return constants (the last
set value or a model value) and do not track the real speed.

**When the mouse handles DPI itself** (after Synapse has run, its on-board mapping
makes the button act on the mouse), the dock reports the new value on interface 1
as `05 02 <X hi> <X lo> <Y hi> <Y lo>`, and a wheel-mode change as `05 39 <mode>`.
The tray shows the DPI notice for both paths.

## 11. Commands for other programs (2026-12-18)

`synapse-lite.exe --cmd <command>` sends one line to the running tray over the
named pipe `\\.\pipe\SynapseLite` (current user only, no admin rights). The tray
answers with one line, `ok …` or `error …`, which the client prints. The exit code
is 0 on `ok` and 1 otherwise. A program can also write the line to the pipe itself.

| command | effect |
|---|---|
| `lights off` / `lights on` | every device dark / back (the tray's own dimming, not saved) |
| `lights <0-100>` | brightness of every device, saved |
| `pad-fan <500-3200>` | pad fixed speed (preset band chosen by the speed), saved |
| `pad-fixed low\|medium\|high` | pad fixed preset, saved |
| `pad-preset quiet\|balanced\|performance` | pad smart curve, saved |
| `pad-off` | pad speed back to its own button |
| `perf silent\|balanced\|turbo\|custom` | laptop mode for the current power source |
| `blade-fan auto\|max\|<3300-5400>` | laptop fan, balanced/turbo only (as Synapse) |
| `status` | `lights=… pad=… perf=… laptop=… dock=… pad_connected=… mouse_battery=…` |

## 12. Sleep and a switched-off pad (2026-12-19)

**Dock lit during hibernation.** The dock hangs on the USB hub inside the cooling pad
and keeps its power while the laptop is off. Brightness 0 written with `0F/04 [01, 0F, 00]`
is stored. The tray, however, applied the saved settings (brightness 255) again whenever a
device reconnected, and did not darken it again because it was already marked as dark. Now
every re-apply is followed by brightness 0 while the lights are meant to be off, and
brightness 0 is sent once more on suspend / session end. `%APPDATA%\synapse-lite\power.log`
records display, sleep and resume events with the dock's brightness read back.

**Pad switched off.** It stays on USB, answers and accepts every command; only its speed
`0D/81 [01, 05]` reads 0 although 500 rpm or more was set (measured on 2026-12-18 with the
fans standing still). Three such readings in a row = off: the window hides the pad, and
`--cmd status` says `pad_connected=false`.

**DPI reports on wake-up (2026-12-21).** The mouse sends `05 02 <X> <Y>` also when it
wakes up, not only on a stage change. The tray reads the DPI (`04/85 [00]`) when the mouse
is first linked, shows the notice only for a different value, and treats a report that
arrives before anything is known as a wake-up. Every report goes to `power.log`. A DPI set
by the host (`04/06`) causes no report.

**Keyboard white again (2026-12-23).** `0F/82 [00, 05]` said custom mode (08) both when the
keys were white and when they were green, and `03/8A` always answers 06, so neither shows
the fault. Changing the performance mode and restarting the tray do not cause it. Giving the
LampArray back (`06 01`) and sending `03/0A [05 00]` with new frames cures it. The tray now
repeats all of that every 4 s instead of the frames alone (`Blade::hold_effect`); a keyboard
forced white through the LampArray turns back by itself.

**Hibernation resets the Blade (2026-12-23).** After waking, the laptop was in Turbo and at
full keyboard brightness whatever had been set. The tray sets the saved mode and brightness
again for 20 s after waking; later changes are taken as Fn keys and saved.

## 13. Mouse charging on the dock (2026-12-25)

Synapse draws the charging lighting itself, the same on mouse and dock, from
`chargingEffect` in its `DeviceManifest_164_0.json`: 0-24 % red `FF0000`, 25-49 % `FF4500`,
50-74 % yellow `FFFF00`, 75-99 % green `00FF00`, all breathing; 100 % steady green. One
breath lasts 7000 ms (its log): dark to 25 %, up to 50 %, full to 75 %, down to 100 %.
"On the dock" is `07/84` = 1. Meanwhile the mouse is in driver mode (`00/04 [03 00]`) and
both devices in custom mode (`0F/02 [00 00 08]`) with `0F/03` frames. In normal mode the
mouse shows its own fast blinking. `0F/90` / `0F/10` is «LED Charging Effect Control»
(reads 1; its values are not known, not used).

To try it without a flat battery: `SYNAPSE_LITE_FAKE_BATTERY=10 synapse-lite.exe --tray`.
