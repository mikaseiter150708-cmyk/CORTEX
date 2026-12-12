#!/usr/bin/env node
// Part of scripts/p5_record.sh seed: signs in to the invented record with the test profile the
// check-date seed made (demo-password.txt in the record, 0600), turns the sign-in at start and the
// start film off, and installs the demo corpus through the service. Only talks to 127.0.0.1.
//   node scripts/p5_setup.mjs <record folder>
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { request } from "node:http";

const home = process.argv[2];
if (!home) {
  console.error("usage: p5_setup.mjs <record folder>");
  process.exit(2);
}
const token = readFileSync(join(home, "api.token"), "utf8").trim();
const port = Number(readFileSync(join(home, "api.port"), "utf8").trim());
const api = (method, path, body) =>
  new Promise((resolve, reject) => {
    const data = body === undefined ? undefined : JSON.stringify(body);
    const req = request(
      {
        host: "127.0.0.1",
        port,
        path,
        method,
        headers: {
          "x-cortex-token": token,
          "content-type": "application/json",
        },
      },
      (res) => {
        let buf = "";
        res.on("data", (c) => (buf += c));
        res.on("end", () => {
          let v = {};
          try {
            v = JSON.parse(buf);
          } catch {}
          if ((res.statusCode ?? 500) >= 400)
            reject(
              new Error(
                `${method} ${path}: ${res.statusCode} ${buf.slice(0, 300)}`,
              ),
            );
          else resolve(v);
        });
      },
    );
    req.on("error", reject);
    if (data !== undefined) req.write(data);
    req.end();
  });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
for (let i = 0; i < 60; i++) {
  try {
    await api("GET", "/api/lock");
    break;
  } catch {
    await sleep(500);
  }
}
const password = readFileSync(join(home, "demo-password.txt"), "utf8").trim();
const lock = await api("GET", "/api/lock");
if (lock.locked === true)
  await api("POST", "/api/lock/unlock", { username: "demo", password });
await api("PATCH", "/api/lock/settings", {
  login_at_start: false,
  start_film: "off",
  password,
});
console.log("installing the demo corpus…");
console.log(JSON.stringify(await api("POST", "/api/demo/install", {})));
// the Range views: the record's fields (No AI) and the invented bridges and transfers of a
// development record (debug build only; bridge and transfer detection is phase 6)
console.log(JSON.stringify(await api("POST", "/api/range/demo-links", {})));
// let the service's jobs (spaces, fields, directions) run on the new entries before it stops
for (let i = 0; i < 240; i++) {
  const st = await api("GET", "/api/status");
  const busy = (st.jobs ?? []).length;
  if (busy === 0 && i > 4) break;
  await sleep(1000);
}
console.log(JSON.stringify((await api("GET", "/api/status")).counts));
