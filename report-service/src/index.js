// AionComics' report service: takes reports sent from the app, keeps them with their pictures and
// files, lets the person who sent one see where it stands and answer, and gives the maintainer a
// page to read them, set where they stand and reply.
//
// Routes:
//   POST /api/reports                  a new report        -> { id, token }
//   GET  /api/reports/:id              where it stands     (Authorization: Bearer <token>)
//   POST /api/reports/:id/messages     an answer           (Authorization: Bearer <token>)
//   /admin/                            the maintainer's dashboard (public/admin), signed in with the
//                                      ADMIN_PASSWORD secret; its data comes from /admin/api
//
// Once a day (the cron in wrangler.toml) the files of reports long done are removed. With the
// NTFY_TOPIC secret set, a new report or message sends an alert to that ntfy.sh topic.

const MOST_BODY = 45 << 20; // a report as sent: 30 MB of files, in base64, and the rest
const MOST_FILE = 25 << 20; // one file, as stored
const MOST_FILES = 12;
const PER_HOUR = 8; // reports from one place in an hour
// From everyone, in a day: well inside the free plan, which allows 1,000 files stored a day.
const PER_DAY = 300;
const FILES_PER_DAY = 800;
const FULL = "The report service is full for today. It will go by itself tomorrow.";
// The files of a report done this long ago are removed (its words stay), and of any report
// nobody has touched in a year.
const KEEP_DONE_DAYS = 90;
const KEEP_ANY_DAYS = 365;
const DONE = ["fixed", "released", "closed", "wontfix"];
const KIND_NAMES = {
  broke: "Something broke",
  crash: "Crash or freeze",
  slow: "Slow",
  pages: "Pages look wrong",
  guided: "Guided View",
  library: "Library or files",
  details: "Wrong details",
  hard: "Hard to use",
  bugs: "It bugs me",
  idea: "An idea",
};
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
  async fetch(req, env, ctx) {
    try {
      return await route(req, env, ctx);
    } catch (e) {
      if (e instanceof Response) return e;
      console.error(e);
      return json({ error: "Something went wrong on the report service." }, 500);
    }
  },
  async scheduled(event, env, ctx) {
    ctx.waitUntil(cleanup(env));
  },
};

async function route(req, env, ctx) {
  const url = new URL(req.url);
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts[0] === "api" && parts[1] === "reports") {
    if (parts.length === 2 && req.method === "POST") return create(req, env, ctx, url);
    const id = Number(parts[2]);
    if (!Number.isInteger(id)) return json({ error: "No such report." }, 404);
    const report = await owned(req, env, id);
    if (parts.length === 3 && req.method === "GET") return json(await view(env, report));
    if (parts.length === 4 && parts[3] === "messages" && req.method === "POST") return answer(req, env, ctx, url, report);
  }
  if (parts[0] === "admin") return admin(req, env, parts.slice(1), url);
  return json({ error: "Not here." }, 404);
}

// ---------- the app's side ----------

async function create(req, env, ctx, url) {
  const body = await readBody(req);
  const sender = await hash((req.headers.get("CF-Connecting-IP") ?? "unknown") + (env.SALT ?? "aion"));
  const hourAgo = Date.now() - 3600_000;
  const recent = await env.DB.prepare("SELECT COUNT(*) AS n FROM reports WHERE sender = ? AND created > ?").bind(sender, hourAgo).first();
  if ((recent?.n ?? 0) >= PER_HOUR) return json({ error: "That's a lot of reports in an hour. It will go by itself a little later." }, 429);

  const files = cleanFiles(body.attachments);
  const day = await today(env);
  if (day.reports >= PER_DAY || day.files + stored(files) > FILES_PER_DAY) return json({ error: FULL }, 429);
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
  alert(env, ctx, `New report #${row.id}`, `${KIND_NAMES[body.kind] ?? "A report"}, from AionComics ${str(body.app, 20) || "?"}`, `${url.origin}/admin/#/report/${row.id}`);
  return json({ id: row.id, token });
}

async function answer(req, env, ctx, url, report) {
  const body = await readBody(req);
  const text = str(body.text, 8000);
  if (!text.trim()) return json({ error: "Write something first." }, 400);
  const files = cleanFiles(body.attachments);
  if (stored(files) && (await today(env)).files + stored(files) > FILES_PER_DAY)
    return json({ error: "The report service can't take more files today. Send it without them, or try again tomorrow." }, 429);
  await saveFiles(env, report.id, files);
  const now = Date.now();
  await env.DB.prepare("INSERT INTO messages (report, author, text, files, at) VALUES (?, 'you', ?, ?, ?)")
    .bind(report.id, text, JSON.stringify(files.map((f) => f.name)), now)
    .run();
  // Answered: no longer waiting on them.
  const status = report.status === "waiting" ? "looking" : report.status;
  await env.DB.prepare("UPDATE reports SET updated = ?, status = ? WHERE id = ?").bind(now, status, report.id).run();
  alert(env, ctx, `New message on report #${report.id}`, "They answered in AionComics.", `${url.origin}/admin/#/report/${report.id}`);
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

/** Files that will be stored (some only name one already sent). */
const stored = (files) => files.filter((f) => f.data).length;

/** Reports and files that came in over the last day, from everyone. */
async function today(env) {
  const since = Date.now() - 86400_000;
  const got = await env.DB.prepare(
    `SELECT (SELECT COUNT(*) FROM reports WHERE created > ?1) AS reports,
       (SELECT COALESCE(SUM(json_array_length(body, '$.attachments')), 0) FROM reports WHERE created > ?1) +
       (SELECT COALESCE(SUM(json_array_length(files)), 0) FROM messages WHERE at > ?1 AND author = 'you') AS files`,
  )
    .bind(since)
    .first();
  return { reports: got?.reports ?? 0, files: got?.files ?? 0 };
}

async function saveFiles(env, id, files) {
  for (const f of files) {
    if (!f.data) continue;
    const bytes = Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0));
    await env.FILES.put(`${id}/${f.name}`, bytes, { metadata: { type: f.type } });
  }
}

// ---------- once a day: removing files of reports long done ----------

async function cleanup(env) {
  const now = Date.now();
  const { results } = await env.DB.prepare(
    `SELECT id, body FROM reports WHERE cleared = 0 AND
       ((status IN (${DONE.map(() => "?").join(", ")}) AND updated < ?) OR updated < ?)
     ORDER BY updated LIMIT 100`,
  )
    .bind(...DONE, now - KEEP_DONE_DAYS * 86400_000, now - KEEP_ANY_DAYS * 86400_000)
    .all();
  // The free plan allows 1,000 removals a day: what's left waits for tomorrow.
  let budget = 900;
  for (const r of results) {
    const { results: msgs } = await env.DB.prepare("SELECT files FROM messages WHERE report = ?").bind(r.id).all();
    const names = [...(parse(r.body).attachments ?? []).map((a) => a.name), ...msgs.flatMap((m) => parse(m.files, []))];
    if (names.length > budget) break;
    await Promise.all(names.map((n) => env.FILES.delete(`${r.id}/${n}`)));
    budget -= names.length;
    await env.DB.prepare("UPDATE reports SET cleared = ? WHERE id = ?").bind(now, r.id).run();
  }
}

// ---------- alerts on the phone (ntfy.sh) ----------

/** Says that something came in, never what it says: the alert goes through ntfy.sh. */
function alert(env, ctx, title, text, click) {
  if (!env.NTFY_TOPIC) return;
  const sent = fetch(`https://ntfy.sh/${encodeURIComponent(env.NTFY_TOPIC)}`, {
    method: "POST",
    headers: { Title: title, Click: click, Tags: "speech_balloon" },
    body: text,
  }).catch((e) => console.error("alert", e));
  ctx?.waitUntil?.(sent);
}

// ---------- the maintainer's dashboard ----------
// The page itself is in public/admin (served as it is); what it shows comes from /admin/api, for
// whoever has signed in with the ADMIN_PASSWORD.

const SESSION_DAYS = 30;

async function admin(req, env, parts, url) {
  if (parts[0] !== "api") return new Response("Not here.", { status: 404 });
  if (!env.ADMIN_PASSWORD) return json({ error: "Set the ADMIN_PASSWORD secret first." }, 503);
  const [, what, idText, ...rest] = parts;

  if (what === "login" && req.method === "POST") {
    const body = await readBody(req);
    if (!(await same(str(body.password, 200), env.ADMIN_PASSWORD))) return json({ error: "That's not the password." }, 401);
    const until = Date.now() + SESSION_DAYS * 86400_000;
    return json({ ok: true }, 200, { "Set-Cookie": cookie(`${until}.${await sign(env, String(until))}`, SESSION_DAYS * 86400, url) });
  }
  if (what === "logout") return json({ ok: true }, 200, { "Set-Cookie": cookie("", 0, url) });
  if (!(await signedIn(req, env))) return json({ error: "Sign in first." }, 401);

  if (what === "me") return json({ ok: true });
  if (what !== "reports") return json({ error: "Not here." }, 404);
  if (!idText) return json(await listReports(env));

  const id = Number(idText);
  const report = Number.isInteger(id) ? await env.DB.prepare("SELECT * FROM reports WHERE id = ?").bind(id).first() : null;
  if (!report) return json({ error: "No such report." }, 404);

  if (rest[0] === "file" && rest[1]) {
    const got = await env.FILES.getWithMetadata(`${id}/${decodeURIComponent(rest.slice(1).join("/"))}`, { type: "arrayBuffer" });
    if (!got.value) return new Response("Not found", { status: 404 });
    return new Response(got.value, { headers: { "Content-Type": got.metadata?.type ?? "application/octet-stream", "Cache-Control": "private, max-age=86400" } });
  }
  if (req.method === "DELETE") {
    const keys = await env.FILES.list({ prefix: `${id}/` });
    await Promise.all(keys.keys.map((k) => env.FILES.delete(k.name)));
    await env.DB.prepare("DELETE FROM messages WHERE report = ?").bind(id).run();
    await env.DB.prepare("DELETE FROM reports WHERE id = ?").bind(id).run();
    return json({ ok: true });
  }
  if (req.method === "POST") {
    const body = await readBody(req);
    const now = Date.now();
    const status = STATUSES[body.status] ? body.status : report.status;
    const version = body.version === undefined ? report.version : str(body.version, 20).trim() || null;
    const text = str(body.reply, 8000).trim();
    if (text) await env.DB.prepare("INSERT INTO messages (report, author, text, files, at) VALUES (?, 'team', ?, '[]', ?)").bind(id, text, now).run();
    await env.DB.prepare("UPDATE reports SET status = ?, version = ?, updated = ?, seen = ? WHERE id = ?").bind(status, version, now, now, id).run();
    return json(await reportDetail(env, { ...report, status, version, seen: now }));
  }
  // Read: it's no longer new to you.
  const now = Date.now();
  await env.DB.prepare("UPDATE reports SET seen = ? WHERE id = ?").bind(now, id).run();
  return json(await reportDetail(env, { ...report, seen: now }));
}

async function listReports(env) {
  const { results } = await env.DB.prepare(
    `SELECT r.id, r.status, r.version, r.kind, r.title, r.app, r.created, r.updated, r.seen, r.cleared, r.body,
       (SELECT COUNT(*) FROM messages m WHERE m.report = r.id) AS messages,
       (SELECT MAX(at) FROM messages m WHERE m.report = r.id AND m.author = 'you') AS lastFromThem
     FROM reports r ORDER BY r.updated DESC LIMIT 1000`,
  ).all();
  return {
    statuses: STATUSES,
    reports: results.map((r) => {
      const body = parse(r.body);
      const pictures = (body.attachments ?? []).filter((a) => /\.(png|jpe?g|gif|webp)$/i.test(a.name));
      return {
        id: r.id,
        status: r.status,
        version: r.version,
        kind: r.kind,
        family: body.family ?? "bug",
        title: r.title || "Untitled report",
        app: r.app,
        created: r.created,
        updated: r.updated,
        messages: r.messages,
        files: (body.attachments ?? []).length,
        picture: r.cleared ? null : (pictures[0]?.name ?? null),
        unread: !r.seen || r.seen < r.created || (r.lastFromThem ?? 0) > r.seen,
        line: Object.values(body.answers ?? {})[0] ?? "",
      };
    }),
  };
}

async function reportDetail(env, r) {
  const { results } = await env.DB.prepare("SELECT author, text, files, at FROM messages WHERE report = ? ORDER BY at").bind(r.id).all();
  return {
    id: r.id,
    status: r.status,
    version: r.version,
    kind: r.kind,
    title: r.title,
    app: r.app,
    created: r.created,
    updated: r.updated,
    cleared: r.cleared || null,
    body: parse(r.body),
    messages: results.map((m) => ({ from: m.author, text: m.text, at: m.at, files: parse(m.files, []) })),
  };
}

async function signedIn(req, env) {
  const raw = (req.headers.get("Cookie") ?? "").split(/;\s*/).find((c) => c.startsWith("aion_admin="))?.slice(11) ?? "";
  const [until, mac] = raw.split(".");
  if (!until || !mac || Number(until) < Date.now()) return false;
  return same(mac, await sign(env, until));
}

async function sign(env, text) {
  const key = await crypto.subtle.importKey("raw", new TextEncoder().encode(`${env.ADMIN_PASSWORD}|${env.SALT ?? ""}`), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const mac = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(text));
  return [...new Uint8Array(mac)].map((x) => x.toString(16).padStart(2, "0")).join("");
}

function cookie(value, maxAge, url) {
  const secure = url.protocol === "https:" ? "; Secure" : "";
  return `aion_admin=${value}; Path=/admin; HttpOnly; SameSite=Strict; Max-Age=${maxAge}${secure}`;
}

function parse(text, fallback = {}) {
  try {
    return JSON.parse(text);
  } catch {
    return fallback;
  }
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

const json = (value, status = 200, headers = {}) => new Response(JSON.stringify(value), { status, headers: { "Content-Type": "application/json", ...headers } });
const str = (v, n) => (typeof v === "string" ? v.slice(0, n) : "");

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
