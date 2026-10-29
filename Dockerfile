FROM hugomods/hugo:dart-sass-0.165.0 AS build
WORKDIR /src
COPY . .
ARG HUGO_BASEURL=https://gcorboud.com/
ENV HUGO_BASEURL=${HUGO_BASEURL}
RUN hugo --minify --destination /site

FROM nginxinc/nginx-unprivileged:1.27-alpine
COPY --from=build /site/ /usr/share/nginx/html/
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1
