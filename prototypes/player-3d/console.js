// Exterior study from the MOAD workshop photographs. Positions in mm are estimates.
// Each instrument's local origin is the centre of its top surface, +Z towards the DJ.
export const views = {
  decks: ['Decks','Players A and B use channels 2 and 3. Channels 1 and 4 take guest players at line level.'],
  table: ['Full table','The two samplers sit at opposite ends. The reels and light banks follow the seams behind them.'],
  player: ['Player','Browse opens the library and returns to the waveform. Back goes up one level. Turn Select to choose a track and press to load.'],
  mixer: ['Mixer','Four vertical faders. Each channel has gain, four EQ bands, a filter, SEND and headphone CUE. Echo follows a player.'],
  buttons: ['Light banks','Red and opal lenses sit in pairs on separate plates. Select a lens to try its light.'],
  pads: ['Pads','A grid of low square pads, a line of narrow keys and two raised guards.'],
  reels: ['Reels','The wide black strips mark the white tape reels. The orange light follows their outer edge.']
}

export function build(mode,k,live=false) {
  const {T,box,cyl,ring,mat,screen,group,add,label,plate}=k
  const pi=Math.PI
  const metal=mat('#c5c6c5',.57,.39), edge=mat('#969692',.66,.35)
  const face=mat('#d7d7d4',.24,.57),white=mat('#e6e5e0',.26,.43)
  const base=mat('#161719',.22,.55), ink='#18191a', slot='#0c0d0e'
  const rubber=mat('#292a2c',.09,.47),glass=mat('#232527',.20,.20)
  const pale=mat('#fbf9ed',.06,.39,.45),orange=mat('#ff4c11',0,.44,1.9)
  const mint=mat('#48cba1',0,.45,.65), red=mat('#ec3614',.08,.32,1.1)
  const both=fn=>{fn(-1);fn(1)}
  const row=(n,fn)=>{for(let j=0;j<n;j++)fn(j)}
  const at=(x,z,fn,y=0)=>group(x,y,z,0,0,0,fn)
  const print=(s,x,z,h=2.65,c=ink)=>label(s,x,.16,z,h,c)
  const mark=(x,z,w,d,c=ink)=>box(x,.055,z,w,.11,d,c)
  function screw(x,z) {
    cyl(x,.095,z,2.7,.19,edge,20)
    cyl(x,.22,z,2.22,.15,metal,20)
    cyl(x,.32,z,1.14,.08,ink,6)
  }
  function sheet(x,z,w,d,c=face) {
    box(x,-2,z,w-1.05,4,d-1.05,c,.36)
    both(s=>both(t=>screw(x+s*(w/2-7.5),z+t*(d/2-7.5))))
  }
  function body(w,d,h=94){
    box(0,-(h+4)/2,0,w-1,h-4,d-1,base,.9)
    box(0,-h+2,0,w-5,4,d-5,ink,.6)
  }
  function rail(x,z,l,alongZ=true){
    group(x,0,z,0,alongZ?0:pi/2,0,()=>{
      both(s=>{
        box(0,14,s*(l/2-2.5),7,28,5,metal,.55)
        box(0,.65,s*(l/2-2.5),10,1.3,9,edge,.45)
      })
      box(0,29,0,7,5,l,metal,.65)
    })
  }
  function knob(x,z,r=8,h=18,rotation=0,c=metal){
    cyl(x,.36,z,r*.84,.72,ink,32)
    cyl(x,1.5,z,r*.72,2,edge,32)
    cyl(x,h/2+2,z,r,h,c,48)
    cyl(x,h+2.35,z,r,.7,c,48,r-.75)
    group(x,h+2.78,z,0,rotation,0,()=>box(0,0,-r*.62,1,.16,r*.59,ink))
  }
  function key(x,z,w,d,c=white,word='',height=2.7){
    plate(x,.18,z,w+1.4,.36,d+1.4,slot,1)
    box(x,.35+height/2,z,w,height,d,c,.55)
    if(word) label(word,x,height+.56,z,Math.min(3.1,d*.39),c===rubber?'#f0f0ee':ink)
  }
  function tiny(x,z,c=pale) {cyl(x,.32,z,2.1,.64,c,18)}
  function fader(x,z,l,off,w=18,c=metal,scale=edge){
    mark(x,z,3.3,l+4)
    row(11,j=>mark(x-7,z+l*(j-5)/10,j%5?3:6,j===5?1:.5,scale))
    z+=off
    box(x,4.7,z,5,9.4,2.1,edge,.3)
    box(x,11.5,z,w,11,4,c,.65)
    box(x,17.1,z,w-2,.2,1.15,ink)
  }
  function meter(x,z,n,count=16){
    mark(x,z,5.6,count*5+2)
    row(count,j=>box(x,.25,z+(count-1-2*j)*2.5,3.9,.38,3,
      !live||j>=n?'#363a39':j>13?red:j>10?orange:mint))
  }
  // Slim bevelled side cheeks support the inclined display.
  function display(x,z,w,d,tilt,active){
    const t=5+d*Math.sin(tilt),depth=d*Math.cos(tilt)
    const shape=new T.Shape()
    shape.moveTo(-depth/2,0);shape.lineTo(-depth/2,t)
    shape.lineTo(depth/2,5);shape.lineTo(depth/2,0);shape.closePath()
    const geo=new T.ExtrudeGeometry(shape,{depth:w,bevelEnabled:false})
    geo.rotateY(-pi/2);geo.translate(w/2,0,0)
    const wedge=new T.Mesh(geo,face);wedge.position.set(x,0,z);add(wedge)
    group(x,(t+5)/2,z,tilt,0,0,()=>{
      box(0,1.6,0,w+1,3.2,d+1,white,.7)
      plate(0,3.45,0,w-10,.6,d-9,glass,1.8)
      if(active&&live)screen(0,3.85,0,216,135,rightScreen)
      else {
        const reflection=mat('#343538',.29,.19)
        box(0,3.97,0,w-17,.3,d-17,reflection)
      }
    })
  }
  function wheel(x,z){
    cyl(x,.65,z,99,1.3,edge,144)
    cyl(x,1.65,z,97,1.1,slot,144)
    // Concave finger scallops continue around the slanted black rim.
    const pos=[],indices=[],n=384
    const path=[[95,2,0],[95.7,4,0],[95.5,6,.22],[94,10,.78],[92,14,1],[89,18,.84],[86,21,.45],[84,23,0],[80,23.5,0]]
    path.forEach(([r,y,cut],j)=>row(n,i=>{
      const a=i*2*pi/n,radius=r-5.8*cut*Math.pow((1+Math.cos(24*a))/2,1.5)
      pos.push(radius*Math.cos(a),y,radius*Math.sin(a))
      if(j){const b=j*n+i,c=j*n+(i+1)%n;indices.push(b-n,b,c,c,c-n,b-n)}
    }))
    const geo=new T.BufferGeometry()
    geo.setAttribute('position',new T.Float32BufferAttribute(pos,3));geo.setIndex(indices);geo.computeVertexNormals()
    const rim=new T.Mesh(geo,mat('#212224',.31,.32));rim.position.set(x,0,z);add(rim)
    ring(x,23.7,z,83.5,32,1.9,metal)
    ring(x,25,z,82,32.8,.9,white)
    ring(x,24.76,z,32.9,30.5,1.12,edge)
    cyl(x,24,z,30.6,1.1,glass,96)
    ring(x,24.68,z,26,24.6,.19,live?orange:edge)
    if(live){
      label(rightScreen?'B':'A',x,24.8,z,8,pale)
      box(x,24.82,z-24,1.9,.15,6,pale)
    }
  }
  let rightScreen=false
  function player(){
    sheet(0,0,400,500)
    const axis=156, pitch=38, top=-34, step=44
    const l=-axis, r=axis, rim=108
    const ivory=live?pale:white, legend=live?'#eeeae1':ink
    const amber=live?mat('#ff9a20',0,.42,1.3):mat('#ffac46',.08,.44)
    const line=live?'#9c9b95':'#858682'
    const displayZ=-155
    const bezel=at(0,displayZ,()=>display(0,0,232,148,.255,true))
    bezel.name='Display housing'
    bezel.userData.panel=[233,148]
    function control(id,x,z,radius,draw){
      const part=at(x,z,draw)
      part.name=id
      part.userData.control=id
      if(radius)part.userData.radius=radius
      return part
    }
    function pair(x,z,fn){
      both(side=>fn(x+side*pitch/2,z,side))
    }
    function heading(text,x,z,span){
      print(text,x,z,3.35,legend)
      const stop=text.length*1.72+3
      if(span>stop)both(side=>mark(x+side*(span+stop)/2,z,span-stop,.55,line))
    }
    // A metal seat, a thin gasket and a shallow circular cap share one centre.
    function button(id,x,z,word,cap=metal,size=5,radius=12,light=null){
      control(id,x,z,radius,()=>{
        ring(0,.35,0,radius,radius-1,.7,edge)
        ring(0,.62,0,radius-1,radius-2.25,1.24,light||slot)
        const a=radius-2.36
        cyl(0,1.3,0,a,2.6,cap)
        const lid=cyl(0,2.95,0,a,.7,cap,64,a-.85)
        lid.name='Round cap'
        if(typeof word==='function')word()
        else label(word,0,3.48,0,size,cap===rubber?ivory:ink)
      })
    }

    // Centre the sockets and encoder on the same axes as the transport and fader.
    for(const [dz,w,d,text] of [[-22,17,7,'USB-A'],[22,10,4,'USB-C']]){
      const z=displayZ+dz
      print(text,l,z-12,3.35,legend)
      plate(l,.24,z,w+3,.48,d+3,edge,2)
      plate(l,.55,z,w,.3,d,slot,d/3)
      box(l,.75,z,w-3,.12,1.2,rubber)
    }
    const navZ=displayZ-44, backX=r-16, browseX=r+16
    print('BACK',backX,navZ-16,3.35,legend)
    button('back',backX,navZ,()=>{
      box(0,3.46,0,10,.18,1.35,ivory)
      both(side=>box(-3,3.46,side*1.85,5.8,.18,1.35,ivory).rotation.y=-side*pi/4)
    },rubber,0,9.5)
    print('BROWSE',browseX,navZ-16,3.35,legend)
    button('browse',browseX,navZ,()=>{
      row(3,i=>box(0,3.46,(i-1)*3,9,.18,1.25,ivory))
    },rubber,0,9.5,live&&rightScreen?pale:null)
    control('knob',r,displayZ+20,23,()=>{
      ring(0,.8,0,23,21,1.6,rubber)
      ring(0,1.35,0,22.5,20,1.6,live?pale:edge)
      cyl(0,10,0,20,18,edge,96)
      row(64,i=>{
        const angle=i*pi/32
        cyl(19.88*Math.sin(angle),14,19.88*Math.cos(angle),.37,9,metal,8)
      })
      cyl(0,19.5,0,20,1,metal,96,19)
      cyl(0,20.1,0,18.3,.3,ivory,96)
      label('SELECT',0,20.42,0,3.8)
      print('PUSH TO LOAD',0,35,3.15,legend)
    })

    // Keep the space between the display and wheel clear.
    heading('LOOP',l,top-21,31)
    pair(l,top,(x,z,side)=>button(side<0?'in':'out_exit',x,z,side<0?'IN':'OUT',amber,4.6,13))
    print('EXIT',l+pitch/2,top+18,3.2,legend)
    pair(r,top,(x,z,side)=>{
      const quantize=side<0
      print(quantize?'QUANTIZE':'SLIP',x,z-21,3.35,legend)
      button(quantize?'quantize':'slip',x,z,quantize?'Q':'S',ivory,5,13,live&&quantize?orange:null)
    })

    const beats=top+step, jump=beats+step
    pair(l,beats,(x,z,side)=>{
      button(side<0?'four_half':'eight_double',x,z,side<0?'4':'8',rubber,6,12.5)
      print(side<0?'½×':'2×',x,z+18,4,legend)
    })
    button('key-lock',r,beats,'MT',ivory,4.8,12.5,live?orange:null)
    print('KEY LOCK',r,beats+18,3.35,legend)
    pair(l,jump,(x,z,side)=>button(side<0?'jump_back':'jump_ahead',x,z,side<0?'◀':'▶',ivory,5.6))
    heading('BEAT JUMP',l,jump+19,31)

    ;['cue','play'].forEach((id,j)=>{
      control(id,l,132+j*66,23,()=>{
        ring(0,1.1,0,23,21.5,2.2,edge)
        ring(0,1.35,0,21.5,18.4,2.45,live?(j?mint:amber):ink)
        cyl(0,2,0,18.2,4,metal,80,17.8)
        cyl(0,4.21,0,17.8,.44,ivory,80,17).name='Round cap'
        label(j?'▶ Ⅱ':'CUE',0,4.6,0,j?6:5)
        if(j)print('PLAY / PAUSE',0,32,3.4,legend)
      })
    })
    control('wheel',0,110,rim,()=>wheel(0,0)).scale.set(rim/99,1,rim/99)
    control('tempo',r,148,0,()=>{
      fader(0,0,100,0,32,live?ivory:metal,legend)
      print('0',-21,0,4,legend)
      mark(14,0,6,.9,legend)
      print('TEMPO',0,66,3.65,legend)
    })
  }
  function mixer(){
    sheet(0,0,480,500)
    both(s=>rail(s*219,0,183))
    row(4,j=>{
      const x=(j-1.5)*58
      const strip=at(x,0,()=>{
        print(['LINE 1','PLAYER A','PLAYER B','LINE 4'][j],0,-211,3.8)
        ;['GAIN','HIGH','HI MID','LO MID','LOW','FILTER','SEND'].forEach((name,b)=>{
          const z=-178+34*b
          knob(0,z,b===5?11:9,b===5?19:16,b===0?.34*j-.6:b===6?[-2.35,-1.7,-.85,-2.35][j]:0)
          print(name,0,z-14,2.85)
        })
        meter(19,-74,[4,13,9,2][j],23)
        key(0,84,24,12,j===2&&live?orange:white,'CUE')
        fader(0,152,90,[45,-24,14,45][j],25)
        print(''+(j+1),0,218,4.2)
      })
      strip.name='Channel '+(j+1)
    })
    const left=-166,right=166
    print('MASTER',left,-209,3.4)
    knob(left,-178,15,20,-.35)
    both(s=>meter(left+s*6,-80,13+s,24))
    print('HEADPHONES',left,8,3.4)
    ;['CUE / MIX','LEVEL'].forEach((name,i)=>{
      knob(left,57+i*64,12,19,i?-.5:.3)
      print(name,left,35+i*64,3)
    })
    ring(left,1,199,8,4,2,metal);cyl(left,.5,199,4,1,slot)
    print('EFFECTS',right,-209,3.4)
    box(right,.45,-178,64,.9,38,glass)
    if(live)label('ECHO  1/2',right,1,-178,5,white)
    key(right-16,-138,29,12,rubber,'ECHO')
    key(right+16,-138,29,12,white,'REVERB')
    print('TEMPO SOURCE',right,-96,3)
    both(s=>key(right+14*s,-78,23,12,s<0?rubber:white,s<0?'A':'B'))
    print('BEAT',right,-38,3)
    both(s=>key(right+14*s,-20,23,12,white,s<0?'−':'+'))
    ;['TIME','LEVEL'].forEach((name,i)=>{
      knob(right,57+i*64,12,19,i?.6:-.4)
      print(name,right,35+i*64,3)
    })
    cyl(right,1.8,182,14,3.6,metal);cyl(right,4,182,11,.8,live?red:white)
    print('FX ON',right,205)
  }
  // A soft spill on the surrounding metal, separate from the solid lens.
  let glowMap
  const glows=new Map()
  function glow(x,y,z,w,d,color,opacity) {
    if(!glowMap){
      const canvas=document.createElement('canvas')
      canvas.width=canvas.height=96
      const ctx=canvas.getContext('2d')
      const grad=ctx.createRadialGradient(48,48,0,48,48,48)
      for(const [t,a] of [[0,1],[.22,.55],[.46,.17],[.75,.035],[1,0]])grad.addColorStop(t,'rgba(255,255,255,'+a+')')
      ctx.fillStyle=grad;ctx.fillRect(0,0,96,96)
      glowMap=new T.CanvasTexture(canvas)
    }
    const key=color+':'+opacity
    if(!glows.has(key))glows.set(key,new T.MeshBasicMaterial({map:glowMap,blending:T.AdditiveBlending,transparent:true,opacity,depthWrite:false,color}))
    const plane=new T.Mesh(new T.PlaneGeometry(w,d),glows.get(key))
    plane.rotation.x=-pi/2;plane.position.set(x,y,z)
    plane.userData.print=true;plane.userData.spill=true;plane.raycast=()=>{}
    return add(plane)
  }
  // Distinct red and opal lenses. The photos show their light states, not their wiring.
  function bankLamp(x,z,tint,on,r=11.6) {
    const hot=tint==='red'
    const g=group(x,0,z,0,0,0,()=>{
      cyl(0,.15,0,r+1.6,.3,edge,48)
      cyl(0,.36,0,r+1,.32,hot?'#5e180f':'#a2a19d',48)
    })
    g.name='Lamp'
    const lens=at(0,0,()=>{},0)
    g.add(lens)
    const cap=(rad,h,y,c,rt)=>{
      const m=cyl(0,y,0,rad,h,c,48,rt)
      lens.add(m);return m
    }
    const a=cap(r,.9,.95,metal,r-.65),b=cap(r-.65,.55,1.67,metal,r-1.6)
    const c=cap(r*.56,.18,2,metal,r*.49)
    const dark=hot?mat('#661111',.15,.22):mat('#cbc9c4',.09,.22)
    const bright=hot?mat('#ff2f0b',.05,.24,1.6):mat('#fff5d8',.04,.21,.9)
    const spill=glow(x,2.4,z,8*r,8*r,hot?'#ff3d09':'#fff6d8',live?(hot?1.28:.67):.58)
    const update=()=>{
      spill.visible=on
      a.material=on?(hot?red:pale):dark
      b.material=on?bright:dark
      c.material=on?(hot?mat('#ffcd84',0,.32,1.7):pale):dark
    }
    g.userData.lens=true
    g.toggle=()=>{on=!on;update()}
    update()
  }
  function bank(x,z,pattern){
    pattern.forEach((s,j)=>[...s].forEach((v,n)=>{
      if(v!=='.')bankLamp(x+(n-(s.length-1)/2)*28,z+(j-(pattern.length-1)/2)*37,v.toLowerCase()==='r'?'red':'white',v===v.toUpperCase())
    }))
  }
  function strip(x1,z1,x2,z2){
    const len=Math.hypot(x2-x1,z2-z1)
    group((x1+x2)/2,.28,(z1+z2)/2,0,-Math.atan2(z2-z1,x2-x1),0,()=>{
      box(0,0,0,len,.49,4.1,mat('#ff4c18',.1,.4,.7))
      if(live){
        const segments=Math.ceil(len/28)
        row(segments,i=>glow((i+.5-segments/2)*len/segments,.7,0,78,57,'#ff4014',.43))
      }
      const n=Math.floor(len/9)
      row(n,i=>box((i+.5-n/2)*len/n,.29,0,6,.12,2.4,mat('#ff9a42',0,.27,1.25)))
    })
  }
  function reel(x,z,r,a){
    at(x,z,()=>{
      cyl(0,2,0,r+1,4,ink,96)
      cyl(0,5,0,r,2.1,edge,128)
      cyl(0,8,0,r,4,white,128,r-.8)
      group(0,10.2,0,0,a,0,()=>{
        both(s=>box(0,.35,s*r*.525,r*.22,.9,r*.61,ink,.18))
      })
      cyl(0,12,0,r*.225,4,edge)
      cyl(0,16,0,r*.20,6,base)
      ring(0,20,0,r*.184,r*.119,3,rubber)
      cyl(0,20.1,0,r*.07,2.2,ink)
      row(3,n=>cyl(r*.15*Math.sin(n*pi*2/3),21.63,r*.15*Math.cos(n*pi*2/3),1.5,.28,edge,12))
    })
  }
  function padGrid(x,z,n=4,size=24){
    row(n,b=>row(n,a=>{
      const dx=x+(a-(n-1)/2)*(size+2),dz=z+(b-(n-1)/2)*(size+2)
      plate(dx,.25,dz,size+1,.5,size+1,edge,1)
      plate(dx,2.7,dz,size,4.6,size,(a===0&&b===2)?pale:white,1.35)
    }))
  }
  function sampler(){
    sheet(0,0,354,300)
    both(s=>rail(s*152,0,147))
    both(s=>box(s*57,.42,-85,105,.84,48,glass))
    row(8,j=>{
      knob(-95+j*27,-42,7,16,.22)
      key(-95+j*27,-11,19,10,rubber)
    })
    padGrid(48,58,4,25)
    row(4,n=>row(3,b=>key(-105+26*b,18+n*24,21,17,b===0&&n===2?orange:white)))
    row(5,n=>key(-127,-98+n*14,12,8,rubber))
    knob(-61,118,11,15)
  }
  function lightPanel(){
    // Near end of the workshop photograph, viewed from the DJ side.
    row(4,n=>sheet((n-1.5)*175,0,175,350))
    bank(-259,73,['rrRww','rRwWW','WwwWW'])
    bank(-86,73,['rrRww','rRwWW','WwwWW'])
    bank(88,73,['rrRWW','rRwWW'])
    bank(258,73,['RRww','RRwW'])
    both(s=>knob(308+s*17,8,10,19))
    row(4,n=>tiny(222+17*n,135,n===0?red:pale))
  }
  function fxUnit(){
    sheet(0,0,190,420)
    both(s=>row(4,j=>knob(s*24,-117+36*j,8,18)))
    box(0,.5,34,123,1,73,glass)
    row(4,j=>knob((j-1.5)*29,39,7,16))
    row(4,j=>row(3,b=>key((j-1.5)*29,94+b*28,22,18,white)))
  }
  function smallFaders(){
    sheet(0,0,190,420)
    row(4,j=>{
      const x=(j-1.5)*34
      knob(x,-109,8,17)
      fader(x,-44,80,[-13,4,5,22][j],21)
      key(x,22,22,13,j===3?red:white)
    })
    padGrid(0,104,4,27)
  }
  function decks(){
    for(const [x,name] of [[-625,'Player A'],[255,'Player B']]){
      rightScreen=x>0
      const unit=at(x,200,player);unit.name=name
    }
    at(-185,200,mixer).name='Four-channel mixer'
  }
  function whole(){
    // A black frame, the three central panels and the two different end sections.
    body(4500,900,165)
    both(s=>both(t=>{
      box(s*2180,-533,t*391,99,756,99,base,1)
      box(s*2180,-913,t*391,93,4,93,ink)
    }))
    both(t=>box(0,-174,t*389,4500,52,94,ink))
    for(const x of [-2000,-1260,-430,430,1260,2000])both(s=>{
      box(x+s*36,-80,-469,6,6,40,ink)
      box(x,-80,-490,78,6,6,ink)
    })
    decks()
    // Back of the central section.
    sheet(-626,-250,398,400)
    sheet(-185,-250,484,400)
    sheet(256,-250,398,400)
    group(-249,0,-205,0,pi,0,()=>display(0,0,259,155,.18,false))
    both(s=>row(3,j=>knob(-24+s*20,-135-j*38,8,15)))
    knob(267,-205,10,18)
    row(19,n=>bankLamp(-800+20*n,-195,n<2||n>16?'red':'white',n===7,6))
    bankLamp(-636,-160,'red',true,8)
    // Left end, looking across from the performer.
    at(-1900,300,sampler)
    sheet(-2163.5,300,173,300);sheet(-1623.5,300,199,300)
    sheet(-2148,50,204,200)
    sheet(-1812,50,468,200,base)
    sheet(-1551,50,54,200)
    reel(-1920,50,96,.7);reel(-1704,50,96,.28)
    sheet(-1887,-300,726,300)
    bank(-2150,-243,['rrRWW','rRWWw'])
    at(-1429,240,smallFaders)
    at(-1239,240,fxUnit)
    sheet(-1069.5,240,149,420);sheet(-910,200,170,500)
    sheet(-1334,-210,380,480);sheet(-1069.5,-210,149,480)
    sheet(-910,-250,170,400)
    bank(-1325,-163,['rrRwwW','rRwWWW'])
    row(4,n=>{knob(-1351+n*31,-15,8,17);fader(-1351+n*31,-76,57,9)})
    // The pair of large white reels is on the other side of the mixer.
    sheet(535,200,160,500);sheet(535,-250,160,400)
    sheet(980,-272,730,356,base)
    reel(800,-271,173,.86);reel(1160,-271,173,-.77)
    at(895,240,fxUnit);at(1085,240,smallFaders)
    sheet(707.5,240,185,420);sheet(1262.5,240,165,420)
    sheet(980,-32,730,124)
    row(4,n=>{
      const x=694+189*n
      row(3,j=>bankLamp(x+21*j-21,63,'red',j===1,6))
      both(s=>bankLamp(x+11*s,-51,'white',true,6))
    })
    sheet(1447.5,0,205,900)
    at(1900,-275,lightPanel)
    both(s=>sheet(1900+s*235,25,230,250))
    sheet(1900,25,240,250,base)
    reel(1900,34,99,-.48)
    at(1900,300,sampler)
    both(s=>sheet(1900+s*263.5,300,173,300))
    // Paired rotary controls between the player panels and the wings.
    for(const x of [-920,534]){
      rail(x,174,115,false)
      both(s=>{knob(x+30*s,131,20,12);knob(x+25*s,71,8,18)})
    }
    strip(-2250,150,-1625,150);strip(-1625,150,-1524,30)
    strip(-1524,30,-1144,30);strip(-1144,30,-966,-50)
    strip(-966,-50,615,-50);strip(615,-50,615,-271)
    strip(615,-271,615,-447);strip(615,-447,1345,-447);strip(1345,-447,1345,-100)
    strip(1345,-100,2250,-100)
  }
  if(mode==='decks'){
    body(1280,500);at(185,-200,decks);strip(-639,-248,639,-248)
  }else if(mode==='player'||mode==='mixer'){
    body(mode==='player'?400:480,500)
    if(mode==='player')player();else mixer()
  }else if(mode==='buttons'){
    body(700,350);lightPanel()
  }else if(mode==='pads'){
    body(354,300);sampler()
  }else if(mode==='reels'){
    body(730,356);sheet(0,0,730,356,base)
    reel(-180,0,173,.86);reel(180,0,173,-.77)
    strip(-365,-176,365,-176)
  }else whole()
}
