# syntax=docker/dockerfile:1
# ---- build stage: compile with musl (Alpine) ----
FROM alpine:3.20 AS build
RUN apk add --no-cache build-base openssl-dev linux-headers
WORKDIR /src
COPY . .
RUN CC=cc ./scripts/build-musl.sh "$(uname -m)"

# ---- runtime ----
FROM alpine:3.20
RUN apk add --no-cache ca-certificates tzdata libssl3 libcrypto3 \
    && adduser -D -u 10001 -h /app qbank \
    && mkdir -p /data /app/web \
    && chown -R qbank:qbank /data /app
COPY --from=build /src/build/qbank-linux-*-musl /usr/local/bin/qbank
COPY web /app/web

ENV QB_PORT=8080 \
    QB_DATA_DIR=/data \
    QB_WEB_DIR=/app/web \
    QB_BACKUP_DIR=/data/backups \
    QB_UPLOAD_DIR=/data/uploads

EXPOSE 8080
VOLUME ["/data"]
USER qbank
WORKDIR /app
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD wget -qO- "http://127.0.0.1:${QB_PORT}/api/health" >/dev/null || exit 1
ENTRYPOINT ["/usr/local/bin/qbank"]
CMD ["serve"]
