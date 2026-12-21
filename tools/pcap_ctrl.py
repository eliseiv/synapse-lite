"""List every USB control request (setup packet) in a USBPcap capture, with the
data stage when present. usage: python -I pcap_ctrl.py capture.pcap [device]"""
import struct
import sys
from collections import Counter

sys.path.insert(0, __import__('os').path.dirname(__file__))
from pcap_razer import records  # noqa: E402


def main():
    want = int(sys.argv[2]) if len(sys.argv) > 2 else None
    counts = Counter()
    last_setup = {}
    for t, pkt in records(sys.argv[1]):
        if len(pkt) < 27:
            continue
        hlen, irp, _st, _fn, info, _bus, dev, ep, xfer = struct.unpack_from('<HQIHBHHBB', pkt, 0)
        if want is not None and dev != want:
            continue
        payload = pkt[hlen:]
        if xfer == 2 and hlen >= 28:
            stage = pkt[27]
            if stage == 0 and len(payload) >= 8:
                last_setup[irp] = payload[:8]
                key = (dev, payload[:8].hex(' '))
                counts[key] += 1
            elif stage == 1 and payload and irp in last_setup:
                key = (dev, last_setup[irp].hex(' '), 'data ' + payload[:24].hex(' '))
                counts[key] += 1
        elif xfer in (1, 3) and payload:  # interrupt / bulk
            counts[(dev, f'ep{ep:02X} xfer{xfer}', payload[:16].hex(' '))] += 1
    for k, v in sorted(counts.items(), key=lambda x: -x[1]):
        print(v, *k)


if __name__ == '__main__':
    main()
