"""Closed, replayable synthetic project grammar. No renderer or native dependencies."""
import hashlib
import json
import struct
from graphlib import TopologicalSorter
from uuid import UUID

if __package__:
    from .fixtures import canonical, sha
else:
    from fixtures import canonical, sha


SCHEMA = 'rizz-seeded-graph/v1'
MAX_BYTES = 32768
FRAMES = 32771
MIX = 'org.rizzdaw.mix'
FORGE = 'org.rizzdaw.forge'
PATTERN = 'org.rizzdaw.pattern'
LANES = 'org.rizzdaw.effect-lanes'
WAV = 'pulses.wav'
# Whole-file digests of the fixed synthetic recipe, including the RIFF header.
BLAKE3 = '071f6f823e60e81477df065fb152fa44b095558d67e71fd4682c129a91cde639'
SHA256 = 'b99944a7f7eba56a2603afb30cd6d07f2eeeb3fa8abf0c5493d55757d09d5366'


def pulses():
    samples = bytearray(32768 * 4)
    for i in range(0, 32768, 997):
        struct.pack_into('<hh', samples, 4 * i, 16384, -8192)
        struct.pack_into('<hh', samples, 4 * (i + 31), -4096, 12288)
    header = struct.pack('<4sI8sIHHIIHH4sI', b'RIFF', 36 + len(samples), b'WAVEfmt ',
                         16, 1, 2, 48000, 192000, 4, 16, b'data', len(samples))
    wav = header + samples
    if sha(wav) != SHA256:
        raise ValueError('PCM recipe drift')
    return wav


class _Graph:
    def __init__(self, seed, keep):
        self.prefix = f'{SCHEMA}/{seed}/'.encode()
        self.requested = keep
        self.keep = []
        self.tracks = {}
        self.events = []

    def draw(self, label):
        # Address draws by semantic identity. Deletions cannot reroll survivors.
        return hashlib.sha256(self.prefix + label.encode()).digest()

    def uid(self, label):
        return str(UUID(bytes=self.draw('id/' + label)[:16], version=4))

    def pick(self, label, choices):
        return choices[int.from_bytes(self.draw(label)[:4], 'big') % len(choices)]

    def take(self, name, *requires):
        if self.requested is not None and name not in self.requested:
            return False
        if any(dep not in self.keep for dep in requires):
            return False
        self.keep.append(name)
        return True

    def track(self, name, role, dest=None):
        t = dict(id=self.uid(name), name=name, color='#' + self.draw(name)[:3].hex(),
                 kind='audio', volume_db=-12 if role == 'Track' else 0, pan=0,
                 clips=[], devices=[])
        # Removing a group bypasses that edge to the master. A send or key
        # instead disappears completely with either endpoint.
        output = self.uid(dest) if dest in self.tracks else None
        t[MIX] = dict(version=2, role=role, output=output, sends=[], device_keys=[],
                      duck_from=None, volume=[], pan=[], position=None)
        self.tracks[name] = t
        return t

    def source(self, name, dest):
        t = self.track(name, 'Track', dest)
        clip = dict(id=self.uid(name + '/clip'), media=self.uid('media'), start_ticks=0,
                    length_ticks=960, fade_shape='linear')
        t['clips'].append(clip)
        if name == 'pcm':
            return
        t['pan'] = self.pick(name + '/pan', [-.5, -.25, .25, .5])
        patch = dict(version=1, set={'osc1.pos': int(name[-1]) / 4,
                                     'env1.attack': self.pick(name + '/attack', [0, 1/1024, 1/512])},
                     route=[dict(slot=1, source='pressure', dest='osc1.pos', depth=.25)])
        t[FORGE] = dict(version=1, enabled=True, id=self.uid(name + '/slot'), patch=patch)
        t['org.rizzdaw.live-midi'] = 1
        key = self.pick(name + '/pitch', range(42, 70))
        notes = [dict(start=0, duration=360, key=key, velocity=100)]
        for i, start in enumerate((self.pick(name + '/tie', [1, 30, 120]), 240, 480)):
            label = f'{name}/note{i}'
            if self.take(label):
                notes.append(dict(start=start, duration=300, key=key + [0, 7, 12][i],
                                  velocity=self.pick(label, range(50, 128))))
        midi = dict(version=1, bars=1, root=0, scale='Chromatic', step=120,
                    tone='Silk', notes=notes)
        clip[PATTERN] = dict(version=1, instrument='synth', midi=midi)

    def topology(self):
        if self.take('outer'):
            self.track('outer', 'Group')
        if self.take('inner'):
            self.track('inner', 'Group', 'outer')
        if self.take('fx'):
            self.track('fx', 'Return')['devices'].append(
                dict(id=self.uid('fx/reverb'), type='builtin.reverb'))
        if self.pick('parallel', [0, 1]) and self.take('parallel'):
            self.track('parallel', 'Return', 'outer')['devices'].append(
                dict(id=self.uid('parallel/chorus'), type='builtin.chorus'))
        if self.take('pcm'):
            self.source('pcm', None)
        for i in range(self.pick('voices', [2, 3, 4])):
            name = f'forge{i}'
            if self.take(name):
                self.source(name, 'inner' if i == 0 else self.pick(name + '/bus', ['inner', 'outer']))
        for source, dest, tap in [('inner', 'fx', 'PostFader'), ('forge0', 'fx', 'PreFader'),
                                  ('forge1', 'parallel', 'PostFader')]:
            label = f'{source}/send/{dest}'
            if self.take(label, source, dest):
                self.tracks[source][MIX]['sends'].append(dict(
                    target=self.uid(dest), db=self.pick(label, [-18, -12, -9]), tap=tap))
        for name in ('pcm', 'fx', 'parallel'):
            if self.take(name + '/lookahead', name):
                self.tracks[name]['devices'].append(dict(id=self.uid(name + '/limit'),
                                                         type='builtin.limiter'))

    def controls(self):
        if 'inner' not in self.tracks:
            return
        inner = self.tracks['inner']
        ticks = [0, self.pick('anchor', [61, 120, 193, 257]), 480]
        for name, values in [('volume', [0, -9, -3]), ('pan', [-.5, .75, 0])]:
            if self.take('inner/' + name):
                inner[MIX][name] = [dict(tick=t, value=v) for t, v in zip(ticks, values)]
        if not self.take('compressor'):
            return
        device = self.uid('compressor')
        params = dict(threshold_db=-32, ratio=4, attack_ms=1)
        inner['devices'].append(dict(id=device, type='builtin.compressor', enabled=True, params=params))
        if self.take('key', 'pcm'):
            params['key'] = 'external'
            inner[MIX]['device_keys'].append(dict(device=device, source=self.uid('pcm'),
                                                  tap='PreFader'))
            if self.take('replace-key', 'forge1'):
                self.events.append([4096, 'replace-key', device, self.uid('forge1'), 'PostFader'])
        if self.take('bypass'):
            self.events.extend([[5632, 'enabled', device, False], [7680, 'enabled', device, True]])
        lanes = []
        for key, values in [('threshold_db', [-36, -16, -30]), ('ratio', [2, 10, 4])]:
            if self.take('lane/' + key):
                points = [dict(tick=t, value=v, shape=s) for t, v, s in
                          zip(ticks, values, ['step', 'curved', 'linear'])]
                lanes.append(dict(device=device, parameter=dict(builtin=dict(kind='compressor', key=key)),
                                  points=points))
        if lanes:
            inner[LANES] = dict(version=1, master=False, lanes=lanes)

    def script(self):
        if self.take('live', 'forge0'):
            slot = self.uid('forge0/slot')
            key = self.pick('live-key', range(55, 68))
            self.events.extend([[1, 'on', slot, 0, key, 101, .71875],
                                [2048, 'off', slot, 0, key, 101]])
            if self.take('overlap'):
                self.events.extend([[127, 'on', slot, 0, key, 102, .5625],
                                    [8191, 'off', slot, 0, key, 102]])
            if self.take('pedal'):
                self.events.extend([[128, 'cc64', slot, 0, 127], [8192, 'cc64', slot, 0, 0]])
            if self.take('expression'):
                self.events.extend([[511, 'pitch14', slot, 0, 10240],
                                    [511, 'pressure', slot, 0, 96],
                                    [8192, 'pitch14', slot, 0, 8192],
                                    [8192, 'pressure', slot, 0, 0]])
        if self.take('swap'):
            self.events.append([1024, 'same-identity'])
        if self.take('insert', 'outer'):
            self.events.append([3072, 'append', self.uid('outer'),
                                dict(id=self.uid('insert'), type='builtin.filter')])
        if self.take('tempo'):
            self.events.append([9728, 'tempo', self.pick('next', [96, 101, 109])])
        if self.take('seek'):
            self.events.append([19456, 'seek-tick', self.pick('seek', [7, 217, 471])])
        self.events.sort(key=lambda row: row[0])


def alignment(tracks, latency):
    """Static fixture oracle only: keys join before inserts and master is unity."""
    by_id = {t['id']: t for t in tracks}
    inputs = {i: set() for i in by_id}
    for i, t in by_id.items():
        mix = t[MIX]
        if mix['output'] is not None:
            inputs[mix['output']].add(i)
        for send in mix['sends']:
            inputs[send['target']].add(i)
        inputs[i].update(k['source'] for k in mix['device_keys'])
    departure = {}
    for i in TopologicalSorter(inputs).static_order():
        arrival = max((departure[k] for k in inputs[i]), default=0)
        departure[i] = arrival + sum(latency.get(d['id'], 0) for d in by_id[i]['devices'])
    end = max(departure.values())
    return {t['name']: end - departure[t['id']] for t in tracks}


def build(seed, keep=None):
    """Expand a seed, or close a subset under deletion. None means no source left."""
    if type(seed) is not int or not 0 <= seed < 2**32:
        raise ValueError('expected unsigned 32-bit seed')
    g = _Graph(seed, keep)
    g.topology()
    tracks = list(g.tracks.values())
    sources = [t['name'] for t in tracks if t['clips']]
    if not sources:
        return None
    g.controls()
    g.script()
    loop = dict(enabled=g.take('loop'), start_ticks=0, end_ticks=g.pick('end', [480, 541, 611]))
    media = dict(id=g.uid('media'), rel_path=WAV, abs_path='/renderer-lab/' + WAV,
                 channels=2, rate=48000, frames=32768, blake3=BLAKE3)
    stamp = '2026-01-01T00:00:00Z'
    project = dict(id=g.uid('project'), title=f'Lab {seed}', created_utc=stamp, modified_utc=stamp,
                   tempo_bpm=g.pick('bpm', [117, 120, 137, 151]), ppq=960, sample_rate_hint=48000,
                   loop=loop, media=[media], tracks=tracks, master=dict(volume_db=0, devices=[]))
    document = dict(rizz='project', schema_version=1, app_version='renderer-lab', project=project)
    direct = [t['name'] for t in tracks if t[MIX]['output'] is None]
    latency = {d['id']: 128 for t in tracks for d in t['devices'] if d['type'] == 'builtin.limiter'}
    plan = dict(schema=SCHEMA, seed=seed, keep=g.keep, document=document, media_sha256=SHA256,
                frames=FRAMES, rate=48000, channels='LR f32le', latency_frames=latency,
                blocks=g.pick('blocks', [[127, 1, 257, 127], [31, 129, 352], [512]]),
                events=g.events, stems=sources, master_inputs=direct,
                remaining_frames=alignment(tracks, latency))
    if len(canonical(plan)) >= MAX_BYTES:
        raise ValueError('plan too large')
    return plan


def replay(plan):
    """Admit only exact, dependency-closed members of this version's grammar."""
    if not isinstance(plan, dict) or plan.get('schema') != SCHEMA:
        raise ValueError('unknown plan')
    keep = plan.get('keep')
    if not isinstance(keep, list) or len(keep) > 64 or not all(isinstance(k, str) for k in keep):
        raise ValueError('invalid selection')
    rebuilt = build(plan.get('seed'), set(keep))
    if not rebuilt or canonical(rebuilt) != canonical(plan):
        raise ValueError('plan does not replay from seed and selection')
    return rebuilt


def load(path):
    def unique(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            raise ValueError('duplicate JSON key')
        return result

    with path.open('rb') as stream:
        data = stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError('plan too large')
    return replay(json.loads(data.decode('utf-8'), object_pairs_hook=unique))
