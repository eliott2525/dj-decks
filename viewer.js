import {views} from './console.js?v=pair-9'
const $=q=>document.querySelector(q)
const ids=Object.keys(views)
let mode,angle=location.hash==='#player'?'top':'angle',live=false,viewer
const buttons=ids.map(id=>{
  const button=document.createElement('button')
  button.textContent=views[id][0]
  button.onclick=()=>{location.hash=id;select(id)}
  $('#sections').append(button)
  return button
})
function draw(){
  for(const btn of $('#angles').children)btn.setAttribute('aria-pressed',String(angle===btn.dataset.angle))
  $('#power').setAttribute('aria-pressed',String(live))
  document.body.classList.toggle('night',live)
  if(!viewer)return
  viewer.show(mode,angle,live)
  $('#status').textContent=''
  $('#save').disabled=false
}
function select(id){
  mode=ids.includes(id)?id:'decks'
  buttons.forEach((b,j)=>b.setAttribute('aria-pressed',String(ids[j]===mode)))
  $('#fallback').src='thumbs/'+mode+'.webp?v=pair-9'
  $('#fallback').alt=views[mode][0]
  $('#description').textContent=views[mode][1]
  draw()
}
function route(){
  const target=location.hash.slice(1)
  if(target!==mode)select(target)
}
window.addEventListener('hashchange',route)
document.addEventListener('keydown',e=>{
  if(e.ctrlKey||e.altKey||e.metaKey||!['ArrowLeft','ArrowRight'].includes(e.key))return
  const i=ids.indexOf(mode)+(e.key==='ArrowLeft'?-1:1)
  buttons[(i+ids.length)%ids.length].click()
})
$('#angles').onclick=e=>{if(e.target.dataset.angle){angle=e.target.dataset.angle;draw()}}
$('#power').onclick=()=>{live=!live;draw()}
$('#save').onclick=async()=>{
  $('#save').disabled=true;$('#status').textContent='Preparing model…'
  try{await viewer.save();$('#status').textContent=''}
  catch(e){console.error(e);$('#status').textContent='Download failed. Please try again.'}
  finally{$('#save').disabled=false}
}
route()
try{
  const {studio}=await import('./model.js?v=pair-9')
  viewer=await studio($('canvas'))
  draw()
  $('#fallback').hidden=true
}catch(e){
  console.error(e)
  $('canvas').hidden=true;$('#controls').hidden=true
  $('#status').textContent='Static preview. Enable WebGL 2 for 3D controls.'
}
