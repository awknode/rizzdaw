"""Package a private Forge listening lab: python3 -B forge_lab_listen.py MANIFEST OUTPUT.html

MANIFEST is UTF-8 JSON: {"pairs":[{"study":"Clock","name":"Bass","a":"a.wav",
"b":"b.wav","matched_a":"ma.wav","matched_b":"mb.wav","metrics":{}}]}.
Paths are relative to the manifest. Omit both matched keys for raw only.
Labels, metrics and audio are embedded in the page; keep the HTML private too.
"""
import argparse
import base64
import hashlib
import json
import math
import os
from pathlib import Path, PureWindowsPath
import stat
import struct


MIB = 1024 * 1024
MAX_AUDIO = 256 * MIB
RATE = 48000


def read_file(path, limit):
    info = path.stat()
    if not stat.S_ISREG(info.st_mode) or info.st_size > limit:
        raise ValueError('expected a regular file within the input size limit')
    with path.open('rb') as src:
        if not os.path.samestat(info, os.fstat(src.fileno())):
            raise ValueError('input changed while opening')
        data = src.read(info.st_size + 1)
    if len(data) != info.st_size:
        raise ValueError('input changed while reading')
    return data


def wav_path(root, name):
    if not isinstance(name, str) or not name or '\0' in name or ':' in name:
        raise ValueError('expected a relative WAV path')
    relative = PureWindowsPath(name)
    if relative.anchor or '..' in relative.parts or relative.suffix.lower() != '.wav':
        raise ValueError('expected a relative WAV path without traversal')
    path = root.joinpath(*relative.parts).resolve(strict=True)
    if root not in path.parents or path.suffix.lower() != '.wav':
        raise ValueError('WAV must be inside the manifest directory')
    return path


def parse_wav(data):
    """Validate Forge float / integer WAVs (including WAVE_FORMAT_EXTENSIBLE)."""
    if (len(data) < 44 or data[:4] != b'RIFF' or data[8:12] != b'WAVE'
            or int.from_bytes(data[4:8], 'little') != len(data) - 8):
        raise ValueError('bad RIFF/WAVE header or length')
    chunks = {}
    pos = 12
    while pos < len(data):
        if len(data) - pos < 8:
            raise ValueError('truncated chunk header')
        kind, size = struct.unpack_from('<4sI', data, pos)
        pos += 8
        end = pos + size
        if end + size % 2 > len(data):
            raise ValueError('truncated chunk')
        if kind in (b'fmt ', b'data'):
            if kind in chunks:
                raise ValueError('duplicate audio chunk')
            chunks[kind] = memoryview(data)[pos:end]
        pos = end + size % 2
    fmt, samples = chunks.get(b'fmt ', b''), chunks.get(b'data', b'')
    if len(fmt) not in (16, 18, 40) or not samples:
        raise ValueError('missing or invalid format or audio data')
    tag, channels, rate, speed, align, bits = struct.unpack_from('<HHIIHH', fmt)
    if tag == 0xfffe:
        if len(fmt) != 40:
            raise ValueError('invalid extended format')
        extra, valid, mask, tag = struct.unpack_from('<HHII', fmt, 16)
        if (extra != 22 or valid != bits or mask not in (0, 3)
                or fmt[28:] != bytes.fromhex('00001000800000aa00389b71')):
            raise ValueError('unsupported WAV extension')
    elif len(fmt) != 16 and (len(fmt) != 18 or fmt[16:] != b'\0\0'):
        raise ValueError('unexpected format extension')
    if (channels != 2 or rate != RATE or align != bits // 4 or speed != RATE * align
            or (tag, bits) not in ((1, 16), (1, 24), (1, 32), (3, 32))):
        raise ValueError('expected 48 kHz stereo PCM16/24/32 or float32')
    frames, remainder = divmod(len(samples), align)
    if remainder or not RATE // 50 <= frames <= RATE * 60:
        raise ValueError('expected whole frames, 20 ms to 60 s')
    if tag == 3 and not all(math.isfinite(x) for x, in struct.iter_unpack('<f', samples)):
        raise ValueError('nonfinite float audio')

    # Strip ancillary chunks (e.g. private comments) and emit one unambiguous format.
    header = struct.pack('<4sI8sIHHIIHH4sI', b'RIFF', 36 + len(samples), b'WAVEfmt ',
                         16, tag, channels, rate, speed, align, bits, b'data', len(samples))
    return frames, (tag, bits), header + samples


def script_json(value):
    # Script data is raw text, even for a non-executable application/json block.
    text = json.dumps(value, ensure_ascii=True, allow_nan=False, separators=(',', ':'))
    return text.replace('<', r'\u003c').replace('>', r'\u003e').replace('&', r'\u0026')


def check_metrics(value, depth=0):
    # Bound indentation growth when the browser expands the measurements.
    if depth > 16:
        raise ValueError('metrics nested too deeply')
    if isinstance(value, (dict, list)):
        for item in value.values() if isinstance(value, dict) else value:
            check_metrics(item, depth + 1)


def build(manifest, output):
    if manifest.is_symlink():
        raise ValueError('expected a regular manifest, not a link')
    root = manifest.parent.resolve(strict=True)
    doc = json.loads(read_file(manifest, MIB).decode('utf-8'))
    pairs = doc.get('pairs') if isinstance(doc, dict) else None
    if not isinstance(pairs, list) or not 1 <= len(pairs) <= 128:
        raise ValueError('expected 1 to 128 pairs')
    seen, catalog, audio = set(), [], []
    remaining = MAX_AUDIO
    digest = hashlib.sha256()
    for index, pair in enumerate(pairs, 1):
        if not isinstance(pair, dict):
            raise ValueError(f'pair {index}: expected an object')
        labels = pair.get('study'), pair.get('name')
        if not all(isinstance(s, str) and s.strip() and len(s) <= 160 for s in labels):
            raise ValueError(f'pair {index}: expected study and name labels')
        if labels in seen:
            raise ValueError(f'pair {index}: duplicate study and name')
        seen.add(labels)
        metrics = pair.get('metrics', {})
        if not isinstance(metrics, dict):
            raise ValueError(f'pair {index}: metrics must be an object')
        check_metrics(metrics)
        if ('matched_a' in pair) != ('matched_b' in pair):
            raise ValueError(f'pair {index}: supply both matched files or neither')
        row = dict(study=labels[0], name=labels[1], metrics=metrics)
        for mode, prefix in (('raw', ''), ('matched', 'matched_')):
            if prefix and 'matched_a' not in pair:
                continue
            row[mode] = []
            for side in 'ab':
                key = prefix + side
                try:
                    path = wav_path(root, pair.get(key))
                    data = read_file(path, min(remaining, 24 * MIB))
                    remaining -= len(data)
                    frames, encoding, wav = parse_wav(data)
                except (OSError, RuntimeError, ValueError) as error:
                    raise ValueError(f'pair {index}, {key}: {error}') from error
                if frames != row.setdefault('frames', frames):
                    raise ValueError(f'pair {index}: all files must have identical frame counts')
                if side == 'a':
                    expected = encoding
                elif encoding != expected:
                    raise ValueError(f'pair {index}: {mode} A and B encodings differ')
                row[mode].append(len(audio))
                digest.update(wav)
                audio.append(base64.b64encode(wav))
        catalog.append(row)

    metadata = script_json(catalog).encode('ascii')
    digest.update(metadata)
    before, after = PAGE.split('<!--DATA-->')
    with output.open('xb') as dest:
        dest.write(before.encode('utf-8'))
        dest.write(b'<script type="application/json" id="catalog">' + metadata + b'</script>\n')
        for i, encoded in enumerate(audio):
            dest.write(f'<script type="application/octet-stream" id="wav{i}">'.encode('ascii'))
            dest.write(encoded)
            dest.write(b'</script>\n')
        dest.write(after.replace('__ID__', digest.hexdigest()).encode('utf-8'))


PAGE = r'''<!doctype html>
<html lang="en"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none';script-src 'unsafe-inline';style-src 'unsafe-inline';base-uri 'none';form-action 'none'">
<title>Forge · Listening lab</title>
<style>
:root{color-scheme:dark;--ink:#f1f6fa;--soft:#aebeca;--line:#33424c;--mint:#83efd0;--gold:#ffca83;--well:#0d151c}
*{box-sizing:border-box;min-width:0}
body{margin:auto;padding:clamp(16px,4vw,50px) 18px 32px;max-width:990px;color:var(--ink);
  background:radial-gradient(ellipse at top left,#153037,transparent 66%),#0a1016;font:15px/1.48 system-ui,sans-serif}
header,.row,.group{display:flex;align-items:center;gap:10px;flex-wrap:wrap}
header,.row{justify-content:space-between}
header{margin-bottom:18px}
h1,h2,p{margin:0}h1{font-size:clamp(26px,4vw,36px);letter-spacing:-.045em}h2{font-size:18px;letter-spacing:-.02em}
.tag,label,small,.hint{font-size:13px;color:var(--soft)}
.tag{font:600 12px ui-monospace,monospace;text-transform:uppercase;letter-spacing:.12em;color:var(--mint)}
.badge{border:1px solid var(--line);border-radius:30px;padding:6px 12px}
.grid{display:grid;gap:14px;grid-template-columns:repeat(2,minmax(0,1fr))}
.card{padding:clamp(14px,2.4vw,24px);background:#151f28;border:1px solid var(--line);border-radius:16px;box-shadow:0 10px 22px #0002}
.stack>*+*{margin-top:14px}
button,select,textarea,input[type=number]{background:var(--well);color:var(--ink);font:inherit;padding:10px;border:1px solid #425462;border-radius:9px}
button,select,input[type=range]{cursor:pointer}
button{font-weight:600;background:#22303d;min-height:42px;padding:9px 15px}
button:enabled:hover{border-color:var(--mint);filter:brightness(1.12)}
button:disabled{opacity:.45;cursor:default}
:focus-visible{outline:3px solid var(--gold);outline-offset:3px}
button[aria-pressed=true],#play{background:var(--mint);border-color:transparent;color:#0e2524}
#x[aria-pressed=true],#trial.active{background:var(--gold);color:#201704}
select,textarea{display:block;width:100%;margin-top:5px;font-size:15px}
textarea{resize:vertical;min-height:85px}
.source{grid-template-columns:1fr 1fr auto;align-items:end}
.source button{font-size:14px;padding:9px 13px}.source .group{gap:5px}
.deck{background:linear-gradient(115deg,#1c2d37,#16202b);padding-bottom:16px}
.transport{display:grid;grid-template-columns:1.55fr 1fr 1fr 1fr;gap:10px}
.transport button{height:64px;font-size:23px;font-weight:650;border-radius:12px}
#play{font-size:17px}#play.playing{color:var(--mint);background:#122322;border-color:#609e91}
.clock,input[type=number],#score{font:500 14px ui-monospace,monospace;font-variant-numeric:tabular-nums}
.clock{font-size:18px;color:var(--mint)}
input{accent-color:var(--mint)}input[type=range]{margin:0;max-width:100%}
#volume{width:100px}#level{min-width:4em;text-align:right}
.ruler{--left:0%;--right:100%;position:relative;background:var(--well);padding:0 8px;border:1px solid var(--line);border-radius:9px}
.strip{position:relative;background:repeating-linear-gradient(90deg,#91aeb32b 0 1px,transparent 1px 2%) center/100% 30% no-repeat,
  repeating-linear-gradient(90deg,#91aeb33b 0 1px,transparent 1px 10%) center/100% 75% no-repeat}
.strip:before{content:'';position:absolute;inset:0 calc(100% - var(--right)) 0 var(--left);background:#72efd21e;border-inline:1px solid #69bca9}
#head{display:block;position:relative;appearance:none;width:calc(100% + 8px);max-width:none;margin:0 -4px;height:49px;background:transparent}
#head::-webkit-slider-thumb{appearance:none;background:var(--mint);width:8px;height:42px;border-radius:3px}
#head::-moz-range-thumb{background:var(--mint);width:8px;height:42px;border-radius:3px;border:0}
.passage{gap:10px}input[type=number]{width:6.1em;padding:9px 6px}
.passage button{font-size:13px;min-height:38px;padding:7px 11px}
.gold,#score{color:var(--gold)}.hint{line-height:1.65}kbd{color:var(--ink)}
pre{white-space:pre-wrap;overflow-wrap:anywhere;max-height:20em;overflow:auto;color:var(--soft)}
footer{padding:0 4px}#info{color:var(--mint)}
@media(max-width:700px){.grid{grid-template-columns:1fr}.source{grid-template-columns:1fr 1fr}.source>div{grid-column:span 2}
.source button{flex:1}.badge{display:none}.transport{gap:6px}.transport button{padding:6px;height:54px}#play{font-size:15px}}
</style></head>
<body>
<header><div><div class="tag">▥ &nbsp;Forge / Private study</div><h1>Listening lab</h1></div>
<span class="badge tag">Offline · 48 kHz stereo</span></header>
<main class="stack">
<section class="card grid source" aria-label="Source">
  <label>Investigation<select id="study"></select></label>
  <label>Preset<select id="preset"></select></label>
  <div><small id="levels">Level</small><div class="group" role="group" aria-labelledby="levels">
    <button id="raw">Raw</button><button id="matched">Matched</button>
  </div></div>
</section>
<section class="card deck stack" aria-label="Listen">
  <div class="row"><div class="group"><span class="tag">Loop monitor</span>
    <button id="mono" aria-pressed="false" aria-keyshortcuts="M" aria-describedby="fold">Mono</button>
    <small id="fold" role="status">Stereo · Mono averages (L + R) / 2</small></div>
    <label class="group">Volume <input id="volume" type="range" min="-48" max="0" value="-12" autocomplete="off"><span id="level">−12 dB</span></label></div>
  <div class="transport"><button id="play">▶ Play</button><button id="a">A</button><button id="b">B</button><button id="x" disabled>X</button></div>
  <div class="row"><span class="clock" id="time"></span><small id="span"></small></div>
  <div class="ruler" id="ruler"><div class="strip"><input id="head" type="range" min="0" step="any" aria-label="Playhead in seconds"></div></div>
  <div class="row passage">
    <div class="group"><label>Start (s) <input id="start" type="number" min="0" step="0.001"></label><button id="in">Set in</button></div>
    <div class="group"><label>End (s) <input id="end" type="number" min="0" step="0.001"></label><button id="out">Set out</button></div>
    <button id="reset">Full loop</button>
  </div>
  <div class="row"><small id="info" role="status">Start quietly.</small><small><kbd>Space</kbd> play / stop · <kbd>A</kbd> <kbd>B</kbd> <kbd>X</kbd> switch · <kbd>M</kbd> mono</small></div>
</section>
<div class="grid">
  <section class="card stack">
    <div class="row"><h2>Blind ABX</h2><span id="score"></span></div>
    <p class="hint">X is a random copy of A or B. Your guess reveals X without switching audio or changing volume. Changing source ends the trial.</p>
    <button id="trial">Start trial</button>
    <div class="group"><button id="guessA" disabled>X is A</button><button id="guessB" disabled>X is B</button></div>
    <p id="verdict" class="gold" role="status"></p>
  </section>
  <section class="card stack">
    <div class="row"><h2>Listening notes</h2><small id="scope"></small></div>
    <label>Preference<select id="pref"><option value="">Undecided</option><option>A</option><option>B</option><option>No preference</option></select></label>
    <label>What stood out?<textarea id="notes" rows="3" maxlength="4000" spellcheck="false" autocomplete="off" placeholder="Timing, tone, attacks, tails…"></textarea></label>
  </section>
</div>
<section class="card stack">
  <div class="row"><h2>Measurements</h2><button id="reveal" aria-expanded="false" aria-controls="metrics">Reveal metrics</button></div>
  <pre id="metrics" hidden></pre>
</section>
<footer class="row"><small id="storage"></small><button id="download">Download results · JSON</button></footer>
</main>
<noscript>Enable JavaScript to listen offline.</noscript>
<!--DATA-->
<script>
(() => {
'use strict';
const $ = id => document.getElementById(id);
const catalog = JSON.parse($('catalog').textContent);
const lab = '__ID__';
const studies = [...new Set(catalog.map(p => p.study))];
const pressed = (id, on) => $(id).setAttribute('aria-pressed', String(on));
const message = text => $('info').textContent = text;
const db = () => 10 ** (Number($('volume').value) / 20);
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
let pair, mode, record, duration, lo, hi, cursor, dragging = false;
let ctx, decoded, playing, pending = false, epoch = 0;
let choice = 'a', answer = null, heardX = false;
let mono = false;

// Only completed trials enter the notebook. An in-progress assignment never
// becomes part of a DOM label, meter, persistent record or downloaded file.
const records = new Map();
const storageKey = key => `forge.lab.1.${lab}.${key}`;
let local = true;
function storageStatus() {
  $('storage').textContent = local ? 'Saved in this browser · Download a backup before moving this file.'
    : 'Session only · Download your results before closing.';
}
function readRecord(key) {
  const blank = {notes:'', preference:'', trials:[]};
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey(key)));
    if (!saved) return blank;
    if (typeof saved.notes === 'string' && typeof saved.preference === 'string' &&
        Array.isArray(saved.trials) && saved.trials.every(t => t && ['a','b'].includes(t.guess) &&
          ['a','b'].includes(t.answer) && Number.isFinite(t.start) && Number.isFinite(t.end))) {
      return {notes:saved.notes.slice(0,4000), preference:saved.preference, trials:saved.trials};
    }
  } catch { local = false; }
  return blank;
}
catalog.forEach((p,i) => {
  for (const m of ['raw','matched']) {
    if (p[m]) records.set(`${i}.${m}`, readRecord(`${i}.${m}`));
  }
});
storageStatus();
function save() {
  record.notes = $('notes').value;
  record.preference = $('pref').value;
  try { localStorage.setItem(storageKey(`${catalog.indexOf(pair)}.${mode}`), JSON.stringify(record)); }
  catch { local = false; storageStatus(); }
}
$('notes').oninput = $('pref').onchange = save;
$('download').onclick = () => {
  const results = [];
  for (const [key,r] of records) {
    if (!r.notes && !r.preference && !r.trials.length) continue;
    const [i,level] = key.split('.');
    const {study,name} = catalog[i];
    results.push({study,name,level,...r});
  }
  const url = URL.createObjectURL(new Blob([JSON.stringify({version:1,lab,results})], {type:'application/json'}));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'forge-results.json';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
};

// Each channel pair runs from the same clock. Only the two reference gains
// change when switching, including when switching to or from X.
function selected() { return (choice === 'x' ? answer : choice) === 'a' ? 0 : 1; }
function fade(param, to, t) {
  if (param.cancelAndHoldAtTime) param.cancelAndHoldAtTime(t);
  else {
    const now = param.value;
    param.cancelScheduledValues(t);
    param.setValueAtTime(now, t);
  }
  param.linearRampToValueAtTime(to, t + .006);
}
function markChoice(id) {
  choice = id;
  for (const side of ['a','b','x']) pressed(side, side === id);
}
function choose(id) {
  if (id === 'x' && !answer) return;
  markChoice(id);
  if (!playing) return;
  const t = ctx.currentTime;
  playing.buses.forEach((bus,i) => fade(bus.gain, i === selected() ? 1 : 0, t));
  if (choice === 'x') heardX = true;
  updateGuesses();
}
for (const id of ['a','b','x']) $(id).onclick = () => choose(id);
$('mono').onclick = () => {
  mono = !mono;
  pressed('mono', mono);
  $('fold').textContent = mono ? 'Mono · (L + R) / 2 · no gain boost' : 'Stereo · Mono averages (L + R) / 2';
  if (!playing) return; // play() also reads the latest setting after decode.
  const t = ctx.currentTime;
  fade(playing.stereo.gain, mono ? 0 : 1, t);
  fade(playing.fold.gain, mono ? 1 : 0, t);
};
$('volume').oninput = () => {
  $('level').textContent = `${$('volume').value} dB`;
  if (playing) fade(playing.main.gain, db(), ctx.currentTime);
};
function stop() {
  ++epoch;
  pending = dragging = false;
  if (playing) {
    const t = ctx.currentTime;
    fade(playing.main.gain, 0, t);
    playing.voices.forEach(v => v.stop(t + .008));
    playing = null;
  }
  $('play').textContent = '▶ Play';
  $('play').classList.remove('playing');
  showHead(lo);
  message('Stopped · Start quietly.');
}
function decode(id) {
  const s = atob($('wav' + id).textContent);
  const bytes = new Uint8Array(s.length);
  for (let i = 0; i < s.length; ++i) bytes[i] = s.charCodeAt(i);
  return ctx.decodeAudioData(bytes.buffer);
}
function passage(source) {
  const first = Math.round(lo * source.sampleRate);
  const count = Math.round(hi * source.sampleRate) - first;
  const buffer = ctx.createBuffer(2, count, source.sampleRate);
  // Taper both sides of the loop seam without changing its period.
  const edge = Math.round(source.sampleRate * .001);
  for (let c = 0; c < 2; ++c) {
    const channel = buffer.getChannelData(c);
    channel.set(source.getChannelData(c).subarray(first, first + count));
    for (let i = 0; i < edge; ++i) {
      channel[i] *= i / edge;
      channel[count - 1 - i] *= i / edge;
    }
  }
  return buffer;
}
async function play() {
  const job = ++epoch;
  pending = true;
  $('play').textContent = 'Cancel';
  message('Preparing both references…');
  try {
    ctx ??= new AudioContext({sampleRate:48000});
    await ctx.resume();
    if (job !== epoch) return;
    decoded ??= Promise.all(pair[mode].map(decode));
    const buffers = await decoded;
    if (job !== epoch) return;
    if (buffers.some(b => b.numberOfChannels !== 2 || b.length !== buffers[0].length ||
        b.sampleRate !== ctx.sampleRate || Math.abs(b.duration - duration) > 1 / b.sampleRate)) {
      throw Error('Unexpected decoded channel count, rate or length');
    }
    // Web Audio 'speakers' downmixes stereo to (L + R) / 2 and duplicates
    // mono into both main channels. Crossfade the paths before the single
    // volume control, with no makeup gain or second playback clock.
    const stereo = ctx.createGain(), fold = ctx.createGain(), main = ctx.createGain();
    fold.channelCountMode = main.channelCountMode = 'explicit';
    fold.channelInterpretation = main.channelInterpretation = 'speakers';
    fold.channelCount = 1;
    main.channelCount = 2;
    stereo.gain.value = mono ? 0 : 1;
    fold.gain.value = mono ? 1 : 0;
    main.gain.value = 0;
    stereo.connect(main);
    fold.connect(main);
    main.connect(ctx.destination);
    const buses = [], voices = [];
    buffers.forEach((source,i) => {
      const voice = ctx.createBufferSource(), bus = ctx.createGain();
      voice.buffer = passage(source);
      voice.loop = true;
      bus.gain.value = i === selected() ? 1 : 0;
      voice.connect(bus);
      bus.connect(stereo);
      bus.connect(fold);
      buses.push(bus);
      voices.push(voice);
    });
    const period = voices[0].buffer.duration;
    const offset = cursor - lo < period ? cursor - lo : 0;
    const start = ctx.currentTime + .025;
    main.gain.setValueAtTime(0, start);
    main.gain.linearRampToValueAtTime(db(), start + .006);
    playing = {main, stereo, fold, buses, voices:[]};
    for (const voice of voices) {
      voice.start(start, offset);
      playing.voices.push(voice);
    }
    pending = false;
    $('play').textContent = '■ Stop';
    $('play').classList.add('playing');
    message('Looping · 6 ms switch fade · 1 ms seam fades');
    function tick() {
      if (job !== epoch) return;
      const elapsed = Math.max(0, ctx.currentTime - start);
      if (!dragging) showHead(lo + (offset + elapsed) % period);
      if (choice === 'x' && !heardX && elapsed > .006) { heardX = true; updateGuesses(); }
      requestAnimationFrame(tick);
    }
    tick();
  } catch (e) {
    if (job !== epoch) return;
    decoded = null;
    stop();
    message('Playback error: ' + e.message);
  }
}
$('play').onclick = () => playing || pending ? stop() : play();
window.addEventListener('pagehide', stop);

function showHead(value) {
  cursor = clamp(value, lo, hi);
  $('head').value = cursor;
  $('time').textContent = `${cursor.toFixed(3)} / ${duration.toFixed(3)} s`;
}
function showRange() {
  $('start').value = lo.toFixed(3);
  $('end').value = hi.toFixed(3);
  $('span').textContent = `${(hi - lo).toFixed(3)} s loop`;
  $('ruler').style.setProperty('--left', `${lo / duration * 100}%`);
  $('ruler').style.setProperty('--right', `${hi / duration * 100}%`);
}
function setRange(start, end) {
  if (!(start >= 0 && end <= duration + .0005 && Math.min(end,duration) - start >= .02 - 1e-9)) {
    showRange();
    message('Keep the loop within the clip and at least 20 ms long.');
    return;
  }
  const resume = playing || pending;
  lo = start;
  hi = Math.min(end,duration);
  stop();
  showRange();
  if (resume) play();
}
$('start').onchange = () => setRange($('start').valueAsNumber, hi);
$('end').onchange = () => setRange(lo, $('end').valueAsNumber);
$('in').onclick = () => setRange(cursor, hi);
$('out').onclick = () => setRange(lo, cursor);
$('reset').onclick = () => setRange(0, duration);
$('head').oninput = () => { dragging = true; showHead(Number($('head').value)); };
$('head').onchange = () => {
  dragging = false;
  const dest = Number($('head').value);
  const resume = playing || pending;
  stop();
  showHead(dest);
  if (resume) play();
};

function showMetrics(on) {
  $('metrics').hidden = !on;
  $('metrics').textContent = on ? JSON.stringify(pair.metrics, null, 2) : '';
  $('reveal').setAttribute('aria-expanded', String(on));
  $('reveal').textContent = on ? 'Hide metrics' : 'Reveal metrics';
  $('reveal').disabled = !!answer || !Object.keys(pair.metrics).length;
  if (!Object.keys(pair.metrics).length) $('reveal').textContent = 'No metrics';
}
$('reveal').onclick = () => { if (!answer) showMetrics($('metrics').hidden); };
function updateGuesses() {
  $('guessA').disabled = $('guessB').disabled = !answer || !heardX;
  if (answer) $('verdict').textContent = heardX ? 'Trial active · Compare X with A and B.'
    : 'Trial active · Play X before making your call.';
}
function showTrial(text) {
  const n = record.trials.filter(t => t.answer === t.guess).length;
  $('score').textContent = `${n} / ${record.trials.length} correct`;
  $('x').disabled = !answer;
  $('trial').classList.toggle('active', !!answer);
  $('trial').textContent = answer ? 'Cancel trial' : 'Start trial';
  $('verdict').textContent = text;
  updateGuesses();
  showMetrics(false);
}
function endTrial(text, reveal = false) {
  // Reveal is label-only. Restore X's actual reference, or leave A/B as
  // selected. Never restart a fade or restore an earlier, louder monitor gain.
  const reference = choice === 'x' ? answer : choice;
  answer = null;
  heardX = false;
  if (reveal) markChoice(reference);
  else choose('a');
  showTrial(text);
}
$('trial').onclick = () => {
  if (answer) { endTrial('Trial discarded.'); return; }
  answer = crypto.getRandomValues(new Uint8Array(1))[0] & 1 ? 'a' : 'b';
  choose('x');
  showTrial('');
};
function guess(side) {
  if (!answer || !heardX) return;
  record.trials.push({start:lo, end:hi, guess:side, answer});
  save();
  endTrial(`${side === answer ? 'Correct' : 'Incorrect'} · X was ${answer.toUpperCase()}.`, true);
}
$('guessA').onclick = () => guess('a');
$('guessB').onclick = () => guess('b');

function selectSource(next, level) {
  const changed = pair !== next;
  if (!changed && mode === level) return;
  pair = next;
  mode = level;
  decoded = null;
  if (changed) {
    lo = 0;
    duration = hi = pair.frames / 48000;
    $('head').max = duration;
    $('start').max = $('end').max = duration.toFixed(3);
  }
  stop();
  showRange();
  pressed('matched', mode === 'matched');
  pressed('raw', mode === 'raw');
  $('matched').disabled = !pair.matched;
  $('matched').title = pair.matched ? 'Use level-matched copies' : 'No matched copies for this preset';
  record = records.get(`${catalog.indexOf(pair)}.${mode}`);
  $('scope').textContent = `This preset · ${mode}`;
  $('notes').value = record.notes;
  $('pref').value = record.preference;
  endTrial(answer ? 'Source changed · Trial discarded.' : '');
}
$('raw').onclick = () => selectSource(pair, 'raw');
$('matched').onclick = () => { if (pair.matched) selectSource(pair, 'matched'); };
$('preset').onchange = () => {
  const p = catalog[$('preset').value];
  selectSource(p, p.matched ? 'matched' : 'raw');
};
$('study').onchange = () => {
  $('preset').replaceChildren();
  catalog.forEach((p,i) => {
    if (p.study === $('study').value) $('preset').add(new Option(p.name, String(i)));
  });
  $('preset').onchange();
};
studies.forEach(s => $('study').add(new Option(s, s)));
$('study').onchange();
document.addEventListener('keydown', event => {
  if (event.ctrlKey || event.metaKey || event.altKey || event.repeat ||
      event.target.matches('input,select,textarea')) return;
  const key = event.key.toLowerCase();
  if (['a','b','x'].includes(key)) choose(key);
  else if (key === 'm') $('mono').click();
  else if (key === ' ' && !event.target.matches('button')) {
    event.preventDefault();
    $('play').click();
  }
});
})();
</script></body></html>'''


if __name__ == '__main__':
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('manifest', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    try:
        build(args.manifest, args.output)
    except (OSError, ValueError, RecursionError, RuntimeError) as error:
        parser.error(str(error))
