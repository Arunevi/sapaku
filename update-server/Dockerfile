# Server update Sapaku: nginx kecil yang menyajikan latest.json dan file installer.
# File update disimpan di volume /usr/share/nginx/html/update (diisi oleh workflow Release lewat SSH).
FROM nginx:1.27-alpine
COPY nginx.conf /etc/nginx/conf.d/default.conf
COPY index.html /usr/share/nginx/html/index.html
RUN mkdir -p /usr/share/nginx/html/update
EXPOSE 80
HEALTHCHECK CMD wget -qO- http://127.0.0.1/healthz || exit 1
