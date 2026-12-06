# SSH-forwarded Unix socket is the only transport

The Shim reaches the Daemon only through an SSH remote forward of a Unix socket. We rejected TCP
ports (any user on the Remote host can connect to a loopback port, so we would need our own auth)
and pub/sub relays such as ntfy (nssh's approach, which supports mosh but sends every URL through
a third party). SSH already authenticates and encrypts, and a 0600 socket limits access to the
user and root.

## Consequences

- mosh is not supported: it has no SSH channel to carry the Link. Do not "fix" this by adding a
  relay transport without revisiting this ADR.
- rowser has no crypto or credentials of its own.

## Note (2026-11-27)

Still SSH only, but since ADR 0010 the transport is the Link's stdio, not a forwarded Unix
socket. A direct LAN or Tailscale transport was considered again and rejected for v1.0 (ADR 0009).

## Note (2026-12-06)

The mosh consequence above no longer holds. Since ADR 0009 the Link is the Daemon's own `ssh`
process and never uses the user's session, so programs in a mosh session (or any other session
on the host) reach the Outpost socket as usual. A mosh user needs only an `ssh` login to the host
with no prompt, or `rowser host connect`. The transport is still SSH only (#97).
