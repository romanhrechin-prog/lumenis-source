#!/usr/bin/env bash
# Проба оновлення в одноразовій Fedora: docker run … fedora:latest bash /release/fedora.sh
# У /packages лежать old.rpm (або нічого), новий пакет і його update.json.
set -euo pipefail
cd /packages

dnf install -y -q --setopt=install_weak_deps=False \
  /usr/bin/WebKitWebDriver /usr/bin/xvfb-run /usr/bin/dbus-run-session /usr/bin/sudo nodejs openssl \
  google-noto-sans-fonts
# Так само, як встановлює користувач.
dnf install -y -q --setopt=install_weak_deps=False ./old.rpm

# Сервер із проби відповідає замість github.com, а його сертифікату система довіряє.
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=Lumenis test" -keyout /tmp/ca-key.pem -out /tmp/ca.pem 2>/dev/null
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=github.com" -addext "subjectAltName=DNS:github.com" \
  -addext "basicConstraints=critical,CA:FALSE" -CA /tmp/ca.pem -CAkey /tmp/ca-key.pem \
  -keyout /tmp/key.pem -out /tmp/cert.pem 2>/dev/null
cp /tmp/ca.pem /etc/pki/ca-trust/source/anchors/
update-ca-trust
echo "127.0.0.1 github.com" >> /etc/hosts

# Вікно пароля в контейнері показати нікому, тож права дає sudo. Решта — як у користувача.
printf '#!/bin/sh\nexec sudo -n "$@"\n' > /usr/local/bin/pkexec
chmod +x /usr/local/bin/pkexec
useradd -m student
echo "student ALL=(ALL) NOPASSWD: ALL" > /etc/sudoers.d/student
chmod 644 /tmp/key.pem

if ! runuser -u student -- env HOME=/home/student PATH="/usr/local/bin:$PATH" LANG=C.UTF-8 \
  CERT=/tmp/cert.pem KEY=/tmp/key.pem DATA=/home/student/Lumenis SCREENSHOTS="${SCREENSHOTS:-}" \
  WEBKIT_DISABLE_COMPOSITING_MODE=1 WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 \
  dbus-run-session -- xvfb-run -a -s "-screen 0 1440x900x24" \
  node /release/try-update.mjs /packages/new.rpm /packages/update.json; then
  exit 1
fi
rpm -V lumenis
