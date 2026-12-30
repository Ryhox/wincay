// How the app reaches the PC. There are two ways, and both sides say the same on each. The plain one is an ordinary request to
// the PC's address at home. It is faster, but a page with a secure address may not do that in every browser, and some ask first.
// The direct one is what video calls use, only without a server in between: the code says where the PC is and how to recognise it.

// ---------- Whoever has scanned the code has the key from it. It never travels: it only signs what we ask for. ----------
const bytes=t=>new TextEncoder().encode(t),hex=b=>[...b].map(x=>x.toString(16).padStart(2,'0')).join('');
/** The app only talks to devices at home, whatever its address says. */
const NEAR=/^(10(\.\d{1,3}){3}|(192\.168|169\.254|172\.(1[6-9]|2\d|3[01]))(\.\d{1,3}){2}|[a-z0-9-]{1,63}\.local):\d{2,5}$/;
/** What stays on this phone, in the same words as the code: the key, where the PC may be, and the fingerprint of its certificate. */
const store={get:()=>{try{return localStorage.getItem('pc')||''}catch{return ''}},set:k=>{try{localStorage.setItem('pc',k)}catch{}}};
const apart=t=>{const [,front,print='']=/^(.*?)(?:\.([\w-]{43}))?$/.exec(t),[key,...at]=front.split('@');return{key,at:at.filter(a=>NEAR.test(a)),print}};
const id=async key=>hex(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes('id '+key)))).slice(0,16);
const before=apart(store.get()),given=apart(location.hash.slice(1)),old=before.key,key=given.key||old,me=id(key),pen=crypto.subtle.importKey('raw',bytes(key||'none'),{name:'HMAC',hash:'SHA-256'},false,['sign']);
let {at:places,print}=given.key?given:before,round='',number=0;
/** All of it, to be found again. */
const told=()=>[key,...places].join('@')+(print&&'.'+print);
/** The address with our signature. Every one has a number of its own, so that nobody can use it again. */
async function signed(kind,address){
  const n=number=Math.max(number+1,Date.now()),sign=await crypto.subtle.sign('HMAC',await pen,bytes(`${kind} ${address} ${round} ${n}`));
  return `${address}${address.includes('?')?'&':'?'}a=${await me}.${n}.${hex(new Uint8Array(sign)).slice(0,32)}`;
}
const code=t=>encodeURIComponent(t.toWellFormed?.()??t).replace(/[!'()*~]/g,c=>'%'+c.charCodeAt(0).toString(16).toUpperCase());
const until=(ms,f)=>{const c=new AbortController,h=setTimeout(()=>c.abort(),ms);return f(c.signal).finally(()=>clearTimeout(h))};
const word=()=>hex(crypto.getRandomValues(new Uint8Array(8)));

// ---------- The plain way. ----------
/** Where the PC is, as soon as the browser has let us through to it. */
let base='',asking=null;
/** Whether the browser asks the person first. That may take a while. */
async function asks(){for(const name of ['local-network','local-network-access'])try{if((await navigator.permissions.query({name})).state==='prompt')return true}catch{}return false}
/** Tries every place the PC may be at. Another one that has got its old number is not taken for ours. */
const plainly=()=>{if(asking)return asking;const mine=(async()=>{
  const long=await asks()?60000:4000,name=places.find(a=>a.endsWith('.local:'+a.split(':')[1]));
  const [at,pc]=await Promise.any(places.map(async a=>{
    const pc=await until(long,signal=>fetch(`http://${a}/hello`,{signal,cache:'no-store'}).then(r=>r.json()));
    if(name&&pc.home!=='http://'+name)throw 0;return[a,pc]}));
  learn(pc,at);base='http://'+at;return pc;
})().finally(()=>{if(asking===mine)asking=null});return asking=mine};
/** Where it is now, for the next time. */
function learn(pc,at){places=[...new Set([pc.at,at,pc.home.slice(7)])].filter(a=>a&&NEAR.test(a)).slice(0,3)}

// ---------- The direct way. ----------
/** One message, how much is taken before the other side hears of it, and how far anybody may be ahead. The PC has the same numbers. */
const PIECE=16<<10,STEP=256<<10,AHEAD=2<<20;
/** The connections to the PC, with how many talk on each. Only the first one stays. */
const roads=[];
function road(i){
  const r=roads[i]??={talks:0,pc:dial().then(pc=>{
    // A phone whose Wi-Fi sleeps for a moment comes back by itself. Browsers wait much longer than anybody wants to.
    let lost;pc.addEventListener('connectionstatechange',()=>{clearTimeout(lost);if(pc.connectionState==='disconnected')lost=setTimeout(forget,3000,r);if(/failed|closed/.test(pc.connectionState))forget(r)});return pc},e=>{forget(r);throw e})};
  r.talks++;return r;
}
const forget=r=>{const i=roads.indexOf(r);if(i>=0)delete roads[i];r.pc.then(pc=>pc.close(),()=>{})};
const hangUp=(r,first)=>{if(!--r.talks&&!first)setTimeout(()=>{if(!r.talks)forget(r)},10000)};
/** Both sides normally swap two texts through a server before they connect. We know everything the PC would write, so we write it. */
async function dial(){
  let pc;
  // Chrome gives a page 500 of these and not one more. One that has looked for a PC for hours has to begin anew.
  try{pc=new RTCPeerConnection}catch(e){if(e.name==='UnknownError')location.reload();throw e}
  const first=pc.createDataChannel('');
  await pc.setLocalDescription(await pc.createOffer());
  const mark=[...atob(print.replace(/-/g,'+').replace(/_/g,'/')+'=')].map(c=>c.charCodeAt(0).toString(16).padStart(2,'0')),all=mark.join('');
  await pc.setRemoteDescription({type:'answer',sdp:['v=0','o=- 0 0 IN IP4 0.0.0.0','s=-','t=0 0','a=ice-lite','m=application 9 UDP/DTLS/SCTP webrtc-datachannel','c=IN IP4 0.0.0.0','a=mid:0',`a=ice-ufrag:wincay${all.slice(0,16)}`,`a=ice-pwd:${all.slice(16)}`,`a=fingerprint:sha-256 ${mark.join(':')}`,'a=setup:passive','a=sctp-port:5000','a=max-message-size:262144',
    ...places.map((a,i)=>`a=candidate:${i+1} 1 UDP ${2122260223-i} ${a.replace(':',' ')} typ host`),'a=end-of-candidates',''].join('\r\n')});
  try{await new Promise((ok,no)=>{first.onopen=ok;setTimeout(no,5000);pc.onconnectionstatechange=()=>{if(pc.connectionState==='failed')no()}})}catch{pc.close();throw Error('no way')}
  first.close();return pc;
}
/** Asks one question on a channel of its own, and gives back what comes. Neither side sends more than the other has room for. */
async function channel(lane,kind,address,{body,signal,tell}){
  const r=road(lane),pc=await r.pc.then(pc=>{signal?.throwIfAborted();return pc}).catch(e=>{hangUp(r,!lane);throw e}),c=pc.createDataChannel(''),size=body?.size??0;c.binaryType='arraybuffer';
  let room=AHEAD,go=null,read=0,out,wants=null,last=false,over=false;const came=[];
  const end=why=>{if(over)return;over=true;hangUp(r,!lane);go?.();wants?.();wants=null;try{why?out.error(why):out.close()}catch{}try{c.close()}catch{}};
  const give=()=>{
    if(came.length){const b=came.shift();for(read+=b.length;read>=STEP;read-=STEP)if(c.readyState==='open')c.send('+');out.enqueue(b);wants?.();wants=null}
    if(last&&!came.length)end();
  };
  signal?.addEventListener('abort',()=>end(signal.reason));
  c.onmessage=e=>{
    if(over)return;
    if(e.data==='+'){room+=STEP;go?.();return}
    if(e.data==='.')last=true;else came.push(new Uint8Array(e.data));
    if(wants||!came.length)give();
  };
  c.onclose=()=>{last=true;if(!came.length)end()};c.onerror=()=>{last=true;if(!came.length)end()};
  c.onopen=async()=>{
    c.bufferedAmountLowThreshold=STEP;c.onbufferedamountlow=()=>go?.();
    c.send(bytes(`${kind} ${address} HTTP/1.1\r\nUser-Agent: ${navigator.userAgent}\r\n${kind==='POST'?`Content-Length: ${size}\r\n`:''}\r\n`));
    for(let at=0;at<size&&!over;at+=STEP){
      const part=await body.slice(at,at+STEP).arrayBuffer();
      for(let i=0;i<part.byteLength;i+=PIECE){
        const p=part.slice(i,i+PIECE);while(!over&&(room<p.byteLength||c.bufferedAmount>2*STEP))await new Promise(r=>go=r);
        if(over)return;room-=p.byteLength;c.send(p);
      }
      tell?.(Math.max(0,Math.min(size,at+STEP)-c.bufferedAmount));
    }
    tell?.(size);
  };
  return new ReadableStream({start:o=>{out=o},pull:()=>{if(came.length||last)give();else return new Promise(r=>wants=r)},cancel:()=>end()},{highWaterMark:0});
}
/** Reads the head of an answer, as a browser would, and makes one of its own answers from it. */
async function response(raw){
  const from=raw.getReader(),more=async()=>{const {done,value}=await from.read();if(done)throw Error('gone');return value};
  let all=new Uint8Array,at;
  while((at=ends(all))<0){const b=await more(),both=new Uint8Array(all.length+b.length);both.set(all);both.set(b,all.length);all=both}
  const [first,...lines]=new TextDecoder().decode(all.subarray(0,at)).split('\r\n'),heads=new Headers(lines.map(l=>[l.slice(0,l.indexOf(':')),l.slice(l.indexOf(':')+1).trim()]));
  let left=+(heads.get('Content-Length')??Infinity),rest=all.slice(at+4);
  const body=new ReadableStream({async pull(to){
    if(left>0&&!rest.length){const {done,value}=await from.read();if(!done)rest=value;else if(left<Infinity)throw Error('gone');else left=0}
    if(rest.length){left-=rest.length;to.enqueue(rest);rest=new Uint8Array}
    if(left<=0)to.close();
  },cancel:why=>from.cancel(why)},{highWaterMark:0});
  if(!left){// What says nothing has to be over at once, and the line has to be read to its end.
    from.read().catch(()=>{});return new Response(null,{status:+first.split(' ')[1],headers:heads});
  }
  return new Response(body,{status:+first.split(' ')[1],headers:heads});
}
const ends=b=>{for(let i=0;i+3<b.length;i++)if(b[i]===13&&b[i+1]===10&&b[i+2]===13&&b[i+3]===10)return i;return -1};

// ---------- Both ways. ----------
/** Finds the PC. The direct way only begins when the plain one is refused, or when somebody still has to allow it. Once it is allowed, it takes over. */
async function find(){
  base='';if(!print)return plainly();for(const r of roads)if(r)forget(r);
  const plain=plainly(),direct=Promise.race([plain.catch(()=>{}),wait(700)]).then(async()=>{
    if(base)return plain;const pc=await until(6000,signal=>ask('GET','/hello',{signal})).then(r=>r.json());if(!base)learn(pc);return pc});
  return Promise.any([plain,direct]);
}
/** Asks the PC something, and gives back what a browser would. \`tell\`: how much of what we send has gone. */
async function ask(kind,address,{body,signal,tell,lane=0}={}){
  const to=await signed(kind,address);
  if(!base)return response(await channel(lane,kind,to,{body,signal,tell}));
  if(!tell)return fetch(base+to,{method:kind,signal,cache:'no-store'});
  return new Promise((ok,no)=>{
    const x=new XMLHttpRequest;x.open(kind,base+to);x.upload.onprogress=e=>tell(e.loaded);x.onload=()=>ok(new Response(x.response,{status:x.status}));
    x.onerror=x.onabort=()=>no(Error('gone'));signal?.addEventListener('abort',()=>x.abort());x.send(body);
  });
}
/** Several connections together are faster than one. A browser has no more than six for the plain way, and two have to stay free. */
const limit=()=>base?4:8,worth=size=>Math.max(1,Math.min(limit(),Math.ceil(size/STRIPE)));
/** Reads exactly so many bytes at a time. */
function exactly(from){
  let rest=new Uint8Array;
  return async n=>{
    const all=new Uint8Array(n);let at=0;
    for(;;){const b=rest.subarray(0,n-at);all.set(b,at);at+=b.length;rest=rest.subarray(b.length);if(at===n)return all;const {done,value}=await from.read();if(done)throw Error('gone');rest=value}
  };
}
/** Gets something large from the PC. Every piece that comes says its number, and here they are put in order again. */
async function bring(address,size){
  const n=worth(size);if(n<2)return ask('GET',address);
  const to=`${address}${address.includes('?')?'&':'?'}as=${word()}&lanes=${n}&lane=`,got=new Map;
  let next=0,wake=[],left=n,bad=null;const stops=Array.from({length:n},()=>new AbortController),moved=()=>{const w=wake;wake=[];w.forEach(f=>f())},sleep=()=>new Promise(r=>wake.push(r)),stop=why=>{bad??=why;stops.forEach(s=>s.abort());moved()};
  stops.forEach(async(s,i)=>{
    try{
      const r=await ask('GET',to+i,{lane:i,signal:s.signal});if(!r.ok){if(i)return;throw Error('gone')}
      s.here=true;const from=r.body.getReader(),take=exactly(from);
      for(;;){
        const head=new DataView((await take(8)).buffer),number=head.getUint32(0,true);if(number===0xffffffff)break;
        got.set(number,await take(head.getUint32(4,true)));moved();while(number>=next+32&&!bad)await sleep();
      }
      // Whoever has not even begun is no longer needed. The others read until the PC closes the line, so that it knows that we have it.
      stops.forEach(s=>s.here||s.abort());await from.read();
    }catch(e){if(s.here||!i)stop(e)}finally{left--;moved()}
  });
  return response(new ReadableStream({async pull(out){
    while(!got.has(next)&&left&&!bad)await sleep();
    if(got.has(next)){out.enqueue(got.get(next));got.delete(next++);moved()}else if(bad)throw bad;else out.close();
  },cancel:stop},{highWaterMark:0}));
}
/** A file for the PC is dealt out in stripes, one to each connection in turn. The PC has the same number. */
const STRIPE=1<<20;
const strand=(f,i,n)=>n<2?f:new Blob(Array.from({length:Math.ceil((f.size-i*STRIPE)/(n*STRIPE))},(_,k)=>f.slice((k*n+i)*STRIPE,(k*n+i+1)*STRIPE)));
/** All files together get as many connections as one alone. */
const seats={
  free:[0,1,2,3,4,5,6,7],waits:[],
  async take(){for(;;){const i=this.free.findIndex(n=>n<limit());if(i>=0)return this.free.splice(i,1)[0];await new Promise(r=>this.waits.push(r))}},
  give(n){this.free.push(n);this.free.sort();const w=this.waits;this.waits=[];w.forEach(f=>f())},
};
/** Sends one file. */
async function put(address,f,{signal,tell}){
  const n=worth(f.size),as=word(),gone=Array(n).fill(0);
  await Promise.all(gone.map(async(_,i)=>{
    const lane=await seats.take();
    try{
      signal.throwIfAborted();const r=await ask('POST',address+(n>1?`&size=${f.size}&as=${as}&lanes=${n}&lane=${i}`:''),{lane,signal,body:strand(f,i,n),tell:b=>{gone[i]=b;tell(gone.reduce((a,b)=>a+b))}});
      if(!r.ok)throw Error('refused');
    }finally{seats.give(lane)}
  }));
}
