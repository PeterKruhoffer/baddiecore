# Back up, restore and upgrade

[Back to README](../README.md)

Your content lives in two places: MySQL holds the pages and everything about them, and the [media store](settings.md#media-storage) holds the images and PDFs. A backup needs both. Keep a copy of `.env` too, in a password manager, because the scripts leave it out.

These steps are for an installation that runs with Docker Compose, on your own computer or on a [Linux server](linux-server.md). For Railway, Azure and AWS, see [managed databases](#azure-aws-and-other-managed-databases). On Windows, run the scripts from Git Bash. If `docker` needs `sudo` on your server, put `sudo` before the scripts too.

## Back up

```sh
scripts/backup
```

This writes a folder such as `backups/2026-12-24-030000` while the CMS keeps running. It holds the database, the uploaded files, and the version of Baddiecore. To write somewhere else, name an empty folder: `scripts/backup /mnt/disk/today`.

If you set `BADDIE_MEDIA_STORE` to a bucket, the files are not in the backup. [Protect the bucket](#protect-files-in-a-bucket) instead.

## Back up every night

On a Linux server, run `sudo crontab -e` and add this line, with the path to your installation. It makes a backup at 3:00 and then, only if that worked, deletes backups older than two weeks.

```cron
0 3 * * * /home/ubuntu/baddiecore/scripts/backup && find /home/ubuntu/baddiecore/backups -mindepth 1 -maxdepth 1 -mtime +14 -exec rm -r {} +
```

**Copy the backups to another machine**, for example with `rsync` or `rclone`. A backup on the same disk does not help when the disk or the server is lost.

## Restore

```sh
scripts/restore backups/2026-12-24-030000
```

This **replaces everything** in the installation with the backup, and starts the CMS again. Everyone's password is then the one from the time of the backup.

To move to another computer, [install](install.md) Baddiecore there, copy the backup folder over, and restore it. Afterwards, sign in with the password from the old installation.

Try a restore once before you need one: install Baddiecore on your own computer and restore last night's backup there. `docker compose down -v` removes it again.

## Upgrade

Read the [release notes](https://github.com/PeterKruhoffer/baddiecore/releases) first. They say what to do before you upgrade. Then run this in the `baddiecore` folder, on Windows in Git Bash:

```sh
scripts/backup
curl -fsSL https://github.com/PeterKruhoffer/baddiecore/releases/latest/download/baddiecore-compose.tar.gz | tar -xz --strip-components=1
docker compose up -d
```

This gets the latest [release](https://github.com/PeterKruhoffer/baddiecore/releases) and leaves `.env` and your content alone. It replaces `compose.yaml` and the scripts, so put your own changes in a `compose.override.yaml`.

If you [build from the source](install.md#build-it-from-the-source), run this instead:

```sh
scripts/backup
git pull
docker compose up --build -d
```

The CMS keeps running while the new version downloads or compiles, and is away for some seconds when it restarts. On a site with thousands of pages the first start can take longer; the release notes say when. It updates the database by itself when it starts. To see how that went, run `docker compose logs cms`; the last line is `listening on 0.0.0.0:3000`.

To get security fixes for MySQL as well, do this once a month:

```sh
docker compose pull --ignore-buildable
docker compose up -d
```

If you build from the source, run `docker compose build --pull` between the two. It updates the parts of Linux inside the CMS image, which otherwise come with a new release.

Keep MySQL on version 8.4. MySQL cannot go back to an older version once a newer one has opened its files.

### Go back after a failed upgrade

An older version may not work with a database that a newer one has updated, and **version 0.1.0 can show pages and components for certain members to others**, as the lists below describe. So go back to the old version and the old content together, with the backup from before the upgrade:

```sh
version=$(cat backups/2026-12-24-030000/version)
curl -fsSL https://github.com/PeterKruhoffer/baddiecore/releases/download/v$version/baddiecore-compose.tar.gz | tar -xz --strip-components=1
scripts/restore backups/2026-12-24-030000
```

If you build from the source:

```sh
git checkout $(cat backups/2026-12-24-030000/version)
docker compose build
scripts/restore backups/2026-12-24-030000
```

Everything edited after that backup is lost. To upgrade a source folder later, run `git checkout main` first.

If you run version 0.1.0, which has no [tables in text](write-text.md#add-a-table), on the newer database anyway:

- The built-in site leaves out the tables and shows the text around them. The API still returns them, so your own site shows them.
- **The editor shows a text with a table as empty, and typing there replaces the whole text.** A page with a table cannot be saved, because the version refuses the table. Leave these pages alone until you upgrade again.
- **If a field's rich text options list Table, the admin does not open, and neither do pages that use that component type.** Fields get such a list when someone changes their formatting or adds a site icon after the upgrade. Turn **Table** off in those fields and publish their pages again before you go back.

If you used [groups of members or versions of a component](members-only.md) and run version 0.1.0 on the newer database anyway:

- On a page for all members, **every member gets all versions of a component**, also the ones for certain groups. Visitors who are not signed in still see only what is for them.
- A page for certain groups counts as one for all members, so publishing it there opens it to all of them. While one is live, member pages and lists fail with an error.
- The admin does not open while a page for everyone has components that not everyone sees.
- The trash does not list pages that use groups or versions. They are there again after you upgrade.

A version from before [pages for members](members-only.md) does not know that setting:

- These pages stay closed. The version cannot find them on the site, and fails with an error when someone or a schedule tries to publish one. They work again after you upgrade.
- It cannot delete such a page, and does not list one that is in the trash.
- A copy that someone makes there is a draft for everyone.
- If you set a page to **Everyone** and have not published that yet, a publication there is for everyone, also one that was scheduled for members.

If you used [single sign-on](authentication.md#single-sign-on) and run a version from before it on the newer database anyway, that version does not know the provider:

- People who use single sign-on cannot sign in. Local accounts can.
- It no longer asks the provider who has left. Sessions last up to 12 hours and [agents](agents.md) until they expire, up to 90 days, so remove people who leave under **Organization**. Agents that were already paused stay out, and may have to be connected again later.
- Saving **Organization** there clears **Group at the sign-in provider** on every group. After you upgrade again, fill it in again, or people stay in those groups after they leave them at the provider.

## Azure, AWS and other managed databases

Azure Database for MySQL and Amazon RDS make a backup every day and keep it for a week, unless you choose otherwise, and restore it to a new server. Railway's own backups need its Pro plan.

For a copy of your own, on any host, use `mysqldump` from the MySQL image. The machine you run it on must be allowed to connect to the database.

```sh
export MYSQL_PWD='<password>'
docker run --rm -e MYSQL_PWD mysql:8.4 mysqldump -h <host> -u baddiecore \
  --single-transaction --no-tablespaces --set-gtid-purged=OFF baddiecore > database.sql
```

To restore it, stop the CMS, create an empty database named `baddiecore`, load the file, and start the CMS:

```sh
docker run --rm -i -e MYSQL_PWD mysql:8.4 mysql -h <host> -u baddiecore baddiecore < database.sql
```

A `database.sql` from `scripts/backup` works here too.

To upgrade, back up, build or deploy the new version, and replace the running one. The [Azure](azure.md#upgrade) and [Railway](railway.md#upgrade) guides have the commands. Two versions may run at the same time for a moment, so there is no need to stop the old one first.

## Protect files in a bucket

Uploaded files never change, and the CMS deletes one only when an administrator does. On S3 and Azure it is enough that the storage keeps deleted files for a while:

- **S3:** `aws s3api put-bucket-versioning --bucket <bucket> --versioning-configuration Status=Enabled`. Add a lifecycle rule that removes old versions, or they stay, and cost money, forever.
- **Azure:** `az storage account blob-service-properties update --resource-group <group> --account-name <account> --enable-delete-retention true --delete-retention-days 30`

**Railway** has no such setting, and makes no backups of a bucket, so copy the files to another machine every night, after the database. In Railway, open the bucket's **Credentials** tab, add read-only credentials, and use them with the bucket name and endpoint shown there:

```sh
export AWS_ACCESS_KEY_ID=<key> AWS_SECRET_ACCESS_KEY=<secret> AWS_REGION=auto
aws s3 sync s3://<bucket> media --endpoint-url https://t3.storageapi.dev
```

This copies only files that are new, and keeps files that were deleted from the bucket. To put the files back, run `aws s3 sync media s3://<bucket>` with the same endpoint and the read and write credentials.

## Move files to a bucket

`media.tar` in a backup holds the uploaded files, each named by its ID, and their [smaller copies](settings.md#smaller-copies-of-images). To move from the `media_data` volume to a bucket, make a backup, unpack that file, copy its contents to the bucket, set `BADDIE_MEDIA_STORE`, and restart the CMS. For S3:

```sh
mkdir media && tar -x -C media -f backups/2026-12-24-030000/media.tar
aws s3 cp --recursive media s3://<bucket>
```

For Azure, copy them with `az storage blob upload-batch --account-name <account> --destination <container> --source media`.
