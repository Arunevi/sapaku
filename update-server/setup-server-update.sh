#!/bin/sh
# Jalankan SEKALI di server dewabiz-2 (31.56.43.3) sebagai root:
#   sh setup-server-update.sh
# Membuat user khusus "sapaku-deploy" yang hanya dipakai GitHub Actions untuk mengunggah update.
set -e
mkdir -p /data/sapaku-update
id sapaku-deploy >/dev/null 2>&1 || useradd -m -s /bin/sh sapaku-deploy
chown -R sapaku-deploy:sapaku-deploy /data/sapaku-update
chmod 755 /data/sapaku-update
mkdir -p /home/sapaku-deploy/.ssh
if [ ! -f /root/sapaku-deploy-key ]; then
  ssh-keygen -t ed25519 -N "" -C "github-actions-sapaku" -f /root/sapaku-deploy-key >/dev/null
fi
cat /root/sapaku-deploy-key.pub > /home/sapaku-deploy/.ssh/authorized_keys
chown -R sapaku-deploy:sapaku-deploy /home/sapaku-deploy/.ssh
chmod 700 /home/sapaku-deploy/.ssh && chmod 600 /home/sapaku-deploy/.ssh/authorized_keys
echo
echo "Selesai. Salin SELURUH teks di bawah ini ke GitHub Secret DEPLOY_SSH_KEY (jangan kirim lewat chat):"
echo "------------------------------------------------------------"
cat /root/sapaku-deploy-key
echo "------------------------------------------------------------"
echo "DEPLOY_HOST = 31.56.43.3"
echo "DEPLOY_USER = sapaku-deploy"
echo "DEPLOY_PATH = /data/sapaku-update"
echo "DEPLOY_PORT = 22046"
