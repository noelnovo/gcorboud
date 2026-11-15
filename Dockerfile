FROM hugomods/hugo:dart-sass-0.165.0 AS build
WORKDIR /src
COPY . .
ARG HUGO_BASEURL=https://gcorboud.com/
ENV HUGO_BASEURL=${HUGO_BASEURL}
RUN hugo --destination /site

FROM python:3.13-alpine@sha256:1e1f6334529d1fb26a2ef619d7cffb30a7c7d7cc1cc7338ebee283a58d1aeaca AS publisher
ARG SOURCE_REVISION=development
LABEL org.opencontainers.image.revision="$SOURCE_REVISION"
WORKDIR /app
COPY publisher/requirements.txt /app/requirements.txt
RUN pip install --no-cache-dir -r requirements.txt \
    && addgroup -g 10001 publisher && adduser -D -u 10001 -G publisher publisher \
    && mkdir /data && chown publisher:publisher /data \
    && rm -rf /usr/local/lib/python3.13/site-packages/pip* /usr/local/lib/python3.13/ensurepip
COPY --from=build /site/buenos-dias/index.html /app/shell.html
COPY publisher/app.py /app/app.py
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1 APP_REVISION=$SOURCE_REVISION
USER 10001:10001
EXPOSE 8443
CMD ["python3", "/app/app.py"]

FROM nginxinc/nginx-unprivileged:1.27-alpine
ARG SOURCE_REVISION=development
LABEL org.opencontainers.image.revision="$SOURCE_REVISION"
COPY --from=build /site/ /usr/share/nginx/html/
COPY deploy/nginx.conf /etc/nginx/conf.d/default.conf
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1
