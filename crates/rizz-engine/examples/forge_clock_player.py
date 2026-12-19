"""Produce a private, self-contained listening page from verified level-matched WAVs."""
import base64
import hashlib
import json
import os
from pathlib import Path
import sys

PAGE = '''<!doctype html>
<html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none';script-src 'unsafe-inline';style-src 'unsafe-inline'">
<title>Forge · Bass clock A/B</title>
<style>
body{background:#11151b;color:#ebf0ff;font:18px/1.5 system-ui;margin:8vh auto;padding:1em;max-width:35em}
header{letter-spacing:.14em;color:#7af2c1}h1{line-height:1.08}button,select{border:1px solid #698398;border-radius:7px;padding:.7em;background:#222e3b;color:inherit;font:inherit;margin:.2em}
button[aria-pressed=true]{color:#11151b;background:#7af2c1}button:focus-visible,select:focus-visible{outline:3px solid #fad375}
progress{width:100%;accent-color:#7af2c1}small{color:#b2bed4}</style>
<header>FORGE / PRIVATE STUDY</header><h1>Bass clock</h1>
<p>Start quietly. Listen to the filter opening on the held D and the brightness of the offbeat attacks. Switch A/B during playback without restarting the phrase.</p>
<label>Tempo <select id="mode"><option>120 → 60 → 120 BPM</option><option>Steady 120 BPM</option></select></label>
<p><button id="play">Play loop</button><button id="a" aria-pressed="true">A</button><button id="b" aria-pressed="false">B</button></p>
<progress id="progress" value="0" max="1" aria-label="Loop position"></progress>
<p id="info" role="status">Tempo changes at 2 and 6 seconds.</p>
<details><summary>Reveal versions</summary>A: original. B: anchored live clock. Same notes, patch and performance; fixed gain per file. The steady loop is a control.</details>
<p><small>Local playback only · 48 kHz stereo sources · 6 ms switch fade</small></p>
<script>
const clips=CLIPS, el=id=>document.getElementById(id);
let ctx, voices=[], buses=[], chosen=0, start, duration, epoch=0;
function stop(){
  epoch++; for(const v of voices)v.stop(); voices=[]; buses=[];
  el('progress').value=0; el('play').textContent='Play loop';
}
function choose(i){
  chosen=i; ['a','b'].forEach((id,k)=>el(id).setAttribute('aria-pressed',String(i===k)));
  if(!buses.length)return;
  const t=ctx.currentTime;
  buses.forEach((bus,k)=>{const g=bus.gain;g.cancelScheduledValues(t);g.setValueAtTime(g.value,t);g.linearRampToValueAtTime(k===i?1:0,t+.006)});
}
async function play(){
  if(voices.length){stop();return}
  const job=++epoch;
  try{
    ctx??=new AudioContext();await ctx.resume();
    const pair=await Promise.all(clips[el('mode').selectedIndex].map(s=>ctx.decodeAudioData(Uint8Array.from(atob(s),ch=>ch.charCodeAt(0)).buffer)));
    if(job!==epoch)return;
    if(pair[0].length!==pair[1].length)throw Error('Different loop lengths');
    duration=pair[0].duration;start=ctx.currentTime+.06;
    pair.forEach((buffer,k)=>{
      const v=ctx.createBufferSource(),bus=ctx.createGain();
      v.buffer=buffer;v.loop=true;bus.gain.value=k===chosen?1:0;
      v.connect(bus).connect(ctx.destination);voices.push(v);buses.push(bus);v.start(start);
    });
    el('play').textContent='Stop';
    function tick(){if(job===epoch){el('progress').value=(Math.max(0,ctx.currentTime-start)%duration)/duration;requestAnimationFrame(tick)}}tick();
  }catch(e){if(job===epoch){stop();el('info').textContent='Playback error: '+e.message}}
}
el('a').onclick=()=>choose(0);el('b').onclick=()=>choose(1);el('play').onclick=play;
el('mode').onchange=()=>{stop();el('info').textContent=el('mode').selectedIndex?'Steady tempo control.':'Tempo changes at 2 and 6 seconds.'};
</script></html>'''


def build(root, output):
    sums = dict(line.split('  ', 1)[::-1] for line in (root / 'SHA256SUMS').read_text().splitlines())
    clips = []
    for name in ('clock_120_60_120', 'clock_120'):
        pair = []
        for label in 'AB':
            key = f'matched/{name}-{label}.wav'
            data = (root / key).read_bytes()
            if hashlib.sha256(data).hexdigest() != sums[key]:
                raise ValueError(f'Mismatched WAV: {key}')
            pair.append(base64.b64encode(data).decode('ascii'))
        clips.append(pair)
    with output.open('x', encoding='utf-8') as f:
        f.write(PAGE.replace('CLIPS', json.dumps(clips)))


if __name__ == '__main__':
    os.umask(0o077)
    build(Path(sys.argv[1]), Path(sys.argv[2]))
