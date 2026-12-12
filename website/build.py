"""Static publisher. Run with Python 3.10+; no CDN or production runtime."""
import json
import shutil
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parent
OUT = ROOT / 'dist'
HOST = 'https://daw.rizz.click'
GIT = 'https://github.com/mojomast/rizzdaw'
SRC = GIT + '/tree/preview/link'
GUIDES = json.loads((ROOT/'content/guides.json').read_text(encoding='utf8'))
FEATURES = json.loads((ROOT/'content/features.json').read_text(encoding='utf8'))
TRACKS = [('afterglow','Afterglow'),('radio-walk','Radio Walk'),('moonrise','Moonrise')]
FAQ = [
    ('Is RizzDAW free?', f'Yes. RizzDAW is open source under your choice of the MIT or Apache 2.0 license. You can read, build and modify the <a href="{SRC}">source code</a>.'),
    ('Where can I download version 0.1.0?', f'The Windows and Linux binaries are coming soon. The <a href="{GIT}/releases">GitHub releases page</a> is where to check for published builds. You can build the development preview from source today.'),
    ('Which systems are supported?', f'The desktop app targets Windows 10 and 11 x64 and Linux x86-64. You need a working GPU driver. Windows hardware verification is still in progress; see the <a href="{SRC}/docs/STATUS.md">preview status</a> for details.'),
    ('Can I use my own samples and plugins?', 'Import WAV, FLAC, MP3 or Ogg audio and play slices with the sampler. Scan trusted CLAP effects for the mix, or print MIDI notes through a compatible CLAP instrument to a new audio track.'),
    ('Do I need an AI agent to make music?', f'No. All of the music tools run locally. If you choose to connect an agent, it can propose edits to a saved project and create a new version. Live playback control requires a separate opt-in. Read the <a href="{SRC}/docs/agent-guide.md">agent guide</a>.'),
    ('How do I open the demo project?', 'Download the <a href="media/audio/afterglow.zip" download>Afterglow project pack</a>, extract the entire folder and open Afterglow-Mix.rizz.json in RizzDAW. Keep the WAV files beside the project. Start with <a href="open-afterglow.html">your first arrangement</a>.'),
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


def picture(item):
    return f'''<button class="shot" data-expand aria-label="Enlarge screenshot: {escape(item['alt'])}">
      <img src="screens/{item['image']}" loading="lazy" alt="{escape(item['alt'])}"><span>{icon('expand')}</span></button>'''


def publish(file, title, description, body):
    home = '' if file=='index.html' else './'
    url = HOST+'/' + (file if home else '')
    logo = '<a class="logo" href="./"><img width="37" height="37" src="mark.svg" alt="">RizzDAW</a>'
    links = ''.join(f'<a href="{home}#{slug}">{label}</a>' for slug,label in [('overview','Overview'),('features','Features'),('tutorials','Tutorials'),('faq','FAQ')])
    html = f'''<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{escape(title)}</title><meta name="description" content="{escape(description)}"><meta name="theme-color" content="#090a0c">
<link rel="canonical" href="{url}"><meta property="og:url" content="{url}"><meta property="og:title" content="{escape(title)}"><meta property="og:description" content="{escape(description)}"><meta property="og:image" content="{HOST}/media/share.jpg"><meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="mark.svg"><link rel="preload" href="media/fonts/display.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="site.css"><script src="site.js" defer></script></head>
<body class="{'reading' if home else 'landing'}"><a class="skip" href="#main">Skip to content</a>
<header><div class="wrap top">{logo}<nav id="nav" aria-label="Main">{links}</nav><div class="actions"><a class="repo" aria-label="GitHub repository" href="{GIT}">{icon('github')}</a><a href="{home}#get" class="btn compact" data-get>{icon('download')} Get RizzDAW</a><button class="hamburger" aria-label="Toggle navigation" aria-expanded="false" aria-controls="nav">{icon('menu')}{icon('close')}</button></div></div></header>
<main id="main">{body}</main>
<footer><div class="wrap foot">{logo}<div class="footlinks"><a href="{SRC}/docs/agent-guide.md">Agent guide {icon('up')}</a><a href="{GIT}/issues">Report an issue {icon('up')}</a><a href="{GIT}">GitHub {icon('up')}</a></div><small>MIT / Apache 2.0</small></div></footer>
<dialog id="zoom" aria-label="Screenshot viewer"><button class="close-dialog" aria-label="Close screenshot">{icon('close')}</button><img alt=""></dialog>
<dialog id="release" aria-labelledby="release-title"><button class="close-dialog" aria-label="Close">{icon('close')}</button><div class="eyebrow">Release preview</div><h2 id="release-title">Get RizzDAW</h2><p>Version 0.1.0 is coming soon for Windows and Linux. Check GitHub Releases for the first binaries.</p>
<a class="btn" href="{GIT}/releases">Check releases {icon('up')}</a><hr><h3>Build the preview today</h3><p>The development preview requires Rust and platform build tools. Read the setup instructions before building.</p><a class="text-link" href="{SRC}#build-and-run">Build from source {icon('up')}</a></dialog>
</body></html>'''
    (OUT/file).write_text(html,encoding='utf8')


def player():
    items = ''
    for slug,name in TRACKS:
        levels = json.loads((ROOT/f'media/audio/{slug}.json').read_text())
        items+=f'<button data-track="{slug}" data-peaks="{json.dumps(levels)}">{name}</button>'
    return f'''<section class="player" aria-label="Listen to music made in RizzDAW" id="listen">
      <div class="track"><img id="cover" src="media/afterglow.webp" alt="" width="60" height="60"><div><button id="select" aria-expanded="false" aria-controls="tracks"><span>Afterglow</span>{icon('more')}</button><div class="metadata">120 BPM <b>·</b> A minor</div></div><div hidden id="tracks">{items}</div></div>
      <div class="controls"><button id="prev" aria-label="Previous demo">{icon('next')}</button><button id="play" aria-label="Play demo">{icon('play')}{icon('pause')}</button><button id="next" aria-label="Next demo">{icon('next')}</button></div>
      <div class="scrub"><canvas aria-hidden="true"></canvas><input id="seek" type="range" min="0" max="8" step="0.01" value="0" aria-label="Seek in demo"></div>
      <span class="counter"><span id="time">0:00</span> / 0:08</span>
      <div class="loud"><button aria-label="Mute" id="mute">{icon('volume')}{icon('mute')}</button><input aria-label="Volume" id="level" type="range" min="0" max="1" value="0.75" step="0.01"></div>
      <audio preload="none" src="media/audio/afterglow.mp3"></audio><span id="error" role="status"></span></section>'''


def features():
    tags = ['Arrangement','Creation','Recording','Mixing','Export','AI agents']
    controls, panels = '', ''
    for group,tag in zip(FEATURES,tags,strict=True):
        slug=group['slug']
        controls+=f'<a href="#{slug}" data-panel="{slug}">{icon(slug)} {tag}</a>'
        items=''.join(f'''<li><h4>{escape(x['title'])}</h4><p>{escape(x['text'])}</p></li>''' for x in group['features'])
        panels+=f'''<article class="panel" id="{slug}"><div><h3>{escape(group['title'])}</h3><p>{escape(group['intro'])}</p>{picture(group)}</div><ul>{items}</ul></article>'''
    return f'<div class="switches">{controls}</div>{panels}'


def tutorials():
    cards=''
    for n,item in enumerate(GUIDES):
        slug,title=item['slug'],escape(item['title'])
        cards+=f'''<a class="lesson" href="{slug}.html"><span class="num">0{n+1}</span><span class="topic">{item['category']}</span><strong>{title}</strong><span class="duration">{icon('clock')} {item['minutes']} min</span>{icon('arrow')}</a>'''
        steps=''.join(f'<li><h2>{escape(s["title"])}</h2><p>{escape(s["text"])}</p></li>' for s in item['steps'])
        nxt=GUIDES[(n+1)%len(GUIDES)]
        publish(slug+'.html', item['title']+' — RizzDAW tutorials',item['intro'],f'''<article class="reader wrap"><a class="back" href="./#tutorials">{icon('arrow')} All tutorials</a>
        <div class="eyebrow">{item['category']} &nbsp; / &nbsp; {item['minutes']} min</div><h1>{title}</h1><p class="summary">{escape(item['intro'])}</p>
        {picture(item)}<aside><h3>Before you start</h3><p>{escape(item['needs'])}</p><a class="text-link" download href="media/audio/afterglow.zip">Download Afterglow projects {icon('download')}</a></aside>
        <ol>{steps}</ol><aside><h3>Studio tip</h3><p>{escape(item['tip'])}</p></aside><a class="lesson" href="{nxt['slug']}.html"><span class="topic">Up next</span><strong>{escape(nxt['title'])}</strong>{icon('arrow')}</a></article>''')
    return cards


def build():
    OUT.mkdir(exist_ok=True)
    (OUT/'screens').mkdir(exist_ok=True)
    for item in GUIDES+FEATURES:
        shutil.copy(ROOT.parent/'docs/screenshots'/item['image'],OUT/'screens')
    for f in ('mark.svg','site.css','site.js'): shutil.copy(ROOT/f,OUT)
    shutil.copytree(ROOT/'media',OUT/'media',dirs_exist_ok=True)
    faq=''.join(f'<details><summary>{q}<span></span></summary><p>{a}</p></details>' for q,a in FAQ)
    publish('index.html','RizzDAW — Free, open-source music production','Compose, record and mix in RizzDAW, a free, open-source digital audio workstation for Windows and Linux. Hear the demos and learn with editable projects.',f'''
    <div id="overview"><div class="wrap"><div class="hero"><div class="art" aria-hidden="true"><img src="media/signal.webp" alt="" fetchpriority="high"></div>
    <div class="copy"><a href="#get" class="release-note" data-get><span></span>v0.1.0 coming soon</a>
    <h1>RizzDAW</h1><p>A free, open-source digital audio workstation for Windows and Linux.</p>
    <div class="ctas"><a class="btn" href="#features">Explore features {icon('down')}</a><a class="btn secondary" href="{SRC}">{icon('github')} View source</a></div></div></div>
    <div class="listen-caption"><span><img src="mark.svg" width="19" height="19" alt=""> Made with RizzDAW</span><a download href="media/audio/afterglow.zip">Demo projects {icon('download')}</a></div>
    {player()}</div></div>
    <section id="features" class="block wrap"><div class="eyebrow">Features</div><h2>Inside RizzDAW</h2>{features()}</section>
    <section id="tutorials" class="block wrap"><div class="eyebrow">Tutorials</div><h2>Learn by making music</h2><div class="lessons">{tutorials()}</div></section>
    <section id="faq" class="block wrap"><div><div class="eyebrow">FAQ</div><h2>Questions?</h2></div><div>{faq}</div></section>
    <section id="get" class="wrap end"><h2>Get RizzDAW</h2><p>Windows & Linux binaries coming soon with v0.1.0.</p><a class="btn" href="{GIT}/releases">GitHub Releases {icon('up')}</a></section>''')
    urls=['']+[x['slug']+'.html' for x in GUIDES]
    (OUT/'sitemap.xml').write_text('<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'+''.join(f'<url><loc>{HOST}/{u}</loc></url>' for u in urls)+'</urlset>')
    (OUT/'robots.txt').write_text('User-agent: *\nAllow: /\nSitemap: '+HOST+'/sitemap.xml\n')


if __name__=='__main__': build()
