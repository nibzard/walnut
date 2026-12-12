# Wake Walnut on Linux

Use `uv run walnut schedule WHEN "prompt"` to queue a one-time run. For
example, `uv run walnut schedule 2027-01-15T09:00:00+01:00 "Summarize my open tasks"`.
Add `--every 86400` for a fixed 24-hour interval. After downtime, the worker
queues the latest missed occurrence for each repeating schedule.

Run `uv run walnut tick` to process due work manually.

1. Copy the service and timer files to `~/.config/systemd/user/`.
2. Create `~/.config/walnut/tick.env` with `WALNUT_PROJECT` set to the absolute
   path to the checkout. Set `WALNUT_DB` if you use a custom database. Supply
   `OPENAI_API_KEY` through the service environment or this file. Restrict the
   file to your user if you store credentials there.
3. Run `systemctl --user daemon-reload`.
4. Run `systemctl --user enable --now walnut-tick.timer`.

Use `journalctl --user -u walnut-tick.service` to inspect runs. The timer wakes
once per minute while the user manager runs. If it must run when you log out,
enable lingering for your account with `loginctl enable-linger`.
