# The disk of a machine: what tests need on Linux, EveryTest, and the door that lets a connection in.
FROM public.ecr.aws/ubuntu/ubuntu:24.04@sha256:86e3eba23a12ea0a8ca5bb5bd5031eee819f29989902554c324cfc57bf2b3f5c
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git iproute2 procps sqlite3 vim-tiny xz-utils \
  && rm -rf /var/lib/apt/lists/*
RUN set -e; version=v24.24.0; \
  case $(uname -m) in \
    x86_64) name=x64 sum=e18f625c59096773a08eabc889e41a9b44a265478ca3ad36441b66f8216dde17 ;; \
    aarch64) name=arm64 sum=1d72b6c0f94bed300f455af7a57c373b1b899cf6768c51176b336a200db5de31 ;; \
  esac; \
  curl -fsSLo /tmp/node.tar.xz "https://nodejs.org/dist/$version/node-$version-linux-$name.tar.xz"; \
  echo "$sum  /tmp/node.tar.xz" | sha256sum -c; \
  tar -xJf /tmp/node.tar.xz -C /usr/local --strip-components=1 --exclude='*.md' --exclude=LICENSE; \
  rm /tmp/node.tar.xz
RUN useradd --create-home --uid 1001 --shell /bin/bash tester
COPY door /opt/door
RUN cd /opt/door && npm ci --ignore-scripts --no-audit --no-fund
RUN npx --yes playwright@1.66.1 install-deps chromium \
  && su tester -c 'npx --yes playwright@1.66.1 install --only-shell chromium' \
  && rm -rf /var/lib/apt/lists/* /home/tester/.npm /root/.npm
COPY everytest /opt/everytest
RUN ln -s /opt/everytest/*/everytest /usr/local/bin/everytest
COPY --chown=tester first /home/tester/first
EXPOSE 8080
CMD ["node", "/opt/door/door.mjs"]
