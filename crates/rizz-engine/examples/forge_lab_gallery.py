"""Build a private, portable factory listening folder from the verified survey."""
import csv
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_build import BASE, ROOT, worker


def gallery(directory, dest):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    from forge_lab_metrics import analyze
    from forge_clock_match import loudness
    exe, trace = worker(directory)
    if trace['source'] != BASE or trace['backend'] != 'live':
        raise ValueError('Factory preview needs the baseline live worker')
    with (ROOT/'docs/evidence/forge-lab-survey-6196.csv').open(encoding='utf-8') as f:
        rows = list(csv.DictReader(f))
    if [r['program'] for r in rows] != list(map(str,range(128))):
        raise ValueError('Incomplete bank')
    target = min(-23., *(float(r['lufs']) - float(r['dbtp']) - 3.3 for r in rows))
    dest.mkdir(mode=0o700)
    previews = dest/'Previews'
    previews.mkdir()
    catalog = []
    for row in rows:
        i = int(row['program'])
        with tempfile.TemporaryDirectory(dir=dest) as tmp:
            raw = Path(tmp)/'source.wav'
            info = json.loads(sp.check_output([exe,str(i),'survey','48000','127',raw]))
            metrics = analyze(raw,loudness=False)
            if (metrics['pcm_sha256'] != row['pcm_sha256'] or info['name'] != row['name']
                    or info['recipe_blake3'] != row['recipe_blake3']):
                raise ValueError(f'Unverified survey program {i}')
            gain = target-float(row['lufs'])
            # Archive the measured PCM hash. Render only a short listening copy;
            # fade the *preview* end to avoid a cut through a long release.
            name = f'{i:03}.wav'
            file = previews/name
            sp.run(['ffmpeg','-v','error','-nostdin','-n','-threads','1','-i',raw,
                    '-af',f'volume={gain:.9f}dB:precision=double,afade=t=out:st=2.92:d=0.08',
                    '-c:a','pcm_s24le',file],check=True)
            level,peak = loudness(file)
            if peak > -3 or abs(level-target) > 1:
                raise ValueError(f'Unexpected matched level for {i}: {level}, {peak}')
            catalog.append(dict(id=i,name=info['name'],bank=info['bank'],mode=info['mode'],
                                keys=info['key_range'],file=name,original=row['pcm_sha256'],
                                gain=gain,lufs=level,dbtp=peak))
    data = json.dumps(catalog,allow_nan=False).replace('<','\\u003c')
    (dest/'Explore.html').write_text(PAGE.replace('/*CATALOG*/',data),encoding='utf-8')
    print(len(catalog),'verified. LUFS range',min(x['lufs'] for x in catalog),max(x['lufs'] for x in catalog))


PAGE = '''<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; media-src 'self' file:; style-src 'unsafe-inline'; script-src 'unsafe-inline';base-uri 'none';form-action 'none'">
<title>Forge · Factory room</title><style>
*{box-sizing:border-box}body{margin:auto;padding:24px;max-width:1180px;background:#11151c;color:#e6eef7;font:16px/1.5 system-ui}h1{margin:4px 0;font-size:32px}p{margin:6px 0 16px;color:#b9c8d8}strong{color:#88e2ce;font-size:13px;letter-spacing:2px}section{position:sticky;top:0;padding:14px;background:#1e2834;z-index:2;border-radius:14px}input,select,button{border:1px solid #475770;background:#17202d;border-radius:8px;color:inherit;font:inherit;padding:9px 14px}button{cursor:pointer}button:hover,button.active{background:#20493f;border-color:#88e2ce}button:focus-visible,input:focus-visible,select:focus-visible{outline:3px solid #ffd89b}nav,header{display:flex;flex-wrap:wrap;align-items:center;gap:8px}header{margin-bottom:12px}#playing{flex:1;font-size:19px;font-weight:600}audio{max-width:100%;height:42px}main{display:grid;grid-template-columns:repeat(auto-fill,minmax(205px,1fr));gap:9px;margin:16px 0}main button{text-align:left;min-height:72px}small{display:block;color:#b9c8d8}#count{margin-left:auto}textarea{background:#11151c;color:inherit;width:100%;min-height:46px;padding:8px;margin-top:10px;border:1px solid #475770;border-radius:6px;font:inherit}</style>
<strong>FORGE &nbsp; / &nbsp; PRIVATE LISTENING</strong><h1>Factory room</h1>
<p>One D minor phrase · 128 patches · matched previews. Long releases fade at 3 seconds. Use the separate workbench for blind trials.</p>
<section><header><span id="playing" aria-live="polite">Select a sound</span><audio id="player" controls preload="none"></audio><button id="prev">Previous</button><button id="next">Next</button><button id="star">☆ Save</button></header>
<nav><input type="search" placeholder="Name or number" aria-label="Search" id="search"><select id="bank" aria-label="Bank"><option value="">All banks</option></select><label><input id="only" type="checkbox"> Saved</label><label><input id="repeat" type="checkbox"> Loop</label><button id="export">Export picks</button><span id="count"></span></nav>
<textarea id="memo" placeholder="Notes on the selected patch · export before closing" aria-label="Patch notes" disabled></textarea></section><main id="list"></main>
<script>const patches=/*CATALOG*/, $=id=>document.getElementById(id), audio=$('player');audio.volume=.4;
let current=null, visible=[],saved=new Set(),notes={};const key='forge-factory-6196-v1';
try{const s=JSON.parse(localStorage.getItem(key));if(s){saved=new Set(s.ids);notes=s.notes||{}}}catch{}
const review=()=>({bank:key,ids:[...saved],notes});function store(){try{localStorage.setItem(key,JSON.stringify(review()))}catch{}}
for(const b of new Set(patches.map(p=>p.bank)))$('bank').add(new Option(b,b));
function play(p){current=p;$('memo').disabled=false;$('memo').value=notes[p.id]||'';$('playing').textContent=p.name+' · '+p.bank;audio.src='Previews/'+p.file;audio.play().catch(e=>{if(e.name!=='AbortError')$('playing').textContent='Press Play or extract the entire folder'});draw()}
function step(d){if(!visible.length)return;const i=visible.indexOf(current);play(visible[i<0?0:(i+d+visible.length)%visible.length])}
function draw(){const q=$('search').value.trim().toLowerCase();visible=patches.filter(p=>(!$('bank').value||p.bank===$('bank').value)&&(!$('only').checked||saved.has(p.id))&&(p.file.slice(0,3)+' '+p.name).toLowerCase().includes(q));
$('count').textContent=visible.length+' / 128';$('star').disabled=!current;$('star').textContent=current&&saved.has(current.id)?'★ Saved':'☆ Save';$('list').replaceChildren();
for(const p of visible){const b=document.createElement('button'),s=document.createElement('small');b.textContent=(saved.has(p.id)?'★ ':'')+p.name;s.textContent=p.file.slice(0,3)+' · '+p.bank+' · '+p.mode;b.append(s);if(current===p)b.className='active';b.onclick=()=>{play(p);$('list').querySelector('.active')?.focus({preventScroll:true})};$('list').append(b)}}
$('star').onclick=()=>{if(!current)return;const i=current.id;if(saved.has(i))saved.delete(i);else saved.add(i);store();draw()};$('memo').oninput=()=>{if(current){notes[current.id]=$('memo').value;store()}};
$('next').onclick=()=>step(1);$('prev').onclick=()=>step(-1);$('repeat').onchange=()=>audio.loop=$('repeat').checked;
$('bank').onchange=$('only').onchange=$('search').oninput=draw;$('export').onclick=()=>{const link=document.createElement('a');link.href=URL.createObjectURL(new Blob([JSON.stringify(review(),null,2)],{type:'application/json'}));link.download='forge-picks.json';link.click();setTimeout(()=>URL.revokeObjectURL(link.href),15000)};draw();</script></html>'''
