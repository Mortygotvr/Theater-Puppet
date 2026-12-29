# Theater Puppet's meeting point

Two Puppets on different internet connections use this to find each other:
a friend's Puppet sends their tracking to your Puppet Character. It runs as a
Google Apps Script web app from your Google Drive, free, with no server of
your own.

It only introduces the two PCs. Each Puppet leaves its internet address here
under a join code, the other reads it, and then they connect directly. The
entry is deleted once they're connected, or after 5 minutes. Nothing is
stored anywhere else: it uses the script's cache, not a Sheet.

Theater Puppet already comes with one: leave the **Meeting point** box empty
to use it. Set up your own only if you'd rather not use that one.

## Setting it up (once)

1. Go to [script.google.com](https://script.google.com) and click **New project**.
2. Delete what's in `Code.gs` and paste in [Code.gs](Code.gs) from this folder.
3. Change `OWNER` at the top to the name people know you by. Everyone sees
   it in Puppet before their IP address is sent here. Don't use your email.
4. Click **Deploy → New deployment**. Under *Select type*, pick **Web app**, then set:
   - *Execute as*: **Me**
   - *Who has access*: **Anyone**
5. Click **Deploy**, allow the access Google asks for, and copy the **Web app
   URL**. It ends in `/exec`.
6. Paste that URL into the **Meeting point** box, in a Puppet Character's
   *🌍 Moved by a friend* or a Theater Puppet's *🌍 Send my tracking to a
   friend*. Both sides must use the same meeting point.

After you change the code, use **Deploy → Manage deployments → Edit → New
version**. That keeps the same URL.

## By Discord and a password (no code)

Instead of a join code, each side can name the other's Discord user ID and
both the same password (8 characters or more). Their Puppets then connect by
themselves while both are in the Discord call Puppet listens to (💬 Discord
voice on, with the call's channel id), and again after a drop.

The meeting point never sees the IDs or the password: each Puppet turns them
into a "room", 64 hex digits, and only that is sent. While its friend is in
the call, the Character's side asks the meeting point every 10 seconds.

## Limits

- Google limits how often a script can run each day. A join takes about a
  dozen calls, which is far below that limit.
- A strict router on either side (symmetric NAT, common on mobile hotspots)
  can block the direct connection after the introduction. When that happens,
  Puppet says so. Those people can use Tailscale, or forward a port and use
  a direct code instead.
