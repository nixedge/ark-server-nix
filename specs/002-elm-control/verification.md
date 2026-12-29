# Elm control feature verification

Local implementation and isolated acceptance passed on `002-elm-control` (2026-12-29). The consuming Valaam build is the only remaining acceptance task. No production deployment, stop/restart, restore or push has been performed.

## Results

| Check | Result |
| --- | --- |
| `nix develop --command cargo test` | Passed: 19 core tests and 1 CLI integration test |
| `nix develop --command cargo test --features web` | Passed: 25 unit tests, 1 CLI integration test and 3 HTTP integration tests |
| Strict Clippy, default and `--features web`, all targets | Passed with `--deny warnings` |
| `nix fmt` and `git diff --check` | Passed after removing Markdown trailing whitespace |
| `nix build` (default), `ark-web`, `ark-frontend` | Passed |
| Elm optimized build and tests in offline Nix sandbox | Passed: 7 decoder/state/interaction tests |
| Browser acceptance | Passed: actual Rust HTTP/assets, typed local broker fixture, all requested controls, unknown-player acknowledgment, keyboard cancel/focus, stable snapshot selection, reload recovery, mobile layout and stale controls |
| HTTP/systemd VM | Passed: actual broker/services, dedicated user/private socket, ordinary-user denial, credential redaction, previews/player changes, deduplication, conflicts, save/update/lifecycle operations, worker recovery after broker/HTTP restart, failed shutdown reporting and failed upgrade leaving maps stopped |
| Existing lifecycle VM | Passed: readiness ordering, stop isolation, concurrent upgrade shutdown/sequential start and failed update semantics |
| Real-ZFS/API restore VM | Passed: source pruning refusal, exact world/profile restore, safety and newer snapshot retention, other-map isolation, previously stopped/running restart behavior, failure guards, retention, reboot and fresh-account/catalog-map bootstrap |
| Disabled-module and enabled-web contract evaluation | Passed: disabled imports enable no ARK/web service/account; enabling web preserves map service settings and opens no TCP port by default |
| Frontend packaging isolation | A temporary CSS-only edit preserved the exact arkctl output path; the CSS was restored byte-for-byte |
| `nix flake check -L` | Passed: all local flake checks, including the above browser/VM/format/build integrations |
| Consuming Valaam candidate build | Pending: remembered `/home/sam/home/network` is absent in this session; current path requested from the owner |

## Built outputs

- arkctl: `/nix/store/ni4rc2zcpqkzwnxmzyiihw765h4xi20m-arkctl-0.1.0`
- ark-web/broker: `/nix/store/a0mb61847gid51k9r03pn2zyxbrkq5vs-ark-web-0.1.0`
- Elm assets: `/nix/store/1w8wmp6rzd5iqs6ngg8n47sp93x2lcpw-ark-frontend-0.1.0`
- Browser screenshots: `/nix/store/yfr1mw0lmyhzg6r7xs8x49grgh330a3j-ark-browser-acceptance/{ark-desktop,ark-mobile}.png`
- Lifecycle VM: `/nix/store/zx2nsa8399rvrbanaydvhjpd7zaa48hb-vm-test-run-ark-lifecycle`
- HTTP/systemd VM: `/nix/store/28wjlznc8bb650g1s0ka7lbzk20nw2jk-vm-test-run-ark-web-control`
- ZFS/API restore VM: `/nix/store/nf58xq9pymacyn58s6r4ryf2z0hxkswh-vm-test-run-ark-zfs-snapshots`

## Failures investigated and corrected

- Initial Elm sandbox build used a 0.19.1 cache directory with pinned compiler 0.19.2. Aligned the compiler manifest/cache; the same offline derivation then built and tested successfully.
- Strict Clippy initially identified a collapsible conditional and test-module placement. Corrected these without changing the approach.
- The first lifecycle API VM hit the production three-starts-per-hour limit while repeatedly restarting the fake Island map. Journal confirmed `start-limit-hit`; raised only the fake service's burst allowance. Production limits remain unchanged.
- Initial browser derivation used the old Chromium `chrome-linux` directory; corrected it to the pinned package's `chrome-linux64` path. Cancellation checks now wait for asynchronous focus/removal.
- A browser reload race let the first status response erase recovered-operation feedback. Corrected initialization and added an Elm regression test; the browser rerun passed.
- Retention tests advance the VM clock by eleven hours; an immediate restore preview was correctly rejected as stale. The fixture now waits for a fresh read observation, without retrying mutations.
- Review caught and removed a potential double-start restore race. Web restore uses a single blocking request; CLI/TUI requests remain asynchronous.
- Workers verify the service Result after waiting for systemd jobs, so an ExecStop failure cannot be reported as a clean save/shutdown. The HTTP VM explicitly exercises this failure.

## Limits and next step

VM games/RCON are fixtures; ZFS uses real isolated test pools. Browser tests use the production Rust HTTP/static server with a local broker fixture; the VMs separately exercise the actual privileged broker and executors. These checks do not replace real ASA acceptance or authorize live disruption.

Resolve the current network-repo path, build a Valaam candidate against this worktree and proposed web settings without changing the deployed input/config, and compare existing map interfaces. Shared Rust paths changed and eventual activation can restart maps. Deployment, real restore/reboot acceptance, publication and pushing remain separately authorized actions.
