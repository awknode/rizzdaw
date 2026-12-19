"""Replay an original Colors performance before changing any stack parameter."""
from pathlib import Path
import argparse
import json
import subprocess as sp
import tempfile

from forge_lab_phase import np, wavfile, butter, sosfiltfilt, windows, summarize, stats
from forge_lab_prism import renderer, write, digest
from forge_clock_match import match


def run(worker, colors, out):
    exe, trace = renderer(worker)
    root = colors/'raw'
    manifest = root/'manifest.json'
    if digest(manifest) != '80c383007a6860f49c32f0d4153094eda8ff533a3f855d4b481e90091cdbd76f':
        raise ValueError('Unexpected performance')
    demo = json.loads(manifest.read_bytes())['demos'][0]
    original = root/demo['file']
    recipe = root/demo['patch_file']
    if (digest(recipe) != '8fc12682864835a78e4b27ed56475de1b086fb1a8921813ff1fd656704f13c19'
            or digest(original) != '7afcba40fa56a7b5c87fbdc72fa93dc16bba9e8eb9d460edfc406c6cdd16303d'):
        raise ValueError('Changed Estuary source')
    out.mkdir(mode=0o700)
    for sub in ('legacy','trial','matched'):
        (out/sub).mkdir()
    score = out/'score.json'
    write(score,[18048,[(n['start_tick'],n['start_tick']+n['gate_ticks'],n['key'],n['velocity'],n['lane'])
                        for n in demo['notes']]])
    grid = list(windows(demo,48000))
    low = butter(4,(20,120),btype='bandpass',fs=48000,output='sos')
    high = butter(4,600,btype='highpass',fs=48000,output='sos')

    def play(change, patch, path, block):
        p = json.loads(recipe.read_bytes())
        p['set'].update(change)
        write(patch,p)
        timing = json.loads(sp.check_output([exe,patch,score,'48000',str(block),path,'84']))
        rate, x = wavfile.read(path)
        if rate != 48000 or x.shape != (demo['frames'],2) or not np.isfinite(x).all():
            raise ValueError('Score framing')
        x = x.astype(float)
        full, rms = summarize(x,grid)
        bass, _ = summarize(sosfiltfilt(low,x,axis=0,padlen=12000),grid,rms)
        highs = stats(sosfiltfilt(high,x,axis=0,padlen=12000))
        return dict(change=change, full=full, bass=bass, high=highs, peak=float(abs(x).max()),
                    sha256=digest(path), timing=timing, block=block)

    a = out/'legacy/estuary.wav'
    base = play({},out/'legacy/estuary.patch.json',a,480)
    if not np.array_equal(wavfile.read(a)[1],wavfile.read(original)[1]):
        raise ValueError('Original performance does not null')
    rows = [base]
    for change in [{'osc1.spread':v} for v in (.65,.45,.25)] + [
            {'osc1.random':v} for v in (.5,.35,.2,0.)] + [
            {'osc1.blend':v} for v in (.6,.45,.3)] + [
            {'osc1.blend':.55,'osc2.spread':.94},
            {'osc1.random':.35,'osc2.spread':.94},
            {'osc1.spread':.45,'osc2.spread':.94}] + [
            {'osc1.blend':blend,'osc2.spread':spread}
            for blend in (.22,.26,.30,.32) for spread in (.88,.96)]:
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            rows.append(play(change,Path(tmp)/'patch.json',Path(tmp)/'probe.wav',127))
    def width(row):
        return row['high']['side_rms']/row['high']['stereo_rms']
    for row in rows:
        print(row['change'],row['bass']['negative_windows'],round(row['bass']['worst_loss']['mono_loss_db'],3),
              round(width(row)/width(base),3),round(row['peak'],3))
    write(out/'sweep.json',dict(rows=rows,build=trace,script=digest(Path(__file__)),
                                score=digest(score),source=digest(original)))
    # Keep the 600 Hz+ side fraction, then minimize the worst remaining bass loss.
    eligible = [r for r in rows[1:] if r['bass']['negative_windows']==0 and r['peak']<1
                and .85 <= width(r)/width(base) <= 1.15]
    if not eligible:
        raise ValueError('No candidate passed the bass and stereo constraints')
    best = min(eligible,key=lambda r:r['bass']['worst_loss']['mono_loss_db'])
    b = out/'trial/estuary.wav'
    repeat = play(best['change'],out/'trial/estuary.patch.json',b,511)
    if repeat['sha256'] != best['sha256']:
        raise ValueError('Changed across partitions')
    pairs=[]
    for folder in ('legacy','trial'):
        _, data = wavfile.read(out/folder/'estuary.wav')
        wavfile.write(out/folder/'mono.wav',48000,np.repeat(data.mean(axis=1,keepdims=True),2,axis=1))
    for name in ('estuary','mono'):
        metrics=match(out,name,demo['frames']/48000,'trial')
        pairs.append(dict(name=name,study='Estuary Glass · stack comparison',metrics=metrics,
                          a=f'legacy/{name}.wav',b=f'trial/{name}.wav',
                          matched_a=f'matched/{name}-A.wav',matched_b=f'matched/{name}-B.wav'))
    write(out/'pairs.json',dict(pairs=pairs))
    write(out/'chosen.json',repeat)
    # Unseen registers. Do not use these results to choose the winner.
    source_score = json.loads(score.read_bytes())
    checks = {}
    for shift in (-12, -5, 5):
        score = out/f'shift-{shift}.json'
        write(score,[source_score[0],[(t,u,key+shift,v,lane) for t,u,key,v,lane in source_score[1]]])
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            checks[shift] = [play(change,Path(tmp)/'held.json',Path(tmp)/f'{i}.wav',127)
                             for i,change in enumerate(({},best['change']))]
    write(out/'holdout.json',checks)
    print('Chosen',repeat['change'])


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for arg in ('worker','colors','out'):
        parser.add_argument(arg,type=Path)
    run(**vars(parser.parse_args()))
