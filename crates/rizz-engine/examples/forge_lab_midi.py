"""Export Lantern Sound's edited tick schedules as a type 1 MIDI file."""
import argparse
import json
from pathlib import Path
import struct


def vlq(n):
    if not 0 <= n < (1 << 28):
        raise ValueError('Invalid delta')
    out = [n & 127]
    while n >= 128:
        n >>= 7
        out.append(128 | (n & 127))
    return bytes(reversed(out))


def meta(kind, text):
    value = text.encode('ascii')
    return bytes([255, kind])+vlq(len(value))+value


def chunk(events, length):
    data = bytearray()
    prev = 0
    # Earlier note-offs precede same-tick note-ons, including repeated keys.
    for tick, _, value in sorted(events):
        data.extend(vlq(tick-prev)+value)
        prev = tick
    data.extend(vlq(length-prev)+b'\xff\x2f\x00')
    return b'MTrk'+struct.pack('>I',len(data))+data


def export(source, dest, parts=False):
    settings = json.loads((source/'mix.json').read_bytes())
    ppq = settings['ppq']
    length = 33*4*ppq
    tempo = round(60_000_000/settings['bpm'])
    conductor = [(0,0,meta(3,'Lantern Sound')),
                 (0,1,b'\xff\x51\x03'+tempo.to_bytes(3,'big')),
                 (0,2,b'\xff\x58\x04\x04\x02\x18\x08')]
    for bar, title in settings['sections']:
        conductor.append(((bar-1)*4*ppq,3,meta(6,title)))
    tracks = [chunk(conductor,length)]
    individual = []
    for channel, name in enumerate(settings['tracks']):
        end, notes = json.loads((source/(name+'.score.json')).read_bytes())
        if end != length or channel >= 9:
            raise ValueError('Unexpected song length or track count')
        events = [(0,0,meta(3,name))]
        last = {}
        for start, stop, key, velocity, _ in sorted(notes):
            if not (last.get(key,0) <= start < stop <= length and 0 <= key <= 127 and 0 < velocity <= 127):
                raise ValueError(f'Ambiguous note ownership: {name} key {key} at {start}')
            last[key] = stop
            events.extend([(start,2,bytes([0x90+channel,key,velocity])),
                           (stop,1,bytes([0x80+channel,key,0]))])
        if parts:
            # Use numbered filenames, never interpolate an edited track title
            # into a filesystem path. Meta events precede any note at tick 0.
            timing = [(t,-1,data) for t,_,data in conductor[1:]]
            individual.append(chunk(timing+events,length))
        else:
            tracks.append(chunk(events,length))
    if parts:
        dest.mkdir(mode=0o700)
        for i, track in enumerate(individual, 1):
            with (dest/f'{i:02}.mid').open('xb') as f:
                f.write(struct.pack('>4sIHHH',b'MThd',6,0,1,ppq))
                f.write(track)
        return
    with dest.open('xb') as f:
        f.write(struct.pack('>4sIHHH',b'MThd',6,1,len(tracks),ppq))
        f.writelines(tracks)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source',type=Path)
    parser.add_argument('dest',type=Path)
    parser.add_argument('--parts',action='store_true',help='Write one type 0 MIDI per part into a fresh directory')
    export(**vars(parser.parse_args()))
