# Host it on a Linux server

[Back to README](../README.md)

This puts Baddiecore on the Internet, with HTTPS, on one server of your own, such as a virtual machine from Hetzner, DigitalOcean or [AWS](aws.md). Everything runs in Docker: the CMS, MySQL, and Caddy, which gets a free certificate from Let's Encrypt and renews it.

You need:

- **A server** with Ubuntu or Debian, 2 GB of memory and 20 GB of disk.
- **A domain name** that points to the server, such as `cms.example.com`. Create an `A` record with the server's address at your domain provider first, because Let's Encrypt checks it.
- **Ports 80 and 443** open in the hosting provider's firewall.

## Set it up

1. Install Docker on the server:

   ```sh
   curl -fsSL https://get.docker.com | sudo sh
   sudo apt-get install -y openssl
   ```

2. Get the latest [release](https://github.com/PeterKruhoffer/baddiecore/releases) and create `.env`, with your own address in the last command:

   ```sh
   mkdir baddiecore && curl -fsSL https://github.com/PeterKruhoffer/baddiecore/releases/latest/download/baddiecore-compose.tar.gz | tar -xz
   cd baddiecore
   for name in BADDIE_ADMIN_PASSWORD MYSQL_PASSWORD MYSQL_ROOT_PASSWORD; do
     echo "$name=$(openssl rand -hex 32)"
   done > .env
   chmod 600 .env
   printf 'COMPOSE_PROFILES=https\nBADDIE_ORIGIN=https://%s\n' cms.example.com >> .env
   ```

   `COMPOSE_PROFILES=https` starts Caddy. `BADDIE_ORIGIN` is the address that Caddy gets a certificate for and that the CMS uses in links and to check requests.

3. Start it:

   ```sh
   sudo docker compose up -d
   ```

4. Open `https://cms.example.com/admin` and sign in as `admin` with the `BADDIE_ADMIN_PASSWORD` from `.env`.

5. Set up [nightly backups](backup.md#back-up-every-night).

If the address does not open, run `sudo docker compose logs caddy`. It says why a certificate could not be issued. The usual reasons are a domain that does not point to this server yet, and a closed port 80 or 443.

Only Caddy can be reached from outside. The CMS and MySQL listen on the server's own `127.0.0.1`.

## Limit sign-in attempts

Baddiecore blocks a username for 15 minutes after five wrong passwords. Someone who tries many usernames is not stopped by that, and each attempt costs the server some work. A limit per visitor belongs in front of the CMS, and Caddy has none built in. Use nginx, as below, or a service such as Cloudflare with a rate limiting rule for `/api/login`, and for `/api/oauth/*` and `/mcp` if you let [agents](agents.md) in.

## Use nginx instead of Caddy

Leave `COMPOSE_PROFILES=https` out of `.env`, keep `BADDIE_ORIGIN`, and install nginx and Certbot:

```sh
sudo apt-get install -y nginx certbot python3-certbot-nginx
```

Save this as `/etc/nginx/conf.d/baddiecore.conf`:

```nginx
limit_req_zone $binary_remote_addr zone=signin:10m rate=10r/m;

server {
    listen 80;
    server_name cms.example.com;

    # Uploads are up to 10 MB; nginx allows 1 MB unless told otherwise.
    client_max_body_size 11m;
    # The CMS compares this with the address in the browser.
    proxy_set_header Host $host;

    location / {
        proxy_pass http://127.0.0.1:3000;
    }

    location ~ ^/api/(login|oauth/) {
        limit_req zone=signin burst=10 nodelay;
        limit_req_status 429;
        proxy_pass http://127.0.0.1:3000;
    }
}
```

Then let Certbot add the certificate: `sudo certbot --nginx -d cms.example.com`.

## Use a MySQL server that runs elsewhere

Compose always starts its own MySQL. To use another MySQL 8.4 server, such as a managed one, start the CMS without Compose. Create an empty database and a user with all rights on it, and put the settings in a file named `cms.env`:

```dotenv
DATABASE_URL=mysql://baddiecore:<password>@db.example.com:3306/baddiecore?danger_skip_domain_validation=false
BADDIE_ADMIN_PASSWORD=<at least 8 characters>
BADDIE_ORIGIN=https://cms.example.com
```

```sh
sudo docker run -d --name cms --restart unless-stopped --env-file cms.env \
  -p 127.0.0.1:3000:3000 -v media_data:/app/media ghcr.io/peterkruhoffer/baddiecore:latest
```

To upgrade, back up, run `sudo docker pull ghcr.io/peterkruhoffer/baddiecore:latest` and `sudo docker rm -f cms`, and start it again with the same command.

The end of the `DATABASE_URL` above turns on an encrypted connection; see [connecting to MySQL](settings.md#connect-to-mysql). Put nginx or Caddy in front as before.

## What has been tested

The Caddy setup, the nginx configuration and the separate MySQL server were tested on Debian 12 on 24 December 2026, with a certificate from Caddy's own test authority. Getting a certificate from Let's Encrypt on a public domain was not.
