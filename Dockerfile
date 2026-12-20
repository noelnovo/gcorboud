FROM hugomods/hugo:dart-sass-0.165.0 AS build
WORKDIR /src
COPY . .
ARG HUGO_BASEURL=https://gcorboud.com/
ENV HUGO_BASEURL=${HUGO_BASEURL}
RUN hugo --destination /site

FROM rust:1-alpine AS publisher-build
RUN apk add --no-cache build-base
WORKDIR /src/rust
COPY rust/Cargo.toml rust/Cargo.lock ./
COPY rust/src ./src
RUN cargo build --locked --release --bin publisher -j 2

FROM alpine:3.23 AS publisher
ARG SOURCE_REVISION=development
LABEL org.opencontainers.image.revision="$SOURCE_REVISION"
WORKDIR /app
RUN addgroup -g 10001 publisher && adduser -D -u 10001 -G publisher publisher \
    && mkdir /data && chown publisher:publisher /data
COPY --from=build /site/buenos-dias/index.html /app/shell.html
COPY --from=publisher-build /src/rust/target/release/publisher /app/publisher
ENV APP_REVISION=$SOURCE_REVISION
USER 10001:10001
EXPOSE 8443
ENTRYPOINT ["/app/publisher"]

FROM nginxinc/nginx-unprivileged:1.27-alpine
ARG SOURCE_REVISION=development
LABEL org.opencontainers.image.revision="$SOURCE_REVISION"
COPY --from=build /site/ /usr/share/nginx/html/
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1
