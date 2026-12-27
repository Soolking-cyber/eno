# Job watch

Emails support@eno.vn when a scheduled job (any `eno-*` or `reach-*` unit with an active timer) fails and does not recover by
itself. The rules are in the header of `eno-job-watch.py`.

Install or update, on the box as root, from this directory:

```bash
install -m 0755 eno-job-watch.py /opt/eno/bin/.eno-job-watch.py.new
/usr/bin/python3 -I -c 'import sys; compile(open(sys.argv[1], "rb").read(), sys.argv[1], "exec")' /opt/eno/bin/.eno-job-watch.py.new
mv -f /opt/eno/bin/.eno-job-watch.py.new /opt/eno/bin/eno-job-watch.py
install -m 0644 eno-job-watch.service eno-job-watch.timer /etc/systemd/system/
systemctl daemon-reload && systemctl enable --now eno-job-watch.timer
```

- `eno-job-watch.py --dry-run` prints what a scan would send and changes nothing.
- `eno-job-watch.py --test` sends one test email; `--test resend` sends it through the fallback.
- Off: `systemctl disable --now eno-job-watch.timer`. What it remembers is `/run/eno-job-watch/state.json` (gone after a reboot).
- The jobs in `REQUIRED` (backup, restore drill, deletion deadlines) are also reported when their timer is off.
- It cannot report the whole server, or the mail server on it, being down: support@eno.vn is a mailbox on this server
  (`.github/workflows/outside-check.yml` does that from outside).
  Nor can it report itself: `systemctl status eno-job-watch.service` shows its last scan.
