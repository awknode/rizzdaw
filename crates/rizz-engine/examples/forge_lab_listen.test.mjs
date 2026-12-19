// node --test crates/rizz-engine/examples/forge_lab_listen.test.mjs
// Exercise the embedded player with a mock clock and gain graph, no WAVs or browser.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';
import {runInNewContext} from 'node:vm';

const page = readFileSync(new URL('forge_lab_listen.py', import.meta.url), 'utf8');
const script = page.split('<script>')[1].split('</script>')[0];

function player() {
  const ui = {}, saved = new Map(), voices = [], ramps = [];
  let keydown, tick, download;
  for (const [tag, type, id] of page.matchAll(/<(\w+) [^>]*?id="(\w+)"[^>]*>/g)) {
    ui[id] = {
      ...Object.fromEntries([...tag.matchAll(/([\w-]+)="([^"]*)"/g)].map(m => m.slice(1))),
      matches: selector => selector.split(',').includes(type),
      disabled: tag.includes(' disabled'),
      setAttribute(name, value) { this[name] = value; },
      add(option) { this.value ??= option.value; }, replaceChildren() { delete this.value; },
      classList: {add() {}, remove() {}, toggle() {}}, style: {setProperty() {}},
      click() { if (!this.disabled) return this.onclick(); },
    };
  }
  ui.catalog = {textContent: JSON.stringify([{study:'Test', name:'Pair', frames:48000,
    raw:[0,1], matched:[2,3], metrics:{peak:1}}])};
  for (let i = 0; i < 4; ++i) ui['wav'+i] = {textContent:''};

  function node() {
    return {
      outputs: [], connect(other) { this.outputs.push(other); return other; },
      gain: {
        value:1, cancelAndHoldAtTime() {}, setValueAtTime(v) { this.value = v; },
        linearRampToValueAtTime(v,t) { ramps.push([v,t]); this.value = v; },
      },
    };
  }
  const ctx = {
    sampleRate:48000, currentTime:0, destination:node(), resume() {}, createGain:node,
    createBuffer(numberOfChannels, length, sampleRate) {
      return {numberOfChannels, length, sampleRate, duration:length/sampleRate,
        getChannelData:() => new Float32Array(length)};
    },
    decodeAudioData() { return this.createBuffer(2, 48000, 48000); },
    createBufferSource() {
      const voice = {...node(), start(...args) { this.started = args; }, stop() { this.stopped = true; }};
      voices.push(voice);
      return voice;
    },
  };
  runInNewContext(script, {
    document:{getElementById:id => ui[id], createElement:() => ({click() {}}),
      addEventListener(name, fn) { if (name === 'keydown') keydown = fn; }},
    window:{addEventListener() {}}, Option:function(_,value) { this.value = value; },
    localStorage:{getItem:k => saved.get(k) ?? null, setItem:(k,v) => saved.set(k,v)},
    AudioContext:function() { return ctx; }, requestAnimationFrame(fn) { tick = fn; },
    crypto:{getRandomValues: bytes => bytes.fill(0)}, // X = B
    atob, Blob, URL:{createObjectURL(blob) { download = blob; }}, setTimeout() {},
  });

  // Trace a single stereo input through the connected nodes at ramp endpoints.
  // Explicit 'speakers' nodes average 2→1 and duplicate 1→2 per Web Audio.
  function output(source, channels) {
    if (source === ctx.destination) return channels;
    if (source.channelCountMode === 'explicit' && source.channelInterpretation === 'speakers') {
      if (source.channelCount === 1 && channels.length === 2) channels = [(channels[0]+channels[1])/2];
      if (source.channelCount === 2 && channels.length === 1) channels = [channels[0],channels[0]];
    }
    const signal = channels.map(v => v * source.gain.value);
    return source.outputs.map(n => output(n, signal)).reduce(([l,r],[x,y]) => [l+x,r+y]);
  }
  return {ui, voices, ramps, saved, output,
    key:(key, target = ui.mono, flags = {}) => keydown({key, target, ...flags}),
    advance(t) { ctx.currentTime = t; tick(); },
    async results() { ui.download.click(); return JSON.parse(await download.text()).results; },
  };
}

test('mono is synchronous, unity for centered input and silent for opposite polarity', async () => {
  const {ui, key, voices, output, ramps, advance} = player();
  assert.equal(ui.mono['aria-keyshortcuts'], 'M');
  for (const field of [ui.notes, ui.volume, ui.preset]) key('m', field);
  for (const flag of ['repeat','ctrlKey','metaKey','altKey']) key('m', ui.mono, {[flag]:true});
  assert.equal(ui.mono['aria-pressed'], 'false');
  ui.start.valueAsNumber = .25; ui.start.onchange();
  ui.end.valueAsNumber = .75; ui.end.onchange();
  ui.head.value = .375; ui.head.onchange();
  await ui.play.click();
  const gain = 10 ** (-12/20);
  assert.deepEqual(output(voices[0], [1,-1]), [gain,-gain]);
  advance(.125);
  key('M');
  assert.equal(ui.mono['aria-pressed'], 'true');
  assert.deepEqual(ramps.slice(-2), [[0,.131],[1,.131]]);
  assert.deepEqual(output(voices[0], [1,0]), [gain/2,gain/2]);
  assert.deepEqual(output(voices[0], [1,-1]), [0,0]);
  key('b');
  assert.deepEqual(output(voices[1], [1,1]), [gain,gain]);
  ui.mono.click();
  assert.deepEqual(output(voices[1], [0,1]), [0,gain]);
  assert.equal(ui.head.value, .475);
  assert.equal(voices.length, 2);
  for (const voice of voices) {
    assert.deepEqual(voice.started, [.025,.125]);
    assert.equal(voice.buffer.duration, .5);
    assert.ok(voice.loop && !voice.stopped);
  }
  advance(.525);
  assert.equal(ui.head.value, .375);
});

test('mono during preparation and ABX reveal preserve monitor gain, reference and notebook', async () => {
  const {ui, key, voices, ramps, output, saved, results, advance} = player();
  ui.notes.value = 'tail'; ui.notes.oninput();
  ui.pref.value = 'B'; ui.pref.onchange();
  ui.trial.click();
  const pending = ui.play.click();
  key('m');
  await pending;
  assert.ok(ui.guessA.disabled && ui.reveal.disabled);
  advance(.125);
  assert.equal(ui.x['aria-pressed'], 'true');
  assert.deepEqual((await results())[0].trials, []);
  ui.volume.value = '-20'; ui.volume.oninput();
  assert.deepEqual(output(voices[1], [0,1]), [.05,.05]);
  const count = ramps.length;
  ui.guessA.click();
  assert.equal(ramps.length, count);
  assert.equal(ui.volume.value, '-20');
  assert.equal(ui.mono['aria-pressed'], 'true');
  assert.equal(ui.b['aria-pressed'], 'true');
  assert.ok(ui.x.disabled && !ui.reveal.disabled);
  assert.deepEqual(output(voices[1], [0,1]), [.05,.05]);
  const record = {notes:'tail', preference:'B', trials:[{start:0,end:1,guess:'a',answer:'b'}]};
  assert.deepEqual(JSON.parse([...saved.values()][0]), record);
  assert.deepEqual(await results(), [{study:'Test',name:'Pair',level:'matched',...record}]);
  ui.trial.click(); key('a'); key('m'); ui.guessB.click();
  assert.equal(ui.a['aria-pressed'], 'true');
  assert.deepEqual(output(voices[0], [1,0]), [.1,0]);
  assert.equal(voices.length, 2);
  assert.equal(ui.head.value, .1);
  ui.raw.click();
  assert.equal(ui.notes.value, '');
  ui.matched.click();
  assert.equal(ui.notes.value, 'tail');
});
