import os; os.environ['BROWSERS']='webkit'
import sys, pathlib, os, subprocess, tempfile
sys.dont_write_bytecode=True
sys.path.insert(0,str(pathlib.Path(__file__).resolve().parent))
from hand import MAC
from playwright.sync_api import sync_playwright
S=pathlib.Path(tempfile.mkdtemp()); subprocess.run(['bash',str(MAC/'tests/try.sh'),str(S/'try')],check=True,stdout=subprocess.DEVNULL)
OUT=os.getenv('DECKS_PICTURES','.')
LOAD="""async ([one, two]) => {
  for (const [deck, [id, more, at]] of [one, two].entries()) { Object.assign(pretend.tracks[id], more); await app.refresh(); await app.load(deck, String(id)); await app.call('mixPress', {deck, press:'seek', value:at}) }
  await app.ask() }"""
with sync_playwright() as pw:
    b=pw.webkit.launch(); p=b.new_page(viewport={'width':1440,'height':900},device_scale_factor=2)
    logs=[]; p.on('console',lambda m:logs.append(m.text)); p.on('pageerror',lambda e:logs.append(str(e)))
    p.goto(f'file://{S}/try/index.html'); p.wait_for_timeout(1200)
    clip={'x':220,'y':46,'width':1050,'height':430}
    g=lambda first,bpm:{'first':first,'bpm':bpm,'bar':True}
    sets={'none':[[7,{'waiting':'analysis','grid':g(.3,124),'seconds':200},60],[9,{'seconds':2.5,'grid':g(.1,124)},1]],
          'long':[[10,{'seconds':10800,'grid':g(.1,128)},5000],[3,{'seconds':200,'grid':None},0]]}
    for name,two in sets.items():
        p.evaluate(LOAD,two); p.wait_for_timeout(900); p.screenshot(path=f'{OUT}/webkit-{name}.png',clip=clip)
        p.locator('.zoom button').nth(2).click(); p.wait_for_timeout(900); p.screenshot(path=f'{OUT}/webkit-{name}-whole.png',clip=clip)
        p.locator('.zoom button').nth(2).click(); p.wait_for_timeout(600)
    for w,h in [(1180,760),(1728,1080)]:
        p.set_viewport_size({'width':w,'height':h}); p.wait_for_timeout(500); p.screenshot(path=f'{OUT}/webkit-{w}-two.png')
        p.evaluate("app.show('one')"); p.wait_for_timeout(500); p.screenshot(path=f'{OUT}/webkit-{w}-one.png'); p.evaluate("app.show('two')")
    print('messages of the page:', logs); b.close()
