# The server that a team shares. `container/pack.sh` puts the programs of a release into the folder `programs`.
FROM alpine:3
ARG TARGETARCH
COPY programs/${TARGETARCH}/ /usr/local/bin/
RUN adduser -D -h /data everytest
USER everytest
WORKDIR /data
VOLUME /data
EXPOSE 4300
CMD ["everytest", "server"]
