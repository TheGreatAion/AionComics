# AionComics report service

Receives the bug reports and feedback sent from AionComics (Settings › Help & feedback, or Ctrl+Shift+F), keeps them with their pictures and files, and lets the person who sent one see replies and answer. It runs on Cloudflare Workers, using a D1 database for reports and replies and Workers KV for files. Both fit in Cloudflare's free plan, which has no card on file and stops at its limits instead of charging.

## Put it online

You need Node.js and a free Cloudflare account.

```
cd report-service
npm install
npx wrangler login
npx wrangler d1 create aioncomics-reports
npx wrangler kv namespace create FILES
```

Put the two ids those commands print into `wrangler.toml`, then:

```
npx wrangler d1 execute aioncomics-reports --remote --file schema.sql
npx wrangler secret put ADMIN_PASSWORD
npx wrangler secret put SALT
npx wrangler deploy
```

`SALT` is any long random text: it keeps the record of where reports came from (used only to limit how many arrive from one place in an hour) from being read back.

`deploy` prints the service's address, such as `https://aioncomics-reports.<you>.workers.dev`. Put it in `REPORT_URL` in `src-tauri/src/reports.rs` and build AionComics. Until then, AionComics offers to save reports as a file instead of sending them.

To try a copy of AionComics against a service without building it in, start AionComics with the `AION_REPORT_URL` environment variable set to the address.

## Reading reports

Open `/admin/` on the service's address and sign in with the `ADMIN_PASSWORD` (you stay signed in for 30 days on that browser). Reports are listed on the left, newest activity first, with the ones you haven't read marked New; filter them by where they stand or by kind, or search. Opening one shows what was written, the steps, screenshots and clips, any panels the person fixed in Guided View drawn as boxes, their PC and recent errors. Below that you set where it stands (Looking into it, Waiting on them, Fixed, In an update and so on), fill in the version it was fixed in and reply. The person who sent it sees the status and replies in AionComics. Keys: `j` and `k` move through the list, `/` searches, Ctrl+Enter sends a reply.

## Trying it on this PC

```
npx wrangler d1 execute aioncomics-reports --local --file schema.sql
echo ADMIN_PASSWORD=test > .dev.vars
npx wrangler dev
```

Then start AionComics with `AION_REPORT_URL=http://localhost:8787`.

## Limits

A report carries 30 MB of files at most (25 MB for any one), and one place can send 8 reports an hour. The free plan allows 1,000 new files and 100,000 requests a day.
