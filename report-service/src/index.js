// AionComics' report service: takes reports sent from the app, keeps them with their pictures and
// files, lets the person who sent one see where it stands and answer, and gives the maintainer a
// page to read them, set where they stand and reply.
//
// Routes:
//   POST /api/reports                  a new report        -> { id, token }
//   GET  /api/reports/:id              where it stands     (Authorization: Bearer <token>)
//   POST /api/reports/:id/messages     an answer           (Authorization: Bearer <token>)
//   GET  /admin ...                    the maintainer's pages (password: the ADMIN_PASSWORD secret)

const MOST_BODY = 45 << 20; // a report as sent: 30 MB of files, in base64, and the rest
const MOST_FILE = 25 << 20; // one file, as stored
const MOST_FILES = 12;
const PER_HOUR = 8; // reports from one place in an hour
const STATUSES = {
  new: "Sent",
  looking: "Looking into it",
  waiting: "Waiting on you",
  thinking: "Thinking about it",
  planned: "Planned",
  fixed: "Fixed",
  released: "In an update",
  closed: "Closed",
  wontfix: "Won't change",
};

export default {
  async fetch(req, env) {
    try {
      return await route(req, env);
    } catch (e) {
      if (e instanceof Response) return e;
      console.error(e);
      return json({ error: "Something went wrong on the report service." }, 500);
    }
  },
};

async function route(req, env) {
  const url = new URL(req.url);
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts[0] === "api" && parts[1] === "reports") {
    if (parts.length === 2 && req.method === "POST") return create(req, env);
    const id = Number(parts[2]);
    if (!Number.isInteger(id)) return json({ error: "No such report." }, 404);
    const report = await owned(req, env, id);
    if (parts.length === 3 && req.method === "GET") return json(await view(env, report));
    if (parts.length === 4 && parts[3] === "messages" && req.method === "POST") return answer(req, env, report);
  }
  if (parts[0] === "admin") return admin(req, env, parts.slice(1), url);
  return json({ error: "Not here." }, 404);
}

// ---------- the app's side ----------

async function create(req, env) {
  const body = await readBody(req);
  const sender = await hash((req.headers.get("CF-Connecting-IP") ?? "unknown") + (env.SALT ?? "aion"));
  const hourAgo = Date.now() - 3600_000;
  const recent = await env.DB.prepare("SELECT COUNT(*) AS n FROM reports WHERE sender = ? AND created > ?").bind(sender, hourAgo).first();
  if ((recent?.n ?? 0) >= PER_HOUR) return json({ error: "That's a lot of reports in an hour. Try again a little later." }, 429);

  const files = cleanFiles(body.attachments);
  const token = randomToken();
  const now = Date.now();
  const { attachments, ...rest } = body;
  rest.attachments = files.map(({ data, ...meta }) => meta);
  const row = await env.DB.prepare(
    "INSERT INTO reports (token, created, updated, status, kind, title, app, sender, body) VALUES (?, ?, ?, 'new', ?, ?, ?, ?, ?) RETURNING id",
  )
    .bind(await hash(token), now, now, str(body.kind, 20), str(body.title, 200), str(body.app, 20), sender, JSON.stringify(rest))
    .first();
  await saveFiles(env, row.id, files);
  return json({ id: row.id, token });
}

async function answer(req, env, report) {
  const body = await readBody(req);
  const text = str(body.text, 8000);
  if (!text.trim()) return json({ error: "Write something first." }, 400);
  const files = cleanFiles(body.attachments);
  await saveFiles(env, report.id, files);
  const now = Date.now();
  await env.DB.prepare("INSERT INTO messages (report, author, text, files, at) VALUES (?, 'you', ?, ?, ?)")
    .bind(report.id, text, JSON.stringify(files.map((f) => f.name)), now)
    .run();
  // Answered: no longer waiting on them.
  const status = report.status === "waiting" ? "looking" : report.status;
  await env.DB.prepare("UPDATE reports SET updated = ?, status = ? WHERE id = ?").bind(now, status, report.id).run();
  return json(await view(env, { ...report, status }));
}

/** The report the token opens, or a refusal. */
async function owned(req, env, id) {
  const token = (req.headers.get("Authorization") ?? "").replace(/^Bearer\s+/i, "");
  const report = await env.DB.prepare("SELECT * FROM reports WHERE id = ?").bind(id).first();
  if (!report || !token || report.token !== (await hash(token))) throw json({ error: "No such report." }, 404);
  return report;
}

async function view(env, report) {
  const { results } = await env.DB.prepare("SELECT author, text, files, at FROM messages WHERE report = ? ORDER BY at").bind(report.id).all();
  return {
    status: report.status,
    version: report.version ?? undefined,
    messages: results.map((m) => ({ from: m.author, text: m.text, at: m.at, attachments: JSON.parse(m.files) })),
  };
}

// ---------- files ----------

function cleanFiles(list) {
  if (!Array.isArray(list)) return [];
  if (list.length > MOST_FILES) throw json({ error: `${MOST_FILES} files at most.` }, 400);
  return list.map((a) => {
    const name = str(a.name, 80).replace(/[^\w.\-]+/g, "_") || "file";
    const data = typeof a.data === "string" ? a.data : "";
    if (data.length * 0.75 > MOST_FILE) throw json({ error: `${name} is too big (25 MB at most).` }, 413);
    return { name, kind: str(a.kind, 20), label: str(a.label, 120), note: str(a.note, 300), type: str(a.type, 60) || "application/octet-stream", data };
  });
}

async function saveFiles(env, id, files) {
  for (const f of files) {
    if (!f.data) continue;
    const bytes = Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0));
    await env.FILES.put(`${id}/${f.name}`, bytes, { metadata: { type: f.type } });
  }
}

// ---------- the maintainer's pages ----------

async function admin(req, env, parts, url) {
  if (!env.ADMIN_PASSWORD) return new Response("Set the ADMIN_PASSWORD secret first.", { status: 503 });
  const auth = req.headers.get("Authorization") ?? "";
  const [, given] = atob(auth.replace(/^Basic\s+/i, "") || "Og==").split(":");
  if (!(await same(given ?? "", env.ADMIN_PASSWORD)))
    return new Response("Password needed.", { status: 401, headers: { "WWW-Authenticate": 'Basic realm="AionComics reports"' } });

  if (parts.length === 0) return page("Reports", await list(env, url.searchParams.get("status")));
  const id = Number(parts[0]);
  const report = Number.isInteger(id) ? await env.DB.prepare("SELECT * FROM reports WHERE id = ?").bind(id).first() : null;
  if (!report) return page("Not found", "<p>No such report.</p>", 404);
  if (parts[1] === "file" && parts[2]) {
    const got = await env.FILES.getWithMetadata(`${id}/${parts.slice(2).join("/")}`, { type: "arrayBuffer" });
    if (!got.value) return new Response("Not found", { status: 404 });
    return new Response(got.value, { headers: { "Content-Type": got.metadata?.type ?? "application/octet-stream" } });
  }
  if (req.method === "POST") {
    const form = await req.formData();
    const now = Date.now();
    const status = STATUSES[form.get("status")] ? form.get("status") : report.status;
    const version = str(form.get("version"), 20) || null;
    await env.DB.prepare("UPDATE reports SET status = ?, version = ?, updated = ? WHERE id = ?").bind(status, version, now, id).run();
    const text = str(form.get("reply"), 8000).trim();
    if (text) await env.DB.prepare("INSERT INTO messages (report, author, text, files, at) VALUES (?, 'team', ?, '[]', ?)").bind(id, text, now).run();
    if (form.get("delete") === "yes") {
      const keys = await env.FILES.list({ prefix: `${id}/` });
      await Promise.all(keys.keys.map((k) => env.FILES.delete(k.name)));
      await env.DB.prepare("DELETE FROM messages WHERE report = ?").bind(id).run();
      await env.DB.prepare("DELETE FROM reports WHERE id = ?").bind(id).run();
      return Response.redirect(new URL("/admin", url).toString(), 303);
    }
    return Response.redirect(new URL(`/admin/${id}`, url).toString(), 303);
  }
  return page(`#${id} ${report.title ?? ""}`, await detail(env, report));
}

async function list(env, status) {
  const q = status ? env.DB.prepare("SELECT * FROM reports WHERE status = ? ORDER BY updated DESC LIMIT 300").bind(status) : env.DB.prepare("SELECT * FROM reports ORDER BY updated DESC LIMIT 300");
  const { results } = await q.all();
  const filters = [["", "All"], ...Object.entries(STATUSES)].map(([k, v]) => `<a href="/admin${k ? `?status=${k}` : ""}" class="${k === (status ?? "") ? "on" : ""}">${v}</a>`).join("");
  const rows = results
    .map(
      (r) =>
        `<tr><td><a href="/admin/${r.id}">#${r.id}</a></td><td><a href="/admin/${r.id}">${esc(r.title ?? "")}</a></td><td>${esc(r.kind ?? "")}</td><td>${esc(STATUSES[r.status] ?? r.status)}</td><td>${esc(r.app ?? "")}</td><td>${when(r.updated)}</td></tr>`,
    )
    .join("");
  return `<nav>${filters}</nav><table><tr><th>No.</th><th>Title</th><th>Kind</th><th>Status</th><th>App</th><th>Changed</th></tr>${rows || '<tr><td colspan="6">Nothing here.</td></tr>'}</table>`;
}

async function detail(env, r) {
  const body = JSON.parse(r.body);
  const { results } = await env.DB.prepare("SELECT * FROM messages WHERE report = ? ORDER BY at").bind(r.id).all();
  const files = (body.attachments ?? [])
    .map((a) => {
      const href = `/admin/${r.id}/file/${encodeURIComponent(a.name)}`;
      const pic = /\.(png|jpe?g|gif|webp)$/i.test(a.name) ? `<img src="${href}" alt="">` : /\.(webm|mp4)$/i.test(a.name) ? `<video src="${href}" controls></video>` : "";
      return `<figure>${pic}<figcaption><a href="${href}" target="_blank">${esc(a.label || a.name)}</a> ${esc(a.note ?? "")}</figcaption></figure>`;
    })
    .join("");
  const thread = results
    .map((m) => `<div class="msg ${m.author}"><b>${m.author === "team" ? "You (AionComics)" : "Them"}</b> · ${when(m.at)}<p>${esc(m.text)}</p>${JSON.parse(m.files).map((f) => `<a href="/admin/${r.id}/file/${encodeURIComponent(f)}" target="_blank">${esc(f)}</a>`).join(" ")}</div>`)
    .join("");
  const options = Object.entries(STATUSES).map(([k, v]) => `<option value="${k}" ${k === r.status ? "selected" : ""}>${v}</option>`).join("");
  return `<p><a href="/admin">All reports</a></p>
<p class="meta">${esc(body.family ?? "")} · ${esc(body.kind ?? "")} · AionComics ${esc(r.app ?? "")} · sent ${when(r.created)}</p>
<pre>${esc(JSON.stringify({ ...body, attachments: undefined }, null, 2))}</pre>
<div class="files">${files}</div>
<h2>Replies</h2>${thread || "<p>None yet.</p>"}
<form method="post">
  <label>Status <select name="status">${options}</select></label>
  <label>Fixed in version <input name="version" value="${esc(r.version ?? "")}" placeholder="1.6.0"></label>
  <label>Reply <textarea name="reply" rows="5"></textarea></label>
  <button>Save</button>
  <label class="danger"><input type="checkbox" name="delete" value="yes"> Delete this report and its files</label>
</form>`;
}

function page(title, html, status = 200) {
  return new Response(
    `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${esc(title)}</title>
<style>body{font:15px/1.5 system-ui,sans-serif;margin:32px auto;max-width:1100px;padding:0 20px;background:#141414;color:#e8e8e8}a{color:#f2c230}h1{font-size:26px}
table{width:100%;border-collapse:collapse}td,th{text-align:left;padding:8px;border-bottom:1px solid #333}nav{display:flex;gap:12px;flex-wrap:wrap;margin-bottom:16px}nav a.on{color:#fff;font-weight:600}
pre{background:#0b0b0b;padding:16px;overflow:auto;white-space:pre-wrap}.files{display:flex;flex-wrap:wrap;gap:16px}figure{margin:0;max-width:340px}figure img,figure video{max-width:340px;max-height:260px;display:block;background:#000}
.msg{padding:12px 14px;margin:10px 0;background:#1e1e1e;border-radius:8px}.msg.team{background:#2a2614}.msg p{white-space:pre-wrap;margin:6px 0}
form{display:grid;gap:12px;margin-top:24px;max-width:640px}label{display:grid;gap:4px}textarea,input,select{font:inherit;padding:8px;background:#0b0b0b;color:#eee;border:1px solid #444}
button{font:inherit;padding:10px 18px;background:#f2c230;border:0;font-weight:600;cursor:pointer;justify-self:start}.danger{display:flex;gap:8px;color:#bbb}.meta{color:#999}</style>
<h1>${esc(title)}</h1>${html}`,
    { status, headers: { "Content-Type": "text/html; charset=utf-8" } },
  );
}

// ---------- small helpers ----------

async function readBody(req) {
  const size = Number(req.headers.get("Content-Length") ?? 0);
  if (size > MOST_BODY) throw json({ error: "That's too much to send at once." }, 413);
  const text = await req.text();
  if (text.length > MOST_BODY) throw json({ error: "That's too much to send at once." }, 413);
  try {
    const body = JSON.parse(text);
    if (body && typeof body === "object") return body;
  } catch {}
  throw json({ error: "That report couldn't be read." }, 400);
}

const json = (value, status = 200) => new Response(JSON.stringify(value), { status, headers: { "Content-Type": "application/json" } });
const str = (v, n) => (typeof v === "string" ? v.slice(0, n) : "");
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const when = (ms) => new Date(ms).toISOString().slice(0, 16).replace("T", " ");

function randomToken() {
  const b = crypto.getRandomValues(new Uint8Array(24));
  return [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
}

async function hash(s) {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s));
  return [...new Uint8Array(d)].map((x) => x.toString(16).padStart(2, "0")).join("");
}

/** Compares without giving away how much matched by how long it took. */
async function same(a, b) {
  const [x, y] = await Promise.all([hash(a), hash(b)]);
  let diff = 0;
  for (let i = 0; i < x.length; i++) diff |= x.charCodeAt(i) ^ y.charCodeAt(i);
  return diff === 0;
}
