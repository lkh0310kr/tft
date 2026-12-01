//! Desktop Browser 검증 하네스가 쓰는 로컬 테스트 사이트.
//! 페이지가 스스로 결과를 `POST /report?name=...`로 보고한다.
//! `127.0.0.1:PORT` 와 `localhost:PORT` 는 서로 다른 site 이므로 3rd-party 쿠키 테스트에 쓴다.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

pub type Reports = Arc<Mutex<BTreeMap<String, String>>>;

pub fn spawn(port: u16) -> Reports {
    let reports: Reports = Arc::new(Mutex::new(BTreeMap::new()));
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("bind testsite");
    let r = reports.clone();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let r = r.clone();
            std::thread::spawn(move || {
                let _ = handle(s, r);
            });
        }
    });
    reports
}

struct Req {
    method: String,
    path: String,
    query: String,
    cookies: String,
    auth: String,
    body: String,
}

fn handle(mut s: TcpStream, reports: Reports) -> std::io::Result<()> {
    let mut rd = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    rd.read_line(&mut line)?;
    let mut it = line.split_whitespace();
    let method = it.next().unwrap_or("").to_string();
    let target = it.next().unwrap_or("/").to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.clone(), String::new()),
    };
    let (mut clen, mut cookies, mut auth) = (0usize, String::new(), String::new());
    loop {
        let mut h = String::new();
        rd.read_line(&mut h)?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        let low = h.to_ascii_lowercase();
        if let Some(v) = low.strip_prefix("content-length:") {
            clen = v.trim().parse().unwrap_or(0);
        }
        if low.starts_with("cookie:") {
            cookies = h[7..].trim().to_string();
        }
        if low.starts_with("authorization:") {
            auth = h[14..].trim().to_string();
        }
    }
    let mut body = vec![0u8; clen];
    rd.read_exact(&mut body)?;
    let req = Req {
        method,
        path,
        query,
        cookies,
        auth,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    let (status, headers, html) = route(&req, &reports);
    let custom_ct = headers.iter().any(|h| h.to_ascii_lowercase().starts_with("content-type:"));
    let mut out = format!(
        "HTTP/1.1 {status}\r\n{}Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        if custom_ct { "" } else { "Content-Type: text/html; charset=utf-8\r\n" },
        html.len()
    );
    for h in headers {
        out.push_str(&h);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    s.write_all(out.as_bytes())?;
    s.write_all(html.as_bytes())?;
    Ok(())
}

fn q(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| v.to_string())
    })
}

fn page(title: &str, body: &str) -> String {
    // 헬퍼는 본문보다 먼저 정의되어야 인라인 스크립트에서 쓸 수 있다.
    format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title>\
<script>window.__report=(n,v)=>fetch('/report?name='+n,{{method:'POST',body:typeof v==='string'?v:JSON.stringify(v)}});</script>\
<style>body{{font:14px system-ui;margin:16px}}</style>{body}"
    )
}

fn route(r: &Req, reports: &Reports) -> (&'static str, Vec<String>, String) {
    match (r.method.as_str(), r.path.as_str()) {
        ("POST", "/report") => {
            let name = q(&r.query, "name").unwrap_or_default();
            reports.lock().unwrap().insert(name, r.body.clone());
            ("200 OK", vec![], "ok".into())
        }
        ("GET", "/reports") => {
            let g = reports.lock().unwrap();
            let j: Vec<String> = g.iter().map(|(k, v)| format!("{k:?}:{v:?}")).collect();
            ("200 OK", vec![], format!("{{{}}}", j.join(",")))
        }
        // ---- Z: 배경 단색 페이지. 클릭하면 report(webview_click) ----
        ("GET", "/bg") => {
            let mut c = q(&r.query, "color").unwrap_or("ff0000".into());
            if std::env::var("SPIKE_COLORFUL").is_err() {
                c = "ffffff".into(); // 기본은 흰색 (눈에 띄는 색은 SPIKE_COLORFUL=1 일 때만)
            }
            (
                "200 OK",
                vec![],
                page(
                    "bg",
                    &format!(
                        "<style>html,body{{margin:0;height:100%;background:#{c}}}</style>\
<script>let n=0;addEventListener('click',()=>{{n++;__report('webview_clicks',''+n)}})</script>"
                    ),
                ),
            )
        }
        // ---- L1/L2: 폼 로그인 ----
        ("GET", "/login") => (
            "200 OK",
            vec![],
            page(
                "login",
                "<form method=post action=/login><input name=u value=demo><button id=go>login</button></form>",
            ),
        ),
        ("POST", "/login") => (
            "302 Found",
            vec![
                "Location: /me".into(),
                // 영속 쿠키 + 세션 쿠키 + 서버 전용 HttpOnly
                "Set-Cookie: psid=persist123; Max-Age=86400; Path=/; HttpOnly; SameSite=Lax".into(),
                "Set-Cookie: ssid=session456; Path=/; SameSite=Lax".into(),
            ],
            String::new(),
        ),
        ("GET", "/me") => {
            let has_p = r.cookies.contains("psid=persist123");
            let has_s = r.cookies.contains("ssid=session456");
            let rep = format!("{{\"psid\":{has_p},\"ssid\":{has_s}}}");
            (
                "200 OK",
                vec![],
                page(
                    "me",
                    &format!(
                        "<pre id=result>{rep}</pre><script>__report('me',{rep:?})</script>"
                    ),
                ),
            )
        }
        // ---- L3: OAuth 팝업 ----
        ("GET", "/oauth/start") => (
            "200 OK",
            vec![],
            page(
                "oauth",
                "<button id=go onclick=\"window.open('/oauth/provider','oauth','width=480,height=600')\">sign in</button>\
<pre id=result>waiting</pre>\
<script>addEventListener('message',e=>{if(e.data&&e.data.type==='oauth'){document.getElementById('result').textContent='OAUTH_OK:'+e.data.code;__report('oauth_popup','OAUTH_OK:'+e.data.code)}})</script>",
            ),
        ),
        ("GET", "/oauth/provider") => (
            "200 OK",
            vec![],
            page(
                "provider",
                "<h3>provider</h3><button id=ok>approve</button>\
<script>const go=()=>{if(window.opener){window.opener.postMessage({type:'oauth',code:'abc123'},'*');window.close()}else{__report('oauth_popup','NO_OPENER')}};\
document.getElementById('ok').onclick=go;if(location.search.includes('auto'))go();</script>",
            ),
        ),
        // ---- L4: target=_blank ----
        ("GET", "/blank") => (
            "200 OK",
            vec![],
            page("blank", "<a id=lnk target=_blank href=/blank/target>open</a>"),
        ),
        ("GET", "/blank/target") => (
            "200 OK",
            vec![],
            page("target", "<script>__report('target_blank','OPENED')</script><h3>opened</h3>"),
        ),
        // ---- L5: 3rd-party 쿠키 ----
        // 최상위 127.0.0.1 → iframe localhost. iframe 안에서 쿠키 set → 재요청 시 전송되는지.
        ("GET", "/tp") => (
            "200 OK",
            vec![],
            page(
                "tp",
                "<iframe id=f src='http://localhost:PORT/tp/frame' width=300 height=60></iframe><pre id=result>waiting</pre>\
<script>addEventListener('message',e=>{if(e.data&&e.data.tp!==undefined){document.getElementById('result').textContent='TP:'+e.data.tp;__report('third_party_cookie','TP:'+e.data.tp)}})</script>"
                    .replace("PORT", &q(&r.query, "port").unwrap_or("18080".into())).as_str(),
            ),
        ),
        ("GET", "/tp/frame") => {
            let seen = r.cookies.contains("tp=1");
            (
                "200 OK",
                vec!["Set-Cookie: tp=1; Max-Age=3600; Path=/; SameSite=None; Secure".into()],
                page(
                    "tpframe",
                    // 첫 로드에서 set, 같은 iframe을 fetch로 다시 요청해 쿠키가 실려오는지 확인
                    &format!(
                        "<script>fetch('/tp/seen',{{credentials:'include'}}).then(r=>r.text()).then(t=>parent.postMessage({{tp:t}},'*'));void {seen}</script>"
                    ),
                ),
            )
        }
        ("GET", "/tp/seen") => ("200 OK", vec![], if r.cookies.contains("tp=1") { "SENT" } else { "BLOCKED" }.into()),
        // ---- L6: UA / 자동화 표면 ----
        ("GET", "/ua") => (
            "200 OK",
            vec![],
            page(
                "ua",
                "<pre id=result></pre><script>const o={ua:navigator.userAgent,webdriver:navigator.webdriver,chrome:typeof window.chrome,uaData:typeof navigator.userAgentData,brands:navigator.userAgentData?navigator.userAgentData.brands.map(b=>b.brand):null,vendor:navigator.vendor,platform:navigator.platform,lang:navigator.language};\
document.getElementById('result').textContent=JSON.stringify(o,null,1);__report('ua',o)</script>",
            ),
        ),
        // ---- I: 입력 ----
        ("GET", "/ime") => (
            "200 OK",
            vec![],
            page(
                "ime",
                "<input id=i autofocus style='width:300px;font-size:20px'><br><textarea id=t></textarea><pre id=log></pre>\
<script>const log=[];const L=(e)=>{log.push(e.type+(e.data!==undefined&&e.data!==null?':'+e.data:(e.key?':'+e.key:'')));document.getElementById('log').textContent=log.slice(-12).join('\\n');__report('ime',{log:log,value:document.getElementById('i').value})};\
for(const t of ['compositionstart','compositionupdate','compositionend','keydown','input'])document.getElementById('i').addEventListener(t,L);\
let c=0,w=0,m=0;addEventListener('click',()=>{c++;__report('mouse',{click:c,wheel:w,move:m})});addEventListener('wheel',()=>{w++;__report('mouse',{click:c,wheel:w,move:m})},{passive:true});addEventListener('mousemove',()=>{m++},{passive:true});</script>\
<div style='height:2000px'>scroll</div>",
            ),
        ),
        // ---- U1: 스크롤 ----
        ("GET", "/scroll") => (
            "200 OK",
            vec![],
            page(
                "scroll",
                "<style>body{margin:0}</style><div style='height:5000px;background:linear-gradient(#fff,#000)'>tall</div>\
<script>let t;addEventListener('scroll',()=>{clearTimeout(t);t=setTimeout(()=>__report('scroll',''+Math.round(scrollY)),100)},{passive:true})</script>",
            ),
        ),
        // ---- U3: <select> popup widget ----
        ("GET", "/select") => (
            "200 OK",
            vec![],
            page(
                "select",
                "<select id=s style='font-size:20px;margin:20px'><option>one<option>two<option>three</select>\
<script>document.getElementById('s').addEventListener('change',e=>__report('select',e.target.value))</script>",
            ),
        ),
        // ---- U4/U5/U6 ----
        ("GET", "/cursor") => (
            "200 OK", vec![],
            page("cursor", "<a id=l href=# style='display:block;margin:20px;font-size:24px'>link (hand)</a><input id=i style='margin:20px;font-size:24px;width:200px'>"),
        ),
        ("GET", "/ctx") => (
            "200 OK", vec![],
            page("ctx", "<p id=t style='font-size:28px;margin:40px'>select me with context menu</p>"),
        ),
        ("GET", "/drag") => (
            "200 OK", vec![],
            page("drag", "<p id=t style='font-size:28px;margin:40px;user-select:text'>drag select this sentence please</p>\
<script>addEventListener('mouseup',()=>__report('drag_sel',getSelection().toString()))</script>"),
        ),
        ("GET", "/download") => (
            "200 OK",
            vec!["Content-Disposition: attachment; filename=spike.txt".into()],
            "hello download".into(),
        ),
        ("GET", "/upload") => (
            "200 OK", vec![],
            page("upload", "<input type=file id=f style='margin:20px;font-size:20px'>\
<script>document.getElementById('f').addEventListener('change',e=>{const f=e.target.files[0];__report('upload',JSON.stringify({name:f.name,size:f.size}))})</script>"),
        ),
        ("GET", "/anim") => (
            "200 OK", vec![],
            page("anim", "<style>html,body{margin:0;height:100%}</style><script>let n=0,t0=performance.now();function f(t){n++;document.body.style.background='hsl('+(t/5%360)+',80%,50%)';if(t-t0>3000){__report('anim',JSON.stringify({raf:n,ms:Math.round(t-t0)}));return}requestAnimationFrame(f)}requestAnimationFrame(f)</script>"),
        ),
        // ---- WebAuthn 단독 호출 (크래시 원인 분리용) ----
        ("GET", "/webauthn") => (
            "200 OK", vec![],
            page("webauthn", "<pre id=result>start</pre><script>(async()=>{const out={};try{out.uvpaa=await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable()}catch(e){out.uvpaa='ERR '+e.name}__report('webauthn_uvpaa',JSON.stringify(out));\
try{const c=await navigator.credentials.get({publicKey:{challenge:new Uint8Array(32),timeout:4000,rpId:location.hostname,userVerification:'discouraged'}});out.get='OK '+(c&&c.type)}catch(e){out.get='ERR '+e.name}__report('webauthn_get',JSON.stringify(out));document.getElementById('result').textContent=JSON.stringify(out)})()</script>"),
        ),
        // ---- WebAuthn conditional mediation (autofill 팝업 UI 경로) ----
        ("GET", "/webauthn-cond") => (
            "200 OK", vec![],
            page("webauthn-cond", "<input id=u autocomplete='username webauthn' style='margin:30px;font-size:22px;width:300px' placeholder='username'><pre id=result>start</pre><script>(async()=>{const out={};try{out.cma=await PublicKeyCredential.isConditionalMediationAvailable()}catch(e){out.cma='ERR '+e.name}__report('cond_cma',JSON.stringify(out));if(out.cma===true){try{const c=await navigator.credentials.get({mediation:'conditional',publicKey:{challenge:new Uint8Array(32),rpId:location.hostname,userVerification:'discouraged'}});out.get='OK'}catch(e){out.get='ERR '+e.name}__report('cond_get',JSON.stringify(out))}})()</script>"),
        ),
        // ---- IPC 벤치: 페이지 → Rust 왕복 지연 (http / 커스텀 스킴 / 프로세스 메시지) ----
        ("GET", "/blob") => {
            let n: usize = q(&r.query, "n").and_then(|v| v.parse().ok()).unwrap_or(0);
            ("200 OK", vec![], "a".repeat(n))
        }
        ("GET", "/ipcbench") => (
            "200 OK", vec![],
            page("ipcbench", "<script>(async()=>{\
const pct=(a,p)=>a.slice().sort((x,y)=>x-y)[Math.min(a.length-1,Math.floor(a.length*p))];\
const run=async(fn,n)=>{await fn();await fn();const t=[];const t0=performance.now();for(let i=0;i<n;i++){const s=performance.now();await fn();t.push(performance.now()-s)}const tot=performance.now()-t0;return {n,p50:+pct(t,.5).toFixed(3),p99:+pct(t,.99).toFixed(3),mean:+(tot/n).toFixed(3)}};\
const out={origin:location.origin,bridge:typeof window.workspace};\
const tr={http:n=>()=>fetch('/blob?n='+n).then(r=>r.text()),scheme:n=>()=>fetch('workspace://rpc/blob?n='+n).then(r=>r.text()),procmsg:n=>()=>window.workspace.invoke(n)};\
for(const [k,f] of Object.entries(tr)){if(k==='procmsg'&&!window.workspace){out[k]='unavailable';continue}\
try{out[k+'_64B']=await run(f(64),500);out[k+'_1MB']=await run(f(1048576),40)}catch(e){out[k]='ERR '+e}}\
__report('ipcbench',out)})()</script>"),
        ),
        // ================= 헤드리스 검증 스위트용 페이지 =================
        ("GET", "/edit") => (
            "200 OK", vec![],
            page("edit", "<textarea id=t rows=3 cols=40 style='font-size:24px;margin:10px'></textarea>\
<p id=para style='font-size:30px;margin:10px'>alpha <span id=w>beta</span> gamma delta</p>"),
        ),
        ("GET", "/forms") => (
            "200 OK", vec![],
            page("forms", "<form onsubmit=\"__report('submit','1');return false\"><input id=a style='font-size:22px'><br><input id=b style='font-size:22px'><br><button id=c style='font-size:22px'>go</button></form>\
<script>addEventListener('keydown',e=>{if(e.key==='Escape')__report('esc','1')})</script>"),
        ),
        ("GET", p) if p.starts_with("/hist/") => (
            "200 OK", vec![],
            page(&format!("hist {}", &p[6..]), &format!("<h2 id=n>hist {}</h2>", &p[6..])),
        ),
        ("GET", "/spa") => (
            "200 OK", vec![],
            page("spa", "<button id=go onclick=\"history.pushState({},'','/spa/x');document.title='spa-x'\" style='font-size:22px'>push</button>"),
        ),
        ("GET", "/find") => (
            "200 OK", vec![],
            page("find", "<p style='font-size:24px'>needle one. Needle two. needle three. NEEDLE four. needle five. nothing here. needle six.</p>"),
        ),
        ("GET", "/setcookie") => {
            let name = q(&r.query, "name").unwrap_or("c".into());
            let value = q(&r.query, "value").unwrap_or("1".into());
            let mut ck = format!("Set-Cookie: {name}={value}; Path=/");
            if let Some(m) = q(&r.query, "max") { ck.push_str(&format!("; Max-Age={m}")); }
            if let Some(a) = q(&r.query, "attrs") { ck.push_str(&format!("; {}", a.replace('+', " "))); }
            ("200 OK", vec![ck], page("setcookie", "<p>cookie set</p>"))
        }
        ("GET", "/cookies") => {
            let tag = q(&r.query, "tag").unwrap_or("x".into());
            (
                "200 OK", vec![],
                page("cookies", &format!("<pre id=r>{c}</pre><script>__report('cookies_{tag}',{c:?})</script>", c = r.cookies)),
            )
        }
        ("GET", "/dialogs") => (
            "200 OK", vec![],
            page("dialogs", "<p>dialogs</p>"),
        ),
        ("GET", "/titled") => (
            "200 OK", vec![],
            page("My Titled Page", "<link rel=icon href=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==\"><p>titled</p>"),
        ),
        ("GET", "/popups") => (
            "200 OK", vec![],
            page("popups", "<button id=pb onclick=\"window.open('/popchild','_blank','width=400,height=300')\" style='font-size:22px'>open (gesture)</button><br><button id=pb2 onclick=\"window.open('/popchild','_blank','noopener,width=300,height=300')\" style='font-size:22px'>open noopener (gesture)</button>"),
        ),
        ("GET", "/popchild") => (
            "200 OK", vec![],
            page("popchild", "<p>child</p><script>__report('popchild',window.opener?'OPENER':'NO_OPENER')</script>"),
        ),
        ("GET", "/zoom") => (
            "200 OK", vec![],
            page("zoom", "<style>body{margin:0}</style><div id=b style='width:100px;height:50px;background:#ddd'></div><button id=btn onclick=\"__report('zclick','1')\" style='margin:20px;width:140px;height:40px;font-size:18px'>zoom me</button>"),
        ),
        // ================= 추가 검증 페이지 =================
        ("GET", "/tabpage") => {
            let name = q(&r.query, "name").unwrap_or("t".into());
            (
                "200 OK", vec![],
                page(&format!("tab {name}"), &format!("<h2>tab {name}</h2><script>__report('tab_{name}',location.href)</script>")),
            )
        }
        ("GET", "/anim2") => (
            "200 OK", vec![],
            page("anim2", "<style>html,body{margin:0;height:100%}</style><script>function f(t){document.body.style.background='hsl('+(t/5%360)+',60%,70%)';requestAnimationFrame(f)}requestAnimationFrame(f)</script>"),
        ),
        ("GET", "/hover") => (
            "200 OK", vec![],
            page("hover", "<div id=box style='width:200px;height:100px;background:#eee;margin:40px'>hover</div><script>window.__h={enter:0,leave:0,docleave:0};const b=document.getElementById('box');b.addEventListener('mouseenter',()=>__h.enter++);b.addEventListener('mouseleave',()=>__h.leave++);document.documentElement.addEventListener('mouseleave',()=>__h.docleave++);window.__k=[];addEventListener('keydown',e=>__k.push(e.repeat?'R':'d'))</script>"),
        ),
        ("GET", "/auth") => {
            if r.auth.starts_with("Basic ") {
                ("200 OK", vec![], page("auth", &format!("<pre id=r>AUTH_OK {}</pre><script>__report('auth_ok',{:?})</script>", r.auth, r.auth)))
            } else {
                ("401 Unauthorized", vec!["WWW-Authenticate: Basic realm=\"spike\"".into()], "unauthorized".into())
            }
        }
        ("GET", "/sw.js") => (
            "200 OK",
            vec!["Content-Type: application/javascript".into()],
            "self.addEventListener('install',e=>self.skipWaiting());self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));".into(),
        ),
        ("GET", "/clip") => (
            "200 OK", vec![],
            page("clip", "<button id=b onclick=\"navigator.clipboard.writeText('spike-clip-ok').then(()=>__report('clip_write','OK'),e=>__report('clip_write','ERR '+e.name))\" style='font-size:22px'>copy</button>"),
        ),
        ("GET", "/web") => (
            "200 OK", vec![],
            page("web", r#"<canvas id=c width=16 height=16></canvas><script>(async()=>{const o={};
const ct=(t)=>{const v=document.createElement('video');return v.canPlayType(t)||'no'};
o.codecs={h264:ct('video/mp4; codecs="avc1.42E01E"'),vp9:ct('video/webm; codecs="vp9"'),av1:ct('video/mp4; codecs="av01.0.05M.08"'),aac:ct('audio/mp4; codecs="mp4a.40.2"'),mp3:ct('audio/mpeg'),opus:ct('audio/webm; codecs="opus"')};
try{const gl=document.getElementById('c').getContext('webgl2');o.webgl2=!!gl;o.renderer=gl?gl.getParameter(gl.RENDERER):null}catch(e){o.webgl2='ERR '+e.name}
o.webgpu=typeof navigator.gpu;
try{localStorage.setItem('spike','v1');o.ls=localStorage.getItem('spike')}catch(e){o.ls='ERR '+e.name}
try{o.idb=await new Promise((res,rej)=>{const r=indexedDB.open('spike',1);r.onupgradeneeded=()=>r.result.createObjectStore('s');r.onsuccess=()=>{const db=r.result;const t=db.transaction('s','readwrite');t.objectStore('s').put('v2','k');t.oncomplete=()=>{const g=db.transaction('s').objectStore('s').get('k');g.onsuccess=()=>res(g.result)};};r.onerror=()=>rej(r.error)})}catch(e){o.idb='ERR '+e}
try{const reg=await navigator.serviceWorker.register('/sw.js');o.sw='registered';await navigator.serviceWorker.ready;o.sw='active'}catch(e){o.sw='ERR '+e.name}
try{const pc=new RTCPeerConnection();const off=await pc.createOffer({offerToReceiveAudio:true});o.rtc=off.type;pc.close()}catch(e){o.rtc='ERR '+e.name}
window.__audio=async()=>{const o2={};try{const sr=8000,n=sr;const b=new ArrayBuffer(44+n*2);const dv=new DataView(b);const w=(i,s)=>{for(let k=0;k<s.length;k++)dv.setUint8(i+k,s.charCodeAt(k))};w(0,'RIFF');dv.setUint32(4,36+n*2,true);w(8,'WAVEfmt ');dv.setUint32(16,16,true);dv.setUint16(20,1,true);dv.setUint16(22,1,true);dv.setUint32(24,sr,true);dv.setUint32(28,sr*2,true);dv.setUint16(32,2,true);dv.setUint16(34,16,true);w(36,'data');dv.setUint32(40,n*2,true);for(let i=0;i<n;i++)dv.setInt16(44+i*2,Math.sin(i/10)*3000,true);
const a=new Audio(URL.createObjectURL(new Blob([b],{type:'audio/wav'})));a.muted=true;const p=a.play().then(()=>'resolved',e=>'rejected '+e.name);o2.play=await Promise.race([p,new Promise(r=>setTimeout(()=>r('pending'),1500))]);await new Promise(r=>setTimeout(r,400));o2.paused=a.paused;o2.readyState=a.readyState;o2.audio_time=a.currentTime;o2.err=a.error?a.error.code:null;a.pause()}catch(e){o2.audio='ERR '+e.name}
__report('audio',o2)};
__report('web',o)})()</script>"#),
        ),
        // 원본 radial-tree index.html 에 비교 하니스(prelude)를 주입해서 서빙 (원본 파일은 그대로)
        ("GET", "/rte-orig") => match std::fs::read_to_string("crates/radial-tree/reference/index.html") {
            Ok(h) => ("200 OK", vec![], h),
            Err(_) => ("404 Not Found", vec![], "reference missing (run from repo root)".into()),
        },
        ("GET", "/rte") => {
            let html = std::fs::read_to_string("crates/radial-tree/reference/index.html");
            let pre = std::fs::read_to_string("crates/rte-engine/tools/js_prelude.js");
            match (html, pre) {
                (Ok(h), Ok(p)) => ("200 OK", vec![], h.replacen("<head>", &format!("<head><script>{p}</script>"), 1)),
                _ => ("404 Not Found", vec![], "reference/prelude missing (run from repo root)".into()),
            }
        }
        (_, "/") => (
            "200 OK",
            vec![],
            page("index", "<h3>testsite</h3><a href=/login>login</a> <a href=/ua>ua</a> <a href=/ime>ime</a>"),
        ),
        _ => ("404 Not Found", vec![], "not found".into()),
    }
}
