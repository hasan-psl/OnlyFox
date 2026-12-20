# OnlyFox Security Model & Privileged Boundary

> **Status:** Initial system daemon implemented (`IPC_PROTOCOL_VERSION = 1`).
> Update this document whenever a privileged method, approved path, external
> binary invocation, or Polkit action is added or modified.

## Core Security Invariants

1. **Unprivileged desktop client:** `onlyfox-desktop` never requires root and never
   links `onlyfox-pkg-apt` write paths or `tokio`.
2. **No arbitrary root execution:** `onlyfox-daemon` exposes only explicit, strongly
   typed, allow-listed Firefox and Mozilla-APT operations. No generic command string,
   URL, package name, or caller-supplied filesystem path is accepted.
3. **No shell interpolation:** External commands execute via `onlyfox_core::ProcessRunner`
   with structured `(program, &[OsString])` arguments and `LC_ALL=C.UTF-8`.
4. **Fail-closed Polkit authorization:** Every mutating D-Bus call verifies:
   - non-empty D-Bus unique sender name from message headers,
   - valid bounded `cancellation_id` (`[A-Za-z0-9._:-]`, max 128 bytes),
   - `org.freedesktop.PolicyKit1.Authority.CheckAuthorization` directly over `zbus`
     (zero duplicate `zbus` major version).
   Any missing sender, bus error, timeout, or denial returns `AuthorizationDenied` /
   `OperationInterrupted` before touching disk or invoking `apt-get`.
5. **Unprivileged profile management:** `onlyfox-profiles` runs solely inside
   `onlyfox-desktop`; `onlyfox-daemon` has `ProtectHome=true` and never accesses `~/.mozilla`.
6. **Theme/plugin isolation:** `onlyfox-theme-engine` and `onlyfox-renderer` have zero
   dependency on `onlyfox-ipc` or `onlyfox-daemon`, so themes cannot invoke privileged actions.
7. **Approved filesystem scope:**

| Path | Purpose |
| :--- | :--- |
| `/etc/apt/sources.list.d/onlyfox-mozilla.sources` | Managed official Mozilla APT deb822 repository |
| `/etc/apt/keyrings/packages.mozilla.org.asc` | Validated ASCII-armored Mozilla OpenPGP public key (max 64 KiB, private keys rejected) |
| `/etc/apt/preferences.d/onlyfox-mozilla` | Scoped Firefox APT priority pinning rules |
| `/var/lib/onlyfox/backups/` | Atomic rollback backup copies created prior to replacing/removing managed files |

## D-Bus & Polkit Mapping

- Bus name: `org.onlyfox.SystemService1` (owned strictly by `root` via `data/dbus/org.onlyfox.SystemService1.conf`)
- Object path: `/org/onlyfox/SystemService1`
- Protocol version: `1`

| Interface | Methods | Polkit Action ID |
| :--- | :--- | :--- |
| `org.onlyfox.ServiceInfo1` | `GetServiceInfo` | *(read-only)* |
| `org.onlyfox.MozillaRepository1` | `VerifyRepository` | *(read-only)* |
| `org.onlyfox.MozillaRepository1` | `AddMozillaRepository`, `RemoveMozillaRepository`, `InstallSigningKey`, `RemoveSigningKey` | `org.onlyfox.system.manage-mozilla-repository` |
| `org.onlyfox.SourcePolicy1` | `ApplySourcePreference` | `org.onlyfox.system.manage-source-policy` |
| `org.onlyfox.PackageManager1` | `InstallFirefox`, `UpdateFirefox`, `RemoveFirefox` | `org.onlyfox.system.manage-firefox-packages` |

All three Polkit actions default to `allow_any=no`, `allow_inactive=no`,
`allow_active=auth_admin_keep` (`data/polkit/org.onlyfox.policy`).

## Systemd Hardening

`data/systemd/onlyfox-daemon.service` applies `PrivateTmp=true`, `ProtectHome=true`,
`ProtectSystem=strict` with explicit `ReadWritePaths`, `ProtectKernelTunables=true`,
`ProtectKernelModules=true`, `ProtectControlGroups=true`, `LockPersonality=true`, and
`MemoryDenyWriteExecute=true`.

## Verified Unauthorized-Access Defenses

Tested in `apps/system-service/tests/security_tests.rs`:
- `DenyAllAuthorizer` blocks every mutating method without creating/modifying files or calling `apt-get`.
- Missing sender identity fails closed even if an authorizer would otherwise allow it.
- Invalid `cancellation_id` (newline/shell characters) is rejected.
- Unsupported architectures, empty/oversized/binary/private OpenPGP keys, unknown channels,
  and unknown source preferences are rejected with `IpcError::InvalidArgument`.
- Desktop error classification maps unavailable, denied, interrupted, unsupported, and failed
  D-Bus errors into distinct `ServiceCallOutcome` variants.
