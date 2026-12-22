function Z(s){let e=Math.min(1e3,Math.max(0,Math.round(Number(s)||0)));return`${Math.floor(e/1e3)}.${String(e%1e3).padStart(3,"0")}`}function dr(s,e){return`{"v":1,"t":"volume","zone":${JSON.stringify(s)},"volume":${Z(e)}}`}function ur(s,e){return`{"v":1,"t":"mute","zone":${JSON.stringify(s)},"muted":${e?"true":"false"}}`}function cr(s,e){return`{"v":1,"t":"name","zone":${JSON.stringify(s)},"name":${JSON.stringify(e)}}`}function We(s,e){return`{"v":2,"t":"join","zone":${JSON.stringify(s)},"target":${JSON.stringify(e)}}`}function he(s){return`{"v":2,"t":"take","target":${JSON.stringify(s)}}`}function hr(s,e){return`{"v":2,"t":"take","target":${JSON.stringify(s)},"source":${JSON.stringify(e)}}`}function pr(s,e,t){return`{"v":2,"t":"group_save","group":${JSON.stringify(s)},"name":${JSON.stringify(e)},"zones":${JSON.stringify(t)}}`}function mr(s){return`{"v":2,"t":"group_delete","group":${JSON.stringify(s)}}`}function fr(s,e){return`{"v":2,"t":"group_volume","group":${JSON.stringify(s)},"volume":${Z(e)}}`}var Q=Object.freeze({min:-10,max:10}),fa=["bass","treble"],ga=["loudness","night","speech"];function pe(s,e={}){let t=`{"v":2,"t":"sound","zone":${JSON.stringify(s)}`;for(let r of fa){if(e[r]===void 0)continue;let a=Math.min(Q.max,Math.max(Q.min,Math.round(Number(e[r])||0)));t+=`,"${r}":${a}`}for(let r of ga)e[r]!==void 0&&(t+=`,"${r}":${e[r]?"true":"false"}`);return e.tv_upmix!==void 0&&(t+=`,"tv_upmix":${JSON.stringify(String(e.tv_upmix))}`),`${t}}`}var gr=Object.freeze(["off","ambient"]),ee=Object.freeze({min:-100,max:200}),He=(s,{min:e,max:t})=>Math.min(t,Math.max(e,Math.round(Number(s)||0)));function Ve(s,e){return`{"v":2,"t":"av_trim","zone":${JSON.stringify(s)},"av_trim_ms":${He(e,ee)}}`}var Je=Object.freeze({min:40,max:200}),Ke=Object.freeze({min:-1200,max:600}),vr=Object.freeze(["normal","inverted"]);function Ge(s){let e=He(s,Ke),t=Math.abs(e);return`${e<0?"-":""}${Math.floor(t/100)}.${String(t%100).padStart(2,"0")}`}function me(s,e={}){let t=`{"v":2,"t":"bass_management","zone":${JSON.stringify(s)}`;return e.crossover_hz!==void 0&&(t+=`,"crossover_hz":${He(e.crossover_hz,Je)}`),e.sub_level_db!==void 0&&(t+=`,"sub_level_db":${Ge(e.sub_level_db)}`),e.sub_polarity!==void 0&&(t+=`,"sub_polarity":${JSON.stringify(String(e.sub_polarity))}`),`${t}}`}function br(s,e){return`{"v":2,"t":"limit","zone":${JSON.stringify(s)},"limit":${Z(e)}}`}var C=Object.freeze(["mon","tue","wed","thu","fri","sat","sun"]),Ye=8;function _r(s,e=[]){let t=e.map(r=>{let a=C.filter(o=>(r.days??[]).includes(o));return`{"days":${JSON.stringify(a)},"start":${JSON.stringify(String(r.start))},"end":${JSON.stringify(String(r.end))},"limit":${Z(r.limit)}}`});return`{"v":2,"t":"quiet_hours","zone":${JSON.stringify(s)},"windows":[${t.join(",")}]}`}function $r(s,e){return`{"v":2,"t":"quiet_hours_enabled","zone":${JSON.stringify(s)},"enabled":${e?"true":"false"}}`}function yr(s,e,t,{stopOnStandby:r=!0,lowLatency:a=!0}={}){return`{"v":2,"t":"autoplay","input":${JSON.stringify(s)},"target":${JSON.stringify(e)},"enabled":${t?"true":"false"}${r===!1?',"stop_on_standby":false':""}${a===!1?',"low_latency":false':""}}`}var fe=600,ge=720,ve=720,va=1440,ce=(s,e)=>Math.min(e,Math.max(0,Math.round(Number(s)||0)));function Xe({alarm:s,target:e,time:t,days:r=[],source:a,volume:o,rampS:i,durationMin:u,enabled:l}){let h=C.filter(f=>r.includes(f));return`{"v":2,"t":"alarm_set","alarm":${JSON.stringify(s)},"target":${JSON.stringify(e)},"time":${JSON.stringify(String(t))},"days":${JSON.stringify(h)},"source":${JSON.stringify(a)},"volume":${Z(o)},"ramp_s":${ce(i,fe)},"duration_min":${ce(u,ge)},"enabled":${l?"true":"false"}}`}function wr(s){return`{"v":2,"t":"alarm_delete","alarm":${JSON.stringify(s)}}`}function kr(s){return`{"v":2,"t":"alarm_stop","alarm":${JSON.stringify(s)}}`}function Sr(s,e){let t=`{"v":2,"t":"alarm_snooze","alarm":${JSON.stringify(s)}`;return e==null?`${t}}`:`${t},"minutes":${Math.max(1,ce(e,va))}}`}function Qe(s,e){return`{"v":2,"t":"sleep","target":${JSON.stringify(s)},"minutes":${ce(e,ve)}}`}function xr(s,e,t,r){return`{"v":2,"t":"source_store","id":${JSON.stringify(s)},"kind":${JSON.stringify(e)},"value":${JSON.stringify(t)},"name":${JSON.stringify(r)}}`}function Ar(s){return`{"v":2,"t":"source_forget","id":${JSON.stringify(s)}}`}var be=Object.freeze(["line-in","streamer"]);function Ze(s,e,t="line-in"){return`{"v":2,"t":"input_label","input":${JSON.stringify(s)},"name":${JSON.stringify(e)},"role":${JSON.stringify(e===""?"line-in":t)}}`}function Er(s,e){return`{"v":2,"t":"speaker_name","speaker":${JSON.stringify(s)},"name":${JSON.stringify(e)}}`}function Tr(s,e){return`{"v":2,"t":"speaker_room","speaker":${JSON.stringify(s)},"room":${typeof e=="string"&&e?JSON.stringify(e):"null"}}`}function Or(s){return`{"v":2,"t":"speaker_forget","speaker":${JSON.stringify(s)}}`}function Cr(s,e){return`{"v":2,"t":"firmware_install","speaker":${JSON.stringify(s)},"image":${JSON.stringify(e)}}`}function Nr(s){return`{"v":2,"t":"firmware_cancel","speaker":${JSON.stringify(s)}}`}function Rr(){return'{"v":2,"t":"firmware_rescan"}'}function ba(s){let e=t=>Number(t)||0;return`{"freq_hz":${Math.round(e(s.freq_hz))},"gain_db":${e(s.gain_db).toFixed(2)},"q":${e(s.q).toFixed(3)}}`}function zr(s,e){return`{"v":2,"t":"room_eq","zone":${JSON.stringify(s)},"filters":[${e.map(ba).join(",")}],"enabled":true}`}function _e(s,e){return`{"v":2,"t":"room_eq","zone":${JSON.stringify(s)},"enabled":${e?"true":"false"}}`}function Mr(s){return`{"v":2,"t":"room_eq_undo","zone":${JSON.stringify(s)}}`}function Ir(s){return`{"v":2,"t":"measure_sweep","zone":${JSON.stringify(s)}}`}var nr=2097152;function _a(s){return/^([a-z][a-z_-]*): /.exec(String(s??""))?.[1]??""}function et(s,e,t=""){let r=5381;for(let a of String(t))r=(Math.imul(r,33)^a.codePointAt(0))>>>0;return`${s}api/artwork?group=${encodeURIComponent(e)}${t?`#${r.toString(36)}`:""}`}function ue(s){return!!s&&(s.type==="opaqueredirect"||s.status===401)}var Be="Signed out";async function lr(s){let e="";try{e=(await s.text()).trim()}catch{e=""}try{let t=JSON.parse(e);if(t&&typeof t.detail=="string"&&t.detail){let r=typeof t.field=="string"&&t.field?{field:t.field}:{};return{refusal:t.detail,...r}}}catch{}return{refusal:e||`the server answered ${s.status}`}}var $a={set:(s,e)=>globalThis.setTimeout(s,e),clear:s=>globalThis.clearTimeout(s)};function Lr({fetch:s=globalThis.fetch.bind(globalThis),base:e="../",timers:t=$a}={}){async function r(){let l=await s(`${e}api/state`,{headers:{Accept:"application/json"},cache:"no-store",redirect:"manual"});if(ue(l))throw Object.assign(new Error(Be),{signedOut:!0});if(!l.ok)throw new Error(`the server answered ${l.status}`);return l.json()}async function a(l){let h;try{h=await s(`${e}api/command`,{method:"POST",headers:{"Content-Type":"application/json"},body:l,redirect:"manual"})}catch{return{ok:!1,refusal:"the server could not be reached"}}if(ue(h))return{ok:!1,refusal:Be,signedOut:!0};if(!h.ok)return{ok:!1,...await lr(h)};try{return{ok:!0,state:await h.json()}}catch{return{ok:!0,state:null}}}function o({onState:l,onStatus:h=()=>{}}){let f=!1,d=null,m=null,p=null,g=()=>{p!==null&&t.clear(p),p=null},b=()=>{g(),p=t.set(()=>d?.abort(),4e4)},S=$=>{let w=$.split(`
`).filter(I=>I.startsWith("data:")).map(I=>I.slice(5).replace(/^ /,"")).join(`
`);if(!w)return;let x;try{x=JSON.parse(w)}catch{return}h("live"),l(x)};async function O(){d=new AbortController,b();let $=!1;try{let w=await s(`${e}api/events`,{headers:{Accept:"text/event-stream"},cache:"no-store",redirect:"manual",signal:d.signal});if($=ue(w),!w.ok||!w.body)throw new Error(`the server answered ${w.status}`);let x=w.body.getReader();d.signal.addEventListener("abort",()=>x.cancel().catch(()=>{}));let I=new TextDecoder,X="";for(;;){let{done:pa,value:ma}=await x.read();if(pa||f||d.signal.aborted)break;b(),X+=I.decode(ma,{stream:!0}).replace(/\r\n?/g,`
`);let qe;for(;(qe=X.indexOf(`

`))!==-1;)S(X.slice(0,qe)),X=X.slice(qe+2)}}catch{}g(),!f&&(h($?"signed-out":"lost"),m=t.set(()=>{m=null,O()},1e3))}return O(),()=>{f=!0,g(),m!==null&&t.clear(m),d?.abort()}}async function i(l,h,f={}){if(h.byteLength>nr)return{ok:!1,refusal:`the recording is ${h.byteLength} bytes, over the ${nr} the server takes`};let d=`zone=${encodeURIComponent(l)}`;Number.isFinite(f.sweepMs)&&(d+=`&sweep_ms=${Math.round(f.sweepMs)}`),Number.isFinite(f.fadeInMs)&&(d+=`&fade_in_ms=${Math.round(f.fadeInMs)}`);let m;try{m=await s(`${e}api/room-fit?${d}`,{method:"POST",headers:{"Content-Type":"audio/wav"},body:h,cache:"no-store",redirect:"manual"})}catch{return{ok:!1,refusal:"the server could not be reached"}}if(ue(m))return{ok:!1,refusal:Be,signedOut:!0};if(!m.ok){let p=await lr(m),g=_a(p.refusal);return{ok:!1,...p,...g?{name:g}:{}}}try{let p=await m.json();if(!p||p.t!=="room_fit"||!Array.isArray(p.filters))throw new Error("not a fit");let g=b=>typeof b=="number"&&Number.isFinite(b)?b:null;return{ok:!0,fit:{filters:p.filters.filter(b=>b&&typeof b=="object").map(({freq_hz:b,gain_db:S,q:O})=>({freq_hz:b,gain_db:S,q:O})),rmsBeforeDb:g(p.rms_before_db),rmsAfterDb:g(p.rms_after_db)}}}catch{return{ok:!1,refusal:"the server's answer was not a fit this page can read"}}}return{state:r,command:a,events:o,artwork:(l,h)=>et(e,l,h),roomFit:i}}var $e=globalThis,ye=$e.ShadowRoot&&($e.ShadyCSS===void 0||$e.ShadyCSS.nativeShadow)&&"adoptedStyleSheets"in Document.prototype&&"replace"in CSSStyleSheet.prototype,tt=Symbol(),Pr=new WeakMap,te=class{constructor(e,t,r){if(this._$cssResult$=!0,r!==tt)throw Error("CSSResult is not constructable. Use `unsafeCSS` or `css` instead.");this.cssText=e,this.t=t}get styleSheet(){let e=this.o,t=this.t;if(ye&&e===void 0){let r=t!==void 0&&t.length===1;r&&(e=Pr.get(t)),e===void 0&&((this.o=e=new CSSStyleSheet).replaceSync(this.cssText),r&&Pr.set(t,e))}return e}toString(){return this.cssText}},Ur=s=>new te(typeof s=="string"?s:s+"",void 0,tt),_=(s,...e)=>{let t=s.length===1?s[0]:e.reduce((r,a,o)=>r+(i=>{if(i._$cssResult$===!0)return i.cssText;if(typeof i=="number")return i;throw Error("Value passed to 'css' function must be a 'css' function result: "+i+". Use 'unsafeCSS' to pass non-literal values, but take care to ensure page security.")})(a)+s[o+1],s[0]);return new te(t,s,tt)},Fr=(s,e)=>{if(ye)s.adoptedStyleSheets=e.map(t=>t instanceof CSSStyleSheet?t:t.styleSheet);else for(let t of e){let r=document.createElement("style"),a=$e.litNonce;a!==void 0&&r.setAttribute("nonce",a),r.textContent=t.cssText,s.appendChild(r)}},rt=ye?s=>s:s=>s instanceof CSSStyleSheet?(e=>{let t="";for(let r of e.cssRules)t+=r.cssText;return Ur(t)})(s):s;var{is:ya,defineProperty:wa,getOwnPropertyDescriptor:ka,getOwnPropertyNames:Sa,getOwnPropertySymbols:xa,getPrototypeOf:Aa}=Object,we=globalThis,Dr=we.trustedTypes,Ea=Dr?Dr.emptyScript:"",Ta=we.reactiveElementPolyfillSupport,re=(s,e)=>s,st={toAttribute(s,e){switch(e){case Boolean:s=s?Ea:null;break;case Object:case Array:s=s==null?s:JSON.stringify(s)}return s},fromAttribute(s,e){let t=s;switch(e){case Boolean:t=s!==null;break;case Number:t=s===null?null:Number(s);break;case Object:case Array:try{t=JSON.parse(s)}catch{t=null}}return t}},qr=(s,e)=>!ya(s,e),jr={attribute:!0,type:String,converter:st,reflect:!1,useDefault:!1,hasChanged:qr};Symbol.metadata??=Symbol("metadata"),we.litPropertyMetadata??=new WeakMap;var R=class extends HTMLElement{static addInitializer(e){this._$Ei(),(this.l??=[]).push(e)}static get observedAttributes(){return this.finalize(),this._$Eh&&[...this._$Eh.keys()]}static createProperty(e,t=jr){if(t.state&&(t.attribute=!1),this._$Ei(),this.prototype.hasOwnProperty(e)&&((t=Object.create(t)).wrapped=!0),this.elementProperties.set(e,t),!t.noAccessor){let r=Symbol(),a=this.getPropertyDescriptor(e,r,t);a!==void 0&&wa(this.prototype,e,a)}}static getPropertyDescriptor(e,t,r){let{get:a,set:o}=ka(this.prototype,e)??{get(){return this[t]},set(i){this[t]=i}};return{get:a,set(i){let u=a?.call(this);o?.call(this,i),this.requestUpdate(e,u,r)},configurable:!0,enumerable:!0}}static getPropertyOptions(e){return this.elementProperties.get(e)??jr}static _$Ei(){if(this.hasOwnProperty(re("elementProperties")))return;let e=Aa(this);e.finalize(),e.l!==void 0&&(this.l=[...e.l]),this.elementProperties=new Map(e.elementProperties)}static finalize(){if(this.hasOwnProperty(re("finalized")))return;if(this.finalized=!0,this._$Ei(),this.hasOwnProperty(re("properties"))){let t=this.properties,r=[...Sa(t),...xa(t)];for(let a of r)this.createProperty(a,t[a])}let e=this[Symbol.metadata];if(e!==null){let t=litPropertyMetadata.get(e);if(t!==void 0)for(let[r,a]of t)this.elementProperties.set(r,a)}this._$Eh=new Map;for(let[t,r]of this.elementProperties){let a=this._$Eu(t,r);a!==void 0&&this._$Eh.set(a,t)}this.elementStyles=this.finalizeStyles(this.styles)}static finalizeStyles(e){let t=[];if(Array.isArray(e)){let r=new Set(e.flat(1/0).reverse());for(let a of r)t.unshift(rt(a))}else e!==void 0&&t.push(rt(e));return t}static _$Eu(e,t){let r=t.attribute;return r===!1?void 0:typeof r=="string"?r:typeof e=="string"?e.toLowerCase():void 0}constructor(){super(),this._$Ep=void 0,this.isUpdatePending=!1,this.hasUpdated=!1,this._$Em=null,this._$Ev()}_$Ev(){this._$ES=new Promise(e=>this.enableUpdating=e),this._$AL=new Map,this._$E_(),this.requestUpdate(),this.constructor.l?.forEach(e=>e(this))}addController(e){(this._$EO??=new Set).add(e),this.renderRoot!==void 0&&this.isConnected&&e.hostConnected?.()}removeController(e){this._$EO?.delete(e)}_$E_(){let e=new Map,t=this.constructor.elementProperties;for(let r of t.keys())this.hasOwnProperty(r)&&(e.set(r,this[r]),delete this[r]);e.size>0&&(this._$Ep=e)}createRenderRoot(){let e=this.shadowRoot??this.attachShadow(this.constructor.shadowRootOptions);return Fr(e,this.constructor.elementStyles),e}connectedCallback(){this.renderRoot??=this.createRenderRoot(),this.enableUpdating(!0),this._$EO?.forEach(e=>e.hostConnected?.())}enableUpdating(e){}disconnectedCallback(){this._$EO?.forEach(e=>e.hostDisconnected?.())}attributeChangedCallback(e,t,r){this._$AK(e,r)}_$ET(e,t){let r=this.constructor.elementProperties.get(e),a=this.constructor._$Eu(e,r);if(a!==void 0&&r.reflect===!0){let o=(r.converter?.toAttribute!==void 0?r.converter:st).toAttribute(t,r.type);this._$Em=e,o==null?this.removeAttribute(a):this.setAttribute(a,o),this._$Em=null}}_$AK(e,t){let r=this.constructor,a=r._$Eh.get(e);if(a!==void 0&&this._$Em!==a){let o=r.getPropertyOptions(a),i=typeof o.converter=="function"?{fromAttribute:o.converter}:o.converter?.fromAttribute!==void 0?o.converter:st;this._$Em=a;let u=i.fromAttribute(t,o.type);this[a]=u??this._$Ej?.get(a)??u,this._$Em=null}}requestUpdate(e,t,r,a=!1,o){if(e!==void 0){let i=this.constructor;if(a===!1&&(o=this[e]),r??=i.getPropertyOptions(e),!((r.hasChanged??qr)(o,t)||r.useDefault&&r.reflect&&o===this._$Ej?.get(e)&&!this.hasAttribute(i._$Eu(e,r))))return;this.C(e,t,r)}this.isUpdatePending===!1&&(this._$ES=this._$EP())}C(e,t,{useDefault:r,reflect:a,wrapped:o},i){r&&!(this._$Ej??=new Map).has(e)&&(this._$Ej.set(e,i??t??this[e]),o!==!0||i!==void 0)||(this._$AL.has(e)||(this.hasUpdated||r||(t=void 0),this._$AL.set(e,t)),a===!0&&this._$Em!==e&&(this._$Eq??=new Set).add(e))}async _$EP(){this.isUpdatePending=!0;try{await this._$ES}catch(t){Promise.reject(t)}let e=this.scheduleUpdate();return e!=null&&await e,!this.isUpdatePending}scheduleUpdate(){return this.performUpdate()}performUpdate(){if(!this.isUpdatePending)return;if(!this.hasUpdated){if(this.renderRoot??=this.createRenderRoot(),this._$Ep){for(let[a,o]of this._$Ep)this[a]=o;this._$Ep=void 0}let r=this.constructor.elementProperties;if(r.size>0)for(let[a,o]of r){let{wrapped:i}=o,u=this[a];i!==!0||this._$AL.has(a)||u===void 0||this.C(a,void 0,o,u)}}let e=!1,t=this._$AL;try{e=this.shouldUpdate(t),e?(this.willUpdate(t),this._$EO?.forEach(r=>r.hostUpdate?.()),this.update(t)):this._$EM()}catch(r){throw e=!1,this._$EM(),r}e&&this._$AE(t)}willUpdate(e){}_$AE(e){this._$EO?.forEach(t=>t.hostUpdated?.()),this.hasUpdated||(this.hasUpdated=!0,this.firstUpdated(e)),this.updated(e)}_$EM(){this._$AL=new Map,this.isUpdatePending=!1}get updateComplete(){return this.getUpdateComplete()}getUpdateComplete(){return this._$ES}shouldUpdate(e){return!0}update(e){this._$Eq&&=this._$Eq.forEach(t=>this._$ET(t,this[t])),this._$EM()}updated(e){}firstUpdated(e){}};R.elementStyles=[],R.shadowRootOptions={mode:"open"},R[re("elementProperties")]=new Map,R[re("finalized")]=new Map,Ta?.({ReactiveElement:R}),(we.reactiveElementVersions??=[]).push("2.1.2");var ot=globalThis,Br=s=>s,ke=ot.trustedTypes,Wr=ke?ke.createPolicy("lit-html",{createHTML:s=>s}):void 0,it="$lit$",z=`lit$${Math.random().toFixed(9).slice(2)}$`,nt="?"+z,Oa=`<${nt}>`,F=document,ae=()=>F.createComment(""),oe=s=>s===null||typeof s!="object"&&typeof s!="function",lt=Array.isArray,Yr=s=>lt(s)||typeof s?.[Symbol.iterator]=="function",at=`[ 	
\f\r]`,se=/<(?:(!--|\/[^a-zA-Z])|(\/?[a-zA-Z][^>\s]*)|(\/?$))/g,Hr=/-->/g,Vr=/>/g,P=RegExp(`>|${at}(?:([^\\s"'>=/]+)(${at}*=${at}*(?:[^ 	
\f\r"'\`<>=]|("|')|))|$)`,"g"),Jr=/'/g,Kr=/"/g,Xr=/^(?:script|style|textarea|title)$/i,dt=s=>(e,...t)=>({_$litType$:s,strings:e,values:t}),n=dt(1),Zo=dt(2),ei=dt(3),M=Symbol.for("lit-noChange"),c=Symbol.for("lit-nothing"),Gr=new WeakMap,U=F.createTreeWalker(F,129);function Qr(s,e){if(!lt(s)||!s.hasOwnProperty("raw"))throw Error("invalid template strings array");return Wr!==void 0?Wr.createHTML(e):e}var Zr=(s,e)=>{let t=s.length-1,r=[],a,o=e===2?"<svg>":e===3?"<math>":"",i=se;for(let u=0;u<t;u++){let l=s[u],h,f,d=-1,m=0;for(;m<l.length&&(i.lastIndex=m,f=i.exec(l),f!==null);)m=i.lastIndex,i===se?f[1]==="!--"?i=Hr:f[1]!==void 0?i=Vr:f[2]!==void 0?(Xr.test(f[2])&&(a=RegExp("</"+f[2],"g")),i=P):f[3]!==void 0&&(i=P):i===P?f[0]===">"?(i=a??se,d=-1):f[1]===void 0?d=-2:(d=i.lastIndex-f[2].length,h=f[1],i=f[3]===void 0?P:f[3]==='"'?Kr:Jr):i===Kr||i===Jr?i=P:i===Hr||i===Vr?i=se:(i=P,a=void 0);let p=i===P&&s[u+1].startsWith("/>")?" ":"";o+=i===se?l+Oa:d>=0?(r.push(h),l.slice(0,d)+it+l.slice(d)+z+p):l+z+(d===-2?u:p)}return[Qr(s,o+(s[t]||"<?>")+(e===2?"</svg>":e===3?"</math>":"")),r]},ie=class s{constructor({strings:e,_$litType$:t},r){let a;this.parts=[];let o=0,i=0,u=e.length-1,l=this.parts,[h,f]=Zr(e,t);if(this.el=s.createElement(h,r),U.currentNode=this.el.content,t===2||t===3){let d=this.el.content.firstChild;d.replaceWith(...d.childNodes)}for(;(a=U.nextNode())!==null&&l.length<u;){if(a.nodeType===1){if(a.hasAttributes())for(let d of a.getAttributeNames())if(d.endsWith(it)){let m=f[i++],p=a.getAttribute(d).split(z),g=/([.?@])?(.*)/.exec(m);l.push({type:1,index:o,name:g[2],strings:p,ctor:g[1]==="."?xe:g[1]==="?"?Ae:g[1]==="@"?Ee:j}),a.removeAttribute(d)}else d.startsWith(z)&&(l.push({type:6,index:o}),a.removeAttribute(d));if(Xr.test(a.tagName)){let d=a.textContent.split(z),m=d.length-1;if(m>0){a.textContent=ke?ke.emptyScript:"";for(let p=0;p<m;p++)a.append(d[p],ae()),U.nextNode(),l.push({type:2,index:++o});a.append(d[m],ae())}}}else if(a.nodeType===8)if(a.data===nt)l.push({type:2,index:o});else{let d=-1;for(;(d=a.data.indexOf(z,d+1))!==-1;)l.push({type:7,index:o}),d+=z.length-1}o++}}static createElement(e,t){let r=F.createElement("template");return r.innerHTML=e,r}};function D(s,e,t=s,r){if(e===M)return e;let a=r!==void 0?t._$Co?.[r]:t._$Cl,o=oe(e)?void 0:e._$litDirective$;return a?.constructor!==o&&(a?._$AO?.(!1),o===void 0?a=void 0:(a=new o(s),a._$AT(s,t,r)),r!==void 0?(t._$Co??=[])[r]=a:t._$Cl=a),a!==void 0&&(e=D(s,a._$AS(s,e.values),a,r)),e}var Se=class{constructor(e,t){this._$AV=[],this._$AN=void 0,this._$AD=e,this._$AM=t}get parentNode(){return this._$AM.parentNode}get _$AU(){return this._$AM._$AU}u(e){let{el:{content:t},parts:r}=this._$AD,a=(e?.creationScope??F).importNode(t,!0);U.currentNode=a;let o=U.nextNode(),i=0,u=0,l=r[0];for(;l!==void 0;){if(i===l.index){let h;l.type===2?h=new V(o,o.nextSibling,this,e):l.type===1?h=new l.ctor(o,l.name,l.strings,this,e):l.type===6&&(h=new Te(o,this,e)),this._$AV.push(h),l=r[++u]}i!==l?.index&&(o=U.nextNode(),i++)}return U.currentNode=F,a}p(e){let t=0;for(let r of this._$AV)r!==void 0&&(r.strings!==void 0?(r._$AI(e,r,t),t+=r.strings.length-2):r._$AI(e[t])),t++}},V=class s{get _$AU(){return this._$AM?._$AU??this._$Cv}constructor(e,t,r,a){this.type=2,this._$AH=c,this._$AN=void 0,this._$AA=e,this._$AB=t,this._$AM=r,this.options=a,this._$Cv=a?.isConnected??!0}get parentNode(){let e=this._$AA.parentNode,t=this._$AM;return t!==void 0&&e?.nodeType===11&&(e=t.parentNode),e}get startNode(){return this._$AA}get endNode(){return this._$AB}_$AI(e,t=this){e=D(this,e,t),oe(e)?e===c||e==null||e===""?(this._$AH!==c&&this._$AR(),this._$AH=c):e!==this._$AH&&e!==M&&this._(e):e._$litType$!==void 0?this.$(e):e.nodeType!==void 0?this.T(e):Yr(e)?this.k(e):this._(e)}O(e){return this._$AA.parentNode.insertBefore(e,this._$AB)}T(e){this._$AH!==e&&(this._$AR(),this._$AH=this.O(e))}_(e){this._$AH!==c&&oe(this._$AH)?this._$AA.nextSibling.data=e:this.T(F.createTextNode(e)),this._$AH=e}$(e){let{values:t,_$litType$:r}=e,a=typeof r=="number"?this._$AC(e):(r.el===void 0&&(r.el=ie.createElement(Qr(r.h,r.h[0]),this.options)),r);if(this._$AH?._$AD===a)this._$AH.p(t);else{let o=new Se(a,this),i=o.u(this.options);o.p(t),this.T(i),this._$AH=o}}_$AC(e){let t=Gr.get(e.strings);return t===void 0&&Gr.set(e.strings,t=new ie(e)),t}k(e){lt(this._$AH)||(this._$AH=[],this._$AR());let t=this._$AH,r,a=0;for(let o of e)a===t.length?t.push(r=new s(this.O(ae()),this.O(ae()),this,this.options)):r=t[a],r._$AI(o),a++;a<t.length&&(this._$AR(r&&r._$AB.nextSibling,a),t.length=a)}_$AR(e=this._$AA.nextSibling,t){for(this._$AP?.(!1,!0,t);e!==this._$AB;){let r=Br(e).nextSibling;Br(e).remove(),e=r}}setConnected(e){this._$AM===void 0&&(this._$Cv=e,this._$AP?.(e))}},j=class{get tagName(){return this.element.tagName}get _$AU(){return this._$AM._$AU}constructor(e,t,r,a,o){this.type=1,this._$AH=c,this._$AN=void 0,this.element=e,this.name=t,this._$AM=a,this.options=o,r.length>2||r[0]!==""||r[1]!==""?(this._$AH=Array(r.length-1).fill(new String),this.strings=r):this._$AH=c}_$AI(e,t=this,r,a){let o=this.strings,i=!1;if(o===void 0)e=D(this,e,t,0),i=!oe(e)||e!==this._$AH&&e!==M,i&&(this._$AH=e);else{let u=e,l,h;for(e=o[0],l=0;l<o.length-1;l++)h=D(this,u[r+l],t,l),h===M&&(h=this._$AH[l]),i||=!oe(h)||h!==this._$AH[l],h===c?e=c:e!==c&&(e+=(h??"")+o[l+1]),this._$AH[l]=h}i&&!a&&this.j(e)}j(e){e===c?this.element.removeAttribute(this.name):this.element.setAttribute(this.name,e??"")}},xe=class extends j{constructor(){super(...arguments),this.type=3}j(e){this.element[this.name]=e===c?void 0:e}},Ae=class extends j{constructor(){super(...arguments),this.type=4}j(e){this.element.toggleAttribute(this.name,!!e&&e!==c)}},Ee=class extends j{constructor(e,t,r,a,o){super(e,t,r,a,o),this.type=5}_$AI(e,t=this){if((e=D(this,e,t,0)??c)===M)return;let r=this._$AH,a=e===c&&r!==c||e.capture!==r.capture||e.once!==r.once||e.passive!==r.passive,o=e!==c&&(r===c||a);a&&this.element.removeEventListener(this.name,this,r),o&&this.element.addEventListener(this.name,this,e),this._$AH=e}handleEvent(e){typeof this._$AH=="function"?this._$AH.call(this.options?.host??this.element,e):this._$AH.handleEvent(e)}},Te=class{constructor(e,t,r){this.element=e,this.type=6,this._$AN=void 0,this._$AM=t,this.options=r}get _$AU(){return this._$AM._$AU}_$AI(e){D(this,e)}},es={M:it,P:z,A:nt,C:1,L:Zr,R:Se,D:Yr,V:D,I:V,H:j,N:Ae,U:Ee,B:xe,F:Te},Ca=ot.litHtmlPolyfillSupport;Ca?.(ie,V),(ot.litHtmlVersions??=[]).push("3.3.3");var ts=(s,e,t)=>{let r=t?.renderBefore??e,a=r._$litPart$;if(a===void 0){let o=t?.renderBefore??null;r._$litPart$=a=new V(e.insertBefore(ae(),o),o,void 0,t??{})}return a._$AI(s),a};var ut=globalThis,v=class extends R{constructor(){super(...arguments),this.renderOptions={host:this},this._$Do=void 0}createRenderRoot(){let e=super.createRenderRoot();return this.renderOptions.renderBefore??=e.firstChild,e}update(e){let t=this.render();this.hasUpdated||(this.renderOptions.isConnected=this.isConnected),super.update(e),this._$Do=ts(t,this.renderRoot,this.renderOptions)}connectedCallback(){super.connectedCallback(),this._$Do?.setConnected(!0)}disconnectedCallback(){super.disconnectedCallback(),this._$Do?.setConnected(!1)}render(){return M}};v._$litElement$=!0,v.finalized=!0,ut.litElementHydrateSupport?.({LitElement:v});var Na=ut.litElementPolyfillSupport;Na?.({LitElement:v});(ut.litElementVersions??=[]).push("4.2.2");function Ra(s,e,t){let r=s.elementFromPoint?.(e,t)??null;for(;r?.shadowRoot?.elementFromPoint;){let a=r.shadowRoot.elementFromPoint(e,t);if(!a||a===r)break;r=a}return r}function za(s){for(let e=s;e;e=e.assignedSlot??e.parentNode??e.host){let t=e.dataset?.drop;if(t==="alone")return{kind:t};if((t==="room"||t==="group")&&e.dataset.dropId)return{kind:t,id:e.dataset.dropId}}return null}var rs=(s,e,t)=>za(Ra(s,e,t));function ss({root:s=document,onStart:e=()=>{},onOver:t=()=>{},onEnd:r=()=>{}}={}){let a=null,o=()=>{let{handle:d,pointerId:m}=a;d.removeEventListener("pointermove",i),d.removeEventListener("pointerup",u),d.removeEventListener("pointercancel",l),d.removeEventListener("lostpointercapture",l),s.removeEventListener("keydown",h,!0);try{d.releasePointerCapture?.(m)}catch{}a=null};function i(d){if(!(!a||d.pointerId!==a.pointerId)){if(!a.moving){if(Math.hypot(d.clientX-a.x,d.clientY-a.y)<8)return;a.moving=!0,e(a.room)}d.preventDefault(),t(rs(s,d.clientX,d.clientY))}}function u(d){if(!a||d.pointerId!==a.pointerId)return;let{room:m,moving:p}=a;if(o(),!p)return;let g=b=>{b.stopPropagation(),b.preventDefault()};s.addEventListener("click",g,!0),setTimeout(()=>s.removeEventListener("click",g,!0),0),r(m,rs(s,d.clientX,d.clientY))}function l(d){if(!a||d&&d.pointerId!==void 0&&d.pointerId!==a.pointerId)return;let{room:m,moving:p}=a;o(),p&&r(m,null)}function h(d){d.key==="Escape"&&l()}function f(d){if(a||d.isPrimary===!1||d.button>0)return;let m=d.composedPath().find(p=>p.dataset?.dragRoom);if(m){a={handle:m,room:m.dataset.dragRoom,pointerId:d.pointerId,x:d.clientX,y:d.clientY,moving:!1};try{m.setPointerCapture?.(d.pointerId)}catch{}m.addEventListener("pointermove",i),m.addEventListener("pointerup",u),m.addEventListener("pointercancel",l),m.addEventListener("lostpointercapture",l),s.addEventListener("keydown",h,!0)}}return{begin:f,cancel:()=>l(),active:()=>!!a?.moving}}var Oe=[],os=s=>String(s).split("/").filter(Boolean);function k(s){let{id:e,path:t,title:r,render:a}=s??{};if(typeof e!="string"||!e||e==="home")throw new Error("a screen has an id, and it is not 'home'");if(typeof r!="function"||typeof a!="function")throw new Error(`the screen '${e}' has a title and a render`);let o=os(t);if(o.length===0)throw new Error(`the screen '${e}' has a path`);let i=u=>u.map(l=>l.startsWith(":")?":":l).join("/");for(let u of Oe){if(u.id===e)throw new Error(`the screen '${e}' is registered twice`);if(i(u.segments)===i(o))throw new Error(`the screens '${u.id}' and '${e}' have the same path`)}Oe.push({id:e,segments:o,title:r,render:a})}function ct(s){return Oe.find(e=>e.id===s)??null}var Ne="#/",Ce=Object.freeze({screen:"home",params:Object.freeze({}),address:Ne});function A(s,e={}){let t=ct(s);if(!t)throw new Error(`there is no screen '${s}'`);return`#/${t.segments.map(a=>{if(!a.startsWith(":"))return a;let o=e[a.slice(1)];if(typeof o!="string"||!o)throw new Error(`the screen '${s}' needs '${a.slice(1)}'`);return encodeURIComponent(o)}).join("/")}`}function as(s){let e;try{e=os(String(s??"").replace(/^#/,"")).map(t=>decodeURIComponent(t))}catch{return Ce}for(let t of Oe){if(t.segments.length!==e.length)continue;let r={};if(t.segments.every((o,i)=>o.startsWith(":")?(r[o.slice(1)]=e[i],!0):o===e[i]))return{screen:t.id,params:r,address:A(t.id,r)}}return Ce}function is(s=globalThis){let e=new Set,t=()=>as(s.location?.hash??""),r=()=>{let a=t();for(let o of[...e])o(a)};return{route:t,open(a){let o=as(a);o.address!==t().address&&(s.history.pushState({chorus:!0},"",o.address),r())},back(){if(t().screen!=="home"){if(s.history.state?.chorus===!0){s.history.back();return}s.history.replaceState(null,"",Ne),r()}},watch(a){let o=i=>a(i);return e.size===0&&(s.addEventListener?.("popstate",r),s.addEventListener?.("hashchange",r)),e.add(o),o(t()),()=>{e.delete(o),e.size===0&&(s.removeEventListener?.("popstate",r),s.removeEventListener?.("hashchange",r))}}}}var Ma=(s,e)=>et("../",s,e),y=s=>typeof s=="string"&&s?s:null,Ia=["playing","paused","buffering"];function ns(s,e=Ma){let t=s&&Array.isArray(s.groups)?s.groups:[],r=new Map;for(let a of t){if(!a||typeof a!="object"||typeof a.id!="string"||!a.id)continue;let o=a.now_playing&&typeof a.now_playing=="object"?a.now_playing:null,i=o?y(o.art_url):null;r.set(a.id,{source:y(a.source),nowPlaying:o&&{title:y(o.title),artist:y(o.artist),album:y(o.album),state:Ia.includes(o.state)?o.state:null,via:y(o.via),artwork:i?e(a.id,i):null}})}return r}var pt={source:null,nowPlaying:null};function ls(s){let e=s&&Array.isArray(s.inputs)?s.inputs:[],t=new Map((s&&Array.isArray(s.input_labels)?s.input_labels:[]).filter(r=>r&&typeof r.input=="string"&&typeof r.name=="string"&&r.name).map(r=>[r.input,r.name]));return e.filter(r=>typeof r=="string"&&r).map(r=>({id:r,source:`line-in:${r}`,label:t.get(r)??r}))}function ft(s){let e=new Set(ls(s).map(a=>a.id)),t=new Map((s&&Array.isArray(s.input_labels)?s.input_labels:[]).filter(a=>a&&y(a.input)&&y(a.name)).map(a=>[a.input,a])),r=new Map(ds(s).map(({input:a,kind:o})=>[a,o]));return[...new Set([...e,...t.keys()])].sort().map(a=>({id:a,name:t.get(a)?.name??null,role:y(t.get(a)?.role),offered:e.has(a),kind:r.get(a)??null}))}function La(s){let e=s&&s.sound&&typeof s.sound=="object"?s.sound:{},t=a=>Number.isInteger(a)?a:null,r=a=>typeof a=="boolean"?a:null;return{bass:t(e.bass),treble:t(e.treble),loudness:r(e.loudness),night:r(e.night),speech:r(e.speech)}}function Pa(s){let e=s&&typeof s=="object"?s:{},t=r=>typeof r=="string"&&/^\d\d:\d\d$/.test(r)?r:null;return{limit:q(e.limit),effectiveLimit:q(e.effective_limit),quietEnabled:typeof e.quiet_enabled=="boolean"?e.quiet_enabled:null,windows:(Array.isArray(e.quiet)?e.quiet:[]).filter(r=>r&&typeof r=="object").map(r=>({days:(Array.isArray(r.days)?r.days:[]).filter(a=>typeof a=="string"),start:t(r.start),end:t(r.end),limit:q(r.limit),active:r.active===!0}))}}var Ua=["optical","hdmi_arc"];function ds(s){return(s&&Array.isArray(s.input_kinds)?s.input_kinds:[]).filter(t=>t&&typeof t.input=="string"&&t.input&&typeof t.kind=="string").filter(t=>typeof t.tv=="boolean"?t.tv:Ua.includes(t.kind)).map(t=>({input:t.input,kind:t.kind}))}function Fa(s){let e=s&&s.room_eq&&typeof s.room_eq=="object"?s.room_eq:{},t=r=>typeof r=="number"&&Number.isFinite(r);return{enabled:typeof e.enabled=="boolean"?e.enabled:null,filters:(Array.isArray(e.filters)?e.filters:[]).filter(r=>r&&t(r.freq_hz)&&t(r.gain_db)&&t(r.q)).map(({freq_hz:r,gain_db:a,q:o})=>({freq_hz:r,gain_db:a,q:o})),undo:e.undo===!0}}function gt(s){let e=s&&s.measurement&&typeof s.measurement=="object"?s.measurement:null;if(!e||typeof e.id!="number"||typeof e.zone!="string"||typeof e.state!="string")return null;let t=r=>typeof r=="number"&&Number.isFinite(r)&&r>=0?r:null;return{id:e.id,zone:e.zone,state:e.state,leadMs:t(e.lead_ms),sweepMs:t(e.sweep_ms),tailMs:t(e.tail_ms),reason:typeof e.reason=="string"?e.reason:""}}var us=["SL","SR","BL","BR"],Da=["FC","LFE",...us];function ja(s,e=[],t=[]){let r=s&&typeof s=="object"?s:{},a=p=>Number.isInteger(p)?p:null,o=p=>typeof p=="string"&&p?p:null,i=(Array.isArray(r.bond)?r.bond:[]).map(p=>p?.role),u=(Array.isArray(r.endpoints)?r.endpoints:[]).filter(p=>typeof p=="string"&&p),l=p=>u.some(g=>p.startsWith(`${g}/`)),h=p=>t.some(g=>g.input===p&&g.target===r.id),f=e.filter(({input:p})=>l(p)||h(p)),d=r.bass_management&&typeof r.bass_management=="object"?r.bass_management:{},m=i.some(p=>Da.includes(p));return{offered:f.length>0||m,avTrimMs:a(r.av_trim_ms),tvUpmix:o(r.sound&&typeof r.sound=="object"?r.sound.tv_upmix:null),tvInputs:f,set:m,surrounds:i.some(p=>us.includes(p)),bass:{crossoverHz:a(d.crossover_hz),subLevel:typeof d.sub_level_db=="number"&&Number.isFinite(d.sub_level_db)?Math.round(d.sub_level_db*100):null,subPolarity:o(d.sub_polarity),active:d.active===!0}}}function Re(s){return(s&&Array.isArray(s.autoplay)?s.autoplay:[]).filter(t=>t&&typeof t.input=="string"&&t.input&&typeof t.target=="string").map(t=>({input:t.input,target:t.target,enabled:t.enabled===!0,stopOnStandby:t.stop_on_standby!==!1,lowLatency:t.low_latency!==!1}))}function vt(s){let e=s&&Array.isArray(s.alarms)?s.alarms:[],t=r=>Number.isInteger(r)&&r>=0?r:0;return e.filter(r=>r&&typeof r.alarm=="string"&&r.alarm&&typeof r.target=="string").map(r=>({id:r.alarm,target:r.target,time:typeof r.time=="string"?r.time:"",days:(Array.isArray(r.days)?r.days:[]).filter(a=>typeof a=="string"),source:typeof r.source=="string"?r.source:"",volume:q(r.volume)??0,rampS:t(r.ramp_s),durationMin:t(r.duration_min),enabled:r.enabled===!0,ringing:r.ringing===!0,snoozedS:Number.isInteger(r.snoozed_s)&&r.snoozed_s>=0?r.snoozed_s:null}))}function cs(s){return(s&&Array.isArray(s.sleep)?s.sleep:[]).filter(t=>t&&typeof t.target=="string"&&t.target).map(t=>({target:t.target,minutes:Number.isInteger(t.minutes)?t.minutes:null,remainingS:Number.isInteger(t.remaining_s)&&t.remaining_s>=0?t.remaining_s:null}))}function hs(s){return(s&&Array.isArray(s.stored_sources)?s.stored_sources:[]).filter(t=>t&&typeof t.id=="string"&&t.id&&typeof t.kind=="string").map(t=>({id:t.id,kind:t.kind,value:typeof t.value=="string"?t.value:"",name:typeof t.name=="string"&&t.name?t.name:t.id}))}function ps(s){return!s||!Array.isArray(s.chimes)?null:s.chimes.filter(e=>typeof e=="string"&&e)}function ms(s){let e=s&&s.soloist&&typeof s.soloist=="object"?s.soloist:null;return e?(Array.isArray(e.receivers)?e.receivers:[]).filter(t=>t&&t.state==="running"&&typeof t.target=="string"&&t.target).map(t=>t.target):null}function bt(s){return(s&&Array.isArray(s.speakers)?s.speakers:[]).filter(t=>t&&typeof t=="object"&&typeof t.id=="string"&&t.id).map(t=>{let r=t.named===!0,a=y(t.room);return{id:t.id,name:y(t.name)??t.id,named:r,room:a,isNew:!r&&a===null,present:t.present===!0,software:y(t.software),link:y(t.link)??"unknown",key:y(t.key),roles:(Array.isArray(t.roles)?t.roles:[]).filter(o=>typeof o=="string"&&o),firmware:qa(t.firmware)}})}var mt=s=>Number.isSafeInteger(s)&&s>0?s:0;function qa(s){if(!s||typeof s!="object")return null;let e=y(s.reason);return{version:y(s.version),board:y(s.board),slot:Number.isSafeInteger(s.slot)?s.slot:null,state:y(s.state)??"idle",reason:e==="none"?null:e,updateAvailable:s.update_available===!0,image:y(s.image),imageVersion:y(s.image_version),received:mt(s.received),size:mt(s.size)}}function fs(s){let e=s&&s.firmware&&typeof s.firmware=="object"?s.firmware:null;return e?(Array.isArray(e.images)?e.images:[]).filter(t=>t&&typeof t=="object"&&typeof t.name=="string"&&t.name).map(t=>({name:t.name,version:y(t.version),board:y(t.board),size:mt(t.size),verified:t.verdict==="verified",reason:y(t.reason)})):null}function gs(s,e){return!s||!s.updateAvailable||!Array.isArray(e)?[]:e.filter(t=>t.verified&&t.board===s.board&&t.version!==s.version)}function vs(s){return(s&&Array.isArray(s.key_changes)?s.key_changes:[]).filter(t=>t&&typeof t=="object"&&typeof t.id=="string"&&t.id).map(t=>({id:t.id,pinned:y(t.pinned),offered:y(t.offered)}))}function E(s,e){return(Array.isArray(s)?s:[]).find(t=>t.id===e)??null}function Ba(s,e,t,r,a){if(!s||typeof s!="object"||typeof s.id!="string"||!s.id)return null;let o=Array.isArray(s.bond)?s.bond:[],i=typeof s.group=="string"&&s.group?s.group:s.id;return{id:s.id,name:typeof s.name=="string"&&s.name?s.name:s.id,volume:q(s.volume),muted:typeof s.muted=="boolean"?s.muted:null,sound:La(s),limits:Pa(s),theater:ja(s,r,a),correction:Fa(s),group:i,...i===s.id&&t.get(i)||pt,bond:o.filter(u=>u&&typeof u.endpoint=="string"&&typeof u.role=="string").map(u=>({endpoint:u.endpoint,name:e.get(u.endpoint)??u.endpoint,role:u.role}))}}function bs(s,e){let t=s&&Array.isArray(s.zones)?s.zones:[],r=s&&Array.isArray(s.speakers)?s.speakers:[],a=new Map(r.filter(l=>l&&typeof l.id=="string"&&typeof l.name=="string"&&l.name).map(l=>[l.id,l.name])),o=ns(s,e),i=ds(s),u=Re(s);return t.map(l=>Ba(l,a,o,i,u)).filter(Boolean)}function q(s){return typeof s=="number"&&s>=0&&s<=1?Math.round(s*1e3):null}function Wa(s,e){let t=new Map(bs(s,e).map(d=>[d.id,d.name])),r=ns(s,e),a=d=>({id:d,name:t.get(d)??d}),o=d=>Array.isArray(d)?d:[],i=d=>o(d).filter(m=>typeof m=="string"&&m).map(a),u=d=>d&&typeof d=="object"&&typeof d.id=="string"&&d.id,l=o(s?.groups).filter(u),h=o(s?.saved_groups).filter(u),f=new Set(h.map(d=>d.id));return[...h.map(d=>{let m=l.find(p=>p.id===d.id);return{id:d.id,name:typeof d.name=="string"&&d.name?d.name:d.id,kind:"saved",active:d.active===!0,defined:i(d.zones),rooms:m?i(m.zones):[],volume:m?q(m.volume):null,...m&&r.get(d.id)||pt}}),...l.filter(d=>d.kind==="live"&&!f.has(d.id)).map(d=>{let m=i(d.zones);return{id:d.id,name:m.map(p=>p.name).join(" + ")||d.id,kind:"live",active:null,defined:null,rooms:m,volume:q(d.volume),...r.get(d.id)??pt}})]}function _s(s){let e=t=>(Array.isArray(t)?t:[]).map(r=>r?.id).filter(r=>typeof r=="string");return[...new Set([...e(s?.zones),...e(s?.saved_groups)])]}function $s(s){let e=new Map,t=a=>(e.has(a)||e.set(a,{alarms:[],inputs:[]}),e.get(a)),r=new Map(ft(s).map(a=>[a.id,a.name]));for(let a of vt(s))t(a.target).alarms.push(a.id);for(let a of Re(s))t(a.target).inputs.push(r.get(a.input)??a.input);return e}var ht=s=>!!s&&typeof s=="object"&&Array.isArray(s.zones);function ys(s){let e=new Set,t=null,r=[],a=[],o=[],i="connecting",u=!1,l=null,h=()=>({state:t,rooms:r,groups:a,inputs:o,status:i}),f=()=>{let $=h();for(let w of[...e])w($)},d=$=>{t=$,r=bs($,s.artwork),a=Wa($,s.artwork),o=ls($)};function m(){l||(l=s.events({onState($){ht($)&&(u=!0,d($),f())},onStatus($){i!==$&&(i=$,f())}}),s.state().then($=>{u||!ht($)||(d($),f())},()=>{}))}function p(){l?.(),l=null}let g=Promise.resolve();async function b($){let w=g.then(()=>s.command($));g=w.catch(()=>{});let x=await w;return x.signedOut&&i!=="signed-out"&&(i="signed-out",f()),x.ok&&ht(x.state)&&(!t||x.state.serial>t.serial)&&(d(x.state),f()),x}async function S($,w,x){let I=await s.roomFit($,w,x);return I.signedOut&&i!=="signed-out"&&(i="signed-out",f()),I}function O($){return e.add($),$(h()),()=>e.delete($)}return{start:m,stop:p,command:b,roomFit:S,subscribe:O,view:h}}var ne=s=>`alarm:${s}`,ws="alarms:draft",ks=s=>`stored:${s}`,Ss="stored:draft:",xs=s=>`sleep:${s}`,As="sleep:draft:",_t={mon:["Mon","Monday"],tue:["Tue","Tuesday"],wed:["Wed","Wednesday"],thu:["Thu","Thursday"],fri:["Fri","Friday"],sat:["Sat","Saturday"],sun:["Sun","Sunday"]},ze={url:"Stream URL",spotify:"Spotify URI"},Ha=Object.freeze({alarm:"",target:"",time:"07:00",days:Object.freeze(["mon","tue","wed","thu","fri"]),source:"",volume:300,rampS:30,durationMin:60,enabled:!0}),Va=Object.freeze({id:"",name:"",kind:"url",value:""}),Ja=Object.freeze({target:"",minutes:30}),$t=s=>`${Math.round(s/10)}%`,Ka=s=>/^([01]\d|2[0-3]):[0-5]\d$/.test(s),Es=(s,e)=>Math.min(e,Math.max(0,Math.round(Number(s)||0)));function Ga(s){let e=Math.max(0,Math.floor(s)),t=Math.floor(e/3600),r=Math.floor(e%3600/60);return t>0?`${t} h ${r} min left`:r>0?`${r} min ${e%60} s left`:`${e} s left`}var wt=class extends v{static properties={known:{type:Boolean},heard:{attribute:!1},alarms:{attribute:!1},stored:{attribute:!1},sleep:{attribute:!1},chimes:{attribute:!1},receivers:{attribute:!1},inputs:{attribute:!1},rooms:{attribute:!1},savedGroups:{attribute:!1},formedGroups:{attribute:!1},refusals:{attribute:!1},refusalFields:{attribute:!1},_alarm:{state:!0},_source:{state:!0},_timer:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3,
    h4 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3,
    h4 {
      padding-top: var(--surface-gap);
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li,
    .draft {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    li[data-ringing] {
      border-color: var(--accent);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    button,
    select,
    input:not([type="range"]) {
      box-sizing: border-box;
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    select,
    input[type="text"],
    input[type="url"] {
      flex: 1 1 var(--control-basis);
      min-width: var(--shrink-min);
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    input:focus-visible,
    select:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [data-value="ringing"],
    [data-value="snoozed"] {
      color: var(--accent);
    }
    [data-fallback],
    [data-unavailable] {
      color: var(--warn);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.known=!1,this.heard=null,this.alarms=[],this.stored=[],this.sleep=[],this.chimes=null,this.receivers=null,this.inputs=[],this.rooms=[],this.savedGroups=[],this.formedGroups=[],this.refusals={},this.refusalFields={},this._alarm={...Ha},this._source={...Va},this._timer={...Ja},this.clock=()=>globalThis.performance.now(),this._heardAt=0,this._ticker=null}disconnectedCallback(){super.disconnectedCallback(),this._tickEvery(!1)}willUpdate(e){e.has("heard")&&(this._heardAt=this.clock())}updated(){for(let t of this.renderRoot.querySelectorAll("select[data-holds]")){let r=t.dataset.holds;t.value!==r&&(t.value=r)}let e=(this.sleep??[]).some(t=>t.remainingS!==null)||(this.alarms??[]).some(t=>t.snoozedS!==null&&t.snoozedS!==void 0);this._tickEvery(this.isConnected&&e)}_tickEvery(e){e!==(this._ticker!==null)&&(e?this._ticker=globalThis.setInterval(()=>this.tick(),1e3):(globalThis.clearInterval(this._ticker),this._ticker=null))}tick(){this.requestUpdate()}_left(e){return this._since(e.remainingS)}_since(e){let t=Math.floor(Math.max(0,this.clock()-this._heardAt)/1e3);return Math.max(0,e-t)}_ask(e,t){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:e,body:t},bubbles:!0,composed:!0}))}_refusal(e){let t=this.refusals?.[e]??"";if(!t)return n`<p role="alert"></p>`;let r=this.refusalFields?.[e]??"";return n`<p role="alert" data-refusal-field=${r||c}>Refused${r?` (${r})`:""}: ${t}</p>`}_place(e){return[...this.rooms??[],...this.savedGroups??[],...this.formedGroups??[]].find(r=>r.id===e)?.name??e}_storedOf(e){return e.startsWith("stored:")?(this.stored??[]).find(t=>t.id===e.slice(7))??null:null}_sourceName(e){if(e.startsWith("chime:"))return`Chime: ${e.slice(6)}`;if(e.startsWith("line-in:"))return`Input: ${(this.inputs??[]).find(a=>a.source===e)?.label??e.slice(8)}`;let t=this._storedOf(e);return t?`${ze[t.kind]??t.kind}: ${t.name}`:e}_unplayable(e,t){if(e.startsWith("chime:"))return this.chimes!==null&&!this.chimes.includes(e.slice(6))?`This server has no chime "${e.slice(6)}".`:"";if(e.startsWith("line-in:"))return(this.inputs??[]).some(r=>r.source===e)?"":`The input ${e.slice(8)} is not offered now: its speaker is not connected.`;if(e.startsWith("stored:")){let r=this._storedOf(e);if(!r)return`This server has no stored source "${e.slice(7)}".`;if(r.kind!=="spotify")return"";if(this.receivers===null)return"This server runs no Spotify receiver.";let a=(this.savedGroups??[]).some(o=>o.id===t);return this.receivers.includes(`${a?"group":"room"}:${t}`)?"":`No Spotify receiver is running for ${this._place(t)}.`}return"This is not a source an alarm plays."}_alarmOf(e){return(this.alarms??[]).find(t=>t.id===e)??null}_sendable(e,t={}){return Xe({...e,alarm:e.id,...t})}_onSwitch(e){let t=this._alarmOf(e.currentTarget.dataset.alarm);t&&this._ask(ne(t.id),this._sendable(t,{enabled:!t.enabled}))}_onStop(e){let t=e.currentTarget.dataset.alarm;this._ask(ne(t),kr(t))}_onSnooze(e){let t=e.currentTarget.dataset.alarm;this._ask(ne(t),Sr(t))}_onDelete(e){let t=e.currentTarget.dataset.alarm;this._ask(ne(t),wr(t))}_onEdit(e){let t=this._alarmOf(e.currentTarget.dataset.alarm);if(!t)return;let{id:r,ringing:a,snoozedS:o,...i}=t;this._alarm={alarm:r,...i}}_alarmRow(e){let t=e.days.length===0?"once":C.filter(o=>e.days.includes(o)).map(o=>_t[o][0]).join(" "),r=e.durationMin===0?"until stopped":`for ${e.durationMin} min`,a=this._unplayable(e.source,e.target);return n`
      <li data-alarm=${e.id} ?data-ringing=${e.ringing}>
        <h4>${e.id}</h4>
        <p data-value="when">${e.time}, ${t}</p>
        <p data-value="what">
          ${this._sourceName(e.source)} in ${this._place(e.target)}, to ${$t(e.volume)} over ${e.rampS} s,
          ${r}
        </p>
        ${a?n`<p data-fallback>${a} The alarm rings the bell chime instead.</p>`:c}
        <div class="row">
          <button
            type="button"
            data-alarm=${e.id}
            aria-label="Alarm ${e.id}"
            aria-pressed=${e.enabled?"true":"false"}
            @click=${this._onSwitch}
          >
            Alarm
          </button>
          <span data-value="enabled">${e.enabled?"On":"Off"}</span>
          ${e.ringing?n`<span data-value="ringing">Ringing now</span>
                <button type="button" data-alarm=${e.id} aria-label="Snooze alarm ${e.id}" @click=${this._onSnooze}>
                  Snooze
                </button>
                <button type="button" data-alarm=${e.id} aria-label="Stop alarm ${e.id}" @click=${this._onStop}>
                  Stop
                </button>`:e.snoozedS!==null&&e.snoozedS!==void 0?n`<span data-value="snoozed">Snoozed, rings again in ${Math.ceil(this._since(e.snoozedS)/60)} min</span>
                  <button type="button" data-alarm=${e.id} aria-label="Stop alarm ${e.id}" @click=${this._onStop}>
                    Stop
                  </button>`:c}
          <button type="button" data-alarm=${e.id} aria-label="Edit alarm ${e.id}" @click=${this._onEdit}>Edit</button>
          <button type="button" data-alarm=${e.id} aria-label="Delete alarm ${e.id}" @click=${this._onDelete}>
            Delete
          </button>
        </div>
        ${this._refusal(ne(e.id))}
      </li>
    `}_offeredSources(){let e=t=>(this.stored??[]).filter(r=>r.kind===t).map(r=>({value:`stored:${r.id}`,name:r.name}));return[{kind:"chime",label:"Chimes",options:(this.chimes??[]).map(t=>({value:`chime:${t}`,name:t}))},{kind:"line-in",label:"Inputs",options:(this.inputs??[]).map(t=>({value:t.source,name:t.label}))},{kind:"url",label:"Stored stream URLs",options:e("url")},{kind:"spotify",label:"Stored Spotify URIs",options:e("spotify")}]}_alarmDraft(){let e=this._alarm,t=[...this.rooms??[],...this.savedGroups??[]],r=this._offeredSources().flatMap(a=>a.options)[0];return{...e,target:e.target||(t[0]?.id??""),source:e.source||(r?.value??"")}}_setAlarm(e){this._alarm={...this._alarm,...e}}_onAlarmText(e){this._setAlarm({alarm:e.target.value.trim()})}_onAlarmChoice(e){this._setAlarm({[e.target.dataset.field]:e.target.value})}_onAlarmTime(e){if(!Ka(e.target.value)){e.target.value=this._alarm.time;return}this._setAlarm({time:e.target.value})}_onAlarmDay(e){let t=e.currentTarget.dataset.day,r=this._alarm.days.includes(t)?this._alarm.days.filter(a=>a!==t):C.filter(a=>a===t||this._alarm.days.includes(a));this._setAlarm({days:r})}_onAlarmVolume(e){this._setAlarm({volume:Number(e.target.value)})}_onAlarmCount(e){let{field:t,max:r}=e.target.dataset,a=Es(e.target.value,Number(r));e.target.value=String(a),this._setAlarm({[t]:a})}_onAlarmEnabled(){this._setAlarm({enabled:!this._alarm.enabled})}_onSave(){this._ask(ws,Xe(this._alarmDraft()))}_kindNotes(e){let t=[];this.chimes===null&&t.push(["chime","This server does not say which chimes it has, so none is offered here."]),(this.inputs??[]).length===0&&t.push(["line-in","No input is offered now: no speaker with a line-in is connected."]);let r=new Set((this.stored??[]).map(i=>i.kind));r.has("url")||t.push(["url","No stream URL is stored: add one under Stored sources."]),r.has("spotify")?this.receivers===null&&t.push(["spotify","This server runs no Spotify receiver: an alarm with a Spotify URI rings the bell chime instead."]):t.push(["spotify","No Spotify URI is stored: add one under Stored sources."]);let a=e.source?this._unplayable(e.source,e.target):"",o=this._storedOf(e.source)?.kind==="spotify"?"spotify":"chosen";return a&&!(o==="spotify"&&this.receivers===null)&&t.push([o,`${a} The alarm would ring the bell chime instead.`]),t.map(([i,u])=>n`<p data-unavailable=${i}>${u}</p>`)}_alarmForm(){let e=this._alarmDraft(),t=this.rooms??[],r=this.savedGroups??[],a=[...t,...r],o=this._offeredSources(),i=d=>n`<option value=${d.value}>${d.name}</option>`,u=d=>n`<option value=${d.id}>${d.name}</option>`,l=o.some(d=>d.options.some(m=>m.value===e.source)),h=this._alarmOf(e.alarm)!==null,f=e.alarm!==""&&e.target!==""&&e.source!=="";return n`
      <div class="draft" data-draft="alarm">
        <div class="row">
          <label for="alarm-name">Name</label>
          <input
            id="alarm-name"
            type="text"
            autocomplete="off"
            autocapitalize="none"
            spellcheck="false"
            .value=${e.alarm}
            aria-label="Alarm name"
            @input=${this._onAlarmText}
          />
          <p>Lower-case letters, digits and "-". An alarm with this name is replaced.</p>
        </div>
        <div class="row">
          <label for="alarm-target">Rings in</label>
          <select id="alarm-target" data-field="target" data-holds=${e.target} aria-label="Alarm target" @change=${this._onAlarmChoice}>
            ${a.some(d=>d.id===e.target)||!e.target?c:n`<option value=${e.target}>${e.target} (not on this server now)</option>`}
            ${t.length===0?c:n`<optgroup label="Rooms">${t.map(u)}</optgroup>`}
            ${r.length===0?c:n`<optgroup label="Saved groups">${r.map(u)}</optgroup>`}
          </select>
          <label for="alarm-time">At</label>
          <input id="alarm-time" type="time" .value=${e.time} aria-label="Alarm time" @change=${this._onAlarmTime} />
        </div>
        <div class="row" role="group" aria-label="Days of the alarm">
          ${C.map(d=>n`<button
                type="button"
                data-day=${d}
                aria-label="${_t[d][1]}, the alarm"
                aria-pressed=${e.days.includes(d)?"true":"false"}
                @click=${this._onAlarmDay}
              >
                ${_t[d][0]}
              </button>`)}
          <p data-value="days">${e.days.length===0?"No day: it rings once, at the next such time.":"It rings on these days."}</p>
        </div>
        <div class="row">
          <label for="alarm-source">Plays</label>
          <select id="alarm-source" data-field="source" data-holds=${e.source} aria-label="Alarm source" @change=${this._onAlarmChoice}>
            ${l||!e.source?c:n`<option value=${e.source}>${e.source} (not on this server now)</option>`}
            ${o.map(d=>d.options.length===0?c:n`<optgroup label=${d.label} data-kind=${d.kind}>${d.options.map(i)}</optgroup>`)}
          </select>
        </div>
        ${this._kindNotes(e)}
        <div class="row">
          <label for="alarm-volume">Volume</label>
          <input
            id="alarm-volume"
            type="range"
            min="0"
            max="1000"
            step="1"
            .value=${String(e.volume)}
            aria-label="Alarm volume"
            aria-valuetext=${$t(e.volume)}
            @input=${this._onAlarmVolume}
          />
          <span class="figure" data-value="volume">${$t(e.volume)}</span>
        </div>
        <div class="row">
          <label for="alarm-ramp">Rises over, seconds</label>
          <input
            id="alarm-ramp"
            type="number"
            min="0"
            max=${fe}
            step="1"
            data-field="rampS"
            data-max=${fe}
            .value=${String(e.rampS)}
            aria-label="Alarm ramp, seconds"
            @change=${this._onAlarmCount}
          />
          <label for="alarm-duration">Plays for, minutes</label>
          <input
            id="alarm-duration"
            type="number"
            min="0"
            max=${ge}
            step="1"
            data-field="durationMin"
            data-max=${ge}
            .value=${String(e.durationMin)}
            aria-label="Alarm duration, minutes"
            @change=${this._onAlarmCount}
          />
          <p>0 minutes plays until it is stopped.</p>
        </div>
        <div class="row">
          <button type="button" aria-label="Alarm switched on" aria-pressed=${e.enabled?"true":"false"} @click=${this._onAlarmEnabled}>
            Switched on
          </button>
          <button type="button" aria-label="Save alarm" ?disabled=${!f} @click=${this._onSave}>Save alarm</button>
          <p>${h?`Saving replaces the alarm "${e.alarm}".`:"Nothing is sent until it is saved."}</p>
        </div>
        ${this._refusal(ws)}
      </div>
    `}_onForget(e){let t=e.currentTarget.dataset.stored;this._ask(ks(t),Ar(t))}_onSourceField(e){this._source={...this._source,[e.target.dataset.field]:e.target.value.trim()}}_onStore(){let{id:e,kind:t,value:r,name:a}=this._source;this._ask(Ss,xr(e,t,r,a||e))}_storedRow(e){return n`
      <li data-stored=${e.id}>
        <h4>${e.name}</h4>
        <p><span data-value="kind">${ze[e.kind]??e.kind}</span>, <span data-id>${e.id}</span></p>
        <p data-value="value">${e.value}</p>
        <div class="row">
          <button type="button" data-stored=${e.id} aria-label="Forget stored source ${e.name}" @click=${this._onForget}>
            Forget
          </button>
        </div>
        ${this._refusal(ks(e.id))}
      </li>
    `}_storedForm(){let e=this._source,t=e.kind==="spotify";return n`
      <div class="draft" data-draft="stored">
        <div class="row">
          <label for="stored-kind">Kind</label>
          <select id="stored-kind" data-field="kind" data-holds=${e.kind} aria-label="Stored source kind" @change=${this._onSourceField}>
            <option value="url">${ze.url}</option>
            <option value="spotify">${ze.spotify}</option>
          </select>
          <label for="stored-id">Id</label>
          <input
            id="stored-id"
            type="text"
            autocomplete="off"
            autocapitalize="none"
            spellcheck="false"
            data-field="id"
            .value=${e.id}
            aria-label="Stored source id"
            @input=${this._onSourceField}
          />
        </div>
        <div class="row">
          <label for="stored-name">Name</label>
          <input id="stored-name" type="text" data-field="name" .value=${e.name} aria-label="Stored source name" @input=${this._onSourceField} />
        </div>
        <div class="row">
          <label for="stored-value">${t?"Spotify URI":"Address"}</label>
          <input
            id="stored-value"
            type="text"
            autocomplete="off"
            autocapitalize="none"
            spellcheck="false"
            data-field="value"
            .value=${e.value}
            placeholder=${t?"spotify:playlist:...":"https://..."}
            aria-label="Stored source address"
            @input=${this._onSourceField}
          />
        </div>
        <p>
          ${t?"A playlist, an album, a track or an episode, as the Spotify app shares it: spotify:playlist:<id>.":"An http:// or https:// address of a stream. Everyone who can open this app can read it: do not store one with a password in it."}
        </p>
        <div class="row">
          <button type="button" aria-label="Store source" ?disabled=${!e.id||!e.value} @click=${this._onStore}>
            Store source
          </button>
          <p>A source stored under an id already taken replaces it.</p>
        </div>
        ${this._refusal(Ss)}
      </div>
    `}_sleepTargets(){return[...this.rooms??[],...this.formedGroups??[]]}_onCancel(e){let t=e.currentTarget.dataset.target;this._ask(xs(t),Qe(t,0))}_onSleepTarget(e){this._timer={...this._timer,target:e.target.value}}_onSleepMinutes(e){let t=Es(e.target.value,ve);e.target.value=String(t),this._timer={...this._timer,minutes:t}}_onSleep(){let e=this._timer.target||(this._sleepTargets()[0]?.id??"");e&&this._ask(As,Qe(e,this._timer.minutes))}_sleepRow(e){let t=this._place(e.target),r=e.remainingS===null?`${e.minutes??"?"} min asked for`:Ga(this._left(e));return n`
      <li data-sleep=${e.target}>
        <h4>${t}</h4>
        <div class="row">
          <span class="figure" data-value="left">${r}</span>
          <button type="button" data-target=${e.target} aria-label="Cancel sleep timer for ${t}" @click=${this._onCancel}>
            Cancel
          </button>
        </div>
        ${this._refusal(xs(e.target))}
      </li>
    `}_sleepForm(){let e=this.rooms??[],t=this.formedGroups??[],r=this._timer.target||(this._sleepTargets()[0]?.id??""),a=o=>n`<option value=${o.id}>${o.name}</option>`;return n`
      <div class="draft" data-draft="sleep">
        <div class="row">
          <label for="sleep-target">For</label>
          <select id="sleep-target" data-holds=${r} aria-label="Sleep timer target" @change=${this._onSleepTarget}>
            ${e.length===0?c:n`<optgroup label="Rooms">${e.map(a)}</optgroup>`}
            ${t.length===0?c:n`<optgroup label="Groups playing now">${t.map(a)}</optgroup>`}
          </select>
          <label for="sleep-minutes">Minutes</label>
          <input
            id="sleep-minutes"
            type="number"
            min="0"
            max=${ve}
            step="1"
            .value=${String(this._timer.minutes)}
            aria-label="Sleep timer minutes"
            @change=${this._onSleepMinutes}
          />
          <button type="button" aria-label="Start sleep timer" ?disabled=${!r} @click=${this._onSleep}>Start</button>
        </div>
        <p>It fades the room out and stops it when the time is up. 0 minutes cancels the timer it has.</p>
        ${this._refusal(As)}
      </div>
    `}render(){if(!this.known)return n`<p role="status" data-missing>Reading this server's alarms.</p>`;let e=this.alarms??[],t=this.stored??[],r=this.sleep??[];return n`
      <h2>Alarms</h2>
      <p>An alarm rings in its room or its saved group on the server's own clock, and rises from silence to its volume.</p>
      ${e.length===0?n`<p role="status" data-none="alarms">This server has no alarm.</p>`:n`<ul aria-label="Alarms">
            ${e.map(a=>this._alarmRow(a))}
          </ul>`}
      <h3>Set an alarm</h3>
      ${this._alarmForm()}

      <h2>Stored sources</h2>
      <p>A stream URL or a Spotify URI the server keeps for an alarm to play.</p>
      ${t.length===0?n`<p role="status" data-none="stored">This server has no stored source.</p>`:n`<ul aria-label="Stored sources">
            ${t.map(a=>this._storedRow(a))}
          </ul>`}
      <h3>Store a source</h3>
      ${this._storedForm()}

      <h2>Sleep timers</h2>
      ${r.length===0?n`<p role="status" data-none="sleep">No sleep timer is running.</p>`:n`<ul aria-label="Sleep timers">
            ${r.map(a=>this._sleepRow(a))}
          </ul>`}
      <h3>Start a sleep timer</h3>
      ${this._sleepForm()}
    `}};customElements.define("chorus-alarms",wt);var kt="alarms",yt=s=>s.map(({id:e,name:t})=>({id:e,name:t}));k({id:kt,path:"alarms",title:()=>"Alarms and sleep timers",render:(s,{view:e,refusals:t,refusalFields:r})=>{let a=e.groups??[];return n`
      <chorus-alarms
        .known=${e.state!==null}
        .heard=${e.state}
        .alarms=${vt(e.state)}
        .stored=${hs(e.state)}
        .sleep=${cs(e.state)}
        .chimes=${ps(e.state)}
        .receivers=${ms(e.state)}
        .inputs=${e.inputs??[]}
        .rooms=${yt(e.rooms)}
        .savedGroups=${yt(a.filter(o=>o.kind==="saved"))}
        .formedGroups=${yt(a.filter(o=>o.rooms.length>0))}
        .refusals=${t}
        .refusalFields=${r}
      ></chorus-alarms>
    `}});function le(s,e){return e.find(t=>t.id===s.group&&t.rooms.some(r=>r.id===s.id))??null}function Ts(s,e,t){if(!s||!e)return null;let r=le(s,t);return e.kind==="alone"?r?he(s.id):null:typeof e.id!="string"||!e.id?null:e.kind==="group"?r&&r.id===e.id?null:We(s.id,e.id):e.kind==="room"?e.id===s.id||r&&r.rooms.some(a=>a.id===e.id)?null:We(s.id,e.id):null}var St=s=>s.kind==="alone"?"alone":`${s.kind}:${s.id}`;function Os(s){if(s==="alone")return{kind:"alone"};let e=String(s).indexOf(":");if(e<1)return null;let t=s.slice(0,e),r=s.slice(e+1);return(t==="room"||t==="group")&&r?{kind:t,id:r}:null}function Cs(s,e){let t=le(s,e);return t?St({kind:"group",id:t.id}):"alone"}function Ns(s,e,t){return[{value:"alone",label:"Alone"},...t.map(r=>({value:St({kind:"group",id:r.id}),label:r.name})),...e.filter(r=>r.id!==s.id&&!le(r,t)).map(r=>({value:St({kind:"room",id:r.id}),label:`With ${r.name}`}))]}var Rs=s=>`autoplay:${s}`;function At(s){let e=Re(s.state),t=i=>e.find(u=>u.input===i)??null,r=(s.inputs??[]).map(i=>({input:i.id,label:i.label,offered:!0,rule:t(i.id)})),a=new Set(r.map(i=>i.input)),o=new Map((Array.isArray(s.state?.input_labels)?s.state.input_labels:[]).filter(i=>i&&typeof i.input=="string"&&typeof i.name=="string"&&i.name).map(i=>[i.input,i.name]));return[...r,...e.filter(i=>!a.has(i.input)).map(i=>({input:i.input,label:o.get(i.input)??i.input,offered:!1,rule:i}))]}var Ya={optical:"Optical",hdmi_arc:"HDMI ARC"},Xa=[{field:"stopOnStandby",name:"Stop on standby",says:"The TV going to standby stops it at once, with no hold"},{field:"lowLatency",name:"Low latency",says:"Played in low-latency mode when it plays in one wired room; off keeps it on the ordinary path"}],xt=class extends v{static properties={rows:{attribute:!1},rooms:{attribute:!1},groups:{attribute:!1},refusals:{attribute:!1},tv:{type:Boolean,reflect:!0},home:{attribute:!1}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    :host([tv]) {
      padding: var(--reset-margin);
      border: none;
      background: none;
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3 {
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    button,
    select {
      box-sizing: border-box;
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    select {
      flex: 1 1 var(--control-basis);
      min-width: var(--shrink-min);
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    select:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.rows=null,this.rooms=[],this.groups=[],this.refusals={},this.tv=!1,this.home=null}_row(e){return(this.rows??[]).find(t=>t.input===e)??null}_ask(e,t,r,a=e.rule??{}){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:Rs(e.input),body:yr(e.input,t,r,a)},bubbles:!0,composed:!0}))}_onSwitch(e){let t=this._row(e.currentTarget.dataset.input);t&&(t.rule?this._ask(t,t.rule.target,!t.rule.enabled):this.home&&this._ask(t,this.home.id,!0))}_onOption(e){let t=this._row(e.currentTarget.dataset.input),r=e.currentTarget.dataset.option,a=t?.rule?.target??this.home?.id;if(!t||!a)return;let o={stopOnStandby:t.rule?.stopOnStandby??!0,lowLatency:t.rule?.lowLatency??!0};this._ask(t,a,t.rule?.enabled??!1,{...o,[r]:!o[r]})}_onTarget(e){let t=this._row(e.target.dataset.input),r=e.target.value,a=t?.rule?.target??"";e.target.value=a,!(!t||!r||r===a)&&this._ask(t,r,t.rule?.enabled??!1)}updated(){for(let e of this.renderRoot.querySelectorAll("select[data-input]")){let t=this._row(e.dataset.input)?.rule?.target??"";e.value!==t&&(e.value=t)}}_targets(e){let t=this.rooms??[],r=this.groups??[],a=!e||[...t,...r].some(i=>i.id===e.target),o=i=>n`<option value=${i.id} ?selected=${e?.target===i.id}>${i.name}</option>`;return n`
      ${e?c:n`<option value="" selected>Nowhere yet</option>`}
      ${a?c:n`<option value=${e.target} selected>${e.target} (not on this server now)</option>`}
      ${t.length===0?c:n`<optgroup label="Rooms">${t.map(o)}</optgroup>`}
      ${r.length===0?c:n`<optgroup label="Saved groups">${r.map(o)}</optgroup>`}
    `}_input(e){let{input:t,label:r,offered:a,rule:o}=e,i=this.refusals?.[Rs(t)]??"",u=!o&&!!this.home,l=o?o.enabled?"On":"Off":u?`Off: switching it on plays it in ${this.home.name}`:"Choose where it plays, then switch it on";return n`
      <li data-input=${t}>
        <h3>${r}</h3>
        ${r===t?c:n`<p data-id>${t}</p>`}
        ${e.kind?n`<p data-kind>${Ya[e.kind]??e.kind}</p>`:c}
        ${a?c:n`<p data-absent>Not offered now: its speaker is not connected.</p>`}
        <div class="row">
          <button
            type="button"
            data-input=${t}
            aria-label="Autoplay for ${r}"
            aria-pressed=${o?.enabled?"true":"false"}
            ?disabled=${!o&&!u}
            @click=${this._onSwitch}
          >
            Autoplay
          </button>
          <span data-value="enabled">${l}</span>
        </div>
        <div class="row">
          <label for="target-${t}">Plays in</label>
          <select id="target-${t}" data-input=${t} aria-label="Autoplay target for ${r}" @change=${this._onTarget}>
            ${this._targets(o)}
          </select>
        </div>
        ${this.tv?Xa.map(h=>this._option(e,h,!o&&!u)):c}
        <p role="alert">${i?`Refused: ${i}`:c}</p>
      </li>
    `}_option({input:e,label:t,rule:r},{field:a,name:o,says:i},u){let l=r?.[a]??!0;return n`
      <div class="row">
        <button
          type="button"
          data-input=${e}
          data-option=${a}
          aria-label="${o} for ${t}"
          aria-pressed=${l?"true":"false"}
          ?disabled=${u}
          @click=${this._onOption}
        >
          ${o}
        </button>
        <span data-value=${a}>${l?"On":"Off"}</span>
        <p>${i}</p>
      </div>
    `}render(){if(this.rows===null)return n`<p role="status" data-missing>Reading this server's inputs.</p>`;let e=this.tv?"This room has no TV input now.":"This server offers no input now, and has no autoplay rule.";return n`
      ${this.tv?n`<h3>TV autoplay</h3>`:n`<h2>Autoplay</h2>`}
      <p>
        ${this.tv?"A TV input with a rule that is on plays when the TV's signal arrives.":"An input with a rule that is on plays in its room or its group when its signal arrives."}
      </p>
      ${this.rows.length===0?n`<p role="status" data-none>${e}</p>`:n`<ul aria-label=${this.tv?"TV inputs":"Inputs"}>
            ${this.rows.map(t=>this._input(t))}
          </ul>`}
    `}};customElements.define("chorus-autoplay",xt);var Et="autoplay",zs=s=>s.map(({id:e,name:t})=>({id:e,name:t}));k({id:Et,path:"autoplay",title:()=>"Autoplay",render:(s,{view:e,refusals:t})=>n`
    <chorus-autoplay
      .rows=${e.state===null?null:At(e)}
      .rooms=${zs(e.rooms)}
      .groups=${zs((e.groups??[]).filter(r=>r.kind==="saved"))}
      .refusals=${t}
    ></chorus-autoplay>
  `});var Ms={ATTRIBUTE:1,CHILD:2,PROPERTY:3,BOOLEAN_ATTRIBUTE:4,EVENT:5,ELEMENT:6},Me=s=>(...e)=>({_$litDirective$:s,values:e}),J=class{constructor(e){}get _$AU(){return this._$AM._$AU}_$AT(e,t,r){this._$Ct=e,this._$AM=t,this._$Ci=r}_$AS(e,t){return this.update(e,t)}update(e,t){return this.render(...t)}};var{I:Qa}=es,Is=s=>s;var Ls=()=>document.createComment(""),K=(s,e,t)=>{let r=s._$AA.parentNode,a=e===void 0?s._$AB:e._$AA;if(t===void 0){let o=r.insertBefore(Ls(),a),i=r.insertBefore(Ls(),a);t=new Qa(o,i,s,s.options)}else{let o=t._$AB.nextSibling,i=t._$AM,u=i!==s;if(u){let l;t._$AQ?.(s),t._$AM=s,t._$AP!==void 0&&(l=s._$AU)!==i._$AU&&t._$AP(l)}if(o!==a||u){let l=t._$AA;for(;l!==o;){let h=Is(l).nextSibling;Is(r).insertBefore(l,a),l=h}}}return t},L=(s,e,t=s)=>(s._$AI(e,t),s),Za={},Ie=(s,e=Za)=>s._$AH=e,Ps=s=>s._$AH,Le=s=>{s._$AR(),s._$AA.remove()};var Us=(s,e,t)=>{let r=new Map;for(let a=e;a<=t;a++)r.set(s[a],a);return r},B=Me(class extends J{constructor(s){if(super(s),s.type!==Ms.CHILD)throw Error("repeat() can only be used in text expressions")}dt(s,e,t){let r;t===void 0?t=e:e!==void 0&&(r=e);let a=[],o=[],i=0;for(let u of s)a[i]=r?r(u,i):i,o[i]=t(u,i),i++;return{values:o,keys:a}}render(s,e,t){return this.dt(s,e,t).values}update(s,[e,t,r]){let a=Ps(s),{values:o,keys:i}=this.dt(e,t,r);if(!Array.isArray(a))return this.ut=i,o;let u=this.ut??=[],l=[],h,f,d=0,m=a.length-1,p=0,g=o.length-1;for(;d<=m&&p<=g;)if(a[d]===null)d++;else if(a[m]===null)m--;else if(u[d]===i[p])l[p]=L(a[d],o[p]),d++,p++;else if(u[m]===i[g])l[g]=L(a[m],o[g]),m--,g--;else if(u[d]===i[g])l[g]=L(a[d],o[g]),K(s,l[g+1],a[d]),d++,g--;else if(u[m]===i[p])l[p]=L(a[m],o[p]),K(s,a[d],a[m]),m--,p++;else if(h===void 0&&(h=Us(i,p,g),f=Us(u,d,m)),h.has(u[d]))if(h.has(u[m])){let b=f.get(i[p]),S=b!==void 0?a[b]:null;if(S===null){let O=K(s,a[d]);L(O,o[p]),l[p]=O}else l[p]=L(S,o[p]),K(s,a[d],S),a[b]=null;p++}else Le(a[m]),m--;else Le(a[d]),d++;for(;p<=g;){let b=K(s,l[g+1]);L(b,o[p]),l[p++]=b}for(;d<=m;){let b=a[d++];b!==null&&Le(b)}return this.ut=i,Ie(s,l),M}});function Pe(s=document){let e=s.activeElement;for(;e?.shadowRoot?.activeElement;)e=e.shadowRoot.activeElement;return!e||!e.isConnected||e===s.body||e===s.documentElement?!0:e.shadowRoot!==null}var Fs=Me(class extends J{constructor(){super(...arguments),this.key=c}render(s,e){return this.key=s,e}update(s,[e,t]){return e!==this.key&&(Ie(s),this.key=e),t}});var eo={playing:"Playing",paused:"Paused",buffering:"Buffering"};function to(s,e=[]){if(!s)return"Unavailable";let t=e.find(i=>i.source===s);if(t)return t.label;if(s==="stream")return"The server's stream";if(s==="none")return"Nothing";let[r,...a]=s.split(":"),o=a.join(":");return r==="line-in"&&o?`Input ${o}`:r==="player"&&o?`Network player ${o}`:r==="chime"&&o?`Chime ${o}`:r==="soloist"&&o?"Spotify":s}var Tt=class extends v{static properties={target:{type:String},name:{type:String},source:{attribute:!1},nowPlaying:{attribute:!1},inputs:{attribute:!1},pick:{type:Boolean},_failed:{state:!0}};static styles=_`
    :host {
      display: block;
    }
    .now {
      display: flex;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    img,
    .placeholder {
      flex: none;
      width: var(--artwork-size);
      height: var(--artwork-size);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--artwork-radius);
      background: var(--bg);
      object-fit: cover;
    }
    .placeholder {
      display: flex;
      align-items: center;
      justify-content: center;
      box-sizing: border-box;
      color: var(--muted);
      font-size: var(--heading-size);
    }
    .words {
      flex: 1;
      min-width: var(--shrink-min);
    }
    p,
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    p[data-title] {
      color: var(--fg);
      font-size: var(--body-size);
    }
    ul {
      display: flex;
      flex-wrap: wrap;
      gap: var(--surface-gap);
    }
    .row {
      display: flex;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    /* An input is called what a person named it: a long name breaks in its
     * button, which is never wider than the card. */
    li {
      max-width: 100%;
    }
    button {
      box-sizing: border-box;
      min-width: var(--control-basis);
      max-width: 100%;
      min-height: var(--control-size);
      overflow-wrap: anywhere;
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
  `;constructor(){super(),this.target="",this.name="",this.source=null,this.nowPlaying=null,this.inputs=[],this.pick=!1,this._failed=null}_onArtworkError(e){this._failed=e.target.getAttribute("src")}_onInput(e){e.source!==this.source&&this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:this.target,body:hr(this.target,e.source)},bubbles:!0,composed:!0}))}_artwork(e){let t=n`<span class="placeholder" data-artwork="placeholder" role="img" aria-label="No artwork for ${this.name}"
      >♪</span
    >`;return!e.artwork||e.artwork===this._failed?t:Fs(e.artwork,n`<img
        data-artwork="image"
        src=${e.artwork}
        alt="Artwork for ${this.name}"
        @error=${this._onArtworkError}
      />`)}render(){let e=this.nowPlaying,t=this.inputs??[];return n`
      ${e?n`<div class="now" data-now-playing=${e.state??"unknown"}>
            ${this._artwork(e)}
            <div class="words">
              <p data-title>${e.title??"Unknown title"}</p>
              ${e.artist?n`<p data-artist>${e.artist}</p>`:c}
              ${e.album?n`<p data-album>${e.album}</p>`:c}
              <p data-state>${eo[e.state]??"Unavailable"}</p>
            </div>
          </div>`:c}
      <p class="row" data-source=${this.source??""}>Source: ${to(this.source,t)}</p>
      ${this.pick&&t.length>0?n`<ul aria-label="Inputs for ${this.name}">
            ${t.map(r=>n`<li data-input=${r.id}>
                  <button
                    type="button"
                    aria-label="Play ${r.label} in ${this.name}"
                    aria-pressed=${r.source===this.source?"true":"false"}
                    @click=${()=>this._onInput(r)}
                  >
                    ${r.label}
                  </button>
                </li>`)}
          </ul>`:c}
    `}};customElements.define("chorus-playing",Tt);var Ct=s=>s.length<2?s.join(""):`${s.slice(0,-1).join(", ")} and ${s.at(-1)}`,ro=s=>`${Math.round(s/10)}%`,Ot=class extends v{static properties={group:{attribute:!1},inputs:{attribute:!1},refusal:{type:String},uses:{attribute:!1},say:{attribute:!1},_dragged:{state:!0},_deleting:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
      overflow-wrap: anywhere;
    }
    p,
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    li,
    .row {
      display: flex;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    li span:first-child {
      flex: 1;
      color: var(--fg);
    }
    label {
      min-width: var(--label-min-width);
    }
    /* The slider keeps a width a finger can travel: in a narrow card, or at
     * the kiosk's sizes, the row wraps and the slider takes a line. */
    .row {
      flex-wrap: wrap;
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [data-delete-question] {
      margin: var(--surface-gap) var(--reset-margin);
    }
    button[data-delete="yes"] {
      border-color: var(--bad);
      color: var(--bad);
    }
    [role="alert"] {
      color: var(--bad);
    }
  `;constructor(){super(),this.group=null,this.inputs=[],this.refusal="",this.uses=null,this.say=null,this._deleting=!1,this._kind=null,this._dragged=null,this._sliderHeld=!1}get _slider(){return this.renderRoot.querySelector("input[type=range]")}willUpdate(){this.group?.kind!==this._kind&&(this._kind=this.group?.kind??null,this._deleting=!1)}focusSave(){this.renderRoot.querySelector("[data-save]")?.focus()}updated(e){let t=this._slider;if(!t||!this.group||this.group.volume===null)return;let r=e.has("refusal")&&!!this.refusal;r&&(this._dragged=null),(!this._sliderHeld||r)&&(t.value=String(this.group.volume))}_ask(e,t){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:this.group.id,body:e,...t?{done:t}:{}},bubbles:!0,composed:!0}))}_onSliderFocus(){this._sliderHeld=!0}_onSliderBlur(){this._sliderHeld=!1,this._dragged=null,this._slider&&this.group.volume!==null&&(this._slider.value=String(this.group.volume))}_onSliderInput(e){this._dragged=Number(e.target.value)}_onSliderChange(e){this._dragged=null,this._ask(fr(this.group.id,Number(e.target.value)))}_onActivate(){this._ask(he(this.group.id))}_onSave(){this.dispatchEvent(new CustomEvent("chorus-group-save",{detail:{rooms:this.group.rooms}}))}_usedBy(){let e=o=>Ct(o.map(i=>`"${i}"`)),{alarms:t=[],inputs:r=[]}=this.uses??{},a=[];return t.length>0&&a.push(`the ${t.length===1?"alarm":"alarms"} ${e(t)}`),r.length>0&&a.push(`the autoplay ${r.length===1?"rule":"rules"} of ${e(r)}`),a.join(" and ")}async _onDelete(e){let t=e.currentTarget.dataset.delete;if(this._deleting=t==="ask",t==="yes"&&!this._usedBy()){let{id:r,name:a}=this.group;this._ask(mr(r),o=>o&&this.say?.(`${a} is deleted.`))}await this.updateComplete,this.renderRoot.querySelector(t==="ask"?'[data-delete="no"]':'[data-delete="ask"]')?.focus()}_onRemove(e){this.dispatchEvent(new CustomEvent("chorus-move",{detail:{room:e.id,destination:{kind:"alone"}},bubbles:!0,composed:!0}))}_kindText(){let e=this.group;return e.kind==="live"?"Live group":e.active?"Saved group, active":e.rooms.length>0?"Saved group, partly formed":"Saved group, not active"}_listed(){let e=this.group,t=new Set(e.rooms.map(o=>o.id)),r=e.defined??[],a=new Set(r.map(o=>o.id));return[...r.map(o=>({...o,playing:t.has(o.id)})),...e.rooms.filter(o=>!a.has(o.id)).map(o=>({...o,playing:!0}))]}_manage(){let e=this.group;if(e.kind==="live")return n`
        <div class="row">
          <button type="button" data-save aria-label="Save ${e.name} as a group" @click=${this._onSave}>Save group</button>
        </div>
      `;let t=this._usedBy();return n`
      ${this._deleting?n`<p id="question" data-delete-question>
            ${t?`${e.name} is still the place for ${t}. Choose another place first, on the Alarms or the Autoplay screen, then delete it.`:`Delete ${e.name}? Its rooms stay as they are and keep playing.`}
          </p>`:c}
      <div class="row">
        ${e.active||this._deleting?c:n`<button type="button" aria-label="Group the rooms of ${e.name}" @click=${this._onActivate}>
              Group these rooms
            </button>`}
        ${this._deleting?n`${t?c:n`<button type="button" data-delete="yes" aria-label="Yes, delete ${e.name}" aria-describedby="question" @click=${this._onDelete}>
                    Yes, delete it
                  </button>`}
              <button type="button" data-delete="no" aria-label="Keep ${e.name}" aria-describedby="question" @click=${this._onDelete}>Keep it</button>`:n`<button type="button" data-delete="ask" aria-label="Delete ${e.name}" @click=${this._onDelete}>
              Delete group
            </button>`}
      </div>
    `}render(){let e=this.group;if(!e)return c;let t=e.volume===null?"":ro(this._dragged??e.volume);return n`
      <h2>${e.name}</h2>
      <p data-kind=${e.kind} data-active=${e.active===null?c:String(e.active)}>
        ${this._kindText()}
      </p>
      <ul aria-label="Rooms of ${e.name}">
        ${this._listed().map(r=>n`<li data-member=${r.id} data-playing=${String(r.playing)}>
              <span>${r.name}</span>
              ${r.playing?n`<button
                    type="button"
                    aria-label="Remove ${r.name} from ${e.name}"
                    @click=${()=>this._onRemove(r)}
                  >
                    Remove
                  </button>`:n`<span>Not in the group now</span>`}
            </li>`)}
      </ul>
      ${e.source?n`<chorus-playing
            .target=${e.id}
            .name=${e.name}
            .source=${e.source}
            .nowPlaying=${e.nowPlaying}
            .inputs=${this.inputs}
            ?pick=${e.kind==="live"||e.active===!0}
          ></chorus-playing>`:c}
      ${e.volume===null?c:n`<div class="row">
            <label for="volume">Group volume</label>
            <input
              id="volume"
              type="range"
              min="0"
              max="1000"
              step="1"
              aria-label="Group volume for ${e.name}"
              aria-valuetext=${t}
              @focus=${this._onSliderFocus}
              @blur=${this._onSliderBlur}
              @input=${this._onSliderInput}
              @change=${this._onSliderChange}
            />
            <span class="figure" data-volume>${t}</span>
          </div>`}
      ${this._manage()}
      <p role="alert">${this.refusal?`Refused: ${this.refusal}`:c}</p>
    `}};customElements.define("chorus-group-card",Ot);var so=s=>[...s].length,N=s=>String(s??"").trim();function de(s){let e=N(s),t=so(e);return t>64?`A name has at most 64 characters, and this one has ${t}.`:/\p{Cc}/u.test(e)?"A name has no tab or other control character in it.":""}var G=s=>N(s)!==""&&de(s)==="";function Ds(s,e){let t=new Set(e),r=(i,u)=>i.slice(0,u).replace(/-+$/,""),a=String(s).normalize("NFKD").replace(/\p{M}/gu,"").toLowerCase().replace(/[^a-z0-9]+/g,"-").replace(/^-/,""),o=r(a,32)||"group";for(let i=1;;i+=1){let u=i===1?"":`-${i}`,l=`${r(o,32-u.length)}${u}`;if(!t.has(l))return l}}var Nt=class extends v{static properties={start:{type:String},held:{type:String},label:{type:String},action:{type:String},actionLabel:{type:String},cancelLabel:{type:String},blocked:{type:String},others:{attribute:!1},refusal:{type:String},_draft:{state:!0},_sent:{state:!0}};static styles=_`
    :host {
      display: block;
      margin-top: var(--surface-gap);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    input,
    button {
      box-sizing: border-box;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    /* The field has a width a name can be read in: in a narrow card it takes
     * a line of its own. */
    input {
      flex: 1 1 var(--surface-column-min);
      min-width: var(--shrink-min);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    p {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    [data-problem] {
      color: var(--warn);
    }
    [role="alert"] {
      color: var(--bad);
    }
  `;constructor(){super(),this.start="",this.held="",this.label="Name",this.action="Save name",this.actionLabel="Save name",this.cancelLabel="Cancel",this.blocked="",this.others=[],this.refusal="",this._draft=null,this._sent=!1,this._waiting=!1}focus(){this.renderRoot.querySelector("input")?.focus()}willUpdate(){this._draft===null&&(this._draft=this.start)}firstUpdated(){let e=this.renderRoot.querySelector("input");e.focus(),e.select()}get _ready(){return G(this._draft)&&N(this._draft)!==this.held&&!this.blocked}_onInput(e){this._draft=e.target.value}_onKey(e){e.isComposing||(e.key==="Enter"?(e.preventDefault(),this._send()):e.key==="Escape"&&(e.preventDefault(),this._close()))}_close(){this.dispatchEvent(new CustomEvent("chorus-name-close"))}_send(){if(!this._ready||this._waiting)return;let e=N(this._draft);this._waiting=!0,this._sent=!0;let t=r=>{this._waiting=!1,r&&this.isConnected&&N(this._draft)===e&&this._close()};this.dispatchEvent(new CustomEvent("chorus-name",{detail:{name:e,done:t}}))}render(){let e=de(this._draft)||this.blocked,t=!e&&this.others.includes(N(this._draft));return n`
      <div class="row">
        <label for="name">Name</label>
        <input
          id="name"
          type="text"
          autocomplete="off"
          aria-label=${this.label}
          aria-describedby="about"
          aria-invalid=${e?"true":"false"}
          .value=${this._draft}
          @input=${this._onInput}
          @keydown=${this._onKey}
        />
        <button type="button" aria-label=${this.actionLabel} ?disabled=${!this._ready} @click=${this._send}>
          ${this.action}
        </button>
        <button type="button" aria-label=${this.cancelLabel} @click=${this._close}>Cancel</button>
      </div>
      <p id="about" role="status" ?data-problem=${!!e}>
        ${e||(t?"There is one with this name already. This makes a second.":c)}
      </p>
      <p role="alert">${this._sent&&this.refusal&&!e?`Refused: ${this.refusal}`:c}</p>
    `}};customElements.define("chorus-name-form",Nt);var js=s=>`save:${s}`,Rt=(s,e)=>s.length===e.length&&s.every(t=>e.some(r=>r.id===t.id)),zt=class s extends v{static properties={groups:{attribute:!1},rooms:{attribute:!1},inputs:{attribute:!1},refusals:{attribute:!1},taken:{attribute:!1},uses:{attribute:!1},moving:{attribute:!1},over:{attribute:!1},_forms:{state:!0},_said:{state:!0}};static NOTICE_MS=1e4;static styles=_`
    :host {
      display: block;
    }
    ul {
      display: flex;
      flex-direction: column;
      gap: var(--surface-gap);
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    p {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    /* It holds the focus so that what follows it is next, and is no control. */
    [data-said-here]:focus {
      outline: none;
    }
    [data-said]:not(:empty),
    [data-said-here] {
      margin-bottom: var(--surface-gap);
    }
    section {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
      overflow-wrap: anywhere;
    }
    h2 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    [data-drop="alone"] {
      display: flex;
      align-items: center;
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) dashed var(--border);
      border-radius: var(--surface-radius);
    }
    [hidden] {
      display: none;
    }
    [data-over] {
      outline: var(--focus-ring-width) solid var(--accent);
      outline-offset: var(--focus-ring-offset);
    }
  `;constructor(){super(),this.groups=null,this.rooms=[],this.inputs=[],this.refusals={},this.taken=[],this.uses=new Map,this._forms=[],this._opened=0,this._said=null,this._quiet=void 0,this.moving=null,this.over=null}async _onSave(e){let{rooms:t}=e.detail,r=this._forms.find(a=>Rt(a.rooms,t));r||(this._opened+=1,r={key:String(this._opened),rooms:t.map(a=>({id:a.id,name:a.name}))},this._forms=[...this._forms,r]),await this.updateComplete,this.renderRoot.querySelector(`[data-form="${r.key}"] chorus-name-form`)?.focus()}_onName(e,t){let{name:r,done:a}=t.detail,o=Ds(r,[...this.taken,...(this.groups??[]).map(u=>u.id)]),i=pr(o,r,e.rooms.map(u=>u.id));this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:js(e.key),body:i,done:u=>{e.saved=u,a(u),e.saved=!1,u&&this._say(`Saved as ${r}, listed with the saved groups.`)}},bubbles:!0,composed:!0}))}async _onClose(e){if(this._forms=this._forms.filter(r=>r!==e),e.saved)return;await this.updateComplete;let t=[...this.renderRoot.querySelectorAll("chorus-group-card")].find(({group:r})=>r.kind==="live"&&Rt(r.rooms,e.rooms));t?t.focusSave():this._say(`${this._namesIn(e).join(" + ")} was not saved.`)}_namesIn(e){return e.rooms.map(({id:t,name:r})=>this.rooms?.find(a=>a.id===t)?.name??r)}_say=async e=>{if(clearTimeout(this._quiet),await new Promise(r=>setTimeout(r,0)),!this.isConnected)return;let t=Pe();this._said={words:e,focused:t},await this.updateComplete,t?this.renderRoot.querySelector("[data-said-here]")?.focus({preventScroll:!0}):this._quiet=setTimeout(()=>this._said=null,s.NOTICE_MS)};disconnectedCallback(){super.disconnectedCallback(),clearTimeout(this._quiet),this._said=null}_onSaidBlur(e){e.target!==this.renderRoot.activeElement&&(this._said=null)}_form(e,t,r){let a=r.some(u=>u.kind==="live"&&Rt(u.rooms,e.rooms)),o=this._namesIn(e),i=o.join(" + ");return n`
      <section data-form=${e.key} aria-label="Save ${i}">
        <h2>Save ${i}</h2>
        <p data-saves>Saves ${Ct(o)} as a group you can form again.</p>
        <p role="status" data-apart>
          ${a?c:"These rooms are no longer a live group of their own. They can still be saved."}
        </p>
        <chorus-name-form
          .start=${G(i)?i:""}
          .label=${`Name to save ${i} under`}
          .action=${"Save group"}
          .actionLabel=${`Save ${i} under this name`}
          .cancelLabel=${`Do not save ${i}`}
          .blocked=${e.rooms.length<2?"A saved group has two rooms or more.":""}
          .others=${t}
          .refusal=${this.refusals[js(e.key)]??""}
          @chorus-name=${u=>this._onName(e,u)}
          @chorus-name-close=${()=>this._onClose(e)}
        ></chorus-name-form>
      </section>
    `}render(){let e=this.groups??[],t=e.filter(a=>a.kind==="saved").map(a=>a.name),r=this.over;return n`
      <p role="status" data-said>${this._said&&!this._said.focused?this._said.words:c}</p>
      ${this._said?.focused?n`<p data-said-here tabindex="-1" @blur=${this._onSaidBlur}>${this._said.words}</p>`:c}
      ${this.groups!==null&&e.length===0?n`<p data-empty>No groups yet. Drag a room onto another room to play them together.</p>`:c}
      <ul>
        ${B(e,a=>a.id,a=>n`<li
              data-group=${a.id}
              data-drop="group"
              data-drop-id=${a.id}
              ?data-over=${r?.kind==="group"&&r.id===a.id}
            >
              <chorus-group-card
                .group=${a}
                .inputs=${this.inputs}
                .refusal=${this.refusals[a.id]??""}
                .uses=${this.uses.get(a.id)??null}
                .say=${this._say}
                @chorus-group-save=${this._onSave}
              ></chorus-group-card>
            </li>`)}
      </ul>
      ${B(this._forms,a=>a.key,a=>this._form(a,t,e))}
      <p data-drop="alone" ?hidden=${!this.moving?.grouped} ?data-over=${r?.kind==="alone"}>
        ${this.moving?`Drop here to play ${this.moving.name} alone.`:c}
      </p>
    `}};customElements.define("chorus-groups",zt);var qs=Object.freeze(["phone","desktop"]),ao=48,oo=`(min-width: ${ao}em)`;function Bs(s,e=globalThis){if(typeof e?.matchMedia!="function")return s("phone"),()=>{};let t=e.matchMedia(oo),r=()=>s(t.matches?"desktop":"phone");return t.addEventListener("change",r),r(),()=>t.removeEventListener("change",r)}var Mt=s=>`limits:${s}`,Ws={mon:["Mon","Monday"],tue:["Tue","Tuesday"],wed:["Wed","Wednesday"],thu:["Thu","Thursday"],fri:["Fri","Friday"],sat:["Sat","Saturday"],sun:["Sun","Sunday"]},io=Object.freeze({days:C,start:"22:00",end:"07:00",limit:250}),W=s=>`${Math.round(s/10)}%`,Hs=s=>/^([01]\d|2[0-3]):[0-5]\d$/.test(s),no=({days:s,start:e,end:t,limit:r})=>({days:s,start:e,end:t,limit:r}),It=class extends v{static properties={room:{attribute:!1},roomId:{type:String},known:{type:Boolean},refusal:{type:String},refusalField:{type:String},_dragged:{state:!0},_draft:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3 {
      padding-top: var(--surface-gap);
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ol {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li,
    .draft {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    li[data-active] {
      border-color: var(--accent);
    }
    /* A slider keeps a width a finger can travel: in a narrow screen, or at
     * the kiosk's sizes, the row wraps and the slider takes a line. */
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    input[type="time"] {
      box-sizing: border-box;
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [data-value="active"][data-active] {
      color: var(--accent);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.room=null,this.roomId="",this.known=!1,this.refusal="",this.refusalField="",this._dragged={},this._draft={...io},this._held=new Set,this._asked=null,this._unanswered=0}updated(e){if(!this.room)return;let t=e.has("refusal")&&!!this.refusal;t&&Object.keys(this._dragged).length>0&&(this._dragged={});for(let r of this.renderRoot.querySelectorAll("input[data-server]"))(!this._held.has(r.dataset.key)||t)&&(r.value=r.dataset.server)}_ask(e,t){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:Mt(this.room.id),body:e,done:t},bubbles:!0,composed:!0}))}_askWindows(e){let t=this.room.id,r=(this._asked?.room===t?this._asked.windows:this.room.limits.windows).map(no);e(r),this._asked={room:t,windows:r},this._unanswered+=1,this._ask(_r(t,r),()=>{this._unanswered-=1,this._unanswered===0&&(this._asked=null)})}_release(e){if(!(e in this._dragged))return;let{[e]:t,...r}=this._dragged;this._dragged=r}_onFocus(e){this._held.add(e.target.dataset.key)}_onBlur(e){let{key:t,server:r}=e.target.dataset;this._held.delete(t),this._release(t),e.target.value=r}_onSliderInput(e){this._dragged={...this._dragged,[e.target.dataset.key]:Number(e.target.value)}}_onLimitChange(e){this._release(e.target.dataset.key),this._ask(br(this.room.id,Number(e.target.value)))}_onEnabled(){this._ask($r(this.room.id,!this.room.limits.quietEnabled))}_onWindowLimit(e){let t=Number(e.target.dataset.window),r=Number(e.target.value);this._release(e.target.dataset.key),this._askWindows(a=>{a[t]={...a[t],limit:r}})}_onWindowTime(e){let{window:t,edge:r,server:a}=e.target.dataset,o=e.target.value;if(!Hs(o)){e.target.value=a;return}o!==a&&this._askWindows(i=>{i[Number(t)]={...i[Number(t)],[r]:o}})}_onWindowDay(e){let{window:t,day:r}=e.currentTarget.dataset;this._askWindows(a=>{let o=a[Number(t)],i=o.days.includes(r)?o.days.filter(u=>u!==r):[...o.days,r];a[Number(t)]={...o,days:i}})}_onRemove(e){let t=Number(e.currentTarget.dataset.window);this._askWindows(r=>r.splice(t,1))}_onDraftDay(e){let t=e.currentTarget.dataset.day,r=this._draft.days.includes(t)?this._draft.days.filter(a=>a!==t):C.filter(a=>a===t||this._draft.days.includes(a));this._draft={...this._draft,days:r}}_onDraftTime(e){let t=e.target.dataset.edge;if(!Hs(e.target.value)){e.target.value=this._draft[t];return}this._draft={...this._draft,[t]:e.target.value}}_onDraftLimit(e){this._draft={...this._draft,limit:Number(e.target.value)}}_onAdd(){this._askWindows(e=>e.push({...this._draft}))}_days(e,t,r,a){let o=this.room;return n`
      <div class="row" role="group" aria-label="Days of ${t} for ${o.name}">
        ${C.map(i=>n`<button
              type="button"
              data-day=${i}
              data-window=${a??c}
              aria-label="${Ws[i][1]}, ${t} for ${o.name}"
              aria-pressed=${e.includes(i)?"true":"false"}
              @click=${r}
            >
              ${Ws[i][0]}
            </button>`)}
      </div>
    `}_window(e,t,r){let a=this.room,o=`window ${t+1}`,i=a.limits.quietEnabled!==!1,u=e.active?i?"Active now":"Inside it now, and quiet hours are off":"Not active now";if(!r)return n`<li data-window=${t}><p data-value="active">Unavailable</p></li>`;let l=`window-${t}`;return n`
      <li data-window=${t} ?data-active=${e.active}>
        <div class="row">
          <strong>Window ${t+1}</strong>
          <span data-value="active" ?data-active=${e.active&&i}>${u}</span>
        </div>
        ${this._days(e.days,o,this._onWindowDay,t)}
        <div class="row">
          <label for="${l}-start">From</label>
          <input
            id="${l}-start"
            type="time"
            data-key="${l}-start"
            data-window=${t}
            data-edge="start"
            data-server=${e.start}
            aria-label="Start of ${o} for ${a.name}"
            @focus=${this._onFocus}
            @blur=${this._onBlur}
            @change=${this._onWindowTime}
          />
          <label for="${l}-end">Until</label>
          <input
            id="${l}-end"
            type="time"
            data-key="${l}-end"
            data-window=${t}
            data-edge="end"
            data-server=${e.end}
            aria-label="End of ${o} for ${a.name}"
            @focus=${this._onFocus}
            @blur=${this._onBlur}
            @change=${this._onWindowTime}
          />
        </div>
        <div class="row">
          <label for="${l}-limit">Limit</label>
          <input
            id="${l}-limit"
            type="range"
            min="0"
            max="1000"
            step="1"
            data-key="${l}-limit"
            data-window=${t}
            data-server=${e.limit}
            aria-label="Limit of ${o} for ${a.name}"
            aria-valuetext=${W(this._dragged[`${l}-limit`]??e.limit)}
            @focus=${this._onFocus}
            @blur=${this._onBlur}
            @input=${this._onSliderInput}
            @change=${this._onWindowLimit}
          />
          <span class="figure" data-value="window-limit">${W(this._dragged[`${l}-limit`]??e.limit)}</span>
        </div>
        <div class="row">
          <button type="button" data-window=${t} aria-label="Remove ${o} for ${a.name}" @click=${this._onRemove}>
            Remove
          </button>
        </div>
      </li>
    `}_adding(e){let t=this.room;if(e>=Ye)return n`<p data-full>A room has at most ${Ye} windows. Remove one to add another.</p>`;let r=this._draft,a="the new window";return n`
      <div class="draft" data-draft>
        ${this._days(r.days,a,this._onDraftDay)}
        <div class="row">
          <label for="draft-start">From</label>
          <input
            id="draft-start"
            type="time"
            data-edge="start"
            .value=${r.start}
            aria-label="Start of ${a} for ${t.name}"
            @change=${this._onDraftTime}
          />
          <label for="draft-end">Until</label>
          <input
            id="draft-end"
            type="time"
            data-edge="end"
            .value=${r.end}
            aria-label="End of ${a} for ${t.name}"
            @change=${this._onDraftTime}
          />
        </div>
        <div class="row">
          <label for="draft-limit">Limit</label>
          <input
            id="draft-limit"
            type="range"
            min="0"
            max="1000"
            step="1"
            .value=${String(r.limit)}
            aria-label="Limit of ${a} for ${t.name}"
            aria-valuetext=${W(r.limit)}
            @input=${this._onDraftLimit}
          />
          <span class="figure" data-value="draft-limit">${W(r.limit)}</span>
        </div>
        <div class="row">
          <button
            type="button"
            aria-label="Add window for ${t.name}"
            ?disabled=${r.days.length===0}
            @click=${this._onAdd}
          >
            Add window
          </button>
          <p>${r.days.length===0?"A window starts on at least one day.":"Nothing is sent until it is added."}</p>
        </div>
      </div>
    `}render(){let e=this.room;if(!e)return n`<p role="status" data-missing>
        ${this.known?`This server has no room "${this.roomId}".`:"Reading this server's rooms."}
      </p>`;let{limit:t,effectiveLimit:r,quietEnabled:a,windows:o}=e.limits,i=o.every(h=>h.start&&h.end&&h.limit!==null&&h.days.length>0),u=this.refusal?`Refused${this.refusalField?` (${this.refusalField})`:""}: ${this.refusal}`:c,l=t===null?"Unavailable":W(this._dragged.limit??t);return n`
      <h2>Volume limits of ${e.name}</h2>
      <div class="row">
        <label for="limit">Volume limit</label>
        ${t===null?c:n`<input
              id="limit"
              type="range"
              min="0"
              max="1000"
              step="1"
              data-key="limit"
              data-server=${t}
              aria-label="Volume limit for ${e.name}"
              aria-valuetext=${l}
              @focus=${this._onFocus}
              @blur=${this._onBlur}
              @input=${this._onSliderInput}
              @change=${this._onLimitChange}
            />`}
        <span class="figure" data-value="limit">${l}</span>
      </div>
      <div class="row">
        <span>Limit in force now</span>
        <span class="figure" data-value="effective">${r===null?"Unavailable":W(r)}</span>
        <span>Volume now</span>
        <span class="figure" data-value="volume">${e.volume===null?"Unavailable":W(e.volume)}</span>
      </div>
      <h3>Quiet hours</h3>
      <div class="row">
        <button
          type="button"
          aria-label="Quiet hours for ${e.name}"
          aria-pressed=${a===!0?"true":"false"}
          ?disabled=${a===null}
          @click=${this._onEnabled}
        >
          Quiet hours
        </button>
        <span data-value="enabled">${a===null?"Unavailable":a?"On":"Off"}</span>
        <p>Off, no window caps the room, and every window is kept.</p>
      </div>
      ${o.length===0?n`<p data-none>This room has no quiet-hours window.</p>`:c}
      <ol aria-label="Quiet-hours windows of ${e.name}">
        ${o.map((h,f)=>this._window(h,f,i))}
      </ol>
      ${i?n`<h3>Add a window</h3>
            ${this._adding(o.length)}`:n`<p data-unreadable>This server's windows cannot be read here, so they cannot be changed here.</p>`}
      <p role="alert" data-refusal-field=${this.refusalField||c}>${u}</p>
    `}};customElements.define("chorus-room-limits",It);var Lt="room-limits";k({id:Lt,path:"rooms/:room/limits",title:({room:s},e)=>`Volume limits of ${E(e.rooms,s)?.name??s}`,render:({room:s},{view:e,refusals:t,refusalFields:r})=>n`
    <chorus-room-limits
      .room=${E(e.rooms,s)}
      .roomId=${s}
      .known=${e.state!==null}
      .refusal=${t[Mt(s)]??""}
      .refusalField=${r[Mt(s)]??""}
    ></chorus-room-limits>
  `});var Js=Object.freeze(["app","kiosk"]),Pt="chorus.kiosk",Vs="1";function lo(s){let e=new URLSearchParams(s).get("kiosk");return e===null?null:e==="0"||e==="false"?"app":"kiosk"}function Ks(s,e){let t=lo(s);try{if(t==="kiosk")e?.setItem(Pt,Vs);else if(t==="app")e?.removeItem(Pt);else return e?.getItem(Pt)===Vs?"kiosk":"app"}catch{}return t??"app"}function Gs(s=globalThis){try{return s.localStorage??null}catch{return null}}var uo=Object.freeze({echoCancellation:!1,noiseSuppression:!1,autoGainControl:!1,channelCount:1}),Ft=Object.freeze(["echoCancellation","noiseSuppression","autoGainControl"]),Dt=48e3,co="chorus-capture",ho="assets/capture-worklet-CPTY3ULB.js",po=1e3,Ue=Object.freeze({insecure:"This page was not opened over HTTPS, so the browser gives it no microphone. Open the app at its https address and try again.",unsupported:"This browser cannot record uncompressed audio in a page, so it cannot measure a room.",denied:"The microphone was not allowed. Allow the microphone for this site in the browser's settings for the page, then try again.",missing:"The browser found no microphone on this device.",busy:"The microphone could not be started. Another app may be using it: close it and try again.",failed:"The microphone could not be opened."}),T=class extends Error{constructor(e,t=""){super(t?`${Ue[e]} (${t})`:Ue[e]),this.name="CaptureError",this.reason=e}};function mo(s){return Ft.filter(e=>s?.[e]!==void 0&&s[e]!==!1)}function fo(s){let e=s?.name??"";return e==="NotAllowedError"||e==="SecurityError"?new T("denied"):e==="NotFoundError"||e==="OverconstrainedError"?new T("missing"):e==="NotReadableError"||e==="AbortError"?new T("busy"):new T("failed",e||String(s?.message??s??""))}var Ut=s=>{for(let e of s?.getTracks?.()??[])e.stop()};async function Ys(s,e,t){let r=s.AudioContext??s.webkitAudioContext,a=t?new r({sampleRate:t}):new r;try{await a.audioWorklet.addModule(ho);let o=a.createMediaStreamSource(e),i=new s.AudioWorkletNode(a,co,{numberOfInputs:1,numberOfOutputs:1});return o.connect(i),i.connect(a.destination),a.state==="suspended"&&await a.resume(),{context:a,source:o,node:i}}catch(o){throw await a.close?.().catch?.(()=>{}),o}}async function Zs(s=globalThis){if(s.isSecureContext===!1)throw new T("insecure");let e=s.navigator?.mediaDevices;if(typeof e?.getUserMedia!="function")throw new T("unsupported");if(!(s.AudioContext??s.webkitAudioContext)||!s.AudioWorkletNode)throw new T("unsupported");let t;try{t=await e.getUserMedia({audio:{...uo},video:!1})}catch(g){throw fo(g)}let r=t.getAudioTracks?.()[0];if(!r)throw Ut(t),new T("missing");let a={...r.getSettings?.()??{}},o;try{try{o=await Ys(s,t,Dt)}catch{o=await Ys(s,t,0)}}catch(g){throw Ut(t),new T("unsupported",String(g?.message??g??""))}let{context:i,source:u,node:l}=o,h=!1,f=!1,d=[],m=null;l.port.onmessage=g=>{let b=g.data;b?.samples&&h&&d.push(b.samples),b?.flushed&&m?.()};function p(){if(!f){f=!0,h=!1,d=[];try{l.port.postMessage("stop"),l.port.onmessage=null,u.disconnect(),l.disconnect()}catch{}Ut(t),i.close?.().catch?.(()=>{})}}return{settings:a,kept:mo(a),sampleRate:i.sampleRate,start(){f||(d=[],h=!0)},async stop(){if(f)return{samples:new Float32Array(0),sampleRate:i.sampleRate};await new Promise(b=>{let S=s.setTimeout(b,po);m=()=>{s.clearTimeout(S),b()},l.port.postMessage("flush")}),m=null;let g=go(d);return p(),{samples:g,sampleRate:i.sampleRate}},close:p}}function go(s){let e=new Float32Array(s.reduce((r,a)=>r+a.length,0)),t=0;for(let r of s)e.set(r,t),t+=r.length;return e}var vo=16,Xs=8.6;function Qs(s){let e=1,t=1;for(let r=1;r<40&&(t*=(s/(2*r))**2,e+=t,!(t<e*1e-12));r+=1);return e}function bo(s,e,t){if(e===t)return s;let r=e/t,a=Math.min(1,t/e),o=vo/a,i=1/Qs(Xs),u=new Float32Array(Math.round(s.length*t/e));for(let l=0;l<u.length;l+=1){let h=l*r,f=Math.max(0,Math.ceil(h-o)),d=Math.min(s.length-1,Math.floor(h+o)),m=0,p=0;for(let g=f;g<=d;g+=1){let b=h-g,S=Math.PI*a*b,O=S===0?1:Math.sin(S)/S,$=b/o,w=O*Qs(Xs*Math.sqrt(Math.max(0,1-$*$)))*i;m+=s[g]*w,p+=w}u[l]=p===0?0:m/p}return u}function ea({samples:s,sampleRate:e}){return bo(s,e,Dt)}function ta(s,e=Dt){let t=new Uint8Array(44+s.length*2),r=new DataView(t.buffer),a=(o,i)=>{for(let u=0;u<4;u+=1)t[o+u]=i.charCodeAt(u)};a(0,"RIFF"),r.setUint32(4,36+s.length*2,!0),a(8,"WAVE"),a(12,"fmt "),r.setUint32(16,16,!0),r.setUint16(20,1,!0),r.setUint16(22,1,!0),r.setUint32(24,e,!0),r.setUint32(28,e*2,!0),r.setUint16(32,2,!0),r.setUint16(34,16,!0),a(36,"data"),r.setUint32(40,s.length*2,!0);for(let o=0;o<s.length;o+=1){let i=Math.round(s[o]*32768);r.setInt16(44+o*2,Number.isNaN(i)?0:Math.min(32767,Math.max(-32768,i)),!0)}return t}var _o=1e3,$o=5e3,yo=6500,ra=Object.freeze({echoCancellation:"Echo cancellation",noiseSuppression:"Noise suppression",autoGainControl:"Automatic gain control"}),wo=Object.freeze({too_short:"The recording ended before the sweep and the room's answer to it did. Keep this screen open and the phone awake until the sweep has finished, then measure again.",clipped:"The sweep was too loud for the microphone. Turn the room down, or hold the phone further from the speakers, then measure again.",too_quiet:"The sweep was too quiet at the microphone. Turn the room up, move closer and keep the microphone uncovered, then measure again.",too_noisy:"The room was too noisy for the sweep to stand clear of it. Pause music elsewhere, quiet the room (voices, fans, a TV), or turn the room up, then measure again."}),ko="The recording was not fitted. Measure again.",So=(s,e)=>`${s>0?"+":""}${s.toFixed(e)}`,sa=s=>`${s.freq_hz} Hz, ${So(s.gain_db,2)} dB, Q ${s.q.toFixed(3)}`,xo={set:(s,e)=>globalThis.setTimeout(s,e),clear:s=>globalThis.clearTimeout(s)},H=class extends Error{},Fe=class extends Error{},jt=class extends v{static properties={room:{attribute:!1},roomId:{type:String},known:{type:Boolean},store:{attribute:!1},capture:{attribute:!1},timers:{attribute:!1},_phase:{state:!0},_granted:{state:!0},_message:{state:!0},_fit:{state:!0},_refused:{state:!0},_commandRefusal:{state:!0},_sending:{state:!0},_done:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3 {
      margin-top: var(--surface-gap);
      font-size: var(--body-size);
    }
    p,
    li,
    dd,
    dt {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ul,
    ol,
    dl {
      margin: var(--reset-margin);
      padding-left: var(--surface-pad);
    }
    dl {
      padding-left: var(--reset-margin);
    }
    .setting {
      display: flex;
      flex-wrap: wrap;
      gap: var(--surface-gap);
    }
    dt {
      min-width: var(--label-min-width);
    }
    .figure {
      font-family: var(--face-figure);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [data-kept],
    [data-flag] {
      color: var(--warn);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
    [role="alert"][data-flag] {
      color: var(--warn);
    }
  `;constructor(){super(),this.room=null,this.roomId="",this.known=!1,this.store=null,this.capture=Zs,this.timers=xo,this._session=null,this._run=null,this._reset()}_reset(){this._phase="guide",this._granted=null,this._message="",this._fit=null,this._refused=null,this._commandRefusal="",this._sending=!1,this._done=""}_leave(){this._run&&(this._run.left=!0,this._run.wake?.()),this._run=null,this._session?.close(),this._session=null}disconnectedCallback(){super.disconnectedCallback(),this._leave(),this._reset()}willUpdate(e){e.has("roomId")&&e.get("roomId")!==void 0&&(this._leave(),this._reset())}get _busy(){return this._phase==="asking"||this._phase==="recording"||this._phase==="fitting"}async _onMicrophone(){this._leave();let e=this._run={left:!1};this._phase="asking",this._message="",this._fit=null,this._refused=null,this._done="";let t;try{t=await this.capture()}catch(r){if(e.left)return;this._run=null,this._phase="failed",this._message=r instanceof T?r.message:Ue.failed;return}if(e.left){t.close();return}this._session=t,this._granted={settings:t.settings??{},kept:t.kept??[],sampleRate:t.sampleRate??null},this._phase="ready"}_wait(e){return new Promise(t=>this.timers.set(t,e))}_sweepEnd(e,t){let r=t?(t.leadMs??0)+(t.sweepMs??0)+(t.tailMs??0):yo;return new Promise(a=>{let o=()=>{},i=l=>{this.timers.clear(u),o(),e.wake=null,a(l)},u=this.timers.set(()=>i(null),r+$o);e.wake=()=>i(null),t&&(o=this.store.subscribe(l=>{let h=gt(l.state);h&&h.id===t.id&&h.state!=="playing"&&i(h)}))})}async _onMeasure(){let e=this._run,t=this._session,r=this.room;if(!e||!t||!r||!this.store||this._phase!=="ready")return;let a=this.store,o=()=>{if(e.left)throw new Fe};this._phase="recording";let i=!1,u;try{if(r.correction.enabled!==!1&&r.correction.filters.length>0){let p=await a.command(_e(r.id,!1));if(!p.ok)throw new H(`The room's correction could not be switched off for the sweep: ${p.refusal}`);i=!0,o()}t.start();let l=await a.command(Ir(r.id));if(o(),!l.ok)throw new H(`The sweep was not played: ${l.refusal}`);let h=gt(l.state),f=await this._sweepEnd(e,h&&h.zone===r.id?h:null);if(o(),!f)throw new H("The server did not say that the sweep ended, so the recording was not used. Measure again.");if(f.state!=="finished")throw new H(`The sweep was called off${f.reason?`: ${f.reason}`:""}. Measure again.`);await this._wait(_o),o();let d=await t.stop();o(),this._phase="fitting";let m=await a.roomFit(r.id,ta(ea(d)),d.sweep??{});o(),u=m.ok?{phase:"proposed",fit:m.fit}:{phase:"refused",refused:{name:m.name??"",words:m.refusal}}}catch(l){l instanceof Fe?u=null:l instanceof H?u={phase:"failed",message:l.message}:u={phase:"failed",message:"The measurement failed in this page. Measure again."}}finally{if(t.close(),this._session===t&&(this._session=null),i){let l=await a.command(_e(r.id,!0));!l.ok&&u&&(u={phase:"failed",message:`The room's correction was switched off for the sweep and could not be switched back on: ${l.refusal}`})}}!u||e.left||(this._run=null,this._phase=u.phase,this._fit=u.fit??null,this._refused=u.refused??null,this._message=u.message??"")}async _command(e,t=""){if(!this.store||this._sending)return!1;this._sending=!0,this._commandRefusal="",this._done="";let r=await this.store.command(e);return this._sending=!1,r.ok?(this._done=t,!0):(this._commandRefusal=r.refusal,!1)}async _onApply(){let e=this._fit;!e||!this.room||this._phase!=="proposed"||!await this._command(zr(this.room.id,e.filters),"Applied. Undo puts back what the room had.")||(this._fit=null,this._granted=null,this._phase="guide")}_onDiscard(){this._leave(),this._reset()}_onSwitch(){this._command(_e(this.room.id,this.room.correction.enabled!==!0))}_onUndo(){this._command(Mr(this.room.id),"Put back.")}_guide(){return n`
      <ol data-guide>
        <li>
          Where: sit or stand where you usually listen and hold this device at ear height, its microphone uncovered
          and nothing between it and the speakers. Hold it still until the sweep has ended.
        </li>
        <li>
          Quiet: pause what plays in other rooms, close the door, and stop anything that hums or talks. A room that is
          too noisy is refused, not guessed at.
        </li>
        <li>
          What plays: half a second of silence, then one rising tone that sweeps from the lowest bass to the highest
          treble in 5 seconds, then a second of silence, in this room only and at this room's volume. Set the volume
          first: clearly louder than the room's own noise, not uncomfortable.
        </li>
        <li>
          The recording goes to this server to be fitted and is kept nowhere, here or there. Nothing changes in the
          room until you apply what the server proposes.
        </li>
        <li>
          A phone's microphone is not calibrated, least of all in the low bass, and no real phone has been measured
          with this yet: listen to the result, and switch it off or undo it if it is not better.
        </li>
      </ol>
    `}_settings(){let e=this._granted;if(!e)return c;let{settings:t,kept:r,sampleRate:a}=e,o=u=>{let l=t[u];return l===void 0?n`<dd data-setting=${u}>not reported by this browser</dd>`:l===!1?n`<dd data-setting=${u}>off, as asked</dd>`:n`<dd data-setting=${u} data-kept>
        on (${String(l)}): asked off, and the browser kept it on
      </dd>`},i=(u,l)=>u==null?"not reported by this browser":`${u}${l}`;return n`
      <h3 id="granted">What the browser granted</h3>
      <dl aria-labelledby="granted" data-granted>
        ${Ft.map(u=>n`<div class="setting"><dt>${ra[u]}</dt>${o(u)}</div>`)}
        <div class="setting">
          <dt>Channels</dt>
          <dd data-setting="channelCount">${i(t.channelCount,"")}</dd>
        </div>
        <div class="setting">
          <dt>Microphone's sample rate</dt>
          <dd data-setting="sampleRate">${i(t.sampleRate," Hz")}</dd>
        </div>
        <div class="setting">
          <dt>Recorded at</dt>
          <dd data-setting="recordedAt">${i(a," Hz")}</dd>
        </div>
      </dl>
      ${r.length===0?c:n`<p role="alert" data-flag>
            This browser kept ${r.map(u=>ra[u].toLowerCase()).join(", ")} on. It changes what
            the microphone hears, so a fit of this recording may be wrong.
          </p>`}
    `}_walk(){let e=this.room,t=this._phase,r=i=>n`
      <div class="row">
        <button type="button" data-step="microphone" aria-label="Use the microphone to measure ${e.name}" @click=${this._onMicrophone}>
          ${i}
        </button>
      </div>
    `;if(t==="guide")return n`${this._guide()} ${r("Use the microphone")}`;if(t==="asking")return n`<p role="status" data-phase="asking">Asking the browser for the microphone.</p>`;if(t==="failed")return n`
        <p role="alert" data-phase="failed">${this._message}</p>
        ${this._settings()} ${r("Measure again")}
      `;if(t==="ready")return n`
        ${this._settings()}
        <p>The microphone is open. The sweep plays as soon as you press, at this room's volume.</p>
        <div class="row">
          <button type="button" data-step="measure" aria-label="Play the sweep in ${e.name} and record" @click=${this._onMeasure}>
            Play the sweep and record
          </button>
          <button type="button" data-step="discard" aria-label="Stop measuring ${e.name}" @click=${this._onDiscard}>Stop</button>
        </div>
      `;if(t==="recording")return n`${this._settings()}
        <p role="status" data-phase="recording">The sweep is playing and the microphone is recording. Hold still.</p>`;if(t==="fitting")return n`${this._settings()}
        <p role="status" data-phase="fitting">The recording is with the server, being fitted. The microphone is off.</p>`;if(t==="refused"){let{name:i,words:u}=this._refused;return n`
        <p role="alert" data-phase="refused" data-refusal=${i||c}>The server refused the recording: ${u}</p>
        <p data-advice>${wo[i]??ko}</p>
        ${this._settings()} ${r("Measure again")}
      `}let a=this._fit,o=i=>i===null?"not given":`${i.toFixed(2)} dB`;return n`
      <h3 id="proposed">Proposed filters</h3>
      ${a.filters.length===0?n`<p data-phase="proposed" data-nothing>The server found nothing to correct in this recording.</p>`:n`
            <ul aria-labelledby="proposed" data-phase="proposed">
              ${a.filters.map(i=>n`<li class="figure">${sa(i)}</li>`)}
            </ul>
            <p data-rms>
              The fitter's own figure for this recording, the deviation from flat in the band it fits: ${o(a.rmsBeforeDb)}
              before, ${o(a.rmsAfterDb)} predicted after. It is a prediction from one recording, not a measurement
              of the corrected room.
            </p>
          `}
      ${this._settings()}
      <p>Nothing has changed in the room yet.</p>
      <div class="row">
        ${a.filters.length===0?c:n`<button
              type="button"
              data-step="apply"
              aria-label="Apply the proposed correction to ${e.name}"
              ?disabled=${this._sending}
              @click=${this._onApply}
            >
              Apply
            </button>`}
        <button type="button" data-step="discard" aria-label="Discard the proposed correction for ${e.name}" @click=${this._onDiscard}>
          Discard
        </button>
      </div>
    `}_held(){let e=this.room,{enabled:t,filters:r,undo:a}=e.correction,o=this._busy||this._sending;return n`
      <h3 id="held">This room's correction</h3>
      ${r.length===0?n`<p data-held data-none>This room has no correction.</p>`:n`<ul aria-labelledby="held" data-held>
            ${r.map(i=>n`<li class="figure">${sa(i)}</li>`)}
          </ul>`}
      <div class="row">
        <button
          type="button"
          data-control="enabled"
          aria-label="Correction for ${e.name}"
          aria-pressed=${t===!0?"true":"false"}
          ?disabled=${t===null||r.length===0||o}
          @click=${this._onSwitch}
        >
          Correction
        </button>
        <span data-value="enabled">${t===null?"Unavailable":r.length===0?"Nothing to switch":t?"On":"Off"}</span>
        <button
          type="button"
          data-control="undo"
          aria-label="Undo the last correction of ${e.name}"
          ?disabled=${!a||o}
          @click=${this._onUndo}
        >
          Undo
        </button>
        <span data-value="undo">${a?"Puts back what the room had before the last apply":"Nothing to undo"}</span>
      </div>
      <p role="status" data-done>${this._done}</p>
      <p role="alert" data-command-refusal>${this._commandRefusal?`Refused: ${this._commandRefusal}`:c}</p>
    `}render(){let e=this.room;return e?n`
      <h2>Correction of ${e.name}</h2>
      <h3>Measure this room</h3>
      ${this._walk()} ${this._held()}
    `:n`<p role="status" data-missing>
        ${this.known?`This server has no room "${this.roomId}".`:"Reading this server's rooms."}
      </p>`}};customElements.define("chorus-room-correction",jt);var qt="room-correction";k({id:qt,path:"rooms/:room/correction",title:({room:s},e)=>`Correction of ${E(e.rooms,s)?.name??s}`,render:({room:s},{view:e,store:t})=>n`
    <chorus-room-correction
      .room=${E(e.rooms,s)}
      .roomId=${s}
      .known=${e.state!==null}
      .store=${t}
    ></chorus-room-correction>
  `});var Bt=s=>`sound:${s}`,aa=[{field:"bass",name:"Bass"},{field:"treble",name:"Treble"}],Ao=[{field:"loudness",name:"Loudness",says:"Fuller bass and treble at low volume"},{field:"night",name:"Night mode",says:"Loud passages held down, quiet ones brought up"},{field:"speech",name:"Speech enhancement",says:"Voices brought forward"}],Eo=s=>`${s>0?"+":""}${s} dB`,Wt=class extends v{static properties={room:{attribute:!1},roomId:{type:String},known:{type:Boolean},refusal:{type:String},refusalField:{type:String},_dragged:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    /* A slider keeps a width a finger can travel: in a narrow screen, or at
     * the kiosk's sizes, the row wraps and the slider takes a line. */
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.room=null,this.roomId="",this.known=!1,this.refusal="",this.refusalField="",this._dragged={},this._held=new Set}_slider(e){return this.renderRoot.querySelector(`input[data-field="${e}"]`)}updated(e){if(!this.room)return;let t=e.has("refusal")&&!!this.refusal;t&&Object.keys(this._dragged).length>0&&(this._dragged={});for(let{field:r}of aa){let a=this._slider(r),o=this.room.sound[r];!a||o===null||(!this._held.has(r)||t)&&(a.value=String(o))}}_ask(e,t){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:Bt(this.room.id),body:pe(this.room.id,{[e]:t})},bubbles:!0,composed:!0}))}_release(e){if(!(e in this._dragged))return;let{[e]:t,...r}=this._dragged;this._dragged=r}_onSliderFocus(e){this._held.add(e.target.dataset.field)}_onSliderBlur(e){let t=e.target.dataset.field;this._held.delete(t),this._release(t);let r=this.room?.sound[t];r!=null&&(e.target.value=String(r))}_onSliderInput(e){this._dragged={...this._dragged,[e.target.dataset.field]:Number(e.target.value)}}_onSliderChange(e){let t=e.target.dataset.field;this._release(t),this._ask(t,Number(e.target.value))}_onSwitch(e){let t=e.currentTarget.dataset.field;this._ask(t,!this.room.sound[t])}_tone({field:e,name:t}){let r=this.room,a=r.sound[e],o=a===null?"Unavailable":Eo(this._dragged[e]??a);return n`
      <div class="row">
        <label for=${e}>${t}</label>
        ${a===null?c:n`<input
              id=${e}
              data-field=${e}
              type="range"
              min=${Q.min}
              max=${Q.max}
              step="1"
              aria-label="${t} for ${r.name}"
              aria-valuetext=${o}
              @focus=${this._onSliderFocus}
              @blur=${this._onSliderBlur}
              @input=${this._onSliderInput}
              @change=${this._onSliderChange}
            />`}
        <span class="figure" data-value=${e}>${o}</span>
      </div>
    `}_switch({field:e,name:t,says:r}){let a=this.room,o=a.sound[e];return n`
      <div class="row">
        <button
          type="button"
          data-field=${e}
          aria-label="${t} for ${a.name}"
          aria-pressed=${o===!0?"true":"false"}
          ?disabled=${o===null}
          @click=${this._onSwitch}
        >
          ${t}
        </button>
        <span data-value=${e}>${o===null?"Unavailable":o?"On":"Off"}</span>
        <p>${r}</p>
      </div>
    `}render(){let e=this.room;if(!e)return n`<p role="status" data-missing>
        ${this.known?`This server has no room "${this.roomId}".`:"Reading this server's rooms."}
      </p>`;let t=this.refusal?`Refused${this.refusalField?` (${this.refusalField})`:""}: ${this.refusal}`:c;return n`
      <h2>Sound of ${e.name}</h2>
      ${aa.map(r=>this._tone(r))} ${Ao.map(r=>this._switch(r))}
      <p role="alert" data-refusal-field=${this.refusalField||c}>${t}</p>
    `}};customElements.define("chorus-room-sound",Wt);var Ht="room-sound";k({id:Ht,path:"rooms/:room/sound",title:({room:s},e)=>`Sound of ${E(e.rooms,s)?.name??s}`,render:({room:s},{view:e,refusals:t,refusalFields:r})=>n`
    <chorus-room-sound
      .room=${E(e.rooms,s)}
      .roomId=${s}
      .known=${e.state!==null}
      .refusal=${t[Bt(s)]??""}
      .refusalField=${r[Bt(s)]??""}
    ></chorus-room-sound>
  `});var Vt=s=>`theater:${s}`,To=s=>`${s>0?"+":""}${s} ms`,Oo=s=>`${s>0?"+":""}${Ge(s)} dB`,Y={av_trim_ms:{name:"A/V trim",range:ee,scale:1,step:1,held:s=>s.theater.avTrimMs,words:To,command:(s,e)=>Ve(s.id,e)},crossover_hz:{name:"Crossover",range:Je,scale:1,step:1,held:s=>s.theater.bass.crossoverHz,words:s=>`${s} Hz`,command:(s,e)=>me(s.id,{crossover_hz:e})},sub_level_db:{name:"Sub level",range:Ke,scale:100,step:.5,held:s=>s.theater.bass.subLevel,words:Oo,command:(s,e)=>me(s.id,{sub_level_db:e})}},Co={off:"Off",ambient:"Ambient"},No={normal:"Normal",inverted:"Inverted"},Jt=class extends v{static properties={room:{attribute:!1},roomId:{type:String},known:{type:Boolean},inputs:{attribute:!1},rooms:{attribute:!1},groups:{attribute:!1},refusals:{attribute:!1},refusalField:{type:String},_dragged:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3 {
      margin-top: var(--surface-gap);
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    chorus-autoplay {
      margin-top: var(--surface-gap);
    }
    /* A slider keeps a width a finger can travel: in a narrow screen, or at
     * the kiosk's sizes, the row wraps and the slider takes a line. */
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label,
    .name {
      min-width: var(--label-min-width);
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.room=null,this.roomId="",this.known=!1,this.inputs=[],this.rooms=[],this.groups=[],this.refusals={},this.refusalField="",this._dragged={},this._held=new Set,this._shownRefusal=""}get _refusal(){return this.room&&this.refusals?.[Vt(this.room.id)]||""}_position(e,t){return String(t/Y[e].scale)}updated(){if(!this.room)return;let e=this._refusal,t=!!e&&e!==this._shownRefusal;this._shownRefusal=e,t&&Object.keys(this._dragged).length>0&&(this._dragged={});for(let r of this.renderRoot.querySelectorAll("input[data-field]")){let a=r.dataset.field,o=Y[a].held(this.room);o!==null&&(!this._held.has(a)||t)&&(r.value=this._position(a,o))}}_send(e){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:Vt(this.room.id),body:e},bubbles:!0,composed:!0}))}_release(e){if(!(e in this._dragged))return;let{[e]:t,...r}=this._dragged;this._dragged=r}_read(e){return Math.round(Number(e.value)*Y[e.dataset.field].scale)}_onSliderFocus(e){this._held.add(e.target.dataset.field)}_onSliderBlur(e){let t=e.target.dataset.field;this._held.delete(t),this._release(t);let r=this.room?Y[t].held(this.room):null;r!==null&&(e.target.value=this._position(t,r))}_onSliderInput(e){this._dragged={...this._dragged,[e.target.dataset.field]:this._read(e.target)}}_onSliderChange(e){let t=e.target.dataset.field;this._release(t),this._send(Y[t].command(this.room,this._read(e.target)))}_onNudge(e){let t=this.room.theater.avTrimMs;t!==null&&this._send(Ve(this.room.id,t+Number(e.currentTarget.dataset.nudge)))}_onUpmix(e){this._send(pe(this.room.id,{tv_upmix:e.currentTarget.dataset.choice}))}_onPolarity(e){this._send(me(this.room.id,{sub_polarity:e.currentTarget.dataset.choice}))}_slider(e){let t=this.room,{name:r,range:a,scale:o,step:i,held:u,words:l}=Y[e],h=u(t),f=h===null?"Unavailable":l(this._dragged[e]??h);return n`
      <div class="row">
        <label for=${e}>${r}</label>
        ${h===null?c:n`<input
              id=${e}
              data-field=${e}
              type="range"
              min=${a.min/o}
              max=${a.max/o}
              step=${i}
              aria-label="${r} for ${t.name}"
              aria-valuetext=${f}
              @focus=${this._onSliderFocus}
              @blur=${this._onSliderBlur}
              @input=${this._onSliderInput}
              @change=${this._onSliderChange}
            />`}
        <span class="figure" data-value=${e}>${f}</span>
      </div>
    `}_nudges(){let e=this.room,t=e.theater.avTrimMs,r=(a,o,i)=>n`
      <button
        type="button"
        data-nudge=${a}
        aria-label="A/V trim 1 ms ${o} for ${e.name}"
        ?disabled=${t===null||t+a<ee.min||t+a>ee.max}
        @click=${this._onNudge}
      >
        ${i}
      </button>
    `;return n`<div class="row">${r(-1,"earlier","1 ms earlier")} ${r(1,"later","1 ms later")}</div>`}_choice({field:e,name:t,words:r,names:a,held:o,onChoose:i}){let u=this.room;return n`
      <div class="row" role="group" aria-label="${t} for ${u.name}">
        <span class="name">${t}</span>
        ${r.map(l=>n`
            <button
              type="button"
              data-choice=${l}
              data-of=${e}
              aria-label="${t} ${a[l].toLowerCase()} for ${u.name}"
              aria-pressed=${o===l?"true":"false"}
              ?disabled=${o===null}
              @click=${i}
            >
              ${a[l]}
            </button>
          `)}
        <span data-value=${e}>${o===null?"Unavailable":a[o]??o}</span>
      </div>
    `}_bass(){let{bass:e}=this.room.theater;return e.active?n`
      ${this._slider("crossover_hz")} ${this._slider("sub_level_db")}
      ${this._choice({field:"sub_polarity",name:"Sub polarity",words:vr,names:No,held:e.subPolarity,onChoose:this._onPolarity})}
    `:n`<p data-no-sub>This room's set has no sub, so there is no bass management to set.</p>`}render(){let e=this.room;if(!e)return n`<p role="status" data-missing>
        ${this.known?`This server has no room "${this.roomId}".`:"Reading this server's rooms."}
      </p>`;let t=e.theater;if(!t.offered)return n`
        <h2>Theater of ${e.name}</h2>
        <p role="status" data-none>This room has no TV input and no theater set, so it has no theater settings.</p>
      `;let r=this._refusal,a=r?`Refused${this.refusalField?` (${this.refusalField})`:""}: ${r}`:c;return n`
      <h2>Theater of ${e.name}</h2>
      <h3>A/V trim</h3>
      <p>Later delays this room's TV sound; earlier brings it forward.</p>
      ${this._slider("av_trim_ms")} ${this._nudges()}
      <chorus-autoplay
        tv
        .rows=${this.inputs??[]}
        .rooms=${this.rooms}
        .groups=${this.groups}
        .refusals=${this.refusals}
        .home=${{id:e.id,name:e.name}}
      ></chorus-autoplay>
      <h3>TV upmix</h3>
      <p>
        What the surround speakers of a theater set play from a TV in stereo: nothing, or an ambient
        surround.${t.surrounds?c:" This room's set has no surround speakers now."}
      </p>
      ${this._choice({field:"tv_upmix",name:"TV upmix",words:gr,names:Co,held:t.tvUpmix,onChoose:this._onUpmix})}
      <h3>Bass management</h3>
      ${this._bass()}
      <p role="alert" data-refusal-field=${this.refusalField||c}>${a}</p>
    `}};customElements.define("chorus-room-theater",Jt);var Kt="room-theater",oa=s=>s.map(({id:e,name:t})=>({id:e,name:t}));function Ro(s,e){if(!e)return[];let t=new Map(e.theater.tvInputs.map(({input:r,kind:a})=>[r,a]));return At(s).filter(r=>t.has(r.input)).map(r=>({...r,kind:t.get(r.input)}))}k({id:Kt,path:"rooms/:room/theater",title:({room:s},e)=>`Theater of ${E(e.rooms,s)?.name??s}`,render:({room:s},{view:e,refusals:t,refusalFields:r})=>n`
    <chorus-room-theater
      .room=${E(e.rooms,s)}
      .roomId=${s}
      .known=${e.state!==null}
      .inputs=${Ro(e,E(e.rooms,s))}
      .rooms=${oa(e.rooms)}
      .groups=${oa((e.groups??[]).filter(a=>a.kind==="saved"))}
      .refusals=${t}
      .refusalField=${r[Vt(s)]??""}
    ></chorus-room-theater>
  `});var Yt=s=>`name:${s}`,zo={FL:"Front left",FR:"Front right",FC:"Centre",LFE:"Subwoofer",BL:"Rear left",BR:"Rear right",SL:"Surround left",SR:"Surround right"},Mo=s=>`${Math.round(s/10)}%`,Gt=class extends v{static properties={room:{attribute:!1},inputs:{attribute:!1},refusal:{type:String},nameRefusal:{type:String},places:{attribute:!1},place:{type:String},_dragged:{state:!0},_naming:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    /* The name and the room's controls. In a narrow card (a phone, a kiosk's
     * sizes) the controls that do not fit beside the name take a further
     * line: the card is never wider than its column. */
    .head {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
    }
    /* A name that is one long word takes a line of its own and breaks in it;
     * the words of any other stay whole. */
    .head h2 {
      flex: 1;
      max-width: 100%;
      overflow-wrap: break-word;
    }
    .handle {
      cursor: grab;
      touch-action: none;
      user-select: none;
    }
    select {
      flex: 1;
      min-width: var(--shrink-min);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    h3 {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    .row {
      display: flex;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
    }
    label {
      min-width: var(--label-min-width);
    }
    /* The slider keeps a width a finger can travel: in a narrow card, or at
     * the kiosk's sizes, the row wraps and the slider takes a line. */
    .row {
      flex-wrap: wrap;
    }
    input[type="range"] {
      flex: 1 1 var(--slider-min-width);
      min-width: var(--slider-min-width);
      height: var(--control-size);
      margin: var(--reset-margin);
      accent-color: var(--accent);
    }
    .figure {
      min-width: var(--figure-min-width);
      font-family: var(--face-figure);
      text-align: end;
    }
    button {
      min-width: var(--control-basis);
      height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    button[aria-pressed="true"] {
      background: var(--control-selected-fill);
      color: var(--control-selected-ink);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    /* A link to a further screen is a control like the buttons beside it. */
    a {
      display: inline-flex;
      box-sizing: border-box;
      align-items: center;
      justify-content: center;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      text-decoration: none;
    }
    a:focus-visible,
    input:focus-visible,
    select:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      margin: var(--reset-margin);
      color: var(--bad);
    }
  `;constructor(){super(),this.room=null,this.inputs=[],this.refusal="",this.nameRefusal="",this._naming=!1,this.places=[],this.place="alone",this._dragged=null,this._sliderHeld=!1}get _slider(){return this.renderRoot.querySelector("input[type=range]")}updated(e){let t=this._list;t&&(t.value=this.place);let r=this._slider;if(!r||this.room.volume===null)return;let a=e.has("refusal")&&!!this.refusal;a&&(this._dragged=null),(!this._sliderHeld||a)&&(r.value=String(this.room.volume))}_ask(e){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{room:this.room.id,body:e},bubbles:!0,composed:!0}))}_onSliderFocus(){this._sliderHeld=!0}_onSliderBlur(){this._sliderHeld=!1,this._dragged=null,this.room.volume!==null&&(this._slider.value=String(this.room.volume))}_onSliderInput(e){this._dragged=Number(e.target.value)}_onSliderChange(e){this._dragged=null,this._ask(dr(this.room.id,Number(e.target.value)))}get _list(){return this.renderRoot.querySelector("select")}_onPlace(e){let t=e.target.value;if(e.target.value=this.place,t===this.place)return;let r=Os(t);r&&this.dispatchEvent(new CustomEvent("chorus-move",{detail:{room:this.room.id,destination:r},bubbles:!0,composed:!0}))}_onHandle(){this._list?.focus()}_onMute(){this._ask(ur(this.room.id,!this.room.muted))}_onRename(){this._naming&&this.renderRoot.querySelector("chorus-name-form")?.focus(),this._naming=!0}_onName(e){let{name:t,done:r}=e.detail;this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:Yt(this.room.id),body:cr(this.room.id,t),done:r},bubbles:!0,composed:!0}))}_onNameClose(){this._naming=!1,this.renderRoot.querySelector("[data-rename]")?.focus()}render(){let e=this.room;if(!e)return c;let t=e.volume===null?"Unavailable":Mo(this._dragged??e.volume);return n`
      <div class="head">
        <h2>${e.name}</h2>
        <button
          type="button"
          class="handle"
          data-drag-room=${e.id}
          aria-label="Move ${e.name}"
          title="Drag onto a room or a group, or press to choose from the list"
          @click=${this._onHandle}
        >
          Move
        </button>
        <button
          type="button"
          data-rename
          aria-label="Rename ${e.name}"
          aria-expanded=${this._naming?"true":"false"}
          @click=${this._onRename}
        >
          Rename
        </button>
        <a href=${A(Ht,{room:e.id})} data-route aria-label="Sound for ${e.name}">Sound</a>
        <a href=${A(Lt,{room:e.id})} data-route aria-label="Limits for ${e.name}">Limits</a>
        <a href=${A(qt,{room:e.id})} data-route aria-label="Correction for ${e.name}">Correction</a>
        ${e.theater?.offered?n`<a href=${A(Kt,{room:e.id})} data-route aria-label="Theater for ${e.name}">Theater</a>`:c}
      </div>
      ${this._naming?n`<chorus-name-form
            .start=${e.name}
            .held=${e.name}
            .label=${`New name for ${e.name}`}
            .actionLabel=${`Save the new name of ${e.name}`}
            .cancelLabel=${`Keep the name ${e.name}`}
            .refusal=${this.nameRefusal}
            @chorus-name=${this._onName}
            @chorus-name-close=${this._onNameClose}
          ></chorus-name-form>`:c}
      ${e.bond.length===0?c:n`
            <h3 id="bond">Bonded set</h3>
            <ul aria-labelledby="bond">
              ${e.bond.map(r=>n`<li data-endpoint=${r.endpoint} data-role=${r.role}>
                    ${zo[r.role]??r.role}: ${r.name}
                  </li>`)}
            </ul>
          `}
      ${e.source?n`<chorus-playing
            .target=${e.id}
            .name=${e.name}
            .source=${e.source}
            .nowPlaying=${e.nowPlaying}
            .inputs=${this.inputs}
            pick
          ></chorus-playing>`:c}
      <div class="row">
        <label for="volume">Volume</label>
        ${e.volume===null?c:n`<input
              id="volume"
              type="range"
              min="0"
              max="1000"
              step="1"
              aria-label="Volume for ${e.name}"
              aria-valuetext=${t}
              @focus=${this._onSliderFocus}
              @blur=${this._onSliderBlur}
              @input=${this._onSliderInput}
              @change=${this._onSliderChange}
            />`}
        <span class="figure" data-volume>${t}</span>
      </div>
      <div class="row">
        <button
          type="button"
          aria-label="Mute ${e.name}"
          aria-pressed=${e.muted===!0?"true":"false"}
          ?disabled=${e.muted===null}
          @click=${this._onMute}
        >
          Mute
        </button>
        <span data-mute>${e.muted===null?"Unavailable":e.muted?"Muted":"Not muted"}</span>
      </div>
      <div class="row">
        <label for="place">Plays with</label>
        <select id="place" aria-label="Group for ${e.name}" @change=${this._onPlace}>
          ${this.places.map(r=>n`<option value=${r.value} ?selected=${r.value===this.place}>${r.label}</option>`)}
        </select>
      </div>
      <p role="alert">${this.refusal?`Refused: ${this.refusal}`:c}</p>
    `}};customElements.define("chorus-room-card",Gt);var Xt=class extends v{static properties={rooms:{attribute:!1},status:{type:String},inputs:{attribute:!1},refusals:{attribute:!1},groups:{attribute:!1},moving:{attribute:!1},over:{attribute:!1}};static styles=_`
    :host {
      display: block;
    }
    ul {
      display: flex;
      flex-direction: column;
      gap: var(--surface-gap);
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    p[data-status="lost"],
    p[data-status="signed-out"] {
      color: var(--warn);
    }
    li[data-moving] {
      border-radius: var(--surface-radius);
      outline: var(--stroke-1) dashed var(--border);
      outline-offset: var(--focus-ring-offset);
    }
    li[data-over] {
      border-radius: var(--surface-radius);
      outline: var(--focus-ring-width) solid var(--accent);
      outline-offset: var(--focus-ring-offset);
    }
    code {
      font-family: var(--face-figure);
      font-size: var(--code-size);
    }
  `;constructor(){super(),this.rooms=null,this.inputs=[],this.status="connecting",this.refusals={},this.groups=[],this.moving=null,this.over=null}_statusText(){return this.status==="signed-out"?this.rooms===null?"":"This is the last known state.":this.status==="lost"?this.rooms===null?"The server cannot be reached.":"Connection lost. This is the last known state.":this.rooms===null?"Reading this server's rooms.":""}render(){let e=this.rooms,t=this.groups??[],r=this.over;return n`
      <p role="status" data-status=${this.status}>${this._statusText()}</p>
      ${e!==null&&e.length===0?n`<p data-empty>
            No rooms yet. Start the server with one <code>--zone</code> for each room.
          </p>`:c}
      <ul>
        ${B(e??[],a=>a.id,a=>n`<li
              data-room=${a.id}
              data-drop="room"
              data-drop-id=${a.id}
              ?data-moving=${this.moving?.id===a.id}
              ?data-over=${r?.kind==="room"&&r.id===a.id&&this.moving?.id!==a.id}
            >
              <chorus-room-card
                .room=${a}
                .inputs=${this.inputs}
                .refusal=${this.refusals[a.id]??""}
                .nameRefusal=${this.refusals[Yt(a.id)]??""}
                .places=${Ns(a,e,t)}
                .place=${Cs(a,t)}
              ></chorus-room-card>
            </li>`)}
      </ul>
    `}};customElements.define("chorus-rooms",Xt);var ia=s=>`input:${s}`,Io={"line-in":"Line-in",streamer:"Network streamer"},Lo={optical:"Optical",hdmi_arc:"HDMI ARC"},Qt=class extends v{static properties={inputs:{attribute:!1},refusals:{attribute:!1},_drafts:{state:!0},_removing:{state:!0}};_removed=null;static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
      overflow-wrap: anywhere;
    }
    h2:focus {
      outline: none;
    }
    h3 {
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
      color: var(--muted);
      font-size: var(--meta-size);
    }
    [data-id] {
      font-family: var(--font-mono);
      overflow-wrap: anywhere;
    }
    [data-remove-question] {
      margin-top: var(--surface-gap);
    }
    [data-problem] {
      color: var(--warn);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
      margin-top: var(--surface-gap);
    }
    label {
      min-width: var(--label-min-width);
    }
    button,
    select,
    input {
      box-sizing: border-box;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    select,
    input {
      flex: 1 1 var(--control-basis);
      min-width: var(--shrink-min);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    button[data-remove="yes"] {
      border-color: var(--bad);
      color: var(--bad);
    }
    select:focus-visible,
    input:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.inputs=null,this.refusals={},this._drafts={},this._removing=null}willUpdate(e){!e.has("inputs")||this._removing===null||this._input(this._removing).name===null&&(this._removing=null)}updated(){if(this._removed!==null&&this._input(this._removed).name===null){let e=this._listed().some(t=>t.id===this._removed);this._removed=null,!e&&Pe()&&this.renderRoot.querySelector("h2")?.focus({preventScroll:!0})}for(let e of this.renderRoot.querySelectorAll("select[data-input]")){let{role:t}=this._shown(this._input(e.dataset.input));e.value!==t&&(e.value=t)}}_input(e){return(this.inputs??[]).find(t=>t.id===e)??{id:e,name:null,role:null,offered:!1,kind:null}}_listed(){let e=this.inputs??[],t=new Set(e.map(a=>a.id)),r=Object.keys(this._drafts).filter(a=>!t.has(a));return r.length===0?e:[...e,...r.map(a=>this._input(a))].sort((a,o)=>a.id<o.id?-1:1)}_shown(e){let t=this._drafts[e.id]??{};return{name:t.name??e.name??"",role:t.role??e.role??be[0]}}_ready(e){let{name:t,role:r}=this._shown(e);return G(t)&&(N(t)!==e.name||r!==e.role)}_drop(e){let{[e]:t,...r}=this._drafts;this._drafts=r}_ask(e,t,r){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:ia(e),body:t,done:r},bubbles:!0,composed:!0}))}_change(e,t){let r={...this._drafts[e],...t},a=this._input(e),{name:o,role:i}={...this._shown(a),...t};(this.inputs??[]).includes(a)&&o===(a.name??"")&&i===(a.role??be[0])?this._drop(e):this._drafts={...this._drafts,[e]:r}}_onName(e){this._change(e.target.dataset.input,{name:e.target.value})}_onRole(e){this._change(e.target.dataset.input,{role:e.target.value})}_save(e){let t=this._input(e);if(!this._ready(t))return;let r=this._drafts[e],{name:a,role:o}=this._shown(t);this._ask(e,Ze(e,N(a),o),i=>{i&&this._drafts[e]===r&&this._drop(e)})}_onSave(e){this._save(e.currentTarget.dataset.input)}_onKey(e){e.key!=="Enter"||e.isComposing||(e.preventDefault(),this._save(e.target.dataset.input))}async _onRemove(e){let{input:t,remove:r}=e.currentTarget.dataset;if(this._removing=r==="ask"?t:null,r==="yes"){let o=this._drafts[t];this._ask(t,Ze(t,""),i=>{i&&(this._drafts[t]===o&&this._drop(t),this._removed=t,this.requestUpdate())})}await this.updateComplete,[...this.renderRoot.querySelectorAll("li[data-input]")].find(o=>o.dataset.input===t)?.querySelector(r==="ask"?'[data-remove="no"]':'[data-remove="ask"]')?.focus()}_remove({id:e,name:t}){return t===null||this._removing===e?c:n`<button type="button" data-input=${e} data-remove="ask" aria-label="Remove the label ${t}" @click=${this._onRemove}>
      Remove label
    </button>`}_question({id:e,name:t,role:r}){return t===null||this._removing!==e?c:n`
      <p id="question-${e}" data-remove-question>
        Remove the label ${t}? The input is then called ${e}.
        ${r==="streamer"?"With no autoplay rule, it no longer plays by itself when its signal appears.":c}
      </p>
      <div class="row">
        <button type="button" data-input=${e} data-remove="yes" aria-label="Yes, remove the label ${t}" aria-describedby="question-${e}" @click=${this._onRemove}>
          Yes, remove it
        </button>
        <button type="button" data-input=${e} data-remove="no" aria-label="Keep the label ${t}" aria-describedby="question-${e}" @click=${this._onRemove}>
          Keep it
        </button>
      </div>
    `}_row(e){let{id:t,offered:r,kind:a}=e,o=e.name??t,{name:i,role:u}=this._shown(e),l=de(i),h=this.refusals?.[ia(t)]??"";return n`
      <li data-input=${t}>
        <h3>${o}</h3>
        ${e.name===null?c:n`<p data-id>${t}</p>`}
        ${a?n`<p data-kind>${Lo[a]??a}</p>`:c}
        ${r?c:n`<p data-absent>Not offered now: its speaker is not connected.</p>`}
        <div class="row">
          <label for="name-${t}">Name</label>
          <input
            id="name-${t}"
            type="text"
            autocomplete="off"
            data-input=${t}
            aria-label="Name of input ${o}"
            aria-describedby="about-${t}"
            aria-invalid=${l?"true":"false"}
            .value=${i}
            @input=${this._onName}
            @keydown=${this._onKey}
          />
        </div>
        <p id="about-${t}" role="status" ?data-problem=${!!l}>${l||c}</p>
        <div class="row">
          <label for="role-${t}">Wired to it</label>
          <select id="role-${t}" data-input=${t} aria-label="What is wired to input ${o}" @change=${this._onRole}>
            ${be.map(f=>n`<option value=${f} ?selected=${f===u}>${Io[f]}</option>`)}
          </select>
        </div>
        ${u==="streamer"?n`<p data-streamer>
              It plays in its speaker's room by itself when its signal appears, unless it has an autoplay rule.
            </p>`:c}
        <div class="row">
          <button type="button" data-input=${t} aria-label="Save the label of ${o}" ?disabled=${!this._ready(e)} @click=${this._onSave}>
            Save label
          </button>
          ${this._remove(e)}
        </div>
        ${this._question(e)}
        <p role="alert">${h?`Refused: ${h}`:c}</p>
      </li>
    `}render(){if(this.inputs===null)return n`<p role="status" data-missing>Reading this server's inputs.</p>`;let e=this._listed();return n`
      <h2 tabindex="-1">Inputs</h2>
      <p>Name an input for what is plugged into it. The rooms, the groups, the alarms and autoplay then call it that.</p>
      ${e.length===0?n`<p role="status" data-none>This server offers no input now, and none has a label.</p>`:n`<ul aria-label="Inputs">
            ${B(e,t=>t.id,t=>this._row(t))}
          </ul>`}
    `}};customElements.define("chorus-inputs",Qt);var Zt="inputs";k({id:Zt,path:"inputs",title:()=>"Inputs",render:(s,{view:e,refusals:t})=>n`
    <chorus-inputs .inputs=${e.state===null?null:ft(e.state)} .refusals=${t}></chorus-inputs>
  `});var er="chorus-setup-",tr=6,Po=12,Uo=Object.freeze({form:"GET /",takes:"POST /join",title:"chorus speaker setup"}),Fo=Object.freeze([{id:"power",title:"Switch the speaker on",text:[`A Wi-Fi speaker that knows no network raises a Wi-Fi access point of its own, named ${er} and ${tr} characters (${er}<${tr} characters>).`,`Its setup secret is ${Po} characters and is the access point's password. The speaker prints it, and the address of its join page, on its serial console when the access point comes up.`]},{id:"access-point",title:"Join the speaker's access point",text:[`In this phone's Wi-Fi settings, join the network ${er}<${tr} characters> with the setup secret as its password. Accept that it has no internet.`,"The phone is then off the house's network, and this page cannot reach the chorus server until it is back. That is expected. Leave this page open."]},{id:"join-page",title:"Open the speaker's join page",text:[`In the phone's browser, open the address the speaker printed (http://<address>/). The speaker serves the page itself, on its access point: it is titled "${Uo.title}" and is a form with two fields.`,"Type the house network's name and its passphrase into that page, and press Join. They go to the speaker and nowhere else: this app never asks for them. The network has to be on 2.4 GHz and have a passphrase; the speaker refuses an open network.",'The page answers "Received". If the join fails the access point stays up: join it again and load the page again, and it says why above the form (auth-error for a wrong passphrase, network-not-found for a name it cannot see).']},{id:"return",title:"Come back to the house's network",text:["The speaker takes its access point down and joins the house's network. The phone goes back to the house's network on its own, or join it again in the Wi-Fi settings.","When the speaker reaches the chorus server it is adopted, and this page says so by itself. There is nothing to press."]}]);function Do(s,e){let t=new Set(s??[]);return(e??[]).filter(r=>!t.has(r.id))}var sr="chorus-speaker-setup";function jo(s){try{let e=JSON.parse(s?.getItem(sr)??"null");return Array.isArray(e)&&e.every(t=>typeof t=="string")?e:null}catch{return null}}function rr(s,e){try{e===null?s?.removeItem(sr):s?.setItem(sr,JSON.stringify(e))}catch{}}var qo=()=>{try{return globalThis.sessionStorage??null}catch{return null}},ar=class extends v{static properties={speakers:{attribute:!1},status:{type:String},back:{type:String},storage:{attribute:!1},_baseline:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3 {
      font-size: var(--body-size);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ol {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li,
    [data-done],
    [role="status"] {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    li p + p {
      margin-top: var(--control-pad-y);
    }
    [role="status"] {
      font-size: var(--body-size);
    }
    [data-away] {
      color: var(--warn);
    }
    [data-done] p:first-of-type {
      color: var(--ok);
      font-size: var(--body-size);
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      margin-top: var(--surface-gap);
    }
    button,
    a {
      display: inline-flex;
      box-sizing: border-box;
      align-items: center;
      justify-content: center;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
      text-decoration: none;
    }
    button:focus-visible,
    a:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
  `;constructor(){super(),this.speakers=null,this.status="connecting",this.back="#/",this.storage=qo(),this._baseline=null}willUpdate(){!this.isConnected||this._baseline!==null||!Array.isArray(this.speakers)||(this._baseline=jo(this.storage)??this.speakers.map(e=>e.id),rr(this.storage,this._baseline))}disconnectedCallback(){super.disconnectedCallback(),rr(this.storage,null),this._baseline=null}_onAgain(){Array.isArray(this.speakers)&&(this._baseline=this.speakers.map(e=>e.id),rr(this.storage,this._baseline))}_status(e){return e.length>0?c:this.status==="lost"||this.status==="signed-out"?n`<p role="status" data-away>
        ${this.status==="signed-out"?"Signed out of the chorus server: sign in again to go on.":"This page cannot reach the chorus server now. That is expected while the phone is on the speaker's access point: it goes on by itself when the phone is back on the house's network."}
      </p>`:this._baseline===null?n`<p role="status" data-waiting>Reading this server's speakers.</p>`:n`<p role="status" data-waiting>
      Waiting for a new speaker. This page goes on by itself when one is adopted.
    </p>`}_done(e){return e.length===0?c:n`
      <div data-done role="status">
        ${e.map(t=>n`<p data-arrived=${t.id}>${t.name} (${t.id}) joined and was adopted.</p>`)}
        <p>It has no name of its own and is in no room yet.</p>
        <div class="row">
          <a href=${this.back} data-route aria-label="Name the new speaker and give it a room">Name it and give it a room</a>
          <button type="button" aria-label="Set up another speaker" @click=${this._onAgain}>Set up another</button>
        </div>
      </div>
    `}render(){let e=this._baseline===null?[]:Do(this._baseline,this.speakers);return n`
      <h2>Set up a Wi-Fi speaker</h2>
      <p>
        A compact Wi-Fi speaker learns the house's network from a phone, on a page the speaker serves itself. This app
        says the steps and watches for the speaker; it never asks for the network's passphrase.
      </p>
      ${this._done(e)}
      <ol aria-label="Steps" ?data-complete=${e.length>0}>
        ${Fo.map((t,r)=>n`
            <li data-step=${t.id}>
              <h3>${r+1}. ${t.title}</h3>
              ${t.text.map(a=>n`<p>${a}</p>`)}
            </li>
          `)}
      </ol>
      ${this._status(e)}
    `}};customElements.define("chorus-speaker-setup",ar);var na=s=>`speaker:${s}`,la="firmware",Bo={wired:"Wired",wireless:"Wi-Fi"},da=["requested","receiving","verified","pending_verify"],Wo=["requested","receiving"];function Ho(s){let e=s.imageVersion?`version ${s.imageVersion}`:"";return s.image?e?`image ${s.image} (${e})`:`image ${s.image}`:e||"an image"}function Vo(s){let e=Ho(s),t=s.version?`version ${s.version}`:"the version it ran before";switch(s.state){case"idle":return"No install is in progress.";case"requested":return`Install requested: the server is offering ${e} to the speaker.`;case"receiving":return`Receiving ${e}: ${s.received} of ${s.size} bytes.`;case"verified":return`Written and checked: ${e}. The speaker restarts into it.`;case"pending_verify":return`On trial: the speaker runs ${t} and has not confirmed it yet.`;case"confirmed":return`Installed: ${e} confirmed itself, and the speaker runs ${t}.`;case"rolled_back":return`Rolled back: ${e} did not confirm, and the speaker runs ${t} again. Nothing retries it.`;case"refused":return`Refused by the speaker: ${e} was not installed.`;case"interrupted":return`Interrupted: the install of ${e} did not finish and is not resumed. Install again to start over.`;case"cancelled":return`Cancelled: the install of ${e} was abandoned.`;default:return`Firmware state: ${s.state}.`}}var or=class extends v{static properties={speakers:{attribute:!1},keyChanges:{attribute:!1},rooms:{attribute:!1},images:{attribute:!1},refusals:{attribute:!1},setup:{type:String},_drafts:{state:!0},_forgetting:{state:!0},_installing:{state:!0}};static styles=_`
    :host {
      display: block;
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
      background: var(--panel);
    }
    h2,
    h3,
    h4 {
      margin: var(--reset-margin);
      font-size: var(--heading-size);
    }
    h3,
    h4 {
      font-size: var(--body-size);
    }
    section {
      margin-top: var(--surface-gap);
    }
    [data-update-available] {
      color: var(--warn);
      font-size: var(--body-size);
    }
    progress {
      flex: 1 1 var(--control-basis);
      min-width: var(--shrink-min);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    ul {
      margin: var(--reset-margin);
      padding: var(--reset-margin);
      list-style: none;
    }
    li {
      margin-top: var(--surface-gap);
      padding: var(--surface-pad);
      border: var(--stroke-1) solid var(--border);
      border-radius: var(--surface-radius);
    }
    li[data-new],
    li[data-key-change] {
      border-color: var(--warn);
    }
    [data-new-mark],
    [data-key-changed] {
      color: var(--warn);
      font-size: var(--body-size);
    }
    dl {
      display: flex;
      flex-wrap: wrap;
      gap: var(--control-pad-y) var(--surface-gap);
      margin: var(--reset-margin);
      font-size: var(--meta-size);
    }
    dl div {
      display: flex;
      gap: var(--control-pad-y);
    }
    dt {
      color: var(--muted);
    }
    dd {
      margin: var(--reset-margin);
      overflow-wrap: anywhere;
    }
    code,
    [data-id] {
      font-family: var(--font-mono);
      overflow-wrap: anywhere;
    }
    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      min-height: var(--control-size);
      margin-top: var(--control-pad-y);
    }
    label {
      min-width: var(--label-min-width);
    }
    button,
    select,
    input,
    a {
      box-sizing: border-box;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    a {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      margin-top: var(--surface-gap);
      text-decoration: none;
    }
    select,
    input {
      flex: 1 1 var(--control-basis);
      min-width: var(--shrink-min);
    }
    button:disabled {
      color: var(--control-disabled-ink);
    }
    button[data-forget="yes"] {
      border-color: var(--bad);
      color: var(--bad);
    }
    select:focus-visible,
    input:focus-visible,
    a:focus-visible,
    button:focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    [role="alert"] {
      color: var(--bad);
      font-size: var(--body-size);
    }
  `;constructor(){super(),this.speakers=null,this.keyChanges=[],this.rooms=[],this.refusals={},this.setup="",this.images=null,this._drafts={},this._forgetting=null,this._installing=null}_speaker(e){return(this.speakers??[]).find(t=>t.id===e)??null}willUpdate(e){if(this._installing!==null&&(e.has("speakers")||e.has("images"))){let r=this._speaker(this._installing.speaker);r&&this._offers(r).some(o=>o.name===this._installing.image)||(this._installing=null)}if(!e.has("speakers"))return;let t=Object.entries(this._drafts).filter(([r,a])=>{let o=this._speaker(r);return o&&!(o.named&&o.name===a.trim())});t.length!==Object.keys(this._drafts).length&&(this._drafts=Object.fromEntries(t)),this._forgetting!==null&&!this._speaker(this._forgetting)&&(this._forgetting=null)}_ask(e,t){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:na(e),body:t},bubbles:!0,composed:!0}))}_onDraft(e){this._drafts={...this._drafts,[e.target.dataset.speaker]:e.target.value}}_name(e){let t=this._speaker(e),r=(this._drafts[e]??t?.name??"").trim();!t||!r||t.named&&r===t.name||this._ask(e,Er(e,r))}_onName(e){this._name(e.currentTarget.dataset.speaker)}_onNameKey(e){e.key==="Enter"&&(e.preventDefault(),this._name(e.target.dataset.speaker))}_onRoom(e){let t=this._speaker(e.target.dataset.speaker),r=e.target.value,a=t?.room??"";e.target.value=a,!(!t||r===a)&&this._ask(t.id,Tr(t.id,r||null))}updated(){for(let e of this.renderRoot.querySelectorAll("select[data-speaker]")){let t=this._speaker(e.dataset.speaker)?.room??"";e.value!==t&&(e.value=t)}}_onForget(e){let{speaker:t,forget:r}=e.currentTarget.dataset;if(r==="ask"){this._forgetting=t;return}this._forgetting=null,r==="yes"&&this._ask(t,Or(t))}_offers(e){let t=e.firmware;return!t||this.images===null||da.includes(t.state)?[]:gs(t,this.images)}_onInstall(e){let{speaker:t,image:r,install:a}=e.currentTarget.dataset;if(a==="ask"){this._installing={speaker:t,image:r};return}let o=this._installing;this._installing=null,!(a!=="yes"||!o||o.speaker!==t||o.image!==r)&&this._ask(t,Cr(t,r))}_onCancelInstall(e){let{speaker:t}=e.currentTarget.dataset;this._ask(t,Nr(t))}_onRescan(){this.dispatchEvent(new CustomEvent("chorus-command",{detail:{subject:la,body:Rr()},bubbles:!0,composed:!0}))}_rooms(e){let t=this.rooms??[],r=e.room===null||t.some(a=>a.id===e.room);return n`
      <option value="" ?selected=${e.room===null}>No room</option>
      ${r?c:n`<option value=${e.room} selected>${e.room} (not on this server now)</option>`}
      ${t.map(a=>n`<option value=${a.id} ?selected=${e.room===a.id}>${a.name}</option>`)}
    `}_forget(e){let{id:t,name:r}=e;return this._forgetting!==t?n`
        <div class="row">
          <button type="button" data-speaker=${t} data-forget="ask" aria-label="Forget ${r}" @click=${this._onForget}>
            Forget
          </button>
        </div>
      `:n`
      <p data-forget-question>
        Forget ${r}? Its name, its room and its pinned key are removed. If it connects again it is adopted as a new
        speaker, whatever key it then offers.
      </p>
      <div class="row">
        <button type="button" data-speaker=${t} data-forget="yes" aria-label="Yes, forget ${r}" @click=${this._onForget}>
          Yes, forget it
        </button>
        <button type="button" data-speaker=${t} data-forget="no" aria-label="Keep ${r}" @click=${this._onForget}>
          Keep it
        </button>
      </div>
    `}_offer(e,t){let{id:r,name:a}=e,o=t.version??"not said";return this._installing?.speaker===r&&this._installing?.image===t.name?n`
      <div data-update=${t.name}>
        <p data-install-question>
          Install image ${t.name} (version ${o}) on ${a} (${r})? It runs version
          ${e.firmware.version??"not said"} now. The image is sent to the speaker, which restarts into it and
          stops playing while it does. If the new version does not confirm itself, the speaker goes back to the one it
          runs now.
        </p>
        <div class="row">
          <button
            type="button"
            data-speaker=${r}
            data-image=${t.name}
            data-install="yes"
            aria-label="Yes, install image ${t.name} on ${a}"
            @click=${this._onInstall}
          >
            Yes, install it
          </button>
          <button
            type="button"
            data-speaker=${r}
            data-image=${t.name}
            data-install="no"
            aria-label="Do not install image ${t.name} on ${a}"
            @click=${this._onInstall}
          >
            Not now
          </button>
        </div>
      </div>
    `:n`
        <div class="row" data-update=${t.name}>
          <span data-update-version>Version ${o}, image ${t.name}</span>
          <button
            type="button"
            data-speaker=${r}
            data-image=${t.name}
            data-install="ask"
            aria-label="Install image ${t.name} (version ${o}) on ${a}"
            ?disabled=${!e.present}
            @click=${this._onInstall}
          >
            Install
          </button>
        </div>
      `}_firmware(e){let t=e.firmware;if(!t)return c;let{id:r,name:a}=e,o=this.images!==null,i=this._offers(e),u=t.state==="receiving"&&t.size>0;return n`
      <section data-firmware aria-label="Firmware of ${a}">
        <h4>Firmware</h4>
        <dl>
          <div>
            <dt>Runs</dt>
            <dd data-value="firmware-version">${t.version??"Not said"}</dd>
          </div>
          <div>
            <dt>Board</dt>
            <dd data-value="firmware-board">${t.board??"Not said"}</dd>
          </div>
          <div>
            <dt>Slot</dt>
            <dd data-value="firmware-slot">${t.slot??"Not said"}</dd>
          </div>
        </dl>
        <p role="status" data-firmware-state=${t.state}>
          ${Vo(t)}
          ${t.reason?n`<span data-firmware-reason>Reason: ${t.reason}.</span>`:c}
        </p>
        ${u?n`<div class="row">
              <progress
                max=${t.size}
                value=${Math.min(t.received,t.size)}
                aria-label="Install progress of ${a}"
              ></progress>
            </div>`:c}
        ${o&&Wo.includes(t.state)?n`<div class="row">
              <button
                type="button"
                data-speaker=${r}
                data-cancel-install
                aria-label="Cancel the install on ${a}"
                @click=${this._onCancelInstall}
              >
                Cancel install
              </button>
            </div>`:c}
        ${o&&t.updateAvailable?n`
              <p data-update-available>Update available</p>
              ${i.map(l=>this._offer(e,l))}
              ${i.length>0&&!e.present?n`<p data-update-absent>The speaker is not connected: it can be installed when it is.</p>`:c}
              ${i.length===0&&!da.includes(t.state)?n`<p data-update-unlisted>
                    The server lists no verified image for this board with another version. Rescan the staged images.
                  </p>`:c}
            `:c}
      </section>
    `}_images(){if(this.images===null)return c;let e=this.refusals?.[la]??"";return n`
      <section data-firmware-images aria-label="Firmware images">
        <h3>Firmware images</h3>
        <p>
          Images are staged as files in the server's firmware directory. Nothing is installed until you press Install
          on a speaker and confirm it.
        </p>
        ${this.images.length===0?n`<p role="status" data-no-images>No image is staged.</p>`:n`<ul aria-label="Staged images">
              ${this.images.map(t=>n`
                  <li data-image=${t.name}>
                    <h4>${t.name}</h4>
                    <dl>
                      <div>
                        <dt>Version</dt>
                        <dd data-value="version">${t.version??"Not read"}</dd>
                      </div>
                      <div>
                        <dt>Board</dt>
                        <dd data-value="board">${t.board??"Not read"}</dd>
                      </div>
                      <div>
                        <dt>Verdict</dt>
                        <dd data-value="verdict">
                          ${t.verified?"Verified":`Refused: ${t.reason??"no reason given"}. It is never offered to a speaker.`}
                        </dd>
                      </div>
                    </dl>
                  </li>
                `)}
            </ul>`}
        <div class="row">
          <button type="button" data-rescan aria-label="Rescan the staged firmware images" @click=${this._onRescan}>
            Rescan
          </button>
        </div>
        <p role="alert">${e?`Refused: ${e}`:c}</p>
      </section>
    `}_row(e){let{id:t,name:r}=e,a=this.refusals?.[na(t)]??"",o=(this.keyChanges??[]).some(l=>l.id===t),i=this._drafts[t],u=(i??r).trim();return n`
      <li data-speaker=${t} ?data-new=${e.isNew}>
        <h3>${r}</h3>
        ${e.isNew?n`<p data-new-mark>New: adopted, not named and in no room yet.</p>`:c}
        ${o?n`<p data-key-changed>A session under this id offered another key and was refused (above).</p>`:c}
        <p data-id>${t}</p>
        <dl>
          <div>
            <dt>Now</dt>
            <dd data-value="present">${e.present?"Connected":"Not connected"}</dd>
          </div>
          <div>
            <dt>Link</dt>
            <dd data-value="link">${Bo[e.link]??"Not reported"}</dd>
          </div>
          <div>
            <dt>Software</dt>
            <dd data-value="software">${e.software??"Not said yet"}</dd>
          </div>
          <div>
            <dt>Key</dt>
            <dd data-value="key">${e.key??"Not known"}</dd>
          </div>
        </dl>
        <div class="row">
          <label for="name-${t}">Name</label>
          <input
            id="name-${t}"
            type="text"
            autocomplete="off"
            data-speaker=${t}
            aria-label="Name of ${r}"
            .value=${i??r}
            @input=${this._onDraft}
            @keydown=${this._onNameKey}
          />
          <button
            type="button"
            data-speaker=${t}
            aria-label="Save the name of ${r}"
            ?disabled=${!u||e.named&&u===r}
            @click=${this._onName}
          >
            Save name
          </button>
        </div>
        <div class="row">
          <label for="room-${t}">Room</label>
          <select id="room-${t}" data-speaker=${t} aria-label="Room of ${r}" @change=${this._onRoom}>
            ${this._rooms(e)}
          </select>
        </div>
        ${this._firmware(e)}
        ${this._forget(e)}
        <p role="alert">${a?`Refused: ${a}`:c}</p>
      </li>
    `}_keyChange(e){let t=this._speaker(e.id);return n`
      <li data-key-change=${e.id}>
        <h3>Refused: ${t?.name??e.id} offered a changed key</h3>
        <p role="alert">
          A session under the id <span data-id>${e.id}</span> offered a key that is not the one this id is pinned
          to. The server refused it, and the pinned key did not move.
        </p>
        <dl>
          <div>
            <dt>Pinned key</dt>
            <dd><code data-value="pinned">${e.pinned??"not known"}</code></dd>
          </div>
          <div>
            <dt>Offered key, refused</dt>
            <dd><code data-value="offered">${e.offered??"not known"}</code></dd>
          </div>
        </dl>
        <p>
          Nothing here accepts the offered key.
          ${t?`If you replaced or wiped this speaker yourself, forget ${t.name} below: its next session is then adopted as a new speaker. If you did not, something else is answering under its id.`:"This id is not among the speakers listed here, so nothing on this screen can forget it."}
        </p>
      </li>
    `}render(){if(this.speakers===null)return n`<p role="status" data-missing>Reading this server's speakers.</p>`;let e=this.keyChanges??[];return n`
      <h2>Speakers</h2>
      <p>A speaker is adopted when it first connects. Name it and put it in a room here.</p>
      ${e.length===0?c:n`<ul aria-label="Changed keys">
            ${e.map(t=>this._keyChange(t))}
          </ul>`}
      ${this.speakers.length===0?n`<p role="status" data-none>This server has adopted no speaker yet.</p>`:n`<ul aria-label="Adopted speakers">
            ${this.speakers.map(t=>this._row(t))}
          </ul>`}
      ${this._images()}
      ${this.setup?n`<a href=${this.setup} data-route aria-label="Set up a Wi-Fi speaker">Set up a Wi-Fi speaker</a>`:c}
    `}};customElements.define("chorus-speakers",or);var De="speakers",ua="speaker-setup";k({id:De,path:"speakers",title:()=>"Speakers",render:(s,{view:e,refusals:t})=>n`
    <chorus-speakers
      .speakers=${e.state===null?null:bt(e.state)}
      .keyChanges=${vs(e.state)}
      .rooms=${e.rooms.map(({id:r,name:a})=>({id:r,name:a}))}
      .images=${fs(e.state)}
      .refusals=${t}
      .setup=${A(ua)}
    ></chorus-speakers>
  `});k({id:ua,path:"speakers/setup",title:()=>"Set up a Wi-Fi speaker",render:(s,{view:e})=>n`
    <chorus-speaker-setup
      .speakers=${e.state===null?null:bt(e.state)}
      .status=${e.status}
      .back=${A(De)}
    ></chorus-speaker-setup>
  `});var ir=class extends v{static properties={mode:{type:String,reflect:!0},layout:{type:String,reflect:!0},store:{attribute:!1},_view:{state:!0},_refusals:{state:!0},_refusalFields:{state:!0},_route:{state:!0},_moving:{state:!0},_over:{state:!0}};static styles=_`
    :host {
      display: block;
    }
    header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--surface-gap);
      padding: var(--surface-pad);
      border-bottom: var(--stroke-1) solid var(--border);
    }
    nav {
      display: flex;
      box-sizing: border-box;
      gap: var(--bar-gap-x);
    }
    nav button {
      box-sizing: border-box;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      font: inherit;
    }
    :focus-visible {
      outline: var(--focus-ring-width) solid var(--focus);
      outline-offset: var(--focus-ring-offset);
    }
    /* A region the navigation went to holds the focus without a ring of its
     * own: what is ringed is the control a person then moves to. */
    section:focus,
    main:focus {
      outline: none;
    }
    section,
    main {
      min-width: var(--shrink-min);
    }

    /* The phone: one column, and the navigation fixed to the bottom edge,
     * under the thumb. The host keeps the bar's height free below the last
     * card, so the bar covers nothing. */
    :host([layout="phone"]) {
      padding-bottom: calc(var(--control-size) + var(--bar-pad-y) + var(--bar-pad-y) + var(--hairline));
    }
    :host([layout="phone"]) nav {
      position: fixed;
      right: var(--reset-margin);
      bottom: var(--reset-margin);
      left: var(--reset-margin);
      z-index: 1;
      padding: var(--bar-pad-y) var(--bar-pad-x);
      border-top: var(--hairline) solid var(--border);
      background: var(--panel);
    }
    :host([layout="phone"]) nav button {
      flex: 1 1 var(--control-basis);
    }

    /* The desktop: the groups, with what each plays, beside the rooms; the
     * header and the signed-out words run across both columns. */
    :host([layout="desktop"]) {
      display: grid;
      grid-template-columns: minmax(var(--surface-column-min), 1fr) minmax(var(--surface-column-min), 2fr);
      align-items: start;
    }
    :host([layout="desktop"]) header,
    :host([layout="desktop"]) [data-signed-out] {
      grid-column: 1 / -1;
    }
    :host([layout="desktop"]) nav {
      margin-left: auto;
    }
    :host([layout="desktop"]) section {
      padding-bottom: var(--surface-pad);
    }
    h1 {
      margin: var(--reset-margin);
      color: var(--wordmark-ink);
      font-size: var(--wordmark-size);
      letter-spacing: var(--tracking-wordmark);
    }
    section,
    main {
      padding: var(--surface-pad);
    }
    /* A further screen: alone on the page, across both columns, under the
     * way back. The link is a control like the navigation's buttons. */
    :host([layout="desktop"]) main[data-screen] {
      grid-column: 1 / -1;
    }
    main[data-screen] {
      display: flex;
      flex-direction: column;
      align-items: stretch;
      gap: var(--surface-gap);
    }
    a[data-route] {
      display: inline-flex;
      box-sizing: border-box;
      align-items: center;
      justify-content: center;
      align-self: start;
      min-width: var(--control-basis);
      min-height: var(--control-size);
      padding: var(--control-pad-y) var(--control-pad-x);
      border: var(--stroke-1) solid var(--control-edge);
      border-radius: var(--control-radius);
      background: var(--control-surface);
      color: var(--control-ink);
      text-decoration: none;
    }
    section {
      padding-bottom: var(--reset-margin);
    }
    /* The home's links to the house-wide screens, under the rooms. */
    .more {
      display: flex;
      flex-wrap: wrap;
      gap: var(--surface-gap);
      margin-top: var(--surface-gap);
    }
    p {
      margin: var(--reset-margin);
      color: var(--muted);
      font-size: var(--meta-size);
    }
    [data-signed-out] {
      padding: var(--surface-pad);
      border-bottom: var(--stroke-1) solid var(--border);
      color: var(--warn);
      font-size: var(--body-size);
    }
    [data-signed-out] a {
      color: var(--link);
    }
    /* A wall tablet: every control at the kiosk's least size, larger text,
     * and nothing of the app around the rooms. The sizes are tokens the
     * elements under this one already read, set anew for them here. Wide, it
     * shows both columns and has nothing to navigate between; narrow, it
     * keeps the bar at the bottom edge. */
    :host([mode="kiosk"]) {
      --control-size: var(--kiosk-control-size);
      --control-basis: var(--kiosk-control-size);
      --control-basis-narrow: var(--kiosk-control-size);
      --body-size: var(--kiosk-body-size);
      --meta-size: var(--kiosk-meta-size);
      --heading-size: var(--kiosk-heading-size);
      font-size: var(--body-size);
    }
    :host([mode="kiosk"]) h1 {
      display: none;
    }
    :host([mode="kiosk"][layout="phone"]) header {
      padding: var(--reset-margin);
      border-bottom-width: var(--reset-margin);
    }
    :host([mode="kiosk"][layout="desktop"]) header {
      display: none;
    }
  `;constructor(){super(),this.mode="app",this.layout="phone",this.store=null,this._view={state:null,rooms:[],groups:[],inputs:[],status:"connecting"},this._refusals={},this._refusalFields={},this._navigation=is(),this._route=this._navigation.route(),this._unroute=null,this._goingTo=null,this.addEventListener("click",e=>this._onLink(e)),this._moving=null,this._over=null,this._unsubscribe=null,this._unwatch=null,this._drag=ss({onStart:e=>{let t=this._room(e);t&&(this._moving={id:e,name:t.name,grouped:!!le(t,this._groups)})},onOver:e=>{let t=this._over;t?.kind===e?.kind&&t?.id===e?.id||(this._over=e)},onEnd:(e,t)=>{this._moving=null,this._over=null,t&&this._move(e,t)}})}get _groups(){return this._view.groups??[]}_room(e){return this._view.rooms.find(t=>t.id===e)??null}willUpdate(e){Js.includes(this.mode)||(this.mode="app"),qs.includes(this.layout)||(this.layout="phone"),e.has("store")&&this._follow()}connectedCallback(){super.connectedCallback(),this._follow(),this._unwatch?.(),this._unwatch=Bs(e=>{this.layout=e}),this._unroute?.(),this._unroute=this._navigation.watch(e=>{e.address!==this._route.address&&(this._route=e)})}updated(e){if(!e.has("_route")||e.get("_route")===void 0)return;let t=this._goingTo;this._goingTo=null;let r=this.renderRoot.querySelector(t==="groups"?"section":"main");r&&(t&&r.scrollIntoView?.({block:"start"}),r.focus?.({preventScroll:!t}))}disconnectedCallback(){super.disconnectedCallback(),this._unsubscribe?.(),this._unsubscribe=null,this._unwatch?.(),this._unwatch=null,this._unroute?.(),this._unroute=null,this._drag.cancel()}_follow(){this._unsubscribe?.(),this._unsubscribe=null,!(!this.store||!this.isConnected)&&(this._unsubscribe=this.store.subscribe(e=>{this._view=e}))}async _send(e,t){if(!this.store)return!1;this._refusals={...this._refusals,[e]:""},this._refusalFields={...this._refusalFields,[e]:""};let r=await this.store.command(t);return r.ok?!0:(this._refusals={...this._refusals,[e]:r.refusal},this._refusalFields={...this._refusalFields,[e]:r.field??""},!1)}_onCommand(e){let{subject:t,room:r,body:a,done:o}=e.detail;this._send(t??r,a).then(i=>o?.(i))}_move(e,t){let r=this._room(e),a=Ts(r,t,this._groups);a&&this._send(e,a)}_onMove(e){this._move(e.detail.room,e.detail.destination)}_onPointerDown(e){this._drag.begin(e)}_onGo(e){let t=e.currentTarget.dataset.go;if(this._route.screen!=="home"){this._goingTo=t,this._navigation.back();return}let r=this.renderRoot.querySelector(t==="rooms"?"main":"section");r&&(r.scrollIntoView?.({block:"start"}),r.focus?.({preventScroll:!0}))}_onLink(e){if(e.defaultPrevented||e.button>0||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey)return;let t=e.composedPath().find(r=>r?.localName==="a"&&r.hasAttribute("data-route"));t&&(e.preventDefault(),t.dataset.route==="back"?this._navigation.back():this._navigation.open(t.getAttribute("href")))}_screen(e){let t=ct(e.screen),r={view:this._view,refusals:this._refusals,refusalFields:this._refusalFields,store:this.store};return n`
      <main
        aria-label=${t.title(e.params,this._view)}
        data-screen=${t.id}
        tabindex="-1"
        @chorus-command=${this._onCommand}
      >
        <a href=${Ne} data-route="back" aria-label="Back to rooms">Back</a>
        ${t.render(e.params,r)}
      </main>
    `}_signedOut(){return this._view.status!=="signed-out"?c:n`
      <p role="alert" data-signed-out>
        Signed out. <a href=${globalThis.location?.href??"./"} aria-label="Sign in">Sign in</a> to go on.
      </p>
    `}render(){return n`
      <header>
        <h1>chorus</h1>
        <nav aria-label="Sections">
          <button type="button" data-go="groups" aria-label="Go to groups" @click=${this._onGo}>Groups</button>
          <button type="button" data-go="rooms" aria-label="Go to rooms" @click=${this._onGo}>Rooms</button>
        </nav>
      </header>
      ${this._signedOut()} ${this._route.screen===Ce.screen?this._home():this._screen(this._route)}
    `}_home(){return n`
      <section
        aria-label="Groups"
        tabindex="-1"
        @chorus-command=${this._onCommand}
        @chorus-move=${this._onMove}
      >
        <chorus-groups
          .groups=${this._view.state===null?null:this._groups}
          .rooms=${this._view.rooms}
          .inputs=${this._view.inputs??[]}
          .refusals=${this._refusals}
          .taken=${_s(this._view.state)}
          .uses=${$s(this._view.state)}
          .moving=${this._moving}
          .over=${this._over}
        ></chorus-groups>
        <p role="status" data-drag>
          ${this._moving?`Moving ${this._moving.name}. Drop it on a room or a group.`:c}
        </p>
      </section>
      <main
        aria-label="Rooms"
        tabindex="-1"
        @chorus-command=${this._onCommand}
        @chorus-move=${this._onMove}
        @pointerdown=${this._onPointerDown}
      >
        <chorus-rooms
          .rooms=${this._view.state===null?null:this._view.rooms}
          .status=${this._view.status}
          .inputs=${this._view.inputs??[]}
          .refusals=${this._refusals}
          .groups=${this._groups}
          .moving=${this._moving}
          .over=${this._over}
        ></chorus-rooms>
        <div class="more">
          <a href=${A(Et)} data-route aria-label="Autoplay rules">Autoplay</a>
          <a href=${A(Zt)} data-route aria-label="Inputs and their names">Inputs</a>
          <a href=${A(kt)} data-route aria-label="Alarms and sleep timers">Alarms</a>
          <a href=${A(De)} data-route aria-label="Speakers and their setup">Speakers</a>
        </div>
        <slot></slot>
      </main>
    `}};customElements.define("chorus-app",ir);var Jo="sw.js";async function ca(s=globalThis.navigator){let e=s?.serviceWorker;if(!e||typeof e.register!="function")return null;try{return await e.register(Jo,{scope:"./",updateViaCache:"none"})}catch{return null}}function ha({navigator:s=globalThis.navigator,document:e=globalThis.document}={}){let t=null;try{t=s?.wakeLock??null}catch{t=null}if(!t||typeof t.request!="function"||typeof e?.addEventListener!="function")return{supported:!1,held:()=>!1,settled:async()=>{},stop:async()=>{}};let r=null,a=null,o=!1,i=async l=>{try{await l.release()}catch{}},u=()=>{o||r||a||e.visibilityState!=="visible"||(a=(async()=>{try{let l=await t.request("screen");if(o){await i(l);return}r=l,l.addEventListener?.("release",()=>{r===l&&(r=null)})}catch{}finally{a=null}})())};return e.addEventListener("visibilitychange",u),u(),{supported:!0,held:()=>r!==null&&r.released!==!0,settled:async()=>{for(;a;)await a},stop:async()=>{for(o=!0,e.removeEventListener("visibilitychange",u);a;)await a;let l=r;r=null,l&&await i(l)}}}var je=document.querySelector("chorus-app");if(je){je.mode=Ks(window.location.search,Gs(window)),je.mode==="kiosk"&&ha();let s=ys(Lr());je.store=s,s.start()}ca();
/*! Bundled license information:

@lit/reactive-element/css-tag.js:
  (**
   * @license
   * Copyright 2019 Google LLC
   * SPDX-License-Identifier: BSD-3-Clause
   *)

@lit/reactive-element/reactive-element.js:
lit-html/lit-html.js:
lit-element/lit-element.js:
lit-html/directive.js:
lit-html/directives/repeat.js:
  (**
   * @license
   * Copyright 2017 Google LLC
   * SPDX-License-Identifier: BSD-3-Clause
   *)

lit-html/is-server.js:
  (**
   * @license
   * Copyright 2022 Google LLC
   * SPDX-License-Identifier: BSD-3-Clause
   *)

lit-html/directive-helpers.js:
  (**
   * @license
   * Copyright 2020 Google LLC
   * SPDX-License-Identifier: BSD-3-Clause
   *)

lit-html/directives/keyed.js:
  (**
   * @license
   * Copyright 2021 Google LLC
   * SPDX-License-Identifier: BSD-3-Clause
   *)
*/
