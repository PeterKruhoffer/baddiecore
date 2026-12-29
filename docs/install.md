# Install

[Back to README](../README.md)

This starts Baddiecore on your own computer, to try it or to build a site with it. To put it on the Internet, follow [Host it](deployment.md) instead.

Baddiecore runs on Linux. On Windows and Mac, Docker runs the same Linux containers.

You need:

- **Docker with Docker Compose.** Docker Desktop includes both, on Windows and Mac. On a Mac you can also use OrbStack. On Linux, install [Docker Engine](https://docs.docker.com/engine/install/).
- **About 2 GB of free disk space**, most of it for MySQL.

## Mac and Linux

Paste this into a terminal. It downloads the latest [release](https://github.com/PeterKruhoffer/baddiecore/releases) into a new folder named `baddiecore`, writes three random passwords to a file named `.env`, and starts two containers: Baddiecore and its MySQL database.

```sh
mkdir baddiecore &&
curl -fsSL https://github.com/PeterKruhoffer/baddiecore/releases/latest/download/baddiecore-compose.tar.gz | tar -xz &&
cd baddiecore &&
for name in BADDIE_ADMIN_PASSWORD MYSQL_PASSWORD MYSQL_ROOT_PASSWORD; do
  echo "$name=$(openssl rand -hex 32)"
done > .env &&
chmod 600 .env &&
docker compose up -d
```

## Windows

Start Docker Desktop and wait until it says that the engine is running. Then paste this into PowerShell. It does the same as the commands above.

```powershell
curl.exe -fsSLO https://github.com/PeterKruhoffer/baddiecore/releases/latest/download/baddiecore-compose.tar.gz
tar.exe -xzf baddiecore-compose.tar.gz
cd baddiecore
$random = [Security.Cryptography.RandomNumberGenerator]::Create()
$settings = foreach ($name in "BADDIE_ADMIN_PASSWORD", "MYSQL_PASSWORD", "MYSQL_ROOT_PASSWORD") {
  $bytes = New-Object byte[] 32
  $random.GetBytes($bytes)
  "$name=" + [BitConverter]::ToString($bytes).Replace("-", "").ToLower()
}
if (-not (Test-Path .env)) { $settings | Set-Content .env -Encoding ascii }
docker compose up -d
```

To run the scripts in `scripts/`, such as `scripts/backup`, install [Git for Windows](https://git-scm.com/downloads/win) and use its Git Bash.

These steps have been tested on Windows Server 2025 with Windows PowerShell, up to the last line. Docker Desktop itself could not run there, so the start of the containers on Windows is untested. If something fails, please [open an issue](https://github.com/PeterKruhoffer/baddiecore/issues).

## Sign in and publish the first page

1. Open `http://localhost:3000/admin`.
2. Sign in as `admin`. The password is the value of `BADDIE_ADMIN_PASSWORD` in `.env`.
3. Open **Home**, choose **Publish**, and confirm.
4. Open `http://localhost:3000`. Until you publish Home, this address says that the page is not found.

Next, read the [guide for editors](editors.md), or [build your first site](first-site.md) with Next.js, TanStack Start or Astro. [Settings](settings.md) lists everything you can put in `.env`; run `docker compose up -d` after you change it.

## Build it from the source

To run a version that you changed, or one that is not released yet, install [Git](https://git-scm.com/downloads) and get the code:

```sh
git clone https://github.com/PeterKruhoffer/baddiecore baddiecore-source && cd baddiecore-source
```

Write a `.env` as above, and start it with `docker compose up --build -d`. The first start compiles the program, which takes about five minutes on a computer with two processor cores, 2 GB of free memory and 6 GB of free disk space. To work on the code, follow [Development](development.md) instead.

## Everyday commands

Run these in the `baddiecore` folder.

| To | Run |
| --- | --- |
| Stop | `docker compose stop` |
| Start again | `docker compose up -d` |
| See what the server says | `docker compose logs cms` |
| Upgrade | See [upgrading](backup.md#upgrade) |
| Remove everything, **including all pages and files** | `docker compose down -v` |

Your pages are in the Docker volume `mysql_data` and your images and PDFs in `media_data`. Both survive a restart, an upgrade and `docker compose down` without `-v`.

## When it does not work

**`Cannot connect to the Docker daemon`**, or an error that mentions `docker_engine`: Docker is not running. Start Docker Desktop or OrbStack, or on Linux run `sudo systemctl start docker`.

**`permission denied` for the Docker socket**, on Linux: put `sudo` before the `docker` commands, or [allow your user to run Docker](https://docs.docker.com/engine/install/linux-postinstall/).

**`docker: unknown command: docker compose`** or **`unknown shorthand flag: 'd' in -d`**: install the [Compose plugin](https://docs.docker.com/compose/install/linux/).

**`port is already allocated`** or **`address already in use`**: another program uses port 3000 or 3306. Add `CMS_PORT=3001` or `MYSQL_PORT=3307` to `.env`, run `docker compose up -d` again, and use the new port in the address.

**`mkdir: baddiecore: File exists`**, or a similar message: there is already a folder with that name. If it holds an installation, use that one, or [upgrade it](backup.md#upgrade). Otherwise, run the commands in another folder.

**A build from the source stops with `signal: 9` or `Killed`**: Docker ran out of memory. Give it at least 4 GB in the settings of Docker Desktop, or build on a larger machine.

**The CMS cannot connect to MySQL after you wrote a new `.env`**: MySQL keeps the passwords from its first start. Put the old `.env` back. If the installation holds nothing you need, run `docker compose down -v` and start again.

**You lost the admin password**: run `docker compose exec cms baddiecore reset-admin admin` and type a new one. Changing `BADDIE_ADMIN_PASSWORD` later has no effect.
