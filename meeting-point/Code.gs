// Theater Puppet's meeting point: where two Puppets find each other over the
// internet (src/link.rs). A Google Apps Script web app, run from Google Drive.
//
// The Character's Puppet leaves its internet address here under a join code;
// the friend's Puppet types the code, reads that address and leaves its own.
// Then they connect PC to PC and this entry is deleted. Nothing is kept:
// entries live in the script's cache and vanish after 5 minutes at most.
//
// Or by Discord and a password (no code): the friend sending gives only a
// password; each Character names that friend's Discord id and the password.
// From them the Puppets make a "sender room" (the friend's) and, for each
// Character, a tag and a room of its own (hex digits: this script never sees
// an id or the password). A Character leaves its address in its room every
// 10 seconds while its friend is in the Discord call, and its tag in the
// friend's sender room; the friend's Puppet reads the tags listed there and
// finds each Character in its room.
//
// Setup: README.md next to this file.

// Shown to everyone before their Puppet sends its IP address here: the name
// people know you by (not your email)
const OWNER = "Theater Puppet";

// How long a join code waits (seconds)
const TTL = 300;

// How long a room's entry stays without its Character's side coming back (seconds)
const ROOM_TTL = 30;

function doGet(e) {
  const p = (e && e.parameter) || {};
  const cache = CacheService.getScriptCache();
  const lock = LockService.getScriptLock();
  lock.waitLock(10000);
  try {
    switch (p.action) {
      case "hello":
        return reply({ ok: true, owner: OWNER, version: 3 });

      case "host": {
        if (!isAddress(p.addr)) return reply({ ok: false, error: "no address given" });
        let code;
        do { code = makeCode(); } while (cache.get(code));
        const token = makeToken();
        cache.put(code, JSON.stringify({ host: p.addr, host_local: clean(p.local), token: token }), TTL);
        return reply({ ok: true, code: code, token: token, owner: OWNER });
      }

      case "join": {
        const code = normalCode(p.code);
        const row = read(cache, code);
        if (!row) return reply({ ok: false, error: "no such join code (mistyped, or older than 5 minutes)" });
        if (row.friend) return reply({ ok: false, error: "someone already joined with this code: ask for a new one" });
        if (!isAddress(p.addr)) return reply({ ok: false, error: "no address given" });
        row.friend = p.addr;
        row.friend_local = clean(p.local);
        cache.put(code, JSON.stringify(row), TTL);
        return reply({ ok: true, host: row.host, host_local: row.host_local, token: row.token, owner: OWNER });
      }

      case "poll": {
        const row = read(cache, normalCode(p.code));
        if (!row || row.token !== p.token) return reply({ ok: false, error: "no such join code" });
        return reply({ ok: true, friend: row.friend || "", friend_local: row.friend_local || "" });
      }

      case "done": {
        const code = normalCode(p.code);
        const row = read(cache, code);
        if (row && row.token === p.token) cache.remove(code);
        return reply({ ok: true });
      }

      // The Character's side, waiting in its room: its address left (again),
      // and the friend's when they've come
      case "room_host": {
        const key = roomKey(p.room);
        const nonce = cleanNonce(p.nonce);
        if (!key || !nonce) return reply({ ok: false, error: "no room given" });
        if (!isAddress(p.addr)) return reply({ ok: false, error: "no address given" });
        let row = read(cache, key);
        // (a new wait: a friend who came to an older one is forgotten)
        if (!row || row.host_nonce !== nonce) row = { host_nonce: nonce };
        row.host = p.addr;
        row.host_local = clean(p.local);
        cache.put(key, JSON.stringify(row), ROOM_TTL);
        // (its tag listed in its friend's sender room, for their Puppet to find)
        const sender = roomKey(p.sender);
        const tag = cleanTag(p.tag);
        if (sender && tag) {
          const list = listeners(cache, sender);
          list[tag] = Date.now();
          cache.put("sender:" + sender, JSON.stringify(list), ROOM_TTL);
        }
        return reply({ ok: true, friend: row.friend || "", friend_local: row.friend_local || "", friend_nonce: row.friend_nonce || "" });
      }

      // The friend's side: the Characters waiting for them (their tags)
      case "listeners": {
        const sender = roomKey(p.sender);
        if (!sender) return reply({ ok: false, error: "no room given" });
        return reply({ ok: true, tags: Object.keys(listeners(cache, sender)) });
      }

      // The friend's side: the Character's address, theirs left for it
      case "room_join": {
        const key = roomKey(p.room);
        const nonce = cleanNonce(p.nonce);
        if (!key || !nonce) return reply({ ok: false, error: "no room given" });
        if (!isAddress(p.addr)) return reply({ ok: false, error: "no address given" });
        const row = read(cache, key);
        if (!row || !row.host) return reply({ ok: false, error: "not there yet" });
        row.friend = p.addr;
        row.friend_local = clean(p.local);
        row.friend_nonce = nonce;
        cache.put(key, JSON.stringify(row), ROOM_TTL);
        return reply({ ok: true, host: row.host, host_local: row.host_local || "", host_nonce: row.host_nonce, owner: OWNER });
      }

      // The Character's side connected (or gave up): its room emptied
      case "room_done": {
        const key = roomKey(p.room);
        const row = key && read(cache, key);
        if (row && row.host_nonce === cleanNonce(p.nonce)) cache.remove(key);
        return reply({ ok: true });
      }

      default:
        return reply({ ok: false, error: "unknown action" });
    }
  } finally {
    lock.releaseLock();
  }
}

function reply(o) {
  return ContentService.createTextOutput(JSON.stringify(o)).setMimeType(ContentService.MimeType.JSON);
}

function read(cache, code) {
  const raw = code && cache.get(code);
  return raw ? JSON.parse(raw) : null;
}

// "ABCD-1234": letters that don't look alike, four digits
function makeCode() {
  const letters = "ABCDEFGHJKMNPQRSTUVWXYZ";
  let s = "";
  for (let i = 0; i < 4; i++) s += letters.charAt(Math.floor(Math.random() * letters.length));
  return s + "-" + String(Math.floor(Math.random() * 10000)).padStart(4, "0");
}

// The session's secret: 16 hex digits, in every packet between the two Puppets
function makeToken() {
  let s = "";
  for (let i = 0; i < 16; i++) s += Math.floor(Math.random() * 16).toString(16);
  return s;
}

function normalCode(code) {
  const c = String(code || "").toUpperCase().replace(/[^A-Z0-9]/g, "");
  return c.length === 8 ? c.slice(0, 4) + "-" + c.slice(4) : "";
}

function isAddress(a) {
  return /^\d{1,3}(\.\d{1,3}){3}:\d{1,5}$/.test(String(a || ""));
}

function clean(a) {
  return isAddress(a) ? a : "";
}

// A room: 64 hex digits (made by the Puppets from the Discord ids and the password)
function roomKey(room) {
  const r = String(room || "").toLowerCase();
  return /^[0-9a-f]{64}$/.test(r) ? "room:" + r : "";
}

// A Character's tag in a sender room: 32 hex digits
function cleanTag(t) {
  const c = String(t || "").toLowerCase();
  return /^[0-9a-f]{32}$/.test(c) ? c : "";
}

// A sender room's Characters (tag -> when last seen), those gone quiet left out
function listeners(cache, sender) {
  const list = read(cache, "sender:" + sender) || {};
  const now = Date.now();
  for (const t of Object.keys(list)) {
    if (now - list[t] > ROOM_TTL * 1000) delete list[t];
  }
  return list;
}

// A side's nonce: 16 hex digits
function cleanNonce(n) {
  const c = String(n || "").toLowerCase();
  return /^[0-9a-f]{16}$/.test(c) ? c : "";
}
