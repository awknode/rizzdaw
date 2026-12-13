const $ = selector => document.querySelector(selector);
const all = selector => Array.from(document.querySelectorAll(selector));
const menu = $('.hamburger');
function toggleMenu(open) {
  menu.setAttribute('aria-expanded', open);
  $('nav').classList.toggle('open', open);
}
menu.onclick = () => toggleMenu(!$('nav').classList.contains('open'));
document.addEventListener('click', event => {
  if (!menu.contains(event.target)) toggleMenu(false);
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && $('nav').classList.contains('open')) {
    toggleMenu(false);
    menu.focus();
  }
});
for (const anchor of all('[data-get]')) {
  anchor.onclick = event => {
    event.preventDefault();
    $('#release').showModal();
  };
}
for (const dialog of all('dialog')) {
  dialog.querySelector('button').onclick = () => dialog.close();
  dialog.onclick = event => {
    if (event.target === dialog && !dialog.matches(':hover')) dialog.close();
  };
}
const viewer = $('#zoom'), shots = all('[data-expand]');
let shotIndex = 0;
function sizeImage(full) {
  viewer.classList.toggle('actual', full);
  $('#size').setAttribute('aria-pressed', full);
  $('#size').textContent = full ? 'Fit to screen' : 'Actual size';
  const frame = $('.viewport');
  frame.scrollTo(full ? (frame.scrollWidth-frame.clientWidth)/2 : 0, 0);
}
function showShot(index) {
  shotIndex = (index + shots.length) % shots.length;
  const button = shots[shotIndex], image = button.querySelector('img');
  const preview = $('#zoom img');
  preview.src = image.src;
  preview.alt = image.alt;
  preview.width = Number(image.getAttribute('width'));
  preview.height = Number(image.getAttribute('height'));
  $('#image-count').textContent = `${shotIndex + 1} / ${shots.length}`;
  $('#image-caption').textContent = button.nextElementSibling?.matches('figcaption')
    ? button.nextElementSibling.textContent : image.alt;
  sizeImage(false);
  if (!viewer.open) viewer.showModal();
}
shots.forEach((button,i) => button.onclick = () => showShot(i));
$('#earlier').onclick = () => showShot(shotIndex - 1);
$('#later').onclick = () => showShot(shotIndex + 1);
$('#size').onclick = () => sizeImage(!viewer.classList.contains('actual'));
viewer.onkeydown = event => {
  if (viewer.classList.contains('actual')) return;
  if (event.key === 'ArrowRight') showShot(shotIndex + 1);
  if (event.key === 'ArrowLeft') showShot(shotIndex - 1);
};

const example = $('#example');
if (example) {
  let active;
  const cues = all('[data-cue]');
  function markCue() {
    for (const cue of cues) {
      const playing = cue === active && !example.paused;
      cue.setAttribute('aria-pressed', playing);
      cue.querySelector('span').textContent = playing ? 'Pause' : cue.dataset.label;
    }
  }
  example.onpause = example.onplay = markCue;
  for (const cue of cues) {
    cue.dataset.label = cue.querySelector('span').textContent;
    cue.onclick = async () => {
      if (active === cue && !example.paused) return example.pause();
      active = cue;
      $('#cue-status').textContent = '';
      example.currentTime = Number(cue.dataset.cue);
      try { await example.play(); markCue(); }
      catch (e) { if (e.name !== 'AbortError') $('#cue-status').textContent = 'Audio unavailable. Try the downloaded project.'; }
    };
  }
}

if ($('#overview')) {
  const panels = all('[data-panel]');
  function showPanel(slug) {
    for (const a of panels) {
      const active = a.dataset.panel === slug;
      a.setAttribute('aria-current', active);
      $(a.hash).hidden = !active;
    }
  }
  function followHash() {
    const current = panels.find(a => a.hash === location.hash);
    if (current) {
      showPanel(current.dataset.panel);
      $('#features').scrollIntoView({behavior:'instant'});
    }
  }
  showPanel('arrange');
  followHash();
  window.addEventListener('hashchange', followHash);
  for (const link of panels) {
    link.onclick = event => {
      event.preventDefault();
      showPanel(link.dataset.panel);
      history.replaceState(null, '', link.hash);
    };
  }
  const nav = all('nav a');
  function highlight() {
    const current = nav.findLast(a => $(a.hash).getBoundingClientRect().top <= 142) || nav[0];
    for (const a of nav) a.classList.toggle('on', a === current);
  }
  window.addEventListener('scroll', highlight, {passive:true});
  highlight();
  setupPlayer();
} else if ($('.tour')) {
  $('nav a[href$="#new"]').classList.add('on');
  const songs = all('.tour audio');
  function solo(song) {
    for (const other of songs) if (other !== song) other.pause();
  }
  for (const song of songs) song.onplay = () => { if (!song.paused) solo(song); };
  for (const section of all('.single')) {
    const audio = section.querySelector('audio');
    const cues = [...section.querySelectorAll('[data-at]')];
    const status = section.querySelector('[role=status]');
    const refresh = () => {
      const current = cues.findLast(cue => audio.currentTime >= Number(cue.dataset.at));
      cues.forEach(cue => cue.setAttribute('aria-pressed', !audio.paused && cue === current));
    };
    for (const event of ['play','pause','timeupdate']) audio.addEventListener(event,refresh);
    for (const cue of cues) cue.onclick = async () => {
      if (cue.getAttribute('aria-pressed') === 'true') return audio.pause();
      status.textContent = '';
      solo(audio);
      audio.currentTime = Number(cue.dataset.at);
      try { await audio.play(); }
      catch (error) { if (error.name !== 'AbortError') status.textContent = 'Playback unavailable. Try the MP3 link.'; }
    };
  }
} else $('nav a[href$="#tutorials"]').classList.add('on');

function setupPlayer() {
  const audio = $('audio'), canvas = $('canvas'), ctx = canvas.getContext('2d');
  const tracks = all('[data-track]'), seek = $('#seek'), volume = $('#level');
  const singles = all('[data-preview]');
  let index = 0, peaks, raf, pending;
  const time = seconds => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2,'0')}`;
  function draw() {
    const w = canvas.clientWidth, h = canvas.clientHeight;
    const density = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(w*density) || canvas.height !== Math.round(h*density)) {
      canvas.width = Math.round(w*density);
      canvas.height = Math.round(h*density);
      ctx.scale(density, density);
    }
    ctx.clearRect(0,0,w,h);
    const count = Math.min(peaks.length,Math.max(1,Math.floor(w/4)));
    const stride = w/count;
    const progress = (pending ?? audio.currentTime)/Number(seek.max);
    for (let i=0; i<count; i++) {
      const v = peaks[Math.floor(i/count * peaks.length)];
      const size = 3 + Math.pow(v,1.3)*(h-4);
      ctx.fillStyle = i/count < progress ? '#ff6b3c' : '#83858e';
      ctx.beginPath();
      ctx.roundRect(i*stride+0.5,(h-size)/2,Math.min(stride*.57,4),size,2);
      ctx.fill();
    }
  }
  function update() {
    const current = Math.min(Number(seek.max), pending ?? audio.currentTime);
    seek.value = current;
    $('#time').textContent = time(current);
    seek.setAttribute('aria-valuetext',`${time(current)} of ${time(Number(seek.max))}`);
    draw();
    if (!audio.paused) raf=requestAnimationFrame(update);
  }
  function playing() {
    for (const button of singles) {
      const current = button.dataset.preview === tracks[index].dataset.track;
      button.setAttribute('aria-pressed', current && !audio.paused);
    }
    $('#play').classList.toggle('playing', !audio.paused);
    $('#play').setAttribute('aria-label',audio.paused?'Play demo':'Pause demo');
    cancelAnimationFrame(raf);
    update();
  }
  async function play() {
    $('#error').textContent='';
    try {await audio.play();} catch(error) {
      if (error.name !== 'AbortError') $('#error').textContent='Audio unavailable. Try another track.';
    }
  }
  function choose(i, start) {
    index = (i+tracks.length)%tracks.length;
    const option = tracks[index];
    pending = null;
    seek.max = option.dataset.duration;
    $('#duration').textContent = time(Number(seek.max));
    $('.metadata').textContent = option.dataset.meta;
    const {pack,guide,label,download} = option.dataset;
    $('#pack').href = `media/audio/${pack}.zip`;
    $('#pack').firstChild.textContent = `${download} `;
    $('#walkthrough').href = guide;
    $('#walkthrough').firstChild.textContent = `${label} `;
    peaks = JSON.parse(option.dataset.peaks);
    tracks.forEach(t => t.setAttribute('aria-current', t === option));
    $('#cover').src=`media/${option.dataset.track}.webp`;
    $('#select span').textContent = option.textContent;
    if (audio.getAttribute('src')!==`media/audio/${option.dataset.track}.mp3`) {
      audio.src=`media/audio/${option.dataset.track}.mp3`;
    }
    audio.currentTime=0;
    playing();
    if (start) play();
  }
  function list(open) {
    $('#select').setAttribute('aria-expanded', open);
    $('#tracks').hidden = !open;
    if (open) tracks[index].focus({preventScroll:true});
  }
  $('#select').onclick = () => list($('#tracks').hidden);
  for (const button of singles) button.onclick = () => {
    const i = tracks.findIndex(track => track.dataset.track === button.dataset.preview);
    if (i !== index) choose(i,true);
    else if (audio.paused) play();
    else audio.pause();
  };
  tracks.forEach((option,i) => option.onclick=()=>{list(false);$('#select').focus();choose(i,true);});
  document.addEventListener('click',e=>{if (!e.target.closest('.track')) list(false);});
  $('.track').onkeydown=e=>{if(e.key==='Escape'){list(false);$('#select').focus();}};
  $('#prev').onclick=()=>choose(index-1,true);
  $('#next').onclick=()=>choose(index+1,true);
  $('#play').onclick=()=>audio.paused?play():audio.pause();
  audio.onplay=audio.onpause=playing;
  audio.onended=()=>{audio.currentTime=0;playing();};
  seek.oninput=()=>{
    if (!audio.readyState) {
      if(pending===null) audio.load();
      pending=Number(seek.value);
    } else audio.currentTime=Number(seek.value);
    playing();
  };
  audio.onloadedmetadata=()=>{
    if (pending!==null) {audio.currentTime=pending;pending=null;}
    playing();
  };
  function level() {
    const quiet=audio.muted||audio.volume===0;
    $('#mute').setAttribute('aria-label',quiet?'Unmute':'Mute');
    $('#mute').classList.toggle('muted',quiet);
    volume.value=quiet?0:audio.volume;
    volume.style.setProperty('--level',volume.value*100+'%');
  }
  $('#mute').onclick=()=>{
    if (!audio.volume) {audio.muted=false;audio.volume=.75;} else audio.muted=!audio.muted;
  };
  volume.oninput=()=>{audio.muted=false;audio.volume=Number(volume.value);};
  audio.onvolumechange=level;
  audio.volume=.75;
  choose(0,false);
  new ResizeObserver(draw).observe(canvas);
}
