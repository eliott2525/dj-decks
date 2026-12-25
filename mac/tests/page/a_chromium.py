import os; os.environ['BROWSERS']='chromium'
import sys, pathlib, os
sys.dont_write_bytecode=True
here=pathlib.Path(__file__).resolve().parent; sys.path[:0]=[str(here),str(here/'meter')] if (here/'meter').exists() else ['mac/tests/page']
import subprocess, tempfile
from playwright.sync_api import sync_playwright
from hand import begin, until
import waveforms as W
from hand import MAC
S=pathlib.Path(tempfile.mkdtemp()); subprocess.run(['bash',str(MAC/'tests/try.sh'),str(S/'try')],check=True,stdout=subprocess.DEVNULL)
PHASES="""async () => {
  const wait = ms => new Promise(d => setTimeout(d, ms)), out = {}
  let marks = [], stamps = []
  const real = requestAnimationFrame
  ;(function f(t){ stamps.push(performance.now()); real(f) })()
  const sum = (name) => { const s = stamps.splice(0), g = s.slice(1).map((t,i)=>t-s[i]).sort((a,b)=>a-b), c = costs.splice(0).map(x=>x[1]).sort((a,b)=>a-b)
    out[name] = { n: s.length, late: g.filter(x=>x>25).length, p50: +g[g.length>>1]?.toFixed(1), max: +g.at(-1)?.toFixed(0), script99: +c[Math.floor(c.length*.99)]?.toFixed(1), scriptmax: +c.at(-1)?.toFixed(1) } }
  const tell = app.tell; window.costs = []
  app.tell = (w, d) => { const b = performance.now(); tell(w, d); if (w === 'frame') costs.push([0, performance.now()-b]) }
  await wait(300); stamps.length = costs.length = 0
  await wait(4000); sum('paused')
  await press('play', undefined, 0); await press('play', undefined, 1); await wait(300); stamps.length = costs.length = 0
  await wait(5000); sum('playing')
  const b = document.querySelectorAll('.zoom button')
  for (let i = 0; i < 2; i++) for (const n of [1, 0, 2, 2]) { b[n].click(); await wait(600) }
  sum('zoom')
  for (let i = 0; i < 4; i++) { await press('play', undefined, 1); const t = performance.now(); await app.load(1, String(30 + i)); marks.push(+(performance.now()-t).toFixed(0)); await press('play', undefined, 1); await wait(900) }
  sum('load'); out.loads = marks
  // how one piece costs, drawn and read back once per ten
  const wave = app.waves.get('0'), inks = { bg: '#1d1d1f', low: '#57575d', mid: '#9d9da4', high: '#ffffff', loop:'#3d7bff55', beat:'#ffffff38', bar:'#ffffff80', mark:'#ffffffc0', head:'#3d7bff' }
  const canvas = document.createElement('canvas'); canvas.width = 514; canvas.height = 208
  const ctx = canvas.getContext('2d', { alpha: false }), args = { pace: 270, way: 1, scale: 2, wave, grid: {first:.3,bpm:126,bar:true}, loop: null, seconds: 400, inks }
  for (const [name, fn] of Object.entries({ path: n => waves.piece(ctx, { from: 16000 + n * 512, ...args }), pixels: n => window.pixelPiece(ctx, { from: 16000 + n * 512, ...args }) })) {
    fn(0); ctx.getImageData(0, 0, 1, 1)
    let a = performance.now(); for (let n = 0; n < 40; n++) fn(n); const js = performance.now() - a; ctx.getImageData(0, 0, 1, 1); const all = performance.now() - a
    out[name] = { js: +(js/40).toFixed(2), all: +(all/40).toFixed(2) }
  }
  return out }"""
# prototype: every pixel of the sound worked out here
PIXELS="""window.pixelPiece = (() => { let buf = null, edge = new Float32Array(3 * 600)
 return (ctx, { from, pace, way, wave, seconds, grid, loop }) => {
  const w = ctx.canvas.width, h = ctx.canvas.height, data = wave.data, per = wave.rate / pace, count = data.length / 4, pts = w + 1
  if (!buf || buf.width !== w || buf.height !== h) buf = ctx.createImageData(w, h)
  const px = new Uint32Array(buf.data.buffer), BG = 0xff1f1d1d
  px.fill(BG)
  const inks = [[0x57,0x57,0x5d],[0x9d,0x9d,0xa4],[255,255,255]], tall = [.96,.84,1.3], loud = 150
  for (let k = 0; k < pts; k++) { const at = (from + k) * per - .5, i = Math.floor(at), part = at - i, a = 4*i, b = a+4
    for (let band = 0; band < 3; band++) edge[band*pts+k] = Math.min(h-2, ((data[a+1+band]||0)*(1-part) + (data[b+1+band]||0)*part) * (h-2)*tall[band]/loud) }
  for (let band = 0; band < 3; band++) { const [r,g,b] = inks[band], full = (0xff000000 | b<<16 | g<<8 | r) >>> 0
    for (let x = 0; x < w; x++) { let lo = edge[band*pts+x], hi = edge[band*pts+x+1]; if (lo > hi) { const t = lo; lo = hi; hi = t }
      const solid = Math.floor(lo), top = Math.ceil(hi)
      let p = (h-1)*w + x
      for (let y = 0; y < solid; y++, p -= w) px[p] = full
      for (let y = solid; y < top; y++, p -= w) { const mid = y + .5, c = hi - lo < 1 ? Math.min(1, Math.max(0, (lo+hi)/2 - y)) : Math.min(1, Math.max(0, (hi - mid) / (hi - lo)))
        const o = px[p]; px[p] = (0xff000000 | ((o>>16&255) + (b-(o>>16&255))*c)<<16 | ((o>>8&255) + (g-(o>>8&255))*c)<<8 | ((o&255) + (r-(o&255))*c)) >>> 0 } } }
  ctx.putImageData(buf, 0, 0) } })()"""
with sync_playwright() as pw:
    for name in os.getenv('BROWSERS','chromium,webkit').split(','):
        b=begin(getattr(pw,name)); p=b.new_page(viewport={'width':1440,'height':900},device_scale_factor=2)
        p.goto(f'file://{S}/try/index.html'); until(p,'app.ready && app.state')
        for n in (0,1): W.song(p,n,n,30,seconds=400)
        p.evaluate('() => {'+PIXELS+'}')
        r=p.evaluate(PHASES); print(name, os.getloadavg()[0])
        for k,v in r.items(): print('  ',k,v,flush=True)
        b.close()
