// Shows the state the program sends and sends back what the user does. All decisions are made in src/main.rs.
(() => {
  const $ = (id) => document.getElementById(id);
  const send = (cmd, more) => window.ipc && window.ipc.postMessage(JSON.stringify({ cmd, ...more }));
  const text = (el, t) => { if (el.textContent !== t) el.textContent = t; };
  const show = (el, on) => { if (el.hidden === on) el.hidden = !on; };
  let state = null;

  // The picture starts as coarse as a screen of 1999 and gets sharper while the game is built.
  const canvas = $('picture'), photo = new Image();
  let block = 0;
  function paint() {
    if (!photo.complete || !photo.naturalWidth || !canvas.clientWidth) return;
    const dpr = window.devicePixelRatio || 1, w = Math.round(canvas.clientWidth * dpr), h = Math.round(canvas.clientHeight * dpr);
    const b = block > 1 ? block * dpr : 1, sw = Math.max(1, Math.round(w / b)), sh = Math.max(1, Math.round(h / b));
    const k = Math.max(sw / photo.naturalWidth, sh / photo.naturalHeight), iw = photo.naturalWidth * k, ih = photo.naturalHeight * k;
    canvas.width = sw; canvas.height = sh;
    const c = canvas.getContext('2d');
    c.imageSmoothingQuality = 'high';
    c.drawImage(photo, (sw - iw) * 0.49, (sh - ih) * 0.5, iw, ih);
    canvas.classList.toggle('is-coarse', block > 1);
  }
  function sharpen(part) {
    const sizes = [14, 12, 10, 8, 7, 6, 5, 4, 3, 2], b = part >= 1 ? 1 : sizes[Math.min(sizes.length - 1, Math.floor(part * sizes.length))];
    if (b !== block) { block = b; paint(); }
  }
  photo.onload = paint;
  photo.src = 'town.jpg';
  new ResizeObserver(paint).observe(canvas);

  const icon = (name) => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), u = document.createElementNS('http://www.w3.org/2000/svg', 'use'); s.setAttribute('aria-hidden', 'true'); u.setAttribute('href', '#i-' + name); s.append(u); return s; };
  const words = { waiting: 'waiting', running: 'in progress', done: 'done', failed: 'failed' };
  function steps(list) {
    const ol = $('steps');
    if (ol.children.length !== list.length || [...ol.children].some((li, i) => li.dataset.id !== list[i].id)) {
      ol.replaceChildren(...list.map((s) => {
        const li = document.createElement('li'); li.dataset.id = s.id;
        li.innerHTML = '<span class="mark"></span><span class="step__label"></span><span class="visually-hidden"></span><span class="step__detail num"></span>';
        li.children[1].textContent = s.label;
        return li;
      }));
    }
    list.forEach((s, i) => {
      const li = ol.children[i];
      if (li.dataset.state !== s.state) { li.dataset.state = s.state; li.children[0].replaceChildren(...(s.state === 'done' || s.state === 'failed' ? [icon(s.state)] : [])); text(li.children[2], words[s.state]); if (s.state === 'running') li.setAttribute('aria-current', 'step'); else li.removeAttribute('aria-current'); }
      text(li.children[3], s.detail);
    });
  }

  function languages(s) {
    document.querySelectorAll('[data-languages]').forEach((box) => {
      const key = JSON.stringify(s.languages), kind = box.dataset.languages;
      if (box.dataset.key !== key) {
        box.dataset.key = key;
        box.replaceChildren(...s.languages.map((l, i) => {
          const label = document.createElement('label'), input = document.createElement('input'), name = document.createElement('span');
          input.type = 'radio'; input.name = 'language-' + kind; input.value = l.name; input.id = `l-${kind}-${i}`;
          input.addEventListener('change', () => send('language', { name: l.name }));
          name.textContent = l.name; label.append(input, name);
          if (kind === 'list') { const d = document.createElement('span'); d.className = 'quiet'; d.textContent = l.movies ? 'With movies' : 'Without movies'; label.append(d); }
          return label;
        }));
      }
      box.querySelectorAll('input').forEach((i) => { i.checked = i.value === s.language; });
    });
    show($('play-languages'), s.languages.length > 1);
  }

  function settings(v) {
    document.querySelectorAll('[data-set]').forEach((el) => {
      if (el === document.activeElement && el.type === 'range') return;
      const k = el.dataset.set;
      const now = k === 'shape' ? (v.Widescreen === '0' ? '4:3' : v.AspectRatio) : k === 'speed' ? v.CameraSpeedX : v[k];
      if (el.type === 'checkbox') { el.checked = now === '1'; return; }
      // a value typed into the file by hand stays visible
      if (el.tagName === 'SELECT' && ![...el.options].some((o) => o.value === now)) el.add(new Option(now, now));
      el.value = now;
      if (k === 'speed') text($('speed-out'), Math.round(now * 100) + '%');
    });
  }

  window.hype = { show(s) {
    state = s;
    const phase = s.phase;
    document.querySelector('.shell').dataset.phase = phase;
    show($('setup'), phase === 'setup'); show($('work'), phase === 'installing'); show($('ready'), phase === 'ready');

    if (phase === 'setup') {
      sharpen(0);
      show($('disc-none'), !s.disc && !s.probing); show($('disc-some'), !!s.disc || s.probing);
      text($('disc-title'), s.probing ? 'Reading the disc…' : s.disc ? s.disc.title : ''); text($('disc-detail'), s.disc && !s.probing ? s.disc.detail : '');
      show($('disc-problem'), !!s.discError); text($('disc-problem'), s.discError);
      text($('home'), s.home);
      text($('space'), s.notice || (s.disc ? `Needs up to ${s.need} while installing, ${s.free || 'an unknown amount'} free.` : s.free ? `${s.free} free.` : 'This drive does not exist.'));
      $('movies').checked = s.movies; $('shortcut').checked = s.shortcut;
      text($('down-sum'), `Downloads, ${s.download}`);
      const key = JSON.stringify(s.downloads);
      if ($('down-rows').dataset.key !== key) {
        $('down-rows').dataset.key = key;
        $('down-rows').replaceChildren(...s.downloads.map((d) => { const r = document.createElement('tr'); [d.name, d.site, d.size].forEach((t, i) => { const c = document.createElement(i ? 'td' : 'th'); if (!i) c.scope = 'row'; if (i === 2) c.className = 'num'; c.textContent = t; r.append(c); }); return r; }));
      }
      const why = s.probing ? '' : !s.disc ? 'Choose your disc first.' : !s.enough ? 'There is not enough space in this folder.' : '';
      $('install').disabled = s.probing || !s.disc || !s.enough;
      text($('install-hint'), why || 'You can stop at any time and go on later.');
    }

    if (phase === 'installing' && s.job) {
      const j = s.job, failed = !!j.failure, part = Math.floor(j.total * 100);
      if (j.fresh) sharpen(Math.min(j.total, 0.99));
      text($('work-h'), failed ? 'Not finished' : j.stopping ? 'Stopping' : j.fresh ? 'Installing' : 'Working on it');
      $('total').value = j.total; text($('percent'), part + '%');
      steps(j.steps);
      show($('failure'), failed); show($('work-go'), !failed); show($('work-failed'), failed);
      $('cancel').disabled = j.stopping;
      if (failed) { text($('fail-what'), j.failure.what); text($('fail-help'), j.failure.help); show($('pick-patch'), j.failure.pickPatch); $('again').classList.toggle('btn--primary', !j.failure.pickPatch); }
      text($('work-hint'), failed ? 'What is done already is kept.' : 'You can use the computer for other things meanwhile.');
    }

    if (phase === 'ready') {
      sharpen(1);
      const p = $('play'); p.disabled = s.playing; text(p, s.playing ? 'Playing' : 'Play');
      text($('play-hint'), s.playing ? 'This window comes back when you quit the game.' : s.languages.length > 1 ? '' : `${s.language} version`);
      show($('notice'), !!s.notice); text($('notice-text'), s.notice);
      show($('update'), s.outdated); show($('unfinished'), s.unfinished);
      show($('add-problem'), !!s.discError); text($('add-problem'), s.probing ? 'Reading the disc…' : s.discError);
      show($('no-movies'), s.languages.some((l) => !l.movies));
      languages(s); settings(s.settings);
    }
  } };

  document.addEventListener('click', (e) => { const b = e.target.closest('[data-cmd]'); if (b && !b.disabled) send(b.dataset.cmd); });
  $('setup').addEventListener('submit', (e) => { e.preventDefault(); send('install'); });
  for (const k of ['movies', 'shortcut']) $(k).addEventListener('change', (e) => send('option', { key: k, on: e.target.checked }));
  document.querySelectorAll('[data-set]').forEach((el) => {
    const set = (key, value) => send('set', { key, value });
    if (el.type === 'range') el.addEventListener('input', () => text($('speed-out'), Math.round(el.value * 100) + '%'));
    el.addEventListener('change', () => {
      const k = el.dataset.set;
      if (k === 'shape') { set('Widescreen', el.value === '4:3' ? '0' : '1'); set('AspectRatio', el.value === '4:3' ? 'auto' : el.value); }
      else if (k === 'speed') { const v = Number(el.value).toFixed(1); set('CameraSpeedX', v); set('CameraSpeedY', v); }
      else set(k, el.type === 'checkbox' ? (el.checked ? '1' : '0') : el.value);
    });
  });

  const tabs = [...document.querySelectorAll('[role="tab"]')];
  function open(t, focus) {
    tabs.forEach((x) => { const on = x === t; x.setAttribute('aria-selected', on); x.tabIndex = on ? 0 : -1; $(x.getAttribute('aria-controls')).hidden = !on; });
    if (focus) t.focus();
  }
  tabs.forEach((t, i) => {
    t.addEventListener('click', () => open(t));
    t.addEventListener('keydown', (e) => { const n = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key]; if (n !== undefined) { e.preventDefault(); open(tabs[(n + tabs.length) % tabs.length], true); } });
  });

  window.hype.over = (on) => $('tile').classList.toggle('is-over', on);
  document.addEventListener('contextmenu', (e) => e.preventDefault());
  for (const n of ['dragover', 'drop']) document.addEventListener(n, (e) => e.preventDefault());
  document.fonts.ready.then(() => send('ready'));
})();
