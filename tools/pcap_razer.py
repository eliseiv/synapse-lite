"""List Razer 90-byte reports found in a USBPcap capture.

usage: python -I pcap_razer.py capture.pcap [--all]

Prints one line per report: time, device address, direction (SET = host to
device, GET = device reply), transaction id, class/id, size and arguments.
Repeated polling (same request again and again) is folded unless --all.
"""
import struct
import sys


def records(path):
    with open(path, 'rb') as f:
        data = f.read()
    off = 24
    while off + 16 <= len(data):
        sec, usec, incl, _ = struct.unpack_from('<IIII', data, off)
        off += 16
        yield sec + usec / 1e6, data[off:off + incl]
        off += incl


def razer_reports(pkt):
    if len(pkt) < 27:
        return
    hlen, _irp, _st, _fn, info, _bus, dev, ep, xfer = struct.unpack_from('<HQIHBHHBB', pkt, 0)
    payload = pkt[hlen:]
    to_device = not (info & 1)  # USBPcap: bit0 set = from device (FDO->PDO is 0)
    for start in range(0, max(0, len(payload) - 89)):
        r = payload[start:start + 90]
        if len(r) < 90 or r[5] > 80 or r[6] == 0 and r[7] == 0:
            continue
        crc = 0
        for b in r[2:88]:
            crc ^= b
        if crc == r[88] and r[1] != 0:
            yield dev, to_device, bytes(r)
            return


def main():
    path = sys.argv[1]
    show_all = '--all' in sys.argv
    t0 = None
    seen = {}
    for t, pkt in records(path):
        for dev, out, r in razer_reports(pkt):
            t0 = t0 or t
            key = (dev, out, r[1], r[6], r[7], r[8:8 + max(r[5], 1)])
            seen[key] = seen.get(key, 0) + 1
            if not show_all and seen[key] > 1:
                continue
            kind = 'SET' if out and r[0] == 0 else 'GET' if not out else 'set?'
            args = ' '.join(f'{b:02X}' for b in r[8:8 + min(max(r[5], 4), 32)])
            print(f'{t - t0:8.3f} dev{dev:<3} {kind:4} st={r[0]:02X} tid={r[1]:02X} '
                  f'{r[6]:02X}/{r[7]:02X} ds={r[5]:<3} {args}')


if __name__ == '__main__':
    main()
