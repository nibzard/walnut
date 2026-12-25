# Wake Walnut on Linux

Use `walnut schedule WHEN "prompt"` to queue a one-time run. For
example, `walnut schedule 2027-01-15T09:00:00+01:00 "Summarize my open tasks"`.
Add `--every 86400` for a fixed 24-hour interval. After downtime, the worker
queues the latest missed occurrence for each repeating schedule.

Run `walnut worker --once` to process due work manually.

1. From the repository root, run
   `cargo install --locked --path . --root "$HOME/.local"`.
2. Copy the service and timer files from `adapters/systemd/` to
   `~/.config/systemd/user/`. The service runs `~/.local/bin/walnut worker --once`.
3. Create `~/.config/walnut/tick.env`. Set `WALNUT_DB` if you use a custom database. Supply
   `OPENAI_API_KEY` through the service environment or this file. Restrict the
   file to your user if you store credentials there.
4. Run `systemctl --user daemon-reload`.
5. Run `systemctl --user enable --now walnut-tick.timer`.

Use `journalctl --user -u walnut-tick.service` to inspect runs. The timer wakes
once per minute while the user manager runs. If it must run when you log out,
enable lingering for your account with `loginctl enable-linger`.
