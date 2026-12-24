# 0330: the control plane answers only a request addressed to this server by a name that can be its own: an address, a local name, a reverse proxy's name, or one given with `--control-host`

- Status: decided, 2026-12-24
- Recorded by: the owner's agent harness, in the pull request that adds this record
- Implemented in: `crates/server/src/addressed.rs` (the rule), `crates/server/src/control/`
  (`http.rs`: what a request is addressed to; `routes.rs`: asked before any route),
  `crates/server/src/upnp.rs` (`Renderers::misdirected`), `crates/server/src/config.rs`
  (`--control-host`), `crates/server/src/health.rs`,
  `integrations/homeassistant/custom_components/chorus/` (`name_refused`),
  `docs/control-plane.md`, `deploy/README.md`
- Builds on: [0026](0026-http-and-server-sent-events-for-the-control-plane.md) (HTTP, hand
  written), [0182](0182-the-app-is-served-under-app.md) and
  [0190](0190-the-app-installs-behind-the-login.md) (the app behind the household's reverse
  proxy and its login)

## Context

A request says whom it is for in its `Host` header. The control plane has no login of its own,
by decision, so what it serves and changes should be served and changed only for a request that is
for this server. HTTP has a rule and a status for that (RFC 9110 sections 7.4 and 15.5.20).

A server cannot know every name it has. People reach it by its address, by its `.local` name, by a
name their router or a container network gives it, or through a reverse proxy with a public name;
Home Assistant, Prometheus, `chorusctl` and the endpoints do the same. None of that may need
anything new to be set.

## Decision

1. **Every route of the control listener** (page, app, reads, event streams, uploads, commands,
   and a path that names none) is answered only when the request is addressed to one of:
   - **an IP address**, IPv4, or IPv6 in brackets;
   - **a name only this network can answer for**: any name of one label (`localhost`, `chorus`, a
     container's; in public DNS only a registry can have an address on one, and a few country
     registries do, `ws` for one), and any name under the suffixes below;
   - **a listed name**, `--control-host NAME`, repeatable, on any port;
   - **a public name, when the request came through a reverse proxy**. A client leaves the port it
     dialled out of `Host` only when it is its scheme's own. So one that dialled this listener
     names this listener's port, and one that dialled a proxy on 80 or 443 names none. A proxy
     that speaks `https` on another port is known by `Sec-Fetch-Site`, which a browser sends for
     `https` addresses and never for a plain one elsewhere on the network. This listener's own
     port is never a proxy's, whatever else the request says.
2. **The suffixes**: `.local`, `.localhost`, `.test`, `.home.arpa`, `.internal`, `.lan`, `.home`,
   `.localdomain`. Public DNS has no hosts under any of them, and the first five are reserved so:

   | suffix | why |
   |---|---|
   | `.local` | link-local by definition, asked by multicast (RFC 6762 section 3) |
   | `.localhost`, `.test` | never registered (RFC 6761 sections 6.3 and 6.2) |
   | `.home.arpa` | for home networks; the public delegation leads to servers with no names (RFC 8375 sections 4 and 7) |
   | `.internal` | reserved from delegation, permanently (ICANN Board, 2024-07-29) |
   | `.home` | not reserved, but ICANN's Board stopped every application for it (2018-02-04) |
   | `.lan`, `.localdomain` | not reserved, and what many routers and resolvers hand out; not in the root zone (IANA's list of 2026-12-23) |

   The last three rest on what the root zone holds today. Were one ever delegated, it leaves the
   list in `addressed.rs`. `.lan` is the one to watch: ICANN's 2026 round has an application for it
   (CD2694T-T26351), in evaluation on 2026-12-24. It stays until then, because routers hand it out.
3. **No `Host`, or an empty one, is answered**, in HTTP/1.1 too, where RFC 9112 section 3.2 asks
   for a `400`: scripts and old clients leave it out and have always been served, and a browser
   never does. **Two `Host` headers, or a value that is no name or address with an optional port,
   is `400`**, as that section asks. A target in absolute form is read, and its host counts instead
   of the header (section 3.2.2); it used to match no route.
4. **The refusal is `421 Misdirected Request`**, whose definition is this case; `403` already
   means "a command from a page of another origin" here. Under `/api/` it is the catalog's
   `error` message, elsewhere one plain sentence, because there a person has the address open.
   Both name the name, and say to use the IP address or the `.local` name, or to add
   `--control-host`.
5. **It is logged once per name**, for at most 32 names: whoever sends the requests chooses them.
6. **The UPnP listener** has the same rule without the proxy and without the list. A control point
   asks by the address in `LOCATION`, which is always an IP address here.
7. **No environment variable**: the deploy files pass options as arguments, this one too.

## Why

- The port tells a proxy from the listener with nothing to configure, and it is the client that
  says it. `X-Forwarded-*` is not used: any client can set it. `Via` is not used: nginx and Apache
  do not add it by default. A list of trusted proxy addresses would be new setup for every
  household that has a proxy today.
- The list adds to the rule and does not replace it, so naming one direct name never cuts off the
  proxy's.
- `--control-host` takes no wildcard and no port: one name is one line, and the port is the
  listener's business.

## What was not chosen

- **Refusing every public name that is not listed.** It is simpler, and it would stop working on
  the day of the upgrade for every household whose reverse proxy has a public name.
- **More suffixes.** `fritz.box` and `ts.net` are names in public DNS (somebody else registered
  `fritz.box` in January 2024, and its maker had to claim it), so they are listed by whoever uses
  them. `.corp`, `.intranet` and `.private` are company names, not a home's.
- **Asking the resolver whether a name leads here.** It answers from wherever the name's owner
  points it, and makes a request wait for DNS.

## What it costs

A few direct uses of a public name now need `--control-host`, and say so: the server's own port by
a public DNS name (`nas.example.net:4020`, a `fritz.box` or `ts.net` name), a container's name with
its network or namespace after a dot (`chorus.media` is a public name's shape too), a proxy that speaks
plain HTTP on a port other than 80, a program that is not a browser through an `https` proxy on a
port other than 443, a proxy on this listener's own port number, a proxy that is given the server
by a public name and passes that name on, and a listener that is itself on port 80 behind a
plain-HTTP proxy.

The rule knows the port the listener is on and not the one a container publishes it as. A
deployment publishes it under the same number; `deploy/README.md` says so.

## What was read

- RFC 9110 sections 7.2, 7.4 and 15.5.20, RFC 9112 section 3.2, RFC 6761 sections 6.2 and 6.3,
  RFC 6762 section 3 and appendix G, RFC 8375 sections 3 to 7, RFC 1035 section 2.3.4
  (https://www.rfc-editor.org/), read 2026-12-24.
- https://data.iana.org/TLD/tlds-alpha-by-domain.txt, version 2026122300, read 2026-12-24.
- ICANN's list of the applications in its 2026 round (https://newgtldprogram-aps.icann.org/), and
  the address records of the names of one label in public DNS, read 2026-12-24.
- ICANN Board resolutions 2024.07.29.06 (`.INTERNAL`) and of 2018-02-04 (`.CORP`, `.HOME`,
  `.MAIL`), https://www.icann.org/en/board-activities-and-meetings/, read 2026-12-24.
- Fetch (https://fetch.spec.whatwg.org/), "forbidden request-header", and W3C Fetch Metadata
  (https://w3c.github.io/webappsec-fetch-metadata/), section 3, read 2026-12-24.
- web-platform-tests results for `fetch/metadata` (https://wpt.fyi/), Chrome 159, Firefox 162 and
  Safari 27.3, read 2026-12-24: no `Sec-Fetch-Site` reaches a plain-HTTP address of another host,
  after a redirect from `https` either. The same was seen in Chromium 156 on the development host.
- The Host each proxy passes on, read 2026-12-24: nginx
  (https://nginx.org/en/docs/http/ngx_http_proxy_module.html, the upstream's by default; which
  block takes a name none has: https://nginx.org/en/docs/http/request_processing.html), Traefik
  (https://doc.traefik.io/traefik/, `passHostHeader`, the client's), Caddy
  (https://caddyserver.com/docs/caddyfile/directives/reverse_proxy, the client's), Apache
  (https://httpd.apache.org/docs/2.4/mod/mod_proxy.html, `ProxyPreserveHost`, the upstream's).
- News reports on `fritz.box` and the title of WIPO decision D2024-0706, found by a search on
  2026-12-24; the decision itself was not read.
