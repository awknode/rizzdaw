"""Static publisher. Run with Python 3.10+; no CDN or production runtime."""
import argparse
import json
import shutil
import struct
import zipfile
from functools import cache
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parent
OUT = ROOT / 'dist'
HOST = 'https://daw.rizz.click'
GIT = 'https://github.com/mojomast/rizzdaw'
VERSION = '0.8.3'
TAG = f'v{VERSION}'
SRC = f'{GIT}/tree/{TAG}'
RELEASE = f'{GIT}/releases/tag/{TAG}'
ASSETS = f'{GIT}/releases/download/{TAG}'
WINDOWS_ZIP = f'{ASSETS}/rizzdaw-{VERSION}-windows-x64.zip'
CHECKSUMS = f'{ASSETS}/SHA256SUMS.txt'
PACKAGE_INFO = 'Windows 10/11 x64 · Portable ZIP · 58 MB'
SOURCE_ZIP = f'{GIT}/archive/refs/tags/{TAG}.zip'
BUILD = f'{GIT}/blob/{TAG}/README.md#build-and-run'
SESSION = json.loads((ROOT/'content/night-market.json').read_text(encoding='utf8'))
GUIDES = [SESSION] + json.loads((ROOT/'content/guides.json').read_text(encoding='utf8'))
FEATURES = json.loads((ROOT/'content/features.json').read_text(encoding='utf8'))
PREVIEW = json.loads((ROOT/'content/preview.json').read_text(encoding='utf8'))
SONGS = json.loads((ROOT/'content/songs.json').read_text(encoding='utf8'))
NOTES = json.loads((ROOT/'content/showcase.json').read_text(encoding='utf8'))
MASTERS = json.loads((ROOT/'content/masters.json').read_text(encoding='utf8'))
BRANCH = f'{GIT}/tree/{TAG}'
DOCS = f'{GIT}/blob/{TAG}/docs'
STYLES = {'silt-radio':'Dusty hip hop', 'rose-quartz':'Deep house', 'signal-hill':'Liquid breaks'}
KEYS = {'Dm':'D minor', 'Ab':'A♭ major', 'Em':'E minor'}
TRACKS = [
    *((s['slug'], s['name'], s['seconds'], NOTES[s['slug']]['key'], s['bpm']) for s in MASTERS),
    ('night-market', 'Night Market', SESSION['seconds'], SESSION['key'], SESSION['bpm']),
    *((s['slug'], s['name'], s['seconds'], KEYS[s['key']], s['bpm']) for s in SONGS),
    ('afterglow', 'Afterglow', 8, 'A minor', 120),
    ('radio-walk', 'Radio Walk', 8, 'A minor', 120),
    ('moonrise', 'Moonrise', 8, 'A minor', 120),
]
FAQ = [
    ('What’s new in this release?', f'Version {VERSION} ships the <strong>production series</strong>: automation lanes for mixer and plugin parameters, a plugin browser with presets/freeze/A-B comparison, time stretching and pitch shifting, groove and velocity tools, and the layered Rizz Rack with macros. VST3 hosting expands to mainstream commercial plugins — effects with sidechain inputs and instruments with multiple outputs now load with main-stereo playback. Read the <a href="{RELEASE}">release notes</a> for verification details. Projects saved in {VERSION} may not open in the older 0.1.0 download.'),
    ('Is RizzDAW free?', f'Yes. RizzDAW is open source under your choice of the MIT or Apache 2.0 license. You can read, build and modify the <a href="{SRC}">source code</a>.'),
    (f'How do I install RizzDAW {VERSION}?', f'<a href="{WINDOWS_ZIP}">Download the Windows x64 ZIP</a>, extract the entire folder and run <strong>rizzdaw.exe</strong>. Keep rizzdaw-cli.exe beside it for export and plugin scanning. No installer or administrator access is needed. The app is unsigned, so Windows may show a warning. See the <a href="{RELEASE}">release notes</a> for instructions on verifying the <a href="{CHECKSUMS}">SHA-256 checksum</a>.'),
    ('Can I use RizzDAW on Linux?', f'Yes. Linux x86-64 users can <a href="{SOURCE_ZIP}">download the source</a> and follow the <a href="{BUILD}">build instructions</a>. The prebuilt ZIP is for Windows only.'),
    ('Which systems are supported?', f'RizzDAW targets Windows 10 and 11 x64 and Linux x86-64. You’ll need a working GPU driver. Version {VERSION} passed the native Windows 11 checks. See the <a href="{SRC}/docs/evidence/windows-signal-integration.md">Windows test report</a> and <a href="{SRC}/docs/linux-development.md">Linux setup guide</a>.'),
    ('Can I use my own samples and plugins?', 'Import WAV, FLAC, MP3 or Ogg audio and play slices with the sampler. Scan trusted VST3 or CLAP effects and instruments — including commercial plugins with sidechain inputs or multiple outputs, which play through their stereo main buses. Automate effect parameters with lanes, freeze chains to save CPU, and print MIDI notes through an instrument to a new audio track.'),
    ('Do I need an AI agent to make music?', f'No. All of the music tools run locally. If you choose to connect an agent, it can propose edits to a saved project and create a new version. Live playback control requires a separate opt-in. Read the <a href="{SRC}/docs/agent-guide.md">agent guide</a>.'),
    ('How do I open the demo project?', 'Download <a href="media/audio/night-market.zip" download>Night Market</a>, extract the entire folder and follow the <a href="night-market.html">guided session</a>. Keep the WAV files beside the project. For the shorter lessons, use the <a href="media/audio/afterglow.zip" download>Afterglow project pack</a>.'),
    ('What happens when I click a clip?', 'The matching editor opens below the timeline. MIDI opens the piano roll, a drum print with a saved pattern opens Drums, and other audio opens Sampler. Choose Float to see the mixer alongside the editor. Browsing alone leaves the song unchanged.'),
]

ICONS = dict(
    arrow='M5 12h14m-6-6 6 6-6 6', up='M6 18 18 6M7 6h11v11', down='M12 4v16m-6-6 6 6 6-6',
    download='M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4', close='M6 6l12 12M18 6 6 18', menu='M3 7h18M3 17h18',
    play='M6 4v16l13-8z', pause='M6 4h4v16H6zM14 4h4v16h-4z', next='M5 5v14l10-7zM18 5h1v14h-1z',
    volume='M3 9h4l5-4v14l-5-4H3zM16 8q4 4 0 8m3-11q7 7 0 14', mute='M3 9h4l5-4v14l-5-4H3zM16 10l5 5m0-5-5 5',
    more='M6 9l6 6 6-6', expand='M4 10V4h6m4 0h6v6m0 4v6h-6m-4 0H4v-6',
    arrange='M3 4h12v4H3zM7 10h14v4H7zM3 16h15v4H3z', create='M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
    record='M12 2a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3M5 10a7 7 0 0 0 14 0M12 17v5',
    mix='M5 3v5m0 4v9m7-18v11m0 4v3m7-18v3m0 4v11M3 8h4v4H3zM10 14h4v4h-4zM17 6h4v4h-4z',
    export='M4 14v6h16v-6M12 15V3m-5 5 5-5 5 5', agents='M5 6l6 6-6 6m8 0h6',clock='M12 7v5l3 2M12 3a9 9 0 1 1 0 18 9 9 0 1 1 0-18',
    github='M12 .8a11.5 11.5 0 0 0-3.64 22.41c.58.1.79-.25.79-.56v-2.13c-3.21.7-3.88-1.36-3.88-1.36-.52-1.34-1.28-1.7-1.28-1.7-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.18 1.77 1.18 1.03 1.77 2.71 1.26 3.37.96.1-.75.4-1.26.73-1.55-2.56-.29-5.25-1.28-5.25-5.7 0-1.26.45-2.29 1.19-3.1-.12-.29-.51-1.46.11-3.05 0 0 .97-.31 3.17 1.18a11 11 0 0 1 5.78 0c2.2-1.49 3.17-1.18 3.17-1.18.62 1.59.23 2.76.11 3.05a4.45 4.45 0 0 1 1.19 3.1c0 4.43-2.7 5.41-5.27 5.69.41.36.78 1.06.78 2.14v3.17c0 .31.21.67.8.56A11.5 11.5 0 0 0 12 .8Z')

def icon(name):
    style = 'fill="currentColor"' if name in ('github','play','pause','next') else 'fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"'
    return f'<svg class="i {name}" viewBox="0 0 24 24" {style} aria-hidden="true"><path d="{ICONS[name]}"/></svg>'


@cache
def screenshot(name):
    if Path(name).name != name or not name.endswith('.png'):
        raise ValueError(f'Invalid screenshot name: {name}')
    source = ROOT.parent/'docs/screenshots'/name
    with source.open('rb') as f:
        header = f.read(24)
    if header[:8] != b'\x89PNG\r\n\x1a\n':
        raise ValueError(f'Not a PNG: {source}')
    shutil.copy(source, OUT/'screens')
    return struct.unpack('>II', header[16:24])


def picture(item):
    w, h = screenshot(item['image'])
    return f'''<button class="shot" data-expand aria-label="Enlarge screenshot: {escape(item['alt'])}">
      <img src="screens/{item['image']}" width="{w}" height="{h}" loading="lazy" alt="{escape(item['alt'])}"><span>{icon('expand')}</span></button>'''


def publish(file, title, description, body):
    home = '' if file=='index.html' else './'
    url = HOST+'/' + (file if home else '')
    logo = '<a class="logo" href="./"><img width="37" height="37" src="mark.svg" alt="">RizzDAW</a>'
    links = ''.join(f'<a href="{home}#{slug}">{label}</a>' for slug,label in [('overview','Overview'),('new','What’s new'),('features','Features'),('tutorials','Tutorials'),('faq','FAQ')])
    html = f'''<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{escape(title)}</title><meta name="description" content="{escape(description)}"><meta name="theme-color" content="#090a0c">
<link rel="canonical" href="{url}"><meta property="og:url" content="{url}"><meta property="og:title" content="{escape(title)}"><meta property="og:description" content="{escape(description)}"><meta property="og:image" content="{HOST}/media/share.jpg"><meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="mark.svg"><link rel="preload" href="media/fonts/display.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="site.css?v=showcase"><script src="site.js?v=showcase" defer></script></head>
<body class="{'reading' if home else 'landing'}"><a class="skip" href="#main">Skip to content</a>
<header><div class="wrap top">{logo}<nav id="nav" aria-label="Main">{links}</nav><div class="actions"><a class="repo" aria-label="GitHub repository" href="{GIT}">{icon('github')}</a><a href="{home}#get" class="btn compact" data-get>{icon('download')} Get RizzDAW</a><button class="hamburger" aria-label="Toggle navigation" aria-expanded="false" aria-controls="nav">{icon('menu')}{icon('close')}</button></div></div></header>
<main id="main">{body}</main>
<footer><div class="wrap foot">{logo}<div class="footlinks"><a href="{SRC}/docs/agent-guide.md">Agent guide {icon('up')}</a><a href="{GIT}/issues">Report an issue {icon('up')}</a><a href="{GIT}">GitHub {icon('up')}</a></div><small>MIT / Apache 2.0</small></div></footer>
<dialog id="zoom" aria-label="Screenshot viewer"><div class="zoom-bar"><button class="close-dialog" aria-label="Close screenshot">{icon('close')}</button><button id="size" aria-pressed="false">Actual size</button><span id="image-count"></span><button id="earlier" aria-label="Previous screenshot">{icon('arrow')}</button><button id="later" aria-label="Next screenshot">{icon('arrow')}</button></div><div class="viewport" tabindex="0" role="region" aria-label="Screenshot"><img alt=""></div><p id="image-caption" aria-live="polite"></p></dialog>
<dialog id="release" aria-labelledby="release-title"><button class="close-dialog" aria-label="Close">{icon('close')}</button><div class="eyebrow">Windows release</div><h2 id="release-title">RizzDAW {VERSION}</h2>
<p>{PACKAGE_INFO}. The Inspire preview is available separately as <a href="{BRANCH}">source code</a>.</p>
{download_links()}
<hr><h3>Play your first song</h3><p>Extract the whole folder and run <strong>rizzdaw.exe</strong>. Choose File → Open Project, open <strong>Night Market.rizz.json</strong> in examples/night-market and press Space.</p>
<p>The app is unsigned. Windows may show a warning. The <a href="{RELEASE}">release notes</a> explain how to verify your download.</p>
<a class="text-link" href="{BUILD}">Build from source on Linux {icon('up')}</a></dialog>
</body></html>'''
    (OUT/file).write_text(html,encoding='utf8')


def clock(seconds):
    return f'{int(seconds)//60}:{int(seconds)%60:02}'


def player():
    items = ''
    for slug,name,duration,key,bpm in TRACKS:
        levels = json.loads((ROOT/f'media/audio/{slug}.json').read_text())
        if slug in NOTES:
            pack, url, label, download = slug, f'showcase.html#{slug}', f'Inside {name}', 'Project ZIP · Preview'
        elif slug in STYLES:
            pack, url, label, download = 'factory', f'inspire.html#{slug}', 'Explore the Inspire preview', 'Factory ZIP · Preview'
        elif slug == 'night-market':
            pack, url, label, download = slug, 'night-market.html', 'Explore Night Market', 'Download project'
        else:
            pack, url, label, download = 'afterglow', 'open-afterglow.html', 'Explore Afterglow', 'Afterglow project pack'
        items+=f'<button data-track="{slug}" data-duration="{duration}" data-meta="{bpm:g} BPM · {escape(key)}" data-peaks="{json.dumps(levels)}" data-pack="{pack}" data-guide="{url}" data-label="{escape(label)}" data-download="{download}">{escape(name)}</button>'
    slug, name, duration, key, bpm = TRACKS[0]
    covers = ''.join(f'''<button data-preview="{item['slug']}" aria-pressed="false">
        <img src="media/{item['slug']}.webp" width="62" height="62" alt="">
        <span><strong>{escape(item['name'])}</strong><small>{escape(NOTES[item['slug']]['style'])} · {clock(item['seconds'])}</small></span>
        {icon('play')}{icon('pause')}</button>''' for item in MASTERS)
    return f'''<section class="player" aria-label="Listen to music made in RizzDAW" id="listen">
      <div class="track"><img id="cover" src="media/{slug}.webp" alt="" width="60" height="60"><div><button id="select" aria-expanded="false" aria-controls="tracks"><span>{escape(name)}</span>{icon('more')}</button><div class="metadata">{bpm:g} BPM · {escape(key)}</div></div><div hidden id="tracks">{items}</div></div>
      <div class="controls"><button id="prev" aria-label="Previous demo">{icon('next')}</button><button id="play" aria-label="Play demo">{icon('play')}{icon('pause')}</button><button id="next" aria-label="Next demo">{icon('next')}</button></div>
      <div class="scrub"><canvas aria-hidden="true"></canvas><input id="seek" type="range" min="0" max="{duration}" step="0.01" value="0" aria-label="Seek in demo"></div>
      <span class="counter"><span id="time">0:00</span> / <span id="duration">{clock(duration)}</span></span>
      <div class="loud"><button aria-label="Mute" id="mute">{icon('volume')}{icon('mute')}</button><input aria-label="Volume" id="level" type="range" min="0" max="1" value="0.75" step="0.01"></div>
      <audio preload="none" src="media/audio/{slug}.mp3"></audio><span id="error" role="status"></span></section>
      <div class="session-links"><a id="walkthrough" href="showcase.html#{slug}">Inside {escape(name)} {icon('arrow')}</a><a id="pack" download href="media/audio/{slug}.zip">Project ZIP · Preview {icon('download')}</a></div>
      <div class="singles" role="group" aria-label="Play a showcase track">{covers}</div>'''


def features():
    tags = ['Arrangement','Creation','Recording','Mixing','Export','AI agents']
    controls, panels = '', ''
    for group,tag in zip(FEATURES,tags,strict=True):
        slug=group['slug']
        controls+=f'<a href="#{slug}" data-panel="{slug}">{icon(slug)} {tag}</a>'
        items=''.join(f'''<li><h4>{escape(x['title'])}</h4><p>{escape(x['text'])}</p></li>''' for x in group['features'])
        panels+=f'''<article class="panel" id="{slug}"><div><h3>{escape(group['title'])}</h3><p>{escape(group['intro'])}</p>{picture(group)}</div><ul>{items}</ul></article>'''
    return f'<div class="switches">{controls}</div>{panels}'


def lesson_step(number, step):
    art = ''
    if 'image' in step:
        art = f'<figure>{picture(step)}<figcaption>{escape(step["caption"])}</figcaption></figure>'
    cue = ''
    if 'cue' in step:
        seconds = step['cue']
        if not 0 <= seconds < SESSION['seconds']:
            raise ValueError('Cue outside the recording')
        cue = f'<button class="cue" data-cue="{seconds}" aria-pressed="false">{icon("play")}{icon("pause")}<span>Listen from {clock(seconds)}</span></button>'
    return f'''<li id="step-{number}"><h2><a href="#step-{number}">{escape(step['title'])}</a></h2><p>{escape(step['text'])}</p>{cue}{art}</li>'''


def windows_button():
    return f'<a class="btn" href="{WINDOWS_ZIP}">{icon("download")} Download for Windows</a>'


def download_links():
    return f'''<div class="downloads">{windows_button()}
    <a class="text-link" href="{CHECKSUMS}">SHA-256 checksum {icon('down')}</a></div>'''


def tutorials():
    cards=''
    for n,item in enumerate(GUIDES):
        slug,title=item['slug'],escape(item['title'])
        cards+=f'''<a class="lesson" href="{slug}.html"><span class="num">{n+1:02}</span><img loading="lazy" src="screens/{item['image']}" alt="" width="112" height="70"><span class="topic">{escape(item['category'])}</span><strong>{title}</strong><span class="duration">{icon('clock')} {item['minutes']} min</span>{icon('arrow')}</a>'''
        steps=''.join(lesson_step(i,s) for i,s in enumerate(item['steps'],1))
        contents=''.join(f'<a href="#step-{i}"><span>{i:02}</span> {escape(s["title"])}</a>' for i,s in enumerate(item['steps'],1))
        pack = 'night-market' if item is SESSION else 'afterglow'
        name = 'Night Market project' if item is SESSION else 'Afterglow projects'
        audio = '<audio id="example" controls preload="none" src="media/audio/night-market.mp3" aria-label="Night Market"></audio><span role="status" id="cue-status"></span>' if item is SESSION else ''
        nxt=GUIDES[(n+1)%len(GUIDES)]
        publish(slug+'.html', item['title']+' — RizzDAW tutorials',item['intro'],f'''<article class="reader wrap"><a class="back" href="./#tutorials">{icon('arrow')} All tutorials</a>
        <div class="eyebrow">{item['category']} &nbsp; / &nbsp; {item['minutes']} min</div><h1>{title}</h1><p class="summary">{escape(item['intro'])}</p>
        {audio}{picture(item)}<aside><h3>Before you start</h3><p>{escape(item['needs'])}</p><a class="text-link" download href="media/audio/{pack}.zip">Download {name} {icon('download')}</a></aside>
        <details class="outline"><summary>Jump to a step <span>{len(item['steps'])} steps</span></summary>{contents}</details>
        <ol>{steps}</ol><aside><h3>Studio tip</h3><p>{escape(item['tip'])}</p></aside><a class="lesson" href="{nxt['slug']}.html"><span class="topic">Up next</span><strong>{escape(nxt['title'])}</strong>{icon('arrow')}</a></article>''')
    return cards


def project_pack(folder):
    """Include the editable source and its audio, never local build/cache files."""
    src = ROOT.parent/'examples'
    if folder in NOTES:
        src = src/'showcase'
    src = src/folder
    files = sorted(p for p in src.rglob('*') if p.suffix.lower() in
                   {'.rizz', '.json', '.mid', '.wav', '.md', '.py', '.txt'}
                   and not any(part.startswith('.') for part in p.relative_to(src).parts))
    if folder in NOTES:
        # Only the score, its referenced audio and the song notes travel with the ZIP.
        project, = src.glob('*.rizz.json')
        media = json.loads(project.read_text(encoding='utf8'))['project']['media']
        needed = {src/m['rel_path'] for m in media}
        if not needed.issubset(files):
            raise ValueError(f'Unresolved project media: {needed.difference(files)}')
        files = [project, src/'README.md', *sorted(needed)]
    elif folder == 'factory':
        files = [p for p in files if p.suffix != '.py']
        catalog = json.loads((src/'catalog.json').read_text(encoding='utf8'))
        if len(catalog) != 303 or any(src/item['path'] not in files for item in catalog):
            raise ValueError('Incomplete factory pack')
    if not any(p.name.endswith(('.rizz','.rizz.json')) for p in files):
        raise ValueError(f'No editable project in {src}')
    with zipfile.ZipFile(OUT/f'media/audio/{folder}.zip','w') as archive:
        for p in files + [ROOT.parent/'LICENSE-MIT',ROOT.parent/'LICENSE-APACHE']:
            if p.is_symlink() or not p.resolve().is_relative_to(ROOT.parent):
                raise ValueError(f'Unexpected source path: {p}')
            path = p.relative_to(src).as_posix() if p.is_relative_to(src) else p.name
            entry = zipfile.ZipInfo(f'{folder}/{path}')
            entry.external_attr = 0o100644 << 16
            data = p.read_bytes()
            if p.suffix == '.md' and folder == 'factory':
                data = data.split(b'## Rebuild or verify')[0]+f'Generator and rebuild instructions: {BRANCH}/examples/factory\n'.encode()
            elif p.suffix == '.md' and folder in NOTES:
                data = data.split(b'\n## Rebuild')[0].split(b'\n## Regenerate')[0]
                data += b'\nOriginal music, arrangements, patches and sounds: [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).\n'
                data += f'\n[Generator source and instructions]({GIT}/tree/site/inspire/examples/showcase/{folder})\n'.encode()
            elif p.suffix == '.md':
                data = data.replace(b'](../../docs/screenshots/',
                                    f'](https://raw.githubusercontent.com/mojomast/rizzdaw/refs/tags/{TAG}/docs/screenshots/'.encode())
                data = data.replace(b'](../../',f']({SRC}/'.encode())
            archive.writestr(entry,data,compress_type=zipfile.ZIP_DEFLATED,compresslevel=9)


def preview_links():
    return ''.join(f'<a href="inspire.html#{p["slug"]}">{escape(p["topic"])}</a>' for p in PREVIEW) + '<a href="inspire.html#agents">Agent tools</a>'


def showcase_page():
    cards, links = '', ''
    for index, song in enumerate(MASTERS, 1):
        slug, name = song['slug'], escape(song['name'])
        info = NOTES[slug]
        links += f'<a href="#{slug}">{name}</a>'
        cues = ''
        for seconds, caption in info['cues']:
            if not 0 <= seconds < song['seconds']:
                raise ValueError(f'Invalid cue in {name}')
            cues += f'''<button class="cue" aria-pressed="false" data-at="{seconds}">{icon('play')}{icon('pause')}<time>{clock(seconds)}</time> {escape(caption)}</button>'''
        size = (OUT/f'media/audio/{slug}.zip').stat().st_size/1_000_000
        cards += f'''<article class="single" id="{slug}">
          <img src="media/{slug}.webp" width="840" height="840" alt="">
          <div><div class="eyebrow">0{index} / {escape(info['style'])}</div><h2>{name}</h2>
          <div class="metadata">{song['bpm']:g} BPM · {escape(info['key'])} · {song['tracks']} tracks · {clock(song['seconds'])}</div>
          <p>{escape(info['intro'])}</p><audio controls preload="none" aria-label="Play {name}" src="media/audio/{slug}.mp3"></audio>
          <div class="chapters">{cues}</div><span role="status"></span>
          <details><summary>Inside the session<span></span></summary><p>{escape(info['session'])}</p>{picture(info)}</details>
          <div class="ctas"><a class="btn secondary" download href="media/audio/{slug}.zip">{icon('download')} Project ZIP · {size:.1f} MB</a>
          <a class="text-link" download href="media/audio/{slug}.mp3">MP3 {icon('download')}</a></div></div></article>'''
    publish('showcase.html', 'Gravity, Neon Cathedral & Paper Lanterns — RizzDAW sessions',
        'Play three original productions, jump to key moments and download the editable Inspire sessions.',f'''
      <div class="wrap tour showcase"><div class="tour-head"><a class="back" href="./#listen">{icon('arrow')} All demos</a>
      <div class="eyebrow">Made with RizzDAW / Inspire preview</div><h1>Three studio sessions</h1>
      <p class="intro">Follow a sliding bass line, a soaring synth melody and a quiet piano theme. Play each piece from the start or jump to a moment in the mix.</p>
      <p class="status">For editing, extract the whole ZIP and open the .rizz.json file in an <a href="{BRANCH}#build-and-run">Inspire source build</a>. These sessions need newer instruments and effects than the Windows v{VERSION} download.</p>
      <div class="topics">{links}</div></div>{cards}
      <div class="tour-end"><h2>Make your own version</h2><p>The original music and sounds are CC0. Keep the WAVs beside the project and use Collect and Save to start your own edit.</p>
      <div class="ctas"><a class="text-link" href="inspire.html#synth">Explore the instruments {icon('arrow')}</a><a class="text-link" href="inspire.html#songs">More editable songs {icon('arrow')}</a></div></div></div>''')


def preview_section():
    return f'''<section id="new" class="block wrap"><div class="spotlight"><div>
    <div class="eyebrow">What’s new · Development preview</div><h2>Meet Inspire</h2>
    <p class="intro">Play 104 new synth presets, build a beat from your own samples and piece together a vocal from multiple takes. Explore three new songs you can edit track by track.</p>
    <div class="ctas"><a class="btn" href="inspire.html">Tour the preview {icon('arrow')}</a><a class="text-link" href="showcase.html">Hear the songs {icon('play')}</a></div>
    <p class="status">Preview through 0.7 · Source only. The Windows ZIP is v{VERSION}.</p></div>
    {picture(PREVIEW[0])}</div><div class="topics">{preview_links()}</div>
    <div class="ctas"><a class="text-link" href="wobble.html">NL1 preview · Make it wobble {icon('arrow')}</a></div></section>'''


def wobble_page():
    # Equal beat widths. Each complete curve represents one filter cycle.
    beats = ''
    for count, division in enumerate(('1/4', '1/8', '1/8T', '1/16'), 1):
        curve = 'c 12 0 12 -48 24 -48 s 12 48 24 48 ' * count
        beats += f'''<li><span>Beat {count}</span><strong>{division}</strong>
        <svg aria-hidden="true" viewBox="0 0 {48*count} 60" preserveAspectRatio="none">
        <path d="M0 54 {curve}" vector-effect="non-scaling-stroke"/></svg>
        <span>{count} {'cycle' if count == 1 else 'cycles'}</span></li>'''
    publish('wobble.html', 'Make it wobble — RizzDAW NL1 preview',
        'Count a four-beat bass pattern, route a Forge filter sweep and follow the first drop in the Pressure Lock starter. An NL1 development preview.', f'''
    <div class="wrap tour wobble"><div class="tour-head">
    <a class="back" href="./#new">{icon('arrow')} RizzDAW home</a>
    <div class="eyebrow">NL1 · Development preview</div><h1>Make it wobble</h1>
    <p class="intro">Hold one bass note. Tap four steady beats. Now fit one sweep into the first beat, two into the next, three into the third and four into the last.</p>
    <p class="status">This walkthrough needs an NL1 development build. The <a href="./#get">v{VERSION} Windows download</a> doesn’t include NL1.</p>
    <ol class="pulse-grid" aria-label="One bar of filter motion">{beats}</ol>
    <p class="status">Rhythm diagram · Each rise and fall opens and closes the filter. At 140 BPM the triplets run at 7 Hz.</p>
    <div class="topics"><a href="#patch">Choose a sound</a><a href="#pattern">Set the rhythm</a><a href="#drop">Follow the drop</a></div></div>
    <section class="tour-row" id="patch"><div><div class="eyebrow">01 · Forge</div><h2>Give the filter something to bite into</h2></div>
    <div class="tour-copy"><p>In MIDI Studio, put a sustained synth note on its own track. Save the project. In <strong>Files</strong>, search for <code>type:forge bank:wobble</code>. Click <strong>Wobble 1/8T</strong> to audition it. Drop the preset on the synth track to open a Forge draft.</p>
    <p>Choose <strong>Apply</strong> and play the phrase. Keep tapping quarter notes. Listen for three bright pulses between each tap and the next.</p>
    <p class="prompt">Too subtle? Reopen <strong>Project → Forge instrument…</strong>, choose the track and try a lower <strong>Cutoff</strong> on <strong>Filter</strong>. Apply and replay the same note.</p></div></section>
    <section class="tour-row" id="pattern"><div><div class="eyebrow">02 · Modulation</div><h2>Speed up without changing tempo</h2></div>
    <div class="tour-copy"><p>In Forge, open <strong>Mod</strong>. Find the route from <code>lfo1</code> to <code>filter1.cutoff</code>. The oscillator sets the pace. <strong>Depth</strong> sets how far the filter travels.</p>
    <p>Choose <strong>LFO 1 → Rate pattern → Start pattern</strong>. The four rates match the diagram. Each step lasts half a bar. Change each <strong>Length</strong> to <strong>1/4</strong> to fit all four into one bar. Apply, then play.</p>
    <details><summary>What if I want a pause?</summary><p>Set one step’s <strong>Rate</strong> to <strong>hold</strong> to freeze the sweep while the note continues. Choosing a fixed <strong>Wobble Rate</strong> on Simple clears the pattern.</p></details></div></section>
    <section class="tour-row" id="drop"><div><div class="eyebrow">03 · Pressure Lock</div><h2>Hear the same idea over four bars</h2></div>
    <div class="tour-copy"><p>Save your work first. In <strong>Files → Styles</strong>, focus <strong>Dubstep · Pressure Lock</strong>. Space auditions this 140 BPM starter. Enter creates a new song. Both need the matching command-line tool beside the app.</p>
    <p>Play from bar 24. Listen for the gap in the snare roll. When the bass arrives, count the diagram again, this time giving each speed a whole bar. Bar 25 has one sweep per beat. By bar 28 there are four.</p>
    <p class="prompt">At bar 29, keep tapping. Can you hear the mid bass switch between three and four sweeps while the low note holds its place?</p>
    <details><summary>Check the rhythm with the CLI</summary><p>From the starter’s folder, run:</p>
    <code class="listen-command">rizzdaw-cli listen Song.rizz --track bass --range 25:30</code>
    <p>Compare <code>journey.rate_hz</code> in <code>per_bar</code> for bars 25–28. Switch to <code>per_beat</code> for bars 29–30. A missing rate is inconclusive.</p></details></div></section>
    <div class="tour-end"><div class="eyebrow">NL1 preview · Practice</div><h2>Try it in reverse</h2>
    <p>Return to your saved phrase. Reverse the four rates, leave every length alone and listen to the last beat. Does the slower sweep make room for the next downbeat?</p>
    <div class="ctas"><a href="#main" class="text-link">Back to the diagram ↑</a><a href="./#tutorials" class="text-link">Browse release tutorials {icon('arrow')}</a></div></div></div>''')


def guide_link(name, title):
    file, _, chapter = name.partition('#')
    if not (ROOT.parent/'docs'/f'{file}.md').is_file():
        raise ValueError(f'Missing guide: {file}')
    return f'<a class="text-link" href="{DOCS}/{file}.md{("#"+chapter) if chapter else ""}">{escape(title)} {icon("up")}</a>'


def preview_topic(item):
    slug = item['slug']
    more = ''
    for label, text, doc in item.get('details', []):
        more += f'<details><summary>{escape(label)}<span></span></summary><p>{escape(text)} {guide_link(doc, "Guide")}</p></details>'
    if slug=='drums':
        more = f'<a class="text-link" href="media/audio/glass-ferry.json" download>Download Glass Ferry · JSON {icon("download")}</a>'
    return f'''<section class="tour-row" id="{slug}">
      <div class="tour-copy"><div class="eyebrow">{escape(item['milestone'])} / {escape(item['topic'])}</div>
      <h2>{escape(item['title'])}</h2><p>{escape(item['intro'])}</p><p>{escape(item['body'])}</p>
      <p class="prompt"><strong>Try it</strong> {escape(item['try'])}</p>{guide_link(item['guide'],item['topic']+' guide')}</div>
      <figure>{picture(item)}<figcaption>{escape(item['caption'])}</figcaption>{more}</figure></section>'''


def preview_page():
    rows = ''.join(preview_topic(item) for item in PREVIEW)
    players = ''
    for song in SONGS:
        slug = song['slug']
        name = escape(song['name'])
        players += f'''<article class="record" id="{slug}"><div><img src="media/{slug}.webp" alt="" width="74" height="74">
        <div><h3>{name}</h3><p>{STYLES[slug]} · {clock(song['seconds'])}</p></div></div>
        <p class="metadata">{song['bpm']} BPM · {KEYS[song['key']]}</p>
        <audio controls preload="none" aria-label="Play {name}" src="media/audio/{slug}.mp3"></audio></article>'''
    size = (OUT/'media/audio/factory.zip').stat().st_size/1_000_000
    publish('inspire.html', 'What’s new in RizzDAW — Inspire preview',
        'Explore the development preview through 0.7 with native screenshots, three original songs and the editable factory library.',f'''
    <div class="wrap tour"><div class="tour-head"><a class="back" href="./#new">{icon('arrow')} RizzDAW home</a>
    <div class="eyebrow">What’s new · 0.1.1 to 0.7</div><h1>Inside Inspire</h1>
    <p class="intro">From recording the first phrase to comparing a master, follow the changes since v{VERSION}. Select any screenshot to see the controls at full size.</p>
    <p class="status">Development preview · Captured on Linux. Windows verification is pending. The <a href="./#get">v{VERSION} download</a> predates these features.</p>
    <div class="ctas"><a href="showcase.html" class="btn">Listen to the new sessions {icon('play')}</a><a class="btn secondary" href="{BRANCH}">Preview source {icon('github')}</a></div>
    <div class="topics">{preview_links()}</div></div>
    <section class="sessions" id="songs"><div class="eyebrow">Factory sessions</div><h2>Three songs to take apart</h2>
    <p class="intro">Each song has seven tracks and 28 bars. Listen for the melody turning upside down at bar 13, then open the full mix and change the notes in Lead or Answer.</p>
    <div class="records">{players}</div>
    <div class="pack-info"><div><h3>Take the factory library</h3><p>200 one‑shots, 20 loops, 20 drum kits, 50 MIDI phrases, 10 starter projects and all three full songs. The original music and sounds are CC0. You can use them commercially.</p></div>
    <a class="btn secondary" href="media/audio/factory.zip" download>{icon('download')} Factory ZIP · {size:.1f} MB</a></div>
    <details><summary>How to open the projects<span></span></summary><p>Use an <a href="{BRANCH}#build-and-run">Inspire source build</a>. Extract the factory folder beside the executable. Open Files → Factory, choose Songs and select a Full Mix. You can also open the project JSON directly in factory/sessions. Keep the WAVs with each project and use Collect and Save to make your own copy. You can use the WAV and MIDI files separately in other software.</p></details></section>
    {rows}
    <section class="tour-row" id="agents"><div class="tour-copy"><div class="eyebrow">Across the preview / Agent tools</div><h2>Review a change before you hear it</h2>
    <p>The command line exposes 18 recipe operations. An agent can trim clips, add a crossfade, write notes, set a drum rack, assign a synth patch or insert effects by name. You can inspect the same parameters in the desktop editors.</p>
    <p>Use plan to check a recipe against the saved project, then apply it to a new sibling file. Use a revision check to catch intervening edits. Live transport needs separate permission in Agent Link.</p>
    {guide_link('agent-guide','Agent guide')}</div>
    <div class="recipe"><h3>Try a chain on Lead</h3><pre tabindex="0"><code>rizzdaw-cli chains "Mirror glass" "Lead"</code></pre><p>This prints a recipe for delay and reverb. Run <code>rizzdaw-cli chains</code> for the full list, or <code>rizzdaw-cli actions</code> for controls and ranges.</p></div></section>
    <section class="tour-end"><h2>Working with the preview</h2><p>The 0.1.1 fixes improve keyboard navigation and recording reliability. Arrange, Compose, Rhythm, Performance, Sound and Inspire build on those changes. Keep a separate copy of existing songs: earlier builds may not recognize new devices.</p>
    <div class="ctas">{guide_link('evidence/inspire-linux','Verification and limitations')}<a href="./#tutorials" class="text-link">Learn the Windows release {icon('arrow')}</a><a class="text-link" href="#main">Back to top ↑</a></div></section></div>''')


def build():
    screenshot.cache_clear()
    OUT.mkdir(exist_ok=True)
    (OUT/'screens').mkdir(exist_ok=True)
    for f in ('mark.svg','site.css','site.js'): shutil.copy(ROOT/f,OUT)
    shutil.copytree(ROOT/'media',OUT/'media',dirs_exist_ok=True)
    for folder in ('afterglow','night-market','factory',*NOTES):
        project_pack(folder)
    shutil.copy(ROOT.parent/'examples/glass-ferry.json',OUT/'media/audio')
    preview_page()
    wobble_page()
    showcase_page()
    faq=''.join(f'<details><summary>{q}<span></span></summary><p>{a}</p></details>' for q,a in FAQ)
    publish('index.html','RizzDAW — Free, open-source music production','Compose, record and mix in RizzDAW, a free, open-source digital audio workstation for Windows and Linux. Hear the demos and learn with editable projects.',f'''
    <div id="overview"><div class="wrap"><div class="hero"><div class="art" aria-hidden="true"><img src="media/signal.webp" alt="" fetchpriority="high"></div>
    <div class="copy"><div class="versions"><a href="{RELEASE}" class="release-note"><span></span>{TAG} · Release notes {icon('up')}</a><a href="inspire.html">0.7 preview {icon('arrow')}</a></div>
    <h1>RizzDAW</h1><p>A free, open-source digital audio workstation for Windows and Linux.</p>
    <div class="ctas">{windows_button()}<a class="btn secondary" href="#features">Explore features {icon('down')}</a></div>
    <div class="platforms">{PACKAGE_INFO} <a href="{BUILD}">Linux build guide {icon('up')}</a></div></div></div>
    <div class="listen-caption"><span><img src="mark.svg" width="19" height="19" alt=""> Made with RizzDAW</span><a href="showcase.html">Studio sessions {icon('arrow')}</a></div>
    {player()}</div></div>
    {preview_section()}
    <section id="features" class="block wrap"><div class="eyebrow">Features · Windows release {TAG}</div><h2>Inside RizzDAW</h2>{features()}</section>
    <section id="tutorials" class="block wrap"><div class="eyebrow">Tutorials · {TAG}</div><h2>Learn by making music</h2><p class="intro">Start with a guided tour of Night Market, or pick a skill below. Each lesson includes a project you can open and screenshots you can enlarge.</p><div class="lessons">{tutorials()}</div></section>
    <section id="faq" class="block wrap"><div><div class="eyebrow">FAQ</div><h2>Questions?</h2></div><div>{faq}</div></section>
    <section id="get" class="wrap end"><div class="eyebrow">{PACKAGE_INFO}</div><h2>Get RizzDAW {VERSION}</h2><p>Includes the app, command-line tools, illustrated guides and two editable projects.<br>Extract the entire folder and run <strong>rizzdaw.exe</strong>.</p>{download_links()}<div class="release-links"><a href="{RELEASE}">Release notes</a><a href="{SOURCE_ZIP}">Source ZIP</a><a href="{BUILD}">Linux build guide</a></div></section>''')
    urls=['','inspire.html','wobble.html','showcase.html']+[x['slug']+'.html' for x in GUIDES]
    (OUT/'sitemap.xml').write_text('<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'+''.join(f'<url><loc>{HOST}/{u}</loc></url>' for u in urls)+'</urlset>')
    (OUT/'robots.txt').write_text('User-agent: *\nAllow: /\nSitemap: '+HOST+'/sitemap.xml\n')


if __name__=='__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base-url', default=HOST, help='Canonical URL including the public subdirectory')
    HOST = parser.parse_args().base_url.rstrip('/')
    build()
