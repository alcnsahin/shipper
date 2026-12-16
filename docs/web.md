# Web UI

`shipper` ships with a local web interface that can do everything the CLI
does. It is optional: the CLI keeps working exactly as before, and both use
the same configuration files.

```bash
shipper web                 # start the UI in this terminal and open the browser
shipper service start       # or run it in the background
```

The server listens on `http://127.0.0.1:7878` by default and is only reachable
from this machine.

## What you can do in the browser

| CLI | Web UI |
| --- | --- |
| `shipper init` | Project → **Setup (init)**: values detected from `app.json`, `eas.json`, Xcode and Gradle are pre-filled; writes `shipper.toml` and the missing credentials section of `~/.shipper/config.toml`. Adding the second platform later works too. |
| `shipper validate` | Project → **Overview**: every check with its level (error / warning / info). |
| `shipper deploy ios\|android\|all [--dry-run] [--verbose]` | Project → **Deploy**: runs the real CLI in the project folder and streams its output live. Prompts (keystore generation, keystore password, "upload the existing build?") are answered in the box under the log; answers are never written to the log, and the box can hide what you type. **Cancel** stops the deploy and every tool it started (xcodebuild, Gradle, uploads). |
| editing `shipper.toml` | Project → **shipper.toml**: editor with validation before saving; the previous file is kept as `shipper.toml.bak`. |
| editing `~/.shipper/config.toml` | **Global config**: same editor, plus a **Telegram test message** button. |
| copying keys into `~/.shipper` | **Keys**: upload `.p8`, `.json`, `.keystore`, password files; they are saved with `chmod 600`, existing files are never overwritten without asking (the old one is kept as a backup). File contents are never shown. One click makes every key private. |
| — | **History**: every deploy (from the browser *and* from the terminal) with status, duration, per-platform results and the full log. |
| — | **Doctor** (`shipper doctor` in the terminal): checks Xcode, CocoaPods, JDK, Android SDK, Node/EAS and friends. |

A deploy started in a terminal locks the project; the UI shows the lock and
refuses to start a second deploy. A lock left by a crashed deploy can be
cleared from the Overview tab.

The UI is available in Turkish and English (selector at the bottom left).

## Commands

```text
shipper web [--host 127.0.0.1] [--port 7878] [--no-open] [--new-token]

shipper service start   [--host] [--port] [--open]   # run in the background
shipper service stop
shipper service restart [--host] [--port]
shipper service status                              # URL with the access token
shipper service install [--host] [--port]           # start at login (launchd / systemd --user)
shipper service uninstall

shipper doctor
```

`service install` writes `~/Library/LaunchAgents/dev.shipper.web.plist` on
macOS and `~/.config/systemd/user/shipper-web.service` on Linux. The `PATH`
of the shell that ran `install` is saved into it so Xcode, Gradle, Node and
CocoaPods are found the same way as in your terminal. Run `install` again
after changing your toolchain.

## Security

- The server binds to `127.0.0.1` unless `--host` says otherwise. Binding to
  another address prints a warning: anyone who can reach the port and has the
  token can start deploys with your signing keys.
- Every API call needs the access token in `~/.shipper/web/token`
  (`chmod 600`). `shipper web` prints a link that contains it; the browser
  stores it locally and removes it from the address bar.
  `shipper web --new-token` replaces it and signs out every browser.
- Strict `Content-Security-Policy`, no third-party scripts, no external
  requests. Nothing leaves your machine except what a deploy itself sends to
  Apple, Google and Telegram.
- Key file contents are never returned by the API.

## Files

Everything is plain JSON next to the existing configuration — no database:

```text
~/.shipper/
├── config.toml
├── web/
│   ├── token            # access token (0600)
│   ├── projects.json    # projects added to the UI
│   ├── service.json     # background server: pid, address
│   └── server.log       # background server output
└── history/
    ├── <run-id>.json    # one deploy: command, status, times, results
    └── <run-id>.log     # its full output
```

Deleting `history/` or `web/projects.json` is safe.

## Limitations

- The first `shipper deploy ios` of an Expo project runs `eas credentials`,
  which needs an interactive terminal. Run that one deploy in a terminal;
  later deploys work from the browser.
- Prompts are plain text questions; the answer box is the terminal's stdin.
