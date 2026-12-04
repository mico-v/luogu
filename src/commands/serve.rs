use crate::{cli::ServeArgs, storage};
use anyhow::{Context, Result};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
};
fn html_page() -> &'static str {
    r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Luogu 本地练习</title><style>
:root{font-family:system-ui,sans-serif;color:#182c34;background:#eef3f5}body{max-width:1200px;margin:30px auto;padding:0 20px}header{display:flex;justify-content:space-between;align-items:center;gap:16px;flex-wrap:wrap}h1{margin:0;font-size:26px}p{color:#52656e}section,dialog{background:white;border:1px solid #d9e4e9;border-radius:12px;padding:20px;margin:20px 0}input,select,button{font:inherit;border:1px solid #b7c8cf;border-radius:6px;padding:8px}button{cursor:pointer;background:#e4f3ec;color:#174a37}table{width:100%;border-collapse:collapse}th,td{text-align:left;padding:12px 8px;border-bottom:1px solid #e6edf0}th{color:#52656e}tr[data-pid]{cursor:pointer}tr[data-pid]:hover{background:#f1f8f5}pre{white-space:pre-wrap;overflow-wrap:anywhere;font-size:13px;max-height:55vh;overflow:auto}.scroll{overflow-x:auto}.ok{color:#167244}.bad,#error{color:#b42332}.muted{color:#647780}dialog{width:min(850px,92vw);margin:auto;max-height:92vh;overflow:auto}dialog::backdrop{background:#10232d99}.toolbar{display:flex;gap:8px;flex-wrap:wrap}.summary{font-size:19px;font-weight:600}details{margin:8px 0}button:focus-visible,tr:focus-visible{outline:3px solid #39a67a}
</style></head><body><header><div><h1>Luogu 本地练习</h1><p>只读题库 · 本地样例结果不代表洛谷在线 AC</p></div><button id="refresh">刷新</button></header>
<div class="toolbar"><input id="filter" aria-label="题目搜索" placeholder="搜索题号或标题"><select id="state" aria-label="本地状态"><option value="">全部状态</option><option>UNPRACTICED</option><option>FAILING</option><option>PARTIAL_PASS</option><option>LOCAL_PASS</option></select></div><p id="error" role="alert"></p><p id="summary" class="summary"></p>
<section><h2>题目</h2><div class="scroll"><table><thead><tr><th>题号</th><th>标题</th><th>难度</th><th>本地状态</th><th>通过测试</th></tr></thead><tbody id="problems"></tbody></table></div></section>
<section><h2>题单与比赛进度</h2><div id="collections"></div></section>
<section><h2>最近本地评测</h2><div class="scroll"><table><thead><tr><th>时间</th><th>题号</th><th>状态</th><th>通过测试</th></tr></thead><tbody id="history"></tbody></table></div></section>
<dialog id="detail"><button id="close">关闭</button><h2 id="detailTitle"></h2><div id="tests"></div><h3>题面 Markdown</h3><pre id="statement"></pre></dialog>
<script>
// Remote/local metadata is never parsed as HTML, including titles and compiler diagnostics.
let cache=null;let version=0;
const el=id=>document.getElementById(id);
function node(tag,text,cls){const n=document.createElement(tag);n.textContent=String(text??'');if(cls)n.className=cls;return n;}
async function api(path){const r=await fetch(path,{cache:'no-store'});if(!r.ok)throw new Error('读取失败 HTTP '+r.status);return r.json();}
function row(body,values){const tr=document.createElement('tr');for(const value of values)tr.append(node('td',value));body.append(tr);return tr;}
function render(){if(!cache)return;const q=el('filter').value.toLowerCase();const state=el('state').value;const body=el('problems');body.replaceChildren();
 const rows=cache.status.problems.filter(p=>(!q||(p.pid+' '+p.title).toLowerCase().includes(q))&&(!state||p.local_status===state));
 for(const p of rows){const rec=cache.problems[p.pid]||{};const tr=row(body,[p.pid,p.title,rec.difficulty_label,p.local_status,p.latest?`${p.latest.pass_count}/${p.latest.test_count}`:'—']);tr.dataset.pid=p.pid;tr.tabIndex=0;tr.setAttribute('role','button');tr.onclick=()=>detail(p.pid);tr.onkeydown=e=>{if(e.key==='Enter')detail(p.pid);};}
 if(!rows.length)row(body,['暂无匹配题目']);el('summary').textContent=`${cache.status.total} 题 · ${cache.status.local_passed} 题最近一次本地测试通过`;
 const collections=el('collections');collections.replaceChildren();for(const c of cache.status.collections)collections.append(node('p',`${c.name}：${c.local_passed}/${c.total} 本地通过 · ${c.download_failures} 项下载失败`));if(!collections.childNodes.length)collections.append(node('p','暂无集合记录','muted'));
 const history=el('history');history.replaceChildren();for(const e of cache.history.filter(e=>!q||(e.pid||'').toLowerCase().includes(q))){const tr=row(history,[e.timestamp,e.pid,e.status,`${e.pass_count}/${e.test_count}`]);tr.children[2].className=e.success?'ok':'bad';}if(!history.childNodes.length)row(history,['暂无匹配记录']);}
async function detail(pid){try{const p=await api('/api/problem/'+encodeURIComponent(pid));el('detailTitle').textContent=pid+' '+(p.record?.title||'');el('statement').textContent=p.statement;const tests=el('tests');tests.replaceChildren();for(const test of p.latest?.tests||[]){const d=node('details','');d.append(node('summary',test.name+' — '+test.status),node('pre',test.message));tests.append(d);}if(p.latest?.compile?.stderr)tests.append(node('pre',p.latest.compile.stderr));el('detail').showModal();}catch(e){el('error').textContent=e.message;}}
async function reload(){const current=++version;el('error').textContent='';try{const [problems,status,history]=await Promise.all([api('/api/problems'),api('/api/status'),api('/api/history')]);if(current!==version)return;cache={problems,status,history};render();}catch(e){if(current===version)el('error').textContent=e.message+'，请刷新重试。';}}
el('filter').addEventListener('input',render);el('state').addEventListener('change',render);el('refresh').onclick=reload;el('close').onclick=()=>el('detail').close();reload();
</script></body></html>"#
}
fn write_response(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> Result<()> {
    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'\r\nConnection: close\r\n\r\n",body.len())?;
    stream.write_all(body)?;
    Ok(())
}
fn handle_client(mut stream: TcpStream, limit: usize) -> Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut buf = Vec::new();
    let start = std::time::Instant::now();
    loop {
        let remaining = std::time::Duration::from_secs(5).saturating_sub(start.elapsed());
        anyhow::ensure!(!remaining.is_zero(), "HTTP header timeout");
        stream.set_read_timeout(Some(remaining))?;
        let mut chunk = [0u8; 1024];
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > 8192 {
            return write_response(
                &mut stream,
                "431 Request Header Fields Too Large",
                "text/plain",
                b"headers too large",
            );
        }
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let request = String::from_utf8_lossy(&buf);
    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
    if parts.next() != Some("GET") {
        return write_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"GET only",
        );
    }
    let url = reqwest::Url::parse(&format!("http://localhost{}", parts.next().unwrap_or("/")))?;
    if url.path() == "/" {
        return write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            html_page().as_bytes(),
        );
    }
    let result = (|| -> Result<Option<serde_json::Value>> {
        Ok(Some(match url.path() {
            "/api/problems" => serde_json::to_value(storage::load_problem_map()?)?,
            "/api/status" => crate::commands::local::status_data(None)?,
            "/api/history" => {
                let pid = url
                    .query_pairs()
                    .find(|(k, _)| k == "pid")
                    .map(|(_, v)| crate::target::problem_id(&v))
                    .transpose()?;
                serde_json::to_value(storage::read_judge_logs_filtered(limit, pid.as_deref())?)?
            }
            path if path.starts_with("/api/problem/") => {
                let pid = crate::target::problem_id(&path[13..])?;
                let cfg = crate::config::load()?;
                let dir = storage::problem_dir(cfg.directories().problems(), &pid)?;
                let record = storage::load_problem_map()?.remove(&pid);
                if record.is_none() {
                    return Ok(None);
                }
                serde_json::json!({"record":record,"statement":std::fs::read_to_string(dir.join("T.md")).unwrap_or_default(),"latest":storage::read_judge_logs_filtered(1,Some(&pid))?.first()})
            }
            _ => return Ok(None),
        }))
    })();
    match result {
        Ok(Some(data)) => write_response(
            &mut stream,
            "200 OK",
            "application/json; charset=utf-8",
            &serde_json::to_vec(&data)?,
        ),
        Ok(None) => write_response(
            &mut stream,
            "404 Not Found",
            "application/json",
            br#"{"error":"not found"}"#,
        ),
        Err(err) => {
            crate::progress!("serve: {err:#}");
            write_response(
                &mut stream,
                "500 Internal Server Error",
                "application/json",
                br#"{"error":"unable to read local data"}"#,
            )
        }
    }
}
pub fn run(args: ServeArgs) -> Result<()> {
    anyhow::ensure!(
        !crate::output::json(),
        "serve is a long-running service; use its JSON HTTP APIs instead"
    );
    let cfg = crate::config::load()?.server;
    let host = args.host.unwrap_or(cfg.host);
    let port = args.port.unwrap_or(cfg.port);
    let limit = args.history_limit.unwrap_or(cfg.history_limit);
    anyhow::ensure!(
        port > 0 && limit > 0,
        "port and history limit must be positive"
    );
    if host != "127.0.0.1" && host != "localhost" && host != "::1" {
        crate::progress!("Warning: catalog contains local data and has no authentication; only bind trusted interfaces.");
    }
    let listener =
        TcpListener::bind((host.as_str(), port)).with_context(|| format!("bind {host}:{port}"))?;
    let display_host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    println!("Serving catalog at http://{display_host}:{port}/ (Ctrl-C to stop)");
    // Fixed pool bounds concurrency and avoids a single stalled browser blocking all requests.
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let listener = &listener;
            scope.spawn(move || {
                for stream in listener.incoming() {
                    match stream {
                        Ok(s) => {
                            if let Err(e) = handle_client(s, limit) {
                                crate::progress!("serve request: {e:#}");
                            }
                        }
                        Err(e) => crate::progress!("accept: {e}"),
                    }
                }
            });
        }
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn metadata_is_only_rendered_as_text() {
        let html = super::html_page();
        assert!(!html.contains("innerHTML"));
        assert!(html.contains("textContent"));
        assert!(html.contains("if(!r.ok)"));
    }
}
