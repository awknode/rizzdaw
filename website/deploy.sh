#!/usr/bin/env bash
# Run on the nginx host after building ./dist as the repository owner.
set -euo pipefail
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
if [[ $EUID != 0 || ! -w /etc/nginx/sites-enabled ]]; then
    echo 'Run with sudo in the host shell with permission to install nginx sites.' >&2
    exit 1
fi
cd -- "$(dirname -- "$0")"
for tool in nginx certbot curl systemctl; do command -v "$tool" >/dev/null; done
domain=daw.rizz.click
base=/var/www/$domain
config=/etc/nginx/sites-available/$domain
enabled=/etc/nginx/sites-enabled/$domain
marker='# Managed by RizzDAW website/deploy.sh'
[[ -s dist/index.html && -s dist/media/audio/afterglow.zip && -s dist/site.css && -s dist/site.js ]]
[[ -s dist/night-market.html && -s dist/media/audio/night-market.zip && -s dist/media/audio/night-market.mp3 ]]
[[ -s dist/inspire.html && -s dist/media/audio/factory.zip ]]
[[ -s dist/showcase.html ]]
for song in gravity neon-cathedral paper-lanterns; do
    [[ -s dist/media/audio/$song.mp3 && -s dist/media/audio/$song.zip ]]
done
grep -Fq "<link rel=\"canonical\" href=\"https://$domain/\">" dist/index.html || { echo 'Rebuild with python3 website/build.py for the HTTPS domain.' >&2; exit 1; }
if [[ -L dist || -n $(find dist ! -type d ! -type f -print -quit) ]]; then
    echo 'Expected a static site containing only regular files.' >&2; exit 1
fi
if [[ -L $config || (-e $config && $(head -1 "$config") != "$marker") ||
      (-L $enabled && $(readlink "$enabled") != "$config") || (-e $enabled && ! -L $enabled) ||
      -L $base || (-e $base && ! -f $base/.rizzdaw) ]]; then
    echo 'Existing unmanaged site detected. Inspect it before installing.' >&2; exit 1
fi
nginx -t
install -d -m 755 "$base" "$base/acme" "$base/releases"
touch "$base/.rizzdaw"
release=$(mktemp -d "$base/releases/$(date -u +%Y%m%dT%H%M%SZ)-XXXXXX")
cp -R --no-preserve=ownership dist/. "$release/"
find "$release" -type d -exec chmod 755 {} +
find "$release" -type f -exec chmod 644 {} +
old=$(readlink "$base/current" || true)
backup=$(mktemp -d)
trap 'rm -rf -- "$backup"' EXIT
if [[ -e $config ]]; then cp -p "$config" "$backup/site"; fi
was_enabled=no
if [[ -L $enabled ]]; then was_enabled=yes; fi
switch_to() {
    ln -s "$1" "$base/.next-$$"
    mv -Tf "$base/.next-$$" "$base/current"
}
rollback() {
    trap - ERR
    echo 'Deployment failed. Restoring previous virtual host.' >&2
    if [[ $was_enabled == no ]]; then rm -f "$enabled"; fi
    if [[ -f $backup/site ]]; then cp -p "$backup/site" "$config"; else rm -f "$config"; fi
    if [[ -n $old ]]; then switch_to "$old"; else rm -f "$base/current"; fi
    if nginx -t; then systemctl reload nginx; fi
    exit 1
}
trap rollback ERR
switch_to "$release"
cat >"$backup/http" <<'NGINX'
# Managed by RizzDAW website/deploy.sh
server {
    listen 80;
    listen [::]:80;
    server_name daw.rizz.click;
    location ^~ /.well-known/acme-challenge/ { root /var/www/daw.rizz.click/acme; }
    location / { return 301 https://daw.rizz.click$request_uri; }
}
NGINX
if [[ ! -s /etc/letsencrypt/live/$domain/fullchain.pem ]]; then
    install -m 644 "$backup/http" "$config"
    if [[ $was_enabled == no ]]; then ln -s "$config" "$enabled"; fi
    nginx -t
    systemctl reload nginx
    certbot certonly --webroot -w "$base/acme" --cert-name "$domain" -d "$domain" \
        --deploy-hook 'nginx -t && systemctl reload nginx'
fi
cat >>"$backup/http" <<'NGINX'
server {
    listen 443 ssl;
    listen [::]:443 ssl;
    server_name daw.rizz.click;
    ssl_certificate /etc/letsencrypt/live/daw.rizz.click/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/daw.rizz.click/privkey.pem;
    ssl_protocols TLSv1.2 TLSv1.3;
    root /var/www/daw.rizz.click/current;
    index index.html;
    add_header X-Content-Type-Options nosniff always;
    add_header Referrer-Policy strict-origin-when-cross-origin always;
    add_header Content-Security-Policy "default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'" always;
    add_header Permissions-Policy "camera=(), microphone=(), geolocation=()" always;
    location = /rizzdaw { return 301 /; }
    location ^~ /rizzdaw/ { rewrite ^/rizzdaw/(.*)$ /$1 permanent; }
    location / { try_files $uri $uri/ =404; }
}
NGINX
install -m 644 "$backup/http" "$config"
if [[ ! -L $enabled ]]; then ln -s "$config" "$enabled"; fi
nginx -t
systemctl reload nginx
curl --fail --silent --show-error --retry 4 --retry-all-errors --retry-delay 1 \
    --max-time 15 --resolve "$domain:443:127.0.0.1" "https://$domain/" -o "$backup/test.html"
cmp "$backup/test.html" "$release/index.html"
curl --fail --silent --show-error --max-time 15 "https://$domain/" -o "$backup/public.html"
cmp "$backup/public.html" "$release/index.html"
trap - ERR
echo "Published https://$domain/ from $release"
