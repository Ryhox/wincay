// The helper of the app. It keeps the app on the phone, so that it opens without the internet, takes what other apps
// share, and puts files from the PC into the phone's downloads. Nothing of that goes anywhere else.
const HOME='/transfer',KEEP='app',ALL=[HOME,...['scan.js','app.webmanifest','icon-192.png','icon-512.png','icon-round.png'].map(f=>HOME+'/'+f)];
self.addEventListener('install',e=>e.waitUntil(caches.open(KEEP).then(c=>c.addAll(ALL)).then(()=>self.skipWaiting())));
self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));

/** Files the app is about to save. It fetches them itself, because only a page may talk to devices at home. */
const saves=new Map;
self.addEventListener('message',e=>{if(e.data.save){saves.set(e.data.save,{...e.data,to:e.ports[0]});e.ports[0].postMessage('ready')}});

self.addEventListener('fetch',e=>{
  // The rest of the address belongs to others, and what begins alike is not ours either.
  const to=new URL(e.request.url),path=to.pathname.replace(/\/$/,'');if(to.origin!==location.origin||path!==HOME&&!path.startsWith(HOME+'/'))return;
  const what=path.slice(HOME.length+1);
  if(what==='share'&&e.request.method==='POST')e.respondWith(shared(e.request));
  else if(what.startsWith('save/'))e.respondWith(saved(what.slice(5)));
  else if(e.request.method==='GET'&&ALL.includes(path))e.respondWith(kept(path,e));
});

/** What is online comes first, because an old app may not understand a new PC. What is kept comes without the internet, or if that is slow. */
async function kept(to,e){
  const c=await caches.open(KEEP),had=await c.match(to),fresh=fetch(to,{cache:'no-cache'}).then(r=>{if(r.ok)e.waitUntil(c.put(to,r.clone()));return r});
  if(!had)return fresh;
  e.waitUntil(fresh.catch(()=>{}));
  return Promise.race([fresh.then(r=>r.ok?r:had,()=>had),new Promise(r=>setTimeout(r,1500,had))]);
}

/** The app itself asks before it sends anything, because other pages could end up here as well. */
async function shared(r){
  const all=(await r.formData()).getAll('files').filter(f=>f instanceof File),box=await caches.open('shared');
  for(const k of await box.keys())await box.delete(k);
  await Promise.all(all.map((f,i)=>box.put('shared/'+i,new Response(f,{headers:{'Content-Type':f.type||'application/octet-stream','X-Name':encodeURIComponent(f.name)}}))));
  return Response.redirect(HOME+'?shared',303);
}

/** The browser takes this for a download, and writes every piece down as it comes. */
function saved(name){
  const s=saves.get(name);saves.delete(name);if(!s)return new Response('',{status:404});
  const over=()=>s.to.postMessage('over'),h=new Headers({'Content-Type':'application/octet-stream','Content-Disposition':s.as,'X-Content-Type-Options':'nosniff'});
  if(s.size)h.set('Content-Length',s.size);
  return new Response(s.body.pipeThrough(new TransformStream({flush:over,cancel:over})),{headers:h});
}
