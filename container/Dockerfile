# The server that a team shares. `container/pack.sh` puts the programs of a release into the folder `programs`.
FROM alpine:3
LABEL org.opencontainers.image.source=https://github.com/M0xoo/everytest \
      org.opencontainers.image.description="The server of EveryTest that a team shares" \
      org.opencontainers.image.licenses=Apache-2.0
ARG TARGETARCH
COPY programs/${TARGETARCH}/licenses/ /usr/share/licenses/everytest/
COPY programs/${TARGETARCH}/bin/ /usr/local/bin/
RUN adduser -D -h /data everytest
USER everytest
WORKDIR /data
VOLUME /data
EXPOSE 4300
CMD ["everytest", "server"]
# Last, as they are new each time.
ARG VERSION REVISION
LABEL org.opencontainers.image.version=$VERSION org.opencontainers.image.revision=$REVISION
