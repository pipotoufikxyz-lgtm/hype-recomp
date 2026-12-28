// Shows the launcher's pages in a normal browser with made-up states, for work on the design:
//   node preview.mjs        then open http://localhost:4173/?state=setup
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';

const ui = join(import.meta.dirname, 'ui');
const types = { '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.jpg': 'image/jpeg', '.woff2': 'font/woff2' };
const downloads = [['Game patch from January 2000', 'zeus-software.com', '0.9 MB'], ['C compiler (llvm-mingw)', 'github.com', '191 MB'], ['Python', 'python.org', '11 MB'], ['Capstone, reads machine code', 'pypi.org', '1 MB'], ['pefile, reads program files', 'pypi.org', '0.1 MB'], ['ffmpeg, converts the movies', 'github.com', '119 MB']].map(([name, site, size]) => ({ name, site, size }));
const base = {
  phase: 'setup', playing: false, notice: '', home: 'C:\\Games\\Hype', disc: null, probing: false, discError: '', movies: true, shortcut: true, download: '323 MB', need: '2.7 GB', free: '48.2 GB', enough: true, downloads, job: null, outdated: false, unfinished: false,
  language: 'German', languages: [{ name: 'German', movies: true }],
  settings: { Windowed: '0', Widescreen: '1', AspectRatio: 'auto', FrameRate: 'auto', Antialiasing: '4', RenderScale: '1', HudInCorners: '1', Movies: '1', FreeCamera: '1', CameraReturns: '1', CameraInvertX: '0', CameraInvertY: '0', CameraSpeedX: '1.0', CameraSpeedY: '1.0', Rumble: '1' },
};
const disc = { title: 'hype_de.iso', detail: 'German version, 520 MB', drive: false };
const job = (at, detail, part, failure) => {
  const names = [['disc', 'Read the disc', 'German', 2], ['tools', 'Download the tools', '323 MB', 5], ['build', 'Rebuild the game program', '12.9 MB program', 5], ['files', 'Copy the game files', '1,214 files, 520 MB', 2], ['movies', 'Convert the movies', '3 movies', 6], ['finish', 'Tidy up', '', 0.3]];
  const steps = names.map(([id, label, done], i) => ({ id, label, state: i < at ? 'done' : i > at ? 'waiting' : failure ? 'failed' : 'running', detail: i < at ? done : i === at && !failure ? detail : '', part: i < at ? 1 : i === at ? part : 0 }));
  return { fresh: true, stopping: false, failure: failure || null, steps, total: names.reduce((s, n, i) => s + n[3] * steps[i].part, 0) / 20.3 };
};
const states = {
  setup: base,
  disc: { ...base, disc },
  wrong: { ...base, discError: 'This is not a disc of Hype: The Time Quest. The folder Gamedata is missing on it.' },
  installing: { ...base, phase: 'installing', job: job(2, 'Compiling, 41 of 64 files', 0.67) },
  failed: { ...base, phase: 'installing', job: job(1, '', 0, { what: 'The game patch could not be downloaded.', help: 'If you have hype_patch.zip or MaiDFXvr_bleu.exe, choose it here.', pickPatch: true }) },
  ready: { ...base, phase: 'ready' },
  two: { ...base, phase: 'ready', outdated: true, languages: [{ name: 'English', movies: false }, { name: 'German', movies: true }], notice: 'The game stopped with a problem. The details are in C:\\Games\\Hype\\game\\recomp.log.' },
  playing: { ...base, phase: 'ready', playing: true },
};

createServer(async (q, a) => {
  const u = new URL(q.url, 'http://localhost'), path = u.pathname === '/' ? '/index.html' : normalize(u.pathname).replaceAll('\\', '/');
  try {
    let body = await readFile(join(ui, path));
    if (path === '/index.html') {
      const tab = u.searchParams.get('tab');
      const more = `<script>window.ipc={postMessage(m){console.log(m)}}</script></head>`;
      const run = `<script>hype.show(${JSON.stringify(states[u.searchParams.get('state')] || base)});${tab ? `document.getElementById('t-${tab.replace(/\W/g, '')}').click();` : ''}</script></body>`;
      body = body.toString().replace('</head>', more).replace('</body>', run);
    }
    a.writeHead(200, { 'content-type': types[extname(path)] || 'application/octet-stream' }).end(body);
  } catch { a.writeHead(404).end(); }
}).listen(Number(process.env.PORT || 4173), '127.0.0.1');
