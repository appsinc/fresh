# The CI gates' environment, matching `ubuntu-latest` closely enough to trust.
#
# **amd64 on purpose, even on an Apple Silicon host.** GitHub's runners are
# x86_64, Google ships Chrome for Linux on amd64 only, and arm64 Ubuntu has no
# usable Chromium package (`chromium-browser` is a snap stub that cannot run in
# a container). Emulation costs minutes; a gate that cannot run costs a push,
# a wait and a read to learn one fact.
FROM --platform=linux/amd64 ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive

# Mirrors .github/actions/setup, plus what the job-specific steps install:
# lavapipe for the goldens' Vulkan device, Chrome for their pixel diff.
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends \
      curl ca-certificates gnupg build-essential pkg-config git \
      libdbus-1-dev libxkbcommon-dev libwayland-dev mold \
      mesa-vulkan-drivers vulkan-tools \
 && curl -fsSL https://dl.google.com/linux/linux_signing_key.pub \
      | gpg --dearmor -o /usr/share/keyrings/google-chrome.gpg \
 && echo "deb [arch=amd64 signed-by=/usr/share/keyrings/google-chrome.gpg] \
http://dl.google.com/linux/chrome/deb/ stable main" \
      > /etc/apt/sources.list.d/google-chrome.list \
 && apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends google-chrome-stable \
 && rm -rf /var/lib/apt/lists/*

RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal \
      --default-toolchain 1.100.0 -c clippy -c rustfmt -t wasm32-unknown-unknown
ENV PATH=/root/.cargo/bin:$PATH
RUN cargo install cargo-nextest --locked

# **`psql`, because `xtask migrate` shells out to it**, and a container has no
# Docker to borrow one from the way a developer's machine does.
RUN apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends postgresql-client \
 && rm -rf /var/lib/apt/lists/*

# **Chrome refuses to start as root without `--no-sandbox`.** CI never hits
# this because its runner is an ordinary user; here everything is root, and
# Chrome exits 1 with nothing on stdout, which reads as "Chrome is missing"
# rather than "Chrome declined". The wrapper keeps that container-only detail
# out of the harness, which is right to launch a real browser plainly.
RUN printf '#!/bin/sh\nexec /usr/bin/google-chrome --no-sandbox "$@"\n' \
      > /usr/local/bin/chrome-ci && chmod +x /usr/local/bin/chrome-ci
ENV CHROME=/usr/local/bin/chrome-ci
