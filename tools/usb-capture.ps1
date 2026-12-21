# Run elevated. Records every USBPcap interface into numbered parts.
#   file "next" beside this script  -> close the current part, start the next
#   file "stop"                     -> close and exit
#   file "no-restart"               -> skip restarting the USB root hubs first
# The USBPcap filter attaches when a root hub is restarted (or after a reboot).
param([string]$Dir = (Split-Path -Parent $MyInvocation.MyCommand.Path))
$log = Join-Path $Dir 'capture.log'
"start $(Get-Date -Format o)" | Out-File $log -Encoding utf8

if (-not (Test-Path (Join-Path $Dir 'no-restart'))) {
    $hubs = Get-PnpDevice -PresentOnly -Class USB | Where-Object InstanceId -like 'USB\ROOT_HUB*'
    foreach ($hub in $hubs.InstanceId) {
        & "$env:SystemRoot\System32\pnputil.exe" /restart-device $hub 2>&1 | Out-File $log -Append -Encoding utf8
    }
    Start-Sleep -Seconds 8
}

$exe = 'C:\Program Files\USBPcap\USBPcapCMD.exe'
$part = 0
while ($true) {
    $part++
    $procs = foreach ($n in 1..4) {
        $out = Join-Path $Dir ("part{0:D2}_usbpcap{1}.pcap" -f $part, $n)
        Start-Process $exe -ArgumentList "-d \\.\USBPcap$n -o `"$out`" -A" -WindowStyle Hidden -PassThru
    }
    "part $part $(Get-Date -Format o)" | Out-File $log -Append -Encoding utf8
    while (-not (Test-Path (Join-Path $Dir 'stop')) -and -not (Test-Path (Join-Path $Dir 'next'))) {
        Start-Sleep -Milliseconds 300
    }
    Start-Sleep -Milliseconds 800
    $procs | Where-Object { -not $_.HasExited } | ForEach-Object { Stop-Process -Id $_.Id -Force }
    Remove-Item (Join-Path $Dir 'next') -ErrorAction SilentlyContinue
    if (Test-Path (Join-Path $Dir 'stop')) { break }
}
"stopped $(Get-Date -Format o)" | Out-File $log -Append -Encoding utf8
