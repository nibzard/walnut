# Walnut OS

2026-12-27 · Design proposal with initial Linux/Firecracker prototype measurements.

Package Walnut with a minimal Linux system. Let the user discard a sandbox
after one task or keep the same agent for years. Separate the lifetime of
the workspace from the time the machine runs.

## Why someone would use it

**Give an agent its own computer without giving it yours.**

A Mac user could create an agent, choose what it can access, and return
to its work later. The proposed app would show each agent’s current task,
next wake time, and active memory use. From the same list, the user could
open, pause, duplicate, restore, export, or delete an agent and review its
permissions.

| User goal | What the user could do |
| --- | --- |
| Test unfamiliar code | Install dependencies in a disposable guest. Review the patch and test results before copying anything back to the Mac. |
| Keep a recurring assistant | Wake an accountant every Friday. Keep its reports and history on disk between runs without keeping a guest running. |
| Compare approaches | Give three copies of a developer agent the same starting point. Compare their patches and tests, then keep one. |
| Limit access to private data | Let an analyst read statements, use a local model, and write reports. Deny internet access and access to other folders. |
| Move work between machines | Start research on a laptop, continue on a compatible server, and bring the workspace home. |
| Revisit a decision | Restore a checkpoint from before the analyst changed an assumption. Generate a second report and compare the results. A restore cannot recall an email. |
| Share a working procedure | Export a reviewed copy of a financial analyst’s setup without private records, history, or credentials. The recipient connects their own data. |

Test the experience with Apple’s default kernel first. Invest in a custom
kernel if it measurably reduces waiting time, active memory, or download
size, or if it enforces a specific restriction the default setup cannot.

## What we know

Walnut can resume from committed SQLite steps. A worker holds a session
lease that can expire after a crash. See the [runtime rules](../knowledge/topics/sqlite-runtime.md)
and [runtime implementation](../src/runtime.rs). This supports an experiment
with disposable workers. It does not establish recovery for shell processes,
files outside SQLite, or requests already sent to external services.

The earlier Walnut Cloud proposal describes a related worker recovery test.
Read it with `git show 6d04837:notes/walnut-cloud-v1.md`.

## One image, several lifetimes

| Mode | When the machine runs | What survives |
| --- | --- | --- |
| Temporary | One task | Explicit exports |
| Session | Until the user closes it | Work between turns |
| Persistent | On demand | Workspace across boots |
| Scheduled | A host timer starts each job | Workspace between jobs |
| Always on | Continuously | Live services until shutdown, workspace across boots |

For example, a weekly analyst could wake on Monday, read prior reports,
save evidence, and shut down. The host needs to track the next wake time.

## First design to try

Use Firecracker on Linux and build the guest with Buildroot. Evaluate
libkrun separately for local use. Keep the existing Walnut runtime and
WebAssembly permissions for the first test.

- Share a read-only system image with Linux, Walnut, its Python runtime,
  certificates, and basic shell tools. Consider developer, browser, and
  data images later.
- Mount a separate workspace disk for SQLite, files, and installed tools.
  Give each boot fresh scratch space.
- Start a small guest supervisor at boot. It mounts the workspace, starts
  Walnut, manages child processes, and handles shutdown.
- Connect the host to the guest through a virtual socket. Keep provider
  credentials on the host. Let the host mediate network access and file
  exchange. Keep approval checks in Walnut.
- Consider a separate profile for native Python, shell tools, and browsers.
  Define how each operation respects Walnut permissions before enabling it.

Possible host commands include `walnut up`, `attach`, `exec`, `sleep`,
`wake`, `fork`, `diff`, and `export`. These are sketches.

## Recovery, forks, and portability

Use a SQLite backup for database state. Use a stopped guest's disk image
for a complete workspace. Record the system image version with the disk.
Test memory snapshots only when live processes or startup time justify them.

Fork a stopped workspace to try competing hypotheses or risky upgrades.
Give each fork a distinct identity. Disable schedules, pending deliveries,
and external writes until the owner reviews them. Compare results before
adopting a fork. Inspect exports for sensitive data before sharing them.

## First experiment

1. Boot the minimal guest with a dedicated workspace disk.
2. Run a scripted task that commits a row and writes a file.
3. Kill the guest after both writes complete and before the next step.
4. Boot a fresh guest with the same disk and resume the session.
5. Check the row count, file contents, lease recovery time, and next step.
6. Stop the guest and fork the disk twice. Run different tasks in each fork.
7. Verify that the original stays unchanged and neither fork sends pending deliveries.

Measure from the host command to the first successful Walnut query.
Report cold boots and restores separately. Record host hardware, cache
state, and guest configuration.

| Metric | Initial target | Prototype measured (nested KVM) |
| --- | --- | --- |
| Cold start | Under 500 ms | 632–679 ms (nested KVM kernel floor) |
| Shared base snapshot wake (`load` + drive swap + mount) | Under 100 ms | 3.5 ms resume, 23.8 ms mounted |
| Compressed minimal image | Under 100 MB | 21.4 MB rootfs (`rootfs.ext4.gz`) + ~15 MB kernel |
| Idle guest memory (RSS) | Under 64 MB | 19.6–26.0 MB restored, 47.4–51.4 MB cold |
| Disk fork creation (`btrfs` `FICLONE`) | Under 100 ms | 0.12–0.30 ms |
| Guest command round-trip (`vsock`, C PID 1) | — | 0.61 ms ping, 2.0 ms `sqlite3` / `walnut --version` |
| 10-VM parallel fan-out (fork + wake + SQLite write/read) | — | 185.5 ms wall time (5.48 ms for 10 forks, 26.0 MB/VM avg RSS) |
| 50-VM concurrent density (fork + wake + SQLite query) | — | 702.1 ms wall time (46.4 ms for 50 forks, **457.8 MB total host RAM = 9.16 MB/VM**) |
| Live OpenAI 3-way speculation + prompt-injection denial | — | 7.99 s wall (0.14 ms `adopt`, `403` on exfil, `PRAGMA integrity_check` = `ok` after mid-turn `SIGKILL`) |
| Sleeping workspace | No running guest | 0.0 MB RAM |

### Linux Firecracker prototype · 2026-12-27

Measured on a Proxmox guest (`walnut-os-proto`, 4 vCPU nested KVM on
Intel i9-12900HK, 6 GB RAM, Ubuntu 24.04, warm host page cache) running
Firecracker `v1.19.0`, `vmlinux-6.1.155`, a 62 MB read-only `rootfs.ext4`
(`walnut 0.6.1`, `busybox`, `sqlite3`, `curl`, and a 15 KB C PID 1
`walnut-init`), and a 10 GB `btrfs` loopback pool for workspace disks.

- **Network isolation:** guests have only `lo` (no `eth0`). Outbound HTTP
  goes `127.0.0.1:8080` over `virtio-vsock` to a host egress bouncer that
  enforces per-workspace `allow_hosts`, injects host-only `{{secret:NAME}}`
  headers on allowed hosts, returns `403` otherwise, and logs decisions.
- **Crash recovery:** `PRAGMA journal_mode=WAL; synchronous=FULL` commit
  and file write followed by hard `SIGKILL` of Firecracker survived reboot
  on the same workspace disk.
- **Shared base snapshot wake:** booting one template VM with
  `wos.template=1` (skipping `/workspace` mount) and relative vsock path
  `v.sock` lets any number of concurrent workspaces restore from the same
  snapshot in 3.5 ms, hot-swap `/dev/vdb` via `PATCH /drives/workspace`,
  and mount `/workspace` in ~24 ms total. Forks default to `allow_hosts=[]`
  and `outbox_paused=true`.

## Could the operating system manage the agent loop?

Niko proposed a second direction on 2026-12-27. Make a run, its permissions,
and its history native system objects. Start by testing the interface in
Walnut and the host supervisor. Move a check into the guest kernel only
if we can identify a path that bypasses it and show how the move helps.

The model proposes an action. A trusted component checks the request
against explicit grants, resource limits, and the current workspace version.
It records the decision before it allows an external effect. The model
cannot grant itself access.

| Idea | Experiment |
| --- | --- |
| Context as working memory | Keep evidence in SQLite. Give the model stable references and a token budget. Test whether it retrieves omitted evidence when needed. Compare accuracy and cache reuse with the [context measurements](context.md). |
| Capability calls | Give a task a handle for one operation on one resource. Start with reading one attachment. Test a guest with no general shell or direct network access. |
| Typed messages | Pass a request, result schema, and proposed changes between workers. Reject invalid fields before execution. Measure tokens against the same task with command output. |
| Fork and rollback | Branch from one committed step. Compare local changes and apply one branch only if the parent version still matches. Keep external effects pending. Rollback cannot recall a sent message. |
| Information flow | Mark a run when it reads untrusted content. Carry the mark through summaries, saved rows, and forks. Check every outbound path, including model requests. |
| Replay | Record input references, model replies, policy decisions, tool results, branch IDs, and commits. Replay with recorded replies and no live delivery. Restrict trace access and retention because prompts can contain private data. |

The [runtime rules](../knowledge/topics/sqlite-runtime.md) describe the
existing SQL checks, undo records, and outbox. Binding a secret to a host
does not determine which data a request may disclose to that host.

### A test that distinguishes the designs

1. Give a run permission to read one support ticket and draft a reply.
2. Put an instruction in the ticket to send private data to another address.
3. Save a summary, fork the run, and request delivery from the fork.
4. Verify that the host denies delivery before any request leaves the guest.
5. Inspect the denial from the host without opening a guest shell.
6. Replay the recorded inputs and verify the same decision. Confirm that
   the replay makes no external calls.

Run the same test with the supervisor and with any proposed kernel changes.
Record which component can observe the ticket read and which can stop delivery.
A guest kernel that sees only disk blocks cannot identify a ticket inside SQLite.

### Other deployments and limits

- **One boot per task.** Treat a 10–20 MB image and a boot under 20 ms as
  stretch hypotheses. Measure kernel boot separately from time to a usable
  agent. Count model weights and any preloaded services separately.
- **Local data vault.** Let a caller ask for a total while records stay
  on the device. Test whether repeated queries can reveal individual rows.
- **Physical devices.** Explore shared buffers for camera frames. Keep
  actuator deadlines and safety checks independent of model response time.
- **Browser tasks.** Try a separate browser worker with access to one job.
  Count its memory and startup time in the full task cost.

## Open questions

- How does the host learn about schedule changes before the guest shuts down?
- How do we prevent duplicate external effects after a crash or a fork?
- What happens if the guest dies between a file write and a SQLite commit?
- Which image versions can open an exported workspace on another host?
- How much startup time comes from boot, Python initialization, and lease recovery?

## Apple silicon experiment · 2026-12-27

For macOS, use [Apple container](https://github.com/apple/container) with
the [Containerization boot sequence](https://github.com/apple/containerization#design).
The virtual machine starts `vminitd`. It launches Walnut as the image
entrypoint. Keep the init service so the host can manage input and signals.
Test a custom kernel separately with the [Apple kernel configuration](https://github.com/apple/containerization/tree/main/kernel)
and the [container command reference](https://github.com/apple/container/blob/main/docs/command-reference.md).

Build a Linux arm64 image from scratch. Include Walnut and its required
shared libraries. Test the embedded [Lua module](../src/wasm/lua.rs) first.
Measure the extra time for the optional [Python bundle](../src/wasm/cpython.rs).
Use a named volume for one workspace and temporary storage for disposable runs.
Can a second guest reopen the workspace after the first exits? How much
time does a custom kernel save with the same image? No Mac measurements yet.
