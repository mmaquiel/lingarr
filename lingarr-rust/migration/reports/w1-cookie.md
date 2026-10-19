# w1-cookie report

## Status

Complete on `rm/w1-cookie`. Nothing pushed.

## Changes

- Protected requests and `/auth/authenticated` renew the seven-day cookie only
  after strictly more than half its lifetime has passed (02 Cookie, 08
  Authentication). The expiry remains inside the signed value, preserving the
  existing cookie format and attributes.
- Rejected signed sessions, including deleted users, are cleared on 401 in both
  authentication paths (09 Q45). Sign-in still sets the cookie; logout clears it.

## Tests

- `./ci.sh --quick -p lingarr-server`: PASS (formatting, Clippy, 31 tests).
- Regression coverage runs on SQLite and PostgreSQL: fresh and three-day cookies
  emit no `Set-Cookie`; four-day cookies renew with a fresh signed seven-day expiry;
  renewed cookies stay fresh; protected error responses follow the same rule.
- A deterministic test checks immediately before, exactly at, and immediately
  after the half-lifetime boundary. HTTP tests cover sign-in, fresh/aged logout,
  and deleted-user 401 cookie clearing on protected routes, the session probe,
  and logout.
