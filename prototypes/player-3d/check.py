from pathlib import Path
import json,struct
from playwright.sync_api import sync_playwright
here=Path(__file__).resolve().parent/'dist'
out=Path('shots');out.mkdir(exist_ok=True)
def check_player(gltf,root):
 from math import hypot
 nodes=gltf['nodes']
 controls={}
 radii={}
 caps=set()
 for i in root['children']:
  node=nodes[i]
  meta=node.get('extras',{})
  if 'panel' in meta:
   cx,_,cz=node['matrix'][12:15]
   width,depth=meta['panel']
  key=meta.get('control')
  if not key: continue
  assert key not in controls and node['children'],key
  controls[key]=node['matrix'][12:15]
  if 'radius' in meta:radii[key]=meta['radius']
  for index in node['children']:
   cap=nodes[index]
   if cap.get('name')!='Round cap':continue
   assert key not in caps
   caps.add(key)
   primitive=gltf['meshes'][cap['mesh']]['primitives'][0]
   positions=gltf['accessors'][primitive['attributes']['POSITION']]
   assert positions['count']>=128
   assert abs(positions['max'][0]-positions['max'][2])<.001
 assert caps=={'play','cue','in','out_exit','four_half','eight_double','jump_back','jump_ahead',
               'browse','back','quantize','slip','key-lock'},caps
 assert set(controls)==caps|{'tempo','wheel','knob'}
 def x(key):return controls[key][0]
 def z(key):return controls[key][2]
 assert x('wheel')==cx==0
 assert x('cue')==x('play')==-x('tempo')==-x('knob')==-x('key-lock')
 assert z('back')==z('browse')
 assert cz-depth/2<z('back')<z('knob')<cz+depth/2
 assert x('knob')-x('back')==x('browse')-x('knob')==16
 assert all(abs(x(k)-cx)-radii[k]>=width/2 for k in caps)
 row=['in','out_exit','quantize','slip']
 assert len({z(k) for k in row})==1 and [x(k) for k in row]==sorted(x(k) for k in row)
 assert z('in')<z('four_half')<z('jump_back')<z('cue')<z('play')
 assert z('four_half')==z('eight_double')==z('key-lock')
 assert z('jump_back')==z('jump_ahead')
 assert z('jump_back')-z('four_half')==z('four_half')-z('in')
 assert x('in')==x('four_half')==x('jump_back')==-x('slip')
 assert x('out_exit')==x('eight_double')==x('jump_ahead')==-x('quantize')
 assert x('in')+x('out_exit')==2*x('cue')
 # Use a conservative rectangle for the tilted display and the outside of each seat.
 def clearance(k):
  return hypot(max(0,abs(x(k)-cx)-width/2),max(0,abs(z(k)-cz)-depth/2))-radii[k]
 assert clearance('back')>=14
 assert min(clearance(k) for k in caps-{'back'})>=30
 assert min(clearance(k) for k in ('jump_back','jump_ahead'))>=110
 assert clearance('knob')>=15
 for a,r in radii.items():
  for b,s in radii.items():
   if a!=b:assert hypot(x(a)-x(b),z(a)-z(b))-r-s>=10,(a,b)
 print(len(caps),'round caps. Screen gap in mm, nearest button and Beat Jump:',min(map(clearance,caps)),clearance('jump_back'),clearance('jump_ahead'),flush=True)
 return controls

with sync_playwright() as pw:
 b=pw.chromium.launch(args=['--enable-unsafe-swiftshader','--allow-file-access-from-files'])
 p=b.new_page(viewport={'width':1360,'height':920},accept_downloads=True)
 p.set_default_timeout(60000)
 errors=[]
 p.on('console',lambda msg:errors.append(msg.text[:240]) if msg.type=='error' else None)
 p.on('pageerror',lambda e: errors.append(str(e)))
 p.goto((here/'index.html').as_uri()+'#04')
 p.wait_for_function('!document.querySelector("#save").disabled')
 assert p.locator('#sections button').count()==7
 assert p.locator('#sections [aria-pressed=true]').inner_text()=='Decks'
 p.screenshot(path=out/'desktop.png')
 for j,name in enumerate(['decks','table','player','mixer','buttons','pads','reels']):
  p.locator('#sections button').nth(j).click()
  p.wait_for_function("key=>location.hash==='#'+key",arg=name)
  if name=='buttons':
   p.click('[data-angle=top]')
   p.evaluate('''() => {
     window.toggled=0;document.querySelector("canvas").addEventListener('lampchange',()=>window.toggled++)
   }''')
   # Project the middle lens of the first bank in the top view.
   rect=p.locator('canvas').bounding_box()
   w,h=rect['width'],rect['height']
   scale=h/(max(350,700*h/w)*1.08+2*.231*(116*.38-38))
   p.mouse.click(rect['x']+w/2-259*scale,rect['y']+h/2+73*scale)
   assert p.evaluate('window.toggled')==1,'no light toggled'
   p.click('[data-angle=angle]')
  p.click('#power')
  p.wait_for_selector('body.night')
  with p.expect_download(timeout=90000) as promise:p.click('#save')
  download=promise.value
  data=download.path().read_bytes()
  magic,ver,size,jsonSize,tag=struct.unpack('<4sIIII',data[:20])
  assert magic==b'glTF' and ver==2 and size==len(data)
  gltf=json.loads(data[20:20+jsonSize])
  root=gltf['nodes'][gltf['scenes'][0]['nodes'][0]]
  if name=='player':
   assert check_player(gltf,root)==deck_controls
  if name in ('decks','table'):
   players={n['name']:n for n in gltf['nodes'] if n.get('name') in ('Player A','Player B')}
   if name=='decks':deck_controls=check_player(gltf,players['Player A'])
   else:assert check_player(gltf,players['Player A'])==deck_controls
   assert check_player(gltf,players['Player B'])==deck_controls
  if name in ('mixer','decks','table'):
   strips=sorted(n.get('name','') for n in gltf['nodes'] if n.get('name','').startswith('Channel '))
   assert strips==['Channel 1','Channel 2','Channel 3','Channel 4'],strips
  assert root['matrix'][0]==.001 and len(gltf['meshes'])>5
  assert not any(n.get('extras',{}).get('spill') for n in gltf['nodes'])
  print(download.suggested_filename,len(gltf['meshes']),'meshes',size,'bytes',flush=True)
  download.delete()
  p.click('#power')
 p.set_viewport_size({'width':390,'height':844})
 p.goto((here/'index.html').as_uri()+'#player')
 p.wait_for_function("document.querySelector('#sections [aria-pressed=true]').textContent==='Player'")
 p.click('[data-angle=top]')
 p.screenshot(path=out/'phone.png')
 assert p.evaluate('document.documentElement.scrollWidth<=390')
 p.keyboard.press('ArrowRight')
 p.wait_for_function("location.hash==='#mixer'")
 assert not errors,errors
 print('Desktop, mobile, seven exports, light toggle, camera, deep links, keyboard passed')
 b.close()
