# Managed relay deployment candidate

Endpoint: `wss://relay-horizon.draimcido.net:9443/v1/relay`.
This is a prepared configuration, not evidence that the owner's host is deployed or accepted.
The probe on 2026-12-14 received TCP connection refused on port 9443.

## Host inputs

- Docker Engine with Compose v2.
- DNS A/AAAA records for the endpoint that reach this host and inbound TCP 9443.
- An existing dedicated TLS directory containing a publicly trusted certificate chain in
  `fullchain.pem` and its matching `privkey.pem`, valid for `relay-horizon.draimcido.net`.
  Use root ownership for this dedicated directory and both files: directory mode `0700`,
  private key `0600`, certificate chain `0644`. Caddy runs as root with all capabilities dropped
  except `NET_BIND_SERVICE`, so it must own the protected files; it cannot bypass their permissions.
  Copy the actual files here, since symlink targets outside this bind mount are unavailable. Keep this directory
  outside the release folder. Set up renewal with the owner's certificate manager.
- A free Docker subnet. The template uses `172.29.51.0/24`; check host routes and existing Docker
  networks, then adjust the subnet and both static addresses together if needed.

The Compose project publishes only TCP 9443. The relay's port 8765 and Caddy's admin endpoint stay
inside its network. Manual certificate loading avoids taking host ports 80/443 for issuance or
redirects. See [Caddy's certificate-file contract](https://caddyserver.com/docs/caddyfile/directives/tls).

## Prepare and validate

Verify the archive's adjacent `.sha256` file with `sha256sum -c` before unpacking it into a new
release directory. The archive has a `relay/` directory; run the following there.
Copy `.env.managed.example` to `.env.managed`, review its values and confirm both certificate files
exist under `RELAY_TLS_DIR`. Real environment files and TLS keys are excluded from the archive.

```sh
docker compose --env-file .env.managed -f compose.managed.yaml -p draimhorizon-managed config --quiet
docker compose --env-file .env.managed -f compose.managed.yaml -p draimhorizon-managed run --rm --no-deps caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
```

These commands validate configuration and certificate loading. They do not publish the service port.
For an already running managed project, validate inside its Caddy container with `exec -T caddy caddy
validate --config /etc/caddy/Caddyfile --adapter caddyfile` instead of creating another one-off container
at the same static IP.

The managed service explicitly sets `RELAY_ACCESS_TOKEN` and `RELAY_DEEPL_API_KEY` empty, even if a
private deployment's values exist in the operator's shell. Client authentication still requires
the signed Ed25519 challenge. The old token-protected DeepL service mode is separate.

## Start after approval

For an update, first retain the previous release directory and `.env.managed`, record the existing
relay image ID (`docker compose ... images -q relay`) and tag that image `draimhorizon-relay:rollback`.
Do this before building a replacement. Retain the Caddy configuration and TLS directory as well.

```sh
docker compose --env-file .env.managed -f compose.managed.yaml -p draimhorizon-managed up -d --build --wait --wait-timeout 90
curl --fail --show-error https://relay-horizon.draimcido.net:9443/healthz
docker compose --env-file .env.managed -f compose.managed.yaml -p draimhorizon-managed ps
```

The health reply currently identifies relay service `1.3.0`, independently of the mod/deployment
bundle version. Keep TLS verification enabled. A health reply alone does not establish client
authentication, same-realm discovery or encrypted delivery. The [`--wait` contract](https://docs.docker.com/reference/cli/docker/compose/up/)
waits for healthy/running containers; follow it with the external TLS and client checks.

After certificate renewal, validate and reload Caddy in this project with `exec -T caddy caddy reload
--config /etc/caddy/Caddyfile --adapter caddyfile`. Loading certificate files does not renew them.

## Acceptance and rollback

Before enabling public distribution, test two real clients with the retained local identities:
authenticate, discover peers on the same Minecraft server, confirm mutual friendship consent and
exchange an encrypted message. Test realm isolation, shutdown, network loss and relay restart.
Confirm delivery resumes within 30 seconds after recovery, then run the proposed 48-hour soak with
client authentication/delivery monitoring and capacity checks. Cross-client acceptance still depends
on completing the Sunrise adapter. This preparation does not establish failover or rolling restart.

To roll back an update, return to the retained release directory and its environment/configuration,
override `RELAY_IMAGE=draimhorizon-relay:rollback`, then run this project's `up -d --no-build --pull never
--wait --wait-timeout 90`. On the first deployment, `docker compose ... stop` stops only this named
project. Do not remove its volumes or the TLS directory during rollback. Client identity, contacts
and friendships live on the clients; this relay keeps presence/queues in memory and clients reconnect
after a restart. Recheck external TLS health and actual client delivery after rollback.
