# Host it on Railway

[Back to README](../README.md)

Railway builds and runs Baddiecore from this repository, with MySQL, a bucket for images and PDFs, and an HTTPS address. You need a Railway account, Git and Node.js. **Railway bills for what runs**; see its [prices](https://railway.com/pricing).

The file `.railway/railway.ts` describes everything: a `baddiecore` service, a `MySQL` 8.4 database, a bucket named `media`, and the settings that connect them. It also lets members [connect AI agents](agents.md). It sets `BADDIE_LANG` to `da`, so change that to the language of your site before you apply it.

## Set it up

1. Get the code, install the [Railway CLI](https://docs.railway.com/cli), and create a project:

   ```sh
   git clone https://github.com/PeterKruhoffer/baddiecore && cd baddiecore
   npm install --global @railway/cli
   railway login
   railway init
   ```

2. In the project on railway.com, open **Settings**, then **Shared Variables**, and add `BADDIE_ADMIN_PASSWORD` with a long password that you use nowhere else.

3. See what Railway will create, then create it:

   ```sh
   npm ci --prefix .railway
   railway config plan
   railway config apply
   ```

   If you link a project that already exists, read the plan with care. **Do not apply it to a project whose database runs MySQL 9**, because MySQL 8.4 cannot open its data. Copy the content with [`mysqldump`](backup.md#azure-aws-and-other-managed-databases) into a new 8.4 database instead.

4. Create the address, then upload the code:

   ```sh
   railway domain --service baddiecore --port 8080
   railway up --service baddiecore
   ```

   Create the address first. Without it, `BADDIE_ORIGIN` is not valid and the server does not start.

5. Open the address with `/admin` at the end and sign in as `admin`.

If you add your own domain, set `BADDIE_ORIGIN` to the address that your visitors use, and deploy again. Do not set `BADDIE_BIND` on Railway; the server listens on port 8080.

## Upgrade

[Back up first](backup.md#azure-aws-and-other-managed-databases). Then run `git pull` and `railway up --service baddiecore`. The service has no link to GitHub, so nothing changes until you do this.

The bucket is private, and the CMS serves the files itself under `/media/`. Railway describes projects in code as [Infrastructure as Code](https://docs.railway.com/infrastructure-as-code).
