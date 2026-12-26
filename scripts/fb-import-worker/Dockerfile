# The Facebook reader on the box. Real Chrome, no disguise. noVNC is only so a person can log in by hand in this browser (start-login.sh): the session is created here, never copied here.
FROM mcr.microsoft.com/playwright:v1.66.1-noble
# Bun runs the reader (owner 2026-12-19/21: Bun for everything we run). The same pinned binary as eno.vn's image. The base image keeps
# its Node; nothing here uses it. Measured 2026-12-21: Playwright 1.66.1 under Bun 1.5.0 opens a persistent Chrome profile, keeps its
# cookies and reads pages as under Node.
COPY --from=oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d /usr/local/bin/bun /usr/local/bin/bun
RUN apt-get update && apt-get install -y --no-install-recommends x11vnc novnc websockify xvfb && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY package.json login.mjs worker.mjs reader.mjs start-login.sh ./
# Playwright's version is the one in package.json, exact, and the base image's tag above: keep the two the same.
RUN bun install --no-save && bun node_modules/playwright/cli.js install chrome && chmod +x start-login.sh
# apply-fb-import.sh starts it as this user too; its home folder on the box belongs to it (1001).
USER pwuser
