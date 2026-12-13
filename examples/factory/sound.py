"""Original oscillator, noise and struck-mode voices for the factory studies."""

import wave

import numpy as np
from numpy import exp, sin, tanh
from scipy.signal import butter, sosfilt

from score import BAR, phrase, steps

TAU = 2 * np.pi
RATE = 44100
SHOTS = {
    'Kick': .41, 'Sub Kick': .62, 'Snare': .33, 'Clap': .29, 'Rim': .14,
    'Closed Hat': .11, 'Open Hat': .45, 'Shaker': .18, 'Ride': .67,
    'Tom': .37, 'Conga': .26, 'Clave': .14, 'Block': .19, 'Bell': .58,
    'Pluck': .44, 'Bass': .48, 'Keys': .60, 'Chord': .61,
    'Laser': .24, 'Swell': .68,
}
TUNED = {'Bass', 'Sub Kick', 'Bell', 'Pluck', 'Chord', 'Keys'}


def hz(midi):
    return 440 * 2 ** ((midi - 69) / 12)


def pcm(path, x, rate, peak=None):
    if peak:
        x = x * (peak / np.max(np.abs(x)))
    assert .005 < np.max(np.abs(x)) < 1, path
    with wave.open(str(path), 'wb') as f:
        f.setparams((1, 2, rate, 0, 'NONE', ''))
        f.writeframes(np.rint(x * 32767).astype('<i2').tobytes())


def shot(study, index, name):
    rng = np.random.default_rng(7000 + 31*index + list(SHOTS).index(name))
    shade = (index * 7 % 10) / 9
    length = SHOTS[name] * (.83 + .34*shade)
    t = np.arange(round(length * RATE)) / RATE
    white = rng.standard_normal(len(t))
    root = hz(study.pitch(0))

    def noise(lo, hi):
        return sosfilt(butter(2, [lo, hi], 'band', fs=RATE, output='sos'), white)

    def strike(f, sweep, fall):
        return TAU * (f*t + sweep*fall*(1 - exp(-t/fall)))

    if name in ('Kick', 'Sub Kick'):
        sub = name == 'Sub Kick'
        f = root/8 if sub else 45 + 20*shade
        phase = strike(f, 88 + 18*index, .018 - .011*shade)
        body = sin(phase) + .13*sin(2*phase) + .21*white*exp(-t/.003)
        x = tanh((1.2 + 2.1*shade)*body*exp(-4.7*t/length))
    elif name == 'Snare':
        phase = strike(150 + index*11, 84, .015)
        skin = sin(phase) + .54*sin(phase*1.57)
        wire = noise(950 + 180*index, 7100 + 500*index)
        x = skin*exp(-t/.043) + (1.6 - shade)*wire*exp(-5*t/length)
    elif name == 'Clap':
        cloud = noise(550 + index*91, 3200 + 600*index)
        x = np.zeros_like(t)
        for j, gap in enumerate([0, .008, .019, .031]):
            u = t - gap*(.8 + .5*shade)
            x += cloud*(u >= 0)*exp(-u/(.044 if j == 3 else .004))
    elif name in ('Closed Hat', 'Open Hat', 'Ride', 'Shaker'):
        dust = noise(3500 + index*320, 15800)
        metal = sum(sin(TAU*f*t*(.82 + .36*shade))
                    for f in (3481, 4813, 5470, 7301, 8449, 10273))
        if name == 'Shaker':
            x = dust*exp(-((t/length - .34)/.21)**2)*(1 + .42*sin(TAU*(52 + index)*t))
        elif name == 'Ride':
            x = (.23*metal + dust*exp(-t/.12) + .38*sin(TAU*(890 + 37*index)*t))*exp(-4*t/length)
        else:
            x = (dust + .13*metal)*exp(-(6 if name == 'Closed Hat' else 4)*t/length)
    elif name in ('Tom', 'Conga', 'Clave', 'Block', 'Rim'):
        f, bend, harmonic = {
            'Tom': (98, 71, 1.52), 'Conga': (255, 92, 1.32),
            'Clave': (1630, 23, 1.11), 'Block': (584, 26, 2.74), 'Rim': (410, 16, 3.78),
        }[name]
        phase = strike(f*(.73 + .55*shade), bend, .021)
        x = sin(phase) + .55*sin(phase*harmonic) + .3*sin(phase*(3.1 + shade))
        x = x*exp(-6*t/length) + white*exp(-t/.002)
    elif name in ('Bell', 'Keys', 'Pluck'):
        a = TAU*root*t
        ratio = {'Bell': 2.71, 'Keys': 1, 'Pluck': 3}[name]
        mod = sin(ratio*a)*(1 + 3*shade)*exp(-t/(.05 + index*.007))
        x = (sin(a + mod) + .33*sin(a*2.003))*exp(-5*t/length)
    elif name == 'Bass':
        a = TAU*root/8*t
        x = tanh(1.6*sin(a) + (.2 + shade)*sin(a*2) + .62*sin(a*5)*exp(-t/.056))
        x *= exp(-3*t/length)
    elif name == 'Chord':
        x = sum(sin(TAU*hz(study.pitch(d))*t*detune) for d in (0, 2, 4, 6)
                for detune in (1, 1.002 + .005*shade))
        x *= (1 - exp(-t/.016))*exp(-4*t/length)
    elif name == 'Laser':
        x = sin(strike(72 + 29*index, 720 + 160*index, .017 + .03*shade))*exp(-6*t/length)
    elif name == 'Swell':
        x = (noise(700, 2800 + index*550) + .21*sin(strike(1250, -1000, .46)))
        x *= exp(6*(t/length - 1))
    x -= x.mean()
    x *= np.minimum(1, t/.0006)*np.minimum(1, (t[-1]-t)/.014)
    return x


def synth_print(study, notes, tone, rate=16000):
    """Compact mono safety print; the engine plays the live pattern."""
    frames = rate * 240 / study.bpm
    x = np.zeros(round(4 * frames))
    h2, h3 = {'Prism': (.5, .24), 'Silk': (.12, .04), 'Hollow': (0, .42)}[tone]
    for n in notes:
        on = round(n['start'] * frames / BAR)
        off = round((n['start'] + n['duration']) * frames / BAR)
        dest = x[on:off + rate//10]
        t = np.arange(len(dest))/rate
        a = TAU*hz(n['key'])*t
        env = np.minimum(1, t/.006) * np.minimum(1, (t[-1] - t)/.1)**2
        dest += (sin(a) + h2*sin(2*a) + h3*sin(3*a))*env*.16*n['velocity']/127
    return x


LOOP_RATE = 24000


def loop(study, index, bars):
    """Wrap tails and tapped echoes back into the loop, including sub-frame rounding."""
    frames = LOOP_RATE * 240 / study.bpm
    x = np.zeros(round(bars * frames))

    def add(tick, note):
        at = round(tick * frames / BAR)
        x[(at + np.arange(len(note))) % len(x)] += note

    if bars == 4:
        # Soft mallet choir, brushed by a slightly detuned shadow.
        t = np.arange(LOOP_RATE)/LOOP_RATE
        for n in phrase(study, 'Arp'):
            a = TAU*hz(n['key'])*t
            hit = sin(a + 2.4*exp(-t/.031)*sin(2*a)) + .54*sin(a*(1.003 + .0005*index))
            env = (1 - exp(-t/.002))*exp(-t/(.111 + .008*index))
            add(n['start'], hit*env*n['velocity']/127)
        x += .26*np.roll(x, round(frames*3/16))
    else:
        # Tuned percussion: low tonic and fifth with short, airy side strokes.
        t = np.arange(LOOP_RATE//3)/LOOP_RATE
        rng = np.random.default_rng(112 + index)
        for bar in range(2):
            for i, step in enumerate(steps(study.bass)):
                a = TAU*hz(study.pitch(4 if (bar+i) % 3 == 1 else 0))*t/2
                add(bar*BAR + step*240, sin(a + 1.7*exp(-t/.016))*exp(-t/.06))
            for step in steps('1369be' if bar else '36ad'):
                noise = np.diff(rng.standard_normal(len(t)+1))
                add(bar*BAR + step*240 + 23, noise*.085*exp(-t/.022))
    return x
