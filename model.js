import {build,views} from './console.js?v=pair-9';
import * as T from 'three';
import {RoundedBoxGeometry} from './RoundedBoxGeometry.js';
import {RoomEnvironment} from './RoomEnvironment.js';
import {OrbitControls} from './OrbitControls.js';

function kit(root,texture) {
  let parent=root;
  const mats=new Map(), geos=new Map(), labels=new Map();
  function add(m){parent.add(m);return m}
  function mat(color,metalness=0,roughness=.48,emissiveIntensity=0){
    if(color?.isMaterial)return color;
    const id=[color,metalness,roughness,emissiveIntensity].join('|');
    if(!mats.has(id))mats.set(id,new T.MeshStandardMaterial({color,roughness,metalness,emissive:color,emissiveIntensity}));
    return mats.get(id);
  }
  function geometry(id,create){
    if(!geos.has(id))geos.set(id,create());
    return geos.get(id);
  }
  function mesh(x,y,z,geo,c){
    const m=new T.Mesh(geo,mat(c));m.position.set(x,y,z);return add(m);
  }
  function box(x,y,z,w,h,d,c,r=0){
    r=Math.min(w/2,h/2,d/2,r);
    return mesh(x,y,z,geometry('b'+[w,h,d,r],()=>r>0?new RoundedBoxGeometry(w,h,d,r>4?4:r>1?2:1,r):new T.BoxGeometry(w,h,d)),c);
  }
  function plate(x,y,z,w,h,d,c,r=2){
    if(r<=0)return box(x,y,z,w,h,d,c);
    r=Math.min(r,w/2,d/2);
    return mesh(x,y,z,geometry('p'+[w,h,d,r],()=>{
      const b=Math.min(.55,r*.45,h*.24),a=w/2-r,f=d/2-r,s=new T.Shape();
      for(let j=0;j<4;j++)s.absarc([a,-a,-a,a][j],[f,f,-f,-f][j],r-b,j*Math.PI/2,(j+1)*Math.PI/2,false);
      s.closePath();
      return new T.ExtrudeGeometry(s,{depth:h-2*b,bevelSegments:2,bevelSize:b,bevelThickness:b,curveSegments:r>6?8:4}).translate(0,0,b-h/2).rotateX(-Math.PI/2);
    }),c);
  }
  function cyl(x,y,z,r,h,c,n=64,t=r){
    return mesh(x,y,z,geometry('c'+[r,h,n,t],()=>new T.CylinderGeometry(t,r,h,n)),c)
  }
  function ring(x,y,z,r,a,h,c){
    return mesh(x,y,z,geometry('r'+[r,a,h],()=>{
      const v=h/2,b=Math.min(.35,v*.5,(r-a)*.22);
      const profile=[[r,-v+b],[r,v-b],[r-b,v],[a+b,v],[a,v-b],[a,-v+b],[a+b,-v],[r-b,-v],[r,-v+b]].map(p=>new T.Vector2(...p));
      return new T.LatheGeometry(profile,r>35?128:64);
    }),c)
  }
  function dot(x,y,z,r,c){return mesh(x,y,z,geometry('d'+r,()=>new T.SphereGeometry(r,24,16)),c)}
  function flat(x,y,z,w,d,c,rot=0){
    const m=mesh(x,y,z,geometry('f'+[w,d],()=>new T.PlaneGeometry(w,d)),c);
    m.rotation.set(-Math.PI/2,rot,0,'YXZ');m.userData.print=true;return m
  }
  function screen(x,y,z,w,d,right=false){
    const m=flat(x,y,z,w,d,new T.MeshBasicMaterial({map:texture[Number(right)]}));
    m.name='Touch display';return m
  }
  function label(text,x,y,z,size,c='#272727',rot=0){
    const id=text+'|'+(c.isMaterial?c.uuid:c);
    if(!labels.has(id)){
      const a=document.createElement('canvas'),ctx=a.getContext('2d'),font='600 64px Arial, sans-serif';
      ctx.font=font;a.width=Math.ceil(ctx.measureText(text).width)+10;a.height=92;
      ctx.font=font;ctx.textAlign='center';ctx.textBaseline='middle';ctx.fillStyle='#fff';
      ctx.fillText(text,a.width/2,49);
      const map=new T.CanvasTexture(a);map.anisotropy=4;
      labels.set(id,new T.MeshBasicMaterial({map,color:c.isMaterial?c.color:c,transparent:true,depthWrite:false,polygonOffset:true,polygonOffsetFactor:-1,polygonOffsetUnits:-1}));
    }
    const m=labels.get(id);
    return flat(x,y,z,size*m.map.image.width/46,size*2,m,rot);
  }
  function group(x,y,z,rx,ry,rz,fn){
    const prev=parent,g=add(new T.Group());g.position.set(x,y,z);g.rotation.set(rx,ry,rz);
    parent=g;fn();parent=prev;return g;
  }
  return {T,add,mat,box,plate,cyl,ring,dot,screen,label,group};
}

function release(model){
  const all=new Set();
  model.traverse(o=>{if(o.isMesh){
    all.add(o.geometry);
    for(const m of [].concat(o.material)){
      all.add(m);if(m.map?.isCanvasTexture)all.add(m.map)
    }
  }});
  for(const item of all)item.dispose();
}

export async function studio(canvas){
  const renderer=new T.WebGLRenderer({canvas,antialias:true,preserveDrawingBuffer:true});
  renderer.setPixelRatio(Math.min(2,devicePixelRatio));
  renderer.shadowMap.enabled=true;renderer.shadowMap.type=T.PCFSoftShadowMap;
  renderer.shadowMap.autoUpdate=false;
  const scene=new T.Scene(),camera=new T.PerspectiveCamera(26,1,1,40000);
  const orbit=new OrbitControls(camera,canvas);
  orbit.maxPolarAngle=Math.PI*.499;orbit.minDistance=90;orbit.maxDistance=21000;
  orbit.zoomToCursor=true;orbit.screenSpacePanning=true;
  const pm=new T.PMREMGenerator(renderer), room=new RoomEnvironment();
  scene.environment=pm.fromScene(room,.035).texture;room.dispose();pm.dispose();
  scene.environmentIntensity=.38;
  scene.background=new T.Color('#e9e9e6');
  const key=new T.DirectionalLight(0xfffaf3,1.48);
  key.position.set(-450,900,350);key.castShadow=true;
  key.shadow.mapSize.set(2048,2048);
  Object.assign(key.shadow.camera,{near:20,far:2200});
  key.shadow.bias=-.00014;key.shadow.normalBias=.35;
  const rim=new T.DirectionalLight(0xe4eeff,.63);rim.position.set(1,.5,-1);
  const ambient=new T.HemisphereLight(0xfffaff,0xd3c3b0,.29);
  const ground=new T.Mesh(new T.PlaneGeometry(20000,20000),new T.ShadowMaterial({opacity:.21}));
  ground.rotation.x=-Math.PI/2;ground.position.y=-.3;ground.receiveShadow=true;
  scene.add(key,rim,ground,ambient);
  const loader=new T.TextureLoader();
  const textures=await Promise.all(['left','right'].map(async name=>{
    const t=await loader.loadAsync('./'+name+'.png');t.colorSpace=T.SRGBColorSpace;t.anisotropy=4;return t
  }));
  let model,view='angle',lit=false,part;
  const draw=()=>{
    // Maintain depth precision on the thin panel markings at whole-table distances.
    camera.near=Math.max(1,camera.position.distanceTo(orbit.target)*.035)
    camera.updateProjectionMatrix()
    renderer.render(scene,camera)
  };
  function fit(){
    if(!model)return;
    const w=canvas.clientWidth,h=canvas.clientHeight;if(!w||!h)return;
    renderer.setSize(w,h,false);camera.aspect=w/h;
    camera.fov=part==='player'&&view==='top'?9:26;
    const a=part==='decks'?.26:.48;
    const direction=new T.Vector3(...({angle:part==='table'?[1.34,.9,-1]:[a,1.16,1],top:[0,1,.0001],low:[.45,.31,1],back:[.32,.68,-1]})[view]).normalize();
    const bounds=new T.Box3().setFromObject(model),center=bounds.getCenter(new T.Vector3());
    camera.position.copy(center).addScaledVector(direction,1500);camera.lookAt(center);camera.updateMatrixWorld();
    const inv=camera.matrixWorldInverse.clone().setPosition(0,0,0);
    const extents=new T.Box3(),point=new T.Vector3();
    model.traverse(o=>{
      if(!o.isMesh)return;
      if(!o.geometry.boundingBox)o.geometry.computeBoundingBox();
      const b=o.geometry.boundingBox;
      for(let j=0;j<8;j++){
        point.set((j&1?b.max:b.min).x,(j&2?b.max:b.min).y,(j&4?b.max:b.min).z);
        extents.expandByPoint(point.applyMatrix4(o.matrixWorld).sub(center).applyMatrix4(inv));
      }
    });
    let dim=extents.getSize(new T.Vector3());
    center.add(extents.getCenter(new T.Vector3()).applyQuaternion(camera.quaternion));
    const distance=Math.max(dim.y,dim.x/camera.aspect)*.54/Math.tan(camera.fov*Math.PI/360)+dim.z*.38;
    camera.position.copy(center).addScaledVector(direction,distance);camera.updateProjectionMatrix();orbit.target.copy(center);orbit.removeEventListener('change',draw);orbit.update();orbit.addEventListener('change',draw);draw()
  }
  function show(mode='decks',angle='angle',power=false){
    const preserve=mode===part&&view===angle&&lit!==power;
    view=angle;
    if(mode!==part||lit!==power){
      if(model){scene.remove(model);release(model)}
      model=new T.Group();model.name=views[mode][0];
      build(mode,kit(model,textures),power);
      model.traverse(m=>{if(m.isMesh&&!m.userData.print)m.castShadow=m.receiveShadow=true});
      const b=new T.Box3().setFromObject(model);
      if(!isFinite(b.min.x+b.min.y+b.min.z+b.max.x+b.max.y+b.max.z))throw Error('Invalid '+mode);
      const full=mode==='table',d=full?2780:mode==='decks'?808:480;
      key.position.set(-.6*d,1.7*d,.67*d);
      Object.assign(key.shadow.camera,{left:-d,right:d,top:d,bottom:-d,near:1,far:d*4});
      key.shadow.camera.updateProjectionMatrix();renderer.shadowMap.needsUpdate=true;
      ground.position.y=b.min.y-.2;
      ground.material.opacity=full?.085:.16;
      scene.background.set(power?'#22252a':'#e9e9e6');
      scene.environmentIntensity=power?.057:.38;
      ambient.intensity=power?.034:.29;
      key.color.set(power?'#bbcae7':'#fffaf3');key.intensity=power?.22:1.48;
      rim.color.set(power?'#7798e6':'#e4eeff');rim.intensity=power?.145:.63;
      scene.add(model);part=mode;lit=power;
    }
    if(preserve)draw();else fit();
  }
  const ray=new T.Raycaster();
  let start;
  canvas.addEventListener('pointerdown',e=>start=[e.clientX,e.clientY]);
  canvas.addEventListener('pointerup',e=>{
    if(!start||Math.hypot(e.clientX-start[0],e.clientY-start[1])>5)return;
    const rect=canvas.getBoundingClientRect();
    ray.setFromCamera(new T.Vector2((e.clientX-rect.left)*2/rect.width-1,1-(e.clientY-rect.top)*2/rect.height),camera);
    let node=ray.intersectObject(model)[0]?.object;
    while(node&&!node.toggle)node=node.parent;
    if(node){node.toggle();draw();canvas.dispatchEvent(new Event("lampchange"))}
  });
  orbit.addEventListener('change',draw);
  const observer=new ResizeObserver(fit);observer.observe(canvas);
  async function save(){
    const {GLTFExporter}=await import('./GLTFExporter.js');
    const copy=model.clone(),spills=[];
    copy.traverse(m=>{if(m.userData.spill)spills.push(m)});
    spills.forEach(m=>m.removeFromParent());
    copy.scale.setScalar(.001);copy.updateMatrixWorld(true);
    const data=await new GLTFExporter().parseAsync(copy,{binary:true});
    const link=document.createElement('a');link.download='DJ-four-'+part+'.glb';
    link.href=URL.createObjectURL(new Blob([data],{type:'model/gltf-binary'}));link.click();
    setTimeout(()=>URL.revokeObjectURL(link.href),30000);
    return data.byteLength;
  }
  return {show,save,fit,draw};
}
